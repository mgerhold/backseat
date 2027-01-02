//! Hooks of the event "class complete" (decision
//! 0026-initialization-hooks-and-edit-ownership, §3–§13): registrations in
//! module-level blocks, the event, hook runs, their reports, and the checks
//! of the constructed program that concern hooks.
//!
//! # Registrations
//!
//! A registration `on_class_complete(handler)` is valid only as a statement
//! written directly in an `init` (see [`crate::initialization`]) or in a
//! module-level compile-time block, also as the tail (§3). Anywhere else,
//! type checking reports `E0073` ([`check_call`]). In a module-level block,
//! the argument gets the checks of an initialization's when the block's
//! body is checked (`E0010`, `E0005`, `E0023`, `E0074` for the kind), and
//! the block's run serves the registration through the host
//! ([`register`]): the host records it in the block's transaction, so that
//! it is dropped when the block fails or is canceled; the same handler
//! registered again in the module (by the initialization, a committed block
//! or the running block) is refused, `E0004`, and the block fails and rolls
//! back. When the block commits, its registrations are appended to its
//! module's hook table, in the order of its statements.
//!
//! # The event and hook runs
//!
//! A declared class raises its event when the walk has passed its last
//! member ([`crate::construct::Step::Complete`]); a class that a
//! module-level block injects raises it when that block commits, in
//! injection order (§6). Anonymous classes raise none. At the event, each
//! registration of the module's hook table at that moment, in order, runs
//! once for the class ([`complete`]): the unit `<class>::hook@L:C`, a
//! zero-parameter function that calls the handler with the class's type
//! value (§7, §9). Each run
//!
//! 1. checks its handler: the signature of a handler of another module is a
//!    request into it, which constructs it first, nested; a handler whose
//!    signature is not `(T: Type) ~> Unit` or has errors is **not
//!    performed**, without a diagnostic of its own (§4);
//! 2. runs in its own transaction of the class's module, with fresh
//!    budgets, as one level of nesting; `inject` in the run inserts members
//!    at the end of the class (§8);
//! 3. commits if it succeeds and rolls back otherwise; a failed run reports
//!    its failure with the hook labels: the primary label on the class's
//!    name, "registered here" on the registration's argument, then the
//!    labels that the failure has in a block's run, as secondary labels.
//!
//! A canceled run rolls back and records no outcome; the next analysis of
//! the revision resumes the walk at the canceled run, which runs again from
//! the start. Hook runs are never memoized. A class is **incomplete** until
//! its event's runs have finished ([`is_complete`]).
//!
//! # Attribute runs
//!
//! Before the hook table, the class's attributes that name handlers run in
//! written order (decision 0036-attributes, §10): each is a run as above
//! with the unit `<class>::attribute@L:C` at the position of the
//! attribute's path, whose handler [`crate::attributes`] resolves at the
//! event; a path that does not resolve or names no function makes the run
//! not performed, with the path's diagnostic as the run's. A failed run
//! reports the attribute labels: "written here" on the attribute in place
//! of "registered here", and the attribute named in the primary label.
//!
//! # Checks of the constructed program
//!
//! After construction, the handler of every registration statement whose
//! argument passed its checks, and of every attribute whose path resolved
//! to a function, has its signature checked (`E0074`,
//! [`signature_diagnostics`]); an `E0059` for a static function that a hook
//! registered too late would have injected gets a note, a label and a help
//! ([`late_registration`], §13); and a name in injected code that is not
//! found gets a note on the module of its tokens ([`with_tokens_note`],
//! §11).

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use backseat_ast::{
    Ast, AttributeId, ClassId, ComptimeBlockId, DeclId, Expr, ExprId, FunctionId, MemberId,
    ModuleId, NodeId, Origin, Param, Provenance, Stmt,
};
use backseat_base::{Span, TextRange, TextSize};
use backseat_diagnostics::{Diagnostic, DiagnosticCode, PrimaryLabel};
use backseat_interpreter::Refusal;
use backseat_ir::FuncId;
use backseat_ir::{Function, Intrinsic};

use crate::construct::{self, BlockFailure, run_module};
use crate::database::{Database, type_name};
use crate::evaluation::{self, BlockRunResult, Canceled, EvaluationInternalError};
use crate::hygiene::Target;
use crate::initialization::{
    self, HANDLER_SIGNATURE, NOT_A_HANDLER, Registrant, Registration, RegistrationId,
};
use crate::intrinsics::{IntrinsicFailure, Rejection};
use crate::resolve::{node_span, with_primary};
use crate::scheduler::Unit;
use crate::scope::block_class;
use crate::tracking::Key;
use crate::ty::Type;
use crate::typeck::intrinsic_callee;
use crate::typeck::{describe, wrong_argument_count};

/// Code of the diagnostic for a registration outside `init` and the
/// module-level blocks.
const REGISTERED_ELSEWHERE: &str = "E0073";
/// Code of the diagnostic for a name that is not declared.
const UNRESOLVED_NAME: &str = "E0005";
/// Code of the diagnostic for a type name that is not declared.
const UNKNOWN_TYPE: &str = "E0006";
/// Code of the diagnostic for a path that names no static function.
const NO_STATIC_FUNCTION: &str = "E0059";

/// The outcome of one hook run (decision
/// 0026-initialization-hooks-and-edit-ownership, §7; see
/// [`Database::hook_outcomes`]).
///
/// A hook run is the run of a registration of the module's hook table, or
/// an **attribute run**, the hook run of the handler that an attribute of
/// the class names (decision 0036-attributes, §10).
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct HookOutcome {
    /// What ran: the registration or the attribute.
    source: Source,
    /// The handler that ran, if it was found: the registration's, or the
    /// function that the attribute's path resolved to.
    handler: Option<FunctionId>,
    /// The class the hook ran for.
    class: ClassId,
    /// Whether the run was committed, rolled back or not performed.
    result: HookResult,
    /// The diagnostics that the outcome reports.
    diagnostics: Vec<Diagnostic>,
    /// The diagnostics of the code that a failed or not performed run
    /// requested, reported after construction.
    kept: Vec<Diagnostic>,
    /// The evaluation unit of the run, if it was built.
    unit: Option<Rc<Function>>,
    /// The number of blocks that had finished when the hook ran.
    point: usize,
}

/// What a run of the event "class complete" runs.
#[derive(Clone, PartialEq, Eq, Debug)]
enum Source {
    /// A registration of the module's hook table, with the call of
    /// `on_class_complete` that registered it.
    Registration {
        /// The registration.
        id: RegistrationId,
        /// Its call of `on_class_complete`.
        call: ExprId,
    },
    /// An attribute of the class (decision 0036-attributes, §10).
    Attribute {
        /// The attribute.
        attribute: AttributeId,
        /// What each segment of its path named when it was resolved at the
        /// class's event, for the IDE services; `None` for a segment that
        /// named nothing.
        targets: Vec<Option<Target>>,
    },
}

impl HookOutcome {
    /// The registration that ran, or `None` for an attribute run.
    #[must_use]
    pub const fn registration(&self) -> Option<RegistrationId> {
        match self.source {
            Source::Registration { id, .. } => Some(id),
            Source::Attribute { .. } => None,
        }
    }

