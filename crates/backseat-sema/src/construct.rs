//! The action "construct the program" (decision
//! 0014-transactions-and-compile-time-blocks, §3, §4, §7; decision
//! 0021-reflection, §9): runs every compile-time block, module-level or of a
//! class, once per revision, each in its own AST transaction of its module,
//! records the outcome of each, and fixes the type of each field when the
//! walk of its module reaches it, unless a block or an earlier field type
//! already asked for it. The [scheduler] walks the
//! modules in module-path order and constructs a module on demand when
//! another module requests it (decision
//! 0025-modules-imports-and-the-scheduler, §14).
//!
//! # Steps of a block
//!
//! 1. **Check:** the block's body is resolved and type-checked as a
//!    compile-time context ([`evaluation::check_block`]), with the block on
//!    the active stack as one level of nesting. If the block has syntax
//!    errors of its own or its check reports an error, the block is **not
//!    performed**; its outcome holds the check's diagnostics.
//! 2. **Run:** `begin` on the program store for the block's module, build
//!    the block's evaluation unit `comptime@L:C` and run it with the
//!    interpreter on the active stack with fresh budgets
//!    ([`evaluation::run_block`]).
//! 3. **Finish:** `commit` if the run succeeded, `roll_back` otherwise. The
//!    outcome is recorded, and the internal revision advances. A commit
//!    discards nothing by itself; a rollback is the reverse edits, which
//!    discard the results that read their keys (decision
//!    0027-dependency-tracking-and-invalidation, §5).
//!
//! A canceled run rolls back, records no outcome and leaves the blocks
//! before it committed; the next query runs it again from the start.
//!
//! A module-level block's registrations of hooks belong to its transaction:
//! they join the module's hook table when it commits. When the walk has
//! passed a declared class's last member, and when a module-level block
//! that injected classes commits, the event "class complete" runs the
//! hooks of each class ([`crate::hooks`]; decision
//! 0026-initialization-hooks-and-edit-ownership, §6, §7), each in its own
//! transaction like a block.
//!
//! A block on a cycle of requests across modules is doomed (see
//! [`scheduler`]): it is rolled back without a
//! diagnostic of its own and without kept diagnostics, and if its check
//! already doomed it, it does not run; the diagnostics of its check stay.
//!
//! # Transactional view
//!
//! The analysis that a block's check and run request reads the program
//! store as it stands (decision 0014-transactions-and-compile-time-blocks,
//! §5): the committed injections of the earlier blocks and the uncommitted
//! ones of the running block. Every injection
//! ([`Construction::with_program_store`]), commit and rollback, also in a
//! nested construction, and the end of the construction once more, advance
//! the internal revision: the next read takes a new snapshot of the store.
//! The results of the construction live in one analysis, each with its
//! dependency record (decision 0027-dependency-tracking-and-invalidation,
//! §7; see [`crate::tracking`]); an event discards only those that read a
//! key it changed. The active stack, its pending cycles and this
//! construction record are never discarded. While the program is
//! constructed, a function's BIR function ID is its arena index, which an
//! injection does not change (see [`ProgramTable`](crate::bir::ProgramTable)).
//!
//! When a run fails, the diagnostics of the functions that the block itself
//! injected are taken into its outcome before the rollback detaches them,
//! and the diagnostics of the other code that it requested are kept: those
//! of the functions whose BIR it read, for a static function of a created
//! type those of its body checked for the type (decision
//! 0022-factories-and-identity, §6), of the header sites that its check
//! or run requested (owner preference on #332) and of its nested
//! evaluations, also when the block is not performed (owner preference 2
//! on #336). What it requested is the set of results that its unit's
//! dependency record holds and that are still valid when it ends (decision
//! 0027-dependency-tracking-and-invalidation, §9). The fields
//! fixed during a run record their types and diagnostics the same way;
//! [`kept`](crate::kept) reports both after the last block.

use std::cell::{Cell, OnceCell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::OnceLock;

use backseat_ast::{
    Ast, AstError, ClassId, ComptimeBlockId, DeclId, FieldId, MemberId, ModuleId, NodeId, Origin,
    Provenance, comptime_name,
};
use backseat_base::{Span, TextRange, TextSize};
use backseat_diagnostics::{Diagnostic, Severity};
use backseat_ir::Function;

use crate::database::{Database, naming_decls, span_owns_error};
use crate::evaluation::{self, BlockRunResult, Canceled, EvaluationInternalError};
use crate::initialization::{Hooks, Registration};
use crate::inject::{injected_at, injected_functions, label_injected};
use crate::module::AllModules;
use crate::naming;
use crate::resolve::node_span;
use crate::scheduler::{self, Scheduler, Unit};
use crate::scope::{field_types, program_functions};
use crate::tracking::Key;
use crate::ty::Type;

/// The keyword that starts a compile-time block.
const COMPTIME_KEYWORD: &str = "comptime";

/// The outcome of one compile-time block in the construction of the program
/// (decision 0014-transactions-and-compile-time-blocks, §3, §7; see
/// [`Database::block_outcomes`]).
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct BlockOutcome {
    /// The block.
    block: ComptimeBlockId,
    /// Whether the block was committed, rolled back or not performed.
    result: BlockResult,
    /// The diagnostics that the outcome reports.
    diagnostics: Vec<Diagnostic>,
    /// The `E0005` diagnostics of the checks of the functions whose BIR the
    /// failed run requested.
    kept: Vec<Diagnostic>,
    /// The evaluation unit of the block, if it was built.
    unit: Option<Rc<Function>>,
}

impl BlockOutcome {
    /// The block.
    #[must_use]
    pub const fn block(&self) -> ComptimeBlockId {
        self.block
    }

    /// Whether the block was committed, rolled back or not performed.
    #[must_use]
    pub const fn result(&self) -> &BlockResult {
        &self.result
    }

    /// The diagnostics that the outcome reports, part of
    /// [`Database::diagnostics`]: the diagnostics of the check of the
    /// block's body (a block that is not performed), or the failure of its
    /// run at the block (`E0042`, `E0043` or `E0044`). A run that fails
    /// because a function it needs has errors or is on a compile-time cycle
    /// reports nothing here: the cause is reported where it is (decision
    /// 0014-transactions-and-compile-time-blocks, §7). A failed run also
    /// reports here the diagnostics about the functions that the block
    /// injected and its rollback detached, with the injection labels,
    /// since the analysis of the program never sees these functions.
    #[must_use]
    pub fn diagnostics(&self) -> &[Diagnostic] {
        &self.diagnostics
    }

    /// The error diagnostics of the code that the run of a failed block, or
    /// the check of a block that is not performed, requested (decision
    /// 0016-token-sequences-and-inject, §8, owner preference 2 on #336): of
    /// the checks of the functions whose BIR it requested, of the header
    /// sites it evaluated and of its nested evaluations, except those of the
    /// code that the block injected and the block's own. They are not part
    /// of [`BlockOutcome::diagnostics`]: after the last block, each one is
    /// reported with the label "needed when this compile-time block runs"
    /// unless the analysis of the constructed program reports the same code
    /// at the same place (see the [crate
    /// documentation](crate#kept-diagnostics)).
    #[must_use]
    pub fn kept_diagnostics(&self) -> &[Diagnostic] {
        &self.kept
    }

    /// The evaluation unit `comptime@L:C` of the block, a zero-parameter
    /// function returning `Unit`, if it was built: a block that is not
    /// performed because of its check, or whose unit calls a function whose
    /// signature has errors, has none.
    #[must_use]
    pub const fn unit(&self) -> Option<&Rc<Function>> {
        self.unit.as_ref()
    }
}

/// Whether a compile-time block was committed, rolled back or not
/// performed (decision 0014-transactions-and-compile-time-blocks, §3).
#[derive(Clone, PartialEq, Eq, Debug)]
#[non_exhaustive]
pub enum BlockResult {
    /// The run succeeded, and its transaction was committed.
    Committed,
    /// The run failed, and its transaction was rolled back.
    RolledBack {
        /// The declarations that the transaction had attached to the file
        /// root and that the rollback detached; they stay in the program
        /// store with their IDs: the functions that the block injected.
        detached: Vec<DeclId>,
        /// Why the run failed.
        failure: BlockFailure,
    },
    /// The block was not run: its body has errors of its own (see
    /// [`BlockOutcome::diagnostics`]), or it calls a function whose
    /// signature has errors.
    NotPerformed,
}

impl BlockResult {
    /// The outcome in words, as `backseat dump ast` shows it on the
    /// block's line: `committed`, `rolled back` or `not performed`.
    #[must_use]
    pub const fn description(&self) -> &'static str {
        match self {
            Self::Committed => "committed",
            Self::RolledBack { .. } => "rolled back",
            Self::NotPerformed => "not performed",
        }
    }
}

