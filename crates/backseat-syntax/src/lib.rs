//! Syntax of the Backseat language. Currently this crate contains the
//! handwritten, lossless lexer of the Milestone 1 subset with the
//! compile-time syntax of Milestone 2, the structural parser and the
//! configurable expression parser, which together build the lossless,
//! error-tolerant concrete syntax tree (CST) with
//! [Rowan](https://docs.rs/rowan).
//!
//! [`parse`] is the entry point for the later stages and tools: it runs both
//! parsing stages with the core operator environment and returns the full
//! CST. [`parse_structure`] runs only the structural parser, and
//! [`parse_with_environment`] runs both stages with another
//! [`OperatorEnvironment`].
//!
//! # Lexer
//!
//! [`lex`] splits the text of a source file into [`Token`]s, each with a
//! [`SyntaxKind`] and a byte range, and reports lexical errors as structured
//! [`Diagnostic`](backseat_diagnostics::Diagnostic)s. The lexical rules are
//! those of decision record 0005 (`docs/decisions/0005-milestone-1-grammar.md`),
//! §1–§8, as amended by decision record 0009
//! (`docs/decisions/0009-compile-time-expressions.md`), §1 and §2, which are
//! authoritative; in short:
//!
//! - **Whitespace** ([`SyntaxKind::Whitespace`]) is a maximal run of space,
//!   tab, `\n` and `\r\n`.
//! - **Comments** are `//` line comments ([`SyntaxKind::LineComment`]), which
//!   end before the next `\n` or `\r\n`, and nesting `/* */` block comments
//!   ([`SyntaxKind::BlockComment`]). An unterminated block comment extends to
//!   the end of the file.
//! - **Identifiers** ([`SyntaxKind::Ident`]) start with an `XID_Start`
//!   character or `_` and continue with `XID_Continue` characters (UAX #31);
//!   they must be in Unicode Normalization Form C. The keywords are
//!   `function` ([`SyntaxKind::FunctionKw`]), `comptime`
//!   ([`SyntaxKind::ComptimeKw`]) and `let` ([`SyntaxKind::LetKw`]); a token
//!   is a keyword only if its whole text is the keyword (`comptimes` and
//!   `let_` are identifiers). A lone `_` is the separate token
//!   [`SyntaxKind::Underscore`].
//! - **Integer literals** ([`SyntaxKind::IntLiteral`]) are maximal sequences
//!   that start with an ASCII digit and continue with `XID_Continue`
//!   characters. Malformed literals keep this kind and get one diagnostic.
//!   Values are neither computed nor range-checked here;
//!   [`cst::Literal::digits`] gives the radix and the digits of a valid
//!   literal ([`IntLiteralDigits`]), from which lowering computes its value.
//! - **Punctuation** is `(`, `)`, `{`, `}`, `,`, `;` and `~>`; every other
//!   ASCII symbol character, including `=`, is a single-character
//!   [`SyntaxKind::Punct`].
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
//!   are reported as error diagnostics with a primary label that has a
//!   label text (e.g. "misplaced `_`", "not allowed outside comments"); the
//!   tokens involved keep a meaningful kind (a malformed literal stays an
//!   [`SyntaxKind::IntLiteral`], a comment containing a forbidden character
//!   stays a comment), so the parser does not report follow-up errors.
//! - **No panics:** the lexer does not panic on any input.
//! - **Deterministic dump:** [`Lexed::dump`] renders the tokens as text, for
//!   tests and the `backseat dump tokens` command.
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
//! [`parse_structure`] lexes a source text and parses it with a handwritten
//! parser into a lossless CST ([`Parse`]), the first of the parsing stages
//! of decision record 0005, §10. It handles everything outside function
//! bodies; the contents of a body stay an unresolved token group for the
//! [expression stage](#expression-parser). The grammar is that of decision
//! 0005, §8:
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
//! ([`SyntaxKind::is_node`]); [`cst`] has a typed view of each. The
//! structural CST of the reference program's first function, without trivia,
//! is:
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
//!   before `}`. The nodes that the expression stage adds inside it follow
//!   the next rule. If the body is not closed, the group, and with it the
//!   block and the function, extends to the end of the file, including the
//!   trailing trivia.
//! - **Every other node starts with its first non-trivia token and ends
//!   with its last non-trivia token.** Trivia between two tokens belongs to
//!   the innermost node that contains both of them. In particular, trivia
//!   before the first and after the last function, and between functions,
//!   belongs to the `SourceFile` node, so a comment above a function is not
//!   part of the `Function` node; trivia between `function` and the name
//!   belongs to the `Function` node, and trivia between `~>` and the type
//!   to the `ReturnType` node. In the full CST, trivia between a callee and
//!   its `(` belongs to the `Call` node, trivia inside the parentheses
//!   (after `(`, around `,`, before `)`) to the `ArgumentList` node, and
//!   trivia before and after the tail expression to the token group.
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
//! ordered by the start of their primary labels. Every primary label has a
//! label text, so that renderers never draw an empty label line (#115): an
//! unexpected token is labeled with what was expected ("expected `~>`"),
//! syntax that is not supported yet with "not supported yet".
//!
//! ## Guarantees
//!
//! - **Lossless:** the text of the CST equals the input, for every input.
//! - **No panics and bounded recursion:** the parser does not panic, and it
//!   does not recurse, so hostile input such as deeply nested braces cannot
//!   overflow the stack.
//! - **Deterministic dump:** [`Parse::dump`] renders the CST as text, for
//!   tests and the `backseat dump cst` command.
//!
//! ## Example
//!
//! ```
//! use backseat_base::SourceMap;
//! use backseat_syntax::parse_structure;
//!
//! let mut sources = SourceMap::new();
//! let text = "function answer() ~> I32 { 42 }";
//! let file = sources.add("answer.bs", text)?;
//!
//! let parse = parse_structure(file, text)?;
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
//!
//! # Expression parser
//!
//! The expression stage is the third parsing stage of decision record 0005,
//! §10 (the second is the construction of the operator environment, which
//! is fixed in Milestone 1). It is a Pratt parser: literals and names are
//! its atoms, and every operator comes from the [`OperatorEnvironment`]
//! passed to it. [`parse`] uses the
//! [core environment](OperatorEnvironment::core), which contains only the
//! postfix call. Compile-time syntax is core syntax, not part of the
//! environment. The stage parses the token group of every body according to
//! the expression grammar of decision 0005, §8, as amended by decision 0009,
//! §3:
//!
//! ```text
//! block_contents = { statement } , [ expression ] ;
//! statement      = comptime_let ;
//! comptime_let   = "comptime" , "let" , IDENT , "=" , expression , ";" ;
//! expression     = comptime_expr | postfix_expr ;
//! comptime_expr  = "comptime" , expression ;
//! postfix_expr   = primary , { call_suffix } ;
//! primary        = INT | IDENT ;
//! call_suffix    = "(" , [ arguments ] , ")" ;
//! arguments      = expression , { "," , expression } , [ "," ] ;
//! ```
//!
//! `"="` is a [`SyntaxKind::Punct`] token with the text `=`, `";"` a
//! [`SyntaxKind::Semicolon`]. `comptime` followed by `let` starts a
//! statement; `comptime` followed by anything else starts a compile-time
//! expression, a prefix with the lowest precedence: its operand is the whole
//! expression to its right, so `comptime f()()` evaluates `f()()`.
//!
//! ## Tree shape
//!
//! The token group node stays and contains the parsed nodes: the statements,
//! at most one expression, the tail expression, and an error node for any
//! tokens after them. A statement is a [`SyntaxKind::ComptimeLet`] node with
//! the `comptime` and `let` keywords, the name (an [`SyntaxKind::Ident`]
//! token), the `=`, the initializer expression and the `;`. An expression is
//! a [`SyntaxKind::Literal`] node (around an [`SyntaxKind::IntLiteral`]
//! token, valid or malformed), a [`SyntaxKind::NameRef`] node (around an
//! [`SyntaxKind::Ident`] token), a [`SyntaxKind::Call`] node, which contains
//! the callee expression and a [`SyntaxKind::ArgumentList`] node with the
//! `(`, the argument expressions, the `,` tokens and the `)`, or a
//! [`SyntaxKind::ComptimeExpr`] node with the `comptime` keyword and the
//! operand expression. Chained calls nest to the left: in `f()()`, the
//! callee of the outer call is the call `f()`. The token group of `main`
//! in the reference program, without trivia, is:
//!
//! ```text
//! TokenGroup
//!   Call
//!     NameRef
//!       Ident "answer"
//!     ArgumentList
//!       LParen "("
//!       RParen ")"
//! ```
//!
//! In the second reference program of Milestone 2, `comptime let value =
//! answer(); comptime value`, the token group of `main` is:
//!
//! ```text
//! TokenGroup
//!   ComptimeLet
//!     ComptimeKw "comptime"
//!     LetKw "let"
//!     Ident "value"
//!     Punct "="
//!     Call
//!       NameRef
//!         Ident "answer"
//!       ArgumentList
//!         LParen "("
//!         RParen ")"
//!     Semicolon ";"
//!   ComptimeExpr
//!     ComptimeKw "comptime"
//!     NameRef
//!       Ident "value"
//! ```
//!
//! Missing parts are absent: an empty body has no expression, `f(,)` has an
//! argument list with only `(`, `,` and `)`, an argument list that the body
//! ends in lacks its `)`, and `comptime )` has no operand. Skipped tokens are
//! wrapped in [`SyntaxKind::ErrorNode`]s; error nodes are not expressions
//! ([`cst::Expr`]). A nested `comptime` (see below) is parsed like any other,
//! so it is a [`SyntaxKind::ComptimeExpr`] inside the operand or
//! initializer.
//!
//! ## Error recovery
//!
//! - **After the tail expression,** or if the body does not continue with
//!   an expression after its statements, all remaining tokens form one error
//!   node.
//! - **In a statement,** if a part (the name, `=`, the initializer or `;`)
//!   is not found and the next token is a later part, the part is missing
//!   and parsing continues with that token: `comptime let x 42;` lacks only
//!   the `=`. Otherwise the statement ends before the unexpected token, and
//!   parsing continues with the next statement or the tail expression:
//!   `comptime let x = 1 comptime x` is a statement without `;` followed by
//!   the tail expression.
//! - **Without an operand,** a compile-time expression ends after its
//!   `comptime`.
//! - **Inside an argument list,** the tokens of an erroneous argument, up to
//!   the next `,` or `)` outside parentheses and braces, form one error
//!   node, and parsing continues after them. If the body ends first, the
//!   open argument lists end there without `)`.
//! - **Only the first problem of a body is reported**, as for function
//!   headers. Tokens of kind [`SyntaxKind::Error`], which the lexer
//!   reported, are skipped without a diagnostic and count as that first
//!   problem. If the body is not closed, the structural parser reports the
//!   unclosed `{`, and the end of the body is not reported again.
//!
//! The messages are:
//!
//! - "unsupported operator `+`" for a `Punct` token where an expression or
//!   an operator may stand, and for a `(` after an expression if the
//!   environment has no call operator;
//! - "`;` is not supported yet; the last expression of a body is its value"
//!   for a `;` anywhere in a body, except where a `comptime let` expects its
//!   name, `=` or initializer;
//! - "runtime `let` bindings are not supported yet" for a `let` that does
//!   not follow `comptime`, anywhere in a body;
//! - "compile-time blocks are not supported yet" for a `{` after `comptime`;
//! - "parenthesized expressions are not supported yet" and "nested blocks
//!   are not supported yet" for a `(` or another `{` where an expression is
//!   expected;
//! - "nested `comptime` is not allowed" for a `comptime` inside a
//!   compile-time context (the operand of a compile-time expression or the
//!   initializer of a `comptime let`), with a secondary label on the
//!   `comptime` that starts the context (decision 0009, §5). A
//!   `comptime let` inside an expression is not a nested `comptime` but an
//!   unexpected `let` where the operand is expected;
//! - "expected an expression or `)`, found …" (e.g. `f(,)`), "expected an
//!   expression or `}`, found …", "expected `,` or `)`, found …",
//!   "expected `}`, found …" (e.g. a second expression), "expected a name,
//!   found …", "expected `=`, found …", "expected an expression, found …"
//!   (an initializer or operand) and "expected `;`, found …" for other
//!   tokens.
//!
//! The primary label is on the token found; at the end of a body, it is on
//! the `}` that closes the body.
//!
//! ## Depth limit
//!
//! The expression parser does not recurse either: open argument lists and
//! compile-time expressions are kept on an explicit stack. Rowan, however,
//! drops and compares trees recursively, so the height of an expression's
//! tree is limited to 256 nodes. Each call adds a level to its callee and
//! two levels to its arguments, so `f(f(…f()…))` can nest 128 calls and
//! `f()()…` can chain 255 calls; a compile-time expression adds a level to
//! its operand. A call or compile-time expression beyond the limit is
//! reported as "expression is nested too deeply" on its `(` or `comptime`,
//! and the rest of the body forms one error node. The statement node of an
//! initializer is not part of the expression's height.
//!
//! ## Diagnostics order
//!
//! [`Parse::diagnostics`] combines the diagnostics of all stages, ordered by
//! the start of their primary labels; at equal offsets, lexical diagnostics
//! come first, then structural ones, then those of the expression stage.
//!
//! ## Example
//!
//! ```
//! use backseat_base::SourceMap;
//! use backseat_syntax::cst::Expr;
//! use backseat_syntax::{OperatorEnvironment, parse, parse_with_environment};
//!
//! let mut sources = SourceMap::new();
//! let text = "function main() ~> I32 { answer() }";
//! let file = sources.add("main.bs", text)?;
//!
//! let parse = parse(file, text)?;
//! assert!(parse.diagnostics().is_empty());
//! assert_eq!(parse.syntax().to_string(), text);
//!
//! let function = parse.source_file().functions().next().unwrap();
//! assert_eq!(function.name().unwrap().text(), "main");
//! let return_type = function.return_type().unwrap().type_name().unwrap();
//! assert_eq!(return_type.ident().unwrap().text(), "I32");
//! let Some(Expr::Call(call)) = function.body().unwrap().tail_expression() else {
//!     panic!("expected a call");
//! };
//! let Some(Expr::NameRef(callee)) = call.callee() else {
//!     panic!("expected a name");
//! };
//! assert_eq!(callee.ident().unwrap().text(), "answer");
//! assert_eq!(call.argument_list().unwrap().arguments().count(), 0);
//!
//! // Without the call operator, the call is rejected.
//! let parse = parse_with_environment(file, text, &OperatorEnvironment::new())?;
//! let messages: Vec<_> = parse.diagnostics().iter().map(|d| d.message()).collect();
//! assert_eq!(messages, ["unsupported operator `(`"]);
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```
//!
//! # Diagnostic codes
//!
//! Every lexical and syntax diagnostic has a code (development guide §6.1).
//! The codes are grouped by cause, one code per kind of fix; each diagnostic
//! keeps its specific message:
//!
//! | Code | Cause | Messages |
//! | --- | --- | --- |
//! | `E0014` | Unexpected character | "unexpected character …", "unexpected characters …" |
//! | `E0015` | Malformed integer literal | "uppercase prefix …", "missing digits after …", "`_` is only allowed between digits", "leading zeros are not allowed in decimal literals…", "invalid digit … in … literal" |
//! | `E0016` | Unterminated block comment | "unterminated block comment" |
//! | `E0017` | Lone carriage return | "lone carriage return; use `\n` or `\r\n` line endings" |
//! | `E0018` | Byte order mark | "byte order mark is not allowed" |
//! | `E0019` | Bidirectional formatting character in a comment | "bidirectional formatting character … in a comment" |
//! | `E0020` | Identifier not in Unicode Normalization Form C | "identifier … is not in Unicode Normalization Form C" |
//! | `E0021` | Unexpected token | "expected …, found …" (structural parser and expression stage, including a malformed `comptime let`) |
//! | `E0022` | Unclosed delimiter | "unclosed `{`" |
//! | `E0023` | Syntax not supported yet | "parameters are not supported yet", "parenthesized expressions are not supported yet", "nested blocks are not supported yet", "`;` is not supported yet; …", "runtime `let` bindings are not supported yet", "compile-time blocks are not supported yet", "integer literal suffixes are not supported" |
//! | `E0024` | Operator not in the operator environment | "unsupported operator …" |
//! | `E0025` | Expression nested too deeply | "expression is nested too deeply" |
//! | `E0037` | `comptime` inside a compile-time context | "nested `comptime` is not allowed" |

mod codes;
pub mod cst;
mod expression;
mod lexer;
mod literal;
mod operator;
mod parser;
mod syntax_kind;

pub use cst::{BackseatLanguage, SyntaxElement, SyntaxNode, SyntaxToken};
pub use lexer::{Lexed, TextTooLargeError, Token, lex};
pub use literal::IntLiteralDigits;
pub use operator::{
    Associativity, Fixity, Operator, OperatorEnvironment, OperatorForm, Precedence,
};
pub use parser::{Parse, parse, parse_structure, parse_with_environment};
pub use syntax_kind::SyntaxKind;
