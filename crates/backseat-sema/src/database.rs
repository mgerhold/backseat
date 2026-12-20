//! The semantic database: input, revision, memoized derived results and the
//! query interface.

use std::collections::HashSet;
use std::ops::Range;
use std::rc::Rc;
use std::sync::OnceLock;

use backseat_ast::{Ast, BindingId, ExprId, FunctionId, TypeExpr, TypeExprId};
use backseat_base::{LineIndex, Span};
use backseat_diagnostics::{Diagnostic, DiagnosticCode, Diagnostics, Severity};
use backseat_interpreter::{ExecutionPolicy, TokenSequenceHandle, Value};
use backseat_ir::{FuncId, Function, Program};

use crate::bir::{self, BirBuildError, CheckedBir, CheckedFunctionBir, Signatures};
use crate::builtins;
use crate::entry_point;
use crate::evaluation::{
    self, Canceled, EvaluationFailure, EvaluationSite, EvaluationState, InterpretError, Sites,
};
use crate::resolve::{self, node_span};
use crate::runtime;
use crate::scope::{BodyScopes, FileScope};
use crate::tokens::TokenSequences;
use crate::ty::Type;
use crate::typeck::{self, ExprTypes};

/// A revision of the database's input.
///
/// Every change of the input produces a new, greater revision. Derived
/// results are valid only for the revision they were computed in.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub struct Revision(u64);

impl Revision {
    /// The revision of a newly created database.
    const INITIAL: Self = Self(0);

    /// The revision after this one.
    ///
    /// Saturates instead of overflowing; 2⁶⁴ input changes are not
    /// reachable in practice.
    const fn next(self) -> Self {
        Self(self.0.saturating_add(1))
    }
}

/// What a name denotes.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub enum Definition {
    /// A function declared in the file.
    Function(FunctionId),
    /// A type from the provisional built-in scope (see the
    /// [crate documentation](crate#built-in-scope)).
    BuiltinType(Type),
    /// A compile-time-only binding introduced by a `comptime let` of the
    /// same body (decision 0009-compile-time-expressions, §6).
    Binding(BindingId),
}

impl Definition {
    /// Whether the name denotes a type, which cannot be used as a value.
    ///
    /// Only the types of the built-in scope are types; declarations of
    /// types will be added here.
    #[must_use]
    pub const fn is_type(&self) -> bool {
        match self {
            Self::BuiltinType(_) => true,
            Self::Function(_) | Self::Binding(_) => false,
        }
    }
}

/// The signature of a function declaration.
///
/// Milestone 1 functions have no parameters, so the signature consists of
/// the return type only.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct FunctionSignature {
    /// The declared return type; [`Type::Error`] if it is erroneous.
    return_type: Type,
}

impl FunctionSignature {
    /// The declared return type; [`Type::Error`] if the return type is
    /// missing, unknown or not a type.
    #[must_use]
    pub const fn return_type(&self) -> &Type {
        &self.return_type
    }
}

/// Derived results memoized for the current revision.
///
/// Each result is computed on first use; replacing the input replaces this
/// whole value, which discards all of them.
#[derive(Default, Debug)]
struct Derived {
    /// The functions the file declares.
    scope: OnceLock<FileScope>,
    /// The name resolution of the function bodies.
    body_scopes: OnceLock<BodyScopes>,
    /// The types of the expressions in function bodies.
    expr_types: OnceLock<ExprTypes>,
    /// The diagnostics of entry-point validation.
    entry_point_diagnostics: OnceLock<Vec<Diagnostic>>,
    /// The diagnostics of name resolution, type checking and entry-point
    /// validation, which don't depend on compile-time evaluation.
    check_diagnostics: OnceLock<Vec<Diagnostic>>,
    /// The diagnostics of compile-time-only operations reachable at runtime
    /// (`E0048`), which are not errors of the function containing them.
    runtime_diagnostics: OnceLock<Vec<Diagnostic>>,
    /// The handles of the token-sequence literals.
    token_sequences: OnceLock<TokenSequences>,
    /// The semantic diagnostics of the file, those of compile-time
    /// evaluation included.
    semantic_diagnostics: OnceLock<Vec<Diagnostic>>,
    /// The syntax and semantic diagnostics of the file.
    diagnostics: OnceLock<Vec<Diagnostic>>,
    /// The functions with errors of their own (see
    /// [`Database::function_bir`]).
    functions_with_errors: OnceLock<HashSet<FunctionId>>,
    /// The functions with syntax errors of their own.
    functions_with_syntax_errors: OnceLock<HashSet<FunctionId>>,
    /// The evaluation sites of the function bodies.
    sites: OnceLock<Sites>,
    /// The memoized evaluations, their diagnostics and the operations in
    /// progress.
    evaluation: EvaluationState,
    /// The line index of the source text, or `None` if the text is too
    /// large to index.
    line_index: OnceLock<Option<LineIndex>>,
    /// The BIR signatures of the functions.
    bir_signatures: OnceLock<Result<Signatures, BirBuildError>>,
    /// The BIR program of the file, or `None` if the file has errors.
    bir: OnceLock<Option<Result<Program, BirBuildError>>>,
}

