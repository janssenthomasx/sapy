//! Recursive-descent parser for the .psa v0.1 subset.
//! Unsupported Python constructs fail loudly here or in the emitter.

use crate::annotation_profile;
use crate::ast::*;
use crate::diag::Diagnostic;
use crate::lexer::{Tok, Token};

/// G-26: maximum expression-nesting depth (muse 35038 (1)).
/// Default 256: serde_json's precedent is 128, the paren abort
/// threshold on the stock 8 MB stack is ~600, so 256 leaves more
/// than 2x headroom there; the fix cluster re-verifies the bound
/// empirically after implementation (binop/attr chains abort at
/// ~300-400, so their margin is thinner -- see the G-26 fix
/// result). The same limit bounds the map JSON parser
/// (srcmap::JsonParser) and the f-string sub-parser, which
/// inherits the enclosing depth instead of resetting it.
pub const MAX_EXPR_DEPTH: usize = 256;

pub struct Parser {
    toks: Vec<Token>,
    pos: usize,
    /// G-26: current expression-nesting depth, counted from the
    /// statement-level expression root. One shared counter for
    /// parser recursion (parens, brackets, calls, unary, ternary,
    /// power, lambda) and loop-built AST depth (binary chains,
    /// attribute/index/call chains): both consume stack downstream
    /// (parser frames, then emit/drop recursion over the AST), so
    /// both must be bounded before the AST exists. Sibling
    /// expressions never accumulate each other's depth (parse_expr
    /// saves/restores it); bracketed constructs decrement after
    /// their closer so siblings inside one expression are not
    /// charged either. On a parse error the Parser is discarded,
    /// so a skipped decrement on an error path is harmless (and
    /// parse_expr restores the entry depth on every return path
    /// anyway).
    /// G-27: the same counter also bounds statement nesting
    /// (parse_block: one level per indented block) and match-pattern
    /// nesting (parse_pattern_atom: one level per bracketed or
    /// parenthesised group). Statement nesting overflows in a
    /// post-parse walk and pattern nesting overflows in the parser
    /// itself (G-27 survey), so both are intercepted here, before
    /// the AST exists, with the same P064 diagnostic and limit.
    depth: usize,
    /// G-26: the .psa line of the f-string field this sub-parser
    /// lexes (`None` for the main parser). The fragment's tokens
    /// are numbered from line 1, so a sub-parser's columns are
    /// fragment-relative and must not be reported as .psa
    /// columns; a depth error from a sub-parser is line-only
    /// (the f-string convention).
    fstr_line: Option<u32>,
    /// Only the independent program entry may erase primitive annotations.
    standalone_entry: bool,
    annotations_seen: bool,
}

fn perr(line: u32, msg: &str) -> Diagnostic {
    Diagnostic::parse(line, msg)
}

/// Anchor of one token in the file being parsed (P0b). `source` is
/// 0 here: the parser only ever sees one file at a time, and the
/// driver (`merge_imports`) rewrites `source` for imported modules.
fn anchor_of(t: &Token) -> SourceAnchor {
    SourceAnchor { source: 0, line: t.line, col: t.col, col_byte: Some(t.col_byte) }
}

/// `perr` with the column of the offending token (diag block 3,
/// slice 3c). Callers pass the anchor of the token the judgement
/// is about: the token just consumed (`anchor_of(self.prev_tok())`
/// for `found {:?}` sites), the current token (`self.anchor()`
/// for peek-driven and construct-current sites), or the saved
/// anchor of the construct's head token. The guard is the whole
/// contract, same discipline as emit's `eerr_ctx`: the column is
/// attached only when the anchor sits on the diagnostic's own
/// line and is not synthetic -- a column is never projected
/// across lines or invented for a position the parser did not
/// anchor.
fn perr_at(line: u32, anchor: SourceAnchor, msg: &str) -> Diagnostic {
    if anchor.line == line && !anchor.is_synthetic() && anchor.col >= 1 {
        Diagnostic::parse_col(line, anchor.col, msg)
    } else {
        perr(line, msg)
    }
}

fn annotation_not_closed(at: SourceAnchor) -> Diagnostic {
    perr_at(at.line, at, "primitive annotations require a standalone direct program without shadowing or introspection")
}

pub(crate) fn unproved_range_step(at: SourceAnchor) -> Diagnostic {
    perr_at(at.line, at, "for-range step must be a statically proved nonzero signed i64 constant")
}

/// Human wording for a token, for `expected X, found Y` messages:
/// grammar words instead of the Tok enum's Debug names (census
/// section 3: the `{:?}` leak made parse errors unreadable).
fn tok_word(t: &Tok) -> String {
    let s = match t {
        Tok::Ident(_) => "a name",
        Tok::Int(_) => "an integer",
        Tok::BigInt(_) => "an integer",
        Tok::Float(_) => "a float",
        Tok::Str(_) => "a string",
        Tok::FStr(_) => "an f-string",
        Tok::Bytes(_) => "a bytes literal",
        Tok::Walrus => "`:=`",
        Tok::Def => "`def`",
        Tok::Class => "`class`",
        Tok::Return => "`return`",
        Tok::If => "`if`",
        Tok::Elif => "`elif`",
        Tok::Else => "`else`",
        Tok::While => "`while`",
        Tok::For => "`for`",
        Tok::In => "`in`",
        Tok::Is => "`is`",
        Tok::Break => "`break`",
        Tok::Continue => "`continue`",
        Tok::Pass => "`pass`",
        Tok::And => "`and`",
        Tok::Or => "`or`",
        Tok::Not => "`not`",
        Tok::True => "`True`",
        Tok::False => "`False`",
        Tok::NoneLit => "`None`",
        Tok::Lambda => "`lambda`",
        Tok::Try => "`try`",
        Tok::Except => "`except`",
        Tok::Finally => "`finally`",
        Tok::Raise => "`raise`",
        Tok::With => "`with`",
        Tok::Import => "`import`",
        Tok::From => "`from`",
        Tok::Yield => "`yield`",
        Tok::Async => "`async`",
        Tok::Await => "`await`",
        Tok::LParen => "`(`",
        Tok::RParen => "`)`",
        Tok::LBracket => "`[`",
        Tok::RBracket => "`]`",
        Tok::LBrace => "`{`",
        Tok::RBrace => "`}`",
        Tok::Comma => "`,`",
        Tok::Semicolon => "`;`",
        Tok::Colon => "`:`",
        Tok::Dot => "`.`",
        Tok::Plus => "`+`",
        Tok::Minus => "`-`",
        Tok::Arrow => "`->`",
        Tok::Star => "`*`",
        Tok::Slash => "`/`",
        Tok::FloorDiv => "`//`",
        Tok::Percent => "`%`",
        Tok::Pow => "`**`",
        Tok::BitAnd => "`&`",
        Tok::BitOr => "`|`",
        Tok::BitXor => "`^`",
        Tok::Tilde => "`~`",
        Tok::Shl => "`<<`",
        Tok::Shr => "`>>`",
        Tok::EqEq => "`==`",
        Tok::NotEq => "`!=`",
        Tok::Lt => "`<`",
        Tok::LtEq => "`<=`",
        Tok::Gt => "`>`",
        Tok::GtEq => "`>=`",
        Tok::Assign => "`=`",
        Tok::PlusEq => "`+=`",
        Tok::MinusEq => "`-=`",
        Tok::StarEq => "`*=`",
        Tok::SlashEq => "`/=`",
        Tok::FloorDivEq => "`//=`",
        Tok::PercentEq => "`%=`",
        Tok::PowEq => "`**=`",
        Tok::BitAndEq => "`&=`",
        Tok::BitOrEq => "`|=`",
        Tok::BitXorEq => "`^=`",
        Tok::ShlEq => "`<<=`",
        Tok::ShrEq => "`>>=`",
        Tok::Newline => "a newline",
        Tok::Indent => "an indented block",
        Tok::Dedent => "a dedent",
        Tok::Eof => "end of file",
    };
    s.to_string()
}

impl Parser {
    pub fn new(toks: Vec<Token>) -> Self {
        Parser { toks, pos: 0, depth: 0, fstr_line: None, standalone_entry: false, annotations_seen: false }
    }

    pub fn standalone_entry(toks: Vec<Token>) -> Self {
        Self { standalone_entry: true, ..Self::new(toks) }
    }

    /// G-26: a sub-parser that inherits the enclosing depth
    /// (f-string interpolation expressions): a fresh counter
    /// would reset the bound at every field, so a deeply nested
    /// f-string could still overflow the stack. `line` is the
    /// .psa line of the field (see `fstr_line`).
    pub fn new_with_depth(toks: Vec<Token>, depth: usize, line: u32) -> Self {
        Parser { toks, pos: 0, depth, fstr_line: Some(line), standalone_entry: false, annotations_seen: false }
    }

    /// G-26: enter one more nesting level; fail loudly with the
    /// depth-limit diagnostic (PSA-P064) when the level would
    /// exceed MAX_EXPR_DEPTH. The anchor is the construct's
    /// opening token, so the site pins where the limit was hit.
    fn bump_depth(&mut self, anchor: SourceAnchor) -> Result<(), Diagnostic> {
        self.depth += 1;
        if self.depth > MAX_EXPR_DEPTH {
            let actual = self.depth;
            self.depth -= 1;
            let msg = format!(
                "nesting is too deep (depth {} exceeds the maximum of {})",
                actual, MAX_EXPR_DEPTH
            );
            return Err(match self.fstr_line {
                // G-26: a sub-parser's columns are
                // fragment-relative, so its depth error is
                // line-only (the f-string convention); the line
                // is the field's .psa line.
                Some(l) => perr(l, &msg),
                None => perr_at(self.line(), anchor, &msg),
            });
        }
        Ok(())
    }

    fn peek(&self) -> &Tok {
        &self.toks[self.pos].tok
    }

    /// The token after the lookahead token (used for `name =`
    /// keyword-argument detection in call argument lists).
    fn peek2(&self) -> &Tok {
        if self.pos + 1 < self.toks.len() {
            &self.toks[self.pos + 1].tok
        } else {
            &self.toks[self.pos].tok
        }
    }

    fn line(&self) -> u32 {
        self.toks[self.pos].line
    }

    fn cur_tok(&self) -> &Token {
        &self.toks[self.pos]
    }

    /// Column of the current token (1-based character column, P0b).
    fn col(&self) -> u32 {
        self.cur_tok().col
    }

    /// Anchor of the current token, in the file being parsed
    /// (source 0; `merge_imports` rewrites `source` for modules).
    fn anchor(&self) -> SourceAnchor {
        anchor_of(self.cur_tok())
    }

    /// The token just consumed. Call only right after a `bump` /
    /// `expect` that consumed a real token (never Eof).
    fn prev_tok(&self) -> &Token {
        &self.toks[self.pos - 1]
    }

    /// Span from `start` to just past a single-character closing
    /// token (`)` / `]`) that was just consumed.
    fn span_past(&self, start: SourceAnchor, closer: &Token) -> ExprSpan {
        ExprSpan {
            start,
            end_line: closer.line,
            end_col: closer.col + 1,
            end_col_byte: Some(closer.col_byte + 1),
        }
    }

    /// Span from `start` to just past the identifier in `tok`
    /// (an attribute name just consumed).
    fn span_to_ident_end(&self, start: SourceAnchor, tok: &Token, name: &str) -> ExprSpan {
        ExprSpan {
            start,
            end_line: tok.line,
            end_col: tok.col + name.chars().count() as u32,
            end_col_byte: Some(tok.col_byte + name.len() as u32),
        }
    }

    fn bump(&mut self) -> Tok {
        let t = self.toks[self.pos].tok.clone();
        if self.pos + 1 < self.toks.len() {
            self.pos += 1;
        }
        t
    }

    fn expect(&mut self, t: &Tok) -> Result<(), Diagnostic> {
        if self.peek() == t {
            self.bump();
            Ok(())
        } else {
            // The offending token is the current one: its column is
            // the error's column (P0b — this is what makes a_parse's
            // JSON site carry a real col).
            Err(Diagnostic::parse_col(
                self.line(),
                self.col(),
                &format!("expected {}, found {}", tok_word(t), tok_word(self.peek())),
            ))
        }
    }

    fn skip_newlines(&mut self) {
        while matches!(self.peek(), Tok::Newline) {
            self.bump();
        }
    }

    pub fn parse_program(&mut self) -> Result<Program, Diagnostic> {
        let mut prog = Program {
            funcs: Vec::new(),
            classes: Vec::new(),
            top: Vec::new(),
            imports: Vec::new(),
            mod_attrs: Vec::new(),
            const_names: Vec::new(),
            modules: Vec::new(),
            std_imports: Vec::new(),
            // sources[0] (the main file) is filled in by the driver
            // (P0b); the parser never knows the file's path.
            sources: Vec::new(),
        };
        self.skip_newlines();
        while !matches!(self.peek(), Tok::Eof) {
            if matches!(self.peek(), Tok::Def) {
                let f = self.parse_func(false, true)?;
                prog.funcs.push(f);
            } else if matches!(self.peek(), Tok::Async) {
                let f = self.parse_func(true, false)?;
                prog.funcs.push(f);
            } else if matches!(self.peek(), Tok::Class) {
                let c = self.parse_class()?;
                prog.classes.push(c);
            } else if matches!(self.peek(), Tok::Import | Tok::From) {
                let imp = self.parse_import()?;
                prog.imports.push(imp);
            } else if self.standalone_entry && matches!(self.peek(), Tok::Ident(_))
                && matches!(self.peek2(), Tok::Colon)
            {
                prog.top.push(self.parse_annotated_module_binding()?);
            } else {
                self.parse_stmt_line(&mut prog.top)?;
            }
            self.skip_newlines();
        }
        if self.annotations_seen {
            annotation_profile::check(&prog).map_err(annotation_not_closed)?;
        }
        prove_direct_range_steps(&mut prog)?;
        Ok(prog)
    }

    /// Read, but do not lower or use a type object as a type constraint.
    fn parse_primitive_annotation(&mut self, followers: &[Tok]) -> Result<(), Diagnostic> {
        let at = self.anchor();
        if !matches!(self.bump(), Tok::Ident(ref n) if annotation_profile::primitive(n))
            || !followers.contains(self.peek())
        {
            return Err(perr_at(at.line, at, "annotation must be a bare builtin primitive name"));
        }
        self.annotations_seen = true;
        Ok(())
    }

    fn parse_annotated_module_binding(&mut self) -> Result<Stmt, Diagnostic> {
        let anchor = self.anchor();
        let Tok::Ident(name) = self.bump() else { unreachable!() };
        self.expect(&Tok::Colon)?;
        self.parse_primitive_annotation(&[Tok::Assign, Tok::Newline])?;
        self.expect(&Tok::Assign)?;
        let value = self.parse_expr()?;
        self.expect(&Tok::Newline)?;
        Ok(Stmt::Assign { name, value, line: anchor.line, anchor })
    }

