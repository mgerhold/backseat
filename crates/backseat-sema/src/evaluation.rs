//! Compile-time evaluation (decision records 0009-compile-time-expressions,
//! §9, 0010-interpreter-and-host-interface, §4–§8, and
//! 0011-execution-policy): the evaluation sites of the bodies, the
//! evaluation of a site through the interpreter, the host that serves
//! checked BIR to the interpreter, the active stack with cycle detection,
//! the nesting limit, the diagnostics of failed evaluations, and the
//! interpretation of a function ([`interpret`], decision record
//! 0010-interpreter-and-host-interface, §9).
//!
//! # Header sites
//!
//! A type position of a header that contains a call is an evaluation site
//! too ([`EvaluationSite::Type`], decision 0020-classes-and-type-values,
//! §7): the signature of its function depends on its value. Type checking
//! reads signatures as they are memoized, so every operation that type-checks
//! code first evaluates the header sites it needs, here, where evaluations
//! can stop and nest ([`ensure_owner`]): the sites of the function's own
//! header and of the functions that its body or type position calls, in
//! source order. A request for the signature of a function whose header
//! site is in progress closes a cycle like a request for a function whose
//! BIR is being built; its step is labeled "needs the signature of `f`".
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
//! # Nesting
//!
//! An evaluation is **nested** when it runs while the host serves a
//! function to another evaluation (decision record
//! 0010-interpreter-and-host-interface, §7), which is Rust recursion. The
//! nesting limit of the execution policy, `max_evaluation_nesting`, bounds
//! it (decision record 0011-execution-policy, §1):
//!
//! - The **height** of a performed evaluation is the number of evaluations
//!   on its longest chain of nested evaluations, itself included: one more
//!   than the largest height of the functions served to it. The height of a
//!   function's BIR is the largest height of the sites of its body, `0`
//!   without any. Heights are memoized with the results, in the journal.
//! - An evaluation fails with `E0044` when the host serves it a function
//!   whose height is at least the limit, so that its own height would
//!   exceed it. It stops at the first such function: the host refuses the
//!   request with [`HostError::Abandoned`], as it does when a build it
//!   started defers an evaluation, and records why; [`HostError::Canceled`]
//!   is only used for a real cancellation. The evaluations below
//!   it succeeded, and the ones above it are not performed, because they
//!   need its function, which has errors: one diagnostic, no cascade. With
//!   the limit `0`, every evaluation fails without running.
//! - The active stack holds at most as many evaluations as the limit
//!   allows. An evaluation that would start on a full stack is **deferred**:
//!   the operations on the stack are [abandoned](self#abandoned-operations),
//!   the root request (a query) performs the deferred evaluation from an
//!   empty stack, and then retries ([`at_root`]). Only completed results are
//!   memoized, and each depends only on the memoized results below it, so a
//!   result doesn't depend on the order of the queries.
//! - A cycle with more evaluations than the limit can't close on the stack:
//!   an evaluation is deferred again while it is still pending. The cycle
//!   is reported once with `E0044`, on its member that comes first in
//!   source order, and all its members fail ([`long_cycle`]). A cycle that
//!   fits on the stack is reported with `E0041` as above.
//! - A chain of misses of memo entries with ever new keys never closes: once
//!   more misses are deferred than the limit allows levels, the chain is
//!   reported once with `E0044`, on the outermost evaluation of the root
//!   request, and the deferred misses fail ([`endless_chain`]).
//!
//! # Stack
//!
//! Each level of nesting holds sema's and the interpreter's frames on the
//! Rust stack (the interpreter's own calls do not recurse on it). Analyses
//! run on threads with different stacks: the CLI's main thread, the
//! language server's worker threads (2 MiB, Rust's default for spawned
//! threads) and test threads. So that nesting up to the limit ends in
//! `E0044` (an evaluation nested too deeply) and never in a stack overflow
//! on any of them, the stack grows on demand ([`evaluate_on_stack`], with
//! the crate `stacker`): every run of the interpreter, and so every level
//! of nesting, starts with a check, and a run that would start with less
//! than [`STACK_RED_ZONE`] (1 MiB) of stack left runs on a new segment of
//! [`STACK_SEGMENT`] (4 MiB), which is freed when the run returns.
//!
//! The budget: one level takes about 20 KiB in a debug build, also under
//! `cargo llvm-cov`, and at most about 28 KiB between two checks in the
//! tests of this crate, so the red zone holds the frames from one check to
//! the next many times over, together with the work of the deepest level
//! (type checking, lowering) that starts no evaluation. A segment holds
//! about 150 levels above its red zone, so the default limit of 64 levels
//! needs at most one segment at a time.
//!
//! # Abandoned operations
//!
//! An operation is **abandoned** when it stops without a result: sema
//! checks the cancellation flag of the execution policy before it starts an
//! evaluation, and the interpreter checks it before every step (decision
//! record 0011-execution-policy, §3); and an evaluation is deferred when the
//! active stack is full ([nesting](self#nesting)). An abandoned operation
//! memoizes nothing and returns its [`Stop`]; the operations below it on
//! the active stack are abandoned in turn, so the stop reaches the root
//! request, which returns [`Canceled`] or performs the deferred
//! evaluation. Nothing that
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
//!
//! # Requests into other modules
//!
//! While the program is constructed, the analysis works for a **unit**:
//! a compile-time block, while its body is checked ([`Activity::Check`])
//! or while it runs, or the fixing of a field's type (see
//! [`crate::scheduler`]). Whatever the unit needs of a declaration of
//! another module beyond its name and identity is a **request** into that
//! module (decision 0025-modules-imports-and-the-scheduler, §14, §15):
//!
//! - the signature of a function or extern function that a checked call
//!   needs ([`ensure_signature`]), and the class on the left of a called
//!   path, whose state has the static function ([`ensure_root`]);
//! - the checked BIR of a function, to call or run it ([`build`]), also of
//!   a memoized factory;
//! - the fixed type of a field ([`fields::fix`]) and reflection on a class
//!   (`field_count`, `field_name`, `FieldType`).
//!
//! A request into a `NotStarted` module constructs it inside the request, on
//! top of the active stack, and the operations in progress for the unit go
//! on afterwards: the events of the nested construction change keys of the
//! requested module only, which the requester has not read (decision
//! 0027-dependency-tracking-and-invalidation, §8; see [`ActiveStack`]).
//! A request that fails (a cycle across modules) makes the
//! host refuse the call as one into code with errors, so that the run
//! fails without a diagnostic of its own; a check continues, and its unit
//! fails afterwards.
//!
//! # Dependency records
//!
//! Every evaluation of a site and every BIR build is a computation of its
//! own ([`crate::tracking`]; decision
//! 0027-dependency-tracking-and-invalidation, §3): its memo keeps the keys
//! it read, transitively, the results it read, the diagnostics of failed
//! evaluations reported in it and a serial number. A memo is valid while
//! no key it read has changed; a reader validates it, merges its record
//! into its own and computes it again otherwise. The journal entries name
//! a memo by its serial number, so rolling back a segment never removes a
//! newer result of the same site. A result memoized while a cycle was
//! pending gets the record of the cycle's start too, so it is discarded
//! with it.
//!
//! What a unit or a field's fixing requested, for its kept diagnostics, is
//! the set of results its own record read that are still valid when it
//! ends ([`read_results`]; §9). Results that depend on the context of a
//! unit, a failure at a nesting depth (`E0044`, an evaluation nested too
//! deeply), the failed evaluations of a walk and a request that failed on
//! a module that is Processing, read the key of the unit's scope and are
//! discarded when its transaction ends (§6).

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use backseat_ast::{
    AstError, BindingId, ComptimeBlockId, DeclId, Expr, ExprId, FieldId, FunctionId, MemberId,
    ModuleId, NodeId, Origin, Stmt, StmtId, TypeExpr, TypeExprId, comptime_name,
};
use backseat_base::{Span, TextSize};
use backseat_diagnostics::Diagnostic;
use backseat_interpreter::{
    EvaluationError, EvaluationErrorKind, ExecutionPolicy, FrameInfo, Host, HostError, Refusal,
    SpliceLiteral, Stopped, TokenSequenceHandle, TypeHandle, Value,
};
use backseat_ir::{ClassLiteral, ClassStep, Constant, FuncId, Function};

use crate::bir::{self, BirBuildError, BuildFailure, CheckedFunctionBir};
use crate::chain::chain_note;
use crate::construct::{block_keyword_span, run_name};
use crate::database::{Database, span_owns_error};
use crate::inject;
use crate::instance::Printed;
use crate::intrinsics::{self, IntrinsicFailure, Rejection};
use crate::memo::{EntryState, MemoId, MemoKey};
use crate::module::AllModules;
use crate::path::{left_type, path_callable, requires_static_left};
use crate::resolve::{callable_name, node_span, with_primary};
use crate::scheduler::{Requested, Unit};
use crate::scope::{
    Anchor, Context, Owner, anonymous_functions, field_types, header_types, is_called,
    program_functions, site_expr,
};
use crate::splice;
use crate::tracking::{Captured, Computed, Read, Record, Reported, Tracker};
use crate::ty::{Callable, Type};
use crate::typeck::owner_roots;
use crate::walk::{ExprWalk, WalkEvent};

pub(crate) mod fields;

pub(crate) use fields::fix_at_root as fix_field_at_root;

/// Code of the diagnostic for an evaluation that depends on its own result.
const EVALUATION_CYCLE: &str = "E0041";
/// Code of the diagnostic for an evaluation that exhausted its step budget.
const STEP_BUDGET_EXHAUSTED: &str = "E0042";
/// Code of the diagnostic for an evaluation that exceeded the call-depth
/// limit.
const CALL_DEPTH_EXCEEDED: &str = "E0043";
/// Code of the diagnostic for an evaluation that is nested more deeply than
/// the nesting limit allows.
const NESTING_EXCEEDED: &str = "E0044";
/// The stack, in bytes, that must remain when the interpreter starts a run;
/// with less, the run gets a new segment (see [stack](self#stack)): 1 MiB.
const STACK_RED_ZONE: usize = 1024 * 1024;
/// The size, in bytes, of a new stack segment (see [stack](self#stack)):
/// 4 MiB.
const STACK_SEGMENT: usize = 4 * 1024 * 1024;
/// Code of the diagnostic for an extern function called at compile time.
const EXTERN_CALL: &str = "E0050";

/// The largest number of call-stack labels of a diagnostic, counted after
/// collapsing repeated frames (decision record
/// 0010-interpreter-and-host-interface, §8).
const MAX_FRAME_LABELS: usize = 8;

/// An evaluation site (decision record 0010-interpreter-and-host-interface,
/// §5): a transfer, the initializer of a `comptime let`, or a header type
/// position that contains a call.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum EvaluationSite {
    /// A transfer: a `comptime` expression in a runtime context, identified
    /// by the compile-time expression.
    Transfer(ExprId),
    /// The initializer of a binding, identified by its `comptime let`
    /// statement.
    Binding(StmtId),
    /// A type position of the header of a function or an extern function
    /// that contains a call (decision 0020-classes-and-type-values, §7): a
    /// parameter type or a return type, identified by the type expression.
    /// Its unit `type@L:C` returns a value of type `Type`, the handle of the
    /// type that the position denotes.
    Type(TypeExprId),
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
    /// (`E0041`, `E0042`, `E0043` or `E0044`).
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
///
/// The message describes the violated invariant without the prefix
/// `internal compiler error: `, like the nested [`BirBuildError`] and the
/// nested internal error of the interpreter or the host: only whoever
/// reports the error adds the prefix, once, for example
/// [`InterpretError::Internal`] or the driver.
#[derive(Clone, PartialEq, Eq, Debug, thiserror::Error)]
pub enum EvaluationInternalError {
    /// The evaluation unit could not be built.
    #[error("the compile-time evaluation unit {unit} cannot be built: {error}")]
    UnitBuild {
        /// The name of the unit, `comptime@L:C`.
        unit: String,
        /// The error of building the unit.
        error: Box<BirBuildError>,
    },
    /// The interpreter stopped with an internal error, an internal error of
    /// the host, or a cycle that the database did not detect.
    #[error("the compile-time evaluation {unit} failed: {}", description(.error))]
    UnitEvaluation {
        /// The name of the unit, `comptime@L:C`.
        unit: String,
        /// The interpreter's error with its frame stack.
        error: EvaluationError,
    },
    /// The function to interpret ([`Database::interpret`]) has no BIR
    /// because building it found a violated invariant.
    #[error("the function {function} cannot be interpreted: {error}")]
    FunctionBuild {
        /// The function to interpret.
        function: FunctionId,
        /// The error of building its BIR.
        error: Box<BirBuildError>,
    },
    /// A compile-time block could not begin, commit or roll back its AST
    /// transaction (decision 0014-transactions-and-compile-time-blocks, §2).
    #[error("the compile-time block {unit} cannot use its AST transaction: {error}")]
    Transaction {
        /// The name of the block, `comptime@L:C`.
        unit: String,
        /// The error of the AST store.
        error: AstError,
    },
    /// Interpreting a function ([`Database::interpret`]) stopped with an
    /// internal error of the interpreter or the host, or a cycle that the
    /// database did not detect.
    #[error("interpreting the function {function} failed: {}", description(.error))]
    FunctionInterpretation {
        /// The interpreted function.
        function: FunctionId,
        /// The interpreter's error with its frame stack.
        error: EvaluationError,
    },
}

/// The message of the interpreter's `error` nested in an
/// [`EvaluationInternalError`]: an internal error of the interpreter or the
/// host is described without the prefix `internal compiler error: ` that
/// [`EvaluationErrorKind`] adds when it reports one, and any other error as
/// the interpreter reports it.
fn description(error: &EvaluationError) -> String {
    match &error.kind {
        EvaluationErrorKind::Internal(internal) => internal.to_string(),
        EvaluationErrorKind::Host(Refusal::Internal(description)) => description.clone(),
        EvaluationErrorKind::Host(
            Refusal::HasErrors
            | Refusal::Cycle { .. }
            | Refusal::Denied(_)
            | Refusal::Rejected
            | Refusal::Extern(_),
        )
        | EvaluationErrorKind::StepBudgetExhausted { .. }
        | EvaluationErrorKind::CallDepthExceeded { .. }
        | EvaluationErrorKind::Mismatch { .. }
        | EvaluationErrorKind::PathCallArgumentCount { .. }
        | EvaluationErrorKind::PathCallArgumentType { .. }
        | EvaluationErrorKind::ArithmeticOverflow { .. } => error.to_string(),
    }
}

/// Why [`Database::interpret`] produced no value (decision record
/// 0010-interpreter-and-host-interface, §9).
///
/// Interpreting a function is not part of the program's analysis: its
/// failure is returned here and never reported as a diagnostic.
#[derive(Clone, PartialEq, Eq, Debug, thiserror::Error)]
pub enum InterpretError {
    /// Not performed: the function has parameters, whose arguments the run
    /// would have to guess (decision 0017-first-output-slice, §2), or the
    /// function or a function it calls has errors; they are reported by
    /// [`Database::diagnostics`].
    #[error("the function or a function it calls has errors")]
    NotPerformed,
    /// The run failed with a program error, an exhausted step budget or an
    /// exceeded call-depth limit, with the interpreter's structured error
    /// and its frame stack.
    #[error("{0}")]
    Failed(EvaluationError),
    /// A violated compiler invariant. This is where sema reports the
    /// [`EvaluationInternalError`], so the message adds the prefix
    /// `internal compiler error: ` to its description, which has none itself;
    /// a caller that nests the error in an internal error of its own, such as
    /// the driver, uses the [`EvaluationInternalError`] instead.
    #[error("internal compiler error: {0}")]
    Internal(EvaluationInternalError),
}

impl InterpretError {
    /// The code of the diagnostic that compile-time evaluation reports for
    /// the program error of a [`Failed`](Self::Failed) run, where it
    /// follows from the error alone: `E0042` (an exhausted step budget),
    /// `E0043` (an exceeded call-depth limit), `E0045` (a request that needs
    /// a capability that is not granted), `E0050` (an extern function called
    /// at compile time) and `E0082` (an arithmetic overflow, decision
    /// 0033-core-library-and-prelude, §6). `None` for any other run: the code
    /// of a rejected request or a failed check depends on what the host
    /// recorded for it, which a run of a function does not keep.
    #[must_use]
    pub const fn program_error_code(&self) -> Option<&'static str> {
        let Self::Failed(error) = self else {
            return None;
        };
        match &error.kind {
            EvaluationErrorKind::StepBudgetExhausted { .. } => Some(STEP_BUDGET_EXHAUSTED),
            EvaluationErrorKind::CallDepthExceeded { .. } => Some(CALL_DEPTH_EXCEEDED),
            EvaluationErrorKind::Host(Refusal::Denied(_)) => Some(intrinsics::CAPABILITY_DENIED),
            EvaluationErrorKind::Host(Refusal::Extern(_)) => Some(EXTERN_CALL),
            EvaluationErrorKind::ArithmeticOverflow { .. } => Some(intrinsics::ARITHMETIC_OVERFLOW),
            EvaluationErrorKind::Host(
                Refusal::HasErrors
                | Refusal::Cycle { .. }
                | Refusal::Rejected
                | Refusal::Internal(_),
            )
            | EvaluationErrorKind::Internal(_)
            | EvaluationErrorKind::Mismatch { .. }
            | EvaluationErrorKind::PathCallArgumentCount { .. }
            | EvaluationErrorKind::PathCallArgumentType { .. } => None,
        }
    }
}

/// The evaluation sites of all function bodies, headers and field types of
/// a file, and the left sides of its paths that need an evaluation.
#[derive(Clone, Default, PartialEq, Eq, Debug)]
pub(crate) struct Sites {
    /// The sites of each function's body in source order: the binding of
    /// each `comptime let` statement, and the transfers and the left sides
    /// of the paths in the runtime contexts of each expression statement,
    /// then those of its tail expression.
    by_function: HashMap<FunctionId, Vec<EvaluationSite>>,
    /// The function whose body contains each site.
    functions: HashMap<EvaluationSite, FunctionId>,
    /// The `comptime let` statement that introduces each binding.
    bindings: HashMap<BindingId, StmtId>,
    /// The header sites of each function, static function and extern
    /// function, in source order: the parameter types, then the return
    /// type.
    by_callable: HashMap<Callable, Vec<EvaluationSite>>,
    /// The function or extern function whose header contains each header
    /// site.
    callables: HashMap<TypeExprId, Callable>,
    /// The type of each field of a declared class that is a site (decision
    /// 0020-classes-and-type-values, §7, rule 1).
    fields: HashSet<TypeExprId>,
    /// The left sides of called paths that contain a call and are evaluated
    /// as part of another evaluation (owner preference 2 on #333), with that
    /// evaluation.
    nested: HashMap<TypeExprId, Anchor>,
}

impl Sites {
    /// Collects the evaluation sites of the database's input.
    pub(crate) fn collect(db: &Database) -> Self {
        let ast = db.program_now();
        let mut sites = Self::default();
        let functions = program_functions(ast);
        let callables = functions.iter().map(|&id| Callable::Function(id)).chain(
            ast.all_extern_functions()
                .map(|(id, _)| Callable::Extern(id)),
        );
        for callable in callables {
            let list: Vec<EvaluationSite> = header_types(ast, callable)
                .into_iter()
                .filter(|&type_expr| site_expr(ast, type_expr).is_some())
                .map(EvaluationSite::Type)
                .collect();
            for &site in &list {
                if let EvaluationSite::Type(type_expr) = site {
                    sites.callables.insert(type_expr, callable);
                }
            }
            if !list.is_empty() {
                sites.by_callable.insert(callable, list);
            }
        }
        for (class, _) in ast.all_classes() {
            for (_, type_expr) in field_types(ast, class) {
                if site_expr(ast, type_expr).is_some() {
                    sites.fields.insert(type_expr);
                }
            }
        }
        for (type_expr, left) in db.body_scopes().lefts() {
            if let Some(anchor) = left.anchor
                && is_called(ast, left.path)
                && site_expr(ast, type_expr).is_some()
            {
                sites.nested.insert(type_expr, anchor);
            }
        }
        // The bodies of the static functions of anonymous classes are
        // evaluated per created type (decision 0022-factories-and-identity,
        // §6), with the same sites.
        let anonymous = db
            .body_scopes()
            .anonymous_classes()
            .iter()
            .flat_map(|&class| anonymous_functions(ast, class));
        for function in functions.into_iter().chain(anonymous) {
            let Some(block) = ast
                .function(function)
                .and_then(|function| ast.block(function.body()))
            else {
                continue;
            };
            let mut list = Vec::new();
            for &statement in block.statements() {
                match ast.stmt(statement) {
                    Some(Stmt::ComptimeLet { binding, .. }) => {
                        sites.bindings.insert(*binding, statement);
                        list.push(EvaluationSite::Binding(statement));
                    }
                    Some(Stmt::Expr { expr }) => transfers(db, *expr, &mut list),
                    None => {}
                }
            }
            if let Some(tail) = block.tail() {
                transfers(db, tail, &mut list);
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
    /// an evaluation site of a body of the input.
    pub(crate) fn function(&self, site: EvaluationSite) -> Option<FunctionId> {
        self.functions.get(&site).copied()
    }

    /// The header sites of `callable`, in source order.
    pub(crate) fn header(&self, callable: Callable) -> &[EvaluationSite] {
        self.by_callable.get(&callable).map_or(&[], Vec::as_slice)
    }

    /// The function or extern function whose header contains `site`, or
    /// `None` if `site` is not a header site of the input.
    pub(crate) fn callable(&self, site: EvaluationSite) -> Option<Callable> {
        match site {
            EvaluationSite::Type(type_expr) => self.callables.get(&type_expr).copied(),
            EvaluationSite::Transfer(_) | EvaluationSite::Binding(_) => None,
        }
    }

    /// Whether `site` is an evaluation site of the input, of a body, a
    /// header or a field, or a left side of a path that is evaluated as part
    /// of another evaluation.
    pub(crate) fn contains(&self, site: EvaluationSite) -> bool {
        self.function(site).is_some()
            || self.callable(site).is_some()
            || matches!(site, EvaluationSite::Type(type_expr)
                if self.fields.contains(&type_expr) || self.nested.contains_key(&type_expr))
    }

    /// The evaluation that the left side `type_expr` of a path is evaluated
    /// as part of, if it is evaluated without a unit of its own.
    pub(crate) fn anchor(&self, type_expr: TypeExprId) -> Option<Anchor> {
        self.nested.get(&type_expr).copied()
    }

    /// The sites that are evaluated as units with names of their own: the
    /// sites of the bodies, the header sites and the field sites, in no
    /// particular order.
    pub(crate) fn named(&self) -> Vec<EvaluationSite> {
        self.functions
            .keys()
            .copied()
            .chain(
                self.callables
                    .keys()
                    .map(|&type_expr| EvaluationSite::Type(type_expr)),
            )
            .chain(
                self.fields
                    .iter()
                    .map(|&type_expr| EvaluationSite::Type(type_expr)),
            )
            .collect()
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
    /// Building the BIR of a function, for a created type if it is a static
    /// function of an anonymous class (decision
    /// 0022-factories-and-identity, §6).
    Build(FunctionId, Option<TypeHandle>),
    /// Evaluating a site, for a created type if it is in the body of a
    /// static function of an anonymous class.
    Evaluate(EvaluationSite, Option<TypeHandle>),
    /// Running a compile-time block (decision
    /// 0014-transactions-and-compile-time-blocks, §3) or a hook (decision
    /// 0026-initialization-hooks-and-edit-ownership, §7): one level of
    /// nesting that is never deferred, the root of the stack unless the run
    /// belongs to a nested construction (decision
    /// 0025-modules-imports-and-the-scheduler, §14).
    Run(Origin),
    /// Checking the body of a compile-time block before it runs, with the
    /// header sites it needs, or the signature of a hook's handler before
    /// the hook runs: one level of nesting, like its run, so that a request
    /// that the check raises nests the requested module's construction on
    /// top of it (owner answer on #390).
    Check(Origin),
    /// Fixing the type of a field (decision 0021-reflection, §2, §9; see
    /// [`fields`]).
    Fix(FieldId),
    /// The miss of a memo entry (decision 0022-factories-and-identity,
    /// §8): a nested evaluation that counts as one level of nesting.
    Memo(MemoId),
    /// The run of the transformer of an operator use (decision 0034, §5):
    /// an evaluation that counts as one level of nesting.
    Expand(ExprId),
}

/// The next level of the longest chain of nested evaluations below an
/// evaluation (see [nesting](self#nesting)): a served function, whose
/// height is that of the deepest site of its body, or a memo entry, whose
/// miss is one level of its own.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Deep {
    /// A served function.
    Function(FunctionId),
    /// A memo entry that a call hit or missed.
    Memo(MemoId),
}

/// An evaluation that the deferral performs from an empty stack (see
/// [nesting](self#nesting)): the evaluation of a site or the miss of a memo
/// entry.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Work {
    /// The evaluation of a site.
    Site(EvaluationSite),
    /// The miss of a memo entry, with its call.
    Memo(MemoId, Option<Span>),
}

impl Activity {
    /// Whether the activity counts as a level of nesting (see
    /// [`EvaluationState::depth`]).
    const fn is_level(self) -> bool {
        matches!(
            self,
            Self::Evaluate(..) | Self::Run(_) | Self::Check(_) | Self::Memo(_) | Self::Expand(_)
        )
    }
}

impl Work {
    /// The name of the work in the chains of `E0044`: the function that
    /// contains the site, or the memoized factory.
    fn name(self, db: &Database) -> String {
        match self {
            Self::Site(site) => site_function_name(db, site),
            Self::Memo(id, _) => crate::memo::factory_name(db, id),
        }
    }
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
    /// The length of the journal of its evaluation state when the
    /// operation started.
    mark: usize,
}

/// A request for the signature of a function that a call needs, which
/// evaluates a header site of the function: a step of a cycle through
/// header sites (see [header sites](self#header-sites)).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Step {
    /// The function or extern function whose signature is needed.
    callable: Callable,
    /// The header site of `callable` that the request evaluates.
    site: EvaluationSite,
    /// The call that needs the signature.
    call: Option<Span>,
}

/// The memoized result of evaluating a site, with its nesting height (see
/// [nesting](self#nesting)).
#[derive(Clone, Debug)]
struct SiteMemo {
    /// The result of the evaluation.
    result: Result<Value, EvaluationFailure>,
    /// The number of evaluations on the longest chain of nested evaluations
    /// that starts at the site, the site included; `0` if the evaluation
    /// was not performed or failed.
    height: u32,
    /// The function or memo entry served to the evaluation whose height is
    /// the largest, if one has a height above zero: the next level of the
    /// longest chain.
    deepest: Option<Deep>,
    /// The evaluation unit that the completed evaluation built, if it got
    /// that far ([`Database::evaluation_units`]). It is memoized and rolled
    /// back with the result, so no unit of an abandoned evaluation remains.
    unit: Option<Rc<Function>>,
    /// What the evaluation read, once it is memoized (see
    /// [`crate::tracking`]).
    record: Rc<Record>,
    /// The diagnostics of failed evaluations reported in the evaluation
    /// itself, outside of the results it read, once it is memoized.
    diagnostics: Rc<[Reported]>,
    /// The serial number of the memoized result, `0` before it is
    /// memoized.
    serial: u64,
}

impl SiteMemo {
    /// The memo of an evaluation that produced `value`, with the height and
    /// deepest entry of what it was `served`, without a unit.
    fn performed(value: Value, served: &Served) -> Self {
        Self {
            result: Ok(value),
            height: served.height.saturating_add(1),
            deepest: served.deep,
            ..Self::failed(EvaluationFailure::Failed)
        }
    }

