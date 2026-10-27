//! Literal table presentation values and the exact shipped striped preset.
use crate::projection::tables::{TableStyleValue, forms};
use typst_syntax::{
    SyntaxKind,
    ast::{self, AstNode},
};

pub(super) fn recognize(name: &str, expr: ast::Expr<'_>) -> Option<TableStyleValue> {
    match name {
        "stroke" => {
            if expr.to_untyped().kind() == SyntaxKind::None {
                return Some(TableStyleValue::None);
            }
            if let ast::Expr::Binary(sum) = expr {
                if sum.op() == ast::BinOp::Add
                    && length_is(sum.lhs(), 0.5, ast::Unit::Pt)
                    && luma(sum.rhs()) == Some(78.0)
                {
                    return Some(TableStyleValue::GridStroke);
                }
            }
            length(expr)
        }
        "fill" => {
            if expr.to_untyped().kind() == SyntaxKind::None {
                return Some(TableStyleValue::None);
            }
            if striped(expr) {
                return Some(TableStyleValue::Striped);
            }
            if let Some(value) = luma(expr) {
                return Some(TableStyleValue::Luma {
                    value: value.to_string(),
                });
            }
            let ast::Expr::FuncCall(call) = expr else {
                return None;
            };
            if !forms::ident(call.callee(), "rgb") {
                return None;
            }
            let ast::Expr::Str(value) = forms::sole_argument(call)? else {
                return None;
            };
            let value = value.get();
            if !matches!(value.len(), 4 | 7)
                || !value.starts_with('#')
                || !value.as_bytes()[1..].iter().all(u8::is_ascii_hexdigit)
            {
                return None;
            }
            Some(TableStyleValue::Color {
                value: value.to_ascii_lowercase().to_string(),
            })
        }
        "align" => ["left", "center", "right"]
            .into_iter()
            .find(|value| forms::ident(expr, value))
            .map(|value| TableStyleValue::Align {
                value: value.into(),
            }),
        "inset" | "gutter" | "column-gutter" | "row-gutter" => length(expr),
        _ => None,
    }
}
fn length(expr: ast::Expr<'_>) -> Option<TableStyleValue> {
    let ast::Expr::Numeric(value) = expr else {
        return None;
    };
    let (amount, unit) = value.get();
    if !amount.is_finite() || !(0.0..=1000.0).contains(&amount) {
        return None;
    }
    let unit = match unit {
        ast::Unit::Pt => "pt",
        ast::Unit::Mm => "mm",
        ast::Unit::Cm => "cm",
        ast::Unit::In => "in",
        ast::Unit::Em => "em",
        _ => return None,
    };
    Some(TableStyleValue::Length {
        value: amount.to_string(),
        unit: unit.into(),
    })
}
fn length_is(expr: ast::Expr<'_>, amount: f64, unit: ast::Unit) -> bool {
    matches!(expr, ast::Expr::Numeric(value) if value.get() == (amount, unit))
}
fn luma(expr: ast::Expr<'_>) -> Option<f64> {
    let ast::Expr::FuncCall(call) = expr else {
        return None;
    };
    if !forms::ident(call.callee(), "luma") {
        return None;
    }
    let ast::Expr::Numeric(value) = forms::sole_argument(call)? else {
        return None;
    };
    let (amount, unit) = value.get();
    (unit == ast::Unit::Percent && amount.is_finite() && (0.0..=100.0).contains(&amount))
        .then_some(amount)
}
fn striped(expr: ast::Expr<'_>) -> bool {
    let ast::Expr::Closure(closure) = expr else {
        return false;
    };
    if closure.name().is_some() {
        return false;
    }
    let mut parameters = closure.params().children();
    for name in ["x", "y"] {
        let Some(ast::Param::Pos(ast::Pattern::Normal(value))) = parameters.next() else {
            return false;
        };
        if !forms::ident(value, name) {
            return false;
        }
    }
    if parameters.next().is_some() {
        return false;
    }
    let ast::Expr::Conditional(guard) = closure.body() else {
        return false;
    };
    if guard.else_body().is_some() {
        return false;
    }
    let ast::Expr::FuncCall(condition) = guard.condition() else {
        return false;
    };
    if !forms::field(condition.callee(), "calc", "odd")
        || !forms::sole_argument(condition).is_some_and(|value| forms::ident(value, "y"))
    {
        return false;
    }
    forms::single_block(guard.if_body()).and_then(luma) == Some(96.0)
}
