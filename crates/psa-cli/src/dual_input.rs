//! A closed two-file read-before-print action for --checked-input.
//! Validate both named regular files under the caller's existing policy.
//! A missing second grant must not expose partial output from the first.
use super::{arg_guard, arity, branch, checked_output::{add, assignment, bool_bind,
    bound, decoded, method, output_status, printed}, direct, display_file::{self,
    lowered, one, options}, file_summary, folded_count::packed, problem, read_count,
    wide_words, BinOp, Choice, Expr, Program, SourceAnchor, Stmt};
use super::super::line_consumer::member;
use crate::ast::UnOp;
use std::fmt::Write;

pub(super) struct Dual {
    options: Vec<u64>,
    count: Vec<u64>,
    folded: Vec<u64>,
    separator: u64,
    third_mode: Option<u64>,
    pub(super) prefix: Option<Prefix>,
    cap: i64,
    name_limit: i64,
    width: i64,
    pub(super) at: SourceAnchor,
}
struct File<'a> {
    name: &'a str,
    source: &'a str,
    data: &'a str,
    cap: i64,
    name_limit: i64,
}
fn read(body: &[Stmt], slot: i64) -> Option<File<'_>> {
    let [bind, ascii, alnum, len, take, guard, valid, nul] = body else { return None };
    let (name, position) = assignment(bind)?;
    if !arg_guard::at(position, slot) { return None; }
    let (source, data, name_limit, cap) = read_count::reader(name, ascii, alnum, len, take, guard, 262144)?;
    if !method(arg_guard::negated(valid)?, data, "isascii") { return None; }
    let (Expr::Bytes(zero), block) = arg_guard::comparison(nul, BinOp::In)? else { return None };
    if zero.as_slice() != [0] || !direct(block, data) { return None; }
    Some(File { name, source, data, cap, name_limit })
}
fn assign_from<'a>(body: &'a [Stmt], source: &File<'_>) -> Option<(&'a str, &'a str)> {
    let [a, b] = body else { return None };
    let (label, name) = assignment(a)?;
    let (block, data) = assignment(b)?;
    (direct(name, source.name) && direct(data, source.data)).then_some((label, block))
}
fn prefix(e: &Expr, label: &str, counter: &str) -> Option<()> {
    let (left, Expr::Call(func, args, kw, _)) = add(e)? else { return None };
    let (base, Expr::Str(colon)) = add(left)? else { return None };
    (direct(base, label) && colon == ":" && direct(func, "str") && kw.is_empty()
        && matches!(args.as_slice(), [value] if direct(value, counter))).then_some(())
}
fn zero(stmt: &Stmt) -> Option<&str> {
    let (name, Expr::Int(0)) = assignment(stmt)? else { return None };
    Some(name)
}
fn increment(stmt: &Stmt, name: &str) -> Option<()> {
    let (dest, value) = assignment(stmt)?;
    let (old, Expr::Int(1)) = add(value)? else { return None };
    (dest == name && direct(old, name)).then_some(())
}
fn each(stmt: &Stmt) -> Option<(&str, &Expr, &[Stmt])> {
    let Stmt::ForEach { vars, iter, body, has_direct_continue: false, els: None, .. } = stmt else { return None };
    let [one] = vars.as_slice() else { return None };
    Some((one, iter, body))
}
// An optional non-barrier branch may count matches in exactly three
// independently granted inputs. It does not change the two-file path.
fn parse_three(body: &[Stmt], option: &str, cap: i64, max_name: i64) -> Option<u64> {
    let [mode, word, ascii, printable, length, reject, files @ .., init, consume, terminal] = body else { return None };
    let (arg, Expr::Str(value)) = arg_guard::comparison(mode, BinOp::NotEq)? else { return None };
    if !direct(arg, option) { return None; }
    let (term, input) = assignment(word)?;
    if !arg_guard::at(input, 2) || bound(length, term)? != 8
        || !method(arg_guard::negated(ascii)?, term, "isascii")
        || !method(arg_guard::negated(printable)?, term, "isprintable") { return None; }
    let (test, [fail]) = one(reject)? else { return None };
    if !display_file::has_dash(test, term) { return None; }
    super::exit(fail, 2)?;
    if files.len() != 24 { return None; }
    let a = read(&files[..8], 3)?;
    let b = read(&files[8..16], 4)?;
    let c = read(&files[16..], 5)?;
    for f in [&a, &b, &c] {
        if f.cap != cap || f.name_limit != max_name { return None; }
    }
    let (found, Expr::Bool(false)) = assignment(init)? else { return None };
    let (index, Expr::ListLit(order), body) = each(consume)? else { return None };
    if !matches!(order.as_slice(), [Expr::Int(0), Expr::Int(1), Expr::Int(2)]) { return None; }
    let [pick, initial, lines, show] = body else { return None };
    let Stmt::If { arms, els: Some(other), .. } = pick else { return None };
    let [(left, first), (middle, second)] = arms.as_slice() else { return None };
    for (test, number) in [(left, 0), (middle, 1)] {
        if !matches!(test, Expr::Bin { left, op: BinOp::Eq, right, hoisted_setup: false }
            if direct(left, index) && matches!(right.as_ref(), Expr::Int(n) if *n == number)) {
            return None;
        }
    }
    let pair @ (label, block) = assign_from(first, &a)?;
    if assign_from(second, &b)? != pair || assign_from(other, &c)? != pair { return None; }
    let count = zero(initial)?;
    let (row, split, [check]) = each(lines)? else { return None };
    if !matches!(split, Expr::MethodCall { obj, method, args } if obj == block && method == "split"
        && matches!(args.as_slice(), [Expr::Bytes(delimiter)] if delimiter == b"\n")) { return None; }
    let (contains, [step, mark]) = one(check)? else { return None };
    if !member(contains, term, row) || !bool_bind(mark, found, true) || !output_status(terminal, found) { return None; }
    increment(step, count)?;
    prefix(printed(show)?, label, count)?;
    let mut ids = std::collections::HashSet::new();
    for id in [option, term, a.name, a.source, a.data, b.name, b.source, b.data,
        c.name, c.source, c.data, found, index, label, block, count, row] {
        if !id.is_ascii() || id.starts_with("__") || !ids.insert(id)
            || matches!(id, "sys" | "open" | "len" | "print" | "str" | "OSError" | "SystemExit") {
            return None;
        }
    }
    packed(value)
}
// Closed Python projection of six tokens onto five. The first flag
// is removed only with an approved secondary flag followed by a barrier.
// The executable, pattern and filename retain their original order.
// No mutable argv object or unowned JSON handle is synthesized.
pub(super) struct Prefix {
    outer: u64,
    summary: Vec<u64>,
    display: Vec<u64>,
}
pub(super) fn prefixed(prog: &Program) -> Option<Choice> {
    let [outer] = arity(prog.top.first()?, BinOp::Eq, 6)? else { return None };
    let (first, Expr::Str(raw), [second]) = branch(outer, BinOp::Eq)? else { return None };
    if !arg_guard::at(first, 1) { return None; }
    let prefix = packed(raw)?;
    let (at, Expr::ListLit(allowed), [marker]) = branch(second, BinOp::In)? else { return None };
    if !arg_guard::at(at, 2) || !(1..=16).contains(&allowed.len()) { return None; }
    let (slot, Expr::Str(literal), [store]) = branch(marker, BinOp::Eq)? else { return None };
    if !arg_guard::at(slot, 3) { return None; }
    let stop = packed(literal)?;
    let Stmt::AttrAssign { base, name, op: None, value: Expr::ListLit(list), .. } = store else { return None };
    if !direct(base, "sys") || name != "argv" || list.len() != 5 { return None; }
    for (item, index) in list.iter().zip([0, 2, 3, 4, 5]) {
        if !arg_guard::at(item, index) { return None; }
    }
    let mut rest = prog.clone();
    rest.top.remove(0);
    let mut plan = parse(&rest)?;
    let dual = plan.dual.as_mut()?;
    // Non-matching second tokens or a missing separator cannot invoke
    // a pre-existing multiple-file role under the prefix.
    if dual.options.contains(&prefix) || prefix == stop { return None; }
    let mut shape = Prefix { outer: prefix, summary: Vec::new(), display: Vec::new() };
    for item in allowed {
        let Expr::Str(text) = item else { return None };
        let id = packed(text)?;
        if id == prefix || id == stop || shape.summary.contains(&id) || shape.display.contains(&id) { return None; }
        match (plan.summary.as_ref()?.recognizes(id,stop), plan.display.as_ref()?.recognizes(id,stop)) {
            (true,false) => shape.summary.push(id),
            (false,true) => shape.display.push(id),
            _ => return None,
        }
    }
    dual.prefix = Some(shape);
    Some(plan)
}
impl Prefix {
    fn emit(&self, out: &mut String) {
        writeln!(out,"    if mode == {} {{",self.outer).unwrap();
        out.push_str("        let next_flag = __psa_input_at(__psa_doc, 2, 8);\n        let summary: bool = false;\n        let display: bool = false;\n");
        for (allowed,name) in [(&self.summary,"summary"),(&self.display,"display")] {
            for id in allowed { writeln!(out,"        if next_flag == {id} {{ {name} = true; }};").unwrap(); }
        }
        out.push_str("        let status: i32 = 2;\n        if summary { status = __psa_summary_select(__psa_doc, 6); };\n        if display { status = __psa_file_display(__psa_doc, 6); };\n        if status < 0 { return 2; };\n        return status;\n    };\n");
    }
}
pub(super) fn parse(prog: &Program) -> Option<Choice> {
    let entry = prog.top.first()?;
    let [empty, option, test, stop, count_mode, insensitive, query, ascii, printable,
         bound_stmt, fold, files @ .., initial, consume, finish] = arity(entry, BinOp::Eq, 6)? else { return None };
    let (Expr::Str(blank), args, fail) = branch(empty, BinOp::In)? else { return None };
    if !blank.is_empty() || !arg_guard::argv(args) { return None; }
    let (flag, selector) = assignment(option)?;
    let (arg, Expr::ListLit(accepted)) = arg_guard::comparison(test, BinOp::NotIn)? else { return None };
    if !arg_guard::at(selector, 1) || !direct(arg, flag) || !(1..=16).contains(&accepted.len()) { return None; }
    let mut modes = Vec::new();
    for op in accepted {
        let Expr::Str(text) = op else { return None };
        let key = packed(text)?;
        if modes.contains(&key) { return None; }
        modes.push(key);
    }
    let (slot, Expr::Str(literal), alternate) = branch(stop, BinOp::NotEq)? else { return None };
    if !arg_guard::at(slot, 2) { return None; }
    let (counting, count_test) = assignment(count_mode)?;
    let (folding, lower_test) = assignment(insensitive)?;
    let counts = options(count_test, flag)?;
    let folds = options(lower_test, flag)?;
    if !counts.iter().chain(&folds).all(|v| modes.contains(v)) { return None; }
    let (word, operand) = assignment(query)?;
    let width = bound(bound_stmt, word)?;
    if !arg_guard::at(operand, 3) || !(1..=24).contains(&width)
        || !method(arg_guard::negated(ascii)?, word, "isascii")
        || !method(arg_guard::negated(printable)?, word, "isprintable") { return None; }
    lowered(fold, folding, word, word)?;
    if files.len() != 16 { return None; }
    let left = read(&files[..8], 4)?;
    let right = read(&files[8..], 5)?;
    if left.cap != right.cap || left.name_limit != right.name_limit { return None; }
    let (found, Expr::Bool(false)) = assignment(initial)? else { return None };
    let (which, Expr::ListLit(order), body) = each(consume)? else { return None };
    if !matches!(order.as_slice(), [Expr::Int(0), Expr::Int(1)]) { return None; }
    let [pick, first, init, lines, tally] = body else { return None };
    let Stmt::If { arms, els: Some(second), .. } = pick else { return None };
    let [(Expr::Bin { left: ix, op: BinOp::Eq, right: zero_ix, hoisted_setup: false }, yes)] = arms.as_slice() else { return None };
    if !direct(ix, which) || !matches!(zero_ix.as_ref(), Expr::Int(0)) { return None; }
    let (label, block) = assign_from(yes, &left)?;
    if assign_from(second, &right)? != (label, block) { return None; }
    let number = zero(first)?;
    let hits = zero(init)?;
    let (row, split, inner) = each(lines)?;
    if !matches!(split, Expr::MethodCall { obj, method, args } if obj == block && method == "split"
        && matches!(args.as_slice(), [Expr::Bytes(delimiter)] if delimiter == b"\n")) { return None; }
    let [step, copy, normalize, check] = inner else { return None };
    increment(step, number)?;
    let (compared, record) = assignment(copy)?;
    if !direct(record, row) { return None; }
    lowered(normalize, folding, compared, row)?;
    let (contains, [update, mark, show]) = one(check)? else { return None };
    if !member(contains, word, compared) || !bool_bind(mark, found, true) { return None; }
    increment(update, hits)?;
    let (Expr::Unary(UnOp::Not, hide), [print_row]) = one(show)? else { return None };
    let (bytes, decoded_line) = add(printed(print_row)?)?;
    let (header, Expr::Str(separator)) = add(bytes)? else { return None };
    if !direct(hide, counting) || separator != ":" || !decoded(decoded_line, row) { return None; }
    prefix(header, label, number)?;
    let (cond, [show_count]) = one(tally)? else { return None };
    if !direct(cond, counting) || !output_status(finish, found) { return None; }
    prefix(printed(show_count)?, label, hits)?;
    let mut ids = std::collections::HashSet::new();
    for id in [flag, counting, folding, word, left.name, left.source, left.data,
               right.name, right.source, right.data, which, label, block, number,
               hits, row, compared, found] {
        if !id.is_ascii() || id.starts_with("__") || !ids.insert(id)
            || matches!(id, "sys" | "open" | "len" | "print" | "str" | "OSError" | "SystemExit") {
            return None;
        }
    }
    let third_mode = if arg_guard::comparison(stop, BinOp::NotEq).is_some() {
        None
    } else {
        let third = parse_three(alternate, flag, left.cap, left.name_limit)?;
        if !modes.contains(&third) { return None; }
        Some(third)
    };
    let mut old = prog.clone();
    old.top.remove(0);
    let mut plan = file_summary::parse(&old)?;
    if problem(fail)?.message != plan.empty.message { return None; }
    plan.dual = Some(Dual { options: modes, count: counts, folded: folds,
        separator: packed(literal)?, third_mode, prefix: None, name_limit: left.name_limit, cap: left.cap, width,
        at: entry.anchor() });
    Some(plan)
}
impl Dual {
    pub(super) fn helpers(&self) -> String {
        let mut s = String::from(VALID);
        writeln!(s, "    let maximum: u64 = {};", self.name_limit).unwrap();
        writeln!(s, "    let cap: u64 = {};", self.cap).unwrap();
        s.push_str(COLLECT);
        writeln!(s, "    let cap: u64 = {};", self.cap).unwrap();
        s.push_str(PRINT);
        writeln!(s, "    let data = [0u8; {}];", self.cap + 1).unwrap();
        for block in [display_file::COPY, display_file::PLAIN, display_file::VALIDATED,
            wide_words::SCALE, display_file::PRINT, LABEL, display_file::PRINT_DATA,
            wide_words::SEARCH, FINISH] { s.push_str(block); }
        if self.third_mode.is_some() { s.push_str(COUNT_THREE); }
        s.push_str(SELECT);
        if let Some(prefix) = &self.prefix { prefix.emit(&mut s); }
        for (options, setting) in [(&self.options, "valid"), (&self.count, "counting"), (&self.folded, "folded")] {
            for n in options { writeln!(s, "    if mode == {n} {{ {setting} = true; }};").unwrap(); }
        }
        s.push_str("    if !valid { return 2; };\n");
        if let Some(triple) = self.third_mode {
            s.push_str("    let key_or_stop = __psa_input_at(__psa_doc, 2, 8);\n    if key_or_stop == 0 { return 2; };\n");
            writeln!(s, "    if key_or_stop != {} {{", self.separator).unwrap();
            writeln!(s, "        if mode != {triple} {{ return 2; }};").unwrap();
            s.push_str("        return __psa_count_three(__psa_doc, key_or_stop);\n    };\n");
        } else {
            writeln!(s, "    if __psa_input_at(__psa_doc, 2, 8) != {} {{ return 2; }};", self.separator).unwrap();
        }
        writeln!(s, "    let __psa_key_max: u64 = {};", self.width).unwrap();
        s.push_str(wide_words::PACK_INNER);
        s.push_str(START);
        s
    }
}

