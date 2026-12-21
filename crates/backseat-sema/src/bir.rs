//! BIR construction: builds the BIR of each function and of each
//! compile-time evaluation unit from the checked AST, and assembles the BIR
//! program of an error-free file from it.
//!
//! [`function`] builds the BIR of one function, unless the function has
//! errors of its own (see [`Database::function_bir`]). It maps the
//! statements and the tail expression of the body to basic blocks, in
//! source order:
//!
//! - An integer literal becomes an assignment of an `I32` constant, the
//!   unit literal an assignment of the constant `const unit`, and a
//!   token-sequence literal an assignment of the constant of its handle
//!   (`const tokens0`; decision 0016-token-sequences-and-inject, §2).
//! - A call becomes a call terminator whose callee is the called function's
//!   constant, with one operand per argument; the code after the call
//!   continues in a fresh block (decision 0017-first-output-slice, §2).
//! - A call of an intrinsic becomes an intrinsic terminator (decision
//!   0015-capability-gate, §2), `%0 = intrinsic read_env(const tokens0)
//!   on_return bb1`.
//! - The arguments of both kinds of call are evaluated first, from left to
//!   right, each completely: one that is not a call is the operand it
//!   evaluates to, a constant or the copy of a parameter (`copy %1`), and a
//!   call is evaluated into a fresh local, which the argument copies.
//! - The parameters of a function are its locals `%1` to `%n`, in order,
//!   which carry the parameters' names for the dump (`local %1: I32 //
//!   parameter c`); a name that denotes a parameter is a copy of its local.
//! - A transfer (a `comptime` expression in a runtime context) becomes an
//!   assignment of the constant of its memoized value; a `comptime let`
//!   statement becomes nothing (decision record
//!   0010-interpreter-and-host-interface, §5).
//! - A name that denotes a function becomes the function's constant.
//! - An expression statement is evaluated into a fresh temporary local of
//!   its type, which is never read: its value is discarded (decision
//!   0013-compile-time-blocks, §3).
//! - The tail expression is evaluated into the return place `%0`, and the
//!   block where its evaluation ends is terminated with `return`. A body
//!   without a tail expression, in a function returning `Unit`, assigns
//!   `const unit` to the return place and returns.
//!
//! [`unit()`] builds the evaluation unit of a site with the same builder: the
//! operand of the transfer or the initializer of the binding is evaluated
//! into the return place of a standalone, zero-parameter function named
//! `comptime@L:C`. In this compile-time context, a name that denotes a
//! binding becomes the constant of the binding's memoized value.
//!
//! Statements and terminators carry the source span of the expression they
//! are built from. Each function and each unit is checked with
//! [`Function::validate`] against the signatures of all functions of the
//! file ([`Signatures`]), without their bodies. [`program`] assembles the
//! functions in declaration order and checks the program with
//! [`Program::validate`].
//!
//! The builder expects a function or site without errors of its own;
//! anything that the parser or semantic analysis would have reported,
//! including an error-recovery artifact of a syntax error in the AST, is an
//! internal error ([`BirBuildError`]), never a panic.

use std::collections::HashMap;
use std::rc::Rc;

use backseat_ast::{ComptimeBlockId, Expr, ExprId, FunctionId, NodeId, ParamId, Stmt};
use backseat_base::Span;
use backseat_ir::{
    BasicBlock, BlockId, CapacityError, Constant, FuncId, Function, Intrinsic, LocalDecl, LocalId,
    Operand, Place, Program, Signature, Statement, StatementKind, Terminator, TerminatorKind,
    ValidationError,
};

use crate::construct::{BlockFailure, BlockResult, block_name};
use crate::database::{Database, Definition};
use crate::evaluation::{Canceled, EvaluationInternalError, EvaluationSite};
use crate::resolve::node_span;
use crate::scope::Context;
use crate::ty::Type;
use crate::typeck::intrinsic_callee;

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

/// The result of the query [`Database::function_bir`]: the checked BIR of
/// one function, or why there is none.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum CheckedFunctionBir {
    /// The function has no errors of its own, and this is its BIR. It has
    /// passed [`Function::validate`] against the signatures of the file's
    /// functions. Clones share the function.
    Built(Rc<Function>),
    /// The function has errors of its own, or it calls a function whose
    /// signature has errors, so there is no BIR; the errors are reported by
    /// [`Database::diagnostics`].
    HasErrors,
    /// BIR construction found a violated invariant. This is a compiler bug,
    /// not a problem of the program.
    InternalError(BirBuildError),
}

