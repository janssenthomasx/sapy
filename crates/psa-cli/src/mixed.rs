//! Chained, terminal, bounded named-file then stdin action. This code
//! adds no authorization. The *only* name is the already selected operand
//! and the second input is the existing borrowed, non-owned stream.
//! Enforce order and the printable ASCII restrictions of this source.
use super::{arg_guard,arity,branch,direct,bare_stream,read_count,checked_output::*,
    folded_count::packed,Choice,Program,Ctx,Stmt,Expr,BinOp,SegKind,Precision,SourceAnchor};
use super::super::line_consumer::member;
use crate::ast::UnOp;
use std::fmt::Write;
pub(super) struct Pair {
    marker:u64, width:i64, cap:i64, name_limit:i64,
    prefix:String, at:SourceAnchor, tail_at:SourceAnchor,
}
fn body(stmt:&Stmt)->Option<(&Expr,&[Stmt])> {
    let Stmt::If {arms,els:None,..}=stmt else { return None };
    let [(e,stmts)]=arms.as_slice() else { return None };
    Some((e,stmts))
}
fn text(data:&str,letters:&Stmt,nul:&Stmt)->Option<()> {
    if !method(arg_guard::negated(letters)?,data,"isascii") { return None; }
    let (Expr::Bytes(zero),name)=arg_guard::comparison(nul,BinOp::In)? else { return None };
    (zero.as_slice()==[0] && direct(name,data)).then_some(())
}
fn loop_body<'a>(stmt:&'a Stmt,token:&str,data:&str,found:&str)->Option<(&'a str,&'a Expr)> {
    let Stmt::ForEach { vars,iter,body:steps,has_direct_continue:false,els:None,.. }=stmt else { return None };
    let [row]=vars.as_slice() else { return None };
    if !matches!(iter,Expr::MethodCall{obj,method,args} if obj==data && method=="split"
        && matches!(args.as_slice(),[Expr::Bytes(delim)] if delim==b"\n")) { return None; }
    let [test]=steps.as_slice() else { return None };
    let (condition,[display,update])=body(test)? else { return None };
    if !member(condition,token,row)||!bool_bind(update,found,true) { return None; }
    let (prefix,suffix)=add(printed(display)?)?;
    decoded(suffix,row).then_some((row.as_str(),prefix))
}
pub(super) fn parse(prog:&Program)->Option<Choice> {
    let [_,_,_,setting,case,..]=prog.top.as_slice() else { return None };
    let (token,first)=assignment(setting)?;
    if !arg_guard::at(first,1) { return None; }
    let [last]=arity(case,BinOp::Eq,4)? else { return None };
    let (slot,Expr::Str(marker),[test])=branch(last,BinOp::Eq)? else { return None };
    if !arg_guard::at(slot,3) { return None; }
    let marker=packed(marker)?;
    let (Expr::Unary(UnOp::Not,term),steps)=body(test)? else { return None };
    if !matches!(term.as_ref(),Expr::MethodCall {obj,method,args} if obj==token && method=="startswith"
        && matches!(args.as_slice(),[Expr::Str(dash)] if dash=="-")) { return None; }
    let [letters,displayable,size,path,ascii,alnum,maxname,reader,check,text1,nul1,init,
        file_scan,input,limit,text2,nul2,input_scan,exit]=steps else { return None };
    let width=bound(size,token)?;
    if !(1..=8).contains(&width) || !method(arg_guard::negated(letters)?,token,"isascii")
        || !method(arg_guard::negated(displayable)?,token,"isprintable") { return None; }
    let (filename,second)=assignment(path)?;
    if !arg_guard::at(second,2) { return None; }
    let (source,data,name_limit,cap)=read_count::reader(filename,ascii,alnum,maxname,reader,check,65536)?;
    text(data,text1,nul1)?;
    let (found,Expr::Bool(false))=assignment(init)? else { return None };
    let (line1,prefix1)=loop_body(file_scan,token,data,found)?;
    let (name,Expr::Str(colon))=add(prefix1)? else { return None };
    if !direct(name,filename) || colon!=":" { return None; }
    let (pipe,op)=assignment(input)?;
    if bound(limit,pipe)?!=cap || read_size(op)?!=cap+1 { return None; }
    text(pipe,text2,nul2)?;
    let (line2,Expr::Str(prefix))=loop_body(input_scan,token,pipe,found)? else { return None };
    if !(1..=64).contains(&prefix.len())
        || !prefix.bytes().all(|c| c.is_ascii_alphanumeric()||b"._: ()-".contains(&c))
        || !output_status(exit,found) { return None; }
    let mut seen=std::collections::HashSet::new();
    for name in [token,filename,source,data,found,line1,pipe,line2] {
        if !name.is_ascii() || name.starts_with("__") || !seen.insert(name)
            || matches!(name,"open"|"print"|"str"|"len"|"OSError"|"SystemExit"|"sys") { return None; }
    }
    let mut tail=prog.clone();
    tail.top.remove(4);
    let mut plan=bare_stream::parse(&tail)?;
    plan.pair=Some(Pair {marker,width,cap,name_limit,prefix:prefix.clone(),
                         at:case.anchor(),tail_at:input.anchor()});
    Some(plan)
}
impl Pair {
    pub(super) fn declare(&self,ctx:&mut Ctx) {
        ctx.line("let __psa_pair_active: bool = false;");
        ctx.line("let __psa_pair_file: i32 = 2;");
    }
    pub(super) fn select(&self,ctx:&mut Ctx) {
        ctx.set_anchor(self.at,SegKind::Stmt,Precision::Exact,None);
        ctx.line("if __psa_argc == 4 {");
        ctx.line(&format!("    if __psa_input_at(__psa_doc, 3, 8) == {} {{",self.marker));
        ctx.line("        let __psa_pair_lead = __psa_display_lead(__psa_doc);");
        ctx.line("        if __psa_pair_lead != 45 {");
        ctx.line("            __psa_pair_active = true;");
        ctx.line("            if __psa_pair_lead > 0 {");
        ctx.line(&format!("                __psa_in_key = __psa_input_at(__psa_doc, 1, {});",self.width));
        ctx.line("                if __psa_in_key != 0 {");
        ctx.line("                    __psa_pair_file = __psa_mixed_file(__psa_doc, __psa_in_key);");
        ctx.line("                };");
        ctx.line("            };");
        ctx.line("        };");
        ctx.line("    };");
        ctx.line("};");
        ctx.line("if !__psa_pair_active {");
        ctx.indent+=1;
    }
    pub(super) fn finish(&self,ctx:&mut Ctx) {
        ctx.set_anchor(self.tail_at,SegKind::Stmt,Precision::Exact,None);
        ctx.line("if __psa_pair_active {");
        ctx.line("    if __psa_pair_file != 0 { if __psa_pair_file != 1 { return 2; }; };");
        ctx.line("    let __psa_pair_pipe = __psa_mixed_stdin(__psa_in_key);");
        ctx.line("    if __psa_pair_pipe == 0 { return 0; };");
        ctx.line("    if __psa_pair_pipe != 1 { return 2; };");
        ctx.line("    return __psa_pair_file;");
        ctx.line("};");
    }
    pub(super) fn helpers(&self)->String {
        let mut s=String::from(FILE);
        writeln!(s,"    let cap: u64 = {};",self.cap).unwrap();
        writeln!(s,"    let name_limit: u64 = {};",self.name_limit).unwrap();
        s.push_str(PREFIX);
        writeln!(s,"    let data = [0u8; {}];",self.cap+1).unwrap();
        s.push_str(CONTENT);
        s.push_str(SCALE);
        s.push_str(BEGIN_LINE);
        s.push_str("                if sla_io_write_all(out_handle, PTR_BYTE_ADD(&label, 0), size + 1) != 0 { return 2; };\n");
        s.push_str(WRITE_LINE);
        s.push_str(WRAP);
        writeln!(s,"    let cap: u64 = {};",self.cap).unwrap();
        writeln!(s,"    let data = [0u8; {}];",self.cap+1).unwrap();
        s.push_str(CAPTURE);
        s.push_str("        if value == 0 { return 2; };\n");
        s.push_str(SCALE);
        s.push_str(BEGIN_LINE);
        writeln!(s,r#"                if sla_io_write_all(out_handle, STR_PTR("{}"), {}) != 0 {{ return 2; }};"#,self.prefix,self.prefix.len()).unwrap();
        s.push_str(WRITE_LINE);
        s
    }
}
const FILE:&str = r#"fn __psa_mixed_named(child: u64, key: u64) -> i32 {
    if key == 0 { return 2; };
    if !sa_json_is_string(child) { return 2; };
"#;
const PREFIX:&str=r#"    let size = sa_json_string_len(child);
    if size == 0 { return 2; };
    if size > name_limit { return 2; };
    if size > 64 { return 2; };
    let path = sa_json_string_ptr(child);
    let label = [0u8; 65];
    let x: u64 = 0;
    while x < size {
        let b = sa_string_code_point_at(path, size, x);
        if b < 48 { return 2; };
        if b > 122 { return 2; };
        if b > 57 { if b < 65 { return 2; }; };
        if b > 90 { if b < 97 { return 2; }; };
        label[x as i64] = b as u8;
        x = x + 1;
    }
    label[size as i64] = 58;
"#;
const CONTENT:&str=r#"    let h: u64 = 0;
    if sa_std_fs_read_file(path, size, cap, &h) != 0 { return 2; };
    if h == 0 { return 2; };
    let n = sa_fs_read_buffer_len(h);
    let valid: bool = true;
    if n > cap {
        valid = false;
    } else if n > 0 {
        let source = sa_fs_read_buffer_data(h);
        let pos: u64 = 0;
        while pos < n {
            let code: i32 = sa_string_code_point_at(source, n, pos);
            if code < 1 {
                valid = false;
            } else if code > 127 {
                valid = false;
            } else {
                data[pos as i64] = code as u8;
            };
            pos = pos + 1;
        }
    };
    if sa_fs_read_buffer_free(h) != 0 { return 2; };
    if !valid { return 2; };
    let k: u64 = 0;
    while k < n {
        let value = data[k as i64];
"#;
const WRAP:&str=r#"fn __psa_mixed_file(doc: u64, key: u64) -> i32 {
    let child: u64 = 0;
    if sa_json_array_get(doc, 2, &child) != 0 { return 2; };
    if child == 0 { return 2; };
    let answer = __psa_mixed_named(child, key);
    let free_child: Result<i32, i32> = sa_json_free(child);
    match free_child {
        Ok(rc) => { if rc != 0 { answer = 2; }; },
        Err(code) => { answer = 2; },
    };
    return answer;
}

fn __psa_mixed_stdin(key: u64) -> i32 {
    if key == 0 { return 2; };
    let h = sla_io_stdin();
"#;