/// The semantic database of one source file.
///
/// It owns the input, the file's source text, its [`Ast`] and its syntax
/// diagnostics and the [`ExecutionPolicy`] of compile-time evaluations,
/// together with its [`Revision`], and answers semantic queries about it.
/// See the [crate documentation](crate) for the design and an example.
#[derive(Debug)]
pub struct Database {
    /// The source text of the file, which diagnostic messages quote.
    text: String,
    /// The AST of the file, lowered from `text`.
    ast: Ast,
    /// The lexical and syntax diagnostics of parsing `text`.
    syntax_diagnostics: Diagnostics,
    /// The execution policy of compile-time evaluations.
    policy: ExecutionPolicy,
    /// The revision of the input.
    revision: Revision,
    /// Results derived from the input in the current revision.
    derived: Derived,
}

impl Database {
    /// Creates a database whose input is the file with the source text
    /// `text`, the AST `ast` lowered from it and the diagnostics
    /// `syntax_diagnostics` of parsing it: the lexical, structural and
    /// expression diagnostics, as returned by
    /// `backseat_syntax::Parse::diagnostics`.
    ///
    /// The spans of the AST's provenance must refer to `text`; diagnostic
    /// messages quote the text they cover. The syntax diagnostics must be
    /// those of the parse that `ast` was lowered from: the database reports
    /// them in [`diagnostics`](Self::diagnostics) and relies on them for the
    /// error-recovery artifacts of the AST (error nodes, functions without
    /// a name), which semantic analysis does not report again.
    ///
    /// Compile-time evaluations use the default
    /// [`ExecutionPolicy`]; [`set_execution_policy`](Self::set_execution_policy)
    /// replaces it.
    #[must_use]
    pub fn new(text: impl Into<String>, ast: Ast, syntax_diagnostics: Diagnostics) -> Self {
        Self {
            text: text.into(),
            ast,
            syntax_diagnostics,
            policy: ExecutionPolicy::default(),
            revision: Revision::INITIAL,
            derived: Derived::default(),
        }
    }

    /// Replaces the input with the source text `text`, the AST `ast`
    /// lowered from it and the diagnostics `syntax_diagnostics` of parsing
    /// it (see [`new`](Self::new)).
    ///
    /// The revision is incremented and all derived results are discarded
    /// (conservative invalidation), so subsequent queries answer for the
    /// new input.
    pub fn set_input(
        &mut self,
        text: impl Into<String>,
        ast: Ast,
        syntax_diagnostics: Diagnostics,
    ) {
        self.text = text.into();
        self.ast = ast;
        self.syntax_diagnostics = syntax_diagnostics;
        self.revision = self.revision.next();
        self.derived = Derived::default();
    }

    /// Replaces the execution policy of compile-time evaluations (decision
    /// record 0011-execution-policy, §2).
    ///
    /// The policy is an input of the database: the revision is incremented
    /// and all derived results are discarded, like with
    /// [`set_input`](Self::set_input), because the results of evaluations
    /// and their diagnostics depend on the budgets. Every evaluation, a
    /// nested one included, starts with the full budgets of the policy.
    pub fn set_execution_policy(&mut self, policy: ExecutionPolicy) {
        self.policy = policy;
        self.revision = self.revision.next();
        self.derived = Derived::default();
    }

    /// The input: the execution policy of compile-time evaluations.
    #[must_use]
    pub const fn execution_policy(&self) -> &ExecutionPolicy {
        &self.policy
    }

    /// The revision of the current input.
    #[must_use]
    pub const fn revision(&self) -> Revision {
        self.revision
    }

    /// The input: the AST of the file.
    #[must_use]
    pub const fn ast(&self) -> &Ast {
        &self.ast
    }

    /// The input: the lexical and syntax diagnostics of the file, as given.
    #[must_use]
    pub const fn syntax_diagnostics(&self) -> &Diagnostics {
        &self.syntax_diagnostics
    }

    /// The input: the source text of the file.
    #[must_use]
    pub fn source_text(&self) -> &str {
        &self.text
    }

    /// The functions that the file declares, in source order.
    ///
    /// Only the first declaration of each name is included: later
    /// declarations with the same name are duplicates (reported by
    /// [`diagnostics`](Self::diagnostics)) and are not found by name. A
    /// function without a name declares nothing.
    #[must_use]
    pub fn declared_functions(&self) -> &[FunctionId] {
        self.scope().declared()
    }

