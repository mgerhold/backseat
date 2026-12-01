//! Name resolution diagnostics: duplicate functions, unresolved names,
//! unknown type names, type names that denote functions and types used as
//! values.

use backseat_ast::{Block, Expr, ExprId, Function, FunctionId, Ident, NodeId};
use backseat_base::Span;
use backseat_diagnostics::Diagnostic;

use crate::builtins;
use crate::database::{Database, Definition};

/// Code of the diagnostic for a duplicate function declaration.
const DUPLICATE_FUNCTION: &str = "E0004";
/// Code of the diagnostic for a name that is not declared.
const UNRESOLVED_NAME: &str = "E0005";
/// Code of the diagnostic for a type name that is not declared.
const UNKNOWN_TYPE: &str = "E0006";
/// Code of the diagnostic for a type name that does not denote a type.
const NOT_A_TYPE: &str = "E0007";
/// Code of the diagnostic for a type used where a value is expected.
const TYPE_AS_VALUE: &str = "E0008";

/// Computes all semantic diagnostics of the database's input, in the order
/// documented at [`Database::diagnostics`].
pub(crate) fn diagnostics(db: &Database) -> Vec<Diagnostic> {
    let mut diagnostics = Vec::new();
    for (id, function) in db.ast().functions() {
        check_name(db, id, function, &mut diagnostics);
        check_return_type(db, function, &mut diagnostics);
        if let Some(tail) = db.ast().block(function.body()).and_then(Block::tail) {
            check_expr(db, tail, &mut diagnostics);
        }
    }
    diagnostics
}

/// Reports `function` if it is a duplicate declaration of a name.
fn check_name(
    db: &Database,
    id: FunctionId,
    function: &Function,
    diagnostics: &mut Vec<Diagnostic>,
) {
    let Some(name) = function.name() else {
        return;
    };
    let Some(Definition::Function(first)) = db.lookup(name.text()) else {
        return;
    };
    if first == id {
        return;
    }
    let mut diagnostic = Diagnostic::error(format!(
        "function `{}` is defined more than once",
        name.text()
    ))
    .with_code(DUPLICATE_FUNCTION);
    diagnostic = with_primary(diagnostic, ident_span(name), "duplicate definition");
    if let Some(span) = function_name_span(db, first) {
        diagnostic = diagnostic.with_secondary_label(span, "first defined here");
    }
    diagnostics.push(diagnostic.with_help("functions cannot be overloaded; rename one of them"));
}

/// Reports a return type name that is not declared or does not denote a
/// type.
fn check_return_type(db: &Database, function: &Function, diagnostics: &mut Vec<Diagnostic>) {
    let type_expr = function.return_type();
    let Some((name, definition)) = db.resolve_type_name(type_expr) else {
        return;
    };
    let span = node_span(db, type_expr.into());
    match definition {
        Some(Definition::BuiltinType(_)) => {}
        Some(Definition::Function(function)) => {
            let mut diagnostic = with_primary(
                Diagnostic::error(format!("`{name}` is not a type")).with_code(NOT_A_TYPE),
                span,
                "expected a type, found a function",
            );
            if let Some(span) = function_name_span(db, function) {
                diagnostic = diagnostic
                    .with_secondary_label(span, format!("`{name}` is declared here as a function"));
            }
            if builtins::lookup(name).is_some() {
                diagnostic = diagnostic.with_note(format!(
                    "the function `{name}` shadows the built-in type `{name}`"
                ));
            }
            diagnostics.push(diagnostic);
        }
        None => diagnostics.push(with_primary(
            Diagnostic::error(format!("unknown type `{name}`")).with_code(UNKNOWN_TYPE),
            span,
            "not a declared or built-in type",
        )),
    }
}

/// Reports every unresolved name and every name that denotes a type in the
/// expression `root` and its subexpressions, callees before arguments.
///
/// Uses an explicit stack instead of recursion, so deeply nested calls
/// cannot overflow the call stack.
fn check_expr(db: &Database, root: ExprId, diagnostics: &mut Vec<Diagnostic>) {
    let mut stack = vec![root];
    while let Some(id) = stack.pop() {
        match db.ast().expr(id) {
            Some(Expr::Name(name)) => match db.lookup(name) {
                None => diagnostics.push(with_primary(
                    Diagnostic::error(format!("cannot find `{name}` in this file"))
                        .with_code(UNRESOLVED_NAME),
                    node_span(db, id.into()),
                    "not declared",
                )),
                Some(definition) if definition.is_type() => diagnostics.push(with_primary(
                    Diagnostic::error(format!("`{name}` is a type, not a value"))
                        .with_code(TYPE_AS_VALUE),
                    node_span(db, id.into()),
                    "expected a value, found a type",
                )),
                Some(_) => {}
            },
            Some(Expr::Call { callee, args }) => {
                stack.extend(args.iter().rev());
                stack.push(*callee);
            }
            Some(Expr::IntLiteral(_) | Expr::Error) | None => {}
        }
    }
}

/// Sets the primary label of `diagnostic` to `span` with `message` if the
/// location is known.
fn with_primary(diagnostic: Diagnostic, span: Option<Span>, message: &str) -> Diagnostic {
    match span {
        Some(span) => diagnostic.with_primary_label_message(span, message),
        None => diagnostic,
    }
}

/// The source span of a node, if it has one.
fn node_span(db: &Database, node: NodeId) -> Option<Span> {
    db.ast().provenance(node)?.span()
}

/// The source span of a declared name, if it has one.
const fn ident_span(ident: &Ident) -> Option<Span> {
    ident.provenance().span()
}

/// The source span of the name of a function, if it has one.
fn function_name_span(db: &Database, function: FunctionId) -> Option<Span> {
    ident_span(db.ast().function(function)?.name()?)
}
