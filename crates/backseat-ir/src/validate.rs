//! Structural validation of BIR programs.
//!
//! The validator checks the structural rules every BIR consumer relies on;
//! it does not check semantic properties such as initialization or
//! ownership, which belong to later analyses.

use std::fmt;

use crate::id::{BlockId, FuncId, LocalId};
use crate::instruction::{Operand, Place, StatementKind, TerminatorKind};
use crate::intrinsic::Intrinsic;
use crate::program::{Function, LocalDecl, Program, Signature, position};
use crate::ty::{ClassLiteral, ClassStep, Constant, SpliceLiteral, Type};

/// Position of an instruction within a basic block.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Position {
    /// The statement at this zero-based position.
    Statement(usize),
    /// The terminator.
    Terminator,
}

/// Location of an instruction within a program.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Location {
    /// The function containing the instruction.
    pub function: FuncId,
    /// The block containing the instruction.
    pub block: BlockId,
    /// The instruction within the block.
    pub position: Position,
}

/// Formats the location as e.g. `fn1, bb0, statement 2` or
/// `fn1, bb0, terminator`.
impl fmt::Display for Location {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}, {}, ", self.function, self.block)?;
        match self.position {
            Position::Statement(index) => write!(f, "statement {index}"),
            Position::Terminator => f.write_str("terminator"),
        }
    }
}

/// A violation of a structural BIR rule.
#[derive(Clone, PartialEq, Eq, Debug, thiserror::Error)]
pub enum ValidationError {
    /// The function has no basic blocks, so it has no entry block.
    #[error("{function} has no entry block")]
    MissingEntryBlock {
        /// The function without blocks.
        function: FuncId,
    },
    /// A basic block has no terminator.
    #[error("{function}, {block} has no terminator")]
    MissingTerminator {
        /// The function containing the block.
        function: FuncId,
        /// The block without terminator.
        block: BlockId,
    },
    /// An instruction refers to a local the function does not declare.
    #[error("{location}: unknown local {local}")]
    UnknownLocal {
        /// The referring instruction.
        location: Location,
        /// The undeclared local.
        local: LocalId,
    },
    /// A terminator refers to a block the function does not have.
    #[error("{location}: unknown block {target}")]
    UnknownBlock {
        /// The referring terminator.
        location: Location,
        /// The nonexistent block.
        target: BlockId,
    },
    /// A function constant names a function the program does not have.
    #[error("{location}: unknown function {function}")]
    UnknownFunction {
        /// The instruction using the constant.
        location: Location,
        /// The nonexistent function.
        function: FuncId,
    },
    /// The callee of a call is not a function reference.
    #[error("{location}: cannot call a value of type {callee_type}")]
    NotCallable {
        /// The call.
        location: Location,
        /// Type of the callee operand.
        callee_type: Type,
    },
    /// A value is stored in a place of a different type: the value of an
    /// assignment, or the return value of a call stored in its destination.
    #[error(
        "{location}: cannot store a value of type {value_type} in {place} of type {place_type}"
    )]
    AssignmentTypeMismatch {
        /// The assignment or call.
        location: Location,
        /// The assigned place.
        place: Place,
        /// Type of the place.
        place_type: Type,
        /// Type of the stored value.
        value_type: Type,
    },
    /// A call passes a different number of arguments than the callee has
    /// parameters.
    #[error("{location}: {callee} takes {expected} arguments, but {found} were passed")]
    ArgumentCountMismatch {
        /// The call.
        location: Location,
        /// The called function.
        callee: FuncId,
        /// Number of parameters of the callee.
        expected: usize,
        /// Number of passed arguments.
        found: usize,
    },
    /// A call argument has a different type than the corresponding
    /// parameter.
    #[error(
        "{location}: argument {index} of the call to {callee} has type {found}, but {expected} was expected"
    )]
    ArgumentTypeMismatch {
        /// The call.
        location: Location,
        /// The called function.
        callee: FuncId,
        /// Zero-based position of the argument.
        index: usize,
        /// Type of the parameter.
        expected: Type,
        /// Type of the argument.
        found: Type,
    },
    /// A call of an intrinsic passes a different number of arguments than
    /// the intrinsic has parameters.
    #[error(
        "{location}: intrinsic {intrinsic} takes {expected} arguments, but {found} were passed"
    )]
    IntrinsicArgumentCountMismatch {
        /// The call.
        location: Location,
        /// The called intrinsic.
        intrinsic: Intrinsic,
        /// Number of parameters of the intrinsic.
        expected: usize,
        /// Number of passed arguments.
        found: usize,
    },
    /// An argument of a call of an intrinsic has a different type than the
    /// corresponding parameter.
    #[error(
        "{location}: argument {index} of the call to intrinsic {intrinsic} has type {found}, but {expected} was expected"
    )]
    IntrinsicArgumentTypeMismatch {
        /// The call.
        location: Location,
        /// The called intrinsic.
        intrinsic: Intrinsic,
        /// Zero-based position of the argument.
        index: usize,
        /// Type of the parameter.
        expected: Type,
        /// Type of the argument.
        found: Type,
    },
    /// A value of a splice has a type that cannot be spliced (decision
    /// 0021-reflection, §6): only `I32`, `TokenSequence` and `Type` can.
    #[error(
        "{location}: value {index} of the splice of {literal} has type {found}, which cannot be spliced"
    )]
    SpliceValueType {
        /// The splice terminator.
        location: Location,
        /// The literal of the splice terminator.
        literal: SpliceLiteral,
        /// Zero-based position of the value.
        index: usize,
        /// Type of the value.
        found: Type,
    },
    /// The first argument of a call of the memo intrinsic
    /// [`Intrinsic::Memoize`] is not a constant function whose parameters
    /// are each a `Type` or an `I32` and that returns `Type` (decision
    /// 0022-factories-and-identity, §8).
    #[error("{location}: the first argument of intrinsic Memoize is not a memoizable factory")]
    MemoFactory {
        /// The call.
        location: Location,
        /// Type of the first argument, if there is one and its type is known.
        found: Option<Type>,
    },
    /// A call of the registration intrinsic
    /// [`Intrinsic::OnClassComplete`] does not have exactly one argument, a
    /// constant function (decision
    /// 0026-initialization-hooks-and-edit-ownership, §3).
    #[error("{location}: the argument of intrinsic on_class_complete is not a constant function")]
    HookHandler {
        /// The call.
        location: Location,
        /// Type of the first argument, if there is one and its type is known.
        found: Option<Type>,
    },
    /// A value of a step of a class creation is not a `Type` (decision
    /// 0022-factories-and-identity, §3), or the step has the wrong number of
    /// values: none for `begin`, one for `end`, at least one for `member`.
    #[error(
        "{location}: the step `{step}` of the creation of {literal} has a value that is not a `Type` or the wrong number of values"
    )]
    ClassValue {
        /// The class terminator.
        location: Location,
        /// The class expression of the terminator.
        literal: ClassLiteral,
        /// The step of the terminator.
        step: ClassStep,
        /// Type of the first value that is not a `Type`, if there is one.
        found: Option<Type>,
    },
}

impl Program {
    /// Checks the structural rules of BIR and returns all violations.
    ///
    /// The rules are:
    ///
    /// - Every function has an entry block, and every block has a
    ///   terminator.
    /// - All referenced locals, blocks and functions exist; a function
    ///   constant may name a function with a body or an extern function.
    /// - A stored value has the type of its place; this includes the return
    ///   value of a call and its destination.
    /// - The callee of a call is a function reference, and the call passes
    ///   one argument per parameter of the callee, each of the parameter's
    ///   type. A call of an intrinsic passes one argument per parameter of
    ///   the intrinsic, each of the parameter's type, and its destination has
    ///   the intrinsic's return type; a call of the memo intrinsic passes a
    ///   factory, a function constant whose parameters are each a `Type` or
    ///   an `I32` and that returns `Type`, then one argument per parameter
    ///   of the factory, and stores a `Type`.
    /// - The values of a splice terminator are each an `I32`, a
    ///   `TokenSequence` or a `Type`, and its destination is a
    ///   `TokenSequence`.
    ///
    /// # Errors
    ///
    /// Returns every violation found, ordered by function, block and
    /// position within the block. The list is never empty.
    pub fn validate(&self) -> Result<(), Vec<ValidationError>> {
        let mut validator = Validator::new(Callees::Program(self));
        for (id, function) in self.functions() {
            validator.function(id, function);
        }
        validator.finish()
    }
}

