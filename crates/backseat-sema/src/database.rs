//! The semantic database: input, revision, memoized derived results and the
//! query interface.

use std::ops::Range;
use std::sync::OnceLock;

use backseat_ast::{Ast, Expr, ExprId, FunctionId, TypeExpr, TypeExprId};
use backseat_base::Span;
use backseat_diagnostics::Diagnostic;

use crate::builtins;
use crate::entry_point;
use crate::resolve;
use crate::scope::FileScope;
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
}

impl Definition {
    /// Whether the name denotes a type, which cannot be used as a value.
    ///
    /// In Milestone 1, only the types of the built-in scope are types;
    /// declarations of types will be added here.
    #[must_use]
    pub const fn is_type(&self) -> bool {
        match self {
            Self::BuiltinType(_) => true,
            Self::Function(_) => false,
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
    /// The types of the expressions in function bodies.
    expr_types: OnceLock<ExprTypes>,
    /// The diagnostics of entry-point validation.
    entry_point_diagnostics: OnceLock<Vec<Diagnostic>>,
    /// The semantic diagnostics of the file.
    diagnostics: OnceLock<Vec<Diagnostic>>,
}

/// The semantic database of one source file.
///
/// It owns the input, the file's source text and its [`Ast`], together
/// with its [`Revision`], and answers semantic queries about it. See the
/// [crate documentation](crate) for the design and an example.
#[derive(Debug)]
pub struct Database {
    /// The source text of the file, which diagnostic messages quote.
    text: String,
    /// The AST of the file, lowered from `text`.
    ast: Ast,
    /// The revision of the input.
    revision: Revision,
    /// Results derived from the input in the current revision.
    derived: Derived,
}

impl Database {
    /// Creates a database whose input is the file with the source text
    /// `text` and the AST `ast` lowered from it.
    ///
    /// The spans of the AST's provenance must refer to `text`; diagnostic
    /// messages quote the text they cover.
    #[must_use]
    pub fn new(text: impl Into<String>, ast: Ast) -> Self {
        Self {
            text: text.into(),
            ast,
            revision: Revision::INITIAL,
            derived: Derived::default(),
        }
    }

    /// Replaces the input with the source text `text` and the AST `ast`
    /// lowered from it.
    ///
    /// The revision is incremented and all derived results are discarded
    /// (conservative invalidation), so subsequent queries answer for the
    /// new input.
    pub fn set_input(&mut self, text: impl Into<String>, ast: Ast) {
        self.text = text.into();
        self.ast = ast;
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
    /// Returns `None` if the name is not declared.
    #[must_use]
    pub fn lookup(&self, name: &str) -> Option<Definition> {
        self.scope()
            .function(name)
            .map(Definition::Function)
            .or_else(|| builtins::lookup(name).map(Definition::BuiltinType))
    }

    /// Resolves a name expression ([`Expr::Name`]) to the value it denotes.
    ///
    /// Returns `None` if the name is not declared or denotes a type, which is
    /// not a value (both reported by [`diagnostics`](Self::diagnostics)), and
    /// also if `expr` is not a name expression or does not exist in the
    /// input. Type checking gives a name without a value the error type, so
    /// it causes no follow-up diagnostics.
    #[must_use]
    pub fn resolve_name(&self, expr: ExprId) -> Option<Definition> {
        match self.ast.expr(expr)? {
            Expr::Name(name) => self.lookup(name).filter(|definition| !definition.is_type()),
            Expr::IntLiteral(_) | Expr::Call { .. } | Expr::Error => None,
        }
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
            Some((_, Some(Definition::Function(_)) | None)) | None => Type::Error,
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
    /// not part of a function body of the input.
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

    /// All semantic diagnostics of the file, in a deterministic order.
    ///
    /// The diagnostics of name resolution, type checking and
    /// [entry-point validation](Self::entry_point_diagnostics) are sorted by
    /// the start of their primary label, which for a lowered file is source
    /// order. The sort is stable: diagnostics whose primary labels start at
    /// the same position keep the order in which they are found (per
    /// function its name, return type and body, then the entry point), and
    /// diagnostics without a primary label come last. See the
    /// [crate documentation](crate#diagnostics) for the reported problems.
    #[must_use]
    pub fn diagnostics(&self) -> &[Diagnostic] {
        self.derived.diagnostics.get_or_init(|| {
            let mut diagnostics = Vec::new();
            for (id, function) in self.ast.functions() {
                resolve::check_declaration(self, id, function, &mut diagnostics);
                typeck::check_body(self, function, &mut diagnostics);
            }
            diagnostics.extend_from_slice(self.entry_point_diagnostics());
            diagnostics.sort_by_key(|diagnostic| {
                diagnostic.primary_label().map_or((true, None), |label| {
                    (false, Some(label.span().range().start()))
                })
            });
            diagnostics
        })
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

    /// The types of the expressions in function bodies (memoized).
    fn expr_types(&self) -> &ExprTypes {
        self.derived.expr_types.get_or_init(|| typeck::infer(self))
    }

    /// The functions that the file declares (memoized).
    fn scope(&self) -> &FileScope {
        self.derived
            .scope
            .get_or_init(|| FileScope::build(&self.ast))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn revisions_increase() {
        assert!(Revision::INITIAL < Revision::INITIAL.next());
        assert_eq!(Revision(u64::MAX).next(), Revision(u64::MAX));
    }
}
