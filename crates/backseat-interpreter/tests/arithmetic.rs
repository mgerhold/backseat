//! The arithmetic intrinsics (decision 0033 §5, §6): the interpreter computes `add_i32`,
//! `sub_i32`, `mul_i32` and `neg_i32` itself, without the host, as checked two's-complement
//! `I32` arithmetic, and an overflow fails the evaluation with
//! [`EvaluationErrorKind::ArithmeticOverflow`], whose innermost stack entry is the intrinsic
//! call.
#![cfg(test)]

mod common;

use std::rc::Rc;

use backseat_base::Span;
use backseat_interpreter::{
    EvaluationError, EvaluationErrorKind, ExecutionPolicy, FrameInfo, Host, HostError,
    InternalError, Refusal, Stopped, TokenSequenceHandle, Value, evaluate,
};
use backseat_ir::{
    BasicBlock, BlockId, Constant, FuncId, Function, Intrinsic, LocalId, Operand, SpliceLiteral,
    Terminator, Type,
};
use common::{ENTRY, span, unsupported, unsupported_splice};

/// A host that serves only the function `f`, `fn0`, if it has one, and refuses every other
/// request: an arithmetic intrinsic never asks it.
struct PlainHost {
    /// The function `fn0`.
    callee: Option<Rc<Function>>,
}