impl Function {
    /// Checks the structural rules of BIR for this function alone, as
    /// [`Program::validate`] does for each function of a program, and
    /// returns all violations.
    ///
    /// `id` is the function's ID, which the violations name, and
    /// `signatures` is the signature table of the functions it may refer to,
    /// indexed by [`FuncId`]: a function constant must name an entry of the
    /// table, and a call is checked against the callee's entry. The bodies
    /// of other functions are not needed. A function that refers to itself
    /// needs its own entry in the table.
    ///
    /// # Errors
    ///
    /// Returns every violation found, ordered by block and position within
    /// the block. The list is never empty.
    pub fn validate(
        &self,
        id: FuncId,
        signatures: &[Signature],
    ) -> Result<(), Vec<ValidationError>> {
        self.validate_with(id, &|callee| {
            signatures.get(position(callee.index())?).cloned()
        })
    }

    /// Checks the structural rules of BIR for this function alone, like
    /// [`validate`](Self::validate), with the signatures of the functions it
    /// may refer to given by `signature` instead of a table: `signature`
    /// returns the signature of the function with an ID, or `None` if no
    /// function has the ID.
    ///
    /// This suits a caller whose function IDs are not dense, such as
    /// semantic analysis while it constructs a program (decision
    /// 0014-transactions-and-compile-time-blocks, §5).
    ///
    /// # Errors
    ///
    /// Returns every violation found, ordered by block and position within
    /// the block. The list is never empty.
    pub fn validate_with(
        &self,
        id: FuncId,
        signature: &dyn Fn(FuncId) -> Option<Signature>,
    ) -> Result<(), Vec<ValidationError>> {
        let mut validator = Validator::new(Callees::Lookup(signature));
        validator.function(id, self);
        validator.finish()
    }
}

/// Where a validation run finds the functions that function constants name.
#[derive(Clone, Copy)]
enum Callees<'a> {
    /// The functions of the validated program.
    Program(&'a Program),
    /// A function that returns the signature of each function.
    Lookup(&'a dyn Fn(FuncId) -> Option<Signature>),
}

impl Callees<'_> {
    /// The signature of the function `id`, or `None` if it does not exist.
    fn signature(self, id: FuncId) -> Option<Signature> {
        match self {
            Self::Program(program) => program.signature(id),
            Self::Lookup(signature) => signature(id),
        }
    }

    /// Whether the function `id` exists.
    fn contains(self, id: FuncId) -> bool {
        match self {
            Self::Program(program) => program.signature(id).is_some(),
            Self::Lookup(signature) => signature(id).is_some(),
        }
    }
}

/// State of one validation run.
struct Validator<'a> {
    /// The functions that function constants may name.
    callees: Callees<'a>,
    /// Violations found so far.
    errors: Vec<ValidationError>,
}

impl<'a> Validator<'a> {
    /// A validation run that finds called functions in `callees`.
    const fn new(callees: Callees<'a>) -> Self {
        Self {
            callees,
            errors: Vec::new(),
        }
    }

    /// The result of the run: `Ok` if no violation was found.
    fn finish(self) -> Result<(), Vec<ValidationError>> {
        if self.errors.is_empty() {
            Ok(())
        } else {
            Err(self.errors)
        }
    }

    /// Validates the function `function` with ID `id`.
    fn function(&mut self, id: FuncId, function: &Function) {
        if function.block(BlockId::ENTRY).is_none() {
            self.errors
                .push(ValidationError::MissingEntryBlock { function: id });
        }
        for (block_id, block) in function.blocks() {
            for (index, statement) in block.statements.iter().enumerate() {
                let location = Location {
                    function: id,
                    block: block_id,
                    position: Position::Statement(index),
                };
                match &statement.kind {
                    StatementKind::Assign { place, value } => {
                        let value_type = self.operand(function, location, *value);
                        self.store(function, location, *place, value_type);
                    }
                }
            }
            let Some(terminator) = &block.terminator else {
                self.errors.push(ValidationError::MissingTerminator {
                    function: id,
                    block: block_id,
                });
                continue;
            };
            let location = Location {
                function: id,
                block: block_id,
                position: Position::Terminator,
            };
            match &terminator.kind {
                TerminatorKind::Return => {}
                TerminatorKind::Call {
                    callee,
                    args,
                    destination,
                    target,
                } => {
                    self.call(function, location, *callee, args, *destination);
                    self.target(function, location, *target);
                }
                TerminatorKind::Intrinsic {
                    intrinsic,
                    args,
                    destination,
                    target,
                } => {
                    self.intrinsic(function, location, *intrinsic, args, *destination);
                    self.target(function, location, *target);
                }
                TerminatorKind::Splice {
                    literal,
                    args,
                    destination,
                    target,
                } => {
                    self.splice(function, location, *literal, args, *destination);
                    self.target(function, location, *target);
                }
                TerminatorKind::Class {
                    literal,
                    step,
                    args,
                    destination,
                    target,
                } => {
                    self.class(function, location, (*literal, *step), args, *destination);
                    self.target(function, location, *target);
                }
            }
        }
    }

    /// Validates that the block `target` of the terminator at `location`
    /// exists.
    fn target(&mut self, function: &Function, location: Location, target: BlockId) {
        if function.block(target).is_none() {
            self.errors
                .push(ValidationError::UnknownBlock { location, target });
        }
    }

    /// Validates the splice terminator of `literal` with the values `args`
    /// whose sequence is stored in `destination`.
    fn splice(
        &mut self,
        function: &Function,
        location: Location,
        literal: SpliceLiteral,
        args: &[Operand],
        destination: Place,
    ) {
        for (index, arg) in args.iter().enumerate() {
            if let Some(found) = self.operand(function, location, *arg)
                && !matches!(found, Type::I32 | Type::TokenSequence | Type::Type)
            {
                self.errors.push(ValidationError::SpliceValueType {
                    location,
                    literal,
                    index,
                    found,
                });
            }
        }
        self.store(function, location, destination, Some(Type::TokenSequence));
    }

    /// Validates the step `step` of the creation of a type by `literal`
    /// with the values `args`, whose result is stored in `destination`.
    fn class(
        &mut self,
        function: &Function,
        location: Location,
        (literal, step): (ClassLiteral, ClassStep),
        args: &[Operand],
        destination: Place,
    ) {
        let types: Vec<Option<Type>> = args
            .iter()
            .map(|arg| self.operand(function, location, *arg))
            .collect();
        let found = types
            .iter()
            .flatten()
            .find(|&&ty| ty != Type::Type)
            .copied();
        let count_ok = match step {
            ClassStep::Begin => args.is_empty(),
            ClassStep::Member(_) => !args.is_empty(),
            ClassStep::End => args.len() == 1,
        };
        if found.is_some() || !count_ok {
            self.errors.push(ValidationError::ClassValue {
                location,
                literal,
                step,
                found,
            });
        }
        self.store(function, location, destination, Some(Type::Type));
    }

    /// Validates a call of the intrinsic `intrinsic` with `args` whose
    /// result is stored in `destination`.
    fn intrinsic(
        &mut self,
        function: &Function,
        location: Location,
        intrinsic: Intrinsic,
        args: &[Operand],
        destination: Place,
    ) {
        if intrinsic == Intrinsic::Memoize {
            self.memo(function, location, args, destination);
            return;
        }
        if intrinsic == Intrinsic::OnClassComplete {
            self.registration(function, location, args, destination);
            return;
        }
        let arg_types: Vec<Option<Type>> = args
            .iter()
            .map(|arg| self.operand(function, location, *arg))
            .collect();
        let param_types = intrinsic.params();
        if param_types.len() == arg_types.len() {
            for (index, (&found, &expected)) in arg_types.iter().zip(param_types).enumerate() {
                if let Some(found) = found
                    && found != expected
                {
                    self.errors
                        .push(ValidationError::IntrinsicArgumentTypeMismatch {
                            location,
                            intrinsic,
                            index,
                            expected,
                            found,
                        });
                }
            }
        } else {
            self.errors
                .push(ValidationError::IntrinsicArgumentCountMismatch {
                    location,
                    intrinsic,
                    expected: param_types.len(),
                    found: arg_types.len(),
                });
        }
        self.store(
            function,
            location,
            destination,
            Some(intrinsic.return_type()),
        );
    }

