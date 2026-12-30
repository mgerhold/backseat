//! The handwritten lexer.

use std::fmt::Write as _;

use backseat_base::{FileId, Span, TextRange, TextSize};
use backseat_diagnostics::{Diagnostic, Diagnostics};
use unicode_normalization::UnicodeNormalization as _;

use crate::SyntaxKind;
use crate::codes;
use crate::literal::{self, Malformed};

/// The byte order mark U+FEFF.
const BYTE_ORDER_MARK: char = '\u{FEFF}';

/// A token: its kind and its byte range in the source text.
///
/// Tokens do not store their text; it is obtained from the source text with
/// [`Lexed::token_text`].
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Token {
    /// The kind of the token.
    kind: SyntaxKind,
    /// The byte range of the token in the source text.
    range: TextRange,
}

impl Token {
    /// Creates a token of `kind` covering `range`.
    #[must_use]
    pub const fn new(kind: SyntaxKind, range: TextRange) -> Self {
        Self { kind, range }
    }

    /// The kind of the token.
    #[must_use]
    pub const fn kind(self) -> SyntaxKind {
        self.kind
    }

    /// The byte range of the token in the source text.
    #[must_use]
    pub const fn range(self) -> TextRange {
        self.range
    }
}

/// The result of lexing a source text: the tokens and the lexical
/// diagnostics.
#[derive(Clone, Debug)]
pub struct Lexed<'src> {
    /// The lexed source text.
    text: &'src str,
    /// The tokens in source order. They are non-empty and contiguous, and
    /// together cover the whole text.
    tokens: Vec<Token>,
    /// The lexical diagnostics in source order of their detection.
    diagnostics: Diagnostics,
}

impl<'src> Lexed<'src> {
    /// The tokens `tokens` of `text`, lexed before, without lexical
    /// diagnostics: they were reported when the tokens were lexed. The
    /// tokens must cover `text` as [`tokens`](Self::tokens) describes.
    pub(crate) fn from_tokens(text: &'src str, tokens: Vec<Token>) -> Self {
        Self {
            text,
            tokens,
            diagnostics: Diagnostics::new(),
        }
    }

    /// The lexed source text.
    #[must_use]
    pub const fn text(&self) -> &'src str {
        self.text
    }

    /// The tokens in source order.
    ///
    /// Every token is non-empty, each token starts where the previous one
    /// ends, the first starts at offset `0` and the last ends at the end of
    /// the text. Concatenating the texts of all tokens therefore gives back
    /// the source text exactly.
    #[must_use]
    pub fn tokens(&self) -> &[Token] {
        &self.tokens
    }

    /// The lexical diagnostics. All of them are errors with a primary label.
    #[must_use]
    pub const fn diagnostics(&self) -> &Diagnostics {
        &self.diagnostics
    }

    /// The text of `token`, which must be one of [`tokens`](Self::tokens).
    ///
    /// Returns the empty string if the token's range does not lie within the
    /// source text.
    #[must_use]
    pub fn token_text(&self, token: Token) -> &'src str {
        self.text
            .get(std::ops::Range::<usize>::from(token.range()))
            .unwrap_or_default()
    }

    /// A deterministic, human-readable dump of the tokens, one line per
    /// token, each of the form `Kind@start..end "text"`, e.g.
    /// `FunctionKw@0..8 "function"`.
    ///
    /// Offsets are byte offsets. The text is enclosed in double quotes; `"`
    /// and `\` are escaped with a backslash, tab, `\n` and `\r` as `\t`, `\n`
    /// and `\r`, and invisible or easily confused characters (control
    /// characters, whitespace other than space, bidirectional formatting
    /// characters, zero-width characters and the byte order mark) as
    /// `\u{XXXX}`. All other characters appear unchanged.
    #[must_use]
    pub fn dump(&self) -> String {
        let mut dump = String::new();
        for &token in &self.tokens {
            let _ = writeln!(
                dump,
                "{}@{}..{} \"{}\"",
                token.kind().name(),
                u32::from(token.range().start()),
                u32::from(token.range().end()),
                escape(self.token_text(token))
            );
        }
        dump
    }
}

