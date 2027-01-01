//! The per-call phase of dependent paths (decision
//! 0029-parameter-dependent-paths, §4–§10): check points, the lookup of a
//! static function for a path call, and the diagnostics of the checks and
//! lookups that fail when a compile-time-only function runs.
//!
//! # Check points
//!
//! Type checking gives a value known per call the type
//! [`Type::PerCall`] and compares nothing where a
//! static check would compare it with an expected type or form (decision
//! 0029, §4, §5). BIR construction lowers each such use to a
//! [`Check`](backseat_ir::StatementKind::Check) before the use, with a
//! [`CheckPoint`] that names the use site ([`CheckSite`]): an argument of a
//! function, a static function, an intrinsic or a memoized factory (`E0012`,
//! a type mismatch), the tail of a body against its return type (`E0012`), a
//! member type position of an anonymous class or the left side of a chain
//! (`E0007`, a value where a type was expected), or a splice (`E0057`, a
//! value that cannot be spliced). The numbers are given on first use by a
//! table of the input revision ([`CheckPoints`]), so that the BIR of a
//! function names the same check points whenever it is built.
//!
//! # Lookups
//!
//! A dependent path call is lowered to a
//! [`PathCall`](backseat_ir::TerminatorKind::PathCall), whose static function
//! the host looks up each time it runs (decision 0029, §6, §7): in a
//! declared class as it stands, "so far" while the class is incomplete; in
//! a created type only when it is complete; never in a built-in type. The
//! host records each lookup it served ([`Lookups`]), so that the
//! diagnostic of a later failure can name the type that the left side
//! denoted in this call.
//!
//! # Diagnostics
//!
//! A failed check, a wrong argument count or type at a path call and a
//! lookup that finds no static function are reported once per failing
//! evaluation with the code and message of the static check (decision
//! 0029, §9): the primary label at the use site, a secondary label naming
//! what was found (``T::size()` returns `I32` here (`T` is `Point`)``, or
//! `` `T` is `Plain` here `` on the left side), then the call-stack labels
//! and the site, block or hook labels that every failed evaluation gets.

use std::cell::RefCell;
use std::collections::HashMap;

use backseat_ast::{ClassId, Expr, ExprId, FieldId, MemberId, NodeId, TypeExpr, TypeExprId};
use backseat_base::Span;
use backseat_diagnostics::Diagnostic;
use backseat_interpreter::{EvaluationError, EvaluationErrorKind, TypeHandle};
use backseat_ir::{CheckPoint, FuncId};

use crate::database::{Database, Definition, type_name};
use crate::path::dependent_callee;
use crate::resolve::{node_span, with_primary};
use crate::ty::{Callable, Type};
use crate::typeck::{describe, intrinsic_callee};

/// Code of the diagnostic for a type position whose value is not a type.
const NOT_A_TYPE: &str = "E0007";
/// Code of the diagnostic for an argument or tail of the wrong type.
const MISMATCHED_TYPES: &str = "E0012";
/// Code of the diagnostic for a path that names no static function.
const NO_STATIC_FUNCTION: &str = "E0059";

/// The use site of a check point (decision 0029-parameter-dependent-paths,
/// §5): where the static check would compare a value known per call with
/// an expected type or form, and put its primary label.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(crate) enum CheckSite {
    /// An argument of a call of a function, a static function, an intrinsic
    /// or a memoized factory, against its parameter's type (`E0012`).
    Argument(ExprId),
    /// The tail of a function body, against the return type (`E0012`).
    Tail(ExprId),
    /// A member type position of an anonymous class, a field type or a
    /// header type of a static function, which must be a `Type` (`E0007`).
    TypePosition(TypeExprId),
    /// The left side of a chain, which must be a `Type` (`E0007`).
    Left(TypeExprId),
    /// The expression of a splice `$(…)`, which must be spliceable
    /// (`E0057`).
    Splice(ExprId),
}

/// The check points of the input revision, numbered on first use (see the
/// [module documentation](self#check-points)). Like the type table, the
/// table only grows.
#[derive(Default, Debug)]
pub(crate) struct CheckPoints {
    /// The use site of each check point, by its number.
    sites: RefCell<Vec<CheckSite>>,
    /// The number of each use site that has one.
    numbers: RefCell<HashMap<CheckSite, CheckPoint>>,
}