// Both buffers must be in profile before either is printed. There are
// no unguarded reads, no hidden reader, and no lookups by directory.
const VALID: &str = r#"fn __psa_dual_valid(h: u64, cap: u64) -> bool {
    let n = sa_fs_read_buffer_len(h);
    if n > cap { return false; };
    if n == 0 { return true; };
    let view = sa_fs_read_buffer_data(h);
    let i: u64 = 0;
    while i < n {
        let b = sa_string_code_point_at(view, n, i);
        if b < 1 { return false; };
        if b > 127 { return false; };
        i = i + 1;
    }
    return true;
}

fn __psa_dual_collect(child: u64) -> u64 {
"#;
const COLLECT: &str = r#"    if !sa_json_is_string(child) { return 0; };
    let size = sa_json_string_len(child);
    if size == 0 { return 0; };
    if size > maximum { return 0; };
    let path = sa_json_string_ptr(child);
    let i: u64 = 0;
    while i < size {
        let b = sa_string_code_point_at(path, size, i);
        if b < 48 { return 0; };
        if b > 122 { return 0; };
        if b > 57 { if b < 65 { return 0; }; };
        if b > 90 { if b < 97 { return 0; }; };
        i = i + 1;
    }
    let h: u64 = 0;
    if sa_std_fs_read_file(path, size, cap, &h) != 0 { return 0; };
    if h == 0 { return 0; };
    if __psa_dual_valid(h, cap) { return h; };
    if sa_fs_read_buffer_free(h) != 0 { return 0; };
    return 0;
}