/// Why the run of a compile-time block failed.
#[derive(Clone, PartialEq, Eq, Debug)]
#[non_exhaustive]
pub enum BlockFailure {
    /// An uncaught execution failure of the program: an exhausted budget or
    /// nesting limit, reported at the block, or a function the run needs
    /// that has errors or is on a compile-time cycle, reported where it is.
    Failed,
    /// A violated compiler invariant; [`Database::bir`] reports it as an
    /// internal error.
    Internal(EvaluationInternalError),
}

/// What the running block injected last, after which its next injection
/// is inserted: a declaration of the file root, or a member of its class
/// (decision 0021-reflection, §11).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Injection {
    /// A declaration of the file root.
    Decl(DeclId),
    /// A member of the block's class.
    Member(MemberId),
}

/// The record of a field's fixed type (decision 0021-reflection, §9).
#[derive(Clone, Debug)]
pub(crate) struct FieldRecord {
    /// The fixed type, the error type if fixing it failed.
    pub(crate) ty: Type,
    /// The diagnostics of the fixing within the field's type position
    /// (`E0006`, `E0007`, a failed evaluation, `E0041`), reported with the
    /// constructed program.
    pub(crate) diagnostics: Vec<Diagnostic>,
    /// The other diagnostics of the checks and evaluations that the fixing
    /// requested, kept for the report after the last block (owner
    /// preference 2 on #336).
    pub(crate) kept: Vec<Diagnostic>,
    /// The evaluation unit `type@L:C` of a site, if it was built.
    pub(crate) unit: Option<Rc<Function>>,
    /// The number of blocks that had finished when the type was fixed.
    pub(crate) point: usize,
}

/// One step of the construction walk of a module (decision
/// 0021-reflection, §9; decision 0026-initialization-hooks-and-edit-ownership,
/// §6).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Step {
    /// Run a compile-time block; for a module-level block, then raise the
    /// event "class complete" of each class that it injected.
    Block(ComptimeBlockId),
    /// Fix the type of a written field.
    Field(FieldId),
    /// Raise the event "class complete" of a declared class, after its
    /// last member.
    Complete(ClassId),
}

/// The record of the action "construct the program" in one revision.
#[derive(Default, Debug)]
pub(crate) struct Construction {
    /// The program store while the action runs: a copy of the input, made
    /// when the action starts. Analysis reads it through a shared snapshot
    /// per internal revision ([`snapshot`](Self::snapshot)), so an edit
    /// copies it if a snapshot still shares it.
    store: RefCell<Option<Rc<Ast>>>,
    /// The outcomes of the blocks that have run so far, in source order.
    outcomes: RefCell<Vec<BlockOutcome>>,
    /// Whether the action is running, so that a query during a block's run
    /// does not start it again.
    running: Cell<bool>,
    /// The last declaration that the running block injected, after which
    /// its next injection is inserted (decision
    /// 0014-transactions-and-compile-time-blocks, §8, step 3).
    last_injected: Cell<Option<Injection>>,
    /// The spans of the tokens of each injected declaration or member that
    /// lie outside its own span, taken over from other literals (decision
    /// 0021-reflection, §8), so that diagnostics there get the injection
    /// labels too.
    foreign_spans: RefCell<HashMap<NodeId, Vec<Span>>>,
    /// The record of each field whose type is fixed (decision
    /// 0021-reflection, §9).
    fields: RefCell<HashMap<FieldId, FieldRecord>>,
    /// While a block's transaction is active, the fields recorded in it,
    /// whose records a rollback discards.
    field_journal: RefCell<Option<Vec<FieldId>>>,
    /// The fields on a cycle of fixings that are still being fixed, with
    /// the diagnostic `E0041` at the one that reports it.
    cycles: RefCell<HashMap<FieldId, Option<Diagnostic>>>,
    /// The constructed program and the outcomes of all blocks, once the
    /// action has run to its end.
    finished: OnceLock<(Ast, Vec<BlockOutcome>)>,
    /// The states of the modules, the requests waiting on nested
    /// constructions and the cycles across modules.
    scheduler: Scheduler,
    /// The hook tables and the diagnostics of the initializations, once
    /// they are checked, before any module is constructed (decision
    /// 0026-initialization-hooks-and-edit-ownership, §5).
    hooks: OnceCell<Hooks>,
    /// The registrations of the committed module-level blocks of each
    /// module, in the order of the blocks' runs, each block's in the order
    /// of its statements: the rest of its hook table (§5).
    registered: RefCell<HashMap<ModuleId, Vec<Registration>>>,
    /// The registrations of the running block, in its transaction (§3):
    /// appended to its module's table when it commits, dropped otherwise.
    pending: RefCell<Vec<Registration>>,
    /// The record of the hook runs (see [`crate::hooks`]).
    pub(crate) hook_record: crate::hooks::HookRecord,
    /// The blocks in the order their runs started, for tests.
    #[cfg(test)]
    runs: RefCell<Vec<ComptimeBlockId>>,
    /// The initializations in the order their checks started, and the
    /// blocks and hook runs (each by its class) in the order their runs
    /// started, for tests.
    #[cfg(test)]
    trace: RefCell<Vec<NodeId>>,
}

