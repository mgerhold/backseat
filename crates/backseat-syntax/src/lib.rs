//! Syntax of the Backseat language. Currently this crate contains the
//! handwritten, lossless lexer of the Milestone 1 subset with the
//! compile-time syntax of Milestone 2 and the compile-time blocks,
//! statements, unit literal and token sequences of Milestone 3a, the
//! parameters, extern declarations and unsafe blocks of Milestone 3a.1 and
//! the classes, type positions, paths, anonymous classes and splices of
//! Milestone 3b, and the imports, `export` and project files of Milestone
//! 3c.1, the structural parser and the
//! configurable expression parser, which together build the lossless,
//! error-tolerant concrete syntax tree (CST) with
//! [Rowan](https://docs.rs/rowan).
//!
//! [`parse`] is the entry point for the later stages and tools: it runs both
//! parsing stages with the empty operator environment and returns the full
//! CST. [`parse_structure`] runs only the structural parser, and
//! [`parse_with_environment`] runs both stages with another
//! [`OperatorEnvironment`]. [`parse_expression_stage`] runs the expression
//! stage on a structure parse with the environment of its module, the third
//! of the parsing stages of decision 0033, §11, after the operator sets of
//! the program are built (`backseat-library`). [`parse_tokens`] parses the tokens of a
//! token-sequence literal, as lexed with their file, as a source file; it is
//! the entry point for injected tokens (decision 0016,
//! `docs/decisions/0016-token-sequences-and-inject.md`, §5), see
//! [Injected tokens](#injected-tokens). [`parse_members`] parses such tokens
//! as the members of a class (decision 0021,
//! `docs/decisions/0021-reflection.md`, §11). [`parse_with_splices`] is the
//! formatter's parse mode for the contents of a literal, with splices as
//! units, see [The parse mode with splices](#the-parse-mode-with-splices).
//! [`parse_with_origins`] parses tokens that a splice put together from
//! several places, each with its [`TokenOrigin`], see
//! [Tokens with origins](#tokens-with-origins). [`parse_project_file`]
//! parses a project file, `project.bs`, see [Project files](#project-files).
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
//! (`docs/decisions/0016-token-sequences-and-inject.md`), §1, 0017
//! (`docs/decisions/0017-first-output-slice.md`), §1, 0020
//! (`docs/decisions/0020-classes-and-type-values.md`), §2 and §8, 0021
//! (`docs/decisions/0021-reflection.md`), §3, and 0025
//! (`docs/decisions/0025-modules-imports-and-the-scheduler.md`), §1 and
//! Grammar, which are authoritative; in short:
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
//!   ([`SyntaxKind::UnitKw`]), `unsafe` ([`SyntaxKind::UnsafeKw`]),
//!   `extern` ([`SyntaxKind::ExternKw`]), `class` ([`SyntaxKind::ClassKw`])
//!   the access keywords `public` ([`SyntaxKind::PublicKw`]), `private`
//!   ([`SyntaxKind::PrivateKw`]) and `protected`
//!   ([`SyntaxKind::ProtectedKw`]), `import` ([`SyntaxKind::ImportKw`]),
//!   `export` ([`SyntaxKind::ExportKw`]) and `init`
//!   ([`SyntaxKind::InitKw`], decision 0026, §1); a token is a keyword only
//!   if its whole text is the keyword (`comptimes`, `let_`, `units`,
//!   `classes`, `imports` and `inits` are identifiers, and so are `Type` and
//!   `Self`). `project` is
//!   an identifier too: only its position makes it the contextual keyword of
//!   a `project` declaration (see [Project files](#project-files)). A lone
//!   `_` is the separate token [`SyntaxKind::Underscore`].
//! - **Integer literals** ([`SyntaxKind::IntLiteral`]) are maximal sequences
//!   that start with an ASCII digit and continue with `XID_Continue`
//!   characters. Malformed literals keep this kind and get one diagnostic.
//!   Values are neither computed nor range-checked here;
//!   [`cst::Literal::digits`] gives the radix and the digits of a valid
//!   literal ([`IntLiteralDigits`]), from which lowering computes its value.
//! - **Punctuation** is `(`, `)`, `{`, `}`, `,`, `;`, `~>`, `::`
//!   ([`SyntaxKind::ColonColon`]), the splice opener `$(`
//!   ([`SyntaxKind::SpliceOpen`]) and the token-sequence delimiters `` `{ ``
//!   ([`SyntaxKind::TokensOpen`]) and `` }` `` ([`SyntaxKind::TokensClose`]),
//!   which are matched longest first, left to right, without trivia between
//!   their two characters: `` }`{ `` is `` }` `` followed by `{`, `:::` is
//!   `::` followed by `:`, and `$ (` is no splice opener.
//! - **Runs** (decision 0032, §1): every maximal sequence of adjacent
//!   *run characters* `+ - * / % < > = & | ^ ~ :`, without trivia between
//!   them, is one [`SyntaxKind::Punct`] token: `+=`, `<>`, `|>`, `*-` and
//!   `==` are one token each. The fixed tokens are matched first, and a run
//!   ends where one of them would begin: `~~>` is `~` followed by `~>`,
//!   `+//x` is `+` followed by a line comment, `+/* c */` is `+` followed by
//!   a block comment, `:::` is `::` followed by `:`, and `a::-b` is `a`,
//!   `::`, `-`, `b`; `->`, `=>` and `*/` outside a comment are runs. The
//!   lexer never looks at operator declarations or imports.
//! - **Reserved characters** (decision 0032, §1): every other ASCII symbol
//!   character, `! ? . @ # $ \ ' "`, the backtick (outside a delimiter),
//!   `[` and `]`, is a one-character [`SyntaxKind::Punct`] that is never
//!   combined: `a!=b` is `a`, `!`, `=`, `b`, and `x..y` is `x`, `.`, `.`,
//!   `y`. Whether a `Punct` is a run is decided by its first character.
//!   `#` is the hygiene marker (decision 0035, §1); see
//!   [Text-matched positions and the marker](#text-matched-positions-and-the-marker).
//! - Tokens are never lexed again: tokens that splices or concatenation
//!   place next to each other stay separate tokens, so a `-` from `$(a)`
//!   followed by a `-` from `$(b)` is never the run `--` (decision 0032,
//!   §1; decision 0021, §6).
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
//! §1, decision 0017, Grammar, decision 0020, Grammar, decision 0022, §2,
//! decision 0025, Grammar, decision 0026, Grammar, decision 0032, Grammar,
//! decision 0033, Grammar, and decision 0036, Grammar:
//!
//! ```text
//! source_file    = [ prelude_directive ] , { import_decl } , [ init_block ] ,
//!                  { declaration } ;
//! prelude_directive = "prelude" , "=" , ( "true" | "false" ) , ";" ;
//! import_decl    = "import" , IDENT , { "::" , IDENT } ,
//!                  [ "::" , "operator" , RUN ] , ";" ;
//! init_block     = "init" , block ;
//! declaration    = { attribute } , [ "export" ] ,
//!                  ( function_decl | extern_decl | class_decl
//!                  | operator_decl | precedence_decl )
//!                | comptime_block ;
//! operator_decl  = fixity , "operator" , RUN ,
//!                  "(" , qualified_name , [ "," , associativity ] , ")" ,
//!                  "=" , qualified_name , ";" ;
//! fixity         = "infix" | "prefix" ;
//! associativity  = "left" | "right" ;
//! precedence_decl = "precedence" , IDENT ,
//!                  [ "above" , group_list ] , [ "below" , group_list ] , ";" ;
//! group_list     = qualified_name , { "," , qualified_name } , [ "," ] ;
//! qualified_name = IDENT , { "::" , IDENT } ;
//! attribute      = "[" , "[" , IDENT , { "::" , IDENT } , [ attribute_args ] ,
//!                  "]" , "]" ;
//! attribute_args = "(" , balanced tokens , ")" ;
//! function_decl  = "function" , IDENT , parameters , "~>" , type_expr , block ;
//! extern_decl    = "unsafe" , "extern" , "function" , IDENT , parameters ,
//!                  "~>" , type_expr , ";" ;
//! parameters     = "(" , [ parameter , { "," , parameter } , [ "," ] ] , ")" ;
//! parameter      = IDENT , ":" , type_expr ;
//! comptime_block = "comptime" , block ;
//! class_decl     = "class" , IDENT , class_body ;
//! class_body     = "{" , { member } , "}" ;
//! member         = { attribute } , ( field | function_decl ) | comptime_block ;
//! field          = IDENT , ":" , type_expr , ";" ;
//! type_expr      = IDENT , { "(" , argument_group , ")" | "::" , IDENT }
//!                | "class" , class_body ;
//! block          = "{" , token_group , "}" ;
//! ```
//!
//! `":"` is a [`SyntaxKind::Punct`] token with the text `:`, a run of one
//! character (see
//! [Text-matched positions and the marker](#text-matched-positions-and-the-marker)),
//! and so is the glob `*` of an import. `"["` and `"]"` are
//! [`SyntaxKind::Punct`] tokens as well, so trivia may stand between the two
//! brackets of an attribute (`[ [a] ]`), and the path's first segment
//! `intrinsic` is no keyword. An attribute stands before `export`; one after
//! it is reported and still belongs to the declaration. Attributes are
//! accepted before a class; before a function, an extern declaration, a
//! field or a static function they are parsed but not supported yet, and so
//! are their arguments, whose tokens are not parsed further (see
//! [Error recovery](#error-recovery)). An import may
//! have a single name (`import shapes;`), which name resolution rejects.
//! `project IDENT ";"` at the top level is recognized as a `project`
//! declaration outside `project.bs`, an error, although `project` is no
//! keyword. `prelude`, `operator`, `infix`, `prefix`, `left`, `right`,
//! `precedence`, `above` and `below` are contextual keywords, recognized
//! only in these shapes; `true` and `false` are keywords. The prelude
//! directive must be the first item of a file (`E0021` otherwise, also for a
//! second one); an operator or precedence declaration inside a class or a
//! block is `E0021`, a `postfix` declaration or a word as an operator symbol
//! is `E0023` (not supported yet), a symbol that is not one allowed run is
//! `E0076` (an invalid operator symbol), and attributes on these
//! declarations are `E0023`. In injected tokens and in the output of a
//! transformer, an operator or precedence declaration (also an exported
//! one), the prelude directive and an operator import are `E0083` (a
//! grammar declaration in generated code, decision 0034, §9), labeled "in
//! generated code" on the first word, with the note ``a module's grammar
//! is fixed before compile-time code runs``. `true` and `false` are `E0021` where a name is
//! expected and `E0023` in an expression. An argument
//! group of a type position stays tokens for the expression stage, which
//! parses the whole type position as one expression (`type_arguments`). An
//! anonymous class in a type position has the member rules, except that a
//! compile-time block among its members is not supported yet. The body of a
//! function or compile-time block in a class is a token group, as at the top
//! level. The body of an initialization is a token group as well, which the
//! expression stage parses as the contents of a compile-time block
//! (`block_contents`, decision 0026, §2).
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
//! `comptime` keyword and a [`SyntaxKind::Block`] node like a function body;
//! an initialization is a [`SyntaxKind::InitBlock`] node with the `init`
//! keyword and a [`SyntaxKind::Block`] node.
//! A parameter is a [`SyntaxKind::Parameter`] node in the parameter list
//! with the name, the `:` and a type position; the `,` tokens are children
//! of the list. A type position that is a single name is a
//! [`SyntaxKind::TypeName`] node; one with argument groups, `::` or an
//! anonymous class is a [`SyntaxKind::TypeExpr`] node, whose contents the
//! expression stage parses into one expression. A class is a
//! [`SyntaxKind::Class`] node with the `class` keyword, the name and a
//! [`SyntaxKind::ClassBody`] node with the braces and the members:
//! [`SyntaxKind::Field`] nodes (name, `:`, type position and `;`),
//! [`SyntaxKind::Function`] nodes and [`SyntaxKind::ComptimeBlock`] nodes,
//! in source order. An attribute is a [`SyntaxKind::Attribute`] node with
//! its brackets, the path and, for arguments, a [`SyntaxKind::AttributeArgs`]
//! node from `(` to `)`; the attributes of a declaration or member are its
//! first children, before `export` and access keywords or between them, so
//! its range starts at its first attribute. An extern declaration is a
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
//! An import is a [`SyntaxKind::ImportDecl`] node with the `import`
//! keyword, the names and `::` tokens of its path and the `;`:
//!
//! ```text
//! ImportDecl
//!   ImportKw "import"
//!   Ident "shapes"
//!   ColonColon "::"
//!   Ident "Point"
//!   Semicolon ";"
//! ```
//!
//! The `export` keyword ([`SyntaxKind::ExportKw`]) is the first token of the
//! node of the declaration it marks, a function, a class, an extern
//! declaration, and, where it is rejected, a compile-time block, an import,
//! an initialization or a member, so the declaration's range starts at
//! `export`. A `project`
//! declaration outside `project.bs` is a [`SyntaxKind::ProjectDecl`] node
//! with its three tokens.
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
//!   trailing trivia, unless an unclosed class ends it (see
//!   [Error recovery](#error-recovery)); then it ends with the class's last
//!   non-trivia token.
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
//!   `function`, `comptime`, `init`, `unsafe`, `extern`, `class`, `import`
//!   or `export` keyword or `[` directly followed by `[` (the
//!   synchronization points; or the end of the file) form one error node
//!   with one diagnostic, "expected a declaration, found …", labeled on the
//!   first stray token, with the help that a declaration starts with
//!   `function`, `unsafe extern function`, `class`, `comptime` or an
//!   attribute `[[…]]` (without `comptime` in injected tokens, where a
//!   compile-time block is not supported, decision 0016, §5). A single `[`
//!   is no synchronization point. If the
//!   first stray token is an access keyword, the help is that access
//!   modifiers apply to class members instead; if it is a `$(`, the
//!   diagnostic is "unexpected `$(`", with the help that a splice is only
//!   allowed inside a token-sequence literal, and if it is a `#`,
//!   "unexpected `#`", with the help that a bound name is only allowed
//!   inside one.
//! - **Imports** (decision 0025, §6): an import after the first
//!   declaration of the file (a function, an extern function, a class or a
//!   compile-time block; not stray tokens or a `project` declaration) is
//!   reported on `import` as "imports must come before the declarations of a
//!   file", with the help to move it, and parsed as an import. A glob
//!   (`::*`), a group (`::{ … }`, skipped up to its matching `}`) and an
//!   alias (`as`) are not supported yet (`E0023`, on `*`, `{` and `as`);
//!   otherwise the first problem of the path is "expected a name, found …"
//!   or "expected `::` or `;`, found …". After a problem, the tokens up to
//!   the next `;`, which ends the import, or synchronization point form one
//!   error node of the import. In injected tokens, an import is "imports in
//!   injected code are not supported yet" (`E0023`) on `import`, without the
//!   position rule. An initialization counts as a declaration for this rule.
//! - **Initializations** (decision 0026, §1): an initialization after the
//!   first declaration of the file (as for imports) is reported on `init` as
//!   "an initialization must come directly after the imports", labeled
//!   "initialization after a declaration", with the help to move it, and
//!   parsed as an initialization. A second one is "the module has more than
//!   one `init`" (`E0004`), labeled "declared again here" with "first
//!   declared here" on the first `init`, instead of the position rule, and
//!   parsed as an initialization as well. `export` before it is
//!   "initializations cannot be exported" (`E0023`, on `export`), and in
//!   injected tokens it is "injecting initializations is not supported yet"
//!   (`E0023`, on `init`), without the other two rules. An `init` without
//!   `{` is reported like a `comptime` without `{`: "expected `{`, found …"
//!   with the help that an initialization is a block (no help in injected
//!   tokens), and it and the tokens up to the next synchronization point form
//!   one error node, which is no initialization and counts for no rule
//!   (owner answer 1 on #401). Among the members of a class, `init` is
//!   "expected a member, found `init`", and it and its block, if one follows,
//!   form one error node.
//! - **`export`** (decision 0025, §8): before a function, a class or an
//!   extern declaration it is part of the declaration. Before a
//!   compile-time block it is "exporting compile-time blocks is not
//!   supported yet", before an import "re-exports are not supported yet",
//!   and in injected tokens "injected declarations cannot be exported"
//!   (`E0023`, on `export`); the declaration is parsed as if it were absent.
//!   Followed by anything else, it is "expected a declaration after
//!   `export`, found …" (labeled like a missing header item), and the
//!   `export` keywords and the stray tokens after them up to the next
//!   declaration form one error node; a run of `export` keywords is reported
//!   once. `unsafe export extern …` is "expected `extern`, found `export`",
//!   with the help to write `export` first, as the header's first problem;
//!   the `export` stays in the extern declaration.
//! - **Attributes** (decision 0036, §1–§6): a malformed attribute reports
//!   the first problem of its list, "expected an attribute path, found …"
//!   (also for `Self`), "expected `]`, found …" (for a `,` with the help to
//!   write each attribute in its own brackets) or "expected `)`, found …",
//!   and it and the tokens up to the next synchronization point, the `}`
//!   that closes a class, or up to and including a `]` directly followed by
//!   `]` form an error node in the list; the declaration that follows is
//!   parsed with the well-formed attributes. Attributes after `export` are
//!   "attributes must come before `export`" (`E0021`), labeled on that
//!   list, with a suggested edit that moves it before `export`. Before a
//!   function, an extern declaration, a field or a static function, each
//!   well-formed attribute that is not `intrinsic::` is "attributes on
//!   functions are not supported yet" (… "on extern declarations", "on
//!   fields", "on static functions"; `E0023`, on the attribute); otherwise
//!   arguments are "attribute arguments are not supported yet" (`E0023`, on
//!   the parentheses). Before a nested class or an extern declaration in a
//!   class only the member's own `E0023` is reported. Before a compile-time
//!   block, `init`, an import, a `project` declaration, the `}` of a class or
//!   the end of the text, the list is "expected a declaration after
//!   attributes, found …" (`E0021`), it forms an error node, and the item
//!   that follows is parsed as usual; in a class, `init` and an import only
//!   have their own "expected a member". Before a token that starts no
//!   declaration, the attributes are part of the stray tokens.
//! - **`project` declarations** (decision 0025, §1): `project IDENT ;` at
//!   the top level is "a `project` declaration is only allowed in
//!   `project.bs`" (`E0063`), labeled on `project`.
//! - **Compile-time blocks:** a `comptime` at the top level that is not
//!   followed by `{` is reported as "expected `{`, found …" on the token
//!   after it, with the help that compile-time code among the declarations
//!   is a block (none in injected tokens); the `comptime` and the tokens up
//!   to the next
//!   synchronization point form one error node. If that token is the next
//!   declaration's keyword or the end of the file, the label is empty,
//!   right after `comptime`.
//! - **Classes** (decision 0020, §1–§3): a class header follows the
//!   recovery of a function header with the items name and `{`; a missing
//!   name is "expected a class name, found …", and the body is parsed as if
//!   the name were present. The body runs to the `}` that matches its `{`,
//!   with braces and literals matched by kind. If it is not closed, "unclosed
//!   `{`" is reported on the `{` with the note that the class ends before the
//!   next `class` or at the end of the file, and the class ends before the
//!   next `class` keyword, or `export` followed by `class`, that starts a
//!   member at its member level; a
//!   `class` in a type position, such as the field type `a: class { … }`,
//!   does not end it. An unclosed anonymous class follows the same rule
//!   wherever it stands, see the type positions and bodies below. Among the
//!   members:
//!   - a token that cannot start a member is "expected a member, found …",
//!     with the help that names the kinds of members (without compile-time
//!     blocks in an anonymous class and in injected members, where they are
//!     not supported), optionally after attributes; it and the tokens up
//!     to the next `;` (included), member keyword, `[[` or `}` form one
//!     error node; braces and literals in it are skipped as units;
//!   - access keywords before a member are reported once, on the first, as
//!     "access modifiers are not supported yet" (`E0023`), and an `export`
//!     before it as "class members cannot be exported" (`E0023`, decision
//!     0025, §8), and the member is parsed as if they were absent;
//!   - an `import` is "expected a member, found `import`", like another
//!     token that cannot start a member;
//!   - an extern declaration is "extern declarations in classes are not
//!     supported yet" (`E0023`) on `unsafe` and is parsed as at the top
//!     level; a nested class is "nested classes are not supported yet"
//!     (`E0023`) on `class`, and it, its name and its braces form one error
//!     node; a `comptime` without `{` is reported like at the top level,
//!     with the help that compile-time code among the members is a block
//!     (none in an anonymous class and in injected members);
//!   - a field reports only its first problem ("expected `:`", "expected a
//!     type name", "expected `;`") and skips to the next `;`, member keyword
//!     or `}`; a `=` where the `;` is expected gets the help that fields have
//!     no initializers, and a missing `;` before the next `name :` is the
//!     field's only problem;
//!   - the label of a missing part of a member that is found to be missing
//!     at the `}` (or `` }` ``) that closes the class, or at the next field,
//!     is empty and lies directly after the member's last token, as before
//!     a member keyword; the message names the token found, as in
//!     ``expected `;`, found `}` `` (owner, #339). So the label lies on the
//!     member, not on the class's `}` or the next member, and the formatter
//!     keeps only that member verbatim (decision 0020, §12);
//!   - function headers use the header recovery above, and the access
//!     keywords are synchronization points as well.
//! - **Type positions:** an argument group that is not closed before a `{`,
//!   `}`, `;` or synchronization point is "expected `)`, found …"; a `::`
//!   that is not followed by a name is "expected a name, found …". In a
//!   parameter, `x::I32` is "expected `:`, found `::`". An argument group
//!   skips literals, `$( … )` and the braces of `class { … }` and
//!   `unsafe { … }` as units. An unclosed anonymous class in a type
//!   position, directly or in an argument group, is "unclosed `{`" with the
//!   note of a class; it ends like a declared class, and it is the only
//!   problem of its declaration: the argument groups and the parameter list
//!   around it and the declaration end where it ends, without further
//!   diagnostics.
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
//!   functions are declared without a body, at the top level only: in a
//!   class, an extern declaration is not supported yet. `unsafe function` is reported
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
//!   braces. If an anonymous class `class {` in the body (outside literals)
//!   is still open at the end of the file, the first one is reported
//!   instead of the body's `{`, as an unclosed class, and the body ends
//!   where that class ends (decision 0020, §2).
//! - **Literals as units:** wherever tokens are skipped (stray tokens, the
//!   tokens of a header, a parameter or a member), a token-sequence literal
//!   is skipped as one unit up to its matching `` }` ``, with its splices,
//!   so no declaration is parsed from its contents.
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
//!   does not recurse, except into unsafe blocks, anonymous classes and
//!   splices, whose nesting the [depth limit](#depth-limit) bounds, so
//!   hostile input such as deeply nested braces cannot overflow the stack.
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
//! §10 (the second is the construction of the operator environment). It is
//! a shift/reduce parser over operator frames (decision 0032, §14): literals
//! and names are its atoms, calls, paths and grouping parentheses are built
//! in, and every infix and prefix operator comes from the
//! [`OperatorEnvironment`] passed to it, with its precedence group and
//! associativity. [`parse`] uses the empty environment, which has no
//! operators, until the operator sets of a module are built (decision 0031,
//! §20). Compile-time syntax is core syntax, not part of the environment.
//! The stage parses the
//! token group of every body, the type positions with argument groups,
//! paths or anonymous classes, and the splices of token-sequence literals
//! according to the expression grammar of decision 0005, §8, as amended by
//! decisions 0009, §3, 0013, §1, 0016, §1, 0017, Grammar, 0020, Grammar,
//! 0021, Grammar, 0022, §2, 0032, Grammar, and 0035, Grammar:
//!
//! ```text
//! body_contents   = { statement } , [ expression ] ;  (* a function body *)
//! block_contents  = { expr_stmt } , [ expression ] ;  (* a compile-time block or init *)
//! unsafe_contents = { expr_stmt } , [ expression ] ;  (* an unsafe block *)
//! statement      = comptime_let | expr_stmt ;
//! comptime_let   = "comptime" , "let" , IDENT , "=" , expression , ";" ;
//! expr_stmt      = expression , ";" ;
//! expression     = comptime_expr | operator_expr ;
//! comptime_expr  = "comptime" , expression ;
//! operator_expr  = operand , { INFIX_OP , operand } ;  (* grouped by the environment *)
//! operand        = PREFIX_OP , operand | postfix_expr ;
//! postfix_expr   = primary , { call_suffix | path_suffix } ;  (* no path after paren_expr *)
//! primary        = INT | IDENT | BOUND_NAME | "unit" | token_sequence | class_expr
//!                | unsafe_block | paren_expr ;
//! unsafe_block   = "unsafe" , "{" , unsafe_contents , "}" ;
//! paren_expr     = "(" , expression , ")" ;
//! token_sequence = "`{" , { token | splice | marked_path | token_sequence } , "}`" ;
//!                                                  (* tokens unparsed *)
//! splice         = "$(" , expression , ")" ;
//! marked_path    = "#" , IDENT , { "::" , IDENT } ;  (* no trivia after "#" *)
//! class_expr     = "class" , class_body ;         (* member rules *)
//! call_suffix    = "(" , [ arguments ] , ")" ;
//! path_suffix    = "::" , IDENT ;
//! arguments      = expression , { "," , expression } , [ "," ] ;
//! type_arguments = postfix_expr ;                  (* a type position *)
//! ```
//!
//! `"="` is a [`SyntaxKind::Punct`] token with the text `=`, a run of one
//! character (see
//! [Text-matched positions and the marker](#text-matched-positions-and-the-marker)), `";"` a
//! [`SyntaxKind::Semicolon`]. `comptime` followed by `let` starts a
//! `comptime let`; anything else that starts an expression starts an
//! expression, which is an expression statement if `;` follows it and the
//! tail expression if the body ends after it. `comptime` followed by
//! anything but `let` starts a compile-time expression, a prefix with the
//! lowest precedence: its operand is the whole expression to its right, so
//! `comptime f()()` evaluates `f()()`, and `comptime a + b` evaluates
//! `a + b`. `comptime` stands only at the start of an expression, of an
//! argument or of parenthesized contents, never as the operand of an
//! operator (decision 0032, §10): `(comptime f)(x)` applies it to `f`
//! alone. The whole body of a compile-time
//! block is a compile-time context (decision 0013, §1), and so is a type
//! position (decision 0020, §7). The body of an initialization is parsed
//! as that of a compile-time block, with its `init` keyword as the start of
//! the context (decision 0026, §2); a binding in it is reported without the
//! help to call a function, which an initialization cannot do. `init` is no
//! expression: in a body it is an unexpected token. The contents of a token-sequence literal
//! are not part of any context: they are not parsed, except for its
//! splices, each of which is parsed as one expression in the context of the
//! literal (decision 0021, §4). A splice belongs to the innermost literal
//! that contains it, so the splices of a nested literal stay tokens of the
//! outer literal. So does a marked path (decision 0035, §2), the only other
//! node of a literal's contents. `BOUND_NAME` occurs only in generated code
//! (see [Text-matched positions and the
//! marker](#text-matched-positions-and-the-marker)). The body of an anonymous class is parsed with the member
//! rules of the structural parser, and the bodies of its members as any
//! other bodies, each in a context of its own. A `::` follows a name, a
//! call or another path; `comptime` applies to the whole path to its right,
//! as to a call. An unsafe block is a primary (decision 0032, Grammar;
//! decision 0017, §5, amended by #510), so it takes a call suffix:
//! `unsafe { f }()` is a call, and so is an unsafe block statement followed
//! by `(x)` without a `;`, since like any expression it needs a `;` as a
//! statement. Like an anonymous class, it takes no path (``unexpected `::` ``,
//! decision 0020, §8). Parentheses take a call suffix but no path:
//! `(f)(x)` calls `f`, while `(Point)::seen()` is ``unexpected `::` ``.
//!
//! **Operators** (decision 0032, §3, §8, §9, §14): an infix operator is a
//! run ([`SyntaxKind::Punct`]) that is an active infix operator of the
//! environment and follows a complete operand; a prefix operator is an
//! active prefix run where an operand starts. When an infix operator
//! follows an operand, it is compared with the innermost open operator:
//! one of a higher group shifts, one of a lower group reduces, equal groups
//! shift if both are right-associative and reduce if both are
//! left-associative; every other case, and unrelated groups, need
//! parentheses (`E0079`). A prefix operator's operand extends over infix
//! operators of higher groups and ends before lower ones; an infix operator
//! of its own or of an unrelated group needs parentheses. As the right
//! operand of an infix operator, and inside another prefix operator, a
//! prefix operator needs no relation (`a * -b`, `- -x`). Operators that
//! never meet need no relation (`a %% b + c * d`).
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
//! operand expression, or a [`SyntaxKind::ParenExpr`] node with the `(`, the
//! expression and the `)` if it is closed, or a [`SyntaxKind::InfixExpr`]
//! node with the left operand, the operator token and the right operand, or
//! a [`SyntaxKind::PrefixExpr`] node with the operator token and the
//! operand, or a [`SyntaxKind::UnsafeBlock`] node with the
//! `unsafe` keyword and a [`SyntaxKind::Block`] node (the `{`, a token
//! group with the parsed contents, and the `}` if it is closed), or a
//! [`SyntaxKind::Path`] node with the left expression, the `::` and the name
//! (an [`SyntaxKind::Ident`] token), or a [`SyntaxKind::ClassExpr`] node
//! with the `class` keyword and a [`SyntaxKind::ClassBody`] node as in a
//! class declaration. A splice is a [`SyntaxKind::Splice`] node in the
//! token-sequence node, with the `$(`, the expression and the `)`. A
//! [`SyntaxKind::TypeExpr`] node contains the expression of its type
//! position. Chained calls and paths nest to the left: in `f()()`, the
//! callee of the outer call is the call `f()`, and `Box(I32)::get()` is the
//! call of the path whose left side is the call `Box(I32)`. The token group of `main`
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
//! ends in lacks its `)`, `comptime )` has no operand and `f(1 +)` has an
//! infix application without its right operand. Skipped tokens are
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
//!   parsing them, except for their splices. Where an erroneous argument is
//!   skipped, a literal is skipped as one unit, with its splices. An
//!   unclosed literal, which the structural parser reported, counts as the
//!   body's first problem and ends at its last token.
//! - **Splices** run to the `)` that matches their `$(`, counting `(`, `$(`
//!   and `)` and skipping nested literals as units. A splice that the
//!   literal's end closes first is reported as "unclosed `$(`" on the `$(`
//!   and ends with the literal's last token before its `` }` ``. The
//!   problems of a splice's expression follow the rules of a body, with the
//!   splice's `)` as its end.
//! - **In a statement,** if a part (the name, `=`, the initializer or `;`)
//!   is not found and the next token is a later part, the part is missing
//!   and parsing continues with that token: `comptime let x 42;` lacks only
//!   the `=`. Otherwise the statement ends before the unexpected token, and
//!   parsing continues with the next statement or the tail expression:
//!   `comptime let x = 1 comptime x` is a statement without `;` followed by
//!   the tail expression.
//! - **Without an operand,** a compile-time expression ends after its
//!   `comptime`, and an operator application after its operator.
//! - **Inside parentheses,** the tokens after a problem up to the matching
//!   `)` form one error node, and parsing continues after it.
//! - **Operators that need parentheses** (`E0079`) end the body: the
//!   remaining tokens form one error node. So do the problems of the
//!   operators of an error group (decision 0032, §7), silently.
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
//! - for a run where an operand or an operator may stand that is not an
//!   active operator of the position (`E0024`, "not an active operator
//!   here"): "`*` is not a prefix operator" or "`~` is not an infix
//!   operator" if the other fixity is active, else "unknown operator `<>`";
//!   with the help "add a space between the operators: `* -`" if the run
//!   splits into an active operator of the position followed by active
//!   prefix operators (the first split from the left). A reserved character
//!   and the runs `=`, `:` and `=>` are unexpected tokens instead;
//! - "the operators `<+` and `+>` cannot be combined without parentheses"
//!   (`E0079`) on the later operator, with a secondary label on the earlier
//!   one, a note on the reason and the help "add parentheses around the
//!   operation that comes first";
//! - "expected an expression, found `comptime`" for a `comptime` as the
//!   operand of an operator, with the help to put it in parentheses;
//! - "expected an expression, found `)`" for `()`, with the help "the unit
//!   value is `unit`"; "tuples are not supported yet" (`E0023`) on the first
//!   `,` of `(a, b)`; "expected `)`, found …" after parenthesized contents;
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
//! - "nested blocks are not supported yet" for another `{` where an
//!   expression is expected;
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
//!   functions are declared among the declarations of the file, and after
//!   `class`, with the help that an anonymous class is written
//!   `class { … }`;
//! - "classes are only declared at the top level" on the name of a named
//!   class in an expression;
//! - "unexpected `::`" after a literal, `unit`, a token sequence, an
//!   anonymous class, an unsafe block or parentheses, with the help that the left side of
//!   `::` is a type name or a call that returns a type, and "expected a
//!   name, found …" after a `::`;
//! - "unexpected `$(`" for a splice outside a token-sequence literal, with
//!   the help that a splice is only allowed inside one, and "expected an
//!   expression, found `)`" for an empty splice;
//! - "compile-time blocks in anonymous classes are not supported yet" for a
//!   compile-time block among the members of an anonymous class; the other
//!   problems of its members are those of the structural parser;
//! - "nested `comptime` is not allowed" also for a `comptime` in a type
//!   position, with the secondary label on the type position, and in a
//!   splice of a literal in a compile-time context;
//! - "operators in type positions are not supported yet" and "parenthesized
//!   types are not supported yet" (`E0023`, decision 0032, §15) for an
//!   operator or a `(` at the top of a type position, whatever the
//!   environment; the arguments of a call in a type position are ordinary
//!   expressions.
//!
//! The primary label is on the token found; at the end of a body, it is on
//! the `}` that closes the body (at the end of a splice, on its `)`).
//!
//! ## Depth limit
//!
//! The expression parser keeps open argument lists, compile-time
//! expressions, parentheses and operator applications on an explicit stack; it recurses only into the contents of
//! unsafe blocks. Rowan, however, drops and compares trees recursively, so
//! the height of an expression's tree is limited to 256 nodes. Each call
//! adds a level to its callee and two levels to its arguments, so
//! `f(f(…f()…))` can nest 128 calls and `f()()…` can chain 255 calls; a
//! compile-time expression adds a level to its operand, a path adds a level
//! to its left side, an operator application is one level higher than its
//! highest operand, parentheses add a level to their contents, an unsafe block and an anonymous class (decision 0020,
//! §2) count as one level around their contents, and a splice counts as two
//! levels (the literal and the splice) around its expression, which also
//! bounds the recursion. A call, compile-time expression, path, unsafe
//! block, anonymous class, splice, operator application or parentheses
//! beyond the limit is reported as "expression is nested too deeply" on its
//! `(`, `comptime`, `::`, `unsafe`, `class`, `$(` or operator, and the rest of the body forms one error
//! node. The statement node of an initializer is not part of the
//! expression's height.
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
//! use backseat_syntax::{Associativity, OperatorEnvironment, parse, parse_with_environment};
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
//! // Operators come from the environment: without it, `+` is unknown.
//! let text = "function main() ~> I32 { 1 + 2 }";
//! let messages: Vec<_> = backseat_syntax::parse(file, text)?
//!     .diagnostics()
//!     .iter()
//!     .map(|d| d.message().to_owned())
//!     .collect();
//! assert_eq!(messages, ["unknown operator `+`"]);
//! let mut environment = OperatorEnvironment::new();
//! let additive = environment.add_group("Additive");
//! environment.add_infix("+", additive, Associativity::Left);
//! let parse = parse_with_environment(file, text, &environment)?;
//! assert!(parse.diagnostics().is_empty());
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```
//!
//! # Injected tokens
//!
//! [`parse_tokens`] parses a run of tokens from inside a file, such as the
//! contents of a token-sequence literal that compile-time code passes to
//! `inject`, as a source file: the structural parser, the given operator
//! environment (the operator set at the insertion site, decision 0034,
//! §6) and the expression stage, with the same grammar, recovery
//! and diagnostics as for a file. The tokens are not lexed again; each
//! keeps its kind and text, and their position in the file is the
//! [offset](Parse::offset) of the result. The CST's ranges start at `0` like
//! every Rowan tree, so a consumer adds the offset to get a node's range in
//! the file; the diagnostics' spans are ranges in the file, so they point at
//! the offending tokens inside the literal. A class declaration among the
//! tokens is parsed like one in a file.
//!
//! ```
//! use backseat_base::{SourceMap, TextSize};
//! use backseat_syntax::{OperatorEnvironment, SyntaxKind, parse_tokens};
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
//! let parse = parse_tokens(file, TextSize::new(4), tokens, &OperatorEnvironment::new())?;
//! assert_eq!(parse.offset(), TextSize::new(4));
//! let diagnostic = &parse.diagnostics().as_slice()[0];
//! assert_eq!(diagnostic.message(), "expected `~>`, found `I32`");
//! // The label is on `I32` in the file.
//! let label = diagnostic.primary_label().ok_or("no label")?.span();
//! assert_eq!(sources.resolve(label)?, "I32");
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```
//!
//! [`parse_members`] parses such tokens as one or more members of a class
//! (decision 0021, §11, `injected_members`), with the member rules of the
//! structural parser and then the expression stage. The root of its CST is
//! a [`SyntaxKind::ClassBody`] node without braces ([`Parse::members`]); a
//! `}` or `` }` `` among the tokens is reported as "expected a member,
//! found …".
//!
//! Imports and `export` are not supported in injected tokens (decision
//! 0025, §6, §8): an import is "imports in injected code are not supported
//! yet", an `export` before a declaration "injected declarations cannot be
//! exported" and before a member "class members cannot be exported"
//! (`E0023`).
//!
//! # Project files
//!
//! [`parse_project_file`] lexes and parses the text of a project file,
//! `project.bs` (decision 0025, §1, Grammar), as
//!
//! ```text
//! project_file = "project" , IDENT , ";" ;
//! ```
//!
//! surrounded by comments and whitespace. The root of its CST is a
//! [`SyntaxKind::ProjectFile`] node with a [`SyntaxKind::ProjectDecl`] node,
//! whose first token is the identifier `project`, and error nodes for the
//! other tokens; [`ProjectParse::name`] is the project's name with its
//! span if the declaration is valid. A missing name or `;` is `E0021`, the
//! declaration's first problem, and the tokens up to the next `;` belong to
//! the declaration (`project ;` has only that diagnostic and no name). A
//! file without a declaration, and any other token in it, are `E0063`, once
//! per file: ``the project file has no `project` declaration`` at the end of
//! the file, with a help that adds a declaration named after the suggested
//! name (the project directory's) if that is a valid name, and otherwise
//! ``add `project <name>;` ``, or ``the project file contains only the
//! `project` declaration`` on the first extra token, with a secondary label
//! on the first declaration's name if it starts a second declaration. A name
//! whose first character other than `_` is uppercase is `E0055`, with the
//! help to lowercase it.
//!
//! ```
//! use backseat_base::SourceMap;
//! use backseat_syntax::parse_project_file;
//!
//! let mut sources = SourceMap::new();
//! let text = "// The demo.\nproject shapes_demo;\n";
//! let file = sources.add("project.bs", text)?;
//!
//! let parse = parse_project_file(file, text, Some("shapes_demo"))?;
//! assert!(parse.diagnostics().is_empty());
//! let name = parse.name().ok_or("no name")?;
//! assert_eq!(name.text(), "shapes_demo");
//! assert_eq!(sources.resolve(name.span())?, "shapes_demo");
//!
//! let parse = parse_project_file(file, "", Some("shapes_demo"))?;
//! let diagnostic = &parse.diagnostics().as_slice()[0];
//! assert_eq!(diagnostic.message(), "the project file has no `project` declaration");
//! assert_eq!(diagnostic.help(), ["add `project shapes_demo;`"]);
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```
//!
//! # Operand groups and the expression fragment
//!
//! The output of a transformer (decision 0034, §3–§5) is parsed as one
//! expression ([`Fragment::Expression`]) with the operator set of the
//! insertion site. Each operand that the transformer received is wrapped
//! in an **invisible group**: a [`SyntaxKind::GroupOpen`] with the
//! operator's symbol as its text, the operand's tokens and a
//! [`SyntaxKind::GroupClose`]. The parser treats a group like parentheses:
//! it is one primary ([`SyntaxKind::OperandGroup`]) that calls and paths may
//! follow; it counts as one level of nesting (`E0025`), and its contents
//! start a fresh count. Contents that are not one expression are `E0034`
//! (an internal compiler error). A group where a name, a path or a type
//! must stand is `E0021` with the note ``these tokens come from an operand
//! of `<>` ``; in a type position, a group stands for the name or path it
//! holds. An empty output and tokens after the expression are `E0021`
//! (``…, found the end of the expansion``); an operator that the insertion
//! site does not have is `E0024` with its import help. A negative value
//! spliced into a literal is a group with empty text around `-` and its
//! digits (decision 0035, §12), named "a spliced negative value" in
//! messages.
//!
//! # Tokens with origins
//!
//! The tokens of a sequence that a splice created (decision 0021, §5, §8)
//! are not a contiguous run of one file: a token taken over from another
//! literal keeps the span where it was written, and a token that the splice
//! created (an integer literal, a type's name) has the span of the splice.
//! [`parse_with_origins`] parses such tokens, each with its [`TokenOrigin`]
//! (its span, its literal and the splice that took it over or created it),
//! as declarations or as members. The tokens are not lexed again, so two
//! tokens side by side stay two tokens. The CST's ranges are mapped to
//! spans by a [`SpanMap`] ([`Parse::span`], [`Parse::span_map`]):
//!
//! - a range from its first to its last token, if both were written in the
//!   same literal in this order, maps to the span between them; otherwise
//!   it maps to its first token's span;
//! - an empty range at the end of the tokens maps to the end given to the
//!   parse, such as the closing `` }` `` of the creating literal.
//!
//! The diagnostics of the parse are mapped the same way, so they point at
//! the tokens' origins.
//!
//! # The parse mode with splices
//!
//! [`parse_with_splices`] lexes and parses a text as declarations or as
//! class members ([`Fragment`]) with each splice `$(…)` accepted as one
//! unit where an expression, a type or a name may stand (decision 0021,
//! §15; owner, #339). The formatter parses the contents of a token-sequence
//! literal with it to decide whether they are formatted, with the operator
//! environment of the module in which the literal is written (decision
//! 0032, §17, "Literal contents"). Outside this mode,
//! `$(` outside a literal stays ``unexpected `$(` `` (`E0021`).
//!
//! - **Names:** the name of a field, a function (also a static function and
//!   an extern declaration) or a class may be a splice. It is a
//!   [`SyntaxKind::Splice`] node in place of the [`SyntaxKind::Ident`]
//!   token, with the `$(`, the expression and the `)`, so the typed views
//!   return no name for it. A splice followed by `:` starts a field, also
//!   for the rule of a missing `;` before the next field.
//! - **Types:** a type position may start with a splice; it is a
//!   [`SyntaxKind::TypeExpr`], and calls and paths may follow the splice.
//! - **Expressions:** a splice is an atom, like a name: calls and `::` may
//!   follow it, and it may start a statement or an initializer.
//! - The splice runs to the `)` that matches its `$(`, as in a literal
//!   (decision 0021, §4); an unclosed or empty splice and the problems of
//!   its expression are reported as in a literal. The splices of a
//!   token-sequence literal in the text belong to that literal, as in
//!   [`parse`].
//! - A splice in any other position (a parameter name, the name after
//!   `::`, in place of a keyword or a delimiter) is a syntax error, reported
//!   as ``unexpected `$(` `` wherever the parser reports the token found.
//!   The formatter only needs to know that there is one.
//! - The depth limit counts each splice as two levels around its
//!   expression, as in a literal.
//!
//! ```
//! use backseat_base::SourceMap;
//! use backseat_syntax::{Fragment, OperatorEnvironment, parse_with_splices};
//!
//! let mut sources = SourceMap::new();
//! let text = "$(field_name(T, 0)): I32; function $(field_name(T, 0))() ~> I32 { 0 }";
//! let file = sources.add("mirror.bs", text)?;
//!
//! let operators = OperatorEnvironment::new();
//! let parse = parse_with_splices(file, text, Fragment::Members, &operators)?;
//! assert!(parse.diagnostics().is_empty());
//! assert_eq!(parse.members().ok_or("no members")?.members().count(), 2);
//! // As declarations, the field is a stray token.
//! let parse = parse_with_splices(file, text, Fragment::Declarations, &operators)?;
//! assert!(!parse.diagnostics().is_empty());
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```
//!
//! # Text-matched positions and the marker
//!
//! The built-in syntax matches some [`SyntaxKind::Punct`] tokens by their
//! text (decision 0032, §2): the `=` of `comptime let`, the `:` of
//! parameters and fields and the glob `*` of an import. There each is a run
//! of one character. A longer run there is ``expected `=`, found `=-` ``
//! (`E0021`, an unexpected token), labeled on the run; when the run starts
//! with the expected character, the help ``add a space: `= -` `` splits it
//! after that character (``expected `:`, found `:-` `` with ``add a space:
//! `: -` ``). In place of the glob, a longer run that starts with `*` is
//! ``expected a name or `*`, found `**` `` with ``add a space: `* *` ``; any
//! other token there stays ``expected a name, found … ``. A `::` where `:`
//! is expected keeps ``expected `:`, found `::` `` without the help, since
//! `::` is a fixed token, not a run.
//!
//! The reserved character `#` is the hygiene marker (decision 0035, §1).
//! Outside the contents of a token-sequence literal, also inside a splice's
//! expression, it is ``unexpected `#` `` (`E0021`), labeled on `#` "not
//! inside a token sequence", with the help ``a bound name `#name` is only
//! allowed inside a token-sequence literal``, wherever the structural
//! parser or the expression stage reports the token found, as for `$(`.
//!
//! Inside a literal's contents, the expression stage groups `#` and the
//! path that directly follows it, `#helper` or `#shapes :: Point`, into a
//! [`SyntaxKind::MarkedPath`] node of the innermost literal (decision 0035,
//! §2); trivia is allowed between the segments, not after `#`. A marked
//! path inside a nested literal belongs to the nested literal: its tokens
//! are taken raw and parsed when the nested literal's code is. The errors
//! of a marked path are reported as the literal's contents are taken; as
//! every problem of a body, only if it is the body's first:
//!
//! - trivia after `#`: ``unexpected whitespace after `#` ``
//!   (``unexpected comment after `#` ``, `E0021`), labeled "no whitespace
//!   allowed here" (``no comment allowed here``) on the trivia, with the
//!   help ``write the name directly after `#` ``;
//! - a token after `#` that is no name, also a keyword such as `unit`:
//!   ``expected a name after `#`, found `(` `` (`E0021`), labeled
//!   "expected a name" on that token, and at the end of the literal on `#`,
//!   "expected a name after it";
//! - an operator run after `#`: ``binding an operator is not supported
//!   yet`` (`E0023`), labeled on `#` and the run.
//!
//! In the formatter's mode ([`parse_with_splices`]), a marked path is one
//! unit wherever a name or a type name refers to something: an atom of an
//! expression or a type position, and the path of an attribute
//! (`[[#add_fields]]`, decision 0035, §6).
//!
//! Generated code holds **bound names** instead (decision 0035, §6): one
//! [`SyntaxKind::BoundName`] token per marked path, with the text `#helper`,
//! which semantic analysis creates and [`parse_with_origins`] parses. A
//! bound name stands where a name or type name refers to something
//! ([`NameRef`](cst::NameRef), [`TypeName`](cst::TypeName)) and as the
//! whole path of an attribute, `[[#add_fields]]`
//! ([`Attribute::bound_name`](cst::Attribute::bound_name)); where a name is
//! declared, in an import path and after `::`, it is ``expected a name,
//! found the bound name `#helper` `` (`E0021`). The lexer never produces
//! one.
//!
//! # Diagnostic codes
//!
//! Every lexical and syntax diagnostic has a code (development guide §6.1).
//! The codes are grouped by cause, one code per kind of fix; each diagnostic
//! keeps its specific message:
//!
//! | Code | Cause | Messages |
//! | --- | --- | --- |
//! | `E0004` | A name declared twice; in the syntax, a second initialization | "the module has more than one `init`" |
//! | `E0014` | Unexpected character | "unexpected character …", "unexpected characters …" |
//! | `E0015` | Malformed integer literal | "uppercase prefix …", "missing digits after …", "`_` is only allowed between digits", "leading zeros are not allowed in decimal literals…", "invalid digit … in … literal" |
//! | `E0016` | Unterminated block comment | "unterminated block comment" |
//! | `E0017` | Lone carriage return | "lone carriage return; use `\n` or `\r\n` line endings" |
//! | `E0018` | Byte order mark | "byte order mark is not allowed" |
//! | `E0019` | Bidirectional formatting character in a comment | "bidirectional formatting character … in a comment" |
//! | `E0020` | Identifier not in Unicode Normalization Form C | "identifier … is not in Unicode Normalization Form C" |
//! | `E0021` | Unexpected token | "expected …, found …" (structural parser and expression stage, including stray top-level tokens, a malformed parameter list or `comptime let`, a top-level `comptime` without `{`, a body after an extern header, a missing body, `unsafe` without `{` or `extern`, an empty statement, a class without a name, a token that cannot start a member, a malformed field or field initializer, `x::I32` in a parameter, an unclosed argument group of a type position, a `::` without a name, `class` without `{`, an empty splice, a malformed import path, `export` without a declaration or after `unsafe`, a missing project name or `;` in `project.bs`, `init` without `{`, `init` among the members of a class, a malformed attribute and an attribute list before no declaration; a longer run where `=`, `:` or the glob `*` is matched by its text, with the help "add a space: …"), "unexpected `` }` ``", "unexpected `::`", "unexpected `$(`", "unexpected `#`" (the marker outside a token-sequence literal), "unexpected whitespace after `#`", "unexpected comment after `#`", "expected a name after `#`, found …" (a marked path in a token-sequence literal), "expected a name, found the bound name …" (a bound name of generated code where a name is declared), "classes are only declared at the top level", "imports must come before the declarations of a file", "an initialization must come directly after the imports", "attributes must come before `export`", "operator declarations are only allowed at the top level of a file", "the prelude directive must be the first item of the file", "the prelude directive can appear only once", "expected `true` or `false`, found …" |
//! | `E0022` | Unclosed delimiter | "unclosed `{`" (also of a class), "unclosed token sequence", "unclosed `$(`" |
//! | `E0023` | Syntax not supported yet | "unsafe functions are not supported yet", "ABI names are not supported yet", "access modifiers are not supported yet", "extern declarations in classes are not supported yet", "nested classes are not supported yet", "compile-time blocks in anonymous classes are not supported yet", "bindings are not supported in unsafe blocks yet", "nested blocks are not supported yet", "runtime `let` bindings are not supported yet", "bindings are not supported in compile-time blocks yet", "compile-time blocks in function bodies are not supported yet", "integer literal suffixes are not supported", "glob imports are not supported yet", "import aliases are not supported yet", "import groups are not supported yet", "re-exports are not supported yet", "imports in injected code are not supported yet", "exporting compile-time blocks is not supported yet", "class members cannot be exported", "injected declarations cannot be exported", "initializations cannot be exported", "injecting initializations is not supported yet", "binding an operator is not supported yet" (`#` before an operator run in a token-sequence literal), "attributes on functions are not supported yet" (also on extern declarations, fields and static functions), "attribute arguments are not supported yet", "tuples are not supported yet" (on the first `,` of `(a, b)`), "operators in type positions are not supported yet", "parenthesized types are not supported yet", "postfix operators are not supported yet", "word operators are not supported yet", "Boolean values are not supported yet", "attributes on operator declarations are not supported yet" |
//! | `E0024` | Operator not in the operator environment | "unknown operator …" (naming the whole run, e.g. `` `<>` ``), "`*` is not a prefix operator", "`~` is not an infix operator", with the help "add a space between the operators: …" if the run splits, and the help "import it: `import digits::operator <>;`" or the note "exported by …" if modules of the program export the operator |
//! | `E0083` | A grammar declaration in generated code | "operator declarations are not allowed in generated code", "precedence declarations are not allowed in generated code", "the prelude directive is not allowed in generated code", "operator imports are not allowed in generated code" (note: "a module's grammar is fixed before compile-time code runs") |
//! | `E0034` | Internal compiler error | "internal compiler error: the tokens of an operand do not form one expression" (the contents of an invisible operand group) |
//! | `E0076` | Invalid operator symbol | "invalid operator symbol `::`", with a note on the reason |
//! | `E0025` | Expression nested too deeply | "expression is nested too deeply" (calls, `comptime`, operators and parentheses each add a level) |
//! | `E0079` | Operators that need parentheses | "the operators `<+` and `+>` cannot be combined without parentheses" |
//! | `E0037` | `comptime` inside a compile-time context (also a type position or a splice in one) | "nested `comptime` is not allowed" |
//! | `E0052` | `extern` without `unsafe` | "extern functions must be declared `unsafe`" |
//! | `E0055` | A project name that does not start with a lowercase letter | "project … must start with a lowercase letter" |
//! | `E0063` | A malformed project file, or a `project` declaration outside it | "the project file has no `project` declaration", "the project file contains only the `project` declaration", "a `project` declaration is only allowed in `project.bs`" |

mod codes;
pub mod cst;
mod delimiter;
mod expression;
mod import_insertion;
mod lexer;
mod literal;
mod operator;
mod origin;
mod parser;
mod syntax_kind;

pub use codes::not_supported_yet;
pub use cst::{BackseatLanguage, SyntaxElement, SyntaxNode, SyntaxToken};
pub use import_insertion::import_insertion;
pub use lexer::{Lexed, TextTooLargeError, Token, lex};
pub use literal::IntLiteralDigits;
pub use operator::{
    Associativity, CycleError, Fixity, GroupId, GroupOrder, InfixOperator, OperatorEnvironment,
    PrefixOperator,
};
pub use origin::{SpanMap, TokenOrigin};
pub use parser::{
    Fragment, Parse, ProjectName, ProjectParse, parse, parse_expression_stage, parse_members,
    parse_project_file, parse_structure, parse_tokens, parse_with_environment, parse_with_origins,
    parse_with_splices,
};
pub use syntax_kind::SyntaxKind;
