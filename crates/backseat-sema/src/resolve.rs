//! Name resolution diagnostics: duplicate functions, extern functions and
//! parameters, unresolved names, unknown type names, type names that denote
//! functions or intrinsics, intrinsics used as values,
//! compile-time-only bindings used at runtime, parameters used at compile
//! time, extern declarations without a C counterpart and extern declarations
//! of one C name with different signatures in several modules (`E0070`).

use std::collections::HashMap;

use backseat_ast::{
    ClassId, DeclId, Expr, ExprId, ExternFunction, ExternFunctionId, Function, FunctionId, Ident,
    MemberId, NodeId, ParamListId, TypeExprId,
};
use backseat_base::{Span, TextRange, TextSize};
use backseat_diagnostics::Diagnostic;

use crate::database::{Database, Definition, type_name};
use crate::path::{SELF_OUTSIDE_CLASS, unknown_type};
use crate::runtime::in_compile_time_only;
use crate::scope::{Context, SELF, class_of};
use crate::ty::{Callable, Type};

/// Code of the diagnostic for a duplicate definition: a function, an extern
/// function or a class whose name an earlier one declares, a member of a
/// class whose name an earlier member of the class has, or a parameter
/// whose name an earlier parameter of the same function has.
pub(crate) const DUPLICATE_DEFINITION: &str = "E0004";
/// Code of the diagnostic for a name that is not declared.
pub(crate) const UNRESOLVED_NAME: &str = "E0005";
/// Code of the diagnostic for a type name that does not denote a type.
const NOT_A_TYPE: &str = "E0007";
/// Code of the diagnostic for an intrinsic used where a value is expected.
const INTRINSIC_AS_VALUE: &str = "E0008";
/// Code of the diagnostic for a compile-time-only binding used at runtime.
const BINDING_AT_RUNTIME: &str = "E0038";
/// Code of the diagnostic for a parameter used in a compile-time context.
const PARAMETER_AT_COMPILE_TIME: &str = "E0054";
/// Code of the diagnostic for an extern declaration without a C
/// counterpart: named `main`, a `Unit` parameter or `TokenSequence` or
/// `Type` in the signature.
const NO_C_COUNTERPART: &str = "E0053";
/// Code of the diagnostic for a class type as a parameter type or return
/// type.
const CLASS_VALUE: &str = "E0058";
/// Code of the diagnostic for extern declarations of one C name with
/// different signatures in several modules.
const EXTERN_SIGNATURE_CONFLICT: &str = "E0070";

/// Reports the name resolution problems of the declaration of `function`
/// (with ID `id`): a duplicate name, in the file's namespace or, for a
/// static function, in its class's member namespace, the unresolved types
/// and duplicate names of its parameters, an unresolved return type, and
/// the class types among them (`E0058`).
///
/// The names in the body are checked by type checking, which walks the body
/// once for both (see [`check_name_use`]).
pub(crate) fn check_declaration(
    db: &Database,
    id: FunctionId,
    function: &Function,
    diagnostics: &mut Vec<Diagnostic>,
) {
    match class_of(db.program_now(), id) {
        Some(class) => {
            if let Some(name) = function.name() {
                diagnostics.extend(check_member_name(db, class, MemberId::Function(id), name));
            }
        }
        None => check_name(db, DeclId::Function(id), function.name(), diagnostics),
    }
    check_params(db, function.params(), diagnostics);
    check_type(db, function.return_type(), diagnostics);
    check_class_values(
        db,
        function.params(),
        function.return_type(),
        false,
        diagnostics,
    );
}

/// Reports each parameter type of `params` and the return type
/// `return_type` that denotes a class (`E0058`, decision
/// 0020-classes-and-type-values, §9): classes have no values yet. The type
/// positions are known when the check runs: the header sites are evaluated
/// before.
///
/// The help names the fix for the position (see [`class_value_help`]); an
/// extern declaration (`is_extern`) gets none, as `Type` has no C
/// counterpart (`E0053`).
fn check_class_values(
    db: &Database,
    params: ParamListId,
    return_type: TypeExprId,
    is_extern: bool,
    diagnostics: &mut Vec<Diagnostic>,
) {
    let ast = db.program_now();
    let types = ast
        .params(params)
        .iter()
        .filter_map(|&param| ast.param(param).map(|param| (param.ty(), true)))
        .chain([(return_type, false)]);
    for (type_expr, is_param) in types {
        let ty = db.resolve_type_now(type_expr);
        if !ty.is_class() {
            continue;
        }
        let name = type_name(db, &ty).unwrap_or_else(|| "?".to_owned());
        let diagnostic = with_primary(
            Diagnostic::error("class values are not supported yet").with_code(CLASS_VALUE),
            node_span(db, type_expr.into()),
            "a class type",
        )
        .with_note(format!(
            "`{name}` is a class, and classes have no values yet"
        ));
        diagnostics.push(if is_extern {
            diagnostic
        } else {
            diagnostic.with_help(class_value_help(is_param))
        });
    }
}

