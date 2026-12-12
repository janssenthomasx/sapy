//! Single regular-file count for the explicit --bounded-read-count profile.
//! It reuses the existing read-only whole-file API and never requests
//! authority. The host must provide an exact read grant and a brokered
//! read-only descriptor. This code is not a fallback path or a sandbox.
use super::{arg_guard, eerr_at, Ctx, Diagnostic, Program, Stmt, Expr, BinOp};
use super::line_consumer::{count_plan, exit, member, direct, Consumer};
use crate::emit::Emitter;
use crate::ast::SourceAnchor;
use crate::srcmap::{Precision, SegKind};

pub(crate) struct FileCount {
    pub(super) guard: arg_guard::Guard,
    start: Stmt,
    name: String,
    pub(super) limit: i64,
    pub(super) path_limit: i64,
    pub(super) cap: i64,
    pub(super) read_at: SourceAnchor,
    loop_at: SourceAnchor,
}

fn guarded_size(stmt: &Stmt, key: &str, max: i64) -> Option<i64> {
    let (n, Expr::Int(limit)) = arg_guard::comparison(stmt, BinOp::Gt)? else {
        return None;
    };
    (direct(arg_guard::length(n)?, key) && (1..=max).contains(limit)).then_some(*limit)
}

pub(super) fn reader<'a>(path: &str, ascii: &'a Stmt, alnum: &'a Stmt, name_size: &'a Stmt,
    reader: &'a Stmt, size: &'a Stmt, max_data: i64) -> Option<(&'a str, &'a str, i64, i64)> {
    for (test, expected) in [(ascii, "isascii"), (alnum, "isalnum")] {
        if !matches!(arg_guard::negated(test),
            Some(Expr::MethodCall { obj, method, args })
                if obj == path && method == expected && args.is_empty()) { return None; }
    }
    read_limited(path,name_size,reader,size,max_data)
}

// Caller has checked the source-level basename shape. No path lookup or
// ambient authority is added here: this validates only the guarded
// single read, exception and limit source statements.
pub(super) fn read_limited<'a>(path:&str,name_size:&'a Stmt,reader:&'a Stmt,size:&'a Stmt,
    max_data:i64)->Option<(&'a str,&'a str,i64,i64)> {
    let (reader, data, width, limit, _) = named_reader(path,name_size,reader,size,max_data,None)?;
    Some((reader,data,width,limit))
}

// An extra tier exists only if the authored limit and cap+1 read both
// require the very same exact basename. There is no implicit global rise.
fn limits(expr:&Expr,path:&str,literal:Option<&str>)->Option<(i64,Option<i64>)> {
    if let Expr::Int(n)=expr { return Some((*n,None)); }
    let Expr::IfExp { cond,then,els,hoisted_setup:false } = expr else { return None };
    let Expr::Bin {left,op:BinOp::Eq,right,hoisted_setup:false} = cond.as_ref() else { return None };
    let (Expr::Str(name), Expr::Int(large), Expr::Int(base)) =
        (right.as_ref(),then.as_ref(),els.as_ref()) else { return None };
    (direct(left,path) && literal? == name).then_some((*base,Some(*large)))
}
// Only --checked-input's two validated ordinary, single-file actions
// may opt into a larger limit via an explicit, matching read(N+1) and
// len(data) > N guard. No implicit limit is raised. The standalone,
// multi-file and mixed consumers keep their own narrower checks.
pub(super) const SMALL_SINGLE: i64 = 262_144;
const MAX_DECLARED: i64 = 100_000_000;
pub(super) fn single_reader<'a>(
    path: &str, name_size: &'a Stmt, reader: &'a Stmt, size: &'a Stmt,
    literal: Option<&str>, has_quoted: bool,
) -> Option<(&'a str, &'a str, i64, i64, Option<i64>)> {
    // A single declared extent and one exact-name extension compose
    // only when both arms are explicit in both the read and the guard.
    // Standalone quoted spellings keep their existing size contract.
    let maximum = if has_quoted { SMALL_SINGLE } else { MAX_DECLARED };
    let shape = named_reader(path, name_size, reader, size, maximum, literal)?;
    let (_, _, _, ordinary, extended) = shape;
    if ordinary > SMALL_SINGLE && literal.is_some() && extended.is_none() {
        return None;
    }
    Some(shape)
}

