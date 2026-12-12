//! Count or list a single named file with a required or optional
//! end-of-options marker. All selectors, widths, limits, and actions come from the checked
//! terminal source branch. The host must supply one matching read-only file.
//! This is not a filesystem grant or an implementation of directory search.
use super::{arg_guard, arity, branch, checked_output::{assignment, bound, method},
    direct, display_file::{allowed_file, arity_expr, has_dash, lowered, one, options, tail, check_name, LOAD},
    file_listing::prints_filename, folded_count::packed, mixed, read_count,
    wide_words, BinOp, Choice, Expr, Program, SourceAnchor, Stmt};
use super::super::line_consumer::{member, count_plan, Consumer};
use std::fmt::Write;

pub(super) struct Summary {
    flags: Vec<u64>,
    lists: Vec<u64>,
    folds: Vec<u64>,
    stop: u64,
    stream_marker: Option<u64>,
    width: i64,
    path_width: i64,
    dotted: Option<String>,
    extended: Option<i64>,
    cap: i64,
    ceiling: i64,
    nul_delimited: bool,
    pub(super) at: SourceAnchor,
}

// Both comparisons have a pure, dominant arity guard. In particular
// the unseparated command may not turn the stdin marker into a file.
fn guard(term: &Expr, argc: i64, slot: i64, test: BinOp) -> Option<u64> {
    let Expr::Bin { left, op: BinOp::And, right, hoisted_setup: false } = term else { return None };
    if !arity_expr(left, argc) { return None; }
    let Expr::Bin { left, op, right, hoisted_setup: false } = right.as_ref() else { return None };
    let Expr::Str(literal) = right.as_ref() else { return None };
    if *op != test || !arg_guard::at(left, slot) { return None; }
    packed(literal)
}
fn request<'a>(first: &str, choice: &'a Stmt) -> Option<(Vec<u64>, u64, Option<u64>, &'a [Stmt])> {
    if let Some([option]) = arity(choice, BinOp::Eq, 5) {
        let (selector, [barrier]) = one(option)? else { return None };
        let (position, Expr::Str(literal), action) = branch(barrier, BinOp::Eq)? else { return None };
        if !arg_guard::at(position, 2) { return None; }
        return Some((options(selector, first)?, packed(literal)?, None, action));
    }
    let (selector, [condition]) = one(choice)? else { return None };
    let (Expr::Bin { left, op: BinOp::Or, right, hoisted_setup: false }, action) =
        one(condition)? else { return None };
    let marker = guard(left, 4, 3, BinOp::NotEq)?;
    let stop = guard(right, 5, 2, BinOp::Eq)?;
    Some((options(selector, first)?, stop, Some(marker), action))
}