/// The help of `E0058` for a class type as the type of a parameter
/// (`is_param`) or as the return type of a function or static function: the
/// class itself is passed or returned as a value of type `Type`.
pub(crate) const fn class_value_help(is_param: bool) -> &'static str {
    if is_param {
        "pass the class itself as a compile-time parameter `T: Type`"
    } else {
        "return the class itself, with the return type `Type`"
    }
}

/// Reports the problems of the extern declaration `function` (with ID
/// `id`; decision 0017-first-output-slice, §3, §6, §11), in source order: a
/// duplicate name (`E0004`) and the name `main` (`E0053`), the unresolved
/// types and duplicate names of its parameters and its unresolved return
/// type, as for a function, and the types without a C counterpart
/// (`E0053`): a `Unit` parameter and `TokenSequence` or `Type` anywhere,
/// also as the value of a header site; a class type is `E0058` instead.
pub(crate) fn check_extern_declaration(
    db: &Database,
    id: ExternFunctionId,
    function: &ExternFunction,
    diagnostics: &mut Vec<Diagnostic>,
) {
    check_name(db, DeclId::ExternFunction(id), function.name(), diagnostics);
    if let Some(name) = function.name()
        && name.text() == "main"
    {
        diagnostics.push(
            with_primary(
                Diagnostic::error("an extern function cannot be named `main`")
                    .with_code(NO_C_COUNTERPART),
                ident_span(name),
                "reserved for the entry point",
            )
            .with_note(
                "the symbol `main` is generated by the compiler and calls the Backseat `main`",
            ),
        );
    }
    check_params(db, function.params(), diagnostics);
    let ast = db.program_now();
    for param in ast
        .params(function.params())
        .iter()
        .filter_map(|&param| ast.param(param))
    {
        diagnostics.extend(check_c_type(db, param.ty(), true));
    }
    check_type(db, function.return_type(), diagnostics);
    diagnostics.extend(check_c_type(db, function.return_type(), false));
    check_class_values(
        db,
        function.params(),
        function.return_type(),
        true,
        diagnostics,
    );
}

/// The diagnostic `E0053` for the type expression `type_expr` of an extern
/// declaration, a parameter type if `is_param`, otherwise the return type,
/// if its type has no C counterpart: `Unit` as the type of a parameter, or
/// `TokenSequence` (decision 0017-first-output-slice, §3) or `Type` (owner
/// preference on #332), which exist only at compile time.
fn check_c_type(db: &Database, type_expr: TypeExprId, is_param: bool) -> Option<Diagnostic> {
    let span = node_span(db, type_expr.into());
    let ty = db.resolve_type_now(type_expr);
    if ty.has_c_counterpart(is_param) {
        return None;
    }
    Some(if ty == Type::Unit {
        with_primary(
            Diagnostic::error(
                "type `Unit` cannot be the type of a parameter of an extern function",
            )
            .with_code(NO_C_COUNTERPART),
            span,
            "no C parameter type",
        )
        .with_help("remove the parameter")
    } else if ty == Type::Type {
        with_primary(
            Diagnostic::error("type `Type` cannot be used in an extern function")
                .with_code(NO_C_COUNTERPART),
            span,
            "no C type",
        )
        .with_note("types exist only at compile time")
    } else {
        // The only other type without a C counterpart.
        with_primary(
            Diagnostic::error("type `TokenSequence` cannot be used in an extern function")
                .with_code(NO_C_COUNTERPART),
            span,
            "no C type",
        )
        .with_note("token sequences exist only at compile time")
    })
}

