//! BIR construction: builds the BIR program of an error-free file from its
//! checked AST.
//!
//! [`build`] maps each function of the file to a BIR function, in
//! declaration order, and the tail expression of its body to basic blocks:
//!
//! - An integer literal becomes an assignment of an `I32` constant.
//! - A call becomes a call terminator whose callee is the called function's
//!   constant; the code after the call continues in a fresh block.
//! - The tail expression is evaluated into the return place `%0`, and the
//!   block where its evaluation ends is terminated with `return`.
//!
//! Statements and terminators carry the source span of the expression they
//! are built from. The result is checked with [`Program::validate`].
//!
//! The builder expects a file without errors; the database only calls it
//! for such files (see [`Database::bir`]). Anything that the parser or
//! semantic analysis would have reported, including an error-recovery
//! artifact of a syntax error in the AST, is an internal error
//! ([`BirBuildError`]), never a panic.

use std::collections::HashMap;

use backseat_ast::{Expr, ExprId, FunctionId, NodeId};
use backseat_base::Span;
use backseat_ir::{
    BasicBlock, BlockId, CapacityError, Constant, FuncId, Function, LocalId, Operand, Place,
    Program, Statement, StatementKind, Terminator, TerminatorKind, ValidationError,
};

use crate::database::{Database, Definition};
use crate::resolve::node_span;
use crate::ty::Type;

/// The result of the query [`Database::bir`]: the checked BIR program of a
/// file, or why there is none.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum CheckedBir<'db> {
    /// The file has no errors, and this is its BIR program. It has passed
    /// [`Program::validate`].
    Built(&'db Program),
    /// The file has syntax or semantic errors, so there is no BIR; see
    /// [`Database::diagnostics`].
    HasErrors,
    /// BIR construction found a violated invariant. This is a compiler bug,
    /// not a problem of the program.
    InternalError(BirBuildError),
}

/// BIR construction found a violated invariant: something that semantic
/// analysis should have rejected, an inconsistent AST, or invalid BIR.
///
/// Every variant indicates a compiler bug. The database returns this error
/// instead of panicking (see [`Database::bir`]).
#[derive(Clone, PartialEq, Eq, Debug, thiserror::Error)]
pub enum BirBuildError {
    /// An integer literal does not fit into `I32`, although type checking
    /// reports such literals.
    #[error("internal error: the integer literal {expr} is out of range for `I32`")]
    LiteralOutOfRange {
        /// The literal.
        expr: ExprId,
    },
    /// A callee is not a name that denotes a function. Type checking
    /// reports calls of anything else.
    #[error("internal error: the callee {expr} is not a direct reference to a function")]
    IndirectCallee {
        /// The callee.
        expr: ExprId,
    },
    /// A name is used as a value other than as a callee. Type checking
    /// reports every such use in Milestone 1: a function used as a value
    /// mismatches the return type `I32` or the (empty) parameter list.
    #[error("internal error: the name {expr} is used as a value outside of a callee")]
    NameAsValue {
        /// The name expression.
        expr: ExprId,
    },
    /// A call passes arguments. Milestone 1 functions have no parameters,
    /// so type checking reports every argument.
    #[error("internal error: the call {expr} passes arguments to a function without parameters")]
    UnexpectedArguments {
        /// The call expression.
        expr: ExprId,
    },
    /// A function body has no tail expression. Type checking reports such
    /// bodies.
    #[error("internal error: the body of {function} has no tail expression")]
    MissingTailExpression {
        /// The function.
        function: FunctionId,
    },
    /// The AST contains an error-recovery artifact of a syntax error (an
    /// error node, a function without a name, an erroneous return type or a
    /// malformed argument list), although the input has no syntax errors:
    /// the syntax diagnostics given to the database do not belong to the
    /// AST.
    #[error(
        "internal error: {node} is an error-recovery artifact, but the input has no syntax errors"
    )]
    ErrorRecoveryArtifact {
        /// The erroneous node.
        node: NodeId,
    },
    /// The AST refers to a node that does not exist in it.
    #[error("internal error: the AST has no node {node}")]
    MissingNode {
        /// The missing node.
        node: NodeId,
    },
    /// A BIR table ran out of IDs.
    #[error("internal error: {0}")]
    Capacity(#[from] CapacityError),
    /// The built BIR violates structural BIR rules.
    #[error("internal error: the built BIR is invalid: {}", join(.errors))]
    InvalidBir {
        /// Every violation reported by [`Program::validate`].
        errors: Vec<ValidationError>,
    },
}

