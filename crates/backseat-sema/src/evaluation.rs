//! Compile-time evaluation (decision records 0009-compile-time-expressions,
//! §9, 0010-interpreter-and-host-interface, §4–§8, and
//! 0011-execution-policy): the evaluation sites of the bodies, the
//! evaluation of a site through the interpreter, the host that serves
//! checked BIR to the interpreter, the active stack with cycle detection,
//! the diagnostics of failed evaluations, and the interpretation of a
//! function ([`interpret`], decision record
//! 0010-interpreter-and-host-interface, §9).
//!
//! # Active stack and cycles
//!
//! The database keeps a stack of the operations in progress: *building the
//! BIR of a function* ([`function_bir`]) and *evaluating a site*
//! ([`evaluate_site`]). A request that finds its own operation on the stack
//! closes a cycle: the host is asked for a function whose BIR is being
//! built, or a site is evaluated while its evaluation is in progress. Every
//! entry from that operation up to the top of the stack is a **member** of
//! the cycle, which stays pending while the stack unwinds:
//!
//! - A member evaluation fails with the host's cycle error. Its frames, from
//!   its unit to the call that requested the next function, are one
//!   **segment** of the cycle. The evaluation fails without a diagnostic of
//!   its own.
//! - A member build has no BIR, and the host answers the request for it
//!   with the cycle error, which fails the evaluation below it.
//! - When the operation that the cycle started at finishes, the cycle is
//!   complete: it is reported once ([`cycle_diagnostic`]), and the host
//!   answers further requests for that function with "has errors", so that
//!   evaluations that merely call into the cycle are not performed.
//!
//! # Abandoned operations
//!
//! An operation is **abandoned** when it stops without a result: sema
//! checks the cancellation flag of the execution policy before it starts an
//! evaluation, and the interpreter checks it before every step (decision
//! record 0011-execution-policy, §3). An abandoned operation memoizes
//! nothing and returns [`Canceled`]; the operations below it on the active
//! stack are abandoned in turn, so the error reaches the query. Nothing that
//! depends on an abandoned operation is memoized:
//!
//! - The abandoned operations themselves, the evaluations and BIR builds on
//!   the stack, store no result, and the cycles they start are dropped
//!   without a diagnostic ([`EvaluationState::abandon`]).
//! - The results memoized while a dropped cycle was pending may depend on
//!   the cycle's members, which are memoized as failed without a diagnostic
//!   of their own. Every memoization (a value, a function's BIR or a
//!   diagnostic of an evaluation) is recorded in a **journal**, and the
//!   database rolls back everything memoized since the abandoned operation
//!   that started the cycle began. This may discard independent results
//!   too, which are computed again when they are requested.
//! - Everything else memoized before stays valid: a result that was
//!   completed while no dropped cycle was pending doesn't depend on an
//!   operation that was still in progress.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

use backseat_ast::{BindingId, Expr, ExprId, FunctionId, Stmt, StmtId};
use backseat_base::{LineCol, Span};
use backseat_diagnostics::{Diagnostic, DiagnosticCode, Severity};
use backseat_interpreter::{
    EvaluationError, EvaluationErrorKind, FrameInfo, Host, HostError, Value, evaluate,
};
use backseat_ir::{FuncId, Function};

use crate::bir::{self, BirBuildError, CheckedFunctionBir, Failure};
use crate::database::Database;
use crate::entry_point;
use crate::resolve::{node_span, with_primary};
use crate::scope::Context;

/// Code of the diagnostic for an evaluation that depends on its own result.
const EVALUATION_CYCLE: &str = "E0041";
/// Code of the diagnostic for an evaluation that exhausted its step budget.
const STEP_BUDGET_EXHAUSTED: &str = "E0042";
/// Code of the diagnostic for an evaluation that exceeded the call-depth
/// limit.
const CALL_DEPTH_EXCEEDED: &str = "E0043";

/// The largest number of call-stack labels of a diagnostic, counted after
/// collapsing repeated frames (decision record
/// 0010-interpreter-and-host-interface, §8).
const MAX_FRAME_LABELS: usize = 8;

/// An evaluation site (decision record 0010-interpreter-and-host-interface,
/// §5): a transfer, or the initializer of a `comptime let`.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum EvaluationSite {
    /// A transfer: a `comptime` expression in a runtime context, identified
    /// by the compile-time expression.
    Transfer(ExprId),
    /// The initializer of a binding, identified by its `comptime let`
    /// statement.
    Binding(StmtId),
}

/// Why an evaluation has no value (see [`Database::comptime_value`]).
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum EvaluationFailure {
    /// Not performed: the unit or a function it calls has errors that are
    /// already reported (including `E0039` for a transfer of a value that
    /// is not `I32`), or the function containing the site has syntax
    /// errors.
    NotPerformed,
    /// Performed and failed; [`Database::diagnostics`] reports the failure
    /// (`E0041`, `E0042` or `E0043`).
    Failed,
    /// A violated compiler invariant.
    Internal(EvaluationInternalError),
}

/// A query that can evaluate compile-time code stopped because the
/// cancellation flag of the [execution policy](crate::ExecutionPolicy) is
/// set (decision record 0011-execution-policy, §3).
///
/// Cancellation is not a diagnostic of the program. Nothing that depends on
/// the canceled evaluation is memoized: after the flag is
/// [reset](crate::CancellationFlag::reset), the same query computes the
/// result again, and the results memoized before stay valid. See the
/// [crate documentation](crate#cancellation).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, thiserror::Error)]
#[error("the analysis was canceled")]
pub struct Canceled;

/// A compile-time evaluation found a violated compiler invariant (decision
/// record 0010-interpreter-and-host-interface, §8). It is never a
/// diagnostic of the program.
#[derive(Clone, PartialEq, Eq, Debug, thiserror::Error)]
pub enum EvaluationInternalError {
    /// The evaluation unit could not be built.
    #[error("the compile-time evaluation unit {unit} cannot be built: {error}")]
    Unit {
        /// The name of the unit, `comptime@L:C`.
        unit: String,
        /// The error of building the unit.
        error: Box<BirBuildError>,
    },
    /// The interpreter stopped with an internal error, an internal error of
    /// the host, or a cycle that the database did not detect.
    #[error("the compile-time evaluation {unit} failed: {error}")]
    Interpreter {
        /// The name of the unit, `comptime@L:C`.
        unit: String,
        /// The interpreter's error with its frame stack.
        error: EvaluationError,
    },
    /// The function to interpret ([`Database::interpret`]) has no BIR
    /// because building it found a violated invariant.
    #[error("the function {function} cannot be interpreted: {error}")]
    Function {
        /// The function to interpret.
        function: FunctionId,
        /// The error of building its BIR.
        error: Box<BirBuildError>,
    },
    /// Interpreting a function ([`Database::interpret`]) stopped with an
    /// internal error of the interpreter or the host, or a cycle that the
    /// database did not detect.
    #[error("interpreting the function {function} failed: {error}")]
    Interpretation {
        /// The interpreted function.
        function: FunctionId,
        /// The interpreter's error with its frame stack.
        error: EvaluationError,
    },
}