    /// `class Name:` / `class Name(Base):` at top level (D4). The
    /// body may contain only method definitions and attribute
    /// assignments (`name = expr`); anything else is refused
    /// loudly. Nested class definitions never reach here: a
    /// `class` token inside a block fails in parse_stmt_line.
    fn parse_class(&mut self) -> Result<ClassDef, Diagnostic> {
        let line = self.line();
        let anchor = self.anchor();
        self.expect(&Tok::Class)?;
        let name = match self.bump() {
            Tok::Ident(n) => n,
            t => {
                return Err(perr_at(line, anchor_of(self.prev_tok()),
                    &format!("expected a class name after `class`, found {:?}", t),
                ))
            }
        };
        let mut base = None;
        if matches!(self.peek(), Tok::LParen) {
            self.bump();
            base = Some(match self.bump() {
                Tok::Ident(n) => n,
                t => {
                    return Err(perr_at(line, anchor_of(self.prev_tok()),
                        &format!("expected a base class name, found {:?}", t),
                    ))
                }
            });
            if matches!(self.peek(), Tok::Comma) {
                return Err(perr_at(line, self.anchor(),
                    "multiple inheritance is not supported (single inheritance only, D4)",
                ));
            }
            self.expect(&Tok::RParen)?;
        }
        self.expect(&Tok::Colon)?;
        // Body: an indented block of defs and attribute assignments.
        if !matches!(self.peek(), Tok::Newline) {
            return Err(perr_at(line, self.anchor(),
                "a class body must be an indented block in v1 (no one-line class suites)",
            ));
        }
        self.bump();
        self.expect(&Tok::Indent)?;
        let mut methods: Vec<Func> = Vec::new();
        let mut attrs: Vec<(String, Expr)> = Vec::new();
        while !matches!(self.peek(), Tok::Dedent | Tok::Eof) {
            if matches!(self.peek(), Tok::Newline) {
                self.bump();
                continue;
            }
            if matches!(self.peek(), Tok::Def) {
                methods.push(self.parse_func(false, false)?);
                continue;
            }
            if matches!(self.peek(), Tok::Pass) {
                self.bump();
                self.expect(&Tok::Newline)?;
                continue;
            }
            // Attribute assignment: Ident = expr, nothing else.
            let aline = self.line();
            let aname = match self.bump() {
                Tok::Ident(n) => n,
                t => {
                    return Err(perr_at(aline, anchor_of(self.prev_tok()),
                        &format!(
                            "a class body may contain only method definitions and attribute assignments, found {:?}",
                            t
                        ),
                    ))
                }
            };
            if !matches!(self.peek(), Tok::Assign) {
                return Err(perr_at(aline, self.anchor(),
                    "a class body may contain only method definitions and attribute assignments (`name = value`)",
                ));
            }
            self.bump();
            let value = self.parse_expr()?;
            self.expect(&Tok::Newline)?;
            attrs.push((aname, value));
        }
        self.expect(&Tok::Dedent)?;
        Ok(ClassDef { name, base, methods, attrs, line, anchor })
    }

    fn parse_func(&mut self, is_async: bool, module_def: bool) -> Result<Func, Diagnostic> {
        let line = self.line();
        let anchor = self.anchor();
        if is_async {
            self.expect(&Tok::Async)?;
        }
        self.expect(&Tok::Def)?;
        let name = match self.bump() {
            Tok::Ident(n) => n,
            t => return Err(perr_at(line, anchor_of(self.prev_tok()), &format!("expected function name, found {:?}", t))),
        };
        self.expect(&Tok::LParen)?;
        let mut params: Vec<(String, Option<Expr>)> = Vec::new();
        let mut vararg: Option<String> = None;
        let mut kwarg: Option<String> = None;
        let mut seen_default = false;
        if !matches!(self.peek(), Tok::RParen) {
            loop {
                if matches!(self.peek(), Tok::Star) {
                    self.bump();
                    if kwarg.is_some() {
                        return Err(perr_at(line, anchor_of(self.prev_tok()), "parameter follows **kwargs parameter"));
                    }
                    match self.bump() {
                        Tok::Ident(n) => {
                            if vararg.is_some() {
                                return Err(perr_at(line, anchor_of(self.prev_tok()), "duplicate *args parameter"));
                            }
                            vararg = Some(n);
                        }
                        _ => {
                            return Err(perr_at(line, anchor_of(self.prev_tok()),
                                "a bare * (keyword-only marker) is not supported yet (D3 later item)",
                            ))
                        }
                    }
                } else if matches!(self.peek(), Tok::Pow) {
                    self.bump();
                    match self.bump() {
                        Tok::Ident(n) => {
                            kwarg = Some(n);
                        }
                        t => {
                            return Err(perr_at(line, anchor_of(self.prev_tok()),
                                &format!("expected **kwargs parameter name, found {:?}", t),
                            ))
                        }
                    }
                } else {
                    if kwarg.is_some() {
                        return Err(perr_at(line, self.anchor(), "parameter follows **kwargs parameter"));
                    }
                    if vararg.is_some() {
                        return Err(perr_at(line, self.anchor(),
                            "keyword-only parameters after *args are not supported yet (D3 later item)",
                        ));
                    }
                    let pname = match self.bump() {
                        Tok::Ident(n) => n,
                        t => {
                            return Err(perr_at(line, anchor_of(self.prev_tok()),
                                &format!("expected parameter name, found {:?} (annotations are not supported)", t),
                            ))
                        }
                    };
                    if self.standalone_entry && matches!(self.peek(), Tok::Colon) {
                        if !module_def {
                            return Err(annotation_not_closed(self.anchor()));
                        }
                        self.bump();
                        self.parse_primitive_annotation(&[Tok::Assign, Tok::Comma, Tok::RParen])?;
                    }
                    let default = if matches!(self.peek(), Tok::Assign) {
                        self.bump();
                        seen_default = true;
                        Some(self.parse_expr()?)
                    } else {
                        if seen_default {
                            return Err(perr_at(line, anchor_of(self.prev_tok()),
                                &format!("non-default parameter `{}` follows a default parameter", pname),
                            ));
                        }
                        None
                    };
                    params.push((pname, default));
                }
                if matches!(self.peek(), Tok::Comma) {
                    self.bump();
                    // In an ordinary fixed def the final comma does
                    // not start another parameter. Keep the variadic
                    // and async declaration paths unchanged.
                    if !is_async && vararg.is_none() && kwarg.is_none()
                        && matches!(self.peek(), Tok::RParen)
                    {
                        break;
                    }
                } else {
                    break;
                }
            }
        }
        self.expect(&Tok::RParen)?;
        if self.standalone_entry && matches!(self.peek(), Tok::Arrow) {
            if !module_def {
                return Err(annotation_not_closed(self.anchor()));
            }
            self.bump();
            self.parse_primitive_annotation(&[Tok::Colon])?;
        }
        self.expect(&Tok::Colon)?;
        let body = self.parse_block()?;
        Ok(Func { name, params, vararg, kwarg, is_async, body, line, anchor })
    }

    /// After a colon: an indented block or a line of simple statements.
    /// G-27: statement nesting shares the G-26 depth counter. Each
    /// indented block is one AST level: bump on entry, restore on exit
    /// (all paths, like parse_expr), so sibling blocks never
    /// accumulate each other's depth. The colon just consumed ends
    /// the compound statement's header; its anchor sites the
    /// diagnostic at the offending statement. One-line suites do not
    /// nest, so they take no level. Class bodies do not go through
    /// here (parse_class has its own loop, and class-in-class nesting
    /// is rejected early with PSA-P006, never abort-reachable).
    fn parse_block(&mut self) -> Result<Vec<Stmt>, Diagnostic> {
        if matches!(self.peek(), Tok::Newline) {
            let saved = self.depth;
            let colon_anchor = anchor_of(self.prev_tok());
            self.bump_depth(colon_anchor)?;
            let r = self.parse_block_inner();
            self.depth = saved;
            r
        } else {
            self.parse_block_inner()
        }
    }

    fn parse_block_inner(&mut self) -> Result<Vec<Stmt>, Diagnostic> {
        let mut stmts = Vec::new();
        if matches!(self.peek(), Tok::Newline) {
            self.bump();
            self.expect(&Tok::Indent)?;
            while !matches!(self.peek(), Tok::Dedent | Tok::Eof) {
                if matches!(self.peek(), Tok::Newline) {
                    self.bump();
                    continue;
                }
                self.parse_stmt_line(&mut stmts)?;
            }
            self.expect(&Tok::Dedent)?;
            if stmts.is_empty() {
                return Err(perr_at(self.line(), self.anchor(), "empty block; use pass"));
            }
        } else {
            self.parse_simple_line(&mut stmts)?;
        }
        Ok(stmts)
    }

    fn parse_stmt_line(&mut self, out: &mut Vec<Stmt>) -> Result<(), Diagnostic> {
        // `match` is a soft keyword: a statement starting with
        // the identifier `match` is a match statement only when
        // a subject expression and a colon follow.
        if matches!(self.peek(), Tok::Ident(n) if n == "match") && self.looks_like_match() {
            out.push(self.parse_match()?);
            return Ok(());
        }
        let stmt = match self.peek().clone() {
            Tok::If => self.parse_if()?,
            Tok::Try => self.parse_try()?,
            Tok::With => self.parse_with()?,
            // D8: a def nested inside a function body. The
            // closure-conversion pass lifts it to a synthetic
            // top-level def; `async def` parses the same way
            // and is refused there (D8 v1).
            Tok::Def => Stmt::Def(self.parse_func(false, false)?),
            Tok::Async => Stmt::Def(self.parse_func(true, false)?),
            Tok::Import | Tok::From => {
                return Err(perr_at(self.line(), self.anchor(),
                    "import is only allowed at the top level of a module in v1 (D6)",
                ));
            }
            Tok::While => {
                let line = self.line();
                let anchor = self.anchor();
                self.bump();
                let cond = self.parse_condition_expr()?;
                self.expect(&Tok::Colon)?;
                let body = self.parse_block()?;
                let els = self.parse_loop_else()?;
                Stmt::While { cond, body, els, line, anchor }
            }
            Tok::For => self.parse_for()?,
            _ => return self.parse_simple_line(out),
        };
        out.push(stmt);
        Ok(())
    }

    /// A semicolon joins simple statements on the same logical line.
    /// Append them to the current suite, keeping each original anchor.
    fn parse_simple_line(&mut self, out: &mut Vec<Stmt>) -> Result<(), Diagnostic> {
        let mut terminated = false;
        loop {
            let stmt = self.parse_simple_stmt()?;
            if terminated {
                let anchor = stmt.anchor();
                return Err(perr_at(anchor.line, anchor,
                    "a statement after return, break, continue, or raise on the same line is not supported",
                ));
            }
            terminated = matches!(&stmt,
                Stmt::Return { .. } | Stmt::Break { .. } | Stmt::Continue { .. } | Stmt::Raise { .. });
            out.push(stmt);
            if !matches!(self.peek(), Tok::Semicolon) {
                break;
            }
            self.bump();
            if matches!(self.peek(), Tok::Newline) {
                break;
            }
        }
        self.expect(&Tok::Newline)
    }

    fn at_simple_stmt_end(&self) -> bool {
        matches!(self.peek(), Tok::Newline | Tok::Semicolon)
    }

    fn parse_if(&mut self) -> Result<Stmt, Diagnostic> {
        let line = self.line();
        let anchor = self.anchor();
        self.expect(&Tok::If)?;
        let cond = self.parse_condition_expr()?;
        self.expect(&Tok::Colon)?;
        let body = self.parse_block()?;
        let mut arms = vec![(cond, body)];
        let mut els = None;
        loop {
            // elif / else may follow after optional blank lines.
            let save = self.pos;
            self.skip_newlines();
            match self.peek().clone() {
                Tok::Elif => {
                    self.bump();
                    let c = self.parse_condition_expr()?;
                    self.expect(&Tok::Colon)?;
                    let b = self.parse_block()?;
                    arms.push((c, b));
                }
                Tok::Else => {
                    self.bump();
                    self.expect(&Tok::Colon)?;
                    els = Some(self.parse_block()?);
                    break;
                }
                _ => {
                    self.pos = save;
                    break;
                }
            }
        }
        Ok(Stmt::If { arms, els, line, anchor })
    }

    fn parse_for(&mut self) -> Result<Stmt, Diagnostic> {
        let line = self.line();
        let anchor = self.anchor();
        self.expect(&Tok::For)?;
        let mut vars = Vec::new();
        loop {
            match self.bump() {
                Tok::Ident(n) => vars.push(n),
                t => return Err(perr_at(line, anchor_of(self.prev_tok()), &format!("expected loop variable, found {:?}", t))),
            }
            if matches!(self.peek(), Tok::Comma) {
                self.bump();
            } else {
                break;
            }
        }
        self.expect(&Tok::In)?;
        // `for x in <list variable>` (v0.7, D2): anything that is not
        // the range(...) form parses as a general iteration.
        if !matches!(self.peek(), Tok::Ident(n) if n == "range") {
            let iter = self.parse_expr()?;
            self.expect(&Tok::Colon)?;
            let body = self.parse_block()?;
            let has_direct_continue = contains_continue(&body, ContinueSearch::Any);
            if has_direct_continue {
                if contains_continue(&body, ContinueSearch::CrossingWrapper) {
                    return Err(perr_at(line, anchor,
                        "continue across a try or with inside a for-each loop is not supported",
                    ));
                }
                if vars.len() != 1 || !matches!(&iter, Expr::Name(..)) {
                    return Err(perr_at(line, anchor,
                        "for-each continue requires one target and a named static list",
                    ));
                }
            }
            let els = self.parse_loop_else()?;
            return Ok(Stmt::ForEach { vars, iter, has_direct_continue, body, els, line, anchor });
        }
        if vars.len() > 1 {
            return Err(perr_at(line, anchor,
                "multiple loop targets need a sequence iterable (range() yields plain ints)",
            ));
        }
        let var = vars.into_iter().next().unwrap();
        match self.bump() {
            Tok::Ident(n) if n == "range" => {}
            t => {
                return Err(perr_at(line, anchor_of(self.prev_tok()),
                    &format!("for loops iterate range(...) or a list variable, found {:?}", t),
                ))
            }
        }
        self.expect(&Tok::LParen)?;
        let mut stop = self.parse_expr()?;
        let mut start = None;
        let mut explicit_step = None;
        let mut trailing_comma = false;
        if matches!(self.peek(), Tok::Comma) {
            self.bump();
            if matches!(self.peek(), Tok::RParen) {
                trailing_comma = true;
            } else {
                start = Some(stop);
                stop = self.parse_expr()?;
                if matches!(self.peek(), Tok::Comma) {
                    self.bump();
                    if matches!(self.peek(), Tok::RParen) {
                        trailing_comma = true;
                    } else {
                        let step_anchor = self.anchor();
                        let expr = self.parse_expr()?;
                        explicit_step = Some(if let Some(n) = fold_range_step(&expr).filter(|n| *n != 0) {
                            RangeStep::Literal(n)
                        } else if self.standalone_entry && self.depth == 0
                            && matches!(&expr, Expr::Call(callee, args, kwargs, _)
                                if matches!(&**callee, Expr::Name(..)) && kwargs.is_empty()
                                    && args.iter().all(|arg| fold_range_step(arg).is_some()))
                        {
                            // A direct call may have effects: do not fold
                            // it away. The whole module must first prove its
                            // binding, scalar arguments, and exact result.
                            RangeStep::Direct { call: Box::new(expr), at: step_anchor, exact: None }
                        } else {
                            return Err(unproved_range_step(step_anchor));
                        });
                        if matches!(self.peek(), Tok::Comma) {
                            self.bump();
                        }
                    }
                }
            }
        }
        self.expect(&Tok::RParen)?;
        self.expect(&Tok::Colon)?;
        let body = self.parse_block()?;
        // The range counter advances before the body, so a direct
        // continue can use the lowered while's next condition. Keep
        // the unsupported transfer through try/with explicit.
        if contains_continue(&body, ContinueSearch::CrossingWrapper) {
            return Err(perr_at(line, anchor,
                "continue across a try or with inside a for-range loop is not supported",
            ));
        }
        let requires_builtin_range = explicit_step.is_some() || trailing_comma || contains_continue(&body, ContinueSearch::Any);
        let step = explicit_step.unwrap_or(RangeStep::Literal(1));
        let els = self.parse_loop_else()?;
        Ok(Stmt::ForRange {
            var, start, stop, step, requires_builtin_range,
            local_builtin_target: false, body, els, line, anchor,
        })
    }