    /// Looks up `name` in the single namespace of the file: first among the
    /// declared functions, then in the provisional built-in scope (decision
    /// 0005-milestone-1-grammar, §5).
    ///
    /// Returns `None` if the name is not declared. The compile-time-only
    /// bindings of a body are not part of the file's namespace; a name in a
    /// body is resolved with [`resolve_name`](Self::resolve_name), which
    /// considers them first.
    #[must_use]
    pub fn lookup(&self, name: &str) -> Option<Definition> {
        self.scope()
            .function(name)
            .map(Definition::Function)
            .or_else(|| builtins::lookup(name).map(Definition::BuiltinType))
    }

    /// Resolves a name expression ([`Expr::Name`](backseat_ast::Expr::Name))
    /// of a function body to the value it denotes.
    ///
    /// The name is looked up first among the compile-time-only bindings in
    /// scope at the expression, the most recent first, then in the file's
    /// namespace ([`lookup`](Self::lookup)); see the
    /// [crate documentation](crate#name-resolution). A name that denotes a
    /// binding resolves to [`Definition::Binding`], also in a runtime
    /// context, where using it is an error (reported by
    /// [`diagnostics`](Self::diagnostics)) and type checking gives it the
    /// error type.
    ///
    /// Returns `None` if the name is not declared or denotes a type, which is
    /// not a value (both reported by [`diagnostics`](Self::diagnostics)), and
    /// also if `expr` is not a name expression of a function body of the
    /// input. Type checking gives a name without a value the error type, so
    /// it causes no follow-up diagnostics.
    #[must_use]
    pub fn resolve_name(&self, expr: ExprId) -> Option<Definition> {
        self.body_scopes()
            .name(expr)
            .filter(|definition| !definition.is_type())
            .cloned()
    }

    /// The type that a type expression denotes.
    ///
    /// Returns [`Type::Error`] if the type expression is an error node, if
    /// its name is not declared or names a function (both reported by
    /// [`diagnostics`](Self::diagnostics)), or if it does not exist in the
    /// input.
    #[must_use]
    pub fn resolve_type(&self, type_expr: TypeExprId) -> Type {
        match self.resolve_type_name(type_expr) {
            Some((_, Some(Definition::BuiltinType(ty)))) => ty,
            Some((_, Some(Definition::Function(_) | Definition::Binding(_)) | None)) | None => {
                Type::Error
            }
        }
    }

    /// The signature of a function declaration, or `None` if the function
    /// does not exist in the input.
    ///
    /// Functions without a name and duplicate declarations have a signature
    /// as well, so that their bodies can be checked.
    #[must_use]
    pub fn function_signature(&self, function: FunctionId) -> Option<FunctionSignature> {
        let function = self.ast.function(function)?;
        Some(FunctionSignature {
            return_type: self.resolve_type(function.return_type()),
        })
    }

    /// The function of the file with the BIR function ID `id` (decision
    /// record 0010-interpreter-and-host-interface, §4): `fnN` is the `N`-th
    /// function of the file, counting functions without a name and
    /// duplicates (see [`function_bir`](Self::function_bir)).
    ///
    /// The interpreter knows functions only by their BIR function ID, so
    /// this query names the functions of the frames of an
    /// [`EvaluationError`](crate::EvaluationError). It never evaluates.
    ///
    /// Returns `None` if the file has no function with this ID.
    #[must_use]
    pub fn function_of(&self, id: FuncId) -> Option<FunctionId> {
        self.bir_signatures().as_ref().ok()?.function(id)
    }

    /// The type of an expression in a function body.
    ///
    /// Returns [`Type::Error`] for an expression whose type cannot be
    /// determined because of a reported error (see the
    /// [crate documentation](crate#type-checking)), and `None` if `expr` is
    /// not part of a function body of the input. Every expression of a body
    /// has a type, including the initializers of its statements and the
    /// operands of its compile-time expressions.
    #[must_use]
    pub fn type_of(&self, expr: ExprId) -> Option<Type> {
        self.expr_types().get(&expr).cloned()
    }

    /// The token-sequence literal that `handle` refers to (decision
    /// 0016-token-sequences-and-inject, §2), or `None` if no literal of the
    /// input has the handle.
    ///
    /// Semantic analysis assigns one handle per literal of a function body
    /// and builds each literal as the BIR constant of its handle
    /// (`const tokens0`). The interpreter only passes handles around, so a
    /// [`Value::TokenSequence`] that an evaluation returns resolves here to
    /// the literal it came from. Handles are numbered in source order (the
    /// functions in declaration order) and stay the same within a
    /// revision. This query never evaluates.
    #[must_use]
    pub fn token_sequence(&self, handle: TokenSequenceHandle) -> Option<ExprId> {
        self.token_sequences().literal(handle)
    }