fn __psa_dual_output(child: u64, h: u64, __psa_in_key: u64, __psa_key_mid: u64, __psa_key_hi: u64, folded: bool, counting: bool) -> i32 {
"#;
// Both child and h remain borrowed for this call. The per-file counter
// cannot exceed cap+1, far less than the i64 ceiling. The validation
// above rejects NUL, so the shared record scanner is identical on this domain.
const PRINT: &str = r#"    let size = sa_json_string_len(child);
    if size == 0 { return 2; };
    if size > 64 { return 2; };
    let path = sa_json_string_ptr(child);
    let prefix = [0u8; 65];
    let k: u64 = 0;
    while k < size {
        let b = sa_string_code_point_at(path, size, k);
        if b < 1 { return 2; };
        if b > 127 { return 2; };
        prefix[k as i64] = b as u8;
        k = k + 1;
    }
    prefix[size as i64] = 58;
    if counting {
        let total = __psa_summary_scan(h, __psa_in_key, __psa_key_mid, __psa_key_hi, folded, cap, 9223372036854775807);
        if total < 0 { return 2; };
        let tally = [0u8; 32];
        let used: u64 = 0;
        if sla_fmt_i64_into(total, 10, PTR_BYTE_ADD(&tally, 0), 32, &used) != 0 { return 2; };
        if used == 0 { return 2; };
        if used >= 32 { return 2; };
        tally[used as i64] = 10;
        let out = sla_io_stdout();
        if sla_io_write_all(out, PTR_BYTE_ADD(&prefix, 0), size + 1) != 0 { return 2; };
        if sla_io_write_all(out, PTR_BYTE_ADD(&tally, 0), used + 1) != 0 { return 2; };
        if total == 0 { return 1; };
        return 0;
    };
    let n = sa_fs_read_buffer_len(h);
    if n > cap { return 2; };
    if n == 0 { return 1; };
    let numbered = true;
    let source = sa_fs_read_buffer_data(h);
"#;
const LABEL: &str = r#"                if start >= i { return 2; };
                if i > n { return 2; };
                if sla_io_write_all(out_handle, PTR_BYTE_ADD(&prefix, 0), size + 1) != 0 { return 2; };
"#;
const FINISH: &str = r#"        i = i + 1;
    }
    if found { return 0; };
    return 1;
}

