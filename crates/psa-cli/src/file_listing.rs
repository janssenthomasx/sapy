//! Optional terminal name-only action on the single checked read.
//!
//! The flags, each pair and both argument maps are verified against
//! the source. No option, filename or pattern is assumed. Pattern and
//! file positions move together, and the two-option arm must exit on
//! every unknown pair before parsing or touching a file.
use super::{arg_guard, arity, branch, direct, exit, input_arms, problem,
            read_count, BinOp, Choice, Ctx, Expr, Problem, SourceAnchor,
            Program, Stmt, FLAG, SegKind, Precision};

pub(super) struct Listing {
    pair: [u64; 2],
    pub(super) singles: [u64; 3],
    pair_at: SourceAnchor,
    name_at: SourceAnchor,
    display_at: SourceAnchor,
    bad_pair: Problem,
}

fn assignment(stmt: &Stmt, slot: i64) -> Option<&str> {
    let Stmt::Assign { name, value, .. } = stmt else { return None };
    arg_guard::at(value, slot).then_some(name)
}
fn map_at_five(stmt: &Stmt) -> Option<(&[Stmt], &[Stmt])> {
    let Stmt::If { arms, els: Some(other), .. } = stmt else { return None };
    let [(Expr::Bin { left, op: BinOp::Eq, right, hoisted_setup: false }, body)] = arms.as_slice()
        else { return None };
    if !arg_guard::argv(arg_guard::length(left)?) || !matches!(right.as_ref(), Expr::Int(5)) {
        return None;
    }
    Some((body, other))
}
fn literal<'a>(left: &Expr, right: &'a Expr, slot: i64) -> Option<&'a str> {
    // A literal selector always fits one nonzero u64. This function
    // only validates; its spelling is read from the original AST.
    let Expr::Str(s) = right else { return None };
    (arg_guard::at(left, slot) && (1..=8).contains(&s.len())
        && s.bytes().all(|b| (32..=126).contains(&b))).then_some(s.as_str())
}
fn equals_flag(expr: &Expr) -> Option<&str> {
    let Expr::Bin { left, op: BinOp::Eq, right, hoisted_setup: false } = expr else { return None };
    literal(left, right, 1)
}
fn packed(flag: &str) -> u64 {
    flag.bytes().fold(0u64, |value, b| value * 256 + u64::from(b))
}
fn ordered_pair(part: &(Expr, Vec<Stmt>), msg: &str) -> Option<(u64,u64)> {
    let first = equals_flag(&part.0)?;
    let [remaining] = part.1.as_slice() else { return None };
    let (lhs, rhs, refusal) = branch(remaining, BinOp::NotEq)?;
    let second = literal(lhs, rhs, 2)?;
    if first == second || problem(refusal)?.message != msg { return None; }
    Some((packed(first), packed(second)))
}
fn flag(stmt: &Stmt, expected: bool) -> Option<&str> {
    let Stmt::Assign { name, value: Expr::Bool(b), .. } = stmt else { return None };
    (*b == expected).then_some(name)
}
fn single<'a>(part: &'a (Expr, Vec<Stmt>), mode: &str, value: bool) -> Option<&'a str> {
    let [set] = part.1.as_slice() else { return None };
    if flag(set, value)? != mode { return None; }
    equals_flag(&part.0)
}
pub(super) fn prints_filename(stmt: &Stmt, mode: &str, count: &str, path: &str) -> Option<SourceAnchor> {
    let Stmt::If { arms, els: None, .. } = stmt else { return None };
    let [(expr, body)] = arms.as_slice() else { return None };
    if !direct(expr, mode) { return None; }
    let [hit, miss] = body.as_slice() else { return None };
    exit(miss, 1)?;
    let (label, Expr::Int(0), effects) = branch(hit, BinOp::Gt)? else { return None };
    if !direct(label, count) { return None; }
    let [output, stop] = effects else { return None };
    exit(stop, 0)?;
    let Stmt::ExprStmt { value: Expr::Call(fun, args, kw, _), .. } = output else { return None };
    let [file] = args.as_slice() else { return None };
    if !direct(fun, "print") || !kw.is_empty() || !direct(file, path) { return None; }
    Some(output.anchor())
}

