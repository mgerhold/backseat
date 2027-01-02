//! Fixing the types of the fields of declared classes (decision
//! 0021-reflection, §2, §9) and the host's side of the reflection
//! intrinsics `field_count`, `FieldType` and `field_name` (§1).
//!
//! # Fixing a field's type
//!
//! A field's type is determined **once** and recorded in the construction
//! record ([`FieldRecord`]); later analysis reads the record and never
//! determines it again. Construction fixes each written field when its walk
//! reaches it, the host fixes injected fields after inserting them, and a
//! request for a field that is not fixed yet (from `FieldType`) fixes it at
//! the request, after the fields before it in the class's state.
//!
//! Fixing is an entry of the active stack, *fixing the type of field f*
//! ([`Activity::Fix`]): a type position that is a name is resolved in the
//! program as it stands, and one that is a site is evaluated, nested in the
//! fixing. A request for a field whose fixing is on the stack closes a
//! cycle: it is reported once as `E0041` on the type position of the field
//! on the cycle that comes first in source order, and every field on the
//! cycle gets the error type. Fixing is no block's run, so `inject` in it
//! is `E0049`.
//!
//! The record holds the diagnostics of the fixing that lie within the
//! field's type position (`E0006`, `E0007`, a failed evaluation), which the
//! analysis of the constructed program reports, and the other diagnostics
//! of the checks and evaluations that the fixing requested, which are kept
//! (owner preference 2 on #336) and reported after the last block unless
//! the analysis of the constructed program reports them itself.

use backseat_ast::{ClassId, Expr, ExprId, FieldId, MemberId, NodeId, TypeExprId};
use backseat_base::Span;
use backseat_diagnostics::Diagnostic;
use backseat_interpreter::{HostError, Refusal, TokenSequenceHandle, TypeHandle, Value};
use backseat_syntax::{SyntaxKind, TokenOrigin};

use super::{Activity, EvaluationFailure, EvaluationSite, Stop, at_root, evaluate, unit_name};
use crate::construct::FieldRecord;
use crate::database::{Database, type_name};
use crate::intrinsics::{IntrinsicFailure, Rejection};
use crate::resolve::{check_type, node_span, with_primary};
use crate::scheduler::Unit;
use crate::scope::site_expr;
use crate::tokens::{Sequence, SequenceToken};
use crate::tracking::Key;
use crate::ty::Type;
use crate::walk::{ExprWalk, WalkEvent};

/// Code of the diagnostic for a compile-time evaluation that depends on its
/// own result.
const EVALUATION_CYCLE: &str = "E0041";
/// Code of the diagnostic for an exported class that exposes a class that
/// is not exported through a field.
const EXPOSED_CLASS: &str = "E0069";
/// Code of the diagnostic for a field index that is out of range.
pub(crate) const FIELD_INDEX_OUT_OF_RANGE: &str = "E0056";

/// Fixes the type of the field `field` (see the
/// [module documentation](self)) as a root request.
///
/// # Errors
///
/// Returns [`Canceled`](super::Canceled) if an evaluation is canceled; the
/// field is not recorded then.
pub(crate) fn fix_at_root(db: &Database, field: FieldId) -> Result<Type, super::Canceled> {
    at_root(db, None, || fix(db, field))
}

