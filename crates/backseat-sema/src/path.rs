//! Paths (decision 0020-classes-and-type-values, §8): the type that the
//! left side of a path denotes, the static function that a path names, and
//! the problems of paths.
//!
//! The left side of a path is a type position in a compile-time context: a
//! name (`Point`, `Self`, a `comptime let` binding), a call or a chain. Its
//! value is known by name resolution for a name and after the evaluation of
//! the site for a call (§7, rule 3), so the problems that depend on it
//! (`E0059`) are reported only then. The name after `::` is looked up among
//! the static functions of the class; there is no member scope (§4).
//!
//! In the body of a compile-time-only function, a left side that is
//! **statically known** (a built-in type, a declared class, `Self`, a
//! qualified name of a declared class) is resolved and checked once, as
//! everywhere. Every other left side whose static type is `Type` or known
//! per call (a parameter, a `comptime let` binding, a call or a chain) makes
//! the path a **dependent path** (decision 0029-parameter-dependent-paths,
//! §2, replacing rule 39): its static function is looked up each time the
//! function runs ([`is_dependent_path`]), so nothing about the name after
//! `::` is checked statically, and the call has the type known per call. A
//! left side there whose static type is not `Type` is `E0007`.
//!
//! The left side may denote a type that an anonymous class expression
//! created (decision 0022-factories-and-identity, §6): the path then names
//! the static function for that type, whose signature was evaluated at the
//! type's creation. In the body of a static function of an anonymous class,
//! `Self` denotes the created type for which the body is analyzed, so it is
//! statically known there (§4, amended 2026-12-24, #337 owner preference
//! 1); in the field types and headers of the class, the type does not exist
//! yet, and a path on `Self` stays `E0023` (decision
//! 0029-parameter-dependent-paths, §2).

use backseat_ast::{ClassId, Expr, ExprId, Ident, MemberId, NodeId, TypeExpr, TypeExprId};
use backseat_base::Span;
use backseat_diagnostics::Diagnostic;
use backseat_interpreter::Value;

use crate::database::{Database, Definition};
use crate::qualified::Qualified;
use crate::resolve::{node_span, parameter_at_compile_time, with_primary};
use crate::runtime::is_compile_time_only;
use crate::scope::{Owner, SELF, anonymous_class_of, anonymous_functions, is_called, site_expr};
use crate::ty::{Callable, Type};

/// Code of the diagnostic for a type name that is not declared.
const UNKNOWN_TYPE: &str = "E0006";
/// Code of the diagnostic for a type position whose value is not a type.
const NOT_A_TYPE: &str = "E0007";
/// Code of the diagnostic for a construct that is not supported yet.
const NOT_SUPPORTED: &str = "E0023";
/// Code of the diagnostic for a path that names no static function.
const NO_STATIC_FUNCTION: &str = "E0059";

/// The note of the diagnostics for `Self` outside every class.
pub(crate) const SELF_OUTSIDE_CLASS: &str = "`Self` is only available inside a class";

/// The type that the left side `left` of a path denotes, or the error type
/// if it denotes none: if it is erroneous, not a type, not known yet (a
/// site that failed or is not evaluated), or not statically known in the
/// body of a compile-time-only function, where it is known only per call
/// (decision 0029-parameter-dependent-paths, §2).
pub(crate) fn left_type(db: &Database, left: TypeExprId) -> Type {
    if requires_static_left(db, left) && !is_statically_known(db, left) {
        return Type::Error;
    }
    // A module-qualified path that names a declaration denotes it as a
    // plain name would (decision 0025-modules-imports-and-the-scheduler,
    // §7).
    if let Some(TypeExpr::Expr(expr)) = db.program_now().type_expr(left)
        && let Some(qualified) = db.body_scopes().qualified(*expr)
    {
        return match qualified {
            Qualified::Decl(definition) => definition.as_type().unwrap_or(Type::Error),
            Qualified::Module(_) | Qualified::Error(_) | Qualified::Poisoned => Type::Error,
        };
    }
    match db.program_now().type_expr(left) {
        Some(TypeExpr::Name(_)) => match db.resolve_type_name(left) {
            Some((_, Some(Definition::Binding(binding)))) => binding_type(db, binding),
            Some((_, Some(Definition::AnonymousSelf(class)))) => {
                created_self(db, left, class).map_or(Type::Error, Type::Anonymous)
            }
            Some((_, Some(definition))) => definition.as_type().unwrap_or(Type::Error),
            Some((_, None)) | None => Type::Error,
        },
        Some(TypeExpr::Expr(_)) if site_expr(db.program_now(), left).is_some() => {
            db.resolve_type_now(left)
        }
        Some(TypeExpr::Expr(_) | TypeExpr::Error) | None => Type::Error,
    }
}

