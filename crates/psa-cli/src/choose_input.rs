//! Closed input dispatch. A selector comes from the source; this module
//! does not reserve command names or embed a search word, path or output.
//! Each branch must terminate. Only the already-proved actions are admitted.
use super::{arg_guard, eerr_at, Ctx, Diagnostic, Program, Stmt, Expr, BinOp};
use super::line_consumer::{direct, exit, Lines};
use super::read_count::{self, FileCount};
use crate::emit::{Emitter, lower_terminal_process_status};
use crate::ast::SourceAnchor;
use crate::srcmap::{Precision, SegKind};

#[path = "checked_output.rs"]
mod checked_output;
#[path = "display_file.rs"]
mod display_file;
#[path = "chunked_render.rs"]
mod chunked_render;
#[path = "bare_stream.rs"]
mod bare_stream;
#[path = "mixed.rs"]
mod mixed;
#[path = "file_summary.rs"]
mod file_summary;
#[path = "dual_input.rs"]
mod dual_input;
#[path = "file_listing.rs"]
mod file_listing;
#[path = "folded_count.rs"]
mod folded_count;
#[path = "wide_words.rs"]
pub(super) mod wide_words;
const FLAG: &str = "--checked-input";
struct Problem {
    message: String,
    at: SourceAnchor,
}
struct Operation {
    option: u64,
    at: SourceAnchor,
    action: Lines,
    tail: Vec<Stmt>,
}
pub(crate) struct Choice {
    usage: Problem,
    empty: Problem,
    unsupported: Problem,
    bad_file_option: Problem,
    arms: [Operation; 2],
    file: FileCount,
    output: Option<checked_output::Output>,
    listing: Option<file_listing::Listing>,
    fold: Option<folded_count::FoldCount>,
    wide: Option<wide_words::Wide>,
    display: Option<display_file::Display>,
    bare: Option<bare_stream::Bare>,
    pair: Option<mixed::Pair>,
    summary: Option<file_summary::Summary>,
    dual: Option<dual_input::Dual>,
}

fn branch(stmt: &Stmt, mode: BinOp) -> Option<(&Expr, &Expr, &[Stmt])> {
    let Stmt::If { arms, els: None, .. } = stmt else { return None };
    let [(Expr::Bin { left, op, right, hoisted_setup: false }, body)] = arms.as_slice()
        else { return None };
    (*op == mode).then_some((left.as_ref(), right.as_ref(), body.as_slice()))
}

fn arity(stmt: &Stmt, op: BinOp, n: i64) -> Option<&[Stmt]> {
    let (left, Expr::Int(k), body) = branch(stmt, op)? else { return None };
    (*k == n && arg_guard::argv(arg_guard::length(left)?)).then_some(body)
}

fn option(stmt: &Stmt, op: BinOp) -> Option<(&str, &[Stmt])> {
    let (left, Expr::Str(literal), body) = branch(stmt, op)? else { return None };
    if !arg_guard::at(left, 1) || !(1..=8).contains(&literal.len())
        || !literal.bytes().all(|b| (32..=126).contains(&b)) { return None; }
    Some((literal, body))
}

fn problem(body: &[Stmt]) -> Option<Problem> {
    let [msg, stop] = body else { return None };
    exit(stop, 2)?;
    let Stmt::ExprStmt { value: Expr::Call(fun, args, kw, _), .. } = msg else { return None };
    let [Expr::Str(text)] = args.as_slice() else { return None };
    let [(key, Expr::Attr(obj, member, _))] = kw.as_slice() else { return None };
    if !direct(fun, "print") || key != "file" || !direct(obj, "sys") || member != "stderr"
       || !(1..=96).contains(&text.len())
       || !text.bytes().all(|b| b.is_ascii_alphanumeric() || b" :-_.[]".contains(&b)) { return None; }
    Some(Problem { message: text.clone(), at: msg.anchor() })
}

