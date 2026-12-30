//! The structured error of an evaluation.

use backseat_base::Span;
use backseat_ir::{BlockId, CheckPoint, FuncId, Intrinsic, LocalId, Type};

use crate::host::Refusal;
use crate::value::Value;

/// Why [`evaluate`](crate::evaluate) returned no value (decision 0015
/// §8.1): the evaluation failed, or it was stopped without a failure.
#[derive(Clone, PartialEq, Eq, Debug, thiserror::Error)]
pub enum Stopped {
    /// The evaluation failed: an error of the program or of the compiler.
    #[error(transparent)]
    Failed(#[from] EvaluationError),
    /// The cancellation flag of the policy was set, or the host refused a
    /// request with [`HostError::Canceled`](crate::HostError::Canceled).
    #[error("compile-time evaluation was canceled")]
    Canceled {
        /// The active frames, innermost first, with the conventions of
        /// [`EvaluationError::stack`].
        stack: Vec<FrameInfo>,
    },
    /// The host abandoned the evaluation: it refused a request with
    /// [`HostError::Abandoned`](crate::HostError::Abandoned), and the host
    /// knows why.
    #[error("the host abandoned the evaluation")]
    Abandoned {
        /// The active frames, innermost first, with the conventions of
        /// [`EvaluationError::stack`]: the failing call is the innermost
        /// entry.
        stack: Vec<FrameInfo>,
    },
}

/// An evaluation failed (decision 0010 §8).
#[derive(Clone, PartialEq, Eq, Debug, thiserror::Error)]
#[error("{kind}")]
pub struct EvaluationError {
    /// Why the evaluation failed.
    pub kind: EvaluationErrorKind,
    /// The active frames, innermost first: the function and the span of the
    /// call that created the frame. The last entry is the entry frame.
    ///
    /// If a call fails (for example because the host refuses the callee or
    /// the call would exceed the call-depth limit), the failing call is the
    /// innermost entry: the callee and the span of the failing call
    /// terminator, although no frame was pushed for it. If a call of an
    /// intrinsic fails, its innermost entry has no function and the span of
    /// the intrinsic terminator (decision 0015 §4); the entry frame is the
    /// only other entry without a function, and it has no call span.
    pub stack: Vec<FrameInfo>,
}

/// The kinds of [`EvaluationError`].
///
/// An internal error, of the interpreter ([`InternalError`]) or of the host
/// ([`Refusal::Internal`]), is reported here: the message of the kind
/// adds the prefix `internal compiler error: ` to its description, which
/// has none itself. Whoever nests the error in an internal error of its own
/// uses the description instead, so that the prefix appears once, at the
/// level that reports the error.
#[derive(Clone, PartialEq, Eq, Debug, thiserror::Error)]
pub enum EvaluationErrorKind {
    /// The host refused a request.
    #[error("{}", host_message(.0))]
    Host(Refusal),
    /// The BIR cannot be executed: a compiler bug.
    #[error("internal compiler error: {0}")]
    Internal(InternalError),
    /// The evaluation executed as many steps as its policy allows and has
    /// steps left to execute.
    #[error("compile-time evaluation exceeded its budget of {budget} steps")]
    StepBudgetExhausted {
        /// The step budget of the policy in use.
        budget: u64,
    },
    /// A call would push more frames than the policy allows. With a limit
    /// of 0, the entry frame itself exceeds it.
    #[error("compile-time evaluation exceeded the call depth limit of {limit}")]
    CallDepthExceeded {
        /// The call-depth limit of the policy in use.
        limit: u32,
    },
    /// The value of a check point does not match its expected type or form
    /// (decision 0029 §8): an error of the program, which the producer of
    /// the BIR reports with the static code of the check point, such as
    /// `E0012` (a type mismatch) or `E0007` (a value where a type was
    /// expected). The innermost stack entry is the frame of the check.
    #[error("{check} expected {expected}, found a value of type {found}")]
    Mismatch {
        /// The check point of the failed
        /// [`StatementKind::Check`](backseat_ir::StatementKind::Check).
        check: CheckPoint,
        /// The expected type of the check; `Spliceable` for the form "can
        /// be spliced".
        expected: Type,
        /// The type of the value that was checked.
        found: Type,
    },
    /// A path call passes a different number of arguments than the callee
    /// that the host looked up has parameters (decision 0029 §8): an error
    /// of the program, reported as `E0010` (a wrong number of arguments).
    /// The innermost stack entry is the callee that the host looked up,
    /// with the span of the path call.
    #[error("the callee takes {expected} arguments, but {found} were passed")]
    PathCallArgumentCount {
        /// Number of parameters of the callee.
        expected: usize,
        /// Number of passed arguments.
        found: usize,
    },
    /// A call of an arithmetic intrinsic overflowed: its result does not
    /// fit in `I32` (decision 0033-core-library-and-prelude, §6). An error
    /// of the program, reported as `E0082` (arithmetic overflow). The
    /// innermost stack entry is the intrinsic call, which has no function.
    /// The message names the operation with its operand values, e.g.
    /// ``arithmetic overflow: `2147483647 + 1` does not fit in `I32` ``, or
    /// ``arithmetic overflow: the negation of `-2147483648` does not fit in
    /// `I32` `` for `neg_i32`.
    #[error("{}", overflow_message(*.intrinsic, .operands))]
    ArithmeticOverflow {
        /// The arithmetic intrinsic that overflowed.
        intrinsic: Intrinsic,
        /// The values of its operands, in order: two for `add_i32`,
        /// `sub_i32` and `mul_i32`, one for `neg_i32`. Boxed, so that the
        /// kind stays as small as its other variants.
        operands: Box<[i32]>,
    },
    /// An argument of a path call does not have the type of the callee's
    /// parameter (decision 0029 §8): an error of the program, reported as
    /// `E0012` (a type mismatch). The innermost stack entry is the callee
    /// that the host looked up, with the span of the path call.
    #[error("argument {index} has type {found}, but the callee expects {expected}")]
    PathCallArgumentType {
        /// Zero-based position of the argument.
        index: usize,
        /// Type of the parameter.
        expected: Type,
        /// Type of the argument's value.
        found: Type,
    },
}

/// An entry of the frame stack of an [`EvaluationError`].
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct FrameInfo {
    /// The function of the frame; `None` for the entry frame (the
    /// evaluation unit) and for a failing call of an intrinsic, which has no
    /// function.
    pub function: Option<FuncId>,
    /// The span of the call terminator that created the frame, or of the
    /// failing intrinsic terminator; `None` for the entry frame and for
    /// calls without a span.
    pub call_span: Option<Span>,
}

/// The message of the refused request `refusal` as an
/// [`EvaluationErrorKind`]: the description of an internal error of the
/// host with the prefix `internal compiler error: `, any other refusal as
/// it is.
fn host_message(refusal: &Refusal) -> String {
    match refusal {
        Refusal::Internal(description) => format!("internal compiler error: {description}"),
        Refusal::HasErrors
        | Refusal::Cycle { .. }
        | Refusal::Denied(_)
        | Refusal::Rejected
        | Refusal::Extern(_) => refusal.to_string(),
    }
}

/// The message of [`EvaluationErrorKind::ArithmeticOverflow`] for the
/// overflow of `intrinsic` with `operands` (decision
/// 0033-core-library-and-prelude, §6): the operation as an expression of
/// its operand values, or the negation of its operand for `neg_i32`.
fn overflow_message(intrinsic: Intrinsic, operands: &[i32]) -> String {
    let operator = match intrinsic {
        Intrinsic::AddI32 => "+",
        Intrinsic::SubI32 => "-",
        Intrinsic::MulI32 => "*",
        Intrinsic::NegI32 => {
            if let [operand] = operands {
                return format!(
                    "arithmetic overflow: the negation of `{operand}` does not fit in `I32`"
                );
            }
            ""
        }
        Intrinsic::ReadEnv
        | Intrinsic::Inject
        | Intrinsic::FieldCount
        | Intrinsic::FieldType
        | Intrinsic::FieldName
        | Intrinsic::SameType
        | Intrinsic::Memoize
        | Intrinsic::OnClassComplete => "",
    };
    match operands {
        [lhs, rhs] if !operator.is_empty() => {
            format!("arithmetic overflow: `{lhs} {operator} {rhs}` does not fit in `I32`")
        }
        // The interpreter records the operands of each arithmetic intrinsic,
        // so this names a malformed record as well as it can.
        _ => format!("arithmetic overflow in `{intrinsic}`"),
    }
}

/// BIR that violates an assumption of the interpreter.
///
/// The interpreter does not re-validate BIR, but it checks every assumption
/// it relies on and reports a violation as this error instead of panicking.
/// The function is the one of the innermost entry of the error's stack.
#[derive(Clone, Copy, PartialEq, Eq, Debug, thiserror::Error)]
pub enum InternalError {
    /// A local is read before it is assigned.
    #[error("read of unassigned local {local}")]
    UnassignedLocal {
        /// The read local.
        local: LocalId,
    },
    /// A stored value does not have the type of its local: the value of an
    /// assignment, a call's return value stored in its destination, or an
    /// argument stored in its parameter.
    #[error("cannot store a value of type {found} in {local} of type {expected}")]
    TypeMismatch {
        /// The assigned local.
        local: LocalId,
        /// Type of the local.
        expected: Type,
        /// Type of the stored value.
        found: Type,
    },
    /// The left side of a path call is not a type value (decision 0029
    /// §8).
    #[error("the left side of a path call has type {}", .value.ty())]
    PathCallLeft {
        /// The value that is not a type.
        value: Value,
    },
    /// The callee of a call is not a function value.
    #[error("cannot call a value of type {}", .callee.ty())]
    NotAFunction {
        /// The value of the callee operand.
        callee: Value,
    },
    /// A value of a step of a class creation is not a type (decision 0022
    /// §3).
    #[error("a class creation got a value of type {}", .value.ty())]
    ClassValue {
        /// The value that is not a type.
        value: Value,
    },
    /// The function has no block with this ID.
    #[error("unknown block {block}")]
    MissingBlock {
        /// The nonexistent block.
        block: BlockId,
    },
    /// The function does not declare this local.
    #[error("unknown local {local}")]
    MissingLocal {
        /// The undeclared local.
        local: LocalId,
    },
    /// An executed block has no terminator.
    #[error("{block} has no terminator")]
    MissingTerminator {
        /// The block without terminator.
        block: BlockId,
    },
    /// A function is called with a different number of arguments than it
    /// has parameters; the entry function is called without arguments.
    #[error("expected {expected} arguments, found {found}")]
    ArgumentCount {
        /// Number of parameters of the function.
        expected: usize,
        /// Number of passed arguments.
        found: usize,
    },
    /// The arguments of a call of an intrinsic do not match the
    /// intrinsic's parameters in number or type.
    #[error("the arguments do not match the parameters of intrinsic {intrinsic}")]
    IntrinsicArguments {
        /// The called intrinsic.
        intrinsic: Intrinsic,
    },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn evaluation_errors_display_their_kind() {
        let error = EvaluationError {
            kind: EvaluationErrorKind::Internal(InternalError::NotAFunction {
                callee: Value::I32(1),
            }),
            stack: Vec::new(),
        };
        assert_eq!(
            error.to_string(),
            "internal compiler error: cannot call a value of type I32"
        );
        let error = EvaluationError {
            kind: EvaluationErrorKind::Host(Refusal::HasErrors),
            stack: Vec::new(),
        };
        assert_eq!(
            error.to_string(),
            "the function or a function it depends on has errors"
        );
        let cases = [
            (
                EvaluationErrorKind::StepBudgetExhausted { budget: 100 },
                "compile-time evaluation exceeded its budget of 100 steps",
            ),
            (
                EvaluationErrorKind::CallDepthExceeded { limit: 1024 },
                "compile-time evaluation exceeded the call depth limit of 1024",
            ),
            (
                EvaluationErrorKind::Host(Refusal::Internal("broken".to_owned())),
                "internal compiler error: broken",
            ),
            (
                EvaluationErrorKind::Mismatch {
                    check: CheckPoint::new(2),
                    expected: Type::Type,
                    found: Type::I32,
                },
                "point2 expected Type, found a value of type I32",
            ),
            (
                EvaluationErrorKind::PathCallArgumentCount {
                    expected: 0,
                    found: 2,
                },
                "the callee takes 0 arguments, but 2 were passed",
            ),
            (
                EvaluationErrorKind::PathCallArgumentType {
                    index: 1,
                    expected: Type::I32,
                    found: Type::Unit,
                },
                "argument 1 has type Unit, but the callee expects I32",
            ),
        ];
        for (kind, text) in cases {
            let error = EvaluationError {
                kind,
                stack: Vec::new(),
            };
            assert_eq!(error.to_string(), text);
        }
    }