    /// `import a[.b]` / `from a[.b] import x [as y], ...` at
    /// the top level (D6). Module aliasing (`import a as b`)
    /// and star imports are refused loudly in v1.
    fn parse_import(&mut self) -> Result<Import, Diagnostic> {
        let line = self.line();
        let anchor = self.anchor();
        if matches!(self.peek(), Tok::Import) {
            self.bump();
            let module = self.parse_module_path(line)?;
            if matches!(self.peek(), Tok::Ident(n) if n == "as") {
                return Err(perr_at(line, self.anchor(),
                    "module aliasing (`import a as b`) is not supported yet (D6 v1)",
                ));
            }
            self.expect(&Tok::Newline)?;
            return Ok(Import { module, names: None, line, anchor });
        }
        self.expect(&Tok::From)?;
        let module = self.parse_module_path(line)?;
        self.expect(&Tok::Import)?;
        if matches!(self.peek(), Tok::Star) {
            return Err(perr_at(line, self.anchor(), "star imports (`from a import *`) are not supported (D6 v1)"));
        }
        let mut names = Vec::new();
        loop {
            let name = match self.bump() {
                Tok::Ident(n) => n,
                t => {
                    return Err(perr_at(line, anchor_of(self.prev_tok()),
                        &format!("expected a name in the from-import list, found {:?}", t),
                    ))
                }
            };
            let alias = if matches!(self.peek(), Tok::Ident(n) if n == "as") {
                self.bump();
                match self.bump() {
                    Tok::Ident(n) => Some(n),
                    t => {
                        return Err(perr_at(line, anchor_of(self.prev_tok()),
                            &format!("expected an alias name after `as`, found {:?}", t),
                        ))
                    }
                }
            } else {
                None
            };
            names.push((name, alias));
            if matches!(self.peek(), Tok::Comma) {
                self.bump();
            } else {
                break;
            }
        }
        self.expect(&Tok::Newline)?;
        Ok(Import { module, names: Some(names), line, anchor })
    }

    /// A dotted module path: `a` or `a.b` or `a.b.c`.
    fn parse_module_path(&mut self, line: u32) -> Result<String, Diagnostic> {
        let mut parts = Vec::new();
        loop {
            match self.bump() {
                Tok::Ident(n) => parts.push(n),
                t => {
                    return Err(perr_at(line, anchor_of(self.prev_tok()),
                        &format!("expected a module name, found {:?}", t),
                    ))
                }
            }
            if matches!(self.peek(), Tok::Dot) {
                self.bump();
            } else {
                break;
            }
        }
        Ok(parts.join("."))
    }

    /// Soft-keyword lookahead for `match`: the current token
    /// is the identifier `match`; it is a match statement iff
    /// a subject expression and a colon follow. The token
    /// position is restored either way.
    fn looks_like_match(&mut self) -> bool {
        let save = self.pos;
        self.bump();
        let ok = match self.parse_expr() {
            Ok(_) => matches!(self.peek(), Tok::Colon),
            Err(_) => false,
        };
        self.pos = save;
        ok
    }

    /// `match <subject>: (case <pattern> [if <guard>]: block)+`
    /// (D7). Case bodies are indented blocks, as in Python.
    fn parse_match(&mut self) -> Result<Stmt, Diagnostic> {
        let line = self.line();
        let anchor = self.anchor();
        self.bump(); // the `match` identifier
        let subject = self.parse_expr()?;
        self.expect(&Tok::Colon)?;
        if !matches!(self.peek(), Tok::Newline) {
            return Err(perr_at(line, self.anchor(),
                "a match body must be an indented block in v1 (no one-line match suites)",
            ));
        }
        self.bump();
        self.expect(&Tok::Indent)?;
        let mut cases: Vec<MatchCase> = Vec::new();
        while !matches!(self.peek(), Tok::Dedent | Tok::Eof) {
            if matches!(self.peek(), Tok::Newline) {
                self.bump();
                continue;
            }
            let cline = self.line();
            let canchor = self.anchor();
            match self.bump() {
                Tok::Ident(n) if n == "case" => {}
                t => {
                    return Err(perr_at(cline, anchor_of(self.prev_tok()),
                        &format!("expected `case` in a match block, found {:?}", t),
                    ))
                }
            }
            let pattern = self.parse_pattern()?;
            let guard = if matches!(self.peek(), Tok::If) {
                self.bump();
                Some(self.parse_condition_expr()?)
            } else {
                None
            };
            self.expect(&Tok::Colon)?;
            let body = self.parse_block()?;
            cases.push(MatchCase { pattern, guard, body, line: cline, anchor: canchor });
        }
        self.expect(&Tok::Dedent)?;
        if cases.is_empty() {
            return Err(perr_at(line, anchor, "a match statement needs at least one case"));
        }
        Ok(Stmt::Match { subject, cases, line, anchor })
    }

    /// One match pattern (D7 v1 subset). OR alternatives are
    /// split on BitOr at this level; a sequence pattern is a
    /// bracketed or parenthesised comma list; anything else is
    /// a single atom.
    fn parse_pattern(&mut self) -> Result<Pattern, Diagnostic> {
        let line = self.line();
        let first = self.parse_pattern_atom()?;
        if matches!(self.peek(), Tok::BitOr) {
            let mut alts = vec![first];
            while matches!(self.peek(), Tok::BitOr) {
                self.bump();
                alts.push(self.parse_pattern_atom()?);
            }
            return Ok(Pattern::Or(alts));
        }
        Ok(first)
    }

    fn parse_pattern_atom(&mut self) -> Result<Pattern, Diagnostic> {
        let line = self.line();
        match self.peek().clone() {
            Tok::LBracket => {
                // G-27: a sequence pattern is one nesting level.
                let open_anchor = self.anchor();
                self.bump();
                self.bump_depth(open_anchor)?;
                let pats = self.parse_pattern_seq(&Tok::RBracket)?;
                self.depth -= 1;
                Ok(Pattern::Seq(pats))
            }
            Tok::LParen => {
                // G-27: a parenthesised pattern is one nesting level
                // (the empty `()` takes no level: it does not recurse).
                let open_anchor = self.anchor();
                self.bump();
                if matches!(self.peek(), Tok::RParen) {
                    self.bump();
                    return Ok(Pattern::Seq(Vec::new()));
                }
                self.bump_depth(open_anchor)?;
                let first = self.parse_pattern()?;
                if matches!(self.peek(), Tok::Comma) {
                    let mut pats = vec![first];
                    while matches!(self.peek(), Tok::Comma) {
                        self.bump();
                        if matches!(self.peek(), Tok::RParen) {
                            break;
                        }
                        pats.push(self.parse_pattern()?);
                    }
                    self.expect(&Tok::RParen)?;
                    self.depth -= 1;
                    return Ok(Pattern::Seq(pats));
                }
                self.expect(&Tok::RParen)?;
                self.depth -= 1;
                Ok(first)
            }
            Tok::Int(v) => {
                self.bump();
                Ok(Pattern::Lit(Expr::Int(v)))
            }
            Tok::BigInt(s) => {
                self.bump();
                Ok(Pattern::Lit(Expr::BigInt(s)))
            }
            Tok::Float(v) => {
                self.bump();
                Ok(Pattern::Lit(Expr::Float(v)))
            }
            Tok::Str(s) => {
                self.bump();
                Ok(Pattern::Lit(self.finish_text_literal(s)?))
            }
            Tok::Bytes(bs) => {
                self.bump();
                self.check_literal_boundary()?;
                Ok(Pattern::Lit(Expr::Bytes(bs)))
            }
            Tok::True => {
                self.bump();
                Ok(Pattern::Lit(Expr::Bool(true)))
            }
            Tok::False => {
                self.bump();
                Ok(Pattern::Lit(Expr::Bool(false)))
            }
            Tok::NoneLit => {
                self.bump();
                Ok(Pattern::Lit(Expr::NoneLit))
            }
            Tok::Minus => {
                self.bump();
                match self.bump() {
                    Tok::Int(v) => Ok(Pattern::Lit(Expr::Int(-v))),
                    // Negative pattern: fold the sign into the digit
                    // string (the only place Expr::BigInt may carry
                    // '-'; the runtime parser __psa_big_from_psastr
                    // accepts it and the norm gate demotes -2^63 back
                    // to a tag-0 value).
                    Tok::BigInt(s) => Ok(Pattern::Lit(Expr::BigInt(format!("-{s}")))),
                    Tok::Float(v) => Ok(Pattern::Lit(Expr::Float(-v))),
                    t => Err(perr_at(line, anchor_of(self.prev_tok()),
                        &format!("expected a number after `-` in a pattern, found {:?}", t),
                    )),
                }
            }
            Tok::Ident(n) => {
                self.bump();
                if n == "_" {
                    return Ok(Pattern::Wildcard);
                }
                if matches!(self.peek(), Tok::Dot) {
                    return Err(perr_at(line, self.anchor(),
                        "value patterns (dotted names) are not supported in v1 (D7); a bare name is a capture",
                    ));
                }
                if matches!(self.peek(), Tok::LParen) {
                    return Err(perr_at(line, self.anchor(),
                        "class patterns are not supported in v1 (D7)",
                    ));
                }
                if matches!(self.peek(), Tok::Assign) {
                    return Err(perr_at(line, self.anchor(),
                        "pattern assignment (`as` patterns use the `as` keyword, and walrus patterns are not supported) in v1 (D7)",
                    ));
                }
                Ok(Pattern::Capture(n))
            }
            Tok::Star => Err(perr_at(line, self.anchor(),
                "star patterns are not supported in v1 (D7)",
            )),
            Tok::LBrace => Err(perr_at(line, self.anchor(),
                "mapping patterns are not supported in v1 (D7)",
            )),
            t => Err(perr_at(line, self.anchor(),
                &format!("unsupported pattern starting with {:?}", t),
            )),
        }
    }

    fn parse_pattern_seq(&mut self, close: &Tok) -> Result<Vec<Pattern>, Diagnostic> {
        let mut pats = Vec::new();
        if matches!(self.peek(), t if t == close) {
            self.bump();
            return Ok(pats);
        }
        loop {
            pats.push(self.parse_pattern()?);
            if matches!(self.peek(), Tok::Comma) {
                self.bump();
                if matches!(self.peek(), t if t == close) {
                    break;
                }
            } else {
                break;
            }
        }
        self.expect(close)?;
        Ok(pats)
    }

    /// `try: block (except ... : block)+ [else: block]
    /// [finally: block]` (D6). A try needs at least one except
    /// or a finally; else requires an except; a bare except
    /// must be the last handler (CPython's rules).
    fn parse_try(&mut self) -> Result<Stmt, Diagnostic> {
        let line = self.line();
        let anchor = self.anchor();
        self.expect(&Tok::Try)?;
        self.expect(&Tok::Colon)?;
        let body = self.parse_block()?;
        let mut handlers: Vec<ExcHandler> = Vec::new();
        let mut els: Option<Vec<Stmt>> = None;
        let mut finally: Option<Vec<Stmt>> = None;
        loop {
            let save = self.pos;
            self.skip_newlines();
            match self.peek().clone() {
                Tok::Except if finally.is_none() && els.is_none() => {
                    let hanchor = self.anchor();
                    self.bump();
                    let hline = self.line();
                    let mut classes: Vec<String> = Vec::new();
                    if matches!(self.peek(), Tok::LParen) {
                        self.bump();
                        loop {
                            match self.bump() {
                                Tok::Ident(n) => classes.push(n),
                                t => {
                                    return Err(perr_at(hline, anchor_of(self.prev_tok()),
                                        &format!(
                                            "expected an exception class name in the except tuple, found {:?}",
                                            t
                                        ),
                                    ))
                                }
                            }
                            if matches!(self.peek(), Tok::Comma) {
                                self.bump();
                            } else {
                                break;
                            }
                        }
                        self.expect(&Tok::RParen)?;
                    } else if matches!(self.peek(), Tok::Ident(_)) {
                        match self.bump() {
                            Tok::Ident(n) => classes.push(n),
                            _ => unreachable!(),
                        }
                    }
                    let bind = if matches!(self.peek(), Tok::Ident(n) if n == "as") {
                        self.bump();
                        match self.bump() {
                            Tok::Ident(n) => Some(n),
                            t => {
                                return Err(perr_at(hline, anchor_of(self.prev_tok()),
                                    &format!(
                                        "expected a name after `as` in the except clause, found {:?}",
                                        t
                                    ),
                                ))
                            }
                        }
                    } else {
                        None
                    };
                    self.expect(&Tok::Colon)?;
                    let hbody = self.parse_block()?;
                    handlers.push(ExcHandler { classes, bind, body: hbody, line: hline, anchor: hanchor });
                }
                Tok::Else if finally.is_none() && els.is_none() => {
                    self.bump();
                    self.expect(&Tok::Colon)?;
                    els = Some(self.parse_block()?);
                }
                Tok::Finally if finally.is_none() => {
                    self.bump();
                    self.expect(&Tok::Colon)?;
                    finally = Some(self.parse_block()?);
                    break;
                }
                _ => {
                    self.pos = save;
                    break;
                }
            }
        }
        if handlers.is_empty() && finally.is_none() {
            return Err(perr_at(line, anchor, "a try statement needs at least one except clause or a finally block"));
        }
        if els.is_some() && handlers.is_empty() {
            return Err(perr_at(line, anchor, "a try else clause needs at least one except clause"));
        }
        if let Some(pos) = handlers.iter().position(|h| h.classes.is_empty()) {
            if pos != handlers.len() - 1 {
                return Err(perr_at(line, anchor, "a bare `except:` clause must be the last except clause"));
            }
        }
        Ok(Stmt::Try { body, handlers, els, finally, line, anchor })
    }