/// The fixed type of the field `field`: its record, or else the type that
/// fixing it now determines (see the [module documentation](self)).
///
/// # Errors
///
/// Returns the [`Stop`] of an evaluation that is canceled or deferred; the
/// field is not recorded then.
pub(super) fn fix(db: &Database, field: FieldId) -> Result<Type, Stop> {
    // A field of another module is a request into it; a failed one gets the
    // error type without fixing the field.
    if !super::request_module_of(db, field.into(), None)? {
        return Ok(Type::Error);
    }
    let construction = db.construction();
    // Without a record, the fixing below records it, and the requester
    // reads the field's key after that event.
    if construction.field_record(field).is_some()
        && let Some(record) = db.field_record(field)
    {
        return Ok(record.ty);
    }
    let state = db.evaluation_state();
    if let Some(index) = state.position(Activity::Fix(field)) {
        close_cycle(db, index);
        // The error type of a fixing in progress depends on the run's
        // context (decision 0027-dependency-tracking-and-invalidation, §6).
        db.tracker().mark_context();
        return Ok(Type::Error);
    }
    let ast = db.program_now();
    let Some(type_expr) = ast.field(field).map(backseat_ast::Field::ty) else {
        return Ok(Type::Error);
    };
    let id = state.push(Activity::Fix(field));
    let result = determine(db, field, type_expr);
    state.pop(id);
    let (ty, diagnostics, kept, unit) = match result {
        Ok(determined) => determined,
        Err(stop) => {
            state.abandon(id);
            construction.forget_cycle(field);
            return Err(stop);
        }
    };
    if construction.scheduler().is_doomed(Unit::Field(field)) {
        // The fixing is on a cycle across modules: the error type, without
        // a diagnostic of its own (decision
        // 0025-modules-imports-and-the-scheduler, §14).
        construction.forget_cycle(field);
        return Ok(record(
            db,
            field,
            Type::Error,
            (Vec::new(), Vec::new(), unit),
        ));
    }
    let (ty, mut diagnostics) = (ty, diagnostics);
    diagnostics.extend(exposure(db, field, type_expr, &ty));
    if let Some(cycle) = construction.forget_cycle(field) {
        diagnostics.extend(cycle);
        return Ok(record(db, field, Type::Error, (diagnostics, kept, unit)));
    }
    Ok(record(db, field, ty, (diagnostics, kept, unit)))
}

/// The diagnostic `E0069` for the field `field` with the type position
/// `type_expr` of the type `ty`, if its class is exported and `ty` is a
/// declared class that is not (decision
/// 0025-modules-imports-and-the-scheduler, §8, owner Q13, R8.3, R9.10). A
/// field of an anonymous class, and a field of an anonymous type, is not
/// checked: an anonymous type has no declaration that could be exported.
fn exposure(db: &Database, field: FieldId, type_expr: TypeExprId, ty: &Type) -> Option<Diagnostic> {
    let ast = db.program_now();
    let Type::Class(hidden) = ty else {
        return None;
    };
    let NodeId::Class(class) = ast.parent(field)? else {
        return None;
    };
    let exported = ast.class(class)?;
    if !exported.is_exported() || ast.class(*hidden)?.is_exported() {
        return None;
    }
    let exported_name = exported.name()?.text();
    let hidden_name = ast.class(*hidden)?.name()?;
    let diagnostic = with_primary(
        Diagnostic::error(format!(
            "exported class `{exported_name}` exposes the class `{}`, which is not exported",
            hidden_name.text()
        ))
        .with_code(EXPOSED_CLASS),
        node_span(db, type_expr.into()),
        "not exported",
    );
    let diagnostic = match hidden_name.provenance().span() {
        Some(span) => diagnostic.with_secondary_label(span, "declared here without `export`"),
        None => diagnostic,
    };
    // An injected class cannot be exported.
    Some(if hidden_name.provenance().injection().is_some() {
        diagnostic
    } else {
        diagnostic.with_help(format!("export `{}`", hidden_name.text()))
    })
}

/// The result of determining a field's type: the type, the diagnostics
/// that belong to the field, the kept diagnostics of what it requested, and
/// the evaluation unit of a site.
type Determined = (
    Type,
    Vec<Diagnostic>,
    Vec<Diagnostic>,
    Option<std::rc::Rc<backseat_ir::Function>>,
);

/// The diagnostics of fixing a field: those within its type position, the
/// kept ones of what the fixing requested, and the evaluation unit of a
/// site.
type Fixing = (
    Vec<Diagnostic>,
    Vec<Diagnostic>,
    Option<std::rc::Rc<backseat_ir::Function>>,
);

/// Records `ty` with the diagnostics `fixing` as the fixed type of `field`
/// and returns it: the event changes the field's key (decision
/// 0027-dependency-tracking-and-invalidation, §4), and the computation
/// that requested the fixing reads the new record.
fn record(db: &Database, field: FieldId, ty: Type, (diagnostics, kept, unit): Fixing) -> Type {
    let construction = db.construction();
    construction.record_field(
        field,
        FieldRecord {
            ty: ty.clone(),
            diagnostics,
            kept,
            unit,
            point: construction.point(),
        },
    );
    db.tracker().change(Key::Field(field));
    db.field_record(field).map_or(ty, |record| record.ty)
}

