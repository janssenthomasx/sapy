//! An opt-in, closed loop fusion. Python iterates **complete** binary lines.
//! A match can be latched on an earlier byte but must not cause a print or
//! return until LF, or until EOF terminates the final unterminated line.
//! Only a nonempty printable ASCII argument is admitted, so LF can never
//! occur in the needle. This is not a general bytes, file or regex API.
use super::{arg_guard, eerr_at, Ctx, Diagnostic, Program, Stmt, Expr, BinOp};
use crate::ast::SourceAnchor;
use crate::emit::Emitter;
use crate::srcmap::{Precision, SegKind};

pub(crate) struct Lines {
    check: arg_guard::Guard,
    loop_at: SourceAnchor,
    condition_at: SourceAnchor,
    consumer: Consumer,
}

fn stream(expr: &Expr) -> bool {
    let Expr::Attr(stdin, member, _) = expr else { return false };
    if member != "buffer" { return false; }
    matches!(stdin.as_ref(), Expr::Attr(obj, attr, _)
        if attr == "stdin" && matches!(obj.as_ref(), Expr::Name(n, _) if n == "sys"))
}

pub(super) fn member(expr: &Expr, pattern: &str, line: &str) -> bool {
    matches!(expr, Expr::Bin { left, op: BinOp::In, right, hoisted_setup: false }
        if matches!(left.as_ref(), Expr::MethodCall { obj, method, args }
            if obj == pattern && method == "encode"
            && matches!(args.as_slice(), [Expr::Str(encoding)] if encoding == "ascii"))
        && matches!(right.as_ref(), Expr::Name(n, _) if n == line))
}

pub(super) fn exit(stmt: &Stmt, expected: i64) -> Option<Stmt> {
    let Stmt::Raise { value: Some(Expr::Call(f, args, kw, _)), line, anchor } = stmt else {
        return None;
    };
    if !matches!(f.as_ref(), Expr::Name(n, _) if n == "SystemExit")
        || !kw.is_empty() || !matches!(args.as_slice(), [Expr::Int(k)] if *k == expected)
    {
        return None;
    }
    Some(Stmt::Return { value: Some(args[0].clone()), line: *line, anchor: *anchor })
}

fn print_literal(stmt: &Stmt) -> bool {
    matches!(stmt, Stmt::ExprStmt { value: Expr::Call(f, args, kw, _), .. }
        if matches!(f.as_ref(), Expr::Name(n, _) if n == "print")
        && kw.is_empty() && matches!(args.as_slice(), [Expr::Str(s)]
            if s.len() <= 128 && s.bytes().all(|b| (32..=126).contains(&b) && !b"{}".contains(&b))))
}

/// The first-hit arm stops only on a complete matching line. The counting
/// arm consumes through EOF, adding once per matching line. Its source-level
/// overflow check is mandatory: this is not arbitrary-precision Python.
pub(super) enum Consumer {
    List { output: Stmt, on_match: Stmt },
    Count { start: Stmt, ceiling: Stmt, step: Stmt, name: String, limit: i64 },
}

pub(super) fn direct(e: &Expr, binding: &str) -> bool {
    matches!(e, Expr::Name(n, _) if n == binding)
}

fn counter_name(name: &str, pattern: &str, line: &str) -> bool {
    !name.starts_with("__") && name.is_ascii()
        && !matches!(name, "sys" | "SystemExit" | "len" | "print")
        && name != pattern && name != line && crate::emit::sanitize_ident(name) == name
}

