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
    /// The declarations are function declarations, extern declarations,
    /// classes and compile-time blocks; the trivia between and around them
    /// and the skipped tokens between them belong to the root as well.
    SourceFile
);

typed_node!(
    /// An import declaration ([`SyntaxKind::ImportDecl`], decision 0025,
    /// §6): `import a::b::Name;`.
    ///
    /// An `export` before `import` (a re-export, not supported yet) is its
    /// first token. The path's names and `::` tokens are its children; the
    /// unsupported or malformed rest of an import (a glob, a group, an
    /// alias) is in error nodes before the `;`.
    ImportDecl
);

typed_node!(
    /// The root node of a project file ([`SyntaxKind::ProjectFile`],
    /// decision 0025, §1): the `project` declaration, and the trivia and
    /// extra tokens around it.
    ProjectFile
);

typed_node!(
    /// A `project` declaration ([`SyntaxKind::ProjectDecl`], decision 0025,
    /// §1): `project name;`. `project` is an identifier token, a keyword
    /// only by its position.
    ProjectDecl
);

typed_node!(
    /// A class declaration ([`SyntaxKind::Class`], decision 0020, §1):
    /// `class Name { members }`, optionally preceded by `export`.
    Class
);

typed_node!(
    /// The body of a class or of an anonymous class
    /// ([`SyntaxKind::ClassBody`], decision 0020, §2): `{`, the members and
    /// `}`. The root of the CST of injected members
    /// ([`parse_members`](crate::parse_members)) is a class body without
    /// braces.
    ///
    /// Tokens that cannot start a member, nested classes and the access
    /// keywords before them are in error nodes between the members; an
    /// extern declaration, which is not supported in a class, is an
    /// [`ExternDecl`] node among them.
    ClassBody
);

typed_node!(
    /// A field ([`SyntaxKind::Field`], decision 0020, §3): `name: Type;`.
    ///
    /// Access keywords before the name (not supported yet) are its first
    /// tokens.
    Field
);

typed_node!(
    /// A function declaration ([`SyntaxKind::Function`]):
    /// `function name(parameters) ~> Type { … }`, optionally preceded by
    /// `export` (decision 0025, §8).
    ///
    /// An `unsafe` before `function` is a syntax error (decision 0017, §4);
    /// the parser keeps it in the node, after the `export`.
    Function
);

typed_node!(
    /// An extern declaration ([`SyntaxKind::ExternDecl`], decision 0017,
    /// §3): `unsafe extern function name(parameters) ~> Type;`, optionally
    /// preceded by `export` (decision 0025, §8).
    ExternDecl
);

typed_node!(
    /// A compile-time block among the declarations
    /// ([`SyntaxKind::ComptimeBlock`], decision 0013, §1): `comptime { … }`.
    /// An `export` before it (not supported, decision 0025, §8) is its
    /// first token.
    ComptimeBlock
);

typed_node!(
    /// The initialization of a module ([`SyntaxKind::InitBlock`], decision
    /// 0026, §1): `init { … }`.
    ///
    /// An `export` before it (an error) is its first token. A misplaced or
    /// second initialization is an [`InitBlock`] node as well; an `init`
    /// without `{` is an error node.
    InitBlock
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
    /// A type position that is a single name ([`SyntaxKind::TypeName`]).
    TypeName
);

typed_node!(
    /// A type position that is not a single name ([`SyntaxKind::TypeExpr`],
    /// decision 0020, §7): a name followed by calls and `::` suffixes, such
    /// as `Box(I32)` or `P::Make()`, or an anonymous class.
    ///
    /// In the structural CST, its children are the unresolved tokens of the
    /// type position; in the full CST, they are one expression.
    TypeExpr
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
    /// A path ([`SyntaxKind::Path`], decision 0020, §8): the expression on
    /// the left, `::` and a name, e.g. `Point::seen` in `Point::seen()`.
    Path
);

typed_node!(
    /// An anonymous class expression ([`SyntaxKind::ClassExpr`], decision
    /// 0020, Grammar): `class { members }`.
    ClassExpr
);

typed_node!(
    /// A splice ([`SyntaxKind::Splice`], decision 0021, §4) in a
    /// token-sequence literal: `$(`, an expression and `)`, e.g.
    /// `$(field_count(Self))`.
    Splice
);

typed_node!(
    /// A marked path ([`SyntaxKind::MarkedPath`], decision 0035, §2) in a
    /// token-sequence literal: `#` directly followed by a name, and `::` with
    /// further names, e.g. `#add_i32` or `#shapes::Point`.
    MarkedPath
);

typed_node!(
    /// A compile-time expression ([`SyntaxKind::ComptimeExpr`]): `comptime`
    /// followed by its operand, the whole expression to its right, e.g.
    /// `comptime answer()`.
    ComptimeExpr
);

