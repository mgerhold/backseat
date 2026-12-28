//! Values known per call (decision 0029 §8): a path call asks the host to look up the static
//! function of a type value, checks the arguments against the callee's parameters as errors of
//! the program, and calls it; a check compares the type of a per-call value with the expected
//! type or form and stops with an error of the program that names the check point. Every other
//! violated assumption stays an internal error.
#![cfg(test)]

mod common;

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use backseat_base::Span;
use backseat_interpreter::{
    EvaluationError, EvaluationErrorKind, ExecutionPolicy, FrameInfo, Host, HostError,
    InternalError, Refusal, Stopped, TokenSequenceHandle, TypeHandle, Value, evaluate,
};
use backseat_ir::{
    BasicBlock, BlockId, CheckPoint, Constant, FuncId, Function, Intrinsic, LocalId, Operand,
    SpliceLiteral, Statement, Terminator, Type,
};
use common::{ENTRY, span, unsupported, unsupported_splice};

/// The type whose static functions [`PerCallHost`] knows.
const POINT: TypeHandle = TypeHandle::new(1);

/// A type that [`PerCallHost`] creates as a result.
const CREATED: TypeHandle = TypeHandle::new(7);

/// `fn0`, `twice(%1: I32) ~> I32`, the static function `twice` of [`POINT`], which returns its
/// argument.
const TWICE: u32 = 0;

/// The span of the path call of [`path_call_entry`].
const CALL: u32 = 2;

/// The span of the name after `::` of the path call of [`path_call_entry`].
const NAME: u32 = 3;

/// A lookup the host received: the type, the name, the span of the name and the span of the
/// path call.
type Lookup = (TypeHandle, String, Option<Span>, Option<Span>);

/// A host over a configurable table of functions and of the static functions of types, which
/// records the lookups and the requested functions. A lookup of a name that the table does not
/// have is refused with [`Refusal::Rejected`], as a host refuses a missing static function
/// (`E0059`, a static function that does not exist).
#[derive(Default)]
struct PerCallHost {
    /// The checked BIR of each function, or the refusal of a request of it.
    functions: HashMap<FuncId, Result<Rc<Function>, HostError>>,
    /// The answer of each lookup of a static function.
    statics: HashMap<(TypeHandle, String), Result<FuncId, HostError>>,
    /// The lookups, in request order.
    lookups: RefCell<Vec<Lookup>>,
    /// The requested functions, in request order.
    requests: RefCell<Vec<FuncId>>,
}

impl PerCallHost {
    /// Makes `function` the checked BIR of `id` and the static function `name` of [`POINT`].
    fn add_static(&mut self, id: u32, name: &str, function: Function) {
        self.functions
            .insert(FuncId::new(id), Ok(Rc::new(function)));
        self.statics
            .insert((POINT, name.to_owned()), Ok(FuncId::new(id)));
    }

    /// Makes the host refuse the lookup of `name` on [`POINT`] with `error`.
    fn refuse(&mut self, name: &str, error: HostError) {
        self.statics.insert((POINT, name.to_owned()), Err(error));
    }

    /// The host with the static function `twice` ([`TWICE`]).
    fn with_twice() -> Self {
        let mut host = Self::default();
        host.add_static(TWICE, "twice", twice());
        host
    }

    /// The lookups, in request order.
    fn lookups(&self) -> Vec<Lookup> {
        self.lookups.borrow().clone()
    }

    /// The requested functions, in request order.
    fn requests(&self) -> Vec<FuncId> {
        self.requests.borrow().clone()
    }
}

impl Host for PerCallHost {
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
    fn static_function(
        &self,
        ty: TypeHandle,
        name: &str,
        name_span: Option<Span>,
        call: Option<Span>,
    ) -> Result<FuncId, HostError> {
        self.lookups
            .borrow_mut()
            .push((ty, name.to_owned(), name_span, call));
        self.statics
            .get(&(ty, name.to_owned()))
            .cloned()
            .unwrap_or_else(|| Err(Refusal::Rejected.into()))
    }
}

/// A host that does not override [`Host::static_function`].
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