/// Error returned when a source text cannot be lexed.
#[derive(Clone, Copy, PartialEq, Eq, Debug, thiserror::Error)]
#[error("the source text is {len} bytes long, but at most {max} bytes are supported", max = u32::MAX)]
pub struct TextTooLargeError {
    /// The length of the rejected text in bytes.
    len: usize,
}

impl TextTooLargeError {
    /// The error for a text of `len` bytes.
    pub(crate) const fn new(len: usize) -> Self {
        Self { len }
    }

    /// The length of the rejected text in bytes.
    #[must_use]
    pub const fn text_len(self) -> usize {
        self.len
    }
}

/// Splits `text`, the text of the file `file`, into tokens and reports
/// lexical errors as diagnostics whose spans refer to `file`.
///
/// Lexing never fails on invalid input: every input, valid or not, is split
/// into tokens whose concatenated texts equal the input, and every lexical
/// error is reported as an error diagnostic while lexing continues. The rules
/// are those of decision 0005; see the [crate documentation](crate).
///
/// # Errors
///
/// Returns a [`TextTooLargeError`] if `text` is longer than `u32::MAX`
/// bytes, the maximum size of a source file (offsets are `u32`).
pub fn lex(file: FileId, text: &str) -> Result<Lexed<'_>, TextTooLargeError> {
    if u32::try_from(text.len()).is_err() {
        return Err(TextTooLargeError { len: text.len() });
    }
    let mut lexer = Lexer {
        file,
        text,
        position: 0,
        tokens: Vec::new(),
        diagnostics: Diagnostics::new(),
    };
    lexer.run();
    Ok(Lexed {
        text,
        tokens: lexer.tokens,
        diagnostics: lexer.diagnostics,
    })
}

/// The state of the lexer while it lexes one text.
struct Lexer<'src> {
    /// The file of the text, used for diagnostic spans.
    file: FileId,
    /// The text to lex; at most `u32::MAX` bytes long.
    text: &'src str,
    /// The byte offset of the next character.
    position: usize,
    /// The tokens produced so far.
    tokens: Vec<Token>,
    /// The diagnostics reported so far.
    diagnostics: Diagnostics,
}