impl CheckPoints {
    /// The check point of the use site `site`, numbered now if it has no
    /// number yet; `None` if the numbers are used up.
    pub(crate) fn point(&self, site: CheckSite) -> Option<CheckPoint> {
        if let Some(&point) = self.numbers.borrow().get(&site) {
            return Some(point);
        }
        let mut sites = self.sites.borrow_mut();
        let point = CheckPoint::new(u32::try_from(sites.len()).ok()?);
        sites.push(site);
        self.numbers.borrow_mut().insert(site, point);
        Some(point)
    }

    /// The use site of the check point `point`, if it has one.
    pub(crate) fn site(&self, point: CheckPoint) -> Option<CheckSite> {
        let index = usize::try_from(point.index()).ok()?;
        self.sites.borrow().get(index).copied()
    }
}

/// The lookups that a host served to one run, in order: the span of the
/// name after `::` and the type that the left side denoted (see the
/// [module documentation](self#lookups)).
#[derive(Default, Debug)]
pub(crate) struct Lookups {
    /// The lookups, oldest first.
    served: RefCell<Vec<(Option<Span>, TypeHandle)>>,
}

impl Lookups {
    /// Records that the path whose name has the span `name_span` looked up
    /// a static function in the type `ty`.
    pub(crate) fn record(&self, name_span: Option<Span>, ty: TypeHandle) {
        self.served.borrow_mut().push((name_span, ty));
    }

    /// The type of the latest lookup of the path whose name has the span
    /// `name_span`.
    fn latest(&self, name_span: Option<Span>) -> Option<TypeHandle> {
        self.served
            .borrow()
            .iter()
            .rev()
            .find(|(span, _)| *span == name_span)
            .map(|&(_, ty)| ty)
    }
}

/// The diagnostic of a failure of the per-call phase, without the
/// call-stack and site labels, which the run that failed adds.
#[derive(Clone, PartialEq, Eq, Debug)]
pub(crate) struct PerCallFailure {
    /// The diagnostic with its primary label and the label naming what was
    /// found.
    pub(crate) diagnostic: Diagnostic,
    /// Whether the innermost entry of the error's stack is a callee that
    /// was never entered (a wrong argument count or type at a path call),
    /// which gets no call-stack label.
    pub(crate) skip_callee: bool,
}

/// The class that a lookup looked in, with where the lookup happened, for
/// the hints of decision 0021-reflection, §14 on a per-call `E0059` (owner
/// D5): the number of blocks that had finished, and the unit that needed
/// it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct LookedIn {
    /// The declared class.
    pub(crate) class: ClassId,
    /// The number of blocks that had finished when the lookup ran.
    pub(crate) point: usize,
    /// The unit that the analysis worked for, if any.
    pub(crate) unit: Option<crate::scheduler::Unit>,
}

/// The classes that the per-call `E0059`s of the input revision looked in,
/// by the span of their primary label and their message (see
/// [`LookedIn`]). Like the memo tables, they belong to the input revision.
#[derive(Default, Debug)]
pub(crate) struct LookedInClasses {
    /// The class of each diagnostic.
    classes: RefCell<HashMap<(Span, String), LookedIn>>,
}

impl LookedInClasses {
    /// Records that the per-call `diagnostic` looked in `looked_in`.
    fn record(&self, diagnostic: &Diagnostic, looked_in: LookedIn) {
        if let Some(label) = diagnostic.primary_label() {
            self.classes
                .borrow_mut()
                .insert((label.span(), diagnostic.message().to_owned()), looked_in);
        }
    }

    /// The class that the per-call `diagnostic` looked in, if it is one.
    pub(crate) fn get(&self, diagnostic: &Diagnostic) -> Option<LookedIn> {
        let label = diagnostic.primary_label()?;
        self.classes
            .borrow()
            .get(&(label.span(), diagnostic.message().to_owned()))
            .copied()
    }
}

/// What a lookup of the static function `name` found in a type.
pub(crate) enum Found {
    /// The static function with this ID.
    Function(FuncId),
    /// None: the diagnostic `E0059` (see [`no_static_function`]).
    Missing(Box<PerCallFailure>),
    /// The type is no known type, or its creation failed: an error of the
    /// analysis, not of the program.
    Unknown,
}