    /// `with <expr> [as name] (, <expr> [as name])* : block`
    /// (D6).
    fn parse_with(&mut self) -> Result<Stmt, Diagnostic> {
        let line = self.line();
        let anchor = self.anchor();
        self.expect(&Tok::With)?;
        let mut items: Vec<(Expr, Option<String>)> = Vec::new();
        loop {
            let e = self.parse_expr()?;
            let bind = if matches!(self.peek(), Tok::Ident(n) if n == "as") {
                self.bump();
                match self.bump() {
                    Tok::Ident(n) => Some(n),
                    t => {
                        return Err(perr_at(line, anchor_of(self.prev_tok()),
                            &format!("expected a name after `as` in the with item, found {:?}", t),
                        ))
                    }
                }
            } else {
                None
            };
            items.push((e, bind));
            if matches!(self.peek(), Tok::Comma) {
                self.bump();
            } else {
                break;
            }
        }
        self.expect(&Tok::Colon)?;
        let body = self.parse_block()?;
        Ok(Stmt::With { items, body, line, anchor })
    }

    fn parse_simple_stmt(&mut self) -> Result<Stmt, Diagnostic> {
        let line = self.line();
        let anchor = self.anchor();
        match self.peek().clone() {
            Tok::Yield => {
                self.bump();
                if self.at_simple_stmt_end() {
                    Ok(Stmt::Yield { value: None, line, anchor })
                } else {
                    let v = self.parse_expr()?;
                    Ok(Stmt::Yield { value: Some(v), line, anchor })
                }
            }
            Tok::Raise => {
                self.bump();
                if self.at_simple_stmt_end() {
                    Ok(Stmt::Raise { value: None, line, anchor })
                } else {
                    let v = self.parse_expr()?;
                    if matches!(self.peek(), Tok::From) {
                        return Err(perr_at(line, self.anchor(),
                            "exception chaining (`raise X from Y`) is not supported yet (D6 v1)",
                        ));
                    }
                    Ok(Stmt::Raise { value: Some(v), line, anchor })
                }
            }
            Tok::Return => {
                self.bump();
                if self.at_simple_stmt_end() {
                    Ok(Stmt::Return { value: None, line, anchor })
                } else {
                    let v = self.parse_expr()?;
                    if matches!(self.peek(), Tok::Comma) {
                        // `return a, b` returns a tuple (D5).
                        let mut elems = vec![v];
                        while matches!(self.peek(), Tok::Comma) {
                            self.bump();
                            if self.at_simple_stmt_end() {
                                break;
                            }
                            elems.push(self.parse_expr()?);
                        }
                        Ok(Stmt::Return {
                            value: Some(Expr::TupleLit(elems)),
                            line,
                            anchor,
                        })
                    } else {
                        Ok(Stmt::Return { value: Some(v), line, anchor })
                    }
                }
            }
            Tok::Break => {
                self.bump();
                Ok(Stmt::Break { line, anchor })
            }
            Tok::Continue => {
                self.bump();
                Ok(Stmt::Continue { line, anchor })
            }
            Tok::Pass => {
                self.bump();
                Ok(Stmt::Pass { line, anchor })
            }
            // D8: `global a, b` / `nonlocal a, b` (soft
            // keywords, like assert/del). Consumed by the
            // closure-conversion pass.
            Tok::Ident(name) if name == "global" || name == "nonlocal" => {
                let is_global = name == "global";
                self.bump();
                let mut names = Vec::new();
                loop {
                    match self.bump() {
                        Tok::Ident(n) => names.push(n),
                        t => {
                            return Err(perr_at(line, anchor_of(self.prev_tok()),
                                &format!(
                                    "expected a name in a {} declaration, found {:?}",
                                    if is_global { "global" } else { "nonlocal" },
                                    t
                                ),
                            ))
                        }
                    }
                    if matches!(self.peek(), Tok::Comma) {
                        self.bump();
                        continue;
                    }
                    break;
                }
                if is_global {
                    Ok(Stmt::Global { names, line, anchor })
                } else {
                    Ok(Stmt::Nonlocal { names, line, anchor })
                }
            }
            Tok::Ident(name) if name == "assert" => {
                self.bump();
                let cond = self.parse_expr()?;
                // The message is a diagnostic label: it is carried
                // into the AST and written to stderr at the failure
                // site before panic(77040) (census section 0.6 --
                // it used to be parsed, validated and dropped).
                let mut msg = None;
                if matches!(self.peek(), Tok::Comma) {
                    self.bump();
                    match self.parse_expr()? {
                        Expr::Str(s) => msg = Some(s),
                        _ => {
                            return Err(perr_at(line, anchor,
                                "assert message must be a string literal in v1 (it is a diagnostic label; psa panics with a code)",
                            ));
                        }
                    }
                }
                Ok(Stmt::Assert { cond, line, msg, anchor })
            }
            Tok::Ident(name) if name == "del" => {
                self.bump();
                // `del base.attr` (D4): a single attribute target,
                // recognised by the Ident (. Ident)+ lookahead.
                {
                    let t1 = self.toks.get(self.pos + 1).map(|t| &t.tok);
                    let t2 = self.toks.get(self.pos + 2).map(|t| &t.tok);
                    let t3 = self.toks.get(self.pos + 3).map(|t| &t.tok);
                    if matches!(self.peek(), Tok::Ident(_))
                        && matches!(t1, Some(Tok::Dot))
                        && matches!(t2, Some(Tok::Ident(_)))
                    {
                        if matches!(t3, Some(Tok::Comma)) {
                            return Err(perr_at(line, anchor_of(&self.toks[self.pos + 3]),
                                "del of an attribute cannot be combined with other del targets in v1",
                            ));
                        }
                        // The first name token, for the chain's span start (P0b).
                        let first_anchor = self.anchor();
                        let first = match self.bump() {
                            Tok::Ident(n) => n,
                            _ => unreachable!(),
                        };
                        let first_span = ExprSpan::from_name(first_anchor, &first);
                        let mut base = Expr::Name(first, first_span);
                        let mut attr: Option<String> = None;
                        while matches!(self.peek(), Tok::Dot) {
                            self.bump();
                            let attr_tok = self.cur_tok().clone();
                            let n = match self.bump() {
                                Tok::Ident(n) => n,
                                t => {
                                    return Err(perr_at(line, anchor_of(self.prev_tok()),
                                        &format!(
                                            "expected an attribute name after . in del target, found {:?}",
                                            t
                                        ),
                                    ))
                                }
                            };
                            if let Some(prev) = attr.take() {
                                let span = self.span_to_ident_end(
                                    first_anchor, &attr_tok, &prev,
                                );
                                base = Expr::Attr(Box::new(base), prev, span);
                            }
                            attr = Some(n);
                        }
                        return Ok(Stmt::AttrDel {
                            base,
                            name: attr.expect("del attribute target"),
                            line,
                            anchor,
                        });
                    }
                }
                let mut targets = Vec::new();
                loop {
                    let tname = match self.bump() {
                        Tok::Ident(n) => n,
                        t => {
                            return Err(perr_at(line, anchor_of(self.prev_tok()),
                                &format!("del expects a name, found {:?}", t),
                            ))
                        }
                    };
                    let index = if matches!(self.peek(), Tok::LBracket) {
                        self.bump();
                        let ix = self.parse_expr()?;
                        self.expect(&Tok::RBracket)?;
                        Some(ix)
                    } else {
                        None
                    };
                    targets.push((tname, index));
                    if matches!(self.peek(), Tok::Comma) {
                        self.bump();
                        continue;
                    }
                    break;
                }
                Ok(Stmt::Del { targets, line, anchor })
            }
            Tok::Ident(name) => {
                // Multiple assignment: `a, b = v1, v2` (comma after the
                // first name) or chained `a = b = v` (name = name = ...).
                {
                    let t1 = self.toks.get(self.pos + 1).map(|t| &t.tok);
                    let t2 = self.toks.get(self.pos + 2).map(|t| &t.tok);
                    let t3 = self.toks.get(self.pos + 3).map(|t| &t.tok);
                    let multi = matches!(t1, Some(Tok::Comma));
                    let chained = matches!(t1, Some(Tok::Assign))
                        && matches!(t2, Some(Tok::Ident(_)))
                        && matches!(t3, Some(Tok::Assign));
                    if multi || chained {
                        let mut names = vec![name.clone()];
                        self.bump(); // first name
                        if multi {
                            while matches!(self.peek(), Tok::Comma) {
                                self.bump();
                                if matches!(self.peek(), Tok::Assign) {
                                    // A trailing target comma, including a single
                                    // target, uses the same fixed-arity scalar
                                    // path as the parenthesized spelling.
                                    return self.parse_fixed_scalar_unpack(names, line, anchor);
                                }
                                match self.bump() {
                                    Tok::Ident(n) => names.push(n),
                                    t => {
                                        return Err(perr_at(line, anchor_of(self.prev_tok()),
                                            &format!(
                                                "expected a name in assignment targets, found {:?}",
                                                t
                                            ),
                                        ))
                                    }
                                }
                            }
                            self.expect(&Tok::Assign)?;
                        } else {
                            // chained: name (= name)* = value
                            while matches!(self.peek(), Tok::Assign)
                                && matches!(
                                    self.toks.get(self.pos + 1).map(|t| &t.tok),
                                    Some(Tok::Ident(_))
                                )
                                && matches!(
                                    self.toks.get(self.pos + 2).map(|t| &t.tok),
                                    Some(Tok::Assign)
                                )
                            {
                                self.bump(); // =
                                match self.bump() {
                                    Tok::Ident(n) => names.push(n),
                                    _ => unreachable!(),
                                }
                            }
                            self.expect(&Tok::Assign)?;
                        }
                        let rhs_anchor = self.anchor();
                        let mut values = vec![self.parse_expr()?];
                        while matches!(self.peek(), Tok::Comma) {
                            self.bump();
                            if multi && self.at_simple_stmt_end() {
                                // A lone final RHS comma ends a fixed list
                                // of slots. Chains keep their old grammar.
                                return Self::finish_fixed_scalar_unpack(names, values, rhs_anchor, line, anchor);
                            }
                            values.push(self.parse_expr()?);
                        }
                        // `a, b = <one sequence>` unpacks it (D5);
                        // the chained form keeps MultiAssign.
                        if multi && values.len() == 1 {
                            let value = values.into_iter().next().unwrap();
                            return Ok(Stmt::Unpack { names, value, line, anchor });
                        }
                        return Ok(Stmt::MultiAssign { names, values, grouped_scalar: false, line, anchor });
                    }
                }
                // Index assignment: name[expr] (=|+=|-=|*=) expr — try it
                // with backtracking; a bare name[expr] expression
                // statement falls through to expression parsing.
                if matches!(self.toks.get(self.pos + 1).map(|t| &t.tok), Some(Tok::LBracket)) {
                    let save = self.pos;
                    self.bump(); // name
                    self.bump(); // [
                    if let Ok(index) = self.parse_expr() {
                        if matches!(self.peek(), Tok::RBracket) {
                            self.bump();
                            let op = match self.peek() {
                                Tok::Assign => Some(None),
                                t => aug_op(t).map(Some),
                            };
                            if let Some(op) = op {
                                self.bump();
                                let value = self.parse_expr()?;
                                return Ok(Stmt::IndexAssign {
                                    name,
                                    index,
                                    op,
                                    value,
                                    line,
                                    anchor,
                                });
                            }
                        }
                    }
                    self.pos = save;
                }
                // Attribute assignment: name (.name)+ (=|augop) expr
                // (D4) — try with backtracking; a bare attribute
                // expression statement falls through.
                if matches!(self.toks.get(self.pos + 1).map(|t| &t.tok), Some(Tok::Dot)) {
                    let save = self.pos;
                    // The first name token, for the chain's span start (P0b).
                    let base_anchor = self.anchor();
                    self.bump(); // first name
                    let mut base =
                        Expr::Name(name.clone(), ExprSpan::from_name(base_anchor, &name));
                    let mut attr: Option<String> = None;
                    let mut shape_ok = true;
                    while matches!(self.peek(), Tok::Dot) {
                        self.bump();
                        let attr_tok = self.cur_tok().clone();
                        match self.bump() {
                            Tok::Ident(n) => {
                                if let Some(prev) = attr.take() {
                                    let span = self.span_to_ident_end(
                                        base_anchor, &attr_tok, &prev,
                                    );
                                    base = Expr::Attr(Box::new(base), prev, span);
                                }
                                attr = Some(n);
                            }
                            _ => {
                                shape_ok = false;
                                break;
                            }
                        }
                    }
                    if shape_ok {
                        if let Some(aname) = attr {
                            let op = match self.peek() {
                                Tok::Assign => Some(None),
                                t => aug_op(t).map(Some),
                            };
                            if let Some(op) = op {
                                self.bump();
                                let value = self.parse_expr()?;
                                return Ok(Stmt::AttrAssign {
                                    base,
                                    name: aname,
                                    op,
                                    value,
                                    line,
                                    anchor,
                                });
                            }
                        }
                    }
                    self.pos = save;
                }
                // Look ahead for assignment forms.
                let next = self.toks.get(self.pos + 1).map(|t| t.tok.clone());
                match next {
                    Some(Tok::Assign) => {
                        self.bump();
                        self.bump();
                        let value = self.parse_expr()?;
                        if matches!(self.peek(), Tok::Comma) {
                            // `x = a, b` binds a tuple (D5).
                            let mut elems = vec![value];
                            while matches!(self.peek(), Tok::Comma) {
                                self.bump();
                                if self.at_simple_stmt_end() {
                                    break;
                                }
                                elems.push(self.parse_expr()?);
                            }
                            return Ok(Stmt::Assign {
                                name,
                                value: Expr::TupleLit(elems),
                                line,
                                anchor,
                            });
                        }
                        Ok(Stmt::Assign { name, value, line, anchor })
                    }
                    Some(t) if aug_op(&t).is_some() => {
                        self.bump(); // name
                        let optok = self.bump();
                        let op = aug_op(&optok).unwrap();
                        let value = self.parse_expr()?;
                        Ok(Stmt::AugAssign { name, op, value, line, anchor })
                    }
                    _ => {
                        let e = self.parse_expr()?;
                        Ok(Stmt::ExprStmt { value: e, line, anchor })
                    }
                }
            }
            Tok::LParen | Tok::LBracket => {
                let target_start = self.pos;
                let items = match self.parse_expr()? {
                    Expr::TupleLit(items) | Expr::ListLit(items)
                        if matches!(self.peek(), Tok::Assign) => items,
                    value => return Ok(Stmt::ExprStmt { value, line, anchor }),
                };
                if items.iter().any(|e| matches!(e, Expr::TupleLit(_) | Expr::ListLit(_))) {
                    // parse_unary erases unary +. It must not turn
                    // an invalid nested lvalue into a plain target.
                    if self.toks[target_start..self.pos].iter().any(|t| matches!(t.tok, Tok::Plus))
                        || !Self::nested_fixed_targets(&items)
                    {
                        return Err(perr_at(line, anchor,
                            "nested unpack targets require plain names and nonempty tuple or list groups"));
                    }
                    self.expect(&Tok::Assign)?;
                    let rhs_anchor = self.anchor();
                    let mut names = Vec::new();
                    let mut values = Vec::new();
                    self.parse_nested_fixed_values(&items, &mut names, &mut values)?;
                    return Self::finish_fixed_scalar_unpack(names, values, rhs_anchor, line, anchor);
                }
                let mut names = Vec::with_capacity(items.len());
                for item in items {
                    if let Expr::Name(name, _) = item {
                        names.push(name);
                    } else {
                        return Err(perr_at(line, anchor,
                            "grouped unpack targets must be a flat nonempty group of plain names"));
                    }
                }
                if names.is_empty() {
                    return Err(perr_at(line, anchor,
                        "grouped unpack targets must be a flat nonempty group of plain names"));
                }

                self.parse_fixed_scalar_unpack(names, line, anchor)
            }
            _ => {
                let e = self.parse_expr()?;
                Ok(Stmt::ExprStmt { value: e, line, anchor })
            }
        }
    }

