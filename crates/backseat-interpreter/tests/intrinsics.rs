//! Calls of intrinsics (decision 0015 §2, §4, §5): the interpreter executes an intrinsic
//! terminator in one step without a frame, passes the token-sequence handle to the host method
//! of the intrinsic without looking into it, and turns a refused request into a failure whose
//! innermost stack entry is the intrinsic call.
#![cfg(test)]

mod common;

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use backseat_base::Span;
use backseat_interpreter::{
    Capability, EvaluationError, EvaluationErrorKind, ExecutionPolicy, FrameInfo, Host, HostError,
    InternalError, Refusal, Stopped, TokenSequenceHandle, Value, evaluate,
};
use backseat_ir::{
    BasicBlock, BlockId, Constant, FuncId, Function, Intrinsic, LocalId, Operand, SpliceLiteral,
    Statement, Terminator, Type,
};
use common::{ENTRY, span, unsupported, unsupported_splice};

/// A host that serves `read_env` and `inject` with fixed answers and records the requests.
struct EnvHost {
    /// The checked BIR of each function.
    functions: HashMap<FuncId, Rc<Function>>,
    /// The answer to every `read_env` request.
    answer: Result<i32, HostError>,
    /// The handles of the `read_env` requests, in request order.
    requests: RefCell<Vec<TokenSequenceHandle>>,
    /// The answer to every `inject` request.
    injected: Result<(), HostError>,
    /// The handles and call spans of the `inject` requests, in request order.
    injections: RefCell<Vec<(TokenSequenceHandle, Option<Span>)>>,
    /// The handlers and call spans of the `on_class_complete` requests, in request order.
    registrations: RefCell<Vec<(FuncId, Option<Span>)>>,
}

impl EnvHost {
    /// A host without functions that answers `read_env` with `answer` and serves every `inject`.
    fn new(answer: Result<i32, HostError>) -> Self {
        Self {
            functions: HashMap::new(),
            answer,
            requests: RefCell::new(Vec::new()),
            injected: Ok(()),
            injections: RefCell::new(Vec::new()),
            registrations: RefCell::new(Vec::new()),
        }
    }

    /// A host without functions that answers `inject` with `injected`.
    fn injecting(injected: Result<(), HostError>) -> Self {
        Self {
            injected,
            ..Self::new(Ok(0))
        }
    }
}

impl Host for EnvHost {
    fn function(&self, function: FuncId) -> Result<Rc<Function>, HostError> {
        self.functions
            .get(&function)
            .cloned()
            .ok_or_else(|| Refusal::Internal(format!("unknown function {function}")).into())
    }

    fn read_env(&self, name: TokenSequenceHandle) -> Result<i32, HostError> {
        self.requests.borrow_mut().push(name);
        self.answer.clone()
    }

    fn on_class_complete(&self, handler: FuncId, call: Option<Span>) -> Result<(), HostError> {
        self.registrations.borrow_mut().push((handler, call));
        self.injected.clone()
    }

    fn inject(&self, tokens: TokenSequenceHandle, call: Option<Span>) -> Result<(), HostError> {
        self.injections.borrow_mut().push((tokens, call));
        self.injected.clone()
    }
    fn splice(
        &self,
        _literal: SpliceLiteral,
        _values: &[Constant],
    ) -> Result<TokenSequenceHandle, HostError> {
        Err(unsupported_splice().into())
    }
}

/// The handle of the literal `` `{ PORT }` `` in these tests.
const PORT: TokenSequenceHandle = TokenSequenceHandle::new(3);