impl Construction {
    /// The constructed program, or `None` if the action has not run to its
    /// end.
    pub(crate) fn program(&self) -> Option<&Ast> {
        self.finished.get().map(|(program, _)| program)
    }

    /// The outcomes of all blocks, or `None` if the action has not run to
    /// its end.
    pub(crate) fn outcomes(&self) -> Option<&[BlockOutcome]> {
        self.finished.get().map(|(_, outcomes)| outcomes.as_slice())
    }

    /// The scheduler of the construction.
    pub(crate) const fn scheduler(&self) -> &Scheduler {
        &self.scheduler
    }

    /// Whether the action runs: it has started and not run to its end.
    pub(crate) fn is_running(&self) -> bool {
        self.running.get() && self.finished.get().is_none()
    }

    /// Sets aside the state of the running block's or hook's transaction
    /// (its last injection, its field journal and its registrations) for a
    /// nested construction, whose blocks and hooks have transactions of
    /// their own.
    pub(crate) fn suspend(&self) -> Suspended {
        Suspended {
            last_injected: self.last_injected.take(),
            field_journal: self.field_journal.take(),
            pending: self.pending.take(),
        }
    }

    /// Restores the state that [`suspend`](Self::suspend) set aside.
    pub(crate) fn resume(&self, suspended: Suspended) {
        self.last_injected.set(suspended.last_injected);
        self.field_journal.replace(suspended.field_journal);
        self.pending.replace(suspended.pending);
    }

    /// The hook table of the module `module` as it stands (decision
    /// 0026-initialization-hooks-and-edit-ownership, §5): the registrations
    /// of its initialization, then those of its committed module-level
    /// blocks.
    pub(crate) fn table(&self, module: ModuleId) -> Vec<Registration> {
        let mut table = self.hooks().table(module).to_vec();
        if let Some(registered) = self.registered.borrow().get(&module) {
            table.extend(registered.iter().cloned());
        }
        table
    }

    /// The registrations of the running block so far, in its transaction.
    pub(crate) fn pending(&self) -> Vec<Registration> {
        self.pending.borrow().clone()
    }

    /// Records `registration` in the running block's transaction.
    pub(crate) fn add_pending(&self, registration: Registration) {
        self.pending.borrow_mut().push(registration);
    }

    /// Ends the registrations of the transaction of the block `block`
    /// (decision 0026-initialization-hooks-and-edit-ownership, §3): appends
    /// them to its module's hook table if it commits, in statement order,
    /// and drops them otherwise.
    fn end_registrations(&self, db: &Database, block: ComptimeBlockId, commit: bool) {
        let pending = self.pending.take();
        if commit && let Some(module) = db.program_now().module_of(block) {
            self.registered
                .borrow_mut()
                .entry(module)
                .or_default()
                .extend(pending);
        }
    }

    /// The blocks in the order their runs started in this revision.
    #[cfg(test)]
    pub(crate) fn runs(&self) -> Vec<ComptimeBlockId> {
        self.runs.borrow().clone()
    }

    /// The initializations in the order their checks started, and the
    /// blocks and hook runs (each by its class) in the order their runs
    /// started in this revision, in one sequence.
    #[cfg(test)]
    pub(crate) fn trace(&self) -> Vec<NodeId> {
        self.trace.borrow().clone()
    }

    /// Records in the trace that a hook run for `class` starts.
    #[cfg(test)]
    pub(crate) fn trace_hook_run(&self, class: ClassId) {
        self.trace.borrow_mut().push(class.into());
    }

    /// The hook tables and the diagnostics of the initializations, empty
    /// before they are checked.
    pub(crate) fn hooks(&self) -> &Hooks {
        self.hooks.get_or_init(Hooks::default)
    }

    /// The outcomes recorded so far, also before the action has run to its
    /// end.
    #[cfg(test)]
    pub(crate) fn recorded(&self) -> Vec<BlockOutcome> {
        self.outcomes()
            .map_or_else(|| self.outcomes.borrow().clone(), <[_]>::to_vec)
    }

    /// The last declaration or member that the running block injected, if
    /// it injected one.
    pub(crate) const fn last_injected(&self) -> Option<Injection> {
        self.last_injected.get()
    }

    /// Records `injection` as the last declaration or member that the
    /// running block injected.
    pub(crate) fn set_last_injected(&self, injection: Injection) {
        self.last_injected.set(Some(injection));
    }

    /// Records the spans `spans` of the tokens of the injected declaration
    /// or member `node` that lie outside its own span.
    pub(crate) fn set_foreign_spans(&self, node: NodeId, spans: Vec<Span>) {
        if !spans.is_empty() {
            self.foreign_spans.borrow_mut().insert(node, spans);
        }
    }

    /// The spans of the tokens of the injected declaration or member `node`
    /// that lie outside its own span (see
    /// [`set_foreign_spans`](Self::set_foreign_spans)).
    pub(crate) fn foreign_spans(&self, node: NodeId) -> Vec<Span> {
        self.foreign_spans
            .borrow()
            .get(&node)
            .cloned()
            .unwrap_or_default()
    }

    /// Whether the block `block` has finished: it has an outcome, or the
    /// action has run to its end (decision 0021-reflection, §10).
    pub(crate) fn is_finished(&self, block: ComptimeBlockId) -> bool {
        self.finished.get().is_some()
            || self
                .outcomes
                .borrow()
                .iter()
                .any(|outcome| outcome.block == block)
    }

    /// The number of blocks that have finished so far.
    pub(crate) fn point(&self) -> usize {
        self.finished.get().map_or_else(
            || self.outcomes.borrow().len(),
            |(_, outcomes)| outcomes.len(),
        )
    }

    /// The record of the field `field`, if its type is fixed.
    pub(crate) fn field_record(&self, field: FieldId) -> Option<FieldRecord> {
        self.fields.borrow().get(&field).cloned()
    }

    /// Records `record` for the field `field`, in the active transaction if
    /// there is one.
    pub(crate) fn record_field(&self, field: FieldId, record: FieldRecord) {
        self.fields.borrow_mut().insert(field, record);
        if let Some(journal) = self.field_journal.borrow_mut().as_mut() {
            journal.push(field);
        }
    }