/// Why [`Database::interpret`] produced no value (decision record
/// 0010-interpreter-and-host-interface, §9).
///
/// Interpreting a function is not part of the program's analysis: its
/// failure is returned here and never reported as a diagnostic.
#[derive(Clone, PartialEq, Eq, Debug, thiserror::Error)]
pub enum InterpretError {
    /// Not performed: the function or a function it calls has errors; they
    /// are reported by [`Database::diagnostics`].
    #[error("the function or a function it calls has errors")]
    NotPerformed,
    /// The run failed with a program error, an exhausted step budget or an
    /// exceeded call-depth limit, with the interpreter's structured error
    /// and its frame stack.
    #[error("{0}")]
    Failed(EvaluationError),
    /// A violated compiler invariant.
    #[error("{0}")]
    Internal(EvaluationInternalError),
}

/// The evaluation sites of all function bodies of a file.
#[derive(Clone, Default, PartialEq, Eq, Debug)]
pub(crate) struct Sites {
    /// The sites of each function's body in source order: its statements,
    /// then the transfers in its tail expression.
    by_function: HashMap<FunctionId, Vec<EvaluationSite>>,
    /// The function whose body contains each site.
    functions: HashMap<EvaluationSite, FunctionId>,
    /// The `comptime let` statement that introduces each binding.
    bindings: HashMap<BindingId, StmtId>,
}

impl Sites {
    /// Collects the evaluation sites of the database's input.
    pub(crate) fn collect(db: &Database) -> Self {
        let ast = db.ast();
        let mut sites = Self::default();
        for (function, node) in ast.functions() {
            let Some(block) = ast.block(node.body()) else {
                continue;
            };
            let mut list = Vec::new();
            for &statement in block.statements() {
                if let Some(Stmt::ComptimeLet { binding, .. }) = ast.stmt(statement) {
                    sites.bindings.insert(*binding, statement);
                    list.push(EvaluationSite::Binding(statement));
                }
            }
            // A pre-order walk visits the transfers in source order. The
            // operand of a transfer is a compile-time context, so it contains
            // no further transfers.
            let mut stack: Vec<ExprId> = block.tail().into_iter().collect();
            while let Some(expr) = stack.pop() {
                match ast.expr(expr) {
                    Some(Expr::Comptime { .. })
                        if db.body_scopes().context(expr) == Some(Context::Runtime) =>
                    {
                        list.push(EvaluationSite::Transfer(expr));
                    }
                    Some(Expr::Call { callee, args }) => {
                        stack.extend(args.iter().rev());
                        stack.push(*callee);
                    }
                    Some(
                        Expr::Comptime { .. } | Expr::IntLiteral(_) | Expr::Name(_) | Expr::Error,
                    )
                    | None => {}
                }
            }
            for &site in &list {
                sites.functions.insert(site, function);
            }
            sites.by_function.insert(function, list);
        }
        sites
    }

    /// The sites of the body of `function`, in source order.
    pub(crate) fn of(&self, function: FunctionId) -> &[EvaluationSite] {
        self.by_function.get(&function).map_or(&[], Vec::as_slice)
    }

    /// The function whose body contains `site`, or `None` if `site` is not
    /// an evaluation site of the input.
    pub(crate) fn function(&self, site: EvaluationSite) -> Option<FunctionId> {
        self.functions.get(&site).copied()
    }

    /// The site of the `comptime let` statement that introduces `binding`.
    pub(crate) fn binding(&self, binding: BindingId) -> Option<EvaluationSite> {
        self.bindings
            .get(&binding)
            .copied()
            .map(EvaluationSite::Binding)
    }
}

/// An operation in progress, an entry of the active stack.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Activity {
    /// Building the BIR of a function.
    Build(FunctionId),
    /// Evaluating a site.
    Evaluate(EvaluationSite),
}

/// The identity of one entry of the active stack, unique within a
/// revision.
type ActivityId = u64;

/// An entry of the active stack.
#[derive(Clone, Copy, Debug)]
struct Active {
    /// The identity of the entry.
    id: ActivityId,
    /// The operation.
    activity: Activity,
    /// The length of the journal when the operation started.
    mark: usize,
}

/// A memoization, an entry of the journal (see
/// [abandoned operations](self#abandoned-operations)).
#[derive(Clone, Copy, Debug)]
enum Memo {
    /// The result of evaluating a site.
    Value(EvaluationSite),
    /// The checked BIR of a function.
    Bir(FunctionId),
    /// A diagnostic of a failed evaluation, the last one at the time.
    Diagnostic,
}

/// A cycle that has been detected but not yet reported.
#[derive(Clone, Debug)]
struct PendingCycle {
    /// The entry that the cycle starts and ends at.
    start: ActivityId,
    /// The length of the journal when the start's operation began.
    mark: usize,
    /// The entries from the start to the top of the stack when the cycle was
    /// detected, the start included.
    members: Vec<ActivityId>,
    /// The functions of the builds on the cycle, with the function whose
    /// request closed it at the end, for [`HostError::Cycle`].
    chain: Vec<FuncId>,
    /// The segments of the member evaluations, innermost first.
    segments: Vec<Segment>,
}

/// The part of a cycle that one member evaluation contributes.
#[derive(Clone, Debug)]
struct Segment {
    /// The site of the evaluation.
    site: EvaluationSite,
    /// The calls of the evaluation, from the call in its unit to the call
    /// that requested the next function of the cycle (outermost first).
    calls: Vec<FrameInfo>,
}

