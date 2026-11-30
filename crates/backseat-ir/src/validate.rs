//! Structural validation of BIR programs.
//!
//! The validator checks the structural rules every BIR consumer relies on;
//! it does not check semantic properties such as initialization or
//! ownership, which belong to later analyses.

use std::fmt;

use crate::id::{BlockId, FuncId, LocalId};
use crate::instruction::{Operand, Place, StatementKind, TerminatorKind};
use crate::program::{Function, LocalDecl, Program};
use crate::ty::{Constant, Type};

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
}

impl Program {
    /// Checks the structural rules of BIR and returns all violations.
    ///
    /// The rules are:
    ///
    /// - Every function has an entry block, and every block has a
    ///   terminator.
    /// - All referenced locals, blocks and functions exist.
    /// - A stored value has the type of its place; this includes the return
    ///   value of a call and its destination.
    /// - The callee of a call is a function reference, and the call passes
    ///   one argument per parameter of the callee, each of the parameter's
    ///   type.
    ///
    /// # Errors
    ///
    /// Returns every violation found, ordered by function, block and
    /// position within the block. The list is never empty.
    pub fn validate(&self) -> Result<(), Vec<ValidationError>> {
        let mut validator = Validator {
            program: self,
            errors: Vec::new(),
        };
        for (id, function) in self.functions() {
            validator.function(id, function);
        }
        if validator.errors.is_empty() {
            Ok(())
        } else {
            Err(validator.errors)
        }
    }
}

/// State of one validation run.
struct Validator<'program> {
    /// The validated program.
    program: &'program Program,
    /// Violations found so far.
    errors: Vec<ValidationError>,
}

impl Validator<'_> {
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
                        let value_type = self.operand(location, *value);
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
                    if function.block(*target).is_none() {
                        self.errors.push(ValidationError::UnknownBlock {
                            location,
                            target: *target,
                        });
                    }
                }
            }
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
        let callee_type = self.operand(location, callee);
        let arg_types: Vec<Type> = args
            .iter()
            .map(|arg| self.operand(location, *arg))
            .collect();
        let callee = match callee_type {
            Type::Function(callee) => callee,
            Type::I32 => {
                self.errors.push(ValidationError::NotCallable {
                    location,
                    callee_type,
                });
                self.place_type(function, location, destination);
                return;
            }
        };
        let Some(callee_function) = self.program.function(callee) else {
            // A function constant of an unknown function was reported by
            // `operand`.
            self.place_type(function, location, destination);
            return;
        };
        let param_types: Vec<Type> = callee_function.param_types().collect();
        if param_types.len() == arg_types.len() {
            for (index, (&found, &expected)) in arg_types.iter().zip(&param_types).enumerate() {
                if found != expected {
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
        self.store(
            function,
            location,
            destination,
            callee_function.return_type(),
        );
    }

    /// Validates `operand` and returns its type.
    fn operand(&mut self, location: Location, operand: Operand) -> Type {
        match operand {
            Operand::Constant(Constant::Function(function))
                if self.program.function(function).is_none() =>
            {
                self.errors
                    .push(ValidationError::UnknownFunction { location, function });
            }
            Operand::Constant(Constant::I32(_) | Constant::Function(_)) => {}
        }
        operand.ty()
    }

    /// Validates storing a value of type `value_type` in `place`.
    fn store(&mut self, function: &Function, location: Location, place: Place, value_type: Type) {
        if let Some(place_type) = self.place_type(function, location, place)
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
}