/// Looks up the static function `name` in the type `ty` for the path call
/// whose name has the span `name_span` (decision
/// 0029-parameter-dependent-paths, §6): a declared class as it stands, a
/// created type only when it is complete, no built-in type. The request
/// into the module of a declared class is the caller's.
pub(crate) fn look_up(db: &Database, ty: TypeHandle, name: &str, name_span: Option<Span>) -> Found {
    let Some(looked_in) = db.type_for_handle(ty) else {
        return Found::Unknown;
    };
    let missing = |note: Option<String>, so_far: bool| {
        Found::Missing(Box::new(no_static_function(
            db,
            (&looked_in, name, name_span),
            note,
            so_far,
        )))
    };
    match looked_in {
        // The class as it stands: its written members up to its first
        // unfinished block and the committed injections (decision
        // 0021-reflection, §10); the reads record the member slot.
        Type::Class(class) => {
            if let Some(function) = db.static_function_now(class, name) {
                return db
                    .program_table()
                    .as_ref()
                    .ok()
                    .and_then(|table| table.func_id(function).ok())
                    .map_or(Found::Unknown, Found::Function);
            }
            let note = match db.member_now(class, name) {
                Some(MemberId::Field(_)) => Some(field_note(db, &looked_in, name, name_span)),
                Some(MemberId::Function(_) | MemberId::ComptimeBlock(_)) | None => None,
            };
            // Only the "so far" wording reads the completeness key.
            let so_far = !crate::hooks::is_complete(db, class);
            let found = missing(note, so_far);
            if let Found::Missing(failure) = &found {
                db.looked_in_classes().record(
                    &failure.diagnostic,
                    LookedIn {
                        class,
                        point: db.construction().point(),
                        unit: db.evaluation_state().current_unit(),
                    },
                );
            }
            found
        }
        // A created type only when it is complete (decision
        // 0022-factories-and-identity, §3, §6).
        Type::Anonymous(handle) => {
            let Some(created) = db.creations().get(handle) else {
                return Found::Unknown;
            };
            match created.state {
                crate::created::State::Complete if !created.is_being_created() => {}
                crate::created::State::Complete | crate::created::State::BeingCreated => {
                    let printed = type_name(db, &looked_in).unwrap_or_else(|| "?".to_owned());
                    return missing(
                        Some(format!(
                            "class `{printed}` is still being created; its static functions \
                             can be called once it is complete"
                        )),
                        false,
                    );
                }
                crate::created::State::Failed => return Found::Unknown,
            }
            if let Some(function) = crate::path::created_static_function(db, handle, name) {
                return db
                    .created_func_id(function, handle)
                    .map_or(Found::Unknown, Found::Function);
            }
            let is_field = created
                .members
                .fields
                .iter()
                .any(|&(field, _)| field_name(db, field).as_deref() == Some(name));
            missing(
                is_field.then(|| field_note(db, &looked_in, name, name_span)),
                false,
            )
        }
        Type::I32
        | Type::Unit
        | Type::TokenSequence
        | Type::Type
        | Type::Function(_)
        | Type::ExternFunction(_)
        | Type::CreatedFunction(..)
        | Type::Memoized(_)
        | Type::PerCall
        | Type::Error => missing(Some("only classes have static functions".to_owned()), false),
    }
}

/// The name of the type `ty` that a lookup at `span` looked in: a declared
/// class of another module than the module of `span` by its path
/// (`shapes::Point`), whichever file holds the diagnostic's primary label
/// (decision 0029-parameter-dependent-paths, §7); otherwise as
/// [`type_name`] prints it.
fn printed_at(db: &Database, ty: &Type, span: Option<Span>) -> String {
    if let Type::Class(class) = ty {
        let ast = db.program_now();
        let decl = backseat_ast::DeclId::Class(*class);
        let module = ast.module_of(decl);
        let path = module
            .filter(|&module| span.and_then(|span| db.module_of_file(span.file())) != Some(module))
            .and_then(|module| ast.module_path(module))
            .filter(|path| !path.segments().is_empty());
        if let (Some(path), Some(name)) = (path, ast.decl_name(decl)) {
            return format!("{}::{}", path.segments().join("::"), name.text());
        }
    }
    type_name(db, ty).unwrap_or_else(|| "?".to_owned())
}

/// The name of the field `field`, if it has one.
fn field_name(db: &Database, field: FieldId) -> Option<String> {
    db.program_now()
        .field(field)
        .and_then(backseat_ast::Field::name)
        .map(|name| name.text().to_owned())
}

