//! Builders and accessors shared by the tests of the edits and the transactions of the AST
//! store: provenance for built nodes, detached functions, literals and calls, and the functions
//! of the file root.

use backseat_ast::{
    ArgumentList, Ast, Block, Expr, ExprId, Function, FunctionId, Ident, IntValue, ModuleId,
    ParamList, Provenance, TypeExpr,
};
use backseat_base::{ModulePath, SourceMap, Span, TextRange, TextSize};

/// Some provenance for nodes built by the tests; `offset` distinguishes
/// the provenance of different nodes.
pub(crate) fn provenance(offset: u32) -> Provenance {
    let mut sources = SourceMap::new();
    let file = sources.add("generated.bs", "").unwrap();
    Provenance::Source(Span::new(
        file,
        TextRange::new(TextSize::new(offset), TextSize::new(offset)),
    ))
}

/// The IDs of the function declarations of the file root, in order.
pub(crate) fn roots(ast: &Ast) -> Vec<FunctionId> {
    ast.functions(file_module(ast)).map(|(id, _)| id).collect()
}

/// The tail expression of a function's body.
pub(crate) fn tail(ast: &Ast, function: FunctionId) -> ExprId {
    let body = ast.function(function).unwrap().body();
    ast.block(body).unwrap().tail().unwrap()
}

/// Allocates a detached function `name() ~> I32 { value }`.
pub(crate) fn alloc_function(ast: &mut Ast, name: &str, value: u32) -> FunctionId {
    let params = ast
        .alloc_param_list(ParamList::new(), provenance(value))
        .unwrap();
    let return_type = ast
        .alloc_type_expr(TypeExpr::Name("I32".into()), provenance(value))
        .unwrap();
    let literal = int(ast, value);
    let body = ast
        .alloc_block(Block::new(Some(literal)), provenance(value))
        .unwrap();
    ast.alloc_function(
        Function::new(
            Some(Ident::new(name, provenance(value))),
            params,
            return_type,
            body,
        ),
        provenance(value),
    )
    .unwrap()
}

/// Allocates a detached integer literal.
pub(crate) fn int(ast: &mut Ast, value: u32) -> ExprId {
    ast.alloc_expr(
        Expr::IntLiteral(IntValue::from(u64::from(value))),
        provenance(value),
    )
    .unwrap()
}

/// Allocates a detached call `name(arguments)`.
pub(crate) fn call(ast: &mut Ast, name: &str, arguments: Vec<ExprId>) -> ExprId {
    let callee = ast
        .alloc_expr(Expr::Name(name.into()), provenance(0))
        .unwrap();
    ast.alloc_expr(
        Expr::Call {
            callee,
            args: ArgumentList::new(arguments, provenance(0)),
        },
        provenance(0),
    )
    .unwrap()
}

/// The one module of the AST of a single file.
pub(crate) fn file_module(ast: &Ast) -> ModuleId {
    ast.modules().next().unwrap()
}

/// An AST with one module, with the empty path, whose root has
/// `provenance`: the store of a single file without declarations.
pub(crate) fn single_file(provenance: Provenance) -> Ast {
    let mut ast = Ast::new();
    ast.add_module(ModulePath::empty(), provenance).unwrap();
    ast
}