impl Lexer<'_> {
    /// Lexes the whole text.
    fn run(&mut self) {
        if self.peek() == Some(BYTE_ORDER_MARK) {
            self.bump();
            self.error(
                Diagnostic::error("byte order mark is not allowed")
                    .with_code(codes::BYTE_ORDER_MARK)
                    .with_help("save the file as UTF-8 without a byte order mark"),
                0..self.position,
                "byte order mark",
            );
            self.push(SyntaxKind::Error, 0);
        }
        while let Some(c) = self.peek() {
            let start = self.position;
            let kind = self.token(c);
            self.push(kind, start);
        }
    }

    /// Lexes one token that starts with `c` at the current position and
    /// returns its kind.
    fn token(&mut self, c: char) -> SyntaxKind {
        let next = self.peek_second();
        match (c, next) {
            (' ' | '\t' | '\n', _) | ('\r', Some('\n')) => {
                self.whitespace();
                SyntaxKind::Whitespace
            }
            ('/', Some('/')) => {
                self.line_comment();
                SyntaxKind::LineComment
            }
            ('/', Some('*')) => {
                self.block_comment();
                SyntaxKind::BlockComment
            }
            ('~', Some('>')) => {
                self.bump();
                self.bump();
                SyntaxKind::Arrow
            }
            // Longest match (decision 0016, §1): no trivia may come between
            // the two characters of a token-sequence delimiter.
            ('`', Some('{')) => {
                self.bump();
                self.bump();
                SyntaxKind::TokensOpen
            }
            ('}', Some('`')) => {
                self.bump();
                self.bump();
                SyntaxKind::TokensClose
            }
            // Longest match (decision 0020, §8): `:::` is `::` followed by
            // `:`.
            (':', Some(':')) => {
                self.bump();
                self.bump();
                SyntaxKind::ColonColon
            }
            // Longest match without trivia inside (decision 0021, §3): `$ (`
            // is a `$` and a `(`, not a splice.
            ('$', Some('(')) => {
                self.bump();
                self.bump();
                SyntaxKind::SpliceOpen
            }
            // Maximal runs (decision 0032, §1): the fixed tokens above are
            // matched first, and a run ends where one of them would begin.
            _ if is_run_character(c) => {
                self.operator_run();
                SyntaxKind::Punct
            }
            ('\r', _) => {
                self.bump();
                self.lone_carriage_return(self.position - 1);
                SyntaxKind::Error
            }
            ('0'..='9', _) => {
                self.integer_literal();
                SyntaxKind::IntLiteral
            }
            _ if starts_identifier(c) => self.identifier(),
            _ => {
                self.bump();
                match c {
                    '(' => SyntaxKind::LParen,
                    ')' => SyntaxKind::RParen,
                    '{' => SyntaxKind::LBrace,
                    '}' => SyntaxKind::RBrace,
                    ',' => SyntaxKind::Comma,
                    ';' => SyntaxKind::Semicolon,
                    _ if c.is_ascii_punctuation() => SyntaxKind::Punct,
                    _ => {
                        self.unexpected_characters(c);
                        SyntaxKind::Error
                    }
                }
            }
        }
    }

    /// Lexes a maximal run of run characters (decision 0032, §1), starting
    /// at its first character, which starts no fixed token. The run ends
    /// before the first character that is no run character or that starts
    /// a fixed token (`//`, `/*`, `~>` or `::`).
    fn operator_run(&mut self) {
        self.bump();
        while let Some(c) = self.peek()
            && is_run_character(c)
            && !starts_fixed_token(c, self.peek_second())
        {
            self.bump();
        }
    }

    /// Lexes a maximal run of whitespace.
    fn whitespace(&mut self) {
        loop {
            match (self.peek(), self.peek_second()) {
                (Some(' ' | '\t' | '\n'), _) => self.bump(),
                (Some('\r'), Some('\n')) => {
                    self.bump();
                    self.bump();
                }
                _ => break,
            }
        }
    }

    /// Lexes a line comment, starting at its `//`.
    fn line_comment(&mut self) {
        self.bump();
        self.bump();
        loop {
            match (self.peek(), self.peek_second()) {
                (None | Some('\n'), _) | (Some('\r'), Some('\n')) => break,
                (Some(c), _) => self.comment_character(c),
            }
        }
    }

    /// Lexes a nesting block comment, starting at its `/*`.
    fn block_comment(&mut self) {
        let start = self.position;
        self.bump();
        self.bump();
        let mut depth = 1_usize;
        loop {
            match (self.peek(), self.peek_second()) {
                (None, _) => {
                    self.error(
                        Diagnostic::error("unterminated block comment")
                            .with_code(codes::UNTERMINATED_BLOCK_COMMENT)
                            .with_help("close the comment with `*/`"),
                        start..start + 2,
                        "this comment is never closed",
                    );
                    break;
                }
                (Some('/'), Some('*')) => {
                    self.bump();
                    self.bump();
                    depth += 1;
                }
                (Some('*'), Some('/')) => {
                    self.bump();
                    self.bump();
                    depth -= 1;
                    if depth == 0 {
                        break;
                    }
                }
                (Some(c), _) => self.comment_character(c),
            }
        }
    }

    /// Consumes the character `c` inside a comment and reports it if it is
    /// a lone `\r` or a bidirectional formatting character.
    fn comment_character(&mut self, c: char) {
        let start = self.position;
        let lone_carriage_return = c == '\r' && self.peek_second() != Some('\n');
        self.bump();
        if lone_carriage_return {
            self.lone_carriage_return(start);
        } else if is_bidi_formatting(c) {
            self.error(
                Diagnostic::error(format!(
                    "bidirectional formatting character {} in a comment",
                    code_point(c)
                ))
                .with_code(codes::BIDIRECTIONAL_FORMATTING_CHARACTER)
                .with_note(
                    "bidirectional formatting characters can make source text appear \
                     different from how the compiler reads it (CVE-2021-42574)",
                ),
                start..self.position,
                "invisible formatting character",
            );
        }
    }

    /// Reports the lone `\r` at byte offset `start`, which has already been
    /// consumed. The message is the same inside and outside comments.
    fn lone_carriage_return(&mut self, start: usize) {
        self.error(
            Diagnostic::error("lone carriage return; use `\\n` or `\\r\\n` line endings")
                .with_code(codes::LONE_CARRIAGE_RETURN)
                .with_help(
                    "a carriage return (U+000D) is only allowed directly before a line feed \
                     (U+000A)",
                ),
            start..start + 1,
            "carriage return without a line feed",
        );
    }

    /// Lexes an identifier, a keyword or `_`, and returns its kind.
    fn identifier(&mut self) -> SyntaxKind {
        let start = self.position;
        self.bump();
        self.bump_while(unicode_ident::is_xid_continue);
        let text = self.text_from(start);
        match text {
            "function" => SyntaxKind::FunctionKw,
            "comptime" => SyntaxKind::ComptimeKw,
            "let" => SyntaxKind::LetKw,
            "unit" => SyntaxKind::UnitKw,
            "unsafe" => SyntaxKind::UnsafeKw,
            "extern" => SyntaxKind::ExternKw,
            "class" => SyntaxKind::ClassKw,
            "public" => SyntaxKind::PublicKw,
            "private" => SyntaxKind::PrivateKw,
            "protected" => SyntaxKind::ProtectedKw,
            "import" => SyntaxKind::ImportKw,
            "export" => SyntaxKind::ExportKw,
            "init" => SyntaxKind::InitKw,
            "true" => SyntaxKind::TrueKw,
            "false" => SyntaxKind::FalseKw,
            "_" => SyntaxKind::Underscore,
            _ => {
                if !unicode_normalization::is_nfc(text) {
                    let nfc: String = text.nfc().collect();
                    self.error(
                        Diagnostic::error(format!(
                            "identifier `{text}` is not in Unicode Normalization Form C"
                        ))
                        .with_code(codes::IDENTIFIER_NOT_NFC)
                        .with_help(format!(
                            "write it in its NFC form `{nfc}` ({})",
                            code_points(&nfc)
                        ))
                        .with_note(format!("it is written as {}", code_points(text))),
                        start..self.position,
                        "not in NFC",
                    );
                }
                SyntaxKind::Ident
            }
        }
    }

    /// Lexes an integer literal token and reports its first problem, if any.
    fn integer_literal(&mut self) {
        let start = self.position;
        self.bump();
        self.bump_while(unicode_ident::is_xid_continue);
        let text = self.text_from(start);
        let Some(malformed) = literal::check(text) else {
            return;
        };
        let (diagnostic, range, label) = match malformed {
            Malformed::UppercasePrefix { range } => {
                let prefix = text.get(range.clone()).unwrap_or_default();
                (
                    Diagnostic::error(format!(
                        "uppercase prefix `{prefix}`; use `{}`",
                        prefix.to_ascii_lowercase()
                    )),
                    range,
                    "uppercase prefix".to_owned(),
                )
            }
            Malformed::MissingDigits { range } => {
                let prefix = text.get(range.clone()).unwrap_or_default();
                (
                    Diagnostic::error(format!("missing digits after `{prefix}`")),
                    range,
                    "expected digits after this prefix".to_owned(),
                )
            }
            Malformed::Separator { range } => (
                Diagnostic::error("`_` is only allowed between digits"),
                range,
                "misplaced `_`".to_owned(),
            ),
            Malformed::LeadingZeros { range, digits } => {
                let message = "leading zeros are not allowed in decimal literals";
                let diagnostic = if digits != "0" && digits.chars().all(|c| matches!(c, '0'..='7'))
                {
                    Diagnostic::error(format!("{message}; use `0o{digits}` for an octal value"))
                        .with_help(format!("use `{digits}` for a decimal value"))
                } else {
                    Diagnostic::error(message).with_help(format!("use `{digits}` instead"))
                };
                (diagnostic, range, "leading zeros".to_owned())
            }
            Malformed::InvalidDigit { range, digit, base } => (
                Diagnostic::error(format!(
                    "invalid digit `{digit}` in {} literal",
                    base.name()
                )),
                range,
                format!("not a {} digit", base.name()),
            ),
            Malformed::Suffix { range } => (
                // A later decision may introduce suffixes (decision 0005, §6).
                Diagnostic::error("integer literal suffixes are not supported")
                    .with_code(codes::NOT_SUPPORTED_YET),
                range,
                "unsupported suffix".to_owned(),
            ),
        };
        let diagnostic = if diagnostic.code().is_some() {
            diagnostic
        } else {
            diagnostic.with_code(codes::MALFORMED_INTEGER_LITERAL)
        };
        self.error(diagnostic, start + range.start..start + range.end, label);
    }

    /// Consumes a maximal run of unexpected characters whose first
    /// character `first` has already been consumed, and reports it.
    fn unexpected_characters(&mut self, first: char) {
        let start = self.position - first.len_utf8();
        let mut other_whitespace = is_other_whitespace(first);
        let mut count = 1_usize;
        while let Some(c) = self.peek() {
            if starts_token(c) {
                break;
            }
            other_whitespace |= is_other_whitespace(c);
            count += 1;
            self.bump();
        }
        let text = self.text_from(start);
        let message = if count == 1 {
            format!("unexpected character {}", describe(first))
        } else {
            format!("unexpected characters {}", describe_run(text))
        };
        let mut diagnostic = Diagnostic::error(message).with_code(codes::UNEXPECTED_CHARACTER);
        if other_whitespace {
            diagnostic = diagnostic
                .with_help("only space, tab, `\\n` and `\\r\\n` are whitespace in Backseat source");
        }
        self.error(
            diagnostic,
            start..self.position,
            "not allowed outside comments",
        );
    }

    /// The character at the current position.
    fn peek(&self) -> Option<char> {
        self.rest().chars().next()
    }

    /// The character after the one at the current position.
    fn peek_second(&self) -> Option<char> {
        let mut chars = self.rest().chars();
        chars.next();
        chars.next()
    }

    /// The text from the current position to the end.
    fn rest(&self) -> &str {
        self.text.get(self.position..).unwrap_or_default()
    }

    /// The text from byte offset `start` to the current position.
    fn text_from(&self, start: usize) -> &str {
        self.text.get(start..self.position).unwrap_or_default()
    }

    /// Consumes the character at the current position, if any.
    fn bump(&mut self) {
        if let Some(c) = self.peek() {
            self.position += c.len_utf8();
        }
    }

    /// Consumes characters as long as they satisfy `predicate`.
    fn bump_while(&mut self, predicate: impl Fn(char) -> bool) {
        while self.peek().is_some_and(&predicate) {
            self.bump();
        }
    }

    /// Appends a token of `kind` from byte offset `start` to the current
    /// position.
    fn push(&mut self, kind: SyntaxKind, start: usize) {
        self.tokens
            .push(Token::new(kind, text_range(start..self.position)));
    }

    /// Reports `diagnostic` with its primary label on the byte range
    /// `range`, with the label text `label`.
    fn error(
        &mut self,
        diagnostic: Diagnostic,
        range: std::ops::Range<usize>,
        label: impl Into<String>,
    ) {
        let span = Span::new(self.file, text_range(range));
        self.diagnostics
            .push(diagnostic.with_primary_label_message(span, label));
    }
}