/// The type that the value of the binding `binding` denotes, if its site
/// was evaluated and returned a type.
fn binding_type(db: &Database, binding: backseat_ast::BindingId) -> Type {
    match db
        .binding_site(binding)
        .and_then(|site| db.memoized_value(site))
    {
        Some(Value::Type(handle)) => db.type_for_handle(handle).unwrap_or(Type::Error),
        Some(_) | None => Type::Error,
    }
}

/// The created type that the `Self` of the anonymous class expression
/// `class` denotes at the left side `left` of a path: the type for which
/// the body of a static function of the class is analyzed now, if `left` is
/// in such a body (see [`Database::instance_of`]).
fn created_self(
    db: &Database,
    left: TypeExprId,
    class: ClassId,
) -> Option<backseat_interpreter::TypeHandle> {
    let function = db.body_scopes().body_function(Owner::TypePosition(left))?;
    let handle = db.instance_of(function)?;
    (anonymous_class_of(db.program_now(), function) == Some(class)).then_some(handle)
}

/// Whether the `Self` of the anonymous class expression `class` at the left
/// side `left` of a path is known: `left` is in the body of a static
/// function of the class, which is analyzed per created type (decision
/// 0022-factories-and-identity, §4, §6).
fn is_known_self(db: &Database, left: TypeExprId, class: ClassId) -> bool {
    db.body_scopes()
        .body_function(Owner::TypePosition(left))
        .and_then(|function| anonymous_class_of(db.program_now(), function))
        == Some(class)
}

/// The function that the path `path` names, if its left side denotes a
/// class that has a static function with the name after `::`: the static
/// function of a declared class, or of a created type for that type.
pub(crate) fn path_callable(db: &Database, path: ExprId) -> Option<Callable> {
    // A module-qualified path names a function as a plain name of it would
    // (decision 0025-modules-imports-and-the-scheduler, §7).
    if let Some(qualified) = db.body_scopes().qualified(path) {
        return match qualified {
            Qualified::Decl(definition) => definition.callable(),
            Qualified::Module(_) | Qualified::Error(_) | Qualified::Poisoned => None,
        };
    }
    let Some(Expr::Path {
        left,
        name: Some(name),
    }) = db.program_now().expr(path)
    else {
        return None;
    };
    match left_type(db, *left) {
        Type::Class(class) => db
            .static_function_now(class, name.text())
            .map(Callable::Function),
        Type::Anonymous(handle) => created_static_function(db, handle, name.text())
            .map(|function| Callable::Created(function, handle)),
        Type::I32
        | Type::Unit
        | Type::TokenSequence
        | Type::Type
        | Type::Function(_)
        | Type::ExternFunction(_)
        | Type::CreatedFunction(..)
        | Type::Memoized(_)
        | Type::PerCall
        | Type::Error => None,
    }
}