fn __psa_dual_release(child: u64, result: i32) -> i32 {
    let status = result;
    let released: Result<i32, i32> = sa_json_free(child);
    match released {
        Ok(rc) => { if rc != 0 { status = 2; }; },
        Err(code) => { status = 2; },
    };
    return status;
}

fn __psa_dual_next(doc: u64, first: u64, a: u64, low: u64, mid: u64, high: u64, folded: bool, counting: bool) -> i32 {
    let second: u64 = 0;
    if sa_json_array_get(doc, 5, &second) != 0 { return 2; };
    if second == 0 { return 2; };
    let status: i32 = 2;
    let b = __psa_dual_collect(second);
    if b == 0 { return __psa_dual_release(second, 2); };
    let left = __psa_dual_output(first, a, low, mid, high, folded, counting);
    if left != 2 {
        let right = __psa_dual_output(second, b, low, mid, high, folded, counting);
        if right != 2 {
            status = 1;
            if left == 0 { status = 0; };
            if right == 0 { status = 0; };
        };
    };
    if sa_fs_read_buffer_free(b) != 0 { status = 2; };
    return __psa_dual_release(second, status);
}

"#;
// These helpers transfer no ownership. Each parent holds its own pair,
// releases it on return and exposes no output until all three validated.
const COUNT_THREE: &str = r#"fn __psa_count_last(doc: u64, word: u64, h1: u64, a: u64, h2: u64, b: u64) -> i32 {
    let h3: u64 = 0;
    if sa_json_array_get(doc, 5, &h3) != 0 { return 2; };
    if h3 == 0 { return 2; };
    let status: i32 = 2;
    let c = __psa_dual_collect(h3);
    if c == 0 { return __psa_dual_release(h3, 2); };
    let left = __psa_dual_output(h1, a, word, 0, 0, false, true);
    if left != 2 {
        let middle = __psa_dual_output(h2, b, word, 0, 0, false, true);
        if middle != 2 {
            let right = __psa_dual_output(h3, c, word, 0, 0, false, true);
            if right != 2 {
                status = 1;
                if left == 0 { status = 0; };
                if middle == 0 { status = 0; };
                if right == 0 { status = 0; };
            };
        };
    };
    if sa_fs_read_buffer_free(c) != 0 { status = 2; };
    return __psa_dual_release(h3, status);
}

