//! Evaluation of hand-built BIR through a test host: results, calls, host errors with
//! their frame stack, internal errors, deep call chains, and the execution policy (step
//! budget, call-depth limit and cancellation).
#![cfg(test)]

mod common;

use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap};
use std::rc::Rc;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;

use backseat_base::Span;
use backseat_interpreter::{
    CancellationFlag, EvaluationError, EvaluationErrorKind, ExecutionPolicy, FrameInfo, Host,
    HostError, InternalError, Refusal, Stopped, TokenSequenceHandle, Value, evaluate,
    evaluate_counted,
};
use backseat_ir::{
    BasicBlock, BlockId, Constant, FuncId, Function, Intrinsic, LocalId, Operand, SpliceLiteral,
    Statement, Terminator, TerminatorKind, Type,
};
use common::{ENTRY, span, unsupported, unsupported_splice};

/// A host over a fixed table of functions and refusals, which records the requests.
#[derive(Default)]
struct TestHost {
    /// The answer for each function.
    functions: HashMap<FuncId, Result<Rc<Function>, HostError>>,
    /// The requested functions, in request order.
    requests: RefCell<Vec<FuncId>>,
}

impl TestHost {
    /// Makes `function` the checked BIR of `id`.
    fn add(&mut self, id: u32, function: Function) {
        self.functions
            .insert(FuncId::new(id), Ok(Rc::new(function)));
    }

    /// Makes the host refuse requests of `id` with `error`.
    fn refuse(&mut self, id: u32, error: HostError) {
        self.functions.insert(FuncId::new(id), Err(error));
    }

    /// The requested functions, in request order.
    fn requests(&self) -> Vec<FuncId> {
        self.requests.borrow().clone()
    }
}

impl Host for TestHost {
    fn function(&self, function: FuncId) -> Result<Rc<Function>, HostError> {
        self.requests.borrow_mut().push(function);
        self.functions.get(&function).cloned().unwrap_or_else(|| {
            Err(Refusal::Internal(format!("unknown function {function}")).into())
        })
    }
    fn read_env(&self, _name: TokenSequenceHandle) -> Result<i32, HostError> {
        Err(unsupported(Intrinsic::ReadEnv).into())
    }
    fn inject(&self, _tokens: TokenSequenceHandle, _call: Option<Span>) -> Result<(), HostError> {
        Err(unsupported(Intrinsic::Inject).into())
    }
    fn splice(
        &self,
        _literal: SpliceLiteral,
        _values: &[Constant],
    ) -> Result<TokenSequenceHandle, HostError> {
        Err(unsupported_splice().into())
    }
}

/// A function `() ~> I32` that returns `value`.
fn returns(name: &str, value: i32) -> Function {
    let mut function = Function::new(name, [], Type::I32).unwrap();
    function
        .add_block(BasicBlock::with_terminator(
            vec![Statement::assign(
                LocalId::RETURN_PLACE.into(),
                Constant::I32(value).into(),
            )],
            Terminator::return_(),
        ))
        .unwrap();
    function
}