/// Reports the problems of the parameter list `params` of a function, in
/// source order: a parameter type that is not declared or does not denote a
/// type, and a parameter whose name an earlier parameter has (decision
/// 0017-first-output-slice, §2). A parameter with the name of its function
/// is not a duplicate, and a parameter without a name (from erroneous
/// source) is never one.
fn check_params(db: &Database, params: ParamListId, diagnostics: &mut Vec<Diagnostic>) {
    let ast = db.program_now();
    let Some(list) = ast.param_list(params) else {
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
    duplicate(
        Diagnostic::error(format!(
            "parameter `{}` is declared more than once",
            name.text()
        )),
        name,
        Some(first),
        "first declared here",
    )
}

/// Reports the extern declarations of one C name in several modules of a
/// project whose signatures differ (`E0070`, decision
/// 0025-modules-imports-and-the-scheduler, §9): all declarations of a C
/// function share one symbol. Each later declaration, in module-path order,
/// then by position, whose module is not that of the first declaration and
/// whose signature differs from the first's is labeled on its name, with a
/// secondary label on the first. Two declarations in one module are `E0004`
/// instead, and a declaration with an erroneous signature has errors of its
/// own, so neither is reported here. A single file has one module, so the
/// check finds nothing there.
pub(crate) fn extern_signature_conflicts(db: &Database) -> Vec<Diagnostic> {
    use crate::module::AllModules;
    let ast = db.program_now();
    let mut firsts: HashMap<&str, (ExternFunctionId, backseat_ast::ModuleId)> = HashMap::new();
    let mut diagnostics = Vec::new();
    for (module, decl) in ast.module_decls() {
        let DeclId::ExternFunction(id) = decl else {
            continue;
        };
        let Some(name) = ast.extern_function(id).and_then(ExternFunction::name) else {
            continue;
        };
        let Some(&(first, first_module)) = firsts.get(name.text()) else {
            firsts.insert(name.text(), (id, module));
            continue;
        };
        if first_module == module
            || !is_error_free_extern(db, first)
            || !is_error_free_extern(db, id)
            || crate::bir::same_extern_signature(db, first, id)
        {
            continue;
        }
        let (Some(signature), Some(first_signature)) = (
            extern_signature_text(db, id),
            extern_signature_text(db, first),
        ) else {
            continue;
        };
        let mut diagnostic = with_primary(
            Diagnostic::error(format!(
                "extern function `{}` is declared with different signatures",
                name.text()
            ))
            .with_code(EXTERN_SIGNATURE_CONFLICT),
            ident_span(name),
            &format!("declared as `{signature}` here"),
        )
        .with_note("all declarations of a C function share one symbol");
        if let Some(span) = ast
            .extern_function(first)
            .and_then(ExternFunction::name)
            .and_then(ident_span)
        {
            diagnostic = diagnostic
                .with_secondary_label(span, format!("first declared as `{first_signature}` here"));
        }
        diagnostics.push(diagnostic);
    }
    diagnostics
}

/// Whether the signature of the extern declaration `id` has no errors: no
/// parameter type or return type is the error type.
fn is_error_free_extern(db: &Database, id: ExternFunctionId) -> bool {
    db.extern_signature_now(id).is_some_and(|signature| {
        !signature
            .params()
            .iter()
            .chain([signature.return_type()])
            .any(Type::is_error)
    })
}

/// The signature of the extern declaration `id` as `E0070` shows it, with
/// the parameter names: `(c: I32) ~> Unit`; `None` if a part has no name.
fn extern_signature_text(db: &Database, id: ExternFunctionId) -> Option<String> {
    let ast = db.program_now();
    let function = ast.extern_function(id)?;
    let signature = db.extern_signature_now(id)?;
    let params = ast
        .params(function.params())
        .iter()
        .zip(signature.params())
        .map(|(&param, ty)| {
            let name = ast.param(param)?.name()?;
            Some(format!("{}: {}", name.text(), type_name(db, ty)?))
        })
        .collect::<Option<Vec<_>>>()?;
    Some(format!(
        "({}) ~> {}",
        params.join(", "),
        type_name(db, signature.return_type())?
    ))
}

/// The diagnostic `E0004` with the message of `diagnostic` for the name
/// `name`, which the earlier `first` already has, with the labels of the one
/// rule for duplicates (owner preference 5 on #336, amending decision
/// 0016-token-sequences-and-inject, §6, and decision 0021-reflection, §12):
/// the primary label on `name`, "injected again here" if it was injected,
/// else "declared again here"; the secondary label on `first`, "first
/// injected here" (with "injected here" on its `inject` call) if it was
/// injected, else `first_label`: "first declared here" for a field or a
/// parameter, "first defined here" for a function or a class.
pub(crate) fn duplicate(
    diagnostic: Diagnostic,
    name: &Ident,
    first: Option<&Ident>,
    first_label: &str,
) -> Diagnostic {
    let label = if name.provenance().injection().is_some() {
        "injected again here"
    } else {
        "declared again here"
    };
    let mut diagnostic = with_primary(
        diagnostic.with_code(DUPLICATE_DEFINITION),
        ident_span(name),
        label,
    );
    let Some(first) = first else {
        return diagnostic;
    };
    match first.provenance().injection() {
        Some((_, call)) => {
            if let Some(span) = ident_span(first) {
                diagnostic = diagnostic.with_secondary_label(span, "first injected here");
            }
            if name.provenance().injection().map(|(_, own)| own) != Some(call) {
                diagnostic = diagnostic.with_secondary_label(call, "injected here");
            }
        }
        None => {
            if let Some(span) = ident_span(first) {
                diagnostic = diagnostic.with_secondary_label(span, first_label);
            }
        }
    }
    diagnostic
}

/// Reports the function, extern function or class `decl` with the name
/// `name` if it is a duplicate declaration of a name: functions, extern
/// functions and classes share the namespace (decision
/// 0017-first-output-slice, §6; decision 0020-classes-and-type-values, §1).
///
/// Two functions (or extern functions) are reported as a duplicate
/// function, two classes as a duplicate class, and a function and a class
/// with the neutral message of owner preference 3 on #333.
pub(crate) fn check_name(
    db: &Database,
    decl: DeclId,
    name: Option<&Ident>,
    diagnostics: &mut Vec<Diagnostic>,
) {
    let Some(name) = name else {
        return;
    };
    let Some(module) = db.module_of_node(decl) else {
        return;
    };
    // A module's declarations and its child modules share one namespace
    // (decision 0025-modules-imports-and-the-scheduler, §3, owner R9.9).
    // The core library is no child of a single file, whose module is the
    // root: a declaration named `core` makes the first segment `core`
    // ambiguous instead (`E0068`; decision 0033-core-library-and-prelude,
    // §2).
    if let Some(path) = db.ast().module_path(module)
        && db.tree().has_child(path, name.text())
        && path.child(name.text()) != crate::library::core_path()
    {
        let kind = crate::imports::decl_kind(decl);
        diagnostics.push(
            with_primary(
                Diagnostic::error(format!(
                    "the name `{}` is also the name of the module `{}`",
                    name.text(),
                    path.child(name.text())
                ))
                .with_code(DUPLICATE_DEFINITION),
                ident_span(name),
                "also a module",
            )
            .with_note("a module's declarations and its child modules share one namespace")
            .with_help(format!("rename the {kind} or the module")),
        );
        return;
    }
    // An import of the name comes first; the declaration is the duplicate
    // (decision 0025-modules-imports-and-the-scheduler, §6).
    if let Some((import, _)) = db.imports().name(module, name.text())
        && let Some(first) = db
            .ast()
            .import(import)
            .and_then(|import| import.segments().last())
    {
        diagnostics.push(crate::imports::declared_after_import(name, first));
        return;
    }
    let Some(first) = db.declaration_now(module, name.text()) else {
        return;
    };
    if first == decl {
        return;
    }
    let text = name.text();
    let is_class = |decl: DeclId| matches!(decl, DeclId::Class(_));
    let (message, help) = match (is_class(first), is_class(decl)) {
        (false, false) => (
            format!("function `{text}` is defined more than once"),
            Some("functions cannot be overloaded; rename one of them"),
        ),
        (true, true) => (format!("class `{text}` is defined more than once"), None),
        _ => (
            format!("the name `{text}` is defined more than once"),
            Some("rename one of them"),
        ),
    };
    let mut diagnostic = duplicate(
        Diagnostic::error(message),
        name,
        db.program_now().decl_name(first),
        "first defined here",
    );
    if let Some(help) = help {
        diagnostic = diagnostic.with_help(help);
    }
    diagnostics.push(diagnostic);
}

/// The diagnostic `E0004` for the member `member` of the class `class` with
/// the name `name` if an earlier member of the class has the name (decision
/// 0020-classes-and-type-values, §1): the later member in member order is
/// the duplicate. Two fields are a duplicate field, two static functions a
/// duplicate static function, and a field and a static function are
/// reported with the neutral message of owner preference 3 on #333.
pub(crate) fn check_member_name(
    db: &Database,
    class: ClassId,
    member: MemberId,
    name: &Ident,
) -> Option<Diagnostic> {
    let first = db.member_now(class, name.text())?;
    if first == member {
        return None;
    }
    let text = name.text();
    let first_name = match first {
        MemberId::Field(field) => db.program_now().field(field)?.name(),
        MemberId::Function(function) => db.program_now().function(function)?.name(),
        MemberId::ComptimeBlock(_) => None,
    };
    let first_label = match first {
        MemberId::Field(_) => "first declared here",
        MemberId::Function(_) | MemberId::ComptimeBlock(_) => "first defined here",
    };
    let (message, help) = match (first, member) {
        (MemberId::Field(_), MemberId::Field(_)) => {
            (format!("field `{text}` is declared more than once"), None)
        }
        (MemberId::Function(_), MemberId::Function(_)) => (
            format!("static function `{text}` is defined more than once"),
            Some("functions cannot be overloaded; rename one of them"),
        ),
        _ => (
            format!("the name `{text}` is defined more than once"),
            Some("rename one of them"),
        ),
    };
    let diagnostic = duplicate(Diagnostic::error(message), name, first_name, first_label);
    Some(match help {
        Some(help) => diagnostic.with_help(help),
        None => diagnostic,
    })
}

/// Reports a type name of a signature (a parameter type or a return type)
/// or of a field that is not declared or does not denote a type, and the
/// problems of a type position that is not a single name (see
/// [`check_type_position`](crate::typeck::check_type_position)).
pub(crate) fn check_type(db: &Database, type_expr: TypeExprId, diagnostics: &mut Vec<Diagnostic>) {
    diagnostics.extend_from_slice(&db.type_position_checks(type_expr));
    let Some((name, definition)) = db.resolve_type_name(type_expr) else {
        return;
    };
    let span = node_span(db, type_expr.into());
    match definition {
        // Types are outside every body and looked up in the file's
        // namespace, which has neither bindings (decision
        // 0009-compile-time-expressions, §6) nor parameters (decision
        // 0017-first-output-slice, §2).
        Some(
            Definition::BuiltinType(_)
            | Definition::Class(_)
            | Definition::AnonymousSelf(_)
            | Definition::Binding(_)
            | Definition::Param(_),
        ) => {}
        Some(definition @ (Definition::Function(_) | Definition::ExternFunction(_))) => {
            let Some(function) = definition.callable() else {
                return;
            };
            let mut diagnostic = with_primary(
                Diagnostic::error(format!("expected a type, found function `{name}`"))
                    .with_code(NOT_A_TYPE),
                span,
                "expected a type, found a function",
            );
            if let Some(span) = callable_name_span(db, function) {
                diagnostic = diagnostic
                    .with_secondary_label(span, format!("`{name}` is declared here as a function"));
            }
            if let Some(Definition::BuiltinType(_)) = db
                .module_of_node(type_expr)
                .and_then(|module| db.prelude_now(module, &name))
            {
                diagnostic = diagnostic.with_note(format!(
                    "the function `{name}` shadows the built-in type `{name}`"
                ));
            }
            diagnostics.push(diagnostic);
        }
        Some(Definition::Intrinsic(_)) => diagnostics.push(with_primary(
            Diagnostic::error(format!("expected a type, found intrinsic `{name}`"))
                .with_code(NOT_A_TYPE),
            span,
            "expected a type, found an intrinsic",
        )),
        Some(Definition::Group(_)) => diagnostics.push(with_primary(
            Diagnostic::error(format!("expected a type, found precedence group `{name}`"))
                .with_code(NOT_A_TYPE),
            span,
            "expected a type, found a precedence group",
        )),
        None => diagnostics.push(unknown_type_in(db, type_expr.into(), &name, span)),
    }
}

/// The diagnostic `E0006` for the unknown type name `name` at `span` of the
/// node `at`, with the import help of decision
/// 0025-modules-imports-and-the-scheduler, §7 (owner R9.7).
pub(crate) fn unknown_type_in(
    db: &Database,
    at: NodeId,
    name: &str,
    span: Option<Span>,
) -> Diagnostic {
    crate::imports::with_import_help(
        db,
        unknown_type(name, span),
        db.module_of_node(at),
        name,
        "a type",
    )
}

/// The diagnostic `E0008` for the precedence group `name` at `span`, used as
/// a value: a group is only named by operator and precedence declarations
/// (decision 0032, §6), by a plain name or a path (`core::Additive`).
pub(crate) fn group_as_value(name: &str, span: Option<Span>) -> Diagnostic {
    with_primary(
        Diagnostic::error(format!("precedence group `{name}` is not a value"))
            .with_code(INTRINSIC_AS_VALUE),
        span,
        "a precedence group",
    )
    .with_note("precedence groups are named only in operator and precedence declarations")
}

/// The diagnostic for the name expression `id` with the text `name`, if the
/// name is not declared, denotes an intrinsic but is not the callee of a call (`callee` is false; decision
/// 0015-capability-gate, §5), denotes a compile-time-only binding but is
/// used at runtime (decision 0009-compile-time-expressions, §7), or denotes
/// a parameter but is used in a compile-time context (`E0054`; decision
/// 0017-first-output-slice, §2), or denotes a precedence group, which is no
/// value (`E0008`; decision 0032, §6).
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
        // A name that an unresolved import adds has the error type without
        // further diagnostics (decision 0025-modules-imports-and-the-scheduler,
        // §21).
        None if db.is_unresolved_import(db.module_of_node(id), name) => None,
        None => Some(unresolved_name(db, id, name, span)),
        Some(Definition::Intrinsic(intrinsic)) if !callee => Some(intrinsic_as_value(
            &intrinsic.to_string(),
            &intrinsic.to_string(),
            span,
        )),
        // A precedence group is only named by operator and precedence
        // declarations (decision 0032, §6).
        Some(Definition::Group(_)) => Some(group_as_value(name, span)),
        Some(Definition::Binding(binding))
            if context == Context::Runtime && !in_compile_time_only(db, id) =>
        {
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
            // Only an `I32` can be transferred (`E0039`), so the help
            // applies only to a binding of that type (#366): not to a
            // `Type`, a `TokenSequence`, `Unit`, a function or a memoized
            // factory.
            let transferable = scopes
                .initializer(*binding)
                .and_then(|initializer| db.type_of_now(initializer))
                .is_some_and(|ty| ty == Type::I32);
            if !transferable {
                return Some(diagnostic);
            }
            Some(diagnostic.with_help(format!(
                "transfer its value to runtime with `comptime {name}`"
            )))
        }
        Some(Definition::Param(_))
            if context == Context::CompileTime && !in_compile_time_only(db, id) =>
        {
            let start = scopes
                .compile_time_start(id)
                .and_then(|start| comptime_keyword_span(db, start));
            Some(parameter_at_compile_time(name, span, start, true))
        }
        Some(_) => None,
    }
}