typed_node!(
    /// A parenthesized expression ([`SyntaxKind::ParenExpr`], decision
    /// 0032, §11): `(`, the inner expression and `)`, e.g. `(a + b)`.
    ParenExpr
);

typed_node!(
    /// An invisible operand group ([`SyntaxKind::OperandGroup`], decision
    /// 0034, §3).
    ///
    /// It holds a [`SyntaxKind::GroupOpen`], the inner expression and a
    /// [`SyntaxKind::GroupClose`]; it occurs only in generated code and
    /// stands for its inner expression.
    OperandGroup
);

typed_node!(
    /// An infix operator application ([`SyntaxKind::InfixExpr`], decision
    /// 0032, §12): the left operand, the operator and the right operand,
    /// e.g. `a + b`.
    InfixExpr
);

typed_node!(
    /// A prefix operator application ([`SyntaxKind::PrefixExpr`], decision
    /// 0032, §12): the operator and the operand, e.g. `-x`.
    PrefixExpr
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
    /// tokens too. The [splices](Splice) of the literal, but not those of
    /// nested literals, are child nodes.
    TokenSequence
);

typed_node!(
    /// An attribute ([`SyntaxKind::Attribute`], decision 0036, §1, §7):
    /// `[[derive::add_fields]]`, a child of the declaration or member that
    /// it stands before.
    ///
    /// Its children are the two `[` and the two `]` tokens (each a
    /// [`SyntaxKind::Punct`] token), the names and `::` tokens of its path,
    /// the [arguments](AttributeArgs) if any, and the trivia between them. A
    /// malformed attribute is an error node instead.
    Attribute
);

typed_node!(
    /// The arguments of an attribute ([`SyntaxKind::AttributeArgs`],
    /// decision 0036, §5): `(`, the unparsed tokens and `)`. They are not
    /// supported yet.
    AttributeArgs
);

typed_node!(
    /// An operator declaration ([`SyntaxKind::OperatorDecl`], decision
    /// 0032, §5): `[export] infix operator <> (Joining, left) = join;`,
    /// with its attributes first (decision 0036, §4).
    ///
    /// The contextual words are identifier tokens; a declaration with a
    /// problem keeps the parts before it, and the rest is in an error node.
    OperatorDecl
);

typed_node!(
    /// A precedence-group declaration ([`SyntaxKind::PrecedenceDecl`],
    /// decision 0032, §6): `[export] precedence Joining above Additive below
    /// Multiplicative;`, with its attributes first (decision 0036, §4).
    PrecedenceDecl
);

typed_node!(
    /// The `above` or `below` list of a precedence declaration
    /// ([`SyntaxKind::PrecedenceRelation`], decision 0032, §6).
    PrecedenceRelation
);

typed_node!(
    /// A name or a path in an operator or precedence declaration
    /// ([`SyntaxKind::QualifiedName`], decision 0032, §5, §6): `Additive`,
    /// `core::Additive`.
    QualifiedName
);

typed_node!(
    /// The symbol of an operator declaration or an operator import
    /// ([`SyntaxKind::OperatorSymbol`], decision 0032, §5).
    ///
    /// It is the token after `operator` with the symbol tokens adjacent to
    /// it, valid only if it is one run that is not reserved.
    OperatorSymbol
);

typed_node!(
    /// The operator part of an operator import
    /// ([`SyntaxKind::ImportOperator`], decision 0033, §10): the contextual
    /// `operator` and the [symbol](OperatorSymbol), e.g. `operator <>` in
    /// `import digits::operator <>;`.
    ImportOperator
);

typed_node!(
    /// The prelude directive ([`SyntaxKind::PreludeDirective`], decision
    /// 0033, §8): `prelude = false;`.
    PreludeDirective
);

/// A member of a class: a [field](Field), a static [function](Function) or
/// a [compile-time block](ComptimeBlock) (decision 0020, §2).
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub enum Member {
    /// A field.
    Field(Field),
    /// A static function.
    Function(Function),
    /// A class-level compile-time block.
    ComptimeBlock(ComptimeBlock),
}

impl AstNode for Member {
    type Language = BackseatLanguage;

    fn can_cast(kind: SyntaxKind) -> bool {
        matches!(
            kind,
            SyntaxKind::Field | SyntaxKind::Function | SyntaxKind::ComptimeBlock
        )
    }

    fn cast(syntax: SyntaxNode) -> Option<Self> {
        let kind = syntax.kind();
        if kind == SyntaxKind::Field {
            Some(Self::Field(Field { syntax }))
        } else if kind == SyntaxKind::Function {
            Some(Self::Function(Function { syntax }))
        } else if kind == SyntaxKind::ComptimeBlock {
            Some(Self::ComptimeBlock(ComptimeBlock { syntax }))
        } else {
            None
        }
    }

