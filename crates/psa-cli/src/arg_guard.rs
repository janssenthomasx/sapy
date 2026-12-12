//! A closed chain of Python checks before an argv-supplied pattern can
//! reach a read. Pure scalar results only: no pointer escapes this module.
use super::{Ctx, Diagnostic, Expr, Program, Stmt, BinOp, eerr_at};
use crate::ast::{SourceAnchor, UnOp};
use crate::srcmap::{Precision, SegKind};

pub(super) struct Guard {
    pub binding: String,
    pub(super) expected: u64,
    pub(super) width: u64,
    pub(super) count_at: SourceAnchor,
    pub(super) flag_at: SourceAnchor,
    pub(super) pattern_at: SourceAnchor,
}

pub(super) const HEADER: usize = 7;

fn is_name(expr: &Expr, expected: &str) -> bool {
    matches!(expr, Expr::Name(name, _) if name == expected)
}
pub(super) fn argv(expr: &Expr) -> bool {
    matches!(expr, Expr::Attr(base, member, _) if is_name(base, "sys") && member == "argv")
}
pub(super) fn at(expr: &Expr, pos: i64) -> bool {
    matches!(expr, Expr::Index(list, idx, _) if argv(list) && matches!(idx.as_ref(), Expr::Int(i) if *i == pos))
}
pub(super) fn length(expr: &Expr) -> Option<&Expr> {
    let Expr::Call(callee, args, named, _) = expr else { return None };
    let [only] = args.as_slice() else { return None };
    (is_name(callee, "len") && named.is_empty()).then_some(only)
}
fn check(stmt: &Stmt) -> Option<&Expr> {
    let Stmt::If { arms, els: None, .. } = stmt else { return None };
    let [(cond, block)] = arms.as_slice() else { return None };
    let [Stmt::Raise { value: Some(Expr::Call(f, args, kw, _)), .. }] = block.as_slice() else {
        return None;
    };
    (is_name(f, "SystemExit") && matches!(args.as_slice(), [Expr::Int(2)]) && kw.is_empty())
        .then_some(cond)
}
pub(super) fn comparison(stmt: &Stmt, op: BinOp) -> Option<(&Expr, &Expr)> {
    let Expr::Bin { left, op: cmp, right, hoisted_setup: false } = check(stmt)? else {
        return None;
    };
    (*cmp == op).then_some((left, right))
}
pub(super) fn negated(stmt: &Stmt) -> Option<&Expr> {
    let Expr::Unary(UnOp::Not, expr) = check(stmt)? else { return None };
    Some(expr)
}

pub(super) fn parse(prog: &Program, profile: &str, arity: i64) -> Result<Guard, Diagnostic> {
    let error = |i: usize, why: &str| eerr_at(prog.top.get(i).map(Stmt::anchor),
        &format!("{profile}: {why}"));
    let Some([count, flag, ..]) =
        prog.top.get(..HEADER) else {
        return Err(error(0, "expected argument guards before reading stdin"));
    };
    if !matches!(comparison(count, BinOp::NotEq), Some((n, Expr::Int(k)))
        if *k == arity && length(n).is_some_and(argv))
    {
        return Err(error(0, &format!("expected len(sys.argv) != {arity} with SystemExit(2)")));
    }
    let Some((option, Expr::Str(literal))) = comparison(flag, BinOp::NotEq) else {
        return Err(error(1, "expected a literal sys.argv[1] guard with SystemExit(2)"));
    };
    if !at(option, 1) || !(1..=8).contains(&literal.len())
        || !literal.bytes().all(|b| (32..=126).contains(&b))
    {
        return Err(error(1, "the first operand must be compared to 1..8 printable ASCII bytes"));
    }
    pattern_guard(prog, profile, literal)
}

pub(super) fn pattern_guard(prog: &Program, profile: &str, literal: &str) -> Result<Guard, Diagnostic> {
    let error = |i: usize, why: &str| eerr_at(prog.top.get(i).map(Stmt::anchor),
        &format!("{profile}: {why}"));
    let Some([count, flag, pattern, nonempty, ascii, printable, size]) =
        prog.top.get(..HEADER) else {
        return Err(error(0, "expected argument guards before reading stdin"));
    };
    let Stmt::Assign { name, value, .. } = pattern else {
        return Err(error(2, "expected a direct binding from sys.argv[2]"));
    };
    if !at(value, 2) || name.starts_with("__")
        || matches!(name.as_str(), "len" | "print" | "sys" | "SystemExit")
    {
        return Err(error(2, "expected a fresh pattern name from sys.argv[2]"));
    }
    if !negated(nonempty).is_some_and(|v| is_name(v, name)) {
        return Err(error(3, "missing rejection of the empty pattern"));
    }
    for (i, test, method) in [(4, ascii, "isascii"), (5, printable, "isprintable")] {
        if !matches!(negated(test), Some(Expr::MethodCall { obj, method: m, args })
            if obj == name && m == method && args.is_empty())
        {
            return Err(error(i, &format!("missing rejection via not {name}.{method}()")));
        }
    }
    let Some((n, Expr::Int(limit))) = comparison(size, BinOp::Gt) else {
        return Err(error(6, "a literal upper bound on len(pattern) is required"));
    };
    if !(1..=8).contains(limit) || !length(n).is_some_and(|v| is_name(v, name)) {
        return Err(error(6, "pattern length guard must use the binding and a limit of 1..8"));
    }
    Ok(Guard {
        binding: name.clone(),
        expected: literal.bytes().fold(0u64, |k, b| k * 256 + u64::from(b)),
        width: *limit as u64,
        count_at: count.anchor(),
        flag_at: flag.anchor(),
        pattern_at: pattern.anchor(),
    })
}