    /// Records the fields `fields` as a cycle of fixings, with its
    /// diagnostic at the first of them.
    pub(crate) fn mark_cycle(&self, fields: &[FieldId], diagnostic: Diagnostic) {
        let mut cycles = self.cycles.borrow_mut();
        let mut diagnostic = Some(diagnostic);
        for &field in fields {
            cycles.entry(field).or_insert_with(|| diagnostic.take());
        }
    }

    /// If the field `field` is on a cycle of fixings, ends that and returns
    /// the cycle's diagnostic if this field reports it (no diagnostic if
    /// another field of the cycle does); `None` if it is on no cycle.
    pub(crate) fn forget_cycle(&self, field: FieldId) -> Option<Vec<Diagnostic>> {
        self.cycles
            .borrow_mut()
            .remove(&field)
            .map(|diagnostic| diagnostic.into_iter().collect())
    }

    /// Starts the records of the transaction of a hook run: no injection
    /// yet, an empty field journal.
    pub(crate) fn start_hook_records(&self) {
        self.last_injected.set(None);
        self.field_journal.replace(Some(Vec::new()));
    }

    /// Ends the transaction of a hook run: commits it if `commit`, rolls it
    /// back otherwise, and ends its field records.
    ///
    /// # Errors
    ///
    /// Returns the error of the program store.
    pub(crate) fn end_hook_transaction(&self, db: &Database, commit: bool) -> Result<(), AstError> {
        let ended = if commit {
            self.with_store(db, Ast::commit)
        } else {
            self.with_store(db, Ast::roll_back).map(|_| ())
        };
        self.end_field_records(db, commit);
        ended
    }

    /// Ends the field records of a block's transaction: keeps them on
    /// commit and discards them on rollback (decision 0021-reflection, §9),
    /// which changes the key of each discarded record (decision
    /// 0027-dependency-tracking-and-invalidation, §4).
    fn end_field_records(&self, db: &Database, commit: bool) {
        let journal = self.field_journal.borrow_mut().take().unwrap_or_default();
        if !commit {
            for field in journal {
                if self.fields.borrow_mut().remove(&field).is_some() {
                    db.tracker().change(Key::Field(field));
                }
            }
        }
    }

    /// Applies `edit` to the program store while the action runs, or
    /// returns `None` if there is no store.
    ///
    /// The caller advances the internal revision after an edit (decision
    /// 0014-transactions-and-compile-time-blocks, §5).
    pub(crate) fn with_program_store<T>(&self, edit: impl FnOnce(&mut Ast) -> T) -> Option<T> {
        self.store.borrow_mut().as_mut().map(Rc::make_mut).map(edit)
    }

    /// Applies `edit` to the program store, which is made from the input
    /// first if it does not exist yet.
    fn with_store<T>(&self, db: &Database, edit: impl FnOnce(&mut Ast) -> T) -> T {
        let mut store = self.store.borrow_mut();
        edit(Rc::make_mut(
            store.get_or_insert_with(|| Rc::new(db.ast().clone())),
        ))
    }

    /// The program store as it stands, shared, for the analysis of the
    /// current internal revision; a copy of the input if the action has not
    /// started.
    pub(crate) fn snapshot(&self, db: &Database) -> Rc<Ast> {
        self.store
            .borrow()
            .as_ref()
            .map_or_else(|| Rc::new(db.ast().clone()), Rc::clone)
    }
}

/// The state of a block's transaction that a nested construction sets
/// aside (see [`Construction::suspend`]).
#[derive(Debug)]
pub(crate) struct Suspended {
    /// The last declaration or member that the running block injected.
    last_injected: Option<Injection>,
    /// The fields recorded in the running block's transaction.
    field_journal: Option<Vec<FieldId>>,
    /// The registrations of the running block.
    pending: Vec<Registration>,
}

/// Runs the action "construct the program" to its end, unless it has done
/// so in this revision or is running: the scheduler constructs every
/// module that is not Finalized yet, in module-path order (see
/// [`scheduler`]).
///
/// # Errors
///
/// Returns [`Canceled`] if the cancellation flag is set before a block
/// starts or while it runs. The canceled block is rolled back and has no
/// outcome; the blocks before it keep theirs.
pub(crate) fn construct(db: &Database) -> Result<(), Canceled> {
    let construction = db.construction();
    if construction.finished.get().is_some() || construction.running.get() {
        return Ok(());
    }
    construction.running.set(true);
    let result = construct_modules(db);
    construction.running.set(false);
    result
}

/// Constructs the modules and finishes the construction.
///
/// # Errors
///
/// Returns [`Canceled`] if a block is canceled.
fn construct_modules(db: &Database) -> Result<(), Canceled> {
    let construction = db.construction();
    construction.with_store(db, |_| ());
    db.begin_tracking();
    scheduler::construct_all(db)?;
    // The uses that no evaluation checked expand now, so that the
    // constructed program holds every expansion (decision 0034, §4, §8).
    crate::expansion::expand_all(db)?;
    let program = construction.store.borrow_mut().take().map_or_else(
        || db.ast().clone(),
        |store| Rc::try_unwrap(store).unwrap_or_else(|shared| (*shared).clone()),
    );
    let outcomes = construction.outcomes.take();
    // The action runs to its end once per revision; `finished` is empty.
    let _ = construction.finished.set((program, outcomes));
    // The analysis of the constructed program starts empty (see
    // `Database::program_now`) and records nothing.
    db.advance_internal_revision();
    db.tracker().set_active(false);
    Ok(())
}

/// Checks every initialization and records the hook tables, once per
/// revision, before any module is constructed (decision
/// 0026-initialization-hooks-and-edit-ownership, §5; see
/// [`crate::initialization`]).
pub(crate) fn check_initializations(db: &Database) {
    let construction = db.construction();
    if construction.hooks.get().is_some() {
        return;
    }
    let hooks = crate::initialization::check_all(db, &mut |init| {
        #[cfg(test)]
        construction.trace.borrow_mut().push(init.into());
        #[cfg(not(test))]
        let _ = init;
    });
    // Checked once per revision; `hooks` is empty.
    let _ = construction.hooks.set(hooks);
}

/// Runs the step `step` of a module's walk: runs a block that has not
/// finished and records its outcome, or fixes a field's type.
///
/// # Errors
///
/// Returns [`Canceled`] if the block or the fixing is canceled.
pub(crate) fn run_step(db: &Database, step: Step) -> Result<(), Canceled> {
    // A step of a nested construction runs inside the requester's
    // operations; what it reads is its own (decision
    // 0027-dependency-tracking-and-invalidation, §8).
    let tracker = db.tracker();
    let (result, _) = tracker.capture(|| step_of_walk(db, step));
    result
}