    fn syntax(&self) -> &SyntaxNode {
        match self {
            Self::Field(field) => &field.syntax,
            Self::Function(function) => &function.syntax,
            Self::ComptimeBlock(block) => &block.syntax,
        }
    }
}

/// A type position (decision 0020, §7): a single [name](TypeName) or a
/// [type expression](TypeExpr).
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub enum Type {
    /// A single name.
    Name(TypeName),
    /// A name with calls or paths, or an anonymous class.
    Expr(TypeExpr),
}

impl AstNode for Type {
    type Language = BackseatLanguage;

    fn can_cast(kind: SyntaxKind) -> bool {
        matches!(kind, SyntaxKind::TypeName | SyntaxKind::TypeExpr)
    }

    fn cast(syntax: SyntaxNode) -> Option<Self> {
        let kind = syntax.kind();
        if kind == SyntaxKind::TypeName {
            Some(Self::Name(TypeName { syntax }))
        } else if kind == SyntaxKind::TypeExpr {
            Some(Self::Expr(TypeExpr { syntax }))
        } else {
            None
        }
    }

    fn syntax(&self) -> &SyntaxNode {
        match self {
            Self::Name(name) => &name.syntax,
            Self::Expr(expr) => &expr.syntax,
        }
    }
}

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

/// An expression of the expression stage.
///
/// It is a literal, a name, a call, a path, a compile-time expression, an
/// unsafe block, the unit literal, a token-sequence literal, an anonymous
/// class, a parenthesized expression or an operator application.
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
    /// A path.
    Path(Path),
    /// An anonymous class.
    Class(ClassExpr),
    /// A parenthesized expression.
    Paren(ParenExpr),
    /// An invisible operand group of generated code (decision 0034, §3).
    Group(OperandGroup),
    /// An infix operator application.
    Infix(InfixExpr),
    /// A prefix operator application.
    Prefix(PrefixExpr),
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
                | SyntaxKind::Path
                | SyntaxKind::ClassExpr
                | SyntaxKind::ParenExpr
                | SyntaxKind::OperandGroup
                | SyntaxKind::InfixExpr
                | SyntaxKind::PrefixExpr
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
        } else if kind == SyntaxKind::Path {
            Some(Self::Path(Path { syntax }))
        } else if kind == SyntaxKind::ClassExpr {
            Some(Self::Class(ClassExpr { syntax }))
        } else if kind == SyntaxKind::ParenExpr {
            Some(Self::Paren(ParenExpr { syntax }))
        } else if kind == SyntaxKind::OperandGroup {
            Some(Self::Group(OperandGroup { syntax }))
        } else if kind == SyntaxKind::InfixExpr {
            Some(Self::Infix(InfixExpr { syntax }))
        } else if kind == SyntaxKind::PrefixExpr {
            Some(Self::Prefix(PrefixExpr { syntax }))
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
            Self::Path(path) => &path.syntax,
            Self::Class(class) => &class.syntax,
            Self::Paren(paren) => &paren.syntax,
            Self::Group(group) => &group.syntax,
            Self::Infix(infix) => &infix.syntax,
            Self::Prefix(prefix) => &prefix.syntax,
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

    /// The class declarations, in source order.
    pub fn classes(&self) -> impl Iterator<Item = Class> + use<> {
        self.syntax.children().filter_map(Class::cast)
    }

    /// The import declarations, in source order, also those after a
    /// declaration (a syntax error).
    pub fn imports(&self) -> impl Iterator<Item = ImportDecl> + use<> {
        self.syntax.children().filter_map(ImportDecl::cast)
    }

    /// The initializations, in source order: at most one without syntax
    /// errors, but also one after a declaration and a second one (syntax
    /// errors, decision 0026, §1).
    pub fn inits(&self) -> impl Iterator<Item = InitBlock> + use<> {
        self.syntax.children().filter_map(InitBlock::cast)
    }

    /// The operator declarations, in source order (decision 0032, §5).
    pub fn operator_decls(&self) -> impl Iterator<Item = OperatorDecl> + use<> {
        self.syntax.children().filter_map(OperatorDecl::cast)
    }

    /// The precedence-group declarations, in source order (decision 0032,
    /// §6).
    pub fn precedence_decls(&self) -> impl Iterator<Item = PrecedenceDecl> + use<> {
        self.syntax.children().filter_map(PrecedenceDecl::cast)
    }

    /// The prelude directive that counts (decision 0033, §8): the first one
    /// of the file, also if it is misplaced (`E0021`, still applied).
    #[must_use]
    pub fn prelude_directive(&self) -> Option<PreludeDirective> {
        child_node(&self.syntax)
    }
}