/// The evaluation state of one revision: the memoized values and BIR, the
/// diagnostics of failed evaluations, the journal of these memoizations, the
/// active stack and the pending cycles.
///
/// No borrow of these cells is held across an operation that may evaluate,
/// so evaluations can nest.
#[derive(Default, Debug)]
pub(crate) struct EvaluationState {
    /// The memoized result of each evaluated site.
    values: RefCell<HashMap<EvaluationSite, Result<Value, EvaluationFailure>>>,
    /// The checked BIR of each function built so far.
    ///
    /// A function's BIR is built without holding a borrow, and inserted
    /// afterwards, so building may request the BIR of other functions.
    bir: RefCell<HashMap<FunctionId, CheckedFunctionBir>>,
    /// The memoizations of `values`, `bir` and `diagnostics` in the order
    /// they were made, so that they can be rolled back.
    journal: RefCell<Vec<Memo>>,
    /// The diagnostics of failed evaluations, in the order they were found.
    diagnostics: RefCell<Vec<Diagnostic>>,
    /// The operations in progress, innermost last.
    active: RefCell<Vec<Active>>,
    /// The cycles detected but not yet reported.
    cycles: RefCell<Vec<PendingCycle>>,
    /// The identity of the next entry of the active stack.
    next_id: Cell<ActivityId>,
    /// Where a test cancels the analysis (see [`CancelPoint`]).
    #[cfg(test)]
    cancel_at: Cell<Option<CancelPoint>>,
}

/// A point at which a test sets the cancellation flag, to cancel during an
/// evaluation deterministically.
#[cfg(test)]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum CancelPoint {
    /// When sema is about to start the evaluation of the site, before it
    /// checks the flag.
    Evaluation(EvaluationSite),
    /// When the host has served the function to the interpreter, which
    /// then stops before its next step.
    Host(FunctionId),
}

impl EvaluationState {
    /// The memoized value of `site`, if it was evaluated successfully.
    pub(crate) fn value(&self, site: EvaluationSite) -> Option<Value> {
        self.values
            .borrow()
            .get(&site)
            .and_then(|result| result.as_ref().ok().copied())
    }

    /// The diagnostics of the failed evaluations so far.
    pub(crate) fn diagnostics(&self) -> Vec<Diagnostic> {
        self.diagnostics.borrow().clone()
    }

    /// The memoized checked BIR of `function`, if it was built.
    pub(crate) fn memoized_bir(&self, function: FunctionId) -> Option<CheckedFunctionBir> {
        self.bir.borrow().get(&function).cloned()
    }

    /// Memoizes `result` as the checked BIR of `function`, unless a result
    /// is memoized already, and returns the memoized result.
    pub(crate) fn memoize_bir(
        &self,
        function: FunctionId,
        result: CheckedFunctionBir,
    ) -> CheckedFunctionBir {
        let mut bir = self.bir.borrow_mut();
        if let Some(memoized) = bir.get(&function) {
            return memoized.clone();
        }
        bir.insert(function, result.clone());
        self.journal.borrow_mut().push(Memo::Bir(function));
        result
    }

    /// Memoizes `result` as the result of evaluating `site`, unless a
    /// result is memoized already, and returns the memoized result.
    fn memoize_value(
        &self,
        site: EvaluationSite,
        result: Result<Value, EvaluationFailure>,
    ) -> Result<Value, EvaluationFailure> {
        let mut values = self.values.borrow_mut();
        if let Some(memoized) = values.get(&site) {
            return memoized.clone();
        }
        values.insert(site, result.clone());
        self.journal.borrow_mut().push(Memo::Value(site));
        result
    }

    /// Adds `diagnostic` to the diagnostics of failed evaluations.
    fn report(&self, diagnostic: Diagnostic) {
        self.diagnostics.borrow_mut().push(diagnostic);
        self.journal.borrow_mut().push(Memo::Diagnostic);
    }

    /// Pushes `activity` on the active stack and returns its identity.
    fn push(&self, activity: Activity) -> ActivityId {
        let id = self.next_id.get();
        self.next_id.set(id.saturating_add(1));
        let mark = self.journal.borrow().len();
        self.active.borrow_mut().push(Active { id, activity, mark });
        id
    }

    /// Removes the entry `id` from the active stack.
    fn pop(&self, id: ActivityId) {
        self.active.borrow_mut().retain(|active| active.id != id);
    }

    /// The position of `activity` on the active stack, if it is in progress.
    fn position(&self, activity: Activity) -> Option<usize> {
        self.active
            .borrow()
            .iter()
            .position(|active| active.activity == activity)
    }

    /// Records the cycle that starts at the entry at `index` of the active
    /// stack and is closed by a request for the function `closing`, and
    /// returns its chain of functions.
    fn close_cycle(&self, db: &Database, index: usize, closing: Option<FuncId>) -> Vec<FuncId> {
        let entries: Vec<Active> = self
            .active
            .borrow()
            .get(index..)
            .map(<[Active]>::to_vec)
            .unwrap_or_default();
        let mut chain: Vec<FuncId> = entries
            .iter()
            .filter_map(|active| match active.activity {
                Activity::Build(function) => func_id(db, function),
                Activity::Evaluate(_) => None,
            })
            .collect();
        chain.extend(closing);
        if let Some(start) = entries.first() {
            self.cycles.borrow_mut().push(PendingCycle {
                start: start.id,
                mark: start.mark,
                members: entries.iter().map(|active| active.id).collect(),
                chain: chain.clone(),
                segments: Vec::new(),
            });
        }
        chain
    }

    /// The chain of a pending cycle that the build `id` is a member of
    /// without being its start: the host then answers the request for the
    /// function with the cycle error.
    fn cycle_through(&self, id: ActivityId) -> Option<Vec<FuncId>> {
        self.cycles
            .borrow()
            .iter()
            .find(|cycle| cycle.start != id && cycle.members.contains(&id))
            .map(|cycle| cycle.chain.clone())
    }

    /// Adds `segment` of the evaluation `id` to every pending cycle that the
    /// evaluation is a member of; returns whether there is one.
    fn add_segment(&self, id: ActivityId, segment: &Segment) -> bool {
        let mut found = false;
        for cycle in self.cycles.borrow_mut().iter_mut() {
            if cycle.members.contains(&id) {
                cycle.segments.push(segment.clone());
                found = true;
            }
        }
        found
    }

    /// Removes and returns the pending cycles that start at the entry `id`.
    fn take_started_by(&self, id: ActivityId) -> Vec<PendingCycle> {
        let mut cycles = self.cycles.borrow_mut();
        let (finished, pending) = cycles.drain(..).partition(|cycle| cycle.start == id);
        *cycles = pending;
        finished
    }

    /// Abandons the entry `id`, which has been popped off the active stack
    /// without a result (see [abandoned operations](self#abandoned-operations)):
    /// drops the pending cycles that it starts and, if there is one, rolls
    /// back everything memoized since the entry began.
    fn abandon(&self, id: ActivityId) {
        if let Some(mark) = self
            .take_started_by(id)
            .iter()
            .map(|cycle| cycle.mark)
            .min()
        {
            self.roll_back(mark);
        }
    }

