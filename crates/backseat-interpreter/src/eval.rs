//! The evaluator: one loop over an explicit stack of frames.

use std::iter;
use std::mem;
use std::rc::Rc;

use backseat_base::Span;
use backseat_ir::{
    BlockId, ClassLiteral, ClassStep, Constant, FuncId, Function, Intrinsic, LocalId, Operand,
    Place, SpliceLiteral, StatementKind, TerminatorKind, Type,
};

use crate::error::{EvaluationError, EvaluationErrorKind, FrameInfo, InternalError, Stopped};
use crate::host::{Host, HostError};
use crate::policy::ExecutionPolicy;
use crate::value::Value;

/// Evaluates the zero-parameter function `entry` and returns the value of
/// its return place.
///
/// The calls of `entry` name functions of the program; the evaluator
/// obtains each callee's checked BIR from `host` when it executes the call.
/// Backseat calls do not recurse on the Rust stack: a call pushes a frame
/// on an explicit stack and a `return` pops it.
///
/// The evaluation runs within the budgets of `policy` (decision 0011 §1).
/// Before each step, it checks first the cancellation flag and then the
/// step budget; a call checks the call-depth limit before it requests the
/// callee from the host. The entry frame counts towards the call depth.
///
/// The entry frame executes `entry` itself, without cloning the function.
///
/// # Errors
///
/// Returns [`Stopped::Failed`] with an [`EvaluationError`] and the stack of
/// active frames if the host refuses a request with a
/// [`Refusal`](crate::Refusal), the BIR violates an assumption of the
/// interpreter (see [`InternalError`]), or the evaluation exhausts its step
/// budget or exceeds its call-depth limit. Returns [`Stopped::Canceled`] if
/// the policy's cancellation flag is set or the host refuses a request with
/// [`HostError::Canceled`], and [`Stopped::Abandoned`] if the host refuses
/// a request with [`HostError::Abandoned`].
pub fn evaluate(
    host: &dyn Host,
    entry: Rc<Function>,
    policy: &ExecutionPolicy,
) -> Result<Value, Stopped> {
    evaluate_counted(host, entry, policy).0
}

/// Evaluates `entry` like [`evaluate`] and also returns the number of steps
/// that the evaluation executed, also when it failed.
///
/// The budget of runs that share one step budget (decision 0034, §6) is
/// what remains of it after each run.
pub fn evaluate_counted(
    host: &dyn Host,
    entry: Rc<Function>,
    policy: &ExecutionPolicy,
) -> (Result<Value, Stopped>, u64) {
    let entry_info = FrameInfo {
        function: None,
        call_span: None,
    };
    if policy.max_call_depth == 0 {
        let error = EvaluationError {
            kind: EvaluationErrorKind::CallDepthExceeded { limit: 0 },
            stack: vec![entry_info],
        };
        return (Err(error.into()), 0);
    }
    let current = match Frame::new(entry, None, None, Vec::new()) {
        Ok(current) => current,
        Err(error) => {
            let error = EvaluationError {
                kind: EvaluationErrorKind::Internal(error),
                stack: vec![entry_info],
            };
            return (Err(error.into()), 0);
        }
    };
    let mut evaluator = Evaluator {
        host,
        policy,
        steps: 0,
        current,
        callers: Vec::new(),
    };
    let result = evaluator.run();
    (result, evaluator.steps)
}

/// The execution state of one evaluation.
struct Evaluator<'host> {
    /// The host that provides the callees' BIR.
    host: &'host dyn Host,
    /// The budgets and the cancellation flag of the evaluation.
    policy: &'host ExecutionPolicy,
    /// The number of steps executed so far.
    steps: u64,
    /// The innermost frame, the one being executed.
    current: Frame,
    /// The suspended callers of `current`, outermost (the entry frame)
    /// first.
    callers: Vec<Suspended>,
}