    /// The call of `on_class_complete` of the registration, which names the
    /// run's unit `<class>::hook@L:C`; `None` for an attribute run.
    #[must_use]
    pub const fn call(&self) -> Option<ExprId> {
        match self.source {
            Source::Registration { call, .. } => Some(call),
            Source::Attribute { .. } => None,
        }
    }

    /// The attribute of an attribute run, whose path names the run's unit
    /// `<class>::attribute@L:C` (decision 0036-attributes, §11); `None` for
    /// the run of a registration.
    #[must_use]
    pub const fn attribute(&self) -> Option<AttributeId> {
        match self.source {
            Source::Registration { .. } => None,
            Source::Attribute { attribute, .. } => Some(attribute),
        }
    }

    /// The handler that ran or was to run: the registration's, or the
    /// function that the attribute's path resolved to at the class's event;
    /// `None` for an attribute whose path does not name a function.
    #[must_use]
    pub const fn handler(&self) -> Option<FunctionId> {
        self.handler
    }

    /// The class the hook ran for.
    #[must_use]
    pub const fn class(&self) -> ClassId {
        self.class
    }

    /// Whether the run was committed, rolled back or not performed.
    #[must_use]
    pub const fn result(&self) -> &HookResult {
        &self.result
    }

    /// The diagnostics that the outcome reports, part of
    /// [`Database::diagnostics`]: the failure of the run with the hook or
    /// attribute labels, the diagnostics about the members that the run
    /// injected and its rollback detached, and for an attribute run whose
    /// path did not resolve to a handler, the problems of its path. A run
    /// that fails because a function it needs has errors or is on a cycle,
    /// and a run that is not performed because of its handler's signature,
    /// report nothing here.
    #[must_use]
    pub fn diagnostics(&self) -> &[Diagnostic] {
        &self.diagnostics
    }

    /// The error diagnostics of the code that a failed or not performed run
    /// requested, reported after construction with the label ``needed when
    /// this hook runs for `Point` `` (``needed when this attribute runs for
    /// `Point` `` for an attribute run) unless the analysis of the
    /// constructed program reports them.
    #[must_use]
    pub fn kept_diagnostics(&self) -> &[Diagnostic] {
        &self.kept
    }

    /// The evaluation unit `<class>::hook@L:C` or `<class>::attribute@L:C`,
    /// if it was built.
    #[must_use]
    pub const fn unit(&self) -> Option<&Rc<Function>> {
        self.unit.as_ref()
    }

    /// The number of blocks that had finished when the hook ran, for the
    /// order hint of the kept diagnostics.
    pub(crate) const fn point(&self) -> usize {
        self.point
    }

    /// The run, as the origin of the code it injected.
    pub(crate) const fn run(&self) -> Origin {
        match self.source {
            Source::Registration { call, .. } => Origin::Hook {
                registration: call,
                class: self.class,
            },
            Source::Attribute { attribute, .. } => Origin::Attribute {
                attribute,
                class: self.class,
            },
        }
    }

    /// What the segment with the index `segment` of the path of an
    /// attribute run's attribute named at the class's event; `None` for a
    /// segment that named nothing and for the run of a registration.
    pub(crate) fn target(&self, segment: usize) -> Option<&Target> {
        match &self.source {
            Source::Registration { .. } => None,
            Source::Attribute { targets, .. } => targets.get(segment)?.as_ref(),
        }
    }
}

/// Whether a hook run was committed, rolled back or not performed (decision
/// 0026-initialization-hooks-and-edit-ownership, §7).
#[derive(Clone, PartialEq, Eq, Debug)]
#[non_exhaustive]
pub enum HookResult {
    /// The run succeeded, and its transaction was committed.
    Committed,
    /// The run failed, and its transaction was rolled back.
    RolledBack {
        /// Why the run failed.
        failure: BlockFailure,
    },
    /// The run was not performed: its handler's signature is not
    /// `(T: Type) ~> Unit` or has errors.
    NotPerformed,
}

impl HookResult {
    /// The outcome in words: `committed`, `rolled back` or `not performed`.
    #[must_use]
    pub const fn description(&self) -> &'static str {
        match self {
            Self::Committed => "committed",
            Self::RolledBack { .. } => "rolled back",
            Self::NotPerformed => "not performed",
        }
    }
}

/// The record of the hook runs of one revision: the outcomes in walk order,
/// the hook table's length at each class's event and the classes whose
/// event has finished. Like the outcomes of blocks, it is not a derived
/// result: it survives every advance of the internal revision and a
/// cancellation.
#[derive(Default, Debug)]
pub(crate) struct HookRecord {
    /// The outcomes of the hook runs, in the order they finished.
    outcomes: RefCell<Vec<HookOutcome>>,
    /// For each class whose event has been raised, the number of
    /// registrations of its module's hook table at that moment.
    events: RefCell<HashMap<ClassId, usize>>,
    /// The classes whose event's hook runs have finished.
    complete: RefCell<HashSet<ClassId>>,
}

impl HookRecord {
    /// The outcomes of the hook runs so far, in the order they finished.
    pub(crate) fn outcomes(&self) -> Vec<HookOutcome> {
        self.outcomes.borrow().clone()
    }

    /// The number of registrations of the hook table of the module of
    /// `class` when its event was raised, if it was.
    fn event(&self, class: ClassId) -> Option<usize> {
        self.events.borrow().get(&class).copied()
    }
}

/// Whether the class `class` is complete (decision
/// 0026-initialization-hooks-and-edit-ownership, §6): its event's hook runs
/// have finished, or the construction has run to its end. An anonymous
/// class raises no event; its state does not depend on it.
pub(crate) fn is_complete(db: &Database, class: ClassId) -> bool {
    if db.is_constructed()
        || !db.construction().is_running()
        || db
            .program_now()
            .class(class)
            .is_none_or(backseat_ast::Class::is_anonymous)
    {
        return true;
    }
    db.tracker()
        .read(Key::Complete(class), db.program_now().module_of(class));
    db.construction()
        .hook_record
        .complete
        .borrow()
        .contains(&class)
}

/// The classes that the module-level block `block` injected, in injection
/// order: the attached declared classes of its module whose provenance
/// names its run. None for a block of a class or a rolled-back block.
pub(crate) fn injected_classes(db: &Database, block: ComptimeBlockId) -> Vec<ClassId> {
    let ast = db.program_now();
    if block_class(ast, block).is_some() {
        return Vec::new();
    }
    let Some(module) = ast.module_of(block) else {
        return Vec::new();
    };
    ast.decls(module)
        .filter_map(|decl| match decl {
            DeclId::Class(class) => Some(class),
            DeclId::Function(_) | DeclId::ExternFunction(_) | DeclId::ComptimeBlock(_) => None,
        })
        .filter(|&class| {
            ast.class(class).is_some_and(|node| !node.is_anonymous())
                && ast.provenance(class).and_then(Provenance::injecting_block) == Some(block)
        })
        .collect()
}