fn named_reader<'a>(path:&str,name_size:&'a Stmt,reader:&'a Stmt,size:&'a Stmt,
    max_data:i64,literal:Option<&str>)->Option<(&'a str,&'a str,i64,i64,Option<i64>)> {
    let path_limit = guarded_size(name_size, path, 64)?;
    let Stmt::Try { body, handlers, els: None, finally: None, .. } = reader else { return None };
    let [error] = handlers.as_slice() else { return None };
    if !matches!(error.classes.as_slice(), [name] if name == "OSError") || error.bind.is_some() {
        return None;
    }
    let [failed] = error.body.as_slice() else { return None };
    exit(failed, 2)?;
    let [Stmt::With { items, body, .. }] = body.as_slice() else { return None };
    let [(Expr::Call(callee, args, kw, _), Some(stream))] = items.as_slice() else { return None };
    if !direct(callee, "open") || !kw.is_empty() || !matches!(args.as_slice(),
        [name, Expr::Str(mode)] if direct(name, path) && mode == "rb") { return None; }
    let [Stmt::Assign { name: data, value: Expr::MethodCall { obj, method, args }, .. }] =
        body.as_slice() else { return None };
    let (len, bound) = arg_guard::comparison(size, BinOp::Gt)?;
    if !direct(arg_guard::length(len)?, data) || obj != stream || method != "read" { return None; }
    let [limit] = args.as_slice() else { return None };
    let (cap,extended)=limits(bound,path,literal)?;
    if !(1..=max_data).contains(&cap) { return None; }
    if let Some(limit) = extended {
        if cap < SMALL_SINGLE || limit <= cap || limit > MAX_DECLARED
            || literal?.len() > path_limit as usize {
            return None;
        }
    }
    if limits(limit,path,literal)? != (cap + 1,extended.map(|n|n+1)) { return None; }
    Some((stream.as_str(), data.as_str(), path_limit, cap, extended))
}

pub(super) fn file_tail(body: &[Stmt], guard: arg_guard::Guard) -> Option<FileCount> {
    let [bind, ascii, alnum, name_size, reader, size, tail @ ..] =
        body else { return None };
    let Stmt::Assign { name: path, value, .. } = bind else { return None };
    if !arg_guard::at(value, 3) { return None; }
    let (stream, data, path_limit, cap) = self::reader(path,ascii,alnum,name_size,reader,size,65536)?;
    let [_, Stmt::ForEach { vars, iter, has_direct_continue: false, body, els: None,
                             anchor: loop_at, .. }, _, flag, _] = tail else { return None };
    let [line] = vars.as_slice() else { return None };
    let Stmt::Assign { name: found, .. } = flag else { return None };
    if !matches!(iter, Expr::MethodCall { obj, method, args } if obj == data && method == "split"
        && matches!(args.as_slice(), [Expr::Bytes(value)] if value == b"\n")) { return None; }
    let [Stmt::If { arms, els: None, .. }] = body.as_slice() else { return None };
    let [(test, effects)] = arms.as_slice() else { return None };
    if !member(test, &guard.binding, line) { return None; }
    let Consumer::Count { start, name, limit, .. } =
        count_plan(tail, effects, &guard.binding, line)? else { return None };
    let mut seen = std::collections::HashSet::new();
    for id in [guard.binding.as_str(), path.as_str(), stream, data, line.as_str(), name.as_str(), found.as_str()] {
        if !id.is_ascii() || id.starts_with("__") || !seen.insert(id)
            || matches!(id, "sys" | "len" | "print" | "open" | "SystemExit" | "OSError") {
            return None;
        }
    }
    Some(FileCount { guard, start, name, limit, path_limit, cap,
        read_at: reader.anchor(), loop_at: *loop_at })
}

impl FileCount {
    pub(super) fn resolve(prog: &Program, guard: arg_guard::Guard) -> Result<Self, Diagnostic> {
        file_tail(&prog.top[arg_guard::HEADER..], guard).ok_or_else(|| eerr_at(
            prog.top.get(arg_guard::HEADER).map(Stmt::anchor),
            "--bounded-read-count: expected one alphanumeric filename, guarded binary read and checked LF count"))
    }

    pub(crate) fn lower_guards(&self, prog: &mut Program) {
        // Leave print(count), found = count > 0 and terminal SystemExit.
        prog.top.drain(..arg_guard::HEADER + 8);
    }

    pub(in crate::emit) fn emit(&self, emitter: &mut Emitter, ctx: &mut Ctx) -> Result<(), Diagnostic> {
        let prior = ctx.save_anchor();
        ctx.set_anchor(self.guard.count_at, SegKind::Stmt, Precision::Exact, None);
        ctx.line("if sa_env_argc() != 4 { return 2; };");
        ctx.set_anchor(self.guard.flag_at, SegKind::Stmt, Precision::Exact, None);
        ctx.line("let __psa_input_env = sa_env_args_json();");
        ctx.line("if __psa_input_env == 0 { return 2; };");
        ctx.set_anchor(self.read_at, SegKind::Stmt, Precision::Exact, None);
        ctx.line(&format!("let __psa_observed: i64 = __psa_count_args(__psa_input_env, {}, {}, {}, {}, {});",
            self.guard.expected, self.guard.width, self.path_limit, self.cap, self.limit));
        ctx.line("let __psa_input_closed: i32 = sa_env_buffer_free(__psa_input_env);");
        ctx.line("if __psa_input_closed != 0 { return 2; };");
        ctx.restore_anchor(prior);
        self.emit_count(emitter, ctx)
    }