    fn nested_fixed_targets(targets: &[Expr]) -> bool {
        !targets.is_empty() && targets.iter().all(|target| match target {
            Expr::Name(..) => true,
            Expr::TupleLit(items) | Expr::ListLit(items) => Self::nested_fixed_targets(items),
            _ => false,
        })
    }

    /// Read an explicit literal at each structural node. Do not use
    /// expression normalization or evaluation to prove sequence shape.
    /// Append only leaves, in source order, to the existing scalar
    /// assignment staging.
    fn parse_nested_fixed_values(
        &mut self,
        targets: &[Expr],
        names: &mut Vec<String>,
        values: &mut Vec<Expr>,
    ) -> Result<(), Diagnostic> {
        let at = self.anchor();
        let (close, tuple) = match self.peek() {
            Tok::LParen => (Tok::RParen, true),
            Tok::LBracket => (Tok::RBracket, false),
            _ => return Err(perr_at(at.line, at,
                "nested unpack needs an explicit tuple or list literal for each grouped target")),
        };
        self.bump_depth(at)?;
        self.bump();
        let mut count = 0;
        let mut saw_comma = false;
        while self.peek() != &close {
            match targets.get(count) {
                Some(Expr::Name(name, _)) => {
                    values.push(self.parse_expr()?);
                    names.push(name.clone());
                }
                Some(Expr::TupleLit(items) | Expr::ListLit(items)) => {
                    self.parse_nested_fixed_values(items, names, values)?;
                }
                Some(_) => unreachable!("nested unpack targets were validated"),
                None => {
                    self.parse_expr()?; // Read excess slots for the count diagnostic.
                }
            }
            count += 1;
            if matches!(self.peek(), Tok::Comma) {
                self.bump();
                saw_comma = true;
            } else {
                break;
            }
        }
        self.expect(&close)?;
        self.depth -= 1;
        // (x) is a grouped value, not an explicit one-slot tuple.
        if tuple && count == 1 && !saw_comma {
            return Err(perr_at(at.line, at,
                "nested unpack needs an explicit tuple or list literal for each grouped target"));
        }
        if count != targets.len() {
            return Err(perr_at(at.line, at,
                &format!("grouped unpack has {} value(s) for {} target(s)", count, targets.len())));
        }
        Ok(())
    }

    /// Parse the fixed RHS slots for a grouped or trailing-comma
    /// unpack target. Do not broaden the older dynamic unpack path.
    fn parse_fixed_scalar_unpack(
        &mut self,
        names: Vec<String>,
        line: u32,
        anchor: SourceAnchor,
    ) -> Result<Stmt, Diagnostic> {
        self.expect(&Tok::Assign)?;
        let rhs_anchor = self.anchor();
        let first = self.parse_expr()?;
        let values = if matches!(self.peek(), Tok::Comma) {
            let mut values = vec![first];
            while matches!(self.peek(), Tok::Comma) {
                self.bump();
                if self.at_simple_stmt_end() {
                    break;
                }
                values.push(self.parse_expr()?);
            }
            values
        } else {
            match first {
                Expr::TupleLit(items) | Expr::ListLit(items) => items,
                _ => return Err(perr_at(rhs_anchor.line, rhs_anchor,
                    "grouped unpack requires a tuple, list, or comma-separated right-hand side of known arity")),
            }
        };
        Self::finish_fixed_scalar_unpack(names, values, rhs_anchor, line, anchor)
    }

    fn finish_fixed_scalar_unpack(
        names: Vec<String>,
        values: Vec<Expr>,
        rhs_anchor: SourceAnchor,
        line: u32,
        anchor: SourceAnchor,
    ) -> Result<Stmt, Diagnostic> {
        // A one-slot mismatch must not fall into MultiAssign's
        // separate chained-assignment path.
        if names.len() != values.len() {
            return Err(perr_at(rhs_anchor.line, rhs_anchor,
                &format!("grouped unpack has {} value(s) for {} target(s)", values.len(), names.len())));
        }
        Ok(Stmt::MultiAssign { names, values, grouped_scalar: true, line, anchor })
    }

    /// G-26: the depth counter is scoped per expression. The
    /// increments made while parsing this expression (loop-built
    /// chains, nested constructs) are restored on exit, so
    /// sibling expressions never accumulate each other's depth
    /// (a list of calls, or two statements, each start from the
    /// enclosing depth). The restore runs on error paths too.
    pub fn parse_expr(&mut self) -> Result<Expr, Diagnostic> {
        let saved = self.depth;
        let r = self.parse_expr_inner();
        self.depth = saved;
        r
    }

    fn parse_expr_inner(&mut self) -> Result<Expr, Diagnostic> {
        if matches!(self.peek(), Tok::Lambda) {
            return self.parse_lambda();
        }
        self.parse_ternary()
    }

    /// A condition position (if/elif/while condition, a
    /// comprehension `if` clause, a match guard): CPython allows
    /// a BARE assignment expression here (`while line := next():`)
    /// where other expression positions demand parentheses. A
    /// bare walrus is exactly `Name := <full expression>`.
    /// Also used for call arguments and subscript parts, which
    /// are named-expression positions in CPython's grammar
    /// (`f(x := 5)`, `a[x := 5]` are legal unparenthesised).
    fn parse_condition_expr(&mut self) -> Result<Expr, Diagnostic> {
        if matches!(self.peek(), Tok::Ident(_)) && matches!(self.peek2(), Tok::Walrus) {
            let name = match self.bump() {
                Tok::Ident(n) => n,
                _ => unreachable!(),
            };
            self.bump(); // :=
            // G-26: the walrus value is one level deeper.
            self.bump_depth(self.anchor())?;
            let value = self.parse_expr()?;
            return Ok(Expr::Walrus { name, value: Box::new(value) });
        }
        self.parse_expr()
    }

    /// The optional `else:` clause after a loop body (loop-else:
    /// it runs when the loop finishes without `break`). Mirrors
    /// parse_if's continuation scan: blank lines are skipped for
    /// the lookahead and the position is restored when no else
    /// follows. An else belonging to an enclosing construct is
    /// always shielded by a Dedent token, so it is never stolen.
    fn parse_loop_else(&mut self) -> Result<Option<Vec<Stmt>>, Diagnostic> {
        let save = self.pos;
        self.skip_newlines();
        if matches!(self.peek(), Tok::Else) {
            self.bump();
            self.expect(&Tok::Colon)?;
            let body = self.parse_block()?;
            Ok(Some(body))
        } else {
            self.pos = save;
            Ok(None)
        }
    }

    /// `lambda a, b: body` (D3). Plain identifier parameters
    /// only in v1: defaults and *args/**kwargs inside a lambda
    /// are refused loudly here (the desugared def could carry
    /// them, but a lambda's signature cannot be pinned from a
    /// direct call site, so they ride on a later slice).
    fn parse_lambda(&mut self) -> Result<Expr, Diagnostic> {
        let line = self.line();
        self.bump();
        let mut params: Vec<String> = Vec::new();
        if !matches!(self.peek(), Tok::Colon) {
            loop {
                match self.bump() {
                    Tok::Ident(n) => params.push(n),
                    Tok::Star | Tok::Pow => {
                        return Err(perr_at(line, anchor_of(self.prev_tok()),
                            "*args/**kwargs parameters in a lambda are not supported yet (D3 later item)",
                        ))
                    }
                    t => {
                        return Err(perr_at(line, anchor_of(self.prev_tok()),
                            &format!("expected lambda parameter name, found {:?}", t),
                        ))
                    }
                }
                if matches!(self.peek(), Tok::Assign) {
                    return Err(perr_at(line, self.anchor(),
                        "default values in a lambda are not supported yet (D3 later item)",
                    ));
                }
                if matches!(self.peek(), Tok::Comma) {
                    self.bump();
                } else {
                    break;
                }
            }
        }
        self.expect(&Tok::Colon)?;
        // G-26: the lambda body is one level deeper (Lambda node).
        self.bump_depth(self.anchor())?;
        let body = self.parse_expr()?;
        Ok(Expr::Lambda { params, body: Box::new(body), line })
    }

    /// Python conditional expression: `then if cond else els`. The `then`
    /// operand is an or-expression; the else branch is a full expression
    /// (so `a if c1 else b if c2 else d` chains like elif).
    fn parse_ternary(&mut self) -> Result<Expr, Diagnostic> {
        let then = self.parse_or()?;
        if matches!(self.peek(), Tok::If) {
            self.bump();
            let cond = self.parse_or()?;
            let else_anchor = self.anchor();
            self.expect(&Tok::Else)?;
            // G-26: the else branch is one level deeper (IfExp node).
            self.bump_depth(else_anchor)?;
            let els = self.parse_expr()?;
            return Ok(Expr::IfExp {
                cond: Box::new(cond),
                then: Box::new(then),
                els: Box::new(els),
                hoisted_setup: false,
            });
        }
        Ok(then)
    }

    fn parse_or(&mut self) -> Result<Expr, Diagnostic> {
        let mut lhs = self.parse_and()?;
        while matches!(self.peek(), Tok::Or) {
            let op_anchor = self.anchor();
            self.bump();
            // G-26: each `or` adds one Bin level to the chain.
            self.bump_depth(op_anchor)?;
            let rhs = self.parse_and()?;
            lhs = Expr::bin(lhs, BinOp::Or, rhs);
        }
        Ok(lhs)
    }

    fn parse_and(&mut self) -> Result<Expr, Diagnostic> {
        let mut lhs = self.parse_not()?;
        while matches!(self.peek(), Tok::And) {
            let op_anchor = self.anchor();
            self.bump();
            // G-26: each `and` adds one Bin level to the chain.
            self.bump_depth(op_anchor)?;
            let rhs = self.parse_not()?;
            lhs = Expr::bin(lhs, BinOp::And, rhs);
        }
        Ok(lhs)
    }

    fn parse_not(&mut self) -> Result<Expr, Diagnostic> {
        if matches!(self.peek(), Tok::Not) {
            let op_anchor = self.anchor();
            self.bump();
            // G-26: `not` adds one Unary level (and one recursion level).
            self.bump_depth(op_anchor)?;
            let e = self.parse_not()?;
            return Ok(Expr::Unary(UnOp::Not, Box::new(e)));
        }
        self.parse_cmp()
    }

    fn parse_cmp(&mut self) -> Result<Expr, Diagnostic> {
        let start = self.anchor();
        let mut operands = vec![self.parse_bitor()?];
        let mut ops: Vec<BinOp> = Vec::new();
        loop {
            let not_in = matches!(self.peek(), Tok::Not)
                && matches!(self.toks.get(self.pos + 1).map(|t| &t.tok), Some(Tok::In));
            // `is not` is one operator (CPython): `is` directly
            // followed by `not`. The reverse order (`not is`) is
            // not an operator and stays a parse error downstream.
            let is_not = matches!(self.peek(), Tok::Is)
                && matches!(self.toks.get(self.pos + 1).map(|t| &t.tok), Some(Tok::Not));
            let op = match self.peek() {
                Tok::EqEq => BinOp::Eq,
                Tok::NotEq => BinOp::NotEq,
                Tok::Lt => BinOp::Lt,
                Tok::LtEq => BinOp::LtEq,
                Tok::Gt => BinOp::Gt,
                Tok::GtEq => BinOp::GtEq,
                Tok::In => BinOp::In,
                Tok::Is if is_not => {
                    self.bump();
                    BinOp::IsNot
                }
                Tok::Is => BinOp::Is,
                Tok::Not if not_in => {
                    self.bump();
                    BinOp::NotIn
                }
                _ => break,
            };
            ops.push(op);
            let op_anchor = self.anchor();
            self.bump();
            // G-26: each comparison adds one level to the chain.
            self.bump_depth(op_anchor)?;
            operands.push(self.parse_bitor()?);
        }
        if ops.is_empty() {
            return Ok(operands.pop().unwrap());
        }
        // Preserve the existing lowering for chains whose middle
        // operands are duplicable. A computed middle stays as a
        // single AST node and must be captured at the expression site.
        if operands[1..operands.len() - 1].iter().any(|mid| !duplicable(mid)) {
            if ops.iter().any(|op| matches!(op, BinOp::In | BinOp::NotIn | BinOp::Is | BinOp::IsNot)) {
                return Err(perr_at(self.line(), self.anchor(),
                    "a chained identity or membership comparison with a computed middle operand is not supported",
                ));
            }
            // Field-relative columns are not source columns.
            let anchor = self.fstr_line.map_or(start, |line| SourceAnchor::at(line, 0, None));
            return Ok(Expr::CompareChain { operands, ops, anchor });
        }
        let mut acc: Option<Expr> = None;
        for i in 0..ops.len() {
            let pair = Expr::bin(operands[i].clone(), ops[i], operands[i + 1].clone());
            acc = Some(match acc {
                None => pair,
                Some(a) => Expr::bin(a, BinOp::And, pair),
            });
        }
        Ok(acc.unwrap())
    }

    fn parse_bitor(&mut self) -> Result<Expr, Diagnostic> {
        let mut lhs = self.parse_bitxor()?;
        while matches!(self.peek(), Tok::BitOr) {
            let op_anchor = self.anchor();
            self.bump();
            // G-26: each `|` adds one Bin level to the chain.
            self.bump_depth(op_anchor)?;
            let rhs = self.parse_bitxor()?;
            lhs = Expr::bin(lhs, BinOp::BitOr, rhs);
        }
        Ok(lhs)
    }