/// Raises the event "class complete" of the class `class`, unless it is
/// complete: runs each attribute of the class that names a handler, in
/// written order, then each registration of its module's hook table at the
/// event, in order, that has not run for it, and marks the class complete
/// (see the [module documentation](self); decision 0036-attributes, §10).
///
/// # Errors
///
/// Returns [`Canceled`] if a run is canceled; the runs before it keep
/// their outcomes.
pub(crate) fn complete(db: &Database, class: ClassId) -> Result<(), Canceled> {
    let construction = db.construction();
    let record = &construction.hook_record;
    if record.complete.borrow().contains(&class) {
        return Ok(());
    }
    let Some(module) = db.program_now().module_of(class) else {
        return Ok(());
    };
    // The attributes first, in written order (decision 0036-attributes,
    // §10).
    for attribute in crate::attributes::handler_attributes(db.program_now(), class) {
        let ran = record
            .outcomes
            .borrow()
            .iter()
            .any(|outcome| outcome.attribute() == Some(attribute) && outcome.class == class);
        if ran {
            continue;
        }
        let outcome = db
            .tracker()
            .unit(|| run_unit_of_attribute(db, attribute, class))?;
        record.outcomes.borrow_mut().push(outcome);
        db.advance_internal_revision();
    }
    let table = construction.table(module);
    let length = *record
        .events
        .borrow_mut()
        .entry(class)
        .or_insert(table.len());
    for registration in table.iter().take(length) {
        let ran = record
            .outcomes
            .borrow()
            .iter()
            .any(|outcome| outcome.call() == Some(registration.call) && outcome.class == class);
        if ran {
            continue;
        }
        let outcome = run_hook(db, registration, class)?;
        record.outcomes.borrow_mut().push(outcome);
        db.advance_internal_revision();
    }
    record.complete.borrow_mut().insert(class);
    // The class's state moves on: it is complete now (decision
    // 0027-dependency-tracking-and-invalidation, §4).
    db.tracker().change(Key::Complete(class));
    db.advance_internal_revision();
    Ok(())
}

/// Checks the handler of `registration` and runs the hook for the class
/// `class` in its own transaction (see the [module documentation](self)).
///
/// # Errors
///
/// Returns [`Canceled`] if the flag is set before the run starts or while
/// it runs; its transaction is then rolled back.
fn run_hook(
    db: &Database,
    registration: &Registration,
    class: ClassId,
) -> Result<HookOutcome, Canceled> {
    // The check and the run are one unit, like those of a block (decision
    // 0027-dependency-tracking-and-invalidation, §6, §9).
    db.tracker().unit(|| {
        if db.execution_policy().cancellation.is_canceled() {
            return Err(Canceled);
        }
        let outcome = HookOutcome {
            source: Source::Registration {
                id: registration.id,
                call: registration.call,
            },
            handler: Some(registration.handler),
            class,
            result: HookResult::NotPerformed,
            diagnostics: Vec::new(),
            kept: Vec::new(),
            unit: None,
            point: db.construction().point(),
        };
        run_unit(db, outcome, registration.handler)
    })
}

/// Resolves the path of the attribute `attribute` of the class `class` at
/// the class's event and runs its handler for the class as a hook run of its
/// own, the attribute run (decision 0036-attributes, §9, §10): a path that
/// does not resolve to a function that can be a handler is reported in the
/// outcome, which is not performed.
///
/// # Errors
///
/// Returns [`Canceled`] if the flag is set before the run starts or while
/// it runs; its transaction is then rolled back.
fn run_unit_of_attribute(
    db: &Database,
    attribute: AttributeId,
    class: ClassId,
) -> Result<HookOutcome, Canceled> {
    if db.execution_policy().cancellation.is_canceled() {
        return Err(Canceled);
    }
    let resolution = crate::attributes::resolve(db, attribute, class);
    let mut outcome = HookOutcome {
        source: Source::Attribute {
            attribute,
            targets: resolution.targets,
        },
        handler: resolution.handler.as_ref().ok().copied(),
        class,
        result: HookResult::NotPerformed,
        diagnostics: Vec::new(),
        kept: Vec::new(),
        unit: None,
        point: db.construction().point(),
    };
    match resolution.handler {
        Ok(handler) => run_unit(db, outcome, handler),
        Err(problems) => {
            outcome.diagnostics = problems;
            Ok(outcome)
        }
    }
}

/// Checks the handler `handler` of the run of `outcome`, the not performed
/// outcome of a run that has not started, and runs it for the outcome's
/// class in its own transaction (see the [module documentation](self)).
///
/// # Errors
///
/// Returns [`Canceled`] if the flag is set while the run runs; its
/// transaction is then rolled back.
fn run_unit(
    db: &Database,
    mut outcome: HookOutcome,
    handler: FunctionId,
) -> Result<HookOutcome, Canceled> {
    let construction = db.construction();
    let class = outcome.class;
    #[cfg(test)]
    construction.trace_hook_run(class);
    let run = outcome.run();
    let name = construct::run_name(db, run);
    // The handler's signature, a request into its module (§4, §7).
    evaluation::check_hook(db, run, handler)?;
    let scheduler = construction.scheduler();
    if scheduler.is_doomed(Unit::Run(run)) {
        outcome.result = HookResult::RolledBack {
            failure: BlockFailure::Failed,
        };
        return Ok(outcome);
    }
    if !has_handler_signature(db, handler) {
        return Ok(outcome);
    }
    let internal = |error| HookResult::RolledBack {
        failure: BlockFailure::Internal(error),
    };
    let built = match crate::bir::hook_unit(db, &name, handler, class) {
        Ok(built) => Rc::new(built),
        Err(
            crate::bir::BuildFailure::CalleeSignatureErrors
            | crate::bir::BuildFailure::MissingValue,
        ) => {
            outcome.kept = construct::kept_diagnostics(db, run, &[]);
            return Ok(outcome);
        }
        Err(crate::bir::BuildFailure::Internal(error)) => {
            outcome.result = internal(EvaluationInternalError::UnitBuild {
                unit: name,
                error: Box::new(error),
            });
            return Ok(outcome);
        }
    };
    outcome.unit = Some(Rc::clone(&built));
    if let Err(error) = construct::begin_run(db, run) {
        outcome.result = internal(EvaluationInternalError::Transaction { unit: name, error });
        return Ok(outcome);
    }
    construction.start_hook_records();
    let site = class_name_span(db, class);
    let result = evaluation::run_unit_of(db, run, &name, built, site);
    let doomed = scheduler.is_doomed(Unit::Run(run)) && !matches!(result, BlockRunResult::Canceled);
    let result = if doomed {
        BlockRunResult::Failed(Vec::new())
    } else {
        result
    };
    let commit = matches!(result, BlockRunResult::Succeeded);
    let end = construct::end_of_run(db, run, &result, doomed);
    outcome.kept = end.kept;
    let ended = construction.end_hook_transaction(db, commit);
    // A commit discards nothing by itself; a rollback is the reverse edits.
    db.advance_internal_revision();
    if end.canceled {
        return Err(Canceled);
    }
    outcome.result = match (result, ended) {
        (BlockRunResult::Canceled, _) => return Err(Canceled),
        (_, Err(error)) => internal(EvaluationInternalError::Transaction { unit: name, error }),
        (BlockRunResult::Succeeded, Ok(())) => HookResult::Committed,
        (BlockRunResult::NotPerformed, Ok(())) => HookResult::NotPerformed,
        (BlockRunResult::Failed(diagnostics), Ok(())) => {
            outcome.diagnostics = diagnostics
                .iter()
                .map(|diagnostic| run_labels(db, diagnostic, &outcome))
                .collect();
            outcome.diagnostics.extend(end.detached);
            HookResult::RolledBack {
                failure: BlockFailure::Failed,
            }
        }
        (BlockRunResult::Internal(error), Ok(())) => internal(error),
    };
    Ok(outcome)
}