pub(super) fn count_plan(tail: &[Stmt], effects: &[Stmt], pattern: &str, line: &str) -> Option<Consumer> {
    let [start, _, output, flag, end] = tail else { return None };
    let Stmt::Assign { name, value: Expr::Int(0), .. } = start else { return None };
    if !counter_name(name, pattern, line) { return None; }
    let [check, step] = effects else { return None };
    let Stmt::If { arms, els: None, .. } = check else { return None };
    let [(Expr::Bin { left, op: BinOp::Eq, right, hoisted_setup: false }, block)] = arms.as_slice()
        else { return None };
    let Expr::Int(limit @ 1..=i64::MAX) = right.as_ref() else { return None };
    if !direct(left, name) { return None; }
    let [stop] = block.as_slice() else { return None };
    let status = exit(stop, 2)?;
    let mut ceiling = check.clone();
    let Stmt::If { arms, .. } = &mut ceiling else { return None };
    arms[0].1[0] = status;
    let Stmt::Assign { name: dest, value: Expr::Bin {
        left, op: BinOp::Add, right, hoisted_setup: false }, .. } = step else { return None };
    if dest != name || !direct(left, name) || !matches!(right.as_ref(), Expr::Int(1)) {
        return None;
    }
    if !matches!(output, Stmt::ExprStmt { value: Expr::Call(f, args, kw, _), .. }
        if direct(f, "print") && kw.is_empty()
        && matches!(args.as_slice(), [arg] if direct(arg, name))) {
        return None;
    }
    let Stmt::Assign { name: found, value: Expr::Bin {
        left, op: BinOp::Gt, right, hoisted_setup: false }, .. } = flag else { return None };
    if !counter_name(found, pattern, line) || found == name || !direct(left, name)
        || !matches!(right.as_ref(), Expr::Int(0)) {
        return None;
    }
    let Stmt::Raise { value: Some(Expr::Call(f, args, kw, _)), .. } = end else { return None };
    let [Expr::IfExp { cond, then, els, hoisted_setup: false }] = args.as_slice() else { return None };
    if !direct(f, "SystemExit") || !kw.is_empty() || !direct(cond, found)
        || !matches!(then.as_ref(), Expr::Int(0)) || !matches!(els.as_ref(), Expr::Int(1)) {
        return None;
    }
    Some(Consumer::Count {
        start: start.clone(), ceiling, step: step.clone(), name: name.clone(), limit: *limit,
    })
}

impl Lines {
    pub(crate) fn array_input(&self) -> bool {
        matches!(&self.consumer, Consumer::Count { limit: 1024.., .. })
    }

    pub(super) fn resolve(prog: &Program, check: arg_guard::Guard) -> Result<Self, Diagnostic> {
        Self::resolve_tail(&prog.top[arg_guard::HEADER..], check)
    }

    pub(super) fn count_ceiling(&self) -> Option<i64> {
        if let Consumer::Count { limit, .. } = self.consumer { Some(limit) } else { None }
    }

    pub(super) fn is_count(&self) -> bool {
        matches!(&self.consumer, Consumer::Count { .. })
    }

    pub(super) fn resolve_tail(rest: &[Stmt], check: arg_guard::Guard) -> Result<Self, Diagnostic> {
        let refuse = |at, why: &str| eerr_at(at, &format!("--stream-argv-stdin: {why}"));
        let (stmt, counting) = match rest {
            [stmt, _] => (stmt, false),
            [_, stmt, _, _, _] => (stmt, true),
            _ => return Err(refuse(rest.first().map(Stmt::anchor), "expected a single listing or counting loop")),
        };
        let Stmt::ForEach { vars, iter, has_direct_continue: false, body, els: None,
                            anchor: loop_at, .. } = stmt else {
            return Err(refuse(Some(stmt.anchor()), "expected one binary-line loop"));
        };
        let [line] = vars.as_slice() else {
            return Err(refuse(Some(*loop_at), "expected one line binding"));
        };
        if !stream(iter) || *line == check.binding || line.starts_with("__")
            || matches!(line.as_str(), "len" | "sys" | "print" | "SystemExit")
        {
            return Err(refuse(Some(*loop_at), "expected a fresh binding over sys.stdin.buffer"));
        }
        let [Stmt::If { arms, els: None, anchor: condition_at, .. }] = body.as_slice() else {
            return Err(refuse(Some(*loop_at), "expected one membership test in the loop"));
        };
        let [(condition, effects)] = arms.as_slice() else {
            return Err(refuse(Some(*condition_at), "expected a single if arm"));
        };
        if !member(condition, &check.binding, line) {
            return Err(refuse(Some(*condition_at), "expected checked_pattern.encode('ascii') in line"));
        }
        let consumer = if counting {
            count_plan(rest, effects, &check.binding, line).ok_or_else(||
                refuse(Some(*condition_at),
                    "expected a zero counter, positive literal ceiling with SystemExit(2), unit increment, print and checked 0/1 status"))?
        } else {
            if exit(&rest[1], 1).is_none() {
                return Err(refuse(Some(rest[1].anchor()), "normal exhaustion must exit with status 1"));
            }
            let [output, hit] = effects.as_slice() else {
                return Err(refuse(Some(*condition_at), "expected a literal print and SystemExit(0)"));
            };
            if !print_literal(output) {
                return Err(refuse(Some(output.anchor()), "expected a direct printable ASCII literal"));
            }
            let on_match = exit(hit, 0).ok_or_else(||
                refuse(Some(hit.anchor()), "first matching line must exit with status 0"))?;
            Consumer::List { output: output.clone(), on_match }
        };
        Ok(Self { check, loop_at: *loop_at, condition_at: *condition_at, consumer })
    }