    /// The diagnostics of entry-point validation (decision
    /// 0006-entry-point-and-linking, §2): a missing `main` function or a
    /// `main` function with the wrong signature.
    ///
    /// Every Milestone 1 program is an executable, so
    /// [`diagnostics`](Self::diagnostics) includes these diagnostics.
    #[must_use]
    pub fn entry_point_diagnostics(&self) -> &[Diagnostic] {
        self.derived
            .entry_point_diagnostics
            .get_or_init(|| entry_point::diagnostics(self))
    }

    /// The semantic diagnostics of the file, in a deterministic order.
    ///
    /// The diagnostics of name resolution, type checking,
    /// [entry-point validation](Self::entry_point_diagnostics), the
    /// compile-time-only operations reachable at runtime (`E0048`) and
    /// compile-time evaluation are sorted by the start of their primary
    /// label, which for a lowered file is source order. The sort is stable:
    /// diagnostics whose primary labels start at the same position keep the
    /// order in which they are found (per function its name, return type and
    /// body, then the entry point, then the runtime uses, then the
    /// evaluations), and diagnostics without a primary label come last. See the
    /// [crate documentation](crate#diagnostics) for the reported problems.
    ///
    /// To report the failed evaluations, this query evaluates every
    /// evaluation site of the file: it requests the
    /// [checked BIR](Self::function_bir) of every function in declaration
    /// order (decision record 0010-interpreter-and-host-interface, §6).
    ///
    /// Tools report all diagnostics of a file with
    /// [`diagnostics`](Self::diagnostics), which includes these.
    ///
    /// # Errors
    ///
    /// Returns [`Canceled`] if an evaluation is canceled (see the
    /// [crate documentation](crate#cancellation)); nothing that depends on
    /// it is memoized.
    pub fn semantic_diagnostics(&self) -> Result<&[Diagnostic], Canceled> {
        if let Some(diagnostics) = self.derived.semantic_diagnostics.get() {
            return Ok(diagnostics);
        }
        let mut diagnostics = self.check_diagnostics().to_vec();
        diagnostics.extend_from_slice(self.runtime_diagnostics());
        for (id, _) in self.ast.functions() {
            self.function_bir(id)?;
        }
        diagnostics.extend(self.derived.evaluation.diagnostics());
        sort_by_position(&mut diagnostics);
        Ok(self
            .derived
            .semantic_diagnostics
            .get_or_init(|| diagnostics))
    }

    /// All diagnostics of the file: the [syntax diagnostics](Self::syntax_diagnostics)
    /// of the input and the [semantic diagnostics](Self::semantic_diagnostics),
    /// merged into one list.
    ///
    /// The list is sorted by the start of the primary label, which for a
    /// lowered file is source order. The sort is stable, with the syntax
    /// diagnostics before the semantic ones: at the same position, syntax
    /// diagnostics come first (in their given order), then semantic
    /// diagnostics (in the order of
    /// [`semantic_diagnostics`](Self::semantic_diagnostics)); diagnostics
    /// without a primary label come last.
    ///
    /// # Errors
    ///
    /// Returns [`Canceled`] if an evaluation is canceled (see
    /// [`semantic_diagnostics`](Self::semantic_diagnostics)).
    pub fn diagnostics(&self) -> Result<&[Diagnostic], Canceled> {
        if let Some(diagnostics) = self.derived.diagnostics.get() {
            return Ok(diagnostics);
        }
        let mut diagnostics = self.syntax_diagnostics.as_slice().to_vec();
        diagnostics.extend_from_slice(self.semantic_diagnostics()?);
        sort_by_position(&mut diagnostics);
        Ok(self.derived.diagnostics.get_or_init(|| diagnostics))
    }

    /// Whether the file has errors: a [diagnostic](Self::diagnostics) of
    /// severity [`Severity::Error`], syntax or semantic, a failed
    /// compile-time evaluation included.
    ///
    /// # Errors
    ///
    /// Returns [`Canceled`] if an evaluation is canceled (see
    /// [`semantic_diagnostics`](Self::semantic_diagnostics)).
    pub fn has_errors(&self) -> Result<bool, Canceled> {
        Ok(self
            .diagnostics()?
            .iter()
            .any(|diagnostic| diagnostic.severity() == Severity::Error))
    }