    /// Removes the memoizations after the first `mark` entries of the
    /// journal, the latest first.
    fn roll_back(&self, mark: usize) {
        let mut journal = self.journal.borrow_mut();
        while journal.len() > mark {
            match journal.pop() {
                Some(Memo::Value(site)) => {
                    self.values.borrow_mut().remove(&site);
                }
                Some(Memo::Bir(function)) => {
                    self.bir.borrow_mut().remove(&function);
                }
                Some(Memo::Diagnostic) => {
                    self.diagnostics.borrow_mut().pop();
                }
                None => break,
            }
        }
    }

    /// Makes a test cancel the analysis at `point`.
    #[cfg(test)]
    pub(crate) fn cancel_at(&self, point: CancelPoint) {
        self.cancel_at.set(Some(point));
    }

    /// Sets the cancellation flag of `db` if a test asked to cancel at
    /// `point`, once.
    #[cfg(test)]
    fn reach(&self, db: &Database, point: CancelPoint) {
        if self.cancel_at.get() == Some(point) {
            self.cancel_at.set(None);
            db.execution_policy().cancellation.cancel();
        }
    }
}

/// The checked BIR of the function `function`, built after evaluating the
/// sites of its body in source order (decision record
/// 0010-interpreter-and-host-interface, §6), together with the chain of a
/// pending cycle if the build is a member of one that it does not start.
///
/// The sites are evaluated also if the function has semantic errors of its
/// own elsewhere; they are not evaluated if it has syntax errors of its own,
/// because the parser reports only the first problem of a body.
///
/// # Errors
///
/// Returns [`Canceled`] if an evaluation is canceled; the build is then
/// [abandoned](self#abandoned-operations).
pub(crate) fn function_bir(
    db: &Database,
    function: FunctionId,
) -> Result<(CheckedFunctionBir, Option<Vec<FuncId>>), Canceled> {
    let state = db.evaluation_state();
    let id = state.push(Activity::Build(function));
    let mut internal = None;
    let mut failed = false;
    let mut canceled = false;
    if !db.has_own_syntax_errors(function) {
        for &site in db.sites().of(function) {
            match evaluate_site(db, site) {
                Ok(Ok(_)) => {}
                Ok(Err(EvaluationFailure::Internal(error))) => {
                    internal.get_or_insert(BirBuildError::Evaluation { site, error });
                }
                Ok(Err(EvaluationFailure::NotPerformed | EvaluationFailure::Failed)) => {
                    failed = true;
                }
                Err(Canceled) => {
                    canceled = true;
                    break;
                }
            }
        }
    }
    state.pop(id);
    if canceled {
        state.abandon(id);
        return Err(Canceled);
    }
    let cycle = state.cycle_through(id);
    finish(db, id);
    let result = if db.has_own_errors(function) {
        CheckedFunctionBir::HasErrors
    } else if let Some(error) = internal {
        CheckedFunctionBir::InternalError(error)
    } else if failed {
        CheckedFunctionBir::HasErrors
    } else {
        bir::function(db, function)
    };
    Ok((result, cycle))
}

/// The result of evaluating `site`, memoized per revision.
///
/// Evaluating a site first evaluates the earlier sites of the same body.
/// A site whose evaluation is already in progress closes a cycle; the
/// request then fails without memoizing anything, and the evaluation in
/// progress records the result.
///
/// # Errors
///
/// Returns [`Canceled`] if the site is not memoized and its evaluation, an
/// evaluation it depends on or one nested in it is canceled; nothing about
/// the site is memoized then (see
/// [abandoned operations](self#abandoned-operations)).
pub(crate) fn evaluate_site(
    db: &Database,
    site: EvaluationSite,
) -> Result<Result<Value, EvaluationFailure>, Canceled> {
    let state = db.evaluation_state();
    if let Some(result) = state.values.borrow().get(&site) {
        return Ok(result.clone());
    }
    if let Some(index) = state.position(Activity::Evaluate(site)) {
        let closing = db
            .sites()
            .function(site)
            .and_then(|function| func_id(db, function));
        state.close_cycle(db, index, closing);
        return Ok(Err(EvaluationFailure::Failed));
    }
    let result = perform(db, site)?;
    Ok(state.memoize_value(site, result))
}

/// Evaluates `site`, which is not memoized and not in progress, after
/// checking the cancellation flag (decision record 0011-execution-policy,
/// §3).
///
/// # Errors
///
/// Returns [`Canceled`] if the flag is set, or if the evaluation or one it
/// depends on is canceled.
fn perform(
    db: &Database,
    site: EvaluationSite,
) -> Result<Result<Value, EvaluationFailure>, Canceled> {
    let state = db.evaluation_state();
    #[cfg(test)]
    state.reach(db, CancelPoint::Evaluation(site));
    if db.execution_policy().cancellation.is_canceled() {
        return Err(Canceled);
    }
    let Some(function) = db.sites().function(site) else {
        return Ok(Err(EvaluationFailure::NotPerformed));
    };
    if db.has_own_syntax_errors(function) || has_errors(db, site) {
        return Ok(Err(EvaluationFailure::NotPerformed));
    }
    for &earlier in db.sites().of(function) {
        if earlier == site {
            break;
        }
        // Earlier sites are inputs (bindings) or merely come first; their
        // failures are reported where they occur.
        let _ = evaluate_site(db, earlier)?;
    }
    let unit = unit_name(db, site);
    let id = state.push(Activity::Evaluate(site));
    let result = run(db, site, &unit);
    state.pop(id);
    let result = match result {
        Ok(value) => Ok(value),
        Err(Run::Canceled) => {
            state.abandon(id);
            return Err(Canceled);
        }
        Err(Run::Build(Failure::CalleeSignatureErrors | Failure::MissingValue)) => {
            Err(EvaluationFailure::NotPerformed)
        }
        Err(Run::Build(Failure::Internal(error))) => {
            Err(EvaluationFailure::Internal(EvaluationInternalError::Unit {
                unit,
                error: Box::new(error),
            }))
        }
        Err(Run::Evaluate(error)) => Err(failure(db, site, id, unit, error)),
    };
    finish(db, id);
    Ok(result)
}