    pub(super) fn folded_count(rest: &[Stmt], check: arg_guard::Guard, alias: &str) -> Option<Self> {
        let [_, Stmt::ForEach { vars, iter, has_direct_continue: false, body, els: None,
                                 anchor: loop_at, .. }, _, _, _] = rest else { return None };
        let [line] = vars.as_slice() else { return None };
        if !stream(iter) || *line == check.binding || line == alias || line.starts_with("__")
            || matches!(line.as_str(), "len" | "sys" | "print" | "SystemExit") { return None; }
        let [Stmt::If { arms, els: None, anchor: condition_at, .. }] = body.as_slice() else { return None };
        let [(Expr::Bin { left, op: BinOp::In, right, hoisted_setup: false }, effects)] = arms.as_slice()
            else { return None };
        if !matches!(left.as_ref(), Expr::MethodCall { obj, method, args }
            if obj == alias && method == "encode"
            && matches!(args.as_slice(), [Expr::Str(encoding)] if encoding == "ascii"))
            || !matches!(right.as_ref(), Expr::MethodCall { obj, method, args }
                if obj == line && method == "lower" && args.is_empty()) { return None; }
        let consumer = count_plan(rest, effects, alias, line)?;
        Some(Self { check, loop_at: *loop_at, condition_at: *condition_at, consumer })
    }

    /// The plan owns the argument guards, optional initialization and loop.
    /// Printing the final count and exhaustion status follow normal lowering.
    pub(crate) fn lower_guards(&self, prog: &mut Program) {
        let extra = if matches!(self.consumer, Consumer::Count { .. }) { 2 } else { 1 };
        prog.top.drain(..arg_guard::HEADER + extra);
    }

    pub(in crate::emit) fn emit(&self, emitter: &mut Emitter, ctx: &mut Ctx) -> Result<(), Diagnostic> {
        self.check.emit(ctx);
        self.emit_stream(emitter, ctx)
    }

    pub(super) fn emit_stream(&self, emitter: &mut Emitter, ctx: &mut Ctx) -> Result<(), Diagnostic> {
        self.emit_scan(emitter,ctx,false,false)
    }
    pub(super) fn emit_scan(&self, emitter: &mut Emitter, ctx: &mut Ctx, fold: bool, wide: bool) -> Result<(), Diagnostic> {
        let saved = ctx.save_anchor();
        let boundary = if let Consumer::Count { start, .. } = &self.consumer {
            emitter.emit_stmt(ctx, start)?;
            COUNT_BOUNDARY
        } else {
            LIST_BOUNDARY
        };
        ctx.set_anchor(self.loop_at, SegKind::Stmt, Precision::Exact, None);
        match &self.consumer {
            Consumer::Count { name, limit, .. } if *limit >= 1024 => read_chunks(ctx, name, *limit),
            _ => for line in READ.lines() { ctx.line(line); },
        }
        for line in boundary.lines() { ctx.line(line); }
        if fold {
            ctx.line("        if __psa_fold {");
            ctx.line("            if __psa_line_byte >= 65 {");
            ctx.line("                if __psa_line_byte <= 90 { __psa_line_byte = __psa_line_byte + 32; };");
            ctx.line("            };");
            ctx.line("        };");
        }
        let search = if wide { super::choose_input::wide_words::SEARCH } else { SEARCH };
        for line in search.lines() { ctx.line(line); }
        ctx.set_anchor(self.condition_at, SegKind::Stmt, Precision::Exact, None);
        match &self.consumer {
            Consumer::List { output, on_match } => {
                ctx.line("}");
                ctx.line("if __psa_line_hit {");
                ctx.indent += 1;
                emitter.emit_stmt(ctx, output)?;
                emitter.emit_stmt(ctx, on_match)?;
                ctx.indent -= 1;
                ctx.line("};");
            }
            Consumer::Count { ceiling, step, .. } => {
                ctx.line("    if __psa_line_done {");
                ctx.line("        if __psa_line_hit {");
                ctx.indent += 3;
                emitter.emit_stmt(ctx, ceiling)?;
                emitter.emit_stmt(ctx, step)?;
                ctx.indent -= 3;
                ctx.line("        };");
                ctx.line("        __psa_line_hit = false;");
                ctx.line("        __psa_line_seen = 0;");
                ctx.line("        __psa_line_window = 0;");
                ctx.line("    };");
                ctx.line("}");
            }
        }
        ctx.restore_anchor(saved);
        Ok(())
    }
}

