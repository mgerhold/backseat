//! The kinds of tokens and CST nodes.

/// The kind of a token produced by the [lexer](crate::lex) or of a node of
/// the [CST](crate::cst).
///
/// The enum is `#[repr(u16)]` with dense discriminants starting at `0`, so
/// that it converts to and from Rowan's raw `u16` kind
/// ([`BackseatLanguage`](crate::BackseatLanguage)). The token variants
/// (up to and including [`Error`](Self::Error)) correspond to the token kinds
/// of decision 0005, §8; the node variants follow (see
/// [`is_node`](Self::is_node)).
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
#[repr(u16)]
pub enum SyntaxKind {
    /// A maximal run of space, tab, `\n` and `\r\n` (trivia).
    Whitespace,
    /// A `//` comment up to, but not including, the line terminator
    /// (trivia).
    LineComment,
    /// A nesting `/* */` comment, including an unterminated one that extends
    /// to the end of the file (trivia).
    BlockComment,
    /// An identifier other than a keyword and `_`.
    Ident,
    /// The keyword `function`.
    FunctionKw,
    /// The keyword `comptime`.
    ComptimeKw,
    /// The keyword `let`.
    LetKw,
    /// The keyword `unit`, the literal of the unit value (decision 0013,
    /// §6).
    UnitKw,
    /// The keyword `unsafe` (decision 0017, Grammar).
    UnsafeKw,
    /// The keyword `extern` (decision 0017, Grammar).
    ExternKw,
    /// The keyword `class` (decision 0020, §1).
    ClassKw,
    /// The reserved keyword `public`, an access modifier that is not
    /// supported yet (decision 0020, §2).
    PublicKw,
    /// The reserved keyword `private`, an access modifier that is not
    /// supported yet (decision 0020, §2).
    PrivateKw,
    /// The reserved keyword `protected`, an access modifier that is not
    /// supported yet (decision 0020, §2).
    ProtectedKw,
    /// The keyword `import`, which starts an import declaration (decision
    /// 0025, §6).
    ImportKw,
    /// The keyword `export`, which comes first in an exported declaration
    /// (decision 0025, §8).
    ExportKw,
    /// The keyword `init`, which starts the initialization of a module
    /// (decision 0026, §1).
    InitKw,
    /// The reserved keyword `true` (decision 0033, §8).
    TrueKw,
    /// The reserved keyword `false` (decision 0033, §8).
    FalseKw,
    /// A lone `_`, which is not an identifier.
    Underscore,
    /// An integer literal, valid or malformed.
    IntLiteral,
    /// `(`
    LParen,
    /// `)`
    RParen,
    /// `{`
    LBrace,
    /// `}`
    RBrace,
    /// `,`
    Comma,
    /// `;`
    Semicolon,
    /// `~>`
    Arrow,
    /// `::`, the separator of a path (decision 0020, §8).
    ColonColon,
    /// `` `{ ``, a backtick directly followed by `{`, which opens a
    /// token-sequence literal (decision 0016, §1).
    TokensOpen,
    /// `` }` ``, a `}` directly followed by a backtick, which closes a
    /// token-sequence literal (decision 0016, §1).
    TokensClose,
    /// `$(`, a `$` directly followed by `(`, which opens a splice inside a
    /// token-sequence literal (decision 0021, §3).
    SpliceOpen,
    /// A symbol token without a kind of its own (decision 0032, §1): a
    /// maximal run of the run characters `+ - * / % < > = & | ^ ~ :`, e.g.
    /// `+`, `=` or `<>`, or one of the other ASCII symbol characters, e.g.
    /// `!` or `#`, which are never combined. Whether it is a run is decided
    /// by its first character.
    Punct,
    /// A bound name (decision 0035, §6): a name or path marked with `#` in a
    /// token-sequence literal, resolved where the literal is written, as one
    /// token of the sequence that the literal's evaluation creates. Its text
    /// is the marked text without trivia, e.g. `#add_i32` or
    /// `#shapes::Point`. The lexer never produces one; it only occurs in
    /// tokens parsed with [`parse_with_origins`](crate::parse_with_origins).
    BoundName,
    /// The opening delimiter of an invisible group (decision 0034, §3): the
    /// operand of an operator use that a transformer receives, or a negative
    /// integer that a splice created (decision 0035, §12). It never appears
    /// in written text; its text is the symbol of the operator whose operand
    /// the group holds (for the note of `E0021`), or empty. The lexer never
    /// produces one; it only occurs in tokens parsed with
    /// [`parse_with_origins`](crate::parse_with_origins).
    GroupOpen,
    /// The closing delimiter of an invisible group (see
    /// [`GroupOpen`](Self::GroupOpen)); its text is empty.
    GroupClose,
    /// A maximal run of unexpected characters, a lone `\r` (not followed
    /// by `\n`) or a byte order mark at the start of the file.
    Error,