/// Converts a byte range of the lexed text into a [`TextRange`].
///
/// [`lex`] rejects texts longer than `u32::MAX` bytes, so the conversion is
/// lossless.
fn text_range(range: std::ops::Range<usize>) -> TextRange {
    let offset = |offset: usize| TextSize::new(u32::try_from(offset).unwrap_or(u32::MAX));
    TextRange::new(offset(range.start), offset(range.end))
}

/// Whether `c` can start an identifier (`XID_Start` or `_`).
fn starts_identifier(c: char) -> bool {
    c == '_' || unicode_ident::is_xid_start(c)
}

/// Whether `c` is a run character (decision 0032, §1): one of
/// `+ - * / % < > = & | ^ ~ :`. Adjacent run characters form one
/// [`SyntaxKind::Punct`] token; every other ASCII symbol character is a
/// one-character token that is never combined.
pub(crate) const fn is_run_character(c: char) -> bool {
    matches!(
        c,
        '+' | '-' | '*' | '/' | '%' | '<' | '>' | '=' | '&' | '|' | '^' | '~' | ':'
    )
}

/// Whether the character `c`, followed by `next`, starts one of the fixed
/// tokens that contain run characters: a comment (`//`, `/*`), `~>` or
/// `::`. A run ends where one of them begins (decision 0032, §1).
const fn starts_fixed_token(c: char, next: Option<char>) -> bool {
    matches!(
        (c, next),
        ('/', Some('/' | '*')) | ('~', Some('>')) | (':', Some(':'))
    )
}

