//! Evaluation of hand-built BIR through a test host: results, calls, host errors with
//! their frame stack, internal errors and deep call chains.
#![cfg(test)]

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use backseat_base::{SourceMap, Span, TextRange, TextSize};
use backseat_interpreter::{
    EvaluationError, EvaluationErrorKind, FrameInfo, Host, HostError, InternalError, Value,
    evaluate,
};
use backseat_ir::{
    BasicBlock, BlockId, Constant, FuncId, Function, LocalId, Operand, Statement, Terminator,
    TerminatorKind, Type,
};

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
        self.functions
            .get(&function)
            .cloned()
            .unwrap_or_else(|| Err(HostError::Internal(format!("unknown function {function}"))))
    }
}

/// Distinct spans in one file: `span(n)` covers the bytes `n..n + 1`.
fn span(n: u32) -> Span {
    let mut sources = SourceMap::new();
    let file = sources.add("test.bs", "x".repeat(100)).unwrap();
    Span::new(file, TextRange::new(TextSize::new(n), TextSize::new(n + 1)))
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

/// The entry of the stack for the entry frame.
const ENTRY: FrameInfo = FrameInfo {
    function: None,
    call_span: None,
};

/// The stack entry of a frame of `function` created by the call with `call_span`.
fn frame(function: u32, call_span: Span) -> FrameInfo {
    FrameInfo {
        function: Some(FuncId::new(function)),
        call_span: Some(call_span),
    }
}

/// An internal error with `stack`.
fn internal(error: InternalError, stack: Vec<FrameInfo>) -> EvaluationError {
    EvaluationError {
        kind: EvaluationErrorKind::Internal(error),
        stack,
    }
}

#[test]
fn reference_program_main_evaluates_to_42() {
    // `answer` (fn0) returns 42, `main` (fn1) returns `answer()`.
    let mut host = TestHost::default();
    host.add(0, returns("answer", 42));
    host.add(1, calls("main", 0, Vec::new(), span(1)));
    let main = host.functions[&FuncId::new(1)].clone().unwrap();
    assert_eq!(evaluate(&host, &main), Ok(Value::I32(42)));
    assert_eq!(host.requests(), [FuncId::new(0)]);
}

#[test]
fn entry_without_calls_requests_nothing() {
    let host = TestHost::default();
    assert_eq!(evaluate(&host, &returns("unit", -7)), Ok(Value::I32(-7)));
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
    assert_eq!(evaluate(&host, &unit), Ok(Value::Function(FuncId::new(3))));
    // A function value is not a call: the function is not requested.
    assert_eq!(host.requests(), Vec::<FuncId>::new());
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
    assert_eq!(evaluate(&host, &unit), Ok(Value::I32(5)));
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
    assert_eq!(evaluate(&host, &unit), Ok(Value::I32(3)));
}

#[test]
fn deep_call_chains_do_not_use_the_rust_stack() {
    // fn0 calls fn1, …, which calls fn(N-1), which returns 42: N frames deep. The
    // evaluation runs on a thread with a small stack, which a Rust recursion per
    // Backseat call would overflow long before this depth.
    const DEPTH: u32 = 100_000;
    let result = std::thread::Builder::new()
        .stack_size(64 * 1024)
        .spawn(|| {
            let mut host = TestHost::default();
            for id in 0..DEPTH - 1 {
                host.add(id, calls("link", id + 1, Vec::new(), span(1)));
            }
            host.add(DEPTH - 1, returns("last", 42));
            let unit = calls("unit", 0, Vec::new(), span(2));
            (evaluate(&host, &unit), host.requests().len())
        })
        .unwrap()
        .join()
        .unwrap();
    assert_eq!(result, (Ok(Value::I32(42)), DEPTH as usize));
}

#[test]
fn host_errors_stop_the_evaluation_with_the_failing_call_innermost() {
    // The entry calls fn0 at span 1, fn0 calls fn1 at span 2, and fn1 calls fn2 at
    // span 3, which the host refuses.
    let refusals = [
        HostError::HasErrors,
        HostError::Cycle {
            chain: vec![FuncId::new(2), FuncId::new(2)],
        },
        HostError::Internal("broken".to_owned()),
    ];
    for refusal in refusals {
        let mut host = TestHost::default();
        host.add(0, calls("f", 1, Vec::new(), span(2)));
        host.add(1, calls("g", 2, Vec::new(), span(3)));
        host.refuse(2, refusal.clone());
        let unit = calls("unit", 0, Vec::new(), span(1));
        assert_eq!(
            evaluate(&host, &unit),
            Err(EvaluationError {
                kind: EvaluationErrorKind::Host(refusal),
                stack: vec![
                    frame(2, span(3)),
                    frame(1, span(2)),
                    frame(0, span(1)),
                    ENTRY
                ],
            })
        );
    }
}

#[test]
fn unknown_functions_are_host_errors() {
    let host = TestHost::default();
    let unit = calls("unit", 9, Vec::new(), span(1));
    let error = evaluate(&host, &unit).unwrap_err();
    assert_eq!(
        error.kind,
        EvaluationErrorKind::Host(HostError::Internal("unknown function fn9".to_owned()))
    );
    assert_eq!(error.stack, [frame(9, span(1)), ENTRY]);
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
        evaluate(&host, &unit),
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
        evaluate(&TestHost::default(), &unit),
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
        evaluate(&host, &unit),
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
        evaluate(&host, &unit),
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
        evaluate(&host, &unit),
        Err(internal(
            InternalError::NotAFunction {
                callee: Value::I32(0)
            },
            vec![ENTRY]
        ))
    );
    assert_eq!(host.requests(), Vec::<FuncId>::new());
}

#[test]
fn missing_blocks_are_internal_errors() {
    // A function without blocks has no entry block.
    let mut host = TestHost::default();
    host.add(0, Function::new("f", [], Type::I32).unwrap());
    let unit = calls("unit", 0, Vec::new(), span(1));
    assert_eq!(
        evaluate(&host, &unit),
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
        evaluate(&host, &unit),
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
        evaluate(&TestHost::default(), &unit),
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
        evaluate(&TestHost::default(), &unit),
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
        evaluate(&host, &unit),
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
        evaluate(&TestHost::default(), &entry),
        Err(internal(
            InternalError::ArgumentCount {
                expected: 2,
                found: 0
            },
            vec![ENTRY]
        ))
    );
}
