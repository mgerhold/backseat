//! The argument of the intrinsic `Memoize` (decision
//! 0022-factories-and-identity, §8): which functions can be memoized, the
//! type of a memoized factory, and the diagnostics `E0060` of type checking
//! for an argument that is not a memoizable factory.
//!
//! The argument must be a name that resolves directly to a declared
//! function whose return type is `Type` and whose parameters all have type
//! `Type` or `I32`. A module-qualified path that names a declaration counts
//! as a name of it (`Memoize(shapes::Box)`, decision
//! 0025-modules-imports-and-the-scheduler, §7). Any other path as the
//! argument is `E0023` only (a path that is not called, decision
//! 0020-classes-and-type-values, §8; owner preference 1 on #338), so static
//! functions cannot be memoized yet.

use backseat_ast::{ArgumentList, Expr, ExprId, FunctionId, Param};
use backseat_base::Span;
use backseat_diagnostics::Diagnostic;
use backseat_ir::Intrinsic;

use crate::database::{Database, Definition};
use crate::resolve::{node_span, with_primary};
use crate::ty::Type;
use crate::typeck::{describe, intrinsic_callee, wrong_argument_count};

/// Code of the diagnostic for an argument of `Memoize` that is not a
/// memoizable factory, and for a memoized call that re-enters itself.
pub(crate) const NOT_MEMOIZABLE: &str = "E0060";

/// The message of `E0060` for an argument that holds a value other than a
/// function.
const MUST_NAME_A_FUNCTION: &str = "the argument of `Memoize` must name a function";

/// The message of `E0060` for an argument that is a memoized factory.
const MEMOIZED_AGAIN: &str = "a memoized factory cannot be memoized again";

/// The factory that the argument list `args` of a call of `Memoize` names,
/// if it is a memoizable factory: the type of the call is then
/// `Memoize(F)`.
pub(crate) fn memoized_factory(db: &Database, args: &ArgumentList) -> Option<FunctionId> {
    let [arg] = args.as_slice() else {
        return None;
    };
    if args.is_malformed() || !is_name(db, *arg) {
        return None;
    }
    match db.resolve_name_now(*arg) {
        Some(Definition::Function(function)) if is_memoizable(db, function) => Some(function),
        _ => None,
    }
}

/// Whether the expression `expr` is a name: a name expression, or a
/// module-qualified path that names a declaration, which denotes it as a
/// plain name of it would (decision 0025-modules-imports-and-the-scheduler,
/// §7).
fn is_name(db: &Database, expr: ExprId) -> bool {
    match db.program_now().expr(expr) {
        Some(Expr::Name(_)) => true,
        Some(Expr::Path { .. }) => db.body_scopes().qualified_definition(expr).is_some(),
        Some(_) | None => false,
    }
}

/// Whether the function `function` can be memoized: a declared function
/// whose return type is `Type` and whose parameters all have type `Type` or
/// `I32`.
pub(crate) fn is_memoizable(db: &Database, function: FunctionId) -> bool {
    if db.instance_of(function).is_some() {
        return false;
    }
    db.function_signature_now(function)
        .is_some_and(|signature| {
            *signature.return_type() == Type::Type
                && signature
                    .params()
                    .iter()
                    .all(|ty| matches!(ty, Type::Type | Type::I32))
        })
}

/// Reports the problems of the argument list `args` of a call of
/// `Memoize`: a number of arguments other than one (`E0010`), or an
/// argument that is not a memoizable factory (`E0060`).
///
/// Nothing is reported for a [malformed](ArgumentList::is_malformed)
/// argument list, for an argument of the error type, or for a path that
/// names no declaration, which reports its own problem: a path that is not
/// called (`E0023`), or an error of a module-qualified path.
pub(crate) fn check_arguments(
    db: &Database,
    args: &ArgumentList,
    diagnostics: &mut Vec<Diagnostic>,
) {
    if args.is_malformed() {
        return;
    }
    let [arg] = args.as_slice() else {
        diagnostics.push(wrong_argument_count(
            &format!("intrinsic `{}`", Intrinsic::Memoize),
            1,
            args,
        ));
        return;
    };
    diagnostics.extend(argument_problem(db, *arg));
}

