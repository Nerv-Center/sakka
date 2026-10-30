//! Recognize two literal virtual-CSV shapes; never evaluate conditions or data.
use crate::projection::tables::forms;
use typst_syntax::ast;

pub(super) fn recognize(expr: ast::Expr<'_>) -> Option<(String, bool)> {
    if let Some(csv) = forms::method(expr, "flatten", None) {
        return Some((csv_id(csv)?, false));
    }
    let ast::Expr::Conditional(guard) = expr else {
        return None;
    };
    let ast::Expr::Binary(condition) = guard.condition() else {
        return None;
    };
    if condition.op() != ast::BinOp::Gt || !forms::integer(condition.rhs(), 0) {
        return None;
    }
    let id = csv_id(forms::method(condition.lhs(), "len", None)?)?;
    let ast::Expr::Array(body) = forms::single_block(guard.if_body())? else {
        return None;
    };
    let mut items = body.items();
    let ast::ArrayItem::Pos(ast::Expr::FuncCall(header)) = items.next()? else {
        return None;
    };
    if !forms::field(header.callee(), "table", "header") {
        return None;
    }
    let mut arguments = header.args().items();
    let ast::Arg::Spread(first) = arguments.next()? else {
        return None;
    };
    if arguments.next().is_some() || csv_id(forms::method(first.expr(), "first", None)?)? != id {
        return None;
    }
    let ast::ArrayItem::Spread(tail) = items.next()? else {
        return None;
    };
    if items.next().is_some() {
        return None;
    }
    let sliced = forms::method(tail.expr(), "flatten", None)?;
    if csv_id(forms::method(sliced, "slice", Some(1))?)? != id {
        return None;
    }
    let ast::Expr::Array(empty) = forms::single_block(guard.else_body()?)? else {
        return None;
    };
    if empty.items().next().is_some() {
        return None;
    }
    Some((id, true))
}

fn csv_id(expr: ast::Expr<'_>) -> Option<String> {
    let ast::Expr::FuncCall(call) = expr else {
        return None;
    };
    if !forms::ident(call.callee(), "csv") {
        return None;
    }
    let ast::Expr::Str(path) = forms::sole_argument(call)? else {
        return None;
    };
    let path = path.get();
    let id = path.strip_prefix("/sakka-data/")?.strip_suffix(".csv")?;
    if id.len() != 36
        || !id.bytes().enumerate().all(|(index, byte)| {
            if matches!(index, 8 | 13 | 18 | 23) {
                byte == b'-'
            } else {
                byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte)
            }
        })
    {
        return None;
    }
    Some(id.into())
}