    pub(super) fn emit_count(&self, emitter: &mut Emitter, ctx: &mut Ctx) -> Result<(), Diagnostic> {
        let prior = ctx.save_anchor();
        ctx.set_anchor(self.read_at, SegKind::Stmt, Precision::Exact, None);
        ctx.line("if __psa_observed < 0 { return 2; };");
        emitter.emit_stmt(ctx, &self.start)?;
        ctx.set_anchor(self.loop_at, SegKind::Stmt, Precision::Exact, None);
        ctx.line(&format!("{} = __psa_observed;", self.name));
        ctx.restore_anchor(prior);
        Ok(())
    }
}

// No argument bytes become generated source text. The packed pattern
// excludes LF and zero; the extra empty item from a trailing LF cannot
// match. Only validated scalar results cross resource boundaries.
pub(super) const FILE_CORE: &str = r#"fn __psa_count_lines(h: u64, key: u64, cap: u64, limit: i64) -> i64 {
    let n = sa_fs_read_buffer_len(h);
    if n > cap { return -1; };
    if n == 0 { return 0; };
    let data = sa_fs_read_buffer_data(h);
    let temp = key;
    let width: u64 = 1;
    let factor: u64 = 1;
    while temp >= 256 {
        temp = temp / 256;
        width = width + 1;
        factor = factor * 256;
    }
    let result: i64 = 0;
    let matched: bool = false;
    let window: u64 = 0;
    let seen: u64 = 0;
    let i: u64 = 0;
    while i < n {
        let byte: i32 = sa_string_code_point_at(data, n, i);
        if byte < 0 { return -1; };
        if byte > 255 { return -1; };
        if byte == 10 {
            matched = false;
            window = 0;
            seen = 0;
        } else if !matched {
            if seen < width { seen = seen + 1; };
            window = (window % factor) * 256 + (byte as u64);
            if seen == width {
                if window == key {
                    if result == limit { return -1; };
                    result = result + 1;
                    matched = true;
                };
            };
        };
        i = i + 1;
    }
    return result;
}

fn __psa_count_regular(child: u64, key: u64, path_width: u64, cap: u64, limit: i64) -> i64 {
    if !sa_json_is_string(child) { return -1; };
    let n = sa_json_string_len(child);
    if n == 0 { return -1; };
    if n > path_width { return -1; };
    let path = sa_json_string_ptr(child);
    let i: u64 = 0;
    while i < n {
        let b: i32 = sa_string_code_point_at(path, n, i);
        if b < 48 { return -1; };
        if b > 122 { return -1; };
        if b > 57 { if b < 65 { return -1; }; };
        if b > 90 { if b < 97 { return -1; }; };
        i = i + 1;
    }
    let h: u64 = 0;
    let loaded: i32 = sa_std_fs_read_file(path, n, cap, &h);
    if loaded != 0 { return -1; };
    if h == 0 { return -1; };
    let answer = __psa_count_lines(h, key, cap, limit);
    let closed: i32 = sa_fs_read_buffer_free(h);
    if closed != 0 { return -1; };
    return answer;
}

"#;

pub(super) const FILE_DOC: &str = r#"fn __psa_count_doc(doc: u64, expected: u64, width: u64, path_width: u64, cap: u64, limit: i64) -> i64 {
    if !sa_json_is_array(doc) { return -1; };
    let count: u64 = 0;
    if sa_json_value_count(doc, &count) != 0 { return -1; };
    if count != 4 { return -1; };
    let option: u64 = __psa_input_at(doc, 1, 8);
    if option != expected { return -1; };
    let key: u64 = __psa_input_at(doc, 2, width);
    if key == 0 { return -1; };
"#;

pub(super) const FILE_CHILD: &str = r#"    let child: u64 = 0;
    if sa_json_array_get(doc, 3, &child) != 0 { return -1; };
    if child == 0 { return -1; };
    let answer = __psa_count_regular(child, key, path_width, cap, limit);
    let released: Result<i32, i32> = sa_json_free(child);
    match released {
        Ok(rc) => { if rc != 0 { answer = -1; }; },
        Err(code) => { answer = -1; },
    };
    return answer;
}

"#;

pub(super) const FILE_ENV: &str = r#"fn __psa_count_args(buf: u64, expected: u64, width: u64, path_width: u64, cap: u64, limit: i64) -> i64 {
    let n: u64 = sa_env_buffer_len(buf);
    if n == 0 { return -1; };
    let bytes = sa_env_buffer_data(buf);
    let doc: u64 = sa_json_parse(bytes, n);
    if doc == 0 { return -1; };
    let answer = __psa_count_doc(doc, expected, width, path_width, cap, limit);
    let released: Result<i32, i32> = sa_json_free(doc);
    match released {
        Ok(rc) => { if rc != 0 { answer = -1; }; },
        Err(code) => { answer = -1; },
    };
    return answer;
}

"#;
