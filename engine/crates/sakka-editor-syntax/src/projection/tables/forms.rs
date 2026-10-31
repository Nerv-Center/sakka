//! Small structural predicates shared by the exact table adapters.
use typst_syntax::{
    SyntaxKind,
    ast::{self, AstNode},
};

pub(super) fn ident(expr: ast::Expr<'_>, name: &str) -> bool {
    matches!(expr, ast::Expr::Ident(value) if value.get().as_str() == name)
}
pub(super) fn field(expr: ast::Expr<'_>, owner: &str, name: &str) -> bool {
    matches!(expr, ast::Expr::FieldAccess(value) if ident(value.target(), owner) && value.field().get().as_str() == name)
}
pub(super) fn sole_argument(call: ast::FuncCall<'_>) -> Option<ast::Expr<'_>> {
    let mut args = call.args().items();
    let ast::Arg::Pos(value) = args.next()? else {
        return None;
    };
    args.next().is_none().then_some(value)
}
pub(super) fn integer(expr: ast::Expr<'_>, value: i64) -> bool {
    matches!(expr, ast::Expr::Int(number) if number.get() == value)
}
pub(super) fn method<'a>(
    expr: ast::Expr<'a>,
    name: &str,
    parameter: Option<i64>,
) -> Option<ast::Expr<'a>> {
    let ast::Expr::FuncCall(call) = expr else {
        return None;
    };
    let ast::Expr::FieldAccess(field) = call.callee() else {
        return None;
    };
    if field.field().get().as_str() != name {
        return None;
    }
    if let Some(value) = parameter {
        if !integer(sole_argument(call)?, value) {
            return None;
        }
    } else if call.args().items().next().is_some() {
        return None;
    }
    Some(field.target())
}
pub(super) fn single_block(expr: ast::Expr<'_>) -> Option<ast::Expr<'_>> {
    let ast::Expr::CodeBlock(block) = expr else {
        return None;
    };
    let mut found = None;
    for node in block.body().to_untyped().children() {
        if node.kind().is_trivia() {
            continue;
        }
        if node.kind() == SyntaxKind::Semicolon || found.is_some() {
            return None;
        }
        found = Some(node.cast::<ast::Expr>()?);
    }
    found
}