pub(super) fn parse(prog: &Program) -> Option<Choice> {
    let [arity3, blank, key_map, _, _, _, _, input, file_map,
         ascii, alnum, len, reader, size, start, scan, listing, count, found, stop] = prog.top.as_slice()
         else { return None };
    let [arity4] = arity(arity3, BinOp::NotEq, 3)? else { return None };
    let [arity5] = arity(arity4, BinOp::NotEq, 4)? else { return None };
    let usage = problem(arity(arity5, BinOp::NotEq, 5)?)?;
    let (Expr::Str(text), argv, block) = branch(blank, BinOp::In)? else { return None };
    if !text.is_empty() || !arg_guard::argv(argv) { return None; }
    let empty = problem(block)?;

    let ([order, key3], [key2]) = map_at_five(key_map)? else { return None };
    let key = assignment(key2, 2)?;
    if assignment(key3, 3)? != key { return None; }
    let Stmt::If { arms: pairs, els: Some(reject), .. } = order else { return None };
    let [ab, ba] = pairs.as_slice() else { return None };
    let bad_pair = problem(reject)?;
    let (a,b) = ordered_pair(ab, &bad_pair.message)?;
    if ordered_pair(ba, &bad_pair.message)? != (b,a) { return None; }

    let ([path4, direct_list], [switch, path3]) = map_at_five(file_map)? else { return None };
    let path = assignment(path3, 3)?;
    if assignment(path4, 4)? != path { return None; }
    let mode = flag(direct_list, true)?;
    let Stmt::If { arms: flags, els: Some(unknown), .. } = switch else { return None };
    let [one, two, three, numeric] = flags.as_slice() else { return None };
    let singles = [packed(single(one, mode, true)?), packed(single(two, mode, true)?),
                   packed(single(three, mode, true)?)];
    let count_option = single(numeric, mode, false)?;
    let bad_file_option = problem(unknown)?;
    let mut seen = std::collections::HashSet::new();
    if singles.iter().any(|v| !seen.insert(*v)) || !seen.insert(packed(count_option)) {
        return None;
    }

    // Project only the already-verified single-option arm to reuse the
    // ordinary guard, binary-read and count proofs. Both key/path choices
    // are pure sys.argv loads on in-range indices with identical names.
    let mut single_input = prog.clone();
    single_input.top[2] = key2.clone();
    let (arms, output, unsupported) = input_arms(&single_input, input)?;
    let guard = arg_guard::pattern_guard(&single_input, FLAG, count_option).ok()?;
    let items = [path3, ascii, alnum, len, reader, size, start, scan, count, found, stop]
        .map(Clone::clone);
    let file = read_count::file_tail(&items, guard)?;
    // The flag must remain bound until the last checked branch. Neither
    // the file path, the reader, the buffer, nor the row/count may alias it.
    let Stmt::Try { body, .. } = reader else { return None };
    let [Stmt::With { items, body: load, .. }] = body.as_slice() else { return None };
    let [(_, Some(stream))] = items.as_slice() else { return None };
    let [Stmt::Assign { name: data, .. }] = load.as_slice() else { return None };
    let Stmt::ForEach { vars, .. } = scan else { return None };
    let [row] = vars.as_slice() else { return None };
    let Stmt::Assign { name: counted, .. } = start else { return None };
    if !mode.is_ascii() || mode.starts_with("__") || matches!(mode, "sys" | "len" | "open"
        | "print" | "SystemExit" | "OSError") || [key,path,stream,data,row,counted].contains(&mode) {
        return None;
    }
    let display_at = prints_filename(listing, mode, counted, path)?;
    Some(Choice { usage, empty, unsupported, bad_file_option, arms, file, output,
        fold: None, wide: None, display: None, bare: None, pair: None, summary: None, dual: None, listing: Some(Listing { pair: [a,b], singles, pair_at: order.anchor(),
            name_at: switch.anchor(), display_at, bad_pair }) })
}

