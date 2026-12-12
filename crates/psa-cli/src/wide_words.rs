//! Source-guarded 9..24-byte extension for the three existing streaming
//! consumers. A three-limb value is an exact representation, not a hash.
//! No extra file authority, allocation, or implicit widening of other arms.
use super::{arg_guard, branch, direct, exit, folded_count, Choice, Stmt, Expr,
    BinOp, Program, SourceAnchor, Ctx, SegKind, Precision};

pub(super) struct Wide {
    at: SourceAnchor,
    max: i64,
    short: Vec<u64>,
    marked: Vec<u64>,
}
fn accepted(arm: &(Expr, Vec<Stmt>), count: i64) -> Option<Vec<u64>> {
    let (Expr::Bin { left, op: BinOp::Eq, right, hoisted_setup: false }, body) = arm else { return None };
    if !arg_guard::argv(arg_guard::length(left)?) || !matches!(right.as_ref(), Expr::Int(n) if *n == count) {
        return None;
    }
    let [decline] = body.as_slice() else { return None };
    let (arg, Expr::ListLit(options)) = arg_guard::comparison(decline, BinOp::NotIn)? else { return None };
    if !arg_guard::at(arg, 1) || !(1..=16).contains(&options.len()) { return None; }
    let mut keys = Vec::new();
    for o in options {
        let Expr::Str(text) = o else { return None };
        let k = folded_count::packed(text)?;
        if keys.contains(&k) { return None; }
        keys.push(k);
    }
    Some(keys)
}
pub(super) fn parse(prog: &Program) -> Option<Choice> {
    let outer = prog.top.get(6)?;
    let (base, Expr::Int(8), block) = branch(outer, BinOp::Gt)? else { return None };
    let [cap, test] = block else { return None };
    let (length, Expr::Int(max)) = arg_guard::comparison(cap, BinOp::Gt)? else { return None };
    if !(9..=24).contains(max) { return None; }
    let Stmt::If { arms, els: Some(fail), .. } = test else { return None };
    let [a,b] = arms.as_slice() else { return None };
    let short = accepted(a, 3)?;
    let marked = accepted(b, 4)?;
    let [stop] = fail.as_slice() else { return None };
    exit(stop, 2)?;
    // The source explicitly rejects all other longer operands. Use the
    // ordinary short-arm proof on its own projection, then require exact
    // equality of the selector sets before granting the extension.
    let mut narrow = prog.clone();
    let Stmt::If { arms, .. } = &mut narrow.top[6] else { return None };
    arms[0].1 = fail.clone();
    let mut plan = folded_count::parse(&narrow)?;
    let guard = &plan.file.guard;
    if guard.width != 8 || !direct(arg_guard::length(base)?, &guard.binding)
        || !direct(arg_guard::length(length)?, &guard.binding) { return None; }
    if short.len() != plan.arms.len() || !plan.arms.iter().all(|a| short.contains(&a.option)) {
        return None;
    }
    let options = &plan.fold.as_ref()?.selectors;
    if options.len() != marked.len() || !options.iter().all(|x| marked.contains(x)) { return None; }
    plan.wide = Some(Wide { at: outer.anchor(), max: *max, short, marked });
    Some(plan)
}

impl Wide {
    pub(super) fn load(&self, ctx: &mut Ctx) {
        ctx.set_anchor(self.at, SegKind::Stmt, Precision::Exact, None);
        ctx.line("let __psa_extend: bool = false;");
        for (argc, flags) in [(3, &self.short),(4, &self.marked)] {
            ctx.line(&format!("if __psa_argc == {argc} {{"));
            for flag in flags {
                ctx.line(&format!("    if __psa_selector == {flag} {{ __psa_extend = true; }};"));
            }
            ctx.line("};");
        }
        ctx.line("if __psa_extend {");
        ctx.line(&format!("    let __psa_key_max: u64 = {};", self.max));
        for l in PACK_INNER.lines().chain(PACK_END.lines()) { ctx.line(l); }
    }
}

