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
    /// The root node ([`SyntaxKind::SourceFile`]): the declarations of a file.
    ///
    /// The declarations are function declarations, extern declarations and
    /// compile-time blocks; the trivia between and around them and the
    /// skipped tokens between them belong to the root as well.
    SourceFile
);

typed_node!(
    /// A function declaration ([`SyntaxKind::Function`]):
    /// `function name(parameters) ~> Type { … }`.
    ///
    /// An `unsafe` before `function` is a syntax error (decision 0017, §4);
    /// the parser keeps it as the first token of the node.
    Function
);

typed_node!(
    /// An extern declaration ([`SyntaxKind::ExternDecl`], decision 0017,
    /// §3): `unsafe extern function name(parameters) ~> Type;`.
    ExternDecl
);

typed_node!(
    /// A compile-time block among the declarations
    /// ([`SyntaxKind::ComptimeBlock`], decision 0013, §1): `comptime { … }`.
    ComptimeBlock
);

typed_node!(
    /// The parameter list ([`SyntaxKind::ParameterList`]) of a function or
    /// an extern declaration: `(`, the parameters separated by `,` (with an
    /// optional trailing `,`), and `)`.
    ParameterList
);

typed_node!(
    /// A parameter ([`SyntaxKind::Parameter`], decision 0017, §2):
    /// `name: Type`.
    Parameter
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
    /// The body of a function, of a compile-time block or of an unsafe
    /// block ([`SyntaxKind::Block`]): `{`, the token group and `}`.
    Block
);

typed_node!(
    /// The contents of a body ([`SyntaxKind::TokenGroup`]): every token,
    /// including trivia, between the `{` and the matching `}` or the end of
    /// the file.
    ///
    /// In the structural CST, these are unresolved tokens; in the
    /// full CST, they are the statements, at most one expression (the tail
    /// expression) after them, trivia and an error node for tokens after
    /// them.
    TokenGroup
);

typed_node!(
    /// A compile-time-only binding ([`SyntaxKind::ComptimeLet`]), a
    /// statement: `comptime let name = initializer;`.
    ///
    /// Missing parts of a malformed statement are absent; see the
    /// [crate documentation](crate#expression-parser).
    ComptimeLet
);

typed_node!(
    /// An expression statement ([`SyntaxKind::ExprStmt`]): an expression
    /// followed by `;`, e.g. `emit();` (decision 0013, §2–§3).
    ExprStmt
);

typed_node!(
    /// An integer literal expression ([`SyntaxKind::Literal`]), valid or
    /// malformed.
    Literal
);

typed_node!(
    /// The unit literal ([`SyntaxKind::UnitLiteral`]): `unit` (decision 0013,
    /// §4).
    UnitLiteral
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

typed_node!(
    /// A compile-time expression ([`SyntaxKind::ComptimeExpr`]): `comptime`
    /// followed by its operand, the whole expression to its right, e.g.
    /// `comptime answer()`.
    ComptimeExpr
);

typed_node!(
    /// An unsafe block ([`SyntaxKind::UnsafeBlock`], decision 0017, §5):
    /// `unsafe { … }`, an expression whose body holds statements and an
    /// optional tail expression.
    UnsafeBlock
);

typed_node!(
    /// A token-sequence literal ([`SyntaxKind::TokenSequence`], decision
    /// 0016, §1): `` `{ ``, the unparsed tokens including trivia, and the
    /// matching `` }` ``, e.g. `` `{ function answer() ~> I32 { 42 } }` ``.
    ///
    /// The contents are tokens of this node; nested literals among them are
    /// tokens too.
    TokenSequence
);

/// A statement of a body: a [`comptime let`](ComptimeLet) or an
/// [expression statement](ExprStmt).
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub enum Stmt {
    /// A compile-time-only binding.
    ComptimeLet(ComptimeLet),
    /// An expression statement.
    Expr(ExprStmt),
}

impl AstNode for Stmt {
    type Language = BackseatLanguage;

    fn can_cast(kind: SyntaxKind) -> bool {
        matches!(kind, SyntaxKind::ComptimeLet | SyntaxKind::ExprStmt)
    }

    fn cast(syntax: SyntaxNode) -> Option<Self> {
        let kind = syntax.kind();
        if kind == SyntaxKind::ComptimeLet {
            Some(Self::ComptimeLet(ComptimeLet { syntax }))
        } else if kind == SyntaxKind::ExprStmt {
            Some(Self::Expr(ExprStmt { syntax }))
        } else {
            None
        }
    }

    fn syntax(&self) -> &SyntaxNode {
        match self {
            Self::ComptimeLet(statement) => &statement.syntax,
            Self::Expr(statement) => &statement.syntax,
        }
    }
}

/// An expression: a literal, a name, a call, a compile-time expression,
/// an unsafe block, the unit literal or a token-sequence literal.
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
    /// A compile-time expression.
    Comptime(ComptimeExpr),
    /// An unsafe block.
    Unsafe(UnsafeBlock),
    /// The unit literal.
    Unit(UnitLiteral),
    /// A token-sequence literal.
    TokenSequence(TokenSequence),
}