/// The diagnostic for the module-qualified path `path` that names a
/// declaration (`core::same_type`, `digits::Joining`), if that declaration
/// is no value where the path stands: the same `E0008` as for a plain name
/// of it ([`check_name_use`]), for an intrinsic that is not the callee of a
/// call (`callee` is false) and for a precedence group (#526).
///
/// A path that is a type position of its own (the left side of a longer
/// path, or a written type) is no value; the type checks report it.
pub(crate) fn check_path_use(db: &Database, path: ExprId, callee: bool) -> Option<Diagnostic> {
    if let Some(NodeId::TypeExpr(_)) = db.program_now().parent(path) {
        return None;
    }
    let span = node_span(db, path.into());
    match db.body_scopes().qualified_definition(path)? {
        Definition::Intrinsic(intrinsic) if !callee => {
            let written =
                crate::qualified::path_text(db, path).unwrap_or_else(|| intrinsic.to_string());
            Some(intrinsic_as_value(&intrinsic.to_string(), &written, span))
        }
        // The message names the group as written, with its path:
        // ``precedence group `core::Additive` is not a value``.
        Definition::Group(_) => Some(group_as_value(
            &crate::qualified::path_text(db, path).unwrap_or_default(),
            span,
        )),
        Definition::Intrinsic(_)
        | Definition::Function(_)
        | Definition::ExternFunction(_)
        | Definition::BuiltinType(_)
        | Definition::Class(_)
        | Definition::AnonymousSelf(_)
        | Definition::Binding(_)
        | Definition::Param(_) => None,
    }
}

