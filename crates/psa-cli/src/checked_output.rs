//! Source-proved byte-line output. Before producing any output the caller
//! reads at most N+1 bytes and rejects excess input, non-ASCII or NUL.
//! The newline added by print is required even after an unterminated line.
use super::{arg_guard, direct, problem, Ctx, Expr, Stmt, BinOp, Problem, SegKind, Precision, SourceAnchor};
use super::super::line_consumer::member;

pub(super) struct Output {
    pub(super) numbered: u64,
    marker: u64,
    cap: i64,
    at: SourceAnchor,
    positional_at: SourceAnchor,
}

fn equal_slot(expr: &Expr, index: i64) -> Option<u64> {
    let Expr::Bin { left, op: BinOp::Eq, right, hoisted_setup: false } = expr else { return None };
    let Expr::Str(s) = right.as_ref() else { return None };
    if !arg_guard::at(left, index) || !(1..=8).contains(&s.len())
        || !s.bytes().all(|b| (32..=126).contains(&b)) { return None; }
    Some(s.bytes().fold(0u64, |key, b| key * 256 + u64::from(b)))
}

pub(super) fn assignment(stmt: &Stmt) -> Option<(&str, &Expr)> {
    if let Stmt::Assign { name, value, .. } = stmt { Some((name, value)) } else { None }
}
pub(super) fn bool_bind(stmt: &Stmt, id: &str, expected: bool) -> bool {
    matches!(assignment(stmt), Some((n, Expr::Bool(v))) if n == id && *v == expected)
}
pub(super) fn method(expr: &Expr, id: &str, method_name: &str) -> bool {
    matches!(expr, Expr::MethodCall { obj, method, args } if obj == id && method == method_name && args.is_empty())
}
pub(super) fn bound(stmt: &Stmt, id: &str) -> Option<i64> {
    let (n, Expr::Int(k)) = arg_guard::comparison(stmt, BinOp::Gt)? else { return None };
    direct(arg_guard::length(n)?, id).then_some(*k)
}
pub(super) fn read_size(expr: &Expr) -> Option<i64> {
    let Expr::Call(f, args, kw, _) = expr else { return None };
    let [Expr::Int(n)] = args.as_slice() else { return None };
    let mut key = f.as_ref();
    for part in ["read", "buffer", "stdin"] {
        let Expr::Attr(prev, member, _) = key else { return None };
        if member != part { return None; }
        key = prev;
    }
    (kw.is_empty() && direct(key, "sys")).then_some(*n)
}

pub(super) fn printed(stmt: &Stmt) -> Option<&Expr> {
    let Stmt::ExprStmt { value: Expr::Call(callee, args, kw, _), .. } = stmt else { return None };
    let [only] = args.as_slice() else { return None };
    (kw.is_empty() && direct(callee, "print")).then_some(only)
}
pub(super) fn add(expr: &Expr) -> Option<(&Expr, &Expr)> {
    let Expr::Bin { left, op: BinOp::Add, right, hoisted_setup: false } = expr else { return None };
    Some((left, right))
}
pub(super) fn decoded(expr: &Expr, row: &str) -> bool {
    matches!(expr, Expr::MethodCall { obj, method, args } if obj == row && method == "decode"
        && matches!(args.as_slice(), [Expr::Str(codec)] if codec == "ascii"))
}
pub(super) fn position_output(stmt: &Stmt, row: &str, index: &str) -> Option<()> {
    let (prefix, line) = add(printed(stmt)?)?;
    let (Expr::Call(f, args, kw, _), Expr::Str(sep)) = add(prefix)? else { return None };
    (direct(f, "str") && kw.is_empty() && matches!(args.as_slice(), [i] if direct(i, index))
        && sep == ":" && decoded(line, row)).then_some(())
}
pub(super) fn output_status(stmt: &Stmt, matched: &str) -> bool {
    let Stmt::Raise { value: Some(Expr::Call(f, args, kw, _)), .. } = stmt else { return false };
    matches!(args.as_slice(), [Expr::IfExp { cond, then, els, hoisted_setup: false }]
        if direct(f, "SystemExit") && kw.is_empty() && direct(cond, matched)
        && matches!(then.as_ref(), Expr::Int(0)) && matches!(els.as_ref(), Expr::Int(1)))
}