fn operation(prog: &Program, stmt: &Stmt) -> Option<Operation> {
    let (value, body) = option(stmt, BinOp::Eq)?;
    let proof = arg_guard::pattern_guard(prog, FLAG, value).ok()?;
    let key = proof.expected;
    let action = Lines::resolve_tail(body, proof).ok()?;
    let mut sub = prog.clone();
    sub.imports.clear();
    sub.top = body.get(if action.is_count() { 2 } else { 1 }..)?.to_vec();
    if !lower_terminal_process_status(&mut sub) { return None; }
    Some(Operation { option: key, at: stmt.anchor(), action, tail: sub.top })
}

fn input_arms(prog: &Program, switch: &Stmt)
    -> Option<([Operation; 2], Option<checked_output::Output>, Problem)>
{
    let [first, second, invalid @ ..] = arity(switch, BinOp::Eq, 3)? else { return None };
    let arms = [operation(prog, first)?, operation(prog, second)?];
    if arms[0].option == arms[1].option || arms[0].action.is_count() == arms[1].action.is_count() {
        return None;
    }
    let (output, unsupported) = if let Some(msg) = problem(invalid) {
        (None, msg)
    } else {
        let Stmt::Assign { name, .. } = &prog.top[2] else { return None };
        let (plan, msg) = checked_output::parse(invalid, name)?;
        if arms.iter().any(|arm| arm.option == plan.numbered) { return None; }
        (Some(plan), msg)
    };
    Some((arms, output, unsupported))
}

fn parse(prog: &Program) -> Option<Choice> {
    let [check, empty, _, _, _, _, _, switch, other, rest @ ..] = prog.top.as_slice()
        else { return None };
    let [nested] = arity(check, BinOp::NotEq, 3)? else { return None };
    let usage = problem(arity(nested, BinOp::NotEq, 4)?)?;
    let (Expr::Str(text), args, block) = branch(empty, BinOp::In)? else { return None };
    if !text.is_empty() || !arg_guard::argv(args) { return None; }
    let empty = problem(block)?;
    let (arms, output, unsupported) = input_arms(prog, switch)?;
    let (literal, alert) = option(other, BinOp::NotEq)?;
    let bad_file_option = problem(alert)?;
    let file_guard = arg_guard::pattern_guard(prog, FLAG, literal).ok()?;
    let file = read_count::file_tail(rest, file_guard)?;
    Some(Choice { usage, empty, unsupported, bad_file_option, arms, file, output, listing: None, fold: None, wide: None, display: None, bare: None, pair: None, summary: None, dual: None })
}

impl Problem {
    fn emit(&self, ctx: &mut Ctx) {
        let prior = ctx.save_anchor();
        ctx.set_anchor(self.at, SegKind::Stmt, Precision::Exact, None);
        // Source text was restricted to a closed alphabet before emission;
        // only fixed diagnostic literals go here, never argv or data.
        ctx.line(&format!(r#"if sla_io_write_all(sla_io_stderr(), STR_PTR("{}\n"), {}) != 0 {{ return 2; }};"#,
            self.message, self.message.len() + 1));
        ctx.line("return 2;");
        ctx.restore_anchor(prior);
    }
}

impl Operation {
    fn emit(&self, em: &mut Emitter, ctx: &mut Ctx, fold: bool, wide: bool) -> Result<(), Diagnostic> {
        let prior = ctx.save_anchor();
        ctx.set_anchor(self.at, SegKind::Stmt, Precision::Exact, None);
        ctx.line(&format!("if __psa_selector == {} {{", self.option));
        ctx.scopes.push(ctx.vars.len());
        ctx.std_scopes.push(ctx.std_objs.len());
        ctx.indent += 1;
        self.action.emit_scan(em,ctx,fold && self.action.is_count(),wide)?;
        em.emit_linear_body(ctx, &self.tail, true)?;
        ctx.indent -= 1;
        ctx.vars.truncate(ctx.scopes.pop().unwrap());
        ctx.std_objs.truncate(ctx.std_scopes.pop().unwrap());
        ctx.line("};");
        ctx.restore_anchor(prior);
        Ok(())
    }
}

