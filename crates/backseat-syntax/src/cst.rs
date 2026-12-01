//! Typed, read-only views of the nodes of the lossless CST.
//!
//! Each type wraps a [`SyntaxNode`] of one [`SyntaxKind`] and implements
//! Rowan's [`AstNode`] trait, so it can be obtained from an untyped node with
//! [`AstNode::cast`] and converted back with [`AstNode::syntax`]. The
//! accessors return `Option`s because the CST of erroneous input can lack any
//! part; see the [crate documentation](crate#structural-parser) for the
//! shape of the tree.

use std::fmt::Write as _;

use rowan::WalkEvent;
/// Rowan's trait for typed CST nodes, re-exported so that users of the
/// typed nodes need not depend on Rowan for [`AstNode::cast`] and
/// [`AstNode::syntax`].
pub use rowan::ast::AstNode;

use crate::SyntaxKind;
use crate::lexer::escape;
use crate::literal::{self, IntLiteralDigits};

/// The Rowan [`Language`](rowan::Language) of the Backseat CST: its kinds
/// are [`SyntaxKind`]s.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub enum BackseatLanguage {}

impl rowan::Language for BackseatLanguage {
    type Kind = SyntaxKind;

    /// Converts a raw kind back into a [`SyntaxKind`].
    ///
    /// Every raw kind in a Backseat CST comes from a [`SyntaxKind`], so the
    /// conversion always succeeds for such trees; a raw value without a
    /// kind (only possible for a tree built by other code) becomes
    /// [`SyntaxKind::ErrorNode`] instead of panicking.
    fn kind_from_raw(raw: rowan::SyntaxKind) -> SyntaxKind {
        SyntaxKind::from_raw(raw.0).unwrap_or(SyntaxKind::ErrorNode)
    }

    fn kind_to_raw(kind: SyntaxKind) -> rowan::SyntaxKind {
        rowan::SyntaxKind(kind.into())
    }
}

/// A node of the Backseat CST.
pub type SyntaxNode = rowan::SyntaxNode<BackseatLanguage>;
/// A token (leaf) of the Backseat CST.
pub type SyntaxToken = rowan::SyntaxToken<BackseatLanguage>;
/// A node or a token of the Backseat CST.
pub type SyntaxElement = rowan::SyntaxElement<BackseatLanguage>;