/// The static function named `name` of the complete created type
/// `handle`, if it has one.
pub(crate) fn created_static_function(
    db: &Database,
    handle: backseat_interpreter::TypeHandle,
    name: &str,
) -> Option<backseat_ast::FunctionId> {
    let created = db.creations().get(handle)?;
    if created.state != crate::created::State::Complete {
        return None;
    }
    let ast = db.program_now();
    anonymous_functions(ast, created.class)
        .into_iter()
        .find(|&function| {
            ast.function(function)
                .and_then(backseat_ast::Function::name)
                .is_some_and(|known| known.text() == name)
        })
}

/// Whether the left side `left` of a path is in the body of a
/// compile-time-only function, where only a statically known left side is
/// resolved before any call (decision 0029-parameter-dependent-paths, §2).
pub(crate) fn requires_static_left(db: &Database, left: TypeExprId) -> bool {
    let scopes = db.body_scopes();
    scopes
        .left(left)
        .and_then(|left| scopes.body_function(left.parent))
        .is_some_and(|function| is_compile_time_only(db, function))
}

/// Whether the left side `left` of a path is statically known: a name that
/// denotes a built-in type, a declared class or `Self`, or a qualified name
/// of a declared class (decision 0029-parameter-dependent-paths, §2;
/// decision 0025-modules-imports-and-the-scheduler, §7).
fn is_statically_known(db: &Database, left: TypeExprId) -> bool {
    match db.resolve_type_name(left) {
        Some((_, Some(Definition::BuiltinType(_) | Definition::Class(_)))) => true,
        Some((_, Some(Definition::AnonymousSelf(class)))) => is_known_self(db, left, class),
        Some(_) | None => false,
    }
}

/// The static type of the left side `left` of a path that is not
/// statically known: the declared type of a parameter, the type of a
/// binding's initializer, or the type of a call or chain; `None` for any
/// other left side (an unknown name, a function, the anonymous `Self` where
/// the type is being created, a qualified name), whose problems are
/// reported as such.
pub(crate) fn left_static_type(db: &Database, left: TypeExprId) -> Option<Type> {
    match db.program_now().type_expr(left)? {
        TypeExpr::Name(_) => match db.resolve_type_name(left)?.1? {
            Definition::Param(param) => db
                .program_now()
                .param(param)
                .map(|param| db.resolve_type_now(param.ty())),
            Definition::Binding(binding) => db
                .body_scopes()
                .initializer(binding)
                .and_then(|initializer| db.type_of_now(initializer)),
            Definition::Function(_)
            | Definition::ExternFunction(_)
            | Definition::Intrinsic(_)
            | Definition::Group(_)
            | Definition::BuiltinType(_)
            | Definition::Class(_)
            | Definition::AnonymousSelf(_) => None,
        },
        TypeExpr::Expr(expr) if db.body_scopes().qualified(*expr).is_none() => {
            db.type_of_now(*expr)
        }
        TypeExpr::Expr(_) | TypeExpr::Error => None,
    }
}

/// Whether the left side `left` of a path makes it a dependent path
/// (decision 0029-parameter-dependent-paths, §1, §2): it is in the body of a
/// compile-time-only function, not statically known, and its static type
/// is `Type` or known per call (a chain).
pub(crate) fn is_dependent_left(db: &Database, left: TypeExprId) -> bool {
    requires_static_left(db, left)
        && !is_statically_known(db, left)
        && matches!(left_static_type(db, left), Some(Type::Type | Type::PerCall))
}

/// Whether the path `path` is a dependent path (see [`is_dependent_left`]):
/// its static function is looked up each time the function that contains
/// it runs, and a call of it has the type known per call.
pub(crate) fn is_dependent_path(db: &Database, path: ExprId) -> bool {
    if db.body_scopes().qualified(path).is_some() {
        return false;
    }
    match db.program_now().expr(path) {
        Some(Expr::Path {
            left,
            name: Some(_),
        }) => is_dependent_left(db, *left),
        _ => false,
    }
}