impl PreludeDirective {
    /// The identifier `prelude`.
    #[must_use]
    pub fn prelude_kw(&self) -> Option<SyntaxToken> {
        child_token(&self.syntax, SyntaxKind::Ident)
    }

    /// Whether the directive opts the file out of the prelude: its value
    /// is `false`. A missing or malformed value counts as `true` (decision
    /// 0033, §8).
    #[must_use]
    pub fn opts_out(&self) -> bool {
        child_token(&self.syntax, SyntaxKind::FalseKw).is_some()
    }
}

impl OperatorDecl {
    /// The well-formed attributes before the declaration, in written order
    /// (decision 0036, §4).
    pub fn attributes(&self) -> impl Iterator<Item = Attribute> + use<> {
        attributes(&self.syntax)
    }

    /// The `export` keyword before the declaration.
    #[must_use]
    pub fn export_kw(&self) -> Option<SyntaxToken> {
        child_token(&self.syntax, SyntaxKind::ExportKw)
    }

    /// The fixity word: `infix`, `prefix` or `postfix` (an identifier
    /// token).
    #[must_use]
    pub fn fixity_word(&self) -> Option<SyntaxToken> {
        child_token(&self.syntax, SyntaxKind::Ident)
    }

    /// The fixity, or `None` for `postfix` (not supported yet, decision
    /// 0032, §4).
    #[must_use]
    pub fn fixity(&self) -> Option<crate::Fixity> {
        match self.fixity_word()?.text() {
            "infix" => Some(crate::Fixity::Infix),
            "prefix" => Some(crate::Fixity::Prefix),
            _ => None,
        }
    }

    /// The symbol, as written.
    #[must_use]
    pub fn symbol(&self) -> Option<OperatorSymbol> {
        child_node(&self.syntax)
    }

    /// The group, the first name or path of the declaration.
    #[must_use]
    pub fn group(&self) -> Option<QualifiedName> {
        child_node(&self.syntax)
    }

    /// The associativity word, `left` or `right`, if written.
    #[must_use]
    pub fn associativity_word(&self) -> Option<SyntaxToken> {
        self.syntax
            .children_with_tokens()
            .filter_map(rowan::NodeOrToken::into_token)
            .skip_while(|token| token.kind() != SyntaxKind::Comma)
            .find(|token| token.kind() == SyntaxKind::Ident)
    }

    /// The associativity: `left`, `right` or, without one, non-associative
    /// (decision 0032, §8).
    #[must_use]
    pub fn associativity(&self) -> crate::Associativity {
        match self.associativity_word().as_ref().map(SyntaxToken::text) {
            Some("left") => crate::Associativity::Left,
            Some("right") => crate::Associativity::Right,
            _ => crate::Associativity::None,
        }
    }

    /// The transformer, the second name or path of the declaration.
    #[must_use]
    pub fn transformer(&self) -> Option<QualifiedName> {
        self.syntax
            .children()
            .filter_map(QualifiedName::cast)
            .nth(1)
    }

    /// The `;` that ends a declaration without errors.
    #[must_use]
    pub fn semicolon(&self) -> Option<SyntaxToken> {
        child_token(&self.syntax, SyntaxKind::Semicolon)
    }
}

impl PrecedenceDecl {
    /// The well-formed attributes before the declaration, in written order
    /// (decision 0036, §4).
    pub fn attributes(&self) -> impl Iterator<Item = Attribute> + use<> {
        attributes(&self.syntax)
    }

    /// The `export` keyword before the declaration.
    #[must_use]
    pub fn export_kw(&self) -> Option<SyntaxToken> {
        child_token(&self.syntax, SyntaxKind::ExportKw)
    }

    /// The identifier `precedence`.
    #[must_use]
    pub fn precedence_kw(&self) -> Option<SyntaxToken> {
        child_token(&self.syntax, SyntaxKind::Ident)
    }

    /// The name of the group, an identifier token.
    #[must_use]
    pub fn name(&self) -> Option<SyntaxToken> {
        self.syntax
            .children_with_tokens()
            .filter_map(rowan::NodeOrToken::into_token)
            .filter(|token| token.kind() == SyntaxKind::Ident)
            .nth(1)
    }

    /// The `above` and `below` lists, in written order.
    pub fn relations(&self) -> impl Iterator<Item = PrecedenceRelation> + use<> {
        self.syntax.children().filter_map(PrecedenceRelation::cast)
    }

    /// The `;` that ends a declaration without errors.
    #[must_use]
    pub fn semicolon(&self) -> Option<SyntaxToken> {
        child_token(&self.syntax, SyntaxKind::Semicolon)
    }
}

impl PrecedenceRelation {
    /// The word `above` or `below`.
    #[must_use]
    pub fn keyword(&self) -> Option<SyntaxToken> {
        child_token(&self.syntax, SyntaxKind::Ident)
    }