pub(super) fn parse(body: &[Stmt], pattern: &str) -> Option<(Output, Problem)> {
    let [choice, rest @ ..] = body else { return None };
    let Stmt::If { arms, els: Some(bad), .. } = choice else { return None };
    let [(number_flag, number_body), (marker_slot, marker_body)] = arms.as_slice() else { return None };
    let numbered = equal_slot(number_flag, 1)?;
    let marker = equal_slot(marker_slot, 2)?;
    let [name, numbered_true] = number_body.as_slice() else { return None };
    let (term, value) = assignment(name)?;
    let (mode, Expr::Bool(true)) = assignment(numbered_true)? else { return None };
    if !direct(value, pattern) { return None; }
    let [pos, valid, printable, width, check, numbered_false] = marker_body.as_slice() else { return None };
    let (pos_var, pos_value) = assignment(pos)?;
    if pos_var != term || !arg_guard::at(pos_value, 1)
       || !method(arg_guard::negated(valid)?, term, "isascii")
       || !method(arg_guard::negated(printable)?, term, "isprintable")
       || bound(width, term)? != 8 || !bool_bind(numbered_false, mode, false) { return None; }
    let Stmt::If { arms, els: None, .. } = check else { return None };
    let [(Expr::MethodCall { obj, method: prefix, args }, messages)] = arms.as_slice() else { return None };
    let unsupported = problem(bad)?;
    if obj != term || prefix != "startswith" || !matches!(args.as_slice(), [Expr::Str(p)] if p == "-")
        || problem(messages)?.message != unsupported.message { return None; }

    let cap = checked_body(rest,pattern,term,mode)?;
    Some((Output { numbered, marker, cap, at: choice.anchor(), positional_at: pos.anchor() }, unsupported))
}

pub(super) fn checked_body(tail:&[Stmt], pattern:&str, term:&str, mode:&str) -> Option<i64> {
    let [read, cap, ascii, nul, counter, state, scan, stop] = tail else { return None };
    let (bytes, stream) = assignment(read)?;
    let cap = bound(cap, bytes)?;
    if !(1..=65536).contains(&cap) || read_size(stream)? != cap + 1
        || !method(arg_guard::negated(ascii)?, bytes, "isascii") { return None; }
    let (Expr::Bytes(v), data) = arg_guard::comparison(nul, BinOp::In)? else { return None };
    if v.as_slice() != [0] || !direct(data, bytes) { return None; }
    let (index, Expr::Int(0)) = assignment(counter)? else { return None };
    let (matched, Expr::Bool(false)) = assignment(state)? else { return None };
    if !output_status(stop, matched) { return None; }
    let Stmt::ForEach { vars, iter, body, has_direct_continue: false, els: None, .. } = scan else { return None };
    let [row] = vars.as_slice() else { return None };
    if !matches!(iter, Expr::MethodCall { obj, method, args } if obj == bytes && method == "split"
        && matches!(args.as_slice(), [Expr::Bytes(s)] if s == b"\n")) { return None; }
    let mut names = std::collections::HashSet::new();
    for n in [pattern, term, mode, bytes, index, matched, row.as_str()] {
        if n.starts_with("__") || !n.is_ascii() || !names.insert(n)
            || matches!(n, "sys" | "len" | "str" | "print" | "SystemExit" | "open" | "OSError") { return None; }
    }
    let [step, Stmt::If { arms, els: None, .. }] = body.as_slice() else { return None };
    let (dest, plus) = assignment(step)?;
    let (left, Expr::Int(1)) = add(plus)? else { return None };
    if dest != index || !direct(left, index) { return None; }
    let [(test, effects)] = arms.as_slice() else { return None };
    if !member(test, term, row) { return None; }
    let [Stmt::If { arms, els: Some(plain), .. }, update] = effects.as_slice() else { return None };
    let [(branch, numbered_action)] = arms.as_slice() else { return None };
    let [a] = plain.as_slice() else { return None };
    let [b] = numbered_action.as_slice() else { return None };
    position_output(b, row, index)?;
    if !decoded(printed(a)?, row) || !direct(branch, mode) || !bool_bind(update, matched, true) { return None; }
    Some(cap)
}