/// Runs the step `step` of a module's walk (see [`run_step`]).
///
/// # Errors
///
/// Returns [`Canceled`] if the block or the fixing is canceled.
fn step_of_walk(db: &Database, step: Step) -> Result<(), Canceled> {
    let construction = db.construction();
    match step {
        Step::Block(block) => {
            if !construction.is_finished(block) {
                let outcome = run_block(db, block)?;
                construction.outcomes.borrow_mut().push(outcome);
                // The block has finished: the state of its class moves on
                // (decision 0021-reflection, §10).
                db.advance_internal_revision();
            }
            // The classes that a module-level block injected complete when
            // it commits, in injection order (decision
            // 0026-initialization-hooks-and-edit-ownership, §6); a resumed
            // walk continues with the first that is not complete.
            for class in crate::hooks::injected_classes(db, block) {
                crate::hooks::complete(db, class)?;
            }
        }
        // Fixing a field at its walk step is a unit without a transaction:
        // its context-dependent results end with the step (decision
        // 0027-dependency-tracking-and-invalidation, §6).
        Step::Field(field) => {
            db.tracker()
                .unit(|| evaluation::fix_field_at_root(db, field))?;
        }
        Step::Complete(class) => crate::hooks::complete(db, class)?,
    }
    Ok(())
}

/// The steps of the construction walk of the module `module` of the input
/// `ast` (decision 0021-reflection, §9): its declarations in source order,
/// a module-level block run, a declared class walked in member order, each
/// written field fixed and each class-level block run, and then its event
/// "class complete" raised (decision
/// 0026-initialization-hooks-and-edit-ownership, §6); functions and
/// extern declarations are skipped. The `core` library has no steps: it
/// declares the intrinsic types and functions only, which are complete
/// from the start.
pub(crate) fn steps(ast: &Ast, module: ModuleId) -> Vec<Step> {
    let mut steps = Vec::new();
    if crate::library::is_core(ast, module) {
        return steps;
    }
    for decl in ast.decls(module) {
        match decl {
            DeclId::ComptimeBlock(block) => steps.push(Step::Block(block)),
            DeclId::Class(class) => {
                let Some(node) = ast.class(class).filter(|class| !class.is_anonymous()) else {
                    continue;
                };
                for &member in node.members() {
                    match member {
                        MemberId::Field(field) => steps.push(Step::Field(field)),
                        MemberId::ComptimeBlock(block) => steps.push(Step::Block(block)),
                        MemberId::Function(_) => {}
                    }
                }
                steps.push(Step::Complete(class));
            }
            DeclId::Function(_) | DeclId::ExternFunction(_) => {}
        }
    }
    steps
}

/// Begins the transaction of the block `block` in the program store: one
/// of its module, beside those of the blocks that wait for the nested
/// construction it belongs to (decision
/// 0025-modules-imports-and-the-scheduler, §14).
fn begin(db: &Database, block: ComptimeBlockId) -> Result<(), AstError> {
    begin_run(db, Origin::Block(block))
}

/// Begins the transaction of the run `run` of a block or hook in the
/// program store, one of the run's module (see [`run_module`]).
pub(crate) fn begin_run(db: &Database, run: Origin) -> Result<(), AstError> {
    let module = run_module(db.program_now(), run);
    let node: NodeId = match run {
        Origin::Block(block) => block.into(),
        Origin::Hook { class, .. } | Origin::Attribute { class, .. } => class.into(),
    };
    db.construction().with_store(db, |ast| {
        module.map_or_else(
            || Err(AstError::UnknownNode { node }),
            |module| ast.begin(module),
        )
    })
}

/// Checks the body of the block of `outcome` and returns whether the block
/// runs; if not, `outcome` is complete: not performed with the check's
/// diagnostics, or failed without a diagnostic of its own if its check is on
/// a cycle across modules (decision 0025-modules-imports-and-the-scheduler,
/// §14).
///
/// # Errors
///
/// Returns [`Canceled`] if the check is canceled.
fn check(db: &Database, outcome: &mut BlockOutcome) -> Result<bool, Canceled> {
    let block = outcome.block;
    // The header sites of the functions that the block calls are evaluated
    // first, as part of its run (owner preference on #332).
    evaluation::check_block(db, block, &mut outcome.diagnostics)?;
    if db.construction().scheduler().is_doomed(Unit::block(block)) {
        outcome.result = BlockResult::RolledBack {
            detached: Vec::new(),
            failure: BlockFailure::Failed,
        };
        return Ok(false);
    }
    let has_errors = outcome
        .diagnostics
        .iter()
        .any(|diagnostic| diagnostic.severity() == Severity::Error)
        || block_has_own_syntax_errors(db, block);
    if has_errors {
        outcome.kept = kept_diagnostics(db, Origin::Block(block), &outcome.diagnostics);
        return Ok(false);
    }
    Ok(true)
}

/// What a block's or hook's run leaves to its outcome before its
/// transaction ends (see [`end_of_run`]).
pub(crate) struct EndOfRun {
    /// The kept diagnostics of a failed or not performed run.
    pub(crate) kept: Vec<Diagnostic>,
    /// The diagnostics about the members that a failed run injected, which
    /// the rollback detaches.
    pub(crate) detached: Vec<Diagnostic>,
    /// Whether taking the detached diagnostics was canceled.
    pub(crate) canceled: bool,
}

/// Takes, in the transaction's state of the run `run` that ended with
/// `result`, what its outcome keeps: the diagnostics about the members it
/// injected if it failed, before the rollback discards them, and its kept
/// diagnostics if it failed or was not performed. A run that failed on a
/// cycle across modules (`doomed`) keeps nothing.
pub(crate) fn end_of_run(
    db: &Database,
    run: Origin,
    result: &BlockRunResult,
    doomed: bool,
) -> EndOfRun {
    let mut ended = EndOfRun {
        kept: Vec::new(),
        detached: Vec::new(),
        canceled: false,
    };
    if doomed {
        return ended;
    }
    match result {
        BlockRunResult::Failed(own) => {
            match detached_diagnostics(db, run) {
                Ok(diagnostics) => ended.detached = diagnostics,
                Err(Canceled) => ended.canceled = true,
            }
            ended.kept = kept_diagnostics(db, run, own);
        }
        BlockRunResult::NotPerformed => ended.kept = kept_diagnostics(db, run, &[]),
        BlockRunResult::Succeeded | BlockRunResult::Internal(_) | BlockRunResult::Canceled => {}
    }
    ended
}