/// BIR construction found a violated invariant: something that semantic
/// analysis should have rejected, an inconsistent AST, invalid BIR, or an
/// internal error of a compile-time evaluation.
///
/// Every variant indicates a compiler bug. The database returns this error
/// instead of panicking (see [`Database::bir`]).
///
/// The message describes the violated invariant without the prefix
/// `internal compiler error: `: internal errors nest (an internal error of an
/// evaluation contains the error of building its unit, and so on), so only
/// whoever reports the error adds the prefix, once, for example the driver.
#[derive(Clone, PartialEq, Eq, Debug, thiserror::Error)]
pub enum BirBuildError {
    /// An integer literal does not fit into `I32`, although type checking
    /// reports such literals.
    #[error("the integer literal {expr} is out of range for `I32`")]
    LiteralOutOfRange {
        /// The literal.
        expr: ExprId,
    },
    /// A callee is not a name that denotes a function. Type checking
    /// reports calls of anything else.
    #[error("the callee {expr} is not a direct reference to a function")]
    IndirectCallee {
        /// The callee.
        expr: ExprId,
    },
    /// A name other than a callee denotes no value: it is unresolved, denotes
    /// a type, denotes a binding but is used in a runtime context, or
    /// denotes a parameter but is used in a compile-time context. Type
    /// checking reports all four.
    #[error("the name {expr} is used as a runtime value or denotes no value")]
    NameAsValue {
        /// The name expression.
        expr: ExprId,
    },
    /// The body of a function that does not return `Unit` has no tail
    /// expression. Type checking reports such bodies.
    #[error("the body of {function} has no tail expression")]
    MissingTailExpression {
        /// The function.
        function: FunctionId,
    },
    /// The AST contains an error-recovery artifact of a syntax error (an
    /// error node, a function or parameter without a name, an erroneous
    /// return or parameter type or a malformed argument list), although the
    /// input has no syntax errors:
    /// the syntax diagnostics given to the database do not belong to the
    /// AST.
    #[error("{node} is an error-recovery artifact, but the input has no syntax errors")]
    ErrorRecoveryArtifact {
        /// The erroneous node.
        node: NodeId,
    },
    /// The program contains syntax that semantic analysis does not support
    /// yet (interim, decision 0017): an extern declaration or an unsafe
    /// block (until #253). Checking does not look into them, so BIR
    /// construction refuses them instead of building the program without
    /// them.
    #[error("{node} is not supported by semantic analysis yet")]
    Unsupported {
        /// The node: the extern declaration or the unsafe block.
        node: NodeId,
    },
    /// A compile-time evaluation in the body of the function found a
    /// violated invariant (decision record
    /// 0010-interpreter-and-host-interface, §8): its unit could not be
    /// built, the interpreter found BIR it cannot execute, or the host
    /// reported an internal error.
    #[error("{error}")]
    Evaluation {
        /// The site of the evaluation.
        site: EvaluationSite,
        /// What went wrong.
        error: EvaluationInternalError,
    },
    /// A token-sequence literal has no handle (decision
    /// 0016-token-sequences-and-inject, §2): it is not a literal of a
    /// function body of the input, or the input has more literals than
    /// handles exist.
    #[error("the token-sequence literal {expr} has no handle")]
    MissingTokenSequenceHandle {
        /// The literal.
        expr: ExprId,
    },
    /// The run of a compile-time block found a violated invariant
    /// (decision 0014-transactions-and-compile-time-blocks, §7): its unit
    /// could not be built, the interpreter or the host reported an internal
    /// error, or its AST transaction failed.
    #[error("{error}")]
    Block {
        /// The block.
        block: ComptimeBlockId,
        /// What went wrong.
        error: EvaluationInternalError,
    },
    /// A compile-time block was not performed or rolled back, although the
    /// file has no errors.
    #[error("the compile-time block {name} failed, but the file has no errors")]
    UnexpectedBlockFailure {
        /// The block.
        block: ComptimeBlockId,
        /// The name of the block, `comptime@L:C`.
        name: String,
    },
    /// The AST refers to a node that does not exist in it.
    #[error("the AST has no node {node}")]
    MissingNode {
        /// The missing node.
        node: NodeId,
    },
    /// A function has errors of its own (its
    /// [`Database::function_bir`] is [`CheckedFunctionBir::HasErrors`]),
    /// although the file has no errors.
    #[error("{function} has errors, but the file has none")]
    UnexpectedFunctionErrors {
        /// The function.
        function: FunctionId,
    },
    /// A BIR table ran out of IDs.
    #[error("{0}")]
    Capacity(#[from] CapacityError),
    /// The built BIR violates structural BIR rules.
    #[error("the built BIR is invalid: {}", join(.errors))]
    InvalidBir {
        /// Every violation reported by [`Function::validate`] or
        /// [`Program::validate`].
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

/// The internal error for the node `node`, which semantic analysis does
/// not support yet (interim, until #253).
fn unsupported(node: impl Into<NodeId>) -> BirBuildError {
    BirBuildError::Unsupported { node: node.into() }
}

/// Joins validation errors into one message, separated by `; `.
fn join(errors: &[ValidationError]) -> String {
    errors
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join("; ")
}

/// Why [`build_function`] or [`unit()`] built no function.
#[derive(Clone, PartialEq, Eq, Debug)]
pub(crate) enum BuildFailure {
    /// The function or unit calls a function whose signature has errors.
    CalleeSignatureErrors,
    /// A transfer or a binding that the function or unit uses has no
    /// memoized value: its evaluation failed or was not performed.
    MissingValue,
    /// A violated invariant.
    Internal(BirBuildError),
}

impl From<BirBuildError> for BuildFailure {
    fn from(error: BirBuildError) -> Self {
        Self::Internal(error)
    }
}

impl From<CapacityError> for BuildFailure {
    fn from(error: CapacityError) -> Self {
        Self::Internal(error.into())
    }
}

/// The BIR signatures of the functions of the program as it stands.
///
/// The functions of the constructed program are numbered in declaration
/// order. While the program is constructed, a function's BIR function ID is
/// its arena index ([`FunctionId::index`]) instead (decision
/// 0014-transactions-and-compile-time-blocks, §5): an injection inserts a
/// declaration before others, and the numbering by arena index does not
/// change then, so a running frame's `const fnN` still names the same
/// function in the next internal revision.
#[derive(Clone, PartialEq, Eq, Debug)]
pub(crate) struct Signatures {
    /// The BIR function ID of every function of the program.
    ids: HashMap<FunctionId, FuncId>,
    /// The function of the program with each BIR function ID, indexed by
    /// [`FuncId`]; `None` for an arena index whose function is not attached
    /// to the file root.
    functions: Vec<Option<FunctionId>>,
    /// The signature of every function, indexed by [`FuncId`]. A function
    /// whose signature has errors, and an arena index without an attached
    /// function, has a placeholder entry, which is never consulted:
    /// [`build_function`] returns [`BuildFailure::CalleeSignatureErrors`]
    /// for a call of such a function before validating.
    table: Vec<Signature>,
    /// Whether the signature of each function, indexed by [`FuncId`], has
    /// errors; `true` for an arena index without an attached function.
    erroneous: Vec<bool>,
}

impl Signatures {
    /// Collects the signatures of the functions of the program as it stands.
    ///
    /// # Errors
    ///
    /// Returns [`CapacityError::TooManyFunctions`] if the program has more
    /// functions than `u32` IDs exist.
    pub(crate) fn collect(db: &Database) -> Result<Self, BirBuildError> {
        // Functions get their IDs first, so the ID of every function is
        // known before any signature or body refers to it.
        let by_arena_index = !db.is_constructed();
        let mut ids = HashMap::new();
        for (index, (id, _)) in db.program_now().functions().enumerate() {
            let index = if by_arena_index {
                id.index()
            } else {
                u32::try_from(index).map_err(|_| CapacityError::TooManyFunctions)?
            };
            ids.insert(id, FuncId::new(index));
        }
        let count = ids
            .values()
            .map(|id| usize::try_from(id.index()).map(|index| index.saturating_add(1)))
            .try_fold(0, |count, end| end.map(|end| count.max(end)))
            .map_err(|_| CapacityError::TooManyFunctions)?;
        let placeholder = Signature::new([], backseat_ir::Type::I32);
        let mut signatures = Self {
            ids,
            functions: vec![None; count],
            table: vec![placeholder; count],
            erroneous: vec![true; count],
        };
        for (id, _) in db.program_now().functions() {
            let func_id = signatures.func_id(id)?;
            // `None` if the return type or a parameter type has errors.
            let signature = db.function_signature_now(id).and_then(|signature| {
                let params = signature
                    .params()
                    .iter()
                    .map(|param| signatures.lower_type(param))
                    .collect::<Option<Vec<_>>>()?;
                Some(Signature::new(
                    params,
                    signatures.lower_type(signature.return_type())?,
                ))
            });
            let index =
                usize::try_from(func_id.index()).map_err(|_| CapacityError::TooManyFunctions)?;
            if let (Some(function), Some(entry), Some(erroneous)) = (
                signatures.functions.get_mut(index),
                signatures.table.get_mut(index),
                signatures.erroneous.get_mut(index),
            ) {
                *function = Some(id);
                *erroneous = signature.is_none();
                if let Some(signature) = signature {
                    *entry = signature;
                }
            }
        }
        Ok(signatures)
    }

    /// The BIR function ID of the function `function` of the input.
    pub(crate) fn func_id(&self, function: FunctionId) -> Result<FuncId, BirBuildError> {
        self.ids
            .get(&function)
            .copied()
            .ok_or_else(|| missing_node(function))
    }

    /// The function of the input with the BIR function ID `id`, or `None`
    /// if there is none.
    pub(crate) fn function(&self, id: FuncId) -> Option<FunctionId> {
        usize::try_from(id.index())
            .ok()
            .and_then(|index| self.functions.get(index).copied().flatten())
    }

    /// The ID under which an evaluation unit is validated: one past the
    /// last function, so it names no function of the input. Units are not
    /// part of the program table (decision record
    /// 0010-interpreter-and-host-interface, §5).
    fn unit_id(&self) -> Result<FuncId, CapacityError> {
        u32::try_from(self.functions.len())
            .map(FuncId::new)
            .map_err(|_| CapacityError::TooManyFunctions)
    }

    /// The BIR type of the semantic type `ty`, or `None` for the error type.
    fn lower_type(&self, ty: &Type) -> Option<backseat_ir::Type> {
        match ty {
            Type::I32 => Some(backseat_ir::Type::I32),
            Type::Unit => Some(backseat_ir::Type::Unit),
            Type::TokenSequence => Some(backseat_ir::Type::TokenSequence),
            Type::Function(callee) => self.func_id(*callee).ok().map(backseat_ir::Type::Function),
            Type::Error => None,
        }
    }

    /// Whether the signature of the function `id` has errors: its return
    /// type or a parameter type.
    fn is_erroneous(&self, id: FuncId) -> bool {
        usize::try_from(id.index())
            .ok()
            .and_then(|index| self.erroneous.get(index).copied())
            .unwrap_or(true)
    }
}

/// The checked BIR of the function `id` of the database's input, which has
/// no errors of its own: the caller checks them first (see
/// [`Database::function_bir`]).
pub(crate) fn function(db: &Database, id: FunctionId) -> CheckedFunctionBir {
    match build_function(db, id) {
        Ok(function) => CheckedFunctionBir::Built(Rc::new(function)),
        Err(BuildFailure::CalleeSignatureErrors | BuildFailure::MissingValue) => {
            CheckedFunctionBir::HasErrors
        }
        Err(BuildFailure::Internal(error)) => CheckedFunctionBir::InternalError(error),
    }
}

/// Builds and validates the BIR of the function `id` of the database's
/// input, without checking for errors of the function first.
///
/// # Errors
///
/// Returns [`BuildFailure::CalleeSignatureErrors`] if the function calls a
/// function whose signature has errors, and [`BuildFailure::MissingValue`]
/// if a transfer in its body has no memoized value. Returns a
/// [`BuildFailure::Internal`] if the function has a problem that the parser
/// or semantic analysis reports, if the AST is inconsistent, or if the built
/// BIR does not pass [`Function::validate`].
pub(crate) fn build_function(db: &Database, id: FunctionId) -> Result<Function, BuildFailure> {
    let signatures = db.bir_signatures().as_ref().map_err(Clone::clone)?;
    let builder = Builder {
        db,
        signatures,
        params: HashMap::new(),
    };
    let function = builder.function(id)?;
    function
        .validate(signatures.func_id(id)?, &signatures.table)
        .map_err(|errors| BirBuildError::InvalidBir { errors })?;
    Ok(function)
}

/// Builds and validates the evaluation unit of the site `site`, named
/// `name` (decision record 0010-interpreter-and-host-interface, §5).
///
/// The unit is a zero-parameter function whose return type is the type of
/// the operand of the transfer or of the initializer of the binding. Names
/// of earlier bindings become the constants of their memoized values.
///
/// # Errors
///
/// Returns [`BuildFailure::CalleeSignatureErrors`] if the unit calls a
/// function whose signature has errors, and [`BuildFailure::MissingValue`]
/// if it uses a binding without a memoized value. Returns a
/// [`BuildFailure::Internal`] if the site has a problem that the parser or
/// semantic analysis reports, if the AST is inconsistent, or if the unit
/// does not pass [`Function::validate`].
pub(crate) fn unit(
    db: &Database,
    site: EvaluationSite,
    name: &str,
) -> Result<Function, BuildFailure> {
    let signatures = db.bir_signatures().as_ref().map_err(Clone::clone)?;
    let builder = Builder {
        db,
        signatures,
        params: HashMap::new(),
    };
    let expr = match site {
        EvaluationSite::Transfer(expr) => match db.program_now().expr(expr) {
            Some(Expr::Comptime { operand }) => *operand,
            Some(_) | None => return Err(missing_node(expr).into()),
        },
        EvaluationSite::Binding(stmt) => match db.program_now().stmt(stmt) {
            Some(Stmt::ComptimeLet { initializer, .. }) => *initializer,
            Some(Stmt::Expr { .. }) | None => return Err(missing_node(stmt).into()),
        },
    };
    let ty = db.type_of_now(expr).ok_or_else(|| missing_node(expr))?;
    let return_type = signatures.lower_type(&ty).ok_or_else(|| artifact(expr))?;
    let unit = builder.body(name, return_type, expr)?;
    unit.validate(signatures.unit_id()?, &signatures.table)
        .map_err(|errors| BirBuildError::InvalidBir { errors })?;
    Ok(unit)
}

/// Builds and validates the evaluation unit of the compile-time block
/// `block`, named `name` (decision
/// 0014-transactions-and-compile-time-blocks, §3).
///
/// The unit is a zero-parameter function returning `Unit`. It evaluates the
/// expression statements of the block's body in source order, each into a
/// fresh temporary local that is never read, then the tail expression, if
/// there is one, the same way: its value is discarded too (decision
/// 0013-compile-time-blocks, §2). It then assigns `const unit` to the
/// return place and returns, with the span of the body.
///
/// # Errors
///
/// Returns [`BuildFailure::CalleeSignatureErrors`] if the block calls a
/// function whose signature has errors. Returns a [`BuildFailure::Internal`]
/// if the block has a problem that the parser or semantic analysis reports,
/// a `comptime let` statement included, if the AST is inconsistent, or if
/// the unit does not pass [`Function::validate`].
pub(crate) fn block_unit(
    db: &Database,
    block: ComptimeBlockId,
    name: &str,
) -> Result<Function, BuildFailure> {
    let signatures = db.bir_signatures().as_ref().map_err(Clone::clone)?;
    let builder = Builder {
        db,
        signatures,
        params: HashMap::new(),
    };
    let node = db
        .program_now()
        .comptime_block(block)
        .ok_or_else(|| missing_node(block))?;
    let body = db
        .program_now()
        .block(node.body())
        .ok_or_else(|| missing_node(node.body()))?;
    let mut unit = Body::new(name, backseat_ir::Type::Unit)?;
    for &statement in body.statements() {
        match db.program_now().stmt(statement) {
            Some(Stmt::Expr { expr }) => builder.statement(&mut unit, *expr)?,
            // The parser rejects bindings in blocks.
            Some(Stmt::ComptimeLet { .. }) => return Err(artifact(statement).into()),
            None => return Err(missing_node(statement).into()),
        }
    }
    if let Some(tail) = body.tail() {
        builder.statement(&mut unit, tail)?;
    }
    let span = node_span(db, node.body().into());
    unit.assign(LocalId::RETURN_PLACE.into(), Constant::Unit, span);
    unit.finish(Terminator {
        kind: TerminatorKind::Return,
        span,
    })?;
    let unit = unit.function;
    unit.validate(signatures.unit_id()?, &signatures.table)
        .map_err(|errors| BirBuildError::InvalidBir { errors })?;
    Ok(unit)
}

/// Assembles the BIR program of the database's input, which has no errors,
/// from the [checked BIR of its functions](Database::function_bir), in
/// declaration order, and validates it.
///
/// # Errors
///
/// Returns [`BirBuildError::Block`] for the first compile-time block whose
/// run found an internal error, [`BirBuildError::UnexpectedBlockFailure`]
/// for a block that failed or was not performed, the internal error of the
/// first function that has one, [`BirBuildError::UnexpectedFunctionErrors`]
/// for a function with errors, and [`BirBuildError::InvalidBir`] if the
/// program does not pass [`Program::validate`]. Returns [`Canceled`] if
/// constructing the program or building the BIR of a function is canceled.
pub(crate) fn program(db: &Database) -> Result<Result<Program, BirBuildError>, Canceled> {
    for outcome in db.block_outcomes()? {
        let block = outcome.block();
        match outcome.result() {
            BlockResult::Committed => {}
            BlockResult::RolledBack {
                failure: BlockFailure::Internal(error),
                ..
            } => {
                return Ok(Err(BirBuildError::Block {
                    block,
                    error: error.clone(),
                }));
            }
            BlockResult::RolledBack { .. } | BlockResult::NotPerformed => {
                let name = block_name(db, block);
                return Ok(Err(BirBuildError::UnexpectedBlockFailure { block, name }));
            }
        }
    }
    // Interim, until #253: extern declarations are not checked, so the
    // program is not built without them.
    if let Some((id, _)) = db.program_now().extern_functions().next() {
        return Ok(Err(unsupported(id)));
    }
    let mut program = Program::new();
    for (id, _) in db.program_now().functions() {
        match db.function_bir(id)? {
            CheckedFunctionBir::Built(function) => {
                if let Err(error) = program.add_function(Function::clone(&function)) {
                    return Ok(Err(error.into()));
                }
            }
            CheckedFunctionBir::HasErrors => {
                return Ok(Err(BirBuildError::UnexpectedFunctionErrors {
                    function: id,
                }));
            }
            CheckedFunctionBir::InternalError(error) => return Ok(Err(error)),
        }
    }
    Ok(program
        .validate()
        .map(|()| program)
        .map_err(|errors| BirBuildError::InvalidBir { errors }))
}

/// Builds the BIR function of one function of an input, or the evaluation
/// unit of one of its evaluation sites.
struct Builder<'db> {
    /// The database whose input is built.
    db: &'db Database,
    /// The signatures of the functions of the input.
    signatures: &'db Signatures,
    /// The local of each parameter of the function whose body is built;
    /// empty for a unit, which has no parameters.
    params: HashMap<ParamId, LocalId>,
}

impl Builder<'_> {
    /// Builds the BIR function of the function `id`.
    fn function(mut self, id: FunctionId) -> Result<Function, BuildFailure> {
        let missing = || missing_node(id);
        let ast = self.db.program_now();
        let function = ast.function(id).ok_or_else(missing)?;
        let name = function.name().ok_or_else(|| artifact(id))?;
        let signature = self.db.function_signature_now(id).ok_or_else(missing)?;
        let return_type = self
            .signatures
            .lower_type(signature.return_type())
            .ok_or_else(|| artifact(function.return_type()))?;
        let list = ast
            .param_list(function.params())
            .ok_or_else(|| missing_node(function.params()))?;
        let mut params = Vec::new();
        for (index, (&param, ty)) in list.params().iter().zip(signature.params()).enumerate() {
            let node = ast.param(param).ok_or_else(|| missing_node(param))?;
            let ty = self
                .signatures
                .lower_type(ty)
                .ok_or_else(|| artifact(node.ty()))?;
            let name = node.name().ok_or_else(|| artifact(param))?;
            params.push(LocalDecl::named(ty, name.text()));
            // The return place `%0` precedes the parameters.
            let local = index
                .checked_add(1)
                .and_then(|index| u32::try_from(index).ok())
                .ok_or(CapacityError::TooManyLocals)?;
            self.params.insert(param, LocalId::new(local));
        }
        let body = ast
            .block(function.body())
            .ok_or_else(|| missing_node(function.body()))?;
        let mut built = Body::with_params(name.text(), params, return_type)?;
        for &statement in body.statements() {
            match self
                .db
                .program_now()
                .stmt(statement)
                .ok_or_else(|| missing_node(statement))?
            {
                // A `comptime let` statement leaves nothing in the runtime
                // body: its value is memoized, and only later compile-time
                // code uses it.
                Stmt::ComptimeLet { .. } => {}
                Stmt::Expr { expr } => self.statement(&mut built, *expr)?,
            }
        }
        match body.tail() {
            Some(tail) => self.tail(built, tail),
            // A body without a tail expression has type `Unit`.
            None if return_type == backseat_ir::Type::Unit => {
                let span = node_span(self.db, function.body().into());
                built.assign(LocalId::RETURN_PLACE.into(), Constant::Unit, span);
                built.finish(Terminator {
                    kind: TerminatorKind::Return,
                    span,
                })?;
                Ok(built.function)
            }
            None => Err(BirBuildError::MissingTailExpression { function: id }.into()),
        }
    }

    /// Builds the zero-parameter BIR function `name` with the return type
    /// `return_type` that evaluates `expr` into its return place and
    /// returns: an evaluation unit, whose operand or initializer is `expr`.
    fn body(
        &self,
        name: &str,
        return_type: backseat_ir::Type,
        expr: ExprId,
    ) -> Result<Function, BuildFailure> {
        self.tail(Body::new(name, return_type)?, expr)
    }

    /// Finishes `body` with the evaluation of its tail expression `expr`
    /// into the return place, followed by `return`.
    fn tail(&self, mut body: Body, expr: ExprId) -> Result<Function, BuildFailure> {
        self.expr(&mut body, expr, LocalId::RETURN_PLACE.into())?;
        body.finish(Terminator {
            kind: TerminatorKind::Return,
            span: self.span(expr),
        })?;
        Ok(body.function)
    }

    /// Appends the expression statement whose expression is `expr` to
    /// `body`: the evaluation of `expr` into a fresh local of its type,
    /// which is never read (decision 0013-compile-time-blocks, §3).
    fn statement(&self, body: &mut Body, expr: ExprId) -> Result<(), BuildFailure> {
        let ty = self
            .db
            .type_of_now(expr)
            .and_then(|ty| self.signatures.lower_type(&ty));
        let Some(ty) = ty else {
            return Err(self.untyped(expr));
        };
        let local = body.function.add_local(ty)?;
        self.expr(body, expr, local.into())
    }

    /// Why the expression `expr`, which has the error type, cannot be built.
    ///
    /// An expression has the error type only if it contains something that
    /// the builder rejects, so building it into a scratch function finds the
    /// reason, such as a call of a function whose signature has errors. If
    /// the builder finds none, `expr` is an error-recovery artifact.
    fn untyped(&self, expr: ExprId) -> BuildFailure {
        let mut scratch = match Body::new("", backseat_ir::Type::I32) {
            Ok(scratch) => scratch,
            Err(error) => return error.into(),
        };
        match self.expr(&mut scratch, expr, LocalId::RETURN_PLACE.into()) {
            Ok(()) => artifact(expr).into(),
            Err(failure) => failure,
        }
    }

    /// Appends the evaluation of `expr` into `destination` to `body`.
    ///
    /// A literal, the token-sequence literal included, is assigned in the
    /// current block. A call finishes the current block and continues in
    /// the next one; its arguments are evaluated first, from left to right
    /// ([`operand`](Self::operand)), and its callee is always a name. A
    /// transfer assigns the constant of its memoized value. A name assigns
    /// the constant of the function, the copy of a parameter's local or, in
    /// a compile-time context, the constant of the binding's memoized value.
    fn expr(&self, body: &mut Body, expr: ExprId, destination: Place) -> Result<(), BuildFailure> {
        let node = self
            .db
            .program_now()
            .expr(expr)
            .ok_or_else(|| missing_node(expr))?;
        match node {
            Expr::Call { callee, args } => {
                if args.is_malformed() {
                    return Err(artifact(expr).into());
                }
                // The callee of a function call is resolved before the
                // arguments are built, so that a call of a function whose
                // signature has errors is reported as such.
                let callee = if let Some(intrinsic) = intrinsic_callee(self.db, *callee) {
                    Callee::Intrinsic(intrinsic)
                } else {
                    let function = self.callee(*callee)?;
                    if self.signatures.is_erroneous(function) {
                        return Err(BuildFailure::CalleeSignatureErrors);
                    }
                    Callee::Function(function)
                };
                let args = args
                    .iter()
                    .map(|&arg| self.operand(body, arg))
                    .collect::<Result<Vec<Operand>, BuildFailure>>()?;
                let target = body.next_block()?;
                let kind = match callee {
                    Callee::Intrinsic(intrinsic) => TerminatorKind::Intrinsic {
                        intrinsic,
                        args,
                        destination,
                        target,
                    },
                    Callee::Function(function) => TerminatorKind::Call {
                        callee: Operand::Constant(Constant::Function(function)),
                        args,
                        destination,
                        target,
                    },
                };
                body.finish(Terminator {
                    kind,
                    span: self.span(expr),
                })?;
            }
            // Interim, until #253: unsafe blocks are not checked.
            Expr::Unsafe { .. } => return Err(unsupported(expr).into()),
            Expr::IntLiteral(_)
            | Expr::Name(_)
            | Expr::Comptime { .. }
            | Expr::Unit
            | Expr::TokenSequence(_)
            | Expr::Error => {
                let value = self.value(expr, node)?;
                body.assign(destination, value, self.span(expr));
            }
        }
        Ok(())
    }

    /// The operand of the argument `expr` of a call: the operand that an
    /// expression other than a call evaluates to ([`value`](Self::value)),
    /// or a copy of the fresh local of its type that a call is evaluated
    /// into, appended to `body`.
    fn operand(&self, body: &mut Body, expr: ExprId) -> Result<Operand, BuildFailure> {
        let node = self
            .db
            .program_now()
            .expr(expr)
            .ok_or_else(|| missing_node(expr))?;
        if let Expr::Call { .. } = node {
            let ty = self
                .db
                .type_of_now(expr)
                .and_then(|ty| self.signatures.lower_type(&ty));
            let Some(ty) = ty else {
                return Err(self.untyped(expr));
            };
            let local = body.function.add_local(ty)?;
            self.expr(body, expr, local.into())?;
            return Ok(Operand::Copy(local.into()));
        }
        self.value(expr, node)
    }

    /// The operand that the expression `expr` with the node `node`, which
    /// is not a call, evaluates to: the constant value of a literal, the
    /// operand of a name ([`name_value`](Self::name_value)), or the memoized
    /// value of a transfer.
    fn value(&self, expr: ExprId, node: &Expr) -> Result<Operand, BuildFailure> {
        match node {
            Expr::IntLiteral(value) => {
                let value = value
                    .to_u64()
                    .and_then(|value| i32::try_from(value).ok())
                    .ok_or(BirBuildError::LiteralOutOfRange { expr })?;
                Ok(Constant::I32(value).into())
            }
            Expr::Name(_) => self.name_value(expr),
            Expr::Comptime { .. } => {
                // A nested `comptime` is reported by the parser (decision
                // 0009-compile-time-expressions, §5).
                if self.context(expr) != Context::Runtime {
                    return Err(artifact(expr).into());
                }
                let value = self
                    .db
                    .memoized_value(EvaluationSite::Transfer(expr))
                    .ok_or(BuildFailure::MissingValue)?;
                Ok(Constant::from(value).into())
            }
            Expr::Unit => Ok(Constant::Unit.into()),
            Expr::TokenSequence(_) => {
                let handle = self
                    .db
                    .token_sequence_handle(expr)
                    .ok_or(BirBuildError::MissingTokenSequenceHandle { expr })?;
                Ok(Constant::TokenSequence(handle).into())
            }
            // Calls are built by `expr`, which never asks for their value.
            Expr::Call { .. } | Expr::Error => Err(artifact(expr).into()),
            // Interim, until #253: unsafe blocks are not checked.
            Expr::Unsafe { .. } => Err(unsupported(expr).into()),
        }
    }

    /// The operand of the name `expr` as a value: the constant of a
    /// function, the copy of a parameter's local in a runtime context, or in
    /// a compile-time context the constant of the memoized value of a
    /// binding.
    ///
    /// A function is a value in every context, for example the discarded
    /// value of the expression statement `answer;`. A binding is no value in
    /// a runtime context, and a parameter none in a compile-time context or
    /// outside its function's body: type checking reports both.
    fn name_value(&self, expr: ExprId) -> Result<Operand, BuildFailure> {
        match self.db.resolve_name_now(expr) {
            Some(Definition::Function(function)) => {
                Ok(Constant::Function(self.signatures.func_id(function)?).into())
            }
            Some(Definition::Param(param)) => {
                let local = self
                    .params
                    .get(&param)
                    .filter(|_| self.context(expr) == Context::Runtime)
                    .ok_or(BirBuildError::NameAsValue { expr })?;
                Ok(Operand::Copy((*local).into()))
            }
            Some(Definition::Binding(binding)) => {
                if self.context(expr) != Context::CompileTime {
                    return Err(BirBuildError::NameAsValue { expr }.into());
                }
                let site = self
                    .db
                    .binding_site(binding)
                    .ok_or_else(|| missing_node(binding))?;
                let value = self
                    .db
                    .memoized_value(site)
                    .ok_or(BuildFailure::MissingValue)?;
                Ok(Constant::from(value).into())
            }
            Some(Definition::BuiltinType(_) | Definition::Intrinsic(_)) | None => {
                Err(BirBuildError::NameAsValue { expr }.into())
            }
        }
    }

    /// The context of the expression `expr`; an expression outside every
    /// body counts as runtime.
    fn context(&self, expr: ExprId) -> Context {
        self.db
            .body_scopes()
            .context(expr)
            .unwrap_or(Context::Runtime)
    }

    /// The BIR function that the callee `expr` refers to directly.
    fn callee(&self, expr: ExprId) -> Result<FuncId, BirBuildError> {
        match self.db.program_now().expr(expr) {
            Some(Expr::Name(_)) => match self.db.resolve_name_now(expr) {
                Some(Definition::Function(function)) => self.signatures.func_id(function),
                Some(
                    Definition::BuiltinType(_)
                    | Definition::Binding(_)
                    | Definition::Param(_)
                    | Definition::Intrinsic(_),
                )
                | None => Err(BirBuildError::IndirectCallee { expr }),
            },
            Some(Expr::Error) => Err(artifact(expr)),
            Some(
                Expr::Unsafe { .. }
                | Expr::IntLiteral(_)
                | Expr::Unit
                | Expr::TokenSequence(_)
                | Expr::Call { .. }
                | Expr::Comptime { .. },
            ) => Err(BirBuildError::IndirectCallee { expr }),
            None => Err(missing_node(expr)),
        }
    }

    /// The source span of the expression `expr`, if it has one.
    fn span(&self, expr: ExprId) -> Option<Span> {
        node_span(self.db, expr.into())
    }
}

/// What a call calls.
#[derive(Clone, Copy, Debug)]
enum Callee {
    /// A compiler intrinsic.
    Intrinsic(Intrinsic),
    /// A function of the program.
    Function(FuncId),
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
    /// A function `name` with the return type `return_type` and no
    /// parameters under construction, without blocks.
    fn new(name: &str, return_type: backseat_ir::Type) -> Result<Self, CapacityError> {
        Self::with_params(name, [], return_type)
    }