/// The path `callee` if it is a dependent path that a call calls, with its
/// left side and the name after `::`.
pub(crate) fn dependent_callee(db: &Database, callee: ExprId) -> Option<(TypeExprId, &Ident)> {
    if !is_dependent_path(db, callee) || !is_called(db.program_now(), callee) {
        return None;
    }
    match db.program_now().expr(callee) {
        Some(Expr::Path {
            left,
            name: Some(name),
        }) => Some((*left, name)),
        _ => None,
    }
}

/// Reports the problems of the path `path`: those of its left side, a path
/// that is not called (`E0023`), and a name after `::` that names no static
/// function of the left side's type (`E0059`).
///
/// The problems of a left side that is an expression are those of its type
/// position ([`Database::type_position_checks`]). A path without a name
/// after `::` is an error-recovery artifact, which the parser has reported.
pub(crate) fn check(db: &Database, path: ExprId, diagnostics: &mut Vec<Diagnostic>) {
    if let Some(qualified) = db.body_scopes().qualified(path) {
        check_qualified(db, path, qualified, diagnostics);
        return;
    }
    let Some(Expr::Path {
        left,
        name: Some(name),
    }) = db.program_now().expr(path)
    else {
        return;
    };
    let left = *left;
    let left_ok = check_left(db, left, diagnostics);
    if !is_called(db.program_now(), path) {
        diagnostics.push(not_called(db, path));
        return;
    }
    if left_ok {
        diagnostics.extend(check_name(db, left, name));
    }
}

/// The diagnostic `E0023` for the path `path`, which is not called
/// (decision 0020-classes-and-type-values, §8).
pub(crate) fn not_called(db: &Database, path: ExprId) -> Diagnostic {
    with_primary(
        Diagnostic::error("paths that are not called are not supported yet")
            .with_code(NOT_SUPPORTED),
        node_span(db, path.into()),
        "not called",
    )
}

/// Reports the problems of the path `path` of the module part of a
/// module-qualified path, which denotes `qualified` (decision
/// 0025-modules-imports-and-the-scheduler, §7): those of the path inside it,
/// its own error, and, for the outermost path of the module part, that it
/// ends at a module (`E0023`). A path that names a declaration may stand
/// anywhere a plain name may, called or not (owner Q10).
fn check_qualified(
    db: &Database,
    path: ExprId,
    qualified: &Qualified,
    diagnostics: &mut Vec<Diagnostic>,
) {
    let ast = db.program_now();
    if let Some(Expr::Path { left, .. }) = ast.expr(path)
        && let Some(TypeExpr::Expr(_)) = ast.type_expr(*left)
    {
        diagnostics.extend_from_slice(&db.type_position_checks(*left));
    }
    match qualified {
        Qualified::Error(diagnostic) => diagnostics.push(diagnostic.clone()),
        Qualified::Module(_) => {
            // The path inside a longer path of the module part is no
            // module used as a value.
            let continued = matches!(
                ast.parent(path),
                Some(NodeId::TypeExpr(type_expr))
                    if matches!(
                        ast.parent(type_expr),
                        Some(NodeId::Expr(outer))
                            if db.body_scopes().qualified(outer).is_some()
                    )
            );
            if !continued {
                diagnostics.push(crate::qualified::module_as_value(db, path));
            }
        }
        // A path that names a group is no value either (decision 0032, §6);
        // as a type or the left side of a longer path, its parent is a type
        // position, which reports it as a type.
        Qualified::Decl(Definition::Group(_))
            if !matches!(ast.parent(path), Some(NodeId::TypeExpr(_))) =>
        {
            let span = node_span(db, path.into());
            let text = span
                .and_then(|span| db.source_text_of(span))
                .unwrap_or_default();
            diagnostics.push(crate::resolve::group_as_value(text, span));
        }
        Qualified::Decl(_) | Qualified::Poisoned => {}
    }
}

