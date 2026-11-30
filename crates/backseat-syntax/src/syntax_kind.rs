//! The kinds of tokens (and, later, CST nodes).

/// The kind of a token produced by the [lexer](crate::lex).
///
/// The enum is `#[repr(u16)]` with dense discriminants starting at `0`, so
/// that the structural parser can extend it with CST node kinds and convert
/// it to and from Rowan's raw `u16` kind. The variants correspond to the
/// token kinds of decision 0005, §8.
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
    /// An identifier other than `function` and `_`.
    Ident,
    /// The keyword `function`.
    FunctionKw,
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
    /// `~>`
    Arrow,
    /// A single ASCII symbol character without a meaning of its own, e.g.
    /// `+` or `;`.
    Punct,
    /// A maximal run of unexpected characters, a lone `\r` (not followed
    /// by `\n`) or a byte order mark at the start of the file.
    Error,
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

    /// The stable name of the kind as used in token dumps, e.g.
    /// `"FunctionKw"`.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Whitespace => "Whitespace",
            Self::LineComment => "LineComment",
            Self::BlockComment => "BlockComment",
            Self::Ident => "Ident",
            Self::FunctionKw => "FunctionKw",
            Self::Underscore => "Underscore",
            Self::IntLiteral => "IntLiteral",
            Self::LParen => "LParen",
            Self::RParen => "RParen",
            Self::LBrace => "LBrace",
            Self::RBrace => "RBrace",
            Self::Comma => "Comma",
            Self::Arrow => "Arrow",
            Self::Punct => "Punct",
            Self::Error => "Error",
        }
    }
}

impl From<SyntaxKind> for u16 {
    fn from(kind: SyntaxKind) -> Self {
        kind as Self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// All kinds in declaration order.
    const ALL: [SyntaxKind; 15] = [
        SyntaxKind::Whitespace,
        SyntaxKind::LineComment,
        SyntaxKind::BlockComment,
        SyntaxKind::Ident,
        SyntaxKind::FunctionKw,
        SyntaxKind::Underscore,
        SyntaxKind::IntLiteral,
        SyntaxKind::LParen,
        SyntaxKind::RParen,
        SyntaxKind::LBrace,
        SyntaxKind::RBrace,
        SyntaxKind::Comma,
        SyntaxKind::Arrow,
        SyntaxKind::Punct,
        SyntaxKind::Error,
    ];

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
