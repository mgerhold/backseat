//! Name resolution diagnostics: duplicate functions, unresolved names,
//! unknown type names, type names that denote functions or intrinsics,
//! types and intrinsics used as values and compile-time-only bindings used
//! at runtime.

use backseat_ast::{ExprId, Function, FunctionId, Ident, NodeId};
use backseat_base::Span;
use backseat_diagnostics::Diagnostic;

use crate::builtins::{self, Builtin};
use crate::database::{Database, Definition};
use crate::scope::Context;
use crate::ty::Type;

/// Code of the diagnostic for a duplicate function declaration.
pub(crate) const DUPLICATE_FUNCTION: &str = "E0004";
/// Code of the diagnostic for a name that is not declared.
pub(crate) const UNRESOLVED_NAME: &str = "E0005";
/// Code of the diagnostic for a type name that is not declared.
const UNKNOWN_TYPE: &str = "E0006";
/// Code of the diagnostic for a type name that does not denote a type.
const NOT_A_TYPE: &str = "E0007";
/// Code of the diagnostic for a type or an intrinsic used where a value is
/// expected.
const TYPE_AS_VALUE: &str = "E0008";
/// Code of the diagnostic for a compile-time-only binding used at runtime.
const BINDING_AT_RUNTIME: &str = "E0038";

/// Reports the name resolution problems of the declaration of `function`
/// (with ID `id`): a duplicate name and an unresolved return type.
///
/// The names in the body are checked by type checking, which walks the body
/// once for both (see [`check_name_use`]).
pub(crate) fn check_declaration(
    db: &Database,
    id: FunctionId,
    function: &Function,
    diagnostics: &mut Vec<Diagnostic>,
) {
    check_name(db, id, function, diagnostics);
    check_return_type(db, function, diagnostics);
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
    let Some(Definition::Function(first)) = db.lookup_now(name.text()) else {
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
        // Return types are outside every body, so the file's namespace has
        // no bindings (decision 0009-compile-time-expressions, §6).
        Some(Definition::BuiltinType(_) | Definition::Binding(_)) => {}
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
            if let Some(Builtin::Type(_)) = builtins::lookup(name) {
                diagnostic = diagnostic.with_note(format!(
                    "the function `{name}` shadows the built-in type `{name}`"
                ));
            }
            diagnostics.push(diagnostic);
        }
        Some(Definition::Intrinsic(_)) => diagnostics.push(with_primary(
            Diagnostic::error(format!("`{name}` is not a type")).with_code(NOT_A_TYPE),
            span,
            "expected a type, found an intrinsic",
        )),
        None => diagnostics.push(with_primary(
            Diagnostic::error(format!("unknown type `{name}`")).with_code(UNKNOWN_TYPE),
            span,
            "not a declared or built-in type",
        )),
    }
}

/// The diagnostic for the name expression `id` with the text `name`, if the
/// name is not declared, denotes a type, which is not a value, denotes an
/// intrinsic but is not the callee of a call (`callee` is false; decision
/// 0015-capability-gate, §5), or denotes a compile-time-only binding but is
/// used at runtime (decision 0009-compile-time-expressions, §7).
pub(crate) fn check_name_use(
    db: &Database,
    id: ExprId,
    name: &str,
    callee: bool,
) -> Option<Diagnostic> {
    let span = node_span(db, id.into());
    let scopes = db.body_scopes();
    // Every expression of a body has a context.
    let context = scopes.context(id)?;
    match scopes.name(id) {
        None => Some(with_primary(
            Diagnostic::error(format!("cannot find `{name}` in this file"))
                .with_code(UNRESOLVED_NAME),
            span,
            "not declared",
        )),
        Some(definition) if definition.is_type() => {
            let diagnostic = with_primary(
                Diagnostic::error(format!("`{name}` is a type, not a value"))
                    .with_code(TYPE_AS_VALUE),
                span,
                "expected a value, found a type",
            );
            // The unit type and its value are spelled differently (decision
            // 0013-compile-time-blocks, §4).
            Some(if *definition == Definition::BuiltinType(Type::Unit) {
                diagnostic.with_help("the unit value is written `unit`")
            } else {
                diagnostic
            })
        }
        Some(Definition::Intrinsic(intrinsic)) if !callee => Some(
            with_primary(
                Diagnostic::error(format!("intrinsic `{intrinsic}` is not a value"))
                    .with_code(TYPE_AS_VALUE),
                span,
                "intrinsics can only be called",
            )
            .with_help(format!("call it: `{intrinsic}(…)`")),
        ),
        Some(Definition::Binding(binding)) if context == Context::Runtime => {
            let mut diagnostic = with_primary(
                Diagnostic::error(format!(
                    "`{name}` is a compile-time-only binding and cannot be used at runtime"
                ))
                .with_code(BINDING_AT_RUNTIME),
                span,
                "used at runtime here",
            );
            if let Some(span) = node_span(db, (*binding).into()) {
                diagnostic = diagnostic.with_secondary_label(span, "bound at compile time here");
            }
            Some(diagnostic.with_help(format!(
                "transfer its value to runtime with `comptime {name}`"
            )))
        }
        Some(_) => None,
    }
}

/// Sets the primary label of `diagnostic` to `span` with `message` if the
/// location is known.
pub(crate) fn with_primary(
    diagnostic: Diagnostic,
    span: Option<Span>,
    message: &str,
) -> Diagnostic {
    match span {
        Some(span) => diagnostic.with_primary_label_message(span, message),
        None => diagnostic,
    }
}

/// The source span of a node, if it has one.
pub(crate) fn node_span(db: &Database, node: NodeId) -> Option<Span> {
    db.program_now().provenance(node)?.span()
}

/// The source span of a declared name, if it has one.
const fn ident_span(ident: &Ident) -> Option<Span> {
    ident.provenance().span()
}

/// The source span of the name of a function, if it has one.
pub(crate) fn function_name_span(db: &Database, function: FunctionId) -> Option<Span> {
    ident_span(db.program_now().function(function)?.name()?)
}