/// A function `name() ~> I32` that returns `read_env(args)`, called at `span(10)`: the
/// intrinsic terminator stores the result in the return place and continues at `bb1`, which
/// returns.
fn reads(name: &str, args: Vec<Operand>) -> Function {
    let mut function = Function::new(name, [], Type::I32).unwrap();
    function
        .add_block(BasicBlock::with_terminator(
            Vec::new(),
            Terminator::intrinsic(
                Intrinsic::ReadEnv,
                args,
                LocalId::RETURN_PLACE.into(),
                BlockId::new(1),
            )
            .with_span(span(10)),
        ))
        .unwrap();
    function
        .add_block(BasicBlock::with_terminator(
            Vec::new(),
            Terminator::return_(),
        ))
        .unwrap();
    function
}

/// The handle of the literal `` `{ function answer() ~> I32 { 42 } }` `` in these tests.
const ANSWER: TokenSequenceHandle = TokenSequenceHandle::new(5);

/// The unit `comptime@1:1() ~> Unit` of a block `comptime { inject(args); }`, with the call at
/// `span(10)`: the intrinsic terminator stores `unit` in a local and continues at `bb1`, which
/// returns `unit`.
fn injects(args: Vec<Operand>) -> Function {
    calls_unit(Intrinsic::Inject, args)
}

/// The unit `comptime@1:1() ~> Unit` of a block that calls the intrinsic `intrinsic` with `args`
/// at `span(10)`, as [`injects`] does for `inject`.
fn calls_unit(intrinsic: Intrinsic, args: Vec<Operand>) -> Function {
    let mut function = Function::new("comptime@1:1", [], Type::Unit).unwrap();
    let result = function.add_local(Type::Unit).unwrap();
    function
        .add_block(BasicBlock::with_terminator(
            Vec::new(),
            Terminator::intrinsic(intrinsic, args, result.into(), BlockId::new(1))
                .with_span(span(10)),
        ))
        .unwrap();
    function
        .add_block(BasicBlock::with_terminator(
            vec![Statement::assign(
                LocalId::RETURN_PLACE.into(),
                Operand::Copy(result.into()),
            )],
            Terminator::return_(),
        ))
        .unwrap();
    function
}

/// The unit `comptime@1:1() ~> I32` of `comptime read_env(`{ PORT }`)`.
fn unit() -> Function {
    reads("comptime@1:1", vec![Constant::TokenSequence(PORT).into()])
}

/// The stack entry of the intrinsic call of [`reads`].
fn intrinsic_call() -> FrameInfo {
    FrameInfo {
        function: None,
        call_span: Some(span(10)),
    }
}

/// A policy with the default budgets and the step budget `max_steps`.
fn steps(max_steps: u64) -> ExecutionPolicy {
    ExecutionPolicy {
        max_steps,
        ..ExecutionPolicy::default()
    }
}

#[test]
fn an_intrinsic_call_returns_the_answer_of_the_host() {
    let host = EnvHost::new(Ok(8080));
    let result = evaluate(&host, Rc::new(unit()), &ExecutionPolicy::default());
    assert_eq!(result, Ok(Value::I32(8080)));
    // The handle reaches the host unchanged.
    assert_eq!(*host.requests.borrow(), [PORT]);
}

#[test]
fn an_intrinsic_call_costs_one_step_and_pushes_no_frame() {
    // The intrinsic terminator and the `return`: two steps.
    let host = EnvHost::new(Ok(1));
    assert_eq!(
        evaluate(&host, Rc::new(unit()), &steps(2)),
        Ok(Value::I32(1))
    );
    assert_eq!(
        evaluate(&host, Rc::new(unit()), &steps(1)),
        Err(Stopped::Failed(EvaluationError {
            kind: EvaluationErrorKind::StepBudgetExhausted { budget: 1 },
            stack: vec![ENTRY],
        }))
    );
    // Only the entry frame exists, so a call-depth limit of 1 suffices.
    let policy = ExecutionPolicy {
        max_call_depth: 1,
        ..ExecutionPolicy::default()
    };
    assert_eq!(evaluate(&host, Rc::new(unit()), &policy), Ok(Value::I32(1)));
}