    #[test]
    fn overflows_display_the_operation_with_its_operands() {
        let cases = [
            (
                EvaluationErrorKind::ArithmeticOverflow {
                    intrinsic: Intrinsic::AddI32,
                    operands: Box::new([2_147_483_647, 1]),
                },
                "arithmetic overflow: `2147483647 + 1` does not fit in `I32`",
            ),
            (
                EvaluationErrorKind::ArithmeticOverflow {
                    intrinsic: Intrinsic::SubI32,
                    operands: Box::new([-2_147_483_647, 2]),
                },
                "arithmetic overflow: `-2147483647 - 2` does not fit in `I32`",
            ),
            (
                EvaluationErrorKind::ArithmeticOverflow {
                    intrinsic: Intrinsic::MulI32,
                    operands: Box::new([65536, 65536]),
                },
                "arithmetic overflow: `65536 * 65536` does not fit in `I32`",
            ),
            (
                EvaluationErrorKind::ArithmeticOverflow {
                    intrinsic: Intrinsic::NegI32,
                    operands: Box::new([i32::MIN]),
                },
                "arithmetic overflow: the negation of `-2147483648` does not fit in `I32`",
            ),
            // A record whose operands do not fit its intrinsic still names
            // the intrinsic.
            (
                EvaluationErrorKind::ArithmeticOverflow {
                    intrinsic: Intrinsic::NegI32,
                    operands: Box::new([1, 2]),
                },
                "arithmetic overflow in `neg_i32`",
            ),
            (
                EvaluationErrorKind::ArithmeticOverflow {
                    intrinsic: Intrinsic::ReadEnv,
                    operands: Box::new([1, 2]),
                },
                "arithmetic overflow in `read_env`",
            ),
        ];
        for (kind, text) in cases {
            assert_eq!(kind.to_string(), text);
        }
    }