/// A frame of a function being executed (decision 0010 §3).
struct Frame {
    /// The function being executed.
    function: Rc<Function>,
    /// The ID of the function; `None` for the entry frame.
    id: Option<FuncId>,
    /// One slot per local, indexed by [`LocalId`], `None` until assigned.
    locals: Vec<Option<Value>>,
    /// The block of the next instruction.
    block: BlockId,
    /// The position of the next statement in `block`; the terminator if it
    /// is past the last statement.
    statement: usize,
    /// The span of the call terminator that created the frame; `None` for
    /// the entry frame.
    call_span: Option<Span>,
}

/// A caller suspended at its call terminator, with the terminator's
/// destination and target block.
///
/// The callee's frame stores no return destination; when it returns, the
/// evaluator stores the return value in `destination` and continues the
/// caller at the start of `target`.
struct Suspended {
    /// The caller's frame.
    frame: Frame,
    /// The place of the call terminator that receives the return value.
    destination: Place,
    /// The block of the call terminator executed after the return.
    target: BlockId,
}

/// Why a step failed, before the frame stack is attached.
struct Failure {
    /// Why the evaluation stops.
    halt: Halt,
    /// The failing call, if a call failed: the innermost stack entry.
    call: Option<FrameInfo>,
}

/// Why the evaluation stops: a [`Stopped`] without its stack.
enum Halt {
    /// The evaluation failed ([`Stopped::Failed`]).
    Failed(EvaluationErrorKind),
    /// The evaluation was canceled ([`Stopped::Canceled`]).
    Canceled,
    /// The host abandoned the evaluation ([`Stopped::Abandoned`]).
    Abandoned,
}

impl From<InternalError> for Failure {
    fn from(error: InternalError) -> Self {
        EvaluationErrorKind::Internal(error).into()
    }
}

impl From<EvaluationErrorKind> for Failure {
    /// A failure that is not a failing call: the stack starts with the
    /// current frame.
    fn from(kind: EvaluationErrorKind) -> Self {
        Halt::Failed(kind).into()
    }
}

impl From<Halt> for Failure {
    /// A stop that is not at a failing call: the stack starts with the
    /// current frame.
    fn from(halt: Halt) -> Self {
        Self { halt, call: None }
    }
}

