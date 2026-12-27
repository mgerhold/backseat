//! The action "construct the program" (decision
//! 0014-transactions-and-compile-time-blocks, §3, §4, §7; decision
//! 0021-reflection, §9): runs every compile-time block, module-level or of a
//! class, once per revision in the walk order of all blocks, each in its own
//! AST transaction, records the outcome of each, and fixes the type of each
//! field when the walk reaches it, unless a block or an earlier field type
//! already asked for it.
//!
//! # Steps of a block
//!
//! 1. **Check:** the block's body is resolved and type-checked as a
//!    compile-time context ([`typeck::check_block`]). If the block has
//!    syntax errors of its own or its check reports an error, the block is
//!    **not performed**; its outcome holds the check's diagnostics.
//! 2. **Run:** `begin` on the program store, build the block's evaluation
//!    unit `comptime@L:C` and run it with the interpreter as a root of the
//!    active stack with fresh budgets ([`evaluation::run_block`]).
//! 3. **Finish:** `commit` if the run succeeded, `roll_back` otherwise. The
//!    outcome is recorded, and the internal revision advances, which
//!    discards everything derived in the transaction.
//!
//! A canceled run rolls back, records no outcome and leaves the blocks
//! before it committed; the next query runs it again from the start.
//!
//! # Transactional view
//!
//! The analysis that a block's check and run request reads the program
//! store as it stands (decision 0014-transactions-and-compile-time-blocks,
//! §5): the committed injections of the earlier blocks and the uncommitted
//! ones of the running block. Its results belong to an internal revision,
//! which every injection ([`Construction::with_program_store`]), commit and
//! rollback advances, and the end of the construction once more; each
//! advance discards all derived results. The active stack, its pending
//! cycles and this construction record survive. While the program is
//! constructed, a function's BIR function ID is its arena index, which an
//! injection does not change (see [`ProgramTable`](crate::bir::ProgramTable)).
//!
//! When a run fails, the diagnostics of the functions that the block itself
//! injected are taken into its outcome before the rollback detaches them,
//! and the diagnostics of the other code that it requested are kept: those
//! of the functions it built, of the header sites that its check or run
//! requested (owner preference on #332) and of its nested evaluations, also
//! when the block is not performed (owner preference 2 on #336). The fields
//! fixed during a run record their types and diagnostics the same way;
//! [`kept`](crate::kept) reports both after the last block.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::OnceLock;

use backseat_ast::{
    Ast, AstError, ComptimeBlockId, DeclId, FieldId, MemberId, NodeId, Provenance, comptime_name,
};
use backseat_base::{Span, TextRange, TextSize};
use backseat_diagnostics::{Diagnostic, Severity};
use backseat_ir::Function;

use crate::database::{Database, naming_decls, span_owns_error};
use crate::evaluation::{self, BlockRunResult, Canceled, EvaluationInternalError};
use crate::inject::{injected_at, injected_functions, label_injected};
use crate::module::AllModules;
use crate::naming;
use crate::resolve::node_span;
use crate::scope::{Owner, field_types, program_functions};
use crate::ty::Type;
use crate::typeck;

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

/// One step of the construction walk (decision 0021-reflection, §9).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Step {
    /// Run a compile-time block.
    Block(ComptimeBlockId),
    /// Fix the type of a written field.
    Field(FieldId),
}

/// The record of the action "construct the program" in one revision.
#[derive(Default, Debug)]
pub(crate) struct Construction {
    /// The program store while the action runs: a copy of the input, made
    /// when the action starts. The analysis of each internal revision
    /// reads it through a shared snapshot ([`snapshot`](Self::snapshot)),
    /// so an edit copies it if a snapshot still shares it.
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
    /// The blocks in the order their runs started, for tests.
    #[cfg(test)]
    runs: RefCell<Vec<ComptimeBlockId>>,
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