/// The diagnostic `E0008` for the intrinsic `intrinsic`, written as
/// `written` (its name or a path to it) at `span`, which is not called
/// (decision 0015-capability-gate, §5).
fn intrinsic_as_value(intrinsic: &str, written: &str, span: Option<Span>) -> Diagnostic {
    with_primary(
        Diagnostic::error(format!("intrinsic `{intrinsic}` is not a value"))
            .with_code(INTRINSIC_AS_VALUE),
        span,
        "intrinsics can only be called",
    )
    .with_help(format!("call it: `{written}(…)`"))
}

/// The diagnostic `E0005` for the name expression `id` with the text
/// `name` at `span`, which is not declared: with the note for `Self`
/// outside every class (decision 0020-classes-and-type-values, §5), or,
/// for the name of a member of the enclosing class, which a plain name does
/// not find (§4; owner preference 6 on #333), the help to use `Self::` for
/// a static function and the note on fields for a field.
pub(crate) fn unresolved_name(
    db: &Database,
    id: ExprId,
    name: &str,
    span: Option<Span>,
) -> Diagnostic {
    let diagnostic = with_primary(
        Diagnostic::error(format!("cannot find `{name}` in this file")).with_code(UNRESOLVED_NAME),
        span,
        "not declared",
    );
    if name == SELF {
        return diagnostic.with_note(SELF_OUTSIDE_CLASS);
    }
    if let Some(diagnostic) = hidden_hint(db, &diagnostic, id, name) {
        return diagnostic;
    }
    let diagnostic = member_hint(db, diagnostic, id, name);
    crate::imports::with_import_help(db, diagnostic, db.module_of_node(id), name, "a value")
}