/// Whether the character `c` starts a token other than an unexpected
/// character, i.e. ends a run of unexpected characters.
fn starts_token(c: char) -> bool {
    match c {
        // A `\r` is either part of whitespace or a lone `\r`, which is its
        // own token.
        ' ' | '\t' | '\n' | '\r' => true,
        _ => c.is_ascii_alphanumeric() || c.is_ascii_punctuation() || starts_identifier(c),
    }
}

/// Whether `c` is a bidirectional formatting character (U+202A–U+202E,
/// U+2066–U+2069).
const fn is_bidi_formatting(c: char) -> bool {
    matches!(c, '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}')
}

/// Whether `c` has the Unicode `White_Space` or `Pattern_White_Space`
/// property. Of these, only space, tab, `\n` and `\r` (in `\r\n`) are
/// whitespace in Backseat.
const fn is_unicode_whitespace(c: char) -> bool {
    matches!(
        c,
        '\u{0009}'..='\u{000D}'
            | '\u{0020}'
            | '\u{0085}'
            | '\u{00A0}'
            | '\u{1680}'
            | '\u{2000}'..='\u{200A}'
            | '\u{200E}'
            | '\u{200F}'
            | '\u{2028}'
            | '\u{2029}'
            | '\u{202F}'
            | '\u{205F}'
            | '\u{3000}'
    )
}