/// Runs the function `function` with the interpreter (see
/// [`Database::interpret`]).
///
/// The function's checked BIR is the entry; it is requested like any other
/// BIR, so building it evaluates the sites of its body, if it is not built
/// yet. The run uses the database's host, and thus its cycle detection, and
/// the database's execution policy with the full budgets (decision record
/// 0011-execution-policy, §1). It is not an operation on the active stack:
/// it starts after the entry's BIR is built and only requests BIR, so it
/// can't be part of a cycle. Nothing about the run itself is memoized or
/// reported.
///
/// # Errors
///
/// Returns [`Canceled`] if building the BIR of the entry or of a function
/// it calls is canceled, or if the interpreter stops because the
/// cancellation flag is set.
pub(crate) fn interpret(
    db: &Database,
    function: FunctionId,
) -> Result<Result<Value, InterpretError>, Canceled> {
    let entry = match db.function_bir(function)? {
        CheckedFunctionBir::Built(entry) => entry,
        CheckedFunctionBir::HasErrors => return Ok(Err(InterpretError::NotPerformed)),
        CheckedFunctionBir::InternalError(error) => {
            return Ok(Err(InterpretError::Internal(
                EvaluationInternalError::Function {
                    function,
                    error: Box::new(error),
                },
            )));
        }
    };
    let host = SemaHost::new(db);
    let result = evaluate(&host, &entry, db.execution_policy());
    if host.canceled(&result) {
        return Err(Canceled);
    }
    Ok(result.map_err(|error| match error.kind {
        EvaluationErrorKind::Host(HostError::HasErrors) => InterpretError::NotPerformed,
        EvaluationErrorKind::StepBudgetExhausted { .. }
        | EvaluationErrorKind::CallDepthExceeded { .. } => InterpretError::Failed(error),
        // The run is not on the active stack, so a request of the host closes
        // no cycle, and a function on a cycle has no BIR: a cycle error
        // here is a compiler bug. A canceled run is handled above.
        EvaluationErrorKind::Host(HostError::Cycle { .. } | HostError::Internal(_))
        | EvaluationErrorKind::Internal(_)
        | EvaluationErrorKind::Canceled => {
            InterpretError::Internal(EvaluationInternalError::Interpretation { function, error })
        }
    }))
}

/// Why [`run`] produced no value.
enum Run {
    /// The unit could not be built.
    Build(Failure),
    /// The interpreter failed.
    Evaluate(EvaluationError),
    /// The evaluation was canceled: the interpreter stopped because the flag
    /// is set, or a BIR build that the host started was canceled.
    Canceled,
}

/// Builds the unit of `site`, named `unit`, and evaluates it with the
/// database's execution policy. Every evaluation, a nested one included,
/// starts with the full budgets (decision record 0011-execution-policy,
/// §1).
fn run(db: &Database, site: EvaluationSite, unit: &str) -> Result<Value, Run> {
    let unit = bir::unit(db, site, unit).map_err(Run::Build)?;
    let host = SemaHost::new(db);
    let result = evaluate(&host, &unit, db.execution_policy());
    if host.canceled(&result) {
        return Err(Run::Canceled);
    }
    result.map_err(Run::Evaluate)
}

/// The failure of the evaluation `id` of `site` (unit `unit`) with the
/// interpreter's `error`; reports budget errors and records cycle segments.
fn failure(
    db: &Database,
    site: EvaluationSite,
    id: ActivityId,
    unit: String,
    error: EvaluationError,
) -> EvaluationFailure {
    let internal =
        |error| EvaluationFailure::Internal(EvaluationInternalError::Interpreter { unit, error });
    match &error.kind {
        EvaluationErrorKind::Host(HostError::HasErrors) => EvaluationFailure::NotPerformed,
        EvaluationErrorKind::Host(HostError::Cycle { .. }) => {
            let segment = Segment {
                site,
                calls: error
                    .stack
                    .iter()
                    .rev()
                    .filter(|frame| frame.function.is_some())
                    .copied()
                    .collect(),
            };
            if db.evaluation_state().add_segment(id, &segment) {
                EvaluationFailure::Failed
            } else {
                internal(error)
            }
        }
        EvaluationErrorKind::StepBudgetExhausted { .. } => {
            report(
                db,
                budget_diagnostic(
                    db,
                    site,
                    &error,
                    STEP_BUDGET_EXHAUSTED,
                    "this may be an endless loop or a very long computation",
                ),
            );
            EvaluationFailure::Failed
        }
        EvaluationErrorKind::CallDepthExceeded { .. } => {
            report(
                db,
                budget_diagnostic(
                    db,
                    site,
                    &error,
                    CALL_DEPTH_EXCEEDED,
                    "this may be endless recursion",
                ),
            );
            EvaluationFailure::Failed
        }
        EvaluationErrorKind::Host(HostError::Internal(_))
        | EvaluationErrorKind::Internal(_)
        | EvaluationErrorKind::Canceled => internal(error),
    }
}

/// Reports the cycles that start at the finished entry `id`.
fn finish(db: &Database, id: ActivityId) {
    for cycle in db.evaluation_state().take_started_by(id) {
        let mut segments = cycle.segments;
        segments.reverse();
        if let Some(diagnostic) = cycle_diagnostic(db, segments) {
            report(db, diagnostic);
        }
    }
}

/// Adds `diagnostic` to the diagnostics of failed evaluations.
fn report(db: &Database, diagnostic: Diagnostic) {
    db.evaluation_state().report(diagnostic);
}

/// Whether `site` has errors of its own that are already reported: it has
/// the error type (for example a transfer of a function, or a call of a
/// function whose signature has errors), or a semantic diagnostic of
/// severity error has its primary label within the site.
fn has_errors(db: &Database, site: EvaluationSite) -> bool {
    let expr = match site {
        EvaluationSite::Transfer(expr) => Some(expr),
        EvaluationSite::Binding(stmt) => db
            .ast()
            .stmt(stmt)
            .map(|Stmt::ComptimeLet { initializer, .. }| *initializer),
    };
    if expr
        .and_then(|expr| db.type_of(expr))
        .is_none_or(|ty| ty.is_error())
    {
        return true;
    }
    let Some(span) = site_span(db, site) else {
        return false;
    };
    db.check_diagnostics()
        .iter()
        .filter(|diagnostic| diagnostic.severity() == Severity::Error)
        .filter(|diagnostic| {
            diagnostic.code().map(DiagnosticCode::as_str) != Some(entry_point::NO_MAIN)
        })
        .filter_map(Diagnostic::primary_label)
        .any(|label| {
            let label = label.span();
            label.file() == span.file() && span.range().contains_range(label.range())
        })
}

