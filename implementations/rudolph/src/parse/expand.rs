//! Placeholder expansion (§7.1). A hole's byte offset is unique, and '$'
//! cannot occur in source names. The result has Hole only for call slots.
use super::{Expr, Kind, Pat, Pattern, Program};

pub(super) fn program(body: &mut Program) {
    for item in body {
        region(item);
    }
}

fn region(expr: &mut Expr) {
    let mut params = Vec::new();
    collect(expr, &mut params);
    if !params.is_empty() {
        let kind = std::mem::replace(&mut expr.kind, Kind::Hole);
        let body = Expr { kind, ..*expr };
        expr.at = expr.start;
        expr.kind = Kind::Lambda(params, Box::new(body));
    }
}

fn collect(expr: &mut Expr, params: &mut Vec<Pattern>) {
    use Kind::*;
    match &mut expr.kind {
        Hole => {
            let name = format!("${}", expr.at);
            params.push(Pattern {
                start: expr.at,
                end: expr.at + 1,
                kind: Pat::Name(name.clone()),
            });
            expr.kind = Name(name);
        }
        Name(_) | Import(_) | Lit(_) | Operator(_) => {}
        Block(body) => program(body),
        Lambda(_, value)
        | Assign(_, value)
        | Let(_, _, value)
        | Return(value)
        | Break(value)
        | Section(_, _, value) => region(value),
        If(_, test, yes, no) => {
            region(test);
            region(yes);
            if let Some(no) = no {
                region(no);
            }
        }
        Match(subject, arms) => {
            region(subject);
            for arm in arms {
                if let Some(guard) = &mut arm.guard {
                    region(guard);
                }
                region(&mut arm.body);
            }
        }
        List(items) | Set(items) => {
            for item in items {
                region(&mut item.expr);
            }
        }
        Dict(entries) => {
            for (key, value) in entries {
                region(key);
                region(value);
            }
        }
        Call(callee, args) => {
            collect(callee, params);
            for arg in args {
                if !matches!(arg.expr.kind, Hole) {
                    region(&mut arg.expr);
                }
            }
        }
        Index(receiver, key) => {
            collect(receiver, params);
            region(key);
        }
        Binary(op, left, right) if op == ">>" => {
            region(left);
            region(right);
        }
        Binary(op, left, right) if op == "|>" => {
            collect(left, params);
            region(right);
        }
        Binary(_, left, right) | Backtick(_, _, left, right) => {
            collect(left, params);
            collect(right, params);
        }
        Range(start, end, _) => {
            collect(start, params);
            if let Some(end) = end {
                collect(end, params);
            }
        }
        Unary(_, value) => collect(value, params),
    }
}