/// A function `() ~> I32` that returns the result of calling `callee` with `args` by a
/// call terminator with `call_span`.
fn calls(name: &str, callee: u32, args: Vec<Operand>, call_span: Span) -> Function {
    let mut function = Function::new(name, [], Type::I32).unwrap();
    function
        .add_block(BasicBlock::with_terminator(
            Vec::new(),
            Terminator::call(
                FuncId::new(callee),
                args,
                LocalId::RETURN_PLACE.into(),
                BlockId::new(1),
            )
            .with_span(call_span),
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

/// The stack entry of a frame of `function` created by the call with `call_span`.
fn frame(function: u32, call_span: Span) -> FrameInfo {
    FrameInfo {
        function: Some(FuncId::new(function)),
        call_span: Some(call_span),
    }
}

/// An internal error with `stack`.
fn internal(error: InternalError, stack: Vec<FrameInfo>) -> Stopped {
    Stopped::Failed(EvaluationError {
        kind: EvaluationErrorKind::Internal(error),
        stack,
    })
}

#[test]
fn reference_program_main_evaluates_to_42() {
    // `answer` (fn0) returns 42, `main` (fn1) returns `answer()`.
    let mut host = TestHost::default();
    host.add(0, returns("answer", 42));
    host.add(1, calls("main", 0, Vec::new(), span(1)));
    let main = host.functions[&FuncId::new(1)].clone().unwrap();
    assert_eq!(
        evaluate(&host, Rc::clone(&main), &ExecutionPolicy::default()),
        Ok(Value::I32(42))
    );
    assert_eq!(host.requests(), [FuncId::new(0)]);
}

/// A host that records, on each request, how many references to `entry` exist.
struct EntryCountingHost {
    /// The host that answers the requests.
    inner: TestHost,
    /// The entry whose references are counted.
    entry: Rc<Function>,
    /// The strong count of `entry` at each request.
    counts: RefCell<Vec<usize>>,
}

impl Host for EntryCountingHost {
    fn function(&self, function: FuncId) -> Result<Rc<Function>, HostError> {
        self.counts.borrow_mut().push(Rc::strong_count(&self.entry));
        self.inner.function(function)
    }
    fn read_env(&self, name: TokenSequenceHandle) -> Result<i32, HostError> {
        self.inner.read_env(name)
    }
    fn inject(&self, tokens: TokenSequenceHandle, call: Option<Span>) -> Result<(), HostError> {
        self.inner.inject(tokens, call)
    }
    fn splice(
        &self,
        literal: SpliceLiteral,
        values: &[Constant],
    ) -> Result<TokenSequenceHandle, HostError> {
        self.inner.splice(literal, values)
    }
}

#[test]
fn the_entry_frame_executes_the_passed_entry_without_a_copy() {
    // The entry calls fn0. While the host serves the call, the entry is referenced by the
    // test, by the host and by the evaluation, whose entry frame holds the passed `Rc`
    // itself. With a copy of the function, only the test and the host would reference it.
    let (inner, unit) = chain(1);
    let unit = Rc::new(unit);
    let host = EntryCountingHost {
        inner,
        entry: Rc::clone(&unit),
        counts: RefCell::new(Vec::new()),
    };
    assert_eq!(
        evaluate(&host, Rc::clone(&unit), &ExecutionPolicy::default()),
        Ok(Value::I32(42))
    );
    let counts = host.counts.borrow().clone();
    assert_eq!(counts.len(), 1);
    assert!(counts.iter().all(|&count| count > 2), "{counts:?}");
    // The evaluation releases the entry when it returns.
    assert_eq!(Rc::strong_count(&unit), 2);
}

#[test]
fn entry_without_calls_requests_nothing() {
    let host = TestHost::default();
    assert_eq!(
        evaluate(
            &host,
            Rc::new(returns("unit", -7)),
            &ExecutionPolicy::default()
        ),
        Ok(Value::I32(-7))
    );
    assert_eq!(host.requests(), Vec::<FuncId>::new());
}

#[test]
fn entry_may_return_a_function_value() {
    let mut unit = Function::new("unit", [], Type::Function(FuncId::new(3))).unwrap();
    unit.add_block(BasicBlock::with_terminator(
        vec![Statement::assign(
            LocalId::RETURN_PLACE.into(),
            Constant::Function(FuncId::new(3)).into(),
        )],
        Terminator::return_(),
    ))
    .unwrap();
    let host = TestHost::default();
    assert_eq!(
        evaluate(&host, Rc::new(unit), &ExecutionPolicy::default()),
        Ok(Value::Function(FuncId::new(3)))
    );
    // A function value is not a call: the function is not requested.
    assert_eq!(host.requests(), Vec::<FuncId>::new());
}

#[test]
fn unit_functions_return_the_unit_value_into_unit_locals() {
    // fn0(%1: Unit) ~> Unit returns `const unit`. The entry passes the unit value to it,
    // discards its result in a unit local, and then returns `const unit` itself.
    let mut callee = Function::new("nothing", [Type::Unit], Type::Unit).unwrap();
    callee
        .add_block(BasicBlock::with_terminator(
            vec![Statement::assign(
                LocalId::RETURN_PLACE.into(),
                Constant::Unit.into(),
            )],
            Terminator::return_(),
        ))
        .unwrap();
    let mut host = TestHost::default();
    host.add(0, callee);
    let mut unit = Function::new("unit", [], Type::Unit).unwrap();
    let discarded = unit.add_local(Type::Unit).unwrap();
    unit.add_block(BasicBlock::with_terminator(
        Vec::new(),
        Terminator::call(
            FuncId::new(0),
            vec![Constant::Unit.into()],
            discarded.into(),
            BlockId::new(1),
        ),
    ))
    .unwrap();
    unit.add_block(BasicBlock::with_terminator(
        vec![Statement::assign(
            LocalId::RETURN_PLACE.into(),
            Constant::Unit.into(),
        )],
        Terminator::return_(),
    ))
    .unwrap();
    assert_eq!(
        evaluate(&host, Rc::new(unit), &ExecutionPolicy::default()),
        Ok(Value::Unit)
    );
    assert_eq!(host.requests(), [FuncId::new(0)]);
}

#[test]
fn unit_values_in_places_of_other_types_are_internal_errors() {
    // `%0: I32 = const unit`.
    let mut unit = Function::new("unit", [], Type::I32).unwrap();
    unit.add_block(BasicBlock::with_terminator(
        vec![Statement::assign(
            LocalId::RETURN_PLACE.into(),
            Constant::Unit.into(),
        )],
        Terminator::return_(),
    ))
    .unwrap();
    assert_eq!(
        evaluate(
            &TestHost::default(),
            Rc::new(unit),
            &ExecutionPolicy::default()
        ),
        Err(internal(
            InternalError::TypeMismatch {
                local: LocalId::RETURN_PLACE,
                expected: Type::I32,
                found: Type::Unit,
            },
            vec![ENTRY]
        ))
    );
}

#[test]
fn nested_calls_return_into_their_callers() {
    // The entry calls fn0 into a local and then fn1 into the return place; fn0 calls
    // fn2, so the frames go two deep and the callers continue after each return.
    let mut host = TestHost::default();
    host.add(0, calls("outer", 2, Vec::new(), span(10)));
    host.add(1, returns("second", 5));
    host.add(2, returns("inner", 4));
    let mut unit = Function::new("unit", [], Type::I32).unwrap();
    let first = unit.add_local(Type::I32).unwrap();
    unit.add_block(BasicBlock::with_terminator(
        Vec::new(),
        Terminator::call(FuncId::new(0), Vec::new(), first.into(), BlockId::new(1)),
    ))
    .unwrap();
    unit.add_block(BasicBlock::with_terminator(
        Vec::new(),
        Terminator::call(
            FuncId::new(1),
            Vec::new(),
            LocalId::RETURN_PLACE.into(),
            BlockId::new(2),
        ),
    ))
    .unwrap();
    unit.add_block(BasicBlock::with_terminator(
        Vec::new(),
        Terminator::return_(),
    ))
    .unwrap();
    assert_eq!(
        evaluate(&host, Rc::new(unit), &ExecutionPolicy::default()),
        Ok(Value::I32(5))
    );
    assert_eq!(
        host.requests(),
        [FuncId::new(0), FuncId::new(2), FuncId::new(1)]
    );
}

#[test]
fn arguments_are_passed_to_parameters() {
    // fn0(%1: I32) returns 3 regardless of its argument.
    let mut callee = Function::new("f", [Type::I32], Type::I32).unwrap();
    callee
        .add_block(BasicBlock::with_terminator(
            vec![Statement::assign(
                LocalId::RETURN_PLACE.into(),
                Constant::I32(3).into(),
            )],
            Terminator::return_(),
        ))
        .unwrap();
    let mut host = TestHost::default();
    host.add(0, callee);
    let unit = calls("unit", 0, vec![Constant::I32(1).into()], span(1));
    assert_eq!(
        evaluate(&host, Rc::new(unit), &ExecutionPolicy::default()),
        Ok(Value::I32(3))
    );
}

#[test]
fn deep_call_chains_do_not_use_the_rust_stack() {
    // fn0 calls fn1, …, which calls fn(N-1), which returns 42: N frames deep below the
    // entry frame, so the call-depth limit is raised to N + 1. The evaluation runs on a
    // thread with a small stack, which a Rust recursion per Backseat call would overflow
    // long before this depth.
    const DEPTH: u32 = 100_000;
    let result = thread::Builder::new()
        .stack_size(64 * 1024)
        .spawn(|| {
            let mut host = TestHost::default();
            for id in 0..DEPTH - 1 {
                host.add(id, calls("link", id + 1, Vec::new(), span(1)));
            }
            host.add(DEPTH - 1, returns("last", 42));
            let unit = calls("unit", 0, Vec::new(), span(2));
            let policy = ExecutionPolicy {
                max_call_depth: DEPTH + 1,
                ..ExecutionPolicy::default()
            };
            (
                evaluate(&host, Rc::new(unit), &policy),
                host.requests().len(),
            )
        })
        .unwrap()
        .join()
        .unwrap();
    assert_eq!(result, (Ok(Value::I32(42)), DEPTH as usize));
}

#[test]
fn host_errors_stop_the_evaluation_with_the_failing_call_innermost() {
    // The entry calls fn0 at span 1, fn0 calls fn1 at span 2, and fn1 calls fn2 at
    // span 3, which the host refuses. An extern function is refused like any other function
    // (decision 0017-first-output-slice, §7).
    let refusals = [
        Refusal::HasErrors,
        Refusal::Cycle {
            chain: vec![FuncId::new(2), FuncId::new(2)],
        },
        Refusal::Internal("broken".to_owned()),
        Refusal::Extern(FuncId::new(2)),
    ];
    for refusal in refusals {
        let mut host = TestHost::default();
        host.add(0, calls("f", 1, Vec::new(), span(2)));
        host.add(1, calls("g", 2, Vec::new(), span(3)));
        host.refuse(2, HostError::Refused(refusal.clone()));
        let unit = calls("unit", 0, Vec::new(), span(1));
        assert_eq!(
            evaluate(&host, Rc::new(unit), &ExecutionPolicy::default()),
            Err(failed(
                EvaluationErrorKind::Host(refusal),
                vec![
                    frame(2, span(3)),
                    frame(1, span(2)),
                    frame(0, span(1)),
                    ENTRY
                ],
            ))
        );
    }
}

#[test]
fn unknown_functions_are_host_errors() {
    let host = TestHost::default();
    let unit = calls("unit", 9, Vec::new(), span(1));
    assert_eq!(
        evaluate(&host, Rc::new(unit), &ExecutionPolicy::default()),
        Err(failed(
            EvaluationErrorKind::Host(Refusal::Internal("unknown function fn9".to_owned())),
            vec![frame(9, span(1)), ENTRY]
        ))
    );
}

#[test]
fn reading_an_unassigned_return_place_is_an_internal_error() {
    // fn0 returns without assigning `%0`.
    let mut callee = Function::new("f", [], Type::I32).unwrap();
    callee
        .add_block(BasicBlock::with_terminator(
            Vec::new(),
            Terminator::return_(),
        ))
        .unwrap();
    let mut host = TestHost::default();
    host.add(0, callee);
    let unit = calls("unit", 0, Vec::new(), span(1));
    assert_eq!(
        evaluate(&host, Rc::new(unit), &ExecutionPolicy::default()),
        Err(internal(
            InternalError::UnassignedLocal {
                local: LocalId::RETURN_PLACE
            },
            vec![frame(0, span(1)), ENTRY]
        ))
    );
}

#[test]
fn storing_a_value_of_another_type_is_an_internal_error() {
    // The entry assigns a function value to its `I32` return place.
    let mut unit = Function::new("unit", [], Type::I32).unwrap();
    unit.add_block(BasicBlock::with_terminator(
        vec![Statement::assign(
            LocalId::RETURN_PLACE.into(),
            Constant::Function(FuncId::new(0)).into(),
        )],
        Terminator::return_(),
    ))
    .unwrap();
    assert_eq!(
        evaluate(
            &TestHost::default(),
            Rc::new(unit),
            &ExecutionPolicy::default()
        ),
        Err(internal(
            InternalError::TypeMismatch {
                local: LocalId::RETURN_PLACE,
                expected: Type::I32,
                found: Type::Function(FuncId::new(0)),
            },
            vec![ENTRY]
        ))
    );
}

#[test]
fn returning_into_a_destination_of_another_type_is_an_internal_error() {
    // fn0 returns an `I32`, which the entry stores in a local of a function type; the
    // callee's frame is already popped.
    let mut host = TestHost::default();
    host.add(0, returns("f", 1));
    let mut unit = Function::new("unit", [], Type::I32).unwrap();
    let local = unit.add_local(Type::Function(FuncId::new(0))).unwrap();
    unit.add_block(BasicBlock::with_terminator(
        Vec::new(),
        Terminator::call(FuncId::new(0), Vec::new(), local.into(), BlockId::new(1)),
    ))
    .unwrap();
    assert_eq!(
        evaluate(&host, Rc::new(unit), &ExecutionPolicy::default()),
        Err(internal(
            InternalError::TypeMismatch {
                local,
                expected: Type::Function(FuncId::new(0)),
                found: Type::I32,
            },
            vec![ENTRY]
        ))
    );
}

#[test]
fn arguments_of_another_type_are_internal_errors_of_the_call() {
    let mut host = TestHost::default();
    host.add(0, Function::new("f", [Type::I32], Type::I32).unwrap());
    let unit = calls(
        "unit",
        0,
        vec![Constant::Function(FuncId::new(0)).into()],
        span(1),
    );
    assert_eq!(
        evaluate(&host, Rc::new(unit), &ExecutionPolicy::default()),
        Err(internal(
            InternalError::TypeMismatch {
                local: LocalId::new(1),
                expected: Type::I32,
                found: Type::Function(FuncId::new(0)),
            },
            vec![frame(0, span(1)), ENTRY]
        ))
    );
}

#[test]
fn calling_a_non_function_value_is_an_internal_error() {
    // No callee exists, so the stack starts with the calling frame.
    let mut unit = Function::new("unit", [], Type::I32).unwrap();
    unit.add_block(BasicBlock::with_terminator(
        Vec::new(),
        Terminator::new(TerminatorKind::Call {
            callee: Constant::I32(0).into(),
            args: Vec::new(),
            destination: LocalId::RETURN_PLACE.into(),
            target: BlockId::new(1),
        }),
    ))
    .unwrap();
    let host = TestHost::default();
    assert_eq!(
        evaluate(&host, Rc::new(unit), &ExecutionPolicy::default()),
        Err(internal(
            InternalError::NotAFunction {
                callee: Value::I32(0)
            },
            vec![ENTRY]
        ))
    );
    assert_eq!(host.requests(), Vec::<FuncId>::new());

    // Calling the unit value fails the same way.
    let mut unit = Function::new("unit", [], Type::Unit).unwrap();
    unit.add_block(BasicBlock::with_terminator(
        Vec::new(),
        Terminator::new(TerminatorKind::Call {
            callee: Constant::Unit.into(),
            args: Vec::new(),
            destination: LocalId::RETURN_PLACE.into(),
            target: BlockId::new(1),
        }),
    ))
    .unwrap();
    assert_eq!(
        evaluate(&host, Rc::new(unit), &ExecutionPolicy::default()),
        Err(internal(
            InternalError::NotAFunction {
                callee: Value::Unit
            },
            vec![ENTRY]
        ))
    );
}

#[test]
fn missing_blocks_are_internal_errors() {
    // A function without blocks has no entry block.
    let mut host = TestHost::default();
    host.add(0, Function::new("f", [], Type::I32).unwrap());
    let unit = calls("unit", 0, Vec::new(), span(1));
    assert_eq!(
        evaluate(&host, Rc::new(unit), &ExecutionPolicy::default()),
        Err(internal(
            InternalError::MissingBlock {
                block: BlockId::ENTRY
            },
            vec![frame(0, span(1)), ENTRY]
        ))
    );

    // A call's target block does not exist; the caller continues there after the
    // callee returned.
    let mut host = TestHost::default();
    host.add(0, returns("f", 1));
    let mut unit = Function::new("unit", [], Type::I32).unwrap();
    unit.add_block(BasicBlock::with_terminator(
        Vec::new(),
        Terminator::call(
            FuncId::new(0),
            Vec::new(),
            LocalId::RETURN_PLACE.into(),
            BlockId::new(7),
        ),
    ))
    .unwrap();
    assert_eq!(
        evaluate(&host, Rc::new(unit), &ExecutionPolicy::default()),
        Err(internal(
            InternalError::MissingBlock {
                block: BlockId::new(7)
            },
            vec![ENTRY]
        ))
    );
}

#[test]
fn missing_locals_are_internal_errors() {
    let mut unit = Function::new("unit", [], Type::I32).unwrap();
    unit.add_block(BasicBlock::with_terminator(
        vec![Statement::assign(
            LocalId::new(4).into(),
            Constant::I32(1).into(),
        )],
        Terminator::return_(),
    ))
    .unwrap();
    assert_eq!(
        evaluate(
            &TestHost::default(),
            Rc::new(unit),
            &ExecutionPolicy::default()
        ),
        Err(internal(
            InternalError::MissingLocal {
                local: LocalId::new(4)
            },
            vec![ENTRY]
        ))
    );
}

#[test]
fn blocks_without_terminator_are_internal_errors() {
    let mut unit = Function::new("unit", [], Type::I32).unwrap();
    unit.add_block(BasicBlock::new()).unwrap();
    assert_eq!(
        evaluate(
            &TestHost::default(),
            Rc::new(unit),
            &ExecutionPolicy::default()
        ),
        Err(internal(
            InternalError::MissingTerminator {
                block: BlockId::ENTRY
            },
            vec![ENTRY]
        ))
    );
}

#[test]
fn wrong_argument_counts_are_internal_errors() {
    // A call passes no argument to a function with one parameter.
    let mut host = TestHost::default();
    host.add(0, Function::new("f", [Type::I32], Type::I32).unwrap());
    let unit = calls("unit", 0, Vec::new(), span(1));
    assert_eq!(
        evaluate(&host, Rc::new(unit), &ExecutionPolicy::default()),
        Err(internal(
            InternalError::ArgumentCount {
                expected: 1,
                found: 0
            },
            vec![frame(0, span(1)), ENTRY]
        ))
    );

    // The entry is evaluated without arguments.
    let entry = Function::new("unit", [Type::I32, Type::I32], Type::I32).unwrap();
    assert_eq!(
        evaluate(
            &TestHost::default(),
            Rc::new(entry),
            &ExecutionPolicy::default()
        ),
        Err(internal(
            InternalError::ArgumentCount {
                expected: 2,
                found: 0
            },
            vec![ENTRY]
        ))
    );
}

/// A host for a chain of `links` functions: fn0 calls fn1 at `span(2)`, …, and the last
/// one returns 42. Returns the host and an entry that calls fn0 at `span(1)`.
///
/// The evaluation executes `2 * links + 2` steps: the entry's call and return, a call
/// and a return per link but the last, and the last link's assignment and return.
fn chain(links: u32) -> (TestHost, Function) {
    let mut host = TestHost::default();
    for id in 0..links - 1 {
        host.add(id, calls("link", id + 1, Vec::new(), span(2)));
    }
    host.add(links - 1, returns("last", 42));
    (host, calls("unit", 0, Vec::new(), span(1)))
}

/// A policy with the given limits and a fresh cancellation flag.
///
/// Its nesting limit of evaluations is `0`: the interpreter ignores it, so
/// that every test here also checks that a single evaluation runs anyway.
fn policy(max_steps: u64, max_call_depth: u32) -> ExecutionPolicy {
    ExecutionPolicy {
        max_steps,
        max_call_depth,
        max_evaluation_nesting: 0,
        cancellation: CancellationFlag::default(),
        capabilities: BTreeSet::new(),
    }
}

/// The stop of an evaluation that failed with `kind` and `stack`.
fn failed(kind: EvaluationErrorKind, stack: Vec<FrameInfo>) -> Stopped {
    Stopped::Failed(EvaluationError { kind, stack })
}

#[test]
fn unbounded_recursion_stops_at_the_call_depth_limit() {
    // fn0 calls itself at span 2; the entry calls fn0 at span 1 (decision 0011, example
    // "Endless recursion"). The entry frame and 1023 frames of fn0 fill the default
    // limit of 1024, so the next call fails and is the innermost entry of the stack.
    let mut host = TestHost::default();
    host.add(0, calls("f", 0, Vec::new(), span(2)));
    let unit = calls("unit", 0, Vec::new(), span(1));
    let mut stack = vec![frame(0, span(2)); 1023];
    stack.extend([frame(0, span(1)), ENTRY]);
    assert_eq!(
        evaluate(&host, Rc::new(unit), &ExecutionPolicy::default()),
        Err(failed(
            EvaluationErrorKind::CallDepthExceeded { limit: 1024 },
            stack
        ))
    );
    // The failing call does not request its callee.
    assert_eq!(host.requests().len(), 1023);
}

#[test]
fn the_call_depth_limit_counts_the_entry_frame() {
    // Three links and the entry need four frames.
    let (host, unit) = chain(3);
    assert_eq!(
        evaluate(&host, Rc::new(unit), &policy(1000, 4)),
        Ok(Value::I32(42))
    );

    let (host, unit) = chain(3);
    assert_eq!(
        evaluate(&host, Rc::new(unit), &policy(1000, 3)),
        Err(failed(
            EvaluationErrorKind::CallDepthExceeded { limit: 3 },
            vec![
                frame(2, span(2)),
                frame(1, span(2)),
                frame(0, span(1)),
                ENTRY
            ]
        ))
    );
    assert_eq!(host.requests(), [FuncId::new(0), FuncId::new(1)]);
}

#[test]
fn a_call_depth_limit_of_zero_fails_at_the_entry_frame() {
    let host = TestHost::default();
    assert_eq!(
        evaluate(&host, Rc::new(returns("unit", 1)), &policy(1000, 0)),
        Err(failed(
            EvaluationErrorKind::CallDepthExceeded { limit: 0 },
            vec![ENTRY]
        ))
    );
    // A limit of 1 allows the entry frame, but no call.
    assert_eq!(
        evaluate(&host, Rc::new(returns("unit", 1)), &policy(1000, 1)),
        Ok(Value::I32(1))
    );
    let (host, unit) = chain(1);
    assert_eq!(
        evaluate(&host, Rc::new(unit), &policy(1000, 1)),
        Err(failed(
            EvaluationErrorKind::CallDepthExceeded { limit: 1 },
            vec![frame(0, span(1)), ENTRY]
        ))
    );
    assert_eq!(host.requests(), Vec::<FuncId>::new());
}

#[test]
fn a_call_chain_longer_than_the_step_budget_stops_at_the_budget() {
    // 200 links with a budget of 100 steps: the entry's call and the calls of fn0 to
    // fn98 use up the budget, so the call of fn99 is not executed. The stack holds the
    // active frames and no failing call.
    let (host, unit) = chain(200);
    let mut stack: Vec<FrameInfo> = (1..100).rev().map(|id| frame(id, span(2))).collect();
    stack.extend([frame(0, span(1)), ENTRY]);
    assert_eq!(
        evaluate(&host, Rc::new(unit), &policy(100, 1024)),
        Err(failed(
            EvaluationErrorKind::StepBudgetExhausted { budget: 100 },
            stack
        ))
    );
    assert_eq!(host.requests().len(), 100);
}

#[test]
fn an_evaluation_may_use_exactly_its_step_budget() {
    // 50 links need 102 steps; the last one is the entry's return.
    let (host, unit) = chain(50);
    assert_eq!(
        evaluate(&host, Rc::new(unit), &policy(102, 1024)),
        Ok(Value::I32(42))
    );
    let (host, unit) = chain(50);
    assert_eq!(
        evaluate(&host, Rc::new(unit), &policy(101, 1024)),
        Err(failed(
            EvaluationErrorKind::StepBudgetExhausted { budget: 101 },
            vec![ENTRY]
        ))
    );
}

#[test]
fn a_counted_evaluation_returns_the_steps_it_executed_also_when_it_fails() {
    // Decision 0034, §6: the runs of one use share a budget, so the caller needs the steps of
    // each run. 50 links need 102 steps; with 101, all 101 are spent.
    let (host, unit) = chain(50);
    assert_eq!(
        evaluate_counted(&host, Rc::new(unit), &policy(1000, 1024)),
        (Ok(Value::I32(42)), 102)
    );
    let (host, unit) = chain(50);
    assert_eq!(
        evaluate_counted(&host, Rc::new(unit), &policy(101, 1024)),
        (
            Err(failed(
                EvaluationErrorKind::StepBudgetExhausted { budget: 101 },
                vec![ENTRY]
            )),
            101
        )
    );
    // A call-depth limit of zero fails before the first step.
    let host = TestHost::default();
    let (result, steps) = evaluate_counted(&host, Rc::new(returns("unit", 1)), &policy(1000, 0));
    assert!(result.is_err());
    assert_eq!(steps, 0);
}

#[test]
fn a_step_budget_of_zero_fails_before_the_first_step() {
    let (host, unit) = chain(1);
    assert_eq!(
        evaluate(&host, Rc::new(unit), &policy(0, 1024)),
        Err(failed(
            EvaluationErrorKind::StepBudgetExhausted { budget: 0 },
            vec![ENTRY]
        ))
    );
    assert_eq!(host.requests(), Vec::<FuncId>::new());
}

#[test]
fn a_canceled_flag_stops_the_evaluation_before_its_first_step() {
    let (host, unit) = chain(1);
    let unit = Rc::new(unit);
    // Cancellation is checked before the step budget.
    let canceled = policy(0, 1024);
    canceled.cancellation.cancel();
    assert_eq!(
        evaluate(&host, Rc::clone(&unit), &canceled),
        Err(Stopped::Canceled { stack: vec![ENTRY] })
    );
    assert_eq!(host.requests(), Vec::<FuncId>::new());

    // After a reset, evaluations with the flag run again.
    canceled.cancellation.reset();
    let reset = ExecutionPolicy {
        max_steps: 1000,
        ..canceled
    };
    assert_eq!(evaluate(&host, unit, &reset), Ok(Value::I32(42)));
}

/// A host that, on each request, notifies `requested` and then blocks until `resume`
/// receives a message before it answers like `inner`.
struct BlockingHost {
    /// The host that answers the requests.
    inner: TestHost,
    /// Notified when a request arrives.
    requested: Sender<()>,
    /// Waited on before a request is answered.
    resume: Receiver<()>,
}

impl Host for BlockingHost {
    fn function(&self, function: FuncId) -> Result<Rc<Function>, HostError> {
        self.requested.send(()).unwrap();
        self.resume.recv().unwrap();
        self.inner.function(function)
    }
    fn read_env(&self, name: TokenSequenceHandle) -> Result<i32, HostError> {
        self.inner.read_env(name)
    }
    fn inject(&self, tokens: TokenSequenceHandle, call: Option<Span>) -> Result<(), HostError> {
        self.inner.inject(tokens, call)
    }
    fn splice(
        &self,
        literal: SpliceLiteral,
        values: &[Constant],
    ) -> Result<TokenSequenceHandle, HostError> {
        self.inner.splice(literal, values)
    }
}

#[test]
fn cancellation_from_another_thread_stops_a_running_evaluation() {
    // While the evaluation is inside the host request for fn0, another thread cancels
    // it. The call completes, and the evaluation stops before its next step, the first
    // one of fn0.
    let (inner, unit) = chain(1);
    let (requested_sender, requested) = mpsc::channel();
    let (resume, resume_receiver) = mpsc::channel();
    let host = BlockingHost {
        inner,
        requested: requested_sender,
        resume: resume_receiver,
    };
    let policy = ExecutionPolicy::default();
    let flag = policy.cancellation.clone();
    let result = thread::scope(|scope| {
        scope.spawn(move || {
            requested.recv().unwrap();
            assert!(!flag.is_canceled());
            flag.cancel();
            resume.send(()).unwrap();
        });
        evaluate(&host, Rc::new(unit), &policy)
    });
    assert_eq!(
        result,
        Err(Stopped::Canceled {
            stack: vec![frame(0, span(1)), ENTRY]
        })
    );
    assert_eq!(host.inner.requests(), [FuncId::new(0)]);
}

#[test]
fn a_canceled_host_request_stops_the_evaluation_like_the_flag() {
    // The host refuses fn0 because the analysis was canceled while it served the request.
    // The evaluation stops with the same error and stack as when the flag is set during
    // the request (see above): the failing call is the innermost entry.
    let (mut host, unit) = chain(1);
    host.refuse(0, HostError::Canceled);
    let policy = ExecutionPolicy::default();
    assert_eq!(
        evaluate(&host, Rc::new(unit), &policy),
        Err(Stopped::Canceled {
            stack: vec![frame(0, span(1)), ENTRY]
        })
    );
    assert!(!policy.cancellation.is_canceled());
    assert_eq!(host.requests(), [FuncId::new(0)]);
}

#[test]
fn an_abandoned_host_request_stops_the_evaluation() {
    // The host abandons the evaluation when it is asked for fn1, inside fn0: the
    // evaluation stops with its own kind, not a cancellation, and the failing call is
    // the innermost stack entry, as for other refused requests.
    let (mut host, unit) = chain(2);
    host.refuse(1, HostError::Abandoned);
    let policy = ExecutionPolicy::default();
    assert_eq!(
        evaluate(&host, Rc::new(unit), &policy),
        Err(Stopped::Abandoned {
            stack: vec![frame(1, span(2)), frame(0, span(1)), ENTRY]
        })
    );
    assert!(!policy.cancellation.is_canceled());
    assert_eq!(host.requests(), [FuncId::new(0), FuncId::new(1)]);
}