    fn parse_bitxor(&mut self) -> Result<Expr, Diagnostic> {
        let mut lhs = self.parse_bitand()?;
        while matches!(self.peek(), Tok::BitXor) {
            let op_anchor = self.anchor();
            self.bump();
            // G-26: each `^` adds one Bin level to the chain.
            self.bump_depth(op_anchor)?;
            let rhs = self.parse_bitand()?;
            lhs = Expr::bin(lhs, BinOp::BitXor, rhs);
        }
        Ok(lhs)
    }

    fn parse_bitand(&mut self) -> Result<Expr, Diagnostic> {
        let mut lhs = self.parse_shift()?;
        while matches!(self.peek(), Tok::BitAnd) {
            let op_anchor = self.anchor();
            self.bump();
            // G-26: each `&` adds one Bin level to the chain.
            self.bump_depth(op_anchor)?;
            let rhs = self.parse_shift()?;
            lhs = Expr::bin(lhs, BinOp::BitAnd, rhs);
        }
        Ok(lhs)
    }

    fn parse_shift(&mut self) -> Result<Expr, Diagnostic> {
        let mut lhs = self.parse_add()?;
        loop {
            let op = match self.peek() {
                Tok::Shl => BinOp::Shl,
                Tok::Shr => BinOp::Shr,
                _ => break,
            };
            let op_anchor = self.anchor();
            self.bump();
            // G-26: each shift adds one Bin level to the chain.
            self.bump_depth(op_anchor)?;
            let rhs = self.parse_add()?;
            lhs = Expr::bin(lhs, op, rhs);
        }
        Ok(lhs)
    }

    fn parse_add(&mut self) -> Result<Expr, Diagnostic> {
        let mut lhs = self.parse_mul()?;
        loop {
            let op = match self.peek() {
                Tok::Plus => BinOp::Add,
                Tok::Minus => BinOp::Sub,
                _ => break,
            };
            let op_anchor = self.anchor();
            self.bump();
            // G-26: each `+`/`-` adds one Bin level to the chain.
            self.bump_depth(op_anchor)?;
            let rhs = self.parse_mul()?;
            lhs = Expr::bin(lhs, op, rhs);
        }
        Ok(lhs)
    }

    fn parse_mul(&mut self) -> Result<Expr, Diagnostic> {
        let mut lhs = self.parse_unary()?;
        loop {
            let op = match self.peek() {
                Tok::Star => BinOp::Mul,
                Tok::Slash => BinOp::Div,
                Tok::FloorDiv => BinOp::FloorDiv,
                Tok::Percent => BinOp::Mod,
                _ => break,
            };
            let op_anchor = self.anchor();
            self.bump();
            // G-26: each `*`/`/`/`//`/`%` adds one Bin level to the chain.
            self.bump_depth(op_anchor)?;
            let rhs = self.parse_unary()?;
            lhs = Expr::bin(lhs, op, rhs);
        }
        Ok(lhs)
    }

    fn parse_unary(&mut self) -> Result<Expr, Diagnostic> {
        if matches!(self.peek(), Tok::Await) {
            let op_anchor = self.anchor();
            self.bump();
            // G-26: `await` adds one level (and one recursion level).
            self.bump_depth(op_anchor)?;
            let e = self.parse_unary()?;
            return Ok(Expr::Await(Box::new(e)));
        }
        if matches!(self.peek(), Tok::Minus) {
            let op_anchor = self.anchor();
            self.bump();
            // G-26: unary `-` adds one Unary level (and one recursion level).
            self.bump_depth(op_anchor)?;
            let e = self.parse_unary()?;
            return Ok(Expr::Unary(UnOp::Neg, Box::new(e)));
        }
        if matches!(self.peek(), Tok::Plus) {
            let op_anchor = self.anchor();
            self.bump();
            // G-26: unary `+` is transparent (no AST node), so its
            // level is released once the operand is parsed.
            self.bump_depth(op_anchor)?;
            let r = self.parse_unary();
            self.depth -= 1;
            return r;
        }
        if matches!(self.peek(), Tok::Tilde) {
            let op_anchor = self.anchor();
            self.bump();
            // G-26: `~` adds one Unary level (and one recursion level).
            self.bump_depth(op_anchor)?;
            let e = self.parse_unary()?;
            return Ok(Expr::Unary(UnOp::BitNot, Box::new(e)));
        }
        self.parse_power()
    }

    /// Python power: `primary ** factor`, right-associative, and binding
    /// tighter than a unary minus on its left (`-2 ** 2 == -4`), while the
    /// exponent itself may carry a sign (`2 ** -1`).
    fn parse_power(&mut self) -> Result<Expr, Diagnostic> {
        let base = self.parse_postfix()?;
        if matches!(self.peek(), Tok::Pow) {
            let op_anchor = self.anchor();
            self.bump();
            // G-26: `**` adds one Bin level (right-associative recursion).
            self.bump_depth(op_anchor)?;
            let exp = self.parse_unary()?;
            return Ok(Expr::bin(base, BinOp::Pow, exp));
        }
        Ok(base)
    }

    /// Called only after a real argument. Consume at most one comma;
    /// a second comma still has to parse as a new argument and fails.
    fn call_has_more_args(&mut self, allow_trailing_comma: bool) -> bool {
        if !matches!(self.peek(), Tok::Comma) {
            return false;
        }
        self.bump();
        !allow_trailing_comma || !matches!(self.peek(), Tok::RParen)
    }

    fn parse_postfix(&mut self) -> Result<Expr, Diagnostic> {
        // Start anchor of the whole postfix chain (P0b): the first
        // token of the base atom. Every Call/Index/Attr built in
        // this call starts here; nested postfix calls capture their
        // own start the same way.
        let base_start = self.anchor();
        let mut e = self.parse_atom()?;
        loop {
            match self.peek() {
                Tok::LParen => {
                    let allow_trailing_comma = matches!(&e, Expr::Name(..));
                    let open_anchor = self.anchor();
                    self.bump();
                    // G-26: a call adds one level (Call node).
                    self.bump_depth(open_anchor)?;
                    let mut args = Vec::new();
                    let mut kwargs: Vec<(String, Expr)> = Vec::new();
                    if !matches!(self.peek(), Tok::RParen) {
                        loop {
                            if matches!(self.peek(), Tok::Star) || matches!(self.peek(), Tok::Pow) {
                                return Err(perr_at(self.line(), self.anchor(),
                                    "*args/**kwargs unpacking at call sites is not supported yet (D3 later item)",
                                ));
                            }
                            if let Tok::Ident(kname) = self.peek().clone() {
                                if matches!(self.peek2(), Tok::Assign) {
                                    self.bump();
                                    self.bump();
                                    if kwargs.iter().any(|(k, _)| *k == kname) {
                                        return Err(perr_at(self.line(), self.anchor(),
                                            &format!("keyword argument `{}` given twice", kname),
                                        ));
                                    }
                                    let v = self.parse_expr()?;
                                    kwargs.push((kname, v));
                                    if !self.call_has_more_args(allow_trailing_comma) {
                                        break;
                                    }
                                    continue;
                                }
                            }
                            if !kwargs.is_empty() {
                                return Err(perr_at(self.line(), self.anchor(),
                                    "positional argument follows keyword argument",
                                ));
                            }
                            // A positional argument is a named
                            // expression in CPython's grammar:
                            // `f(x := 5)` is legal bare. (Keyword
                            // values above stay parse_expr —
                            // `f(k=x := 5)` is a SyntaxError.)
                            args.push(self.parse_condition_expr()?);
                            if !self.call_has_more_args(allow_trailing_comma) {
                                break;
                            }
                        }
                    }
                    self.expect(&Tok::RParen)?;
                    let call_span = self.span_past(base_start, self.prev_tok());
                    e = Expr::Call(Box::new(e), args, kwargs, call_span);
                }
                Tok::LBracket => {
                    let open_anchor = self.anchor();
                    self.bump();
                    // G-26: a subscript/slice adds one level (Index/Slice node).
                    self.bump_depth(open_anchor)?;
                    // Subscript parts are named expressions in
                    // CPython's grammar: `a[x := 5]` (and slice
                    // bounds) are legal unparenthesised.
                    let mut lo = None;
                    if !matches!(self.peek(), Tok::Colon) {
                        lo = Some(Box::new(self.parse_condition_expr()?));
                    }
                    if matches!(self.peek(), Tok::Colon) {
                        self.bump();
                        let mut hi = None;
                        if !matches!(self.peek(), Tok::Colon | Tok::RBracket) {
                            hi = Some(Box::new(self.parse_condition_expr()?));
                        }
                        let mut step = None;
                        if matches!(self.peek(), Tok::Colon) {
                            self.bump();
                            if !matches!(self.peek(), Tok::RBracket) {
                                step = Some(Box::new(self.parse_condition_expr()?));
                            }
                        }
                        self.expect(&Tok::RBracket)?;
                        e = Expr::Slice(Box::new(e), lo, hi, step);
                    } else {
                        self.expect(&Tok::RBracket)?;
                        let index_span = self.span_past(base_start, self.prev_tok());
                        e = Expr::Index(Box::new(e), lo.unwrap(), index_span);
                    }
                }
                Tok::Dot => {
                    let dot_anchor = self.anchor();
                    self.bump();
                    // G-26: an attribute step adds one level (Attr/Call node).
                    self.bump_depth(dot_anchor)?;
                    // The attribute-name token, for the Attr span's
                    // end (P0b). Captured before the bump consumes it.
                    let method_tok = self.cur_tok().clone();
                    let method = match self.bump() {
                        Tok::Ident(n) => n,
                        // Keywords are legal attribute names in
                        // CPython (`obj.is`); `is` lexed as an
                        // identifier before 171-B, so keep it
                        // readable here.
                        Tok::Is => "is".to_string(),
                        t => {
                            return Err(perr_at(self.line(), anchor_of(self.prev_tok()),
                                &format!("expected an attribute name after ., found {:?}", t),
                            ))
                        }
                    };
                    if !matches!(self.peek(), Tok::LParen) {
                        // Attribute access (D4): `base.name`.
                        let attr_span =
                            self.span_to_ident_end(base_start, &method_tok, &method);
                        e = Expr::Attr(Box::new(e), method, attr_span);
                        continue;
                    }
                    self.expect(&Tok::LParen)?;
                    let mut args = Vec::new();
                    if !matches!(self.peek(), Tok::RParen) {
                        loop {
                            // Method-call arguments are named
                            // expressions too (see the Call branch).
                            args.push(self.parse_condition_expr()?);
                            if matches!(self.peek(), Tok::Comma) {
                                self.bump();
                            } else {
                                break;
                            }
                        }
                    }
                    self.expect(&Tok::RParen)?;
                    match e {
                        Expr::Name(n, _) => {
                            e = Expr::MethodCall { obj: n, method, args };
                        }
                        // D5: a method call on a general base
                        // (a string literal, a subscript, a call
                        // result) desugars to a call through the
                        // attribute, which the emitter routes to
                        // the builtin method set or getattr.
                        _ => {
                            let attr_span =
                                self.span_to_ident_end(base_start, &method_tok, &method);
                            let attr = Expr::Attr(Box::new(e), method, attr_span);
                            let call_span = self.span_past(base_start, self.prev_tok());
                            e = Expr::Call(Box::new(attr), args, Vec::new(), call_span);
                        }
                    }
                }
                _ => break,
            }
        }
        Ok(e)
    }

    /// Comprehension clauses after the element expression:
    /// `for v in iter [if cond] [for ...] ...` (D5). The loop
    /// target is a plain name in v1 (tuple targets are refused
    /// loudly). The iterable is an or-expression: an
    /// unparenthesised ternary there would swallow the first
    /// `if` clause, exactly as in CPython's grammar.
    fn parse_comp_clauses(&mut self) -> Result<Vec<CompClause>, Diagnostic> {
        let mut clauses = Vec::new();
        loop {
            if matches!(self.peek(), Tok::For) {
                self.bump();
                let var = match self.bump() {
                    Tok::Ident(n) => n,
                    t => {
                        return Err(perr_at(self.line(), anchor_of(self.prev_tok()),
                            &format!(
                                "comprehension target must be a plain name in v1, found {:?}",
                                t
                            ),
                        ))
                    }
                };
                if !matches!(self.bump(), Tok::In) {
                    return Err(perr_at(self.line(), anchor_of(self.prev_tok()), "expected `in` in a comprehension clause"));
                }
                let iter = self.parse_or()?;
                clauses.push(CompClause::For { var, iter });
            } else if matches!(self.peek(), Tok::If) {
                self.bump();
                let cond = self.parse_condition_expr()?;
                clauses.push(CompClause::If(cond));
            } else {
                break;
            }
        }
        if !matches!(clauses.first(), Some(CompClause::For { .. })) {
            return Err(perr_at(self.line(), self.anchor(), "a comprehension must start with a for clause"));
        }
        Ok(clauses)
    }

    /// Each literal is already decoded using its own quoting and raw
    /// rules. Fold only consecutive text tokens, never across a comma
    /// or a logical Newline. Implicitly joined lines already have no
    /// Newline token, so they need no separate parser rule.
    fn finish_text_literal(&mut self, mut text: String) -> Result<Expr, Diagnostic> {
        while let Tok::Str(next) = self.peek() {
            text.push_str(next);
            // A string token is always followed by at least Eof.
            self.pos += 1;
        }
        self.check_literal_boundary()?;
        Ok(Expr::Str(text))
    }

    /// The only adjacent-literal run admitted above is text. Point to
    /// the token that would extend the run, not to its first literal.
    fn check_literal_boundary(&self) -> Result<(), Diagnostic> {
        if matches!(self.peek(), Tok::Str(_) | Tok::Bytes(_) | Tok::FStr(_)) {
            return Err(match self.fstr_line {
                // A field sub-parser has fragment-relative columns.
                Some(line) => perr(line, "adjacent literals containing bytes or f-strings are not supported"),
                None => perr_at(self.line(), self.anchor(),
                    "adjacent literals containing bytes or f-strings are not supported"),
            });
        }
        Ok(())
    }