/// The note of `E0059` for the name `name` of a field of `ty`.
fn field_note(db: &Database, ty: &Type, name: &str, span: Option<Span>) -> String {
    let printed = printed_at(db, ty, span);
    format!("`{name}` is a field of `{printed}`, not a static function")
}

/// The diagnostic `E0059` for the lookup of `name`, whose span is
/// `name_span`, in the type `looked_in` (decision
/// 0029-parameter-dependent-paths, §6, §9): the message of the static check
/// (``no static function `Make` in class `Plain` ``, with "so far" while
/// the class is incomplete, or ``type `I32` has no static functions``), the
/// primary label on the name, `` `T` is `Plain` here `` on the left side,
/// and the note `note`.
fn no_static_function(
    db: &Database,
    (looked_in, name, name_span): (&Type, &str, Option<Span>),
    note: Option<String>,
    so_far: bool,
) -> PerCallFailure {
    let printed = printed_at(db, looked_in, name_span);
    let message = if looked_in.is_class() {
        let so_far = if so_far { " so far" } else { "" };
        format!("no static function `{name}` in class `{printed}`{so_far}")
    } else {
        format!("type `{printed}` has no static functions")
    };
    let mut diagnostic = with_primary(
        Diagnostic::error(message).with_code(NO_STATIC_FUNCTION),
        name_span,
        &format!("not a static function of `{printed}`"),
    );
    if let Some(left) = name_span.and_then(|span| path_with_name(db, span)) {
        diagnostic = with_left_label(db, diagnostic, left, &printed);
    }
    if let Some(note) = note {
        diagnostic = diagnostic.with_note(note);
    }
    PerCallFailure {
        diagnostic,
        skip_callee: false,
    }
}

/// `diagnostic` with the label `` `T` is `Plain` here `` on the left side
/// of the dependent path `path`, whose left side denotes the type printed
/// `printed` in this call.
fn with_left_label(
    db: &Database,
    diagnostic: Diagnostic,
    path: ExprId,
    printed: &str,
) -> Diagnostic {
    let Some(Expr::Path { left, .. }) = db.program_now().expr(path) else {
        return diagnostic;
    };
    let Some(span) = node_span(db, (*left).into()) else {
        return diagnostic;
    };
    let text = db.source_text_of(span).unwrap_or("…");
    diagnostic.with_secondary_label(span, format!("`{text}` is `{printed}` here"))
}

/// The dependent path whose name after `::` has the span `name_span`.
fn path_with_name(db: &Database, name_span: Span) -> Option<ExprId> {
    let ast = db.program_now();
    db.body_scopes()
        .lefts()
        .find_map(|(_, left)| match ast.expr(left.path) {
            Some(Expr::Path {
                name: Some(name), ..
            }) if name.provenance().span() == Some(name_span) => Some(left.path),
            _ => None,
        })
}

/// The call of a dependent path whose span is `call_span`, with the path.
fn path_call_at(db: &Database, call_span: Span) -> Option<(ExprId, ExprId)> {
    let ast = db.program_now();
    db.body_scopes().lefts().find_map(|(_, left)| {
        let Some(NodeId::Expr(call)) = ast.parent(left.path) else {
            return None;
        };
        let is_call =
            matches!(ast.expr(call), Some(Expr::Call { callee, .. }) if *callee == left.path);
        (is_call && node_span(db, call.into()) == Some(call_span)).then_some((call, left.path))
    })
}