pub(super) fn parse(prog: &Program) -> Option<Choice> {
    let [_, _, _, bind, choice, ..] = prog.top.as_slice() else { return None };
    let (first, term) = assignment(bind)?;
    if !arg_guard::at(term, 1) { return None; }
    let (flags, stop, stream_marker, action) = request(first, choice)?;
    let [list, insensitive, query, filename, checks @ ..] = action else { return None };
    let (mode, l) = assignment(list)?;
    let (fold, f) = assignment(insensitive)?;
    let lists = options(l, first)?;
    let folds = options(f, first)?;
    if !lists.iter().chain(&folds).all(|v| flags.contains(v)) { return None; }
    let (word, arg) = assignment(query)?;
    let (path, value) = assignment(filename)?;
    let checks = if stream_marker.is_some() {
        let [guard, rest @ ..] = checks else { return None };
        let [test] = arity(guard, BinOp::Eq, 4)? else { return None };
        let (dash, [reject]) = one(test)? else { return None };
        if !tail(arg, 2) || !tail(value, 1) || !has_dash(dash, word) { return None; }
        super::exit(reject, 2)?;
        rest
    } else {
        if !arg_guard::at(arg, 3) || !arg_guard::at(value, 4) { return None; }
        checks
    };
    let [letters, print, size, ascii, allowed, name_size, reader, length, validate,
         rest @ ..] = checks else { return None };
    if !method(arg_guard::negated(letters)?, word, "isascii")
        || !method(arg_guard::negated(print)?, word, "isprintable") { return None; }
    let width = bound(size, word)?;
    if !(1..=24).contains(&width) { return None; }
    let (compact,dotted) = allowed_file(path, ascii, allowed)?;
    let (stream, data, path_width, cap, extended) = read_count::single_reader(
        path, name_size, reader, length, dotted.as_deref(), false,
    )?;
    if !method(arg_guard::negated(validate)?, data, "isascii") { return None; }
    // Only the explicit same-buffer byte normalization can introduce
    // a second delimiter. LF-only source keeps its original semantics.
    let (nul_delimited, post) = if let [change, after @ ..] = rest {
        if let Some((dest, Expr::MethodCall { obj, method, args })) = assignment(change) {
            if dest != data || obj != data || method != "replace"
                || !matches!(args.as_slice(), [Expr::Bytes(old), Expr::Bytes(new)]
                    if old == b"\x00" && new == b"\n") { return None; }
            (true, after)
        } else { (false, rest) }
    } else { return None; };
    let [convert, initial, scan, listing, output, flag, exit] = post else { return None };
    lowered(convert, fold, word, word)?;
    let Stmt::ForEach { vars, iter, body, has_direct_continue: false, els: None, .. } = scan else { return None };
    let [row] = vars.as_slice() else { return None };
    if !matches!(iter, Expr::MethodCall {obj, method, args} if obj == data && method == "split"
        && matches!(args.as_slice(), [Expr::Bytes(delimiter)] if delimiter == b"\n")) { return None; }
    let [copy, lower, compare] = body.as_slice() else { return None };
    let (current, old) = assignment(copy)?;
    if !direct(old, row) { return None; }
    lowered(lower, fold, current, row)?;
    let (test, effects) = one(compare)?;
    if !member(test, word, current) { return None; }
    let tail = [initial, scan, output, flag, exit].map(Clone::clone);
    let Consumer::Count { name, limit, .. } = count_plan(&tail, effects, word, current)? else { return None };
    let (matched, _) = assignment(flag)?;
    prints_filename(listing, mode, &name, path)?;
    let mut seen = std::collections::HashSet::new();
    for id in [first, mode, fold, word, path, compact, stream, data, row.as_str(),
               current, name.as_str(), matched] {
        if !id.is_ascii() || id.starts_with("__") || !seen.insert(id)
            || matches!(id, "sys" | "open" | "len" | "print" | "str" | "OSError" | "SystemExit") {
            return None;
        }
    }
    // The branch always exits. If the selector does not apply, it binds
    // nothing. Every remaining statement must pass its original validator.
    let mut rest = prog.clone();
    rest.top.remove(4);
    let mut plan = mixed::parse(&rest)?;
    plan.summary = Some(Summary { flags, lists, folds, stop, stream_marker, width, path_width,dotted,extended,
        cap, ceiling: limit, nul_delimited, at: choice.anchor() });
    Some(plan)
}