// The same immutable JSON document provides a single pattern child.
// Each in-range scalar is taken before release, and invalid input clears
// the low limb (which cannot be zero in a printable nonempty pattern).
// Every bound here is checked before the byte-indexed standard operation.
pub(super) const PACK_INNER: &str = r#"    let __psa_word_child: u64 = 0;
    if sa_json_array_get(__psa_doc, __psa_key_index, &__psa_word_child) == 0 {
        if __psa_word_child != 0 {
            if sa_json_is_string(__psa_word_child) {
                let __psa_len = sa_json_string_len(__psa_word_child);
                if __psa_len > 0 {
                    if __psa_len <= __psa_key_max {
                        let __psa_view = sa_json_string_ptr(__psa_word_child);
                        let __psa_at: u64 = 0;
                        let __psa_valid: bool = true;
                        while __psa_at < __psa_len {
                            let __psa_b = sa_string_code_point_at(__psa_view, __psa_len, __psa_at);
                            if __psa_b < 32 {
                                __psa_valid = false;
                            } else if __psa_b > 126 {
                                __psa_valid = false;
                            } else if __psa_at + 16 < __psa_len {
                                __psa_key_hi = __psa_key_hi * 256 + (__psa_b as u64);
                            } else if __psa_at + 8 < __psa_len {
                                __psa_key_mid = __psa_key_mid * 256 + (__psa_b as u64);
                            } else {
                                __psa_in_key = __psa_in_key * 256 + (__psa_b as u64);
                            };
                            __psa_at = __psa_at + 1;
                        }
                        if !__psa_valid { __psa_in_key = 0; };
                    };
                };
            };
            let __psa_returned: Result<i32, i32> = sa_json_free(__psa_word_child);
            match __psa_returned {
                Ok(rc) => { if rc != 0 { __psa_in_key = 0; }; },
                Err(code) => { __psa_in_key = 0; },
            };
        };
    };
"#;
const PACK_END: &str = r#"} else {
    __psa_in_key = __psa_input_at(__psa_doc, __psa_key_index, 8);
};"#;

// A full-width limb retains at most its lower 56 bits before the next
// octet. The most significant limb keeps exactly width-1 octets within
// that limb. Thus no multiply-add can overflow, including width 24.
pub(super) const SCALE: &str = r#"let __psa_arg_tmp: u64 = __psa_in_key;
let __psa_in_width: u64 = 1;
if __psa_key_mid != 0 {
    __psa_arg_tmp = __psa_key_mid;
    __psa_in_width = 9;
};
if __psa_key_hi != 0 {
    __psa_arg_tmp = __psa_key_hi;
    __psa_in_width = 17;
};
let __psa_in_factor: u64 = 1;
while __psa_arg_tmp >= 256 {
    __psa_arg_tmp = __psa_arg_tmp / 256;
    __psa_in_width = __psa_in_width + 1;
    __psa_in_factor = __psa_in_factor * 256;
}
let __psa_mid_factor = __psa_in_factor;
let __psa_low_factor = __psa_in_factor;
if __psa_key_mid != 0 { __psa_low_factor = 72057594037927936; };
if __psa_key_hi != 0 { __psa_mid_factor = 72057594037927936; };
let __psa_hi_window: u64 = 0;
let __psa_mid_window: u64 = 0;
"#;

// Carries are taken before the source limb advances. The common LF
// boundary resets seen (and the low limb), so no preceding row can
// contribute a byte to this row's first comparison.
pub(in crate::emit::bounded_stdin) const SEARCH: &str = r#"        if __psa_line_seen == 0 {
            __psa_hi_window = 0;
            __psa_mid_window = 0;
        };
        if __psa_line_seen < __psa_in_width { __psa_line_seen = __psa_line_seen + 1; };
        if __psa_key_hi != 0 {
            __psa_hi_window = (__psa_hi_window % __psa_in_factor) * 256 + (__psa_mid_window / 72057594037927936);
        };
        if __psa_key_mid != 0 {
            __psa_mid_window = (__psa_mid_window % __psa_mid_factor) * 256 + (__psa_line_window / 72057594037927936);
        };
        __psa_line_window = (__psa_line_window % __psa_low_factor) * 256 + (__psa_line_byte as u64);
        if __psa_line_seen == __psa_in_width {
            if __psa_line_window == __psa_in_key {
                if __psa_mid_window == __psa_key_mid {
                    if __psa_hi_window == __psa_key_hi { __psa_line_hit = true; };
                };
            };
        };
    };
"#;