/// Determines the type of the field `field` with the type position
/// `type_expr`: fixes the fields before it in its class's state first, then
/// resolves the name or evaluates the site.
///
/// # Errors
///
/// Returns the [`Stop`] of an evaluation that is canceled or deferred.
fn determine(db: &Database, field: FieldId, type_expr: TypeExprId) -> Result<Determined, Stop> {
    if let Some(class) = field_class(db, field) {
        for earlier in earlier_fields(db, class, field) {
            fix(db, earlier)?;
        }
    }
    // What the fixing reads is its own: the code it requested, from which
    // its kept diagnostics come (decision
    // 0027-dependency-tracking-and-invalidation, §9).
    let tracker = db.tracker();
    let (resolved, captured) = tracker.capture(|| resolve(db, type_expr));
    let (ty, mut own, unit) = match resolved {
        Ok(resolved) => resolved,
        Err(stop) => {
            tracker.pass_on(captured);
            return Err(stop);
        }
    };
    let read = super::read_results(db, &captured.record, &captured.diagnostics);
    // The requester of the fixing reads what the fixing read, as if it had
    // requested it itself.
    tracker.pass_on(captured);
    let span = node_span(db, type_expr.into());
    let mut kept = Vec::new();
    for diagnostic in read.diagnostics {
        // The failure of the site itself: its primary label lies within the
        // type position, or the type position is its site label.
        let within = span.is_some_and(|span| {
            diagnostic
                .primary_label()
                .is_some_and(|label| contains(span, label.span()))
                || diagnostic
                    .secondary_labels()
                    .iter()
                    .any(|label| label.span() == span)
        });
        if within {
            own.push(diagnostic);
        } else {
            kept.push(diagnostic);
        }
    }
    let mut built = read.functions;
    built.sort_unstable();
    for (function, instance) in built {
        for diagnostic in db.read_check_diagnostics(function, instance) {
            if diagnostic.severity() == backseat_diagnostics::Severity::Error
                && !kept.contains(&diagnostic)
            {
                kept.push(diagnostic);
            }
        }
    }
    Ok((ty, own, kept, unit))
}

/// What [`resolve`] found: the type, the diagnostics of its check and the
/// evaluation unit of a site.
type Resolved = (
    Type,
    Vec<Diagnostic>,
    Option<std::rc::Rc<backseat_ir::Function>>,
);

/// Resolves the name or evaluates the site of the field type position
/// `type_expr`: the type, the diagnostics of its check, and the evaluation
/// unit of a site.
///
/// # Errors
///
/// Returns the [`Stop`] of an evaluation that is canceled or deferred.
fn resolve(db: &Database, type_expr: TypeExprId) -> Result<Resolved, Stop> {
    let ast = db.program_now();
    let mut own = Vec::new();
    let mut unit = None;
    let ty = if site_expr(ast, type_expr).is_some() {
        let site = EvaluationSite::Type(type_expr);
        let memo = evaluate(db, site)?;
        own.extend_from_slice(&db.type_position_checks(type_expr));
        unit = memo.unit;
        match memo.result {
            Ok(Value::Type(handle)) => db.type_for_handle(handle).unwrap_or(Type::Error),
            Ok(_)
            | Err(
                EvaluationFailure::NotPerformed
                | EvaluationFailure::Failed
                | EvaluationFailure::Internal(_),
            ) => Type::Error,
        }
    } else {
        check_type(db, type_expr, &mut own);
        db.resolve_type_name(type_expr)
            .and_then(|(_, definition)| definition?.as_type())
            .unwrap_or(Type::Error)
    };
    Ok((ty, own, unit))
}

/// Whether `outer` contains `inner`.
fn contains(outer: Span, inner: Span) -> bool {
    outer.file() == inner.file() && outer.range().contains_range(inner.range())
}

/// The declared class whose field `field` is.
fn field_class(db: &Database, field: FieldId) -> Option<ClassId> {
    let NodeId::Class(class) = db.program_now().parent(field)? else {
        return None;
    };
    Some(class)
}

/// The fields of the state of the class `class` that come before the field
/// `field` in member order.
fn earlier_fields(db: &Database, class: ClassId, field: FieldId) -> Vec<FieldId> {
    let in_state = db.fields_now(class);
    let Some(node) = db.program_now().class(class) else {
        return Vec::new();
    };
    node.members()
        .iter()
        .take_while(|&&member| member != MemberId::Field(field))
        .filter_map(|&member| match member {
            MemberId::Field(earlier) if in_state.contains(&earlier) => Some(earlier),
            MemberId::Field(_) | MemberId::Function(_) | MemberId::ComptimeBlock(_) => None,
        })
        .collect()
}

