//! Node data of the Milestone 1 AST.
//!
//! Nodes refer to their children by typed ID. The data types are plain
//! values: a node becomes part of an [`Ast`](crate::Ast) when it is
//! allocated there, and is changed afterwards only through methods of the
//! store.

use crate::id::{BlockId, ExprId, ParamListId, TypeExprId};
use crate::int_value::IntValue;
use crate::provenance::Provenance;

/// An identifier that declares a name, with its own provenance.
///
/// Declared names need their own location because diagnostics point at
/// them (for example a duplicate function definition), while the node that
/// declares them covers more text. Names that refer to declarations are
/// expressions or type expressions instead, whose provenance is the
/// location of the name.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct Ident {
    /// The text of the name.
    text: String,
    /// Where the name comes from.
    provenance: Provenance,
}

impl Ident {
    /// Creates an identifier with the given text and provenance.
    #[must_use]
    pub fn new(text: impl Into<String>, provenance: Provenance) -> Self {
        Self {
            text: text.into(),
            provenance,
        }
    }

    /// The text of the name.
    #[must_use]
    pub fn text(&self) -> &str {
        &self.text
    }

    /// Where the name comes from.
    #[must_use]
    pub const fn provenance(&self) -> &Provenance {
        &self.provenance
    }
}

/// A function declaration: `function name() ~> Type { body }`.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct Function {
    /// The declared name, or `None` if it is missing in erroneous source.
    name: Option<Ident>,
    /// The parameter list.
    params: ParamListId,
    /// The declared return type.
    return_type: TypeExprId,
    /// The function body.
    body: BlockId,
}

impl Function {
    /// Creates a function declaration from its parts.
    ///
    /// A missing name (`None`) keeps a declaration from erroneous source
    /// representable; semantic analysis does not declare such a function.
    #[must_use]
    pub const fn new(
        name: Option<Ident>,
        params: ParamListId,
        return_type: TypeExprId,
        body: BlockId,
    ) -> Self {
        Self {
            name,
            params,
            return_type,
            body,
        }
    }

    /// The declared name, or `None` if it is missing.
    #[must_use]
    pub const fn name(&self) -> Option<&Ident> {
        self.name.as_ref()
    }

    /// Replaces the name; used by [`Ast::set_function_name`](crate::Ast::set_function_name).
    pub(crate) fn set_name(&mut self, name: Option<Ident>) {
        self.name = name;
    }

    /// The parameter list.
    #[must_use]
    pub const fn params(&self) -> ParamListId {
        self.params
    }

    /// The declared return type.
    #[must_use]
    pub const fn return_type(&self) -> TypeExprId {
        self.return_type
    }

    /// The function body.
    #[must_use]
    pub const fn body(&self) -> BlockId {
        self.body
    }
}

/// The parameter list of a function declaration.
///
/// Milestone 1 functions have no parameters (decision
/// 0005-milestone-1-grammar, §8), so a parameter list has no contents yet.
/// It is a node of its own so that it has an identity and a provenance (the
/// parentheses) and can gain parameters without changing [`Function`].
#[derive(Clone, Default, PartialEq, Eq, Hash, Debug)]
#[non_exhaustive]
pub struct ParamList {}

impl ParamList {
    /// Creates an empty parameter list.
    #[must_use]
    pub const fn new() -> Self {
        Self {}
    }
}

/// A type expression.
///
/// In Milestone 1 a type expression is a single name (provisional, decision
/// 0005-milestone-1-grammar, §8). What the name denotes is derived semantic
/// information and not stored in the AST.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub enum TypeExpr {
    /// A type name such as `I32`.
    Name(String),
    /// A type expression that could not be lowered from erroneous source,
    /// for example a missing return type. Semantic analysis reports no
    /// further diagnostics for it.
    Error,
}

/// A block: `{ tail }`.
///
/// Milestone 1 blocks contain no statements, only an optional tail
/// expression, which is the value of the block.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct Block {
    /// The tail expression, or `None` for an empty block.
    tail: Option<ExprId>,
}

impl Block {
    /// Creates a block with the given tail expression.
    #[must_use]
    pub const fn new(tail: Option<ExprId>) -> Self {
        Self { tail }
    }

    /// The tail expression, or `None` if the block is empty.
    #[must_use]
    pub const fn tail(&self) -> Option<ExprId> {
        self.tail
    }
}

/// An expression.
///
/// Names are stored as written; what they refer to is derived semantic
/// information and not stored in the AST.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub enum Expr {
    /// An integer literal with its value, which is not range-checked.
    IntLiteral(IntValue),
    /// A name that refers to a declaration, such as a bare function name.
    Name(String),
    /// A call `callee(arguments)`.
    Call {
        /// The called expression.
        callee: ExprId,
        /// The argument list with the arguments in source order.
        args: ArgumentList,
    },
    /// An expression that could not be lowered from erroneous source, for
    /// example a malformed integer literal. It has no value, and semantic
    /// analysis reports no further diagnostics for it.
    Error,
}

/// The argument list of a call: `(arguments)`.
///
/// It holds the arguments in source order and its own provenance (from `(`
/// to `)`), because diagnostics point at the argument list as a whole (for
/// example a wrong argument count), while the call covers more text. Like
/// the name of a function ([`Ident`]), it is not a node of its own.
///
/// An argument list is **malformed** if its comma-separated structure is
/// erroneous, so that the number of arguments may differ from the number
/// the user intended: an argument that is not exactly one expression
/// (`f(1 2)`, `f(1 + 2, 3)`) or an empty argument (`f(,)`, `f(1,,2)`). A
/// trailing comma (`f(1,)`) is valid. Semantic analysis does not check the
/// argument count of a malformed argument list.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct ArgumentList {
    /// The arguments in source order.
    args: Vec<ExprId>,
    /// Where the argument list comes from.
    provenance: Provenance,
    /// Whether the comma-separated structure is erroneous.
    malformed: bool,
}

impl ArgumentList {
    /// Creates a well-formed argument list with the given arguments and
    /// provenance.
    #[must_use]
    pub const fn new(args: Vec<ExprId>, provenance: Provenance) -> Self {
        Self {
            args,
            provenance,
            malformed: false,
        }
    }

    /// Creates a [malformed](ArgumentList#malformed) argument list with the
    /// arguments that could be lowered and the provenance.
    #[must_use]
    pub const fn malformed(args: Vec<ExprId>, provenance: Provenance) -> Self {
        Self {
            args,
            provenance,
            malformed: true,
        }
    }

    /// The arguments in source order.
    #[must_use]
    pub fn as_slice(&self) -> &[ExprId] {
        &self.args
    }

    /// An iterator over the arguments in source order.
    pub fn iter(&self) -> std::slice::Iter<'_, ExprId> {
        self.args.iter()
    }

    /// The number of arguments.
    #[must_use]
    pub const fn len(&self) -> usize {
        self.args.len()
    }

    /// Whether the argument list has no arguments.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.args.is_empty()
    }

    /// Where the argument list comes from: for a lowered call, the text
    /// from `(` to `)`.
    #[must_use]
    pub const fn provenance(&self) -> &Provenance {
        &self.provenance
    }

    /// Whether the argument list is [malformed](ArgumentList#malformed).
    #[must_use]
    pub const fn is_malformed(&self) -> bool {
        self.malformed
    }
}

impl<'a> IntoIterator for &'a ArgumentList {
    type Item = &'a ExprId;
    type IntoIter = std::slice::Iter<'a, ExprId>;

    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}