    /// The checked BIR of one function, or why there is none (decision
    /// record 0010-interpreter-and-host-interface, §6).
    ///
    /// Building the BIR first evaluates every evaluation site of the
    /// function's body in source order ([`comptime_value`](Self::comptime_value)).
    /// The result is [`CheckedFunctionBir::HasErrors`] if the function has
    /// errors of its own, calls a function whose signature has errors, or
    /// has an evaluation in its body that failed or was not performed.
    /// Errors in the bodies of called functions don't count, and neither do
    /// errors elsewhere in the file. A diagnostic of severity
    /// [`Severity::Error`], syntax or semantic, is the function's own if the
    /// range of its primary label lies within the function's span (both
    /// ends inclusive, so a label at the end of the function belongs to
    /// it), except the diagnostic for a missing `main` function (`E0001`),
    /// which belongs to no function. See the
    /// [crate documentation](crate#bir-construction).
    ///
    /// Otherwise the result is [`CheckedFunctionBir::Built`] with the
    /// function's BIR, which has passed
    /// [`Function::validate`](backseat_ir::Function::validate) against the
    /// signatures of the file's functions, or
    /// [`CheckedFunctionBir::InternalError`] if BIR construction or an
    /// evaluation finds a violated invariant
    /// ([`BirBuildError::Evaluation`] for an evaluation). The function is
    /// `fnN` if it is the `N`-th function of the file, including functions
    /// without a name and duplicates. Each transfer in the body is the
    /// constant of its value, and a `comptime let` leaves nothing.
    ///
    /// The result is memoized per revision: within a revision, every call
    /// returns the same shared function. A function that does not exist in
    /// the input is an [internal error](BirBuildError::MissingNode).
    ///
    /// # Errors
    ///
    /// Returns [`Canceled`] if an evaluation is canceled (see the
    /// [crate documentation](crate#cancellation)); neither the function's
    /// BIR nor anything that depends on the canceled evaluation is
    /// memoized.
    pub fn function_bir(&self, function: FunctionId) -> Result<CheckedFunctionBir, Canceled> {
        evaluation::function_bir(self, function)
    }

    /// The result of an evaluation site (decision record
    /// 0010-interpreter-and-host-interface, §5): the value of a transfer or
    /// of the initializer of a `comptime let`, computed at compile time by
    /// the interpreter, or why there is none ([`EvaluationFailure`]).
    ///
    /// Returns `None` if `site` is not an evaluation of the input: a
    /// `comptime` expression in a compile-time context (nested, reported by
    /// the parser), or an ID that is not a `comptime` expression or a
    /// `comptime let` statement of a body.
    ///
    /// The result is memoized per site and revision, and a site is evaluated
    /// at most once per revision, whichever query asks first. Evaluating a
    /// site first evaluates the earlier sites of the same body. See the
    /// [crate documentation](crate#compile-time-evaluation).
    ///
    /// # Errors
    ///
    /// Returns [`Canceled`] if the site is not memoized and its evaluation,
    /// an evaluation it depends on or one nested in it is canceled (see the
    /// [crate documentation](crate#cancellation)); the site's result is not
    /// memoized then.
    pub fn comptime_value(
        &self,
        site: EvaluationSite,
    ) -> Result<Option<Result<Value, EvaluationFailure>>, Canceled> {
        if self.sites().function(site).is_none() {
            return Ok(None);
        }
        evaluation::evaluate_site(self, site).map(Some)
    }

    /// The compile-time evaluation units of the file (decision record
    /// 0010-interpreter-and-host-interface, §5), for debugging and tests
    /// (`backseat dump bir --comptime`): every unit as it was built during
    /// analysis, in source order (the functions in declaration order, the
    /// sites of each body in source order). Each unit's own name
    /// ([`Function::name`]) is `comptime@L:C` (decision 0015 §8.3).
    ///
    /// To build the units, this query evaluates every evaluation site of
    /// the file, as [`semantic_diagnostics`](Self::semantic_diagnostics)
    /// does. A unit is memoized with the result of its site, so it is the
    /// unit of the evaluation whose result [`comptime_value`](Self::comptime_value)
    /// returns; an [abandoned](crate#cancellation) evaluation leaves no unit.
    /// A site has no unit if its unit was never built: the evaluation was
    /// not performed because of errors at the site, in its function's
    /// syntax or in the signatures it uses, or because it uses a binding
    /// without a value ([`EvaluationFailure::NotPerformed`]); building the
    /// unit found an internal error; or the site is on a cycle that is
    /// longer than the nesting limit (`E0044`). A file without errors has a
    /// unit for each site. A built unit is included whatever the result of
    /// its evaluation. The units are shared with the analysis and memoized
    /// per revision.
    ///
    /// # Errors
    ///
    /// Returns [`Canceled`] if an evaluation is canceled (see the
    /// [crate documentation](crate#cancellation)), like
    /// [`semantic_diagnostics`](Self::semantic_diagnostics).
    pub fn evaluation_units(&self) -> Result<Vec<Rc<Function>>, Canceled> {
        self.semantic_diagnostics()?;
        let state = self.evaluation_state();
        Ok(self
            .ast
            .functions()
            .flat_map(|(function, _)| self.sites().of(function))
            .filter_map(|&site| state.unit(site))
            .collect())
    }