impl Choice {
    pub(super) fn resolve(prog: &Program) -> Result<Choice, Diagnostic> {
        parse(prog).or_else(|| file_listing::parse(prog)).or_else(|| folded_count::parse(prog)).or_else(|| wide_words::parse(prog)).or_else(|| display_file::parse(prog)).or_else(|| bare_stream::parse(prog)).or_else(|| mixed::parse(prog)).or_else(|| file_summary::parse(prog)).or_else(|| dual_input::parse(prog)).or_else(|| dual_input::prefixed(prog)).ok_or_else(|| eerr_at(prog.top.first().map(Stmt::anchor),
            "--checked-input: expected guarded option dispatch with two terminal stdin actions and one bounded file count"))
    }
    pub(crate) fn lower_guards(&self, prog: &mut Program) {
        // Keep only the proved file print, scalar result and final status.
        prog.top.drain(..prog.top.len() - 3);
    }
    pub(in crate::emit) fn emit(&self, em: &mut Emitter, ctx: &mut Ctx) -> Result<(), Diagnostic> {
        let prior = ctx.save_anchor();
        let source = &self.file.guard;
        ctx.set_anchor(source.count_at, SegKind::Stmt, Precision::Exact, None);
        ctx.line("let __psa_argc = sa_env_argc();");
        if self.bare.is_some() { ctx.line("if __psa_argc != 2 {"); ctx.indent+=1; }
        ctx.line("if __psa_argc != 3 {");
        ctx.line("    if __psa_argc != 4 {");
        ctx.indent += 2;
        if self.listing.is_some() { ctx.line("if __psa_argc != 5 {"); ctx.indent += 1; }
        if self.dual.is_some() { ctx.line("if __psa_argc != 6 {"); ctx.indent += 1; }
        self.usage.emit(ctx);
        if self.dual.is_some() { ctx.indent -= 1; ctx.line("};"); }
        if self.listing.is_some() { ctx.indent -= 1; ctx.line("};"); }
        ctx.indent -= 2;
        ctx.line("    };");
        ctx.line("};");
        if self.bare.is_some() { ctx.indent-=1;ctx.line("};"); }
        ctx.set_anchor(source.flag_at, SegKind::Stmt, Precision::Exact, None);
        if self.listing.is_some() {
            ctx.line("let __psa_names: bool = false;");
            ctx.line("let __psa_bad_pair: bool = false;");
        }
        if self.wide.is_some() {
            ctx.line("let __psa_key_hi: u64 = 0;");
            ctx.line("let __psa_key_mid: u64 = 0;");
        }
        if self.fold.is_some() {
            ctx.line("let __psa_fold: bool = false;");
            ctx.line("let __psa_marker: bool = false;");
        }
        if self.display.is_some() { ctx.line("let __psa_display_result: i32 = -1;"); }
        let stopped = self.display.as_ref().and_then(|p|p.stdin.as_ref());
        if let Some(control) = stopped { control.declare(ctx); }
        if let Some(pair) = &self.pair { pair.declare(ctx); }
        if self.summary.is_some() { ctx.line("let __psa_summary_result: i32 = -1;"); }
        if self.dual.is_some() { ctx.line("let __psa_dual_result: i32 = 2;"); }
        for line in OPEN.lines() { ctx.line(line); }
        if let Some(dual) = &self.dual {
            ctx.set_anchor(dual.at, SegKind::Stmt, Precision::Exact, None);
            ctx.line("if __psa_argc == 6 {");
            ctx.line("    __psa_dual_result = __psa_dual_select(__psa_doc);");
            ctx.line("} else {");
            ctx.indent += 1;
        }
        if let Some(bare) = &self.bare { bare.select(ctx); }
        if let Some(summary) = &self.summary {
            ctx.set_anchor(summary.at, SegKind::Stmt, Precision::Exact, None);
            summary.select(ctx);
            ctx.line("if __psa_summary_result < 0 {");
            ctx.indent += 1;
        }
        if let Some(pair) = &self.pair { pair.select(ctx); }
        if let Some(control) = stopped { control.select(ctx); ctx.indent += 1; }
        if let Some(display) = &self.display {
            ctx.set_anchor(display.action_at, SegKind::Stmt, Precision::Exact, None);
            ctx.line("                __psa_display_result = __psa_file_display(__psa_doc, __psa_argc);");
            ctx.line("                if __psa_display_result < 0 {");
            ctx.indent += 1;
        }
        if let Some(plan) = &self.listing {
            ctx.indent += 4;
            plan.select(ctx, &self.file, self.wide.as_ref());
            if let Some(fold) = &self.fold { fold.decide(ctx); }
            ctx.indent -= 4;
        } else {
            ctx.set_anchor(source.pattern_at, SegKind::Stmt, Precision::Exact, None);
            ctx.line(&format!("                __psa_in_key = __psa_input_at(__psa_doc, 2, {});", source.width));
            ctx.line("                if __psa_in_key != 0 {");
            ctx.line("                    __psa_selector = __psa_input_at(__psa_doc, 1, 8);");
            ctx.set_anchor(self.file.read_at, SegKind::Stmt, Precision::Exact, None);
            ctx.line("                    if __psa_argc == 4 {");
            ctx.line(&format!("                        if __psa_selector == {} {{", source.expected));
            ctx.line(&format!("                            __psa_observed = __psa_count_path(__psa_doc, __psa_in_key, {}, {}, {});",
                self.file.path_limit, self.file.cap, self.file.limit));
            for line in END_COUNT.lines() { ctx.line(line); }
        }
        if self.display.is_some() {
            ctx.indent -= 1;
            ctx.line("                };");
        }
        if stopped.is_some() { ctx.indent -= 1;ctx.line("                };"); }
        if self.pair.is_some() { ctx.indent-=1;ctx.line("};"); }
        if self.summary.is_some() { ctx.indent -= 1; ctx.line("};"); }
        if self.bare.is_some() { ctx.indent-=1;ctx.line("                };"); }
        if self.dual.is_some() { ctx.indent -= 1; ctx.line("};"); }
        for line in CLOSE.lines() { ctx.line(line); }
        ctx.line("if __psa_missing {");
        ctx.indent += 1;
        self.empty.emit(ctx);
        ctx.indent -= 1;
        ctx.line("};");
        if let Some(dual) = &self.dual {
            ctx.set_anchor(dual.at, SegKind::Stmt, Precision::Exact, None);
            ctx.line("if __psa_argc == 6 { return __psa_dual_result; };");
        }
        if let Some(bare) = &self.bare { bare.finish(ctx); }
        if let Some(summary) = &self.summary {
            ctx.set_anchor(summary.at, SegKind::Stmt, Precision::Exact, None);
            ctx.line("if __psa_summary_result >= 0 { return __psa_summary_result; };");
        }
        if let Some(pair) = &self.pair { pair.finish(ctx); }
        if let Some(control) = stopped { control.finish(ctx); }
        if let Some(display) = &self.display {
            ctx.set_anchor(display.action_at, SegKind::Stmt, Precision::Exact, None);
            ctx.line("if __psa_display_result >= 0 { return __psa_display_result; };");
        }
        if let Some(plan) = &self.listing { plan.refuse(ctx); }
        ctx.line("if __psa_in_key == 0 { return 2; };");
        if let Some(fold) = &self.fold {
            fold.select_stream(ctx,self.wide.is_some());
            ctx.line("if __psa_stream {");
        } else {
            ctx.line("if __psa_argc == 3 {");
        }
        ctx.indent += 1;
        if self.wide.is_some() {
            for line in wide_words::SCALE.lines() { ctx.line(line); }
        } else { arg_guard::Guard::emit_scale(ctx); }
        for arm in &self.arms { arm.emit(em, ctx, self.fold.is_some(), self.wide.is_some())?; }
        if let Some(action) = &self.output { action.emit(ctx); }
        self.unsupported.emit(ctx);
        ctx.indent -= 1;
        ctx.line("};");
        if let Some(plan) = &self.listing { plan.finish(ctx); }
        ctx.line(&format!("if __psa_selector != {} {{", source.expected));
        ctx.indent += 1;
        self.bad_file_option.emit(ctx);
        ctx.indent -= 1;
        ctx.line("};");
        self.file.emit_count(em, ctx)?;
        ctx.restore_anchor(prior);
        Ok(())
    }
}

