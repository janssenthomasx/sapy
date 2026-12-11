//! Standalone annotation profile. A bare builtin type is an eager
//! name read in CPython. In this closed subset that read cannot fail
//! or have effects, and neither function nor module metadata escapes.
//! Thus the annotations have no role in PSA inference or lowering.
//! The separate direct range-step proof reuses the closed-name check,
//! additionally visiting its range-loop and control-transfer nodes.

use crate::ast::{BinOp, Expr, Program, SourceAnchor, Stmt};
use std::collections::HashSet;

pub fn primitive(name: &str) -> bool {
    matches!(name, "int" | "bool" | "float" | "str")
}

fn reserved(name: &str) -> bool {
    name.starts_with("__") || primitive(name) || matches!(name,
        "main" | "print" | "range" | "len" | "abs" | "list" | "tuple" | "set"
        | "bytes" | "type" | "isinstance" | "open" | "next" | "repr"
        | "sum" | "min" | "max" | "reversed" | "sorted" | "enumerate" | "zip")
}

fn local(name: &str, defs: &HashSet<&str>) -> bool {
    !reserved(name) && !defs.contains(name)
}

fn literal(e: &Expr) -> bool {
    matches!(e, Expr::Int(_) | Expr::Float(_) | Expr::Bool(_) | Expr::Str(_) | Expr::NoneLit)
}

fn value(e: &Expr, defs: &HashSet<&str>) -> bool {
    if literal(e) {
        return true;
    }
    match e {
        Expr::Name(name, _) => local(name, defs),
        Expr::Unary(_, v) => value(v, defs),
        Expr::Bin { left, op, right, .. } => matches!(op,
            BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Eq | BinOp::NotEq
            | BinOp::Lt | BinOp::LtEq | BinOp::Gt | BinOp::GtEq | BinOp::And | BinOp::Or)
            && value(left, defs) && value(right, defs),
        Expr::IfExp { cond, then, els, .. } =>
            value(cond, defs) && value(then, defs) && value(els, defs),
        Expr::Call(callee, args, kwargs, _) => {
            let Expr::Name(name, _) = &**callee else { return false; };
            (name == "print" || defs.contains(name.as_str()))
                && args.iter().all(|a| value(a, defs))
                && kwargs.iter().all(|(k, v)| {
                    value(v, defs) && (name != "print"
                        || (matches!(k.as_str(), "sep" | "end") && matches!(v, Expr::Str(_))))
                })
        }
        // No method/attribute access, container or callable values,
        // imports, or other paths that could observe annotations.
        _ => false,
    }
}

fn statements(
    stmts: &[Stmt],
    defs: &HashSet<&str>,
    in_def: bool,
    permit_ranges: bool,
) -> Result<(), SourceAnchor> {
    for stmt in stmts {
        let safe = match stmt {
            Stmt::Assign { name, value: v, .. } =>
                local(name, defs) && value(v, defs),
            Stmt::AugAssign { name, op, value: v, .. } =>
                matches!(op, BinOp::Add | BinOp::Sub | BinOp::Mul)
                    && local(name, defs) && value(v, defs),
            Stmt::ExprStmt { value: v, .. } => value(v, defs),
            Stmt::If { arms, els, .. } => {
                for (cond, body) in arms {
                    if !value(cond, defs) {
                        return Err(stmt.anchor());
                    }
                    statements(body, defs, in_def, permit_ranges)?;
                }
                if let Some(body) = els {
                    statements(body, defs, in_def, permit_ranges)?;
                }
                true
            }
            Stmt::ForRange { var, start, stop, body, els, .. } if permit_ranges => {
                if !local(var, defs) || !start.as_ref().is_none_or(|e| value(e, defs))
                    || !value(stop, defs)
                {
                    return Err(stmt.anchor());
                }
                // The step has its own stricter check (only inert
                // constants or a separately verified direct call).
                statements(body, defs, in_def, permit_ranges)?;
                if let Some(body) = els {
                    statements(body, defs, in_def, permit_ranges)?;
                }
                true
            }
            Stmt::Break { .. } | Stmt::Continue { .. } if permit_ranges => true,
            Stmt::Return { value: v, .. } =>
                in_def && v.as_ref().is_none_or(|e| value(e, defs)),
            Stmt::Pass { .. } => true,
            _ => false,
        };
        if !safe {
            return Err(stmt.anchor());
        }
    }
    Ok(())
}

pub fn check(p: &Program) -> Result<(), SourceAnchor> {
    check_profile(p, false)
}

pub fn check_direct_range(p: &Program) -> Result<(), SourceAnchor> {
    check_profile(p, true)
}

fn check_profile(p: &Program, permit_ranges: bool) -> Result<(), SourceAnchor> {
    if let Some(imp) = p.imports.first() {
        return Err(imp.anchor);
    }
    if let Some(class) = p.classes.first() {
        return Err(class.anchor);
    }
    let mut defs = HashSet::new();
    for def in &p.funcs {
        // All definitions precede use. Defaults are inert literals;
        // no annotation name, print or direct callee can be shadowed.
        if reserved(&def.name) || !defs.insert(def.name.as_str())
            || def.is_async || def.vararg.is_some() || def.kwarg.is_some()
            || p.top.first().is_some_and(|s| s.anchor().line < def.line)
        {
            return Err(def.anchor);
        }
    }
    for def in &p.funcs {
        let mut params = HashSet::new();
        if def.params.iter().any(|(name, default)| {
            !local(name, &defs) || !params.insert(name.as_str())
                || !default.as_ref().is_none_or(literal)
        }) {
            return Err(def.anchor);
        }
        statements(&def.body, &defs, true, permit_ranges)?;
    }
    statements(&p.top, &defs, false, permit_ranges)
}