    /// Runs the function `function` with the interpreter and returns its
    /// result (decision record 0010-interpreter-and-host-interface, §9), for
    /// differential tests that compare interpreted and native execution.
    ///
    /// The entry is the function's [checked BIR](Self::function_bir), which
    /// is built if it is not built yet. The run uses the same host and cycle
    /// detection as compile-time evaluation, and the database's
    /// [`ExecutionPolicy`] with the full budgets (decision record
    /// 0011-execution-policy, §1).
    ///
    /// The run is not part of the program's analysis: it adds nothing to
    /// [`diagnostics`](Self::diagnostics), and its result is not memoized.
    /// The BIR of the functions it builds and the evaluations this performs
    /// are the memoized results of [`function_bir`](Self::function_bir) and
    /// [`comptime_value`](Self::comptime_value), the same as if those
    /// queries had been asked first.
    ///
    /// # Errors
    ///
    /// Returns [`Canceled`] if building the BIR of the function or of a
    /// function it calls is canceled, or if the run is canceled (see the
    /// [crate documentation](crate#cancellation)).
    ///
    /// Otherwise the inner result is an [`InterpretError`]:
    ///
    /// - [`NotPerformed`](InterpretError::NotPerformed) if the function or a
    ///   function it calls has no BIR because of errors that
    ///   [`diagnostics`](Self::diagnostics) reports, a compile-time cycle
    ///   included;
    /// - [`Failed`](InterpretError::Failed) with the interpreter's error and
    ///   frame stack if the run exhausts the step budget or exceeds the
    ///   call-depth limit; the last frame of the stack is the entry, whose
    ///   function is `None`;
    /// - [`Internal`](InterpretError::Internal) for a violated invariant,
    ///   such as a function that does not exist in the input
    ///   ([`EvaluationInternalError::FunctionBuild`]) or an internal error of the
    ///   interpreter ([`EvaluationInternalError::FunctionInterpretation`]).
    ///
    /// [`EvaluationInternalError::FunctionBuild`]: crate::EvaluationInternalError::FunctionBuild
    /// [`EvaluationInternalError::FunctionInterpretation`]: crate::EvaluationInternalError::FunctionInterpretation
    pub fn interpret(
        &self,
        function: FunctionId,
    ) -> Result<Result<Value, InterpretError>, Canceled> {
        evaluation::interpret(self, function)
    }