impl Choice {
    pub(crate) fn prints_lines(&self) -> bool { self.output.is_some() }
}

pub(super) fn helpers(choice: &Choice) -> String {
    let output = choice.prints_lines();
    if choice.listing.is_some() {
        let project = choice.dual.as_ref().is_some_and(|v| v.prefix.is_some());
        let render = choice.display.as_ref().map(|d| d.helpers(project)).unwrap_or_default();
        let bare = choice.bare.as_ref().map(|p|p.helper()).unwrap_or_default();
        let pair = choice.pair.as_ref().map(|p|p.helpers()).unwrap_or_default();
        let summary = choice.summary.as_ref().map(|s|s.helpers(project)).unwrap_or_default();
        let dual = choice.dual.as_ref().map(|s|s.helpers()).unwrap_or_default();
        return [arg_guard::COMMON, read_count::FILE_CORE, file_listing::PATH,
            if choice.fold.is_some() { folded_count::FOLD } else { "" },
            if output { checked_output::ACTION } else { "" }, render.as_str(),bare.as_str(),pair.as_str(),summary.as_str(),dual.as_str()].concat();
    }
    [arg_guard::COMMON, read_count::FILE_CORE,
     "fn __psa_count_path(doc: u64, key: u64, path_width: u64, cap: u64, limit: i64) -> i64 {\n",
     read_count::FILE_CHILD, if output { checked_output::ACTION } else { "" }].concat()
}