/// The per-call diagnostic of the program error `error` of a check or a
/// path call (decision 0029-parameter-dependent-paths, §9), with the
/// lookups `lookups` of the failed run: `E0012`, `E0007` or `E0057` for a
/// failed check, `E0010` or `E0012` for the arguments of a path call. `None`
/// for any other error, or if the check point or the path call is unknown.
pub(crate) fn program_error(
    db: &Database,
    error: &EvaluationError,
    lookups: &Lookups,
) -> Option<PerCallFailure> {
    match &error.kind {
        EvaluationErrorKind::Mismatch {
            check,
            expected,
            found,
        } => {
            let site = db.check_points().site(*check)?;
            let diagnostic = mismatch(db, site, *expected, *found)?;
            let diagnostic = match origin(db, site) {
                Some(call) => with_found_label(db, diagnostic, call, *found, lookups),
                None => diagnostic,
            };
            Some(PerCallFailure {
                diagnostic,
                skip_callee: false,
            })
        }
        EvaluationErrorKind::PathCallArgumentCount { expected, .. } => {
            let (callee, call, path) = failing_path_call(db, error)?;
            let Some(Expr::Call { args, .. }) = db.program_now().expr(call) else {
                return None;
            };
            let mut diagnostic = crate::typeck::wrong_argument_count(
                &describe(db, &Type::from(callee)),
                *expected,
                args,
            );
            if let Some(span) = crate::resolve::callable_name_span(db, callee) {
                diagnostic = diagnostic.with_secondary_label(span, "function defined here");
            }
            Some(PerCallFailure {
                diagnostic: with_looked_up(db, diagnostic, path, lookups),
                skip_callee: true,
            })
        }
        EvaluationErrorKind::PathCallArgumentType {
            index,
            expected,
            found,
        } => {
            let (callee, call, path) = failing_path_call(db, error)?;
            let Some(Expr::Call { args, .. }) = db.program_now().expr(call) else {
                return None;
            };
            let arg = *args.as_slice().get(*index)?;
            let expected = describe_ir(db, *expected);
            let mut diagnostic = with_primary(
                Diagnostic::error(format!(
                    "mismatched types: expected {expected}, found {}",
                    describe_ir(db, *found)
                ))
                .with_code(MISMATCHED_TYPES),
                node_span(db, arg.into()),
                &format!("expected {expected}"),
            );
            if let Some(span) = crate::typeck::param_type_exprs(db, callee)
                .get(*index)
                .and_then(|&ty| node_span(db, ty.into()))
            {
                diagnostic = diagnostic.with_secondary_label(span, "parameter declared here");
            }
            Some(PerCallFailure {
                diagnostic: with_looked_up(db, diagnostic, path, lookups),
                skip_callee: true,
            })
        }
        EvaluationErrorKind::Host(_)
        | EvaluationErrorKind::StepBudgetExhausted { .. }
        | EvaluationErrorKind::CallDepthExceeded { .. }
        | EvaluationErrorKind::ArithmeticOverflow { .. }
        | EvaluationErrorKind::Internal(_) => None,
    }
}

/// The callee, the call and the dependent path of a path call whose
/// arguments did not match: the innermost entry of `error`'s stack is the
/// callee, with the span of the path call.
fn failing_path_call(db: &Database, error: &EvaluationError) -> Option<(Callable, ExprId, ExprId)> {
    let frame = error.stack.first()?;
    let callee = db.callable_of_now(frame.function?)?;
    let (call, path) = path_call_at(db, frame.call_span?)?;
    Some((callee, call, path))
}

/// `diagnostic` with the label `` `T` is `Point` here `` on the left side
/// of the dependent path `path`, if the run looked it up.
fn with_looked_up(
    db: &Database,
    diagnostic: Diagnostic,
    path: ExprId,
    lookups: &Lookups,
) -> Diagnostic {
    let span = name_span_of(db, path);
    let printed = span
        .and_then(|span| lookups.latest(Some(span)))
        .and_then(|ty| db.type_for_handle(ty))
        .map(|ty| printed_at(db, &ty, span));
    match printed {
        Some(printed) => with_left_label(db, diagnostic, path, &printed),
        None => diagnostic,
    }
}

/// The span of the name after `::` of the path `path`.
fn name_span_of(db: &Database, path: ExprId) -> Option<Span> {
    match db.program_now().expr(path) {
        Some(Expr::Path {
            name: Some(name), ..
        }) => name.provenance().span(),
        _ => None,
    }
}