/// The `E0005` `diagnostic` for the name expression `id`, the name `name`,
/// in the body of a static function of an anonymous class, with the note
/// that the name is a parameter or binding of the enclosing code, which the
/// body cannot see (decision 0022-factories-and-identity, §4), if it is
/// one. The help to reach the class through `Self` is given only if the
/// hidden name holds a type, where it applies (owner preference 2 on
/// #337).
fn hidden_hint(
    db: &Database,
    diagnostic: &Diagnostic,
    id: ExprId,
    name: &str,
) -> Option<Diagnostic> {
    let scopes = db.body_scopes();
    let Some(crate::scope::Owner::Function(function)) = scopes.owner(id) else {
        return None;
    };
    let ast = db.program_now();
    let (kind, node, ty): (&str, NodeId, Option<Type>) = match scopes.hidden(function, name)? {
        Definition::Param(param) => (
            "a parameter",
            (*param).into(),
            ast.param(*param)
                .map(|param| db.resolve_type_now(param.ty())),
        ),
        Definition::Binding(binding) => (
            "a compile-time binding",
            (*binding).into(),
            scopes
                .initializer(*binding)
                .and_then(|initializer| db.type_of_now(initializer)),
        ),
        Definition::Function(_)
        | Definition::ExternFunction(_)
        | Definition::BuiltinType(_)
        | Definition::Class(_)
        | Definition::Intrinsic(_)
        | Definition::Group(_)
        | Definition::AnonymousSelf(_) => return None,
    };
    let mut current = node;
    let owner = loop {
        if let NodeId::Function(owner) = current {
            break owner;
        }
        current = ast.parent(current)?;
    };
    let owner = db
        .function_name_now(owner)
        .unwrap_or_else(|| "?".to_owned());
    let diagnostic = diagnostic.clone().with_note(format!(
        "`{name}` is {kind} of `{owner}`, which the bodies of its class's static functions \
         cannot see"
    ));
    Some(if ty == Some(Type::Type) {
        diagnostic.with_help("reach the class through `Self`, for example `FieldType(Self, 0)`")
    } else {
        diagnostic
    })
}

