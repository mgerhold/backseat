//! The reflection intrinsics (decision 0021 §1): the interpreter passes the type handle and the
//! index of `field_count`, `FieldType` and `field_name` with the span of the call to the host
//! methods without looking into them, and computes `same_type` itself by comparing handles; a host that does not implement
//! the reflection methods refuses them as an internal error.
#![cfg(test)]

#[expect(dead_code, reason = "these tests need no entry frame")]
mod common;

use std::cell::RefCell;
use std::rc::Rc;

use backseat_base::Span;
use backseat_interpreter::{
    EvaluationErrorKind, ExecutionPolicy, Host, HostError, Refusal, Stopped, TokenSequenceHandle,
    TypeHandle, Value, evaluate,
};
use backseat_ir::{
    BasicBlock, BlockId, Constant, FuncId, Function, Intrinsic, LocalId, Operand, SpliceLiteral,
    Terminator, Type,
};
use common::{span, unsupported, unsupported_splice};

/// The handle of the class whose fields the host knows.
const POINT: TypeHandle = TypeHandle::new(7);
/// The handle of the type of every field.
const I32: TypeHandle = TypeHandle::new(0);
/// The handle of the sequence that `field_name` returns.
const NAME: TokenSequenceHandle = TokenSequenceHandle::new(9);

/// A host whose only class `POINT` has two fields of type `I32`, and which records the requests
/// of the reflection methods with their call spans; or, if `reflects` is false, one that
/// implements none of them.
struct ReflectingHost {
    /// Whether the host implements the reflection methods.
    reflects: bool,
    /// The requests, in request order.
    requests: RefCell<Vec<String>>,
    /// The call spans of the requests, in request order.
    calls: RefCell<Vec<Option<Span>>>,
}

impl ReflectingHost {
    /// A host that implements the reflection methods if `reflects`.
    fn new(reflects: bool) -> Self {
        Self {
            reflects,
            requests: RefCell::new(Vec::new()),
            calls: RefCell::new(Vec::new()),
        }
    }

    /// The result of the reflection request `request` at the call `call`, unless the host does
    /// not implement it.
    fn answer<T>(&self, request: String, call: Option<Span>, value: T) -> Result<T, HostError> {
        self.requests.borrow_mut().push(request.clone());
        self.calls.borrow_mut().push(call);
        if self.reflects {
            Ok(value)
        } else {
            Err(Refusal::Internal(request).into())
        }
    }
}

impl Host for ReflectingHost {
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
    fn field_count(&self, ty: TypeHandle, call: Option<Span>) -> Result<i32, HostError> {
        self.answer(
            format!("field_count({ty})"),
            call,
            if ty == POINT { 2 } else { 0 },
        )
    }
    fn field_type(
        &self,
        ty: TypeHandle,
        index: i32,
        call: Option<Span>,
    ) -> Result<TypeHandle, HostError> {
        self.answer(format!("FieldType({ty}, {index})"), call, I32)
    }
    fn field_name(
        &self,
        ty: TypeHandle,
        index: i32,
        call: Option<Span>,
    ) -> Result<TokenSequenceHandle, HostError> {
        self.answer(format!("field_name({ty}, {index})"), call, NAME)
    }
}