/// The diagnostic of the failed check at `site`, which expected `expected`
/// and found a value of type `found`, as the static check gives it.
fn mismatch(
    db: &Database,
    site: CheckSite,
    expected: backseat_ir::Type,
    found: backseat_ir::Type,
) -> Option<Diagnostic> {
    let found_text = describe_ir(db, found);
    Some(match site {
        CheckSite::Argument(arg) => {
            argument_mismatch(db, arg, &describe_ir(db, expected), &found_text)?
        }
        CheckSite::Tail(tail) => {
            let expected = describe_ir(db, expected);
            let diagnostic = with_primary(
                Diagnostic::error(format!(
                    "mismatched types: expected {expected}, found {found_text}"
                ))
                .with_code(MISMATCHED_TYPES),
                node_span(db, tail.into()),
                &format!("expected {expected}, found {found_text}"),
            );
            let return_type = db
                .expr_function(tail)
                .and_then(|function| db.program_now().function(function))
                .and_then(|function| node_span(db, function.return_type().into()));
            match return_type {
                Some(span) => diagnostic.with_secondary_label(span, "return type declared here"),
                None => diagnostic,
            }
        }
        CheckSite::TypePosition(type_expr) | CheckSite::Left(type_expr) => {
            let found = found_value_ir(db, found);
            with_primary(
                Diagnostic::error(format!("expected a type, found {found}")).with_code(NOT_A_TYPE),
                node_span(db, type_expr.into()),
                "expected a type",
            )
        }
        CheckSite::Splice(expr) => {
            let message = match found {
                backseat_ir::Type::Function(_) => {
                    format!("the {found_text} cannot be spliced into a token sequence")
                }
                backseat_ir::Type::I32
                | backseat_ir::Type::Unit
                | backseat_ir::Type::TokenSequence
                | backseat_ir::Type::Type
                | backseat_ir::Type::Memoized(_)
                | backseat_ir::Type::PerCall
                | backseat_ir::Type::Spliceable => {
                    format!("a value of type {found_text} cannot be spliced into a token sequence")
                }
            };
            with_primary(
                Diagnostic::error(message).with_code(crate::intrinsics::CANNOT_BE_SPLICED),
                splice_span(db, expr),
                "cannot be spliced",
            )
            .with_note("only `I32`, `TokenSequence` and named types can be spliced")
        }
    })
}

/// The diagnostic `E0012` for the argument `arg`, which expected
/// `expected` and found `found`, as the static check of its call gives it:
/// with the label on the parameter of a function, or the note on the
/// parameter of an intrinsic.
fn argument_mismatch(
    db: &Database,
    arg: ExprId,
    expected: &str,
    found: &str,
) -> Option<Diagnostic> {
    let ast = db.program_now();
    let Some(NodeId::Expr(call)) = ast.parent(arg) else {
        return None;
    };
    let Some(Expr::Call { callee, args }) = ast.expr(call) else {
        return None;
    };
    let index = args.iter().position(|&known| known == arg)?;
    let diagnostic = with_primary(
        Diagnostic::error(format!(
            "mismatched types: expected {expected}, found {found}"
        ))
        .with_code(MISMATCHED_TYPES),
        node_span(db, arg.into()),
        &format!("expected {expected}"),
    );
    if let Some(intrinsic) = intrinsic_callee(db, *callee) {
        return Some(
            diagnostic.with_note(crate::typeck::intrinsic_parameter_note(
                db, call, intrinsic, expected,
            )),
        );
    }
    let function = db.type_of_now(*callee).and_then(|ty| ty.called());
    Some(
        match function
            .and_then(|function| {
                crate::typeck::param_type_exprs(db, function)
                    .get(index)
                    .copied()
            })
            .and_then(|ty| node_span(db, ty.into()))
        {
            Some(span) => diagnostic.with_secondary_label(span, "parameter declared here"),
            None => diagnostic,
        },
    )
}

/// The span of the splice `$(…)` whose expression is `expr`, or that of
/// the expression.
fn splice_span(db: &Database, expr: ExprId) -> Option<Span> {
    let ast = db.program_now();
    if let Some(NodeId::Expr(literal)) = ast.parent(expr)
        && let Some(Expr::TokenSequence(tokens)) = ast.expr(literal)
        && let Some(splice) = tokens.splices().iter().find(|splice| splice.expr() == expr)
        && let Some(span) = splice.provenance().span()
    {
        return Some(span);
    }
    node_span(db, expr.into())
}

/// The dependent path call whose value the check at `site` checks: the
/// checked expression, through the forms that pass a value known per call
/// on unchecked (a `comptime` operand, an `unsafe` tail, a binding).
fn origin(db: &Database, site: CheckSite) -> Option<ExprId> {
    let start = match site {
        CheckSite::Argument(expr) | CheckSite::Tail(expr) | CheckSite::Splice(expr) => expr,
        CheckSite::TypePosition(type_expr) | CheckSite::Left(type_expr) => {
            match db.program_now().type_expr(type_expr)? {
                TypeExpr::Expr(expr) => *expr,
                TypeExpr::Name(_) => match db.resolve_type_name(type_expr)?.1? {
                    Definition::Binding(binding) => db.body_scopes().initializer(binding)?,
                    Definition::Function(_)
                    | Definition::ExternFunction(_)
                    | Definition::BuiltinType(_)
                    | Definition::Class(_)
                    | Definition::Param(_)
                    | Definition::Intrinsic(_)
                    | Definition::Group(_)
                    | Definition::AnonymousSelf(_) => return None,
                },
                TypeExpr::Error => return None,
            }
        }
    };
    origin_call(db, start)
}