/// Whether the function `handler` has the signature of a hook handler,
/// `(T: Type) ~> Unit`, without errors (§4).
fn has_handler_signature(db: &Database, handler: FunctionId) -> bool {
    db.function_signature_now(handler).is_some_and(|signature| {
        signature.params() == [Type::Type] && *signature.return_type() == Type::Unit
    })
}

/// `diagnostic`, the failure of the run of `outcome` at the class's name,
/// with the hook labels (decision
/// 0026-initialization-hooks-and-edit-ownership, §9; owner R5.Q1): the
/// primary label on the class's name, ``this class is complete here; the
/// hook `add_tag` runs for it``, the label "registered here" on the
/// registration's argument, and the labels that the failure has in a
/// block's run, its primary label among them, as secondary labels; the
/// site label "evaluated at compile time here" is dropped; a failure in
/// expanded code keeps its expansion labels (decision 0034, §11). An
/// attribute run has the attribute labels instead (decision
/// 0036-attributes, §11): ``this class is complete here; the attribute
/// `derive::add_fields` runs for it`` and "written here" on the attribute.
fn run_labels(db: &Database, diagnostic: &Diagnostic, outcome: &HookOutcome) -> Diagnostic {
    // A failure in expanded code gets its expansion labels before it
    // becomes secondary (decision 0034, §11).
    let diagnostic = &crate::expansion::label_by_tag(db, diagnostic.clone());
    let class = outcome.class;
    let site = class_name_span(db, class);
    let mut rebuilt = Diagnostic::new(diagnostic.severity(), diagnostic.message());
    if let Some(code) = diagnostic.code() {
        rebuilt = rebuilt.with_code(code.clone());
    }
    let (message, written) = match outcome.source {
        Source::Registration { call, .. } => (
            format!(
                "this class is complete here; the hook `{}` runs for it",
                outcome.handler.map_or_else(
                    || "?".to_owned(),
                    |handler| handler_name(db, handler, class)
                )
            ),
            argument_span(db, call).map(|span| (span, "registered here")),
        ),
        Source::Attribute { attribute, .. } => (
            format!(
                "this class is complete here; the attribute `{}` runs for it",
                crate::attributes::path_text(db, attribute)
            ),
            crate::attributes::attribute_span(db, attribute).map(|span| (span, "written here")),
        ),
    };
    rebuilt = with_primary(rebuilt, site, &message);
    if let Some((span, label)) = written {
        rebuilt = rebuilt.with_secondary_label(span, label);
    }
    if let Some(primary) = diagnostic.primary_label()
        && Some(primary.span()) != site
    {
        rebuilt = rebuilt.with_secondary_label(
            primary.span(),
            primary.message().unwrap_or_default().to_owned(),
        );
    }
    for label in diagnostic.secondary_labels() {
        if Some(label.span()) == site {
            continue;
        }
        rebuilt = rebuilt.with_secondary_label(label.span(), label.message().to_owned());
    }
    for note in diagnostic.notes() {
        rebuilt = rebuilt.with_note(note.clone());
    }
    for help in diagnostic.help() {
        rebuilt = rebuilt.with_help(help.clone());
    }
    rebuilt
}

/// The name of the handler `handler` in the hook labels of `class`: its
/// plain name if it belongs to the class's module, its path otherwise
/// (decision 0025-modules-imports-and-the-scheduler, §10, owner R9.14).
fn handler_name(db: &Database, handler: FunctionId, class: ClassId) -> String {
    let ast = db.program_now();
    if ast.module_of(handler) == ast.module_of(class)
        && let Some(name) = ast.function(handler).and_then(backseat_ast::Function::name)
    {
        return name.text().to_owned();
    }
    db.function_name_now(handler)
        .unwrap_or_else(|| "?".to_owned())
}

/// The name of the unit of the hook run of the registration `registration`
/// for `class`: `Point::hook@6:5`, `shapes::Point::hook@6:5` in a project
/// (§9).
pub(crate) fn hook_name(db: &Database, registration: ExprId, class: ClassId) -> String {
    let lines = node_span(db, registration.into()).and_then(|span| db.line_index(span.file()));
    db.program_now().hook_unit_name(registration, class, lines)
}

/// The name of the class `class` in labels: its name, or `?`.
pub(crate) fn class_name(db: &Database, class: ClassId) -> String {
    db.program_now()
        .class(class)
        .and_then(backseat_ast::Class::name)
        .map_or_else(|| "?".to_owned(), |name| name.text().to_owned())
}

/// The span of the name of the class `class`, the primary label of the
/// failures of its hook runs: for an injected class, its name's tokens.
fn class_name_span(db: &Database, class: ClassId) -> Option<Span> {
    db.program_now()
        .class(class)
        .and_then(backseat_ast::Class::name)
        .and_then(|name| name.provenance().span())
}

/// The span of the argument of the registration `registration`, a call of
/// `on_class_complete`.
pub(crate) fn argument_span(db: &Database, registration: ExprId) -> Option<Span> {
    let Some(Expr::Call { args, .. }) = db.program_now().expr(registration) else {
        return None;
    };
    let argument = args.as_slice().first()?;
    node_span(db, (*argument).into())
}

/// The point of the fixed order of the hook units of `class` (decision
/// 0026-initialization-hooks-and-edit-ownership, §10): the class's closing
/// `}`, or for a class that a module-level block injected the block's
/// closing `}`, with the class's position among the block's injected
/// classes.
pub(crate) fn order_point(db: &Database, class: ClassId) -> (Option<Span>, u64) {
    let ast = db.program_now();
    if let Some(block) = ast.provenance(class).and_then(Provenance::injecting_block) {
        let index = injected_classes(db, block)
            .iter()
            .position(|&injected| injected == class)
            .and_then(|index| u64::try_from(index).ok())
            .unwrap_or(u64::MAX);
        return (closing_brace(node_span(db, block.into())), index);
    }
    (closing_brace(node_span(db, class.into())), 0)
}

/// The span of the last byte of `span`, its closing `}`.
fn closing_brace(span: Option<Span>) -> Option<Span> {
    let span = span?;
    let end = span.range().end();
    let start = end
        .checked_sub(TextSize::new(1))
        .filter(|&start| start >= span.range().start())
        .unwrap_or(end);
    Some(Span::new(span.file(), TextRange::new(start, end)))
}

/// The index of the registration `registration` in the hook table of the
/// module of `class`, for the fixed order of the hook units.
pub(crate) fn registration_order(db: &Database, registration: ExprId, class: ClassId) -> u64 {
    db.program_now()
        .module_of(class)
        .and_then(|module| {
            db.construction()
                .table(module)
                .iter()
                .position(|known| known.call == registration)
        })
        .and_then(|index| u64::try_from(index).ok())
        .unwrap_or(u64::MAX)
}

/// The handler of the registration `call`, a call of `on_class_complete` in
/// a module-level block, if its argument names a function.
pub(crate) fn registered_handler(db: &Database, call: ExprId) -> Option<FunctionId> {
    let ast = db.program_now();
    let module = ast.module_of(call)?;
    let Some(Expr::Call { args, .. }) = ast.expr(call) else {
        return None;
    };
    let [argument] = args.as_slice() else {
        return None;
    };
    initialization::handler(db, module, *argument).ok()
}