impl Evaluator<'_> {
    /// Executes steps until the entry frame returns or a step fails.
    fn run(&mut self) -> Result<Value, Stopped> {
        loop {
            let stepped = self.check_policy().and_then(|()| self.step());
            if stepped.is_ok() {
                // The entry's return is a step too: a counted evaluation
                // reports every step that it executed.
                self.steps = self.steps.saturating_add(1);
            }
            match stepped {
                Ok(None) => {}
                Ok(Some(value)) => return Ok(value),
                Err(failure) => return Err(self.error(failure)),
            }
        }
    }

    /// Checks before a step, in this order, that the evaluation is not
    /// canceled and that its step budget allows one more step.
    fn check_policy(&self) -> Result<(), Failure> {
        if self.policy.cancellation.is_canceled() {
            return Err(Halt::Canceled.into());
        }
        if self.steps >= self.policy.max_steps {
            return Err(EvaluationErrorKind::StepBudgetExhausted {
                budget: self.policy.max_steps,
            }
            .into());
        }
        Ok(())
    }

    /// Attaches the stack of active frames to `failure`, innermost first.
    fn error(&self, failure: Failure) -> Stopped {
        let stack = failure
            .call
            .into_iter()
            .chain(iter::once(self.current.info()))
            .chain(self.callers.iter().rev().map(|caller| caller.frame.info()))
            .collect();
        match failure.halt {
            Halt::Failed(kind) => EvaluationError { kind, stack }.into(),
            Halt::Canceled => Stopped::Canceled { stack },
            Halt::Abandoned => Stopped::Abandoned { stack },
        }
    }

    /// Executes one step: the next statement or the terminator of the
    /// current frame. Returns the result of the evaluation once the entry
    /// frame returns.
    fn step(&mut self) -> Result<Option<Value>, Failure> {
        let function = Rc::clone(&self.current.function);
        let block_id = self.current.block;
        let block = function
            .block(block_id)
            .ok_or(InternalError::MissingBlock { block: block_id })?;
        if let Some(statement) = block.statements.get(self.current.statement) {
            self.statement(&statement.kind)?;
            self.current.statement += 1;
            return Ok(None);
        }
        let terminator = block
            .terminator
            .as_ref()
            .ok_or(InternalError::MissingTerminator { block: block_id })?;
        match &terminator.kind {
            TerminatorKind::Return => self.return_(),
            TerminatorKind::Call {
                callee,
                args,
                destination,
                target,
            } => {
                // The frame is entered from here, so that a nested
                // evaluation that the host starts for the callee adds as
                // few Rust frames as possible.
                let callee = self.callee(*callee)?;
                let frame = self.enter(callee, args, terminator.span, false)?;
                self.push(frame, *destination, *target);
                Ok(None)
            }
            TerminatorKind::PathCall {
                left,
                name,
                name_span,
                args,
                destination,
                target,
            } => self.path_call(
                (*left, name, *name_span),
                args,
                terminator.span,
                (*destination, *target),
            ),
            // The other terminators are executed by methods of their own, so
            // that their locals do not enlarge the Rust frame of this method,
            // which a nested evaluation started by the host stacks once per
            // level.
            TerminatorKind::Intrinsic {
                intrinsic,
                args,
                destination,
                target,
            } => {
                let value = self.intrinsic(*intrinsic, args, terminator.span);
                self.continue_with(value, *destination, *target)
            }
            TerminatorKind::Splice {
                literal,
                args,
                destination,
                target,
            } => {
                let value = self.splice(*literal, args, terminator.span);
                self.continue_with(value, *destination, *target)
            }
            TerminatorKind::Class {
                literal,
                step,
                args,
                destination,
                target,
            } => {
                let value = self.class(*literal, *step, args, terminator.span);
                self.continue_with(value, *destination, *target)
            }
        }
    }

    /// Continues after a terminator that pushes no frame and produced
    /// `value`: stores it in `destination` and continues at the start of
    /// `target`.
    fn continue_with(
        &mut self,
        value: Result<Value, Failure>,
        destination: Place,
        target: BlockId,
    ) -> Result<Option<Value>, Failure> {
        self.current.store(destination.local(), value?)?;
        self.current.block = target;
        self.current.statement = 0;
        Ok(None)
    }

    /// Executes the statement `statement` of the current frame. A method of
    /// its own, so that its locals do not enlarge the Rust frame of
    /// [`step`](Self::step), which a nested evaluation started by the host
    /// stacks once per level.
    fn statement(&mut self, statement: &StatementKind) -> Result<(), Failure> {
        match statement {
            StatementKind::Assign { place, value } => {
                let value = self.current.operand(*value)?;
                self.current.store(place.local(), value)?;
            }
            // The value keeps its type, so comparing it needs no host
            // (decision 0029 §8), as for `same_type` (decision 0021 §1).
            StatementKind::Check {
                check,
                place,
                value,
                expected,
            } => {
                let value = self.current.operand(*value)?;
                if !expected.holds(value.ty()) {
                    return Err(EvaluationErrorKind::Mismatch {
                        check: *check,
                        expected: *expected,
                        found: value.ty(),
                    }
                    .into());
                }
                self.current.store(place.local(), value)?;
            }
        }
        Ok(())
    }

    /// Executes the dependent path call `left::name(args)` by the path call
    /// terminator with `span`, whose name has `name_span` (decision 0029
    /// §8): looks the callee up, enters it and suspends the current frame
    /// with `destination` and `target`.
    fn path_call(
        &mut self,
        (left, name, name_span): (Operand, &str, Option<Span>),
        args: &[Operand],
        span: Option<Span>,
        (destination, target): (Place, BlockId),
    ) -> Result<Option<Value>, Failure> {
        let callee = self.look_up(left, name, name_span, span)?;
        let frame = self.enter(callee, args, span, true)?;
        self.push(frame, destination, target);
        Ok(None)
    }

    /// Executes the step `step` of the creation of a type by the class
    /// expression `literal` with the type values `args`, by the class
    /// terminator with `span` (decision 0022 §3): the host performs the step
    /// and returns the resulting type. It pushes no frame.
    ///
    /// If the host refuses, the innermost stack entry has no function and
    /// the span of the terminator, as for an intrinsic.
    fn class(
        &self,
        literal: ClassLiteral,
        step: ClassStep,
        args: &[Operand],
        span: Option<Span>,
    ) -> Result<Value, Failure> {
        let mut values = Vec::with_capacity(args.len());
        for &arg in args {
            match self.current.operand(arg)? {
                Value::Type(handle) => values.push(handle),
                value @ (Value::I32(_)
                | Value::Unit
                | Value::TokenSequence(_)
                | Value::Function(_)
                | Value::Memoized(_)) => {
                    return Err(InternalError::ClassValue { value }.into());
                }
            }
        }
        self.host
            .class(literal, step, &values)
            .map(Value::Type)
            .map_err(|error| Failure {
                halt: halt(error),
                call: Some(FrameInfo {
                    function: None,
                    call_span: span,
                }),
            })
    }

    /// Executes the evaluation of the token-sequence literal with splices
    /// `literal` by the splice terminator with `span` and the values `args`
    /// of its splices (decision 0021 §5): the host creates the sequence and
    /// returns its handle. It pushes no frame.
    ///
    /// If the host refuses, the innermost stack entry has no function and
    /// the span of the terminator, as for an intrinsic.
    fn splice(
        &self,
        literal: SpliceLiteral,
        args: &[Operand],
        span: Option<Span>,
    ) -> Result<Value, Failure> {
        let values = args
            .iter()
            .map(|&arg| self.current.operand(arg).map(Constant::from))
            .collect::<Result<Vec<Constant>, InternalError>>()?;
        self.host
            .splice(literal, &values)
            .map(Value::TokenSequence)
            .map_err(|error| Failure {
                halt: halt(error),
                call: Some(FrameInfo {
                    function: None,
                    call_span: span,
                }),
            })
    }

    /// Executes the call of the intrinsic `intrinsic` with `args` by the
    /// intrinsic terminator with `span` (decision 0015 §2): requests the
    /// intrinsic's operation from the host and returns its result, or
    /// computes it without the host for `same_type` and the arithmetic
    /// intrinsics (decision 0033 §5). It pushes no frame.
    ///
    /// If the call fails, its innermost stack entry has no function and the
    /// span of the terminator.
    fn intrinsic(
        &self,
        intrinsic: Intrinsic,
        args: &[Operand],
        span: Option<Span>,
    ) -> Result<Value, Failure> {
        let at_call = |halt| Failure {
            halt,
            call: Some(FrameInfo {
                function: None,
                call_span: span,
            }),
        };
        let args = args
            .iter()
            .map(|&arg| self.current.operand(arg))
            .collect::<Result<Vec<Value>, InternalError>>()?;
        let mismatch = || {
            at_call(Halt::Failed(EvaluationErrorKind::Internal(
                InternalError::IntrinsicArguments { intrinsic },
            )))
        };
        match intrinsic {
            Intrinsic::ReadEnv => {
                let [Value::TokenSequence(name)] = args[..] else {
                    return Err(mismatch());
                };
                self.host
                    .read_env(name)
                    .map(Value::I32)
                    .map_err(|error| at_call(halt(error)))
            }
            Intrinsic::Inject => {
                let [Value::TokenSequence(tokens)] = args[..] else {
                    return Err(mismatch());
                };
                self.host
                    .inject(tokens, span)
                    .map(|()| Value::Unit)
                    .map_err(|error| at_call(halt(error)))
            }
            Intrinsic::FieldCount => {
                let [Value::Type(ty)] = args[..] else {
                    return Err(mismatch());
                };
                self.host
                    .field_count(ty, span)
                    .map(Value::I32)
                    .map_err(|error| at_call(halt(error)))
            }
            Intrinsic::FieldType => {
                let [Value::Type(ty), Value::I32(index)] = args[..] else {
                    return Err(mismatch());
                };
                self.host
                    .field_type(ty, index, span)
                    .map(Value::Type)
                    .map_err(|error| at_call(halt(error)))
            }
            Intrinsic::FieldName => {
                let [Value::Type(ty), Value::I32(index)] = args[..] else {
                    return Err(mismatch());
                };
                self.host
                    .field_name(ty, index, span)
                    .map(Value::TokenSequence)
                    .map_err(|error| at_call(halt(error)))
            }
            // Handle equality is type identity (decision 0020 §6), so the
            // interpreter answers without the host (decision 0021 §1).
            Intrinsic::SameType => {
                let [Value::Type(first), Value::Type(second)] = args[..] else {
                    return Err(mismatch());
                };
                Ok(Value::I32(i32::from(first == second)))
            }
            // A call of a memoized factory: the factory, then the key
            // (decision 0022 §8).
            Intrinsic::Memoize => {
                let Some((Value::Function(factory), key)) = args.split_first() else {
                    return Err(mismatch());
                };
                if !key
                    .iter()
                    .all(|value| matches!(value, Value::Type(_) | Value::I32(_)))
                {
                    return Err(mismatch());
                }
                self.host
                    .memoize(*factory, key, span)
                    .map(Value::Type)
                    .map_err(|error| at_call(halt(error)))
            }
            // A registration in a compile-time block: the handler
            // (decision 0026 §3).
            Intrinsic::OnClassComplete => {
                let [Value::Function(handler)] = args[..] else {
                    return Err(mismatch());
                };
                self.host
                    .on_class_complete(handler, span)
                    .map(|()| Value::Unit)
                    .map_err(|error| at_call(halt(error)))
            }
            // Checked two's-complement arithmetic, computed without the
            // host (decision 0033 §5); an overflow is a program error
            // (decision 0033 §6).
            Intrinsic::AddI32 | Intrinsic::SubI32 | Intrinsic::MulI32 | Intrinsic::NegI32 => {
                match arithmetic(intrinsic, &args) {
                    Some(Ok(value)) => Ok(Value::I32(value)),
                    Some(Err(kind)) => Err(at_call(Halt::Failed(kind))),
                    None => Err(mismatch()),
                }
            }
        }
    }

    /// Executes a `return` of the current frame: pops it and stores its
    /// return value in the caller's destination, or returns the value if
    /// the current frame is the entry frame.
    fn return_(&mut self) -> Result<Option<Value>, Failure> {
        let value = self.current.read(LocalId::RETURN_PLACE)?;
        let Some(caller) = self.callers.pop() else {
            return Ok(Some(value));
        };
        self.current = caller.frame;
        self.current.store(caller.destination.local(), value)?;
        self.current.block = caller.target;
        self.current.statement = 0;
        Ok(None)
    }

    /// Suspends the current frame at its call terminator, with the
    /// terminator's `destination` and `target`, and continues in `frame`,
    /// the callee's.
    fn push(&mut self, frame: Frame, destination: Place, target: BlockId) {
        let caller = mem::replace(&mut self.current, frame);
        self.callers.push(Suspended {
            frame: caller,
            destination,
            target,
        });
    }

    /// The function that the callee operand `callee` of a call refers to.
    fn callee(&self, callee: Operand) -> Result<FuncId, Failure> {
        let callee = match self.current.operand(callee)? {
            Value::Function(callee) => callee,
            value @ (Value::I32(_)
            | Value::Unit
            | Value::TokenSequence(_)
            | Value::Type(_)
            | Value::Memoized(_)) => {
                return Err(InternalError::NotAFunction { callee: value }.into());
            }
        };
        Ok(callee)
    }

    /// The callee of the dependent path call `left::name(…)` by the path
    /// call terminator with `span` (decision 0029 §8): the host looks up
    /// the static function `name` of the type `left`, whose name has
    /// `name_span`. The caller then enters it like a call, except that a
    /// wrong argument count or argument type is an error of the program.
    ///
    /// The lookup is part of the terminator's step and pushes no frame; if
    /// the host refuses it, the innermost stack entry has no function and
    /// the span of the terminator, as for an intrinsic. Every later failure
    /// names the callee, as for a call.
    fn look_up(
        &self,
        left: Operand,
        name: &str,
        name_span: Option<Span>,
        span: Option<Span>,
    ) -> Result<FuncId, Failure> {
        let ty = match self.current.operand(left)? {
            Value::Type(ty) => ty,
            value @ (Value::I32(_)
            | Value::Unit
            | Value::TokenSequence(_)
            | Value::Function(_)
            | Value::Memoized(_)) => {
                return Err(InternalError::PathCallLeft { value }.into());
            }
        };
        self.host
            .static_function(ty, name, name_span, span)
            .map_err(|error| Failure {
                halt: halt(error),
                call: Some(FrameInfo {
                    function: None,
                    call_span: span,
                }),
            })
    }

    /// Enters `callee` with `args` by the call terminator with `span`:
    /// checks that one more frame stays within the call-depth limit, obtains
    /// the callee from the host and returns its new frame. For a path call
    /// (`path_call`), a wrong argument count or argument type is an error
    /// of the program (decision 0029 §8); for every other call, it is an
    /// internal error (decision 0010 §8).
    fn enter(
        &self,
        callee: FuncId,
        args: &[Operand],
        span: Option<Span>,
        path_call: bool,
    ) -> Result<Frame, Failure> {
        let at_call = |halt| Failure {
            halt,
            call: Some(FrameInfo {
                function: Some(callee),
                call_span: span,
            }),
        };
        let depth = self.callers.len().saturating_add(1);
        let limit = self.policy.max_call_depth;
        if usize::try_from(limit).is_ok_and(|limit| depth >= limit) {
            return Err(at_call(Halt::Failed(
                EvaluationErrorKind::CallDepthExceeded { limit },
            )));
        }
        // A canceled request stops the evaluation like the flag would before the callee's
        // first step: the failing call is the innermost stack entry, which is the callee's
        // frame in that case. An abandoned request stops it the same way, with its own kind.
        let function = self
            .host
            .function(callee)
            .map_err(|error| at_call(halt(error)))?;
        let args: Vec<Value> = args
            .iter()
            .map(|&arg| self.current.operand(arg))
            .collect::<Result<_, _>>()?;
        if path_call {
            check_arguments(&function, &args).map_err(|kind| at_call(Halt::Failed(kind)))?;
        }
        Frame::new(function, Some(callee), span, args)
            .map_err(|error| at_call(Halt::Failed(EvaluationErrorKind::Internal(error))))
    }
}

