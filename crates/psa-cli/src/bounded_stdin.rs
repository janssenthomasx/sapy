//! Explicit, closed --bounded-stdin profile. This is a fused membership
//! consumer, not a Python file object, a bytes object, or general sys I/O.
use super::{eerr_at, Ctx};
use crate::ast::{BinOp, Expr, Program, Stmt};
use crate::diag::Diagnostic;
use std::path::Path;

#[path = "arg_guard.rs"]
mod arg_guard;
#[path = "line_consumer.rs"]
mod line_consumer;
#[path = "read_count.rs"]
mod read_count;
#[path = "choose_input.rs"]
mod choose_input;
pub(crate) enum Mode { Literal, Argument, Lines, File, Choice }
pub(crate) enum Profile { One(Read), Lines(line_consumer::Lines), File(read_count::FileCount), Choice(choose_input::Choice) }

pub(super) fn argv_helpers(file: bool, choice: Option<&choose_input::Choice>) -> String {
    if let Some(input) = choice { return choose_input::helpers(input); }
    if file {
        [arg_guard::COMMON, read_count::FILE_CORE, read_count::FILE_DOC,
         read_count::FILE_CHILD, read_count::FILE_ENV].concat()
    } else {
        [arg_guard::COMMON, arg_guard::STDIN].concat()
    }
}

pub(crate) struct Read {
    needle: Needle,
    limit: u64,
    guard: Option<arg_guard::Guard>,
}

#[derive(PartialEq)]
enum Needle {
    Literal(Vec<u8>),
    Operand,
}

fn read(expr: &Expr, argv_name: Option<&str>) -> Option<(Needle, u64)> {
    let Expr::Bin { left, op: BinOp::In, right, hoisted_setup: false } = expr else {
        return None;
    };
    let needle = match (argv_name, left.as_ref()) {
        (None, Expr::Bytes(b)) if (1..=8).contains(&b.len()) => Needle::Literal(b.clone()),
        (Some(name), Expr::MethodCall { obj, method, args })
            if name == obj && method == "encode"
                && matches!(args.as_slice(), [Expr::Str(codec)] if codec == "ascii") => Needle::Operand,
        _ => return None,
    };
    let Expr::Call(fun, args, kwargs, _) = right.as_ref() else { return None };
    let [Expr::Int(limit)] = args.as_slice() else { return None };
    if !kwargs.is_empty() || !(0..=65).contains(limit) { return None; }
    let mut path = fun.as_ref();
    for part in ["read", "buffer", "stdin"] {
        let Expr::Attr(base, name, _) = path else { return None };
        if name != part { return None; }
        path = base;
    }
    if !matches!(path, Expr::Name(name, _) if name == "sys") { return None; }
    Some((needle, *limit as u64))
}

fn output(stmt: &Stmt, result: &str) -> bool {
    let Stmt::ExprStmt { value: Expr::Call(callee, args, kwargs, _), .. } = stmt
        else { return false };
    matches!(callee.as_ref(), Expr::Name(name, _) if name == "print") && kwargs.is_empty()
        && (matches!(args.as_slice(), [Expr::Str(_)])
            || matches!(args.as_slice(), [Expr::Name(n, _)] if n == result))
}