/// Whether `c` is a Unicode whitespace character that is not whitespace in
/// Backseat in any context (`\r` is whitespace in `\r\n`).
const fn is_other_whitespace(c: char) -> bool {
    !matches!(c, ' ' | '\t' | '\n' | '\r') && is_unicode_whitespace(c)
}

/// Whether `c` is shown as an escape in messages and dumps because it is
/// invisible or easily confused: control characters, whitespace other than
/// space, bidirectional formatting characters, zero-width characters and the
/// byte order mark.
const fn is_invisible(c: char) -> bool {
    c.is_control()
        || (c != ' ' && is_unicode_whitespace(c))
        || is_bidi_formatting(c)
        || matches!(c, '\u{200B}'..='\u{200D}' | '\u{2060}'..='\u{2064}' | BYTE_ORDER_MARK)
}

/// The code point of `c` in the form `U+20AC`.
fn code_point(c: char) -> String {
    format!("U+{:04X}", u32::from(c))
}

/// The code points of `text`, separated by spaces.
fn code_points(text: &str) -> String {
    text.chars().map(code_point).collect::<Vec<_>>().join(" ")
}

/// Describes a character for a message: `` `€` (U+20AC) ``, or only the code
/// point for an invisible character.
fn describe(c: char) -> String {
    if is_invisible(c) {
        code_point(c)
    } else {
        format!("`{c}` ({})", code_point(c))
    }
}