impl Frame {
    /// Creates the frame of a call of `function` (with ID `id`) by the call
    /// terminator with `call_span`, at the start of the entry block, with
    /// the parameters assigned the values of `args`.
    fn new(
        function: Rc<Function>,
        id: Option<FuncId>,
        call_span: Option<Span>,
        args: Vec<Value>,
    ) -> Result<Self, InternalError> {
        let params: Vec<LocalId> = function.params().collect();
        if params.len() != args.len() {
            return Err(InternalError::ArgumentCount {
                expected: params.len(),
                found: args.len(),
            });
        }
        let locals = vec![None; function.locals().count()];
        let mut frame = Self {
            function,
            id,
            locals,
            block: BlockId::ENTRY,
            statement: 0,
            call_span,
        };
        for (param, arg) in iter::zip(params, args) {
            frame.store(param, arg)?;
        }
        Ok(frame)
    }

    /// The entry of the frame in an error's stack.
    const fn info(&self) -> FrameInfo {
        FrameInfo {
            function: self.id,
            call_span: self.call_span,
        }
    }

    /// Stores `value` in `local`, which must have the value's type, or a
    /// type of values known per call that [holds](Type::holds) it; the value
    /// keeps its type.
    fn store(&mut self, local: LocalId, value: Value) -> Result<(), InternalError> {
        let expected = self
            .function
            .local(local)
            .ok_or(InternalError::MissingLocal { local })?
            .ty();
        if !expected.holds(value.ty()) {
            return Err(InternalError::TypeMismatch {
                local,
                expected,
                found: value.ty(),
            });
        }
        *self.slot_mut(local)? = Some(value);
        Ok(())
    }