    /// The memo of an evaluation that failed or was not performed, without
    /// a unit.
    fn failed(failure: EvaluationFailure) -> Self {
        Self {
            result: Err(failure),
            height: 0,
            deepest: None,
            unit: None,
            record: Rc::default(),
            diagnostics: Rc::new([]),
            serial: 0,
        }
    }
}

/// The memoized checked BIR of a function, with its nesting height (see
/// [nesting](self#nesting)).
#[derive(Clone, Debug)]
struct BirMemo {
    /// The checked BIR.
    result: CheckedFunctionBir,
    /// The largest height of the sites of the function's body; `0` if it
    /// has none.
    height: u32,
    /// The site of the body with that height, if it is above zero: the next
    /// evaluation of the longest chain.
    deepest: Option<EvaluationSite>,
    /// What the build read, once it is memoized (see
    /// [`crate::tracking`]).
    record: Rc<Record>,
    /// The diagnostics of failed evaluations reported in the build itself,
    /// outside of the results it read, once it is memoized.
    diagnostics: Rc<[Reported]>,
    /// The serial number of the memoized result, `0` before it is
    /// memoized.
    serial: u64,
}

impl BirMemo {
    /// The memo of a build with the result `result`, height `height` and
    /// deepest site `deepest`, not memoized yet.
    fn new(result: CheckedFunctionBir, height: u32, deepest: Option<EvaluationSite>) -> Self {
        Self {
            result,
            height,
            deepest,
            record: Rc::default(),
            diagnostics: Rc::new([]),
            serial: 0,
        }
    }
}

/// Why an operation stopped without a result; it is then
/// [abandoned](self#abandoned-operations).
#[derive(Clone, Debug)]
enum Stop {
    /// The analysis was canceled.
    Canceled,
    /// The active stack is full, so an evaluation is deferred (see
    /// [nesting](self#nesting)). It is boxed to keep the results that pass a
    /// stop through every nested evaluation small.
    Deferred(Box<Deferral>),
}

/// An evaluation that could not start because the active stack already
/// holds as many evaluations as the nesting limit allows.
#[derive(Clone, Debug)]
struct Deferral {
    /// The evaluation that was about to start.
    work: Work,
    /// The created type for which the site was to be evaluated, if it is
    /// in the body of a static function of an anonymous class.
    instance: Option<TypeHandle>,
    /// The evaluations on the active stack at that point, outermost first;
    /// each of them needs the next one, and the last one needs `work`.
    window: Vec<Work>,
}

/// A memoization, an entry of the journal (see
/// [abandoned operations](self#abandoned-operations)).
#[derive(Clone, Copy, Debug)]
enum Memo {
    /// The result of evaluating a site, with its serial number.
    Value(EvaluationSite, u64),
    /// The checked BIR of a function, with its serial number.
    Bir(FunctionId, u64),
    /// A diagnostic of a failed evaluation, the last one at the time.
    Diagnostic,
}

/// A cycle that has been detected but not yet reported.
#[derive(Clone, Debug)]
pub(crate) struct PendingCycle {
    /// The entry that the cycle starts and ends at.
    start: ActivityId,
    /// The length of the journal of the evaluation state of the start when
    /// the start's operation began.
    mark: usize,
    /// The entries from the start to the top of the stack when the cycle was
    /// detected, the start included.
    members: Vec<ActivityId>,
    /// The functions of the builds on the cycle, with the function whose
    /// request closed it at the end, for [`Refusal::Cycle`].
    chain: Vec<FuncId>,
    /// The segments of the member evaluations, innermost first.
    segments: Vec<Segment>,
    /// The members that a further request for a signature added to the
    /// cycle after it was detected: they fail with it, but the diagnostic
    /// describes the cycle as detected, so their segments are left out.
    merged: Vec<ActivityId>,
    /// The request for a signature that closed the cycle, if a request for
    /// a signature closed it rather than a request for a function's BIR.
    closing: Option<Step>,
}

/// The request that closes a cycle.
#[derive(Clone, Copy, Debug)]
enum Closing {
    /// A request for the BIR of a function, or the request for a body site
    /// of the function, with the function's BIR function ID if it is known.
    Function(Option<FuncId>),
    /// A request for a signature that evaluates a header site, with the step
    /// if a call needs the signature.
    Signature(Option<Step>),
}

/// The part of a cycle that one member evaluation contributes.
#[derive(Clone, Debug)]
struct Segment {
    /// The site of the evaluation.
    site: EvaluationSite,
    /// The calls of the evaluation, from the call in its unit to the call
    /// that requested the next function of the cycle (outermost first).
    calls: Vec<FrameInfo>,
    /// The request for a signature that started the evaluation within the
    /// cycle, if there is one: the step before its calls.
    via: Option<Step>,
}

/// The evaluation state of the construction or of the constructed program,
/// or of the bodies of a created type's static functions in one of them:
/// the memoized values and BIR, each with its dependency record and the
/// diagnostics of failed evaluations reported in it (see
/// [`crate::tracking`]), the list of all diagnostics of failed evaluations,
/// the journal of these memoizations, and the operations in progress, which
/// it shares with the states of the created types ([`sibling`](Self::sibling)).
///
/// A memoized result is read only while it is valid: an event that changed
/// a key it read discards it (decision
/// 0027-dependency-tracking-and-invalidation, §4), and it is evaluated or
/// built again when it is requested next. Rolling back a memoization that
/// an event discarded and that was memoized again since is a no-op: the
/// journal names each memoization by its serial number, and a rollback
/// removes a result only if it is still that one; it never restores a
/// discarded result (§7).
///
/// No borrow of these cells is held across an operation that may evaluate,
/// so evaluations can nest.
#[derive(Debug)]
pub(crate) struct EvaluationState {
    /// The memoized result of each evaluated site.
    values: RefCell<HashMap<EvaluationSite, SiteMemo>>,
    /// The checked BIR of each function built so far.
    ///
    /// A function's BIR is built without holding a borrow, and inserted
    /// afterwards, so building may request the BIR of other functions.
    bir: RefCell<HashMap<FunctionId, BirMemo>>,
    /// The memoizations of `values`, `bir` and `diagnostics`, the heights
    /// included, in the order they were made, so that they can be rolled
    /// back.
    journal: RefCell<Vec<Memo>>,
    /// The diagnostics of failed evaluations, in the order they were found:
    /// those of the analysis of the constructed program, which no event
    /// changes. While the program is constructed, a unit reads the
    /// diagnostics of the results it read instead (see
    /// [`kept_diagnostics`](crate::construct::kept_diagnostics)).
    diagnostics: RefCell<Vec<Diagnostic>>,
    /// The operations in progress and the pending cycles, shared by the
    /// states of the created types.
    stack: Rc<ActiveStack>,
    /// The dependency tracker of the input revision.
    tracker: Rc<Tracker>,
    /// The created type whose static functions' bodies this state
    /// evaluates, if any.
    instance: Option<TypeHandle>,
}

/// The operations in progress and the cycles detected among them, which are
/// not derived results: no event discards them.
///
/// Events (an injection, a commit, a rollback, the end of a block, a fixed
/// field, a completed class, a Finalized module) may happen while
/// operations are in progress (decision
/// 0027-dependency-tracking-and-invalidation, §7):
///
/// - **No operation above a unit:** an injection happens only directly in
///   the run of a block or a hook, which is then the innermost entry of
///   the stack; a commit or a rollback follows the run. A run or an entry
///   of a waiting unit cannot start a cycle, so no cycle of the unit's
///   operations is pending.
/// - **In a nested construction** (decision
///   0025-modules-imports-and-the-scheduler, §14) and in a hook run inside
///   one: the blocks and hooks of the requested module commit, roll back
///   and inject while the requester's operations are on the stack,
///   suspended in the request. The events change keys of the requested
///   module only, which the requester has not read: it read the module's
///   lifecycle key only if it observed the module while it was not
///   Finalized, and a request that constructs the module records nothing
///   (§8). So the requester's operations go on, and what they memoize stays
///   valid. A cycle pending among them may span the events: its journal
///   segment then holds results of both sides, and rolling it back removes
///   only those still memoized ([`EvaluationState::roll_back`]).
/// - **Fixing a field** inside an operation (a request for its type) fixes
///   the record that the operation reads afterwards; the event changes the
///   field's key before the operation reads it.
///
/// The stack, the pending cycles and the record of the construction and its
/// scheduler (the module states and the cycles across modules) are never
/// discarded.
#[derive(Default, Debug)]
struct ActiveStack {
    /// The operations in progress, innermost last.
    active: RefCell<Vec<Active>>,
    /// The cycles detected but not yet reported.
    cycles: RefCell<Vec<PendingCycle>>,
    /// The identity of the next entry of the active stack.
    next_id: Cell<ActivityId>,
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
    /// When the construction is about to start the compile-time block,
    /// before it checks the flag.
    Block(ComptimeBlockId),
}

impl EvaluationState {
    /// An empty evaluation state that records its dependencies with
    /// `tracker`.
    pub(crate) fn new(tracker: &Rc<Tracker>) -> Self {
        Self {
            values: RefCell::default(),
            bir: RefCell::default(),
            journal: RefCell::default(),
            diagnostics: RefCell::default(),
            stack: Rc::default(),
            tracker: Rc::clone(tracker),
            instance: None,
        }
    }

    /// The memoized value of `site`, if it was evaluated successfully and
    /// is valid, which the innermost computation reads.
    ///
    /// A site that is not memoized is in progress or not requested yet: the
    /// absence depends on the run's context, so the computation that reads
    /// it is context-dependent (decision
    /// 0027-dependency-tracking-and-invalidation, §6).
    pub(crate) fn value(&self, site: EvaluationSite) -> Option<Value> {
        let Some(memo) = self.site_memo(site) else {
            self.tracker.mark_context();
            return None;
        };
        memo.result.ok()
    }

    /// The memoized result of `site` with its height, if it is valid, which
    /// the innermost computation reads.
    fn site_memo(&self, site: EvaluationSite) -> Option<SiteMemo> {
        let memo = self.values.borrow().get(&site).cloned()?;
        if !self.tracker.is_valid(&memo.record) {
            self.tracker.discarded(Computed::Site(site, self.instance));
            return None;
        }
        self.tracker.merge(&memo.record);
        self.tracker
            .note(Read::Site(site, self.instance, memo.serial));
        Some(memo)
    }

    /// The memoized checked BIR of `function` with its height, if it is
    /// valid, which the innermost computation reads.
    fn bir_memo(&self, function: FunctionId) -> Option<BirMemo> {
        let memo = self.bir.borrow().get(&function).cloned()?;
        if !self.tracker.is_valid(&memo.record) {
            self.tracker
                .discarded(Computed::Bir(function, self.instance));
            return None;
        }
        self.tracker.merge(&memo.record);
        self.tracker
            .note(Read::Bir(function, self.instance, memo.serial));
        Some(memo)
    }

    /// The memoized result of `site` if it is valid, without recording
    /// anything.
    fn peek_site(&self, site: EvaluationSite) -> Option<SiteMemo> {
        self.values
            .borrow()
            .get(&site)
            .filter(|memo| self.tracker.is_valid(&memo.record))
            .cloned()
    }

    /// The memoized checked BIR of `function` if it is valid, without
    /// recording anything.
    fn peek_bir(&self, function: FunctionId) -> Option<BirMemo> {
        self.bir
            .borrow()
            .get(&function)
            .filter(|memo| self.tracker.is_valid(&memo.record))
            .cloned()
    }

    /// The evaluation unit of `site`, if its result is memoized and valid
    /// and its evaluation built one; never evaluates or records anything.
    pub(crate) fn unit(&self, site: EvaluationSite) -> Option<Rc<Function>> {
        self.peek_site(site).and_then(|memo| memo.unit)
    }

    /// The diagnostics of the failed evaluations so far.
    pub(crate) fn diagnostics(&self) -> Vec<Diagnostic> {
        self.diagnostics.borrow().clone()
    }

    /// The memoized result of `site`, if it is valid.
    #[cfg(test)]
    pub(crate) fn memoized_site(
        &self,
        site: EvaluationSite,
    ) -> Option<Result<Value, EvaluationFailure>> {
        self.peek_site(site).map(|memo| memo.result)
    }

    /// The dependency record of the memoized result of `site`, if it is
    /// valid.
    #[cfg(test)]
    pub(crate) fn site_record(&self, site: EvaluationSite) -> Option<Rc<Record>> {
        self.peek_site(site).map(|memo| memo.record)
    }

    /// The memoized checked BIR of `function`, if it was built and is
    /// valid.
    #[cfg(test)]
    pub(crate) fn memoized_bir(&self, function: FunctionId) -> Option<CheckedFunctionBir> {
        self.peek_bir(function).map(|memo| memo.result)
    }

    /// Memoizes `result` with height zero as the checked BIR of `function`,
    /// unless a valid result is memoized already, and returns the memoized
    /// result.
    #[cfg(test)]
    pub(crate) fn memoize_bir(
        &self,
        function: FunctionId,
        result: CheckedFunctionBir,
    ) -> CheckedFunctionBir {
        self.memoize_built(function, BirMemo::new(result, 0, None), Captured::default())
            .result
    }

    /// Memoizes `memo` for the BIR of `function` with what its build
    /// recorded, `captured`, unless a valid result is memoized already, and
    /// returns the memoized one, which the innermost computation reads.
    fn memoize_built(
        &self,
        function: FunctionId,
        mut memo: BirMemo,
        captured: Captured,
    ) -> BirMemo {
        if let Some(memoized) = self.bir_memo(function) {
            self.tracker.pass_up(captured.diagnostics);
            return memoized;
        }
        let serial = self.tracker.serial();
        memo.record = Rc::new(captured.record);
        memo.diagnostics = captured.diagnostics.into();
        memo.serial = serial;
        self.tracker
            .computed(Computed::Bir(function, self.instance));
        self.bir.borrow_mut().insert(function, memo.clone());
        self.journal.borrow_mut().push(Memo::Bir(function, serial));
        self.tracker.merge(&memo.record);
        self.tracker
            .note(Read::Bir(function, self.instance, serial));
        memo
    }

    /// Memoizes `memo` for the evaluation of `site` with what the
    /// evaluation recorded, `captured`, unless a valid result is memoized
    /// already, and returns the memoized one, which the innermost
    /// computation reads.
    fn memoize_value(
        &self,
        site: EvaluationSite,
        mut memo: SiteMemo,
        captured: Captured,
    ) -> SiteMemo {
        if let Some(memoized) = self.site_memo(site) {
            self.tracker.pass_up(captured.diagnostics);
            return memoized;
        }
        let serial = self.tracker.serial();
        memo.record = Rc::new(captured.record);
        memo.diagnostics = captured.diagnostics.into();
        memo.serial = serial;
        self.tracker.computed(Computed::Site(site, self.instance));
        self.values.borrow_mut().insert(site, memo.clone());
        self.journal.borrow_mut().push(Memo::Value(site, serial));
        self.tracker.merge(&memo.record);
        self.tracker.note(Read::Site(site, self.instance, serial));
        memo
    }

    /// Adds `diagnostic` to the diagnostics of failed evaluations, and to
    /// those of the innermost computation.
    fn report(&self, diagnostic: Diagnostic) {
        self.diagnostics.borrow_mut().push(diagnostic.clone());
        self.journal.borrow_mut().push(Memo::Diagnostic);
        // Without a computation in progress, the list above is the only
        // place of the diagnostic.
        let _ = self.tracker.report(diagnostic);
    }

    /// The diagnostics of failed evaluations of the valid result `read`,
    /// with their sequence numbers, if it is still the one that was read.
    pub(crate) fn read_diagnostics(&self, read: Read) -> Option<Rc<[Reported]>> {
        match read {
            Read::Site(site, _, serial) => self
                .peek_site(site)
                .filter(|memo| memo.serial == serial)
                .map(|memo| memo.diagnostics),
            Read::Bir(function, _, serial) => self
                .peek_bir(function)
                .filter(|memo| memo.serial == serial)
                .map(|memo| memo.diagnostics),
        }
    }

    /// Pushes `activity` on the active stack and returns its identity.
    fn push(&self, activity: Activity) -> ActivityId {
        let id = self.stack.next_id.get();
        self.stack.next_id.set(id.saturating_add(1));
        let mark = self.journal.borrow().len();
        self.stack
            .active
            .borrow_mut()
            .push(Active { id, activity, mark });
        id
    }

    /// Removes the entry `id` from the active stack.
    fn pop(&self, id: ActivityId) {
        self.stack
            .active
            .borrow_mut()
            .retain(|active| active.id != id);
    }

    /// The evaluations on the active stack, the misses of memo entries
    /// included, outermost first.
    fn evaluations(&self) -> Vec<Work> {
        self.stack
            .active
            .borrow()
            .iter()
            .filter_map(|active| match active.activity {
                Activity::Evaluate(site, _) => Some(Work::Site(site)),
                Activity::Memo(id) => Some(Work::Memo(id, None)),
                Activity::Build(..)
                | Activity::Run(_)
                | Activity::Check(_)
                | Activity::Fix(_)
                | Activity::Expand(_) => None,
            })
            .collect()
    }

    /// The number of levels of nesting on the active stack: the
    /// evaluations, the misses of memo entries (decision
    /// 0022-factories-and-identity, §8) and the run or check of each
    /// compile-time block, which counts as one level (decision
    /// 0014-transactions-and-compile-time-blocks, §3), also in a nested
    /// construction (decision 0025-modules-imports-and-the-scheduler, §14).
    fn depth(&self) -> usize {
        self.stack
            .active
            .borrow()
            .iter()
            .filter(|active| active.activity.is_level())
            .count()
    }

    /// The unit of the construction that the analysis works for now: the
    /// innermost block whose body is checked or that runs, or field whose
    /// type is fixed, on the active stack (see [`crate::scheduler`]).
    pub(crate) fn current_unit(&self) -> Option<Unit> {
        self.stack
            .active
            .borrow()
            .iter()
            .rev()
            .find_map(|active| match active.activity {
                Activity::Run(origin) | Activity::Check(origin) => Some(Unit::Run(origin)),
                Activity::Fix(field) => Some(Unit::Field(field)),
                Activity::Build(..)
                | Activity::Evaluate(..)
                | Activity::Memo(_)
                | Activity::Expand(_) => None,
            })
    }

    /// The innermost run of a compile-time block or a hook on the active
    /// stack, whose module is the one that its injections insert into
    /// (decision 0025-modules-imports-and-the-scheduler, §7, owner R8.1).
    pub(crate) fn running(&self) -> Option<Origin> {
        self.stack
            .active
            .borrow()
            .iter()
            .rev()
            .find_map(|active| match active.activity {
                Activity::Run(origin) => Some(origin),
                Activity::Build(..)
                | Activity::Evaluate(..)
                | Activity::Check(_)
                | Activity::Fix(_)
                | Activity::Memo(_)
                | Activity::Expand(_) => None,
            })
    }

    /// Whether the run `run` of a compile-time block or a hook is the
    /// innermost entry of the active stack: no BIR build or evaluation is in
    /// progress inside it (decision 0014-transactions-and-compile-time-blocks,
    /// §8, step 1). The entries below it are those of the units that wait
    /// for the nested construction it belongs to, if any.
    pub(crate) fn only_runs(&self, run: Origin) -> bool {
        matches!(
            self.stack.active.borrow().last(),
            Some(Active { activity: Activity::Run(running), .. }) if *running == run
        )
    }

    /// Puts the run `run` on the active stack, as a test that drives the
    /// host directly needs it; returns its entry for [`Self::pop_run`].
    #[cfg(test)]
    pub(crate) fn push_run(&self, run: Origin) -> u64 {
        self.push(Activity::Run(run))
    }

    /// Takes the entry `id` of [`Self::push_run`] off the active stack.
    #[cfg(test)]
    pub(crate) fn pop_run(&self, id: u64) {
        self.pop(id);
    }

    /// Whether the BIR of the function `function` (outside created types)
    /// is being built on the active stack: a transformer run that needs it
    /// depends on its own result (decision 0034, §7).
    pub(crate) fn is_building(&self, function: FunctionId) -> bool {
        self.position(Activity::Build(function, None)).is_some()
    }

    /// The position of `activity` on the active stack, if it is in progress.
    fn position(&self, activity: Activity) -> Option<usize> {
        self.stack
            .active
            .borrow()
            .iter()
            .position(|active| active.activity == activity)
    }

