//! The compile-time interpreter of the Backseat language: evaluates checked
//! BIR (decision record 0010, `docs/decisions/0010-interpreter-and-host-interface.md`,
//! which is authoritative).
//!
//! [`evaluate`] runs a zero-parameter entry function, given as an
//! `Rc<Function>` that the entry frame executes without a copy, and returns
//! its result as a [`Value`] or why it [`Stopped`]. Its calls name functions of the program; the evaluator
//! obtains each callee's checked BIR lazily, when it executes the call,
//! through the compiler [`Host`]. The semantic database implements the host;
//! the interpreter depends only on `backseat-ir`, `backseat-base` and
//! `thiserror`.
//!
//! # Execution
//!
//! - **Frames are data:** the evaluator runs one loop over an explicit stack
//!   of frames. A call pushes a frame and a `return` pops it, so Backseat
//!   calls do not recurse on the Rust stack.
//! - **A frame** holds its function, one slot per local (unassigned until
//!   the first store; parameters are assigned the arguments by the call),
//!   and the position of the next instruction.
//! - **Return destination:** a caller is suspended at its call terminator.
//!   When the callee returns, the evaluator stores the value of the callee's
//!   return place `%0` in the terminator's destination and continues the
//!   caller at the start of the terminator's target block.
//! - **Steps:** each iteration of the loop executes one step, a single BIR
//!   statement or terminator.
//! - **Operands:** a constant evaluates to its [`Value`]; a copy of a place
//!   reads the value of its local, which must be assigned.
//!
//! # Intrinsics
//!
//! A call of an intrinsic (decision 0015, `docs/decisions/0015-capability-gate.md`,
//! §2) is a terminator of its own. Executing it costs one step and pushes no
//! frame, so it does not count against the call depth: the evaluator
//! evaluates the arguments, calls the [`Host`] method of the intrinsic
//! (`read_env` calls [`Host::read_env`] and `inject` calls [`Host::inject`]
//! with the token-sequence handle, which it never looks into), stores the
//! returned value in the terminator's destination (`unit` for `inject`) and
//! continues at its target block. [`Host::inject`] also receives the span
//! of the intrinsic terminator, the `inject` call, which the host records as
//! the provenance of the injected declarations (decision 0016 §4). The
//! reflection intrinsics of decision 0021 (`docs/decisions/0021-reflection.md`,
//! §1) are served alike: `field_count` calls [`Host::field_count`],
//! `FieldType` calls [`Host::field_type`] and `field_name` calls
//! [`Host::field_name`], each with the [`TypeHandle`], for the last two the
//! field index, which the interpreter never interprets, and the span of the
//! call. `same_type`
//! needs no host: two handles denote the same type exactly when they are
//! equal (decision 0020 §6), so the evaluator compares them and returns `1`
//! or `0`. Neither do the arithmetic intrinsics `add_i32`, `sub_i32`,
//! `mul_i32` and `neg_i32` (decision 0033, `docs/decisions/0033-core-library-and-prelude.md`,
//! §5): the evaluator computes them as two's-complement `I32` arithmetic with
//! an overflow check, and an overflow fails the evaluation with the program
//! error [`EvaluationErrorKind::ArithmeticOverflow`], which names the
//! intrinsic and its operand values and whose innermost stack entry is the
//! intrinsic call (decision 0033 §6). These three host methods have default implementations that
//! refuse with [`Refusal::Internal`], the answer of a host without
//! reflection (decision 0015 §5). Every
//! external operation goes through such a host method, which checks the
//! capability gate; the interpreter ignores the policy's
//! [`capabilities`](ExecutionPolicy::capabilities), which are data.
//!
//! A host call may do any amount of work before it returns, while the
//! evaluation is suspended in it: in a project, sema serves a request
//! ([`Host::function`] or a reflection method) into a module that is not
//! constructed yet by constructing that module first, inside the call, with
//! evaluations of its own that run in further interpreters (decision 0025,
//! `docs/decisions/0025-modules-imports-and-the-scheduler.md`, §14). The
//! interpreter only sees the call's result; the spans it passes let the
//! host label such a request in its diagnostics.
//!
//! # Token sequences
//!
//! A token sequence (decision 0016, `docs/decisions/0016-token-sequences-and-inject.md`,
//! §2) is a compile-time-only value that the host owns. The interpreter
//! sees it only as a [`TokenSequenceHandle`]: the constant of a
//! token-sequence literal without splices evaluates to
//! [`Value::TokenSequence`] with the constant's handle, which the
//! interpreter copies like any other value and never looks into. The host
//! chose that handle when it built the BIR, and it resolves the handle
//! itself where it receives one back. A handle is never transferred to
//! native code.
//!
//! A literal with splices `$(…)` (decision 0021, `docs/decisions/0021-reflection.md`,
//! §5) is no constant: the BIR evaluates the expressions of its splices
//! from left to right, then executes the terminator
//! [`TerminatorKind::Splice`](backseat_ir::TerminatorKind::Splice), which
//! names the literal by an opaque [`SpliceLiteral`]. Executing it costs one
//! step and pushes no frame, like an intrinsic: the evaluator converts the
//! values of the splices to [`Constant`](backseat_ir::Constant)s (the
//! conversion is total) and calls [`Host::splice`], which creates a new
//! sequence on every evaluation and returns its handle; the evaluator
//! stores it in the terminator's destination. If the host refuses, for
//! example a negative `I32`, which cannot be spliced, the innermost stack
//! entry has no function and the span of the terminator, as for an
//! intrinsic. The splice operation is no intrinsic, so that no name in
//! source code denotes it.
//!
//! # Types
//!
//! A type value (decision 0020, `docs/decisions/0020-classes-and-type-values.md`,
//! §6) is a compile-time-only value that the host owns, like a token
//! sequence. The interpreter sees it only as a [`TypeHandle`]: the constant
//! of a type name evaluates to [`Value::Type`] with the constant's handle,
//! which the interpreter copies, passes and returns like any other value
//! and never looks into. Two handles denote the same type exactly when they
//! are equal. The conversion between [`Value`] and
//! [`Constant`](backseat_ir::Constant) stays total. A type value is never
//! transferred to native code.
//!
//! # Memoized factories
//!
//! A memoized factory (decision 0022, `docs/decisions/0022-factories-and-identity.md`,
//! §8) is the value [`Value::Memoized`] of a function, which the interpreter
//! copies like a function reference. A call of it is the memo intrinsic
//! [`Intrinsic::Memoize`](backseat_ir::Intrinsic::Memoize) with the factory
//! and the arguments, which the interpreter passes to [`Host::memoize`]: the
//! host keeps the memo table and evaluates the factory on a miss.
//!
//! # Values known per call
//!
//! A dependent path call `T::name(args)` in a compile-time-only function
//! (decision 0029, `docs/decisions/0029-parameter-dependent-paths.md`, §8)
//! is the terminator
//! [`TerminatorKind::PathCall`](backseat_ir::TerminatorKind::PathCall). The
//! evaluator reads the type value on its left and asks the host to look up
//! the static function `name` on it ([`Host::static_function`], with the
//! span of the name and of the terminator). The host returns the callee's
//! ID or refuses: a type without such a static function with
//! [`Refusal::Rejected`], for which it records the diagnostic (`E0059`, a
//! static function that does not exist), a cycle with [`Refusal::Cycle`],
//! and a canceled or abandoned request stops the evaluation as for every
//! request. A refused lookup's innermost stack entry has no function and the
//! span of the terminator, as for an intrinsic. The default implementation
//! refuses with [`Refusal::Internal`], the answer of a host without
//! dependent paths. The evaluator then enters the callee as for a call: it
//! checks the call-depth limit, requests the callee's BIR through
//! [`Host::function`] (a callee with errors fails as
//! [`Refusal::HasErrors`]) and checks the arguments against the callee's
//! parameters. Unlike for a call, a wrong argument count or argument type
//! is an error of the program, not an internal error:
//! [`EvaluationErrorKind::PathCallArgumentCount`] (reported as `E0010`, a
//! wrong number of arguments) and
//! [`EvaluationErrorKind::PathCallArgumentType`] (reported as `E0012`, a
//! type mismatch) with the argument's index and its type; the innermost
//! stack entry names the callee. The callee's return value is stored in a
//! local of type `PerCall`.
//!
//! **Budgets** (decision 0029 §8): the path call, lookup included, is one
//! step, like a call; the lookup adds no nesting level of evaluations; the
//! callee's frame counts toward the call-depth limit. The step and depth
//! budgets are those of the evaluation.
//!
//! A local of type `PerCall` or `Spliceable` holds a value of its own type
//! ([`Type::holds`](backseat_ir::Type::holds)): every value, or a value of
//! type `I32`, `TokenSequence` or `Type`. The statement
//! [`StatementKind::Check`](backseat_ir::StatementKind::Check) compares the
//! type of a per-call value with its expected type, or with the form "can
//! be spliced" for the expected type `Spliceable`, without the host, as for
//! `same_type`. If it matches, the value is stored in the check's place;
//! otherwise the evaluation fails with the error of the program
//! [`EvaluationErrorKind::Mismatch`], which names the check point, the
//! expected type and the type of the value, so that the producer of the BIR
//! can report the static code of the check point. Every other violated
//! assumption stays an [`InternalError`], also a wrong argument count or
//! type at a call (decision 0010 §8, amended by decision 0029 §8).
//!
//! # Execution policy
//!
//! Every evaluation runs with an [`ExecutionPolicy`] (decision 0011,
//! `docs/decisions/0011-execution-policy.md`): a step budget, a call-depth
//! limit, a [`CancellationFlag`] and the set of [`Capability`]s granted to
//! compile-time code (decision 0015 §1), empty by default. The defaults are 10 000 000 steps and
//! 1024 frames. The policy's nesting limit of evaluations
//! ([`ExecutionPolicy::max_evaluation_nesting`]) is checked by the host,
//! not by the interpreter.
//!
//! - **Before each step**, the evaluator checks first the cancellation flag
//!   ([`Stopped::Canceled`]) and then the step budget
//!   ([`EvaluationErrorKind::StepBudgetExhausted`]). With a budget of `n`,
//!   an evaluation that needs exactly `n` steps succeeds. Another thread can
//!   cancel a running evaluation through a clone of the flag; it stops
//!   before its next step.
//! - **When the host refuses a request with [`HostError::Canceled`]**,
//!   because the analysis was canceled while it served the request, the
//!   evaluation stops with [`Stopped::Canceled`] as well, not with a
//!   failure. The stack is the one the flag would give before the
//!   callee's first step: the failing call is its innermost entry.
//! - **When the host refuses a request with [`HostError::Abandoned`]**,
//!   because it abandons the evaluation for a reason of its own (sema
//!   defers it, or fails it with a diagnostic of its own), the evaluation
//!   stops with [`Stopped::Abandoned`] and the same stack. It is
//!   not a cancellation.
//! - **When a call is about to push a frame**, before the host is asked for
//!   the callee, the evaluator checks the call-depth limit
//!   ([`EvaluationErrorKind::CallDepthExceeded`]). The entry frame counts,
//!   so with a limit of `n` the call that would push frame `n + 1` fails.
//! - **Zero limits** are allowed: with a step budget of 0 the evaluation
//!   fails before its first step, and with a call-depth limit of 0 the
//!   entry frame already exceeds the limit.
//!
//! The interpreter never reads the clock: the same BIR and policy give the
//! same result on every machine, except for cancellation.
//!
//! # No path to host resources
//!
//! The interpreter performs no external operation itself; its only way to
//! one is a method of the [`Host`] (decision 0011 §4). The integration test
//! `tests/host_resources.rs` proves this (decision 0015 §7,
//! `docs/decisions/0015-capability-gate.md`): it scans the sources of this
//! crate and of every package linked into it for paths into the `std`
//! modules `fs`, `net`, `process`, `env`, `time`, `io` and `os`, printing
//! macros and foreign blocks, and checks that the linked packages are
//! exactly a reviewed allowlist.
//!
//! # Errors
//!
//! [`evaluate`] returns [`Stopped`]: [`Stopped::Failed`] with an
//! [`EvaluationError`] if the evaluation failed, an error of the program or
//! of the compiler, or [`Stopped::Canceled`] or [`Stopped::Abandoned`] if it
//! stopped without a failure (decision 0015 §8.1). Each carries the frame
//! stack, innermost first. The kinds of an evaluation error
//! ([`EvaluationErrorKind`]) are only failures, so a request the host
//! refuses fails it only with a [`Refusal`], never with a canceled or
//! abandoned request ([`HostError`]).
//!
//! An [`EvaluationError`] has a kind and the frame stack, innermost first.
//! Each [`FrameInfo`] names the frame's function and the span of the call
//! that created it; the entry frame, last in the stack, has neither.
//!
//! If a call fails, the failing call is the innermost entry of the stack:
//! the callee and the span of the failing call terminator, although no frame
//! was pushed for it. If a call of an intrinsic fails, its innermost entry
//! has no function (an intrinsic has none) and the span of the intrinsic
//! terminator; a refused request of an intrinsic is a [`Refusal`] like a
//! refused callee: [`Refusal::Denied`] when the capability gate denies it,
//! [`Refusal::Rejected`] when the host rejects it for a reason it records,
//! and [`Refusal::Internal`] when the host does not support the intrinsic
//! (decision 0015 §4, §5). This holds for a request the host refuses
//! ([`HostError`], whether it fails or stops the evaluation), for a call that would exceed the call-depth limit and
//! for internal errors when entering the callee (a wrong
//! argument count or argument type). A callee operand that is not a
//! function has no callee, so the stack then starts with the caller's frame.
//!
//! The host refuses a callee that is an extern C function with
//! [`Refusal::Extern`] (decision 0017-first-output-slice, §7): the stack
//! then starts with the extern function and the span of its call, as for
//! every refused callee. The interpreter treats it like every other refusal
//! and knows nothing else about extern functions; it cannot call them.
//!
//! The interpreter does not re-validate BIR, but it checks every assumption
//! it relies on and reports a violation as an [`InternalError`] instead of
//! panicking.

mod error;
mod eval;
mod host;
mod policy;
mod value;

pub use error::{EvaluationError, EvaluationErrorKind, FrameInfo, InternalError, Stopped};
pub use eval::{evaluate, evaluate_counted};
pub use host::{Host, HostError, Refusal};
pub use policy::{CancellationFlag, Capability, ExecutionPolicy};
pub use value::Value;

/// The handle of a token sequence that the host owns (decision 0016 §2),
/// re-exported from `backseat-ir` so that a host can name it without
/// depending on BIR's other types.
pub use backseat_ir::TokenSequenceHandle;

/// The reference to a token-sequence literal with splices (decision 0021
/// §5) that [`Host::splice`] receives, re-exported from `backseat-ir` so
/// that a host can name it without depending on BIR's other types.
pub use backseat_ir::SpliceLiteral;

/// The handle of a type that the host owns (decision 0020 §6), re-exported
/// from `backseat-ir` so that a host can name it without depending on BIR's
/// other types.
pub use backseat_ir::TypeHandle;