/// Records the cycle of fixings that starts at the entry at `index` of the
/// active stack: every field whose fixing is on the stack from there on is
/// on the cycle and gets the error type, and the diagnostic `E0041` is
/// attached to the one first in source order (decision 0021-reflection,
/// §2, "Cycles").
fn close_cycle(db: &Database, index: usize) {
    let mut fields: Vec<FieldId> = db
        .evaluation_state()
        .stack
        .active
        .borrow()
        .get(index..)
        .unwrap_or_default()
        .iter()
        .filter_map(|active| match active.activity {
            Activity::Fix(field) => Some(field),
            Activity::Build(..)
            | Activity::Evaluate(..)
            | Activity::Run(_)
            | Activity::Check(_)
            | Activity::Memo(_)
            | Activity::Expand(_) => None,
        })
        .collect();
    let type_position = |field: FieldId| db.program_now().field(field).map(backseat_ast::Field::ty);
    let start = |field: FieldId| {
        type_position(field)
            .and_then(|type_expr| node_span(db, type_expr.into()))
            .map_or((true, None), |span| (false, Some(span.range().start())))
    };
    let Some(first) = fields
        .iter()
        .enumerate()
        .min_by_key(|&(_, &field)| start(field))
        .map(|(index, _)| index)
    else {
        return;
    };
    fields.rotate_left(first);
    let name = |field: FieldId| {
        db.program_now()
            .field(field)
            .and_then(backseat_ast::Field::name)
            .map_or_else(|| "?".to_owned(), |name| name.text().to_owned())
    };
    let unit = |field: FieldId| {
        type_position(field).map_or_else(
            || "type@?:?".to_owned(),
            |type_expr| unit_name(db, EvaluationSite::Type(type_expr)),
        )
    };
    let mut chain: Vec<String> = fields.iter().map(|&field| unit(field)).collect();
    chain.extend(fields.first().map(|&field| unit(field)));
    let mut labels = Vec::new();
    for (position, &field) in fields.iter().enumerate() {
        let next = fields
            .get(position.saturating_add(1))
            .or_else(|| fields.first());
        let Some(&next) = next else {
            continue;
        };
        let text = if position.saturating_add(1) == fields.len() {
            format!(
                "needs the type of field `{}`, which is still being fixed",
                name(next)
            )
        } else {
            format!("needs the type of field `{}`", name(next))
        };
        let span = type_position(field).and_then(|type_expr| node_span(db, type_expr.into()));
        labels.push((span, text));
    }
    let mut labels = labels.into_iter();
    let Some((span, text)) = labels.next() else {
        return;
    };
    let mut diagnostic = with_primary(
        Diagnostic::error("compile-time evaluation depends on its own result")
            .with_code(EVALUATION_CYCLE),
        span,
        &text,
    );
    for (span, text) in labels {
        if let Some(span) = span {
            diagnostic = diagnostic.with_secondary_label(span, text);
        }
    }
    let diagnostic = diagnostic.with_note(format!("cycle: {}", chain.join(" → ")));
    db.construction().mark_cycle(&fields, diagnostic);
}

/// The fields of the type `ty` in its state (decision 0021-reflection,
/// §10): those of a declared class in member order, none for any other
/// type, and the class if it is one.
fn fields_of(db: &Database, ty: TypeHandle) -> (Option<ClassId>, Vec<FieldId>) {
    match db.type_for_handle(ty) {
        Some(Type::Class(class)) => (Some(class), db.fields_now(class).to_vec()),
        Some(_) | None => (None, Vec::new()),
    }
}

/// Serves `field_count`: the number of fields of the type `ty` introduced
/// so far, `0` for a type that is not a class.
///
/// # Errors
///
/// Returns an internal error if the number does not fit an `I32`.
pub(super) fn field_count(db: &Database, ty: TypeHandle) -> Result<i32, HostError> {
    let (_, fields) = fields_of(db, ty);
    i32::try_from(fields.len())
        .map_err(|_| Refusal::Internal("too many fields for an `I32`".to_owned()).into())
}