    /// A function `name` with the parameter locals `params` and the return
    /// type `return_type` under construction, without blocks.
    fn with_params(
        name: &str,
        params: impl IntoIterator<Item = LocalDecl>,
        return_type: backseat_ir::Type,
    ) -> Result<Self, CapacityError> {
        Ok(Self {
            function: Function::with_params(name, params, return_type)?,
            statements: Vec::new(),
        })
    }

    /// Appends the assignment of `value` to `destination` with `span` to the
    /// current block.
    fn assign(&mut self, destination: Place, value: impl Into<Operand>, span: Option<Span>) {
        self.statements.push(Statement {
            kind: StatementKind::Assign {
                place: destination,
                value: value.into(),
            },
            span,
        });
    }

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
    //! reports: [`Database::function_bir`] never builds such functions, so
    //! these tests call [`build_function`] directly to check that it returns
    //! a structured error instead of panicking.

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

    /// The error of building the BIR of the first function of `text`,
    /// bypassing the check for errors, together with the database for
    /// checking the error's IDs.
    fn build_error(text: &str) -> (Database, BirBuildError) {
        let db = database(text);
        assert!(
            !db.diagnostics().unwrap().is_empty(),
            "{text} should have diagnostics"
        );
        let (first, _) = db.program_now().functions().next().unwrap();
        let Err(BuildFailure::Internal(error)) = build_function(&db, first) else {
            panic!("{text} should be an internal error");
        };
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
            format!("the integer literal {expr} is out of range for `I32`")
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
        for (source, name) in [
            ("function main() ~> I32 { missing }", "missing"),
            ("function main() ~> I32 { I32 }", "I32"),
            ("function main() ~> I32 { comptime let x = 1; x }", "x"),
            ("function main() ~> I32 { comptime let x = 1; x; 0 }", "x"),
        ] {
            let (db, error) = build_error(source);
            let BirBuildError::NameAsValue { expr } = error else {
                panic!("unexpected error for {source}: {error:?}");
            };
            assert_eq!(text(&db, expr), name, "{source}");
            assert_eq!(
                error.to_string(),
                format!("the name {expr} is used as a runtime value or denotes no value")
            );
        }
    }

