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

/// A compile-time evaluation found a violated compiler invariant (decision
/// record 0010-interpreter-and-host-interface, §8). It is never a
/// diagnostic of the program.
///
/// Until queries can be canceled (#159), a canceled evaluation is reported
/// as this error as well.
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
    /// the host, a cycle that the database did not detect, or because the
    /// evaluation was canceled.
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
    /// internal error of the interpreter or the host, a cycle that the
    /// database did not detect, or because it was canceled.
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
}

/// A cycle that has been detected but not yet reported.
#[derive(Clone, Debug)]
struct PendingCycle {
    /// The entry that the cycle starts and ends at.
    start: ActivityId,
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

/// The evaluation state of one revision: the memoized values, the
/// diagnostics of failed evaluations, the active stack and the pending
/// cycles.
///
/// No borrow of these cells is held across an operation that may evaluate,
/// so evaluations can nest.
#[derive(Default, Debug)]
pub(crate) struct EvaluationState {
    /// The memoized result of each evaluated site.
    values: RefCell<HashMap<EvaluationSite, Result<Value, EvaluationFailure>>>,
    /// The diagnostics of failed evaluations, in the order they were found.
    diagnostics: RefCell<Vec<Diagnostic>>,
    /// The operations in progress, innermost last.
    active: RefCell<Vec<Active>>,
    /// The cycles detected but not yet reported.
    cycles: RefCell<Vec<PendingCycle>>,
    /// The identity of the next entry of the active stack.
    next_id: Cell<ActivityId>,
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

    /// Pushes `activity` on the active stack and returns its identity.
    fn push(&self, activity: Activity) -> ActivityId {
        let id = self.next_id.get();
        self.next_id.set(id.saturating_add(1));
        self.active.borrow_mut().push(Active { id, activity });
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
}

/// The checked BIR of the function `function`, built after evaluating the
/// sites of its body in source order (decision record
/// 0010-interpreter-and-host-interface, §6), together with the chain of a
/// pending cycle if the build is a member of one that it does not start.
///
/// The sites are evaluated also if the function has semantic errors of its
/// own elsewhere; they are not evaluated if it has syntax errors of its own,
/// because the parser reports only the first problem of a body.
pub(crate) fn function_bir(
    db: &Database,
    function: FunctionId,
) -> (CheckedFunctionBir, Option<Vec<FuncId>>) {
    let state = db.evaluation_state();
    let id = state.push(Activity::Build(function));
    let mut internal = None;
    let mut failed = false;
    if !db.has_own_syntax_errors(function) {
        for &site in db.sites().of(function) {
            match evaluate_site(db, site) {
                Ok(_) => {}
                Err(EvaluationFailure::Internal(error)) => {
                    internal.get_or_insert(BirBuildError::Evaluation { site, error });
                }
                Err(EvaluationFailure::NotPerformed | EvaluationFailure::Failed) => failed = true,
            }
        }
    }
    state.pop(id);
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
    (result, cycle)
}

/// The result of evaluating `site`, memoized per revision.
///
/// Evaluating a site first evaluates the earlier sites of the same body.
/// A site whose evaluation is already in progress closes a cycle; the
/// request then fails without memoizing anything, and the evaluation in
/// progress records the result.
pub(crate) fn evaluate_site(
    db: &Database,
    site: EvaluationSite,
) -> Result<Value, EvaluationFailure> {
    let state = db.evaluation_state();
    if let Some(result) = state.values.borrow().get(&site) {
        return result.clone();
    }
    if let Some(index) = state.position(Activity::Evaluate(site)) {
        let closing = db
            .sites()
            .function(site)
            .and_then(|function| func_id(db, function));
        state.close_cycle(db, index, closing);
        return Err(EvaluationFailure::Failed);
    }
    let result = perform(db, site);
    state
        .values
        .borrow_mut()
        .entry(site)
        .or_insert(result)
        .clone()
}

/// Evaluates `site`, which is not memoized and not in progress.
fn perform(db: &Database, site: EvaluationSite) -> Result<Value, EvaluationFailure> {
    let Some(function) = db.sites().function(site) else {
        return Err(EvaluationFailure::NotPerformed);
    };
    if db.has_own_syntax_errors(function) || has_errors(db, site) {
        return Err(EvaluationFailure::NotPerformed);
    }
    for &earlier in db.sites().of(function) {
        if earlier == site {
            break;
        }
        // Earlier sites are inputs (bindings) or merely come first; their
        // failures are reported where they occur.
        let _ = evaluate_site(db, earlier);
    }
    let unit = unit_name(db, site);
    let state = db.evaluation_state();
    let id = state.push(Activity::Evaluate(site));
    let result = run(db, site, &unit);
    state.pop(id);
    let result = match result {
        Ok(value) => Ok(value),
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
    result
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
pub(crate) fn interpret(db: &Database, function: FunctionId) -> Result<Value, InterpretError> {
    let entry = match db.function_bir(function) {
        CheckedFunctionBir::Built(entry) => entry,
        CheckedFunctionBir::HasErrors => return Err(InterpretError::NotPerformed),
        CheckedFunctionBir::InternalError(error) => {
            return Err(InterpretError::Internal(
                EvaluationInternalError::Function {
                    function,
                    error: Box::new(error),
                },
            ));
        }
    };
    let host = SemaHost { db };
    evaluate(&host, &entry, db.execution_policy()).map_err(|error| match error.kind {
        EvaluationErrorKind::Host(HostError::HasErrors) => InterpretError::NotPerformed,
        EvaluationErrorKind::StepBudgetExhausted { .. }
        | EvaluationErrorKind::CallDepthExceeded { .. } => InterpretError::Failed(error),
        // The run is not on the active stack, so a request of the host closes
        // no cycle, and a function on a cycle has no BIR: a cycle error
        // here is a compiler bug.
        EvaluationErrorKind::Host(HostError::Cycle { .. } | HostError::Internal(_))
        | EvaluationErrorKind::Internal(_)
        | EvaluationErrorKind::Canceled => {
            InterpretError::Internal(EvaluationInternalError::Interpretation { function, error })
        }
    })
}

/// Why [`run`] produced no value.
enum Run {
    /// The unit could not be built.
    Build(Failure),
    /// The interpreter failed.
    Evaluate(EvaluationError),
}

/// Builds the unit of `site`, named `unit`, and evaluates it with the
/// database's execution policy. Every evaluation, a nested one included,
/// starts with the full budgets (decision record 0011-execution-policy,
/// §1).
fn run(db: &Database, site: EvaluationSite, unit: &str) -> Result<Value, Run> {
    let unit = bir::unit(db, site, unit).map_err(Run::Build)?;
    let host = SemaHost { db };
    evaluate(&host, &unit, db.execution_policy()).map_err(Run::Evaluate)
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
    db.evaluation_state()
        .diagnostics
        .borrow_mut()
        .push(diagnostic);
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
struct SemaHost<'db> {
    /// The database whose functions are served.
    db: &'db Database,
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
        match self.db.function_bir_tracked(function) {
            (CheckedFunctionBir::Built(function), _) => Ok(function),
            (CheckedFunctionBir::HasErrors, Some(chain)) => Err(HostError::Cycle { chain }),
            (CheckedFunctionBir::HasErrors, None) => Err(HostError::HasErrors),
            (CheckedFunctionBir::InternalError(error), _) => {
                Err(HostError::Internal(error.to_string()))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
