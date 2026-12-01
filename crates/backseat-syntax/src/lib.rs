//! Syntax of the Backseat language. Currently this crate contains the
//! handwritten, lossless lexer of the Milestone 1 subset and the structural
//! parser, which builds the lossless, error-tolerant concrete syntax tree
//! (CST) with [Rowan](https://docs.rs/rowan); the expression parser follows.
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
//! ## Example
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
//!
//! # Structural parser
//!
//! [`parse`] lexes a source text and parses it with a handwritten parser
//! into a lossless CST ([`Parse`]), the first of the parsing stages of
//! decision record 0005, §10. It handles everything outside function
//! bodies; the contents of a body stay an unresolved token group for the
//! expression stage. The grammar is that of decision 0005, §8:
//!
//! ```text
//! source_file   = { function_decl } ;
//! function_decl = "function" , IDENT , "(" , ")" , "~>" , type_expr , block ;
//! type_expr     = IDENT ;
//! block         = "{" , token_group , "}" ;
//! ```
//!
//! ## Tree shape
//!
//! The node kinds are the [`SyntaxKind`]s after [`SyntaxKind::Error`]
//! ([`SyntaxKind::is_node`]); [`cst`] has a typed view of each. The CST of
//! the reference program's first function, without trivia, is:
//!
//! ```text
//! SourceFile
//!   Function
//!     FunctionKw "function"
//!     Ident "answer"
//!     ParameterList
//!       LParen "("
//!       RParen ")"
//!     ReturnType
//!       Arrow "~>"
//!       TypeName
//!         Ident "I32"
//!     Block
//!       LBrace "{"
//!       TokenGroup
//!         IntLiteral "42"
//!       RBrace "}"
//! ```
//!
//! Parts that are missing in erroneous input are absent from the tree; the
//! typed accessors return `None` for them. Tokens that the parser skips
//! during recovery are wrapped in [`SyntaxKind::ErrorNode`]s.
//!
//! ## Trivia attachment rule
//!
//! Every token, including trivia (whitespace and comments), is in the tree
//! exactly once, so the text of the root node is the source text. Trivia is
//! attached as follows:
//!
//! - A **token group** owns every token between the `{` and the matching `}`
//!   of its body, including the trivia directly after `{` and directly
//!   before `}`. If the body is not closed, the group, and with it the
//!   block and the function, extends to the end of the file, including the
//!   trailing trivia.
//! - **Every other node starts with its first non-trivia token and ends
//!   with its last non-trivia token.** Trivia between two tokens belongs to
//!   the innermost node that contains both of them. In particular, trivia
//!   before the first and after the last function, and between functions,
//!   belongs to the `SourceFile` node, so a comment above a function is not
//!   part of the `Function` node; trivia between `function` and the name
//!   belongs to the `Function` node, and trivia between `~>` and the type
//!   to the `ReturnType` node.
//!
//! As a consequence, the node structure, the node ranges without their
//! trivia and the syntax diagnostics depend only on the non-trivia tokens:
//! changing whitespace or comments never changes which functions exist or
//! how erroneous input is recovered. Tools that need the trivia next to a
//! node (the formatter's leading comments, for example) find it among the
//! node's sibling tokens.
//!
//! ## Error recovery
//!
//! Every error is reported as an error diagnostic, and parsing continues.
//! One error produces one diagnostic:
//!
//! - **Stray tokens** outside functions: the tokens up to the next
//!   `function` keyword (or the end of the file) form one error node with
//!   one diagnostic, "expected `function`, found …", labeled on the first
//!   stray token.
//! - **Function headers:** if a header item (name, `(`, `)`, `~>`, type
//!   name, `{`) is not found and the next token is a later item, the item is
//!   missing, e.g. `function main() I32 { 42 }` reports "expected `~>`,
//!   found `I32`" on `I32` and parses `I32` as the return type. Any other
//!   token is skipped, together with the following tokens up to the next
//!   expected item, into an error node. The function ends early at the next
//!   `function` keyword, at a `}` (which becomes part of the function's
//!   error node) or at the end of the file. Only the first problem of a
//!   header is reported. Its primary label is on the token found; if the
//!   function ends before that token (`function` or end of file), the label
//!   is empty and directly after the function's last token.
//! - **Parameters:** tokens between `(` and `)` are skipped into an error
//!   node with one diagnostic, "parameters are not supported yet", labeled
//!   on them; parsing resumes at the `)`. The skipped tokens end at a `{`
//!   or `}` as well; if no `)` follows them, only the missing `)` is
//!   reported, like any other missing header item.
//! - **Bodies:** the token group extends to the `}` that matches the `{`,
//!   counting only braces. If the file ends first, "unclosed `{`" is
//!   reported on the `{`.
//! - Tokens of kind [`SyntaxKind::Error`] were reported by the lexer and
//!   get no syntax diagnostic of their own: stray tokens or parameters that
//!   start with one are not reported, and in a header they are skipped
//!   into an error node and suppress the header's further diagnostics.
//!
//! [`Parse::diagnostics`] contains the lexical and the syntax diagnostics,
//! ordered by the start of their primary labels.
//!
//! ## Guarantees
//!
//! - **Lossless:** the text of the CST equals the input, for every input.
//! - **No panics and bounded recursion:** the parser does not panic, and it
//!   does not recurse, so hostile input such as deeply nested braces cannot
//!   overflow the stack.
//! - **Deterministic dump:** [`Parse::dump`] renders the CST as text, for
//!   tests and the later `backseat dump cst` command.
//!
//! ## Example
//!
//! ```
//! use backseat_base::SourceMap;
//! use backseat_syntax::parse;
//!
//! let mut sources = SourceMap::new();
//! let text = "function answer() ~> I32 { 42 }";
//! let file = sources.add("answer.bs", text)?;
//!
//! let parse = parse(file, text)?;
//! assert!(parse.diagnostics().is_empty());
//! assert_eq!(parse.syntax().to_string(), text);
//!
//! let function = parse.source_file().functions().next().unwrap();
//! assert_eq!(function.name().unwrap().text(), "answer");
//! let return_type = function.return_type().unwrap().type_name().unwrap();
//! assert_eq!(return_type.ident().unwrap().text(), "I32");
//! let body = function.body().unwrap().token_group().unwrap();
//! assert_eq!(body.syntax().to_string(), " 42 ");
//! # use backseat_syntax::cst::AstNode as _;
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```

pub mod cst;
mod lexer;
mod literal;
mod parser;
mod syntax_kind;

pub use cst::{BackseatLanguage, SyntaxElement, SyntaxNode, SyntaxToken};
pub use lexer::{Lexed, TextTooLargeError, Token, lex};
pub use parser::{Parse, parse};
pub use syntax_kind::SyntaxKind;