    /// Whether the list is the `above` list.
    #[must_use]
    pub fn is_above(&self) -> bool {
        self.keyword()
            .is_some_and(|keyword| keyword.text() == "above")
    }

    /// The groups of the list, in written order.
    pub fn groups(&self) -> impl Iterator<Item = QualifiedName> + use<> {
        self.syntax.children().filter_map(QualifiedName::cast)
    }
}

impl QualifiedName {
    /// The names of the path, in written order.
    pub fn segments(&self) -> impl Iterator<Item = SyntaxToken> + use<> {
        self.syntax
            .children_with_tokens()
            .filter_map(rowan::NodeOrToken::into_token)
            .filter(|token| token.kind() == SyntaxKind::Ident)
    }

    /// The text of the name or path without trivia, e.g. `core::Additive`.
    #[must_use]
    pub fn text(&self) -> String {
        self.syntax
            .children_with_tokens()
            .filter_map(rowan::NodeOrToken::into_token)
            .filter(|token| !token.kind().is_trivia())
            .map(|token| token.text().to_owned())
            .collect()
    }
}

impl OperatorSymbol {
    /// The text of the symbol as written, e.g. `<>`.
    #[must_use]
    pub fn text(&self) -> String {
        self.syntax.text().to_string()
    }

    /// The symbol if it is valid: one run that is not reserved (decision
    /// 0032, §5); `None` for a symbol that the parser reported (`E0076`).
    #[must_use]
    pub fn valid(&self) -> Option<String> {
        let mut tokens = self
            .syntax
            .children_with_tokens()
            .filter_map(rowan::NodeOrToken::into_token);
        match (tokens.next(), tokens.next()) {
            (Some(token), None)
                if token.kind() == SyntaxKind::Punct
                    && crate::parser::is_operator_run(token.text()) =>
            {
                Some(token.text().to_owned())
            }
            _ => None,
        }
    }
}

impl ImportOperator {
    /// The identifier `operator`.
    #[must_use]
    pub fn operator_kw(&self) -> Option<SyntaxToken> {
        child_token(&self.syntax, SyntaxKind::Ident)
    }

    /// The symbol, as written.
    #[must_use]
    pub fn symbol(&self) -> Option<OperatorSymbol> {
        child_node(&self.syntax)
    }
}

impl InitBlock {
    /// The `export` keyword before the initialization (an error, decision
    /// 0026, §1).
    #[must_use]
    pub fn export_kw(&self) -> Option<SyntaxToken> {
        child_token(&self.syntax, SyntaxKind::ExportKw)
    }

    /// The `init` keyword.
    #[must_use]
    pub fn init_kw(&self) -> Option<SyntaxToken> {
        child_token(&self.syntax, SyntaxKind::InitKw)
    }

    /// The body: `{`, the statements and the optional tail expression, and
    /// `}`. The parser always creates it.
    #[must_use]
    pub fn body(&self) -> Option<Block> {
        child_node(&self.syntax)
    }
}

impl ImportDecl {
    /// The `export` keyword of a re-export (not supported yet).
    #[must_use]
    pub fn export_kw(&self) -> Option<SyntaxToken> {
        child_token(&self.syntax, SyntaxKind::ExportKw)
    }

    /// The `import` keyword.
    #[must_use]
    pub fn import_kw(&self) -> Option<SyntaxToken> {
        child_token(&self.syntax, SyntaxKind::ImportKw)
    }

    /// The names of the path, identifier tokens, in source order: the
    /// modules and the imported declaration's name.
    pub fn segments(&self) -> impl Iterator<Item = SyntaxToken> + use<> {
        self.syntax
            .children_with_tokens()
            .filter_map(rowan::NodeOrToken::into_token)
            .filter(|token| token.kind() == SyntaxKind::Ident)
    }

    /// The `;` that ends the import.
    #[must_use]
    pub fn semicolon(&self) -> Option<SyntaxToken> {
        child_token(&self.syntax, SyntaxKind::Semicolon)
    }

    /// The operator part of an operator import, `operator <>` in `import
    /// digits::operator <>;` (decision 0033, §10); its path is the module.
    #[must_use]
    pub fn operator(&self) -> Option<ImportOperator> {
        child_node(&self.syntax)
    }
}

impl ProjectFile {
    /// The `project` declaration, if the file has one.
    #[must_use]
    pub fn declaration(&self) -> Option<ProjectDecl> {
        child_node(&self.syntax)
    }
}

impl ProjectDecl {
    /// The identifier `project`.
    #[must_use]
    pub fn project_kw(&self) -> Option<SyntaxToken> {
        child_token(&self.syntax, SyntaxKind::Ident)
    }