impl AstNode for Expr {
    type Language = BackseatLanguage;

    fn can_cast(kind: SyntaxKind) -> bool {
        matches!(
            kind,
            SyntaxKind::Literal
                | SyntaxKind::NameRef
                | SyntaxKind::Call
                | SyntaxKind::ComptimeExpr
                | SyntaxKind::UnsafeBlock
                | SyntaxKind::UnitLiteral
                | SyntaxKind::TokenSequence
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
        } else if kind == SyntaxKind::ComptimeExpr {
            Some(Self::Comptime(ComptimeExpr { syntax }))
        } else if kind == SyntaxKind::UnsafeBlock {
            Some(Self::Unsafe(UnsafeBlock { syntax }))
        } else if kind == SyntaxKind::UnitLiteral {
            Some(Self::Unit(UnitLiteral { syntax }))
        } else if kind == SyntaxKind::TokenSequence {
            Some(Self::TokenSequence(TokenSequence { syntax }))
        } else {
            None
        }
    }

    fn syntax(&self) -> &SyntaxNode {
        match self {
            Self::Literal(literal) => &literal.syntax,
            Self::NameRef(name) => &name.syntax,
            Self::Call(call) => &call.syntax,
            Self::Comptime(comptime) => &comptime.syntax,
            Self::Unsafe(block) => &block.syntax,
            Self::Unit(unit) => &unit.syntax,
            Self::TokenSequence(tokens) => &tokens.syntax,
        }
    }
}

impl SourceFile {
    /// The function declarations, in source order.
    pub fn functions(&self) -> impl Iterator<Item = Function> + use<> {
        self.syntax.children().filter_map(Function::cast)
    }

    /// The compile-time blocks among the declarations, in source order.
    pub fn comptime_blocks(&self) -> impl Iterator<Item = ComptimeBlock> + use<> {
        self.syntax.children().filter_map(ComptimeBlock::cast)
    }

    /// The extern declarations, in source order.
    pub fn extern_decls(&self) -> impl Iterator<Item = ExternDecl> + use<> {
        self.syntax.children().filter_map(ExternDecl::cast)
    }
}

impl ExternDecl {
    /// The `unsafe` keyword, which is missing if the declaration lacks it
    /// (a syntax error).
    #[must_use]
    pub fn unsafe_kw(&self) -> Option<SyntaxToken> {
        child_token(&self.syntax, SyntaxKind::UnsafeKw)
    }

    /// The `extern` keyword.
    #[must_use]
    pub fn extern_kw(&self) -> Option<SyntaxToken> {
        child_token(&self.syntax, SyntaxKind::ExternKw)
    }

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

    /// The `;` that ends the declaration.
    #[must_use]
    pub fn semicolon(&self) -> Option<SyntaxToken> {
        child_token(&self.syntax, SyntaxKind::Semicolon)
    }
}

impl ComptimeBlock {
    /// The `comptime` keyword.
    #[must_use]
    pub fn comptime_kw(&self) -> Option<SyntaxToken> {
        child_token(&self.syntax, SyntaxKind::ComptimeKw)
    }

    /// The body: `{`, the statements and the optional tail expression, and
    /// `}`. The parser always creates it.
    #[must_use]
    pub fn body(&self) -> Option<Block> {
        child_node(&self.syntax)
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

    /// The parameters, in source order. Erroneous parameters that the
    /// parser skipped are error nodes, not parameters.
    pub fn parameters(&self) -> impl Iterator<Item = Parameter> + use<> {
        self.syntax.children().filter_map(Parameter::cast)
    }
}

impl Parameter {
    /// The name of the parameter, an identifier token.
    #[must_use]
    pub fn name(&self) -> Option<SyntaxToken> {
        child_token(&self.syntax, SyntaxKind::Ident)
    }

    /// The `:` between the name and the type, a [`SyntaxKind::Punct`]
    /// token with the text `:`.
    #[must_use]
    pub fn colon(&self) -> Option<SyntaxToken> {
        self.syntax
            .children_with_tokens()
            .filter_map(rowan::NodeOrToken::into_token)
            .find(|token| token.kind() == SyntaxKind::Punct && token.text() == ":")
    }