/// Checks, runs and finishes the block `block` (see the
/// [module documentation](self)).
///
/// # Errors
///
/// Returns [`Canceled`] if the flag is set before the block starts or
/// while it runs; its transaction is then rolled back.
fn run_block(db: &Database, block: ComptimeBlockId) -> Result<BlockOutcome, Canceled> {
    #[cfg(test)]
    db.evaluation_state().reach_block(db, block);
    if db.execution_policy().cancellation.is_canceled() {
        return Err(Canceled);
    }
    // The check and the run are one unit: its dependency record holds what
    // it read, from which its kept diagnostics come, and its
    // context-dependent results end with its transaction (decision
    // 0027-dependency-tracking-and-invalidation, §6, §9).
    db.tracker().unit(|| run_unit_of_block(db, block))
}

/// Checks, runs and finishes the block `block` as a unit of its own (see
/// [`run_block`]).
///
/// # Errors
///
/// Returns [`Canceled`] if the flag is set while the block runs; its
/// transaction is then rolled back.
fn run_unit_of_block(db: &Database, block: ComptimeBlockId) -> Result<BlockOutcome, Canceled> {
    let construction = db.construction();
    let mut outcome = BlockOutcome {
        block,
        result: BlockResult::NotPerformed,
        diagnostics: Vec::new(),
        kept: Vec::new(),
        unit: None,
    };
    if !check(db, &mut outcome)? {
        return Ok(outcome);
    }
    let scheduler = construction.scheduler();
    let name = block_name(db, block);
    let internal = |error: AstError| BlockResult::RolledBack {
        detached: Vec::new(),
        failure: BlockFailure::Internal(EvaluationInternalError::Transaction {
            unit: name.clone(),
            error,
        }),
    };
    if let Err(error) = begin(db, block) {
        outcome.result = internal(error);
        return Ok(outcome);
    }
    #[cfg(test)]
    {
        construction.runs.borrow_mut().push(block);
        construction.trace.borrow_mut().push(block.into());
    }
    construction.last_injected.set(None);
    construction.field_journal.replace(Some(Vec::new()));
    construction.pending.replace(Vec::new());
    let run = evaluation::run_block(db, block, &name);
    outcome.unit = run.unit;
    // A block on a cycle across modules fails without a diagnostic of its
    // own (decision 0025-modules-imports-and-the-scheduler, §14).
    let doomed =
        scheduler.is_doomed(Unit::block(block)) && !matches!(run.result, BlockRunResult::Canceled);
    let run_result = if doomed {
        BlockRunResult::Failed(Vec::new())
    } else {
        run.result
    };
    let commit = matches!(run_result, BlockRunResult::Succeeded);
    let ended = end_of_run(db, Origin::Block(block), &run_result, doomed);
    outcome.kept = ended.kept;
    let finished = if commit {
        construction
            .with_store(db, Ast::commit)
            .map(|()| Vec::new())
    } else {
        construction
            .with_store(db, Ast::roll_back)
            .map(|rolled_back| rolled_back.detached)
    };
    construction.end_field_records(db, commit);
    construction.end_registrations(db, block, commit);
    // A commit discards nothing by itself; a rollback is the reverse edits
    // (decision 0027-dependency-tracking-and-invalidation, §5), whose keys
    // the advance finds changed.
    db.advance_internal_revision();
    if ended.canceled {
        return Err(Canceled);
    }
    let failure = match run_result {
        BlockRunResult::Canceled => return Err(Canceled),
        BlockRunResult::Succeeded => None,
        BlockRunResult::NotPerformed => {
            outcome.result = match finished {
                Ok(_) => BlockResult::NotPerformed,
                Err(error) => internal(error),
            };
            return Ok(outcome);
        }
        BlockRunResult::Failed(diagnostics) => {
            outcome.diagnostics.extend(diagnostics);
            outcome.diagnostics.extend(ended.detached);
            Some(BlockFailure::Failed)
        }
        BlockRunResult::Internal(error) => Some(BlockFailure::Internal(error)),
    };
    outcome.result = match (finished, failure) {
        (Err(error), _) => internal(error),
        (Ok(_), None) => BlockResult::Committed,
        (Ok(detached), Some(failure)) => BlockResult::RolledBack { detached, failure },
    };
    Ok(outcome)
}

/// The error diagnostics of the checks of the functions whose BIR the run
/// `run` of a block or hook requested, for a static function of a created
/// type of its body checked for the type, of the header sites that its check
/// or run evaluated, and of the evaluations nested in its run, except
/// those of the code that the run injected, which [`detached_diagnostics`]
/// reports, and `own`, the run's own (owner preference 2 on #336,
/// extending decision 0016-token-sequences-and-inject, §8).
///
/// What the run requested is the set of results that it read, from the
/// dependency record of its unit, that are still valid now, before its
/// rollback detaches injected code (decision
/// 0027-dependency-tracking-and-invalidation, §9): the caller calls this in
/// the unit (see [`Tracker::unit`](crate::tracking::Tracker::unit)). A
/// request for a function with errors fails the run, and a header site
/// with errors is memoized as not performed.
pub(crate) fn kept_diagnostics(db: &Database, run: Origin, own: &[Diagnostic]) -> Vec<Diagnostic> {
    let program = db.program_now();
    let not_injected = |node: NodeId| {
        program
            .provenance(node)
            .and_then(Provenance::injection)
            .is_none_or(|(injector, _)| injector != run)
    };
    let injected = injected_functions(db, Some(run));
    let tracker = db.tracker();
    let read = evaluation::read_results(
        db,
        &tracker.current_record(),
        &tracker.current_diagnostics(),
    );
    let mut functions = read.functions;
    functions.retain(|&(function, _)| not_injected(function.into()));
    functions.sort_unstable();
    let mut sites = read.header_sites;
    sites.retain(|&type_expr| not_injected(type_expr.into()));
    sites.sort_unstable();
    let evaluations = read.diagnostics;
    let mut kept: Vec<Diagnostic> = Vec::new();
    let checks = functions
        .into_iter()
        .flat_map(|(function, instance)| db.read_check_diagnostics(function, instance))
        .chain(
            sites
                .into_iter()
                .flat_map(|type_expr| db.type_position_checks(type_expr).to_vec()),
        )
        .chain(evaluations.into_iter().filter(|diagnostic| {
            diagnostic
                .primary_label()
                .is_none_or(|label| injected_at(&injected, label.span()).is_none())
        }));
    for diagnostic in checks {
        if diagnostic.severity() == Severity::Error
            && !kept.contains(&diagnostic)
            && !own.contains(&diagnostic)
        {
            kept.push(diagnostic);
        }
    }
    kept
}