    /// Validates a call of the memo intrinsic with `args`, the factory and
    /// its arguments, whose type is stored in `destination` (decision
    /// 0022-factories-and-identity, §8).
    fn memo(
        &mut self,
        function: &Function,
        location: Location,
        args: &[Operand],
        destination: Place,
    ) {
        let arg_types: Vec<Option<Type>> = args
            .iter()
            .map(|arg| self.operand(function, location, *arg))
            .collect();
        let factory = match args.first() {
            Some(&Operand::Constant(Constant::Function(factory))) => Some(factory),
            Some(Operand::Constant(_) | Operand::Copy(_)) | None => None,
        };
        let signature = factory
            .and_then(|factory| Some((factory, self.callees.signature(factory)?)))
            .filter(|(_, signature)| {
                signature.return_type() == Type::Type
                    && signature
                        .params()
                        .iter()
                        .all(|&param| matches!(param, Type::Type | Type::I32))
            });
        match signature {
            Some((factory, signature)) => {
                let keys = arg_types.get(1..).unwrap_or_default();
                self.arguments(location, factory, signature.params(), keys);
            }
            None => self.errors.push(ValidationError::MemoFactory {
                location,
                found: arg_types.first().copied().flatten(),
            }),
        }
        self.store(function, location, destination, Some(Type::Type));
    }

    /// Validates a call of the registration intrinsic with `args`, whose
    /// `Unit` is stored in `destination` (decision
    /// 0026-initialization-hooks-and-edit-ownership, §3): exactly one
    /// argument, a constant function, whose signature the hook run checks.
    fn registration(
        &mut self,
        function: &Function,
        location: Location,
        args: &[Operand],
        destination: Place,
    ) {
        let arg_types: Vec<Option<Type>> = args
            .iter()
            .map(|arg| self.operand(function, location, *arg))
            .collect();
        if !matches!(args, [Operand::Constant(Constant::Function(_))]) {
            self.errors.push(ValidationError::HookHandler {
                location,
                found: arg_types.first().copied().flatten(),
            });
        }
        self.store(function, location, destination, Some(Type::Unit));
    }

    /// Validates the types `arg_types` of the arguments of a call of
    /// `callee`, whose parameters have the types `param_types`.
    fn arguments(
        &mut self,
        location: Location,
        callee: FuncId,
        param_types: &[Type],
        arg_types: &[Option<Type>],
    ) {
        if param_types.len() == arg_types.len() {
            for (index, (&found, &expected)) in arg_types.iter().zip(param_types).enumerate() {
                if let Some(found) = found
                    && found != expected
                {
                    self.errors.push(ValidationError::ArgumentTypeMismatch {
                        location,
                        callee,
                        index,
                        expected,
                        found,
                    });
                }
            }
        } else {
            self.errors.push(ValidationError::ArgumentCountMismatch {
                location,
                callee,
                expected: param_types.len(),
                found: arg_types.len(),
            });
        }
    }

    /// Validates a call of `callee` with `args` whose return value is stored
    /// in `destination`.
    fn call(
        &mut self,
        function: &Function,
        location: Location,
        callee: Operand,
        args: &[Operand],
        destination: Place,
    ) {
        let callee_type = self.operand(function, location, callee);
        let arg_types: Vec<Option<Type>> = args
            .iter()
            .map(|arg| self.operand(function, location, *arg))
            .collect();
        let callee = match callee_type {
            Some(Type::Function(callee)) => callee,
            // A copy of an unknown local was reported by `operand`.
            None => {
                self.place_type(function, location, destination);
                return;
            }
            Some(
                callee_type @ (Type::I32
                | Type::Unit
                | Type::TokenSequence
                | Type::Type
                | Type::Memoized(_)),
            ) => {
                self.errors.push(ValidationError::NotCallable {
                    location,
                    callee_type,
                });
                self.place_type(function, location, destination);
                return;
            }
        };
        let Some(signature) = self.callees.signature(callee) else {
            // A function constant of an unknown function was reported by
            // `operand`.
            self.place_type(function, location, destination);
            return;
        };
        self.arguments(location, callee, signature.params(), &arg_types);
        self.store(
            function,
            location,
            destination,
            Some(signature.return_type()),
        );
    }

    /// Validates `operand` of an instruction of `function` and returns its
    /// type, or `None` if it copies a local that `function` does not
    /// declare.
    fn operand(
        &mut self,
        function: &Function,
        location: Location,
        operand: Operand,
    ) -> Option<Type> {
        match operand {
            Operand::Constant(Constant::Function(callee) | Constant::Memoized(callee))
                if !self.callees.contains(callee) =>
            {
                self.errors.push(ValidationError::UnknownFunction {
                    location,
                    function: callee,
                });
            }
            Operand::Copy(place) => return self.place_type(function, location, place),
            Operand::Constant(
                Constant::I32(_)
                | Constant::Unit
                | Constant::TokenSequence(_)
                | Constant::Type(_)
                | Constant::Function(_)
                | Constant::Memoized(_),
            ) => {}
        }
        operand.ty(function)
    }

    /// Validates storing a value of type `value_type` in `place`; a value
    /// of unknown type (reported where it is read) is not checked.
    fn store(
        &mut self,
        function: &Function,
        location: Location,
        place: Place,
        value_type: Option<Type>,
    ) {
        if let Some(place_type) = self.place_type(function, location, place)
            && let Some(value_type) = value_type
            && place_type != value_type
        {
            self.errors.push(ValidationError::AssignmentTypeMismatch {
                location,
                place,
                place_type,
                value_type,
            });
        }
    }