#[test]
fn the_grant_set_is_data_that_the_interpreter_ignores() {
    // The interpreter asks the host whatever the policy grants; the host checks the gate.
    let host = EnvHost::new(Ok(5));
    let policy = ExecutionPolicy {
        capabilities: [Capability::ReadEnv("OTHER".to_owned())].into(),
        ..ExecutionPolicy::default()
    };
    assert_eq!(evaluate(&host, Rc::new(unit()), &policy), Ok(Value::I32(5)));
    assert_eq!(*host.requests.borrow(), [PORT]);
}

#[test]
fn a_refused_intrinsic_call_fails_with_the_call_as_innermost_entry() {
    let denied = Refusal::Denied(Capability::ReadEnv("PORT".to_owned()));
    for refusal in [denied, Refusal::Rejected] {
        let host = EnvHost::new(Err(refusal.clone().into()));
        assert_eq!(
            evaluate(&host, Rc::new(unit()), &ExecutionPolicy::default()),
            Err(Stopped::Failed(EvaluationError {
                kind: EvaluationErrorKind::Host(refusal),
                stack: vec![intrinsic_call(), ENTRY],
            }))
        );
    }
}

#[test]
fn a_refused_intrinsic_call_in_a_called_function_lists_its_frame() {
    // The unit calls fn0 at `span(20)`, which calls `read_env`.
    let mut host = EnvHost::new(Err(Refusal::Rejected.into()));
    host.functions.insert(
        FuncId::new(0),
        Rc::new(reads("port", vec![Constant::TokenSequence(PORT).into()])),
    );
    let mut unit = Function::new("comptime@1:1", [], Type::I32).unwrap();
    unit.add_block(BasicBlock::with_terminator(
        Vec::new(),
        Terminator::call(
            FuncId::new(0),
            Vec::new(),
            LocalId::RETURN_PLACE.into(),
            BlockId::new(1),
        )
        .with_span(span(20)),
    ))
    .unwrap();
    unit.add_block(BasicBlock::with_terminator(
        Vec::new(),
        Terminator::return_(),
    ))
    .unwrap();
    let port = FrameInfo {
        function: Some(FuncId::new(0)),
        call_span: Some(span(20)),
    };
    assert_eq!(
        evaluate(&host, Rc::new(unit), &ExecutionPolicy::default()),
        Err(Stopped::Failed(EvaluationError {
            kind: EvaluationErrorKind::Host(Refusal::Rejected),
            stack: vec![intrinsic_call(), port, ENTRY],
        }))
    );
}

#[test]
fn a_canceled_or_abandoned_intrinsic_call_stops_the_evaluation() {
    let host = EnvHost::new(Err(HostError::Canceled));
    assert_eq!(
        evaluate(&host, Rc::new(unit()), &ExecutionPolicy::default()),
        Err(Stopped::Canceled {
            stack: vec![intrinsic_call(), ENTRY],
        })
    );
    let host = EnvHost::new(Err(HostError::Abandoned));
    assert_eq!(
        evaluate(&host, Rc::new(unit()), &ExecutionPolicy::default()),
        Err(Stopped::Abandoned {
            stack: vec![intrinsic_call(), ENTRY],
        })
    );
}

#[test]
fn an_unsupported_intrinsic_is_an_internal_error_of_the_host() {
    // A host without support for the intrinsic refuses it as a compiler bug (decision 0015
    // §5); the evaluation reports it as an internal error.
    let host = EnvHost::new(Err(unsupported(Intrinsic::ReadEnv).into()));
    let error = evaluate(&host, Rc::new(unit()), &ExecutionPolicy::default()).unwrap_err();
    assert_eq!(
        error,
        Stopped::Failed(EvaluationError {
            kind: EvaluationErrorKind::Host(unsupported(Intrinsic::ReadEnv)),
            stack: vec![intrinsic_call(), ENTRY],
        })
    );
    assert_eq!(
        error.to_string(),
        "internal compiler error: read_env is not supported by this host"
    );
}