    /// Records the cycle that starts at the entry at `index` of the active
    /// stack and is closed by `closing`, and returns its chain of functions.
    ///
    /// A request for a signature that finds a pending cycle starting at the
    /// same entry extends that cycle instead: both requests need the same
    /// result, which is reported once, as the cycle that was detected first.
    fn close_cycle(&self, db: &Database, index: usize, closing: Closing) -> Vec<FuncId> {
        let entries: Vec<Active> = self
            .stack
            .active
            .borrow()
            .get(index..)
            .map(<[Active]>::to_vec)
            .unwrap_or_default();
        let mut chain: Vec<FuncId> = entries
            .iter()
            .filter_map(|active| match active.activity {
                Activity::Build(function, instance) => build_id(db, function, instance),
                Activity::Evaluate(..)
                | Activity::Run(_)
                | Activity::Check(_)
                | Activity::Fix(_)
                | Activity::Memo(_)
                | Activity::Expand(_) => None,
            })
            .collect();
        let step = match closing {
            Closing::Function(function) => {
                chain.extend(function);
                None
            }
            Closing::Signature(step) => step,
        };
        let Some(start) = entries.first() else {
            return chain;
        };
        let mut cycles = self.stack.cycles.borrow_mut();
        if let Closing::Signature(_) = closing
            && let Some(cycle) = cycles.iter_mut().find(|cycle| cycle.start == start.id)
        {
            for active in &entries {
                if !cycle.members.contains(&active.id) {
                    cycle.members.push(active.id);
                    cycle.merged.push(active.id);
                }
            }
            return cycle.chain.clone();
        }
        cycles.push(PendingCycle {
            start: start.id,
            mark: start.mark,
            members: entries.iter().map(|active| active.id).collect(),
            chain: chain.clone(),
            segments: Vec::new(),
            merged: Vec::new(),
            closing: step,
        });
        chain
    }

    /// The chain of a pending cycle that the build `id` is a member of
    /// without being its start: the host then answers the request for the
    /// function with the cycle error.
    fn cycle_through(&self, id: ActivityId) -> Option<Vec<FuncId>> {
        self.stack
            .cycles
            .borrow()
            .iter()
            .find(|cycle| cycle.start != id && cycle.members.contains(&id))
            .map(|cycle| cycle.chain.clone())
    }

    /// Adds `segment` of the evaluation `id` to every pending cycle that the
    /// evaluation is a member of; returns whether there is one. Within a
    /// cycle that starts at the evaluation, the request that closed the
    /// cycle precedes its calls.
    fn add_segment(&self, id: ActivityId, segment: &Segment) -> bool {
        let mut found = false;
        for cycle in self.stack.cycles.borrow_mut().iter_mut() {
            if cycle.members.contains(&id) {
                if !cycle.merged.contains(&id) {
                    let mut segment = segment.clone();
                    if cycle.start == id {
                        segment.via = cycle.closing;
                    }
                    cycle.segments.push(segment);
                }
                found = true;
            }
        }
        found
    }

    /// Removes and returns the pending cycles that start at the entry `id`.
    fn take_started_by(&self, id: ActivityId) -> Vec<PendingCycle> {
        let mut cycles = self.stack.cycles.borrow_mut();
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
    ///
    /// A memoization that an event discarded and that was memoized again
    /// since names another result: rolling it back is a no-op, so a
    /// rollback never removes a later result and never restores a
    /// discarded one (decision 0027-dependency-tracking-and-invalidation,
    /// §7).
    fn roll_back(&self, mark: usize) {
        let mut journal = self.journal.borrow_mut();
        while journal.len() > mark {
            match journal.pop() {
                Some(Memo::Value(site, serial)) => {
                    let mut values = self.values.borrow_mut();
                    if values.get(&site).is_some_and(|memo| memo.serial == serial) {
                        values.remove(&site);
                    }
                }
                Some(Memo::Bir(function, serial)) => {
                    let mut bir = self.bir.borrow_mut();
                    if bir.get(&function).is_some_and(|memo| memo.serial == serial) {
                        bir.remove(&function);
                    }
                }
                Some(Memo::Diagnostic) => {
                    self.diagnostics.borrow_mut().pop();
                }
                None => break,
            }
        }
    }

    /// Adds the dependency record of the innermost computation to the
    /// results memoized after the first `mark` entries of the journal: they
    /// were memoized while a cycle that the computation starts was pending,
    /// and may depend on its members, which fail with it. They are then
    /// discarded whenever the computation's result is, so that a repeated
    /// computation detects the cycle again.
    fn tie_to_cycle(&self, mark: usize) {
        let record = self.tracker.current_record();
        let journal = self.journal.borrow();
        for memo in journal.iter().skip(mark) {
            match *memo {
                Memo::Value(site, serial) => {
                    let mut values = self.values.borrow_mut();
                    if let Some(memo) = values.get_mut(&site).filter(|memo| memo.serial == serial) {
                        memo.record = Rc::new(memo.record.with(&record));
                    }
                }
                Memo::Bir(function, serial) => {
                    let mut bir = self.bir.borrow_mut();
                    if let Some(memo) = bir.get_mut(&function).filter(|memo| memo.serial == serial)
                    {
                        memo.record = Rc::new(memo.record.with(&record));
                    }
                }
                Memo::Diagnostic => {}
            }
        }
    }

    /// An empty evaluation state for the bodies of the static functions of
    /// the created type `handle`, which shares the operations in progress
    /// and the pending cycles of this one.
    pub(crate) fn sibling(&self, handle: TypeHandle) -> Self {
        Self {
            stack: Rc::clone(&self.stack),
            instance: Some(handle),
            ..Self::new(&self.tracker)
        }
    }

    /// Sets the cancellation flag of `db` if a test asked to cancel before
    /// the compile-time block `block`, once.
    #[cfg(test)]
    pub(crate) fn reach_block(&self, db: &Database, block: ComptimeBlockId) {
        self.reach(db, CancelPoint::Block(block));
    }

    /// Sets the cancellation flag of `db` if a test asked to cancel at
    /// `point`, once (see [`Database::cancel_at`]).
    #[cfg(test)]
    #[expect(
        clippy::unused_self,
        reason = "kept as a method of the state, which reaches the points"
    )]
    fn reach(&self, db: &Database, point: CancelPoint) {
        db.reach_cancel_point(point);
    }
}

/// The checked BIR of the function `function` (see
/// [`Database::function_bir`]), memoized per revision.
///
/// The request is a root of the active stack (see [nesting](self#nesting)):
/// the evaluations it defers are performed here, from an empty stack.
///
/// # Errors
///
/// Returns [`Canceled`] if an evaluation is canceled; the build is then
/// [abandoned](self#abandoned-operations).
pub(crate) fn function_bir(
    db: &Database,
    function: FunctionId,
) -> Result<CheckedFunctionBir, Canceled> {
    at_root(db, None, || {
        build(db, function).map(|(memo, _)| memo.result)
    })
}

/// The checked BIR of the static function `function` of the created type
/// `handle` (decision 0022-factories-and-identity, §6), memoized per
/// revision and type: building it checks its body for the type and
/// evaluates the sites of its body for the type.
///
/// The request is a root of the active stack (see [nesting](self#nesting)).
///
/// # Errors
///
/// Returns [`Canceled`] if an evaluation is canceled; the build is then
/// [abandoned](self#abandoned-operations).
pub(crate) fn created_bir(
    db: &Database,
    function: FunctionId,
    handle: TypeHandle,
) -> Result<CheckedFunctionBir, Canceled> {
    db.with_instance(Some(handle), || function_bir(db, function))
}

/// The memoized checked BIR of the function `function` with its height,
/// built after evaluating the header sites it needs (see
/// [`ensure_owner`]) and the sites of its body in source order (decision
/// record 0010-interpreter-and-host-interface, §6), together with the chain
/// of a pending cycle if this call built it as a member of one that it does
/// not start.
///
/// The sites are evaluated also if the function has semantic errors of its
/// own elsewhere; they are not evaluated if it has syntax errors of its own,
/// because the parser reports only the first problem of a body.
///
/// # Errors
///
/// Returns the [`Stop`] of an evaluation that is canceled or deferred; the
/// build is then [abandoned](self#abandoned-operations).
fn build(db: &Database, function: FunctionId) -> Result<(BirMemo, Option<Vec<FuncId>>), Stop> {
    let instance = db.instance_of(function);
    db.with_instance(instance, || build_for(db, function, instance))
}

/// Builds the BIR of `function` (see [`build`]) for the created type
/// `instance` if it is a static function of an anonymous class, which is
/// the current one (see [`Database::with_instance`]).
fn build_for(
    db: &Database,
    function: FunctionId,
    instance: Option<TypeHandle>,
) -> Result<(BirMemo, Option<Vec<FuncId>>), Stop> {
    if !request_module_of(db, function.into(), None)? {
        // A request that closed a cycle across modules, or of a unit on
        // one: the call fails like one of a function with errors, which is
        // not memoized.
        return Ok((BirMemo::new(CheckedFunctionBir::HasErrors, 0, None), None));
    }
    let state = db.evaluation_state();
    if let Some(memo) = state.bir_memo(function) {
        return Ok((memo, None));
    }
    // The build is a computation of its own, whose dependency record the
    // memoized result gets: `Tracker::capture`, inlined so that each level
    // of nested evaluations needs less stack (the test
    // `nested_evaluations_through_many_functions` runs 101 levels on a
    // test thread).
    let position = db.tracker().begin();
    let id = state.push(Activity::Build(function, instance));
    let mut internal = None;
    let mut failed = false;
    let mut stopped = None;
    let mut height = 0;
    let mut deepest = None;
    // The header sites of the function and of the functions it calls are
    // evaluated first, so that its signature and body can be type-checked.
    if let Err(stop) = ensure_owner(db, Owner::Function(function)) {
        stopped = Some(stop);
    } else {
        // A header site that failed, or that is in progress on a cycle,
        // leaves the signature with errors.
        for &site in db.sites().header(Callable::Function(function)) {
            match state.site_memo(site).map(|memo| memo.result) {
                Some(Ok(_)) => {}
                Some(Err(EvaluationFailure::Internal(error))) => {
                    internal.get_or_insert(BirBuildError::Evaluation { site, error });
                }
                Some(Err(EvaluationFailure::NotPerformed | EvaluationFailure::Failed)) | None => {
                    failed = true;
                }
            }
        }
    }
    if stopped.is_none() && !db.has_own_syntax_errors(function) {
        for &site in db.unit_sites(function) {
            let memo = match evaluate(db, site) {
                Ok(memo) => memo,
                Err(stop) => {
                    stopped = Some(stop);
                    break;
                }
            };
            if memo.height > height {
                height = memo.height;
                deepest = Some(site);
            }
            match memo.result {
                Ok(_) => {}
                Err(EvaluationFailure::Internal(error)) => {
                    internal.get_or_insert(BirBuildError::Evaluation { site, error });
                }
                Err(EvaluationFailure::NotPerformed | EvaluationFailure::Failed) => {
                    failed = true;
                }
            }
        }
    }
    state.pop(id);
    if let Some(stop) = stopped {
        state.abandon(id);
        return memoize_new(db, function, Err(stop), position);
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
    memoize_new(
        db,
        function,
        Ok((BirMemo::new(result, height, deepest), cycle)),
        position,
    )
}

/// Ends the frame at `position` of the build of `function` (see
/// [`build_for`]) and memoizes its result `built` with what the frame
/// recorded, or passes that on to the enclosing frame if the build
/// stopped. A function of its own, so that the frame of a nested
/// evaluation does not hold what a frame recorded.
fn memoize_new(
    db: &Database,
    function: FunctionId,
    built: Result<(BirMemo, Option<Vec<FuncId>>), Stop>,
    position: usize,
) -> Result<(BirMemo, Option<Vec<FuncId>>), Stop> {
    let tracker = db.tracker();
    let captured = tracker.end(position);
    match built {
        Ok((memo, cycle)) => Ok((
            db.evaluation_state()
                .memoize_built(function, memo, captured),
            cycle,
        )),
        Err(stop) => {
            tracker.pass_on(captured);
            Err(stop)
        }
    }
}

/// The result of evaluating `site` (see [`Database::comptime_value`]),
/// memoized per revision.
///
/// The request is a root of the active stack (see [nesting](self#nesting)):
/// the evaluations it defers are performed here, from an empty stack.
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
    at_root(db, Some(site), || {
        evaluate(db, site).map(|memo| memo.result)
    })
}

/// The result of evaluating `site` with its height, memoized per revision.
///
/// Evaluating a site first evaluates the earlier sites of the same body.
/// A site whose evaluation is already in progress closes a cycle; the
/// request then fails without memoizing anything, and the evaluation in
/// progress records the result.
///
/// # Errors
///
/// Returns the [`Stop`] of the site's evaluation, an evaluation it depends
/// on or one nested in it that is canceled or deferred; nothing about the
/// site is memoized then.
fn evaluate(db: &Database, site: EvaluationSite) -> Result<SiteMemo, Stop> {
    let closing = match site {
        EvaluationSite::Type(_) => Closing::Signature(None),
        EvaluationSite::Transfer(_) | EvaluationSite::Binding(_) => {
            Closing::Function(db.sites().function(site).and_then(|function| {
                db.with_instance(db.site_instance(site), || func_id(db, function))
            }))
        }
    };
    request(db, site, closing)
}

/// The result of evaluating `site` with its height (see [`evaluate`]),
/// requested as `closing` says: a request for a header site that a call
/// needs carries its step, which labels the cycle if the site is in
/// progress.
///
/// # Errors
///
/// Returns the [`Stop`] of the site's evaluation, as [`evaluate`] does.
fn request(db: &Database, site: EvaluationSite, closing: Closing) -> Result<SiteMemo, Stop> {
    let instance = db.site_instance(site);
    db.with_instance(instance, || request_for(db, site, closing, instance))
}

/// Requests the evaluation of `site` (see [`request`]) for the created type
/// `instance` if it is in the body of a static function of an anonymous
/// class, which is the current one (see [`Database::with_instance`]).
fn request_for(
    db: &Database,
    site: EvaluationSite,
    closing: Closing,
    instance: Option<TypeHandle>,
) -> Result<SiteMemo, Stop> {
    let state = db.evaluation_state();
    if let Some(memo) = state.site_memo(site) {
        return Ok(memo);
    }
    if let Some(index) = state.position(Activity::Evaluate(site, instance)) {
        state.close_cycle(db, index, closing);
        return Ok(SiteMemo::failed(EvaluationFailure::Failed));
    }
    let via = match closing {
        Closing::Signature(step) => step,
        Closing::Function(_) => None,
    };
    // A computation of its own, as in `build_for`.
    let position = db.tracker().begin();
    let memo = perform(db, site, via);
    memoize_performed(db, site, memo, position)
}

/// Ends the frame at `position` of the evaluation of `site` (see
/// [`request_for`]) and memoizes its result `memo` with what the frame
/// recorded, or passes that on to the enclosing frame if the evaluation
/// stopped. A function of its own, so that the frame of a nested
/// evaluation does not hold what a frame recorded.
fn memoize_performed(
    db: &Database,
    site: EvaluationSite,
    memo: Result<SiteMemo, Stop>,
    position: usize,
) -> Result<SiteMemo, Stop> {
    let tracker = db.tracker();
    let captured = tracker.end(position);
    match memo {
        Ok(memo) => Ok(db.evaluation_state().memoize_value(site, memo, captured)),
        Err(stop) => {
            tracker.pass_on(captured);
            Err(stop)
        }
    }
}

/// Requests the module of `node` for the unit that the analysis works for
/// now (see [requests](self#requests-into-other-modules)), with the span
/// `span` of the call or path that needs it; returns whether the request
/// is served.
///
/// # Errors
///
/// Returns [`Stop::Canceled`] if a construction that the request started
/// was canceled.
fn request_module_of(db: &Database, node: NodeId, span: Option<Span>) -> Result<bool, Stop> {
    if !db.construction().is_running() {
        return Ok(true);
    }
    let Some(target) = db.program_now().module_of(node) else {
        return Ok(true);
    };
    match crate::scheduler::request(db, target, span) {
        Ok(Requested::Served) => Ok(true),
        Ok(Requested::Failed) => Ok(false),
        Err(Canceled) => Err(Stop::Canceled),
    }
}

/// Checks the body of the compile-time block `block` before it runs
/// (decision 0014-transactions-and-compile-time-blocks, §3): evaluates the
/// header sites it needs, with the block on the active stack as one level
/// of nesting ([`Activity::Check`]), then type-checks it into
/// `diagnostics` ([`typeck::check_block`](crate::typeck::check_block)).
///
/// The evaluations are a root request (see [nesting](self#nesting)): the
/// check is repeated after a deferred evaluation.
///
/// # Errors
///
/// Returns [`Canceled`] if an evaluation is canceled.
pub(crate) fn check_block(
    db: &Database,
    block: ComptimeBlockId,
    diagnostics: &mut Vec<Diagnostic>,
) -> Result<(), Canceled> {
    at_root(db, None, || {
        let id = db
            .evaluation_state()
            .push(Activity::Check(Origin::Block(block)));
        let result = ensure_owner(db, Owner::Block(block));
        if result.is_ok() {
            // The uses of the body expand with the block as the unit of
            // their requests (decision 0034, §7).
            crate::expansion::expand_block(db, block);
        }
        let state = db.evaluation_state();
        state.pop(id);
        if result.is_err() {
            state.abandon(id);
        }
        result
    })?;
    crate::typeck::check_block(db, block, diagnostics);
    Ok(())
}

/// Checks the signature of the handler `handler` of the hook run `run`
/// before it runs (decision 0026-initialization-hooks-and-edit-ownership,
/// §4, §7): evaluates the header sites of the handler, with the run on the
/// active stack as one level of nesting ([`Activity::Check`]); a handler
/// of another module is a request into it, which constructs it first; a
/// request that closes a cycle across modules dooms the run.
///
/// # Errors
///
/// Returns [`Canceled`] if an evaluation or the nested construction is
/// canceled.
pub(crate) fn check_hook(db: &Database, run: Origin, handler: FunctionId) -> Result<(), Canceled> {
    at_root(db, None, || {
        let id = db.evaluation_state().push(Activity::Check(run));
        let result = ensure_signature(db, Callable::Function(handler), None);
        let state = db.evaluation_state();
        state.pop(id);
        if result.is_err() {
            state.abandon(id);
        }
        result
    })
}

/// Evaluates the header sites of `callable` that are not memoized yet, in
/// source order (see [header sites](self#header-sites)): the request for its
/// signature. `call` is the call that needs the signature, or `None` if the
/// function's own build or check needs it.
///
/// # Errors
///
/// Returns the [`Stop`] of an evaluation that is canceled or deferred.
fn ensure_signature(db: &Database, callable: Callable, call: Option<ExprId>) -> Result<(), Stop> {
    let node = match callable {
        Callable::Function(function) | Callable::Created(function, _) => function.into(),
        Callable::Extern(function) => function.into(),
    };
    // A signature of another module is a request into it; a failed one
    // fails the unit afterwards, and the check goes on.
    request_module_of(db, node, call.and_then(|call| node_span(db, call.into())))?;
    for &site in db.sites().header(callable) {
        let step = call.map(|call| Step {
            callable,
            site,
            call: node_span(db, call.into()),
        });
        request(db, site, Closing::Signature(step))?;
    }
    Ok(())
}

/// Evaluates the sites that type-checking `owner` needs (see
/// [header sites](self#header-sites)): those of the function's own header if
/// `owner` is a function body, then those that each of its root
/// expressions needs ([`ensure_root`]), in source order.
///
/// Afterwards every site that the owner's types depend on is memoized, or
/// in progress on the active stack, on a cycle that fails it.
///
/// # Errors
///
/// Returns the [`Stop`] of an evaluation that is canceled or deferred.
fn ensure_owner(db: &Database, owner: Owner) -> Result<(), Stop> {
    if let Owner::Function(function) = owner {
        ensure_signature(db, Callable::Function(function), None)?;
    }
    let mut seen = Vec::new();
    for root in owner_roots(db, owner) {
        ensure_root(db, root, &mut seen)?;
    }
    Ok(())
}

/// Evaluates the sites that type-checking the root expression `root` needs:
/// the header sites of every function and extern function that it calls by
/// name and that is not in `seen` yet, in the order of their first calls,
/// and for each called path the value of its left side ([`ensure_left`])
/// and then the header sites of the static function that it names
/// (decision 0020-classes-and-type-values, §8). The functions whose header
/// sites were requested are added to `seen`.
///
/// # Errors
///
/// Returns the [`Stop`] of an evaluation that is canceled or deferred.
fn ensure_root(db: &Database, root: ExprId, seen: &mut Vec<Callable>) -> Result<(), Stop> {
    let ast = db.program_now();
    for event in ExprWalk::new(ast, root) {
        let WalkEvent::Enter(call) = event else {
            continue;
        };
        let Some(Expr::Call { callee, .. }) = ast.expr(call) else {
            continue;
        };
        let callable = match ast.expr(*callee) {
            Some(Expr::Path { left, .. }) => {
                ensure_left(db, *left)?;
                // The static function is a member of the class, which may
                // be injected into its state: a request into the class's
                // module.
                if let Type::Class(class) = left_type(db, *left) {
                    request_module_of(db, class.into(), node_span(db, call.into()))?;
                }
                path_callable(db, *callee)
            }
            // A group calls its contents (decision 0032-operator-syntax,
            // §11), an unsafe block its value.
            _ => db
                .body_scopes()
                .name(crate::typeck::called_expr(ast, *callee))
                .and_then(crate::database::Definition::callable),
        };
        if let Some(callable) = callable
            && !seen.contains(&callable)
        {
            seen.push(callable);
            ensure_signature(db, callable, Some(call))?;
        }
    }
    Ok(())
}

/// Evaluates the value of the left side `left` of a called path, unless it
/// is in a compile-time-only body, where it is statically known or
/// dependent (decision 0029-parameter-dependent-paths, §2): the site of the binding
/// that it names, or its own site if it contains a call (decision
/// 0020-classes-and-type-values, §7, rule 3). The signature of the function
/// whose body contains it is requested first, since it decides whether the
/// function is compile-time-only.
///
/// # Errors
///
/// Returns the [`Stop`] of an evaluation that is canceled or deferred.
fn ensure_left(db: &Database, left: TypeExprId) -> Result<(), Stop> {
    let scopes = db.body_scopes();
    if let Some(function) = scopes
        .left(left)
        .and_then(|left| scopes.body_function(left.parent))
    {
        ensure_signature(db, Callable::Function(function), None)?;
    }
    // In a compile-time-only body, a left side is not evaluated on its
    // own: a statically known one needs no evaluation, and a dependent one
    // is evaluated per call (decision 0029-parameter-dependent-paths, §2),
    // so only the header sites that its calls need are.
    if requires_static_left(db, left) {
        if let Some(TypeExpr::Expr(expr)) = db.program_now().type_expr(left)
            && db.body_scopes().root(*expr) == Some(*expr)
        {
            ensure_root(db, *expr, &mut Vec::new())?;
        }
        return Ok(());
    }
    let site = match db.program_now().type_expr(left) {
        Some(TypeExpr::Name(_)) => match scopes.type_name(left) {
            Some(crate::database::Definition::Binding(binding)) => db.binding_site(*binding),
            _ => None,
        },
        Some(TypeExpr::Expr(_)) => Some(EvaluationSite::Type(left)),
        Some(TypeExpr::Error) | None => None,
    };
    if let Some(site) = site.filter(|&site| db.sites().contains(site)) {
        evaluate(db, site)?;
    }
    Ok(())
}

/// Evaluates the sites that type-checking the root expression of `expr`
/// needs (see [`ensure_root`]), and the header sites of the function whose
/// body contains it, as a root request (see [nesting](self#nesting)).
///
/// # Errors
///
/// Returns [`Canceled`] if an evaluation is canceled.
pub(crate) fn ensure_expr_at_root(db: &Database, expr: ExprId) -> Result<(), Canceled> {
    let scopes = db.body_scopes();
    let (Some(owner), Some(root)) = (scopes.owner(expr), scopes.root(expr)) else {
        return Ok(());
    };
    at_root(db, None, || {
        if let Owner::Function(function) = owner {
            ensure_signature(db, Callable::Function(function), None)?;
        }
        ensure_root(db, root, &mut Vec::new())
    })
}

/// Evaluates the header sites of `callable`, as a root request.
///
/// # Errors
///
/// Returns [`Canceled`] if an evaluation is canceled.
pub(crate) fn ensure_callable(db: &Database, callable: Callable) -> Result<(), Canceled> {
    at_root(db, None, || ensure_signature(db, callable, None))
}