/// The source span of `site`: the whole `comptime` expression of a transfer
/// or the whole `comptime let` statement of a binding.
fn site_span(db: &Database, site: EvaluationSite) -> Option<Span> {
    match site {
        EvaluationSite::Transfer(expr) => node_span(db, expr.into()),
        EvaluationSite::Binding(stmt) => node_span(db, stmt.into()),
    }
}

/// The name of the unit of `site`: `comptime@L:C`, the one-based line and
/// column of the site's start (decision record
/// 0010-interpreter-and-host-interface, §5).
pub(crate) fn unit_name(db: &Database, site: EvaluationSite) -> String {
    site_span(db, site)
        .and_then(|span| line_col(db.source_text(), usize::from(span.range().start())))
        .map_or_else(
            || "comptime@?:?".to_owned(),
            |line_col| format!("comptime@{line_col}"),
        )
}

/// The line and column of the byte offset `offset` in `text`, with the
/// semantics of [`LineCol`]: lines end at `\n` (also as part of `\r\n`), and
/// columns count characters.
fn line_col(text: &str, offset: usize) -> Option<LineCol> {
    let before = text.get(..offset)?;
    let line = before.matches('\n').count();
    let line_start = before
        .rfind('\n')
        .map_or(0, |index| index.saturating_add(1));
    let column = before.get(line_start..)?.chars().count();
    Some(LineCol::new(
        u32::try_from(line).ok()?,
        u32::try_from(column).ok()?,
    ))
}

/// The BIR function ID of `function`.
fn func_id(db: &Database, function: FunctionId) -> Option<FuncId> {
    db.bir_signatures()
        .as_ref()
        .ok()
        .and_then(|signatures| signatures.func_id(function).ok())
}

/// The name of the BIR function `id` for a diagnostic: the name of the
/// function, or the ID if it has none.
fn function_name(db: &Database, id: FuncId) -> String {
    db.bir_signatures()
        .as_ref()
        .ok()
        .and_then(|signatures| signatures.function(id))
        .and_then(|function| db.ast().function(function))
        .and_then(|function| function.name())
        .map_or_else(|| id.to_string(), |name| name.text().to_owned())
}

/// The diagnostic `E0042` or `E0043` (with `code` and `help`) for the
/// evaluation of `site` that failed with `error` (decision record
/// 0011-execution-policy, §6).
///
/// The primary label is on the site. The frames of the error's stack follow
/// as secondary labels, innermost first; consecutive frames with the same
/// function and call site collapse into one label. At most
/// [`MAX_FRAME_LABELS`] labels are shown, and a note counts the frames of
/// the others.
fn budget_diagnostic(
    db: &Database,
    site: EvaluationSite,
    error: &EvaluationError,
    code: &str,
    help: &str,
) -> Diagnostic {
    let mut diagnostic = with_primary(
        Diagnostic::error(error.kind.to_string()).with_code(code),
        site_span(db, site),
        "evaluated at compile time here",
    );
    let frames = collapse(&error.stack);
    let mut hidden = 0_usize;
    for (index, (function, span, count)) in frames.into_iter().enumerate() {
        if index >= MAX_FRAME_LABELS {
            hidden = hidden.saturating_add(count);
            continue;
        }
        let Some(span) = span else {
            continue;
        };
        let name = function_name(db, function);
        let text = if count > 1 {
            format!("in `{name}`, called here ({count} times)")
        } else {
            format!("in `{name}`, called here")
        };
        diagnostic = diagnostic.with_secondary_label(span, text);
    }
    if hidden > 0 {
        let frames = if hidden == 1 { "frame" } else { "frames" };
        diagnostic = diagnostic.with_note(format!("… and {hidden} more compile-time {frames}"));
    }
    diagnostic.with_help(help)
}

/// The frames of `stack` other than the entry frame, innermost first, with
/// consecutive frames of the same function and call site collapsed into one
/// entry with their count.
fn collapse(stack: &[FrameInfo]) -> Vec<(FuncId, Option<Span>, usize)> {
    let mut frames: Vec<(FuncId, Option<Span>, usize)> = Vec::new();
    for frame in stack {
        let Some(function) = frame.function else {
            continue;
        };
        match frames.last_mut() {
            Some((last, span, count)) if *last == function && *span == frame.call_span => {
                *count = count.saturating_add(1);
            }
            _ => frames.push((function, frame.call_span, 1)),
        }
    }
    frames
}

/// The diagnostic `E0041` for a cycle with the segments `segments` in chain
/// order (decision record 0010-interpreter-and-host-interface, §7), or
/// `None` if it has none.
///
/// The cycle is normalized to start at its evaluation that comes first in
/// source order, whichever operation detected it. The primary label is on
/// that evaluation and carries the text of the first step, the call in its
/// unit; every further step of the chain is a secondary label on the call
/// that requested the body, and the last one closes the cycle. A note
/// names the chain.
fn cycle_diagnostic(db: &Database, mut segments: Vec<Segment>) -> Option<Diagnostic> {
    let first = segments
        .iter()
        .enumerate()
        .min_by_key(|(_, segment)| {
            site_span(db, segment.site)
                .map_or((true, None), |span| (false, Some(span.range().start())))
        })
        .map(|(index, _)| index)?;
    segments.rotate_left(first);
    let start = segments.first()?;
    let steps: Vec<FrameInfo> = segments
        .iter()
        .flat_map(|segment| segment.calls.iter().copied())
        .collect();
    let start_name = db
        .sites()
        .function(start.site)
        .and_then(|function| func_id(db, function))
        .map_or_else(|| "?".to_owned(), |id| function_name(db, id));
    let mut chain = vec![start_name];
    let mut labels = Vec::new();
    for (index, step) in steps.iter().enumerate() {
        let name = step
            .function
            .map_or_else(|| "?".to_owned(), |id| function_name(db, id));
        let text = if index.saturating_add(1) == steps.len() {
            format!("needs the checked body of `{name}`, which is still being checked")
        } else {
            format!("needs the checked body of `{name}`")
        };
        labels.push((step.call_span, text));
        chain.push(name);
    }
    let mut labels = labels.into_iter();
    let primary_text = labels.next().map_or_else(
        || "evaluated at compile time here".to_owned(),
        |(_, text)| text,
    );
    let mut diagnostic = with_primary(
        Diagnostic::error("compile-time evaluation depends on its own result")
            .with_code(EVALUATION_CYCLE),
        site_span(db, start.site),
        &primary_text,
    );
    for (span, text) in labels {
        if let Some(span) = span {
            diagnostic = diagnostic.with_secondary_label(span, text);
        }
    }
    Some(diagnostic.with_note(format!("cycle: {}", chain.join(" → "))))
}