/// Serves a registration of the handler `handler` by the call at `call` in
/// the run `run` (decision 0026-initialization-hooks-and-edit-ownership,
/// §3): records it in the transaction of the running module-level block.
///
/// # Errors
///
/// Returns [`Refusal::Rejected`] with `E0004` if the module has registered
/// the handler already, and an internal error for a run that is not a
/// module-level block's or a call that is not one of its registration
/// statements, which type checking rules out.
pub(crate) fn register(
    db: &Database,
    run: Option<Origin>,
    handler: FuncId,
    call: Option<Span>,
) -> Result<(), IntrinsicFailure> {
    let internal = |description: &str| (Refusal::Internal(description.to_owned()), None);
    let block = match run.filter(|&run| db.evaluation_state().only_runs(run)) {
        Some(Origin::Block(block)) if block_class(db.program_now(), block).is_none() => block,
        _ => return Err(internal("a registration runs outside a module-level block")),
    };
    let ast = db.program_now();
    let module = ast
        .module_of(block)
        .ok_or_else(|| internal("the block belongs to no module"))?;
    let handler = db
        .function_of_now(handler)
        .ok_or_else(|| internal("the handler is unknown"))?;
    let (expr, argument) = registration_statements(db, block)
        .into_iter()
        .find(|&(expr, _)| call.is_some() && node_span(db, expr.into()) == call)
        .ok_or_else(|| internal("the registration is no statement of its block"))?;
    let construction = db.construction();
    let mut known = construction.table(module);
    known.extend(construction.pending());
    if let Some(first) = known.iter().find(|known| known.handler == handler) {
        let diagnostic = initialization::registered_again(db, handler, first.argument, argument);
        return Err((
            Refusal::Rejected,
            Some(Rejection::Registration(Box::new(diagnostic))),
        ));
    }
    construction.add_pending(Registration {
        id: RegistrationId {
            module,
            index: known.len(),
        },
        registrant: Registrant::Block(block),
        call: expr,
        argument,
        argument_span: node_span(db, argument.into()),
        handler,
    });
    Ok(())
}

/// The registration statements of the module-level block `block`: the
/// calls of `on_class_complete` with one argument written directly as its
/// statements or tail, with their arguments, in source order.
fn registration_statements(db: &Database, block: ComptimeBlockId) -> Vec<(ExprId, ExprId)> {
    let ast = db.program_now();
    let Some(body) = ast
        .comptime_block(block)
        .and_then(|node| ast.block(node.body()))
    else {
        return Vec::new();
    };
    body.statements()
        .iter()
        .filter_map(|&statement| match ast.stmt(statement) {
            Some(Stmt::Expr { expr }) => Some(*expr),
            Some(Stmt::ComptimeLet { .. }) | None => None,
        })
        .chain(body.tail())
        .filter_map(|expr| match ast.expr(expr) {
            Some(Expr::Call { callee, args })
                if intrinsic_callee(db, *callee) == Some(Intrinsic::OnClassComplete) =>
            {
                match args.as_slice() {
                    [argument] => Some((expr, *argument)),
                    _ => None,
                }
            }
            _ => None,
        })
        .collect()
}

/// Where a call of `on_class_complete` stands (decision
/// 0026-initialization-hooks-and-edit-ownership, §3).
enum Place {
    /// Directly as a statement or the tail of a module-level block of the
    /// module.
    Block(ModuleId),
    /// Anywhere else, with the label of `E0073` that names the place.
    Elsewhere(&'static str),
}

/// Where the call `call` of `on_class_complete` stands: directly in a
/// module-level block, or the innermost of a function body, a class-level
/// block, a `comptime` expression or `comptime let` initializer, or another
/// expression of a module-level block or a type position.
fn place(ast: &Ast, call: ExprId) -> Place {
    let direct = match ast.parent(call) {
        Some(NodeId::Stmt(statement)) => ast.parent(statement),
        parent @ Some(NodeId::Block(_)) => parent,
        _ => None,
    };
    if let Some(NodeId::Block(body)) = direct
        && let Some(NodeId::ComptimeBlock(block)) = ast.parent(body)
        && let Some(NodeId::Module(module)) = ast.parent(block)
    {
        return Place::Block(module);
    }
    let mut node = NodeId::from(call);
    while let Some(parent) = ast.parent(node) {
        if let Some(label) = enclosing(ast, parent) {
            return Place::Elsewhere(label);
        }
        node = parent;
    }
    Place::Elsewhere("registered inside another expression")
}

/// The label of `E0073` for a registration inside the node `node`, if
/// `node` decides the place: a `comptime` expression or `comptime let`, a
/// function body, or a block that does not contain it directly.
fn enclosing(ast: &Ast, node: NodeId) -> Option<&'static str> {
    match node {
        NodeId::Expr(expr) => matches!(ast.expr(expr), Some(Expr::Comptime { .. }))
            .then_some("registered in a `comptime` expression"),
        NodeId::Stmt(statement) => matches!(ast.stmt(statement), Some(Stmt::ComptimeLet { .. }))
            .then_some("registered in a `comptime` expression"),
        NodeId::Function(_) => Some("registered in a function body"),
        NodeId::ComptimeBlock(block) => {
            Some(if matches!(ast.parent(block), Some(NodeId::Class(_))) {
                "registered in a class-level block"
            } else {
                "registered inside another expression"
            })
        }
        NodeId::Module(_)
        | NodeId::Import(_)
        | NodeId::Init(_)
        | NodeId::ExternFunction(_)
        | NodeId::Class(_)
        | NodeId::Field(_)
        | NodeId::Attribute(_)
        | NodeId::ParamList(_)
        | NodeId::Param(_)
        | NodeId::TypeExpr(_)
        | NodeId::Block(_)
        | NodeId::Binding(_) => None,
    }
}

/// Type-checks the call `call` of `on_class_complete` with the arguments
/// `args` outside an initialization (decision
/// 0026-initialization-hooks-and-edit-ownership, §3, §4): `E0073` unless it
/// stands directly in a module-level block; there, `E0010` for a number of
/// arguments other than one, or the checks of the handler.
pub(crate) fn check_call(
    db: &Database,
    call: ExprId,
    args: &backseat_ast::ArgumentList,
    diagnostics: &mut Vec<Diagnostic>,
) {
    let ast = db.program_now();
    match place(ast, call) {
        Place::Elsewhere(label) => diagnostics.push(with_primary(
            Diagnostic::error(
                "hooks can only be registered in `init` or in a module-level compile-time block",
            )
            .with_code(REGISTERED_ELSEWHERE),
            node_span(db, call.into()),
            label,
        )),
        Place::Block(module) => {
            if args.is_malformed() {
                return;
            }
            let [argument] = args.as_slice() else {
                diagnostics.push(wrong_argument_count(
                    &format!("intrinsic `{}`", Intrinsic::OnClassComplete),
                    1,
                    args,
                ));
                return;
            };
            if let Err(problems) = initialization::handler(db, module, *argument) {
                diagnostics.extend(problems);
            }
        }
    }
}