    #[test]
    fn functions_as_values_of_another_type_are_invalid_bir() {
        // A function is a value, but not one of the return type `I32`.
        let (_, error) = build_error("function main() ~> I32 { main }");
        assert_eq!(
            error.to_string(),
            "the built BIR is invalid: fn0, bb0, statement 0: \
             cannot store a value of type function fn0 in %0 of type I32"
        );
    }

    #[test]
    fn statements_of_the_error_type_report_why_they_cannot_be_built() {
        let (db, error) = build_error("function main() ~> I32 { 0x8000_0000; 0 }");
        let BirBuildError::LiteralOutOfRange { expr } = error else {
            panic!("unexpected error: {error:?}");
        };
        assert_eq!(text(&db, expr), "0x8000_0000");
        let (db, error) = build_error("function main() ~> I32 { 0x; 0 }");
        let BirBuildError::ErrorRecoveryArtifact { node } = error else {
            panic!("unexpected error: {error:?}");
        };
        assert_eq!(db.source_text_of(node_span(&db, node).unwrap()), Some("0x"));
    }

    #[test]
    fn missing_tail_expressions_of_unit_functions_are_valid() {
        // Only a function that does not return `Unit` needs a tail.
        let db = database("function f() ~> Unit { }");
        let f = db.declared_functions().unwrap()[0];
        assert!(build_function(&db, f).is_ok());
    }