/// The `E0005` `diagnostic` for the name expression `id`, the name `name`,
/// with the help or note for a member of the enclosing class with that
/// name, if there is one in the program as it stands, unless the
/// diagnostic already has it (a kept diagnostic is rendered again).
///
/// The help to use `Self::` is given only where the name is called, as a
/// path that is not called is not supported yet; it keeps the call's
/// arguments as `…`. The note on a field names the code that has no object:
/// a static function, a compile-time block or a type position.
pub(crate) fn member_hint(
    db: &Database,
    diagnostic: Diagnostic,
    id: ExprId,
    name: &str,
) -> Diagnostic {
    let scopes = db.body_scopes();
    let Some(owner) = scopes.owner(id) else {
        return diagnostic;
    };
    let Some(class) = scopes.class(owner) else {
        return diagnostic;
    };
    match db.member_now(class, name) {
        Some(MemberId::Function(_)) => {
            let ast = db.program_now();
            let args = if let Some(NodeId::Expr(parent)) = ast.parent(id)
                && let Some(Expr::Call { callee, args }) = ast.expr(parent)
                && *callee == id
            {
                Some(args.is_empty())
            } else {
                None
            };
            let help = match args {
                Some(true) => format!("use `Self::{name}()`"),
                Some(false) => format!("use `Self::{name}(…)`"),
                None => return diagnostic,
            };
            if diagnostic.help().contains(&help) {
                diagnostic
            } else {
                diagnostic.with_help(help)
            }
        }
        Some(MemberId::Field(_)) => {
            let class_name = type_name(db, &Type::Class(class)).unwrap_or_else(|| "?".to_owned());
            let code = match owner {
                crate::scope::Owner::Function(_) => "a static function",
                crate::scope::Owner::Block(_) => "a compile-time block",
                crate::scope::Owner::TypePosition(_) => "a type position",
            };
            let note = format!(
                "`{name}` is a field of `{class_name}`; {code} has no object whose fields it \
                 could read"
            );
            if diagnostic.notes().contains(&note) {
                diagnostic
            } else {
                diagnostic.with_note(note)
            }
        }
        Some(MemberId::ComptimeBlock(_)) | None => diagnostic,
    }
}

/// The diagnostic `E0054` for the parameter `name` at `span` used in a
/// compile-time context that starts at `start` (decision
/// 0017-first-output-slice, §2): in a `comptime` operand, a `comptime let`
/// initializer or the left side of a path (decision
/// 0020-classes-and-type-values, §8).
///
/// The help to pass the value as an argument is given only if `as_value`,
/// for a parameter used as a value: on the left side of a path, a type is
/// expected, and no value passed along makes the path valid (#369).
pub(crate) fn parameter_at_compile_time(
    name: &str,
    span: Option<Span>,
    start: Option<Span>,
    as_value: bool,
) -> Diagnostic {
    let mut diagnostic = with_primary(
        Diagnostic::error(format!("parameter `{name}` cannot be used at compile time"))
            .with_code(PARAMETER_AT_COMPILE_TIME),
        span,
        "a runtime value",
    );
    if let Some(start) = start {
        diagnostic = diagnostic.with_secondary_label(start, "compile-time context starts here");
    }
    let diagnostic = diagnostic.with_note("a parameter has a value only while its function runs");
    if as_value {
        diagnostic.with_help(
            "pass the value as an argument of the function that is called at compile time",
        )
    } else {
        diagnostic
    }
}