    // Node kinds. Keep `Error` the last token kind (see `is_node`).
    /// The root node: the whole source file.
    SourceFile,
    /// A function declaration, from its `function` keyword to the end of
    /// its body.
    Function,
    /// A compile-time block among the declarations (decision 0013, §1):
    /// the `comptime` keyword followed by a [`Block`](Self::Block).
    ComptimeBlock,
    /// An extern declaration (decision 0017, §3), from its `unsafe` (or
    /// `extern`, if `unsafe` is missing) to its `;`:
    /// `unsafe extern function name(parameters) ~> Type;`.
    ExternDecl,
    /// A class declaration (decision 0020, §1): the `class` keyword, its
    /// name and its [body](Self::ClassBody).
    Class,
    /// The body of a class or of an anonymous class: `{`, the members and
    /// `}` (decision 0020, §2). It is also the root of the CST of injected
    /// class members, which has no braces.
    ClassBody,
    /// A field of a class (decision 0020, §3): its name, `:` (a
    /// [`Punct`](Self::Punct) token), its type and `;`.
    Field,
    /// The parameter list of a function or extern declaration: `(`, the
    /// [parameters](Self::Parameter) separated by `,` (with an optional
    /// trailing `,`), and `)`.
    ParameterList,
    /// A parameter (decision 0017, §2): its name, `:` (a
    /// [`Punct`](Self::Punct) token) and its [type](Self::TypeName).
    Parameter,
    /// The return type of a function declaration: `~>` and the type.
    ReturnType,
    /// A type position that is a single name: an identifier.
    TypeName,
    /// A type position that is not a single name (decision 0020, §7): a name
    /// followed by calls and `::` suffixes, or an anonymous class. In the
    /// structural CST, it holds the unresolved tokens of the type position;
    /// the expression stage parses them into one expression.
    TypeExpr,
    /// The body of a function or of a compile-time block: `{`, the
    /// unresolved token group and `}`.
    Block,
    /// The contents of a body: every token (including trivia) between the
    /// `{` and the matching `}` (or the end of the file). After structural
    /// parsing, these are unresolved tokens; the expression stage parses them
    /// into statements, at most one tail expression and error nodes.
    TokenGroup,
    /// A compile-time-only binding, a statement:
    /// `comptime let name = initializer;`.
    ComptimeLet,
    /// An expression statement: an expression followed by `;`.
    ExprStmt,
    /// An integer literal expression.
    Literal,
    /// The unit literal `unit`.
    UnitLiteral,
    /// A name used as an expression.
    NameRef,
    /// A call: the callee expression followed by an argument list.
    Call,
    /// The argument list of a call: `(`, the argument expressions separated
    /// by `,` (with an optional trailing `,`), and `)`.
    ArgumentList,
    /// A path (decision 0020, §8): the expression on the left, `::` and the
    /// name of a static function.
    Path,
    /// An anonymous class expression (decision 0020, Grammar): the `class`
    /// keyword followed by a [`ClassBody`](Self::ClassBody).
    ClassExpr,
    /// A compile-time expression: `comptime` followed by its operand.
    ComptimeExpr,
    /// A parenthesized expression (decision 0032, §11): `(`, the expression
    /// and `)`.
    ParenExpr,
    /// An invisible operand group (decision 0034, §3): a
    /// [`GroupOpen`](Self::GroupOpen), one expression and a
    /// [`GroupClose`](Self::GroupClose). A primary: it acts like parentheses
    /// for precedence, and calls and paths may follow it.
    OperandGroup,
    /// The root of the CST of the output of a transformer (decision 0034,
    /// §4): a [`TokenGroup`](Self::TokenGroup) that holds one expression.
    Expansion,
    /// An infix operator application (decision 0032, §12): the left
    /// operand, the operator (a [`Punct`](Self::Punct) token) and the right
    /// operand.
    InfixExpr,
    /// A prefix operator application (decision 0032, §12): the operator (a
    /// [`Punct`](Self::Punct) token) and the operand.
    PrefixExpr,
    /// An unsafe block, an expression (decision 0017, §5): the `unsafe`
    /// keyword followed by a [`Block`](Self::Block) whose token group holds
    /// the parsed statements and tail expression.
    UnsafeBlock,
    /// A token-sequence literal: `` `{ ``, the unparsed tokens (including
    /// trivia) and the matching `` }` `` (decision 0016, §1).
    TokenSequence,
    /// A splice inside a token-sequence literal (decision 0021, §4): `$(`,
    /// the expression and the matching `)`.
    Splice,
    /// A marked path inside a token-sequence literal (decision 0035, §2):
    /// `#` directly followed by a name, and `::` with further names, e.g.
    /// `#add_i32` or `#shapes::Point`. In the parse mode with splices
    /// ([`parse_with_splices`](crate::parse_with_splices)), it is the atom
    /// `#` and a name, on which paths may follow.
    MarkedPath,
    /// An import declaration (decision 0025, §6): an optional `export` (a
    /// re-export, not supported yet), `import`, the path's names and `::`
    /// tokens, and `;`.
    ImportDecl,
    /// The root node of a project file, `project.bs` (decision 0025, §1).
    ProjectFile,
    /// A `project` declaration (decision 0025, §1): the identifier
    /// `project`, the name and `;`. Outside `project.bs` it is an error.
    ProjectDecl,
    /// The initialization of a module (decision 0026, §1): an optional
    /// `export` (an error), the `init` keyword and a [`Block`](Self::Block)
    /// whose token group holds the contents of a compile-time block.
    InitBlock,
    /// An attribute (decision 0036, §1, §7): two `[` tokens, the path (its
    /// names and `::` tokens), an optional
    /// [`AttributeArgs`](Self::AttributeArgs) node and two `]` tokens, with
    /// trivia allowed between them. It is a child of the declaration or
    /// member that it stands before; a malformed attribute is an
    /// [`ErrorNode`](Self::ErrorNode) there instead.
    Attribute,
    /// The arguments of an attribute (decision 0036, §5): `(`, the
    /// unparsed tokens up to the matching `)`, and `)`. Not supported yet.
    AttributeArgs,
    /// An operator declaration (decision 0032, §5): `[export] infix
    /// operator <> (Joining, left) = join;`. Its contextual words (`infix`,
    /// `prefix`, `postfix`, `operator`, `left`, `right`) are
    /// [`Ident`](Self::Ident) tokens; the symbol is an
    /// [`OperatorSymbol`](Self::OperatorSymbol) node, the group and the
    /// transformer are [`QualifiedName`](Self::QualifiedName) nodes.
    OperatorDecl,
    /// A precedence-group declaration (decision 0032, §6): `[export]
    /// precedence Joining above Additive below Multiplicative;`. The group
    /// lists after `above` and `below` are
    /// [`PrecedenceRelation`](Self::PrecedenceRelation) nodes.
    PrecedenceDecl,
    /// The `above` or `below` of a precedence declaration (an
    /// [`Ident`](Self::Ident) token) and its comma-separated
    /// [`QualifiedName`](Self::QualifiedName)s (decision 0032, §6).
    PrecedenceRelation,
    /// A name or a path that names a precedence group or a transformer in
    /// an operator or precedence declaration (decision 0032, §5, §6):
    /// identifiers separated by `::`.
    QualifiedName,
    /// The symbol of an operator declaration or an operator import: the
    /// token after `operator` with the symbol tokens adjacent to it
    /// (decision 0032, §5).
    OperatorSymbol,
    /// The operator part of an operator import (decision 0033, §10): the
    /// contextual `operator` (an [`Ident`](Self::Ident) token) and an
    /// [`OperatorSymbol`](Self::OperatorSymbol), after the last `::`.
    ImportOperator,
    /// The prelude directive (decision 0033, §8): `prelude = false;`. The
    /// contextual `prelude` is an [`Ident`](Self::Ident) token.
    PreludeDirective,
    /// Tokens that a parsing stage skipped during error recovery.
    ErrorNode,
}