/// The compiler host of the evaluations of a database (decision record
/// 0010-interpreter-and-host-interface, §4): serves the checked BIR of each
/// function, building it on demand, and detects cycles.
///
/// A host serves one run of the interpreter.
struct SemaHost<'db> {
    /// The database whose functions are served.
    db: &'db Database,
    /// Whether a BIR build that the host started was canceled; the host
    /// then stops the run with an error that only carries the message.
    canceled: Cell<bool>,
}

impl<'db> SemaHost<'db> {
    /// A host for one run that serves the functions of `db`.
    const fn new(db: &'db Database) -> Self {
        Self {
            db,
            canceled: Cell::new(false),
        }
    }

    /// Whether the run that ended with `result` was canceled: the
    /// interpreter stopped because the flag is set, or the host stopped it
    /// because a build was canceled.
    fn canceled(&self, result: &Result<Value, EvaluationError>) -> bool {
        self.canceled.get()
            || matches!(result, Err(error) if error.kind == EvaluationErrorKind::Canceled)
    }
}

impl Host for SemaHost<'_> {
    fn function(&self, id: FuncId) -> Result<Rc<Function>, HostError> {
        let signatures = self
            .db
            .bir_signatures()
            .as_ref()
            .map_err(|error| HostError::Internal(error.to_string()))?;
        let function = signatures.function(id).ok_or_else(|| {
            HostError::Internal(format!("internal error: the program has no function {id}"))
        })?;
        let state = self.db.evaluation_state();
        if let Some(index) = state.position(Activity::Build(function)) {
            let chain = state.close_cycle(self.db, index, Some(id));
            return Err(HostError::Cycle { chain });
        }
        let result = match self.db.function_bir_tracked(function) {
            Ok((CheckedFunctionBir::Built(function), _)) => Ok(function),
            Ok((CheckedFunctionBir::HasErrors, Some(chain))) => Err(HostError::Cycle { chain }),
            Ok((CheckedFunctionBir::HasErrors, None)) => Err(HostError::HasErrors),
            Ok((CheckedFunctionBir::InternalError(error), _)) => {
                Err(HostError::Internal(error.to_string()))
            }
            Err(Canceled) => {
                // The run stops with this error, and the caller of the
                // interpreter sees that it was canceled.
                self.canceled.set(true);
                Err(HostError::Internal(Canceled.to_string()))
            }
        };
        #[cfg(test)]
        state.reach(self.db, CancelPoint::Host(function));
        result
    }
}
#[cfg(test)]
mod tests {
    use backseat_ast::lower;
    use backseat_base::SourceMap;

    use super::*;
    use crate::CheckedBir;

    /// A database whose input is `text`.
    fn database(text: &str) -> Database {
        let mut sources = SourceMap::new();
        let file = sources.add("test.bs", text).unwrap();
        let parse = backseat_syntax::parse(file, text).unwrap();
        Database::new(text, lower(&parse).unwrap(), parse.diagnostics().clone())
    }

    /// The function named `name`.
    fn function(db: &Database, name: &str) -> FunctionId {
        match db.lookup(name) {
            Some(crate::Definition::Function(id)) => id,
            other => panic!("`{name}` is not a function: {other:?}"),
        }
    }

    /// The evaluation sites of the function named `name`.
    fn sites(db: &Database, name: &str) -> Vec<EvaluationSite> {
        db.sites().of(function(db, name)).to_vec()
    }

    /// Whether a result of `site` is memoized.
    fn is_memoized(db: &Database, site: EvaluationSite) -> bool {
        db.evaluation_state().values.borrow().contains_key(&site)
    }

    /// Whether the BIR of the function named `name` is memoized.
    fn is_built(db: &Database, name: &str) -> bool {
        db.evaluation_state()
            .memoized_bir(function(db, name))
            .is_some()
    }

    /// Resets the cancellation flag of `db`.
    fn reset(db: &Database) {
        db.execution_policy().cancellation.reset();
    }

    /// `main` evaluates `early` (independent), then `outer`, whose BIR needs
    /// the nested evaluation of `inner`.
    const NESTED: &str = "function main() ~> I32 {\n    comptime let early = one();\n    comptime outer()\n}\n\
                          function outer() ~> I32 {\n    comptime inner()\n}\n\
                          function inner() ~> I32 {\n    42\n}\n\
                          function one() ~> I32 {\n    1\n}\n";

    #[test]
    fn a_nested_evaluation_canceled_during_an_evaluation_memoizes_nothing_that_depends_on_it() {
        let db = database(NESTED);
        let [early, transfer] = sites(&db, "main")[..] else {
            panic!("`main` should have two sites");
        };
        let [nested] = sites(&db, "outer")[..] else {
            panic!("`outer` should have one site");
        };
        // The flag is set while the evaluation of `comptime outer()` runs,
        // when the nested evaluation is about to start.
        db.evaluation_state()
            .cancel_at(CancelPoint::Evaluation(nested));
        assert_eq!(db.diagnostics(), Err(Canceled));

        // The nested evaluation, the BIR of `outer`, the evaluation that
        // needed it, the BIR of `main` and the diagnostics are not memoized.
        for site in [nested, transfer] {
            assert!(!is_memoized(&db, site), "{site:?}");
        }
        assert!(!is_built(&db, "outer"));
        assert!(!is_built(&db, "main"));
        assert_eq!(db.evaluation_state().diagnostics(), []);
        // The independent results that were completed before stay valid.
        assert_eq!(db.memoized_value(early), Some(Value::I32(1)));
        assert!(is_built(&db, "one"));

        reset(&db);
        assert_eq!(db.diagnostics(), Ok(&[][..]));
        assert_eq!(db.comptime_value(transfer), Ok(Some(Ok(Value::I32(42)))));
        assert_eq!(db.comptime_value(nested), Ok(Some(Ok(Value::I32(42)))));
        assert!(matches!(db.bir(), Ok(CheckedBir::Built(_))));
    }