/// Resolve exactly one direct sys import before the ordinary file loader.
/// A local module, dangling link or ambiguous filesystem error is not
/// permission to replace the import. No source text is evaluated here.
pub(crate) fn resolve(prog: &mut Program, base: &Path, mode: Mode) -> Result<Profile, Diagnostic> {
    let at = prog.top.first().map(Stmt::anchor);
    let argv = matches!(mode, Mode::Argument);
    let flag = match mode {
        Mode::Choice => "--checked-input",
        Mode::File => "--bounded-read-count",
        Mode::Lines => "--stream-argv-stdin",
        Mode::Argument => "--bounded-argv-stdin",
        Mode::Literal => "--bounded-stdin",
    };
    let refuse = |reason: &str| eerr_at(at, &format!("{flag}: {reason}"));
    let [imp] = prog.imports.as_slice() else {
        return Err(refuse("expected exactly one plain import sys"));
    };
    if imp.module != "sys" || imp.names.is_some()
        || !prog.classes.is_empty() || !prog.funcs.is_empty()
        || !prog.modules.is_empty() || !prog.std_imports.is_empty()
        || !prog.const_names.is_empty() || !prog.mod_attrs.is_empty()
    {
        return Err(refuse("requires only import sys, without definitions or aliases"));
    }
    if !matches!(std::fs::symlink_metadata(base.join("sys.psa")),
                 Err(e) if e.kind() == std::io::ErrorKind::NotFound)
    {
        return Err(refuse("cannot prove sys is the builtin module"));
    }
    if at.is_none_or(|anchor| anchor.line <= imp.line) {
        return Err(refuse("the direct sys import must precede the first statement"));
    }
    if matches!(mode, Mode::Choice) {
        let plan = choose_input::Choice::resolve(prog)?;
        prog.imports.clear();
        return Ok(Profile::Choice(plan));
    }
    if matches!(mode, Mode::File) {
        let guard = arg_guard::parse(prog, flag, 4)?;
        let plan = read_count::FileCount::resolve(prog, guard)?;
        prog.imports.clear();
        return Ok(Profile::File(plan));
    }
    if matches!(mode, Mode::Lines) {
        let guard = arg_guard::parse(prog, flag, 3)?;
        let plan = line_consumer::Lines::resolve(prog, guard)?;
        prog.imports.clear();
        return Ok(Profile::Lines(plan));
    }
    let guard = if argv { Some(arg_guard::parse(prog, flag, 3)?) } else { None };
    let header = if argv { arg_guard::HEADER } else { 0 };
    let Some((Stmt::Assign { name, value, line, .. }, tail)) = prog.top[header..].split_first() else {
        return Err(refuse("expected a direct assignment after import sys"));
    };
    if imp.line >= *line || name.starts_with("__")
        || matches!(name.as_str(), "print" | "sys" | "SystemExit")
    {
        return Err(refuse("requires a fresh result name after import sys"));
    }
    if guard.as_ref().is_some_and(|g| &g.binding == name || name == "len") {
        return Err(refuse("the result cannot replace the pattern or a guard builtin"));
    }
    let (needle, limit) = read(value, guard.as_ref().map(|g| g.binding.as_str()))
        .ok_or_else(|| refuse(if argv {
            "expected the checked pattern encoded as ascii in sys.stdin.buffer.read(N), N a literal 0..65"
        } else {
            "expected a 1..8 byte literal in sys.stdin.buffer.read(N), N a literal 0..65"
        }))?;
    let Some((Stmt::Raise { .. }, output_stmts)) = tail.split_last() else {
        return Err(refuse("expected a terminal SystemExit status"));
    };
    for stmt in output_stmts {
        if output(stmt, name) { continue; }
        if let Stmt::If { arms, els, .. } = stmt {
            if let [(Expr::Name(flag, _), body)] = arms.as_slice() {
                if flag == name && body.iter().all(|s| output(s, name))
                    && els.as_ref().is_none_or(|b| b.iter().all(|s| output(s, name)))
                {
                    continue;
                }
            }
        }
        return Err(eerr_at(Some(stmt.anchor()),
            &format!("{flag}: only direct or result-guarded print statements after the read")));
    }
    // The usual finite terminal status proof still runs, before emission.
    prog.imports.clear();
    Ok(Profile::One(Read { needle, limit, guard }))
}

impl Read {
    pub(super) fn takes_argv(&self) -> bool { self.guard.is_some() }

    /// The source guard nodes have been validated in full. Retain their
    /// checked meaning and anchors in Guard; emit it before reading stdin.
    pub(super) fn lower_guards(&self, prog: &mut Program) {
        if self.takes_argv() { prog.top.drain(..arg_guard::HEADER); }
    }

    pub(super) fn matches(&self, e: &Expr) -> bool {
        read(e, self.guard.as_ref().map(|g| g.binding.as_str()))
            .is_some_and(|(needle, limit)| needle == self.needle && limit == self.limit)
    }

    pub(super) fn emit(&self, ctx: &mut Ctx) -> String {
        if let Some(guard) = &self.guard { guard.emit(ctx); }
        if self.limit == 0 { return "false".to_owned(); }

        // Exactly one byte of storage is exposed to each call. The
        // process handle is borrowed (sa_std/io/io.sai); never close it.
        // Keep consuming through N or true EOF even after a match. An I/O
        // failure or impossible return length is not EOF or a no-match.
        let (width, divisor) = match &self.needle {
            Needle::Literal(bytes) => (bytes.len().to_string(),
                (1u64 << (8 * (bytes.len() - 1))).to_string()),
            Needle::Operand => ("__psa_in_width".to_owned(), "__psa_in_factor".to_owned()),
        };
        ctx.line("let __psa_in_hit: bool = false;");
        ctx.line("let __psa_in_handle = sla_io_stdin();");
        ctx.line("let __psa_in_byte: u8 = 0;");
        ctx.line("let __psa_in_n: u64 = 0;");
        ctx.line("let __psa_in_seen: u64 = 0;");
        ctx.line("let __psa_in_window: u64 = 0;");
        // For k <= 8, the packed suffix is an exact integer, not a hash.
        // Numeric octets avoid interpolation and out-of-range i64 literals.
        if let Needle::Literal(bytes) = &self.needle {
            ctx.line("let __psa_in_key: u64 = 0;");
            for b in bytes {
                ctx.line(&format!("__psa_in_key = __psa_in_key * 256 + {b};"));
            }
        }
        ctx.line(&format!("while __psa_in_seen < {} {{", self.limit));
        ctx.line("    __psa_in_n = 0;");
        ctx.line("    let __psa_in_rc = sla_io_read(__psa_in_handle, &__psa_in_byte, 1, &__psa_in_n);");
        ctx.line("    if __psa_in_rc != 0 { return 2; };");
        ctx.line("    if __psa_in_n > 1 { return 2; };");
        ctx.line("    if __psa_in_n == 0 { break; };");
        ctx.line("    __psa_in_seen = __psa_in_seen + 1;");
        ctx.line(&format!(
            "    __psa_in_window = (__psa_in_window % {divisor}) * 256 + (__psa_in_byte as u64);"
        ));
        ctx.line(&format!("    if __psa_in_seen >= {width} {{"));
        ctx.line("        if __psa_in_window == __psa_in_key { __psa_in_hit = true; };");
        ctx.line("    };");
        ctx.line("}");
        "__psa_in_hit".to_owned()
    }
}