    #[test]
    fn wrong_argument_counts_and_types_are_invalid_bir() {
        // Type checking reports both; the validator rejects the call.
        let (_, error) = build_error("function main() ~> I32 { main(1) }");
        assert_eq!(
            error.to_string(),
            "the built BIR is invalid: fn0, bb0, terminator: fn0 takes 0 arguments, but 1 were \
             passed"
        );
        let (_, error) =
            build_error("function main() ~> I32 { f(unit) }\nfunction f(x: I32) ~> I32 { x }");
        assert_eq!(
            error.to_string(),
            "the built BIR is invalid: fn0, bb0, terminator: argument 0 of the call to fn1 has \
             type Unit, but I32 was expected"
        );
    }

    #[test]
    fn parameters_at_compile_time_are_internal_errors() {
        // A parameter has no value at compile time (`E0054`), so the unit of
        // the transfer cannot use it.
        let db = database(
            "function main() ~> I32 { 0 }\n\
             function f(x: I32) ~> I32 { comptime f(x) }",
        );
        let f = db.declared_functions().unwrap()[1];
        let body = db.program_now().function(f).unwrap().body();
        let transfer = db.program_now().block(body).unwrap().tail().unwrap();
        let error = unit(&db, EvaluationSite::Transfer(transfer), "unit").unwrap_err();
        let BuildFailure::Internal(BirBuildError::NameAsValue { expr }) = error else {
            panic!("unexpected error: {error:?}");
        };
        assert_eq!(text(&db, expr), "x");
    }