    /// The checked BIR program of the file, assembled from the
    /// [checked BIR of its functions](Self::function_bir) (see
    /// [`CheckedBir`]).
    ///
    /// The result is [`CheckedBir::HasErrors`] if the file has any error,
    /// syntax or semantic ([`has_errors`](Self::has_errors)); the errors are
    /// reported by [`diagnostics`](Self::diagnostics). Otherwise it is
    /// [`CheckedBir::Built`] with the program, which has one function per
    /// function of the file, in declaration order and with the same names
    /// (see the [crate documentation](crate#bir-construction) for the
    /// mapping), and always passes [`Program::validate`]. If BIR
    /// construction finds a violated invariant, such as a problem that
    /// semantic analysis should have reported or BIR that does not pass the
    /// validator, the result is [`CheckedBir::InternalError`]: a compiler
    /// bug, not a problem of the program.
    ///
    /// Only the BIR of a file without errors is built, so every caller gets
    /// checked, executable BIR (architecture document §3.3). The result is
    /// memoized per revision.
    ///
    /// # Errors
    ///
    /// Returns [`Canceled`] if an evaluation is canceled while the file is
    /// checked (see [`has_errors`](Self::has_errors)); nothing that depends
    /// on it is memoized.
    pub fn bir(&self) -> Result<CheckedBir<'_>, Canceled> {
        let result = if let Some(result) = self.derived.bir.get() {
            result
        } else {
            let result = if self.has_errors()? {
                None
            } else {
                Some(bir::program(self)?)
            };
            self.derived.bir.get_or_init(|| result)
        };
        Ok(match result {
            Some(Ok(program)) => CheckedBir::Built(program),
            Some(Err(error)) => CheckedBir::InternalError(error.clone()),
            None => CheckedBir::HasErrors,
        })
    }

    /// Whether the function `function` has errors of its own: a syntax or
    /// semantic diagnostic of severity [`Severity::Error`] whose primary
    /// label lies within the function's span, except the diagnostic for a
    /// missing `main` function (see [`function_bir`](Self::function_bir)).
    ///
    /// Only the syntax diagnostics of the input and the
    /// [diagnostics of the checks](Self::check_diagnostics) are considered,
    /// never those of compile-time evaluation, which depend on the BIR of
    /// the functions (decision record 0010-interpreter-and-host-interface,
    /// §6).
    pub(crate) fn has_own_errors(&self, function: FunctionId) -> bool {
        self.derived
            .functions_with_errors
            .get_or_init(|| {
                self.collect_functions_with_errors(
                    self.syntax_diagnostics
                        .iter()
                        .chain(self.check_diagnostics()),
                )
            })
            .contains(&function)
    }

    /// Whether the function `function` has syntax errors of its own (see
    /// [`has_own_errors`](Self::has_own_errors)).
    pub(crate) fn has_own_syntax_errors(&self, function: FunctionId) -> bool {
        self.derived
            .functions_with_syntax_errors
            .get_or_init(|| self.collect_functions_with_errors(self.syntax_diagnostics.iter()))
            .contains(&function)
    }

    /// The diagnostics of name resolution, type checking and entry-point
    /// validation, sorted like
    /// [`semantic_diagnostics`](Self::semantic_diagnostics), which adds
    /// those of compile-time evaluation (memoized).
    pub(crate) fn check_diagnostics(&self) -> &[Diagnostic] {
        self.derived.check_diagnostics.get_or_init(|| {
            let mut diagnostics = Vec::new();
            for (id, function) in self.ast.functions() {
                resolve::check_declaration(self, id, function, &mut diagnostics);
                typeck::check_body(self, function, &mut diagnostics);
            }
            diagnostics.extend_from_slice(self.entry_point_diagnostics());
            sort_by_position(&mut diagnostics);
            diagnostics
        })
    }

    /// The diagnostics of the compile-time-only operations that are
    /// reachable at runtime (`E0048`, memoized). They are not errors of the
    /// function containing the operation, so they are not part of
    /// [`check_diagnostics`](Self::check_diagnostics).
    fn runtime_diagnostics(&self) -> &[Diagnostic] {
        self.derived.runtime_diagnostics.get_or_init(|| {
            let mut diagnostics = runtime::diagnostics(self);
            sort_by_position(&mut diagnostics);
            diagnostics
        })
    }

    /// The handle of the token-sequence literal `literal`, or `None` if it
    /// is not a literal of a function body.
    pub(crate) fn token_sequence_handle(&self, literal: ExprId) -> Option<TokenSequenceHandle> {
        self.token_sequences().handle(literal)
    }

    /// The handles of the token-sequence literals (memoized).
    fn token_sequences(&self) -> &TokenSequences {
        self.derived
            .token_sequences
            .get_or_init(|| TokenSequences::collect(self))
    }

    /// The evaluation sites of the function bodies (memoized).
    pub(crate) fn sites(&self) -> &Sites {
        self.derived.sites.get_or_init(|| Sites::collect(self))
    }

    /// The evaluation state of the current revision.
    pub(crate) const fn evaluation_state(&self) -> &EvaluationState {
        &self.derived.evaluation
    }

    /// The memoized value of `site`, if it was evaluated successfully;
    /// never evaluates.
    pub(crate) fn memoized_value(&self, site: EvaluationSite) -> Option<Value> {
        self.derived.evaluation.value(site)
    }

    /// The evaluation site of the `comptime let` that introduces `binding`.
    pub(crate) fn binding_site(&self, binding: BindingId) -> Option<EvaluationSite> {
        self.sites().binding(binding)
    }

    /// The line index of the source text (memoized), or `None` if the text
    /// is longer than `u32::MAX` bytes and thus has no line index.
    pub(crate) fn line_index(&self) -> Option<&LineIndex> {
        self.derived
            .line_index
            .get_or_init(|| LineIndex::new(&self.text).ok())
            .as_ref()
    }

    /// The BIR signatures of the functions of the file (memoized).
    pub(crate) fn bir_signatures(&self) -> &Result<Signatures, BirBuildError> {
        self.derived
            .bir_signatures
            .get_or_init(|| Signatures::collect(self))
    }

    /// The source text that `span` covers, or `None` if the span is not in
    /// the file of the AST's root or not within the source text on
    /// character boundaries.
    pub(crate) fn source_text_of(&self, span: Span) -> Option<&str> {
        let root_file = self.ast.root_provenance().span().map(Span::file);
        if root_file.is_some_and(|file| file != span.file()) {
            return None;
        }
        self.text.get(Range::<usize>::from(span.range()))
    }

    /// The type expression's name and what it denotes, or `None` if the type
    /// expression is an error node or does not exist in the input.
    pub(crate) fn resolve_type_name(
        &self,
        type_expr: TypeExprId,
    ) -> Option<(&str, Option<Definition>)> {
        match self.ast.type_expr(type_expr)? {
            TypeExpr::Name(name) => Some((name, self.lookup(name))),
            TypeExpr::Error => None,
        }
    }

    /// The functions with errors of their own among `diagnostics` (see
    /// [`has_own_errors`](Self::has_own_errors)).
    fn collect_functions_with_errors<'a>(
        &self,
        diagnostics: impl Iterator<Item = &'a Diagnostic>,
    ) -> HashSet<FunctionId> {
        let spans: Vec<(FunctionId, Span)> = self
            .ast
            .functions()
            .filter_map(|(id, _)| Some((id, node_span(self, id.into())?)))
            .collect();
        diagnostics
            .flat_map(|diagnostic| {
                spans
                    .iter()
                    .filter(|&&(_, span)| span_owns_error(span, diagnostic))
                    .map(|&(id, _)| id)
            })
            .collect()
    }

    /// The types of the expressions in function bodies (memoized).
    fn expr_types(&self) -> &ExprTypes {
        self.derived.expr_types.get_or_init(|| typeck::infer(self))
    }

    /// The name resolution of the function bodies (memoized).
    pub(crate) fn body_scopes(&self) -> &BodyScopes {
        self.derived
            .body_scopes
            .get_or_init(|| BodyScopes::build(self))
    }

    /// The functions that the file declares (memoized).
    fn scope(&self) -> &FileScope {
        self.derived
            .scope
            .get_or_init(|| FileScope::build(&self.ast))
    }
}