impl Guard {
    pub fn emit(&self, ctx: &mut Ctx) {
        let saved = ctx.save_anchor();
        ctx.set_anchor(self.count_at, SegKind::Stmt, Precision::Exact, None);
        ctx.line("let __psa_arg_count: u64 = sa_env_argc();");
        ctx.line("if __psa_arg_count != 3 { return 2; };");
        ctx.set_anchor(self.flag_at, SegKind::Stmt, Precision::Exact, None);
        ctx.line("let __psa_arg_buf: u64 = sa_env_args_json();");
        ctx.line("if __psa_arg_buf == 0 { return 2; };");
        ctx.line(&format!("let __psa_in_key: u64 = __psa_input_args(__psa_arg_buf, {}, {});",
            self.expected, self.width));
        ctx.line("let __psa_arg_closed: i32 = sa_env_buffer_free(__psa_arg_buf);");
        ctx.line("if __psa_arg_closed != 0 { return 2; };");
        ctx.set_anchor(self.pattern_at, SegKind::Stmt, Precision::Exact, None);
        ctx.line("if __psa_in_key == 0 { return 2; };");
        Self::emit_scale(ctx);
        ctx.restore_anchor(saved);
    }

    pub(super) fn emit_scale(ctx: &mut Ctx) {
        ctx.line("let __psa_arg_tmp: u64 = __psa_in_key;");
        ctx.line("let __psa_in_width: u64 = 1;");
        ctx.line("let __psa_in_factor: u64 = 1;");
        ctx.line("while __psa_arg_tmp >= 256 {");
        ctx.line("    __psa_arg_tmp = __psa_arg_tmp / 256;");
        ctx.line("    __psa_in_width = __psa_in_width + 1;");
        ctx.line("    __psa_in_factor = __psa_in_factor * 256;");
        ctx.line("}");
    }
}

// The actual arguments are never spliced into source text. Checked bytes
// stay borrowed while their child is live. A packed value is exact because
// no admitted octet can be zero, and at most eight octets are admitted.
// A zero return is invalid. Each successful acquisition is paired with
// exactly one release, including malformed-input paths.
pub(super) const COMMON: &str = r#"@import "sa_std/os/env.sai"
@import "sa_std/encoding/json.sai"
@import "sa_std/encoding/json.sla"
@import "sa_std/string/string/string.sai"
@import "sa_std/core/result/result.sa"

fn __psa_input_octets(child: u64, limit: u64) -> u64 {
    if !sa_json_is_string(child) { return 0; };
    let n: u64 = sa_json_string_len(child);
    if n == 0 { return 0; };
    if n > limit { return 0; };
    let data = sa_json_string_ptr(child);
    let i: u64 = 0;
    let key: u64 = 0;
    while i < n {
        let byte: i32 = sa_string_code_point_at(data, n, i);
        if byte < 32 { return 0; };
        if byte > 126 { return 0; };
        key = key * 256 + (byte as u64);
        i = i + 1;
    }
    return key;
}

fn __psa_input_at(doc: u64, index: u64, limit: u64) -> u64 {
    let child: u64 = 0;
    let got: i32 = sa_json_array_get(doc, index, &child);
    if got != 0 { return 0; };
    if child == 0 { return 0; };
    let packed: u64 = __psa_input_octets(child, limit);
    let released: Result<i32, i32> = sa_json_free(child);
    match released {
        Ok(rc) => { if rc != 0 { packed = 0; }; },
        Err(code) => { packed = 0; },
    };
    return packed;
}

"#;

pub(super) const STDIN: &str = r#"fn __psa_input_doc(doc: u64, expected: u64, limit: u64) -> u64 {
    if !sa_json_is_array(doc) { return 0; };
    let count: u64 = 0;
    let counted: i32 = sa_json_value_count(doc, &count);
    if counted != 0 { return 0; };
    if count != 3 { return 0; };
    let option: u64 = __psa_input_at(doc, 1, 8);
    if option != expected { return 0; };
    return __psa_input_at(doc, 2, limit);
}

fn __psa_input_args(buf: u64, expected: u64, limit: u64) -> u64 {
    let n: u64 = sa_env_buffer_len(buf);
    if n == 0 { return 0; };
    let bytes = sa_env_buffer_data(buf);
    let doc: u64 = sa_json_parse(bytes, n);
    if doc == 0 { return 0; };
    let packed: u64 = __psa_input_doc(doc, expected, limit);
    let released: Result<i32, i32> = sa_json_free(doc);
    match released {
        Ok(rc) => { if rc != 0 { packed = 0; }; },
        Err(code) => { packed = 0; },
    };
    return packed;
}

"#;
