//! Optional terminal, one-pattern stdin action. This profile uses the
//! already checked bounded read and line write, not a path, subprocess,
//! raw descriptor or second input. The source guards are part of the
//! acceptance contract, including the larger complete-input NUL policy.
use super::{arg_guard,arity,branch,problem,direct,display_file,checked_output::*,
    Choice,Problem,Program,Ctx,Stmt,Expr,BinOp,SegKind,Precision,SourceAnchor};
use super::super::line_consumer::member;
use crate::ast::UnOp;
use std::fmt::Write;

pub(super) struct Bare {
    word:i64,
    cap:i64,
    at:SourceAnchor,
    unsupported:Problem,
    notice:String,
}
fn test(s:&Stmt)->Option<(&Expr,&[Stmt])> {
    let Stmt::If { arms,els:None,.. }=s else { return None };
    let [(term,body)]=arms.as_slice() else { return None };
    Some((term,body))
}
fn message(stmt:&Stmt,binary:&str,found:&str)->Option<String> {
    let (yes,[check])=test(stmt)? else { return None };
    let (hit,[report])=test(check)? else { return None };
    if !direct(yes,binary) || !direct(hit,found) { return None; }
    let Stmt::ExprStmt { value:Expr::Call(func,args,kw,_),.. }=report else { return None };
    let [Expr::Str(text)]=args.as_slice() else { return None };
    let [(name,Expr::Attr(obj,attr,_))]=kw.as_slice() else { return None };
    if !direct(func,"print") || name!="file" || !direct(obj,"sys") || attr!="stderr"
        || !(1..=96).contains(&text.len())
        || !text.bytes().all(|v|v.is_ascii_alphanumeric() || b" :_-().".contains(&v)) { return None; }
    Some(text.clone())
}
pub(super) fn parse(prog:&Program)->Option<Choice> {
    let [entry,rest @ ..]=prog.top.as_slice() else { return None };
    let [lost,bind,ascii,printable,width,bad,read,size,valid,marker,init,scan,msg,stop]
        = arity(entry,BinOp::Eq,2)? else { return None };
    let (Expr::Str(term),args,fail)=branch(lost,BinOp::In)? else { return None };
    if !term.is_empty() || !arg_guard::argv(args) { return None; }
    let empty=problem(fail)?;
    let (token,slot)=assignment(bind)?;
    let word=bound(width,token)?;
    if !arg_guard::at(slot,1) || !(1..=8).contains(&word)
        || !method(arg_guard::negated(ascii)?,token,"isascii")
        || !method(arg_guard::negated(printable)?,token,"isprintable") { return None; }
    let (Expr::MethodCall { obj,method:prefix,args },error)=test(bad)? else { return None };
    if obj!=token || prefix!="startswith"
        || !matches!(args.as_slice(),[Expr::Str(s)] if s=="-") { return None; }
    let unsupported=problem(error)?;
    let (data,reader)=assignment(read)?;
    let cap=bound(size,data)?;
    if !(1..=262144).contains(&cap) || read_size(reader)?!=cap+1
        || !method(arg_guard::negated(valid)?,data,"isascii") { return None; }
    let (binary,Expr::Bin { left,op:BinOp::In,right,hoisted_setup:false })=assignment(marker)? else { return None };
    if !matches!(left.as_ref(),Expr::Bytes(zero) if zero.as_slice()==[0]) || !direct(right,data) { return None; }
    let (found,Expr::Bool(false))=assignment(init)? else { return None };
    let Stmt::ForEach { vars,iter,body,has_direct_continue:false,els:None,.. }=scan else { return None };
    let [line]=vars.as_slice() else { return None };
    if !matches!(iter,Expr::MethodCall {obj,method,args} if obj==data && method=="split"
        && matches!(args.as_slice(),[Expr::Bytes(eol)] if eol==b"\n")) { return None; }
    let [select]=body.as_slice() else { return None };
    let (predicate,[display,set])=test(select)? else { return None };
    let (Expr::Unary(UnOp::Not,flag),[write])=test(display)? else { return None };
    if !member(predicate,token,line) || !direct(flag,binary)
        || !decoded(printed(write)?,line) || !bool_bind(set,found,true)
        || !output_status(stop,found) { return None; }
    let notice=message(msg,binary,found)?;
    let mut seen=std::collections::HashSet::new();
    for id in [token,data,binary,found,line.as_str()] {
        if id.starts_with("__") || !id.is_ascii() || !seen.insert(id)
            || matches!(id,"sys"|"print"|"len"|"str"|"open"|"OSError"|"SystemExit") { return None; }
    }
    // Every admitted branch exits. Other argument counts must still pass
    // the existing independently verified, non-bare program unchanged.
    let mut tail=prog.clone();
    tail.top=rest.to_vec();
    let mut plan=display_file::parse(&tail)?;
    if plan.empty.message!=empty.message || plan.unsupported.message!=unsupported.message { return None; }
    plan.bare=Some(Bare { word,cap,at:entry.anchor(),unsupported,notice });
    Some(plan)
}
impl Bare {
    pub(super) fn select(&self,ctx:&mut Ctx) {
        ctx.set_anchor(self.at,SegKind::Stmt,Precision::Exact,None);
        ctx.line("                if __psa_argc == 2 {");
        ctx.line(&format!("                    __psa_in_key = __psa_input_at(__psa_doc, 1, {});", self.word));
        ctx.line("                } else {");
        ctx.indent+=1;
    }
    pub(super) fn finish(&self,ctx:&mut Ctx) {
        ctx.set_anchor(self.at,SegKind::Stmt,Precision::Exact,None);
        ctx.line("if __psa_argc == 2 {");
        ctx.indent+=1;
        ctx.line("if __psa_in_key == 0 { return 2; };");
        ctx.line("let __psa_first = __psa_in_key;");
        ctx.line("while __psa_first >= 256 { __psa_first = __psa_first / 256; }");
        ctx.line("if __psa_first == 45 {");
        ctx.indent+=1;
        self.unsupported.emit(ctx);
        ctx.indent-=1;
        ctx.line("};");
        ctx.line("return __psa_bare_stdin(__psa_in_key);");
        ctx.indent-=1;
        ctx.line("};");
    }
    pub(super) fn helper(&self)->String {
        // Exactly cap+1 bytes, one call site for the checked read, and
        // one owned buffer. The NUL decision precedes *every* output.
        let mut s=String::from("fn __psa_bare_stdin(key: u64) -> i32 {\n    if key == 0 { return 2; };\n    let h = sla_io_stdin();\n");
        writeln!(s,"    let cap: u64 = {};",self.cap).unwrap();
        writeln!(s,"    let data = [0u8; {}];",self.cap+1).unwrap();
        s.push_str("    let has_nul: bool = false;\n");
        s.push_str(CAPTURE);
        s.push_str("        if value == 0 { has_nul = true; };\n");
        s.push_str(SCALE);
        s.push_str(BEGIN_LINE);
        s.push_str("                if has_nul {\n");
        writeln!(s,r#"                    if sla_io_write_all(sla_io_stderr(), STR_PTR("{}\n"), {}) != 0 {{ return 2; }};"#,self.notice,self.notice.len()+1).unwrap();
        s.push_str("                    return 0;\n                };\n");
        s.push_str(WRITE_LINE);
        s
    }
}