/// Evaluates the type position `type_expr` if it is a header site, as a
/// root request.
///
/// # Errors
///
/// Returns [`Canceled`] if the evaluation is canceled.
pub(crate) fn ensure_type_position(db: &Database, type_expr: TypeExprId) -> Result<(), Canceled> {
    let site = EvaluationSite::Type(type_expr);
    if !db.sites().contains(site) {
        return Ok(());
    }
    evaluate_site(db, site).map(|_| ())
}

/// Evaluates every site that the checks of the program need, as a root
/// request: those that the functions and their bodies need (see
/// [`ensure_owner`]), those of the extern functions, and the field sites and
/// those that the static functions need, in declaration order.
///
/// # Errors
///
/// Returns [`Canceled`] if an evaluation is canceled.
pub(crate) fn ensure_all(db: &Database) -> Result<(), Canceled> {
    let decls: Vec<DeclId> = db.program_now().all_decls().collect();
    ensure_decls(db, &decls)
}

/// Evaluates the header sites of the functions, extern functions and
/// classes `decls` and the sites that their bodies and fields need (see
/// [`ensure_owner`]), as a root request.
///
/// # Errors
///
/// Returns [`Canceled`] if an evaluation is canceled.
pub(crate) fn ensure_decls(db: &Database, decls: &[DeclId]) -> Result<(), Canceled> {
    at_root(db, None, || {
        for &decl in decls {
            match decl {
                DeclId::Function(function) => ensure_owner(db, Owner::Function(function))?,
                DeclId::ExternFunction(function) => {
                    ensure_signature(db, Callable::Extern(function), None)?;
                }
                // The field sites (decision 0020-classes-and-type-values,
                // §7, rule 1) and the static functions, in member order.
                DeclId::Class(class) => {
                    let ast = db.program_now();
                    let members = ast
                        .class(class)
                        .filter(|class| !class.is_anonymous())
                        .map_or(&[][..], backseat_ast::Class::members);
                    for &member in members {
                        match member {
                            MemberId::Field(field) => {
                                fields::fix(db, field)?;
                            }
                            MemberId::Function(function) => {
                                ensure_owner(db, Owner::Function(function))?;
                            }
                            MemberId::ComptimeBlock(_) => {}
                        }
                    }
                }
                DeclId::ComptimeBlock(_) => {}
            }
        }
        Ok(())
    })
}

/// A request that is pending in [`at_root`]: the root request or a deferred
/// evaluation.
struct Pending {
    /// The deferred evaluation, or the site of the root request if it is
    /// an evaluation.
    work: Option<Work>,
    /// The created type for which the site is evaluated, if it is in the
    /// body of a static function of an anonymous class.
    instance: Option<TypeHandle>,
    /// The evaluations on the active stack when the request was last
    /// deferred, outermost first.
    window: Vec<Work>,
}

/// Answers the root request `query` (of the site `root` if it is an
/// evaluation): performs the evaluations that it defers, each from an empty
/// stack and the deepest first, and retries until `query` has a result (see
/// [nesting](self#nesting)).
///
/// An evaluation deferred while it is still pending is on a cycle with more
/// evaluations than the nesting limit, which is reported with
/// [`long_cycle`].
///
/// Each attempt either memoizes a result or defers an evaluation that is
/// not pending yet, so the loop ends.
///
/// # Errors
///
/// Returns [`Canceled`] if an evaluation is canceled.
fn at_root<T>(
    db: &Database,
    root: Option<EvaluationSite>,
    query: impl Fn() -> Result<T, Stop>,
) -> Result<T, Canceled> {
    let mut pending = vec![Pending {
        work: root.map(Work::Site),
        instance: db.current_instance(),
        window: Vec::new(),
    }];
    loop {
        let deferred = pending
            .get(1..)
            .and_then(<[Pending]>::last)
            .and_then(|item| Some((item.work?, item.instance)));
        let attempt = deferred.map_or_else(
            || query().map(Some),
            |(work, instance)| match work {
                Work::Site(site) => db
                    .with_instance(instance, || evaluate(db, site))
                    .map(|_| None),
                Work::Memo(id, call) => db
                    .with_instance(None, || memo_at_root(db, id, call))
                    .map(|()| None),
            },
        );
        match attempt {
            Ok(Some(result)) => return Ok(result),
            Ok(None) => {
                pending.pop();
            }
            Err(Stop::Canceled) => return Err(Canceled),
            Err(Stop::Deferred(deferral)) => {
                let Deferral {
                    work,
                    instance,
                    window,
                } = *deferral;
                if let Some(last) = pending.last_mut() {
                    last.window = window;
                }
                if let Some(index) = pending.iter().position(|item| item.work == Some(work)) {
                    long_cycle(db, pending.get(index..).unwrap_or_default());
                    pending.truncate(index.max(1));
                } else if too_many_misses(db, &pending) {
                    // A factory that calls itself with ever new keys
                    // nests without end; the chain is longer than the limit.
                    endless_chain(db, &pending);
                    pending.truncate(1);
                } else {
                    pending.push(Pending {
                        work: Some(work),
                        instance,
                        window: Vec::new(),
                    });
                }
            }
        }
    }
}

/// Whether the deferred evaluations `pending` hold more misses of memo
/// entries than the nesting limit allows levels: each of them was deferred
/// at a full stack, so their chain is longer than the limit, and a factory
/// that calls itself with ever new keys would defer without end.
fn too_many_misses(db: &Database, pending: &[Pending]) -> bool {
    let misses = pending
        .iter()
        .filter(|item| matches!(item.work, Some(Work::Memo(..))))
        .count();
    let limit = db.execution_policy().max_evaluation_nesting;
    u32::try_from(misses).map_or(true, |misses| misses > limit)
}

/// Performs the deferred miss of the memo entry `id` called at `call` from
/// an empty stack, unless an earlier attempt recorded it already.
///
/// # Errors
///
/// Returns the stop of the miss.
fn memo_at_root(db: &Database, id: MemoId, call: Option<Span>) -> Result<(), Stop> {
    if db.memos().state(id).is_some() {
        return Ok(());
    }
    miss(db, id, call).map(|_| ())
}

/// Reports a cycle with more evaluations than the nesting limit (see
/// [nesting](self#nesting)): `pending` are the pending requests from the
/// one that was deferred again to the last one; together with their windows
/// they are the walk along the cycle.
///
/// The cycle is reported once, with `E0044` on its member that comes first
/// in source order, the same normalization as for `E0041`; every member is
/// memoized as failed.
fn long_cycle(db: &Database, pending: &[Pending]) {
    let walk = walk(pending);
    let Some((start, &first)) = walk
        .iter()
        .enumerate()
        .min_by_key(|&(_, &work)| work_order(db, work))
    else {
        return;
    };
    let mut names = Vec::new();
    for &work in walk.iter().cycle().skip(start).take(walk.len()) {
        if same_work(work) == same_work(first) && !names.is_empty() {
            break;
        }
        names.push(work.name(db));
    }
    names.push(first.name(db));
    let limit = db.execution_policy().max_evaluation_nesting;
    let note = format!(
        "nesting: {} (more than {})",
        chain_note(&names, true),
        levels(limit)
    );
    let span = match first {
        Work::Site(site) => site_span(db, site),
        Work::Memo(_, call) => call,
    };
    report(db, nesting_diagnostic_at(db, span, note));
    fail_walk(db, walk);
}

/// Reports a chain of misses of memo entries that is longer than the
/// nesting limit and never ends (see [`too_many_misses`]): `pending` are
/// the pending requests from the root request to the last one.
///
/// The chain is reported once, with `E0044` on the outermost evaluation
/// on the active stack of the root request, as for the run of a block: its
/// note names the evaluations on that stack and the evaluation that was
/// deferred from it, one level more than the limit allows. Every deferred
/// evaluation is memoized as failed.
fn endless_chain(db: &Database, pending: &[Pending]) {
    let Some((root, deferred)) = pending.split_first() else {
        return;
    };
    let mut names: Vec<String> = root.window.iter().map(|&work| work.name(db)).collect();
    names.extend(
        deferred
            .first()
            .and_then(|item| item.work)
            .map(|work| work.name(db)),
    );
    let depth = u32::try_from(names.len()).unwrap_or(u32::MAX);
    let note = format!("nesting: {} ({})", chain_note(&names, false), levels(depth));
    let span = root.window.first().and_then(|&work| match work {
        Work::Site(site) => site_span(db, site),
        Work::Memo(_, call) => call,
    });
    report(db, nesting_diagnostic_at(db, span, note));
    fail_walk(db, walk(deferred));
}

/// The walk along the pending requests `pending`: each request, unless its
/// window starts with it (an earlier site of its body may come first), then
/// its window.
fn walk(pending: &[Pending]) -> Vec<Work> {
    let mut walk: Vec<Work> = Vec::new();
    for item in pending {
        if let Some(work) = item.work
            && item.window.first().copied().map(same_work) != Some(same_work(work))
        {
            walk.push(work);
        }
        walk.extend(item.window.iter().copied());
    }
    walk
}

/// Memoizes every evaluation of `walk` as failed, without a diagnostic of
/// its own, so that the retry ends; the chain is reported by the caller.
///
/// The failures and the root request depend on the nesting of the run's
/// context: they are context-dependent (decision
/// 0027-dependency-tracking-and-invalidation, §6), with what the root
/// request read so far.
fn fail_walk(db: &Database, walk: Vec<Work>) {
    let state = db.evaluation_state();
    let tracker = db.tracker();
    tracker.mark_context();
    for work in walk {
        match work {
            Work::Site(site) => {
                let captured = Captured {
                    record: tracker.current_record(),
                    diagnostics: Vec::new(),
                };
                state.memoize_value(site, SiteMemo::failed(EvaluationFailure::Failed), captured);
            }
            Work::Memo(id, _) => db.memos().fail(id, Vec::new()),
        }
    }
}

/// `work` without the call of a memo entry, which the window does not
/// know: the identity of the evaluation.
const fn same_work(work: Work) -> Work {
    match work {
        Work::Site(_) => work,
        Work::Memo(id, _) => Work::Memo(id, None),
    }
}

/// The key that orders the evaluations of a long cycle by source position
/// (see [`source_order`]); a miss by its call.
fn work_order(db: &Database, work: Work) -> (bool, Option<TextSize>) {
    match work {
        Work::Site(site) => source_order(db, site),
        Work::Memo(_, call) => {
            call.map_or((true, None), |span| (false, Some(span.range().start())))
        }
    }
}

/// The key that orders sites by source position, sites without a span last
/// (the normalization of cycles, decision record
/// 0010-interpreter-and-host-interface, §7).
fn source_order(db: &Database, site: EvaluationSite) -> (bool, Option<TextSize>) {
    site_span(db, site).map_or((true, None), |span| (false, Some(span.range().start())))
}

/// Evaluates `site`, which is not memoized and not in progress, after
/// checking the cancellation flag (decision record 0011-execution-policy,
/// §3) and the nesting limit (see [nesting](self#nesting)).
///
/// # Errors
///
/// Returns [`Stop::Canceled`] if the flag is set, [`Stop::Deferred`] if the
/// active stack is full, or the stop of an evaluation it depends on.
fn perform(db: &Database, site: EvaluationSite, via: Option<Step>) -> Result<SiteMemo, Stop> {
    let state = db.evaluation_state();
    #[cfg(test)]
    state.reach(db, CancelPoint::Evaluation(site));
    if db.execution_policy().cancellation.is_canceled() {
        return Err(Stop::Canceled);
    }
    if let EvaluationSite::Type(type_expr) = site {
        return perform_header(db, site, type_expr, via);
    }
    let Some(function) = db.sites().function(site) else {
        return Ok(SiteMemo::failed(EvaluationFailure::NotPerformed));
    };
    // The site's own errors are found by type-checking its root.
    ensure_signature(db, Callable::Function(function), None)?;
    if let Some(root) = site_root(db, site) {
        ensure_root(db, root, &mut Vec::new())?;
    }
    if db.has_own_syntax_errors(function) || site_has_own_errors(db, site) {
        return Ok(SiteMemo::failed(EvaluationFailure::NotPerformed));
    }
    evaluate_earlier(db, function, site)?;
    let limit = db.execution_policy().max_evaluation_nesting;
    if limit == 0 {
        report(db, too_deep_diagnostic(db, site, None));
        return Ok(SiteMemo::failed(EvaluationFailure::Failed));
    }
    // Inside a block's run, the deferral reaches the block, which fails
    // instead of deferring (see `run_block`).
    if u32::try_from(state.depth()).map_or(true, |depth| depth >= limit) {
        let window = state.evaluations();
        return Err(Stop::Deferred(Box::new(Deferral {
            work: Work::Site(site),
            instance: db.current_instance(),
            window,
        })));
    }
    let unit = unit_name(db, site);
    let id = state.push(Activity::Evaluate(site, db.current_instance()));
    run_site(db, site, id, &unit, None)
}

/// Evaluates the site `site` of the type position `type_expr`, a header
/// site, a field site or a left side of a path, requested by `via` (see
/// [`perform`]).
///
/// The evaluation is on the active stack before the header sites that its
/// type position needs are evaluated ([`ensure_owner`]), so that a request
/// for the signature of its own function closes a cycle. A site with errors
/// of its own is not performed. A site on a cycle whose only error is the
/// error type of a call whose callee's header site is in progress fails as
/// a member of the cycle.
///
/// # Errors
///
/// Returns [`Stop::Deferred`] if the active stack is full, or the stop of
/// an evaluation it depends on.
fn perform_header(
    db: &Database,
    site: EvaluationSite,
    type_expr: TypeExprId,
    via: Option<Step>,
) -> Result<SiteMemo, Stop> {
    let state = db.evaluation_state();
    // The left side of a path in a runtime context of a body comes after
    // the earlier sites of the body, which may be the bindings it uses.
    if let Some(function) = db.sites().function(site) {
        if db.has_own_syntax_errors(function) {
            return Ok(SiteMemo::failed(EvaluationFailure::NotPerformed));
        }
        evaluate_earlier(db, function, site)?;
    }
    let limit = db.execution_policy().max_evaluation_nesting;
    if limit != 0 && u32::try_from(state.depth()).map_or(true, |depth| depth >= limit) {
        let window = state.evaluations();
        return Err(Stop::Deferred(Box::new(Deferral {
            work: Work::Site(site),
            instance: db.current_instance(),
            window,
        })));
    }
    let unit = unit_name(db, site);
    let id = state.push(Activity::Evaluate(site, db.current_instance()));
    if let Err(stop) = ensure_owner(db, Owner::TypePosition(type_expr)) {
        state.pop(id);
        state.abandon(id);
        return Err(stop);
    }
    if site_has_own_errors(db, site) {
        // A call of a function whose header site is in progress on a cycle,
        // possibly this one's own function (#354), has the error type
        // without a reported error: the site fails as a member of the
        // cycle, like one whose unit can't be built (see `run_site`).
        let failure = if !site_owns_error(db, site, Some(db.type_position_checks(type_expr)))
            && state.add_segment(
                id,
                &Segment {
                    site,
                    calls: Vec::new(),
                    via,
                },
            ) {
            EvaluationFailure::Failed
        } else {
            EvaluationFailure::NotPerformed
        };
        state.pop(id);
        finish(db, id);
        return Ok(SiteMemo::failed(failure));
    }
    if limit == 0 {
        state.pop(id);
        finish(db, id);
        report(db, too_deep_diagnostic(db, site, None));
        return Ok(SiteMemo::failed(EvaluationFailure::Failed));
    }
    run_site(db, site, id, &unit, via)
}

/// Evaluates the sites of the body of `function` before `site`, in source
/// order: they are inputs (bindings) or merely come first; their failures
/// are reported where they occur.
///
/// # Errors
///
/// Returns the [`Stop`] of an evaluation that is canceled or deferred.
fn evaluate_earlier(db: &Database, function: FunctionId, site: EvaluationSite) -> Result<(), Stop> {
    for &earlier in db.sites().of(function) {
        if earlier == site {
            break;
        }
        evaluate(db, earlier)?;
    }
    Ok(())
}

/// The root expression that contains the site `site` of a body: the root
/// of its `comptime` expression or the initializer of its binding.
fn site_root(db: &Database, site: EvaluationSite) -> Option<ExprId> {
    let expr = match site {
        EvaluationSite::Transfer(expr) => expr,
        EvaluationSite::Binding(stmt) => db.program_now().stmt(stmt).map(Stmt::expr)?,
        EvaluationSite::Type(type_expr) => site_expr(db.program_now(), type_expr)?,
    };
    db.body_scopes().root(expr)
}

/// Runs the unit `unit` of `site`, whose evaluation `id` is on top of the
/// active stack, requested by `via`, pops it and returns the memo of the
/// evaluation.
///
/// # Errors
///
/// Returns the [`Stop`] of an abandoned run.
fn run_site(
    db: &Database,
    site: EvaluationSite,
    id: ActivityId,
    unit: &str,
    via: Option<Step>,
) -> Result<SiteMemo, Stop> {
    let state = db.evaluation_state();
    let mut built = None;
    let result = run(db, site, unit, &mut built);
    state.pop(id);
    let mut memo = match result {
        Ok((value, served)) => SiteMemo::performed(value, &served),
        Err(Run::Stop(stop)) => {
            state.abandon(id);
            return Err(stop);
        }
        Err(Run::TooDeep(served)) => {
            report(db, too_deep_diagnostic(db, site, Some(served)));
            SiteMemo::failed(EvaluationFailure::Failed)
        }
        // The unit of a header site that calls a function whose header site
        // is in progress on a cycle can't be built: it fails as a member of
        // the cycle, whose step into it is the request for the signature.
        Err(Run::Build(BuildFailure::CalleeSignatureErrors | BuildFailure::MissingValue)) => {
            let segment = Segment {
                site,
                calls: Vec::new(),
                via,
            };
            if matches!(site, EvaluationSite::Type(_)) && state.add_segment(id, &segment) {
                SiteMemo::failed(EvaluationFailure::Failed)
            } else {
                SiteMemo::failed(EvaluationFailure::NotPerformed)
            }
        }
        Err(Run::Build(BuildFailure::Internal(error))) => SiteMemo::failed(
            // An internal error names the unit as it stands now.
            EvaluationFailure::Internal(EvaluationInternalError::UnitBuild {
                unit: crate::instance::render(db, unit),
                error: Box::new(error),
            }),
        ),
        Err(Run::Evaluate(error, rejection)) => {
            SiteMemo::failed(failure(db, (site, id, via), unit, error, rejection))
        }
    };
    memo.unit = built;
    finish(db, id);
    Ok(memo)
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
/// can't be part of a cycle; and it is not an evaluation, so the nesting
/// limit doesn't apply to it. It is a root request (see
/// [nesting](self#nesting)): if a build it starts defers an evaluation, the
/// run is repeated afterwards. Nothing about the run itself is memoized or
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
    at_root(db, None, || interpret_once(db, function))
}

/// One attempt of [`interpret`].
///
/// # Errors
///
/// Returns the [`Stop`] of a build that is canceled or defers an
/// evaluation, or [`Stop::Canceled`] if the interpreter stops because the
/// flag is set.
fn interpret_once(
    db: &Database,
    function: FunctionId,
) -> Result<Result<Value, InterpretError>, Stop> {
    ensure_signature(db, Callable::Function(function), None)?;
    // A function with parameters is no entry of a run: its arguments would
    // have to be guessed (decision 0017-first-output-slice, §2).
    if db
        .function_signature_now(function)
        .is_some_and(|signature| !signature.params().is_empty())
    {
        return Ok(Err(InterpretError::NotPerformed));
    }
    let entry = match build(db, function)?.0.result {
        CheckedFunctionBir::Built(entry) => entry,
        CheckedFunctionBir::HasErrors => return Ok(Err(InterpretError::NotPerformed)),
        CheckedFunctionBir::InternalError(error) => {
            return Ok(Err(InterpretError::Internal(
                EvaluationInternalError::FunctionBuild {
                    function,
                    error: Box::new(error),
                },
            )));
        }
    };
    let host = SemaHost::new(db, None);
    let result = evaluate_on_stack(&host, entry, db.execution_policy());
    host.finish_creations();
    if let Some(stop) = host.stop.take() {
        return Err(stop);
    }
    let error = match result {
        Ok(value) => return Ok(Ok(value)),
        Err(Stopped::Failed(error)) => error,
        Err(Stopped::Canceled { .. }) => return Err(Stop::Canceled),
        Err(Stopped::Abandoned { stack }) => abandoned_without_reason(stack),
    };
    Ok(Err(interpret_failure(function, error)))
}

/// Why interpreting `function` produced no value, given the interpreter's
/// `error`: not performed for a callee with errors, a failure for an error
/// of the program, an internal error otherwise.
fn interpret_failure(function: FunctionId, error: EvaluationError) -> InterpretError {
    match error.kind {
        EvaluationErrorKind::Host(Refusal::HasErrors) => InterpretError::NotPerformed,
        // A failed check or path call is an error of the program (decision
        // 0029-parameter-dependent-paths, §8), and so is an overflow
        // (decision 0033-core-library-and-prelude, §6).
        EvaluationErrorKind::StepBudgetExhausted { .. }
        | EvaluationErrorKind::CallDepthExceeded { .. }
        | EvaluationErrorKind::Host(Refusal::Denied(_) | Refusal::Rejected | Refusal::Extern(_))
        | EvaluationErrorKind::Mismatch { .. }
        | EvaluationErrorKind::PathCallArgumentCount { .. }
        | EvaluationErrorKind::PathCallArgumentType { .. }
        | EvaluationErrorKind::ArithmeticOverflow { .. } => InterpretError::Failed(error),
        // The run is not on the active stack, so a request of the host closes
        // no cycle, and a function on a cycle has no BIR: a cycle error
        // here is a compiler bug.
        EvaluationErrorKind::Host(Refusal::Cycle { .. } | Refusal::Internal(_))
        | EvaluationErrorKind::Internal(_) => {
            InterpretError::Internal(EvaluationInternalError::FunctionInterpretation {
                function,
                error,
            })
        }
    }
}

/// Runs the interpreter on `entry` for `host` with `policy`, on a new stack
/// segment if less than [`STACK_RED_ZONE`] remains (see [stack](self#stack)).
///
/// Every run of the interpreter starts here, so every level of nesting
/// checks the stack once: a nested evaluation runs in a host call of the
/// outer one, and the frames between two levels are fewer than the red zone
/// holds.
fn evaluate_on_stack(
    host: &SemaHost<'_>,
    entry: Rc<Function>,
    policy: &ExecutionPolicy,
) -> Result<Value, Stopped> {
    stacker::maybe_grow(STACK_RED_ZONE, STACK_SEGMENT, || {
        backseat_interpreter::evaluate(host, entry, policy)
    })
}

/// The internal error of a run that the host abandoned without recording
/// why, with the interpreter's `stack`.
///
/// The host abandons a run only when a BIR build it started stops
/// ([`SemaHost::stop`]) or when it serves a function that is nested too
/// deeply ([`SemaHost::too_deep`]); both are handled before the run's
/// result. An abandoned run without either is a compiler bug.
fn abandoned_without_reason(stack: Vec<FrameInfo>) -> EvaluationError {
    EvaluationError {
        kind: EvaluationErrorKind::Host(Refusal::Internal(
            "the host abandoned the evaluation without recording why".to_owned(),
        )),
        stack,
    }
}

/// The result of the run of a compile-time block ([`run_block`]).
pub(crate) struct BlockRun {
    /// How the run ended.
    pub(crate) result: BlockRunResult,
    /// The block's evaluation unit, if it was built.
    pub(crate) unit: Option<Rc<Function>>,
}

/// How the run of a compile-time block ended.
pub(crate) enum BlockRunResult {
    /// The unit returned.
    Succeeded,
    /// The unit calls a function whose signature has errors, so it was not
    /// run.
    NotPerformed,
    /// The run failed, with its diagnostics at the block, or without one if
    /// a function it needs has errors or is on a cycle (decision
    /// 0014-transactions-and-compile-time-blocks, §7). A rejected injection
    /// can report several problems of its tokens (decision
    /// 0016-token-sequences-and-inject, §5).
    Failed(Vec<Diagnostic>),
    /// A violated compiler invariant.
    Internal(EvaluationInternalError),
    /// The run was canceled.
    Canceled,
}

