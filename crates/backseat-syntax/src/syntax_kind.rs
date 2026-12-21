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
    /// `` `{ ``, a backtick directly followed by `{`, which opens a
    /// token-sequence literal (decision 0016, §1).
    TokensOpen,
    /// `` }` ``, a `}` directly followed by a backtick, which closes a
    /// token-sequence literal (decision 0016, §1).
    TokensClose,
    /// A single ASCII symbol character without a meaning of its own, e.g.
    /// `+` or `=`.
    Punct,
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
    /// The parameter list of a function or extern declaration: `(`, the
    /// [parameters](Self::Parameter) separated by `,` (with an optional
    /// trailing `,`), and `)`.
    ParameterList,
    /// A parameter (decision 0017, §2): its name, `:` (a
    /// [`Punct`](Self::Punct) token) and its [type](Self::TypeName).
    Parameter,
    /// The return type of a function declaration: `~>` and the type.
    ReturnType,
    /// A type expression, which is a single identifier in Milestone 1.
    TypeName,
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
    /// A compile-time expression: `comptime` followed by its operand.
    ComptimeExpr,
    /// An unsafe block, an expression (decision 0017, §5): the `unsafe`
    /// keyword followed by a [`Block`](Self::Block) whose token group holds
    /// the parsed statements and tail expression.
    UnsafeBlock,
    /// A token-sequence literal: `` `{ ``, the unparsed tokens (including
    /// trivia) and the matching `` }` `` (decision 0016, §1).
    TokenSequence,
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
            Self::Underscore => "Underscore",
            Self::IntLiteral => "IntLiteral",
            Self::LParen => "LParen",
            Self::RParen => "RParen",
            Self::LBrace => "LBrace",
            Self::RBrace => "RBrace",
            Self::Comma => "Comma",
            Self::Semicolon => "Semicolon",
            Self::Arrow => "Arrow",
            Self::TokensOpen => "TokensOpen",
            Self::TokensClose => "TokensClose",
            Self::Punct => "Punct",
            Self::Error => "Error",
            Self::SourceFile => "SourceFile",
            Self::Function => "Function",
            Self::ComptimeBlock => "ComptimeBlock",
            Self::ExternDecl => "ExternDecl",
            Self::ParameterList => "ParameterList",
            Self::Parameter => "Parameter",
            Self::ReturnType => "ReturnType",
            Self::TypeName => "TypeName",
            Self::Block => "Block",
            Self::TokenGroup => "TokenGroup",
            Self::ComptimeLet => "ComptimeLet",
            Self::ExprStmt => "ExprStmt",
            Self::Literal => "Literal",
            Self::UnitLiteral => "UnitLiteral",
            Self::NameRef => "NameRef",
            Self::Call => "Call",
            Self::ArgumentList => "ArgumentList",
            Self::ComptimeExpr => "ComptimeExpr",
            Self::UnsafeBlock => "UnsafeBlock",
            Self::TokenSequence => "TokenSequence",
            Self::ErrorNode => "ErrorNode",
        }
    }
}

/// All kinds in declaration order, i.e. indexed by their raw value.
const ALL: [SyntaxKind; 44] = [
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
    SyntaxKind::Underscore,
    SyntaxKind::IntLiteral,
    SyntaxKind::LParen,
    SyntaxKind::RParen,
    SyntaxKind::LBrace,
    SyntaxKind::RBrace,
    SyntaxKind::Comma,
    SyntaxKind::Semicolon,
    SyntaxKind::Arrow,
    SyntaxKind::TokensOpen,
    SyntaxKind::TokensClose,
    SyntaxKind::Punct,
    SyntaxKind::Error,
    SyntaxKind::SourceFile,
    SyntaxKind::Function,
    SyntaxKind::ComptimeBlock,
    SyntaxKind::ExternDecl,
    SyntaxKind::ParameterList,
    SyntaxKind::Parameter,
    SyntaxKind::ReturnType,
    SyntaxKind::TypeName,
    SyntaxKind::Block,
    SyntaxKind::TokenGroup,
    SyntaxKind::ComptimeLet,
    SyntaxKind::ExprStmt,
    SyntaxKind::Literal,
    SyntaxKind::UnitLiteral,
    SyntaxKind::NameRef,
    SyntaxKind::Call,
    SyntaxKind::ArgumentList,
    SyntaxKind::ComptimeExpr,
    SyntaxKind::UnsafeBlock,
    SyntaxKind::TokenSequence,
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
        assert_eq!(SyntaxKind::from_raw(44), None);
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
                SyntaxKind::ParameterList,
                SyntaxKind::Parameter,
                SyntaxKind::ReturnType,
                SyntaxKind::TypeName,
                SyntaxKind::Block,
                SyntaxKind::TokenGroup,
                SyntaxKind::ComptimeLet,
                SyntaxKind::ExprStmt,
                SyntaxKind::Literal,
                SyntaxKind::UnitLiteral,
                SyntaxKind::NameRef,
                SyntaxKind::Call,
                SyntaxKind::ArgumentList,
                SyntaxKind::ComptimeExpr,
                SyntaxKind::UnsafeBlock,
                SyntaxKind::TokenSequence,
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