/// A unit `entry() ~> returns` whose only step calls `intrinsic` with `args` at `span(10)` and
/// returns its result.
fn calls(intrinsic: Intrinsic, args: Vec<Operand>, returns: Type) -> Function {
    let mut function = Function::new("entry", [], returns).unwrap();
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

/// The type constant of `handle`.
fn ty(handle: TypeHandle) -> Operand {
    Constant::Type(handle).into()
}

/// The `I32` constant `value`.
fn i32(value: i32) -> Operand {
    Constant::I32(value).into()
}

/// Runs `unit` with `host` and the default policy.
fn run(host: &ReflectingHost, unit: Function) -> Result<Value, Stopped> {
    evaluate(host, Rc::new(unit), &ExecutionPolicy::default())
}

#[test]
fn the_reflection_intrinsics_ask_the_host() {
    let host = ReflectingHost::new(true);
    let count = calls(Intrinsic::FieldCount, vec![ty(POINT)], Type::I32);
    assert_eq!(run(&host, count), Ok(Value::I32(2)));
    let field_type = calls(Intrinsic::FieldType, vec![ty(POINT), i32(1)], Type::Type);
    assert_eq!(run(&host, field_type), Ok(Value::Type(I32)));
    let name = calls(
        Intrinsic::FieldName,
        vec![ty(POINT), i32(0)],
        Type::TokenSequence,
    );
    assert_eq!(run(&host, name), Ok(Value::TokenSequence(NAME)));
    assert_eq!(
        *host.requests.borrow(),
        [
            format!("field_count({POINT})"),
            format!("FieldType({POINT}, 1)"),
            format!("field_name({POINT}, 0)"),
        ]
    );
    // Each request gets the span of its call (decision 0025 §14).
    assert_eq!(*host.calls.borrow(), [Some(span(10)); 3]);
}

#[test]
fn same_type_compares_handles_without_the_host() {
    let host = ReflectingHost::new(true);
    let same = calls(Intrinsic::SameType, vec![ty(POINT), ty(POINT)], Type::I32);
    assert_eq!(run(&host, same), Ok(Value::I32(1)));
    let other = calls(Intrinsic::SameType, vec![ty(POINT), ty(I32)], Type::I32);
    assert_eq!(run(&host, other), Ok(Value::I32(0)));
    assert_eq!(*host.requests.borrow(), Vec::<String>::new());
}

#[test]
fn a_refused_reflection_request_fails_at_the_call() {
    let host = ReflectingHost::new(false);
    for (intrinsic, args, returns) in [
        (Intrinsic::FieldCount, vec![ty(POINT)], Type::I32),
        (Intrinsic::FieldType, vec![ty(POINT), i32(0)], Type::Type),
        (
            Intrinsic::FieldName,
            vec![ty(POINT), i32(0)],
            Type::TokenSequence,
        ),
    ] {
        let Err(Stopped::Failed(error)) = run(&host, calls(intrinsic, args, returns)) else {
            panic!("{intrinsic:?} fails");
        };
        assert!(
            matches!(error.kind, EvaluationErrorKind::Host(Refusal::Internal(_))),
            "{error:?}"
        );
    }
}

/// A host that implements no reflection method: the defaults of the trait.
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

#[test]
fn the_default_host_methods_refuse_as_internal_errors() {
    for (intrinsic, args, returns, name) in [
        (
            Intrinsic::FieldCount,
            vec![ty(POINT)],
            Type::I32,
            "field_count",
        ),
        (
            Intrinsic::FieldType,
            vec![ty(POINT), i32(0)],
            Type::Type,
            "FieldType",
        ),
        (
            Intrinsic::FieldName,
            vec![ty(POINT), i32(0)],
            Type::TokenSequence,
            "field_name",
        ),
        (
            Intrinsic::OnClassComplete,
            vec![Constant::Function(FuncId::new(0)).into()],
            Type::Unit,
            "on_class_complete",
        ),
    ] {
        let result = evaluate(
            &PlainHost,
            Rc::new(calls(intrinsic, args, returns)),
            &ExecutionPolicy::default(),
        );
        let Err(Stopped::Failed(error)) = result else {
            panic!("{name} fails");
        };
        assert_eq!(
            error.kind,
            EvaluationErrorKind::Host(Refusal::Internal(format!(
                "the host does not support the intrinsic `{name}`"
            )))
        );
    }
}

#[test]
fn arguments_of_the_wrong_kind_are_internal_errors() {
    let host = ReflectingHost::new(true);
    for (intrinsic, args, returns) in [
        (Intrinsic::FieldCount, vec![i32(1)], Type::I32),
        (Intrinsic::FieldType, vec![ty(POINT), ty(POINT)], Type::Type),
        (
            Intrinsic::FieldName,
            vec![i32(0), i32(0)],
            Type::TokenSequence,
        ),
        (Intrinsic::SameType, vec![ty(POINT), i32(0)], Type::I32),
    ] {
        let Err(Stopped::Failed(error)) = run(&host, calls(intrinsic, args, returns)) else {
            panic!("{intrinsic:?} fails");
        };
        assert!(
            matches!(error.kind, EvaluationErrorKind::Internal(_)),
            "{error:?}"
        );
    }
}