    #[test]
    fn an_evaluation_canceled_in_the_interpreter_memoizes_nothing_that_depends_on_it() {
        let db = database(NESTED);
        let [early, transfer] = sites(&db, "main")[..] else {
            panic!("`main` should have two sites");
        };
        // The flag is set when the host has served `one`, so the
        // interpreter stops before its next step.
        db.evaluation_state()
            .cancel_at(CancelPoint::Host(function(&db, "one")));
        let main = function(&db, "main");
        assert_eq!(db.function_bir(main), Err(Canceled));
        assert!(!is_memoized(&db, early));
        assert!(!is_memoized(&db, transfer));
        assert!(!is_built(&db, "main"));
        assert!(is_built(&db, "one"));

        reset(&db);
        assert!(matches!(
            db.function_bir(main),
            Ok(CheckedFunctionBir::Built(_))
        ));
        assert_eq!(db.memoized_value(early), Some(Value::I32(1)));
    }

    #[test]
    fn a_run_canceled_while_a_function_is_built_is_canceled() {
        // Interpreting `main` requests the BIR of `outer`, whose evaluation is
        // canceled; the host stops the run.
        let text = "function main() ~> I32 {\n    outer()\n}\n\
                    function outer() ~> I32 {\n    comptime inner()\n}\n\
                    function inner() ~> I32 {\n    42\n}\n";
        let db = database(text);
        let [nested] = sites(&db, "outer")[..] else {
            panic!("`outer` should have one site");
        };
        let main = function(&db, "main");
        assert!(matches!(
            db.function_bir(main),
            Ok(CheckedFunctionBir::Built(_))
        ));
        db.evaluation_state()
            .cancel_at(CancelPoint::Evaluation(nested));
        assert_eq!(db.interpret(main), Err(Canceled));
        assert!(!is_memoized(&db, nested));
        assert!(!is_built(&db, "outer"));
        assert!(is_built(&db, "main"));

        reset(&db);
        assert_eq!(db.interpret(main), Ok(Ok(Value::I32(42))));
    }

    #[test]
    fn a_canceled_cycle_start_rolls_back_what_depends_on_the_cycle() {
        // Evaluating `a` closes the cycle f → g → f, which starts at the build
        // of `f`: `a` fails without a diagnostic of its own, and the cycle is
        // reported when the build of `f` finishes. The build is canceled
        // before that, at the evaluation of `comptime h()`.
        let text = "function f() ~> I32 {\n    comptime let a = g();\n    comptime h()\n}\n\
                    function g() ~> I32 {\n    f()\n}\n\
                    function h() ~> I32 {\n    1\n}\n\
                    function main() ~> I32 {\n    0\n}\n";
        let db = database(text);
        let [a, later] = sites(&db, "f")[..] else {
            panic!("`f` should have two sites");
        };
        db.evaluation_state()
            .cancel_at(CancelPoint::Evaluation(later));
        assert_eq!(db.diagnostics(), Err(Canceled));
        // The failure of `a` depends on the pending cycle: it is rolled back,
        // together with everything memoized since the build of `f` began.
        assert!(!is_memoized(&db, a));
        assert!(!is_built(&db, "g"));
        assert!(!is_built(&db, "f"));
        assert!(db.evaluation_state().cycles.borrow().is_empty());
        assert_eq!(db.evaluation_state().diagnostics(), []);

        // After the reset, the cycle is reported once, as without
        // cancellation.
        reset(&db);
        let expected = database(text);
        assert_eq!(db.diagnostics(), expected.diagnostics());
        let codes: Vec<_> = db
            .diagnostics()
            .unwrap()
            .iter()
            .filter_map(|diagnostic| diagnostic.code().map(DiagnosticCode::as_str))
            .collect();
        assert_eq!(codes, ["E0041"]);
    }

    #[test]
    fn internal_errors_of_the_host_are_internal_errors_of_the_evaluation() {
        // Only a compiler bug can give a called function an internal error;
        // simulate it.
        let db = database(
            "function answer() ~> I32 {\n    42\n}\n\nfunction main() ~> I32 {\n    comptime answer()\n}\n",
        );
        let bug = BirBuildError::MissingTailExpression {
            function: function(&db, "answer"),
        };
        db.evaluation_state().memoize_bir(
            function(&db, "answer"),
            CheckedFunctionBir::InternalError(bug.clone()),
        );
        let [site] = sites(&db, "main")[..] else {
            panic!("`main` should have one site");
        };
        let Ok(Some(Err(EvaluationFailure::Internal(error)))) = db.comptime_value(site) else {
            panic!("the evaluation should be an internal error");
        };
        assert!(matches!(
            &error,
            EvaluationInternalError::Interpreter { unit, .. } if unit == "comptime@6:5"
        ));
        assert_eq!(
            error.to_string(),
            format!("the compile-time evaluation comptime@6:5 failed: {bug}")
        );

        // Interpreting a function that calls it is an internal error too.
        let db = database(
            "function answer() ~> I32 {\n    42\n}\n\nfunction main() ~> I32 {\n    answer()\n}\n",
        );
        let main = function(&db, "main");
        db.evaluation_state().memoize_bir(
            function(&db, "answer"),
            CheckedFunctionBir::InternalError(bug.clone()),
        );
        let Ok(Err(InterpretError::Internal(error))) = db.interpret(main) else {
            panic!("the run should be an internal error");
        };
        assert!(matches!(
            &error,
            EvaluationInternalError::Interpretation { function, .. } if *function == main
        ));
        assert_eq!(
            error.to_string(),
            format!("interpreting the function {main} failed: {bug}")
        );
    }

    #[test]
    fn binding_units_are_named_after_the_comptime_of_the_statement() {
        let db = database(
            "function answer() ~> I32 {\n    42\n}\n\nfunction main() ~> I32 {\n    comptime let value = answer();\n    comptime value\n}\n",
        );
        let binding = sites(&db, "main")[0];
        assert!(matches!(binding, EvaluationSite::Binding(_)));
        assert_eq!(unit_name(&db, binding), "comptime@6:5");
    }

    #[test]
    fn line_col_counts_lines_and_characters() {
        assert_eq!(line_col("ab\ncd", 4), Some(LineCol::new(1, 1)));
        assert_eq!(line_col("ab\r\ncd", 4), Some(LineCol::new(1, 0)));
        assert_eq!(line_col("äb", 2), Some(LineCol::new(0, 1)));
        assert_eq!(line_col("ab", 3), None);
    }

    #[test]
    fn collapse_counts_repeated_frames() {
        let frame = |function: Option<u32>| FrameInfo {
            function: function.map(FuncId::new),
            call_span: None,
        };
        let stack = [frame(Some(1)), frame(Some(1)), frame(Some(0)), frame(None)];
        assert_eq!(
            collapse(&stack),
            [(FuncId::new(1), None, 2), (FuncId::new(0), None, 1)]
        );
    }
}