/// Builds the unit of the compile-time block `block`, named `unit`, and runs
/// it with the interpreter (decision
/// 0014-transactions-and-compile-time-blocks, §3, §4).
///
/// The run is a root of the active stack and one level of nesting. It
/// starts with the full step budget and call-depth limit of the execution
/// policy, which the functions it calls share; the evaluations nested in it
/// have their own. It is never deferred: an evaluation that would start on a
/// full active stack stops the run, which then fails with `E0044` at the
/// block, as does a function served to it whose height reaches the nesting
/// limit. An exhausted budget is `E0042` or `E0043` at the block, with the
/// call stack. A run that the host stops because a function it needs has
/// errors or is on a cycle fails without a diagnostic of its own.
///
/// The run itself is not memoized. What it memoizes in the transactional
/// view (the BIR of the functions it calls, their evaluations) belongs to
/// the one analysis of the construction, each result with its dependency
/// record: the caller's commit discards none of it, and its rollback only
/// the results that read the keys of the undone injections (decision
/// 0027-dependency-tracking-and-invalidation, §5).
pub(crate) fn run_block(db: &Database, block: ComptimeBlockId, unit: &str) -> BlockRun {
    let built = match bir::block_unit(db, block, unit) {
        Ok(built) => Rc::new(built),
        Err(BuildFailure::CalleeSignatureErrors | BuildFailure::MissingValue) => {
            return BlockRun {
                result: BlockRunResult::NotPerformed,
                unit: None,
            };
        }
        Err(BuildFailure::Internal(error)) => {
            return BlockRun {
                result: BlockRunResult::Internal(EvaluationInternalError::UnitBuild {
                    unit: unit.to_owned(),
                    error: Box::new(error),
                }),
                unit: None,
            };
        }
    };
    let result = run_unit_of(
        db,
        Origin::Block(block),
        unit,
        Rc::clone(&built),
        block_keyword_span(db, block),
    );
    BlockRun {
        result,
        unit: Some(built),
    }
}

/// The result of the run of a compile-time block or a hook whose host
/// stopped it with `stop` (see [`run_unit_of`]); `chain` is the
/// [`stack_chain`] of the run's entry, `span` the run's site.
fn stopped_block(
    db: &Database,
    span: Option<Span>,
    stop: Stop,
    chain: (Vec<String>, u32, usize),
) -> BlockRunResult {
    match stop {
        Stop::Canceled => BlockRunResult::Canceled,
        Stop::Deferred(deferral) => {
            let Deferral { work, window, .. } = *deferral;
            let (mut names, below_levels, evaluations) = chain;
            let above: Vec<Work> = window.into_iter().skip(evaluations).collect();
            names.extend(above.iter().map(|&work| work.name(db)));
            names.push(work.name(db));
            let depth = u32::try_from(above.len())
                .unwrap_or(u32::MAX)
                .saturating_add(below_levels)
                .saturating_add(1);
            let note = format!("nesting: {} ({})", chain_note(&names, false), levels(depth));
            BlockRunResult::Failed(vec![nesting_diagnostic_at(db, span, note)])
        }
    }
}

/// The owner of the creations of the run `run` in the creation log
/// (decision 0022-factories-and-identity, §7): the block, the hook run or
/// the attribute run (decision 0036-attributes, §12).
const fn run_owner(run: Origin) -> crate::created::Owner {
    match run {
        Origin::Block(block) => crate::created::Owner::Block(block),
        Origin::Hook {
            registration,
            class,
        } => crate::created::Owner::Hook(registration, class),
        Origin::Attribute { attribute, class } => {
            crate::created::Owner::Attribute(attribute, class)
        }
    }
}

/// Runs the built unit `built`, named `unit`, of the run `run` of a
/// compile-time block (see [`run_block`]) or a hook (decision
/// 0026-initialization-hooks-and-edit-ownership, §7), with its diagnostics
/// at the run's site `span`: the block's `comptime` keyword, or the name
/// of the hook's class, where the hook labels replace them (see
/// [`crate::hooks`]). Both are one level of nesting with fresh budgets.
pub(crate) fn run_unit_of(
    db: &Database,
    run: Origin,
    unit: &str,
    built: Rc<Function>,
    span: Option<Span>,
) -> BlockRunResult {
    let policy = db.execution_policy();
    let limit = policy.max_evaluation_nesting;
    let state = db.evaluation_state();
    // The levels of the units that wait for the nested construction this
    // block belongs to, and of their evaluations (decision
    // 0025-modules-imports-and-the-scheduler, §14).
    let below = u32::try_from(state.depth()).unwrap_or(u32::MAX);
    let id = state.push(Activity::Run(run));
    if below >= limit {
        let (names, depth, _) = stack_chain(db, id);
        state.pop(id);
        let note = format!("nesting: {} ({})", chain_note(&names, false), levels(depth));
        return BlockRunResult::Failed(vec![nesting_diagnostic_at(db, span, note)]);
    }
    let mut host = SemaHost::new(db, Some(limit.saturating_sub(below)));
    host.run = Some(run);
    host.creation = crate::created::Run::new(Some(run_owner(run)));
    let result = evaluate_on_stack(&host, built, policy);
    host.finish_creations();
    if let Err(Stopped::Failed(error)) = &result {
        host.note_program_error(error);
    }
    let stop = host.stop.take();
    let too_deep = host.too_deep.get();
    let chain = if stop.is_some() || too_deep.is_some() {
        stack_chain(db, id)
    } else {
        (Vec::new(), 0, 0)
    };
    state.pop(id);
    if let Some(stop) = stop {
        state.abandon(id);
        return stopped_block(db, span, stop, chain);
    }
    if let Some(deep) = too_deep {
        let (names, below_levels, _) = chain;
        let note = too_deep_note_after(db, names, below_levels, Some(deep));
        finish(db, id);
        return BlockRunResult::Failed(vec![nesting_diagnostic_at(db, span, note)]);
    }
    finish(db, id);
    let internal = |error| {
        BlockRunResult::Internal(EvaluationInternalError::UnitEvaluation {
            unit: unit.to_owned(),
            error,
        })
    };
    match result {
        Ok(_) => BlockRunResult::Succeeded,
        Err(Stopped::Failed(error)) => {
            match &error.kind {
                EvaluationErrorKind::StepBudgetExhausted { .. } => {
                    BlockRunResult::Failed(vec![budget_diagnostic_at(
                        db,
                        span,
                        &error,
                        STEP_BUDGET_EXHAUSTED,
                        "this may be endless recursion or a very long computation",
                    )])
                }
                EvaluationErrorKind::CallDepthExceeded { .. } => {
                    BlockRunResult::Failed(vec![budget_diagnostic_at(
                        db,
                        span,
                        &error,
                        CALL_DEPTH_EXCEEDED,
                        "this may be endless recursion",
                    )])
                }
                // The block is not callable, so it is never a member of a
                // cycle; the cycle is reported where it is.
                EvaluationErrorKind::Host(Refusal::HasErrors | Refusal::Cycle { .. }) => {
                    BlockRunResult::Failed(Vec::new())
                }
                EvaluationErrorKind::Host(Refusal::Denied(capability)) => BlockRunResult::Failed(
                    vec![intrinsics::denied_diagnostic(db, span, &error, capability)],
                ),
                EvaluationErrorKind::Host(Refusal::Extern(function)) => BlockRunResult::Failed(
                    vec![extern_call_diagnostic(db, span, &error, *function)],
                ),
                EvaluationErrorKind::ArithmeticOverflow { .. } => {
                    BlockRunResult::Failed(vec![intrinsics::overflow_diagnostic(db, span, &error)])
                }
                // A failed check or path call is reported with the
                // diagnostic that the host recorded for it (decision
                // 0029-parameter-dependent-paths, §9).
                EvaluationErrorKind::Host(Refusal::Rejected)
                | EvaluationErrorKind::Mismatch { .. }
                | EvaluationErrorKind::PathCallArgumentCount { .. }
                | EvaluationErrorKind::PathCallArgumentType { .. } => match host.rejection.take() {
                    Some(rejection) => BlockRunResult::Failed(intrinsics::rejected_diagnostics(
                        db, span, &error, rejection,
                    )),
                    None => internal(rejected_without_reason(error)),
                },
                EvaluationErrorKind::Host(Refusal::Internal(_))
                | EvaluationErrorKind::Internal(_) => internal(error),
            }
        }
        Err(Stopped::Canceled { .. }) => BlockRunResult::Canceled,
        Err(Stopped::Abandoned { stack }) => internal(abandoned_without_reason(stack)),
    }
}

/// Why [`run`] produced no value.
enum Run {
    /// The unit could not be built.
    Build(BuildFailure),
    /// The interpreter failed, with the reason that the host recorded if it
    /// rejected an intrinsic request.
    Evaluate(EvaluationError, Option<Rejection>),
    /// The host served a function or memo entry whose height is at least
    /// the nesting limit, so the evaluation would be nested more deeply than
    /// the limit allows; the host stopped the run there.
    TooDeep(Deep),
    /// The evaluation was abandoned: the interpreter stopped because the
    /// cancellation flag is set, or a BIR build that the host started was
    /// canceled or deferred an evaluation.
    Stop(Stop),
}

/// The function or memo entry with the largest height that the host
/// served to a run.
#[derive(Clone, Copy, Default, Debug)]
struct Served {
    /// The largest height of a served function or entry, `0` if there is
    /// none.
    height: u32,
    /// The served function or entry with that height, if it is above zero.
    deep: Option<Deep>,
}

/// Builds the unit of `site`, named `unit`, evaluates it with the
/// database's execution policy, and returns its value together with the
/// served function of the largest height. Every evaluation, a nested one
/// included, starts with the full budgets (decision record
/// 0011-execution-policy, §1). The built unit is stored in `built`, also if
/// the evaluation then fails or stops.
fn run(
    db: &Database,
    site: EvaluationSite,
    unit: &str,
    built: &mut Option<Rc<Function>>,
) -> Result<(Value, Served), Run> {
    let unit = Rc::clone(built.insert(Rc::new(bir::unit(db, site, unit).map_err(Run::Build)?)));
    let owner = db
        .current_instance()
        .map_or(crate::created::Owner::Site(site), |handle| {
            crate::created::Owner::Instance(handle, site)
        });
    run_unit(db, unit, owner).0
}

/// Evaluates the built unit `unit` of the unit `owner` with the database's
/// execution policy (see [`run`]); also returns whether the run failed
/// through a failure that is not cached in a memo entry (see
/// [`SemaHost::uncached`]).
fn run_unit(
    db: &Database,
    unit: Rc<Function>,
    owner: crate::created::Owner,
) -> (Result<(Value, Served), Run>, bool) {
    let mut host = SemaHost::new(db, Some(db.execution_policy().max_evaluation_nesting));
    host.creation = crate::created::Run::new(Some(owner));
    let result = evaluate_on_stack(&host, unit, db.execution_policy());
    host.finish_creations();
    if let Err(Stopped::Failed(error)) = &result {
        host.note_program_error(error);
    }
    let uncached = host.uncached.get();
    if let Some(stop) = host.stop.take() {
        return (Err(Run::Stop(stop)), uncached);
    }
    if let Some(deep) = host.too_deep.get() {
        return (Err(Run::TooDeep(deep)), uncached);
    }
    let result = match result {
        Ok(value) => Ok((value, host.served.get())),
        Err(Stopped::Failed(error)) => Err(Run::Evaluate(error, host.rejection.take())),
        // The interpreter saw the flag, or the host refused a request with
        // `HostError::Canceled`, which records the stop handled above.
        Err(Stopped::Canceled { .. }) => Err(Run::Stop(Stop::Canceled)),
        Err(Stopped::Abandoned { stack }) => {
            Err(Run::Evaluate(abandoned_without_reason(stack), None))
        }
    };
    (result, uncached)
}

/// How the run of a transformer ended (see [`run_transformer`]).
pub(crate) enum TransformerRun {
    /// The transformer returned the sequence.
    Output(TokenSequenceHandle),
    /// The run failed with these diagnostics, labeled as in a block's run
    /// without a site; empty if the cause is reported where it is (a
    /// callee with errors, a cycle).
    Failed(Vec<Diagnostic>),
    /// The run was canceled or a build it started stopped: nothing is
    /// recorded.
    Stopped,
    /// A violated compiler invariant, with its description.
    Internal(String),
}

/// Runs the transformer unit `unit` of the operator use `use_` (decision
/// 0034, §5): an evaluation with the step budget `steps`, the call-depth
/// limit of the execution policy and no capabilities, that counts as one
/// level of nesting inside the evaluations on the active stack; `site` is
/// the use's operator token, the label of a nesting failure. Returns how
/// the run ended and the number of steps it executed.
pub(crate) fn run_transformer(
    db: &Database,
    use_: ExprId,
    unit: Rc<Function>,
    steps: u64,
    site: Option<Span>,
) -> (TransformerRun, u64) {
    let policy = db.execution_policy();
    let limit = policy.max_evaluation_nesting;
    let state = db.evaluation_state();
    let below = u32::try_from(state.depth()).unwrap_or(u32::MAX);
    let id = state.push(Activity::Expand(use_));
    if below >= limit {
        let (names, depth, _) = stack_chain(db, id);
        state.pop(id);
        let note = format!("nesting: {} ({})", chain_note(&names, false), levels(depth));
        return (
            TransformerRun::Failed(vec![nesting_diagnostic_at(db, site, note)]),
            0,
        );
    }
    let mut host = SemaHost::new(db, Some(limit.saturating_sub(below)));
    host.transformer = true;
    host.creation = crate::created::Run::new(Some(crate::created::Owner::Expansion(use_)));
    let mut budget = policy.clone();
    budget.max_steps = steps;
    let (result, spent) = stacker::maybe_grow(STACK_RED_ZONE, STACK_SEGMENT, || {
        backseat_interpreter::evaluate_counted(&host, unit, &budget)
    });
    host.finish_creations();
    if let Err(Stopped::Failed(error)) = &result {
        host.note_program_error(error);
    }
    let stop = host.stop.take();
    let too_deep = host.too_deep.get();
    let chain = if too_deep.is_some() {
        stack_chain(db, id)
    } else {
        (Vec::new(), 0, 0)
    };
    state.pop(id);
    if stop.is_some() {
        state.abandon(id);
        return (TransformerRun::Stopped, spent);
    }
    if let Some(deep) = too_deep {
        let (names, below_levels, _) = chain;
        let note = too_deep_note_after(db, names, below_levels, Some(deep));
        finish(db, id);
        return (
            TransformerRun::Failed(vec![nesting_diagnostic_at(db, site, note)]),
            spent,
        );
    }
    finish(db, id);
    let run = match result {
        Ok(Value::TokenSequence(handle)) => TransformerRun::Output(handle),
        Ok(value) => TransformerRun::Internal(format!(
            "the transformer returned `{}`, not a token sequence",
            Constant::from(value)
        )),
        Err(Stopped::Failed(error)) => transformer_failure(db, &host, &error, policy.max_steps),
        Err(Stopped::Canceled { .. }) => TransformerRun::Stopped,
        Err(Stopped::Abandoned { stack }) => {
            TransformerRun::Internal(abandoned_without_reason(stack).to_string())
        }
    };
    (run, spent)
}

/// The failure of a transformer run with `error` (decision 0034, §11), as
/// the diagnostics of a block's run without a site: a budget, a program
/// error, a denied capability, `inject` or an extern call. A step budget
/// is reported with the whole budget `budget` that the runs of the use
/// share.
fn transformer_failure(
    db: &Database,
    host: &SemaHost<'_>,
    error: &EvaluationError,
    budget: u64,
) -> TransformerRun {
    let diagnostic = match &error.kind {
        EvaluationErrorKind::StepBudgetExhausted { .. } => {
            let shared = EvaluationError {
                kind: EvaluationErrorKind::StepBudgetExhausted { budget },
                stack: error.stack.clone(),
            };
            budget_diagnostic_at(
                db,
                None,
                &shared,
                STEP_BUDGET_EXHAUSTED,
                "this may be endless recursion or a very long computation",
            )
        }
        EvaluationErrorKind::CallDepthExceeded { .. } => budget_diagnostic_at(
            db,
            None,
            error,
            CALL_DEPTH_EXCEEDED,
            "this may be endless recursion",
        ),
        EvaluationErrorKind::Host(Refusal::HasErrors | Refusal::Cycle { .. }) => {
            return TransformerRun::Failed(Vec::new());
        }
        EvaluationErrorKind::Host(Refusal::Denied(capability)) => {
            intrinsics::denied_diagnostic(db, None, error, capability)
        }
        EvaluationErrorKind::Host(Refusal::Extern(function)) => {
            extern_call_diagnostic(db, None, error, *function)
        }
        EvaluationErrorKind::ArithmeticOverflow { .. } => {
            intrinsics::overflow_diagnostic(db, None, error)
        }
        EvaluationErrorKind::Host(Refusal::Rejected)
        | EvaluationErrorKind::Mismatch { .. }
        | EvaluationErrorKind::PathCallArgumentCount { .. }
        | EvaluationErrorKind::PathCallArgumentType { .. } => match host.rejection.take() {
            Some(rejection) => {
                return TransformerRun::Failed(intrinsics::rejected_diagnostics(
                    db, None, error, rejection,
                ));
            }
            None => {
                return TransformerRun::Internal(
                    rejected_without_reason(error.clone()).to_string(),
                );
            }
        },
        EvaluationErrorKind::Host(Refusal::Internal(_)) | EvaluationErrorKind::Internal(_) => {
            return TransformerRun::Internal(error.to_string());
        }
    };
    TransformerRun::Failed(vec![diagnostic])
}