    /// The name of the project, an identifier token.
    #[must_use]
    pub fn name(&self) -> Option<SyntaxToken> {
        self.syntax
            .children_with_tokens()
            .filter_map(rowan::NodeOrToken::into_token)
            .filter(|token| token.kind() == SyntaxKind::Ident)
            .nth(1)
    }

    /// The `;` that ends the declaration.
    #[must_use]
    pub fn semicolon(&self) -> Option<SyntaxToken> {
        child_token(&self.syntax, SyntaxKind::Semicolon)
    }
}

impl Attribute {
    /// The names of the path, in written order, e.g. `derive` and
    /// `add_fields`.
    pub fn segments(&self) -> impl Iterator<Item = SyntaxToken> + use<> {
        self.syntax
            .children_with_tokens()
            .filter_map(rowan::NodeOrToken::into_token)
            .filter(|token| token.kind() == SyntaxKind::Ident)
    }

    /// The bound name that is the whole path of an attribute of generated
    /// code, `[[#add_fields]]` (decision 0035, §6), if it is one.
    #[must_use]
    pub fn bound_name(&self) -> Option<SyntaxToken> {
        self.syntax
            .children_with_tokens()
            .filter_map(rowan::NodeOrToken::into_token)
            .find(|token| token.kind() == SyntaxKind::BoundName)
    }

    /// The arguments, if the attribute has any.
    #[must_use]
    pub fn arguments(&self) -> Option<AttributeArgs> {
        child_node(&self.syntax)
    }
}

/// The attributes among the children of `node`, in written order.
fn attributes(node: &SyntaxNode) -> impl Iterator<Item = Attribute> + use<> {
    node.children().filter_map(Attribute::cast)
}

impl Class {
    /// The well-formed attributes before the declaration, in written order,
    /// also those after `export` (decision 0036, §3).
    pub fn attributes(&self) -> impl Iterator<Item = Attribute> + use<> {
        attributes(&self.syntax)
    }

    /// The `export` keyword before the declaration (decision 0025, §8).
    #[must_use]
    pub fn export_kw(&self) -> Option<SyntaxToken> {
        child_token(&self.syntax, SyntaxKind::ExportKw)
    }

    /// The `class` keyword.
    #[must_use]
    pub fn class_kw(&self) -> Option<SyntaxToken> {
        child_token(&self.syntax, SyntaxKind::ClassKw)
    }

    /// The name of the class, an identifier token.
    #[must_use]
    pub fn name(&self) -> Option<SyntaxToken> {
        child_token(&self.syntax, SyntaxKind::Ident)
    }

    /// The body, which is missing for `class Name;` (decision
    /// 0033-core-library-and-prelude, §3) and if no `{` follows the header (a
    /// syntax error).
    #[must_use]
    pub fn body(&self) -> Option<ClassBody> {
        child_node(&self.syntax)
    }

    /// The `;` of `class Name;`, the shorthand of `class Name {}` (decision
    /// 0033-core-library-and-prelude, §3).
    #[must_use]
    pub fn semicolon(&self) -> Option<SyntaxToken> {
        child_token(&self.syntax, SyntaxKind::Semicolon)
    }
}

impl ClassBody {
    /// The opening `{`, which is missing at the root of injected members.
    #[must_use]
    pub fn l_brace(&self) -> Option<SyntaxToken> {
        child_token(&self.syntax, SyntaxKind::LBrace)
    }

    /// The members in member order: fields, static functions and
    /// compile-time blocks.
    pub fn members(&self) -> impl Iterator<Item = Member> + use<> {
        self.syntax.children().filter_map(Member::cast)
    }

    /// The closing `}`, which is missing if the class is unclosed (a syntax
    /// error) and at the root of injected members.
    #[must_use]
    pub fn r_brace(&self) -> Option<SyntaxToken> {
        child_token(&self.syntax, SyntaxKind::RBrace)
    }
}

impl Field {
    /// The well-formed attributes before the field, in written order.
    pub fn attributes(&self) -> impl Iterator<Item = Attribute> + use<> {
        attributes(&self.syntax)
    }

    /// The name of the field, an identifier token.
    #[must_use]
    pub fn name(&self) -> Option<SyntaxToken> {
        child_token(&self.syntax, SyntaxKind::Ident)
    }

    /// The `:` between the name and the type, a [`SyntaxKind::Punct`]
    /// token with the text `:`.
    #[must_use]
    pub fn colon(&self) -> Option<SyntaxToken> {
        punct(&self.syntax, ":")
    }

    /// The type of the field.
    #[must_use]
    pub fn ty(&self) -> Option<Type> {
        child_node(&self.syntax)
    }

    /// The `;` that ends the field.
    #[must_use]
    pub fn semicolon(&self) -> Option<SyntaxToken> {
        child_token(&self.syntax, SyntaxKind::Semicolon)
    }
}