impl SyntaxKind {
    /// Whether tokens of this kind are trivia (whitespace and comments),
    /// which separate tokens but have no syntactic meaning.
    #[must_use]
    pub const fn is_trivia(self) -> bool {
        matches!(
            self,
            Self::Whitespace | Self::LineComment | Self::BlockComment
        )
    }

    /// Whether this is the kind of a CST node rather than of a token.
    #[must_use]
    pub const fn is_node(self) -> bool {
        self as u16 > Self::Error as u16
    }

    /// The kind whose raw value is `raw` (see `From<SyntaxKind> for u16`),
    /// or `None` if there is no such kind.
    #[must_use]
    pub fn from_raw(raw: u16) -> Option<Self> {
        ALL.get(usize::from(raw)).copied()
    }

    /// The stable name of the kind as used in token and CST dumps, e.g.
    /// `"FunctionKw"`.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Whitespace => "Whitespace",
            Self::LineComment => "LineComment",
            Self::BlockComment => "BlockComment",
            Self::Ident => "Ident",
            Self::FunctionKw => "FunctionKw",
            Self::ComptimeKw => "ComptimeKw",
            Self::LetKw => "LetKw",
            Self::UnitKw => "UnitKw",
            Self::UnsafeKw => "UnsafeKw",
            Self::ExternKw => "ExternKw",
            Self::ClassKw => "ClassKw",
            Self::PublicKw => "PublicKw",
            Self::PrivateKw => "PrivateKw",
            Self::ProtectedKw => "ProtectedKw",
            Self::ImportKw => "ImportKw",
            Self::ExportKw => "ExportKw",
            Self::InitKw => "InitKw",
            Self::TrueKw => "TrueKw",
            Self::FalseKw => "FalseKw",
            Self::Underscore => "Underscore",
            Self::IntLiteral => "IntLiteral",
            Self::LParen => "LParen",
            Self::RParen => "RParen",
            Self::LBrace => "LBrace",
            Self::RBrace => "RBrace",
            Self::Comma => "Comma",
            Self::Semicolon => "Semicolon",
            Self::Arrow => "Arrow",
            Self::ColonColon => "ColonColon",
            Self::TokensOpen => "TokensOpen",
            Self::TokensClose => "TokensClose",
            Self::SpliceOpen => "SpliceOpen",
            Self::Punct => "Punct",
            Self::BoundName => "BoundName",
            Self::GroupOpen => "GroupOpen",
            Self::GroupClose => "GroupClose",
            Self::Error => "Error",
            Self::SourceFile => "SourceFile",
            Self::Function => "Function",
            Self::ComptimeBlock => "ComptimeBlock",
            Self::ExternDecl => "ExternDecl",
            Self::Class => "Class",
            Self::ClassBody => "ClassBody",
            Self::Field => "Field",
            Self::ParameterList => "ParameterList",
            Self::Parameter => "Parameter",
            Self::ReturnType => "ReturnType",
            Self::TypeName => "TypeName",
            Self::TypeExpr => "TypeExpr",
            Self::Block => "Block",
            Self::TokenGroup => "TokenGroup",
            Self::ComptimeLet => "ComptimeLet",
            Self::ExprStmt => "ExprStmt",
            Self::Literal => "Literal",
            Self::UnitLiteral => "UnitLiteral",
            Self::NameRef => "NameRef",
            Self::Call => "Call",
            Self::ArgumentList => "ArgumentList",
            Self::Path => "Path",
            Self::ClassExpr => "ClassExpr",
            Self::ComptimeExpr => "ComptimeExpr",
            Self::ParenExpr => "ParenExpr",
            Self::OperandGroup => "OperandGroup",
            Self::Expansion => "Expansion",
            Self::InfixExpr => "InfixExpr",
            Self::PrefixExpr => "PrefixExpr",
            Self::UnsafeBlock => "UnsafeBlock",
            Self::TokenSequence => "TokenSequence",
            Self::Splice => "Splice",
            Self::MarkedPath => "MarkedPath",
            Self::ImportDecl => "ImportDecl",
            Self::ProjectFile => "ProjectFile",
            Self::ProjectDecl => "ProjectDecl",
            Self::InitBlock => "InitBlock",
            Self::Attribute => "Attribute",
            Self::AttributeArgs => "AttributeArgs",
            Self::OperatorDecl => "OperatorDecl",
            Self::PrecedenceDecl => "PrecedenceDecl",
            Self::PrecedenceRelation => "PrecedenceRelation",
            Self::QualifiedName => "QualifiedName",
            Self::OperatorSymbol => "OperatorSymbol",
            Self::ImportOperator => "ImportOperator",
            Self::PreludeDirective => "PreludeDirective",
            Self::ErrorNode => "ErrorNode",
        }
    }
}