/// The internal error for the missing AST node `node`.
fn missing_node(node: impl Into<NodeId>) -> BirBuildError {
    BirBuildError::MissingNode { node: node.into() }
}

/// The internal error for the error-recovery artifact `node`.
fn artifact(node: impl Into<NodeId>) -> BirBuildError {
    BirBuildError::ErrorRecoveryArtifact { node: node.into() }
}

/// Joins validation errors into one message, separated by `; `.
fn join(errors: &[ValidationError]) -> String {
    errors
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join("; ")
}

/// Builds the BIR program of the database's input.
///
/// # Errors
///
/// Returns a [`BirBuildError`] if the input has a problem that the parser
/// or semantic analysis reports, if the AST is inconsistent, or if the
/// built BIR does not pass [`Program::validate`].
pub(crate) fn build(db: &Database) -> Result<Program, BirBuildError> {
    let program = build_program(db)?;
    program
        .validate()
        .map_err(|errors| BirBuildError::InvalidBir { errors })?;
    Ok(program)
}

/// Builds one BIR function per function of the input, in declaration order.
fn build_program(db: &Database) -> Result<Program, BirBuildError> {
    // Functions get their IDs in insertion order, so the ID of every
    // function is known before any body that calls it is built.
    let mut ids = HashMap::new();
    for (index, (id, _)) in db.ast().functions().enumerate() {
        let index = u32::try_from(index).map_err(|_| CapacityError::TooManyFunctions)?;
        ids.insert(id, FuncId::new(index));
    }
    let builder = Builder { db, ids };
    let mut program = Program::new();
    for (id, _) in db.ast().functions() {
        program.add_function(builder.function(id)?)?;
    }
    Ok(program)
}

/// Builds the BIR functions of one input.
struct Builder<'db> {
    /// The database whose input is built.
    db: &'db Database,
    /// The BIR function ID of every function of the input.
    ids: HashMap<FunctionId, FuncId>,
}