/// The diagnostic `E0060` for the argument `arg` of `Memoize` if it is not
/// a memoizable factory.
fn argument_problem(db: &Database, arg: ExprId) -> Option<Diagnostic> {
    let span = node_span(db, arg.into());
    let ty = match db.program_now().expr(arg)? {
        Expr::Path { .. } if !is_name(db, arg) => return None,
        Expr::Name(_) | Expr::Path { .. } => match db.resolve_name_now(arg)? {
            Definition::Function(function) => return function_problem(db, function, span),
            Definition::ExternFunction(_) => {
                let ty = db.type_of_now(arg)?;
                let signature = db.callable_signature_now(ty.callable()?)?;
                return does_not_return_type(db, &ty, signature.return_type(), span);
            }
            Definition::Intrinsic(intrinsic) => {
                return Some(with_primary(
                    Diagnostic::error(format!("the intrinsic `{intrinsic}` cannot be memoized"))
                        .with_code(NOT_MEMOIZABLE),
                    span,
                    "an intrinsic",
                ));
            }
            Definition::Binding(_) => {
                let ty = db.type_of_now(arg)?;
                return held_value_problem(
                    db,
                    &ty,
                    span,
                    &format!("a binding of {}", describe(db, &ty)),
                );
            }
            Definition::BuiltinType(_)
            | Definition::Class(_)
            | Definition::AnonymousSelf(_)
            | Definition::Param(_) => db.type_of_now(arg)?,
        },
        Expr::Call { callee, .. } if intrinsic_callee(db, *callee) == Some(Intrinsic::Memoize) => {
            let ty = db.type_of_now(arg)?;
            return held_value_problem(db, &ty, span, "already a memoized factory");
        }
        Expr::IntLiteral(_)
        | Expr::Call { .. }
        | Expr::Comptime { .. }
        | Expr::Unsafe { .. }
        | Expr::Unit
        | Expr::TokenSequence(_)
        | Expr::Class(_)
        | Expr::Error => db.type_of_now(arg)?,
    };
    let label = match ty {
        Type::Function(_) | Type::ExternFunction(_) | Type::CreatedFunction(..) => {
            describe(db, &ty)
        }
        Type::I32
        | Type::Unit
        | Type::TokenSequence
        | Type::Type
        | Type::Class(_)
        | Type::Anonymous(_)
        | Type::Memoized(_)
        | Type::Error => format!("a value of type {}", describe(db, &ty)),
    };
    held_value_problem(db, &ty, span, &label)
}

/// The diagnostic `E0060` for an argument that is not a name of a function
/// but holds a value of type `ty`, labeled `label`: a memoized factory
/// cannot be memoized again, and anything else must name a function. If
/// the value is a memoizable function or a memoized factory, the help names
/// the function to memoize instead.
fn held_value_problem(
    db: &Database,
    ty: &Type,
    span: Option<Span>,
    label: &str,
) -> Option<Diagnostic> {
    let (message, function) = match ty {
        Type::Error => return None,
        Type::Memoized(function) => (MEMOIZED_AGAIN, Some(*function)),
        Type::Function(function) => (MUST_NAME_A_FUNCTION, Some(*function)),
        Type::I32
        | Type::Unit
        | Type::TokenSequence
        | Type::Type
        | Type::Class(_)
        | Type::Anonymous(_)
        | Type::ExternFunction(_)
        | Type::CreatedFunction(..) => (MUST_NAME_A_FUNCTION, None),
    };
    let diagnostic = with_primary(
        Diagnostic::error(message).with_code(NOT_MEMOIZABLE),
        span,
        label,
    );
    // The help applies only where the held function can be memoized.
    let name = function
        .filter(|&function| is_memoizable(db, function))
        .and_then(|function| db.function_name_now(function));
    Some(match name {
        Some(name) => {
            diagnostic.with_help(format!("memoize the function itself: `Memoize({name})`"))
        }
        None => diagnostic,
    })
}

/// The diagnostic `E0060` for the name of the declared function `function`
/// as the argument at `span`, if it cannot be memoized: its return type is
/// not `Type`, or a parameter has a type other than `Type` and `I32`.
/// Nothing is reported for a signature with errors.
fn function_problem(db: &Database, function: FunctionId, span: Option<Span>) -> Option<Diagnostic> {
    let ty = Type::Function(function);
    let signature = db.function_signature_now(function)?;
    if let Some(diagnostic) = does_not_return_type(db, &ty, signature.return_type(), span) {
        return Some(diagnostic);
    }
    if signature.return_type().is_error() || signature.params().iter().any(Type::is_error) {
        return None;
    }
    let ast = db.program_now();
    let params = ast
        .function(function)
        .map_or(&[][..], |node| ast.params(node.params()));
    let (index, param_type) = signature
        .params()
        .iter()
        .enumerate()
        .find(|(_, ty)| !matches!(ty, Type::Type | Type::I32))?;
    let param = params.get(index).copied();
    let param_name = param
        .and_then(|param| ast.param(param))
        .and_then(Param::name)
        .map_or_else(|| "?".to_owned(), |name| name.text().to_owned());
    let param_type = describe(db, param_type);
    let mut diagnostic = with_primary(
        Diagnostic::error(format!(
            "{} cannot be memoized: its parameter `{param_name}` has type {param_type}",
            describe(db, &ty)
        ))
        .with_code(NOT_MEMOIZABLE),
        span,
        &format!("has a parameter of type {param_type}"),
    );
    if let Some(span) = param.and_then(|param| node_span(db, param.into())) {
        diagnostic = diagnostic.with_secondary_label(span, "parameter declared here");
    }
    Some(diagnostic)
}

/// The diagnostic `E0060` for the function of type `ty`, also an extern
/// function, named as the argument at `span`, if its return type
/// `return_type` is not `Type`. Nothing is reported for an erroneous return
/// type.
fn does_not_return_type(
    db: &Database,
    ty: &Type,
    return_type: &Type,
    span: Option<Span>,
) -> Option<Diagnostic> {
    if return_type.is_error() || *return_type == Type::Type {
        return None;
    }
    Some(with_primary(
        Diagnostic::error(format!(
            "{} cannot be memoized: it does not return `Type`",
            describe(db, ty)
        ))
        .with_code(NOT_MEMOIZABLE),
        span,
        &format!("returns {}", describe(db, return_type)),
    ))
}