    fn parse_atom(&mut self) -> Result<Expr, Diagnostic> {
        let line = self.line();
        // Start anchor of this atom (P0b): the current token is the
        // atom's first token. Used for the Name span below; the
        // postfix layer captures its own start the same way.
        let start = self.anchor();
        match self.bump() {
            Tok::Int(v) => Ok(Expr::Int(v)),
            Tok::BigInt(s) => Ok(Expr::BigInt(s)),
            Tok::Float(v) => Ok(Expr::Float(v)),
            Tok::Str(s) => self.finish_text_literal(s),
            Tok::Bytes(bs) => {
                self.check_literal_boundary()?;
                Ok(Expr::Bytes(bs))
            }
            Tok::FStr(parts) => {
                // G-26: an f-string is one AST level, and its
                // fields inherit this depth (see new_with_depth),
                // so nested f-strings accumulate instead of
                // resetting the bound at every field.
                self.bump_depth(start)?;
                let mut out = Vec::new();
                for p in parts {
                    out.push(parse_fstr_part(p, line, self.depth)?);
                }
                self.check_literal_boundary()?;
                Ok(Expr::FStr(out))
            }
            Tok::True => Ok(Expr::Bool(true)),
            Tok::False => Ok(Expr::Bool(false)),
            Tok::NoneLit => Ok(Expr::NoneLit),
            Tok::Ident(n) => {
                let span = ExprSpan::from_name(start, &n);
                Ok(Expr::Name(n, span))
            }
            Tok::LParen => {
                // G-26: parens add parser recursion but no AST node,
                // so the level is released after the closer; every
                // return in this arm carries the paired decrement.
                self.bump_depth(start)?;
                if matches!(self.peek(), Tok::RParen) {
                    self.bump();
                    self.depth -= 1;
                    return Ok(Expr::TupleLit(Vec::new()));
                }
                let first_anchor = self.anchor();
                let first = self.parse_expr()?;
                if matches!(self.peek(), Tok::Walrus) {
                    // `(name := value)`: the parenthesised
                    // assignment expression, legal in any
                    // expression position. The target must be a
                    // plain name (CPython's rule).
                    let name = match first {
                        Expr::Name(n, _) => n,
                        _ => {
                            return Err(perr_at(line, first_anchor,
                                "the target of := must be a plain name",
                            ))
                        }
                    };
                    self.bump();
                    let value = self.parse_expr()?;
                    self.expect(&Tok::RParen)?;
                    self.depth -= 1;
                    return Ok(Expr::Walrus { name, value: Box::new(value) });
                }
                if matches!(self.peek(), Tok::For) {
                    let clauses = self.parse_comp_clauses()?;
                    self.expect(&Tok::RParen)?;
                    self.depth -= 1;
                    return Ok(Expr::Comp {
                        kind: CompKind::GenExp,
                        key: Box::new(first),
                        value: None,
                        clauses,
                    });
                }
                if matches!(self.peek(), Tok::Comma) {
                    let mut elems = vec![first];
                    while matches!(self.peek(), Tok::Comma) {
                        self.bump();
                        if matches!(self.peek(), Tok::RParen) {
                            break;
                        }
                        elems.push(self.parse_expr()?);
                    }
                    self.expect(&Tok::RParen)?;
                    self.depth -= 1;
                    return Ok(Expr::TupleLit(elems));
                }
                self.expect(&Tok::RParen)?;
                self.depth -= 1;
                Ok(first)
            }
            Tok::LBracket => {
                // G-26: a list literal is one AST level while its
                // elements parse; released after the closer (same
                // pairing discipline as the paren arm).
                self.bump_depth(start)?;
                let mut elems = Vec::new();
                if !matches!(self.peek(), Tok::RBracket) {
                    let first = self.parse_expr()?;
                    if matches!(self.peek(), Tok::For) {
                        let clauses = self.parse_comp_clauses()?;
                        self.expect(&Tok::RBracket)?;
                        self.depth -= 1;
                        return Ok(Expr::Comp {
                            kind: CompKind::List,
                            key: Box::new(first),
                            value: None,
                            clauses,
                        });
                    }
                    elems.push(first);
                    while matches!(self.peek(), Tok::Comma) {
                        self.bump();
                        if matches!(self.peek(), Tok::RBracket) {
                            break;
                        }
                        elems.push(self.parse_expr()?);
                    }
                }
                self.expect(&Tok::RBracket)?;
                self.depth -= 1;
                Ok(Expr::ListLit(elems))
            }
            Tok::LBrace => {
                // G-26: a dict/set literal is one AST level while
                // its elements parse; released after the closer.
                self.bump_depth(start)?;
                if matches!(self.peek(), Tok::RBrace) {
                    self.bump();
                    self.depth -= 1;
                    return Ok(Expr::DictLit(Vec::new()));
                }
                let first = self.parse_expr()?;
                if matches!(self.peek(), Tok::Colon) {
                    self.bump();
                    let v = self.parse_expr()?;
                    if matches!(self.peek(), Tok::For) {
                        let clauses = self.parse_comp_clauses()?;
                        self.expect(&Tok::RBrace)?;
                        self.depth -= 1;
                        return Ok(Expr::Comp {
                            kind: CompKind::Dict,
                            key: Box::new(first),
                            value: Some(Box::new(v)),
                            clauses,
                        });
                    }
                    let mut pairs = vec![(first, v)];
                    while matches!(self.peek(), Tok::Comma) {
                        self.bump();
                        if matches!(self.peek(), Tok::RBrace) {
                            break;
                        }
                        let k = self.parse_expr()?;
                        self.expect(&Tok::Colon)?;
                        let v = self.parse_expr()?;
                        pairs.push((k, v));
                    }
                    self.expect(&Tok::RBrace)?;
                    self.depth -= 1;
                    return Ok(Expr::DictLit(pairs));
                }
                if matches!(self.peek(), Tok::For) {
                    let clauses = self.parse_comp_clauses()?;
                    self.expect(&Tok::RBrace)?;
                    self.depth -= 1;
                    return Ok(Expr::Comp {
                        kind: CompKind::Set,
                        key: Box::new(first),
                        value: None,
                        clauses,
                    });
                }
                let mut elems = vec![first];
                while matches!(self.peek(), Tok::Comma) {
                    self.bump();
                    if matches!(self.peek(), Tok::RBrace) {
                        break;
                    }
                    elems.push(self.parse_expr()?);
                }
                self.expect(&Tok::RBrace)?;
                self.depth -= 1;
                Ok(Expr::SetLit(elems))
            }
            t => Err(perr_at(line, anchor_of(self.prev_tok()), &format!("unexpected token {:?} in expression", t))),
        }
    }
}

/// Map an augmented-assignment token (`+=`, `//=`, `**=`, ...) to its
/// binary operator.
fn aug_op(t: &Tok) -> Option<BinOp> {
    Some(match t {
        Tok::PlusEq => BinOp::Add,
        Tok::MinusEq => BinOp::Sub,
        Tok::StarEq => BinOp::Mul,
        Tok::SlashEq => BinOp::Div,
        Tok::FloorDivEq => BinOp::FloorDiv,
        Tok::PercentEq => BinOp::Mod,
        Tok::PowEq => BinOp::Pow,
        Tok::BitAndEq => BinOp::BitAnd,
        Tok::BitOrEq => BinOp::BitOr,
        Tok::BitXorEq => BinOp::BitXor,
        Tok::ShlEq => BinOp::Shl,
        Tok::ShrEq => BinOp::Shr,
        _ => return None,
    })
}

/// True when an expression is pure and deterministic, so evaluating it
/// twice yields the same value with no observable difference (used by
/// chained comparisons, which duplicate their middle operands).
pub(crate) fn duplicable(e: &Expr) -> bool {
    match e {
        Expr::Int(_) | Expr::BigInt(_) | Expr::Float(_) | Expr::Str(_) | Expr::Bool(_) | Expr::NoneLit | Expr::Name(_, _) => true,
        Expr::Index(a, b, _) => duplicable(a) && duplicable(b),
        Expr::Slice(a, lo, hi, st) => {
            duplicable(a)
                && [lo, hi, st]
                    .iter()
                    .all(|o| o.as_ref().map(|e| duplicable(e)).unwrap_or(true))
        }
        Expr::Bin { left: a, right: b, .. } => duplicable(a) && duplicable(b),
        Expr::Unary(_, a) => duplicable(a),
        _ => false,
    }
}

/// Re-parse the source of one f-string `{...}` interpolation as an
/// expression of its own.
/// Annotate a diagnostic raised inside an f-string interpolation:
/// the inner lexer/parser saw only the fragment, so its line is
/// fragment-relative; re-anchor it at the f-string's own line and
/// record the context in the note instead of flattening the inner
/// diagnostic into a message string.
fn fstr_ctx(mut d: Diagnostic, line: u32) -> Diagnostic {
    if let Some(s) = d.sites.first_mut() {
        s.line = line;
    }
    // G-26: the note is a single marker, not one per nesting
    // level -- nested f-string fields re-enter fstr_ctx once
    // per level, and with_note appends, so without this guard a
    // 257-deep f-string would carry the marker 256 times.
    if !d.note
        .as_deref()
        .is_some_and(|n| n.contains("raised inside an f-string expression"))
    {
        d = d.with_note("raised inside an f-string expression".to_string());
    }
    d
}

fn parse_fstr_expr(src: &str, line: u32, depth: usize) -> Result<Expr, Diagnostic> {
    let toks = crate::lexer::lex(src).map_err(|d| fstr_ctx(d, line))?;
    // G-26: inherit the enclosing depth (see Parser::new_with_depth)
    // and the field's .psa line (see `fstr_line`).
    let mut p = Parser::new_with_depth(toks, depth, line);
    let e = p.parse_expr().map_err(|d| fstr_ctx(d, line))?;
    match p.peek() {
        Tok::Newline | Tok::Eof => Ok(e),
        // Line-only on purpose (diag block 3, slice 3c): this
        // sub-parser's tokens are lexed from the field text alone,
        // so their columns are field-relative, not source columns;
        // attaching one would state a wrong position. The field's
        // source column is not threaded into parse_fstr_expr.
        t => Err(perr(
            line,
            &format!("trailing token {} in f-string expression", tok_word(t)),
        )),
    }
}

/// Build one AST f-string part from a scanned part. A format
/// spec is parsed recursively: the spec source is scanned as a
/// mini f-string whose nested fields may carry their own
/// conversions and specs.
fn parse_fstr_part(p: crate::lexer::FPart, line: u32, depth: usize) -> Result<FStrPart, Diagnostic> {
    match p {
        crate::lexer::FPart::Lit(s) => Ok(FStrPart::Lit(s)),
        crate::lexer::FPart::Expr(src) => Ok(FStrPart::Field {
            value: parse_fstr_expr(&src, line, depth)?,
            conv: None,
            debug: None,
            spec: None,
        }),
        crate::lexer::FPart::Fmt { src, conv, debug, spec } => {
            let spec = match spec {
                Some(spec_src) => {
                    let raw = crate::lexer::scan_fstring_fragment(&spec_src, line)
                        .map_err(|d| fstr_ctx(d, line))?;
                    let mut parts = Vec::new();
                    for sp in raw {
                        parts.push(parse_fstr_part(sp, line, depth)?);
                    }
                    Some(parts)
                }
                None => None,
            };
            Ok(FStrPart::Field {
                value: parse_fstr_expr(&src, line, depth)?,
                conv,
                debug,
                spec,
            })
        }
    }
}

/// Prove a closed arithmetic step before reusing the literal-step
/// lowerer. This has no name or call evaluation to hoist or erase.
/// Check every operation, not just the final result. The unsigned
/// literal spelling of signed MIN under unary minus remains valid.
fn fold_range_step(expr: &Expr) -> Option<i64> {
    checked_i64(expr, &|_| None)
}

fn checked_i64(expr: &Expr, formal: &impl Fn(&str) -> Option<i64>) -> Option<i64> {
    match expr {
        Expr::Int(n) => Some(*n),
        Expr::Name(name, _) => formal(name),
        Expr::Unary(UnOp::Neg, inner) => match &**inner {
            Expr::BigInt(digits) if digits == "9223372036854775808" => Some(i64::MIN),
            other => checked_i64(other, formal)?.checked_neg(),
        },
        Expr::Bin { left, op, right, hoisted_setup: false } => {
            let lhs = checked_i64(left, formal)?;
            let rhs = checked_i64(right, formal)?;
            match op {
                BinOp::Add => lhs.checked_add(rhs),
                BinOp::Sub => lhs.checked_sub(rhs),
                BinOp::Mul => lhs.checked_mul(rhs),
                _ => None,
            }
        }
        _ => None,
    }
}

fn prove_direct_range_steps(p: &mut Program) -> Result<(), Diagnostic> {
    let Some(first) = p.top.iter().find_map(|stmt| match stmt {
        Stmt::ForRange { step: RangeStep::Direct { at, .. }, .. } => Some(*at),
        _ => None,
    }) else { return Ok(()); };
    // The standalone scalar profile rules out shadowing/mutation via
    // globals, importing code, callback values, attributes, or other
    // arbitrary calls, even in bounds or earlier/later statements.
    annotation_profile::check_direct_range(p).map_err(|_| unproved_range_step(first))?;
    for stmt in &mut p.top {
        if let Stmt::ForRange { step: RangeStep::Direct { call, at, exact }, .. } = stmt {
            *exact = Some(direct_range_result(call, &p.funcs)
                .and_then(std::num::NonZeroI64::new)
                .ok_or_else(|| unproved_range_step(*at))?);
        }
    }
    Ok(())
}

/// Verify one fixed definition applied to known signed i64 arguments.
/// The only admitted preliminary statements are inert pass and ordinary
/// unshadowed prints of scalar values. Nothing here executes or removes
/// the source call; this is just the signed range guard's certificate.
fn direct_range_result(call: &Expr, defs: &[Func]) -> Option<i64> {
    let Expr::Call(callee, args, kwargs, _) = call else { return None; };
    let Expr::Name(name, _) = &**callee else { return None; };
    let def = defs.iter().find(|d| &d.name == name)?;
    if !kwargs.is_empty() || def.params.len() != args.len()
        || def.params.iter().any(|(_, default)| default.is_some())
    {
        return None;
    }
    let values: Vec<i64> = args.iter().map(fold_range_step).collect::<Option<_>>()?;
    let formal = |name: &str| def.params.iter().zip(&values)
        .find_map(|((param, _), value)| (param == name).then_some(*value));
    let (last, prefix) = def.body.split_last()?;
    let Stmt::Return { value: Some(result), .. } = last else { return None; };
    if !prefix.iter().all(|stmt| match stmt {
        Stmt::Pass { .. } => true,
        Stmt::ExprStmt { value: Expr::Call(callee, args, kwargs, _), .. } =>
            matches!(&**callee, Expr::Name(name, _) if name == "print") && kwargs.is_empty()
                && matches!(args.as_slice(), [v]
                    if matches!(v, Expr::Str(_)) || checked_i64(v, &formal).is_some()),
        _ => false,
    }) {
        return None;
    }
    checked_i64(result, &formal)
}

#[derive(Clone, Copy)]
enum ContinueSearch {
    Any,
    CrossingWrapper,
}