    /// The value of `operand`: a constant, or the value of the copied
    /// place's local, which must be assigned.
    fn operand(&self, operand: Operand) -> Result<Value, InternalError> {
        match operand {
            Operand::Constant(constant) => Ok(constant.into()),
            Operand::Copy(place) => self.read(place.local()),
        }
    }

    /// The value of `local`, which must be assigned.
    fn read(&self, local: LocalId) -> Result<Value, InternalError> {
        usize::try_from(local.index())
            .ok()
            .and_then(|index| self.locals.get(index).copied())
            .ok_or(InternalError::MissingLocal { local })?
            .ok_or(InternalError::UnassignedLocal { local })
    }

    /// The slot of `local`.
    fn slot_mut(&mut self, local: LocalId) -> Result<&mut Option<Value>, InternalError> {
        usize::try_from(local.index())
            .ok()
            .and_then(|index| self.locals.get_mut(index))
            .ok_or(InternalError::MissingLocal { local })
    }
}

/// Checks the values `args` of the arguments of a path call against the
/// parameters of its callee `function` (decision 0029 §8):
/// returns the error of the program for a wrong argument count or the first
/// argument whose type differs from its parameter's.
fn check_arguments(function: &Function, args: &[Value]) -> Result<(), EvaluationErrorKind> {
    let params: Vec<Type> = function.param_types().collect();
    if params.len() != args.len() {
        return Err(EvaluationErrorKind::PathCallArgumentCount {
            expected: params.len(),
            found: args.len(),
        });
    }
    for (index, (expected, arg)) in iter::zip(params, args).enumerate() {
        if !expected.holds(arg.ty()) {
            return Err(EvaluationErrorKind::PathCallArgumentType {
                index,
                expected,
                found: arg.ty(),
            });
        }
    }
    Ok(())
}