/// The diagnostics about the functions, extern functions and members that
/// the failed run `run` of a block or hook injected, which its rollback is
/// about to detach (decision 0014-transactions-and-compile-time-blocks, §7):
/// the diagnostics of their checks and of the evaluations in them, with the
/// injection labels.
///
/// Analysis of the program never sees these functions again, so without
/// them a run that failed because of an error in code that the block itself
/// injected would have no diagnostic.
///
/// # Errors
///
/// Returns [`Canceled`] if evaluating the header sites that the checks of
/// these functions need is canceled.
pub(crate) fn detached_diagnostics(
    db: &Database,
    run: Origin,
) -> Result<Vec<Diagnostic>, Canceled> {
    let program = db.program_now();
    let injected = injected_functions(db, Some(run));
    if injected.is_empty() {
        return Ok(Vec::new());
    }
    let injected_by_block = |node: NodeId| {
        program
            .provenance(node)
            .and_then(Provenance::injection)
            .is_some_and(|(injector, _)| injector == run)
    };
    let decls: Vec<DeclId> = program
        .all_decls()
        .filter(|&decl| injected_by_block(decl.into()))
        .collect();
    evaluation::ensure_decls(db, &decls)?;
    let functions = program_functions(program)
        .into_iter()
        .filter(|&function| injected_by_block(function.into()));
    for function in functions.clone() {
        evaluation::ensure_callable(db, crate::ty::Callable::Function(function))?;
    }
    let mut diagnostics: Vec<Diagnostic> = functions
        .flat_map(|function| db.own_check_diagnostics(function).to_vec())
        .chain(
            program
                .all_extern_functions()
                .filter(|&(function, _)| injected_by_block(function.into()))
                .flat_map(|(function, _)| db.own_extern_check_diagnostics(function).to_vec()),
        )
        .collect();
    diagnostics.extend(
        naming_decls(program)
            .into_iter()
            .filter(|&decl| injected_by_block(decl.into()))
            .flat_map(|decl| naming::check_decl(db, decl)),
    );
    // The fields that the block injected into a written class, with the
    // diagnostics of their fixings (decision 0021-reflection, §11).
    for (class, _) in program.all_classes() {
        if injected_by_block(class.into()) {
            continue;
        }
        for (field, _) in field_types(program, class) {
            if injected_by_block(field.into()) {
                diagnostics.extend(naming::check_field(db, field));
                if let Some(record) = db.field_record(field) {
                    diagnostics.extend(record.diagnostics);
                }
            }
        }
    }
    for (class, _) in program.all_classes() {
        if injected_by_block(class.into()) {
            for (field, _) in field_types(program, class) {
                if let Some(record) = db.field_record(field) {
                    diagnostics.extend(record.diagnostics);
                }
            }
        }
    }
    let tracker = db.tracker();
    diagnostics.extend(
        evaluation::read_results(
            db,
            &tracker.current_record(),
            &tracker.current_diagnostics(),
        )
        .diagnostics
        .into_iter()
        .filter(|diagnostic| {
            diagnostic
                .primary_label()
                .is_some_and(|label| injected_at(&injected, label.span()).is_some())
        }),
    );
    Ok(label_injected(db, &injected, diagnostics))
}

/// Whether the block `block` has syntax errors of its own: a syntax
/// diagnostic whose primary label lies within the block's span.
fn block_has_own_syntax_errors(db: &Database, block: ComptimeBlockId) -> bool {
    node_span(db, block.into()).is_some_and(|span| {
        db.syntax_diagnostics()
            .iter()
            .any(|diagnostic| span_owns_error(span, diagnostic))
    })
}

/// The name of the run `run`: `comptime@L:C` of a block, `Point::hook@L:C`
/// of a hook run (decision 0026-initialization-hooks-and-edit-ownership,
/// §9), `Point::attribute@L:C` of an attribute run (decision
/// 0036-attributes, §11), qualified by the module path in a project.
pub(crate) fn run_name(db: &Database, run: Origin) -> String {
    match run {
        Origin::Block(block) => block_name(db, block),
        Origin::Hook {
            registration,
            class,
        } => crate::hooks::hook_name(db, registration, class),
        Origin::Attribute { attribute, class } => {
            crate::attributes::unit_name(db, attribute, class)
        }
    }
}

/// The module of the run `run` in `ast`: the block's, or for a hook or
/// attribute run the module of its class, which registered the hook or
/// holds the attribute and owns its edits (decision
/// 0026-initialization-hooks-and-edit-ownership, §12; decision
/// 0036-attributes, §12).
pub(crate) fn run_module(ast: &Ast, run: Origin) -> Option<ModuleId> {
    match run {
        Origin::Block(block) => ast.module_of(block),
        Origin::Hook { class, .. } | Origin::Attribute { class, .. } => ast.module_of(class),
    }
}

/// The name `comptime@L:C` of the block `block` (decision
/// 0013-compile-time-blocks, §1).
pub(crate) fn block_name(db: &Database, block: ComptimeBlockId) -> String {
    node_span(db, block.into())
        .and_then(|span| db.line_index(span.file()))
        .map_or_else(
            || comptime_name(None),
            |lines| db.ast().comptime_block_name(block, lines),
        )
}

/// The span of the `comptime` keyword of the block `block`, the primary
/// label of the diagnostics of its run (decision
/// 0014-transactions-and-compile-time-blocks, §4), or the span of the whole
/// block if its text does not start with the keyword.
pub(crate) fn block_keyword_span(db: &Database, block: ComptimeBlockId) -> Option<Span> {
    let span = node_span(db, block.into())?;
    let start = span.range().start();
    let end = TextSize::try_from(COMPTIME_KEYWORD.len())
        .ok()
        .and_then(|length| start.checked_add(length))?;
    let keyword = Span::new(span.file(), TextRange::new(start, end));
    let is_keyword =
        end <= span.range().end() && db.source_text_of(keyword) == Some(COMPTIME_KEYWORD);
    Some(if is_keyword { keyword } else { span })
}

#[cfg(test)]
mod tests {
    use backseat_ast::lower;
    use backseat_base::SourceMap;
    use backseat_interpreter::ExecutionPolicy;

    use super::*;
    use crate::evaluation::CancelPoint;
    use crate::{BirBuildError, CheckedBir};

    /// A database whose input is `text`.
    fn database(text: &str) -> Database {
        let mut sources = SourceMap::new();
        let file = sources.add("test.bs", text).unwrap();
        let parse = backseat_syntax::parse(file, text).unwrap();
        Database::new(text, lower(&parse).unwrap(), parse.diagnostics().clone())
    }

    /// The blocks of the input of `db`, in source order.
    fn blocks(db: &Database) -> Vec<ComptimeBlockId> {
        db.ast().all_comptime_blocks().map(|(id, _)| id).collect()
    }

    /// The function named `name`.
    fn function(db: &Database, name: &str) -> backseat_ast::FunctionId {
        match db.lookup_now(name) {
            Some(crate::Definition::Function(id)) => id,
            other => panic!("`{name}` is not a function: {other:?}"),
        }
    }