/// All kinds in declaration order, i.e. indexed by their raw value.
const ALL: [SyntaxKind; 84] = [
    SyntaxKind::Whitespace,
    SyntaxKind::LineComment,
    SyntaxKind::BlockComment,
    SyntaxKind::Ident,
    SyntaxKind::FunctionKw,
    SyntaxKind::ComptimeKw,
    SyntaxKind::LetKw,
    SyntaxKind::UnitKw,
    SyntaxKind::UnsafeKw,
    SyntaxKind::ExternKw,
    SyntaxKind::ClassKw,
    SyntaxKind::PublicKw,
    SyntaxKind::PrivateKw,
    SyntaxKind::ProtectedKw,
    SyntaxKind::ImportKw,
    SyntaxKind::ExportKw,
    SyntaxKind::InitKw,
    SyntaxKind::TrueKw,
    SyntaxKind::FalseKw,
    SyntaxKind::Underscore,
    SyntaxKind::IntLiteral,
    SyntaxKind::LParen,
    SyntaxKind::RParen,
    SyntaxKind::LBrace,
    SyntaxKind::RBrace,
    SyntaxKind::Comma,
    SyntaxKind::Semicolon,
    SyntaxKind::Arrow,
    SyntaxKind::ColonColon,
    SyntaxKind::TokensOpen,
    SyntaxKind::TokensClose,
    SyntaxKind::SpliceOpen,
    SyntaxKind::Punct,
    SyntaxKind::BoundName,
    SyntaxKind::GroupOpen,
    SyntaxKind::GroupClose,
    SyntaxKind::Error,
    SyntaxKind::SourceFile,
    SyntaxKind::Function,
    SyntaxKind::ComptimeBlock,
    SyntaxKind::ExternDecl,
    SyntaxKind::Class,
    SyntaxKind::ClassBody,
    SyntaxKind::Field,
    SyntaxKind::ParameterList,
    SyntaxKind::Parameter,
    SyntaxKind::ReturnType,
    SyntaxKind::TypeName,
    SyntaxKind::TypeExpr,
    SyntaxKind::Block,
    SyntaxKind::TokenGroup,
    SyntaxKind::ComptimeLet,
    SyntaxKind::ExprStmt,
    SyntaxKind::Literal,
    SyntaxKind::UnitLiteral,
    SyntaxKind::NameRef,
    SyntaxKind::Call,
    SyntaxKind::ArgumentList,
    SyntaxKind::Path,
    SyntaxKind::ClassExpr,
    SyntaxKind::ComptimeExpr,
    SyntaxKind::ParenExpr,
    SyntaxKind::OperandGroup,
    SyntaxKind::Expansion,
    SyntaxKind::InfixExpr,
    SyntaxKind::PrefixExpr,
    SyntaxKind::UnsafeBlock,
    SyntaxKind::TokenSequence,
    SyntaxKind::Splice,
    SyntaxKind::MarkedPath,
    SyntaxKind::ImportDecl,
    SyntaxKind::ProjectFile,
    SyntaxKind::ProjectDecl,
    SyntaxKind::InitBlock,
    SyntaxKind::Attribute,
    SyntaxKind::AttributeArgs,
    SyntaxKind::OperatorDecl,
    SyntaxKind::PrecedenceDecl,
    SyntaxKind::PrecedenceRelation,
    SyntaxKind::QualifiedName,
    SyntaxKind::OperatorSymbol,
    SyntaxKind::ImportOperator,
    SyntaxKind::PreludeDirective,
    SyntaxKind::ErrorNode,
];