/// The result of the call of the arithmetic intrinsic `intrinsic` with
/// `args` (decision 0033 §5): checked two's-complement `I32` arithmetic.
/// Returns the result, or [`EvaluationErrorKind::ArithmeticOverflow`] with
/// the operands if it does not fit in `I32` (decision 0033 §6); `None` if
/// `intrinsic` is not arithmetic or `args` do not match its parameters.
fn arithmetic(intrinsic: Intrinsic, args: &[Value]) -> Option<Result<i32, EvaluationErrorKind>> {
    let (result, first, second) = match (intrinsic, args) {
        (Intrinsic::AddI32, &[Value::I32(lhs), Value::I32(rhs)]) => {
            (lhs.checked_add(rhs), lhs, Some(rhs))
        }
        (Intrinsic::SubI32, &[Value::I32(lhs), Value::I32(rhs)]) => {
            (lhs.checked_sub(rhs), lhs, Some(rhs))
        }
        (Intrinsic::MulI32, &[Value::I32(lhs), Value::I32(rhs)]) => {
            (lhs.checked_mul(rhs), lhs, Some(rhs))
        }
        (Intrinsic::NegI32, &[Value::I32(operand)]) => (operand.checked_neg(), operand, None),
        _ => return None,
    };
    Some(
        result.ok_or_else(|| EvaluationErrorKind::ArithmeticOverflow {
            intrinsic,
            operands: iter::once(first).chain(second).collect(),
        }),
    )
}

/// How the evaluation stops when the host does not serve a request with
/// `error`: a refusal fails it, a canceled or abandoned request stops it.
fn halt(error: HostError) -> Halt {
    match error {
        HostError::Refused(refusal) => Halt::Failed(EvaluationErrorKind::Host(refusal)),
        HostError::Canceled => Halt::Canceled,
        HostError::Abandoned => Halt::Abandoned,
    }
}