/// The failure of the evaluation `id` of `site` (unit `unit`), requested by
/// `via`, with the interpreter's `error`, and the reason `rejection` that the
/// host recorded if it rejected an intrinsic request; reports budget errors
/// and refused intrinsic requests and records cycle segments.
fn failure(
    db: &Database,
    (site, id, via): (EvaluationSite, ActivityId, Option<Step>),
    unit: &str,
    error: EvaluationError,
    rejection: Option<Rejection>,
) -> EvaluationFailure {
    // An internal error names the unit as it stands now.
    let internal = |error| {
        EvaluationFailure::Internal(EvaluationInternalError::UnitEvaluation {
            unit: crate::instance::render(db, unit),
            error,
        })
    };
    match &error.kind {
        EvaluationErrorKind::Host(Refusal::HasErrors) => EvaluationFailure::NotPerformed,
        EvaluationErrorKind::Host(Refusal::Cycle { .. }) => {
            let segment = Segment {
                site,
                via,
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
                    "this may be endless recursion or a very long computation",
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
        EvaluationErrorKind::Host(Refusal::Denied(capability)) => {
            let diagnostic =
                intrinsics::denied_diagnostic(db, site_span(db, site), &error, capability);
            report(db, diagnostic);
            EvaluationFailure::Failed
        }
        EvaluationErrorKind::Host(Refusal::Extern(function)) => {
            let diagnostic = extern_call_diagnostic(db, site_span(db, site), &error, *function);
            report(db, diagnostic);
            EvaluationFailure::Failed
        }
        EvaluationErrorKind::ArithmeticOverflow { .. } => {
            let diagnostic = intrinsics::overflow_diagnostic(db, site_span(db, site), &error);
            report(db, diagnostic);
            EvaluationFailure::Failed
        }
        // A failed check or path call is reported with the diagnostic that
        // the host recorded for it (decision 0029-parameter-dependent-paths,
        // §9), like a rejected request.
        EvaluationErrorKind::Host(Refusal::Rejected)
        | EvaluationErrorKind::Mismatch { .. }
        | EvaluationErrorKind::PathCallArgumentCount { .. }
        | EvaluationErrorKind::PathCallArgumentType { .. } => {
            let Some(rejection) = rejection else {
                return internal(rejected_without_reason(error));
            };
            for diagnostic in
                intrinsics::rejected_diagnostics(db, site_span(db, site), &error, rejection)
            {
                report(db, diagnostic);
            }
            EvaluationFailure::Failed
        }
        EvaluationErrorKind::Host(Refusal::Internal(_)) | EvaluationErrorKind::Internal(_) => {
            internal(error)
        }
    }
}

/// The internal error of a run whose intrinsic request the host rejected
/// without recording why, with the interpreter's `error`.
///
/// The host records the reason of every request it rejects
/// ([`SemaHost::rejection`]); a rejection without one is a compiler bug.
fn rejected_without_reason(error: EvaluationError) -> EvaluationError {
    EvaluationError {
        kind: EvaluationErrorKind::Host(Refusal::Internal(
            "the host rejected an intrinsic request without recording why".to_owned(),
        )),
        stack: error.stack,
    }
}

/// The results that a unit or a field's fixing read, as its dependency
/// record holds them, that are still valid as read (decision
/// 0027-dependency-tracking-and-invalidation, §9): those of the current
/// evaluation state and those it read for a created type or for none in
/// the state of that type or of the program.
pub(crate) struct ReadResults {
    /// The functions whose BIR it read, each with the created type for
    /// which it read it, if any, in no particular order.
    pub(crate) functions: Vec<(FunctionId, Option<TypeHandle>)>,
    /// The type positions of the header sites whose results it read, in no
    /// particular order.
    pub(crate) header_sites: Vec<TypeExprId>,
    /// The diagnostics of failed evaluations of these results and those
    /// reported in it, `own`, in the order they were found.
    pub(crate) diagnostics: Vec<Diagnostic>,
}

/// The results that `record` read and the diagnostics `own` reported
/// outside of them (see [`ReadResults`]). A diagnostic of a read for
/// another created type gets the note of
/// [`Database::with_instance_note`].
pub(crate) fn read_results(db: &Database, record: &Record, own: &[Reported]) -> ReadResults {
    let state = db.evaluation_state();
    let mut results = ReadResults {
        functions: Vec::new(),
        header_sites: Vec::new(),
        diagnostics: Vec::new(),
    };
    let mut found: Vec<Reported> = own.to_vec();
    for &read in record.reads() {
        let instance = match read {
            Read::Site(_, instance, _) | Read::Bir(_, instance, _) => instance,
        };
        // A read for another created type, or for none, is in the analysis
        // of that type or of the program: the body of a static function of
        // a created type is checked and evaluated only there (decision
        // 0022-factories-and-identity, §6; #529).
        let diagnostics = if instance == state.instance {
            state.read_diagnostics(read)
        } else {
            db.with_instance(instance, || db.evaluation_state().read_diagnostics(read))
        };
        let Some(diagnostics) = diagnostics else {
            continue;
        };
        match instance {
            Some(handle) if instance != state.instance => {
                found.extend(diagnostics.iter().map(|reported| Reported {
                    sequence: reported.sequence,
                    diagnostic: db.with_instance_note(
                        handle,
                        db.instance_function_at(handle, &reported.diagnostic),
                        reported.diagnostic.clone(),
                    ),
                }));
            }
            _ => found.extend(diagnostics.iter().cloned()),
        }
        match read {
            Read::Bir(function, ..) => results.functions.push((function, instance)),
            Read::Site(EvaluationSite::Type(type_expr), ..) => {
                results.header_sites.push(type_expr);
            }
            Read::Site(..) => {}
        }
    }
    found.sort_by_key(|reported| reported.sequence);
    found.dedup_by_key(|reported| reported.sequence);
    results.diagnostics = found
        .into_iter()
        .map(|reported| reported.diagnostic)
        .collect();
    results
}

/// Reports the cycles that start at the finished entry `id`.
fn finish(db: &Database, id: ActivityId) {
    let state = db.evaluation_state();
    for cycle in state.take_started_by(id) {
        state.tie_to_cycle(cycle.mark);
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

/// Appends the transfers in the runtime expression `root` to `sites`, in
/// source order, and the left side of each called path in a runtime
/// context that contains a call (decision 0020-classes-and-type-values,
/// §7, rule 3).
///
/// A pre-order walk visits the transfers and paths in source order. The
/// operand of a transfer is a compile-time context, so it contains no
/// further transfers and is skipped; the walk does not enter the left side
/// of a path.
fn transfers(db: &Database, root: ExprId, sites: &mut Vec<EvaluationSite>) {
    let ast = db.program_now();
    let mut walk = ExprWalk::new(ast, root);
    while let Some(event) = walk.next() {
        let WalkEvent::Enter(expr) = event else {
            continue;
        };
        match ast.expr(expr) {
            Some(Expr::Comptime { .. }) => {
                if db.body_scopes().context(expr) == Some(Context::Runtime) {
                    sites.push(EvaluationSite::Transfer(expr));
                }
                walk.skip_children();
            }
            Some(Expr::Path { left, .. }) => {
                if db.body_scopes().context(expr) == Some(Context::Runtime)
                    && is_called(ast, expr)
                    && site_expr(ast, *left).is_some()
                {
                    sites.push(EvaluationSite::Type(*left));
                }
            }
            Some(
                Expr::Call { .. }
                | Expr::Unsafe { .. }
                | Expr::IntLiteral(_)
                | Expr::Name(_)
                | Expr::Unit
                | Expr::TokenSequence(_)
                | Expr::Class(_)
                | Expr::Group { .. }
                | Expr::Operator { .. }
                | Expr::Error,
            )
            | None => {}
        }
    }
}

/// Whether `site` has errors of its own that are already reported: it has
/// the error type (for example a transfer of a function, or a call of a
/// function whose signature has errors), a type position's value is not a
/// type, or the site owns an error ([`span_owns_error`]) of the check of the
/// root expression that contains it, of the check of its type position, or
/// a syntax error.
fn site_has_own_errors(db: &Database, site: EvaluationSite) -> bool {
    let (expr, checks) = match site {
        EvaluationSite::Transfer(expr) => (Some(expr), None),
        EvaluationSite::Binding(stmt) => (db.program_now().stmt(stmt).map(Stmt::expr), None),
        EvaluationSite::Type(type_expr) => (
            site_expr(db.program_now(), type_expr),
            Some(db.type_position_checks(type_expr)),
        ),
    };
    let ty = expr.and_then(|expr| db.type_of_now(expr));
    ty.as_ref().is_none_or(Type::is_error)
        || (matches!(site, EvaluationSite::Type(_)) && ty != Some(Type::Type))
        || site_owns_error(db, site, checks)
}

/// Whether `site` owns an error ([`span_owns_error`]) of the check of the
/// root expression that contains it, of `checks` (the check of its type
/// position) if given, or a syntax error: an error that is reported, unlike
/// the error type of a call whose callee's header site is in progress.
fn site_owns_error(db: &Database, site: EvaluationSite, checks: Option<Rc<[Diagnostic]>>) -> bool {
    let Some(span) = own_span(db, site) else {
        return false;
    };
    let checks = checks.unwrap_or_else(|| {
        site_root(db, site).map_or_else(|| Rc::from([]), |root| db.root_check_diagnostics(root))
    });
    checks
        .iter()
        .chain(db.syntax_diagnostics().iter())
        .any(|diagnostic| span_owns_error(span, diagnostic))
}

/// The source span of `site` itself: the whole `comptime` expression of a
/// transfer, the whole `comptime let` statement of a binding, or the type
/// position of a type site.
fn own_span(db: &Database, site: EvaluationSite) -> Option<Span> {
    match site {
        EvaluationSite::Transfer(expr) => node_span(db, expr.into()),
        EvaluationSite::Binding(stmt) => node_span(db, stmt.into()),
        EvaluationSite::Type(type_expr) => node_span(db, type_expr.into()),
    }
}

/// The source span that labels `site` in diagnostics: its own span (see
/// [`own_span`]), or for a left side of a path that is evaluated as part of
/// another evaluation, the span of that evaluation (owner preference 2 on
/// #333): its site, or the `comptime` keyword of a block.
fn site_span(db: &Database, site: EvaluationSite) -> Option<Span> {
    match anchor_of(db, site) {
        Some(Anchor::Site(anchor)) => own_span(db, anchor),
        Some(Anchor::Block(block)) => block_keyword_span(db, block),
        None => own_span(db, site),
    }
}

/// The evaluation that `site` is evaluated as part of, if it is a left side
/// of a path without a unit of its own.
fn anchor_of(db: &Database, site: EvaluationSite) -> Option<Anchor> {
    match site {
        EvaluationSite::Type(type_expr) => db.sites().anchor(type_expr),
        EvaluationSite::Transfer(_) | EvaluationSite::Binding(_) => None,
    }
}

/// The name of the unit of `site`: `comptime@L:C` for a site of a body and
/// `type@L:C` for a type site, with the one-based line and column of the
/// site's start (decision record 0010-interpreter-and-host-interface, §5;
/// decision 0020-classes-and-type-values, §7). A left side of a path that
/// is evaluated as part of another evaluation has the name of that
/// evaluation (owner preference 2 on #333).
///
/// The name is a marker that is printed when the diagnostics or units are
/// reported (see [`crate::instance`]): a unit in a copy of injected code
/// whose name collides with that of another copy gets `#n` (decision
/// 0022-factories-and-identity, §9), and a unit in the body of a static
/// function of a created type is prefixed with the type,
/// `class@L:C#n::comptime@L:C`.
fn unit_name(db: &Database, site: EvaluationSite) -> String {
    match anchor_of(db, site) {
        Some(Anchor::Site(anchor)) => return unit_name(db, anchor),
        Some(Anchor::Block(block)) => return crate::construct::block_name(db, block),
        None => {}
    }
    db.markers()
        .marker(Printed::Unit(site, db.site_instance(site)))
}

/// The name of the unit of `site` as it is printed now (see
/// [`unit_name`]), without the prefix of a created type: `comptime@L:C` or
/// `type@L:C`, with `#n` if the units of several copies of injected code
/// have the name, numbered in the order of the injections; qualified in a
/// project by the module of the file that holds the position, `a::type@3:8`
/// (decision 0025-modules-imports-and-the-scheduler, §10).
pub(crate) fn printed_unit_name(db: &Database, site: EvaluationSite) -> String {
    let file = own_span(db, site).map(Span::file);
    db.qualified_in_file(file, local_unit_name(db, site))
}

/// The name of the unit of a field's type position, `type@L:C`, qualified
/// in a project (see [`unit_name`]); `type@?:?` for a field that has none.
pub(crate) fn field_unit_name(db: &Database, field: FieldId) -> String {
    db.program_now().field(field).map_or_else(
        || "type@?:?".to_owned(),
        |field| unit_name(db, EvaluationSite::Type(field.ty())),
    )
}

/// The name of the unit of `site` as it is printed now, without a
/// qualification (see [`printed_unit_name`]): its counter `#n` counts the
/// units at the same position of the same file, so per module and
/// position.
pub(crate) fn local_unit_name(db: &Database, site: EvaluationSite) -> String {
    let base = base_unit_name(db, site);
    let file = own_span(db, site).map(Span::file);
    let mut colliding: Vec<EvaluationSite> = db
        .sites()
        .named()
        .into_iter()
        .filter(|&other| {
            own_span(db, other).map(Span::file) == file && base_unit_name(db, other) == base
        })
        .collect();
    if colliding.len() < 2 {
        return base;
    }
    colliding.sort_by_key(|&other| site_index(other));
    match colliding.iter().position(|&other| other == site) {
        Some(index) => format!("{base}#{}", index.saturating_add(1)),
        None => base,
    }
}

/// The name of the unit of `site` without a number: `comptime@L:C` or
/// `type@L:C` at the start of the site.
fn base_unit_name(db: &Database, site: EvaluationSite) -> String {
    let start = own_span(db, site).and_then(|span| {
        db.line_index(span.file())?
            .line_col(span.range().start())
            .ok()
    });
    match site {
        EvaluationSite::Transfer(_) | EvaluationSite::Binding(_) => comptime_name(start),
        EvaluationSite::Type(_) => start.map_or_else(
            || "type@?:?".to_owned(),
            |line_col| format!("type@{line_col}"),
        ),
    }
}

/// The arena index of the node of `site`, which orders copies of injected
/// code by their injection.
const fn site_index(site: EvaluationSite) -> u32 {
    match site {
        EvaluationSite::Transfer(expr) => expr.index(),
        EvaluationSite::Binding(stmt) => stmt.index(),
        EvaluationSite::Type(type_expr) => type_expr.index(),
    }
}

/// The BIR function ID of `function`: that of the static function of the
/// created type for which it is analyzed now, if it is one (see
/// [`Database::instance_of`]).
fn func_id(db: &Database, function: FunctionId) -> Option<FuncId> {
    if let Some(handle) = db.instance_of(function) {
        return db.created_func_id(function, handle);
    }
    db.program_table()
        .as_ref()
        .ok()
        .and_then(|table| table.func_id(function).ok())
}

/// The BIR function ID of the build of `function` for the created type
/// `instance`, if any.
fn build_id(db: &Database, function: FunctionId, instance: Option<TypeHandle>) -> Option<FuncId> {
    instance.map_or_else(
        || func_id(db, function),
        |handle| db.created_func_id(function, handle),
    )
}

/// The name of the BIR function `id` for a diagnostic: the name of the
/// function or extern function, qualified for a static function
/// (`P::Make`), or the ID if it has none.
fn function_name(db: &Database, id: FuncId) -> String {
    if let Some((function, handle)) = db.created_function(id) {
        return db
            .created_function_name(function, handle)
            .unwrap_or_else(|| id.to_string());
    }
    let name = match db.declaration_of_now(id) {
        Some(DeclId::Function(function)) => db.function_name_now(function),
        Some(decl) => db
            .program_now()
            .decl_name(decl)
            .map(|name| name.text().to_owned()),
        None => None,
    };
    name.unwrap_or_else(|| id.to_string())
}

/// The name of the function `function` of the input, qualified for a
/// static function, if it has one.
fn ast_function_name(db: &Database, function: FunctionId) -> Option<String> {
    db.function_name_now(function)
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
    budget_diagnostic_at(db, site_span(db, site), error, code, help)
}

/// The diagnostic `E0042` or `E0043` (with `code` and `help`) for an
/// evaluation or a block's run at `span` that failed with `error` (see
/// [`budget_diagnostic`]).
fn budget_diagnostic_at(
    db: &Database,
    span: Option<Span>,
    error: &EvaluationError,
    code: &str,
    help: &str,
) -> Diagnostic {
    let diagnostic = with_primary(
        Diagnostic::error(error.kind.to_string()).with_code(code),
        span,
        "evaluated at compile time here",
    );
    with_frame_labels(db, diagnostic, &error.stack).with_help(help)
}

/// The diagnostic `E0050` for an evaluation or a block's run at `site` that
/// failed with `error` because it called the extern function `function`
/// (decision 0017-first-output-slice, §7, §11).
///
/// The primary label is on the refused call, the innermost entry of the
/// error's stack; the frames that contain it follow as call-stack labels
/// "in `f`, called here", innermost first, and the site is labeled
/// "evaluated at compile time here". If the call has no span, the site is
/// the primary label.
fn extern_call_diagnostic(
    db: &Database,
    site: Option<Span>,
    error: &EvaluationError,
    function: FuncId,
) -> Diagnostic {
    let diagnostic = Diagnostic::error(format!(
        "`{}` can't be called at compile time",
        function_name(db, function)
    ))
    .with_code(EXTERN_CALL);
    // The innermost entry of the stack is the refused call (decision record
    // 0010-interpreter-and-host-interface, §8).
    let (call, frames) = error
        .stack
        .split_first()
        .map_or((None, &[][..]), |(call, frames)| (call.call_span, frames));
    let mut diagnostic = match call {
        Some(call) => diagnostic.with_primary_label_message(call, "called at compile time here"),
        None => with_primary(diagnostic, site, "evaluated at compile time here"),
    };
    diagnostic = with_frame_labels(db, diagnostic, frames);
    if let (Some(_), Some(site)) = (call, site) {
        diagnostic = diagnostic.with_secondary_label(site, "evaluated at compile time here");
    }
    diagnostic
        .with_note(
            "extern functions run only in the native program; \
             the compile-time interpreter cannot call C functions",
        )
        .with_help("call it only from code that runs at runtime")
}

/// `diagnostic` with one secondary label per frame of the error's stack
/// `stack` on the call that created it, innermost first: "in `f`, called
/// here" (decision record 0010-interpreter-and-host-interface, §8).
/// Consecutive frames with the same function and call site collapse into
/// one label ("in `f`, called here (1023 times)"). At most
/// [`MAX_FRAME_LABELS`] labels are shown, and a note counts the frames of
/// the others. The entry frame and a failing intrinsic call, which have no
/// function, get no label.
pub(crate) fn with_frame_labels(
    db: &Database,
    mut diagnostic: Diagnostic,
    stack: &[FrameInfo],
) -> Diagnostic {
    let frames = collapse(stack);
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
    diagnostic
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
/// that requested the body or, for a header site, the signature (``needs the
/// signature of `f` ``), and the last one closes the cycle. A note names the
/// chain, a header site by its unit `type@L:C`.
fn cycle_diagnostic(db: &Database, mut segments: Vec<Segment>) -> Option<Diagnostic> {
    /// A step of the chain: a call that needs a function's checked body, or
    /// a request for a signature.
    enum CycleStep {
        /// A call in a frame of an evaluation.
        Call(FrameInfo),
        /// A call that needs a signature.
        Signature(Step),
    }
    let first = segments
        .iter()
        .enumerate()
        .min_by_key(|(_, segment)| source_order(db, segment.site))
        .map(|(index, _)| index)?;
    segments.rotate_left(first);
    let start = segments.first()?;
    // Each evaluation's request precedes its calls; the start's request
    // closes the cycle.
    let mut steps: Vec<CycleStep> = Vec::new();
    for (index, segment) in segments.iter().enumerate() {
        if index > 0 {
            steps.extend(segment.via.map(CycleStep::Signature));
        }
        steps.extend(segment.calls.iter().copied().map(CycleStep::Call));
    }
    steps.extend(start.via.map(CycleStep::Signature));
    let mut chain = vec![site_function_name(db, start.site)];
    let mut labels = Vec::new();
    for (index, step) in steps.iter().enumerate() {
        let last = index.saturating_add(1) == steps.len();
        match step {
            CycleStep::Call(frame) => {
                let name = frame
                    .function
                    .map_or_else(|| "?".to_owned(), |id| function_name(db, id));
                let text = if last {
                    format!("needs the checked body of `{name}`, which is still being checked")
                } else {
                    format!("needs the checked body of `{name}`")
                };
                labels.push((frame.call_span, text));
                chain.push(name);
            }
            CycleStep::Signature(step) => {
                // A static function is named qualified (#333).
                let name = match step.callable {
                    Callable::Function(function) => ast_function_name(db, function),
                    Callable::Created(function, handle) => {
                        db.created_function_name(function, handle)
                    }
                    Callable::Extern(_) => {
                        callable_name(db, step.callable).map(|name| name.text().to_owned())
                    }
                }
                .unwrap_or_else(|| "?".to_owned());
                labels.push((step.call, format!("needs the signature of `{name}`")));
                chain.push(unit_name(db, step.site));
            }
        }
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

/// The diagnostic `E0044` for the evaluation of `site` that would be nested
/// more deeply than the nesting limit allows (see [nesting](self#nesting)),
/// because the host served it the function `served` whose height is at
/// least the limit, or, with `None`, because the limit is zero.
///
/// The note names the function containing each evaluation of the longest
/// chain, starting with `site`.
fn too_deep_diagnostic(db: &Database, site: EvaluationSite, served: Option<Deep>) -> Diagnostic {
    let note = too_deep_note(db, site_function_name(db, site), served);
    nesting_diagnostic(db, site, note)
}

/// The note of `E0044` for an evaluation or a block's run named `first` that
/// the host served the function `served` whose height is at least the
/// nesting limit (see [`too_deep_diagnostic`]): the chain from `first`
/// along the deepest evaluations, and its levels.
fn too_deep_note(db: &Database, first: String, served: Option<Deep>) -> String {
    too_deep_note_after(db, vec![first], 1, served)
}

/// The note of `E0044` for a chain that starts with the names `names` of
/// `levels_so_far` levels, the last of which the host served the function
/// `served` (see [`too_deep_note`]); the names of a compile-time block in a
/// nested construction start with those of the units and evaluations below
/// it (see [`stack_chain`]).
fn too_deep_note_after(
    db: &Database,
    mut names: Vec<String>,
    levels_so_far: u32,
    served: Option<Deep>,
) -> String {
    let state = db.evaluation_state();
    let height = |deep: Deep| match deep {
        Deep::Function(function) => state.bir_memo(function).map(|memo| memo.height),
        Deep::Memo(id) => db.memos().height(id).map(|(height, _)| height),
    };
    let depth = served
        .and_then(height)
        .map_or(levels_so_far, |height| height.saturating_add(levels_so_far));
    let mut counted = levels_so_far;
    let mut next = served;
    // The heights decrease along the chain, so it has `depth` evaluations;
    // the bound only guards against an inconsistent memo.
    while let Some(deep) = next
        && counted < depth
    {
        counted = counted.saturating_add(1);
        match deep {
            Deep::Function(function) => {
                let Some(deepest) = state.bir_memo(function).and_then(|memo| memo.deepest) else {
                    break;
                };
                names.push(site_function_name(db, deepest));
                next = state.site_memo(deepest).and_then(|memo| memo.deepest);
            }
            Deep::Memo(id) => {
                names.push(crate::memo::factory_name(db, id));
                next = db.memos().height(id).and_then(|(_, deepest)| deepest);
            }
        }
    }
    let chain = chain_note(&names, false);
    format!("nesting: {chain} ({})", levels(depth))
}

/// The levels of nesting on the active stack from the outermost up to and
/// including the entry `upto`, as the chain of `E0044` names them (decision
/// 0025-modules-imports-and-the-scheduler, §14): each block's run or check
/// by its unit name, each evaluation by its function, each miss by its
/// factory, and before the first unit of a nested construction the module
/// constructed, `module b`, which is no level. Also returns the number of
/// levels and the number of evaluations and misses among them.
fn stack_chain(db: &Database, upto: ActivityId) -> (Vec<String>, u32, usize) {
    let entries: Vec<Active> = db.evaluation_state().stack.active.borrow().clone();
    let ast = db.program_now();
    let mut names = Vec::new();
    let mut depth: u32 = 0;
    let mut evaluations = 0;
    let mut module: Option<ModuleId> = None;
    for active in entries {
        let unit_module = match active.activity {
            Activity::Run(origin) | Activity::Check(origin) => {
                crate::construct::run_module(ast, origin)
            }
            Activity::Fix(field) => ast.module_of(field),
            Activity::Build(..)
            | Activity::Evaluate(..)
            | Activity::Memo(_)
            | Activity::Expand(_) => None,
        };
        if let Some(unit_module) = unit_module {
            if module.is_some_and(|known| known != unit_module) {
                let path = ast
                    .module_path(unit_module)
                    .map_or_else(|| "?".to_owned(), ToString::to_string);
                names.push(format!("module {path}"));
            }
            module = Some(unit_module);
        }
        let name = match active.activity {
            Activity::Run(origin) | Activity::Check(origin) => Some(run_name(db, origin)),
            Activity::Evaluate(site, _) => {
                evaluations += 1;
                Some(site_function_name(db, site))
            }
            Activity::Memo(id) => {
                evaluations += 1;
                Some(crate::memo::factory_name(db, id))
            }
            Activity::Expand(use_) => {
                evaluations += 1;
                Some(crate::expansion::unit_name(db, use_))
            }
            Activity::Build(..) | Activity::Fix(_) => None,
        };
        if let Some(name) = name {
            names.push(name);
            depth = depth.saturating_add(1);
        }
        if active.id == upto {
            break;
        }
    }
    (names, depth, evaluations)
}

/// `count` levels in the texts of `E0044`, singular for one: `1 level`,
/// `64 levels`.
fn levels(count: u32) -> String {
    if count == 1 {
        "1 level".to_owned()
    } else {
        format!("{count} levels")
    }
}

/// The diagnostic `E0044` on `site` with the note `note`.
fn nesting_diagnostic(db: &Database, site: EvaluationSite, note: String) -> Diagnostic {
    nesting_diagnostic_at(db, site_span(db, site), note)
}

/// The diagnostic `E0044` with the primary label at `span` and the note
/// `note`.
///
/// It depends on the nesting of the run's context, so the computation that
/// finds it is context-dependent (decision
/// 0027-dependency-tracking-and-invalidation, §6).
fn nesting_diagnostic_at(db: &Database, span: Option<Span>, note: String) -> Diagnostic {
    db.tracker().mark_context();
    let limit = db.execution_policy().max_evaluation_nesting;
    with_primary(
        Diagnostic::error(format!(
            "compile-time evaluation is nested more than {} deep",
            levels(limit)
        ))
        .with_code(NESTING_EXCEEDED),
        span,
        "evaluated at compile time here",
    )
    .with_note(note)
    .with_help("a function evaluated at compile time evaluates further compile-time code")
}

/// The name of the function whose body contains `site`, or `?`; for a
/// header site, the name of its unit (`type@L:C`).
fn site_function_name(db: &Database, site: EvaluationSite) -> String {
    if let EvaluationSite::Type(_) = site {
        return unit_name(db, site);
    }
    db.sites()
        .function(site)
        .and_then(|function| ast_function_name(db, function))
        .unwrap_or_else(|| "?".to_owned())
}

/// The compiler host of the evaluations of a database (decision record
/// 0010-interpreter-and-host-interface, §4): serves the checked BIR of each
/// function, building it on demand, and detects cycles.
///
/// A host serves one run. It refuses a request with [`HostError::Canceled`]
/// when the BIR build it started was canceled, and with
/// [`HostError::Abandoned`] when the build deferred an evaluation (both
/// recorded in [`stop`](Self::stop)) or when the function's height reaches
/// the nesting limit ([`too_deep`](Self::too_deep)). Either stops the run.
struct SemaHost<'db> {
    /// The database whose functions are served.
    db: &'db Database,
    /// The nesting limit of the evaluation, or `None` for a run of
    /// [`interpret`], which is not an evaluation.
    limit: Option<u32>,
    /// The served function with the largest height.
    served: Cell<Served>,
    /// Why a BIR build that the host started stopped without a result.
    stop: RefCell<Option<Stop>>,
    /// The served function or memo entry whose height reaches the nesting
    /// limit.
    too_deep: Cell<Option<Deep>>,
    /// Whether the run failed through a failure that a memo entry does not
    /// cache (decision 0022-factories-and-identity, §8): a nested miss
    /// failed through the nesting limit, or its failure was not cached for
    /// that reason. A miss whose run fails with this flag records nothing
    /// either.
    uncached: Cell<bool>,
    /// Why the host rejected an intrinsic request with
    /// [`Refusal::Rejected`], for the diagnostic of the failed run.
    rejection: RefCell<Option<Rejection>>,
    /// The run of a compile-time block or a hook that the host serves, or
    /// `None` for an evaluation or a run of [`interpret`]; only these runs
    /// can inject (decision 0014-transactions-and-compile-time-blocks, §8;
    /// decision 0026-initialization-hooks-and-edit-ownership, §8).
    run: Option<Origin>,
    /// The creations of anonymous types by the run, with their owner
    /// (decision 0022-factories-and-identity, §7).
    creation: crate::created::Run,
    /// The lookups of static functions served to the run, for the labels of
    /// a per-call failure (decision 0029-parameter-dependent-paths, §9).
    lookups: crate::dependent::Lookups,
    /// Whether the host serves a transformer run, which is granted no
    /// capability, whatever the execution policy grants (decision 0034,
    /// §5).
    transformer: bool,
}

impl<'db> SemaHost<'db> {
    /// Fixes the type of the field `field` for a request of the run; a
    /// fixing that stops is recorded in [`stop`](Self::stop).
    fn fix(&self, field: FieldId) -> Result<Type, HostError> {
        fields::fix(self.db, field).map_err(|stop| {
            let error = fields::stop_error(&stop);
            self.stop.replace(Some(stop));
            error
        })
    }

    /// A host for one run with the nesting limit `limit` that serves the
    /// functions of `db`.
    fn new(db: &'db Database, limit: Option<u32>) -> Self {
        Self {
            db,
            limit,
            served: Cell::default(),
            stop: RefCell::default(),
            too_deep: Cell::default(),
            uncached: Cell::default(),
            rejection: RefCell::default(),
            run: None,
            creation: crate::created::Run::new(None),
            lookups: crate::dependent::Lookups::default(),
            transformer: false,
        }
    }

    /// Records the diagnostic of the program error `error` of a check or a
    /// path call as the reason of the failed run, which is reported like a
    /// rejected request (decision 0029-parameter-dependent-paths, §9); any
    /// other error is left as it is.
    fn note_program_error(&self, error: &EvaluationError) {
        if let Some(failure) = crate::dependent::program_error(self.db, error, &self.lookups) {
            self.rejection
                .replace(Some(Rejection::PerCall(Box::new(failure))));
        }
    }

    /// Abandons the creations of the run that have not ended: the run
    /// failed or stopped (decision 0022-factories-and-identity, §3).
    fn finish_creations(&self) {
        self.db.creations().abandon(&self.creation);
    }

    /// The host error of the refused intrinsic request `failure`; the reason
    /// of a [`Refusal::Rejected`] is recorded for the diagnostic.
    fn refuse(&self, (refusal, rejection): IntrinsicFailure) -> HostError {
        if let Some(rejection) = rejection {
            self.rejection.replace(Some(rejection));
        }
        refusal.into()
    }

    /// Serves the checked BIR `memo` of `function`, unless its height
    /// reaches the nesting limit.
    fn serve(&self, function: FunctionId, memo: &BirMemo) -> Result<(), HostError> {
        self.serve_deep(Deep::Function(function), memo.height)
    }

    /// Serves the function or memo entry `deep` with the nesting height
    /// `height`, unless the height reaches the nesting limit.
    fn serve_deep(&self, deep: Deep, height: u32) -> Result<(), HostError> {
        if self.limit.is_some_and(|limit| height >= limit) {
            self.too_deep.set(Some(deep));
            return Err(HostError::Abandoned);
        }
        if height > self.served.get().height {
            self.served.set(Served {
                height,
                deep: Some(deep),
            });
        }
        Ok(())
    }

    /// The host error of the stop `stop` of an operation that the host
    /// started, which is recorded in [`stop`](Self::stop).
    fn stopped(&self, stop: Stop) -> HostError {
        let error = match stop {
            Stop::Canceled => HostError::Canceled,
            Stop::Deferred(_) => HostError::Abandoned,
        };
        self.stop.replace(Some(stop));
        error
    }

    /// Requests the class `ty`, if it is a declared class, for reflection
    /// on it (see [requests](self#requests-into-other-modules)); a failed
    /// request is refused as one into code with errors.
    fn request_class(&self, ty: TypeHandle, call: Option<Span>) -> Result<(), HostError> {
        let Some(Type::Class(class)) = self.db.type_for_handle(ty) else {
            return Ok(());
        };
        match request_module_of(self.db, class.into(), call) {
            Ok(true) => Ok(()),
            Ok(false) => Err(Refusal::HasErrors.into()),
            Err(stop) => Err(self.stopped(stop)),
        }
    }

    /// Serves the checked BIR of the function `id` (see
    /// [`Host::function`]).
    fn serve_function(&self, id: FuncId) -> Result<Rc<Function>, HostError> {
        if let Err(error) = self.db.program_table() {
            return Err(Refusal::Internal(error.to_string()).into());
        }
        let (function, instance) = match self.db.callable_of_now(id) {
            Some(Callable::Function(function)) => (function, None),
            // The static function of a created type is built for the type
            // (decision 0022-factories-and-identity, §6).
            Some(Callable::Created(function, handle)) => (function, Some(handle)),
            // An extern function has no BIR and runs only in the native
            // program (decision 0017-first-output-slice, §7, `E0050`).
            Some(Callable::Extern(_)) => return Err(Refusal::Extern(id).into()),
            None => {
                return Err(Refusal::Internal(format!("the program has no function {id}")).into());
            }
        };
        self.db.record_compile_time_call(id);
        let state = self.db.evaluation_state();
        if let Some(index) = state.position(Activity::Build(function, instance)) {
            let chain = state.close_cycle(self.db, index, Closing::Function(Some(id)));
            return Err(Refusal::Cycle { chain }.into());
        }
        let result = match self.db.with_instance(instance, || build(self.db, function)) {
            Ok((memo, cycle)) => match &memo.result {
                CheckedFunctionBir::Built(built) => {
                    self.serve(function, &memo).map(|()| Rc::clone(built))
                }
                CheckedFunctionBir::HasErrors => Err(cycle
                    .map_or(Refusal::HasErrors, |chain| Refusal::Cycle { chain })
                    .into()),
                CheckedFunctionBir::InternalError(error) => {
                    Err(Refusal::Internal(error.to_string()).into())
                }
            },
            Err(stop) => Err(self.stopped(stop)),
        };
        #[cfg(test)]
        state.reach(self.db, CancelPoint::Host(function));
        #[cfg(any(test, feature = "test-hooks"))]
        self.db.reach_evaluation_hook();
        result
    }
}

impl Host for SemaHost<'_> {
    fn function(&self, id: FuncId) -> Result<Rc<Function>, HostError> {
        self.serve_function(id)
    }

    /// Serves `read_env` through the capability gate (see
    /// [`intrinsics::read_env`]) and records why it rejects a request.
    fn read_env(&self, name: TokenSequenceHandle) -> Result<i32, HostError> {
        intrinsics::read_env(self.db, name, self.transformer)
            .map_err(|failure| self.refuse(failure))
    }

    /// Serves `inject` for the run of the block or hook that the host
    /// serves (see [`inject::inject`]) and records why it rejects a
    /// request; then fixes the types of the inserted fields in member order
    /// (decision 0021-reflection, §11, §13).
    fn inject(&self, tokens: TokenSequenceHandle, call: Option<Span>) -> Result<(), HostError> {
        let inserted = inject::inject(self.db, self.run, tokens, call)
            .map_err(|failure| self.refuse(failure))?;
        for field in inserted {
            self.fix(field)?;
        }
        Ok(())
    }

    /// Serves a registration in the run of a module-level block (see
    /// [`crate::hooks::register`]) and records why it rejects one.
    fn on_class_complete(&self, handler: FuncId, call: Option<Span>) -> Result<(), HostError> {
        crate::hooks::register(self.db, self.run, handler, call)
            .map_err(|failure| self.refuse(failure))
    }

    /// Serves `field_count` (see [`fields::field_count`]); a created type
    /// has the fields appended so far while it is created (decision
    /// 0022-factories-and-identity, §3). A declared class of another module
    /// is requested at `call` first.
    fn field_count(&self, ty: TypeHandle, call: Option<Span>) -> Result<i32, HostError> {
        if let Some(created) = self.db.creations().get(ty) {
            return i32::try_from(created.visible().fields.len())
                .map_err(|_| Refusal::Internal("too many fields for an `I32`".to_owned()).into());
        }
        self.request_class(ty, call)?;
        fields::field_count(self.db, ty)
    }

    /// Serves `FieldType`: the fixed type of the field, fixed now if it is
    /// not yet (see [`fields`]); a field whose type has an error fails the
    /// run without a diagnostic of its own (decision 0021-reflection, §2).
    fn field_type(
        &self,
        ty: TypeHandle,
        index: i32,
        call: Option<Span>,
    ) -> Result<TypeHandle, HostError> {
        let ty = if let Some(found) = crate::created::field_at(self.db, ty, index) {
            found.map_err(|failure| self.refuse(failure))?.1
        } else {
            self.request_class(ty, call)?;
            let field =
                fields::field_at(self.db, ty, index).map_err(|failure| self.refuse(failure))?;
            self.fix(field)?
        };
        if ty.is_error() {
            return Err(Refusal::HasErrors.into());
        }
        self.db
            .type_handle(&ty)
            .ok_or_else(|| Refusal::Internal("the type table is full".to_owned()).into())
    }

    /// Serves `field_name` (see [`fields::field_name`]).
    fn field_name(
        &self,
        ty: TypeHandle,
        index: i32,
        call: Option<Span>,
    ) -> Result<TokenSequenceHandle, HostError> {
        let field = if let Some(found) = crate::created::field_at(self.db, ty, index) {
            found.map_err(|failure| self.refuse(failure))?.0
        } else {
            self.request_class(ty, call)?;
            fields::field_at(self.db, ty, index).map_err(|failure| self.refuse(failure))?
        };
        fields::field_name(self.db, field)
    }

    /// Serves a step of the creation of a type by an anonymous class
    /// expression (see [`crate::created`]) and records why it rejects a
    /// request.
    fn class(
        &self,
        literal: ClassLiteral,
        step: ClassStep,
        values: &[TypeHandle],
    ) -> Result<TypeHandle, HostError> {
        self.db
            .creations()
            .step(self.db, &self.creation, (literal, step), values)
            .map_err(|failure| self.refuse(failure))
    }

    /// Looks up the static function `name` of the type `ty` for a
    /// dependent path call (decision 0029-parameter-dependent-paths, §6–§8;
    /// see [`crate::dependent::look_up`]): a declared class of another
    /// module is requested at `call` first, so a cycle through the lookup
    /// fails the run like any request; a missing static function is
    /// rejected with `E0059`. The lookup is recorded for the labels of a
    /// later failure.
    fn static_function(
        &self,
        ty: TypeHandle,
        name: &str,
        name_span: Option<Span>,
        call: Option<Span>,
    ) -> Result<FuncId, HostError> {
        self.request_class(ty, call)?;
        self.lookups.record(name_span, ty);
        match crate::dependent::look_up(self.db, ty, name, name_span) {
            crate::dependent::Found::Function(id) => Ok(id),
            crate::dependent::Found::Missing(failure) => {
                Err(self.refuse((Refusal::Rejected, Some(Rejection::PerCall(failure)))))
            }
            crate::dependent::Found::Unknown => Err(Refusal::Internal(format!(
                "the type {ty} of a path call is unknown or failed"
            ))
            .into()),
        }
    }

    /// Creates the token sequence of an evaluation of a literal with
    /// splices (see [`splice::splice`]) and records why it rejects a
    /// request.
    fn splice(
        &self,
        literal: SpliceLiteral,
        values: &[Constant],
    ) -> Result<TokenSequenceHandle, HostError> {
        splice::splice(self.db, literal, values).map_err(|failure| self.refuse(failure))
    }

    /// Serves a call of the memoized factory `factory` with the arguments
    /// `args` (decision 0022-factories-and-identity, §8): logs the call,
    /// returns the recorded type of a hit, fails at once for a failed entry
    /// and rejects a re-entry with the same key; a miss runs the factory as
    /// a nested evaluation ([`miss`]).
    fn memoize(
        &self,
        factory: FuncId,
        args: &[Value],
        call: Option<Span>,
    ) -> Result<TypeHandle, HostError> {
        let db = self.db;
        let Some(function) = db.function_of_now(factory) else {
            return Err(Refusal::Internal(format!("the factory {factory} is unknown")).into());
        };
        // A factory of another module is a request into it.
        match request_module_of(db, function.into(), call) {
            Ok(true) => {}
            Ok(false) => return Err(Refusal::HasErrors.into()),
            Err(stop) => return Err(self.stopped(stop)),
        }
        let memos = db.memos();
        let id = memos
            .intern(MemoKey {
                factory: function,
                args: args.to_vec(),
            })
            .ok_or_else(|| {
                HostError::from(Refusal::Internal("the memo table is full".to_owned()))
            })?;
        if let Some((key, position)) = self.creation.next_memo_call() {
            memos.record_use(key, id, position, call);
        }
        match memos.state(id) {
            Some(EntryState::Complete { handle, height, .. }) => {
                self.serve_deep(Deep::Memo(id), height)?;
                Ok(handle)
            }
            Some(EntryState::Failed { .. }) => Err(Refusal::HasErrors.into()),
            Some(EntryState::Running { .. }) => Err(self.refuse((
                Refusal::Rejected,
                Some(Rejection::Reentry(Box::new(crate::memo::Reentry {
                    start: id,
                    calls: vec![(id, call)],
                    stack: None,
                }))),
            ))),
            None => {
                let missed = miss(db, id, call).map_err(|stop| self.stopped(stop))?;
                if missed.uncached {
                    self.uncached.set(true);
                }
                let handle = missed.result.map_err(|failure| self.refuse(failure))?;
                let (height, _) = memos.height(id).unwrap_or((1, None));
                self.serve_deep(Deep::Memo(id), height)?;
                Ok(handle)
            }
        }
    }
}

/// The outcome of the miss of a memo entry.
struct Missed {
    /// The recorded type, or why the call fails: without a diagnostic of its
    /// own, or as a re-entry that continues to the outer miss.
    result: Result<TypeHandle, IntrinsicFailure>,
    /// Whether the failure is not cached (see [`SemaHost::uncached`]).
    uncached: bool,
}

impl Missed {
    /// A miss that failed with `result`, not cached if `uncached`.
    const fn failed(result: IntrinsicFailure, uncached: bool) -> Self {
        Self {
            result: Err(result),
            uncached,
        }
    }
}

/// Runs the miss of the memo entry `id`, called at `call` (decision
/// 0022-factories-and-identity, §8): the factory with the entry's
/// arguments, as a nested evaluation with its own budgets that owns its
/// creations, and records the result.
///
/// A miss that would start on a full active stack is deferred, so that the
/// deferral performs it from an empty stack; inside a block's run, the
/// deferral reaches the run, which fails with `E0044`. A failed miss
/// records a failed entry with the diagnostics of the failure, reported
/// without the evaluation's site label; the call fails without a
/// diagnostic. A failure through the nesting limit (`E0044` at the call)
/// and a stop record nothing.
///
/// # Errors
///
/// Returns [`Stop::Canceled`] if the flag is set, [`Stop::Deferred`] if the
/// active stack is full, or the stop of the run.
fn miss(db: &Database, id: MemoId, call: Option<Span>) -> Result<Missed, Stop> {
    let failed = Missed::failed;
    if db.execution_policy().cancellation.is_canceled() {
        return Err(Stop::Canceled);
    }
    let state = db.evaluation_state();
    let memos = db.memos();
    let limit = db.execution_policy().max_evaluation_nesting;
    if limit == 0 {
        let note = format!(
            "nesting: {} ({})",
            crate::memo::factory_name(db, id),
            levels(1)
        );
        report(db, nesting_diagnostic_at(db, call, note));
        return Ok(failed((Refusal::HasErrors, None), true));
    }
    if u32::try_from(state.depth()).map_or(true, |depth| depth >= limit) {
        return Err(Stop::Deferred(Box::new(Deferral {
            work: Work::Memo(id, call),
            instance: None,
            window: state.evaluations(),
        })));
    }
    let Some(key) = memos.key(id) else {
        return Ok(failed(
            (
                Refusal::Internal(format!("the memo entry {} is unknown", id.index())),
                None,
            ),
            true,
        ));
    };
    let Some(factory) = func_id(db, key.factory) else {
        let description = format!("the factory of the memo entry {} has no ID", id.index());
        return Ok(failed((Refusal::Internal(description), None), true));
    };
    let unit = match bir::memo_unit(db, factory, &key.args) {
        Ok(unit) => Rc::new(unit),
        Err(BuildFailure::Internal(error)) => {
            return Ok(failed((Refusal::Internal(error.to_string()), None), true));
        }
        Err(BuildFailure::CalleeSignatureErrors | BuildFailure::MissingValue) => {
            memos.fail(id, Vec::new());
            return Ok(failed((Refusal::HasErrors, None), false));
        }
    };
    memos.start(id);
    let activity = state.push(Activity::Memo(id));
    let (result, uncached) =
        db.with_instance(None, || run_unit(db, unit, crate::created::Owner::Memo(id)));
    state.pop(activity);
    let error = match result {
        Ok((Value::Type(handle), served)) => {
            memos.complete(id, handle, served.height.saturating_add(1), served.deep);
            finish(db, activity);
            return Ok(Missed {
                result: Ok(handle),
                uncached: false,
            });
        }
        Ok((value, _)) => {
            memos.discard(id);
            let description = format!(
                "the factory returned `{}`, not a type",
                Constant::from(value)
            );
            return Ok(failed((Refusal::Internal(description), None), true));
        }
        Err(Run::Stop(stop)) => {
            memos.discard(id);
            state.abandon(activity);
            return Err(stop);
        }
        Err(Run::TooDeep(deep)) => {
            memos.discard(id);
            let note = too_deep_note(db, crate::memo::factory_name(db, id), Some(deep));
            report(db, nesting_diagnostic_at(db, call, note));
            finish(db, activity);
            return Ok(failed((Refusal::HasErrors, None), true));
        }
        Err(Run::Build(_)) => {
            memos.fail(id, Vec::new());
            return Ok(failed((Refusal::HasErrors, None), false));
        }
        Err(Run::Evaluate(error, rejection)) => (error, rejection),
    };
    finish(db, activity);
    if uncached {
        memos.discard(id);
        return Ok(failed((Refusal::HasErrors, None), true));
    }
    Ok(failed_miss(db, id, call, error))
}

/// Records the failure of the miss of the memo entry `id`, called at
/// `call`, whose run failed with `error` and `rejection`: the diagnostics
/// of a cached failure, nothing for a cycle or an internal error, which are
/// not cached, and for a re-entry its report at the entry that it
/// re-entered, or its continuation to the outer miss.
fn failed_miss(
    db: &Database,
    id: MemoId,
    call: Option<Span>,
    (error, rejection): (EvaluationError, Option<Rejection>),
) -> Missed {
    let failed = Missed::failed;
    let memos = db.memos();
    let diagnostics = match &error.kind {
        EvaluationErrorKind::Host(Refusal::HasErrors) => Vec::new(),
        // A cycle through the miss fails its members; the miss records
        // nothing and continues the cycle to its caller.
        EvaluationErrorKind::Host(Refusal::Cycle { chain }) => {
            memos.discard(id);
            return failed(
                (
                    Refusal::Cycle {
                        chain: chain.clone(),
                    },
                    None,
                ),
                true,
            );
        }
        EvaluationErrorKind::StepBudgetExhausted { .. } => vec![budget_diagnostic_at(
            db,
            None,
            &error,
            STEP_BUDGET_EXHAUSTED,
            "this may be endless recursion or a very long computation",
        )],
        EvaluationErrorKind::CallDepthExceeded { .. } => vec![budget_diagnostic_at(
            db,
            None,
            &error,
            CALL_DEPTH_EXCEEDED,
            "this may be endless recursion",
        )],
        EvaluationErrorKind::Host(Refusal::Denied(capability)) => {
            vec![intrinsics::denied_diagnostic(db, None, &error, capability)]
        }
        EvaluationErrorKind::Host(Refusal::Extern(function)) => {
            vec![extern_call_diagnostic(db, None, &error, *function)]
        }
        EvaluationErrorKind::ArithmeticOverflow { .. } => {
            vec![intrinsics::overflow_diagnostic(db, None, &error)]
        }
        // A failed check or path call is cached like any failure (decision
        // 0029-parameter-dependent-paths, §10).
        EvaluationErrorKind::Host(Refusal::Rejected)
        | EvaluationErrorKind::Mismatch { .. }
        | EvaluationErrorKind::PathCallArgumentCount { .. }
        | EvaluationErrorKind::PathCallArgumentType { .. } => match rejection {
            // A re-entry continues to the miss of the entry that it
            // re-entered, which reports it.
            Some(Rejection::Reentry(mut reentry)) => {
                reentry.record_stack(&error.stack);
                if reentry.start == id {
                    crate::memo::report_reentry(db, &reentry);
                    memos.fail(id, Vec::new());
                    return failed((Refusal::HasErrors, None), false);
                }
                memos.fail(id, Vec::new());
                reentry.calls.push((id, call));
                return failed(
                    (Refusal::Rejected, Some(Rejection::Reentry(reentry))),
                    false,
                );
            }
            Some(rejection) => intrinsics::rejected_diagnostics(db, None, &error, rejection),
            None => {
                memos.discard(id);
                let error = rejected_without_reason(error);
                return failed((Refusal::Internal(error.kind.to_string()), None), true);
            }
        },
        EvaluationErrorKind::Host(Refusal::Internal(_)) | EvaluationErrorKind::Internal(_) => {
            memos.discard(id);
            return failed((Refusal::Internal(error.kind.to_string()), None), true);
        }
    };
    memos.fail(id, diagnostics);
    failed((Refusal::HasErrors, None), false)
}

#[cfg(test)]
mod tests {
    use backseat_ast::lower;
    use backseat_base::SourceMap;
    use backseat_diagnostics::DiagnosticCode;

    use super::*;
    use crate::CheckedBir;
    use crate::tracking::Key;

    /// A database whose input is `text`.
    fn database(text: &str) -> Database {
        let mut sources = SourceMap::new();
        let file = sources.add("test.bs", text).unwrap();
        let parse = backseat_syntax::parse(file, text).unwrap();
        Database::new(text, lower(&parse).unwrap(), parse.diagnostics().clone())
    }

    /// The function named `name`.
    fn function(db: &Database, name: &str) -> FunctionId {
        match db.lookup_now(name) {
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
        db.cancel_at(CancelPoint::Evaluation(nested));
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
        db.cancel_at(CancelPoint::Host(function(&db, "one")));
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
    fn the_evaluation_hook_runs_inside_the_evaluation_before_the_next_step() {
        let mut db = database(NESTED);
        let [early, _transfer] = sites(&db, "main")[..] else {
            panic!("`main` should have two sites");
        };
        let calls = Rc::new(Cell::new(0_u32));
        let flag = db.execution_policy().cancellation.clone();
        let seen = Rc::clone(&calls);
        let revision = db.revision();
        // Like a test that pauses there and cancels: the hook sets the flag
        // when the host has served a function, so the interpreter stops
        // before its next step.
        db.set_evaluation_hook(move || {
            seen.set(seen.get() + 1);
            flag.cancel();
        });
        assert_eq!(db.function_bir(function(&db, "main")), Err(Canceled));
        assert_eq!(calls.get(), 1);
        assert!(!is_memoized(&db, early));
        // Setting the hook is not an input.
        assert_eq!(db.revision(), revision);
    }

    /// The factory of the examples of decision 0022, called through its memo
    /// table by `main`.
    const MEMOIZED: &str = "function Box(T: Type) ~> Type {\n    class {\n        value: T;\n    }\n}\n\
                            function main() ~> I32 {\n    comptime same_type(Memoize(Box)(I32), I32)\n}\n";

    #[test]
    fn a_canceled_miss_records_nothing() {
        // The flag is set when the host has served `Box` to the miss.
        let db = database(MEMOIZED);
        db.cancel_at(CancelPoint::Host(function(&db, "Box")));
        let main = function(&db, "main");
        assert_eq!(db.function_bir(main), Err(Canceled));
        assert_eq!(db.memos().complete_count(), 0);
        assert_eq!(db.memos().diagnostics(&db), Vec::new());

        // The next call misses again and records the type.
        reset(&db);
        assert!(matches!(
            db.function_bir(main),
            Ok(CheckedFunctionBir::Built(_))
        ));
        assert_eq!(db.memos().complete_count(), 1);
        assert_eq!(db.creations().count(), 1);
    }

    #[test]
    fn a_memoized_factory_runs_once_per_key_across_an_injection() {
        // The block's run misses; the injection discards the derived results, and the analysis
        // of the constructed program hits: `Box` created one type in all. With direct calls,
        // each analysis evaluates the class expression again (and reuses the logged type).
        let program = |call: &str| {
            format!(
                "function Box(T: Type) ~> Type {{\n    class {{\n        value: T;\n    }}\n}}\n\
                 function probe() ~> I32 {{\n    comptime same_type({call}, I32)\n}}\n\
                 comptime {{\n    probe();\n    \
                 inject(`{{ function marker() ~> I32 {{ 0 }} }}`);\n}}\n\
                 function main() ~> I32 {{\n    probe() \n}}\n"
            )
        };
        let db = database(&program("Memoize(Box)(I32)"));
        assert_eq!(db.diagnostics().unwrap(), []);
        assert_eq!(db.creations().count(), 1);
        assert_eq!(db.memos().complete_count(), 1);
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
        db.cancel_at(CancelPoint::Evaluation(nested));
        assert_eq!(db.interpret(main), Err(Canceled));
        assert!(!is_memoized(&db, nested));
        assert!(!is_built(&db, "outer"));
        assert!(is_built(&db, "main"));

        reset(&db);
        assert_eq!(db.interpret(main), Ok(Ok(Value::I32(42))));
    }

    /// Asserts that the evaluation units of `db` are listed once each, and
    /// only for sites whose result is memoized; returns their names.
    fn checked_unit_names(db: &Database) -> Vec<String> {
        let units = db.evaluation_units().unwrap();
        let names: Vec<String> = units.iter().map(|unit| unit.name().to_owned()).collect();
        let mut unique = names.clone();
        unique.dedup();
        assert_eq!(unique, names);
        for (function, _) in db.program_now().all_functions() {
            for &site in db.sites().of(function) {
                if db.evaluation_state().unit(site).is_some() {
                    assert!(is_memoized(db, site), "{site:?}");
                }
            }
        }
        names
    }

    #[test]
    fn a_canceled_evaluation_leaves_no_evaluation_unit() {
        let db = database(NESTED);
        let [early, transfer] = sites(&db, "main")[..] else {
            panic!("`main` should have two sites");
        };
        let [nested] = sites(&db, "outer")[..] else {
            panic!("`outer` should have one site");
        };
        // `early` completes; `transfer` and `nested` are abandoned after
        // their units were built.
        db.cancel_at(CancelPoint::Evaluation(nested));
        assert_eq!(db.evaluation_units(), Err(Canceled));
        assert!(db.evaluation_state().unit(early).is_some());
        assert!(db.evaluation_state().unit(transfer).is_none());
        assert!(db.evaluation_state().unit(nested).is_none());

        reset(&db);
        assert_eq!(
            checked_unit_names(&db),
            ["comptime@2:5", "comptime@3:5", "comptime@6:5"]
        );
    }

    #[test]
    fn deferred_evaluations_list_each_evaluation_unit_once() {
        // The windows abandoned for the deferrals built units that are not
        // kept; the completed evaluations' units are listed once each.
        let db = nested_chain();
        assert_eq!(
            checked_unit_names(&db),
            [
                "comptime@2:5",
                "comptime@5:5",
                "comptime@8:5",
                "comptime@11:5"
            ]
        );
    }

    /// The chain `f0` → `f1` → `f2` → `f3` of four nested evaluations, with
    /// the nesting limit 2.
    fn nested_chain() -> Database {
        let mut db = database(
            "function f0() ~> I32 {\n    comptime f1()\n}\n\
             function f1() ~> I32 {\n    comptime f2()\n}\n\
             function f2() ~> I32 {\n    comptime f3()\n}\n\
             function f3() ~> I32 {\n    comptime 3\n}\n\
             function main() ~> I32 {\n    0\n}\n",
        );
        db.set_execution_policy(ExecutionPolicy {
            max_evaluation_nesting: 2,
            ..ExecutionPolicy::default()
        });
        db
    }

    #[test]
    fn deferred_evaluations_memoize_their_heights() {
        let db = nested_chain();
        let [s0] = sites(&db, "f0")[..] else {
            panic!("`f0` should have one site");
        };
        assert_eq!(
            db.comptime_value(s0),
            Ok(Some(Err(EvaluationFailure::NotPerformed)))
        );
        let state = db.evaluation_state();
        let height = |name| state.site_memo(sites(&db, name)[0]).map(|memo| memo.height);
        // `f3` and `f2` were evaluated from an empty stack after the stack
        // was full; `f1` would be three levels deep.
        assert_eq!(height("f3"), Some(1));
        assert_eq!(height("f2"), Some(2));
        assert_eq!(
            state.site_memo(sites(&db, "f1")[0]).map(|memo| memo.result),
            Some(Err(EvaluationFailure::Failed))
        );
        let f2 = state.bir_memo(function(&db, "f2")).unwrap();
        assert_eq!(f2.height, 2);
        assert_eq!(f2.deepest, Some(sites(&db, "f2")[0]));
        assert_eq!(
            state
                .site_memo(sites(&db, "f2")[0])
                .and_then(|memo| memo.deepest),
            Some(Deep::Function(function(&db, "f3")))
        );
        assert!(state.stack.active.borrow().is_empty());
        assert!(state.stack.cycles.borrow().is_empty());
    }

    #[test]
    fn a_deferred_evaluation_canceled_memoizes_nothing_that_depends_on_it() {
        let db = nested_chain();
        // The evaluation of `f2` is deferred, and the flag is set when it
        // performs the nested evaluation of `f3` from an empty stack.
        db.cancel_at(CancelPoint::Evaluation(sites(&db, "f3")[0]));
        assert_eq!(db.diagnostics(), Err(Canceled));
        for name in ["f0", "f1", "f2", "f3"] {
            assert!(!is_memoized(&db, sites(&db, name)[0]), "{name}");
            assert!(!is_built(&db, name), "{name}");
        }
        assert_eq!(db.evaluation_state().diagnostics(), []);

        reset(&db);
        let expected = nested_chain();
        assert_eq!(db.diagnostics(), expected.diagnostics());
        let codes: Vec<_> = db
            .diagnostics()
            .unwrap()
            .iter()
            .filter_map(|diagnostic| diagnostic.code().map(DiagnosticCode::as_str))
            .collect();
        assert_eq!(codes, ["E0044"]);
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
        db.cancel_at(CancelPoint::Evaluation(later));
        assert_eq!(db.diagnostics(), Err(Canceled));
        // The failure of `a` depends on the pending cycle: it is rolled back,
        // together with everything memoized since the build of `f` began.
        assert!(!is_memoized(&db, a));
        assert!(!is_built(&db, "g"));
        assert!(!is_built(&db, "f"));
        assert!(db.evaluation_state().stack.cycles.borrow().is_empty());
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
    fn the_lookup_of_static_functions_rejects_built_in_types_and_unknown_handles() {
        // A built-in type has no static functions (`E0059`, decision 0029
        // §6); a handle that names no type is a compiler bug.
        let db = database(include_str!("../../../examples/comptime-answer.bs"));
        let host = SemaHost::new(&db, None);
        assert_eq!(
            host.static_function(TypeHandle::new(0), "Make", None, None),
            Err(Refusal::Rejected.into())
        );
        let Some(Rejection::PerCall(failure)) = host.rejection.take() else {
            panic!("the lookup records no reason");
        };
        assert_eq!(
            failure.diagnostic.message(),
            "type `I32` has no static functions"
        );
        assert_eq!(
            failure.diagnostic.notes(),
            ["only classes have static functions"]
        );
        assert_eq!(
            host.static_function(TypeHandle::new(4000), "Make", None, None),
            Err(Refusal::Internal(
                "the type type4000 of a path call is unknown or failed".to_owned()
            )
            .into())
        );
    }

    #[test]
    fn internal_errors_of_the_host_are_internal_errors_of_the_evaluation() {
        // Only a compiler bug can give a called function an internal error;
        // simulate it.
        let db = database(include_str!("../../../examples/comptime-answer.bs"));
        // The memo belongs to the analysis of the constructed program.
        db.program().unwrap();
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
            EvaluationInternalError::UnitEvaluation { unit, .. } if unit == "comptime@6:5"
        ));
        let answer = function(&db, "answer");
        assert_eq!(
            error.to_string(),
            format!(
                "the compile-time evaluation comptime@6:5 failed: the body of {answer} has no tail expression"
            )
        );
        // As the internal error of `main`, the message still has no prefix
        // `internal compiler error: `; whoever reports it, such as the
        // driver, adds it once.
        let main = function(&db, "main");
        let Ok(CheckedFunctionBir::InternalError(reported)) = db.function_bir(main) else {
            panic!("`main` should be an internal error");
        };
        assert_eq!(
            reported.to_string(),
            format!(
                "the compile-time evaluation comptime@6:5 failed: the body of {answer} has no tail expression"
            )
        );

        // Interpreting a function that calls it is an internal error too.
        let db = database(include_str!("../../../examples/answer.bs"));
        db.program().unwrap();
        let main = function(&db, "main");
        db.evaluation_state().memoize_bir(
            function(&db, "answer"),
            CheckedFunctionBir::InternalError(bug),
        );
        let Ok(Err(InterpretError::Internal(error))) = db.interpret(main) else {
            panic!("the run should be an internal error");
        };
        assert!(matches!(
            &error,
            EvaluationInternalError::FunctionInterpretation { function, .. } if *function == main
        ));
        assert_eq!(
            error.to_string(),
            format!(
                "interpreting the function {main} failed: the body of {} has no tail expression",
                function(&db, "answer")
            )
        );
    }

    #[test]
    fn nested_internal_errors_say_internal_error_once() {
        let db = database("function main() ~> I32 {\n    comptime 1\n}\n");
        let main = function(&db, "main");
        let [site] = sites(&db, "main")[..] else {
            panic!("`main` should have one site");
        };
        let error = EvaluationInternalError::UnitBuild {
            unit: "comptime@2:5".to_owned(),
            error: Box::new(BirBuildError::MissingTailExpression { function: main }),
        };
        assert_eq!(
            error.to_string(),
            format!(
                "the compile-time evaluation unit comptime@2:5 cannot be built: \
                 the body of {main} has no tail expression"
            )
        );
        // The nested errors have no prefix `internal compiler error: `;
        // whoever reports the outermost one adds it once.
        let outer = BirBuildError::Evaluation { site, error };
        assert_eq!(
            outer.to_string(),
            format!(
                "the compile-time evaluation unit comptime@2:5 cannot be built: \
                 the body of {main} has no tail expression"
            )
        );
        // An evaluation nested in a further evaluation: still once.
        let error = EvaluationInternalError::UnitBuild {
            unit: "comptime@9:5".to_owned(),
            error: Box::new(outer),
        };
        assert_eq!(
            error.to_string(),
            format!(
                "the compile-time evaluation unit comptime@9:5 cannot be built: \
                 the compile-time evaluation unit comptime@2:5 cannot be built: \
                 the body of {main} has no tail expression"
            )
        );
        // The interpreter reports an internal error of the host with the
        // prefix; nested in an evaluation's internal error, it has none.
        let interpreter = EvaluationError {
            kind: EvaluationErrorKind::Host(Refusal::Internal("broken".to_owned())),
            stack: Vec::new(),
        };
        assert_eq!(interpreter.to_string(), "internal compiler error: broken");
        let error = EvaluationInternalError::UnitEvaluation {
            unit: "comptime@2:5".to_owned(),
            error: interpreter,
        };
        assert_eq!(
            error.to_string(),
            "the compile-time evaluation comptime@2:5 failed: broken"
        );
        // Other errors of the interpreter are named as it reports them.
        let error = EvaluationInternalError::FunctionInterpretation {
            function: main,
            error: EvaluationError {
                kind: EvaluationErrorKind::Host(Refusal::Cycle {
                    chain: vec![FuncId::new(0), FuncId::new(0)],
                }),
                stack: Vec::new(),
            },
        };
        assert_eq!(
            error.to_string(),
            format!(
                "interpreting the function {main} failed: compile-time evaluation depends on \
                 its own result (cycle: fn0 → fn0)"
            )
        );
        // A run that the host abandoned without recording why is an internal
        // error of the host with the interpreter's stack.
        let stack = vec![FrameInfo {
            function: None,
            call_span: None,
        }];
        let abandoned = abandoned_without_reason(stack.clone());
        assert_eq!(abandoned.stack, stack);
        let error = EvaluationInternalError::UnitEvaluation {
            unit: "comptime@2:5".to_owned(),
            error: abandoned,
        };
        assert_eq!(
            error.to_string(),
            "the compile-time evaluation comptime@2:5 failed: the host abandoned the \
             evaluation without recording why"
        );
    }

    #[test]
    fn binding_units_are_named_after_the_comptime_of_the_statement() {
        let db = database(include_str!("../../../examples/comptime-let.bs"));
        let binding = sites(&db, "main")[0];
        assert!(matches!(binding, EvaluationSite::Binding(_)));
        assert_eq!(
            crate::instance::render(&db, &unit_name(&db, binding)),
            "comptime@6:5"
        );
    }

    #[test]
    fn unit_names_count_crlf_as_one_terminator_and_characters_as_columns() {
        // `größe` and `€` occupy more bytes than columns, and every line
        // ends with `\r\n`.
        let db = database(
            "// größe €\r\n\
             function main() ~> I32 {\r\n\
             /* ä */ comptime let value = 1;\r\n\
             \tcomptime value\r\n\
             }\r\n",
        );
        let names: Vec<String> = sites(&db, "main")
            .into_iter()
            .map(|site| crate::instance::render(&db, &unit_name(&db, site)))
            .collect();
        assert_eq!(names, ["comptime@3:9", "comptime@4:2"]);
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

    /// The two evaluation sites of `main` in [`NESTED`], in a fresh
    /// database.
    fn two_sites() -> (Database, EvaluationSite, EvaluationSite) {
        let db = database(NESTED);
        let [early, transfer] = sites(&db, "main")[..] else {
            panic!("`main` should have two sites");
        };
        (db, early, transfer)
    }

    #[test]
    fn rolling_back_a_segment_that_spans_an_event_never_restores_a_discarded_result() {
        // A pending cycle whose journal segment spans an event (decision
        // 0027-dependency-tracking-and-invalidation, §7): the rollback removes what the
        // segment memoized, as far as it is still memoized, and restores nothing.
        let (db, early, transfer) = two_sites();
        let tracker = Rc::new(Tracker::default());
        tracker.set_active(true);
        let state = EvaluationState::new(&tracker);
        let key = Key::Lifecycle(db.entry_module().unwrap());
        let memoize = |site| {
            let ((), captured) = tracker.capture(|| tracker.read(key.clone(), None));
            state
                .memoize_value(site, SiteMemo::failed(EvaluationFailure::Failed), captured)
                .serial
        };
        let before = memoize(transfer);
        let id = state.push(Activity::Evaluate(early, None));
        let index = state.position(Activity::Evaluate(early, None)).unwrap();
        state.close_cycle(&db, index, Closing::Function(None));
        let discarded = memoize(early);
        tracker.change(key.clone());
        assert!(state.peek_site(early).is_none());
        assert!(state.peek_site(transfer).is_none());
        // Both are memoized again after the event, inside the segment.
        let again = memoize(early);
        let replaced = memoize(transfer);
        assert!(before < discarded && discarded < again && again < replaced);
        state.pop(id);
        state.abandon(id);
        assert!(state.stack.cycles.borrow().is_empty());
        // Rolling back the later results removes them; rolling back `discarded` then finds
        // nothing to remove, and the result that `transfer` had before the cycle, which
        // the event discarded, is not restored.
        assert!(state.values.borrow().get(&early).is_none());
        assert!(state.values.borrow().get(&transfer).is_none());
        assert_eq!(state.journal.borrow().len(), 1);
    }

    #[test]
    fn a_result_memoized_while_a_cycle_was_pending_is_discarded_with_the_cycle_start() {
        // Results memoized while a cycle is pending may depend on its members; when the
        // cycle is reported, they get the record of its start, so that a repeated start
        // detects the cycle again.
        let (db, early, transfer) = two_sites();
        let tracker = Rc::new(Tracker::default());
        tracker.set_active(true);
        let state = EvaluationState::new(&tracker);
        let key = Key::Lifecycle(db.entry_module().unwrap());
        let ((), captured) = tracker.capture(|| {
            tracker.read(key.clone(), None);
            let id = state.push(Activity::Evaluate(early, None));
            let index = state.position(Activity::Evaluate(early, None)).unwrap();
            state.close_cycle(&db, index, Closing::Function(None));
            state.memoize_value(
                transfer,
                SiteMemo::failed(EvaluationFailure::Failed),
                Captured::default(),
            );
            state.pop(id);
            let cycle = state.take_started_by(id);
            assert_eq!(cycle.len(), 1);
            state.tie_to_cycle(cycle[0].mark);
        });
        assert!(captured.record.has(&key));
        assert!(state.peek_site(transfer).is_some());
        tracker.change(key);
        assert!(state.peek_site(transfer).is_none());
    }

    #[test]
    fn an_e0044_at_a_depth_does_not_survive_its_transaction() {
        // `E0044` (a nesting deeper than the limit) depends on the depth of the run's
        // context: the result that finds it is context-dependent and ends with the unit
        // whose transaction it was computed in (decision
        // 0027-dependency-tracking-and-invalidation, §6); a result beside it stays.
        let (db, early, transfer) = two_sites();
        let tracker = db.tracker();
        let state = db.evaluation_state();
        tracker.unit(|| {
            let ((), nested) = tracker.capture(|| {
                nesting_diagnostic_at(&db, None, "nesting: here (3 levels)".to_owned());
            });
            state.memoize_value(early, SiteMemo::failed(EvaluationFailure::Failed), nested);
            let ((), plain) = tracker.capture(|| ());
            state.memoize_value(transfer, SiteMemo::failed(EvaluationFailure::Failed), plain);
            assert!(state.memoized_site(early).is_some());
        });
        assert!(state.memoized_site(early).is_none());
        assert!(state.memoized_site(transfer).is_some());
        assert_eq!(
            tracker
                .counters()
                .invalidations_where(|key| matches!(key, Key::Context(_))),
            1
        );
    }

    /// The text of the overflow tests: `main` evaluates `f()` at compile time, and `f` calls
    /// `g`, whose call stands for an overflowing operation.
    const OVERFLOW_TEXT: &str = "function g(x: I32) ~> I32 { x }\n\
                                 function f() ~> I32 { g(65536) }\n\
                                 function main() ~> I32 { comptime f() }\n";

    /// The span of the first occurrence of `needle` in `text`, in `file`.
    fn span_of(file: backseat_base::FileId, text: &str, needle: &str) -> Span {
        let start = u32::try_from(text.find(needle).unwrap()).unwrap();
        let end = start + u32::try_from(needle.len()).unwrap();
        Span::new(
            file,
            backseat_base::TextRange::new(TextSize::new(start), TextSize::new(end)),
        )
    }

    /// The span of the call `f()` in `main` of [`OVERFLOW_TEXT`].
    fn call_of_f(file: backseat_base::FileId) -> Span {
        let site = span_of(file, OVERFLOW_TEXT, "comptime f()");
        let start = site.range().end() - TextSize::new(3);
        Span::new(
            file,
            backseat_base::TextRange::new(start, site.range().end()),
        )
    }

    /// The overflow of `intrinsic` with `operands` in `f`, called by `main`'s evaluation: the
    /// intrinsic call is `g(65536)`, and `f` is called at `f()`.
    fn overflow(
        db: &Database,
        file: backseat_base::FileId,
        intrinsic: backseat_ir::Intrinsic,
        operands: Vec<i32>,
    ) -> EvaluationError {
        EvaluationError {
            kind: EvaluationErrorKind::ArithmeticOverflow {
                intrinsic,
                operands: operands.into(),
            },
            stack: vec![
                FrameInfo {
                    function: None,
                    call_span: Some(span_of(file, OVERFLOW_TEXT, "g(65536)")),
                },
                FrameInfo {
                    function: func_id(db, function(db, "f")),
                    call_span: Some(call_of_f(file)),
                },
                FrameInfo {
                    function: None,
                    call_span: None,
                },
            ],
        }
    }

    #[test]
    fn an_overflow_is_e0082_with_the_operation_the_frames_and_the_site() {
        use backseat_ir::Intrinsic;
        let mut sources = SourceMap::new();
        let file = sources.add("test.bs", OVERFLOW_TEXT).unwrap();
        let parse = backseat_syntax::parse(file, OVERFLOW_TEXT).unwrap();
        let db = Database::new(
            OVERFLOW_TEXT,
            lower(&parse).unwrap(),
            parse.diagnostics().clone(),
        );
        assert_eq!(db.diagnostics().unwrap(), []);
        let site = Some(span_of(file, OVERFLOW_TEXT, "comptime f()"));
        let cases = [
            (
                Intrinsic::AddI32,
                vec![2_147_483_647, 1],
                "arithmetic overflow: `2147483647 + 1` does not fit in `I32`",
            ),
            (
                Intrinsic::SubI32,
                vec![-2_147_483_647, 2],
                "arithmetic overflow: `-2147483647 - 2` does not fit in `I32`",
            ),
            (
                Intrinsic::MulI32,
                vec![65536, 65536],
                "arithmetic overflow: `65536 * 65536` does not fit in `I32`",
            ),
            (
                Intrinsic::NegI32,
                vec![i32::MIN],
                "arithmetic overflow: the negation of `-2147483648` does not fit in `I32`",
            ),
        ];
        let mut rendered = Vec::new();
        for (intrinsic, operands, message) in cases {
            let error = overflow(&db, file, intrinsic, operands);
            let diagnostic = intrinsics::overflow_diagnostic(&db, site, &error);
            assert_eq!(diagnostic.code().map(DiagnosticCode::as_str), Some("E0082"));
            assert_eq!(diagnostic.message(), message);
            let primary = diagnostic.primary_label().unwrap();
            assert_eq!(primary.span(), span_of(file, OVERFLOW_TEXT, "g(65536)"));
            assert_eq!(primary.message(), Some("overflows here"));
            let secondary: Vec<(&str, &str)> = diagnostic
                .secondary_labels()
                .iter()
                .map(|label| (sources.resolve(label.span()).unwrap(), label.message()))
                .collect();
            assert_eq!(
                secondary,
                [
                    ("f()", "in `f`, called here"),
                    ("comptime f()", "evaluated at compile time here"),
                ]
            );
            rendered.push(diagnostic);
        }
        let mut output = Vec::new();
        backseat_diagnostics::Renderer::new(&sources, backseat_diagnostics::ColorMode::Disabled)
            .render_all(&rendered[..1], &mut output)
            .unwrap();
        insta::assert_snapshot!(String::from_utf8(output).unwrap());
        // Without a span of the call, the site is the primary label.
        let mut error = overflow(&db, file, Intrinsic::AddI32, vec![2_147_483_647, 1]);
        error.stack[0].call_span = None;
        let diagnostic = intrinsics::overflow_diagnostic(&db, site, &error);
        let primary = diagnostic.primary_label().unwrap();
        assert_eq!(Some(primary.span()), site);
        assert_eq!(primary.message(), Some("evaluated at compile time here"));
    }

    #[test]
    fn an_overflow_of_an_interpreted_function_is_a_failure_with_e0082() {
        use backseat_ir::Intrinsic;
        let mut sources = SourceMap::new();
        let file = sources.add("test.bs", OVERFLOW_TEXT).unwrap();
        let db = database(OVERFLOW_TEXT);
        let main = function(&db, "main");
        let error = overflow(&db, file, Intrinsic::NegI32, vec![i32::MIN]);
        let failure = interpret_failure(main, error.clone());
        assert_eq!(failure, InterpretError::Failed(error));
        assert_eq!(failure.program_error_code(), Some("E0082"));
        assert_eq!(
            failure.to_string(),
            "arithmetic overflow: the negation of `-2147483648` does not fit in `I32`"
        );
    }

    #[test]
    fn program_error_codes_follow_from_the_error_where_it_names_them() {
        let failed = |kind| {
            InterpretError::Failed(EvaluationError {
                kind,
                stack: Vec::new(),
            })
        };
        let cases = [
            (
                EvaluationErrorKind::StepBudgetExhausted { budget: 1 },
                Some("E0042"),
            ),
            (
                EvaluationErrorKind::CallDepthExceeded { limit: 1 },
                Some("E0043"),
            ),
            (
                EvaluationErrorKind::Host(Refusal::Denied(
                    backseat_interpreter::Capability::ReadEnv("PORT".to_owned()),
                )),
                Some("E0045"),
            ),
            (
                EvaluationErrorKind::Host(Refusal::Extern(FuncId::new(0))),
                Some("E0050"),
            ),
            (EvaluationErrorKind::Host(Refusal::Rejected), None),
            (
                EvaluationErrorKind::PathCallArgumentCount {
                    expected: 1,
                    found: 0,
                },
                None,
            ),
        ];
        for (kind, code) in cases {
            assert_eq!(failed(kind.clone()).program_error_code(), code, "{kind:?}");
        }
        assert_eq!(InterpretError::NotPerformed.program_error_code(), None);
    }
}