    #[test]
    fn missing_tail_expressions_are_internal_errors() {
        let (db, error) = build_error("function main() ~> I32 {}");
        assert_eq!(
            error,
            BirBuildError::MissingTailExpression {
                function: db.declared_functions().unwrap()[0]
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
            "the built BIR is invalid: fn1 has no entry block; \
             fn0, bb0, terminator: unknown block bb3"
        );
    }

    #[test]
    fn calls_of_functions_with_erroneous_signatures_are_reported() {
        let db = database("function f() ~> Bogus { 1 }\nfunction main() ~> I32 { f() }");
        let main = db.declared_functions().unwrap()[1];
        assert_eq!(
            build_function(&db, main),
            Err(BuildFailure::CalleeSignatureErrors)
        );
    }

    #[test]
    fn literals_without_a_handle_are_internal_errors() {
        // Every literal of a function body has a handle; one that does not
        // is reported with the literal.
        let db = database("function main() ~> I32 { `{ x }`; 0 }");
        let main = db.declared_functions().unwrap()[0];
        let body = db.program_now().function(main).unwrap().body();
        let statement = db.program_now().block(body).unwrap().statements()[0];
        let literal = db.program_now().stmt(statement).unwrap().expr();
        assert!(db.token_sequence_handle(literal).is_some());
        let error = BirBuildError::MissingTokenSequenceHandle { expr: literal };
        assert_eq!(
            error.to_string(),
            format!("the token-sequence literal {literal} has no handle")
        );
    }

    #[test]
    fn capacity_errors_are_internal_errors() {
        assert_eq!(
            BuildFailure::from(CapacityError::TooManyBlocks),
            BuildFailure::Internal(BirBuildError::Capacity(CapacityError::TooManyBlocks))
        );
        let error = BirBuildError::from(CapacityError::TooManyBlocks);
        assert_eq!(
            error.to_string(),
            "a BIR function cannot have more than 4294967295 basic blocks"
        );
    }
}