#[test]
fn the_argument_can_be_copied_from_a_local() {
    // `read_env(make())`: the result of a call lands in a local that the intrinsic copies.
    let mut unit = Function::new("comptime@1:1", [], Type::I32).unwrap();
    let tokens = unit.add_local(Type::TokenSequence).unwrap();
    unit.add_block(BasicBlock::with_terminator(
        vec![Statement::assign(
            tokens.into(),
            Constant::TokenSequence(PORT).into(),
        )],
        Terminator::intrinsic(
            Intrinsic::ReadEnv,
            vec![Operand::Copy(tokens.into())],
            LocalId::RETURN_PLACE.into(),
            BlockId::new(1),
        ),
    ))
    .unwrap();
    unit.add_block(BasicBlock::with_terminator(
        Vec::new(),
        Terminator::return_(),
    ))
    .unwrap();
    let host = EnvHost::new(Ok(7));
    assert_eq!(
        evaluate(&host, Rc::new(unit), &ExecutionPolicy::default()),
        Ok(Value::I32(7))
    );
    assert_eq!(*host.requests.borrow(), [PORT]);
}

#[test]
fn copies_of_unassigned_locals_are_internal_errors() {
    let mut unit = Function::new("comptime@1:1", [], Type::I32).unwrap();
    let local = unit.add_local(Type::I32).unwrap();
    unit.add_block(BasicBlock::with_terminator(
        vec![Statement::assign(
            LocalId::RETURN_PLACE.into(),
            Operand::Copy(local.into()),
        )],
        Terminator::return_(),
    ))
    .unwrap();
    let host = EnvHost::new(Ok(0));
    assert_eq!(
        evaluate(&host, Rc::new(unit), &ExecutionPolicy::default()),
        Err(Stopped::Failed(EvaluationError {
            kind: EvaluationErrorKind::Internal(InternalError::UnassignedLocal { local }),
            stack: vec![ENTRY],
        }))
    );
}

#[test]
fn arguments_that_do_not_match_the_intrinsic_are_internal_errors() {
    let host = EnvHost::new(Ok(0));
    let mismatch = Err(Stopped::Failed(EvaluationError {
        kind: EvaluationErrorKind::Internal(InternalError::IntrinsicArguments {
            intrinsic: Intrinsic::ReadEnv,
        }),
        stack: vec![intrinsic_call(), ENTRY],
    }));
    for args in [
        Vec::new(),
        vec![Constant::I32(1).into()],
        vec![
            Constant::TokenSequence(PORT).into(),
            Constant::TokenSequence(PORT).into(),
        ],
    ] {
        let unit = reads("comptime@1:1", args);
        assert_eq!(
            evaluate(&host, Rc::new(unit), &ExecutionPolicy::default()),
            mismatch
        );
    }
    assert!(host.requests.borrow().is_empty());
}

#[test]
fn a_result_of_the_wrong_type_for_the_destination_is_an_internal_error() {
    // The destination of the call is a token-sequence local, but `read_env` returns an `I32`.
    let mut unit = Function::new("comptime@1:1", [], Type::I32).unwrap();
    let tokens = unit.add_local(Type::TokenSequence).unwrap();
    unit.add_block(BasicBlock::with_terminator(
        Vec::new(),
        Terminator::intrinsic(
            Intrinsic::ReadEnv,
            vec![Constant::TokenSequence(PORT).into()],
            tokens.into(),
            BlockId::new(1),
        ),
    ))
    .unwrap();
    let host = EnvHost::new(Ok(0));
    assert_eq!(
        evaluate(&host, Rc::new(unit), &ExecutionPolicy::default()),
        Err(Stopped::Failed(EvaluationError {
            kind: EvaluationErrorKind::Internal(InternalError::TypeMismatch {
                local: tokens,
                expected: Type::TokenSequence,
                found: Type::I32,
            }),
            stack: vec![ENTRY],
        }))
    );
}

