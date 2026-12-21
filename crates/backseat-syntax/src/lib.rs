//! Syntax of the Backseat language. Currently this crate contains the
//! handwritten, lossless lexer of the Milestone 1 subset with the
//! compile-time syntax of Milestone 2 and the compile-time blocks,
//! statements, unit literal and token sequences of Milestone 3a and the
//! parameters, extern declarations and unsafe blocks of Milestone 3a.1, the
//! structural parser and the
//! configurable expression parser, which together build the lossless,
//! error-tolerant concrete syntax tree (CST) with
//! [Rowan](https://docs.rs/rowan).
//!
//! [`parse`] is the entry point for the later stages and tools: it runs both
//! parsing stages with the core operator environment and returns the full
//! CST. [`parse_structure`] runs only the structural parser, and
//! [`parse_with_environment`] runs both stages with another
//! [`OperatorEnvironment`]. [`parse_tokens`] parses the tokens of a
//! token-sequence literal, as lexed with their file, as a source file; it is
//! the entry point for injected tokens (decision 0016,
//! `docs/decisions/0016-token-sequences-and-inject.md`, §5), see
//! [Injected tokens](#injected-tokens).
//!
//! # Lexer
//!
//! [`lex`] splits the text of a source file into [`Token`]s, each with a
//! [`SyntaxKind`] and a byte range, and reports lexical errors as structured
//! [`Diagnostic`](backseat_diagnostics::Diagnostic)s. The lexical rules are
//! those of decision record 0005 (`docs/decisions/0005-milestone-1-grammar.md`),
//! §1–§8, as amended by decision records 0009
//! (`docs/decisions/0009-compile-time-expressions.md`), §1 and §2, 0013
//! (`docs/decisions/0013-compile-time-blocks.md`), §6, 0016
//! (`docs/decisions/0016-token-sequences-and-inject.md`), §1, and 0017
//! (`docs/decisions/0017-first-output-slice.md`), §1, which are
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
//!   ([`SyntaxKind::ComptimeKw`]), `let` ([`SyntaxKind::LetKw`]), `unit`
//!   ([`SyntaxKind::UnitKw`]), `unsafe` ([`SyntaxKind::UnsafeKw`]) and
//!   `extern` ([`SyntaxKind::ExternKw`]); a token is a keyword only if its
//!   whole text is the keyword (`comptimes`, `let_` and `units` are
//!   identifiers). A lone `_` is the separate token
//!   [`SyntaxKind::Underscore`].
//! - **Integer literals** ([`SyntaxKind::IntLiteral`]) are maximal sequences
//!   that start with an ASCII digit and continue with `XID_Continue`
//!   characters. Malformed literals keep this kind and get one diagnostic.
//!   Values are neither computed nor range-checked here;
//!   [`cst::Literal::digits`] gives the radix and the digits of a valid
//!   literal ([`IntLiteralDigits`]), from which lowering computes its value.
//! - **Punctuation** is `(`, `)`, `{`, `}`, `,`, `;`, `~>` and the
//!   token-sequence delimiters `` `{ `` ([`SyntaxKind::TokensOpen`]) and
//!   `` }` `` ([`SyntaxKind::TokensClose`]), which are matched longest
//!   first, left to right, without trivia between their two characters:
//!   `` }`{ `` is `` }` `` followed by `{`. Every other ASCII symbol
//!   character, including `=` and a backtick that is not part of a
//!   delimiter, is a single-character [`SyntaxKind::Punct`]; the `:` of a
//!   parameter is one.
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
//! of decision record 0005, §10. It handles everything outside the bodies of
//! functions and compile-time blocks; the contents of a body stay an
//! unresolved token group for the [expression stage](#expression-parser).
//! The grammar is that of decision 0005, §8, as amended by decision 0013,
//! §1, and decision 0017, Grammar:
//!
//! ```text
//! source_file    = { declaration } ;
//! declaration    = function_decl | extern_decl | comptime_block ;
//! function_decl  = "function" , IDENT , parameters , "~>" , type_expr , block ;
//! extern_decl    = "unsafe" , "extern" , "function" , IDENT , parameters ,
//!                  "~>" , type_expr , ";" ;
//! parameters     = "(" , [ parameter , { "," , parameter } , [ "," ] ] , ")" ;
//! parameter      = IDENT , ":" , type_expr ;
//! comptime_block = "comptime" , block ;
//! type_expr      = IDENT ;
//! block          = "{" , token_group , "}" ;
//! ```
//!
//! `":"` is a [`SyntaxKind::Punct`] token with the text `:`.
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
//! A compile-time block is a [`SyntaxKind::ComptimeBlock`] node with the
//! `comptime` keyword and a [`SyntaxKind::Block`] node like a function body.
//! A parameter is a [`SyntaxKind::Parameter`] node in the parameter list
//! with the name, the `:` and a [`SyntaxKind::TypeName`] node; the `,`
//! tokens are children of the list. An extern declaration is a
//! [`SyntaxKind::ExternDecl`] node with the `unsafe`, `extern` and
//! `function` keywords, the name, the parameter list, the return type and
//! the `;`:
//!
//! ```text
//! ExternDecl
//!   UnsafeKw "unsafe"
//!   ExternKw "extern"
//!   FunctionKw "function"
//!   Ident "putchar"
//!   ParameterList
//!     LParen "("
//!     Parameter
//!       Ident "c"
//!       Punct ":"
//!       TypeName
//!         Ident "I32"
//!     RParen ")"
//!   ReturnType
//!     Arrow "~>"
//!     TypeName
//!       Ident "I32"
//!   Semicolon ";"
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
//! - **Stray tokens** outside declarations: the tokens up to the next
//!   `function`, `comptime`, `unsafe` or `extern` keyword (the
//!   synchronization points; or the end of the file) form one error node
//!   with one diagnostic, "expected a declaration, found …", labeled on the
//!   first stray token, with the help that a declaration starts with
//!   `function`, `unsafe extern function` or `comptime`.
//! - **Compile-time blocks:** a `comptime` at the top level that is not
//!   followed by `{` is reported as "expected `{`, found …" on the token
//!   after it, with the help that compile-time code among the declarations
//!   is a block; the `comptime` and the tokens up to the next
//!   synchronization point form one error node. If that token is the next
//!   declaration's keyword or the end of the file, the label is empty,
//!   right after `comptime`.
//! - **Function headers:** if a header item (name, `(`, `)`, `~>`, type
//!   name, `{`) is not found and the next token is a later item, the item is
//!   missing, e.g. `function main() I32 { 42 }` reports "expected `~>`,
//!   found `I32`" on `I32` and parses `I32` as the return type. Any other
//!   token is skipped, together with the following tokens up to the next
//!   expected item, into an error node. The function ends early at the next
//!   synchronization point, at a `}` (which becomes part of the function's
//!   error node) or at the end of the file. Only the first problem of a
//!   header is reported. Its primary label is on the token found; if the
//!   function ends before that token (a synchronization point or the end of
//!   the file), the label is empty and directly after the function's last
//!   token. A `;` where the `{` is expected gets the help that only extern
//!   functions are declared without a body. `unsafe function` is reported
//!   as "unsafe functions are not supported yet" on `function`, separately
//!   from the header's first problem; the `unsafe` stays in the function.
//! - **Extern declarations** follow the same recovery with the items
//!   `extern`, `function`, name, parameter list, `~>`, type name and `;`, so
//!   `function` and `extern` are items there rather than ends. An `extern`
//!   without `unsafe` is reported as "extern functions must be declared
//!   `unsafe`" on `extern`, separately from the header's first problem. A
//!   `"` after `extern` starts an ABI name, reported as "ABI names are not
//!   supported yet" (the header's first problem) and skipped up to the next
//!   `"`. A `{` anywhere in the header is reported as the missing item, with
//!   the help that extern functions are declared without a body if `;` was
//!   expected; the braces and their contents are skipped as one unit and
//!   end the declaration.
//! - **Parameters:** in a parameter list, the first problem is reported
//!   separately from the other problems of the header: "expected a
//!   parameter or `)`, found …", "expected `,` or `)`, found …", "expected
//!   `:`, found …" or "expected a type name, found …". A parameter part that
//!   is missing while the next token is a later part is absent (`(x I32)`
//!   lacks the `:`); otherwise the erroneous parameter is skipped up to the
//!   next `,` or `)` outside parentheses into an error node. If the list is
//!   not closed before a `{`, a `}`, a synchronization point or (in an
//!   extern declaration) a `;`, its tokens are skipped into an error node
//!   and only the missing `)` is reported, like any other missing header
//!   item.
//! - **Bodies:** the token group extends to the `}` that matches the `{`.
//!   Braces and token-sequence literals are matched by kind with a stack
//!   (decision 0016, §1): a `}` closes the innermost open `{` and a `` }` ``
//!   the innermost open `` `{ ``; delimiters of the other kind opened after
//!   it are reported as unclosed ("unclosed `{`" with a help about the
//!   closer, or "unclosed token sequence") and end there. A `` }` ``
//!   without an open literal is reported as "unexpected `` }` ``" and closes
//!   a `{` like a `}`, possibly the body's own. If the file ends first,
//!   "unclosed `{`" is reported on the body's `{`, and every literal still
//!   open as an unclosed token sequence. Without literals, this is counting
//!   braces.
//! - **Literals as units:** wherever tokens are skipped (stray tokens, the
//!   tokens of a header or a parameter), a token-sequence literal is
//!   skipped as one unit up to its matching `` }` ``, so no declaration is
//!   parsed from its contents.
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
//!   does not recurse, except into unsafe blocks, whose nesting the
//!   [depth limit](#depth-limit) bounds, so hostile input such as deeply
//!   nested braces cannot overflow the stack.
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
//! the expression grammar of decision 0005, §8, as amended by decisions
//! 0009, §3, 0013, §1, 0016, §1, and 0017, Grammar:
//!
//! ```text
//! body_contents   = { statement } , [ expression ] ;  (* a function body *)
//! block_contents  = { expr_stmt } , [ expression ] ;  (* a compile-time block *)
//! unsafe_contents = { expr_stmt } , [ expression ] ;  (* an unsafe block *)
//! statement      = comptime_let | expr_stmt ;
//! comptime_let   = "comptime" , "let" , IDENT , "=" , expression , ";" ;
//! expr_stmt      = expression , ";" ;
//! expression     = comptime_expr | unsafe_block | postfix_expr ;
//! comptime_expr  = "comptime" , expression ;
//! unsafe_block   = "unsafe" , "{" , unsafe_contents , "}" ;
//! postfix_expr   = primary , { call_suffix } ;
//! primary        = INT | IDENT | "unit" | token_sequence ;
//! token_sequence = "`{" , token_group , "}`" ;      (* contents unparsed *)
//! call_suffix    = "(" , [ arguments ] , ")" ;
//! arguments      = expression , { "," , expression } , [ "," ] ;
//! ```
//!
//! `"="` is a [`SyntaxKind::Punct`] token with the text `=`, `";"` a
//! [`SyntaxKind::Semicolon`]. `comptime` followed by `let` starts a
//! `comptime let`; anything else that starts an expression starts an
//! expression, which is an expression statement if `;` follows it and the
//! tail expression if the body ends after it. `comptime` followed by
//! anything but `let` starts a compile-time expression, a prefix with the
//! lowest precedence: its operand is the whole expression to its right, so
//! `comptime f()()` evaluates `f()()`. The whole body of a compile-time
//! block is a compile-time context (decision 0013, §1), and the contents of
//! a token-sequence literal are not part of any context: they are not
//! parsed. An unsafe block is an expression but not a primary, so it takes
//! no call suffix, and like any expression it needs a `;` as a statement.
//! Its contents are parsed recursively; a compile-time context around it
//! continues inside it.
//!
//! ## Tree shape
//!
//! The token group node stays and contains the parsed nodes: the statements,
//! at most one expression, the tail expression, and an error node for any
//! tokens after them. A statement is a [`SyntaxKind::ComptimeLet`] node with
//! the `comptime` and `let` keywords, the name (an [`SyntaxKind::Ident`]
//! token), the `=`, the initializer expression and the `;`, or a
//! [`SyntaxKind::ExprStmt`] node with the expression and the `;`. An
//! expression is a [`SyntaxKind::Literal`] node (around an
//! [`SyntaxKind::IntLiteral`] token, valid or malformed), a
//! [`SyntaxKind::UnitLiteral`] node (around the `unit` keyword), a
//! [`SyntaxKind::TokenSequence`] node (the `` `{ ``, every token of the
//! contents including trivia and nested literals, and the `` }` `` if the
//! literal is closed), a [`SyntaxKind::NameRef`] node (around an
//! [`SyntaxKind::Ident`] token), a [`SyntaxKind::Call`] node, which contains
//! the callee expression and a [`SyntaxKind::ArgumentList`] node with the
//! `(`, the argument expressions, the `,` tokens and the `)`, or a
//! [`SyntaxKind::ComptimeExpr`] node with the `comptime` keyword and the
//! operand expression, or a [`SyntaxKind::UnsafeBlock`] node with the
//! `unsafe` keyword and a [`SyntaxKind::Block`] node (the `{`, a token
//! group with the parsed contents, and the `}` if it is closed). Chained
//! calls nest to the left: in `f()()`, the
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
//! - **After an expression** that is followed by neither `;` nor the end of
//!   the body, and where a statement or the tail expression cannot start,
//!   all remaining tokens form one error node.
//! - **Token-sequence literals** are atoms: their contents are taken up to
//!   the matching `` }` `` as the structural parser matched it, without
//!   parsing them. Where an erroneous argument is skipped, a literal is
//!   skipped as one unit. An unclosed literal, which the structural parser
//!   reported, counts as the body's first problem and ends at its last
//!   token.
//! - **In a statement,** if a part (the name, `=`, the initializer or `;`)
//!   is not found and the next token is a later part, the part is missing
//!   and parsing continues with that token: `comptime let x 42;` lacks only
//!   the `=`. Otherwise the statement ends before the unexpected token, and
//!   parsing continues with the next statement or the tail expression:
//!   `comptime let x = 1 comptime x` is a statement without `;` followed by
//!   the tail expression.
//! - **Without an operand,** a compile-time expression ends after its
//!   `comptime`.
//! - **Unsafe blocks:** an `unsafe` without `{` forms an unsafe block with
//!   only the keyword. Inside an unsafe block, the tokens after a problem
//!   up to the block's `}` form one error node, and parsing continues after
//!   the block without further diagnostics.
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
//! - "runtime `let` bindings are not supported yet" for a `let` that does
//!   not follow `comptime`, anywhere in a function body outside unsafe
//!   blocks;
//! - "bindings are not supported in unsafe blocks yet" for a `let` or a
//!   `comptime let` in an unsafe block (the innermost block decides);
//! - "bindings are not supported in compile-time blocks yet" for a `let`,
//!   or a `comptime let` at the start of a statement (labeled on both
//!   keywords), in a compile-time block;
//! - "compile-time blocks in function bodies are not supported yet" for a
//!   `{` after `comptime` in a function body;
//! - "parenthesized expressions are not supported yet" and "nested blocks
//!   are not supported yet" for a `(` or another `{` where an expression is
//!   expected;
//! - "nested `comptime` is not allowed" for a `comptime` inside a
//!   compile-time context (the body of a compile-time block, the operand of
//!   a compile-time expression or the initializer of a `comptime let`), with
//!   a secondary label on the `comptime` that starts the context (decision
//!   0009, §5; decision 0013, §5). A
//!   `comptime let` inside an expression is not a nested `comptime` but an
//!   unexpected `let` where the operand is expected;
//! - "expected an expression or `)`, found …" (e.g. `f(,)` or `f(;)`),
//!   "expected an expression or `}`, found …" (with the help "remove this
//!   `;`" for an empty statement), "expected `,` or `)`, found …",
//!   "expected `;` or `}`, found …" (with the help "end the statement before
//!   it with `;`" if the token starts an expression), "expected a name,
//!   found …", "expected `=`, found …", "expected an expression, found …"
//!   (an initializer or operand) and "expected `;`, found …" for other
//!   tokens; "expected `{`, found …" after `unsafe`, with the help that an
//!   unsafe block is written `unsafe { … }`, or, for `extern`, that extern
//!   functions are declared among the declarations of the file.
//!
//! The primary label is on the token found; at the end of a body, it is on
//! the `}` that closes the body.
//!
//! ## Depth limit
//!
//! The expression parser keeps open argument lists and compile-time
//! expressions on an explicit stack; it recurses only into the contents of
//! unsafe blocks. Rowan, however, drops and compares trees recursively, so
//! the height of an expression's tree is limited to 256 nodes. Each call
//! adds a level to its callee and two levels to its arguments, so
//! `f(f(…f()…))` can nest 128 calls and `f()()…` can chain 255 calls; a
//! compile-time expression adds a level to its operand, and an unsafe block
//! counts as one level around its contents, which also bounds the
//! recursion. A call, compile-time expression or unsafe block beyond the
//! limit is reported as "expression is nested too deeply" on its `(`,
//! `comptime` or `unsafe`, and the rest of the body forms one error node. The statement node of an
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
//! # Injected tokens
//!
//! [`parse_tokens`] parses a run of tokens from inside a file, such as the
//! contents of a token-sequence literal that compile-time code passes to
//! `inject`, as a source file: the structural parser, the core operator
//! environment and the expression stage, with the same grammar, recovery
//! and diagnostics as for a file. The tokens are not lexed again; each
//! keeps its kind and text, and their position in the file is the
//! [offset](Parse::offset) of the result. The CST's ranges start at `0` like
//! every Rowan tree, so a consumer adds the offset to get a node's range in
//! the file; the diagnostics' spans are ranges in the file, so they point at
//! the offending tokens inside the literal.
//!
//! ```
//! use backseat_base::{SourceMap, TextSize};
//! use backseat_syntax::{SyntaxKind, parse_tokens};
//!
//! let mut sources = SourceMap::new();
//! let text = "x `{ function f() I32 { 1 } }`";
//! let file = sources.add("main.bs", text)?;
//! // The tokens between `` `{ `` and `` }` ``, as lexed with the file.
//! let lexed = backseat_syntax::lex(file, text)?;
//! let tokens: Vec<_> = lexed
//!     .tokens()
//!     .iter()
//!     .skip_while(|token| token.kind() != SyntaxKind::TokensOpen)
//!     .skip(1)
//!     .take_while(|token| token.kind() != SyntaxKind::TokensClose)
//!     .map(|&token| (token.kind(), lexed.token_text(token)))
//!     .collect();
//! let parse = parse_tokens(file, TextSize::new(4), tokens)?;
//! assert_eq!(parse.offset(), TextSize::new(4));
//! let diagnostic = &parse.diagnostics().as_slice()[0];
//! assert_eq!(diagnostic.message(), "expected `~>`, found `I32`");
//! // The label is on `I32` in the file.
//! let label = diagnostic.primary_label().ok_or("no label")?.span();
//! assert_eq!(sources.resolve(label)?, "I32");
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
//! | `E0021` | Unexpected token | "expected …, found …" (structural parser and expression stage, including stray top-level tokens, a malformed parameter list or `comptime let`, a top-level `comptime` without `{`, a body after an extern header, a missing body, `unsafe` without `{` or `extern`, and an empty statement), "unexpected `` }` ``" |
//! | `E0022` | Unclosed delimiter | "unclosed `{`", "unclosed token sequence" |
//! | `E0023` | Syntax not supported yet | "unsafe functions are not supported yet", "ABI names are not supported yet", "bindings are not supported in unsafe blocks yet", "parenthesized expressions are not supported yet", "nested blocks are not supported yet", "runtime `let` bindings are not supported yet", "bindings are not supported in compile-time blocks yet", "compile-time blocks in function bodies are not supported yet", "integer literal suffixes are not supported" |
//! | `E0024` | Operator not in the operator environment | "unsupported operator …" |
//! | `E0025` | Expression nested too deeply | "expression is nested too deeply" |
//! | `E0037` | `comptime` inside a compile-time context | "nested `comptime` is not allowed" |
//! | `E0052` | `extern` without `unsafe` | "extern functions must be declared `unsafe`" |

mod codes;
pub mod cst;
mod delimiter;
mod expression;
mod lexer;
mod literal;
mod operator;
mod parser;
mod syntax_kind;

pub use codes::not_supported_yet;
pub use cst::{BackseatLanguage, SyntaxElement, SyntaxNode, SyntaxToken};
pub use lexer::{Lexed, TextTooLargeError, Token, lex};
pub use literal::IntLiteralDigits;
pub use operator::{
    Associativity, Fixity, Operator, OperatorEnvironment, OperatorForm, Precedence,
};
pub use parser::{Parse, parse, parse_structure, parse_tokens, parse_with_environment};
pub use syntax_kind::SyntaxKind;
