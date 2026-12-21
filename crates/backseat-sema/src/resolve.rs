//! Name resolution diagnostics: duplicate functions and parameters,
//! unresolved names, unknown type names, type names that denote functions or
//! intrinsics, types and intrinsics used as values, compile-time-only
//! bindings used at runtime and parameters used at compile time.

use std::collections::HashMap;

use backseat_ast::{ExprId, Function, FunctionId, Ident, NodeId, TypeExprId};
use backseat_base::{Span, TextRange, TextSize};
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
/// Code of the diagnostic for a parameter used in a compile-time context.
const PARAMETER_AT_COMPILE_TIME: &str = "E0054";

/// Reports the name resolution problems of the declaration of `function`
/// (with ID `id`): a duplicate name, the unresolved types and duplicate
/// names of its parameters, and an unresolved return type.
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
    check_params(db, function, diagnostics);
    check_type(db, function.return_type(), diagnostics);
}

/// Reports the problems of the parameters of `function`, in source order:
/// a parameter type that is not declared or does not denote a type, and a
/// parameter whose name an earlier parameter has (decision
/// 0017-first-output-slice, §2). A parameter with the name of its function
/// is not a duplicate, and a parameter without a name (from erroneous
/// source) is never one.
fn check_params(db: &Database, function: &Function, diagnostics: &mut Vec<Diagnostic>) {
    let ast = db.program_now();
    let Some(list) = ast.param_list(function.params()) else {
        return;
    };
    // The first parameter of each name.
    let mut first: HashMap<&str, &Ident> = HashMap::new();
    for param in list.params().iter().filter_map(|&param| ast.param(param)) {
        if let Some(name) = param.name() {
            match first.get(name.text()) {
                Some(&earlier) => diagnostics.push(duplicate_param(name, earlier)),
                None => {
                    first.insert(name.text(), name);
                }
            }
        }
        check_type(db, param.ty(), diagnostics);
    }
}

/// The diagnostic `E0004` for the parameter `name`, which has the name of
/// the earlier parameter `first` of the same function.
fn duplicate_param(name: &Ident, first: &Ident) -> Diagnostic {
    let mut diagnostic = with_primary(
        Diagnostic::error(format!(
            "parameter `{}` is declared more than once",
            name.text()
        ))
        .with_code(DUPLICATE_FUNCTION),
        ident_span(name),
        "duplicate parameter",
    );
    if let Some(span) = ident_span(first) {
        diagnostic = diagnostic.with_secondary_label(span, "first declared here");
    }
    diagnostic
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

/// Reports a type name of a signature, a parameter type or a return type,
/// that is not declared or does not denote a type.
fn check_type(db: &Database, type_expr: TypeExprId, diagnostics: &mut Vec<Diagnostic>) {
    let Some((name, definition)) = db.resolve_type_name(type_expr) else {
        return;
    };
    let span = node_span(db, type_expr.into());
    match definition {
        // Types are outside every body and looked up in the file's
        // namespace, which has neither bindings (decision
        // 0009-compile-time-expressions, §6) nor parameters (decision
        // 0017-first-output-slice, §2).
        Some(Definition::BuiltinType(_) | Definition::Binding(_) | Definition::Param(_)) => {}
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
/// 0015-capability-gate, §5), denotes a compile-time-only binding but is
/// used at runtime (decision 0009-compile-time-expressions, §7), or denotes
/// a parameter but is used in a compile-time context (`E0054`; decision
/// 0017-first-output-slice, §2).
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
        Some(Definition::Param(_)) if context == Context::CompileTime => {
            let mut diagnostic = with_primary(
                Diagnostic::error(format!("parameter `{name}` cannot be used at compile time"))
                    .with_code(PARAMETER_AT_COMPILE_TIME),
                span,
                "a runtime value",
            );
            if let Some(span) = scopes
                .compile_time_start(id)
                .and_then(|start| comptime_keyword_span(db, start))
            {
                diagnostic =
                    diagnostic.with_secondary_label(span, "compile-time context starts here");
            }
            Some(
                diagnostic
                    .with_note("a parameter has a value only while its function runs")
                    .with_help(
                        "pass the value as an argument of the function that is called at \
                         compile time",
                    ),
            )
        }
        Some(_) => None,
    }
}

/// The span of the keyword `comptime` that starts the node `start`, a
/// `comptime` expression or a `comptime let` statement: the first eight
/// bytes of its span if its source text starts with the keyword, otherwise
/// (for a node without source text) its whole span.
fn comptime_keyword_span(db: &Database, start: NodeId) -> Option<Span> {
    /// The keyword.
    const KEYWORD: &str = "comptime";
    let span = node_span(db, start)?;
    if !db
        .source_text_of(span)
        .is_some_and(|text| text.starts_with(KEYWORD))
    {
        return Some(span);
    }
    let start = span.range().start();
    let end = TextSize::try_from(KEYWORD.len())
        .ok()
        .and_then(|length| start.checked_add(length))?;
    Some(Span::new(span.file(), TextRange::new(start, end)))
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
