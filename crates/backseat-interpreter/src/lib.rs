//! The compile-time interpreter of the Backseat language: evaluates checked
//! BIR (decision record 0010, `docs/decisions/0010-interpreter-and-host-interface.md`,
//! which is authoritative).
//!
//! [`evaluate`] runs a zero-parameter entry function and returns its result
//! as a [`Value`]. Its calls name functions of the program; the evaluator
//! obtains each callee's checked BIR lazily, when it executes the call,
//! through the compiler [`Host`]. The semantic database implements the host;
//! the interpreter depends only on `backseat-ir` and `backseat-base`.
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
//!   statement or terminator. Steps are not limited yet.
//!
//! # Errors
//!
//! An [`EvaluationError`] has a kind and the frame stack, innermost first.
//! Each [`FrameInfo`] names the frame's function and the span of the call
//! that created it; the entry frame, last in the stack, has neither.
//!
//! If a call fails, the failing call is the innermost entry of the stack:
//! the callee and the span of the failing call terminator, although no frame
//! was pushed for it. This holds for a request the host refuses
//! ([`HostError`]) and for internal errors when entering the callee (a wrong
//! argument count or argument type). A callee operand that is not a
//! function has no callee, so the stack then starts with the caller's frame.
//!
//! The interpreter does not re-validate BIR, but it checks every assumption
//! it relies on and reports a violation as an [`InternalError`] instead of
//! panicking.

mod error;
mod eval;
mod host;
mod value;

pub use error::{EvaluationError, EvaluationErrorKind, FrameInfo, InternalError};
pub use eval::evaluate;
pub use host::{Host, HostError};
pub use value::Value;