impl Listing {
    pub(super) fn select(&self, ctx: &mut Ctx, file: &read_count::FileCount, wide: Option<&super::wide_words::Wide>) {
        ctx.set_anchor(self.pair_at, SegKind::Stmt, Precision::Exact, None);
        ctx.line("__psa_selector = __psa_input_at(__psa_doc, 1, 8);");
        ctx.line("if __psa_argc == 5 {");
        ctx.line("    let __psa_next = __psa_input_at(__psa_doc, 2, 8);");
        for (a,b) in [(self.pair[0],self.pair[1]), (self.pair[1],self.pair[0])] {
            ctx.line(&format!("    if __psa_selector == {a} {{ if __psa_next == {b} {{ __psa_names = true; }}; }};"));
        }
        ctx.line("    if !__psa_names { __psa_bad_pair = true; };");
        ctx.line("};");
        ctx.line("if !__psa_bad_pair {");
        ctx.set_anchor(file.guard.pattern_at, SegKind::Stmt, Precision::Exact, None);
        // Both the three-item stdin form and the four-item file form
        // use slot 2. Only the validated pair has its pattern in slot 3.
        ctx.line("    let __psa_key_index: u64 = 2;");
        ctx.line("    if __psa_argc == 5 { __psa_key_index = 3; };");
        if let Some(plan) = wide {
            ctx.indent += 1;
            plan.load(ctx);
            ctx.indent -= 1;
        } else {
            ctx.line(&format!("    __psa_in_key = __psa_input_at(__psa_doc, __psa_key_index, {});",file.guard.width));
        }
        ctx.line("    if __psa_in_key != 0 {");
        ctx.set_anchor(self.name_at, SegKind::Stmt, Precision::Exact, None);
        ctx.line("        let __psa_count_req: bool = false;");
        ctx.line("        if __psa_argc == 4 {");
        for x in self.singles {
            ctx.line(&format!("            if __psa_selector == {x} {{ __psa_names = true; }};"));
        }
        ctx.line(&format!("            if __psa_selector == {} {{ __psa_count_req = true; }};",file.guard.expected));
        ctx.line("        };");
        ctx.line("        if __psa_names { __psa_count_req = true; };");
        ctx.line("        if __psa_count_req {");
        ctx.set_anchor(file.read_at, SegKind::Stmt, Precision::Exact, None);
        ctx.line(&format!("            __psa_observed = __psa_checked_path(__psa_doc, __psa_argc - 1, __psa_in_key, {}, {}, {}, __psa_names);",file.path_limit,file.cap,file.limit));
        ctx.line("        };");
        ctx.line("    };");
        ctx.line("};");
    }

    pub(super) fn refuse(&self, ctx: &mut Ctx) {
        ctx.line("if __psa_bad_pair {");
        ctx.indent += 1;
        self.bad_pair.emit(ctx);
        ctx.indent -= 1;
        ctx.line("};");
    }

    pub(super) fn finish(&self, ctx: &mut Ctx) {
        ctx.set_anchor(self.display_at, SegKind::Stmt, Precision::Exact, None);
        ctx.line("if __psa_names {");
        ctx.line("    if __psa_observed < 0 { return 2; };");
        ctx.line("    if __psa_observed > 0 { return 0; };");
        ctx.line("    return 1;");
        ctx.line("};");
    }
}

// The file buffer is gone before any name is written. JSON string
// pointers are borrowed (&ptr), not mutable io buffers. Copy only the
// validated ASCII basename to a bounded local array, append one LF,
// and supply the exact produced extent via the normal typed io API.
pub(super) const PATH: &str = r#"fn __psa_write_name(child: u64, path_width: u64) -> i32 {
    if !sa_json_is_string(child) { return -1; };
    let n = sa_json_string_len(child);
    if n == 0 { return -1; };
    if n > path_width { return -1; };
    if n > 64 { return -1; };
    let path = sa_json_string_ptr(child);
    let bytes = [0u8; 65];
    let i: u64 = 0;
    while i < n {
        let b: i32 = sa_string_code_point_at(path, n, i);
        if b < 48 { return -1; };
        if b > 122 { return -1; };
        if b > 57 { if b < 65 { return -1; }; };
        if b > 90 { if b < 97 { return -1; }; };
        bytes[i as i64] = b as u8;
        i = i + 1;
    }
    bytes[n as i64] = 10;
    let out = sla_io_stdout();
    if sla_io_write_all(out, PTR_BYTE_ADD(&bytes, 0), n + 1) != 0 { return -1; };
    return 0;
}

fn __psa_checked_path(doc: u64, index: u64, key: u64, path_width: u64, cap: u64, limit: i64, names: bool) -> i64 {
    let child: u64 = 0;
    if sa_json_array_get(doc, index, &child) != 0 { return -1; };
    if child == 0 { return -1; };
    let answer = __psa_count_regular(child, key, path_width, cap, limit);
    if names {
        if answer > 0 {
            if __psa_write_name(child, path_width) != 0 { answer = -1; };
        };
    };
    let released: Result<i32, i32> = sa_json_free(child);
    match released {
        Ok(rc) => { if rc != 0 { answer = -1; }; },
        Err(code) => { answer = -1; },
    };
    return answer;
}

"#;
