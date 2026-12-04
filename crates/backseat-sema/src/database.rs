//! The semantic database: input, revision, memoized derived results and the
//! query interface.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::sync::OnceLock;

use backseat_ast::{Ast, BindingId, ExprId, FunctionId, TypeExpr, TypeExprId};
use backseat_base::Span;
use backseat_diagnostics::{Diagnostic, DiagnosticCode, Diagnostics, Severity};
use backseat_ir::Program;

use crate::bir::{self, BirBuildError, CheckedBir, CheckedFunctionBir, Signatures};
use crate::builtins;
use crate::entry_point;
use crate::resolve::{self, node_span};
use crate::scope::{BodyScopes, FileScope};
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
    /// The semantic diagnostics of the file.
    semantic_diagnostics: OnceLock<Vec<Diagnostic>>,
    /// The syntax and semantic diagnostics of the file.
    diagnostics: OnceLock<Vec<Diagnostic>>,
    /// The functions with errors of their own (see
    /// [`Database::function_bir`]).
    functions_with_errors: OnceLock<HashSet<FunctionId>>,
    /// The BIR signatures of the functions.
    bir_signatures: OnceLock<Result<Signatures, BirBuildError>>,
    /// The checked BIR of each function requested so far.
    ///
    /// A function's BIR is built without holding a borrow, and inserted
    /// afterwards, so building may request the BIR of other functions.
    function_bir: RefCell<HashMap<FunctionId, CheckedFunctionBir>>,
    /// The BIR program of the file, or `None` if the file has errors.
    bir: OnceLock<Option<Result<Program, BirBuildError>>>,
}

/// The semantic database of one source file.
///
/// It owns the input, the file's source text, its [`Ast`] and its syntax
/// diagnostics, together with its [`Revision`], and answers semantic queries about it. See the
/// [crate documentation](crate) for the design and an example.
#[derive(Debug)]
pub struct Database {
    /// The source text of the file, which diagnostic messages quote.
    text: String,
    /// The AST of the file, lowered from `text`.
    ast: Ast,
    /// The lexical and syntax diagnostics of parsing `text`.
    syntax_diagnostics: Diagnostics,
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
    #[must_use]
    pub fn new(text: impl Into<String>, ast: Ast, syntax_diagnostics: Diagnostics) -> Self {
        Self {
            text: text.into(),
            ast,
            syntax_diagnostics,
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
    /// The diagnostics of name resolution, type checking and
    /// [entry-point validation](Self::entry_point_diagnostics) are sorted by
    /// the start of their primary label, which for a lowered file is source
    /// order. The sort is stable: diagnostics whose primary labels start at
    /// the same position keep the order in which they are found (per
    /// function its name, return type and body, then the entry point), and
    /// diagnostics without a primary label come last. See the
    /// [crate documentation](crate#diagnostics) for the reported problems.
    ///
    /// Tools report all diagnostics of a file with
    /// [`diagnostics`](Self::diagnostics), which includes these.
    #[must_use]
    pub fn semantic_diagnostics(&self) -> &[Diagnostic] {
        self.derived.semantic_diagnostics.get_or_init(|| {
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
    #[must_use]
    pub fn diagnostics(&self) -> &[Diagnostic] {
        self.derived.diagnostics.get_or_init(|| {
            let mut diagnostics = self.syntax_diagnostics.as_slice().to_vec();
            diagnostics.extend_from_slice(self.semantic_diagnostics());
            sort_by_position(&mut diagnostics);
            diagnostics
        })
    }

    /// Whether the file has errors: a [diagnostic](Self::diagnostics) of
    /// severity [`Severity::Error`], syntax or semantic.
    #[must_use]
    pub fn has_errors(&self) -> bool {
        self.diagnostics()
            .iter()
            .any(|diagnostic| diagnostic.severity() == Severity::Error)
    }

    /// The checked BIR of one function, or why there is none (decision
    /// record 0010-interpreter-and-host-interface, §6).
    ///
    /// The result is [`CheckedFunctionBir::HasErrors`] if the function has
    /// errors of its own or calls a function whose signature has errors.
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
    /// [`CheckedFunctionBir::InternalError`] if BIR construction finds a
    /// violated invariant. The function is `fnN` if it is the `N`-th
    /// function of the file, including functions without a name and
    /// duplicates.
    ///
    /// The result is memoized per revision: within a revision, every call
    /// returns the same shared function. A function that does not exist in
    /// the input is an [internal error](BirBuildError::MissingNode).
    #[must_use]
    pub fn function_bir(&self, function: FunctionId) -> CheckedFunctionBir {
        if let Some(result) = self.derived.function_bir.borrow().get(&function) {
            return result.clone();
        }
        // No borrow is held while building.
        let result = bir::function(self, function);
        self.derived
            .function_bir
            .borrow_mut()
            .entry(function)
            .or_insert(result)
            .clone()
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
    #[must_use]
    pub fn bir(&self) -> CheckedBir<'_> {
        let result = self
            .derived
            .bir
            .get_or_init(|| (!self.has_errors()).then(|| bir::program(self)));
        match result {
            Some(Ok(program)) => CheckedBir::Built(program),
            Some(Err(error)) => CheckedBir::InternalError(error.clone()),
            None => CheckedBir::HasErrors,
        }
    }

    /// Whether the function `function` has errors of its own: a syntax or
    /// semantic diagnostic of severity [`Severity::Error`] whose primary
    /// label lies within the function's span, except the diagnostic for a
    /// missing `main` function (see [`function_bir`](Self::function_bir)).
    ///
    /// Only the syntax diagnostics of the input and the
    /// [semantic diagnostics](Self::semantic_diagnostics) are considered,
    /// never all [`diagnostics`](Self::diagnostics) of the file, so that the
    /// diagnostics of the file may later depend on the BIR of its functions
    /// (decision record 0010-interpreter-and-host-interface, §6).
    pub(crate) fn has_own_errors(&self, function: FunctionId) -> bool {
        self.derived
            .functions_with_errors
            .get_or_init(|| self.collect_functions_with_errors())
            .contains(&function)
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

    /// The functions with errors of their own (see
    /// [`has_own_errors`](Self::has_own_errors)).
    fn collect_functions_with_errors(&self) -> HashSet<FunctionId> {
        let spans: Vec<(FunctionId, Span)> = self
            .ast
            .functions()
            .filter_map(|(id, _)| Some((id, node_span(self, id.into())?)))
            .collect();
        let mut functions = HashSet::new();
        let labels = self
            .syntax_diagnostics
            .iter()
            .chain(self.semantic_diagnostics())
            .filter(|diagnostic| diagnostic.severity() == Severity::Error)
            .filter(|diagnostic| {
                diagnostic.code().map(DiagnosticCode::as_str) != Some(entry_point::NO_MAIN)
            })
            .filter_map(Diagnostic::primary_label);
        for label in labels {
            let label = label.span();
            functions.extend(spans.iter().filter_map(|&(id, span)| {
                (span.file() == label.file() && span.range().contains_range(label.range()))
                    .then_some(id)
            }));
        }
        functions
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
            .function_bir
            .borrow_mut()
            .insert(main, CheckedFunctionBir::HasErrors);
        let error = BirBuildError::UnexpectedFunctionErrors { function: main };
        assert_eq!(
            error.to_string(),
            format!("internal error: {main} has errors, but the file has none")
        );
        assert_eq!(db.bir(), CheckedBir::InternalError(error));
    }

    #[test]
    fn revisions_increase() {
        assert!(Revision::INITIAL < Revision::INITIAL.next());
        assert_eq!(Revision(u64::MAX).next(), Revision(u64::MAX));
    }
}