impl Output {
    pub(super) fn emit(&self, ctx: &mut Ctx) {
        let saved = ctx.save_anchor();
        ctx.set_anchor(self.at, SegKind::Stmt, Precision::Exact, None);
        ctx.line(&format!("if __psa_selector == {} {{", self.numbered));
        ctx.line(&format!("    return __psa_line_output(__psa_in_key, true, {});", self.cap));
        ctx.line("};");
        ctx.set_anchor(self.positional_at, SegKind::Stmt, Precision::Exact, None);
        ctx.line(&format!("if __psa_in_key == {} {{", self.marker));
        ctx.line("    if __psa_selector == 0 { return 2; };");
        ctx.line("    let __psa_leading = __psa_selector;");
        ctx.line("    while __psa_leading >= 256 { __psa_leading = __psa_leading / 256; }");
        ctx.line("    if __psa_leading != 45 {");
        ctx.line(&format!("        return __psa_line_output(__psa_selector, false, {});", self.cap));
        ctx.line("    };");
        ctx.line("};");
        ctx.restore_anchor(saved);
    }
}

// Caller has proved the source's explicit bound; recheck at the only
// low-level boundary. Each slice is contained in its owning array. No
// pointer escapes. The allocated cap+1 entry at data[n] receives the LF
// required by print for the last unterminated line. Decimal digits and
// the colon share one checked 32-byte array. No per-line array allocation.
// Share the proven input, matching, and text-write fragments. The two source shapes differ in the NUL branch and optional line-number prefix.
macro_rules! checked_capture { () => { r#"    let n: u64 = 0;
    let eof: bool = false;
    let got: u64 = 0;
    while !eof {
        if n > cap { return 2; };
        let room: u64 = cap + 1 - n;
        got = 0;
        let status: i32 = sa_io_read(h, PTR_BYTE_ADD(&data, n), room, &got);
        if status != 0 { return 2; };
        if got > room { return 2; };
        if got == 0 { eof = true; };
        n = n + got;
    }
    let k: u64 = 0;
    while k < n {
        let value = data[k as i64];
"# }; }
pub(super) const CAPTURE: &str = checked_capture!();
macro_rules! checked_scale { () => { r#"        if value > 127 { return 2; };
        k = k + 1;
    }
    if n > cap { return 2; };
    data[n as i64] = 10;
    let temp = key;
    let width: u64 = 1;
    let factor: u64 = 1;
    while temp >= 256 {
        temp = temp / 256;
        width = width + 1;
        factor = factor * 256;
    }
    let out_handle = sla_io_stdout();
"# }; }
pub(super) const SCALE: &str = checked_scale!();
macro_rules! checked_begin_line { () => { r#"    let i: u64 = 0;
    let start: u64 = 0;
    let seen: u64 = 0;
    let window: u64 = 0;
    let number: i64 = 1;
    let hit: bool = false;
    let found: bool = false;
    while i <= n {
        let current = data[i as i64];
        if current == 10 {
            if hit {
                if start >= i { return 2; };
                if i > n { return 2; };
"# }; }
pub(super) const BEGIN_LINE: &str = checked_begin_line!();
macro_rules! checked_write_line { () => { r#"                if sla_io_write_all(out_handle, PTR_BYTE_ADD(&data, start), i - start + 1) != 0 { return 2; };
                found = true;
            };
            hit = false;
            seen = 0;
            window = 0;
            start = i + 1;
            number = number + 1;
        } else if !hit {
            if seen < width { seen = seen + 1; };
            window = (window % factor) * 256 + (current as u64);
            if seen == width { if window == key { hit = true; }; };
        };
        i = i + 1;
    }
    if found { return 0; };
    return 1;
}

"# }; }
pub(super) const WRITE_LINE: &str = checked_write_line!();
pub(super) const ACTION: &str = concat!(r#"fn __psa_line_output(key: u64, numbered: bool, cap: u64) -> i32 {
    if key == 0 { return 2; };
    if cap == 0 { return 2; };
    if cap > 65536 { return 2; };
    let h = sla_io_stdin();
    let data = [0u8; 65537];
"#,checked_capture!(),
    r#"        if value == 0 { return 2; };
"#,checked_scale!(),r#"    let decimal = [0u8; 32];
    let digits: u64 = 0;
"#,checked_begin_line!(),
    r#"                if numbered {
                    digits = 0;
                    if sla_fmt_i64_into(number, 10, PTR_BYTE_ADD(&decimal, 0), 32, &digits) != 0 { return 2; };
                    if digits == 0 { return 2; };
                    if digits >= 32 { return 2; };
                    decimal[digits as i64] = 58;
                    if sla_io_write_all(out_handle, PTR_BYTE_ADD(&decimal, 0), digits + 1) != 0 { return 2; };
                };
"#,checked_write_line!());