impl Summary {
    pub(super) fn select(&self, ctx: &mut super::Ctx) {
        if self.stream_marker.is_some() {
            // Entry validation already permits only argc 2, 3, 4, or 5.
            ctx.line("if __psa_argc >= 4 { __psa_summary_result = __psa_summary_select(__psa_doc, __psa_argc); };");
        } else {
            ctx.line("if __psa_argc == 5 { __psa_summary_result = __psa_summary_select(__psa_doc); };");
        }
    }
    pub(super) fn recognizes(&self, flag: u64, marker: u64) -> bool {
        self.stream_marker.is_some() && self.stop == marker && self.flags.contains(&flag)
    }
    pub(super) fn helpers(&self, project: bool) -> String {
        let mut out = String::from(SCAN);
        out.push_str(wide_words::SCALE);
        out.push_str(STEP);
        if self.nul_delimited {
            out.push_str("        if __psa_line_byte == 0 { __psa_line_byte = 10; };\n");
        }
        for part in [SEPARATOR, wide_words::SEARCH, END] { out.push_str(part); }
        writeln!(out, "    let path_width: u64 = {};", self.path_width).unwrap();
        writeln!(out, "    let cap: u64 = {};", self.cap).unwrap();
        writeln!(out, "    let limit: i64 = {};", self.ceiling).unwrap();
        out.push_str(LOAD);
        check_name(&mut out,false,self.dotted.as_deref(),self.extended);
        out.push_str(REPORT);
        out.push_str(if self.stream_marker.is_some() {
            "fn __psa_summary_select(__psa_doc: u64, argc: u64) -> i32 {\n"
        } else {
            "fn __psa_summary_select(__psa_doc: u64) -> i32 {\n"
        });
        if project {
            out.push_str("    let at: u64 = 1;\n    if argc == 6 { at = 2; };\n    let flag = __psa_input_at(__psa_doc, at, 8);\n");
        } else {
            out.push_str("    let flag = __psa_input_at(__psa_doc, 1, 8);\n");
        }
        out.push_str(SELECT);
        out.push_str(if self.stream_marker.is_some() {
            "    let __psa_key_index: u64 = argc - 2;\n"
        } else {
            "    let __psa_key_index: u64 = 3;\n"
        });
        out.push_str(SETUP);
        for (selectors, target) in [(&self.flags, "applicable"), (&self.lists, "list"), (&self.folds, "folded")] {
            for &literal in selectors {
                writeln!(out, "    if flag == {literal} {{ {target} = true; }};").unwrap();
            }
        }
        out.push_str("    if !applicable { return -1; };\n");
        if let Some(marker) = self.stream_marker {
            out.push_str("    if argc == 4 {\n");
            writeln!(out, "        if __psa_input_at(__psa_doc, 3, 8) == {marker} {{ return -1; }};").unwrap();
            out.push_str("    } else {\n");
            let slot = if project { "argc - 3" } else { "2" };
            writeln!(out, "        if __psa_input_at(__psa_doc, {slot}, 8) != {} {{ return -1; }};", self.stop).unwrap();
            out.push_str("    };\n");
        } else {
            writeln!(out, "    if __psa_input_at(__psa_doc, 2, 8) != {} {{ return -1; }};", self.stop).unwrap();
        }
        writeln!(out, "    let __psa_key_max: u64 = {};", self.width).unwrap();
        out.push_str(wide_words::PACK_INNER);
        out.push_str("    if __psa_in_key == 0 { return 2; };\n");
        if self.stream_marker.is_some() { out.push_str(CHECK_HEAD); }
        out.push_str(OPEN_FILE);
        out.push_str(if self.stream_marker.is_some() {
            "    if sa_json_array_get(__psa_doc, argc - 1, &child) != 0 { return 2; };\n"
        } else {
            "    if sa_json_array_get(__psa_doc, 4, &child) != 0 { return 2; };\n"
        });
        out.push_str(OUTCOME);
        out
    }
}

// n bytes, no sentinel read. Each match increments once at LF or at
// a nonempty final row. A terminal LF cannot contribute a second count.
// Reject out-of-profile bytes before output, even after an early match.
const SCAN: &str = r#"fn __psa_summary_scan(h: u64, __psa_in_key: u64, __psa_key_mid: u64, __psa_key_hi: u64, folded: bool, cap: u64, limit: i64) -> i64 {
    let n = sa_fs_read_buffer_len(h);
    if n > cap { return -1; };
    if n == 0 { return 0; };
    let data = sa_fs_read_buffer_data(h);