/// `twice(%1: I32) ~> I32`, which returns its argument.
fn twice() -> Function {
    let mut function = Function::new("twice", [Type::I32], Type::I32).unwrap();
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

/// A function `() ~> constant's type` that returns `constant`.
fn returns(constant: Constant) -> Function {
    let mut function = Function::new("get", [], constant.ty()).unwrap();
    function
        .add_block(BasicBlock::with_terminator(
            vec![Statement::assign(
                LocalId::RETURN_PLACE.into(),
                constant.into(),
            )],
            Terminator::return_(),
        ))
        .unwrap();
    function
}

/// The entry `() ~> I32` that stores `const Point: Type` in `%1`, calls `copy %1::name(args)`
/// into the per-call local `%2` by a path call with the span `span(CALL)` and the name span
/// `span(NAME)`, checks `%2` as `I32` (check point 0) and returns it.
fn path_call_entry(name: &str, args: Vec<Operand>) -> Rc<Function> {
    let mut function = Function::new("entry", [], Type::I32).unwrap();
    let left = function.add_local(Type::Type).unwrap();
    let result = function.add_local(Type::PerCall).unwrap();
    let mut path_call = Terminator::path_call(
        Operand::Copy(left.into()),
        name,
        args,
        result.into(),
        BlockId::new(1),
    )
    .with_span(span(CALL));
    if let backseat_ir::TerminatorKind::PathCall { name_span, .. } = &mut path_call.kind {
        *name_span = Some(span(NAME));
    }
    function
        .add_block(BasicBlock::with_terminator(
            vec![Statement::assign(left.into(), Constant::Type(POINT).into())],
            path_call,
        ))
        .unwrap();
    function
        .add_block(BasicBlock::with_terminator(
            vec![Statement::check(
                CheckPoint::new(0),
                LocalId::RETURN_PLACE.into(),
                Operand::Copy(result.into()),
                Type::I32,
            )],
            Terminator::return_(),
        ))
        .unwrap();
    Rc::new(function)
}

/// The entry `() ~> I32` that calls `Point::get()` into the per-call local `%1`, checks it as
/// `expected` into `%2` (check point 3) and returns `1`.
fn check_entry(expected: Type) -> Rc<Function> {
    let mut function = Function::new("entry", [], Type::I32).unwrap();
    let result = function.add_local(Type::PerCall).unwrap();
    let checked = function.add_local(expected).unwrap();
    function
        .add_block(BasicBlock::with_terminator(
            Vec::new(),
            Terminator::path_call(
                Constant::Type(POINT).into(),
                "get",
                Vec::new(),
                result.into(),
                BlockId::new(1),
            ),
        ))
        .unwrap();
    function
        .add_block(BasicBlock::with_terminator(
            vec![
                Statement::check(
                    CheckPoint::new(3),
                    checked.into(),
                    Operand::Copy(result.into()),
                    expected,
                ),
                Statement::assign(LocalId::RETURN_PLACE.into(), Constant::I32(1).into()),
            ],
            Terminator::return_(),
        ))
        .unwrap();
    Rc::new(function)
}

/// The host whose static function `get` of [`POINT`] returns `constant`.
fn getting(constant: Constant) -> PerCallHost {
    let mut host = PerCallHost::default();
    host.add_static(5, "get", returns(constant));
    host
}

/// The stack entry of the path call of [`path_call_entry`] that failed before the callee was
/// known: no function, the span of the terminator.
fn lookup() -> FrameInfo {
    FrameInfo {
        function: None,
        call_span: Some(span(CALL)),
    }
}

/// The stack entry of the path call of [`path_call_entry`] with its callee `function`.
fn call_of(function: u32) -> FrameInfo {
    FrameInfo {
        function: Some(FuncId::new(function)),
        call_span: Some(span(CALL)),
    }
}

/// Evaluates `entry` with `host` and the default policy.
fn run(host: &dyn Host, entry: Rc<Function>) -> Result<Value, Stopped> {
    evaluate(host, entry, &ExecutionPolicy::default())
}

/// The failure of an evaluation with `kind` and `stack`.
fn failed(kind: EvaluationErrorKind, stack: Vec<FrameInfo>) -> Result<Value, Stopped> {
    Err(EvaluationError { kind, stack }.into())
}

#[test]
fn a_path_call_runs_the_looked_up_function_and_passes_its_result_on() {
    let host = PerCallHost::with_twice();
    let entry = path_call_entry("twice", vec![Constant::I32(21).into()]);
    assert_eq!(run(&host, entry), Ok(Value::I32(21)));
    assert_eq!(
        host.lookups(),
        [(
            POINT,
            "twice".to_owned(),
            Some(span(NAME)),
            Some(span(CALL))
        )]
    );
    assert_eq!(host.requests(), [FuncId::new(TWICE)]);
}

#[test]
fn a_per_call_value_is_passed_to_a_path_call_with_its_own_type() {
    // `%1 = path_call const Point::get()`, `%2 = path_call const Point::twice(copy %1)`,
    // `%0 = check point0 copy %2 as I32`.
    let mut host = PerCallHost::with_twice();
    host.add_static(5, "get", returns(Constant::I32(4)));
    let mut entry = Function::new("entry", [], Type::I32).unwrap();
    let got = entry.add_local(Type::PerCall).unwrap();
    let doubled = entry.add_local(Type::PerCall).unwrap();
    let point = Operand::from(Constant::Type(POINT));
    entry
        .add_block(BasicBlock::with_terminator(
            Vec::new(),
            Terminator::path_call(point, "get", Vec::new(), got.into(), BlockId::new(1)),
        ))
        .unwrap();
    entry
        .add_block(BasicBlock::with_terminator(
            Vec::new(),
            Terminator::path_call(
                point,
                "twice",
                vec![Operand::Copy(got.into())],
                doubled.into(),
                BlockId::new(2),
            ),
        ))
        .unwrap();
    entry
        .add_block(BasicBlock::with_terminator(
            vec![Statement::check(
                CheckPoint::new(0),
                LocalId::RETURN_PLACE.into(),
                Operand::Copy(doubled.into()),
                Type::I32,
            )],
            Terminator::return_(),
        ))
        .unwrap();
    assert_eq!(run(&host, Rc::new(entry)), Ok(Value::I32(4)));
}

#[test]
fn a_refused_lookup_fails_or_stops_at_the_path_call() {
    let entry = || path_call_entry("Make", Vec::new());
    // A missing static function: the host records the diagnostic (`E0059`).
    let host = PerCallHost::with_twice();
    assert_eq!(
        run(&host, entry()),
        failed(
            EvaluationErrorKind::Host(Refusal::Rejected),
            vec![lookup(), ENTRY]
        )
    );
    assert!(host.requests().is_empty(), "no callee is requested");
    // A cycle, a cancellation and an abandonment, as for other requests.
    let chain = vec![FuncId::new(1), FuncId::new(1)];
    let mut host = PerCallHost::default();
    host.refuse(
        "Make",
        Refusal::Cycle {
            chain: chain.clone(),
        }
        .into(),
    );
    assert_eq!(
        run(&host, entry()),
        failed(
            EvaluationErrorKind::Host(Refusal::Cycle { chain }),
            vec![lookup(), ENTRY]
        )
    );
    host.refuse("Make", HostError::Canceled);
    assert_eq!(
        run(&host, entry()),
        Err(Stopped::Canceled {
            stack: vec![lookup(), ENTRY]
        })
    );
    host.refuse("Make", HostError::Abandoned);
    assert_eq!(
        run(&host, entry()),
        Err(Stopped::Abandoned {
            stack: vec![lookup(), ENTRY]
        })
    );
    // A host without dependent paths refuses with an internal error.
    assert_eq!(
        run(&PlainHost, entry()),
        failed(
            EvaluationErrorKind::Host(Refusal::Internal(
                "the host does not support the lookup of static functions".to_owned()
            )),
            vec![lookup(), ENTRY]
        )
    );
}

#[test]
fn a_callee_with_errors_fails_the_path_call_as_has_errors() {
    // The host refuses the callee's BIR as for a call (decision 0010 §6).
    let mut host = PerCallHost::with_twice();
    host.functions
        .insert(FuncId::new(TWICE), Err(Refusal::HasErrors.into()));
    let entry = path_call_entry("twice", vec![Constant::I32(1).into()]);
    assert_eq!(
        run(&host, entry),
        failed(
            EvaluationErrorKind::Host(Refusal::HasErrors),
            vec![call_of(TWICE), ENTRY]
        )
    );
    assert_eq!(host.requests(), [FuncId::new(TWICE)]);
}

#[test]
fn wrong_arguments_of_a_path_call_are_errors_of_the_program() {
    let host = PerCallHost::with_twice();
    // A wrong argument count (`E0010`).
    let found = run(&host, path_call_entry("twice", Vec::new()));
    assert_eq!(
        found,
        failed(
            EvaluationErrorKind::PathCallArgumentCount {
                expected: 1,
                found: 0,
            },
            vec![call_of(TWICE), ENTRY]
        )
    );
    assert_eq!(
        found.unwrap_err().to_string(),
        "the callee takes 1 arguments, but 0 were passed"
    );
    // A wrong argument type (`E0012`), with the argument's index and the found type.
    let found = run(
        &host,
        path_call_entry("twice", vec![Constant::Type(CREATED).into()]),
    );
    assert_eq!(
        found,
        failed(
            EvaluationErrorKind::PathCallArgumentType {
                index: 0,
                expected: Type::I32,
                found: Type::Type,
            },
            vec![call_of(TWICE), ENTRY]
        )
    );
}

#[test]
fn a_matching_check_assigns_the_value() {
    let cases = [
        (Constant::I32(3), Type::I32),
        (Constant::Type(CREATED), Type::Type),
        (Constant::Unit, Type::Unit),
        // "Can be spliced" (decision 0021 §6): an `I32`, a `TokenSequence` or a `Type`.
        (Constant::I32(3), Type::Spliceable),
        (
            Constant::TokenSequence(TokenSequenceHandle::new(2)),
            Type::Spliceable,
        ),
        (Constant::Type(CREATED), Type::Spliceable),
    ];
    for (constant, expected) in cases {
        assert_eq!(
            run(&getting(constant), check_entry(expected)),
            Ok(Value::I32(1)),
            "{constant} as {expected}"
        );
    }
}

#[test]
fn a_failed_check_is_an_error_of_the_program_that_names_the_check() {
    // A parameter's or the return type, `Type` (a type position or the left of `::`) and
    // "can be spliced".
    let cases = [
        (Constant::Type(CREATED), Type::I32),
        (Constant::I32(3), Type::Type),
        (Constant::Unit, Type::Spliceable),
        (Constant::Function(FuncId::new(9)), Type::Spliceable),
    ];
    for (constant, expected) in cases {
        assert_eq!(
            run(&getting(constant), check_entry(expected)),
            failed(
                EvaluationErrorKind::Mismatch {
                    check: CheckPoint::new(3),
                    expected,
                    found: constant.ty(),
                },
                vec![ENTRY]
            ),
            "{constant} as {expected}"
        );
    }
    let found = run(&getting(Constant::I32(3)), check_entry(Type::Type));
    assert_eq!(
        found.unwrap_err().to_string(),
        "point3 expected Type, found a value of type I32"
    );
}

#[test]
fn a_failed_check_in_a_callee_has_the_callee_on_the_stack() {
    // The static function `twice` of `POINT` checks the result of `Point::get()` as `I32`.
    let mut host = PerCallHost::default();
    host.add_static(5, "get", returns(Constant::Type(CREATED)));
    let mut checking = Function::new("twice", [Type::I32], Type::I32).unwrap();
    let got = checking.add_local(Type::PerCall).unwrap();
    checking
        .add_block(BasicBlock::with_terminator(
            Vec::new(),
            Terminator::path_call(
                Constant::Type(POINT).into(),
                "get",
                Vec::new(),
                got.into(),
                BlockId::new(1),
            ),
        ))
        .unwrap();
    checking
        .add_block(BasicBlock::with_terminator(
            vec![Statement::check(
                CheckPoint::new(1),
                LocalId::RETURN_PLACE.into(),
                Operand::Copy(got.into()),
                Type::I32,
            )],
            Terminator::return_(),
        ))
        .unwrap();
    host.add_static(TWICE, "twice", checking);
    assert_eq!(
        run(
            &host,
            path_call_entry("twice", vec![Constant::I32(1).into()])
        ),
        failed(
            EvaluationErrorKind::Mismatch {
                check: CheckPoint::new(1),
                expected: Type::I32,
                found: Type::Type,
            },
            vec![call_of(TWICE), ENTRY]
        )
    );
}

#[test]
fn wrong_arguments_of_a_call_stay_internal_errors() {
    let host = PerCallHost::with_twice();
    let internal = |error| EvaluationErrorKind::Internal(error);
    // A wrong argument count and type at a call.
    let call = |args| {
        let mut entry = Function::new("entry", [], Type::I32).unwrap();
        entry
            .add_block(BasicBlock::with_terminator(
                Vec::new(),
                Terminator::call(
                    FuncId::new(TWICE),
                    args,
                    LocalId::RETURN_PLACE.into(),
                    BlockId::new(1),
                )
                .with_span(span(CALL)),
            ))
            .unwrap();
        entry
            .add_block(BasicBlock::with_terminator(
                Vec::new(),
                Terminator::return_(),
            ))
            .unwrap();
        Rc::new(entry)
    };
    assert_eq!(
        run(&host, call(Vec::new())),
        failed(
            internal(InternalError::ArgumentCount {
                expected: 1,
                found: 0
            }),
            vec![call_of(TWICE), ENTRY]
        )
    );
    assert_eq!(
        run(&host, call(vec![Constant::Unit.into()])),
        failed(
            internal(InternalError::TypeMismatch {
                local: LocalId::new(1),
                expected: Type::I32,
                found: Type::Unit,
            }),
            vec![call_of(TWICE), ENTRY]
        )
    );
}

#[test]
fn violated_assumptions_of_the_new_forms_stay_internal_errors() {
    let host = PerCallHost::with_twice();
    let internal = |error| EvaluationErrorKind::Internal(error);
    // A left side of a path call that is not a type.
    let mut entry = Function::new("entry", [], Type::I32).unwrap();
    let result = entry.add_local(Type::PerCall).unwrap();
    entry
        .add_block(BasicBlock::with_terminator(
            Vec::new(),
            Terminator::path_call(
                Constant::I32(1).into(),
                "twice",
                Vec::new(),
                result.into(),
                BlockId::new(1),
            ),
        ))
        .unwrap();
    assert_eq!(
        run(&host, Rc::new(entry)),
        failed(
            internal(InternalError::PathCallLeft {
                value: Value::I32(1)
            }),
            vec![ENTRY]
        )
    );
    // A check of a local that is not assigned, and a value that a spliceable local cannot hold.
    let mut entry = Function::new("entry", [], Type::I32).unwrap();
    let per_call = entry.add_local(Type::PerCall).unwrap();
    let spliceable = entry.add_local(Type::Spliceable).unwrap();
    entry
        .add_block(BasicBlock::with_terminator(
            vec![Statement::check(
                CheckPoint::new(0),
                LocalId::RETURN_PLACE.into(),
                Operand::Copy(per_call.into()),
                Type::I32,
            )],
            Terminator::return_(),
        ))
        .unwrap();
    assert_eq!(
        run(&host, Rc::new(entry.clone())),
        failed(
            internal(InternalError::UnassignedLocal { local: per_call }),
            vec![ENTRY]
        )
    );
    let block = entry.block_mut(BlockId::ENTRY).unwrap();
    block.statements = vec![Statement::assign(spliceable.into(), Constant::Unit.into())];
    assert_eq!(
        run(&host, Rc::new(entry)),
        failed(
            internal(InternalError::TypeMismatch {
                local: spliceable,
                expected: Type::Spliceable,
                found: Type::Unit,
            }),
            vec![ENTRY]
        )
    );
}

#[test]
fn a_path_call_costs_one_step() {
    // The assignment of the left side, the path call, the callee's assignment and return, the
    // check and the return.
    let entry = || path_call_entry("twice", vec![Constant::I32(1).into()]);
    let host = PerCallHost::with_twice();
    let policy = |max_steps| ExecutionPolicy {
        max_steps,
        ..ExecutionPolicy::default()
    };
    assert_eq!(evaluate(&host, entry(), &policy(6)), Ok(Value::I32(1)));
    // `E0042`, the step budget exceeded, reached through a path call.
    assert_eq!(
        evaluate(&host, entry(), &policy(5)),
        failed(
            EvaluationErrorKind::StepBudgetExhausted { budget: 5 },
            vec![ENTRY]
        )
    );
    // After the path call, the next step is the callee's first.
    assert_eq!(
        evaluate(&host, entry(), &policy(2)),
        failed(
            EvaluationErrorKind::StepBudgetExhausted { budget: 2 },
            vec![call_of(TWICE), ENTRY]
        )
    );
}

#[test]
fn a_path_call_adds_no_nesting_level_and_its_callee_counts_toward_the_call_depth() {
    let entry = || path_call_entry("twice", vec![Constant::I32(1).into()]);
    // The nesting limit is the host's: the interpreter does not count the lookup.
    let host = PerCallHost::with_twice();
    let nesting = ExecutionPolicy {
        max_evaluation_nesting: 0,
        ..ExecutionPolicy::default()
    };
    assert_eq!(evaluate(&host, entry(), &nesting), Ok(Value::I32(1)));
    let depth = |max_call_depth| ExecutionPolicy {
        max_call_depth,
        ..ExecutionPolicy::default()
    };
    assert_eq!(evaluate(&host, entry(), &depth(2)), Ok(Value::I32(1)));
    // `E0043`, the call depth exceeded, reached through a path call: the lookup happens, the
    // callee's BIR is not requested.
    let host = PerCallHost::with_twice();
    assert_eq!(
        evaluate(&host, entry(), &depth(1)),
        failed(
            EvaluationErrorKind::CallDepthExceeded { limit: 1 },
            vec![call_of(TWICE), ENTRY]
        )
    );
    assert_eq!(host.lookups().len(), 1);
    assert_eq!(host.requests(), []);
}
