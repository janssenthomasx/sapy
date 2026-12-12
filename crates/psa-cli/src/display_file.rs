//! A closed single-input rendering consumer. It shares the proven
//! read-only whole-file shape and the printable byte-word semantics.
//! No regular-expression, directory, binary or unbounded stream claim.
use super::{arg_guard, arity, branch, direct, exit, folded_count::packed,
    read_count, wide_words, checked_output::*, Choice, Program, Stmt, Expr, BinOp};
use super::super::line_consumer::member;
use crate::ast::UnOp;
use std::fmt::Write;
pub(super) struct Display {
    pub(super) action_at: super::SourceAnchor,
    flags: Vec<u64>,
    number: Vec<u64>,
    fold: Vec<u64>,
    separated: Separated,
    pub(super) stdin: Option<StdinChoice>,
    notice: Option<BinaryNotice>,
    quoted: Vec<u64>,
    dotted: Option<String>,
    extended: Option<i64>,
    stop: u64,
    input: u64,
    word_limit: i64,
    path_limit: i64,
    cap: i64,
}
// A barrier puts every subsequent operand beyond option parsing. The source
// explicitly decides whether a given arity reads the borrowed stream instead
// of the named file. No input is opened before this decision.
pub(super) struct StdinChoice {
    at: super::SourceAnchor,
    modes: Vec<u64>,
    numbered: u64,
    stop: u64,
    width: i64,
    cap: i64,
}
impl StdinChoice {
    fn resolve(stmt: &Stmt, first: &str) -> Option<Self> {
        let [request] = arity(stmt, BinOp::Eq, 4)? else { return None };
        let (valid,[guard]) = one(request)? else { return None };
        let modes = options(valid,first)?;
        let (slot,Expr::Str(separator),body) = branch(guard,BinOp::Eq)? else { return None };
        if !arg_guard::at(slot,2) { return None; }
        let stop = packed(separator)?;
        let [bind,ascii,printable,size,number,rest @ ..] = body else { return None };
        let (term,arg) = assignment(bind)?;
        if !arg_guard::at(arg,3) || !method(arg_guard::negated(ascii)?,term,"isascii")
            || !method(arg_guard::negated(printable)?,term,"isprintable") { return None; }
        let width = bound(size,term)?;
        if !(1..=8).contains(&width) { return None; }
        let (mode,Expr::Bin { left,op: BinOp::Eq,right,hoisted_setup: false }) = assignment(number)?
            else { return None };
        let Expr::Str(spelling) = right.as_ref() else { return None };
        if !direct(left,first) { return None; }
        let numbered = packed(spelling)?;
        if !modes.contains(&numbered) { return None; }
        let cap = checked_body(rest,first,term,mode)?;
        Some(Self { at: guard.anchor(),modes,numbered,stop,width,cap })
    }
    pub(super) fn declare(&self,ctx: &mut super::Ctx) {
        ctx.line("let __psa_stopped_input: bool = false;");
        ctx.line("let __psa_stopped_number: bool = false;");
        ctx.line("let __psa_stopped_key: u64 = 0;");
    }
    pub(super) fn select(&self,ctx: &mut super::Ctx) {
        ctx.set_anchor(self.at,super::SegKind::Stmt,super::Precision::Exact,None);
        ctx.line("                if __psa_argc == 4 {");
        ctx.line("                    let __psa_stopped_option = __psa_input_at(__psa_doc, 1, 8);");
        ctx.line("                    let __psa_stopped_ok: bool = false;");
        for mode in &self.modes {
            ctx.line(&format!("                    if __psa_stopped_option == {mode} {{ __psa_stopped_ok = true; }};"));
        }
        ctx.line("                    if __psa_stopped_ok {");
        ctx.line(&format!("                        if __psa_input_at(__psa_doc, 2, 8) == {} {{",self.stop));
        ctx.line("                            __psa_stopped_input = true;");
        ctx.line(&format!("                            __psa_stopped_number = __psa_stopped_option == {};",self.numbered));
        ctx.line(&format!("                            __psa_stopped_key = __psa_input_at(__psa_doc, 3, {});",self.width));
        ctx.line("                        };");
        ctx.line("                    };");
        ctx.line("                };");
        ctx.line("                if !__psa_stopped_input {");
    }
    pub(super) fn finish(&self,ctx:&mut super::Ctx) {
        ctx.set_anchor(self.at,super::SegKind::Stmt,super::Precision::Exact,None);
        ctx.line("if __psa_stopped_input {");
        ctx.line("    if __psa_stopped_key == 0 { return 2; };");
        ctx.line(&format!("    return __psa_line_output(__psa_stopped_key, __psa_stopped_number, {});",self.cap));
        ctx.line("};");
    }
}
enum Separated {
    Plain(u64),
    Flags(Vec<u64>),
}
impl Separated {
    fn emit(&self,plan:&Display,raw:&mut String,project:bool) {
        match self {
            Self::Plain(literal) => writeln!(raw,"        if __psa_input_at(__psa_doc, 1, 8) != {} {{ return -1; }};",literal).unwrap(),
            Self::Flags(list) => {
                let slot = if project { "argc - 4" } else { "1" };
                writeln!(raw,"        let option = __psa_input_at(__psa_doc, {slot}, 8);\n        let accepted: bool = false;").unwrap();
                for candidate in list {
                    writeln!(raw,"        if option == {candidate} {{ accepted = true; }};").unwrap();
                }
                raw.push_str("        if !accepted { return -1; };\n");
                for (set,name) in [(&plan.number,"numbered"),(&plan.fold,"folded")] {
                    for flag in set {
                        if list.contains(flag) {
                            writeln!(raw,"        if option == {flag} {{ {name} = true; }};").unwrap();
                        }
                    }
                }
            }
        }
    }
}