impl From<SyntaxKind> for u16 {
    fn from(kind: SyntaxKind) -> Self {
        kind as Self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn raw_kinds_are_dense_from_zero() {
        for (index, kind) in ALL.into_iter().enumerate() {
            assert_eq!(usize::from(u16::from(kind)), index, "{kind:?}");
        }
    }

    #[test]
    fn names_match_variant_names() {
        for kind in ALL {
            assert_eq!(kind.name(), format!("{kind:?}"));
        }
    }

    #[test]
    fn raw_kinds_round_trip() {
        for kind in ALL {
            assert_eq!(SyntaxKind::from_raw(u16::from(kind)), Some(kind));
        }
        assert_eq!(SyntaxKind::from_raw(84), None);
        assert_eq!(SyntaxKind::from_raw(u16::MAX), None);
    }

    #[test]
    fn node_kinds_follow_the_token_kinds() {
        let nodes: Vec<_> = ALL.into_iter().filter(|kind| kind.is_node()).collect();
        assert_eq!(
            nodes,
            [
                SyntaxKind::SourceFile,
                SyntaxKind::Function,
                SyntaxKind::ComptimeBlock,
                SyntaxKind::ExternDecl,
                SyntaxKind::Class,
                SyntaxKind::ClassBody,
                SyntaxKind::Field,
                SyntaxKind::ParameterList,
                SyntaxKind::Parameter,
                SyntaxKind::ReturnType,
                SyntaxKind::TypeName,
                SyntaxKind::TypeExpr,
                SyntaxKind::Block,
                SyntaxKind::TokenGroup,
                SyntaxKind::ComptimeLet,
                SyntaxKind::ExprStmt,
                SyntaxKind::Literal,
                SyntaxKind::UnitLiteral,
                SyntaxKind::NameRef,
                SyntaxKind::Call,
                SyntaxKind::ArgumentList,
                SyntaxKind::Path,
                SyntaxKind::ClassExpr,
                SyntaxKind::ComptimeExpr,
                SyntaxKind::ParenExpr,
                SyntaxKind::OperandGroup,
                SyntaxKind::Expansion,
                SyntaxKind::InfixExpr,
                SyntaxKind::PrefixExpr,
                SyntaxKind::UnsafeBlock,
                SyntaxKind::TokenSequence,
                SyntaxKind::Splice,
                SyntaxKind::MarkedPath,
                SyntaxKind::ImportDecl,
                SyntaxKind::ProjectFile,
                SyntaxKind::ProjectDecl,
                SyntaxKind::InitBlock,
                SyntaxKind::Attribute,
                SyntaxKind::AttributeArgs,
                SyntaxKind::OperatorDecl,
                SyntaxKind::PrecedenceDecl,
                SyntaxKind::PrecedenceRelation,
                SyntaxKind::QualifiedName,
                SyntaxKind::OperatorSymbol,
                SyntaxKind::ImportOperator,
                SyntaxKind::PreludeDirective,
                SyntaxKind::ErrorNode,
            ]
        );
    }

    #[test]
    fn only_whitespace_and_comments_are_trivia() {
        let trivia: Vec<_> = ALL.into_iter().filter(|kind| kind.is_trivia()).collect();
        assert_eq!(
            trivia,
            [
                SyntaxKind::Whitespace,
                SyntaxKind::LineComment,
                SyntaxKind::BlockComment
            ]
        );
    }
}
