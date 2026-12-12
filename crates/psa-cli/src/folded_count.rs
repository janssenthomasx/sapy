//! Source-guarded ASCII case-folding count over a borrowed standard input.
//! The source must explicitly accept a finite set of option spellings and
//! one marker, reject any other marker, lower the already ASCII-checked
//! token and compare its ASCII encoding with the lowercased bytes of a
//! complete line. This is not Unicode caseless matching.
use super::{arg_guard,arity,branch,problem,file_listing,Choice,Stmt,Expr,
    BinOp,Program,Lines,Problem,SourceAnchor,Ctx,SegKind,Precision,FLAG};

pub(super) struct FoldCount {
    pub(super) selectors: Vec<u64>,
    marker: u64,
    refuse: Problem,
    at: SourceAnchor,
    lower_at: SourceAnchor,
    count_option: u64,
}
pub(super) fn packed(s: &str) -> Option<u64> {
    if !(1..=8).contains(&s.len()) || !s.bytes().all(|b| (32..=126).contains(&b)) {
        return None;
    }
    Some(s.bytes().fold(0u64, |value,b| value * 256 + u64::from(b)))
}
pub(super) fn parse(prog: &Program) -> Option<Choice> {
    if prog.top.len() != 21 { return None; }
    let mut ordinary = prog.clone();
    let input = ordinary.top.remove(8);
    let mut prior = file_listing::parse(&ordinary)?;
    let [action] = arity(&input, BinOp::Eq, 4)? else { return None };
    let (arg, Expr::ListLit(flags), body) = branch(action, BinOp::In)? else { return None };
    if !arg_guard::at(arg,1) || !(1..=16).contains(&flags.len()) { return None; }
    let mut selectors = Vec::with_capacity(flags.len());
    for flag in flags {
        let Expr::Str(spelling) = flag else { return None };
        let value = packed(spelling)?;
        if selectors.contains(&value) || prior.file.guard.expected == value
            || prior.listing.as_ref()?.singles.contains(&value) { return None; }
        selectors.push(value);
    }
    let [condition, lower, rest @ ..] = body else { return None };
    let (slot, Expr::Str(marker), failed) = branch(condition, BinOp::NotEq)? else { return None };
    if !arg_guard::at(slot, 3) { return None; }
    let marker_code = packed(marker)?;
    let refuse = problem(failed)?;
    let Stmt::Assign { name, value: Expr::MethodCall { obj, method, args }, .. } = lower else {
        return None;
    };
    if *obj != prior.file.guard.binding || method != "lower" || !args.is_empty()
        || name == obj || name.starts_with("__") || !name.is_ascii()
        || matches!(name.as_str(), "sys" | "len" | "print" | "SystemExit" | "open" | "OSError") {
        return None;
    }
    // file_listing proved two pure assignments; project the short one
    // for the common source checks. No statement is executed or skipped.
    let Stmt::If { els: Some(alt), .. } = &ordinary.top[2] else { return None };
    let [short] = alt.as_slice() else { return None };
    ordinary.top[2] = short.clone();
    let guard = arg_guard::pattern_guard(&ordinary, FLAG, marker).ok()?;
    let lines = Lines::folded_count(rest, guard, name)?;
    // Both proofs establish a zero-initialized scalar, identical LF
    // counting, a checked ceiling, an exact print and terminal status.
    // There is no observable local after either return. Share one loop
    // and one buffer only when the overflow boundary is also identical.
    let ordinary_count = prior.arms.iter().find(|arm| arm.action.is_count())?;
    if lines.count_ceiling()? != ordinary_count.action.count_ceiling()? { return None; }
    prior.fold = Some(FoldCount { selectors, marker: marker_code, refuse, at: action.anchor(),
        lower_at: lower.anchor(), count_option: ordinary_count.option });
    Some(prior)
}
impl FoldCount {
    pub(super) fn decide(&self, ctx: &mut Ctx) {
        ctx.set_anchor(self.at, SegKind::Stmt, Precision::Exact, None);
        ctx.line("if __psa_argc == 4 {");
        for v in &self.selectors {
            ctx.line(&format!("    if __psa_selector == {v} {{ __psa_fold = true; }};"));
        }
        ctx.line("    if __psa_fold {");
        ctx.line(&format!("        if __psa_input_at(__psa_doc, 3, 8) == {} {{ __psa_marker = true; }};",self.marker));
        ctx.line("    };");
        ctx.line("};");
    }
    pub(super) fn select_stream(&self, ctx: &mut Ctx, wide: bool) {
        let prior = ctx.save_anchor();
        ctx.set_anchor(self.at, SegKind::Stmt, Precision::Exact, None);
        ctx.line("let __psa_stream: bool = __psa_argc == 3;");
        ctx.line("if __psa_fold {");
        ctx.indent += 1;
        ctx.line("if !__psa_marker {");
        ctx.indent += 1;
        self.refuse.emit(ctx);
        ctx.indent -= 1;
        ctx.line("};");
        ctx.set_anchor(self.lower_at, SegKind::Stmt, Precision::Exact, None);
        ctx.line("__psa_in_key = __psa_lower_ascii_key(__psa_in_key);");
        if wide {
            ctx.line("__psa_key_mid = __psa_lower_ascii_key(__psa_key_mid);");
            ctx.line("__psa_key_hi = __psa_lower_ascii_key(__psa_key_hi);");
        }
        ctx.line(&format!("__psa_selector = {};", self.count_option));
        ctx.line("__psa_stream = true;");
        ctx.indent -= 1;
        ctx.line("};");
        ctx.restore_anchor(prior);
    }
}

// The validated key holds at most 8 printable ASCII bytes. Case changes
// neither byte count nor nonzero-ness. Multiplying the weight again is
// permitted only if another source byte remains (maximum weight 2^56).
pub(super) const FOLD: &str = r#"fn __psa_lower_ascii_key(key: u64) -> u64 {
    let remaining = key;
    let folded: u64 = 0;
    let weight: u64 = 1;
    while remaining != 0 {
        let value = remaining % 256;
        if value >= 65 {
            if value <= 90 { value = value + 32; };
        };
        folded = folded + weight * value;
        remaining = remaining / 256;
        if remaining != 0 { weight = weight * 256; };
    }
    return folded;
}

"#;