    /// Type of `place`, or `None` after reporting that its local does not
    /// exist.
    fn place_type(
        &mut self,
        function: &Function,
        location: Location,
        place: Place,
    ) -> Option<Type> {
        let local = function.local(place.local());
        if local.is_none() {
            self.errors.push(ValidationError::UnknownLocal {
                location,
                local: place.local(),
            });
        }
        local.map(LocalDecl::ty)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::instruction::{BasicBlock, Statement, Terminator};
    use crate::program::ExternFunction;
    use crate::ty::{TokenSequenceHandle, TypeHandle};

    /// `place = const 1: I32` as a statement.
    fn assign_one(place: LocalId) -> Statement {
        Statement::assign(place.into(), Constant::I32(1).into())
    }

    /// A function `f` with parameters `params`, returning `I32`, whose only
    /// block runs `statements` and ends with `terminator`.
    fn function(params: &[Type], statements: Vec<Statement>, terminator: Terminator) -> Function {
        let mut function = Function::new("f", params.iter().copied(), Type::I32).unwrap();
        function
            .add_block(BasicBlock::with_terminator(statements, terminator))
            .unwrap();
        function
    }

    /// A program with one function, see [`function`].
    fn program_with(statements: Vec<Statement>, terminator: Terminator) -> Program {
        let mut program = Program::new();
        program
            .add_function(function(&[], statements, terminator))
            .unwrap();
        program
    }

    /// A program of a valid callee `fn0` with parameters `params` and a
    /// caller `fn1` whose entry block ends with `call`, followed by a
    /// returning `bb1`.
    fn program_with_call(params: &[Type], call: Terminator) -> Program {
        let mut program = Program::new();
        program
            .add_function(function(
                params,
                vec![assign_one(LocalId::RETURN_PLACE)],
                Terminator::return_(),
            ))
            .unwrap();
        let mut caller = function(&[], Vec::new(), call);
        caller
            .add_block(BasicBlock::with_terminator(
                Vec::new(),
                Terminator::return_(),
            ))
            .unwrap();
        program.add_function(caller).unwrap();
        program
    }

    /// A direct call of `fn0` with `args`, storing the result in
    /// `destination` and continuing at `bb1`.
    fn call_fn0(args: Vec<Operand>, destination: LocalId) -> Terminator {
        Terminator::call(FuncId::new(0), args, destination.into(), BlockId::new(1))
    }

    /// Location of the statement at `index` in `fn0`, `bb0`.
    const fn statement(index: usize) -> Location {
        Location {
            function: FuncId::new(0),
            block: BlockId::ENTRY,
            position: Position::Statement(index),
        }
    }

    /// The location of the terminator of `fn1`, `bb0`.
    const CALL: Location = Location {
        function: FuncId::new(1),
        block: BlockId::ENTRY,
        position: Position::Terminator,
    };

    /// Validates `program` and returns its errors.
    fn errors(program: &Program) -> Vec<ValidationError> {
        program.validate().unwrap_err()
    }

    #[test]
    fn valid_call_with_arguments_passes() {
        let call = call_fn0(vec![Constant::I32(1).into()], LocalId::RETURN_PLACE);
        assert_eq!(program_with_call(&[Type::I32], call).validate(), Ok(()));
    }

    #[test]
    fn function_constant_can_be_stored_in_a_local_of_its_type() {
        let mut function = Function::new("f", [], Type::I32).unwrap();
        let local = function.add_local(Type::Function(FuncId::new(0))).unwrap();
        function
            .add_block(BasicBlock::with_terminator(
                vec![
                    Statement::assign(local.into(), Constant::Function(FuncId::new(0)).into()),
                    assign_one(LocalId::RETURN_PLACE),
                ],
                Terminator::return_(),
            ))
            .unwrap();
        let mut program = Program::new();
        program.add_function(function).unwrap();
        assert_eq!(program.validate(), Ok(()));
    }

    #[test]
    fn function_without_blocks_is_rejected() {
        let mut program = Program::new();
        program
            .add_function(Function::new("f", [], Type::I32).unwrap())
            .unwrap();
        let errors = errors(&program);
        assert_eq!(
            errors,
            [ValidationError::MissingEntryBlock {
                function: FuncId::new(0)
            }]
        );
        assert_eq!(errors[0].to_string(), "fn0 has no entry block");
    }

    #[test]
    fn block_without_terminator_is_rejected() {
        let mut function = function(&[], Vec::new(), Terminator::return_());
        function.add_block(BasicBlock::new()).unwrap();
        let mut program = Program::new();
        program.add_function(function).unwrap();
        let errors = errors(&program);
        assert_eq!(
            errors,
            [ValidationError::MissingTerminator {
                function: FuncId::new(0),
                block: BlockId::new(1),
            }]
        );
        assert_eq!(errors[0].to_string(), "fn0, bb1 has no terminator");
    }

    #[test]
    fn assignment_to_unknown_local_is_rejected() {
        let program = program_with(
            vec![
                assign_one(LocalId::RETURN_PLACE),
                assign_one(LocalId::new(1)),
            ],
            Terminator::return_(),
        );
        let errors = errors(&program);
        assert_eq!(
            errors,
            [ValidationError::UnknownLocal {
                location: statement(1),
                local: LocalId::new(1),
            }]
        );
        assert_eq!(
            errors[0].to_string(),
            "fn0, bb0, statement 1: unknown local %1"
        );
    }

    #[test]
    fn call_result_in_unknown_local_is_rejected() {
        let call = call_fn0(Vec::new(), LocalId::new(1));
        assert_eq!(
            errors(&program_with_call(&[], call)),
            [ValidationError::UnknownLocal {
                location: CALL,
                local: LocalId::new(1),
            }]
        );
    }

    #[test]
    fn call_continuing_at_unknown_block_is_rejected() {
        let call = Terminator::call(
            FuncId::new(0),
            Vec::new(),
            LocalId::RETURN_PLACE.into(),
            BlockId::new(2),
        );
        let errors = errors(&program_with_call(&[], call));
        assert_eq!(
            errors,
            [ValidationError::UnknownBlock {
                location: CALL,
                target: BlockId::new(2),
            }]
        );
        assert_eq!(
            errors[0].to_string(),
            "fn1, bb0, terminator: unknown block bb2"
        );
    }

    #[test]
    fn call_of_unknown_function_is_rejected() {
        let call = Terminator::call(
            FuncId::new(2),
            Vec::new(),
            LocalId::new(1).into(),
            BlockId::new(1),
        );
        let errors = errors(&program_with_call(&[], call));
        // The destination is still checked.
        assert_eq!(
            errors,
            [
                ValidationError::UnknownFunction {
                    location: CALL,
                    function: FuncId::new(2),
                },
                ValidationError::UnknownLocal {
                    location: CALL,
                    local: LocalId::new(1),
                },
            ]
        );
        assert_eq!(
            errors[0].to_string(),
            "fn1, bb0, terminator: unknown function fn2"
        );
    }

    #[test]
    fn constant_of_unknown_function_is_rejected() {
        let mut function = Function::new("f", [], Type::I32).unwrap();
        let local = function.add_local(Type::Function(FuncId::new(1))).unwrap();
        function
            .add_block(BasicBlock::with_terminator(
                vec![
                    assign_one(LocalId::RETURN_PLACE),
                    Statement::assign(local.into(), Constant::Function(FuncId::new(1)).into()),
                ],
                Terminator::return_(),
            ))
            .unwrap();
        let mut program = Program::new();
        program.add_function(function).unwrap();
        assert_eq!(
            errors(&program),
            [ValidationError::UnknownFunction {
                location: statement(1),
                function: FuncId::new(1),
            }]
        );
    }

    #[test]
    fn call_of_non_function_is_rejected() {
        let mut program = program_with_call(&[], call_fn0(Vec::new(), LocalId::new(1)));
        let caller = program.function_mut(FuncId::new(1)).unwrap();
        let entry = caller.block_mut(BlockId::ENTRY).unwrap();
        entry.terminator = Some(Terminator::new(TerminatorKind::Call {
            callee: Constant::I32(0).into(),
            args: Vec::new(),
            destination: LocalId::RETURN_PLACE.into(),
            target: BlockId::new(1),
        }));
        let errors = errors(&program);
        assert_eq!(
            errors,
            [ValidationError::NotCallable {
                location: CALL,
                callee_type: Type::I32,
            }]
        );
        assert_eq!(
            errors[0].to_string(),
            "fn1, bb0, terminator: cannot call a value of type I32"
        );
    }

    #[test]
    fn assignment_of_mismatched_type_is_rejected() {
        let program = program_with(
            vec![Statement::assign(
                LocalId::RETURN_PLACE.into(),
                Constant::Function(FuncId::new(0)).into(),
            )],
            Terminator::return_(),
        );
        let errors = errors(&program);
        assert_eq!(
            errors,
            [ValidationError::AssignmentTypeMismatch {
                location: statement(0),
                place: LocalId::RETURN_PLACE.into(),
                place_type: Type::I32,
                value_type: Type::Function(FuncId::new(0)),
            }]
        );
        assert_eq!(
            errors[0].to_string(),
            "fn0, bb0, statement 0: cannot store a value of type function fn0 in %0 of type I32"
        );
    }

    #[test]
    fn call_result_of_mismatched_type_is_rejected() {
        let mut program = program_with_call(&[], call_fn0(Vec::new(), LocalId::new(1)));
        let caller = program.function_mut(FuncId::new(1)).unwrap();
        let local = caller.add_local(Type::Function(FuncId::new(0))).unwrap();
        assert_eq!(local, LocalId::new(1));
        assert_eq!(
            errors(&program),
            [ValidationError::AssignmentTypeMismatch {
                location: CALL,
                place: local.into(),
                place_type: Type::Function(FuncId::new(0)),
                value_type: Type::I32,
            }]
        );
    }

    #[test]
    fn wrong_argument_count_is_rejected() {
        let call = call_fn0(vec![Constant::I32(1).into()], LocalId::RETURN_PLACE);
        let errors = errors(&program_with_call(&[], call));
        assert_eq!(
            errors,
            [ValidationError::ArgumentCountMismatch {
                location: CALL,
                callee: FuncId::new(0),
                expected: 0,
                found: 1,
            }]
        );
        assert_eq!(
            errors[0].to_string(),
            "fn1, bb0, terminator: fn0 takes 0 arguments, but 1 were passed"
        );
    }

    #[test]
    fn argument_of_mismatched_type_is_rejected() {
        let call = call_fn0(
            vec![
                Constant::I32(1).into(),
                Constant::Function(FuncId::new(1)).into(),
            ],
            LocalId::RETURN_PLACE,
        );
        let errors = errors(&program_with_call(&[Type::I32, Type::I32], call));
        assert_eq!(
            errors,
            [ValidationError::ArgumentTypeMismatch {
                location: CALL,
                callee: FuncId::new(0),
                index: 1,
                expected: Type::I32,
                found: Type::Function(FuncId::new(1)),
            }]
        );
        assert_eq!(
            errors[0].to_string(),
            "fn1, bb0, terminator: argument 1 of the call to fn0 has type function fn1, but I32 was expected"
        );
    }

    #[test]
    fn all_errors_are_reported_in_order() {
        let mut function = Function::new("f", [], Type::I32).unwrap();
        function.add_block(BasicBlock::new()).unwrap();
        function
            .add_block(BasicBlock::with_terminator(
                vec![assign_one(LocalId::new(5))],
                Terminator::return_(),
            ))
            .unwrap();
        let mut program = Program::new();
        program.add_function(function).unwrap();
        program
            .add_function(Function::new("g", [], Type::I32).unwrap())
            .unwrap();
        assert_eq!(
            errors(&program),
            [
                ValidationError::MissingTerminator {
                    function: FuncId::new(0),
                    block: BlockId::ENTRY,
                },
                ValidationError::UnknownLocal {
                    location: Location {
                        function: FuncId::new(0),
                        block: BlockId::new(1),
                        position: Position::Statement(0),
                    },
                    local: LocalId::new(5),
                },
                ValidationError::MissingEntryBlock {
                    function: FuncId::new(1),
                },
            ]
        );
    }

    /// The caller `fn1` of [`program_with_call`], validated on its own
    /// against `signatures`.
    fn caller_errors(
        call: Terminator,
        signatures: &[Signature],
    ) -> Result<(), Vec<ValidationError>> {
        let program = program_with_call(&[], call);
        let caller = program.function(FuncId::new(1)).unwrap();
        caller.validate(FuncId::new(1), signatures)
    }

    /// A program of an extern function `fn0` with parameters `params`,
    /// returning `I32`, and a caller `fn1` whose entry block ends with
    /// `call`, followed by a returning `bb1`.
    fn program_with_extern_call(params: &[Type], call: Terminator) -> Program {
        let mut program = Program::new();
        program
            .add_extern_function(ExternFunction::new(
                "putchar",
                Signature::new(params.iter().copied(), Type::I32),
            ))
            .unwrap();
        let mut caller = function(&[], Vec::new(), call);
        caller
            .add_block(BasicBlock::with_terminator(
                Vec::new(),
                Terminator::return_(),
            ))
            .unwrap();
        program.add_function(caller).unwrap();
        program
    }

    #[test]
    fn calls_of_extern_functions_are_checked_against_their_signature() {
        let call = call_fn0(vec![Constant::I32(72).into()], LocalId::RETURN_PLACE);
        assert_eq!(
            program_with_extern_call(&[Type::I32], call.clone()).validate(),
            Ok(())
        );
        assert_eq!(
            errors(&program_with_extern_call(&[], call)),
            [ValidationError::ArgumentCountMismatch {
                location: CALL,
                callee: FuncId::new(0),
                expected: 0,
                found: 1,
            }]
        );
    }

    #[test]
    fn single_function_is_validated_against_a_signature_lookup() {
        let call = call_fn0(vec![Constant::I32(1).into()], LocalId::RETURN_PLACE);
        let program = program_with_call(&[], call);
        let caller = program.function(FuncId::new(1)).unwrap();
        let lookup =
            |id: FuncId| (id == FuncId::new(0)).then(|| Signature::new([Type::I32], Type::I32));
        assert_eq!(caller.validate_with(FuncId::new(1), &lookup), Ok(()));
        let none = |_: FuncId| None;
        assert_eq!(
            caller.validate_with(FuncId::new(1), &none),
            Err(vec![ValidationError::UnknownFunction {
                location: CALL,
                function: FuncId::new(0),
            }])
        );
    }

    #[test]
    fn single_function_is_validated_against_signatures_without_bodies() {
        let call = call_fn0(vec![Constant::I32(1).into()], LocalId::RETURN_PLACE);
        let signatures = [Signature::new([Type::I32], Type::I32)];
        assert_eq!(caller_errors(call, &signatures), Ok(()));
    }

    #[test]
    fn single_function_validation_checks_calls_against_the_signature() {
        let call = call_fn0(vec![Constant::I32(1).into()], LocalId::RETURN_PLACE);
        let signatures = [Signature::new([], Type::Function(FuncId::new(0)))];
        assert_eq!(
            caller_errors(call, &signatures),
            Err(vec![
                ValidationError::ArgumentCountMismatch {
                    location: CALL,
                    callee: FuncId::new(0),
                    expected: 0,
                    found: 1,
                },
                ValidationError::AssignmentTypeMismatch {
                    location: CALL,
                    place: LocalId::RETURN_PLACE.into(),
                    place_type: Type::I32,
                    value_type: Type::Function(FuncId::new(0)),
                },
            ])
        );
    }

    #[test]
    fn single_function_validation_checks_argument_types() {
        let call = call_fn0(vec![Constant::I32(1).into()], LocalId::RETURN_PLACE);
        let signatures = [Signature::new([Type::Function(FuncId::new(0))], Type::I32)];
        assert_eq!(
            caller_errors(call, &signatures),
            Err(vec![ValidationError::ArgumentTypeMismatch {
                location: CALL,
                callee: FuncId::new(0),
                index: 0,
                expected: Type::Function(FuncId::new(0)),
                found: Type::I32,
            }])
        );
    }

    #[test]
    fn single_function_validation_rejects_functions_outside_the_table() {
        let call = call_fn0(Vec::new(), LocalId::RETURN_PLACE);
        assert_eq!(
            caller_errors(call, &[]),
            Err(vec![ValidationError::UnknownFunction {
                location: CALL,
                function: FuncId::new(0),
            }])
        );
    }

    #[test]
    fn single_function_validation_names_the_given_id_and_checks_structure() {
        let mut function = Function::new("f", [], Type::I32).unwrap();
        function.add_block(BasicBlock::new()).unwrap();
        assert_eq!(
            function.validate(FuncId::new(7), &[]),
            Err(vec![ValidationError::MissingTerminator {
                function: FuncId::new(7),
                block: BlockId::ENTRY,
            }])
        );
        let empty = Function::new("g", [], Type::I32).unwrap();
        assert_eq!(
            empty.validate(FuncId::new(3), &[]),
            Err(vec![ValidationError::MissingEntryBlock {
                function: FuncId::new(3),
            }])
        );
    }

    #[test]
    fn single_function_validation_accepts_its_own_signature_for_recursion() {
        let mut function = Function::new("f", [], Type::I32).unwrap();
        function
            .add_block(BasicBlock::with_terminator(
                Vec::new(),
                Terminator::call(
                    FuncId::new(0),
                    Vec::new(),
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
        let signatures = [function.signature()];
        assert_eq!(function.validate(FuncId::new(0), &signatures), Ok(()));
    }

    /// A program of a unit function `fn0` with a parameter of each type in
    /// `params` that returns `const unit`, and a caller `fn1` returning
    /// `I32` with a local `%1: Unit` whose entry block ends with `call`,
    /// followed by `bb1`, which assigns `const 1: I32` to `%0` and returns.
    fn unit_program_with_call(params: &[Type], call: Terminator) -> Program {
        let mut program = Program::new();
        let mut unit = Function::new("unit", params.iter().copied(), Type::Unit).unwrap();
        unit.add_block(BasicBlock::with_terminator(
            vec![Statement::assign(
                LocalId::RETURN_PLACE.into(),
                Constant::Unit.into(),
            )],
            Terminator::return_(),
        ))
        .unwrap();
        program.add_function(unit).unwrap();
        let mut caller = Function::new("caller", [], Type::I32).unwrap();
        caller.add_local(Type::Unit).unwrap();
        caller
            .add_block(BasicBlock::with_terminator(Vec::new(), call))
            .unwrap();
        caller
            .add_block(BasicBlock::with_terminator(
                vec![assign_one(LocalId::RETURN_PLACE)],
                Terminator::return_(),
            ))
            .unwrap();
        program.add_function(caller).unwrap();
        program
    }

    #[test]
    fn well_formed_unit_bir_passes() {
        // A unit function, its call into a unit local and a unit argument.
        let call = call_fn0(vec![Constant::Unit.into()], LocalId::new(1));
        assert_eq!(
            unit_program_with_call(&[Type::Unit], call).validate(),
            Ok(())
        );
    }

    #[test]
    fn unit_values_in_places_of_other_types_are_rejected() {
        // `const unit` in the `I32` return place.
        let found = errors(&program_with(
            vec![Statement::assign(
                LocalId::RETURN_PLACE.into(),
                Constant::Unit.into(),
            )],
            Terminator::return_(),
        ));
        assert_eq!(
            found,
            [ValidationError::AssignmentTypeMismatch {
                location: statement(0),
                place: LocalId::RETURN_PLACE.into(),
                place_type: Type::I32,
                value_type: Type::Unit,
            }]
        );
        assert_eq!(
            found[0].to_string(),
            "fn0, bb0, statement 0: cannot store a value of type Unit in %0 of type I32"
        );
        // The result of a unit function in the `I32` return place.
        let call = call_fn0(Vec::new(), LocalId::RETURN_PLACE);
        assert_eq!(
            errors(&unit_program_with_call(&[], call)),
            [ValidationError::AssignmentTypeMismatch {
                location: CALL,
                place: LocalId::RETURN_PLACE.into(),
                place_type: Type::I32,
                value_type: Type::Unit,
            }]
        );
    }

    #[test]
    fn other_values_in_unit_places_are_rejected() {
        let mut program = unit_program_with_call(&[], call_fn0(Vec::new(), LocalId::new(1)));
        let callee = program.function_mut(FuncId::new(0)).unwrap();
        callee.block_mut(BlockId::ENTRY).unwrap().statements =
            vec![assign_one(LocalId::RETURN_PLACE)];
        let errors = errors(&program);
        assert_eq!(
            errors,
            [ValidationError::AssignmentTypeMismatch {
                location: statement(0),
                place: LocalId::RETURN_PLACE.into(),
                place_type: Type::Unit,
                value_type: Type::I32,
            }]
        );
        assert_eq!(
            errors[0].to_string(),
            "fn0, bb0, statement 0: cannot store a value of type I32 in %0 of type Unit"
        );
    }

    #[test]
    fn unit_arguments_must_match_their_parameters() {
        let call = call_fn0(vec![Constant::I32(1).into()], LocalId::new(1));
        assert_eq!(
            errors(&unit_program_with_call(&[Type::Unit], call)),
            [ValidationError::ArgumentTypeMismatch {
                location: CALL,
                callee: FuncId::new(0),
                index: 0,
                expected: Type::Unit,
                found: Type::I32,
            }]
        );
        let call = call_fn0(vec![Constant::Unit.into()], LocalId::new(1));
        assert_eq!(
            errors(&unit_program_with_call(&[Type::I32], call)),
            [ValidationError::ArgumentTypeMismatch {
                location: CALL,
                callee: FuncId::new(0),
                index: 0,
                expected: Type::I32,
                found: Type::Unit,
            }]
        );
    }

    #[test]
    fn calling_the_unit_value_is_rejected() {
        let call = Terminator::new(TerminatorKind::Call {
            callee: Constant::Unit.into(),
            args: Vec::new(),
            destination: LocalId::new(1).into(),
            target: BlockId::new(1),
        });
        let errors = errors(&unit_program_with_call(&[], call));
        assert_eq!(
            errors,
            [ValidationError::NotCallable {
                location: CALL,
                callee_type: Type::Unit,
            }]
        );
        assert_eq!(
            errors[0].to_string(),
            "fn1, bb0, terminator: cannot call a value of type Unit"
        );
    }

    /// A program of a function `fn0` returning `TokenSequence` with a
    /// parameter of each type in `params`, which returns `const tokens0`,
    /// and a caller `fn1` returning `I32` with a local `%1: TokenSequence`
    /// whose entry block ends with `call`, followed by `bb1`, which assigns
    /// `const 1: I32` to `%0` and returns.
    fn token_program_with_call(params: &[Type], call: Terminator) -> Program {
        let mut program = Program::new();
        let mut make = Function::new("make", params.iter().copied(), Type::TokenSequence).unwrap();
        make.add_block(BasicBlock::with_terminator(
            vec![Statement::assign(
                LocalId::RETURN_PLACE.into(),
                Constant::TokenSequence(TokenSequenceHandle::new(0)).into(),
            )],
            Terminator::return_(),
        ))
        .unwrap();
        program.add_function(make).unwrap();
        let mut caller = Function::new("caller", [], Type::I32).unwrap();
        caller.add_local(Type::TokenSequence).unwrap();
        caller
            .add_block(BasicBlock::with_terminator(Vec::new(), call))
            .unwrap();
        caller
            .add_block(BasicBlock::with_terminator(
                vec![assign_one(LocalId::RETURN_PLACE)],
                Terminator::return_(),
            ))
            .unwrap();
        program.add_function(caller).unwrap();
        program
    }

    #[test]
    fn well_formed_token_sequence_bir_passes() {
        // A function returning a handle, its call into a token-sequence
        // local and a handle as an argument.
        let tokens = Constant::TokenSequence(TokenSequenceHandle::new(1));
        let call = call_fn0(vec![tokens.into()], LocalId::new(1));
        assert_eq!(
            token_program_with_call(&[Type::TokenSequence], call).validate(),
            Ok(())
        );
    }

    #[test]
    fn token_sequences_in_places_of_other_types_are_rejected() {
        let tokens = Constant::TokenSequence(TokenSequenceHandle::new(0));
        let found = errors(&program_with(
            vec![Statement::assign(
                LocalId::RETURN_PLACE.into(),
                tokens.into(),
            )],
            Terminator::return_(),
        ));
        assert_eq!(
            found,
            [ValidationError::AssignmentTypeMismatch {
                location: statement(0),
                place: LocalId::RETURN_PLACE.into(),
                place_type: Type::I32,
                value_type: Type::TokenSequence,
            }]
        );
        assert_eq!(
            found[0].to_string(),
            "fn0, bb0, statement 0: cannot store a value of type TokenSequence in %0 of type I32"
        );
        // The result of the function in the `I32` return place.
        let call = call_fn0(Vec::new(), LocalId::RETURN_PLACE);
        assert_eq!(
            errors(&token_program_with_call(&[], call)),
            [ValidationError::AssignmentTypeMismatch {
                location: CALL,
                place: LocalId::RETURN_PLACE.into(),
                place_type: Type::I32,
                value_type: Type::TokenSequence,
            }]
        );
        // An `I32` argument for a token-sequence parameter.
        let call = call_fn0(vec![Constant::I32(1).into()], LocalId::new(1));
        assert_eq!(
            errors(&token_program_with_call(&[Type::TokenSequence], call)),
            [ValidationError::ArgumentTypeMismatch {
                location: CALL,
                callee: FuncId::new(0),
                index: 0,
                expected: Type::TokenSequence,
                found: Type::I32,
            }]
        );
    }

    #[test]
    fn calling_a_token_sequence_is_rejected() {
        let call = Terminator::new(TerminatorKind::Call {
            callee: Constant::TokenSequence(TokenSequenceHandle::new(0)).into(),
            args: Vec::new(),
            destination: LocalId::new(1).into(),
            target: BlockId::new(1),
        });
        let errors = errors(&token_program_with_call(&[], call));
        assert_eq!(
            errors,
            [ValidationError::NotCallable {
                location: CALL,
                callee_type: Type::TokenSequence,
            }]
        );
        assert_eq!(
            errors[0].to_string(),
            "fn1, bb0, terminator: cannot call a value of type TokenSequence"
        );
    }

    /// A program of one function `fn0` returning `I32` with a local
    /// `%1: TokenSequence` assigned `const tokens0`, whose entry block ends
    /// with `terminator`, followed by `bb1`, which returns.
    fn intrinsic_program(terminator: Terminator) -> Program {
        let mut function = Function::new("port", [], Type::I32).unwrap();
        let tokens = function.add_local(Type::TokenSequence).unwrap();
        function
            .add_block(BasicBlock::with_terminator(
                vec![Statement::assign(
                    tokens.into(),
                    Constant::TokenSequence(TokenSequenceHandle::new(0)).into(),
                )],
                terminator,
            ))
            .unwrap();
        function
            .add_block(BasicBlock::with_terminator(
                Vec::new(),
                Terminator::return_(),
            ))
            .unwrap();
        let mut program = Program::new();
        program.add_function(function).unwrap();
        program
    }

    /// `destination = intrinsic read_env(args) on_return bb1`.
    fn read_env(args: Vec<Operand>, destination: LocalId) -> Terminator {
        Terminator::intrinsic(
            Intrinsic::ReadEnv,
            args,
            destination.into(),
            BlockId::new(1),
        )
    }

    /// The location of the terminator of `fn0`, `bb0`.
    const INTRINSIC: Location = Location {
        function: FuncId::new(0),
        block: BlockId::ENTRY,
        position: Position::Terminator,
    };

    #[test]
    fn well_formed_intrinsic_calls_pass() {
        // The argument as a copy of a local and as a constant.
        let copy = Operand::Copy(LocalId::new(1).into());
        let program = intrinsic_program(read_env(vec![copy], LocalId::RETURN_PLACE));
        assert_eq!(program.validate(), Ok(()));
        let tokens = Constant::TokenSequence(TokenSequenceHandle::new(3)).into();
        let program = intrinsic_program(read_env(vec![tokens], LocalId::RETURN_PLACE));
        assert_eq!(program.validate(), Ok(()));
    }

    #[test]
    fn intrinsic_calls_are_checked_against_the_signature_of_the_intrinsic() {
        let errors_of = |terminator| errors(&intrinsic_program(terminator));
        let found = errors_of(read_env(Vec::new(), LocalId::RETURN_PLACE));
        assert_eq!(
            found,
            [ValidationError::IntrinsicArgumentCountMismatch {
                location: INTRINSIC,
                intrinsic: Intrinsic::ReadEnv,
                expected: 1,
                found: 0,
            }]
        );
        assert_eq!(
            found[0].to_string(),
            "fn0, bb0, terminator: intrinsic read_env takes 1 arguments, but 0 were passed"
        );
        let found = errors_of(read_env(
            vec![Constant::I32(1).into()],
            LocalId::RETURN_PLACE,
        ));
        assert_eq!(
            found,
            [ValidationError::IntrinsicArgumentTypeMismatch {
                location: INTRINSIC,
                intrinsic: Intrinsic::ReadEnv,
                index: 0,
                expected: Type::TokenSequence,
                found: Type::I32,
            }]
        );
        assert_eq!(
            found[0].to_string(),
            "fn0, bb0, terminator: argument 0 of the call to intrinsic read_env has type I32, \
             but TokenSequence was expected"
        );
        // The result is an `I32`, which a token-sequence local can't hold.
        let copy = Operand::Copy(LocalId::new(1).into());
        assert_eq!(
            errors_of(read_env(vec![copy], LocalId::new(1))),
            [ValidationError::AssignmentTypeMismatch {
                location: INTRINSIC,
                place: LocalId::new(1).into(),
                place_type: Type::TokenSequence,
                value_type: Type::I32,
            }]
        );
        // An unknown target block.
        let terminator = Terminator::intrinsic(
            Intrinsic::ReadEnv,
            vec![copy],
            LocalId::RETURN_PLACE.into(),
            BlockId::new(5),
        );
        assert_eq!(
            errors_of(terminator),
            [ValidationError::UnknownBlock {
                location: INTRINSIC,
                target: BlockId::new(5),
            }]
        );
    }

    #[test]
    fn splices_take_spliceable_values_and_store_a_token_sequence() {
        let splice = |args, destination: LocalId| {
            Terminator::splice(
                SpliceLiteral::new(3),
                args,
                destination.into(),
                BlockId::new(1),
            )
        };
        let tokens = LocalId::new(1);
        let spliceable = vec![
            Constant::I32(4).into(),
            Operand::Copy(tokens.into()),
            Constant::Type(TypeHandle::new(0)).into(),
        ];
        let program = intrinsic_program(splice(spliceable, tokens));
        assert_eq!(program.validate(), Ok(()));

        let found = errors(&intrinsic_program(splice(
            vec![Constant::I32(1).into(), Constant::Unit.into()],
            tokens,
        )));
        assert_eq!(
            found,
            [ValidationError::SpliceValueType {
                location: INTRINSIC,
                literal: SpliceLiteral::new(3),
                index: 1,
                found: Type::Unit,
            }]
        );
        assert_eq!(
            found[0].to_string(),
            "fn0, bb0, terminator: value 1 of the splice of literal3 has type Unit, \
             which cannot be spliced"
        );
        // The sequence can't be stored in the `I32` return place.
        assert_eq!(
            errors(&intrinsic_program(splice(
                Vec::new(),
                LocalId::RETURN_PLACE
            ))),
            [ValidationError::AssignmentTypeMismatch {
                location: INTRINSIC,
                place: LocalId::RETURN_PLACE.into(),
                place_type: Type::I32,
                value_type: Type::TokenSequence,
            }]
        );
    }

    #[test]
    fn class_steps_take_types_and_store_a_type() {
        let class = |step, args, destination: LocalId| {
            Terminator::class(
                ClassLiteral::new(1),
                step,
                args,
                destination.into(),
                BlockId::new(1),
            )
        };
        let mut function = Function::new("Make", [], Type::Type).unwrap();
        function
            .add_block(BasicBlock::with_terminator(
                Vec::new(),
                class(
                    ClassStep::Member(0),
                    vec![
                        Constant::Type(TypeHandle::new(4)).into(),
                        Constant::Type(TypeHandle::new(0)).into(),
                    ],
                    LocalId::RETURN_PLACE,
                ),
            ))
            .unwrap();
        function
            .add_block(BasicBlock::with_terminator(
                Vec::new(),
                Terminator::return_(),
            ))
            .unwrap();
        let mut program = Program::new();
        program.add_function(function).unwrap();
        assert_eq!(program.validate(), Ok(()));

        // A value that is not a type, a `begin` with values and an `end` without one.
        for (step, args) in [
            (ClassStep::End, vec![Constant::I32(1).into()]),
            (
                ClassStep::Begin,
                vec![Constant::Type(TypeHandle::new(0)).into()],
            ),
            (ClassStep::End, Vec::new()),
            (ClassStep::Member(2), Vec::new()),
        ] {
            let found = errors(&intrinsic_program(class(step, args, LocalId::new(1))));
            assert!(
                matches!(
                    found.as_slice(),
                    [ValidationError::ClassValue { step: found_step, .. }, ..]
                        if *found_step == step
                ),
                "{found:?}"
            );
        }
        let found = errors(&intrinsic_program(class(
            ClassStep::End,
            vec![Constant::I32(1).into()],
            LocalId::new(1),
        )));
        assert_eq!(
            found[0].to_string(),
            "fn0, bb0, terminator: the step `end` of the creation of class1 has a value that is \
             not a `Type` or the wrong number of values"
        );
    }

    #[test]
    fn copies_of_unknown_locals_are_rejected_once() {
        let copy = Operand::Copy(LocalId::new(7).into());
        // As the argument of an intrinsic: its type is unknown, so it is
        // not compared with the parameter's.
        assert_eq!(
            errors(&intrinsic_program(read_env(
                vec![copy],
                LocalId::RETURN_PLACE
            ))),
            [ValidationError::UnknownLocal {
                location: INTRINSIC,
                local: LocalId::new(7),
            }]
        );
        // As an assigned value and as an argument of a call.
        let program = program_with(
            vec![Statement::assign(LocalId::RETURN_PLACE.into(), copy)],
            Terminator::return_(),
        );
        assert_eq!(
            errors(&program),
            [ValidationError::UnknownLocal {
                location: statement(0),
                local: LocalId::new(7),
            }]
        );
        let call = call_fn0(vec![copy], LocalId::RETURN_PLACE);
        assert_eq!(
            errors(&program_with_call(&[Type::I32], call)),
            [ValidationError::UnknownLocal {
                location: CALL,
                local: LocalId::new(7),
            }]
        );
        // As the callee of a call: the destination is still checked.
        let call = Terminator::new(TerminatorKind::Call {
            callee: copy,
            args: Vec::new(),
            destination: LocalId::new(8).into(),
            target: BlockId::new(1),
        });
        assert_eq!(
            errors(&program_with_call(&[], call)),
            [
                ValidationError::UnknownLocal {
                    location: CALL,
                    local: LocalId::new(7),
                },
                ValidationError::UnknownLocal {
                    location: CALL,
                    local: LocalId::new(8),
                },
            ]
        );
    }

    #[test]
    fn copies_have_the_type_of_their_local() {
        let mut function = Function::new("f", [], Type::I32).unwrap();
        let local = function.add_local(Type::I32).unwrap();
        function
            .add_block(BasicBlock::with_terminator(
                vec![
                    assign_one(local),
                    Statement::assign(LocalId::RETURN_PLACE.into(), Operand::Copy(local.into())),
                ],
                Terminator::return_(),
            ))
            .unwrap();
        let mut program = Program::new();
        program.add_function(function).unwrap();
        assert_eq!(program.validate(), Ok(()));
    }

    /// A program of the factory `fn0` `Box(%1: Type) ~> Type` and the
    /// function `fn1` returning `Type`, whose entry block ends with
    /// `terminator`, followed by `bb1`, which returns. `fn1` has a local
    /// `%1: Memoize(fn0)` holding `const Memoize(fn0)`.
    fn memo_program(factory: &Signature, terminator: Terminator) -> Program {
        let mut program = Program::new();
        let mut box_ = Function::new(
            "Box",
            factory.params().iter().copied(),
            factory.return_type(),
        )
        .unwrap();
        box_.add_block(BasicBlock::with_terminator(
            Vec::new(),
            Terminator::return_(),
        ))
        .unwrap();
        program.add_function(box_).unwrap();
        let mut caller = Function::new("caller", [], Type::Type).unwrap();
        let memoized = caller.add_local(Type::Memoized(FuncId::new(0))).unwrap();
        caller
            .add_block(BasicBlock::with_terminator(
                vec![Statement::assign(
                    memoized.into(),
                    Constant::Memoized(FuncId::new(0)).into(),
                )],
                terminator,
            ))
            .unwrap();
        caller
            .add_block(BasicBlock::with_terminator(
                Vec::new(),
                Terminator::return_(),
            ))
            .unwrap();
        program.add_function(caller).unwrap();
        program
    }

    #[test]
    fn memo_calls_pass_a_factory_and_its_arguments_and_store_a_type() {
        let memo = |args: Vec<Operand>| {
            Terminator::intrinsic(
                Intrinsic::Memoize,
                args,
                LocalId::RETURN_PLACE.into(),
                BlockId::new(1),
            )
        };
        let location = Location {
            function: FuncId::new(1),
            block: BlockId::ENTRY,
            position: Position::Terminator,
        };
        let factory = Signature::new([Type::Type], Type::Type);
        let valid = memo(vec![
            Constant::Function(FuncId::new(0)).into(),
            Constant::Type(TypeHandle::new(0)).into(),
        ]);
        assert_eq!(memo_program(&factory, valid).validate(), Ok(()));

        // The arguments are checked against the factory's parameters.
        let found = errors(&memo_program(
            &factory,
            memo(vec![
                Constant::Function(FuncId::new(0)).into(),
                Constant::I32(1).into(),
            ]),
        ));
        assert_eq!(
            found,
            [ValidationError::ArgumentTypeMismatch {
                location,
                callee: FuncId::new(0),
                index: 0,
                expected: Type::Type,
                found: Type::I32,
            }]
        );
        let found = errors(&memo_program(
            &factory,
            memo(vec![Constant::Function(FuncId::new(0)).into()]),
        ));
        assert_eq!(
            found,
            [ValidationError::ArgumentCountMismatch {
                location,
                callee: FuncId::new(0),
                expected: 1,
                found: 0,
            }]
        );

        // The first argument must be a constant factory that returns `Type` and takes types
        // and integers only.
        for (signature, first) in [
            (factory.clone(), None),
            (factory.clone(), Some(Operand::Copy(LocalId::new(1).into()))),
            (factory.clone(), Some(Constant::I32(0).into())),
            (
                Signature::new([Type::Type], Type::I32),
                Some(Constant::Function(FuncId::new(0)).into()),
            ),
            (
                Signature::new([Type::Unit], Type::Type),
                Some(Constant::Function(FuncId::new(0)).into()),
            ),
        ] {
            let args = first.into_iter().collect();
            let program = memo_program(&signature, memo(args));
            let found = errors(&program);
            assert!(
                matches!(found.as_slice(), [ValidationError::MemoFactory { location: at, .. }] if *at == location),
                "{found:?}"
            );
        }
        let found = errors(&memo_program(&factory, memo(vec![Constant::I32(0).into()])));
        assert_eq!(
            found[0].to_string(),
            "fn1, bb0, terminator: the first argument of intrinsic Memoize is not a memoizable \
             factory"
        );
        assert_eq!(
            found,
            [ValidationError::MemoFactory {
                location,
                found: Some(Type::I32),
            }]
        );
    }

    #[test]
    fn registrations_pass_one_constant_function_and_store_unit() {
        let register = |args: Vec<Operand>| {
            let mut program = Program::new();
            let mut handler = Function::new("handler", [], Type::I32).unwrap();
            handler
                .add_block(BasicBlock::with_terminator(
                    Vec::new(),
                    Terminator::return_(),
                ))
                .unwrap();
            program.add_function(handler).unwrap();
            let mut unit = Function::new("comptime@1:1", [], Type::Unit).unwrap();
            unit.add_block(BasicBlock::with_terminator(
                Vec::new(),
                Terminator::intrinsic(
                    Intrinsic::OnClassComplete,
                    args,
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
            program.add_function(unit).unwrap();
            program
        };
        let location = Location {
            function: FuncId::new(1),
            block: BlockId::ENTRY,
            position: Position::Terminator,
        };
        // Any signature: the hook run checks it (decision 0026 §4).
        assert_eq!(
            register(vec![Constant::Function(FuncId::new(0)).into()]).validate(),
            Ok(())
        );
        for (args, found) in [
            (Vec::new(), None),
            (vec![Constant::I32(0).into()], Some(Type::I32)),
            (
                vec![
                    Constant::Function(FuncId::new(0)).into(),
                    Constant::Function(FuncId::new(0)).into(),
                ],
                Some(Type::Function(FuncId::new(0))),
            ),
        ] {
            assert_eq!(
                errors(&register(args)),
                [ValidationError::HookHandler { location, found }]
            );
        }
        assert_eq!(
            errors(&register(Vec::new()))[0].to_string(),
            "fn1, bb0, terminator: the argument of intrinsic on_class_complete is not a constant \
             function"
        );
    }

    #[test]
    fn memoized_factories_of_unknown_functions_and_their_calls_are_rejected() {
        let mut function = Function::new("f", [], Type::Unit).unwrap();
        let local = function.add_local(Type::Memoized(FuncId::new(3))).unwrap();
        function
            .add_block(BasicBlock::with_terminator(
                vec![Statement::assign(
                    local.into(),
                    Constant::Memoized(FuncId::new(3)).into(),
                )],
                Terminator::new(TerminatorKind::Call {
                    callee: Operand::Copy(local.into()),
                    args: Vec::new(),
                    destination: LocalId::RETURN_PLACE.into(),
                    target: BlockId::ENTRY,
                }),
            ))
            .unwrap();
        let mut program = Program::new();
        program.add_function(function).unwrap();
        assert_eq!(
            errors(&program),
            [
                ValidationError::UnknownFunction {
                    location: statement(0),
                    function: FuncId::new(3),
                },
                ValidationError::NotCallable {
                    location: INTRINSIC,
                    callee_type: Type::Memoized(FuncId::new(3)),
                },
            ]
        );
    }
}