// Only one snapshot. Validate the true count first. A short decoded list
// rejects the command before any stream or file access; it cannot identify
// which empty operand was dropped. No borrowed JSON bytes escape.
const OPEN: &str = r#"let __psa_selector: u64 = 0;
let __psa_in_key: u64 = 0;
let __psa_observed: i64 = -1;
let __psa_missing: bool = false;
let __psa_input_ok: bool = false;
let __psa_env = sa_env_args_json();
if __psa_env == 0 { return 2; };
let __psa_doc: u64 = 0;
let __psa_env_size = sa_env_buffer_len(__psa_env);
if __psa_env_size > 0 {
    let __psa_json = sa_env_buffer_data(__psa_env);
    __psa_doc = sa_json_parse(__psa_json, __psa_env_size);
};
if __psa_doc == 0 {
    let __psa_env_invalid = sa_env_buffer_free(__psa_env);
    if __psa_env_invalid != 0 { return 2; };
    return 2;
};
    if sa_json_is_array(__psa_doc) {
        let __psa_items: u64 = 0;
        if sa_json_value_count(__psa_doc, &__psa_items) == 0 {
            if __psa_items < __psa_argc { __psa_missing = true; };
            if __psa_items == __psa_argc {
"#;

const END_COUNT: &str = r#"                        };
                    };
                };
"#;
const CLOSE: &str = r#"            };
        };
    };
    let __psa_released: Result<i32, i32> = sa_json_free(__psa_doc);
    match __psa_released {
        Ok(rc) => { if rc == 0 { __psa_input_ok = true; }; },
        Err(code) => { __psa_input_ok = false; },
    };
let __psa_env_closed = sa_env_buffer_free(__psa_env);
if __psa_env_closed != 0 { return 2; };
if !__psa_input_ok { return 2; };
"#;