/// The diagnostics `E0074` of the handlers whose signature is not
/// `(T: Type) ~> Unit` (decision 0026-initialization-hooks-and-edit-ownership,
/// §4, owner R5.R6): for every registration statement whose argument passed
/// the checks, in an initialization or a module-level block, also one that
/// failed or was not performed. A signature with errors is reported where
/// it is.
pub(crate) fn signature_diagnostics(db: &Database) -> Vec<Diagnostic> {
    let ast = db.program_now();
    let mut statements: Vec<(ExprId, FunctionId)> = db.construction().hooks().statements().to_vec();
    for module in ast.modules() {
        for decl in ast.decls(module) {
            let DeclId::ComptimeBlock(block) = decl else {
                continue;
            };
            for (_, argument) in registration_statements(db, block) {
                if let Ok(handler) = initialization::handler(db, module, argument) {
                    statements.push((argument, handler));
                }
            }
        }
    }
    let mut seen = HashSet::new();
    let mut diagnostics: Vec<Diagnostic> = statements
        .into_iter()
        .filter(|&(argument, _)| seen.insert(argument))
        .filter_map(|(argument, handler)| {
            mismatch(
                db,
                node_span(db, argument.into()),
                handler,
                "a hook handler",
            )
        })
        .collect();
    // The attributes whose path resolved to a function at their class's
    // event, once each (decision 0036-attributes, §9).
    let mut attributes = HashSet::new();
    for outcome in db.construction().hook_record.outcomes() {
        if let (Some(attribute), Some(handler)) = (outcome.attribute(), outcome.handler())
            && attributes.insert(attribute)
            && let Some(diagnostic) = mismatch(
                db,
                crate::attributes::path_span(db, attribute),
                handler,
                "an attribute handler",
            )
        {
            diagnostics.push(diagnostic);
        }
    }
    diagnostics
}

/// The diagnostic `E0074` for the handler `handler`, named at `span` by the
/// argument of a registration or the path of an attribute, if its signature
/// is not `(T: Type) ~> Unit`; `what` names the role, `a hook handler` or
/// `an attribute handler`.
fn mismatch(
    db: &Database,
    span: Option<Span>,
    handler: FunctionId,
    what: &str,
) -> Option<Diagnostic> {
    let signature = db.function_signature_now(handler)?;
    if signature.return_type().is_error() || signature.params().iter().any(Type::is_error) {
        return None;
    }
    if has_handler_signature(db, handler) {
        return None;
    }
    let ast = db.program_now();
    let node = ast.function(handler)?;
    let params: Vec<String> = ast
        .params(node.params())
        .iter()
        .zip(signature.params())
        .map(|(&param, ty)| {
            let name = ast
                .param(param)
                .and_then(Param::name)
                .map_or("?", |name| name.text());
            format!(
                "{name}: {}",
                type_name(db, ty).unwrap_or_else(|| "?".to_owned())
            )
        })
        .collect();
    let written = format!(
        "({}) ~> {}",
        params.join(", "),
        type_name(db, signature.return_type()).unwrap_or_else(|| "?".to_owned())
    );
    let mut diagnostic = with_primary(
        Diagnostic::error(format!(
            "{} cannot be {what}: its signature is `{written}`, not `(T: Type) ~> Unit`",
            describe(db, &Type::Function(handler))
        ))
        .with_code(NOT_A_HANDLER),
        span,
        HANDLER_SIGNATURE,
    );
    if let Some(span) = node.name().and_then(|name| name.provenance().span()) {
        diagnostic = diagnostic.with_secondary_label(span, "declared here");
    }
    Some(diagnostic)
}

/// `diagnostic` with the note of decision
/// 0026-initialization-hooks-and-edit-ownership, §11, if it is an `E0005` or
/// `E0006` at `label` in code that the run `run` injected from a literal of
/// another module than the one it inserts into: ``these tokens come from
/// module `derive`; injected code is resolved in module `shapes`, where it
/// is inserted``, and, if a marker at the literal's top level could bind
/// the name (a declaration of the literal's module, exported or not, an
/// import or a built-in name), the help ``bind it where the literal is
/// written: `#helper` `` in place of the import help (decision
/// 0035-hygiene-bound-names, §11).
pub(crate) fn with_tokens_note(
    db: &Database,
    diagnostic: Diagnostic,
    label: Span,
    run: Origin,
) -> Diagnostic {
    let code = diagnostic.code().map(DiagnosticCode::as_str);
    if !matches!(code, Some(UNRESOLVED_NAME | UNKNOWN_TYPE)) {
        return diagnostic;
    }
    let ast = db.program_now();
    let (Some(inserted), Some(source)) = (run_module(ast, run), db.module_of_file(label.file()))
    else {
        return diagnostic;
    };
    if inserted == source {
        return diagnostic;
    }
    let path = |module: ModuleId| {
        ast.module_path(module)
            .map_or_else(|| "?".to_owned(), ToString::to_string)
    };
    let note = format!(
        "these tokens come from module `{}`; injected code is resolved in module `{}`, where it \
         is inserted",
        path(source),
        path(inserted)
    );
    let name = db.source_text_of(label).unwrap_or_default().to_owned();
    // A marker at the literal's top level could bind the name (decision
    // 0035-hygiene-bound-names, §11, §15 point 3).
    let bindable = crate::scope::module_candidate(db, Some(source), &name).is_some();
    let mut rebuilt = Diagnostic::new(diagnostic.severity(), diagnostic.message());
    if let Some(code) = diagnostic.code() {
        rebuilt = rebuilt.with_code(code.clone());
    }
    if let Some(primary) = diagnostic.primary_label() {
        rebuilt = rebuilt.with_primary_label(primary.clone());
    }
    for label in diagnostic.secondary_labels() {
        rebuilt = rebuilt.with_secondary_label(label.span(), label.message().to_owned());
    }
    for note in diagnostic.notes() {
        rebuilt = rebuilt.with_note(note.clone());
    }
    rebuilt = rebuilt.with_note(note);
    // The fix belongs in the literal: the import help does not apply, and
    // neither do the suggestions that add the import (decision
    // 0028-ide-semantic-services, §10), which are not copied.
    for help in diagnostic.help() {
        if !help.starts_with("import it: ") {
            rebuilt = rebuilt.with_help(help.clone());
        }
    }
    if bindable {
        rebuilt = rebuilt.with_help(format!("bind it where the literal is written: `#{name}`"));
    }
    rebuilt
}

/// `diagnostics`, the diagnostics of the analysis of the constructed
/// program, with the note, label and help of [`late_registration`] on each
/// `E0059` for a path on a declared class.
pub(crate) fn with_late_registrations(
    db: &Database,
    diagnostics: Vec<Diagnostic>,
) -> Vec<Diagnostic> {
    diagnostics
        .into_iter()
        .map(|diagnostic| {
            if diagnostic.code().map(DiagnosticCode::as_str) != Some(NO_STATIC_FUNCTION) {
                return diagnostic;
            }
            let Some(span) = diagnostic.primary_label().map(PrimaryLabel::span) else {
                return diagnostic;
            };
            let Some(left) = crate::kept::path_left_at(db, span) else {
                return diagnostic;
            };
            let Type::Class(class) = crate::path::left_type(db, left) else {
                return diagnostic;
            };
            let name = db.source_text_of(span).unwrap_or_default().to_owned();
            late_registration(db, diagnostic, class, &name)
        })
        .collect()
}

