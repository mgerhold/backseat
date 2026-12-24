//! Token sequences as compile-time values (decision 0016 §2): the constant of a literal
//! evaluates to its handle, which the interpreter copies through calls and returns without
//! looking into it, and which only the host that chose it resolves.
#![cfg(test)]

#[expect(dead_code, reason = "these tests need no spans")]
mod common;

use std::collections::HashMap;
use std::rc::Rc;

use backseat_base::Span;
use backseat_interpreter::{
    EvaluationError, EvaluationErrorKind, ExecutionPolicy, Host, HostError, InternalError, Refusal,
    Stopped, TokenSequenceHandle, Value, evaluate,
};
use backseat_ir::{
    BasicBlock, BlockId, Constant, FuncId, Function, Intrinsic, LocalId, SpliceLiteral, Statement,
    Terminator, TerminatorKind, Type,
};
use common::{ENTRY, unsupported, unsupported_splice};

/// A host that owns token sequences, as sema does: it chooses one handle per literal when it
/// builds BIR and keeps the table from handle to literal, which the interpreter never sees.
#[derive(Default)]
struct TokenHost {
    /// The checked BIR of each function.
    functions: HashMap<FuncId, Rc<Function>>,
    /// The literal of each handle, as its source text.
    literals: Vec<&'static str>,
}

impl TokenHost {
    /// Registers the literal `text` and returns its handle, the next unused one.
    fn literal(&mut self, text: &'static str) -> TokenSequenceHandle {
        let handle = TokenSequenceHandle::new(u32::try_from(self.literals.len()).unwrap());
        self.literals.push(text);
        handle
    }

    /// Makes `function` the checked BIR of `id`.
    fn add(&mut self, id: u32, function: Function) {
        self.functions.insert(FuncId::new(id), Rc::new(function));
    }

    /// The literal that `handle` refers to.
    fn resolve(&self, handle: TokenSequenceHandle) -> Option<&'static str> {
        self.literals
            .get(usize::try_from(handle.index()).unwrap())
            .copied()
    }
}

impl Host for TokenHost {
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

/// A function `name(params) ~> TokenSequence` that returns the constant of `handle`.
fn returns_tokens(name: &str, params: &[Type], handle: TokenSequenceHandle) -> Function {
    let mut function = Function::new(name, params.iter().copied(), Type::TokenSequence).unwrap();
    function
        .add_block(BasicBlock::with_terminator(
            vec![Statement::assign(
                LocalId::RETURN_PLACE.into(),
                Constant::TokenSequence(handle).into(),
            )],
            Terminator::return_(),
        ))
        .unwrap();
    function
}

/// A function `() ~> return_type` that calls `fn<callee>` with `args` into its return place.
fn forwards(return_type: Type, callee: u32, args: Vec<Constant>) -> Function {
    let mut function = Function::new("forward", [], return_type).unwrap();
    function
        .add_block(BasicBlock::with_terminator(
            Vec::new(),
            Terminator::call(
                FuncId::new(callee),
                args.into_iter().map(Into::into).collect(),
                LocalId::RETURN_PLACE.into(),
                BlockId::new(1),
            ),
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

/// An internal error of the entry frame.
fn internal(error: InternalError) -> Stopped {
    Stopped::Failed(EvaluationError {
        kind: EvaluationErrorKind::Internal(error),
        stack: vec![ENTRY],
    })
}

#[test]
fn a_literal_evaluates_to_its_handle_which_the_host_resolves() {
    let mut host = TokenHost::default();
    let other = host.literal("`{ x }`");
    let answer = host.literal("`{ function answer() ~> I32 { 42 } }`");
    // The entry is the unit of `comptime let tokens = `{ function answer() … }`;`.
    let unit = returns_tokens("comptime@2:5", &[], answer);
    let value = evaluate(&host, Rc::new(unit), &ExecutionPolicy::default()).unwrap();
    assert_eq!(value, Value::TokenSequence(answer));
    assert_eq!(value.ty(), Type::TokenSequence);
    let Value::TokenSequence(handle) = value else {
        panic!("expected a token sequence, found {value:?}");
    };
    assert_eq!(
        host.resolve(handle),
        Some("`{ function answer() ~> I32 { 42 } }`")
    );
    assert_ne!(handle, other);
}

#[test]
fn handles_are_returned_through_calls_and_passed_as_arguments() {
    let mut host = TokenHost::default();
    let tokens = host.literal("`{ x }`");
    // fn0 `make() ~> TokenSequence` returns the literal.
    host.add(0, returns_tokens("make", &[], tokens));
    // fn1 `pass(%1: TokenSequence) ~> TokenSequence` takes a handle and returns another
    // literal, so that the argument is checked and passed without being looked into.
    let passed = host.literal("`{ y }`");
    host.add(1, returns_tokens("pass", &[Type::TokenSequence], passed));

    let entry = forwards(Type::TokenSequence, 0, Vec::new());
    assert_eq!(
        evaluate(&host, Rc::new(entry), &ExecutionPolicy::default()),
        Ok(Value::TokenSequence(tokens))
    );
    let entry = forwards(
        Type::TokenSequence,
        1,
        vec![Constant::TokenSequence(tokens)],
    );
    let result = evaluate(&host, Rc::new(entry), &ExecutionPolicy::default());
    assert_eq!(result, Ok(Value::TokenSequence(passed)));
    assert_eq!(host.resolve(passed), Some("`{ y }`"));
}

#[test]
fn token_sequences_in_places_of_other_types_are_internal_errors() {
    let mut host = TokenHost::default();
    let tokens = host.literal("`{ x }`");
    // `%0: I32 = const tokens0`.
    let mut entry = Function::new("entry", [], Type::I32).unwrap();
    entry
        .add_block(BasicBlock::with_terminator(
            vec![Statement::assign(
                LocalId::RETURN_PLACE.into(),
                Constant::TokenSequence(tokens).into(),
            )],
            Terminator::return_(),
        ))
        .unwrap();
    assert_eq!(
        evaluate(&host, Rc::new(entry), &ExecutionPolicy::default()),
        Err(internal(InternalError::TypeMismatch {
            local: LocalId::RETURN_PLACE,
            expected: Type::I32,
            found: Type::TokenSequence,
        }))
    );
}

#[test]
fn calling_a_token_sequence_is_an_internal_error() {
    let mut host = TokenHost::default();
    let tokens = host.literal("`{ x }`");
    let mut entry = Function::new("entry", [], Type::I32).unwrap();
    entry
        .add_block(BasicBlock::with_terminator(
            Vec::new(),
            Terminator::new(TerminatorKind::Call {
                callee: Constant::TokenSequence(tokens).into(),
                args: Vec::new(),
                destination: LocalId::RETURN_PLACE.into(),
                target: BlockId::new(1),
            }),
        ))
        .unwrap();
    assert_eq!(
        evaluate(&host, Rc::new(entry), &ExecutionPolicy::default()),
        Err(internal(InternalError::NotAFunction {
            callee: Value::TokenSequence(tokens)
        }))
    );
}