    #[test]
    fn stops_display() {
        let failed = EvaluationError {
            kind: EvaluationErrorKind::StepBudgetExhausted { budget: 3 },
            stack: Vec::new(),
        };
        assert_eq!(
            Stopped::from(failed.clone()),
            Stopped::Failed(failed.clone())
        );
        let cases = [
            (
                Stopped::Failed(failed),
                "compile-time evaluation exceeded its budget of 3 steps",
            ),
            (
                Stopped::Canceled { stack: Vec::new() },
                "compile-time evaluation was canceled",
            ),
            (
                Stopped::Abandoned { stack: Vec::new() },
                "the host abandoned the evaluation",
            ),
        ];
        for (stopped, text) in cases {
            assert_eq!(stopped.to_string(), text);
        }
    }

    #[test]
    fn internal_errors_display() {
        let local = LocalId::new(2);
        let block = BlockId::new(1);
        let cases = [
            (
                InternalError::UnassignedLocal { local },
                "read of unassigned local %2",
            ),
            (
                InternalError::TypeMismatch {
                    local,
                    expected: Type::I32,
                    found: Type::Function(FuncId::new(0)),
                },
                "cannot store a value of type function fn0 in %2 of type I32",
            ),
            (InternalError::MissingBlock { block }, "unknown block bb1"),
            (
                InternalError::PathCallLeft {
                    value: Value::I32(3),
                },
                "the left side of a path call has type I32",
            ),
            (InternalError::MissingLocal { local }, "unknown local %2"),
            (
                InternalError::MissingTerminator { block },
                "bb1 has no terminator",
            ),
            (
                InternalError::ArgumentCount {
                    expected: 1,
                    found: 0,
                },
                "expected 1 arguments, found 0",
            ),
            (
                InternalError::IntrinsicArguments {
                    intrinsic: Intrinsic::ReadEnv,
                },
                "the arguments do not match the parameters of intrinsic read_env",
            ),
        ];
        for (error, text) in cases {
            assert_eq!(error.to_string(), text);
        }
    }
}