/// `diagnostic` with the note, label and help of decision
/// 0026-initialization-hooks-and-edit-ownership, §13, if it is an `E0059`
/// for a static function `name` that the class `class` lacks because a hook
/// that injected a static function of that name into another class of the
/// module was registered by a module-level block after the class's event.
fn late_registration(
    db: &Database,
    diagnostic: Diagnostic,
    class: ClassId,
    name: &str,
) -> Diagnostic {
    if diagnostic.code().map(DiagnosticCode::as_str) != Some(NO_STATIC_FUNCTION) {
        return diagnostic;
    }
    let construction = db.construction();
    let ast = db.program_now();
    let Some(module) = ast.module_of(class) else {
        return diagnostic;
    };
    let Some(event) = construction.hook_record.event(class) else {
        return diagnostic;
    };
    let table = construction.table(module);
    let late = table.iter().skip(event).find(|registration| {
        registration.block().is_some() && injected_static_function(db, registration, class, name)
    });
    let Some(registration) = late else {
        return diagnostic;
    };
    let class_name = class_name(db, class);
    let handler = ast
        .function(registration.handler)
        .and_then(backseat_ast::Function::name)
        .map_or_else(|| "?".to_owned(), |name| name.text().to_owned());
    let mut diagnostic = diagnostic.with_note(format!(
        "hooks apply only to classes completed after their registration: `{class_name}` was \
         complete before `{handler}` was registered"
    ));
    if let Some(argument) = registration.argument_span {
        diagnostic = diagnostic.with_secondary_label(
            argument,
            format!("registered after `{class_name}` was complete"),
        );
    }
    // An `init` can name a written or imported function, not one that a
    // block injected (owner R5.R12).
    let written = ast
        .provenance(registration.handler)
        .is_some_and(|provenance| provenance.injection().is_none());
    if written {
        diagnostic = diagnostic.with_help("register it in `init`");
    }
    diagnostic
}

/// Whether a committed run of `registration` injected a static function
/// named `name` into a class of the module other than `class`.
fn injected_static_function(
    db: &Database,
    registration: &Registration,
    class: ClassId,
    name: &str,
) -> bool {
    let ast = db.program_now();
    db.construction()
        .hook_record
        .outcomes()
        .iter()
        .filter(|outcome| {
            outcome.call() == Some(registration.call)
                && outcome.class != class
                && outcome.result == HookResult::Committed
        })
        .any(|outcome| {
            matches!(db.member_now(outcome.class, name), Some(MemberId::Function(function))
                if ast.provenance(function).and_then(Provenance::injection).map(|(run, _)| run)
                    == Some(outcome.run()))
        })
}

/// Tests that drive the host directly check the invariant of edit
/// ownership (decision 0026-initialization-hooks-and-edit-ownership, §12),
/// which no source form violates.
#[cfg(test)]
mod tests {
    use backseat_ast::lower;
    use backseat_base::SourceMap;
    use backseat_interpreter::{Refusal, TokenSequenceHandle};

    use super::*;
    use crate::created::Owner;
    use crate::scheduler::ModuleState;

    /// A database whose input is `text`.
    fn database(text: &str) -> Database {
        let mut sources = SourceMap::new();
        let file = sources.add("test.bs", text).unwrap();
        let parse = backseat_syntax::parse(file, text).unwrap();
        Database::new(text, lower(&parse).unwrap(), parse.diagnostics().clone())
    }

    #[test]
    fn an_edit_of_a_finalized_module_is_an_internal_error() {
        let db = database(
            "comptime {\n    inject(`{ function f() ~> I32 { 1 } }`);\n}\n\
             function main() ~> I32 { 0 }\n",
        );
        let ast = db.ast();
        let module = ast.modules().next().unwrap();
        let block = ast.comptime_blocks(module).next().unwrap().0;
        let run = Origin::Block(block);
        db.construction()
            .scheduler()
            .set_state(module, ModuleState::Finalized);
        // The host serves `inject` for the block's run as if the block ran
        // after its module was Finalized.
        let id = db.evaluation_state().push_run(run);
        let span = node_span(&db, block.into());
        let result = crate::inject::inject(&db, Some(run), TokenSequenceHandle::new(0), span);
        db.evaluation_state().pop_run(id);
        assert_eq!(
            result,
            Err((
                Refusal::Internal(
                    "edit ownership: comptime@1:1 edits its module after it is Finalized"
                        .to_owned()
                ),
                None
            ))
        );
        // Nothing was inserted.
        assert_eq!(db.program_now().decls(module).count(), 2);
    }

    #[test]
    fn an_edit_of_another_module_is_an_internal_error() {
        let db = database("comptime { }\nfunction main() ~> I32 { 0 }\n");
        let ast = db.ast();
        let module = ast.modules().next().unwrap();
        let block = ast.comptime_blocks(module).next().unwrap().0;
        let result = crate::inject::check_ownership(&db, Origin::Block(block), None);
        assert_eq!(
            result,
            Err("edit ownership: comptime@1:1 edits a module other than its own".to_owned())
        );
    }

    #[test]
    fn an_edit_of_its_own_unfinalized_module_is_allowed() {
        let db = database("comptime { }\nfunction main() ~> I32 { 0 }\n");
        let ast = db.ast();
        let module = ast.modules().next().unwrap();
        let block = ast.comptime_blocks(module).next().unwrap().0;
        db.construction()
            .scheduler()
            .set_state(module, ModuleState::Processing);
        let result = crate::inject::check_ownership(&db, Origin::Block(block), Some(module));
        assert_eq!(result, Ok(()));
    }

    /// The function named `name`.
    fn function(db: &Database, name: &str) -> FunctionId {
        match db.lookup_now(name) {
            Some(crate::Definition::Function(id)) => id,
            other => panic!("`{name}` is not a function: {other:?}"),
        }
    }

    /// The results of the hook runs of `db`, in the order they ran.
    fn results(db: &Database) -> Vec<HookResult> {
        db.construction()
            .hook_record
            .outcomes()
            .iter()
            .map(|outcome| outcome.result().clone())
            .collect()
    }

    #[test]
    fn a_canceled_hook_run_runs_again_from_the_start() {
        let db = database(
            "init {
    on_class_complete(first);
    on_class_complete(second);
}

function stop() ~> I32 { 0 }

function first(T: Type) ~> Unit {
    inject(`{ a: I32; }`);
}

function second(T: Type) ~> Unit {
    inject(`{ b: I32; }`);
    stop();
}

class P { }

function main() ~> I32 { 0 }
",
        );
        db.cancel_at(evaluation::CancelPoint::Host(function(&db, "stop")));
        assert_eq!(db.diagnostics(), Err(Canceled));
        // The first run committed; the canceled one has no outcome.
        assert_eq!(results(&db), [HookResult::Committed]);