"#;
const STEP: &str = r#"    let total: i64 = 0;
    let __psa_line_hit: bool = false;
    let __psa_line_window: u64 = 0;
    let __psa_line_seen: u64 = 0;
    let i: u64 = 0;
    while i < n {
        let __psa_line_byte: i32 = sa_string_code_point_at(data, n, i);
        if __psa_line_byte < 0 { return -1; };
        if __psa_line_byte > 127 { return -1; };
"#;
const SEPARATOR: &str = r#"        if __psa_line_byte == 10 {
            if __psa_line_hit {
                if total == limit { return -1; };
                total = total + 1;
            };
            __psa_line_hit = false;
            __psa_line_window = 0;
            __psa_line_seen = 0;
        } else if !__psa_line_hit {
            if folded {
                if __psa_line_byte >= 65 {
                    if __psa_line_byte <= 90 { __psa_line_byte = __psa_line_byte + 32; };
                };
            };
"#;
const END: &str = r#"        i = i + 1;
    }
    if __psa_line_hit {
        if total == limit { return -1; };
        total = total + 1;
    };
    return total;
}

fn __psa_summary_regular(child: u64, key: u64, mid: u64, high: u64, folded: bool, list: bool) -> i32 {
"#;
// Filename bytes are copied into the same checked local array as in
// the line-display path. No pointer into the read buffer escapes.
const REPORT: &str = r#"    let h: u64 = 0;
    if sa_std_fs_read_file(path, n, cap, &h) != 0 { return 2; };
    if h == 0 { return 2; };
    let count = __psa_summary_scan(h, key, mid, high, folded, cap, limit);
    if sa_fs_read_buffer_free(h) != 0 { return 2; };
    if count < 0 { return 2; };
    let out_handle = sla_io_stdout();
    if list {
        if count == 0 { return 1; };
        if sla_io_write_all(out_handle, PTR_BYTE_ADD(&original, 0), n) != 0 { return 2; };
        if sla_io_write_all(out_handle, STR_PTR("\n"), 1) != 0 { return 2; };
        return 0;
    };
    let decimal = [0u8; 32];
    let digits: u64 = 0;
    if sla_fmt_i64_into(count, 10, PTR_BYTE_ADD(&decimal, 0), 32, &digits) != 0 { return 2; };
    if digits == 0 { return 2; };
    if digits >= 32 { return 2; };
    decimal[digits as i64] = 10;
    if sla_io_write_all(out_handle, PTR_BYTE_ADD(&decimal, 0), digits + 1) != 0 { return 2; };
    if count == 0 { return 1; };
    return 0;
}

"#;
const SELECT: &str = r#"    let applicable: bool = false;
    let list: bool = false;
    let folded: bool = false;
"#;
const SETUP: &str = r#"    let __psa_in_key: u64 = 0;
    let __psa_key_mid: u64 = 0;
    let __psa_key_hi: u64 = 0;
"#;
const CHECK_HEAD: &str = r#"    if argc == 4 {
        let lead = __psa_in_key;
        if __psa_key_mid != 0 { lead = __psa_key_mid; };
        if __psa_key_hi != 0 { lead = __psa_key_hi; };
        while lead >= 256 { lead = lead / 256; }
        if lead == 45 { return 2; };
    };
"#;
const OPEN_FILE: &str = r#"    if folded {
        __psa_in_key = __psa_lower_ascii_key(__psa_in_key);
        __psa_key_mid = __psa_lower_ascii_key(__psa_key_mid);
        __psa_key_hi = __psa_lower_ascii_key(__psa_key_hi);
    };
    let child: u64 = 0;
"#;
const OUTCOME: &str = r#"    if child == 0 { return 2; };
    let result = __psa_summary_regular(child, __psa_in_key, __psa_key_mid, __psa_key_hi, folded, list);
    let release: Result<i32, i32> = sa_json_free(child);
    match release {
        Ok(rc) => { if rc != 0 { result = 2; }; },
        Err(code) => { result = 2; },
    };
    return result;
}

"#;