/// Reports the problems of the left side `left` of a path and returns
/// whether it has none of its own, so that its value can be looked into.
fn check_left(db: &Database, left: TypeExprId, diagnostics: &mut Vec<Diagnostic>) -> bool {
    let before = diagnostics.len();
    match db.program_now().type_expr(left) {
        Some(TypeExpr::Name(name)) => {
            if let Some(diagnostic) = check_left_name(db, left, name) {
                diagnostics.push(diagnostic);
            }
        }
        Some(TypeExpr::Expr(expr)) => {
            diagnostics.extend_from_slice(&db.type_position_checks(left));
            // A module-qualified path that names a declaration must name a
            // type here, as a plain name must.
            if let Some(Qualified::Decl(_)) = db.body_scopes().qualified(*expr)
                && let Some((name, _)) = db.resolve_type_name(left)
                && let Some(diagnostic) = check_left_name(db, left, &name)
            {
                diagnostics.push(diagnostic);
            }
        }
        Some(TypeExpr::Error) | None => return false,
    }
    diagnostics.len() == before
}

/// The diagnostic for the left side `left` of a path, the name `name`, if
/// it does not denote a type (decision 0020-classes-and-type-values, §8):
/// an unknown name (`E0006`), a function, an extern function or an
/// intrinsic (`E0007`), a parameter (`E0054`), or a binding whose value is
/// not a type (`E0007`). In the body of a compile-time-only function, a
/// parameter or binding of type `Type` or known per call is the left side
/// of a dependent path, and one of another type is `E0007` (decision
/// 0029-parameter-dependent-paths, §2).
fn check_left_name(db: &Database, left: TypeExprId, name: &str) -> Option<Diagnostic> {
    let span = node_span(db, left.into());
    let not_a_type = |found: String, label: &str| {
        with_primary(
            Diagnostic::error(format!("expected a type, found {found}")).with_code(NOT_A_TYPE),
            span,
            label,
        )
    };
    let (_, definition) = db.resolve_type_name(left)?;
    match definition {
        None => Some(crate::resolve::unknown_type_in(db, left.into(), name, span)),
        Some(Definition::BuiltinType(_) | Definition::Class(_)) => None,
        Some(Definition::AnonymousSelf(class)) => {
            (!is_known_self(db, left, class)).then(|| anonymous_self_left(span))
        }
        Some(Definition::Function(_) | Definition::ExternFunction(_)) => Some(not_a_type(
            format!("function `{name}`"),
            "expected a type, found a function",
        )),
        Some(Definition::Intrinsic(intrinsic)) => Some(not_a_type(
            format!("intrinsic `{intrinsic}`"),
            "expected a type, found an intrinsic",
        )),
        Some(Definition::Group(_)) => Some(not_a_type(
            format!("precedence group `{name}`"),
            "expected a type, found a precedence group",
        )),
        Some(Definition::Param(param)) if requires_static_left(db, left) => {
            let ty = db
                .program_now()
                .param(param)
                .map_or(Type::Error, |param| db.resolve_type_now(param.ty()));
            (!matches!(ty, Type::Type | Type::Error))
                .then(|| not_a_type(found_value(db, &ty), "expected a type"))
        }
        Some(Definition::Param(_)) => {
            let start = db
                .body_scopes()
                .left(left)
                .and_then(|left| crate::resolve::comptime_keyword_span(db, left.start));
            Some(parameter_at_compile_time(name, span, start, false))
        }
        Some(Definition::Binding(binding)) => {
            let ty = db
                .body_scopes()
                .initializer(binding)
                .and_then(|initializer| db.type_of_now(initializer))?;
            (!matches!(ty, Type::Type | Type::PerCall | Type::Error))
                .then(|| not_a_type(found_value(db, &ty), "expected a type"))
        }
    }
}

/// What a value of type `ty` that is not a type is called in `E0007`:
/// ``function `answer` `` for a function, otherwise ``a value of type
/// `I32` `` (decision 0029-parameter-dependent-paths, §2).
pub(crate) fn found_value(db: &Database, ty: &Type) -> String {
    match ty {
        Type::Function(_) | Type::ExternFunction(_) | Type::CreatedFunction(..) => {
            crate::typeck::describe(db, ty)
        }
        Type::I32
        | Type::Unit
        | Type::TokenSequence
        | Type::Type
        | Type::Class(_)
        | Type::Anonymous(_)
        | Type::Memoized(_)
        | Type::PerCall
        | Type::Error => format!("a value of type {}", crate::typeck::describe(db, ty)),
    }
}