/// Whether the error `diagnostic` belongs to the source range `span`, of a
/// function or an evaluation site: its severity is [`Severity::Error`], it
/// is not the diagnostic for a missing `main` function (`E0001`), which
/// belongs to no function, and the range of its primary label lies within
/// `span`, both ends inclusive (see
/// [`Database::function_bir`]).
pub(crate) fn span_owns_error(span: Span, diagnostic: &Diagnostic) -> bool {
    diagnostic.severity() == Severity::Error
        && diagnostic.code().map(DiagnosticCode::as_str) != Some(entry_point::NO_MAIN)
        && diagnostic.primary_label().is_some_and(|label| {
            let label = label.span();
            label.file() == span.file() && span.range().contains_range(label.range())
        })
}

/// Sorts `diagnostics` stably by the start of their primary label;
/// diagnostics without a primary label come last.
fn sort_by_position(diagnostics: &mut [Diagnostic]) {
    diagnostics.sort_by_key(|diagnostic| {
        diagnostic.primary_label().map_or((true, None), |label| {
            (false, Some(label.span().range().start()))
        })
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn functions_with_errors_in_an_error_free_file_are_internal_errors() {
        use backseat_ast::lower;
        use backseat_base::SourceMap;

        let text = "function main() ~> I32 { 1 }";
        let mut sources = SourceMap::new();
        let file = sources.add("test.bs", text).unwrap();
        let parse = backseat_syntax::parse(file, text).unwrap();
        let db = Database::new(text, lower(&parse).unwrap(), parse.diagnostics().clone());
        let [main] = *db.declared_functions() else {
            panic!("expected one function");
        };
        // Only a compiler bug can make the memoized result inconsistent with
        // the diagnostics; simulate it.
        db.derived
            .evaluation
            .memoize_bir(main, CheckedFunctionBir::HasErrors);
        let error = BirBuildError::UnexpectedFunctionErrors { function: main };
        assert_eq!(
            error.to_string(),
            format!("{main} has errors, but the file has none")
        );
        assert_eq!(db.bir(), Ok(CheckedBir::InternalError(error)));
    }

    #[test]
    fn a_span_owns_the_errors_whose_primary_label_lies_within_it() {
        use backseat_base::{SourceMap, TextRange, TextSize};

        let mut sources = SourceMap::new();
        let file = sources.add("a.bs", "0123456789").unwrap();
        let other = sources.add("b.bs", "0123456789").unwrap();
        let span = |file, start, end| {
            Span::new(
                file,
                TextRange::new(TextSize::new(start), TextSize::new(end)),
            )
        };
        let owner = span(file, 2, 6);
        let error = |label| Diagnostic::error("error").with_primary_span(label);

        // Both ends are inclusive, so an empty label at the end belongs to it.
        assert!(span_owns_error(owner, &error(span(file, 2, 6))));
        assert!(span_owns_error(owner, &error(span(file, 6, 6))));
        assert!(!span_owns_error(owner, &error(span(file, 5, 7))));
        assert!(!span_owns_error(owner, &error(span(other, 3, 4))));
        assert!(!span_owns_error(owner, &Diagnostic::error("no label")));
        assert!(!span_owns_error(
            owner,
            &Diagnostic::warning("warning").with_primary_span(span(file, 3, 4))
        ));
        // A missing `main` belongs to no function.
        assert!(!span_owns_error(
            owner,
            &error(span(file, 6, 6)).with_code(entry_point::NO_MAIN)
        ));
    }

    #[test]
    fn revisions_increase() {
        assert!(Revision::INITIAL < Revision::INITIAL.next());
        assert_eq!(Revision(u64::MAX).next(), Revision(u64::MAX));
    }
}