impl Builder<'_> {
    /// Builds the BIR function of the function `id`.
    fn function(&self, id: FunctionId) -> Result<Function, BirBuildError> {
        let missing = || missing_node(id);
        let function = self.db.ast().function(id).ok_or_else(missing)?;
        let name = function.name().ok_or_else(|| artifact(id))?;
        let signature = self.db.function_signature(id).ok_or_else(missing)?;
        let return_type = match signature.return_type() {
            Type::I32 => backseat_ir::Type::I32,
            Type::Function(callee) => backseat_ir::Type::Function(self.func_id(*callee)?),
            Type::Error => return Err(artifact(function.return_type())),
        };
        let body = self
            .db
            .ast()
            .block(function.body())
            .ok_or_else(|| missing_node(function.body()))?;
        let tail = body
            .tail()
            .ok_or(BirBuildError::MissingTailExpression { function: id })?;

        let mut body = Body {
            function: Function::new(name.text(), [], return_type)?,
            statements: Vec::new(),
        };
        self.expr(&mut body, tail, LocalId::RETURN_PLACE.into())?;
        body.finish(Terminator {
            kind: TerminatorKind::Return,
            span: self.span(tail),
        })?;
        Ok(body.function)
    }

    /// Appends the evaluation of `expr` into `destination` to `body`.
    ///
    /// A literal is assigned in the current block. A call finishes the
    /// current block and continues in the next one. Arguments are never
    /// evaluated: Milestone 1 functions have no parameters, so no call of an
    /// error-free file has arguments, and the callee is always a name.
    fn expr(&self, body: &mut Body, expr: ExprId, destination: Place) -> Result<(), BirBuildError> {
        let node = self.db.ast().expr(expr).ok_or_else(|| missing_node(expr))?;
        match node {
            Expr::IntLiteral(value) => {
                let value = value
                    .to_u64()
                    .and_then(|value| i32::try_from(value).ok())
                    .ok_or(BirBuildError::LiteralOutOfRange { expr })?;
                body.statements.push(Statement {
                    kind: StatementKind::Assign {
                        place: destination,
                        value: Constant::I32(value).into(),
                    },
                    span: self.span(expr),
                });
                Ok(())
            }
            Expr::Call { callee, args } => {
                if args.is_malformed() {
                    return Err(artifact(expr));
                }
                if !args.is_empty() {
                    return Err(BirBuildError::UnexpectedArguments { expr });
                }
                let callee = self.callee(*callee)?;
                let target = body.next_block()?;
                body.finish(Terminator {
                    kind: TerminatorKind::Call {
                        callee: Operand::Constant(Constant::Function(callee)),
                        args: Vec::new(),
                        destination,
                        target,
                    },
                    span: self.span(expr),
                })?;
                Ok(())
            }
            Expr::Name(_) => Err(BirBuildError::NameAsValue { expr }),
            Expr::Error => Err(artifact(expr)),
        }
    }

    /// The BIR function that the callee `expr` refers to directly.
    fn callee(&self, expr: ExprId) -> Result<FuncId, BirBuildError> {
        match self.db.ast().expr(expr) {
            Some(Expr::Name(_)) => match self.db.resolve_name(expr) {
                Some(Definition::Function(function)) => self.func_id(function),
                Some(Definition::BuiltinType(_)) | None => {
                    Err(BirBuildError::IndirectCallee { expr })
                }
            },
            Some(Expr::Error) => Err(artifact(expr)),
            Some(Expr::IntLiteral(_) | Expr::Call { .. }) => {
                Err(BirBuildError::IndirectCallee { expr })
            }
            None => Err(missing_node(expr)),
        }
    }

    /// The BIR function ID of the function `function` of the input.
    fn func_id(&self, function: FunctionId) -> Result<FuncId, BirBuildError> {
        self.ids
            .get(&function)
            .copied()
            .ok_or_else(|| missing_node(function))
    }

    /// The source span of the expression `expr`, if it has one.
    fn span(&self, expr: ExprId) -> Option<Span> {
        node_span(self.db, expr.into())
    }
}

/// A BIR function under construction.
///
/// Blocks are finished in order: the current block collects statements
/// until a terminator finishes it, and the next block is then the current
/// one. A call therefore continues at the block after its own.
struct Body {
    /// The function with its finished blocks.
    function: Function,
    /// The statements of the current block.
    statements: Vec<Statement>,
}

impl Body {
    /// The ID of the block after the current one.
    fn next_block(&self) -> Result<BlockId, CapacityError> {
        self.function
            .blocks()
            .count()
            .checked_add(1)
            .and_then(|index| u32::try_from(index).ok())
            .map(BlockId::new)
            .ok_or(CapacityError::TooManyBlocks)
    }

