//! Type values as compile-time values (decision 0020 §6): the constant of a type name evaluates
//! to its handle, which the interpreter copies through calls and returns without looking into
//! it, and which converts back into the same constant.
#![cfg(test)]

#[expect(dead_code, reason = "these tests need no spans")]
mod common;

use std::collections::HashMap;
use std::rc::Rc;

use backseat_base::Span;
use backseat_interpreter::{
    EvaluationError, EvaluationErrorKind, ExecutionPolicy, Host, HostError, InternalError, Refusal,
    Stopped, TokenSequenceHandle, TypeHandle, Value, evaluate,
};
use backseat_ir::{
    BasicBlock, BlockId, Constant, FuncId, Function, Intrinsic, LocalDecl, LocalId, Operand,
    SpliceLiteral, Statement, Terminator, TerminatorKind, Type,
};
use common::{ENTRY, unsupported, unsupported_splice};

/// A host that serves the checked BIR of its functions; like sema, it chooses the type handles
/// when it builds the BIR, and the interpreter never asks it about them.
#[derive(Default)]
struct TypeHost {
    /// The checked BIR of each function.
    functions: HashMap<FuncId, Rc<Function>>,
}

impl TypeHost {
    /// Makes `function` the checked BIR of `id`.
    fn add(&mut self, id: u32, function: Function) {
        self.functions.insert(FuncId::new(id), Rc::new(function));
    }
}

impl Host for TypeHost {
    fn function(&self, function: FuncId) -> Result<Rc<Function>, HostError> {
        self.functions
            .get(&function)
            .cloned()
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

/// A function `name() ~> Type` that returns the constant of `handle`.
fn returns_type(name: &str, handle: TypeHandle) -> Function {
    let mut function = Function::new(name, [], Type::Type).unwrap();
    function
        .add_block(BasicBlock::with_terminator(
            vec![Statement::assign(
                LocalId::RETURN_PLACE.into(),
                Constant::Type(handle).into(),
            )],
            Terminator::return_(),
        ))
        .unwrap();
    function
}

/// `function Wrap(T: Type) ~> Type { T }`.
fn wrap() -> Function {
    let mut function =
        Function::with_params("Wrap", [LocalDecl::named(Type::Type, "T")], Type::Type).unwrap();
    function
        .add_block(BasicBlock::with_terminator(
            vec![Statement::assign(
                LocalId::RETURN_PLACE.into(),
                Operand::Copy(LocalId::new(1).into()),
            )],
            Terminator::return_(),
        ))
        .unwrap();
    function
}

/// An internal error of the entry frame.
fn internal(error: InternalError) -> Stopped {
    Stopped::Failed(EvaluationError {
        kind: EvaluationErrorKind::Internal(error),
        stack: vec![ENTRY],
    })
}

#[test]
fn a_type_constant_evaluates_to_its_handle() {
    let host = TypeHost::default();
    let i32_handle = TypeHandle::new(0);
    // The unit of the type position `Pick()` after the call returned: `%0 = const I32: Type`.
    let unit = returns_type("type@1:15", i32_handle);
    let value = evaluate(&host, Rc::new(unit), &ExecutionPolicy::default()).unwrap();
    assert_eq!(value, Value::Type(i32_handle));
    assert_eq!(value.ty(), Type::Type);
    assert_eq!(Constant::from(value), Constant::Type(i32_handle));
}

#[test]
fn handles_are_returned_through_calls_and_passed_as_arguments() {
    let mut host = TypeHost::default();
    let i32_handle = TypeHandle::new(0);
    let unit_handle = TypeHandle::new(1);
    // fn0 `Pick() ~> Type` returns `I32`; fn1 `Wrap(T: Type) ~> Type` returns its argument.
    host.add(0, returns_type("Pick", i32_handle));
    host.add(1, wrap());

    // The unit of `Wrap(Pick())`: `%1 = call fn0()`, then `%0 = call fn1(copy %1)`.
    let mut unit = Function::new("type@1:15", [], Type::Type).unwrap();
    let picked = unit.add_local(Type::Type).unwrap();
    unit.add_block(BasicBlock::with_terminator(
        Vec::new(),
        Terminator::call(FuncId::new(0), Vec::new(), picked.into(), BlockId::new(1)),
    ))
    .unwrap();
    unit.add_block(BasicBlock::with_terminator(
        Vec::new(),
        Terminator::call(
            FuncId::new(1),
            vec![Operand::Copy(picked.into())],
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
        Ok(Value::Type(i32_handle))
    );

    // A constant argument is passed through unchanged as well.
    let mut unit = Function::new("type@2:15", [], Type::Type).unwrap();
    unit.add_block(BasicBlock::with_terminator(
        Vec::new(),
        Terminator::call(
            FuncId::new(1),
            vec![Constant::Type(unit_handle).into()],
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
    assert_eq!(
        evaluate(&host, Rc::new(unit), &ExecutionPolicy::default()),
        Ok(Value::Type(unit_handle))
    );
}

#[test]
fn types_in_places_of_other_types_are_internal_errors() {
    let host = TypeHost::default();
    // `%0: I32 = const type0: Type`.
    let mut entry = Function::new("entry", [], Type::I32).unwrap();
    entry
        .add_block(BasicBlock::with_terminator(
            vec![Statement::assign(
                LocalId::RETURN_PLACE.into(),
                Constant::Type(TypeHandle::new(0)).into(),
            )],
            Terminator::return_(),
        ))
        .unwrap();
    assert_eq!(
        evaluate(&host, Rc::new(entry), &ExecutionPolicy::default()),
        Err(internal(InternalError::TypeMismatch {
            local: LocalId::RETURN_PLACE,
            expected: Type::I32,
            found: Type::Type,
        }))
    );
}

#[test]
fn calling_a_type_is_an_internal_error() {
    let host = TypeHost::default();
    let handle = TypeHandle::new(0);
    let mut entry = Function::new("entry", [], Type::I32).unwrap();
    entry
        .add_block(BasicBlock::with_terminator(
            Vec::new(),
            Terminator::new(TerminatorKind::Call {
                callee: Constant::Type(handle).into(),
                args: Vec::new(),
                destination: LocalId::RETURN_PLACE.into(),
                target: BlockId::new(1),
            }),
        ))
        .unwrap();
    assert_eq!(
        evaluate(&host, Rc::new(entry), &ExecutionPolicy::default()),
        Err(internal(InternalError::NotAFunction {
            callee: Value::Type(handle)
        }))
    );
}
