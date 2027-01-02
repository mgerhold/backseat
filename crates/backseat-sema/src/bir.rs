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
//! - A name that denotes a function or an extern function becomes the
//!   function's constant; a call of an extern function is an ordinary call
//!   terminator (decision 0017-first-output-slice, §7).
//! - A name that denotes a type becomes the constant of the type's handle,
//!   `const I32: Type` in the dump (decision 0020-classes-and-type-values,
//!   §6, §11).
//! - An unsafe block has no representation in BIR: its statements and tail
//!   are built in place, like those of a body, and without a tail it
//!   assigns `const unit` to its destination (decision
//!   0017-first-output-slice, §5).
//! - An expression statement is evaluated into a fresh temporary local of
//!   its type, which is never read: its value is discarded (decision
//!   0013-compile-time-blocks, §3).
//! - The tail expression is evaluated into the return place `%0`, and the
//!   block where its evaluation ends is terminated with `return`. A body
//!   without a tail expression, in a function returning `Unit`, assigns
//!   `const unit` to the return place and returns.
//!
//! [`unit()`] builds the evaluation unit of a site with the same builder: the
//! operand of the transfer, the initializer of the binding or the
//! expression of the header type position is evaluated into the return
//! place of a standalone, zero-parameter function named `comptime@L:C`, or
//! `type@L:C` with the return type `Type` for a header site. In this compile-time context, a name that denotes a
//! binding becomes the constant of the binding's memoized value.
//!
//! Statements and terminators carry the source span of the expression they
//! are built from. Each function and each unit is checked with
//! [`Function::validate_with`] against the signatures of all functions and
//! extern functions of the file (the program table, [`ProgramTable`]), without
//! their bodies. [`program`] assembles the functions and extern functions in
//! declaration order, one extern function for the merged declarations of one
//! C function in several modules, records the entry function
//! ([`Program::set_entry`]) and checks the program with [`Program::validate`].
//! In a project, every function is named with its module path in front
//! (decision 0025-modules-imports-and-the-scheduler, §9).
//!
//! The builder expects a function or site without errors of its own;
//! anything that the parser or semantic analysis would have reported,
//! including an error-recovery artifact of a syntax error in the AST, is an
//! internal error ([`BirBuildError`]), never a panic.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use backseat_ast::{
    ArgumentList, BindingId, Block, ClassId, ComptimeBlockId, DeclId, Expr, ExprId,
    ExternFunctionId, FunctionId, MemberId, NodeId, ParamId, Stmt, TypeExpr, TypeExprId,
};
use backseat_base::Span;
use backseat_ir::{
    BasicBlock, BlockId, CapacityError, ClassStep, Constant, ExternFunction, FuncId, Function,
    Intrinsic, LocalDecl, LocalId, Operand, Place, Program, Signature, Statement, StatementKind,
    Terminator, TerminatorKind, TypeHandle, ValidationError,
};

use crate::dependent::CheckSite;

/// The functions that compile-time evaluation called and the runtime
/// program does not contain.
///
/// Each comes with its BIR function ID and its BIR
/// (decision 0033-core-library-and-prelude, §14; see
/// [`Database::functions_called_at_compile_time`]).
pub type CalledFunctions = Vec<(FuncId, Rc<Function>)>;

