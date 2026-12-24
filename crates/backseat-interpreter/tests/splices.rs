//! Splices (decision 0021 §5): the interpreter evaluates the values of a literal with splices
//! from left to right, passes them to the host in one step without a frame, stores the handle
//! the host returns, and turns a refused request into a failure whose innermost stack entry is
//! the splice.
#![cfg(test)]

mod common;

use std::cell::RefCell;
use std::rc::Rc;

use backseat_base::Span;
use backseat_interpreter::{
    EvaluationError, EvaluationErrorKind, ExecutionPolicy, FrameInfo, Host, HostError, Refusal,
    Stopped, TokenSequenceHandle, Value, evaluate,
};
use backseat_ir::{
    BasicBlock, BlockId, Constant, FuncId, Function, Intrinsic, LocalId, Operand, SpliceLiteral,
    Statement, Terminator, Type, TypeHandle,
};
use common::{ENTRY, span, unsupported, unsupported_splice};

/// The handle of the sequence that the unit copies into its splice.
const TOKENS: TokenSequenceHandle = TokenSequenceHandle::new(4);

/// The handle that [`SpliceHost`] returns for each created sequence.
const CREATED: TokenSequenceHandle = TokenSequenceHandle::new(9);

/// A host that answers every splice with [`CREATED`] or a fixed refusal and records the
/// requests.
struct SpliceHost {
    /// The refusal of every splice, or `None` to create sequences.
    refusal: Option<Refusal>,
    /// The literal and the values of each splice request, in request order.
    requests: RefCell<Vec<(SpliceLiteral, Vec<Constant>)>>,
}

impl SpliceHost {
    /// A host that refuses every splice with `refusal`, or creates sequences if it is `None`.
    fn new(refusal: Option<Refusal>) -> Self {
        Self {
            refusal,
            requests: RefCell::new(Vec::new()),
        }
    }
}

impl Host for SpliceHost {
    fn function(&self, function: FuncId) -> Result<Rc<Function>, HostError> {
        Err(Refusal::Internal(format!("unknown function {function}")).into())
    }
    fn read_env(&self, _name: TokenSequenceHandle) -> Result<i32, HostError> {
        Err(unsupported(Intrinsic::ReadEnv).into())
    }
    fn inject(&self, _tokens: TokenSequenceHandle, _call: Option<Span>) -> Result<(), HostError> {
        Err(unsupported(Intrinsic::Inject).into())
    }
    fn splice(
        &self,
        literal: SpliceLiteral,
        values: &[Constant],
    ) -> Result<TokenSequenceHandle, HostError> {
        self.requests.borrow_mut().push((literal, values.to_vec()));
        match &self.refusal {
            Some(refusal) => Err(refusal.clone().into()),
            None => Ok(CREATED),
        }
    }
}

/// The unit of `comptime let created = `{ $(7) $(tokens) $(Point) }`;`: it copies [`TOKENS`]
/// into a local, then splices `7`, that local and the type `type2` into `literal1` with the
/// span `span(10)`.
fn unit() -> Function {
    let mut unit = Function::new("comptime@1:1", [], Type::TokenSequence).unwrap();
    let tokens = unit.add_local(Type::TokenSequence).unwrap();
    unit.add_block(BasicBlock::with_terminator(
        vec![Statement::assign(
            tokens.into(),
            Constant::TokenSequence(TOKENS).into(),
        )],
        Terminator::splice(
            SpliceLiteral::new(1),
            vec![
                Constant::I32(7).into(),
                Operand::Copy(tokens.into()),
                Constant::Type(TypeHandle::new(2)).into(),
            ],
            LocalId::RETURN_PLACE.into(),
            BlockId::new(1),
        )
        .with_span(span(10)),
    ))
    .unwrap();
    unit.add_block(BasicBlock::with_terminator(
        Vec::new(),
        Terminator::return_(),
    ))
    .unwrap();
    unit
}

/// A policy with the default budgets and the step budget `max_steps`.
fn steps(max_steps: u64) -> ExecutionPolicy {
    ExecutionPolicy {
        max_steps,
        ..ExecutionPolicy::default()
    }
}

#[test]
fn a_splice_passes_its_values_in_order_and_stores_the_handle_of_the_host() {
    let host = SpliceHost::new(None);
    let result = evaluate(&host, Rc::new(unit()), &ExecutionPolicy::default());
    assert_eq!(result, Ok(Value::TokenSequence(CREATED)));
    assert_eq!(
        *host.requests.borrow(),
        [(
            SpliceLiteral::new(1),
            vec![
                Constant::I32(7),
                Constant::TokenSequence(TOKENS),
                Constant::Type(TypeHandle::new(2)),
            ]
        )]
    );
}

#[test]
fn a_splice_costs_one_step_and_pushes_no_frame() {
    // The assignment, the splice terminator and the `return`: three steps.
    let host = SpliceHost::new(None);
    assert_eq!(
        evaluate(&host, Rc::new(unit()), &steps(3)),
        Ok(Value::TokenSequence(CREATED))
    );
    assert_eq!(
        evaluate(&host, Rc::new(unit()), &steps(2)),
        Err(Stopped::Failed(EvaluationError {
            kind: EvaluationErrorKind::StepBudgetExhausted { budget: 2 },
            stack: vec![ENTRY],
        }))
    );
    // Only the entry frame exists, so a call-depth limit of 1 suffices.
    let policy = ExecutionPolicy {
        max_call_depth: 1,
        ..ExecutionPolicy::default()
    };
    assert_eq!(
        evaluate(&host, Rc::new(unit()), &policy),
        Ok(Value::TokenSequence(CREATED))
    );
}

#[test]
fn a_refused_splice_fails_with_the_splice_as_innermost_entry() {
    let splice = FrameInfo {
        function: None,
        call_span: Some(span(10)),
    };
    for refusal in [Refusal::Rejected, unsupported_splice()] {
        let host = SpliceHost::new(Some(refusal.clone()));
        assert_eq!(
            evaluate(&host, Rc::new(unit()), &ExecutionPolicy::default()),
            Err(Stopped::Failed(EvaluationError {
                kind: EvaluationErrorKind::Host(refusal),
                stack: vec![splice, ENTRY],
            }))
        );
    }
}
