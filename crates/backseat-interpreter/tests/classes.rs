//! The creation of types by anonymous class expressions (decision 0022 §3): the interpreter
//! passes each step of a class terminator with its type values to the host in one step without
//! a frame, stores the type the host returns, and turns a refused request into a failure whose
//! innermost stack entry is the terminator.
#![cfg(test)]

mod common;

use std::cell::RefCell;
use std::rc::Rc;

use backseat_base::Span;
use backseat_interpreter::{
    EvaluationError, EvaluationErrorKind, ExecutionPolicy, FrameInfo, Host, HostError, Refusal,
    Stopped, TokenSequenceHandle, TypeHandle, Value, evaluate,
};
use backseat_ir::{
    BasicBlock, BlockId, ClassLiteral, ClassStep, Constant, FuncId, Function, Intrinsic, LocalId,
    Operand, SpliceLiteral, Terminator, Type,
};
use common::{ENTRY, span, unsupported, unsupported_splice};

/// The type that [`ClassHost`] creates.
const CREATED: TypeHandle = TypeHandle::new(7);

/// A host that serves the steps of a creation, or refuses them, and records the requests.
struct ClassHost {
    /// The refusal of every step, or `None` to serve them.
    refusal: Option<Refusal>,
    /// The literal, the step and the values of each request, in request order.
    requests: RefCell<Vec<(ClassLiteral, ClassStep, Vec<TypeHandle>)>>,
}

impl Host for ClassHost {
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
        _literal: SpliceLiteral,
        _values: &[Constant],
    ) -> Result<TokenSequenceHandle, HostError> {
        Err(unsupported_splice().into())
    }
    fn class(
        &self,
        literal: ClassLiteral,
        step: ClassStep,
        values: &[TypeHandle],
    ) -> Result<TypeHandle, HostError> {
        self.requests
            .borrow_mut()
            .push((literal, step, values.to_vec()));
        self.refusal
            .as_ref()
            .map_or(Ok(CREATED), |refusal| Err(refusal.clone().into()))
    }
}

/// A host that does not override [`Host::class`].
struct PlainHost;

impl Host for PlainHost {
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
        _literal: SpliceLiteral,
        _values: &[Constant],
    ) -> Result<TokenSequenceHandle, HostError> {
        Err(unsupported_splice().into())
    }
}

/// The unit of `comptime let A = class { value: I32; };`: `begin` into a local, `member 0`
/// with that local and `value`, and `end` into the return place, each with the span `span(10)`.
fn unit(value: Constant) -> Function {
    let mut unit = Function::new("comptime@1:1", [], Type::Type).unwrap();
    let this = unit.add_local(Type::Type).unwrap();
    let steps = [
        (ClassStep::Begin, Vec::new(), this),
        (
            ClassStep::Member(0),
            vec![Operand::Copy(this.into()), value.into()],
            this,
        ),
        (
            ClassStep::End,
            vec![Operand::Copy(this.into())],
            LocalId::RETURN_PLACE,
        ),
    ];
    for (index, (step, args, destination)) in steps.into_iter().enumerate() {
        let target = BlockId::new(u32::try_from(index).unwrap() + 1);
        unit.add_block(BasicBlock::with_terminator(
            Vec::new(),
            Terminator::class(ClassLiteral::new(2), step, args, destination.into(), target)
                .with_span(span(10)),
        ))
        .unwrap();
    }
    unit.add_block(BasicBlock::with_terminator(
        Vec::new(),
        Terminator::return_(),
    ))
    .unwrap();
    unit
}

#[test]
fn the_steps_of_a_creation_pass_their_values_and_store_the_type_of_the_host() {
    let host = ClassHost {
        refusal: None,
        requests: RefCell::new(Vec::new()),
    };
    let unit = unit(Constant::Type(TypeHandle::new(0)));
    let result = evaluate(&host, Rc::new(unit), &ExecutionPolicy::default());
    assert_eq!(result, Ok(Value::Type(CREATED)));
    let literal = ClassLiteral::new(2);
    assert_eq!(
        *host.requests.borrow(),
        [
            (literal, ClassStep::Begin, Vec::new()),
            (
                literal,
                ClassStep::Member(0),
                vec![CREATED, TypeHandle::new(0)]
            ),
            (literal, ClassStep::End, vec![CREATED]),
        ]
    );
}

#[test]
fn a_refused_step_fails_with_the_terminator_as_innermost_entry() {
    let terminator = FrameInfo {
        function: None,
        call_span: Some(span(10)),
    };
    let host = ClassHost {
        refusal: Some(Refusal::Rejected),
        requests: RefCell::new(Vec::new()),
    };
    let unit = unit(Constant::Type(TypeHandle::new(0)));
    assert_eq!(
        evaluate(&host, Rc::new(unit.clone()), &ExecutionPolicy::default()),
        Err(Stopped::Failed(EvaluationError {
            kind: EvaluationErrorKind::Host(Refusal::Rejected),
            stack: vec![terminator, ENTRY],
        }))
    );
    // A host that does not create types refuses with an internal error.
    assert_eq!(
        evaluate(&PlainHost, Rc::new(unit), &ExecutionPolicy::default()),
        Err(Stopped::Failed(EvaluationError {
            kind: EvaluationErrorKind::Host(Refusal::Internal(
                "the host does not support class creation".to_owned()
            )),
            stack: vec![terminator, ENTRY],
        }))
    );
}

#[test]
fn a_value_that_is_not_a_type_is_an_internal_error() {
    let host = ClassHost {
        refusal: None,
        requests: RefCell::new(Vec::new()),
    };
    let result = evaluate(
        &host,
        Rc::new(unit(Constant::I32(1))),
        &ExecutionPolicy::default(),
    );
    let Err(Stopped::Failed(error)) = result else {
        panic!("expected a failure: {result:?}");
    };
    assert_eq!(
        error.kind.to_string(),
        "internal compiler error: a class creation got a value of type I32"
    );
}