    /// The type of the parameter.
    #[must_use]
    pub fn type_name(&self) -> Option<TypeName> {
        child_node(&self.syntax)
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

    /// The closing `}`, which is missing if the file ends before it or if a
    /// `` }` `` without an open token-sequence literal closes the body (a
    /// syntax error).
    #[must_use]
    pub fn r_brace(&self) -> Option<SyntaxToken> {
        child_token(&self.syntax, SyntaxKind::RBrace)
    }

    /// The statements of the body, in source order; none in the structural
    /// CST.
    pub fn statements(&self) -> impl Iterator<Item = Stmt> + use<> {
        self.token_group()
            .into_iter()
            .flat_map(|group| group.statements())
    }

    /// The tail expression of the body, which is missing in an empty body,
    /// in a body of only statements, in the structural CST and if the body
    /// does not continue with a valid expression after its statements.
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

    /// The statements of the group, in source order; see
    /// [`Block::statements`].
    pub fn statements(&self) -> impl Iterator<Item = Stmt> + use<> {
        self.syntax.children().filter_map(Stmt::cast)
    }

    /// The expression of the group (the tail expression of the body); see
    /// [`Block::tail_expression`].
    #[must_use]
    pub fn expression(&self) -> Option<Expr> {
        child_node(&self.syntax)
    }
}

impl ComptimeLet {
    /// The `comptime` keyword.
    #[must_use]
    pub fn comptime_kw(&self) -> Option<SyntaxToken> {
        child_token(&self.syntax, SyntaxKind::ComptimeKw)
    }

    /// The `let` keyword.
    #[must_use]
    pub fn let_kw(&self) -> Option<SyntaxToken> {
        child_token(&self.syntax, SyntaxKind::LetKw)
    }

    /// The name of the binding, an identifier token.
    #[must_use]
    pub fn name(&self) -> Option<SyntaxToken> {
        child_token(&self.syntax, SyntaxKind::Ident)
    }

    /// The `=` between the name and the initializer, a
    /// [`SyntaxKind::Punct`] token with the text `=`.
    #[must_use]
    pub fn eq(&self) -> Option<SyntaxToken> {
        self.syntax
            .children_with_tokens()
            .filter_map(rowan::NodeOrToken::into_token)
            .find(|token| token.kind() == SyntaxKind::Punct && token.text() == "=")
    }

    /// The initializer, the expression after `=`.
    #[must_use]
    pub fn initializer(&self) -> Option<Expr> {
        child_node(&self.syntax)
    }

    /// The `;` that terminates the statement.
    #[must_use]
    pub fn semicolon(&self) -> Option<SyntaxToken> {
        child_token(&self.syntax, SyntaxKind::Semicolon)
    }
}

impl ExprStmt {
    /// The expression.
    #[must_use]
    pub fn expression(&self) -> Option<Expr> {
        child_node(&self.syntax)
    }

    /// The `;` that terminates the statement.
    #[must_use]
    pub fn semicolon(&self) -> Option<SyntaxToken> {
        child_token(&self.syntax, SyntaxKind::Semicolon)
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

impl UnitLiteral {
    /// The `unit` keyword.
    #[must_use]
    pub fn unit_kw(&self) -> Option<SyntaxToken> {
        child_token(&self.syntax, SyntaxKind::UnitKw)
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

impl ComptimeExpr {
    /// The `comptime` keyword.
    #[must_use]
    pub fn comptime_kw(&self) -> Option<SyntaxToken> {
        child_token(&self.syntax, SyntaxKind::ComptimeKw)
    }

    /// The operand, the expression evaluated at compile time. For
    /// `comptime f()()`, it is the call `f()()`.
    #[must_use]
    pub fn operand(&self) -> Option<Expr> {
        child_node(&self.syntax)
    }
}

impl UnsafeBlock {
    /// The `unsafe` keyword.
    #[must_use]
    pub fn unsafe_kw(&self) -> Option<SyntaxToken> {
        child_token(&self.syntax, SyntaxKind::UnsafeKw)
    }

    /// The body: `{`, the statements and the optional tail expression, and
    /// `}`. It is missing if no `{` follows `unsafe` (a syntax error).
    #[must_use]
    pub fn body(&self) -> Option<Block> {
        child_node(&self.syntax)
    }
}

impl TokenSequence {
    /// The opening `` `{ ``.
    #[must_use]
    pub fn open(&self) -> Option<SyntaxToken> {
        self.syntax
            .first_token()
            .filter(|token| token.kind() == SyntaxKind::TokensOpen)
    }

    /// The `` }` `` that closes the literal, which is missing if the literal
    /// is unclosed (a syntax error).
    #[must_use]
    pub fn close(&self) -> Option<SyntaxToken> {
        // The literal is closed if its last token closes its first: the
        // depth of the nested literals among its tokens returns to zero.
        let mut depth = 0_usize;
        let mut last = None;
        for token in self.all_tokens() {
            if token.kind() == SyntaxKind::TokensOpen {
                depth += 1;
            } else if token.kind() == SyntaxKind::TokensClose {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    last = Some(token);
                    break;
                }
            }
        }
        last
    }

    /// The contents: the tokens between `` `{ `` and `` }` `` (or the end of
    /// an unclosed literal) in source order, including trivia and the
    /// delimiters of nested literals.
    pub fn contents(&self) -> impl Iterator<Item = SyntaxToken> + use<> {
        let close = self.close();
        self.all_tokens()
            .skip(1)
            .take_while(move |token| close.as_ref() != Some(token))
    }

    /// Every token of the node, the delimiters included.
    fn all_tokens(&self) -> impl Iterator<Item = SyntaxToken> + use<> {
        self.syntax
            .children_with_tokens()
            .filter_map(rowan::NodeOrToken::into_token)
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