#[test]
fn an_inject_call_passes_the_handle_and_the_call_span_and_returns_unit() {
    let host = EnvHost::injecting(Ok(()));
    let unit = injects(vec![Constant::TokenSequence(ANSWER).into()]);
    assert_eq!(
        evaluate(&host, Rc::new(unit), &ExecutionPolicy::default()),
        Ok(Value::Unit)
    );
    assert_eq!(*host.injections.borrow(), [(ANSWER, Some(span(10)))]);
    assert!(host.requests.borrow().is_empty());
}

#[test]
fn a_refused_inject_call_fails_with_the_call_as_innermost_entry() {
    for refusal in [Refusal::Rejected, unsupported(Intrinsic::Inject)] {
        let host = EnvHost::injecting(Err(refusal.clone().into()));
        let unit = injects(vec![Constant::TokenSequence(ANSWER).into()]);
        assert_eq!(
            evaluate(&host, Rc::new(unit), &ExecutionPolicy::default()),
            Err(Stopped::Failed(EvaluationError {
                kind: EvaluationErrorKind::Host(refusal),
                stack: vec![intrinsic_call(), ENTRY],
            }))
        );
    }
}

#[test]
fn arguments_that_do_not_match_inject_are_internal_errors() {
    let host = EnvHost::injecting(Ok(()));
    for args in [Vec::new(), vec![Constant::I32(1).into()]] {
        assert_eq!(
            evaluate(&host, Rc::new(injects(args)), &ExecutionPolicy::default()),
            Err(Stopped::Failed(EvaluationError {
                kind: EvaluationErrorKind::Internal(InternalError::IntrinsicArguments {
                    intrinsic: Intrinsic::Inject,
                }),
                stack: vec![intrinsic_call(), ENTRY],
            }))
        );
    }
    assert!(host.injections.borrow().is_empty());
}

#[test]
fn a_registration_passes_the_handler_and_the_call_span_and_returns_unit() {
    let host = EnvHost::injecting(Ok(()));
    let unit = calls_unit(
        Intrinsic::OnClassComplete,
        vec![Constant::Function(FuncId::new(4)).into()],
    );
    assert_eq!(
        evaluate(&host, Rc::new(unit), &ExecutionPolicy::default()),
        Ok(Value::Unit)
    );
    assert_eq!(
        *host.registrations.borrow(),
        [(FuncId::new(4), Some(span(10)))]
    );
}

#[test]
fn a_refused_registration_fails_with_the_call_as_innermost_entry() {
    let host = EnvHost::injecting(Err(Refusal::Rejected.into()));
    let unit = calls_unit(
        Intrinsic::OnClassComplete,
        vec![Constant::Function(FuncId::new(0)).into()],
    );
    assert_eq!(
        evaluate(&host, Rc::new(unit), &ExecutionPolicy::default()),
        Err(Stopped::Failed(EvaluationError {
            kind: EvaluationErrorKind::Host(Refusal::Rejected),
            stack: vec![intrinsic_call(), ENTRY],
        }))
    );
}

#[test]
fn arguments_that_do_not_match_on_class_complete_are_internal_errors() {
    let host = EnvHost::injecting(Ok(()));
    for args in [Vec::new(), vec![Constant::I32(1).into()]] {
        assert_eq!(
            evaluate(
                &host,
                Rc::new(calls_unit(Intrinsic::OnClassComplete, args)),
                &ExecutionPolicy::default()
            ),
            Err(Stopped::Failed(EvaluationError {
                kind: EvaluationErrorKind::Internal(InternalError::IntrinsicArguments {
                    intrinsic: Intrinsic::OnClassComplete,
                }),
                stack: vec![intrinsic_call(), ENTRY],
            }))
        );
    }
    assert!(host.registrations.borrow().is_empty());
}