/// The dependent path call that the value of `expr` comes from (see
/// [`origin`]).
pub(crate) fn origin_call(db: &Database, mut expr: ExprId) -> Option<ExprId> {
    let ast = db.program_now();
    // Each step goes to an earlier binding or into the expression, so the
    // walk ends; the bound guards against an inconsistent AST.
    for _ in 0..1024 {
        expr = match ast.expr(expr)? {
            Expr::Call { callee, .. } => {
                return dependent_callee(db, *callee).is_some().then_some(expr);
            }
            Expr::Comptime { operand } | Expr::Group { inner: operand } => *operand,
            // An operator use is its expansion (decision 0034, §4).
            Expr::Operator { .. } => ast.expansion(expr)?,
            Expr::Unsafe { body } => ast.block(*body)?.tail()?,
            Expr::Name(_) => match db.resolve_name_now(expr)? {
                Definition::Binding(binding) => db.body_scopes().initializer(binding)?,
                Definition::Function(_)
                | Definition::ExternFunction(_)
                | Definition::BuiltinType(_)
                | Definition::Class(_)
                | Definition::Param(_)
                | Definition::Intrinsic(_)
                | Definition::Group(_)
                | Definition::AnonymousSelf(_) => return None,
            },
            Expr::IntLiteral(_)
            | Expr::Unit
            | Expr::TokenSequence(_)
            | Expr::Path { .. }
            | Expr::Class(_)
            | Expr::Error => return None,
        };
    }
    None
}

/// `diagnostic` with the label naming what the dependent path call `call`
/// returned in this call: ``T::size()` returns `I32` here (`T` is
/// `Point`)`` (decision 0029-parameter-dependent-paths, §9).
fn with_found_label(
    db: &Database,
    diagnostic: Diagnostic,
    call: ExprId,
    found: backseat_ir::Type,
    lookups: &Lookups,
) -> Diagnostic {
    let ast = db.program_now();
    let Some(Expr::Call { callee, .. }) = ast.expr(call) else {
        return diagnostic;
    };
    let Some((left, name)) = dependent_callee(db, *callee) else {
        return diagnostic;
    };
    let (Some(span), Some(left_span)) = (node_span(db, call.into()), node_span(db, left.into()))
    else {
        return diagnostic;
    };
    let left_text = db.source_text_of(left_span).unwrap_or("…");
    let mut text = format!(
        "`{left_text}::{}()` returns {} here",
        name.text(),
        describe_ir(db, found)
    );
    if let Some(printed) = lookups
        .latest(name.provenance().span())
        .and_then(|ty| db.type_for_handle(ty))
        .map(|ty| printed_at(db, &ty, Some(span)))
    {
        text = format!("{text} (`{left_text}` is `{printed}`)");
    }
    diagnostic.with_secondary_label(span, text)
}

/// The semantic type of the BIR type `ty` of a value or an expected type,
/// or `None` for the types of values known per call.
fn semantic(db: &Database, ty: backseat_ir::Type) -> Option<Type> {
    Some(match ty {
        backseat_ir::Type::I32 => Type::I32,
        backseat_ir::Type::Unit => Type::Unit,
        backseat_ir::Type::TokenSequence => Type::TokenSequence,
        backseat_ir::Type::Type => Type::Type,
        backseat_ir::Type::Function(id) => Type::from(db.callable_of_now(id)?),
        backseat_ir::Type::Memoized(id) => Type::Memoized(db.function_of_now(id)?),
        backseat_ir::Type::PerCall | backseat_ir::Type::Spliceable => return None,
    })
}

/// Describes the BIR type `ty` as [`describe`] describes its semantic type.
fn describe_ir(db: &Database, ty: backseat_ir::Type) -> String {
    semantic(db, ty).map_or_else(|| format!("`{ty}`"), |ty| describe(db, &ty))
}

/// What a value of the BIR type `ty` is called in `E0007` (see
/// [`crate::path::found_value`]).
fn found_value_ir(db: &Database, ty: backseat_ir::Type) -> String {
    semantic(db, ty).map_or_else(
        || format!("a value of type `{ty}`"),
        |ty| crate::path::found_value(db, &ty),
    )
}