/// The field at `index` of the type `ty`, or the rejection `E0056` if the
/// index is out of range (decision 0021-reflection, §2).
///
/// # Errors
///
/// Returns the rejection of an index out of range.
pub(super) fn field_at(
    db: &Database,
    ty: TypeHandle,
    index: i32,
) -> Result<FieldId, IntrinsicFailure> {
    let (class, fields) = fields_of(db, ty);
    if let Some(&field) = usize::try_from(index)
        .ok()
        .and_then(|index| fields.get(index))
    {
        return Ok(field);
    }
    let type_name = db
        .type_for_handle(ty)
        .and_then(|ty| type_name(db, &ty))
        .unwrap_or_else(|| "?".to_owned());
    let pending = class.and_then(|class| db.fields_pending_on_now(class));
    // A class is incomplete until its event's hook runs have finished
    // (decision 0026-initialization-hooks-and-edit-ownership, §6).
    let incomplete = class.is_some_and(|class| {
        db.pending_block_now(class).is_some() || !crate::hooks::is_complete(db, class)
    });
    Err((
        Refusal::Rejected,
        Some(Rejection::FieldIndex {
            index,
            type_name,
            count: fields.len(),
            is_class: class.is_some(),
            incomplete,
            pending: pending.map(|block| crate::construct::block_name(db, block)),
        }),
    ))
}

/// Serves `field_name`: a new token sequence with the name of the field
/// `field` as its one identifier token, without a span (decision
/// 0021-reflection, §1, §7).
///
/// # Errors
///
/// Returns an internal error if the field has no name or all handles are in
/// use.
pub(super) fn field_name(db: &Database, field: FieldId) -> Result<TokenSequenceHandle, HostError> {
    let name = db
        .program_now()
        .field(field)
        .and_then(backseat_ast::Field::name)
        .ok_or_else(|| HostError::from(Refusal::Internal("the field has no name".to_owned())))?;
    let token = SequenceToken::new(SyntaxKind::Ident, name.text(), TokenOrigin::without_span());
    db.created_sequences()
        .add(Sequence {
            tokens: vec![token].into(),
            end: None,
        })
        .ok_or_else(|| Refusal::Internal("all token-sequence handles are in use".to_owned()).into())
}

/// The span of the index argument of the call at `call`, the primary label
/// of `E0056`, or `None` if the program has no such call.
pub(crate) fn index_argument(db: &Database, call: Span) -> Option<Span> {
    let ast = db.program_now();
    let scopes = db.body_scopes();
    let found = scopes.all_roots().find_map(|root| {
        ExprWalk::new(ast, root).find_map(|event| {
            let WalkEvent::Enter(id) = event else {
                return None;
            };
            if node_span(db, id.into()) != Some(call) {
                return None;
            }
            let Some(Expr::Call { args, .. }) = ast.expr(id) else {
                return None;
            };
            args.as_slice().get(1).copied()
        })
    });
    found.and_then(|argument: ExprId| node_span(db, argument.into()))
}

/// The diagnostic `E0056` without labels for the rejection `rejection` of a
/// field index out of range: the message and notes of decision
/// 0021-reflection, §2 (owner preference 3 on #336).
pub(crate) fn out_of_range(rejection: &Rejection) -> Option<Diagnostic> {
    let Rejection::FieldIndex {
        index,
        type_name,
        count,
        is_class,
        incomplete,
        pending,
    } = rejection
    else {
        return None;
    };
    let fields = match count {
        0 => "has no fields".to_owned(),
        1 => "has 1 field".to_owned(),
        _ => format!("has {count} fields"),
    };
    let so_far = if *incomplete { " so far" } else { "" };
    let mut diagnostic = Diagnostic::error(format!(
        "field index {index} is out of range for `{type_name}`, which {fields}{so_far}"
    ))
    .with_code(FIELD_INDEX_OUT_OF_RANGE);
    if !is_class {
        diagnostic = diagnostic.with_note("only classes have fields");
    }
    if let Some(block) = pending {
        diagnostic = diagnostic.with_note(format!(
            "a class is built in source order; fields written after `{block}` are not \
             introduced yet"
        ));
    }
    Some(diagnostic)
}

/// The error of the interpreter for a request whose fixing stopped with
/// `stop`, which the host records.
pub(super) const fn stop_error(stop: &Stop) -> HostError {
    match stop {
        Stop::Canceled => HostError::Canceled,
        Stop::Deferred(_) => HostError::Abandoned,
    }
}