    /// Three blocks that call `first`, `second` and `third`.
    const THREE: &str = "function first() ~> I32 { 1 }\nfunction second() ~> I32 { 2 }\n\
                         function third() ~> I32 { 3 }\n\
                         comptime { first(); }\ncomptime { second(); }\ncomptime { third(); }\n\
                         function main() ~> I32 { 0 }\n";

    #[test]
    fn blocks_run_once_in_source_order() {
        let db = database(THREE);
        assert_eq!(db.diagnostics().unwrap(), []);
        assert_eq!(db.construction().runs(), blocks(&db));
        // Further queries of the revision don't run any block again.
        assert!(matches!(db.bir().unwrap(), CheckedBir::Built(_)));
        db.block_outcomes().unwrap();
        db.evaluation_units().unwrap();
        assert_eq!(db.construction().runs(), blocks(&db));
    }

    #[test]
    fn a_block_runs_once_although_its_evaluation_would_be_deferred() {
        // With the limit 2, the evaluation of `f1` would start on a full
        // stack. Outside a block it would be deferred and the stack repeated;
        // the block's run is never repeated.
        let mut db = database(
            "function f0() ~> I32 {\n    comptime f1()\n}\n\
             function f1() ~> I32 {\n    comptime 1\n}\n\
             comptime { f0(); }\nfunction main() ~> I32 { 0 }\n",
        );
        db.set_execution_policy(ExecutionPolicy {
            max_evaluation_nesting: 2,
            ..ExecutionPolicy::default()
        });
        assert_eq!(db.diagnostics().unwrap().len(), 1);
        assert_eq!(db.construction().runs(), blocks(&db));
        // A new revision runs it again, once.
        db.set_execution_policy(ExecutionPolicy::default());
        assert_eq!(db.diagnostics().unwrap(), []);
        assert_eq!(db.construction().runs(), blocks(&db));
    }

    #[test]
    fn a_canceled_block_runs_again_from_the_start_and_earlier_blocks_stay_committed() {
        let db = database(THREE);
        let [b1, b2, b3] = blocks(&db)[..] else {
            panic!("three blocks expected");
        };
        // The flag is set while the second block runs, when the host has
        // served `second`.
        db.cancel_at(CancelPoint::Host(function(&db, "second")));
        assert_eq!(db.diagnostics(), Err(Canceled));
        assert_eq!(db.construction().runs(), [b1, b2]);
        let recorded = db.construction().recorded();
        assert_eq!(recorded.len(), 1);
        assert_eq!(recorded[0].block(), b1);
        assert_eq!(recorded[0].result(), &BlockResult::Committed);
        // The canceled run memoized nothing after the flag was set; the BIR of
        // `second`, built before, read nothing that the rollback changed, so it stays
        // (decision 0027-dependency-tracking-and-invalidation, §5).
        assert!(
            db.evaluation_state()
                .memoized_bir(function(&db, "second"))
                .is_some()
        );

        db.execution_policy().cancellation.reset();
        assert_eq!(db.diagnostics().unwrap(), []);
        assert_eq!(db.construction().runs(), [b1, b2, b2, b3]);
        let results: Vec<_> = db
            .block_outcomes()
            .unwrap()
            .iter()
            .map(|outcome| outcome.result().clone())
            .collect();
        assert_eq!(results, vec![BlockResult::Committed; 3]);
    }

    #[test]
    fn a_block_canceled_before_it_starts_does_not_run() {
        let db = database(THREE);
        let [b1, b2, b3] = blocks(&db)[..] else {
            panic!("three blocks expected");
        };
        db.cancel_at(CancelPoint::Block(b3));
        assert_eq!(db.program().map(|_| ()), Err(Canceled));
        assert_eq!(db.construction().runs(), [b1, b2]);
        db.execution_policy().cancellation.reset();
        let program = db.program().unwrap();
        let core = crate::library::core_module(program);
        let own = program
            .modules()
            .filter(|&module| Some(module) != core)
            .flat_map(|module| program.decls(module))
            .count();
        assert_eq!(own, 7);
        assert_eq!(db.construction().runs(), [b1, b2, b3]);
    }

    #[test]
    fn a_failed_transaction_is_an_internal_error() {
        // Only a compiler bug can leave a transaction active when a block
        // begins its own; simulate it.
        let db = database("comptime { }\nfunction main() ~> I32 { 0 }\n");
        let module = db.ast().modules().next().unwrap();
        db.construction()
            .with_store(&db, |ast| ast.begin(module))
            .unwrap();
        let [outcome] = db.block_outcomes().unwrap() else {
            panic!("one outcome expected");
        };
        let error = EvaluationInternalError::Transaction {
            unit: "comptime@1:1".to_owned(),
            error: AstError::TransactionActive,
        };
        assert_eq!(
            outcome.result(),
            &BlockResult::RolledBack {
                detached: Vec::new(),
                failure: BlockFailure::Internal(error.clone()),
            }
        );
        assert_eq!(db.diagnostics().unwrap(), []);
        assert_eq!(
            db.bir().unwrap(),
            CheckedBir::InternalError(BirBuildError::Block {
                block: outcome.block(),
                error: error.clone(),
            })
        );
        assert!(
            error
                .to_string()
                .starts_with("the compile-time block comptime@1:1 cannot use its AST transaction")
        );
    }

    #[test]
    fn a_failed_block_in_a_file_without_errors_is_an_internal_error() {
        let db = database("comptime { }\nfunction main() ~> I32 { 0 }\n");
        let block = blocks(&db)[0];
        // Only a compiler bug can record a failure without reporting it;
        // simulate it.
        db.construction().outcomes.borrow_mut().push(BlockOutcome {
            block,
            result: BlockResult::NotPerformed,
            diagnostics: Vec::new(),
            kept: Vec::new(),
            unit: None,
        });
        let error = BirBuildError::UnexpectedBlockFailure {
            block,
            name: "comptime@1:1".to_owned(),
        };
        assert_eq!(
            error.to_string(),
            "the compile-time block comptime@1:1 failed, but the file has no errors"
        );
        assert_eq!(db.bir().unwrap(), CheckedBir::InternalError(error));
    }

    #[test]
    fn the_keyword_span_falls_back_to_the_block() {
        // An AST that was not lowered from the text has no keyword there.
        let db = database("comptime { }\nfunction main() ~> I32 { 0 }\n");
        let mut other = database("function main() ~> I32 { 0 }\ncomptime { }\n");
        let ast = other.ast().clone();
        other.set_input(
            "xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx",
            ast,
            db.syntax_diagnostics().clone(),
        );
        let block = blocks(&other)[0];
        assert_eq!(
            block_keyword_span(&other, block),
            node_span(&other, block.into())
        );
        let block = blocks(&db)[0];
        let span = block_keyword_span(&db, block).unwrap();
        assert_eq!(db.source_text_of(span), Some("comptime"));
    }
}