fn contains_continue(stmts: &[Stmt], search: ContinueSearch) -> bool {
    for s in stmts {
        match s {
            Stmt::Continue { .. } if matches!(search, ContinueSearch::Any) => return true,
            Stmt::If { arms, els, .. } => {
                for (_, b) in arms {
                    if contains_continue(b, search) {
                        return true;
                    }
                }
                if let Some(b) = els {
                    if contains_continue(b, search) {
                        return true;
                    }
                }
            }
            Stmt::While { els, .. }
            | Stmt::ForRange { els, .. }
            | Stmt::ForEach { els, .. } => {
                // A continue inside a nested loop's BODY belongs
                // to that loop and is not scanned. A continue in
                // its ELSE clause, however, targets the loop this
                // scan is protecting (the else clause sits outside
                // the nested loop), so the else body is scanned
                // like ordinary body code.
                if let Some(b) = els {
                    if contains_continue(b, search) {
                        return true;
                    }
                }
            }
            Stmt::Try { body, handlers, els, finally, .. } => {
                // Continue here exits through the wrapper if it
                // targets the loop being scanned.
                if contains_continue(body, ContinueSearch::Any) {
                    return true;
                }
                for h in handlers {
                    if contains_continue(&h.body, ContinueSearch::Any) {
                        return true;
                    }
                }
                if let Some(b) = els {
                    if contains_continue(b, ContinueSearch::Any) {
                        return true;
                    }
                }
                if let Some(b) = finally {
                    if contains_continue(b, ContinueSearch::Any) {
                        return true;
                    }
                }
            }
            Stmt::With { body, .. } => {
                if contains_continue(body, ContinueSearch::Any) {
                    return true;
                }
            }
            Stmt::Match { cases, .. } => {
                for c in cases {
                    if contains_continue(&c.body, search) {
                        return true;
                    }
                }
            }
            _ => {}
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lexer::lex;

    fn parse_src(src: &str) -> Result<Program, Diagnostic> {
        let toks = lex(src).expect("fixture must lex");
        Parser::new(toks).parse_program()
    }

    #[test]
    fn adjacent_text_folds_decoded_values_on_one_logical_line() {
        let src = r#""\x41" 'B'
"separate"
(r"\n" # join inside parentheses
 "\n")
"#;
        let prog = parse_src(src).expect("ordinary adjacent text");
        let texts: Vec<_> = prog.top.iter().map(|stmt| match stmt {
            Stmt::ExprStmt { value: Expr::Str(s), .. } => s.as_str(),
            _ => panic!("expected one text literal per statement"),
        }).collect();
        assert_eq!(texts, ["AB", "separate", "\\n\n"]);
    }

    #[test]
    fn adjacent_text_folds_in_a_literal_pattern() {
        let prog = parse_src("match word:\n    case 'x' \"y\":\n        pass\n").unwrap();
        let Stmt::Match { cases, .. } = &prog.top[0] else {
            panic!("expected match");
        };
        assert!(matches!(&cases[0].pattern, Pattern::Lit(Expr::Str(s)) if s == "xy"));
    }

    #[test]
    fn trailing_commas_do_not_add_parameters_or_arguments() {
        let prog = parse_src("def f(a, b=2,):\n    return a + b\nf(1, b=3,)\n").unwrap();
        let params = &prog.funcs[0].params;
        assert_eq!(params.len(), 2);
        assert!(matches!(&params[1], (name, Some(Expr::Int(2))) if name == "b"));
        let Stmt::ExprStmt { value: Expr::Call(_, args, kwargs, span), .. } = &prog.top[0]
        else {
            panic!("expected direct call");
        };
        assert!(matches!(args.as_slice(), [Expr::Int(1)]));
        assert!(matches!(kwargs.as_slice(), [(name, Expr::Int(3))] if name == "b"));
        assert_eq!((span.start.line, span.start.col, span.end_line, span.end_col), (3, 1, 3, 11));
    }

    #[test]
    fn named_call_trailing_comma_is_not_an_empty_tuple_argument() {
        let prog = parse_src("f((1,),)\n").unwrap();
        let Stmt::ExprStmt { value: Expr::Call(_, args, kwargs, _), .. } = &prog.top[0]
        else {
            panic!("expected direct call");
        };
        assert!(kwargs.is_empty());
        assert!(matches!(args.as_slice(), [Expr::TupleLit(elems)] if matches!(elems.as_slice(), [Expr::Int(1)])));
    }

    #[test]
    fn computed_comparison_chain_stores_each_operand_and_start_once() {
        let prog = parse_src("flag = (0 < observe(2) <= 4 != 5)\n").unwrap();
        let Stmt::Assign { value: Expr::CompareChain { operands, ops, anchor }, .. } = &prog.top[0] else {
            panic!("expected one computed comparison chain");
        };
        assert!(matches!(operands.as_slice(),
            [Expr::Int(0), Expr::Call(_, args, _, _), Expr::Int(4), Expr::Int(5)]
            if matches!(args.as_slice(), [Expr::Int(2)])));
        assert_eq!(ops.as_slice(), &[BinOp::Lt, BinOp::LtEq, BinOp::NotEq]);
        assert_eq!((anchor.line, anchor.col), (1, 9));
    }

    #[test]
    fn grouped_targets_keep_fixed_slots_and_do_not_change_expression_statements() {
        let prog = parse_src("[a, b] = seen(1), seen(2),; (a, b)\n(c,) = [3]\n").unwrap();
        assert!(matches!(&prog.top[0], Stmt::MultiAssign { names, values, grouped_scalar: true, .. }
            if names == &["a", "b"] && matches!(values.as_slice(), [Expr::Call(..), Expr::Call(..)])));
        assert!(matches!(&prog.top[1], Stmt::ExprStmt { value: Expr::TupleLit(..), .. }));
        assert!(matches!(&prog.top[2], Stmt::MultiAssign { names, values, grouped_scalar: true, .. }
            if names == &["c"] && matches!(values.as_slice(), [Expr::Int(3)])));
    }

    #[test]
    fn bare_target_trailing_comma_reuses_fixed_scalar_unpack() {
        let p = parse_src("x, = [1]\na, b, = 2, 3,; x, b = 4, 5\n").unwrap();
        assert!(matches!(&p.top[0], Stmt::MultiAssign { names, values, grouped_scalar: true, .. }
            if names == &["x"] && matches!(values.as_slice(), [Expr::Int(1)])));
        assert!(matches!(&p.top[1], Stmt::MultiAssign { names, values, grouped_scalar: true, .. }
            if names == &["a", "b"] && matches!(values.as_slice(), [Expr::Int(2), Expr::Int(3)])));
        assert!(matches!(&p.top[2], Stmt::MultiAssign { grouped_scalar: false, .. }));
        assert_eq!(parse_src("x,, = [1]\n").expect_err("only one trailing comma").code, "PSA-P050");
    }

    #[test]
    fn fixed_bare_unpack_accepts_one_rhs_trailing_comma_only() {
        let p = parse_src("a, b = 1, 2,; c, d = 3, 4\n").unwrap();
        assert!(matches!(&p.top[0], Stmt::MultiAssign { names, values, grouped_scalar: true, .. }
            if names == &["a", "b"] && matches!(values.as_slice(), [Expr::Int(1), Expr::Int(2)])));
        assert!(matches!(&p.top[1], Stmt::MultiAssign { grouped_scalar: false, .. }));
        assert_eq!(parse_src("a, b = [1, 2],\n").unwrap_err().code, "PSA-P070");
        for bad in ["a, b = 1,, 2\n", "a, b = 1, 2,,\n", "a = b = 1, 2,\n"] {
            assert_eq!(parse_src(bad).unwrap_err().code, "PSA-P062");
        }
    }

    #[test]
    fn nested_literal_unpack_proves_every_group_and_stages_only_leaves() {
        let p = parse_src("((a, b), [c]) = ([seen(1), seen(2)], (seen(3),))\n").unwrap();
        let Stmt::MultiAssign { names, values, grouped_scalar: true, .. } = &p.top[0] else {
            panic!("expected scalar staging after the nested shape proof");
        };
        assert_eq!(names, &["a", "b", "c"]);
        let observed: Vec<i64> = values.iter().map(|value| match value {
            Expr::Call(_, args, _, _) => match args.as_slice() {
                [Expr::Int(n)] => *n,
                _ => panic!("expected exactly one literal argument"),
            },
            _ => panic!("expected a scalar leaf call, not a sequence object"),
        }).collect();
        assert_eq!(observed, [1, 2, 3]);
        assert_eq!(parse_src("((a, b), c) = ((1,), (2, 3))\n").unwrap_err().code, "PSA-P070");
        assert_eq!(parse_src("((a,), b) = ((1), 2)\n").unwrap_err().code, "PSA-P069");
    }

    #[test]
    fn closed_range_step_folds_only_checked_nonzero_integer_arithmetic() {
        let prog = parse_src("for i in range(1, 6, -(2 * 2 - 1),):\n    pass\n").unwrap();
        assert!(matches!(&prog.top[0], Stmt::ForRange {
            step: RangeStep::Literal(-3), requires_builtin_range: true, ..
        }));

        let prog = parse_src("for i in range(1, 6, -9223372036854775808 + 1):\n    pass\n").unwrap();
        let Stmt::ForRange { step: RangeStep::Literal(step), .. } = &prog.top[0] else {
            panic!("expected for-range after proving the step");
        };
        assert_eq!(*step, i64::MIN + 1);

        for step in ["4 - 4", "0 * mark() + 2", "(9223372036854775807 + 1) - 1",
                     "(-9223372036854775808 - 1) + 1", "2 // 1", "True + 1"] {
            let source = format!("for i in range(1, 6, {step}):\n    pass\n");
            let d = parse_src(&source).expect_err("unproved step must not reach the lowerer");
            assert_eq!(d.code, "PSA-P022");
        }
    }

    #[test]
    fn direct_range_step_requires_a_closed_nonzero_result_and_keeps_the_call() {
        let parse_entry = |src| Parser::standalone_entry(crate::lexer::lex(src).unwrap()).parse_program();
        let prog = parse_entry(
            "def step(n):\n    print(n)\n    return n - 4\n\nfor i in range(8, 0, step(2)):\n    pass\n",
        ).unwrap();
        let Stmt::ForRange { step: RangeStep::Direct { call, exact: Some(n), .. }, .. } = &prog.top[0] else {
            panic!("expected a verified direct step with its original call");
        };
        assert_eq!(n.get(), -2);
        assert!(matches!(&**call, Expr::Call(_, args, _, _) if matches!(args.as_slice(), [Expr::Int(2)])));

        for src in [
            "def step(n):\n    print(n)\n    return n - 2\nfor i in range(8, 0, step(2)):\n    pass\n",
            "def step(n):\n    return (n + 9223372036854775807) - 9223372036854775807\nfor i in range(0, 4, step(1)):\n    pass\n",
            "def step(n):\n    return n\nstep = 7\nfor i in range(0, 4, step(2)):\n    pass\n",
            "def step(n):\n    return n\nx = 2\nfor i in range(0, 4, step(x)):\n    pass\n",
        ] {
            assert_eq!(parse_entry(src).unwrap_err().code, "PSA-P022");
        }
    }

    #[test]
    fn foreach_continue_marks_the_lexical_target() {
        let nested = parse_src("for a in xs:\n    for b in ys:\n        continue\n").unwrap();
        let Stmt::ForEach { has_direct_continue, body, .. } = &nested.top[0] else {
            panic!("expected outer for-each");
        };
        assert!(!*has_direct_continue);
        assert!(matches!(&body[0], Stmt::ForEach { has_direct_continue: true, .. }));

        let els = parse_src("for a in xs:\n    for b in ys:\n        pass\n    else:\n        continue\n").unwrap();
        let Stmt::ForEach { has_direct_continue, body, .. } = &els.top[0] else {
            panic!("expected outer for-each");
        };
        assert!(*has_direct_continue);
        assert!(matches!(&body[0], Stmt::ForEach { has_direct_continue: false, .. }));
    }

    #[test]
    fn semicolon_statements_keep_original_anchors() {
        let prog = parse_src("n = 1; print(n); # end\n").unwrap();
        assert_eq!(prog.top.len(), 2);
        let first = prog.top[0].anchor();
        let second = prog.top[1].anchor();
        assert_eq!((first.line, first.col, second.line, second.col), (1, 1, 1, 8));
    }

    #[test]
    fn semicolon_statements_stay_in_the_inline_arm() {
        let s = "if 0: print(1); print(2);\nelse: print(3); print(4)\nprint(5)\n";
        let prog = parse_src(s).unwrap();
        assert_eq!(prog.top.len(), 2);
        let Stmt::If { arms, els, .. } = &prog.top[0] else {
            panic!("expected an if statement");
        };
        assert_eq!(arms[0].1.len(), 2);
        assert_eq!(els.as_ref().unwrap().len(), 2);
    }

    #[test]
    fn final_semicolon_preserves_tuple_and_bare_returns() {
        let prog = parse_src("def one(): return 1,;\ndef none(): return;").unwrap();
        assert!(matches!(prog.funcs[0].body.as_slice(),
            [Stmt::Return { value: Some(Expr::TupleLit(elems)), .. }]
            if matches!(elems.as_slice(), [Expr::Int(1)])));
        assert!(matches!(prog.funcs[1].body.as_slice(), [Stmt::Return { value: None, .. }]));
    }

    /// G-27: the depth tests parse ~257 nesting levels. The debug
    /// test binary has much fatter frames than the release binary
    /// and libtest threads only get a 2 MiB stack, so parsing runs
    /// on a spawned 64 MiB-stack thread; the limit under test is
    /// 256, far below what that stack holds even in debug.
    fn parse_src_big_stack(src: String) -> Result<Program, Diagnostic> {
        std::thread::Builder::new()
            .stack_size(64 * 1024 * 1024)
            .spawn(move || parse_src(&src))
            .expect("spawn parse thread")
            .join()
            .expect("parse thread must not panic")
    }

    // G-27: statement nesting shares the P064 counter: 256 nested
    // if-blocks parse; the 257th is refused with PSA-P064.
    #[test]
    fn stmt_nesting_limit_p064() {
        let ok: String = (0..256)
            .map(|i| format!("{}if True:\n", "    ".repeat(i)))
            .collect::<Vec<_>>()
            .join("")
            + &"    ".repeat(256)
            + "x = 1\n";
        assert!(parse_src_big_stack(ok.clone()).is_ok(), "256 nested ifs must parse");
        let deep: String = (0..257)
            .map(|i| format!("{}if True:\n", "    ".repeat(i)))
            .collect::<Vec<_>>()
            .join("")
            + &"    ".repeat(257)
            + "x = 1\n";
        let err = parse_src_big_stack(deep).expect_err("257 nested ifs must be refused");
        assert_eq!(err.code, "PSA-P064");
    }

    // G-27: match-pattern nesting shares the P064 counter: 256
    // nested paren groups parse; the 257th is refused with PSA-P064.
    #[test]
    fn pattern_nesting_limit_p064() {
        let ok = format!(
            "x = 1\nmatch x:\n    case {}1{}:\n        y = 2\n",
            "(".repeat(256),
            ")".repeat(256)
        );
        assert!(parse_src_big_stack(ok.clone()).is_ok(), "256 nested paren patterns must parse");
        let deep = format!(
            "x = 1\nmatch x:\n    case {}1{}:\n        y = 2\n",
            "(".repeat(257),
            ")".repeat(257)
        );
        let err = parse_src_big_stack(deep).expect_err("257 nested paren patterns must be refused");
        assert_eq!(err.code, "PSA-P064");
    }
}