        db.execution_policy().cancellation.reset();
        assert_eq!(db.diagnostics().unwrap(), []);
        assert_eq!(results(&db), [HookResult::Committed, HookResult::Committed]);
        // The canceled run's injection was rolled back: `P` has `a` and `b` once each.
        let Some(crate::Definition::Class(class)) = db.lookup_now("P") else {
            panic!("`P` is not a class");
        };
        assert_eq!(db.fields_now(class).len(), 2);
    }

    #[test]
    fn a_canceled_block_does_not_register_twice() {
        let db = database(
            "function stop() ~> I32 { 0 }

function h(T: Type) ~> Unit { }

comptime {
    on_class_complete(h);
    stop();
}

class P { }

function main() ~> I32 { 0 }
",
        );
        let module = db.ast().modules().next().unwrap();
        db.cancel_at(evaluation::CancelPoint::Host(function(&db, "stop")));
        assert_eq!(db.diagnostics(), Err(Canceled));
        // The canceled block's registration was dropped with its transaction.
        assert_eq!(db.construction().table(module), []);

        db.execution_policy().cancellation.reset();
        assert_eq!(db.diagnostics().unwrap(), []);
        assert_eq!(db.construction().table(module).len(), 1);
        assert_eq!(results(&db), [HookResult::Committed]);
    }

    #[test]
    fn a_hook_run_owns_its_creations() {
        // Each run creates a type, logged under the run's owner `Hook(registration, class)`;
        // the canceled run of `A` reuses its creation when it runs again (decision 0022, §7).
        let db = database(
            "init {
    on_class_complete(make);
}

function Box(T: Type) ~> Type {
    class { value: T; }
}

function stop() ~> I32 { 0 }

function make(T: Type) ~> Unit {
    field_count(Box(T));
    stop();
}

class A { }
class B { }

function main() ~> I32 { 0 }
",
        );
        let owners = |db: &Database| -> Vec<Owner> {
            let mut owners: Vec<Owner> = db
                .creations()
                .entries()
                .into_iter()
                .map(|((owner, _), _, _)| owner)
                .collect();
            owners.sort_by_key(|owner| format!("{owner:?}"));
            owners
        };
        let registration = {
            let ast = db.ast();
            let module = ast.modules().next().unwrap();
            let (init, _) = ast.inits(module).next().unwrap();
            let body = ast.block(ast.init(init).unwrap().body()).unwrap();
            match ast.stmt(body.statements()[0]) {
                Some(Stmt::Expr { expr }) => *expr,
                other => panic!("a registration statement expected: {other:?}"),
            }
        };
        let class = |name: &str| match db.lookup_now(name) {
            Some(crate::Definition::Class(class)) => class,
            other => panic!("`{name}` is not a class: {other:?}"),
        };
        let (a, b) = (class("A"), class("B"));
        // Cancel in the first run, for `A`, after its creation.
        db.cancel_at(evaluation::CancelPoint::Host(function(&db, "stop")));
        assert_eq!(db.diagnostics(), Err(Canceled));
        assert_eq!(owners(&db), [Owner::Hook(registration, a)]);
        db.execution_policy().cancellation.reset();
        assert_eq!(db.diagnostics().unwrap(), []);
        // The rerun of `A`'s hook reused its logged type; `B`'s run logged its own.
        assert_eq!(
            owners(&db),
            [Owner::Hook(registration, a), Owner::Hook(registration, b)]
        );
        // The types are numbered in the fixed order of their units: `A`'s hook unit, at `A`'s
        // closing `}`, before `B`'s.
        let mut named: Vec<(Owner, String)> = db
            .creations()
            .entries()
            .into_iter()
            .map(|((owner, _), _, handle)| (owner, db.creations().name(&db, handle).unwrap()))
            .collect();
        named.sort_by_key(|(_, name)| name.clone());
        assert_eq!(
            named,
            [
                (Owner::Hook(registration, a), "class@6:5#1".to_owned()),
                (Owner::Hook(registration, b), "class@6:5#2".to_owned()),
            ]
        );
        assert_eq!(db.creations().count(), 2);
    }

    #[test]
    fn a_canceled_attribute_run_runs_again_from_the_start() {
        // Decision 0036, §10: a canceled attribute run rolls back, records no outcome and runs
        // again from the start; the runs before it keep their outcomes.
        let db = database(
            "function stop() ~> I32 { 0 }

function first(T: Type) ~> Unit {
    inject(`{ a: I32; }`);
}

function second(T: Type) ~> Unit {
    inject(`{ b: I32; }`);
    stop();
}

[[first]]
[[second]]
class P { }

function main() ~> I32 { 0 }
",
        );
        db.cancel_at(evaluation::CancelPoint::Host(function(&db, "stop")));
        assert_eq!(db.diagnostics(), Err(Canceled));
        assert_eq!(results(&db), [HookResult::Committed]);

        db.execution_policy().cancellation.reset();
        assert_eq!(db.diagnostics().unwrap(), []);
        assert_eq!(results(&db), [HookResult::Committed, HookResult::Committed]);
        let Some(crate::Definition::Class(class)) = db.lookup_now("P") else {
            panic!("`P` is not a class");
        };
        assert_eq!(db.fields_now(class).len(), 2);
    }

    #[test]
    fn attribute_runs_own_their_creations_in_the_fixed_order() {
        // Decision 0036, §12: an attribute run owns its creations, keyed by (attribute, class),
        // and its unit is ordered at the class's closing `}` before the hook units, in written
        // order; for a class that a block injected, at the block's closing `}`, by injection
        // order. The canceled run of the first attribute of `A` reuses its creation.
        let db = database(
            "init {
    on_class_complete(make);
}

function Box(T: Type) ~> Type {
    class { value: T; }
}

function stop() ~> I32 { 0 }

function make(T: Type) ~> Unit {
    field_count(Box(T));
}

function make_and_stop(T: Type) ~> Unit {
    field_count(Box(T));
    stop();
}

comptime {
    inject(`{ [[make]] class G { } }`);
}

[[make_and_stop]]
[[make]]
class A { }

function main() ~> I32 { 0 }
",
        );
        let ast = db.ast();
        let module = ast.modules().next().unwrap();
        let registration = {
            let (init, _) = ast.inits(module).next().unwrap();
            let body = ast.block(ast.init(init).unwrap().body()).unwrap();
            match ast.stmt(body.statements()[0]) {
                Some(Stmt::Expr { expr }) => *expr,
                other => panic!("a registration statement expected: {other:?}"),
            }
        };
        let class = |name: &str| match db.lookup_now(name) {
            Some(crate::Definition::Class(class)) => class,
            other => panic!("`{name}` is not a class: {other:?}"),
        };
        db.cancel_at(evaluation::CancelPoint::Host(function(&db, "stop")));
        assert_eq!(db.diagnostics(), Err(Canceled));
        db.execution_policy().cancellation.reset();
        assert_eq!(db.diagnostics().unwrap(), []);
        let (g, a) = (class("G"), class("A"));
        let attributes =
            |class: ClassId| db.program_now().class(class).unwrap().attributes().to_vec();
        let (g_attributes, a_attributes) = (attributes(g), attributes(a));
        let mut named: Vec<(Owner, String)> = db
            .creations()
            .entries()
            .into_iter()
            .map(|((owner, _), _, handle)| (owner, db.creations().name(&db, handle).unwrap()))
            .collect();
        named.sort_by_key(|(_, name)| name.clone());
        assert_eq!(
            named,
            [
                (
                    Owner::Attribute(g_attributes[0], g),
                    "class@6:5#1".to_owned()
                ),
                (Owner::Hook(registration, g), "class@6:5#2".to_owned()),
                (
                    Owner::Attribute(a_attributes[0], a),
                    "class@6:5#3".to_owned()
                ),
                (
                    Owner::Attribute(a_attributes[1], a),
                    "class@6:5#4".to_owned()
                ),
                (Owner::Hook(registration, a), "class@6:5#5".to_owned()),
            ]
        );
        assert_eq!(db.creations().count(), 5);
    }
}