impl ExternDecl {
    /// The well-formed attributes before the declaration, in written order.
    pub fn attributes(&self) -> impl Iterator<Item = Attribute> + use<> {
        attributes(&self.syntax)
    }

    /// The `export` keyword before the declaration (decision 0025, §8).
    #[must_use]
    pub fn export_kw(&self) -> Option<SyntaxToken> {
        child_token(&self.syntax, SyntaxKind::ExportKw)
    }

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
    /// The `export` keyword before the declaration (decision 0025, §8).
    #[must_use]
    pub fn export_kw(&self) -> Option<SyntaxToken> {
        child_token(&self.syntax, SyntaxKind::ExportKw)
    }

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
    /// The well-formed attributes before the function, in written order.
    pub fn attributes(&self) -> impl Iterator<Item = Attribute> + use<> {
        attributes(&self.syntax)
    }

    /// The `export` keyword before the declaration (decision 0025, §8).
    #[must_use]
    pub fn export_kw(&self) -> Option<SyntaxToken> {
        child_token(&self.syntax, SyntaxKind::ExportKw)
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

    /// The body, which is missing for a function that ends in `;` (decision
    /// 0033-core-library-and-prelude, §3) and if no `{` follows the header (a
    /// syntax error).
    #[must_use]
    pub fn body(&self) -> Option<Block> {
        child_node(&self.syntax)
    }

    /// The `;` that ends a top-level function without a body (decision
    /// 0033-core-library-and-prelude, §3).
    #[must_use]
    pub fn semicolon(&self) -> Option<SyntaxToken> {
        child_token(&self.syntax, SyntaxKind::Semicolon)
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

    /// The type of the parameter if it is a single name.
    #[must_use]
    pub fn type_name(&self) -> Option<TypeName> {
        child_node(&self.syntax)
    }

    /// The type of the parameter: a name or a type expression.
    #[must_use]
    pub fn ty(&self) -> Option<Type> {
        child_node(&self.syntax)
    }
}

impl ReturnType {
    /// The `~>` that introduces the return type.
    #[must_use]
    pub fn arrow(&self) -> Option<SyntaxToken> {
        child_token(&self.syntax, SyntaxKind::Arrow)
    }

    /// The type if it is a single name.
    #[must_use]
    pub fn type_name(&self) -> Option<TypeName> {
        child_node(&self.syntax)
    }

    /// The type: a name or a type expression.
    #[must_use]
    pub fn ty(&self) -> Option<Type> {
        child_node(&self.syntax)
    }
}

impl TypeName {
    /// The identifier that names the type.
    #[must_use]
    pub fn ident(&self) -> Option<SyntaxToken> {
        child_token(&self.syntax, SyntaxKind::Ident)
    }

    /// The bound name that names the type, in tokens parsed with
    /// [`parse_with_origins`](crate::parse_with_origins) (decision 0035, §6).
    #[must_use]
    pub fn bound_name(&self) -> Option<SyntaxToken> {
        child_token(&self.syntax, SyntaxKind::BoundName)
    }
}

impl MarkedPath {
    /// The marker `#`.
    #[must_use]
    pub fn marker(&self) -> Option<SyntaxToken> {
        self.syntax.first_token()
    }

    /// The names of the path in order, the identifiers after `#` and after
    /// each `::`.
    pub fn names(&self) -> impl Iterator<Item = SyntaxToken> + use<> {
        self.syntax
            .children_with_tokens()
            .filter_map(rowan::NodeOrToken::into_token)
            .filter(|token| token.kind() == SyntaxKind::Ident)
    }
}

impl TypeExpr {
    /// The expression of the type position, in the full CST: a name with
    /// calls and paths, or an anonymous class.
    #[must_use]
    pub fn expression(&self) -> Option<Expr> {
        child_node(&self.syntax)
    }
}

impl Path {
    /// The left side, the expression before `::`. For `Box(I32)::get`, it
    /// is the call `Box(I32)`.
    #[must_use]
    pub fn left(&self) -> Option<Expr> {
        child_node(&self.syntax)
    }

    /// The `::`.
    #[must_use]
    pub fn colon_colon(&self) -> Option<SyntaxToken> {
        child_token(&self.syntax, SyntaxKind::ColonColon)
    }

    /// The name after `::`, an identifier token, which is missing in
    /// erroneous input.
    #[must_use]
    pub fn name(&self) -> Option<SyntaxToken> {
        child_token(&self.syntax, SyntaxKind::Ident)
    }
}

impl ClassExpr {
    /// The `class` keyword.
    #[must_use]
    pub fn class_kw(&self) -> Option<SyntaxToken> {
        child_token(&self.syntax, SyntaxKind::ClassKw)
    }

    /// The body, which is missing if no `{` follows `class` (a syntax
    /// error).
    #[must_use]
    pub fn body(&self) -> Option<ClassBody> {
        child_node(&self.syntax)
    }
}

impl Splice {
    /// The opening `$(`.
    #[must_use]
    pub fn open(&self) -> Option<SyntaxToken> {
        child_token(&self.syntax, SyntaxKind::SpliceOpen)
    }

    /// The expression, which is missing if the splice is empty or does not
    /// start with an expression (a syntax error).
    #[must_use]
    pub fn expression(&self) -> Option<Expr> {
        child_node(&self.syntax)
    }

    /// The closing `)`, which is missing if the splice is unclosed (a syntax
    /// error).
    #[must_use]
    pub fn r_paren(&self) -> Option<SyntaxToken> {
        child_token(&self.syntax, SyntaxKind::RParen)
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

    /// The bound name, in tokens parsed with
    /// [`parse_with_origins`](crate::parse_with_origins) (decision 0035, §6).
    #[must_use]
    pub fn bound_name(&self) -> Option<SyntaxToken> {
        child_token(&self.syntax, SyntaxKind::BoundName)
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

impl ParenExpr {
    /// The opening `(`.
    #[must_use]
    pub fn l_paren(&self) -> Option<SyntaxToken> {
        child_token(&self.syntax, SyntaxKind::LParen)
    }

    /// The inner expression, which is missing in erroneous source (`()`).
    #[must_use]
    pub fn inner(&self) -> Option<Expr> {
        child_node(&self.syntax)
    }

    /// The closing `)`, which is missing if the body ends before it.
    #[must_use]
    pub fn r_paren(&self) -> Option<SyntaxToken> {
        child_token(&self.syntax, SyntaxKind::RParen)
    }
}

impl OperandGroup {
    /// The inner expression.
    #[must_use]
    pub fn inner(&self) -> Option<Expr> {
        child_node(&self.syntax)
    }

    /// The inner expression with every operand group around it removed:
    /// the expression the group stands for.
    #[must_use]
    pub fn contents(&self) -> Option<Expr> {
        let mut inner = self.inner()?;
        while let Expr::Group(group) = inner {
            inner = group.inner()?;
        }
        Some(inner)
    }
}

impl InfixExpr {
    /// The left operand.
    #[must_use]
    pub fn lhs(&self) -> Option<Expr> {
        child_node(&self.syntax)
    }

    /// The operator token, a [`SyntaxKind::Punct`] run.
    #[must_use]
    pub fn operator(&self) -> Option<SyntaxToken> {
        child_token(&self.syntax, SyntaxKind::Punct)
    }

    /// The right operand, which is missing in erroneous source.
    #[must_use]
    pub fn rhs(&self) -> Option<Expr> {
        let operator = self.operator()?;
        self.syntax
            .children()
            .filter(|child| child.text_range().start() >= operator.text_range().end())
            .find_map(Expr::cast)
    }
}

impl PrefixExpr {
    /// The operator token, a [`SyntaxKind::Punct`] run.
    #[must_use]
    pub fn operator(&self) -> Option<SyntaxToken> {
        child_token(&self.syntax, SyntaxKind::Punct)
    }

    /// The operand, which is missing in erroneous source.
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
    /// an unclosed literal) in source order, including trivia, the tokens
    /// of splices and the delimiters of nested literals.
    pub fn contents(&self) -> impl Iterator<Item = SyntaxToken> + use<> {
        let close = self.close();
        self.syntax
            .descendants_with_tokens()
            .filter_map(rowan::NodeOrToken::into_token)
            .skip(1)
            .take_while(move |token| close.as_ref() != Some(token))
    }

    /// The splices of the literal, in source order; splices of nested
    /// literals are tokens of their literal, not splices of this one.
    pub fn splices(&self) -> impl Iterator<Item = Splice> + use<> {
        self.syntax.children().filter_map(Splice::cast)
    }

    /// The marked paths of the literal, in source order (decision 0035,
    /// §2); marked paths of nested literals are tokens of their literal.
    pub fn marked_paths(&self) -> impl Iterator<Item = MarkedPath> + use<> {
        self.syntax.children().filter_map(MarkedPath::cast)
    }

    /// Every token of the node that is not inside a splice, the delimiters
    /// included.
    fn all_tokens(&self) -> impl Iterator<Item = SyntaxToken> + use<> {
        self.syntax
            .children_with_tokens()
            .filter_map(rowan::NodeOrToken::into_token)
    }
}

/// The first child token of `node` that is the [`SyntaxKind::Punct`]
/// token `text`.
fn punct(node: &SyntaxNode, text: &str) -> Option<SyntaxToken> {
    node.children_with_tokens()
        .filter_map(rowan::NodeOrToken::into_token)
        .find(|token| token.kind() == SyntaxKind::Punct && token.text() == text)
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