/// The span of the keyword `comptime` that starts the node `start`, a
/// `comptime` expression or a `comptime let` statement: the first eight
/// bytes of its span if its source text starts with the keyword, otherwise
/// (for a node without source text, or a path) its whole span.
pub(crate) fn comptime_keyword_span(db: &Database, start: NodeId) -> Option<Span> {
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
    // A keyword in expanded code keeps the tag of its node's span (decision
    // 0034, §11).
    Some(span.with_range(TextRange::new(start, end)))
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

/// The source span of a node, if it has one. A group is its contents
/// (decision 0032-operator-syntax, §11): the span of a parenthesized
/// expression is that of the expression inside, so that a diagnostic about
/// its value labels the contents.
pub(crate) fn node_span(db: &Database, node: NodeId) -> Option<Span> {
    let ast = db.program_now();
    let node = if let NodeId::Expr(expr) = node {
        NodeId::Expr(ast.ungrouped(expr))
    } else {
        node
    };
    ast.provenance(node)?.span()
}

/// The source span of a declared name, if it has one.
const fn ident_span(ident: &Ident) -> Option<Span> {
    ident.provenance().span()
}

/// The name of a function or an extern function, if it has one.
pub(crate) fn callable_name(db: &Database, function: Callable) -> Option<&Ident> {
    db.program_now().decl_name(function.into())
}

/// The source span of the name of a function or an extern function, if it
/// has one.
pub(crate) fn callable_name_span(db: &Database, function: Callable) -> Option<Span> {
    ident_span(callable_name(db, function)?)
}

#[cfg(test)]
mod tests {
    use backseat_ast::lower;
    use backseat_base::SourceMap;
    use backseat_diagnostics::Diagnostics;

    use super::*;

    /// A database whose input is the file `text`, which has no syntax
    /// errors.
    fn database(text: &str) -> Database {
        let mut sources = SourceMap::new();
        let file = sources.add("main.bs", text).unwrap();
        let parse = backseat_syntax::parse(file, text).unwrap();
        assert!(parse.diagnostics().is_empty(), "{:#?}", parse.diagnostics());
        Database::new(text, lower(&parse).unwrap(), Diagnostics::new())
    }

    #[test]
    fn the_unresolved_names_find_their_module_once_per_parent_edge() {
        // `missing(missing(…missing(0)…))`: the module of each unresolved
        // name, which its diagnostic looks up for the import help, is found
        // through the memo of the database, which walks each parent edge at
        // most once, instead of walking all the calls around each name
        // (#429).
        const DEPTH: usize = 100;
        let body = format!("{}0{}", "missing(".repeat(DEPTH), ")".repeat(DEPTH));
        let text = format!("function main() ~> I32 {{ {body} }}");
        let db = database(&text);
        let diagnostics = db.diagnostics().unwrap();
        assert_eq!(diagnostics.len(), DEPTH);
        assert!(
            diagnostics
                .iter()
                .all(|diagnostic| diagnostic.code().unwrap().as_str() == UNRESOLVED_NAME)
        );

        let ast = db.program_now();
        let (_, function) = crate::module::AllModules::all_functions(ast)
            .find(|(_, function)| function.has_body())
            .unwrap();
        let mut call = ast.block(function.body()).unwrap().tail().unwrap();
        let mut callees = Vec::new();
        while let Some(Expr::Call { callee, args }) = ast.expr(call) {
            callees.push(*callee);
            call = *args.iter().next().unwrap();
        }
        assert_eq!(callees.len(), DEPTH);
        let modules = db.module_memo();
        for &callee in &callees {
            assert!(modules.knows(callee));
        }
        // The expressions, the body block, the function, its header and
        // its return type, whose `I32` is found in the prelude of the
        // function's module, after the nodes of `core`'s transformers,
        // which an empty file has as well.
        let empty = database("");
        empty.diagnostics().unwrap();
        let nodes = 2 * DEPTH + 11 + empty.module_memo().steps();
        assert!(
            modules.steps() <= nodes,
            "{} steps for {nodes} nodes",
            modules.steps()
        );
    }
}