/// Declares a typed wrapper around a [`SyntaxNode`] of one kind.
macro_rules! typed_node {
    ($(#[$attribute:meta])* $name:ident) => {
        $(#[$attribute])*
        #[derive(Clone, PartialEq, Eq, Hash, Debug)]
        pub struct $name {
            /// The wrapped node, whose kind is the one of this type.
            pub(crate) syntax: SyntaxNode,
        }

        impl AstNode for $name {
            type Language = BackseatLanguage;

            fn can_cast(kind: SyntaxKind) -> bool {
                kind == SyntaxKind::$name
            }

            fn cast(syntax: SyntaxNode) -> Option<Self> {
                Self::can_cast(syntax.kind()).then_some(Self { syntax })
            }

            fn syntax(&self) -> &SyntaxNode {
                &self.syntax
            }
        }
    };
}

typed_node!(
    /// The root node ([`SyntaxKind::SourceFile`]): the function declarations
    /// of a file, the trivia between and around them and the skipped tokens
    /// between them.
    SourceFile
);

typed_node!(
    /// A function declaration ([`SyntaxKind::Function`]):
    /// `function name() ~> Type { … }`.
    Function
);

typed_node!(
    /// The parameter list ([`SyntaxKind::ParameterList`]) of a function,
    /// which must be empty in Milestone 1: `(` `)`.
    ParameterList
);

typed_node!(
    /// The return type ([`SyntaxKind::ReturnType`]) of a function: `~>`
    /// followed by a type name.
    ReturnType
);

typed_node!(
    /// A type expression ([`SyntaxKind::TypeName`]), which is a single
    /// identifier in Milestone 1.
    TypeName
);

typed_node!(
    /// The body of a function ([`SyntaxKind::Block`]): `{`, the unresolved
    /// token group and `}`.
    Block
);

typed_node!(
    /// The contents of a body ([`SyntaxKind::TokenGroup`]): every token,
    /// including trivia, between the `{` and the matching `}` or the end of
    /// the file.
    ///
    /// In the structural CST, these are unresolved tokens; in the
    /// full CST, they are at most one expression (the tail expression),
    /// trivia and an error node for tokens after the expression.
    TokenGroup
);

typed_node!(
    /// An integer literal expression ([`SyntaxKind::Literal`]), valid or
    /// malformed.
    Literal
);

typed_node!(
    /// A name used as an expression ([`SyntaxKind::NameRef`]).
    NameRef
);

typed_node!(
    /// A call ([`SyntaxKind::Call`]): the callee expression followed by an
    /// argument list, e.g. `answer()`.
    Call
);

typed_node!(
    /// The argument list of a call ([`SyntaxKind::ArgumentList`]): `(`, the
    /// arguments separated by `,` with an optional trailing `,`, and `)`.
    ///
    /// Tokens skipped during error recovery are in error nodes between the
    /// arguments.
    ArgumentList
);

/// An expression: a literal, a name or a call.
///
/// Error nodes are not expressions: where the expression stage finds no
/// valid expression, the tree has an [`SyntaxKind::ErrorNode`] or nothing.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub enum Expr {
    /// An integer literal.
    Literal(Literal),
    /// A name.
    NameRef(NameRef),
    /// A call.
    Call(Call),
}

impl AstNode for Expr {
    type Language = BackseatLanguage;

    fn can_cast(kind: SyntaxKind) -> bool {
        matches!(
            kind,
            SyntaxKind::Literal | SyntaxKind::NameRef | SyntaxKind::Call
        )
    }

    fn cast(syntax: SyntaxNode) -> Option<Self> {
        let kind = syntax.kind();
        if kind == SyntaxKind::Literal {
            Some(Self::Literal(Literal { syntax }))
        } else if kind == SyntaxKind::NameRef {
            Some(Self::NameRef(NameRef { syntax }))
        } else if kind == SyntaxKind::Call {
            Some(Self::Call(Call { syntax }))
        } else {
            None
        }
    }

    fn syntax(&self) -> &SyntaxNode {
        match self {
            Self::Literal(literal) => &literal.syntax,
            Self::NameRef(name) => &name.syntax,
            Self::Call(call) => &call.syntax,
        }
    }
}

impl SourceFile {
    /// The function declarations, in source order.
    pub fn functions(&self) -> impl Iterator<Item = Function> + use<> {
        self.syntax.children().filter_map(Function::cast)
    }
}

impl Function {
    /// The `function` keyword.
    #[must_use]
    pub fn function_kw(&self) -> Option<SyntaxToken> {
        child_token(&self.syntax, SyntaxKind::FunctionKw)
    }

    /// The name of the function, an identifier token.
    #[must_use]
    pub fn name(&self) -> Option<SyntaxToken> {
        child_token(&self.syntax, SyntaxKind::Ident)
    }

    /// The parameter list.
    #[must_use]
    pub fn parameter_list(&self) -> Option<ParameterList> {
        child_node(&self.syntax)
    }

    /// The return type.
    #[must_use]
    pub fn return_type(&self) -> Option<ReturnType> {
        child_node(&self.syntax)
    }

    /// The body.
    #[must_use]
    pub fn body(&self) -> Option<Block> {
        child_node(&self.syntax)
    }
}

impl ParameterList {
    /// The opening `(`.
    #[must_use]
    pub fn l_paren(&self) -> Option<SyntaxToken> {
        child_token(&self.syntax, SyntaxKind::LParen)
    }

    /// The closing `)`.
    #[must_use]
    pub fn r_paren(&self) -> Option<SyntaxToken> {
        child_token(&self.syntax, SyntaxKind::RParen)
    }
}

impl ReturnType {
    /// The `~>` that introduces the return type.
    #[must_use]
    pub fn arrow(&self) -> Option<SyntaxToken> {
        child_token(&self.syntax, SyntaxKind::Arrow)
    }

    /// The type.
    #[must_use]
    pub fn type_name(&self) -> Option<TypeName> {
        child_node(&self.syntax)
    }
}

impl TypeName {
    /// The identifier that names the type.
    #[must_use]
    pub fn ident(&self) -> Option<SyntaxToken> {
        child_token(&self.syntax, SyntaxKind::Ident)
    }
}

impl Block {
    /// The opening `{`.
    #[must_use]
    pub fn l_brace(&self) -> Option<SyntaxToken> {
        child_token(&self.syntax, SyntaxKind::LBrace)
    }

    /// The unresolved token group between the braces. The parser always
    /// creates it, possibly empty.
    #[must_use]
    pub fn token_group(&self) -> Option<TokenGroup> {
        child_node(&self.syntax)
    }

    /// The closing `}`, which is missing if the file ends before it.
    #[must_use]
    pub fn r_brace(&self) -> Option<SyntaxToken> {
        child_token(&self.syntax, SyntaxKind::RBrace)
    }

    /// The tail expression of the body, which is missing in an empty body,
    /// in the structural CST and if the body does not start with a valid
    /// expression.
    #[must_use]
    pub fn tail_expression(&self) -> Option<Expr> {
        self.token_group()?.expression()
    }
}

impl TokenGroup {
    /// The tokens of the group in source order, including trivia and the
    /// tokens inside expression and error nodes.
    pub fn tokens(&self) -> impl Iterator<Item = SyntaxToken> + use<> {
        self.syntax
            .descendants_with_tokens()
            .filter_map(rowan::NodeOrToken::into_token)
    }

    /// The expression of the group (the tail expression of the body); see
    /// [`Block::tail_expression`].
    #[must_use]
    pub fn expression(&self) -> Option<Expr> {
        child_node(&self.syntax)
    }
}

impl Literal {
    /// The integer literal token.
    #[must_use]
    pub fn int_literal(&self) -> Option<SyntaxToken> {
        child_token(&self.syntax, SyntaxKind::IntLiteral)
    }

    /// The radix and the digits of the literal, without base prefix and
    /// digit separators, or `None` if the literal is malformed (the lexer
    /// reported it) or the token is missing.
    #[must_use]
    pub fn digits(&self) -> Option<IntLiteralDigits> {
        literal::digits(self.int_literal()?.text())
    }
}

impl NameRef {
    /// The identifier token.
    #[must_use]
    pub fn ident(&self) -> Option<SyntaxToken> {
        child_token(&self.syntax, SyntaxKind::Ident)
    }
}

impl Call {
    /// The callee, the expression before the argument list. For `f()()`, the
    /// callee of the outer call is the call `f()`.
    #[must_use]
    pub fn callee(&self) -> Option<Expr> {
        child_node(&self.syntax)
    }

    /// The argument list.
    #[must_use]
    pub fn argument_list(&self) -> Option<ArgumentList> {
        child_node(&self.syntax)
    }
}

impl ArgumentList {
    /// The opening `(`.
    #[must_use]
    pub fn l_paren(&self) -> Option<SyntaxToken> {
        child_token(&self.syntax, SyntaxKind::LParen)
    }

    /// The arguments, in source order.
    pub fn arguments(&self) -> impl Iterator<Item = Expr> + use<> {
        self.syntax.children().filter_map(Expr::cast)
    }

    /// The closing `)`, which is missing if the body ends before it.
    #[must_use]
    pub fn r_paren(&self) -> Option<SyntaxToken> {
        child_token(&self.syntax, SyntaxKind::RParen)
    }
}

/// The first child token of `node` that has the kind `kind`.
fn child_token(node: &SyntaxNode, kind: SyntaxKind) -> Option<SyntaxToken> {
    node.children_with_tokens()
        .filter_map(rowan::NodeOrToken::into_token)
        .find(|token| token.kind() == kind)
}

/// The first child node of `node` that is an `N`.
fn child_node<N: AstNode<Language = BackseatLanguage>>(node: &SyntaxNode) -> Option<N> {
    node.children().find_map(N::cast)
}

/// A deterministic, human-readable dump of the tree rooted at `node`: one
/// line per node and token in preorder, indented by two spaces per level.
///
/// A node line has the form `Kind@start..end`, a token line the form
/// `Kind@start..end "text"`, with byte offsets and the text escaped as in the
/// [token dump](crate::Lexed::dump).
pub(crate) fn dump(node: &SyntaxNode) -> String {
    let mut dump = String::new();
    let mut depth = 0_usize;
    for event in node.preorder_with_tokens() {
        match event {
            WalkEvent::Enter(element) => {
                let range = element.text_range();
                let _ = write!(
                    dump,
                    "{:indent$}{}@{}..{}",
                    "",
                    element.kind().name(),
                    u32::from(range.start()),
                    u32::from(range.end()),
                    indent = depth * 2
                );
                match element {
                    rowan::NodeOrToken::Node(_) => depth += 1,
                    rowan::NodeOrToken::Token(token) => {
                        let _ = write!(dump, " \"{}\"", escape(token.text()));
                    }
                }
                dump.push('\n');
            }
            WalkEvent::Leave(element) => {
                if element.as_node().is_some() {
                    depth = depth.saturating_sub(1);
                }
            }
        }
    }
    dump
}