impl Host for PlainHost {
    fn function(&self, function: FuncId) -> Result<Rc<Function>, HostError> {
        self.callee
            .clone()
            .filter(|_| function == FuncId::new(0))
            .ok_or_else(|| Refusal::Internal(format!("unknown function {function}")).into())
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

/// A function `name() ~> I32` that returns `intrinsic(args)`, called at `span(10)`.
fn computes(name: &str, intrinsic: Intrinsic, args: Vec<Operand>) -> Function {
    let mut function = Function::new(name, [], Type::I32).unwrap();
    function
        .add_block(BasicBlock::with_terminator(
            Vec::new(),
            Terminator::intrinsic(
                intrinsic,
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

/// The `I32` constants `operands` as operands.
fn constants(operands: &[i32]) -> Vec<Operand> {
    operands
        .iter()
        .map(|&value| Constant::I32(value).into())
        .collect()
}

/// Evaluates the entry function `main() ~> I32 { intrinsic(operands) }`.
fn compute(intrinsic: Intrinsic, operands: &[i32]) -> Result<Value, Stopped> {
    let entry = computes("main", intrinsic, constants(operands));
    evaluate(
        &PlainHost { callee: None },
        Rc::new(entry),
        &ExecutionPolicy::default(),
    )
}

#[test]
fn the_arithmetic_intrinsics_compute_ordinary_values_without_the_host() {
    for (intrinsic, operands, result) in [
        (Intrinsic::AddI32, &[2, 3][..], 5),
        (Intrinsic::AddI32, &[-7, 3], -4),
        (Intrinsic::SubI32, &[2, 3], -1),
        (Intrinsic::SubI32, &[10, -5], 15),
        (Intrinsic::MulI32, &[6, 7], 42),
        (Intrinsic::MulI32, &[-6, 7], -42),
        (Intrinsic::MulI32, &[0, i32::MIN], 0),
        (Intrinsic::NegI32, &[5], -5),
        (Intrinsic::NegI32, &[-5], 5),
        (Intrinsic::NegI32, &[0], 0),
    ] {
        assert_eq!(
            compute(intrinsic, operands),
            Ok(Value::I32(result)),
            "{intrinsic} {operands:?}"
        );
    }
}

#[test]
fn the_arithmetic_intrinsics_reach_the_bounds_of_i32() {
    for (intrinsic, operands, result) in [
        (Intrinsic::AddI32, &[2_147_483_647, 0][..], i32::MAX),
        (Intrinsic::AddI32, &[-2_147_483_647, -1], i32::MIN),
        (Intrinsic::SubI32, &[-2_147_483_647, 1], i32::MIN),
        (Intrinsic::SubI32, &[-1, -2_147_483_647 - 1], i32::MAX),
        (Intrinsic::MulI32, &[65536, 32767], 2_147_418_112),
        (Intrinsic::MulI32, &[-65536, 32768], i32::MIN),
        (Intrinsic::NegI32, &[2_147_483_647], -2_147_483_647),
        (Intrinsic::NegI32, &[-2_147_483_647], i32::MAX),
    ] {
        assert_eq!(
            compute(intrinsic, operands),
            Ok(Value::I32(result)),
            "{intrinsic} {operands:?}"
        );
    }
}

#[test]
fn an_overflow_fails_with_the_intrinsic_and_its_operands_at_the_call() {
    for (intrinsic, operands) in [
        (Intrinsic::AddI32, &[2_147_483_647, 1][..]),
        (Intrinsic::AddI32, &[i32::MIN, -1]),
        (Intrinsic::SubI32, &[-2_147_483_647, 2]),
        (Intrinsic::SubI32, &[0, i32::MIN]),
        (Intrinsic::MulI32, &[65536, 65536]),
        (Intrinsic::MulI32, &[-1, i32::MIN]),
        (Intrinsic::NegI32, &[i32::MIN]),
    ] {
        assert_eq!(
            compute(intrinsic, operands),
            Err(Stopped::Failed(EvaluationError {
                kind: EvaluationErrorKind::ArithmeticOverflow {
                    intrinsic,
                    operands: operands.into(),
                },
                stack: vec![
                    FrameInfo {
                        function: None,
                        call_span: Some(span(10)),
                    },
                    ENTRY,
                ],
            })),
            "{intrinsic} {operands:?}"
        );
    }
}

#[test]
fn an_overflow_in_a_callee_names_the_frames_that_contain_it() {
    // `main` calls `f` at `span(20)`, and `f` multiplies its local by itself at `span(10)`.
    let mut callee = Function::new("f", [], Type::I32).unwrap();
    let local = callee.add_local(Type::I32).unwrap();
    callee
        .add_block(BasicBlock::with_terminator(
            vec![backseat_ir::Statement::assign(
                local.into(),
                Constant::I32(65536).into(),
            )],
            Terminator::intrinsic(
                Intrinsic::MulI32,
                vec![Operand::Copy(local.into()), Operand::Copy(local.into())],
                LocalId::RETURN_PLACE.into(),
                BlockId::new(1),
            )
            .with_span(span(10)),
        ))
        .unwrap();
    callee
        .add_block(BasicBlock::with_terminator(
            Vec::new(),
            Terminator::return_(),
        ))
        .unwrap();
    let mut main = Function::new("main", [], Type::I32).unwrap();
    main.add_block(BasicBlock::with_terminator(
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
    main.add_block(BasicBlock::with_terminator(
        Vec::new(),
        Terminator::return_(),
    ))
    .unwrap();
    let host = PlainHost {
        callee: Some(Rc::new(callee)),
    };
    let result = evaluate(&host, Rc::new(main), &ExecutionPolicy::default());
    assert_eq!(
        result,
        Err(Stopped::Failed(EvaluationError {
            kind: EvaluationErrorKind::ArithmeticOverflow {
                intrinsic: Intrinsic::MulI32,
                operands: Box::new([65536, 65536]),
            },
            stack: vec![
                FrameInfo {
                    function: None,
                    call_span: Some(span(10)),
                },
                FrameInfo {
                    function: Some(FuncId::new(0)),
                    call_span: Some(span(20)),
                },
                ENTRY,
            ],
        }))
    );
    let Err(Stopped::Failed(error)) = result else {
        panic!("the evaluation fails")
    };
    assert_eq!(
        error.to_string(),
        "arithmetic overflow: `65536 * 65536` does not fit in `I32`"
    );
}

#[test]
fn arguments_that_do_not_match_the_parameters_are_an_internal_error() {
    for (intrinsic, args) in [
        (Intrinsic::AddI32, vec![Constant::I32(1).into()]),
        (
            Intrinsic::SubI32,
            vec![Constant::I32(1).into(), Constant::Unit.into()],
        ),
        (
            Intrinsic::MulI32,
            vec![Constant::Unit.into(), Constant::I32(1).into()],
        ),
        (Intrinsic::NegI32, constants(&[1, 2])),
    ] {
        let entry = computes("main", intrinsic, args);
        let result = evaluate(
            &PlainHost { callee: None },
            Rc::new(entry),
            &ExecutionPolicy::default(),
        );
        assert_eq!(
            result,
            Err(Stopped::Failed(EvaluationError {
                kind: EvaluationErrorKind::Internal(InternalError::IntrinsicArguments {
                    intrinsic
                }),
                stack: vec![
                    FrameInfo {
                        function: None,
                        call_span: Some(span(10)),
                    },
                    ENTRY,
                ],
            })),
            "{intrinsic}"
        );
    }
}