use crate::construct::{BlockFailure, BlockResult, block_name};
use crate::database::{Database, Definition, qualified_name};
use crate::evaluation::{self, Canceled, EvaluationInternalError, EvaluationSite};
use crate::hooks::HookResult;
use crate::memoize;
use crate::module::AllModules;
use crate::path::path_callable;
use crate::qualified::is_name;
use crate::resolve::node_span;
use crate::runtime::is_compile_time_only;
use crate::scope::{
    Context, anonymous_self, member_type_positions, program_functions, site_expr, static_functions,
};
use crate::ty::{Callable, Type};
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
    /// passed [`Function::validate_with`] against the signatures of the
    /// program table, those of the file's functions and extern functions.
    /// Clones share the function.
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
    /// A token-sequence literal with splices has no reference for its
    /// splice terminator (decision 0021-reflection, §5): it is not in a
    /// function body of the input, or the input has more such literals than
    /// references exist.
    #[error("the token-sequence literal {expr} with splices has no reference")]
    MissingSpliceReference {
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
    /// A hook run found an internal error (decision
    /// 0026-initialization-hooks-and-edit-ownership, §7): its unit could not
    /// be built, the interpreter or the host reported an internal error, or
    /// its AST transaction failed.
    #[error("{error}")]
    Hook {
        /// The name of the hook run's unit, `Point::hook@L:C`.
        name: String,
        /// What went wrong.
        error: EvaluationInternalError,
    },
    /// A hook run rolled back, although the file has no errors.
    #[error("the hook run {name} failed, but the file has no errors")]
    UnexpectedHookFailure {
        /// The name of the hook run's unit, `Point::hook@L:C`.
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
    /// The check points of the input revision (decision
    /// 0029-parameter-dependent-paths, §8) ran out of numbers.
    #[error("the input has more check points than `u32` can number")]
    TooManyCheckPoints,
    /// The built BIR violates structural BIR rules.
    #[error("the built BIR is invalid: {}", join(.errors))]
    InvalidBir {
        /// Every violation reported by [`Function::validate_with`] or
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

/// The BIR function ID under which evaluation units are validated: one below
/// the IDs of the static functions of created types (`CREATED_BASE` of
/// [`crate::instance`]), between the functions, numbered from 0, and the
/// extern functions, numbered from `u32::MAX` down. It does not depend on
/// the number of functions of the program, so an injected function does
/// not change the validation of every unit (decision
/// 0027-dependency-tracking-and-invalidation, §10). A program whose
/// functions or extern functions would take it has too many functions
/// ([`CapacityError::TooManyFunctions`]).
const UNIT_ID: FuncId = FuncId::new(u32::MAX >> 1);

/// The program table: the BIR function ID of every function and extern
/// function of the program as it stands, and whether each ID is a function
/// or an extern function (decision 0017-first-output-slice, §7). Their BIR
/// signatures are lowered on demand from the memoized signatures, so that
/// the table does not depend on the evaluation of header sites.
///
/// Functions and extern functions share the ID space. The constructed
/// program numbers them together in declaration order. While the program is
/// constructed, a function's BIR function ID is its arena index
/// ([`FunctionId::index`]) instead (decision
/// 0014-transactions-and-compile-time-blocks, §5): an injection inserts a
/// declaration before others, and the numbering by arena index does not
/// change then, so a running frame's `const fnN` still names the same
/// function in the next internal revision. An extern function is numbered
/// from the top of the ID space then, `u32::MAX` minus its arena index
/// ([`ExternFunctionId::index`]), so that no function injected later can
/// take its ID either.
///
/// In the constructed program, the extern declarations of one C name with
/// the same signature, in several modules of a project, share **one** ID,
/// that of the first declaration in module-path order, then by position
/// (decision 0025-modules-imports-and-the-scheduler, §9), so that the BIR
/// program has one extern entry for them, which every declaring module's
/// calls use. Declarations with different signatures keep IDs of their own;
/// they are `E0070`
/// ([`extern_signature_conflicts`](crate::resolve::extern_signature_conflicts)).
#[derive(Clone, PartialEq, Eq, Debug)]
pub(crate) struct ProgramTable {
    /// The BIR function ID of every function and extern function of the
    /// program.
    ids: HashMap<Callable, FuncId>,
    /// The function or extern function of each BIR function ID of the
    /// program.
    entries: HashMap<FuncId, Callable>,
    /// The ID under which evaluation units are validated, [`UNIT_ID`],
    /// which names no entry.
    unit_id: FuncId,
    /// The IDs of the lowered static functions of created types in the BIR
    /// program, or `None` for the table of an analysis, which takes their
    /// IDs from the registry of the database (see [`crate::instance`]).
    lowered: Option<HashMap<(FunctionId, TypeHandle), FuncId>>,
}

/// The BIR function ID in the constructed program of every function and
/// extern function by the ID it had while the program was constructed
/// ([`ProgramTable::construction_ids`]).
#[derive(Clone, Default, Debug)]
pub(crate) struct ConstructionIds(HashMap<FuncId, FuncId>);

impl ConstructionIds {
    /// The unit `unit`, built during the construction, with the IDs of the
    /// constructed program: itself if it refers to no function whose ID
    /// changed. An ID without an entry stays as it is, such as that of a
    /// static function of a created type.
    pub(crate) fn apply(&self, unit: Rc<Function>) -> Rc<Function> {
        let mut mapped = Function::clone(&unit);
        mapped.map_func_ids(|id| self.0.get(&id).copied().unwrap_or(id));
        if mapped == *unit {
            unit
        } else {
            Rc::new(mapped)
        }
    }
}

/// The BIR function ID of the function or extern function `callable` while
/// the program is constructed (see [`ProgramTable`]): its arena index, for
/// an extern function counted from the top of the ID space; `None` for the
/// static function of a created type, which has an ID of its own.
const fn arena_id(callable: Callable) -> Option<u32> {
    match callable {
        Callable::Function(id) => Some(id.index()),
        Callable::Extern(id) => Some(u32::MAX - id.index()),
        Callable::Created(..) => None,
    }
}

impl ProgramTable {
    /// Collects the program table of the program as it stands.
    ///
    /// # Errors
    ///
    /// Returns [`CapacityError::TooManyFunctions`] if the program has more
    /// functions and extern functions than `u32` IDs exist.
    pub(crate) fn collect(db: &Database) -> Result<Self, BirBuildError> {
        // Functions get their IDs first, so the ID of every function is
        // known before any signature or body refers to it.
        let by_arena_index = !db.is_constructed();
        let ast = db.program_now();
        let mut ids = HashMap::new();
        let mut entries = HashMap::new();
        let mut next: u32 = 0;
        // The first extern declaration of each C name, with its ID.
        let mut first_externs: HashMap<&str, (ExternFunctionId, FuncId)> = HashMap::new();
        // The callables in the order of the table: the declarations of the
        // file root, with the static functions of each declared class at the
        // class's position, in member order (decision
        // 0020-classes-and-type-values, §4).
        let callables = ast.module_decls().flat_map(|(module, decl)| match decl {
            // The intrinsic functions of `core` are no callables of the
            // program: their calls are intrinsic calls (decision
            // 0033-core-library-and-prelude, §3).
            DeclId::Function(_)
                if crate::library::intrinsic_definition(ast, module, decl).is_some() =>
            {
                Vec::new()
            }
            DeclId::Function(id) => vec![Callable::Function(id)],
            DeclId::ExternFunction(id) => vec![Callable::Extern(id)],
            DeclId::Class(id) => static_functions(ast, id)
                .into_iter()
                .map(Callable::Function)
                .collect(),
            DeclId::ComptimeBlock(_) => Vec::new(),
        });
        for callable in callables {
            if !by_arena_index
                && let Callable::Extern(id) = callable
                && let Some(name) = ast.extern_function(id).and_then(|node| node.name())
            {
                if let Some(&(first, first_id)) = first_externs.get(name.text()) {
                    if same_extern_signature(db, first, id) {
                        ids.insert(callable, first_id);
                        continue;
                    }
                } else {
                    first_externs.insert(name.text(), (id, FuncId::new(next)));
                }
            }
            // The table has no static functions of created types.
            let index = match arena_id(callable) {
                Some(index) if by_arena_index => index,
                Some(_) | None => next,
            };
            if index == UNIT_ID.index() {
                return Err(CapacityError::TooManyFunctions.into());
            }
            next = next.checked_add(1).ok_or(CapacityError::TooManyFunctions)?;
            ids.insert(callable, FuncId::new(index));
            entries.insert(FuncId::new(index), callable);
        }
        Ok(Self {
            ids,
            entries,
            unit_id: UNIT_ID,
            lowered: None,
        })
    }

    /// The table of the BIR program: this table, with the IDs of the
    /// lowered static functions of created types `created` after its own
    /// (decision 0022-factories-and-identity, §6), in the given order.
    ///
    /// # Errors
    ///
    /// Returns [`CapacityError::TooManyFunctions`] if the IDs are used up.
    fn lowering(&self, created: &[(FunctionId, TypeHandle)]) -> Result<Self, BirBuildError> {
        let mut next =
            u32::try_from(self.entries.len()).map_err(|_| CapacityError::TooManyFunctions)?;
        let mut lowered = HashMap::new();
        for &key in created {
            if next == UNIT_ID.index() {
                return Err(CapacityError::TooManyFunctions.into());
            }
            lowered.insert(key, FuncId::new(next));
            next = next.checked_add(1).ok_or(CapacityError::TooManyFunctions)?;
        }
        Ok(Self {
            lowered: Some(lowered),
            ..self.clone()
        })
    }

    /// The BIR function ID of the function `function` of the input.
    pub(crate) fn func_id(&self, function: FunctionId) -> Result<FuncId, BirBuildError> {
        self.callable_id(Callable::Function(function))
    }

    /// The BIR function ID of the function or extern function `callable`
    /// of the input.
    pub(crate) fn callable_id(&self, callable: Callable) -> Result<FuncId, BirBuildError> {
        self.ids
            .get(&callable)
            .copied()
            .ok_or_else(|| match callable {
                Callable::Function(function) | Callable::Created(function, _) => {
                    missing_node(function)
                }
                Callable::Extern(function) => missing_node(function),
            })
    }

    /// The BIR function ID of `callable` in `db`, also of the static
    /// function of a created type: its ID in the BIR program, or in the
    /// registry of `db` for the table of an analysis.
    pub(crate) fn callable_id_in(
        &self,
        db: &Database,
        callable: Callable,
    ) -> Result<FuncId, BirBuildError> {
        let Callable::Created(function, handle) = callable else {
            return self.callable_id(callable);
        };
        self.lowered.as_ref().map_or_else(
            || {
                db.created_func_id(function, handle)
                    .ok_or_else(|| CapacityError::TooManyFunctions.into())
            },
            |lowered| {
                lowered
                    .get(&(function, handle))
                    .copied()
                    .ok_or_else(|| missing_node(function))
            },
        )
    }

    /// The ID in this table, the table of the constructed program, of
    /// every function and extern function by the ID it had while the
    /// program was constructed (its arena index, see [`ProgramTable`]), so
    /// that a unit built during the construction can be shown with the IDs
    /// of the constructed program. A function that the construction removed
    /// again, with the rollback of a block, has no entry.
    pub(crate) fn construction_ids(&self) -> ConstructionIds {
        ConstructionIds(
            self.ids
                .iter()
                .filter_map(|(&callable, &id)| Some((FuncId::new(arena_id(callable)?), id)))
                .collect(),
        )
    }

    /// The function or extern function of the input with the BIR function
    /// ID `id`, or `None` if there is none; the static functions of created
    /// types are not part of the table (see
    /// [`entry_in`](Self::entry_in)).
    pub(crate) fn entry(&self, id: FuncId) -> Option<Callable> {
        self.entries.get(&id).copied()
    }

    /// The function, extern function or static function of a created type
    /// with the BIR function ID `id` in `db`, or `None` if there is none.
    fn entry_in(&self, db: &Database, id: FuncId) -> Option<Callable> {
        if let Some(lowered) = &self.lowered {
            if let Some((&(function, handle), _)) = lowered.iter().find(|&(_, &known)| known == id)
            {
                return Some(Callable::Created(function, handle));
            }
            return self.entry(id);
        }
        db.callable_of_now(id)
    }

    /// The BIR signature of the function or extern function `id` in `db`,
    /// or `None` if no entry has the ID or its signature has errors: its
    /// return type or a parameter type.
    fn lowered_signature(&self, db: &Database, id: FuncId) -> Option<Signature> {
        let signature = db.callable_signature_now(self.entry_in(db, id)?)?;
        let params = signature
            .params()
            .iter()
            .map(|param| self.lower_type(db, param))
            .collect::<Option<Vec<_>>>()?;
        Some(Signature::new(
            params,
            self.lower_type(db, signature.return_type())?,
        ))
    }

    /// The BIR signature of the function or extern function `id`, a
    /// placeholder if it has errors, or `None` if no entry has the ID.
    ///
    /// The placeholder is never consulted: [`build_function`] returns
    /// [`BuildFailure::CalleeSignatureErrors`] for a call of such a function
    /// before validating.
    fn signature(&self, db: &Database, id: FuncId) -> Option<Signature> {
        self.entry_in(db, id)?;
        Some(
            self.lowered_signature(db, id)
                .unwrap_or_else(|| Signature::new([], backseat_ir::Type::I32)),
        )
    }

    /// Validates `function`, with the ID `id`, against the signatures of
    /// the program table ([`Function::validate_with`]).
    fn validate(
        &self,
        db: &Database,
        function: &Function,
        id: FuncId,
    ) -> Result<(), BirBuildError> {
        function
            .validate_with(id, &|callee| self.signature(db, callee))
            .map_err(|errors| BirBuildError::InvalidBir { errors })
    }

    /// The BIR type of the semantic type `ty`, or `None` for the error type.
    fn lower_type(&self, db: &Database, ty: &Type) -> Option<backseat_ir::Type> {
        match ty {
            Type::I32 => Some(backseat_ir::Type::I32),
            Type::Unit => Some(backseat_ir::Type::Unit),
            Type::TokenSequence => Some(backseat_ir::Type::TokenSequence),
            Type::Type => Some(backseat_ir::Type::Type),
            Type::Function(_) | Type::ExternFunction(_) | Type::CreatedFunction(..) => self
                .callable_id_in(db, ty.callable()?)
                .ok()
                .map(backseat_ir::Type::Function),
            Type::Memoized(function) => self
                .callable_id_in(db, Callable::Function(*function))
                .ok()
                .map(backseat_ir::Type::Memoized),
            // A value known per call keeps its own type in a local of the
            // per-call type (decision 0029-parameter-dependent-paths, §8).
            Type::PerCall => Some(backseat_ir::Type::PerCall),
            // Classes have no values (decision
            // 0020-classes-and-type-values, §9).
            Type::Class(_) | Type::Anonymous(_) | Type::Error => None,
        }
    }

    /// Whether the signature of the function or extern function `id` has
    /// errors: its return type or a parameter type.
    fn is_erroneous(&self, db: &Database, id: FuncId) -> bool {
        self.lowered_signature(db, id).is_none()
    }
}

/// Whether the extern declarations `first` and `later` have the same
/// signature, the same parameter types and return type, without errors;
/// parameter names do not matter (decision
/// 0025-modules-imports-and-the-scheduler, §9).
pub(crate) fn same_extern_signature(
    db: &Database,
    first: ExternFunctionId,
    later: ExternFunctionId,
) -> bool {
    let (Some(first), Some(later)) = (
        db.extern_signature_now(first),
        db.extern_signature_now(later),
    ) else {
        return false;
    };
    let erroneous = first
        .params()
        .iter()
        .chain([first.return_type()])
        .any(Type::is_error);
    !erroneous && first == later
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
/// BIR does not pass [`Function::validate_with`] against the program table.
pub(crate) fn build_function(db: &Database, id: FunctionId) -> Result<Function, BuildFailure> {
    let table = db.program_table().as_ref().map_err(Clone::clone)?;
    build_function_with(db, table, id)
}

/// Builds and validates the BIR of the function `id` with the program
/// table `table` (see [`build_function`]); a static function of an
/// anonymous class is built for the created type for which it is analyzed
/// now (see [`Database::instance_of`]).
fn build_function_with(
    db: &Database,
    table: &ProgramTable,
    id: FunctionId,
) -> Result<Function, BuildFailure> {
    let builder = Builder::new(db, table);
    let function = builder.function(id)?;
    let func_id = match db.instance_of(id) {
        Some(handle) => table.callable_id_in(db, Callable::Created(id, handle))?,
        None => table.func_id(id)?,
    };
    table.validate(db, &function, func_id)?;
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
/// does not pass [`Function::validate_with`] against the program table.
pub(crate) fn unit(
    db: &Database,
    site: EvaluationSite,
    name: &str,
) -> Result<Function, BuildFailure> {
    let table = db.program_table().as_ref().map_err(Clone::clone)?;
    let builder = Builder::new(db, table);
    let expr = match site {
        EvaluationSite::Transfer(expr) => match db.program_now().expr(expr) {
            Some(Expr::Comptime { operand }) => *operand,
            Some(_) | None => return Err(missing_node(expr).into()),
        },
        EvaluationSite::Binding(stmt) => match db.program_now().stmt(stmt) {
            Some(Stmt::ComptimeLet { initializer, .. }) => *initializer,
            Some(Stmt::Expr { .. }) | None => return Err(missing_node(stmt).into()),
        },
        EvaluationSite::Type(type_expr) => {
            site_expr(db.program_now(), type_expr).ok_or_else(|| missing_node(type_expr))?
        }
    };
    let ty = db.type_of_now(expr).ok_or_else(|| missing_node(expr))?;
    let return_type = table.lower_type(db, &ty).ok_or_else(|| artifact(expr))?;
    let unit = builder.body(name, return_type, expr)?;
    table.validate(db, &unit, table.unit_id)?;
    Ok(unit)
}

/// Builds and validates the function that the miss of a memo entry runs
/// (decision 0022-factories-and-identity, §8): a call of the factory
/// `factory` with the constant arguments `args`, whose result it returns.
/// The call has no span, so the factory's frame gets no call-stack label;
/// the failed entry labels the first call of its key instead.
pub(crate) fn memo_unit(
    db: &Database,
    factory: FuncId,
    args: &[backseat_interpreter::Value],
) -> Result<Function, BuildFailure> {
    let table = db.program_table().as_ref().map_err(Clone::clone)?;
    let mut body = Body::new("memo", backseat_ir::Type::Type)?;
    let target = body.next_block()?;
    body.finish(Terminator {
        kind: TerminatorKind::Call {
            callee: Constant::Function(factory).into(),
            args: args.iter().map(|&arg| Constant::from(arg).into()).collect(),
            destination: LocalId::RETURN_PLACE.into(),
            target,
        },
        span: None,
    })?;
    body.finish(Terminator {
        kind: TerminatorKind::Return,
        span: None,
    })?;
    table.validate(db, &body.function, table.unit_id)?;
    Ok(body.function)
}

/// Builds and validates the evaluation unit of a transformer run, named
/// `name` (decision 0034, §5): a call of the transformer `transformer` with
/// the operand sequences `operands`, whose result it returns. The call has
/// no span, so the transformer's frame gets no call-stack label; the
/// failure of a run is labeled at the use instead.
///
/// # Errors
///
/// Returns [`BuildFailure::CalleeSignatureErrors`] if the transformer's
/// signature has errors, and a [`BuildFailure::Internal`] if the unit does
/// not pass validation against the program table.
pub(crate) fn transformer_unit(
    db: &Database,
    name: &str,
    transformer: FunctionId,
    operands: &[backseat_interpreter::TokenSequenceHandle],
) -> Result<Function, BuildFailure> {
    let table = db.program_table().as_ref().map_err(Clone::clone)?;
    let transformer = table.func_id(transformer)?;
    if table.is_erroneous(db, transformer) {
        return Err(BuildFailure::CalleeSignatureErrors);
    }
    let mut body = Body::new(name, backseat_ir::Type::TokenSequence)?;
    let target = body.next_block()?;
    body.finish(Terminator {
        kind: TerminatorKind::Call {
            callee: Constant::Function(transformer).into(),
            args: operands
                .iter()
                .map(|&operand| Constant::TokenSequence(operand).into())
                .collect(),
            destination: LocalId::RETURN_PLACE.into(),
            target,
        },
        span: None,
    })?;
    body.finish(Terminator {
        kind: TerminatorKind::Return,
        span: None,
    })?;
    table.validate(db, &body.function, table.unit_id)?;
    Ok(body.function)
}

/// Builds and validates the evaluation unit of a hook run, named `name`
/// (decision 0026-initialization-hooks-and-edit-ownership, §7): a
/// zero-parameter function returning `Unit` that calls the handler
/// `handler` with the type value of the class `class` and returns.
///
/// # Errors
///
/// Returns [`BuildFailure::CalleeSignatureErrors`] if the handler's
/// signature has errors, and a [`BuildFailure::Internal`] if the class has
/// no type handle or the unit does not pass validation against the program
/// table, such as for a handler whose signature is not `(T: Type) ~> Unit`.
pub(crate) fn hook_unit(
    db: &Database,
    name: &str,
    handler: FunctionId,
    class: ClassId,
) -> Result<Function, BuildFailure> {
    let table = db.program_table().as_ref().map_err(Clone::clone)?;
    let handler = table.func_id(handler)?;
    if table.is_erroneous(db, handler) {
        return Err(BuildFailure::CalleeSignatureErrors);
    }
    let handle = db
        .type_handle(&Type::Class(class))
        .ok_or_else(|| missing_node(class))?;
    let mut body = Body::new(name, backseat_ir::Type::Unit)?;
    let target = body.next_block()?;
    body.finish(Terminator {
        kind: TerminatorKind::Call {
            callee: Constant::Function(handler).into(),
            args: vec![Constant::Type(handle).into()],
            destination: LocalId::RETURN_PLACE.into(),
            target,
        },
        span: None,
    })?;
    body.finish(Terminator {
        kind: TerminatorKind::Return,
        span: None,
    })?;
    table.validate(db, &body.function, table.unit_id)?;
    Ok(body.function)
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
/// the unit does not pass [`Function::validate_with`] against the program
/// table.
pub(crate) fn block_unit(
    db: &Database,
    block: ComptimeBlockId,
    name: &str,
) -> Result<Function, BuildFailure> {
    let table = db.program_table().as_ref().map_err(Clone::clone)?;
    let builder = Builder::new(db, table);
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
    table.validate(db, &unit, table.unit_id)?;
    Ok(unit)
}

/// Assembles the BIR program of the database's input, which has no errors,
/// from the [checked BIR of its functions](Database::function_bir) and its
/// extern functions, in declaration order, and validates it.
///
/// # Errors
///
/// Returns [`BirBuildError::Block`] for the first compile-time block whose
/// run found an internal error, [`BirBuildError::UnexpectedBlockFailure`]
/// for a block that failed or was not performed, [`BirBuildError::Hook`]
/// and [`BirBuildError::UnexpectedHookFailure`] likewise for the first hook
/// run, the internal error of the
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
    for outcome in db.hook_outcomes()? {
        let name = || crate::construct::run_name(db, outcome.run());
        match outcome.result() {
            HookResult::RolledBack {
                failure: BlockFailure::Internal(error),
            } => {
                return Ok(Err(BirBuildError::Hook {
                    name: name(),
                    error: error.clone(),
                }));
            }
            HookResult::RolledBack { .. } => {
                return Ok(Err(BirBuildError::UnexpectedHookFailure { name: name() }));
            }
            // A run is not performed only for a handler whose signature is
            // reported (`E0074`) or has errors.
            HookResult::Committed | HookResult::NotPerformed => {}
        }
    }
    let built = match built_functions(db)? {
        Ok(built) => built,
        Err(error) => return Ok(Err(error)),
    };
    let reachable = match reachable(db, &built)? {
        Ok(reachable) => reachable,
        Err(error) => return Ok(Err(error)),
    };
    Ok(assemble(db, &built, &reachable))
}

/// The checked BIR of every function of the program, by function.
///
/// # Errors
///
/// Returns [`Canceled`] if building a function's BIR is canceled; the inner
/// error is that of a function with errors or an internal error.
fn built_functions(
    db: &Database,
) -> Result<Result<HashMap<FunctionId, Rc<Function>>, BirBuildError>, Canceled> {
    let mut built = HashMap::new();
    for id in program_functions(db.program_now()) {
        match db.function_bir(id)? {
            CheckedFunctionBir::Built(function) => {
                built.insert(id, function);
            }
            CheckedFunctionBir::HasErrors => {
                return Ok(Err(BirBuildError::UnexpectedFunctionErrors {
                    function: id,
                }));
            }
            CheckedFunctionBir::InternalError(error) => return Ok(Err(error)),
        }
    }
    Ok(Ok(built))
}

/// The functions of `called`, the BIR function IDs that compile-time
/// evaluations called, that the runtime program does not lower (see
/// [`Reachable`]), in ID order, each with its checked BIR (see
/// [`Database::functions_called_at_compile_time`]).
///
/// # Errors
///
/// Returns [`Canceled`] if building a function's BIR is canceled; the inner
/// error is that of a function with errors or an internal error.
pub(crate) fn compile_time_functions(
    db: &Database,
    called: &std::collections::BTreeSet<FuncId>,
) -> Result<Result<CalledFunctions, BirBuildError>, Canceled> {
    let built = match built_functions(db)? {
        Ok(built) => built,
        Err(error) => return Ok(Err(error)),
    };
    let reachable = match reachable(db, &built)? {
        Ok(reachable) => reachable,
        Err(error) => return Ok(Err(error)),
    };
    let mut functions = Vec::new();
    for &id in called {
        let bir = match db.callable_of_now(id) {
            Some(Callable::Function(function)) if !reachable.ids.contains(&id) => {
                built.get(&function).cloned()
            }
            Some(Callable::Created(function, handle))
                if !reachable.created.contains(&(function, handle)) =>
            {
                match evaluation::created_bir(db, function, handle)? {
                    CheckedFunctionBir::Built(bir) => Some(bir),
                    CheckedFunctionBir::HasErrors => {
                        return Ok(Err(BirBuildError::UnexpectedFunctionErrors { function }));
                    }
                    CheckedFunctionBir::InternalError(error) => return Ok(Err(error)),
                }
            }
            _ => None,
        };
        functions.extend(bir.map(|bir| (id, bir)));
    }
    Ok(Ok(functions))
}

/// The functions that the BIR program lowers (decision
/// 0033-core-library-and-prelude, §14): `main` and the functions it reaches
/// at runtime, through the calls of their checked BIR, for every module.
#[derive(Default, Debug)]
pub(crate) struct Reachable {
    /// The functions and extern functions of the program table, by their
    /// IDs of the analysis.
    ids: std::collections::BTreeSet<FuncId>,
    /// The static functions of created types (decision
    /// 0022-factories-and-identity, §6), in the order of their `FuncId`s:
    /// by their types in the fixed order of §9, then in member order.
    created: Vec<(FunctionId, TypeHandle)>,
}

/// The functions that `main` reaches at runtime (see [`Reachable`]), from
/// the checked BIR `built` of every function of the program: comptime code
/// has been evaluated into constants, so the calls of a function's BIR are
/// its runtime calls. A program without `main` lowers nothing.
///
/// # Errors
///
/// Returns [`Canceled`] if building the BIR of a static function of a
/// created type is canceled; the inner error is that of a function with
/// errors or an internal error.
fn reachable(
    db: &Database,
    built: &HashMap<FunctionId, Rc<Function>>,
) -> Result<Result<Reachable, BirBuildError>, Canceled> {
    let table = match db.program_table() {
        Ok(table) => table,
        Err(error) => return Ok(Err(error.clone())),
    };
    let mut reached = Reachable::default();
    let mut pending: Vec<FuncId> = Vec::new();
    if let Some(main) = db.entry_function_now() {
        match table.func_id(main) {
            Ok(id) => pending.push(id),
            Err(error) => return Ok(Err(error)),
        }
    }
    while let Some(id) = pending.pop() {
        match table.entry(id) {
            Some(Callable::Function(function)) => {
                if !reached.ids.insert(id) {
                    continue;
                }
                if let Some(bir) = built.get(&function) {
                    pending.extend(callees(bir));
                }
            }
            Some(Callable::Extern(_)) => {
                reached.ids.insert(id);
            }
            Some(Callable::Created(..)) | None => {
                let Some((function, handle)) = db.created_function(id) else {
                    continue;
                };
                if reached.created.contains(&(function, handle)) {
                    continue;
                }
                reached.created.push((function, handle));
                match evaluation::created_bir(db, function, handle)? {
                    CheckedFunctionBir::Built(bir) => pending.extend(callees(&bir)),
                    CheckedFunctionBir::HasErrors => {
                        return Ok(Err(BirBuildError::UnexpectedFunctionErrors { function }));
                    }
                    CheckedFunctionBir::InternalError(error) => return Ok(Err(error)),
                }
            }
        }
    }
    let mut handles: Vec<TypeHandle> = reached.created.iter().map(|&(_, handle)| handle).collect();
    handles.dedup();
    db.creations().sort_by_order(db, &mut handles);
    let ast = db.program_now();
    reached.created.sort_by_key(|&(function, handle)| {
        let member = db.creations().class_of(handle).and_then(|class| {
            ast.class(class)?
                .members()
                .iter()
                .position(|&member| member == MemberId::Function(function))
        });
        (handles.iter().position(|&known| known == handle), member)
    });
    Ok(Ok(reached))
}

/// The BIR functions that `function` refers to: those it calls and those
/// it names as values (an extern function named without a call, decision
/// 0017-first-output-slice, §7), which the runtime program must hold for
/// the validator.
fn callees(function: &Function) -> Vec<FuncId> {
    let mut operands: Vec<&Operand> = Vec::new();
    for (_, block) in function.blocks() {
        for statement in &block.statements {
            match &statement.kind {
                StatementKind::Assign { value, .. } | StatementKind::Check { value, .. } => {
                    operands.push(value);
                }
            }
        }
        match block.terminator.as_ref().map(|terminator| &terminator.kind) {
            Some(TerminatorKind::Call { callee, args, .. }) => {
                operands.push(callee);
                operands.extend(args);
            }
            Some(TerminatorKind::PathCall { left, args, .. }) => {
                operands.push(left);
                operands.extend(args);
            }
            Some(
                TerminatorKind::Intrinsic { args, .. }
                | TerminatorKind::Splice { args, .. }
                | TerminatorKind::Class { args, .. },
            ) => operands.extend(args),
            Some(TerminatorKind::Return) | None => {}
        }
    }
    operands
        .into_iter()
        .filter_map(|operand| {
            if let Operand::Constant(Constant::Function(id) | Constant::Memoized(id)) = operand {
                Some(*id)
            } else {
                None
            }
        })
        .collect()
}

/// Assembles the BIR program from the checked BIR `built` of the functions
/// of the program: the functions and extern functions of `reachable` with
/// the IDs of the analysis, gaps between them (decision
/// 0033-core-library-and-prelude, §14), and the lowered static functions of
/// created types after them, and validates it.
///
/// Without static functions of created types, the program consists of the
/// memoized BIR. Otherwise every function is built again with the table of
/// the BIR program, whose IDs number the static functions of created types
/// after the declared ones (see [`ProgramTable::lowering`]), and they are
/// named with their symbols, which always carry the number of their type
/// (decision 0022-factories-and-identity, §9).
fn assemble(
    db: &Database,
    built: &HashMap<FunctionId, Rc<Function>>,
    reachable: &Reachable,
) -> Result<Program, BirBuildError> {
    let created = &reachable.created;
    let analysis_table = db.program_table().as_ref().map_err(Clone::clone)?;
    let table = analysis_table.lowering(created)?;
    let rebuild = |id: FunctionId| -> Result<Function, BirBuildError> {
        build_function_with(db, &table, id).map_err(|failure| match failure {
            BuildFailure::Internal(error) => error,
            BuildFailure::CalleeSignatureErrors | BuildFailure::MissingValue => {
                BirBuildError::UnexpectedFunctionErrors { function: id }
            }
        })
    };
    let mut program = Program::new();
    for &id in &reachable.ids {
        match table.entry(id) {
            Some(Callable::Function(function)) => {
                let lowered = if created.is_empty() {
                    let memoized = built.get(&function).ok_or_else(|| missing_node(function))?;
                    Function::clone(memoized)
                } else {
                    rebuild(function)?
                };
                program.insert_function(id, lowered)?;
            }
            // A declaration merged into an earlier one of the same C
            // function has no entry of its own (decision
            // 0025-modules-imports-and-the-scheduler, §9).
            Some(Callable::Extern(function)) => {
                program.insert_extern_function(id, extern_function(db, function)?)?;
            }
            Some(Callable::Created(..)) | None => {}
        }
    }
    for &(function, handle) in created {
        let id = table.callable_id_in(db, Callable::Created(function, handle))?;
        let mut lowered = db.with_instance(Some(handle), || rebuild(function))?;
        lowered.set_name(symbol_name(db, function, handle).ok_or_else(|| artifact(function))?);
        program.insert_function(id, lowered)?;
    }
    // The entry function, which native code generation calls from the C
    // `main` wrapper (decision 0025-modules-imports-and-the-scheduler, §9).
    if let Some(main) = db.entry_function_now() {
        program.set_entry(table.func_id(main)?);
    }
    // The dump prints type constants by name (decision
    // 0020-classes-and-type-values, §11).
    for (handle, name) in db.type_names() {
        program.set_type_name(handle, name);
    }
    program
        .validate()
        .map_err(|errors| BirBuildError::InvalidBir { errors })?;
    Ok(program)
}

/// The BIR name of the function `function`, which is also its symbol: its
/// name, qualified with its class's name for a static function
/// (`Point::seen`; decision 0020-classes-and-type-values, §13), and in a
/// project with its module path in front (`census::count`,
/// `shapes::Point::seen`, `main::main`; decision
/// 0025-modules-imports-and-the-scheduler, §9). `None` if the function or
/// its class has no name.
fn function_symbol(db: &Database, function: FunctionId) -> Option<String> {
    let name = qualified_name(db.program_now(), function)?;
    let module = db.module_of_node(function);
    // `core`'s functions are qualified in both modes (decision
    // 0033-core-library-and-prelude, §2).
    let in_core = module.is_some_and(|module| crate::library::is_core(db.program_now(), module));
    if db.tree().is_single_file() && !in_core {
        return Some(name);
    }
    let path = module
        .and_then(|module| db.program_now().module_path(module))
        .filter(|path| !path.segments().is_empty());
    Some(path.map_or_else(
        || name.clone(),
        |path| format!("{}::{name}", path.segments().join("::")),
    ))
}

/// The symbol of the static function `function` of the created type
/// `handle`: `class@L:C#n::name`, always with the number of the type
/// (decision 0022-factories-and-identity, §9).
fn symbol_name(db: &Database, function: FunctionId, handle: TypeHandle) -> Option<String> {
    let name = db.program_now().function(function)?.name()?;
    Some(format!(
        "{}::{}",
        db.creations().numbered_name(db, handle)?,
        name.text()
    ))
}

/// The BIR of the extern declaration `id` of the database's input, which
/// has no errors: its name and signature (decision 0017-first-output-slice,
/// §6).
///
/// # Errors
///
/// Returns [`BirBuildError::ErrorRecoveryArtifact`] for a declaration
/// without a name or with an erroneous signature, and
/// [`BirBuildError::MissingNode`] if it does not exist.
fn extern_function(db: &Database, id: ExternFunctionId) -> Result<ExternFunction, BirBuildError> {
    let table = db.program_table().as_ref().map_err(Clone::clone)?;
    let node = db
        .program_now()
        .extern_function(id)
        .ok_or_else(|| missing_node(id))?;
    let name = node.name().ok_or_else(|| artifact(id))?;
    let func_id = table.callable_id(Callable::Extern(id))?;
    if table.is_erroneous(db, func_id) {
        return Err(artifact(id));
    }
    let signature = table
        .signature(db, func_id)
        .ok_or_else(|| missing_node(id))?;
    Ok(ExternFunction::new(name.text(), signature))
}

/// Builds the BIR function of one function of an input, or the evaluation
/// unit of one of its evaluation sites.
struct Builder<'db> {
    /// The database whose input is built.
    db: &'db Database,
    /// The program table of the input: the IDs and signatures of its
    /// functions and extern functions.
    table: &'db ProgramTable,
    /// The local of each parameter of the function whose body is built;
    /// empty for a unit, which has no parameters.
    params: HashMap<ParamId, LocalId>,
    /// The local that holds the type of each anonymous class expression
    /// being built, which its `Self` denotes (decision
    /// 0022-factories-and-identity, §3).
    self_types: RefCell<HashMap<ClassId, LocalId>>,
    /// Whether the function whose body is built is compile-time-only: its
    /// `comptime` code is evaluated per call, in its own BIR (decision
    /// 0022-factories-and-identity, §1).
    compile_time_only: bool,
    /// The local of each `comptime let` binding of a compile-time-only
    /// function's body.
    bindings: RefCell<HashMap<BindingId, LocalId>>,
}

impl<'db> Builder<'db> {
    /// A builder of the input of `db` with the program table `table`,
    /// without parameters.
    fn new(db: &'db Database, table: &'db ProgramTable) -> Self {
        Self {
            db,
            table,
            params: HashMap::new(),
            self_types: RefCell::default(),
            compile_time_only: false,
            bindings: RefCell::default(),
        }
    }

    /// Builds the BIR function of the function `id`.
    fn function(mut self, id: FunctionId) -> Result<Function, BuildFailure> {
        let missing = || missing_node(id);
        let ast = self.db.program_now();
        let function = ast.function(id).ok_or_else(missing)?;
        // A static function is named with its path (decision
        // 0020-classes-and-type-values, §13), which is also its symbol; that
        // of a created type with the type's name (decision
        // 0022-factories-and-identity, §6), which the BIR program prints.
        let name = match self.db.instance_of(id) {
            Some(handle) => self.db.created_function_name(id, handle),
            None => function_symbol(self.db, id),
        }
        .ok_or_else(|| artifact(id))?;
        let signature = self.db.function_signature_now(id).ok_or_else(missing)?;
        let return_type = self
            .table
            .lower_type(self.db, signature.return_type())
            .ok_or_else(|| artifact(function.return_type()))?;
        let list = ast
            .param_list(function.params())
            .ok_or_else(|| missing_node(function.params()))?;
        let mut params = Vec::new();
        for (index, (&param, ty)) in list.params().iter().zip(signature.params()).enumerate() {
            let node = ast.param(param).ok_or_else(|| missing_node(param))?;
            let ty = self
                .table
                .lower_type(self.db, ty)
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
        let mut built = Body::with_params(&name, params, return_type)?;
        self.compile_time_only = is_compile_time_only(self.db, id);
        for &statement in body.statements() {
            match self
                .db
                .program_now()
                .stmt(statement)
                .ok_or_else(|| missing_node(statement))?
            {
                // In a compile-time-only function, a `comptime let` is
                // evaluated per call into a local (decision
                // 0022-factories-and-identity, §1).
                Stmt::ComptimeLet {
                    binding,
                    initializer,
                } if self.compile_time_only => {
                    let ty = self
                        .db
                        .type_of_now(*initializer)
                        .and_then(|ty| self.table.lower_type(self.db, &ty));
                    let Some(ty) = ty else {
                        return Err(self.untyped(*initializer));
                    };
                    let local = built.function.add_local(ty)?;
                    self.expr(&mut built, *initializer, local.into())?;
                    self.bindings.borrow_mut().insert(*binding, local);
                }
                // Elsewhere, a `comptime let` statement leaves nothing in the
                // runtime body: its value is memoized, and only later
                // compile-time code uses it.
                Stmt::ComptimeLet { .. } => {}
                Stmt::Expr { expr } => self.statement(&mut built, *expr)?,
            }
        }
        match body.tail() {
            // A tail known per call is checked against the return type
            // (decision 0029-parameter-dependent-paths, §5).
            Some(tail) if self.is_per_call(tail) => {
                let value = self.operand(&mut built, tail)?;
                self.check(
                    &mut built,
                    (CheckSite::Tail(tail), self.span(tail)),
                    value,
                    (return_type, LocalId::RETURN_PLACE.into()),
                )?;
                built.finish(Terminator {
                    kind: TerminatorKind::Return,
                    span: self.span(tail),
                })?;
                Ok(built.function)
            }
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
            .and_then(|ty| self.table.lower_type(self.db, &ty));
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

    /// Builds the statements of the unsafe block `block` into `body`, in
    /// place (decision 0017-first-output-slice, §5).
    fn unsafe_statements(&self, body: &mut Body, block: &Block) -> Result<(), BuildFailure> {
        for &statement in block.statements() {
            match self.db.program_now().stmt(statement) {
                Some(Stmt::Expr { expr }) => self.statement(body, *expr)?,
                // The parser rejects bindings in unsafe blocks.
                Some(Stmt::ComptimeLet { .. }) => {
                    return Err(artifact(statement).into());
                }
                None => return Err(missing_node(statement).into()),
            }
        }
        Ok(())
    }

    /// Builds the statements of the unsafe blocks around the callee `callee`
    /// of a call, outermost first, and returns the expression whose value
    /// the call calls ([`called_expr`](crate::typeck::called_expr)): a call of an unsafe block evaluates
    /// the block and calls its value (decision 0032-operator-syntax,
    /// Grammar; decision 0017-first-output-slice, §5, amended by #510). The
    /// value itself, a function, is not evaluated, since its type names it.
    fn called(&self, body: &mut Body, callee: ExprId) -> Result<ExprId, BuildFailure> {
        let ast = self.db.program_now();
        let mut expr = ast.ungrouped(callee);
        while let Some(Expr::Unsafe { body: block }) = ast.expr(expr) {
            let block = ast.block(*block).ok_or_else(|| missing_node(*block))?;
            let Some(tail) = block.tail() else {
                break;
            };
            self.unsafe_statements(body, block)?;
            expr = ast.ungrouped(tail);
        }
        Ok(expr)
    }

    /// Builds the call `expr`, whose callee and arguments are `call`, into
    /// `destination`: a call of a function or an intrinsic, the memoized
    /// factory `Memoize(F)` as a constant, or a call of a memoized factory
    /// as the memo intrinsic.
    fn call(
        &self,
        body: &mut Body,
        expr: ExprId,
        (callee, args): (ExprId, &ArgumentList),
        destination: Place,
    ) -> Result<(), BuildFailure> {
        if args.is_malformed() {
            return Err(artifact(expr).into());
        }
        let callee = self.called(body, callee)?;
        // `Memoize(F)` is the memoized factory itself; its argument
        // is not evaluated (decision 0022-factories-and-identity,
        // §8).
        if intrinsic_callee(self.db, callee) == Some(Intrinsic::Memoize) {
            let factory = memoize::memoized_factory(self.db, args).ok_or_else(|| artifact(expr))?;
            let factory = self.table.func_id(factory)?;
            body.assign(destination, Constant::Memoized(factory), self.span(expr));
            return Ok(());
        }
        // A registration in a module-level block: the handler is a constant
        // function, whose argument is not evaluated (decision
        // 0026-initialization-hooks-and-edit-ownership, §3); its signature
        // is checked when the hook runs.
        if intrinsic_callee(self.db, callee) == Some(Intrinsic::OnClassComplete) {
            let handler =
                crate::hooks::registered_handler(self.db, expr).ok_or_else(|| artifact(expr))?;
            let handler = self.table.func_id(handler)?;
            let target = body.next_block()?;
            body.finish(Terminator {
                kind: TerminatorKind::Intrinsic {
                    intrinsic: Intrinsic::OnClassComplete,
                    args: vec![Constant::Function(handler).into()],
                    destination,
                    target,
                },
                span: self.span(expr),
            })?;
            return Ok(());
        }
        // A dependent path call is looked up each time it runs (decision
        // 0029-parameter-dependent-paths, §8).
        if let Some((left, name)) = crate::path::dependent_callee(self.db, callee) {
            return self.path_call(body, expr, (left, name, args), destination);
        }
        // A call of a memoized factory is a call of the memo
        // intrinsic with the factory as its first operand; the
        // callee, whose value is the factory, is not evaluated.
        let memoized = match self.db.type_of_now(callee) {
            Some(Type::Memoized(factory)) => Some(self.table.func_id(factory)?),
            _ => None,
        };
        // The callee of a function call is resolved before the
        // arguments are built, so that a call of a function whose
        // signature has errors is reported as such.
        let callee = if let Some(factory) = memoized {
            Callee::Memoized(factory)
        } else if let Some(intrinsic) = intrinsic_callee(self.db, callee) {
            Callee::Intrinsic(intrinsic)
        } else {
            let function = self.callee(callee)?;
            if self.table.is_erroneous(self.db, function) {
                return Err(BuildFailure::CalleeSignatureErrors);
            }
            Callee::Function(function)
        };
        // The parameter types against which arguments known per call are
        // checked (decision 0029-parameter-dependent-paths, §5).
        let params: Vec<backseat_ir::Type> = match callee {
            Callee::Intrinsic(intrinsic) => intrinsic.params().to_vec(),
            Callee::Function(function) | Callee::Memoized(function) => self
                .table
                .signature(self.db, function)
                .map(|signature| signature.params().to_vec())
                .unwrap_or_default(),
        };
        let args = args
            .iter()
            .enumerate()
            .map(|(index, &arg)| {
                if !self.is_per_call(arg) {
                    return self.operand(body, arg);
                }
                let value = self.operand(body, arg)?;
                let expected = *params.get(index).ok_or_else(|| artifact(arg))?;
                let local = body.function.add_local(expected)?;
                self.check(
                    body,
                    (CheckSite::Argument(arg), self.span(arg)),
                    value,
                    (expected, local.into()),
                )?;
                Ok(Operand::Copy(local.into()))
            })
            .collect::<Result<Vec<Operand>, BuildFailure>>()?;
        let target = body.next_block()?;
        let kind = match callee {
            Callee::Intrinsic(intrinsic) => TerminatorKind::Intrinsic {
                intrinsic,
                args,
                destination,
                target,
            },
            Callee::Memoized(factory) => TerminatorKind::Intrinsic {
                intrinsic: Intrinsic::Memoize,
                args: std::iter::once(Constant::Function(factory).into())
                    .chain(args)
                    .collect(),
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
        Ok(())
    }

    /// Builds the dependent path call `expr` of `left::name(args)` into
    /// `destination`, which has the type known per call (decision
    /// 0029-parameter-dependent-paths, §8): the left side, checked against
    /// `Type` if it is known per call itself (a chain), the arguments, and
    /// the path call terminator.
    fn path_call(
        &self,
        body: &mut Body,
        expr: ExprId,
        (left, name, args): (TypeExprId, &backseat_ast::Ident, &ArgumentList),
        destination: Place,
    ) -> Result<(), BuildFailure> {
        let left_value = match self.db.program_now().type_expr(left) {
            Some(TypeExpr::Name(_)) => {
                let definition = self
                    .db
                    .resolve_type_name(left)
                    .and_then(|(_, definition)| definition)
                    .ok_or_else(|| artifact(left))?;
                self.definition_value(&definition, Context::CompileTime)?
                    .ok_or_else(|| artifact(left))?
            }
            Some(TypeExpr::Expr(left_expr)) => self.operand(body, *left_expr)?,
            Some(TypeExpr::Error) | None => return Err(artifact(left).into()),
        };
        let left_value =
            if crate::path::left_static_type(self.db, left).is_some_and(|ty| ty.is_per_call()) {
                let local = body.function.add_local(backseat_ir::Type::Type)?;
                self.check(
                    body,
                    (CheckSite::Left(left), node_span(self.db, left.into())),
                    left_value,
                    (backseat_ir::Type::Type, local.into()),
                )?;
                Operand::Copy(local.into())
            } else {
                left_value
            };
        let args = args
            .iter()
            .map(|&arg| self.operand(body, arg))
            .collect::<Result<Vec<Operand>, BuildFailure>>()?;
        let target = body.next_block()?;
        body.finish(Terminator {
            kind: TerminatorKind::PathCall {
                left: left_value,
                name: name.text().to_owned(),
                name_span: name.provenance().span(),
                args,
                destination,
                target,
            },
            span: self.span(expr),
        })?;
        Ok(())
    }

    /// Whether the expression `expr` is known per call (decision
    /// 0029-parameter-dependent-paths, §4).
    fn is_per_call(&self, expr: ExprId) -> bool {
        self.db.type_of_now(expr).is_some_and(|ty| ty.is_per_call())
    }

    /// Appends the check of the value known per call `value` at the check
    /// point of `site` (with the span `span`) against `expected`, which
    /// stores it in `destination` (decision 0029-parameter-dependent-paths,
    /// §8).
    fn check(
        &self,
        body: &mut Body,
        (site, span): (CheckSite, Option<Span>),
        value: Operand,
        (expected, destination): (backseat_ir::Type, Place),
    ) -> Result<(), BuildFailure> {
        let check = self
            .db
            .check_points()
            .point(site)
            .ok_or(BirBuildError::TooManyCheckPoints)?;
        body.statements.push(Statement {
            kind: StatementKind::Check {
                check,
                place: destination,
                value,
                expected,
            },
            span,
        });
        Ok(())
    }

    /// Appends the evaluation of `expr` into `destination` to `body`.
    ///
    /// A literal, the token-sequence literal without splices included, is
    /// assigned in the current block. A call finishes the current block and
    /// continues in the next one; its arguments are evaluated first, from
    /// left to right ([`operand`](Self::operand)), and its callee is always
    /// a name. A token-sequence literal with splices does the same with the
    /// expressions of its splices and the splice terminator. A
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
            Expr::Call { callee, args } => self.call(body, expr, (*callee, args), destination)?,
            // An unsafe block has no representation in BIR: its statements
            // and tail are built in place, like those of a body (decision
            // 0017-first-output-slice, §5).
            Expr::Unsafe { body: block } => {
                let block = self
                    .db
                    .program_now()
                    .block(*block)
                    .ok_or_else(|| missing_node(*block))?;
                self.unsafe_statements(body, block)?;
                match block.tail() {
                    Some(tail) => self.expr(body, tail, destination)?,
                    // Without a tail, the value is `unit`.
                    None => body.assign(destination, Constant::Unit, self.span(expr)),
                }
            }
            // A literal with splices evaluates its splices from left to
            // right, then creates its sequence with the splice terminator
            // (decision 0021-reflection, §5).
            Expr::TokenSequence(tokens) if !tokens.splices().is_empty() => {
                let literal = self
                    .db
                    .splice_reference(expr)
                    .ok_or(BirBuildError::MissingSpliceReference { expr })?;
                let args = tokens
                    .splices()
                    .iter()
                    .map(|splice| {
                        let value = self.operand(body, splice.expr())?;
                        if !self.is_per_call(splice.expr()) {
                            return Ok(value);
                        }
                        // A value known per call must be spliceable
                        // (decision 0029-parameter-dependent-paths, §5).
                        let local = body.function.add_local(backseat_ir::Type::Spliceable)?;
                        self.check(
                            body,
                            (CheckSite::Splice(splice.expr()), splice.provenance().span()),
                            value,
                            (backseat_ir::Type::Spliceable, local.into()),
                        )?;
                        Ok(Operand::Copy(local.into()))
                    })
                    .collect::<Result<Vec<Operand>, BuildFailure>>()?;
                let target = body.next_block()?;
                body.finish(Terminator {
                    kind: TerminatorKind::Splice {
                        literal,
                        args,
                        destination,
                        target,
                    },
                    span: self.span(expr),
                })?;
            }
            Expr::Class(class) => self.class(body, (expr, *class), destination)?,
            // A group is its contents (decision 0032-operator-syntax, §11).
            Expr::Group { inner } => self.expr(body, *inner, destination)?,
            // An operator use is its expansion (decision 0034, §4).
            Expr::Operator { .. } => {
                let root = self.expansion(expr)?;
                self.expr(body, root, destination)?;
            }
            // In a compile-time-only function, `comptime e` is evaluated per
            // call: it is `e` (decision 0022-factories-and-identity, §1).
            Expr::Comptime { operand } if self.compile_time_only => {
                self.expr(body, *operand, destination)?;
            }
            Expr::IntLiteral(_)
            | Expr::Name(_)
            | Expr::Comptime { .. }
            | Expr::Unit
            | Expr::TokenSequence(_)
            | Expr::Path { .. }
            | Expr::Error => {
                let value = self.value(expr, node)?;
                body.assign(destination, value, self.span(expr));
            }
        }
        Ok(())
    }

    /// Appends the creation of a type by the anonymous class expression
    /// `expr` of the class `class` into `destination` to `body` (decision
    /// 0022-factories-and-identity, §3): the `begin` step into the local
    /// that `Self` denotes, a `member` step for each field and static
    /// function in member order with the evaluated types of its type
    /// positions, and the `end` step.
    fn class(
        &self,
        body: &mut Body,
        (expr, class): (ExprId, ClassId),
        destination: Place,
    ) -> Result<(), BuildFailure> {
        let ast = self.db.program_now();
        let node = ast.class(class).ok_or_else(|| missing_node(class))?;
        let literal = self
            .db
            .creations()
            .literal(class)
            .ok_or_else(|| artifact(expr))?;
        let span = self.span(expr);
        let this = body.function.add_local(backseat_ir::Type::Type)?;
        let step = |body: &mut Body, step, args, destination| -> Result<(), BuildFailure> {
            let target = body.next_block()?;
            body.finish(Terminator {
                kind: TerminatorKind::Class {
                    literal,
                    step,
                    args,
                    destination,
                    target,
                },
                span,
            })?;
            Ok(())
        };
        step(body, ClassStep::Begin, Vec::new(), this.into())?;
        self.self_types.borrow_mut().insert(class, this);
        let positions = member_type_positions(ast, class);
        for (index, &member) in node.members().iter().enumerate() {
            if let MemberId::ComptimeBlock(_) = member {
                return Err(artifact(expr).into());
            }
            let mut args = vec![Operand::Copy(this.into())];
            for &(_, type_expr) in positions.iter().filter(|(of, _)| *of == member) {
                let value = self.type_operand(body, type_expr)?;
                if !self.is_per_call_type_position(type_expr) {
                    args.push(value);
                    continue;
                }
                // A type position known per call must be a `Type`
                // (decision 0029-parameter-dependent-paths, §5).
                let local = body.function.add_local(backseat_ir::Type::Type)?;
                self.check(
                    body,
                    (
                        CheckSite::TypePosition(type_expr),
                        node_span(self.db, type_expr.into()),
                    ),
                    value,
                    (backseat_ir::Type::Type, local.into()),
                )?;
                args.push(Operand::Copy(local.into()));
            }
            let index = u32::try_from(index).map_err(|_| artifact(expr))?;
            step(body, ClassStep::Member(index), args, this.into())?;
        }
        self.self_types.borrow_mut().remove(&class);
        step(
            body,
            ClassStep::End,
            vec![Operand::Copy(this.into())],
            destination,
        )
    }

    /// Whether the member type position `type_expr` of an anonymous class
    /// is known per call: an expression known per call, or a name of a
    /// binding known per call.
    fn is_per_call_type_position(&self, type_expr: TypeExprId) -> bool {
        match self.db.program_now().type_expr(type_expr) {
            Some(TypeExpr::Expr(expr)) => self.is_per_call(*expr),
            Some(TypeExpr::Name(_)) => match self.db.resolve_type_name(type_expr) {
                Some((_, Some(Definition::Binding(binding)))) => self
                    .db
                    .body_scopes()
                    .initializer(binding)
                    .is_some_and(|initializer| self.is_per_call(initializer)),
                _ => false,
            },
            Some(TypeExpr::Error) | None => false,
        }
    }

    /// The operand of the member type position `type_expr` of an anonymous
    /// class: the value of the definition of a single name, or of the
    /// expression, appended to `body`.
    fn type_operand(
        &self,
        body: &mut Body,
        type_expr: TypeExprId,
    ) -> Result<Operand, BuildFailure> {
        match self.db.program_now().type_expr(type_expr) {
            Some(TypeExpr::Name(_)) => {
                let definition = self
                    .db
                    .resolve_type_name(type_expr)
                    .and_then(|(_, definition)| definition)
                    .ok_or_else(|| artifact(type_expr))?;
                let ast = self.db.program_now();
                // The context of the class expression whose member this is.
                let context = anonymous_self(ast, type_expr)
                    .and_then(|class| ast.parent(class))
                    .and_then(|parent| match parent {
                        NodeId::Expr(expr) => Some(self.context(expr)),
                        NodeId::Module(_)
                        | NodeId::Import(_)
                        | NodeId::Init(_)
                        | NodeId::Function(_)
                        | NodeId::ExternFunction(_)
                        | NodeId::ComptimeBlock(_)
                        | NodeId::Class(_)
                        | NodeId::Field(_)
                        | NodeId::Attribute(_)
                        | NodeId::ParamList(_)
                        | NodeId::Param(_)
                        | NodeId::TypeExpr(_)
                        | NodeId::Block(_)
                        | NodeId::Stmt(_)
                        | NodeId::Binding(_) => None,
                    })
                    .unwrap_or(Context::Runtime);
                self.definition_value(&definition, context)?
                    .ok_or_else(|| artifact(type_expr).into())
            }
            Some(TypeExpr::Expr(expr)) => self.operand(body, *expr),
            Some(TypeExpr::Error) | None => Err(artifact(type_expr).into()),
        }
    }

    /// The root of the expansion of the operator use `expr`; a use whose
    /// expansion failed has no value, like a failed evaluation (its cause
    /// is reported where it is, decision 0034, §5).
    fn expansion(&self, expr: ExprId) -> Result<ExprId, BuildFailure> {
        crate::expansion::expansion_root(self.db, expr).ok_or(BuildFailure::MissingValue)
    }

    /// The operand of the argument `expr` of a call or of a splice: the
    /// operand that an expression other than a call, an unsafe block or a
    /// literal with splices evaluates to ([`value`](Self::value)), or a copy
    /// of the fresh local of its type that such an expression is evaluated
    /// into, appended to `body`.
    fn operand(&self, body: &mut Body, expr: ExprId) -> Result<Operand, BuildFailure> {
        let node = self
            .db
            .program_now()
            .expr(expr)
            .ok_or_else(|| missing_node(expr))?;
        let evaluated = match node {
            // A group is its contents (decision 0032-operator-syntax, §11).
            Expr::Group { inner } => return self.operand(body, *inner),
            Expr::Operator { .. } => return self.operand(body, self.expansion(expr)?),
            Expr::Call { .. } | Expr::Unsafe { .. } | Expr::Class(_) => true,
            Expr::Comptime { .. } => self.compile_time_only,
            Expr::TokenSequence(tokens) => !tokens.splices().is_empty(),
            Expr::IntLiteral(_) | Expr::Name(_) | Expr::Unit | Expr::Path { .. } | Expr::Error => {
                false
            }
        };
        if evaluated {
            let ty = self
                .db
                .type_of_now(expr)
                .and_then(|ty| self.table.lower_type(self.db, &ty));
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
    /// is not a call, evaluates to: the constant value of a literal (a
    /// token-sequence literal without splices), the operand of a name
    /// ([`name_value`](Self::name_value)), or the memoized value of a
    /// transfer.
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
            // A module-qualified path that names a declaration is a name of
            // it (decision 0025-modules-imports-and-the-scheduler, §7).
            Expr::Path { .. } if is_name(self.db, expr) => self.name_value(expr),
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
            // Calls, unsafe blocks, class expressions, groups and operator
            // uses (through their expansions) are built by `expr` and
            // `operand`, which never ask for their value. A path that is not
            // called is not supported yet (`E0023`).
            Expr::Call { .. }
            | Expr::Unsafe { .. }
            | Expr::Path { .. }
            | Expr::Class(_)
            | Expr::Group { .. }
            | Expr::Operator { .. }
            | Expr::Error => Err(artifact(expr).into()),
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
        let definition = self
            .db
            .resolve_name_now(expr)
            .ok_or(BirBuildError::NameAsValue { expr })?;
        self.definition_value(&definition, self.context(expr))?
            .ok_or_else(|| BirBuildError::NameAsValue { expr }.into())
    }

    /// The operand of a name that denotes `definition` in the context
    /// `context` (see [`name_value`](Self::name_value)), or `None` for a
    /// name that is no value there. The `Self` of an anonymous class is the
    /// local of the type being created.
    fn definition_value(
        &self,
        definition: &Definition,
        context: Context,
    ) -> Result<Option<Operand>, BuildFailure> {
        Ok(Some(match *definition {
            Definition::Function(function) => {
                Constant::Function(self.table.func_id(function)?).into()
            }
            Definition::ExternFunction(function) => {
                Constant::Function(self.table.callable_id(Callable::Extern(function))?).into()
            }
            Definition::Param(param) => {
                let Some(local) = self
                    .params
                    .get(&param)
                    .filter(|_| context == Context::Runtime || self.compile_time_only)
                else {
                    return Ok(None);
                };
                Operand::Copy((*local).into())
            }
            Definition::Binding(binding) if self.compile_time_only => {
                match self.bindings.borrow().get(&binding) {
                    Some(&local) => Operand::Copy(local.into()),
                    None => return Ok(None),
                }
            }
            Definition::Binding(binding) => {
                if context != Context::CompileTime {
                    return Ok(None);
                }
                let site = self
                    .db
                    .binding_site(binding)
                    .ok_or_else(|| missing_node(binding))?;
                let value = self
                    .db
                    .memoized_value(site)
                    .ok_or(BuildFailure::MissingValue)?;
                Constant::from(value).into()
            }
            // A type name is a type value in every context (decision
            // 0020-classes-and-type-values, §6); its use at runtime is
            // reported by `E0048`, which is no error of the function.
            Definition::BuiltinType(_) | Definition::Class(_) => {
                let Some(handle) = definition.as_type().and_then(|ty| self.db.type_handle(&ty))
                else {
                    return Ok(None);
                };
                Constant::Type(handle).into()
            }
            // In the body of a static function of the class, `Self` is the
            // created type for which the body is built (decision
            // 0022-factories-and-identity, §6).
            Definition::AnonymousSelf(class) => match self.self_types.borrow().get(&class) {
                Some(&local) => Operand::Copy(local.into()),
                None => match self
                    .db
                    .current_instance()
                    .filter(|&handle| self.db.creations().class_of(handle) == Some(class))
                {
                    Some(handle) => Constant::Type(handle).into(),
                    None => return Ok(None),
                },
            },
            Definition::Intrinsic(_) | Definition::Group(_) => return Ok(None),
        }))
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
        // A group calls its contents (decision 0032-operator-syntax, §11).
        let expr = self.db.program_now().ungrouped(expr);
        match self.db.program_now().expr(expr) {
            Some(Expr::Name(_)) => self
                .db
                .resolve_name_now(expr)
                .and_then(|definition| definition.callable())
                .map_or(Err(BirBuildError::IndirectCallee { expr }), |function| {
                    self.table.callable_id(function)
                }),
            // A path names a static function (decision
            // 0020-classes-and-type-values, §8).
            Some(Expr::Path { .. }) => path_callable(self.db, expr).map_or_else(
                || Err(artifact(expr)),
                |function| self.table.callable_id_in(self.db, function),
            ),
            Some(Expr::Error) => Err(artifact(expr)),
            Some(
                Expr::Class(_)
                | Expr::Unsafe { .. }
                | Expr::IntLiteral(_)
                | Expr::Unit
                | Expr::TokenSequence(_)
                | Expr::Call { .. }
                | Expr::Comptime { .. }
                | Expr::Group { .. }
                | Expr::Operator { .. },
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
    /// The memo table of a factory (decision 0022-factories-and-identity,
    /// §8).
    Memoized(FuncId),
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

    #[test]
    fn units_are_validated_under_an_id_independent_of_the_number_of_functions() {
        for text in [
            "function main() ~> I32 { 0 }",
            "function a() ~> I32 { 0 }\nextern function b() ~> I32;\n\
             function c() ~> I32 { 0 }\nfunction main() ~> I32 { a() }",
        ] {
            let db = database(text);
            let table = ProgramTable::collect(&db).unwrap();
            assert_eq!(table.unit_id, UNIT_ID, "{text}");
            assert!(table.entry(UNIT_ID).is_none(), "{text}");
        }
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
        let (first, _) = db.program_now().all_functions().next().unwrap();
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
            ("function main() ~> I32 { read_env }", "read_env"),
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