pub(super) fn one(stmt: &Stmt) -> Option<(&Expr, &[Stmt])> {
    let Stmt::If { arms, els: None, .. } = stmt else { return None };
    let [(term, body)] = arms.as_slice() else { return None };
    Some((term, body))
}
fn mark(body: &[Stmt], id: &str) -> Option<()> {
    let [stmt] = body else { return None };
    bool_bind(stmt,id,true).then_some(())
}
pub(super) fn has_dash(e: &Expr, var: &str) -> bool {
    matches!(e, Expr::MethodCall { obj, method, args } if obj == var && method == "startswith"
        && matches!(args.as_slice(), [Expr::Str(ch)] if ch == "-"))
}
pub(super) fn arity_expr(e: &Expr, width: i64) -> bool {
    matches!(e, Expr::Bin { left, op: BinOp::Eq, right, hoisted_setup: false }
        if arg_guard::length(left).is_some_and(arg_guard::argv) && matches!(right.as_ref(), Expr::Int(n) if *n == width))
}
pub(super) fn tail(expr: &Expr, offset: i64) -> bool {
    let Expr::Index(obj, index, _) = expr else { return false };
    arg_guard::argv(obj) && matches!(index.as_ref(),
        Expr::Bin { left, op: BinOp::Sub, right, hoisted_setup: false }
        if arg_guard::length(left).is_some_and(arg_guard::argv)
            && matches!(right.as_ref(), Expr::Int(k) if *k == offset))
}
pub(super) fn options(e: &Expr, name: &str) -> Option<Vec<u64>> {
    let Expr::Bin { left, op: BinOp::In, right, hoisted_setup: false } = e else { return None };
    let Expr::ListLit(items) = right.as_ref() else { return None };
    if !direct(left,name) || !(1..=16).contains(&items.len()) { return None; }
    let mut flags = Vec::new();
    for arg in items {
        let Expr::Str(spelling) = arg else { return None };
        let word = packed(spelling)?;
        if flags.contains(&word) { return None; }
        flags.push(word);
    }
    Some(flags)
}
pub(super) fn lowered(stmt: &Stmt, cond: &str, into: &str, from: &str) -> Option<()> {
    let (test, [set]) = one(stmt)? else { return None };
    let (dest,value) = assignment(set)?;
    (direct(test,cond) && dest == into && method(value,from,"lower")).then_some(())
}
fn route(test: &Stmt, first: &str, activated: &str) -> Option<(Vec<u64>,Separated,u64,u64)> {
    let Stmt::If { arms, els: Some(tail), .. } = test else { return None };
    let [(small, short), (medium, standard)] = arms.as_slice() else { return None };
    if !arity_expr(small,3) || !arity_expr(medium,4) { return None; }
    let [plain] = short.as_slice() else { return None };
    let (Expr::Unary(UnOp::Not, obj), [not_input]) = one(plain)? else { return None };
    if !has_dash(obj,first) { return None; }
    let (slot,Expr::Str(input), selected) = branch(not_input,BinOp::NotEq)? else { return None };
    if !arg_guard::at(slot,2) { return None; }
    mark(selected,activated)?;
    let [switch] = standard.as_slice() else { return None };
    let (flags,selected) = one(switch)?;
    let flags = options(flags,first)?;
    mark(selected,activated)?;
    let [extra] = tail.as_slice() else { return None };
    let (condition,[separator]) = one(extra)? else { return None };
    let separated = if let Expr::Bin { left,op:BinOp::Eq,right,hoisted_setup:false } = condition {
        let Expr::Str(literal) = right.as_ref() else { return None };
        if !direct(left,first) { return None; }
        Separated::Plain(packed(literal)?)
    } else {
        let additional = options(condition,first)?;
        if !additional.iter().all(|x|flags.contains(x)) { return None; }
        Separated::Flags(additional)
    };
    let (other, Expr::Str(stop),selected) = branch(separator,BinOp::Eq)? else { return None };
    if !arg_guard::at(other,2) { return None; }
    mark(selected,activated)?;
    Some((flags,separated,packed(stop)?,packed(input)?))
}
// An ASCII-only binary policy for the *display* operation. Both the
// source and the target inspect the complete bounded input before they
// print. A zero anywhere suppresses ordinary line output. The count and
// listing roles, and the ordinary stdout grammar, are independent.
struct BinaryNotice {
    prefix: String,
    suffix: String,
}
fn exact_dash(test: &Expr, obj: &str, method_name: &str) -> bool {
    matches!(test,Expr::MethodCall { obj: var, method, args } if var == obj && method == method_name
        && matches!(args.as_slice(),[Expr::Str(s)] if s=="-"))
}
pub(super) fn allowed_file<'a>(name:&str,ascii:&Stmt,scope:&'a Stmt) -> Option<(&'a str,Option<String>)> {
    let (scope,dotted) = if let Some((expr, Expr::Str(literal), [normal])) = branch(scope,BinOp::NotEq) {
        let (stem,ext) = literal.split_once('.')?;
        // This admits only an exact non-hidden ASCII basename authored in
        // the program, never a pattern or a directory. The fixture names
        // are not embedded in the compiler. The host permission still applies.
        if !direct(expr,name) || literal.len() > 64 || [stem,ext].iter()
            .any(|v|v.is_empty() || !v.bytes().all(|b|b.is_ascii_alphanumeric())) {
            return None;
        }
        (normal,Some(literal.clone()))
    } else { (scope,None) };
    if !method(arg_guard::negated(ascii)?,name,"isascii") { return None; }
    let (Expr::Unary(UnOp::Not,neg),[count,start,end,replace,guard]) = one(scope)? else { return None };
    if !method(neg,name,"isalnum") { return None; }
    let (lhs,Expr::Int(1)) = arg_guard::comparison(count,BinOp::NotEq)? else { return None };
    if !exact_dash(lhs,name,"count") { return None; }
    for (test,expected) in [(start,"startswith"),(end,"endswith")] {
        let (cond,[abort]) = one(test)? else { return None };
        if !exact_dash(cond,name,expected) { return None; }
        exit(abort,2)?;
    }
    let (letters,Expr::MethodCall { obj,method: function,args }) = assignment(replace)? else { return None };
    if obj!=name || function!="replace"
        || !matches!(args.as_slice(),[Expr::Str(ch),Expr::Str(nil)] if ch=="-" && nil.is_empty())
        || !method(arg_guard::negated(guard)?,letters,"isalnum") { return None; }
    Some((letters,dotted))
}
fn marked_buffer<'a>(test:&'a Stmt,data:&str) -> Option<&'a str> {
    let (binary,Expr::Bin {left,op: BinOp::In,right,hoisted_setup:false}) = assignment(test)? else { return None };
    (matches!(left.as_ref(),Expr::Bytes(word) if word.as_slice()==[0]) && direct(right,data)).then_some(binary)
}
impl BinaryNotice {
    fn resolve(stmt:&Stmt,filename:&str,binary:&str,matched:&str)->Option<Self> {
        let (condition,[has_match]) = one(stmt)? else { return None };
        let (hit,[message]) = one(has_match)? else { return None };
        if !direct(condition,binary)||!direct(hit,matched) { return None; }
        let Stmt::ExprStmt { value:Expr::Call(func,args,kw,_),.. } = message else { return None };
        let [combined] = args.as_slice() else { return None };
        let [(output,Expr::Attr(object,field,_))] = kw.as_slice() else { return None };
        if !direct(func,"print") || output!="file" || !direct(object,"sys") || field!="stderr" { return None; }
        let (left,Expr::Str(suffix))=add(combined)? else { return None };
        let (Expr::Str(prefix),name)=add(left)? else { return None };
        if !direct(name,filename) { return None; }
        // Never interpolate runtime data into emitted code; restrict both
        // literal fragments to a small printable, non-escaping alphabet.
        for text in [prefix,suffix] {
            if !(1..=64).contains(&text.len())
                || !text.bytes().all(|v|v.is_ascii_alphanumeric() || b" :_-.".contains(&v)) { return None; }
        }
        Some(Self { prefix: prefix.clone(),suffix:suffix.clone() })
    }
    fn emit(&self,raw:&mut String) {
        // Internal discriminator 3 never becomes a program exit status.
        // The file read is already released; the remaining local bytes
        // contain exactly the checked, unmodified basename, not a pointer.
        raw.push_str("    if answer == 3 {\n        let err = sla_io_stderr();\n");
        writeln!(raw,r#"        if sla_io_write_all(err, STR_PTR("{}"), {}) != 0 {{ return 2; }};"#,self.prefix,self.prefix.len()).unwrap();
        raw.push_str("        if sla_io_write_all(err, PTR_BYTE_ADD(&original, 0), n) != 0 { return 2; };\n");
        writeln!(raw,r#"        if sla_io_write_all(err, STR_PTR("{}\n"), {}) != 0 {{ return 2; }};"#,self.suffix,self.suffix.len()+1).unwrap();
        raw.push_str("        return 0;\n    };\n");
    }
}
// Only the original byte-for-byte spelling is used for the host read.
// A quoted source literal may contain a leading dash. For all other
// names the unchanged alphanumeric and interior-dash tests still apply.
macro_rules! checked_name {
    ($start:literal, $end:literal) => { concat!(r#"    let dash: bool = false;
    while i < n {
        let b = sa_string_code_point_at(path, n, i);
        if b == 45 {
"#, $start, r#"            if dash { return 2; };
            if i == 0 { return 2; };
            if i + 1 >= n { return 2; };
            dash = true;
"#, $end, r#"        } else {
            if b < 48 { return 2; };
            if b > 122 { return 2; };
            if b > 57 { if b < 65 { return 2; }; };
            if b > 90 { if b < 97 { return 2; }; };
        };
        original[i as i64] = b as u8;
        i = i + 1;
    }
"#) };
}
pub(super) fn check_name(raw:&mut String, quoted:bool, dotted:Option<&str>, extended:Option<i64>) {
    raw.push_str("    if n > 64 { return 2; };\n    let original = [0u8; 64];\n");
    if let Some(literal) = dotted {
        writeln!(raw,"    if n == {} {{",literal.len()).unwrap();
        raw.push_str("        let identical: bool = true;\n");
        for (i,b) in literal.bytes().enumerate() {
            writeln!(raw,"        if sa_string_code_point_at(path, n, {i}) != {b} {{ identical = false; }};").unwrap();
        }
        // Only skip the ordinary syntax guard after verifying every byte.
        // The original spelling, including its dot, is used for the read.
        raw.push_str("        if identical {\n");
        if let Some(limit) = extended { writeln!(raw, "            cap = {limit};").unwrap(); }
        raw.push_str("            while i < n {\n                original[i as i64] = sa_string_code_point_at(path, n, i) as u8;\n                i = i + 1;\n            }\n        };\n    };\n");
    }
    raw.push_str(if quoted { QUOTED_NAME } else { CHECK_NAME });
}
const CHECK_NAME: &str = checked_name!("", "");
const QUOTED_NAME: &str = checked_name!("            if !literal {\n", "            };\n");

pub(super) fn parse(prog: &Program) -> Option<Choice> {
    let [_,_,option,remainder @ ..] = prog.top.as_slice() else { return None };
    let (first,slot) = assignment(option)?;
    if !arg_guard::at(slot,1) { return None; }
    let (stdin,suffix) = match remainder {
        [first_if @ Stmt::If { .. }, rest @ ..] => (Some(StdinChoice::resolve(first_if,first)?),rest),
        _ => (None,remainder),
    };
    let [init,test,action,..] = suffix else { return None };
    let (activated,Expr::Bool(false)) = assignment(init)? else { return None };
    let (flags,separated,stop,input) = route(test,first,activated)?;
    match (&stdin,&separated) {
        (Some(control),Separated::Flags(g)) if control.stop == stop && !g.contains(&stop)
            && control.modes.iter().all(|x| g.contains(x)) => (),
        (None,Separated::Plain(_)) => (),
        _ => return None,
    }
    let (enabled,body) = one(action)?;
    if !direct(enabled,activated) { return None; }
    let [word_at,path_at,letter,printable,length,num,ignore,modes,after @ ..] = body else { return None };
    let (dash,digits,lower,reading) = match &separated {
        Separated::Plain(_) => {
            let [dash,digits,lower] = arity(modes,BinOp::Eq,4)? else { return None };
            (dash,digits,lower,after)
        }
        Separated::Flags(_) => {
            let [dash] = arity(modes,BinOp::Eq,4)? else { return None };
            let [mode,reading @ ..] = after else { return None };
            let [digits,lower] = arity(mode,BinOp::NotEq,3)? else { return None };
            (dash,digits,lower,reading)
        }
    };
    let [ascii,candidate,rest @ ..] = reading else { return None };
    let (alnum, guarded, rest) = if matches!(candidate, Stmt::If { .. }) {
        (candidate, None, rest)
    } else {
        // A fixed literal set can be considered only for a standalone
        // end-of-options marker and only in the final file operand.
        let [by_arity, fallback, tail @ ..] = rest else { return None };
        let (tag, Expr::Bool(false)) = assignment(candidate)? else { return None };
        let [by_mode] = arity(by_arity, BinOp::Eq, 4)? else { return None };
        let (selected, Expr::Str(mark), [check]) = branch(by_mode, BinOp::Eq)? else { return None };
        if !direct(selected,first) || mark != "--" || packed(mark)? != stop || !flags.contains(&stop) { return None; }
        let (test, [hit]) = one(check)? else { return None };
        if !bool_bind(hit,tag,true) { return None; }
        let (Expr::Unary(UnOp::Not,neg), [normal]) = one(fallback)? else { return None };
        if !direct(neg,tag) { return None; }
        (normal, Some((test,tag)), tail)
    };
    let [path_cap,reader,check,validate,nul,folding,counter,matched,scan,last @ ..] = rest else { return None };
    let (diagnostic,status) = match last {
        [status] => (None,status),
        [message,status] if stdin.is_some() => (Some(message),status),
        _ => return None,
    };
    let (key,word) = assignment(word_at)?;
    let (filename,path) = assignment(path_at)?;
    if !tail(word,2) || !tail(path,1)
        || !method(arg_guard::negated(letter)?,key,"isascii")
        || !method(arg_guard::negated(printable)?,key,"isprintable") { return None; }
    let word_limit = bound(length,key)?;
    if !(1..=24).contains(&word_limit) { return None; }
    let (numbered,Expr::Bool(false)) = assignment(num)? else { return None };
    let (folded,Expr::Bool(false)) = assignment(ignore)? else { return None };
    let (which, Expr::Str(barrier),[prefix]) = branch(dash,BinOp::NotEq)? else { return None };
    let (starts,[abort]) = one(prefix)? else { return None };
    if !direct(which,first) || packed(barrier)? != stop || !has_dash(starts,key) { return None; }
    exit(abort,2)?;
    let (a,numbers) = assignment(digits)?;
    let (b,folds) = assignment(lower)?;
    if a != numbered || b != folded { return None; }
    let number = options(numbers,first)?;
    let fold = options(folds,first)?;
    if !number.iter().chain(fold.iter()).all(|flag|flags.contains(flag)) { return None; }
    let mut additional = Vec::new();
    let mut quoted = Vec::new();
    if let Some((test,tag)) = guarded {
        if diagnostic.is_none() { return None; }
        additional.push(tag);
        let Expr::Bin { right,.. } = test else { return None };
        let Expr::ListLit(names) = right.as_ref() else { return None };
        if names.len() > 2 { return None; }
        for item in names {
            let Expr::Str(name) = item else { return None };
            let tail = name.strip_prefix('-')?;
            if tail.is_empty() || (tail != "-" && !tail.bytes().all(|v|v.is_ascii_alphanumeric())) {
                return None;
            }
        }
        quoted = options(test,filename)?;
    }
    let mut dotted = None;
    let (stream,data,path_limit,cap,extended) = if diagnostic.is_some() {
        let (letters,spelling) = allowed_file(filename,ascii,alnum)?;
        dotted = spelling;
        additional.push(letters);
        read_count::single_reader(
            filename, path_cap, reader, check, dotted.as_deref(), !quoted.is_empty(),
        )?
    } else {
        let (fd,bytes,n,bound)=read_count::reader(filename,ascii,alnum,path_cap,reader,check,262144)?;
        (fd,bytes,n,bound,None)
    };
    // Preserve pre-existing small size classes. A larger declared
    // extent needs the whole-input binary diagnostic before rendering.
    if (65_537..read_count::SMALL_SINGLE).contains(&cap)
        || (cap > read_count::SMALL_SINGLE && diagnostic.is_none()) {
        return None;
    }
    if !method(arg_guard::negated(validate)?,data,"isascii") { return None; }
    if diagnostic.is_none() {
        let (Expr::Bytes(zero), buffer) = arg_guard::comparison(nul,BinOp::In)? else { return None };
        if zero.as_slice() != [0] || !direct(buffer,data) { return None; }
    }
    lowered(folding,folded,key,key)?;
    let (idx, Expr::Int(0)) = assignment(counter)? else { return None };
    let (hit, Expr::Bool(false)) = assignment(matched)? else { return None };
    if !output_status(status,hit) { return None; }
    let Stmt::ForEach { vars,iter,body,has_direct_continue:false,els:None,.. } = scan else { return None };
    let [row] = vars.as_slice() else { return None };
    if !matches!(iter, Expr::MethodCall{obj,method,args} if obj == data && method == "split"
        && matches!(args.as_slice(), [Expr::Bytes(sep)] if sep == b"\n")) { return None; }
    let [increment,copy,normalize,compare] = body.as_slice() else { return None };
    let (dest,value) = assignment(increment)?;
    let (prev, Expr::Int(1)) = add(value)? else { return None };
    if dest != idx || !direct(prev,idx) { return None; }
    let (scratch,unchanged) = assignment(copy)?;
    if !direct(unchanged,row) { return None; }
    lowered(normalize,folded,scratch,row)?;
    let (comparison,[display,mark]) = one(compare)? else { return None };
    if !member(comparison,key,scratch) || !bool_bind(mark,hit,true) { return None; }
    let (display,notice) = if let Some(message) = diagnostic {
        let binary = marked_buffer(nul,data)?;
        additional.push(binary);
        let (Expr::Unary(UnOp::Not,test),[show]) = one(display)? else { return None };
        if !direct(test,binary) { return None; }
        (show,Some(BinaryNotice::resolve(message,filename,binary,hit)?))
    } else { (display,None) };
    let Stmt::If { arms,els:Some(fallback),.. } = display else { return None };
    let [(decision,with_number)] = arms.as_slice() else { return None };
    let [full] = with_number.as_slice() else { return None };
    let [plain] = fallback.as_slice() else { return None };
    position_output(full,row,idx)?;
    if !direct(decision,numbered) || !decoded(printed(plain)?,row) { return None; }
    let mut declared = std::collections::HashSet::new();
    for id in [first,activated,key,filename,numbered,folded,stream,data,idx,hit,row.as_str(),scratch].into_iter().chain(additional) {
        if !id.is_ascii() || id.starts_with("__") || !declared.insert(id)
            || matches!(id,"sys"|"print"|"len"|"str"|"open"|"OSError"|"SystemExit") { return None; }
    }
    // This optional dispatch runs only once after arity and dropped-empty
    // checks. Their active path is terminal. The remaining route must pass
    // every guard of the already verified shorter program independently.
    let mut tail = prog.clone();
    tail.top.drain(2..if stdin.is_some() { 7 } else { 6 });
    let mut plan = wide_words::parse(&tail)?;
    let list = plan.listing.as_ref()?;
    let folded_options = &plan.fold.as_ref()?.selectors;
    if !plan.prints_lines() || flags.iter().any(|v|list.singles.contains(v)
        || *v == plan.file.guard.expected || folded_options.contains(v)) { return None; }
    plan.display=Some(Display { action_at: action.anchor(), flags,number,fold,separated,stdin,notice,quoted,dotted,extended,stop,input,word_limit,path_limit,cap });
    Some(plan)
}

// A slice into a host buffer cannot be handed to a mutable write API.
// Copy through the checked byte accessor. No data beyond the length is
// observed. LF fits even for the final unterminated maximum-sized line.
const START: &str = r#"fn __psa_render(data_handle: u64, __psa_in_key: u64, __psa_key_mid: u64, __psa_key_hi: u64, numbered: bool, folded: bool) -> i32 {
    let n = sa_fs_read_buffer_len(data_handle);
    if n == 0 { return 1; };
"#;
pub(super) const COPY: &str = r#"    let pos: u64 = 0;
    while pos < n {
        let code: i32 = sa_string_code_point_at(source, n, pos);
"#;
pub(super) const PLAIN: &str = r#"        if code < 1 { return 2; };
"#;
const BINARY: &str = r#"        if code < 0 { return 2; };
        if code == 0 { has_nul = true; };
"#;
pub(super) const VALIDATED: &str = r#"        if code > 127 { return 2; };
        data[pos as i64] = code as u8;
        pos = pos + 1;
    }
    data[n as i64] = 10;
"#;
pub(super) const PRINT: &str = r#"    let out_handle = sla_io_stdout();
    let decimal = [0u8; 32];
    let digits: u64 = 0;
    let i: u64 = 0;
    let start: u64 = 0;
    let __psa_line_seen: u64 = 0;
    let __psa_line_window: u64 = 0;
    let number: i64 = 1;
    let __psa_line_hit: bool = false;
    let found: bool = false;
    while i <= n {
        let __psa_line_byte = data[i as i64];
        if __psa_line_byte == 10 {
            if __psa_line_hit {
"#;
pub(super) const PRINT_DATA: &str = r#"                if start >= i { return 2; };
                if i > n { return 2; };
                if numbered {
                    digits = 0;
                    if sla_fmt_i64_into(number, 10, PTR_BYTE_ADD(&decimal, 0), 32, &digits) != 0 { return 2; };
                    if digits == 0 { return 2; };
                    if digits >= 32 { return 2; };
                    decimal[digits as i64] = 58;
                    if sla_io_write_all(out_handle, PTR_BYTE_ADD(&decimal, 0), digits + 1) != 0 { return 2; };
                };
                if sla_io_write_all(out_handle, PTR_BYTE_ADD(&data, start), i - start + 1) != 0 { return 2; };
                found = true;
            };
            __psa_line_hit = false;
            __psa_line_seen = 0;
            __psa_line_window = 0;
            start = i + 1;
            number = number + 1;
        } else if !__psa_line_hit {
            if folded {
                if __psa_line_byte >= 65 {
                    if __psa_line_byte <= 90 { __psa_line_byte = __psa_line_byte + 32; };
                };
            };
"#;
const NEXT: &str = r#"        i = i + 1;
    }
    if found { return 0; };
    return 1;
}

"#;
const REGULAR: &str = r#"fn __psa_render_regular(child: u64, key: u64, middle: u64, high: u64, numbered: bool, folded: bool"#;
pub(super) const LOAD: &str = r#"    if !sa_json_is_string(child) { return 2; };
    let n = sa_json_string_len(child);
    if n == 0 { return 2; };
    if n > path_width { return 2; };
    let path = sa_json_string_ptr(child);
    let i: u64 = 0;
"#;
const PLAIN_NAME: &str = r#"    while i < n {
        let b = sa_string_code_point_at(path, n, i);
        if b < 48 { return 2; };
        if b > 122 { return 2; };
        if b > 57 { if b < 65 { return 2; }; };
        if b > 90 { if b < 97 { return 2; }; };
        i = i + 1;
    }
"#;
const READ: &str = r#"    let h: u64 = 0;
    if sa_std_fs_read_file(path, n, cap, &h) != 0 { return 2; };
    if h == 0 { return 2; };
    let answer = __psa_render(h, key, middle, high, numbered, folded);
    if sa_fs_read_buffer_free(h) != 0 { return 2; };
"#;
const RETURNED: &str = r#"    return answer;
}

fn __psa_display_lead(doc: u64) -> i32 {
    let child: u64 = 0;
    if sa_json_array_get(doc, 1, &child) != 0 { return -1; };
    if child == 0 { return -1; };
    let lead: i32 = -1;
    if sa_json_is_string(child) {
        let len = sa_json_string_len(child);
        if len > 0 {
            let view = sa_json_string_ptr(child);
            lead = sa_string_code_point_at(view, len, 0);
        };
    };
    let released: Result<i32, i32> = sa_json_free(child);
    match released {
        Ok(rc) => { if rc != 0 { lead = -1; }; },
        Err(code) => { lead = -1; },
    };
    return lead;
}

fn __psa_file_display(__psa_doc: u64, argc: u64) -> i32 {
    let numbered: bool = false;
    let folded: bool = false;
    let reject_flag: bool = false;
    if argc == 3 {
        let lead = __psa_display_lead(__psa_doc);
        if lead < 0 { return 2; };
        if lead == 45 { return -1; };
"#;
const KEYS: &str = r#"    let __psa_in_key: u64 = 0;
    let __psa_key_mid: u64 = 0;
    let __psa_key_hi: u64 = 0;
    let __psa_key_index = argc - 2;
"#;
const APPLIED: &str = r#"    if __psa_in_key == 0 { return 2; };
    if reject_flag {
        let top = __psa_in_key;
        if __psa_key_mid != 0 { top = __psa_key_mid; };
        if __psa_key_hi != 0 { top = __psa_key_hi; };
        while top >= 256 { top = top / 256; }
        if top == 45 { return 2; };
    };
    if folded {
        __psa_in_key = __psa_lower_ascii_key(__psa_in_key);
        __psa_key_mid = __psa_lower_ascii_key(__psa_key_mid);
        __psa_key_hi = __psa_lower_ascii_key(__psa_key_hi);
    };
    let child: u64 = 0;
    if sa_json_array_get(__psa_doc, argc - 1, &child) != 0 { return 2; };
    if child == 0 { return 2; };
"#;
const READ_CALL: &str = "    let outcome = __psa_render_regular(child, __psa_in_key, __psa_key_mid, __psa_key_hi, numbered, folded";
const RELEASE: &str = r#");
    let freed: Result<i32, i32> = sa_json_free(child);
    match freed {
        Ok(rc) => { if rc != 0 { outcome = 2; }; },
        Err(code) => { outcome = 2; },
    };
    return outcome;
}

"#;
impl Display {
    pub(super) fn recognizes(&self, flag:u64, stop:u64) -> bool {
        self.stop == stop && matches!(&self.separated, Separated::Flags(items) if items.contains(&flag))
    }
    pub(super) fn helpers(&self, project:bool) -> String {
        // Only typed numbers and statically restricted diagnostic fragments enter generated text.
        let mut raw = String::from(START);
        let wide = self.extended.or_else(||
            (self.cap > read_count::SMALL_SINGLE).then_some(self.cap));
        if let Some(limit) = wide {
            super::chunked_render::emit(&mut raw,limit);
        } else {
            let storage = if self.cap == 262144 { 262144 } else { 65536 };
            writeln!(raw,"    if n > {} {{ return 2; }};",storage).unwrap();
            writeln!(raw,"    let source = sa_fs_read_buffer_data(data_handle);").unwrap();
            writeln!(raw,"    let data = [0u8; {}];",storage+1).unwrap();
            if self.notice.is_some() { raw.push_str("    let has_nul: bool = false;\n"); }
            raw.push_str(COPY);
            raw.push_str(if self.notice.is_some() { BINARY } else { PLAIN });
            for body in [VALIDATED,wide_words::SCALE,PRINT] { raw.push_str(body); }
            if self.notice.is_some() { raw.push_str("                if has_nul { return 3; };\n"); }
            for body in [PRINT_DATA,wide_words::SEARCH,NEXT] { raw.push_str(body); }
        }
        raw.push_str(REGULAR);
        if !self.quoted.is_empty() { raw.push_str(", literal: bool"); }
        raw.push_str(") -> i32 {\n");
        writeln!(raw,"    let path_width: u64 = {};",self.path_limit).unwrap();
        writeln!(raw,"    let cap: u64 = {};",self.cap).unwrap();
        raw.push_str(LOAD);
        if self.notice.is_some() {
            check_name(&mut raw,!self.quoted.is_empty(),self.dotted.as_deref(),self.extended);
        } else { raw.push_str(PLAIN_NAME); }
        raw.push_str(READ);
        if let Some(msg) = &self.notice { msg.emit(&mut raw); }
        raw.push_str(RETURNED);
        writeln!(raw,"        if __psa_input_at(__psa_doc, 2, 8) == {} {{ return -1; }};",self.input).unwrap();
        raw.push_str("    } else if argc == 4 {\n        let selected = __psa_input_at(__psa_doc, 1, 8);\n        let render: bool = false;\n");
        for (set,name) in [(&self.flags,"render"),(&self.number,"numbered"),(&self.fold,"folded")] {
            for flag in set { writeln!(raw,"        if selected == {flag} {{ {name} = true; }};").unwrap(); }
        }
        raw.push_str("        if !render { return -1; };\n");
        writeln!(raw,"        if selected != {} {{ reject_flag = true; }};",self.stop).unwrap();
        raw.push_str(if project { "    } else if argc >= 5 {\n" } else { "    } else if argc == 5 {\n" });
        self.separated.emit(self,&mut raw,project);
        let stop_at = if project { "argc - 3" } else { "2" };
        writeln!(raw,"        if __psa_input_at(__psa_doc, {stop_at}, 8) != {} {{ return -1; }};",self.stop).unwrap();
        raw.push_str("    } else { return 2; };\n");
        raw.push_str(KEYS);
        writeln!(raw,"    let __psa_key_max: u64 = {};",self.word_limit).unwrap();
        raw.push_str(wide_words::PACK_INNER);
        raw.push_str(APPLIED);
        if !self.quoted.is_empty() {
            // In the argc == 4 arm a successfully selected display flag
            // sets reject_flag iff it differs from the source barrier.
            raw.push_str("    let literal: bool = false;\n    if argc == 4 {\n        if !reject_flag {\n            let code = __psa_input_octets(child, 8);\n");
            for id in &self.quoted { writeln!(raw, "            if code == {id} {{ literal = true; }};").unwrap(); }
            raw.push_str("        };\n    };\n");
        }
        raw.push_str(READ_CALL);
        if !self.quoted.is_empty() { raw.push_str(", literal"); }
        raw.push_str(RELEASE);
        raw
    }
}