// The only borrowed handle is stdin. All argument resources were released
// before this block. One u8, cap=1, no extra read after line termination.
// 'seen' saturates at the pattern width (at most 8). 'factor' is 256^(w-1),
// so the suffix multiply-add fits u64 even for an arbitrarily long line.
const READ: &str = r#"let __psa_line_hit: bool = false;
let __psa_line_h = sla_io_stdin();
let __psa_line_byte: u8 = 0;
let __psa_line_n: u64 = 0;
let __psa_line_seen: u64 = 0;
let __psa_line_window: u64 = 0;
let __psa_line_more: bool = true;
while __psa_line_more {
    __psa_line_n = 0;
    let __psa_line_rc = sla_io_read(__psa_line_h, &__psa_line_byte, 1, &__psa_line_n);
    if __psa_line_rc != 0 { return 2; };
    if __psa_line_n > 1 { return 2; };
"#;

const COUNT_BOUNDARY: &str = r#"    let __psa_line_done: bool = false;
    if __psa_line_n == 0 {
        __psa_line_done = true;
        __psa_line_more = false;
    } else if __psa_line_byte == 10 {
        __psa_line_done = true;
    } else if !__psa_line_hit {
"#;

const LIST_BOUNDARY: &str = r#"    if __psa_line_n == 0 {
        __psa_line_more = false;
    } else if __psa_line_byte == 10 {
        if __psa_line_hit {
            __psa_line_more = false;
        } else {
            __psa_line_seen = 0;
            __psa_line_window = 0;
        };
    } else if !__psa_line_hit {
"#;

const SEARCH: &str = r#"        if __psa_line_seen < __psa_in_width { __psa_line_seen = __psa_line_seen + 1; };
        __psa_line_window = (__psa_line_window % __psa_in_factor) * 256 + (__psa_line_byte as u64);
        if __psa_line_seen == __psa_in_width {
            if __psa_line_window == __psa_in_key { __psa_line_hit = true; };
        };
    };
"#;

/// For an exhaustive count the next 1024 bytes cannot finish more than
/// 1024 lines, even when the previous block ended mid-line. A lower source
/// ceiling, or any potential early return, keeps reads to one byte. This
/// preserves the exact tail after an overflow or first-hit return.
/// The official sa_io_read borrows the same stdin as sla_io_read. Reuse
/// the array/cap idiom of PSA's ordinary generated file reader; no extra
/// descriptor and no copy into a temporary addressed scalar.
fn read_chunks(ctx: &mut Ctx, name: &str, ceiling: i64) {
    debug_assert!(ceiling >= 1024);
    for line in CHUNK_START.lines() { ctx.line(line); }
    // The parser proved an ordinary ASCII, unreplaced identifier and
    // a positive i64 ceiling; no command-line byte enters source text.
    ctx.line(&format!("        if {name} > {} {{ __psa_chunk_cap = 1; }};", ceiling - 1024));
    for line in CHUNK_NEXT.lines() { ctx.line(line); }
}

const CHUNK_START: &str = r#"let __psa_line_hit: bool = false;
let __psa_line_h = sla_io_stdin();
let __psa_line_n: u64 = 0;
let __psa_chunk = [0u8; 1024];
let __psa_chunk_at: u64 = 0;
let __psa_line_seen: u64 = 0;
let __psa_line_window: u64 = 0;
let __psa_line_more: bool = true;
while __psa_line_more {
    if __psa_chunk_at == __psa_line_n {
        let __psa_chunk_cap: u64 = 1024;
"#;
const CHUNK_NEXT: &str = r#"        __psa_chunk_at = 0;
        __psa_line_n = 0;
        let __psa_chunk_rc = sa_io_read(__psa_line_h, PTR_BYTE_ADD(&__psa_chunk, 0), __psa_chunk_cap, &__psa_line_n);
        if __psa_chunk_rc != 0 { return 2; };
        if __psa_line_n > __psa_chunk_cap { return 2; };
    };
    let __psa_line_byte: u8 = 0;
    if __psa_chunk_at < __psa_line_n {
        __psa_line_byte = __psa_chunk[__psa_chunk_at as i64];
        __psa_chunk_at = __psa_chunk_at + 1;
    };
"#;