/// The maximum number of characters that [`describe_run`] lists.
const MAX_DESCRIBED_CHARACTERS: usize = 4;

/// Describes a run of characters for a message by listing the first
/// [`MAX_DESCRIBED_CHARACTERS`] of them.
fn describe_run(text: &str) -> String {
    let mut description = text
        .chars()
        .take(MAX_DESCRIBED_CHARACTERS)
        .map(describe)
        .collect::<Vec<_>>()
        .join(", ");
    if text.chars().nth(MAX_DESCRIBED_CHARACTERS).is_some() {
        description.push_str(", …");
    }
    description
}

/// Escapes a token text for [`Lexed::dump`] and the CST dump.
pub(crate) fn escape(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '"' => escaped.push_str("\\\""),
            '\\' => escaped.push_str("\\\\"),
            '\t' => escaped.push_str("\\t"),
            '\n' => escaped.push_str("\\n"),
            '\r' => escaped.push_str("\\r"),
            _ if is_invisible(c) => {
                let _ = write!(escaped, "\\u{{{:04X}}}", u32::from(c));
            }
            _ => escaped.push(c),
        }
    }
    escaped
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escape_marks_invisible_characters() {
        assert_eq!(escape("a\"b\\c"), "a\\\"b\\\\c");
        assert_eq!(escape("\t\n\r"), "\\t\\n\\r");
        assert_eq!(
            escape("\u{0}\u{7F}\u{A0}\u{202E}\u{200B}\u{FEFF}"),
            "\\u{0000}\\u{007F}\\u{00A0}\\u{202E}\\u{200B}\\u{FEFF}"
        );
        assert_eq!(escape("ä€🦀 x"), "ä€🦀 x");
    }

    #[test]
    fn describes_characters() {
        assert_eq!(describe('€'), "`€` (U+20AC)");
        assert_eq!(describe('\u{A0}'), "U+00A0");
        assert_eq!(describe('🦀'), "`🦀` (U+1F980)");
        assert_eq!(describe_run("€→"), "`€` (U+20AC), `→` (U+2192)");
        assert_eq!(
            describe_run("€€€€€"),
            "`€` (U+20AC), `€` (U+20AC), `€` (U+20AC), `€` (U+20AC), …"
        );
    }

    #[test]
    fn whitespace_property_set() {
        for c in [
            '\t', '\n', '\u{B}', '\u{C}', '\r', ' ', '\u{85}', '\u{A0}', '\u{1680}', '\u{2000}',
            '\u{200A}', '\u{200E}', '\u{200F}', '\u{2028}', '\u{2029}', '\u{202F}', '\u{205F}',
            '\u{3000}',
        ] {
            assert!(is_unicode_whitespace(c), "{c:?}");
        }
        for c in ['a', '\u{200B}', '\u{FEFF}', '\u{8}'] {
            assert!(!is_unicode_whitespace(c), "{c:?}");
        }
    }

    #[test]
    fn text_too_large_error_message() {
        let error = TextTooLargeError { len: 5_000_000_000 };
        assert_eq!(error.text_len(), 5_000_000_000);
        assert_eq!(
            error.to_string(),
            "the source text is 5000000000 bytes long, but at most 4294967295 bytes are supported"
        );
    }
}