    /// Finishes the current block with `terminator` and starts the next one.
    fn finish(&mut self, terminator: Terminator) -> Result<(), CapacityError> {
        let statements = std::mem::take(&mut self.statements);
        self.function
            .add_block(BasicBlock::with_terminator(statements, terminator))?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    //! Tests of the defensive handling of problems that semantic analysis
    //! reports: [`Database::bir`] never builds such files, so these tests
    //! call [`build`] directly to check that it returns a structured error
    //! instead of panicking.

    use backseat_ast::lower;
    use backseat_base::SourceMap;
    use backseat_ir::{Location, Position};

    use super::*;

    /// A database whose input is the file `text`.
    fn database(text: &str) -> Database {
        let mut sources = SourceMap::new();
        let file = sources.add("test.bs", text).unwrap();
        let parse = backseat_syntax::parse(file, text).unwrap();
        Database::new(text, lower(&parse).unwrap(), parse.diagnostics().clone())
    }

    /// The error of building the BIR of `text`, bypassing the check for
    /// diagnostics, together with the database for checking the error's
    /// IDs.
    fn build_error(text: &str) -> (Database, BirBuildError) {
        let db = database(text);
        assert!(
            !db.diagnostics().is_empty(),
            "{text} should have diagnostics"
        );
        let error = build(&db).unwrap_err();
        (db, error)
    }

    /// The source text of the expression `expr` of `db`.
    fn text(db: &Database, expr: ExprId) -> &str {
        db.source_text_of(node_span(db, expr.into()).unwrap())
            .unwrap()
    }

    #[test]
    fn out_of_range_literals_are_internal_errors() {
        let (db, error) = build_error("function main() ~> I32 { 0x8000_0000 }");
        let BirBuildError::LiteralOutOfRange { expr } = error else {
            panic!("unexpected error: {error:?}");
        };
        assert_eq!(text(&db, expr), "0x8000_0000");
        assert_eq!(
            error.to_string(),
            format!("internal error: the integer literal {expr} is out of range for `I32`")
        );
    }

    #[test]
    fn literals_beyond_u64_are_internal_errors() {
        let (_, error) = build_error("function main() ~> I32 { 0x1_0000_0000_0000_0000 }");
        assert!(matches!(error, BirBuildError::LiteralOutOfRange { .. }));
    }

    #[test]
    fn callees_that_are_not_function_names_are_internal_errors() {
        for (source, callee) in [
            ("function main() ~> I32 { 42() }", "42"),
            ("function main() ~> I32 { main()() }", "main()"),
            ("function main() ~> I32 { missing() }", "missing"),
            ("function main() ~> I32 { I32() }", "I32"),
        ] {
            let (db, error) = build_error(source);
            let BirBuildError::IndirectCallee { expr } = error else {
                panic!("unexpected error for {source}: {error:?}");
            };
            assert_eq!(text(&db, expr), callee, "{source}");
        }
    }

    #[test]
    fn names_as_values_are_internal_errors() {
        let (db, error) = build_error("function main() ~> I32 { main }");
        let BirBuildError::NameAsValue { expr } = error else {
            panic!("unexpected error: {error:?}");
        };
        assert_eq!(text(&db, expr), "main");
    }

    #[test]
    fn arguments_are_internal_errors() {
        let (db, error) = build_error("function main() ~> I32 { main(1) }");
        let BirBuildError::UnexpectedArguments { expr } = error else {
            panic!("unexpected error: {error:?}");
        };
        assert_eq!(text(&db, expr), "main(1)");
    }

    #[test]
    fn missing_tail_expressions_are_internal_errors() {
        let (db, error) = build_error("function main() ~> I32 {}");
        assert_eq!(
            error,
            BirBuildError::MissingTailExpression {
                function: db.declared_functions()[0]
            }
        );
    }

    #[test]
    fn error_recovery_artifacts_are_internal_errors() {
        for (source, artifact) in [
            ("function main() ~> I32 { 0x }", "0x"),
            ("function main() ~> I32 { 0x() }", "0x"),
            ("function main() ~> I32 { main(,) }", "main(,)"),
            ("function main() ~> { 1 }", ""),
            ("function () ~> I32 { 1 }", "function () ~> I32 { 1 }"),
        ] {
            let (db, error) = build_error(source);
            let BirBuildError::ErrorRecoveryArtifact { node } = error else {
                panic!("unexpected error for {source}: {error:?}");
            };
            let span = node_span(&db, node).unwrap();
            assert_eq!(db.source_text_of(span), Some(artifact), "{source}");
        }
    }

    #[test]
    fn invalid_bir_lists_every_violation() {
        let location = Location {
            function: FuncId::new(0),
            block: BlockId::ENTRY,
            position: Position::Terminator,
        };
        let error = BirBuildError::InvalidBir {
            errors: vec![
                ValidationError::MissingEntryBlock {
                    function: FuncId::new(1),
                },
                ValidationError::UnknownBlock {
                    location,
                    target: BlockId::new(3),
                },
            ],
        };
        assert_eq!(
            error.to_string(),
            "internal error: the built BIR is invalid: fn1 has no entry block; \
             fn0, bb0, terminator: unknown block bb3"
        );
    }

    #[test]
    fn capacity_errors_are_internal_errors() {
        let error = BirBuildError::from(CapacityError::TooManyBlocks);
        assert_eq!(
            error.to_string(),
            "internal error: a BIR function cannot have more than 4294967295 basic blocks"
        );
    }
}