/// The diagnostic `E0023` for a path whose left side at `span` is the
/// `Self` of an anonymous class in one of its field types or headers
/// (decision 0022-factories-and-identity, §4; decision
/// 0029-parameter-dependent-paths, §2): the type is not known before the
/// class is created.
pub(crate) fn anonymous_self_left(span: Option<Span>) -> Diagnostic {
    with_primary(
        Diagnostic::error("paths that depend on a parameter are not supported yet")
            .with_code(NOT_SUPPORTED),
        span,
        "not known before the class is created",
    )
    .with_note("this type is only known when the class is created")
}

/// The diagnostic `E0006` for the unknown type name `name` at `span`, with
/// the note for `Self` outside every class.
pub(crate) fn unknown_type(name: &str, span: Option<Span>) -> Diagnostic {
    let diagnostic = with_primary(
        Diagnostic::error(format!("unknown type `{name}`")).with_code(UNKNOWN_TYPE),
        span,
        "not a declared or built-in type",
    );
    if name == SELF {
        diagnostic.with_note(SELF_OUTSIDE_CLASS)
    } else {
        diagnostic
    }
}

/// The diagnostic `E0059` for the name `name` after `::` of a path whose
/// left side `left` denotes a type, if the type has no static function with
/// that name: a type that is not a class, or a class without such a static
/// function.
fn check_name(db: &Database, left: TypeExprId, name: &Ident) -> Option<Diagnostic> {
    let ty = left_type(db, left);
    let type_name = crate::database::type_name(db, &ty)?;
    let span = name.provenance().span();
    let label = format!("not a static function of `{type_name}`");
    let member = match ty {
        Type::Class(class) => db.member_now(class, name.text()),
        // The members of a created type are those of its class expression
        // (decision 0022-factories-and-identity, §6).
        Type::Anonymous(handle) => db
            .creations()
            .class_of(handle)
            .and_then(|class| anonymous_member(db, class, name.text())),
        Type::I32
        | Type::Unit
        | Type::TokenSequence
        | Type::Type
        | Type::Function(_)
        | Type::ExternFunction(_)
        | Type::CreatedFunction(..)
        | Type::Memoized(_)
        | Type::PerCall
        | Type::Error => {
            return Some(
                with_primary(
                    Diagnostic::error(format!("type `{type_name}` has no static functions"))
                        .with_code(NO_STATIC_FUNCTION),
                    span,
                    &label,
                )
                .with_note("only classes have static functions"),
            );
        }
    };
    if let Some(MemberId::Function(_)) = member {
        return None;
    }
    let mut diagnostic = with_primary(
        Diagnostic::error(format!(
            "no static function `{}` in class `{type_name}`",
            name.text()
        ))
        .with_code(NO_STATIC_FUNCTION),
        span,
        &label,
    );
    if let Some(MemberId::Field(_)) = member {
        diagnostic = diagnostic.with_note(format!(
            "`{}` is a field of `{type_name}`, not a static function",
            name.text()
        ));
    }
    Some(diagnostic)
}

/// The member named `name` of the anonymous class expression `class`, if
/// it has one.
fn anonymous_member(db: &Database, class: ClassId, name: &str) -> Option<MemberId> {
    let ast = db.program_now();
    ast.class(class)?.members().iter().copied().find(|&member| {
        let found = match member {
            MemberId::Field(field) => ast.field(field).and_then(backseat_ast::Field::name),
            MemberId::Function(function) => ast
                .function(function)
                .and_then(backseat_ast::Function::name),
            MemberId::ComptimeBlock(_) => None,
        };
        found.is_some_and(|found| found.text() == name)
    })
}
