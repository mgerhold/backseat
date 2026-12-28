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
//! In the body of a compile-time-only function, the left side must be known
//! before any call (rule 39, owner review 1 on #319): a built-in type, a
//! declared class or `Self`. A parameter, a binding or a call there is
//! `E0023`, and the path has the error type.
//!
//! The left side may denote a type that an anonymous class expression
//! created (decision 0022-factories-and-identity, §6): the path then names
//! the static function for that type, whose signature was evaluated at the
//! type's creation. In the body of a static function of an anonymous class,
//! `Self` denotes the created type for which the body is analyzed, so it is
//! statically known there (§4, amended 2026-12-24, #337 owner preference
//! 1); in the field types and headers of the class, the type does not exist
//! yet, and a path on `Self` is `E0023`.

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
/// body of a compile-time-only function (rule 39).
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
        | Type::Error => None,
    }
}

/// The static function named `name` of the complete created type
/// `handle`, if it has one.
fn created_static_function(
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
/// compile-time-only function, where it must be statically known (rule
/// 39).
pub(crate) fn requires_static_left(db: &Database, left: TypeExprId) -> bool {
    let scopes = db.body_scopes();
    scopes
        .left(left)
        .and_then(|left| scopes.body_function(left.parent))
        .is_some_and(|function| is_compile_time_only(db, function))
}

/// Whether the left side `left` of a path is statically known: a name that
/// denotes a built-in type, a declared class or `Self`, or a qualified name
/// of a declared class (rule 39; decision
/// 0025-modules-imports-and-the-scheduler, §7).
fn is_statically_known(db: &Database, left: TypeExprId) -> bool {
    match db.resolve_type_name(left) {
        Some((_, Some(Definition::BuiltinType(_) | Definition::Class(_)))) => true,
        Some((_, Some(Definition::AnonymousSelf(class)))) => is_known_self(db, left, class),
        Some(_) | None => false,
    }
}

/// The diagnostic `E0023` for the left side `left` of a path in the body of
/// a compile-time-only function if it is not statically known (rule 39),
/// labeled on the left side.
pub(crate) fn parameter_dependent(db: &Database, left: TypeExprId) -> Option<Diagnostic> {
    if !requires_static_left(db, left) || is_statically_known(db, left) {
        return None;
    }
    // A name that denotes nothing or no type is reported as such.
    match db.program_now().type_expr(left) {
        Some(TypeExpr::Name(_))
            if !matches!(
                db.resolve_type_name(left),
                Some((_, Some(Definition::Param(_) | Definition::Binding(_))))
            ) =>
        {
            return None;
        }
        // So is a qualified name, exactly as if it were imported (decision
        // 0025-modules-imports-and-the-scheduler, §7): it never denotes a
        // parameter or binding.
        Some(TypeExpr::Expr(expr)) if db.body_scopes().qualified(*expr).is_some() => {
            return None;
        }
        Some(TypeExpr::Name(_) | TypeExpr::Expr(_) | TypeExpr::Error) | None => {}
    }
    Some(
        with_primary(
            Diagnostic::error("paths that depend on a parameter are not supported yet")
                .with_code(NOT_SUPPORTED),
            node_span(db, left.into()),
            "not known before the function is called",
        )
        .with_note("this type is only known when the function is called"),
    )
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
        Qualified::Decl(_) | Qualified::Poisoned => {}
    }
}

/// Reports the problems of the left side `left` of a path and returns
/// whether it has none of its own, so that its value can be looked into.
fn check_left(db: &Database, left: TypeExprId, diagnostics: &mut Vec<Diagnostic>) -> bool {
    let before = diagnostics.len();
    match db.program_now().type_expr(left) {
        Some(TypeExpr::Name(name)) => {
            if let Some(diagnostic) = parameter_dependent(db, left) {
                diagnostics.push(diagnostic);
            } else if let Some(diagnostic) = check_left_name(db, left, name) {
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
/// intrinsic (`E0007`), a parameter (`E0054`) or a binding whose value is
/// not a type (`E0007`).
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
            (!matches!(ty, Type::Type | Type::Error)).then(|| {
                not_a_type(
                    format!("a value of type {}", crate::typeck::describe(db, &ty)),
                    "expected a type",
                )
            })
        }
    }
}

/// The diagnostic `E0023` for a path whose left side at `span` is the
/// `Self` of an anonymous class (decision 0022-factories-and-identity, §4,
/// rule 39): the type is not known before the class is created.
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
