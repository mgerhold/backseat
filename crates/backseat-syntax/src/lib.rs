//! Syntax of the Backseat language. Currently this crate contains the
//! handwritten, lossless lexer of the Milestone 1 subset; the structural
//! parser, the expression parser and the CST follow.
//!
//! # Lexer
//!
//! [`lex`] splits the text of a source file into [`Token`]s, each with a
//! [`SyntaxKind`] and a byte range, and reports lexical errors as structured
//! [`Diagnostic`](backseat_diagnostics::Diagnostic)s. The lexical rules are
//! those of decision record 0005 (`docs/decisions/0005-milestone-1-grammar.md`),
//! §1–§8, which is authoritative; in short:
//!
//! - **Whitespace** ([`SyntaxKind::Whitespace`]) is a maximal run of space,
//!   tab, `\n` and `\r\n`.
//! - **Comments** are `//` line comments ([`SyntaxKind::LineComment`]), which
//!   end before the next `\n` or `\r\n`, and nesting `/* */` block comments
//!   ([`SyntaxKind::BlockComment`]). An unterminated block comment extends to
//!   the end of the file.
//! - **Identifiers** ([`SyntaxKind::Ident`]) start with an `XID_Start`
//!   character or `_` and continue with `XID_Continue` characters (UAX #31);
//!   they must be in Unicode Normalization Form C. `function` is the only
//!   keyword ([`SyntaxKind::FunctionKw`]), and a lone `_` is the separate
//!   token [`SyntaxKind::Underscore`].
//! - **Integer literals** ([`SyntaxKind::IntLiteral`]) are maximal sequences
//!   that start with an ASCII digit and continue with `XID_Continue`
//!   characters. Malformed literals keep this kind and get one diagnostic.
//!   Values are neither computed nor range-checked here.
//! - **Punctuation** is `(`, `)`, `{`, `}`, `,` and `~>`; every other ASCII
//!   symbol character is a single-character [`SyntaxKind::Punct`].
//! - **Any other character** outside comments is unexpected; a maximal run
//!   of such characters is one [`SyntaxKind::Error`] token.
//!   A lone `\r` (not followed by `\n`) and a byte order mark at the start
//!   of the file are separate [`SyntaxKind::Error`] tokens with dedicated
//!   messages; inside comments, lone `\r`s and bidirectional formatting
//!   characters are reported but the comment continues.
//!
//! ## Guarantees
//!
//! - **Lossless:** the tokens are non-empty and contiguous and cover the
//!   whole input, so concatenating their texts gives back the input exactly,
//!   for every input.
//! - **Error tolerant:** lexing continues after every error. Lexical errors
//!   are reported as error diagnostics with a primary label; the tokens
//!   involved keep a meaningful kind (a malformed literal stays an
//!   [`SyntaxKind::IntLiteral`], a comment containing a forbidden character
//!   stays a comment), so the parser does not report follow-up errors.
//! - **No panics:** the lexer does not panic on any input.
//! - **Deterministic dump:** [`Lexed::dump`] renders the tokens as text, for
//!   tests and the later `backseat dump tokens` command.
//!
//! # Example
//!
//! ```
//! use backseat_base::SourceMap;
//! use backseat_syntax::{SyntaxKind, lex};
//!
//! let mut sources = SourceMap::new();
//! let text = "function answer() ~> I32 { 42 }";
//! let file = sources.add("answer.bs", text)?;
//!
//! let lexed = lex(file, text)?;
//! assert!(lexed.diagnostics().is_empty());
//!
//! let kinds: Vec<_> = lexed
//!     .tokens()
//!     .iter()
//!     .map(|token| token.kind())
//!     .filter(|kind| !kind.is_trivia())
//!     .collect();
//! assert_eq!(
//!     kinds,
//!     [
//!         SyntaxKind::FunctionKw,
//!         SyntaxKind::Ident,
//!         SyntaxKind::LParen,
//!         SyntaxKind::RParen,
//!         SyntaxKind::Arrow,
//!         SyntaxKind::Ident,
//!         SyntaxKind::LBrace,
//!         SyntaxKind::IntLiteral,
//!         SyntaxKind::RBrace,
//!     ]
//! );
//! assert!(lexed.dump().starts_with("FunctionKw@0..8 \"function\"\n"));
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```

mod lexer;
mod literal;
mod syntax_kind;

pub use lexer::{Lexed, TextTooLargeError, Token, lex};
pub use syntax_kind::SyntaxKind;