    /// The blocks in the order their runs started in this revision.
    #[cfg(test)]
    pub(crate) fn runs(&self) -> Vec<ComptimeBlockId> {
        self.runs.borrow().clone()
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

    /// Ends the field records of a block's transaction: keeps them on
    /// commit and discards them on rollback (decision 0021-reflection, §9).
    fn end_field_records(&self, commit: bool) {
        let journal = self.field_journal.borrow_mut().take().unwrap_or_default();
        if !commit {
            let mut fields = self.fields.borrow_mut();
            for field in journal {
                fields.remove(&field);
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

/// Runs the action "construct the program" to its end, unless it has done
/// so in this revision or is running: every block of the input that has no
/// outcome yet, in source order.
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
    let result = run_blocks(db);
    construction.running.set(false);
    result
}

/// Runs the blocks of the input that have no outcome yet, in source order,
/// and finishes the construction.
///
/// # Errors
///
/// Returns [`Canceled`] if a block is canceled.
fn run_blocks(db: &Database) -> Result<(), Canceled> {
    let construction = db.construction();
    construction.with_store(db, |_| ());
    for step in walk(db.ast()) {
        match step {
            Step::Block(block) => {
                if construction.is_finished(block) {
                    continue;
                }
                let outcome = run_block(db, block)?;
                construction.outcomes.borrow_mut().push(outcome);
                // The block has finished: the state of its class moves on
                // (decision 0021-reflection, §10).
                db.advance_internal_revision();
            }
            Step::Field(field) => {
                evaluation::fix_field_at_root(db, field)?;
            }
        }
    }
    let program = construction.store.borrow_mut().take().map_or_else(
        || db.ast().clone(),
        |store| Rc::try_unwrap(store).unwrap_or_else(|shared| (*shared).clone()),
    );
    let outcomes = construction.outcomes.take();
    // The action runs to its end once per revision; `finished` is empty.
    let _ = construction.finished.set((program, outcomes));
    // The analysis of the constructed program starts empty (see
    // `Database::program_now`); advancing keeps the chain consistent.
    db.advance_internal_revision();
    Ok(())
}

/// The steps of the construction walk of the input `ast` (decision
/// 0021-reflection, §9): the declarations in source order, a module-level
/// block run, a declared class walked in member order, each written field
/// fixed and each class-level block run; functions and extern declarations
/// are skipped.
fn walk(ast: &Ast) -> Vec<Step> {
    let mut steps = Vec::new();
    for decl in ast.all_decls() {
        match decl {
            DeclId::ComptimeBlock(block) => steps.push(Step::Block(block)),
            DeclId::Class(class) => {
                let members = ast
                    .class(class)
                    .filter(|class| !class.is_anonymous())
                    .map_or(&[][..], backseat_ast::Class::members);
                for &member in members {
                    match member {
                        MemberId::Field(field) => steps.push(Step::Field(field)),
                        MemberId::ComptimeBlock(block) => steps.push(Step::Block(block)),
                        MemberId::Function(_) => {}
                    }
                }
            }
            DeclId::Function(_) | DeclId::ExternFunction(_) => {}
        }
    }
    steps
}

/// Checks, runs and finishes the block `block` (see the
/// [module documentation](self)).
///
/// # Errors
///
/// Returns [`Canceled`] if the flag is set before the block starts or
/// while it runs; its transaction is then rolled back.
fn run_block(db: &Database, block: ComptimeBlockId) -> Result<BlockOutcome, Canceled> {
    let construction = db.construction();
    #[cfg(test)]
    db.evaluation_state().reach_block(db, block);
    if db.execution_policy().cancellation.is_canceled() {
        return Err(Canceled);
    }
    let mut outcome = BlockOutcome {
        block,
        result: BlockResult::NotPerformed,
        diagnostics: Vec::new(),
        kept: Vec::new(),
        unit: None,
    };
    // The header sites of the functions that the block calls are evaluated
    // first, as part of its run (owner preference on #332).
    evaluation::ensure_owner_at_root(db, Owner::Block(block))?;
    typeck::check_block(db, block, &mut outcome.diagnostics);
    let has_errors = outcome
        .diagnostics
        .iter()
        .any(|diagnostic| diagnostic.severity() == Severity::Error)
        || block_has_own_syntax_errors(db, block);
    if has_errors {
        outcome.kept = kept_diagnostics(db, block, &outcome.diagnostics);
        return Ok(outcome);
    }

    let name = block_name(db, block);
    let internal = |error: AstError| BlockResult::RolledBack {
        detached: Vec::new(),
        failure: BlockFailure::Internal(EvaluationInternalError::Transaction {
            unit: name.clone(),
            error,
        }),
    };
    if let Err(error) = construction.with_store(db, Ast::begin) {
        outcome.result = internal(error);
        return Ok(outcome);
    }
    #[cfg(test)]
    construction.runs.borrow_mut().push(block);
    construction.last_injected.set(None);
    construction.field_journal.replace(Some(Vec::new()));
    let run = evaluation::run_block(db, block, &name);
    outcome.unit = run.unit;
    let commit = matches!(run.result, BlockRunResult::Succeeded);
    let mut detached = Vec::new();
    let mut canceled = false;
    if matches!(run.result, BlockRunResult::Failed(_)) {
        // Taken in the transaction's state, before the rollback discards it.
        match detached_diagnostics(db, block) {
            Ok(diagnostics) => detached = diagnostics,
            Err(Canceled) => canceled = true,
        }
    }
    match &run.result {
        BlockRunResult::Failed(own) => outcome.kept = kept_diagnostics(db, block, own),
        BlockRunResult::NotPerformed => outcome.kept = kept_diagnostics(db, block, &[]),
        BlockRunResult::Succeeded | BlockRunResult::Internal(_) | BlockRunResult::Canceled => {}
    }
    let finished = if commit {
        construction
            .with_store(db, Ast::commit)
            .map(|()| Vec::new())
    } else {
        construction
            .with_store(db, Ast::roll_back)
            .map(|rolled_back| rolled_back.detached)
    };
    construction.end_field_records(commit);
    // Commit and rollback discard everything derived in the transaction
    // (decision 0014-transactions-and-compile-time-blocks, §5).
    db.advance_internal_revision();
    if canceled {
        return Err(Canceled);
    }
    let failure = match run.result {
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
            outcome.diagnostics.extend(detached);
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
/// of the block `block` requested in the current internal revision, of the
/// header sites that its check or run evaluated, and of the evaluations
/// nested in its run, except those of the code that the block injected,
/// which [`detached_diagnostics`] reports, and `own`, the block's own
/// (owner preference 2 on #336, extending decision
/// 0016-token-sequences-and-inject, §8).
///
/// A request for a function with errors fails the run, so the functions
/// with errors that a failed run requested are those built since its last
/// injection, whose BIR the evaluation state of the current internal
/// revision holds; likewise, a header site with errors is memoized as not
/// performed.
fn kept_diagnostics(db: &Database, block: ComptimeBlockId, own: &[Diagnostic]) -> Vec<Diagnostic> {
    let program = db.program_now();
    let not_injected = |node: NodeId| {
        program
            .provenance(node)
            .and_then(Provenance::injection)
            .is_none_or(|(injector, _)| injector != block)
    };
    let injected = injected_functions(db, Some(block));
    let state = db.evaluation_state();
    let mut functions = state.built_functions();
    functions.retain(|&function| not_injected(function.into()));
    functions.sort_unstable();
    let mut sites = state.evaluated_header_sites();
    sites.retain(|&type_expr| not_injected(type_expr.into()));
    sites.sort_unstable();
    let evaluations = state.diagnostics();
    let mut kept: Vec<Diagnostic> = Vec::new();
    let checks = functions
        .into_iter()
        .flat_map(|function| db.own_check_diagnostics(function))
        .chain(
            sites
                .into_iter()
                .flat_map(|type_expr| db.type_position_checks(type_expr)),
        )
        .chain(evaluations.iter().filter(|diagnostic| {
            diagnostic
                .primary_label()
                .is_none_or(|label| injected_at(&injected, label.span()).is_none())
        }));
    for diagnostic in checks {
        if diagnostic.severity() == Severity::Error
            && !kept.contains(diagnostic)
            && !own.contains(diagnostic)
        {
            kept.push(diagnostic.clone());
        }
    }
    kept
}

/// The diagnostics about the functions and extern functions that the failed
/// block `block` injected, which its rollback is about to detach (decision
/// 0014-transactions-and-compile-time-blocks, §7): the diagnostics of their
/// checks and of the evaluations in them, with the injection labels.
///
/// Analysis of the program never sees these functions again, so without
/// them a run that failed because of an error in code that the block itself
/// injected would have no diagnostic.
///
/// # Errors
///
/// Returns [`Canceled`] if evaluating the header sites that the checks of
/// these functions need is canceled.
fn detached_diagnostics(
    db: &Database,
    block: ComptimeBlockId,
) -> Result<Vec<Diagnostic>, Canceled> {
    let program = db.program_now();
    let injected = injected_functions(db, Some(block));
    if injected.is_empty() {
        return Ok(Vec::new());
    }
    let injected_by_block = |node: NodeId| {
        program
            .provenance(node)
            .and_then(Provenance::injection)
            .is_some_and(|(injector, _)| injector == block)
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
        .flat_map(|function| db.own_check_diagnostics(function))
        .chain(
            program
                .all_extern_functions()
                .filter(|&(function, _)| injected_by_block(function.into()))
                .flat_map(|(function, _)| db.own_extern_check_diagnostics(function)),
        )
        .cloned()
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
                if let Some(record) = db.construction().field_record(field) {
                    diagnostics.extend(record.diagnostics);
                }
            }
        }
    }
    for (class, _) in program.all_classes() {
        if injected_by_block(class.into()) {
            for (field, _) in field_types(program, class) {
                if let Some(record) = db.construction().field_record(field) {
                    diagnostics.extend(record.diagnostics);
                }
            }
        }
    }
    diagnostics.extend(
        db.evaluation_state()
            .diagnostics()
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
        // Nothing of the canceled run is memoized.
        assert_eq!(db.evaluation_state().built_functions(), []);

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
        assert_eq!(db.program().unwrap().all_decls().count(), 7);
        assert_eq!(db.construction().runs(), [b1, b2, b3]);
    }

    #[test]
    fn a_failed_transaction_is_an_internal_error() {
        // Only a compiler bug can leave a transaction active when a block
        // begins its own; simulate it.
        let db = database("comptime { }\nfunction main() ~> I32 { 0 }\n");
        db.construction().with_store(&db, Ast::begin).unwrap();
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