fn __psa_count_middle(doc: u64, word: u64, h1: u64, a: u64) -> i32 {
    let h2: u64 = 0;
    if sa_json_array_get(doc, 4, &h2) != 0 { return 2; };
    if h2 == 0 { return 2; };
    let status: i32 = 2;
    let b = __psa_dual_collect(h2);
    if b == 0 { return __psa_dual_release(h2, 2); };
    status = __psa_count_last(doc, word, h1, a, h2, b);
    if sa_fs_read_buffer_free(b) != 0 { status = 2; };
    return __psa_dual_release(h2, status);
}

fn __psa_count_three(doc: u64, word: u64) -> i32 {
    let lead = word;
    while lead >= 256 {
        lead = lead / 256;
    }
    if lead == 45 { return 2; };
    let h1: u64 = 0;
    if sa_json_array_get(doc, 3, &h1) != 0 { return 2; };
    if h1 == 0 { return 2; };
    let status: i32 = 2;
    let a = __psa_dual_collect(h1);
    if a == 0 { return __psa_dual_release(h1, 2); };
    status = __psa_count_middle(doc, word, h1, a);
    if sa_fs_read_buffer_free(a) != 0 { status = 2; };
    return __psa_dual_release(h1, status);
}

"#;
const SELECT: &str = r#"fn __psa_dual_select(__psa_doc: u64) -> i32 {
    let mode = __psa_input_at(__psa_doc, 1, 8);
    let valid: bool = false;
    let counting: bool = false;
    let folded: bool = false;
    let __psa_key_index: u64 = 3;
    let __psa_in_key: u64 = 0;
    let __psa_key_mid: u64 = 0;
    let __psa_key_hi: u64 = 0;
"#;
const START: &str = r#"    if __psa_in_key == 0 { return 2; };
    if folded {
        __psa_in_key = __psa_lower_ascii_key(__psa_in_key);
        __psa_key_mid = __psa_lower_ascii_key(__psa_key_mid);
        __psa_key_hi = __psa_lower_ascii_key(__psa_key_hi);
    };
    let first: u64 = 0;
    if sa_json_array_get(__psa_doc, 4, &first) != 0 { return 2; };
    if first == 0 { return 2; };
    let status: i32 = 2;
    let a = __psa_dual_collect(first);
    if a == 0 { return __psa_dual_release(first, 2); };
    status = __psa_dual_next(__psa_doc, first, a, __psa_in_key, __psa_key_mid, __psa_key_hi, folded, counting);
    if sa_fs_read_buffer_free(a) != 0 { status = 2; };
    return __psa_dual_release(first, status);
}

"#;
