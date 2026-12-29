# 0005 — Grammar and lexical rules of the Milestone 1 subset

## Status

*Accepted* (approved by the project owner, 2026-11-30). The owner gave preferences before drafting (issue #66, comment "Owner preferences") on comments, keywords, `I32`, integer literal forms, the identifier character set, the naming convention, bare function names and call arguments, decided the trailing comma rule for comma-separated lists ([§8](#8-grammar)) in review, and accepted the remaining details as proposed. The column "Source" in the summary below records where each answer came from.

Amended 2026-11-30 (approved by the project owner): clarifications of literal and byte-order-mark edge cases found while implementing the lexer (#67), and a dedicated message for a lone `\r`; see [§2](#2-whitespace-and-line-terminators), [§6](#6-integer-literals) and [§7](#7-punctuation-and-symbol-characters).

Amended 2026-12-01 (approved by the project owner): header recovery rules of the structural parser found while implementing it (#68): recovery also resumes at the next expected header item, only the first problem of a function header is reported, and a parameter list without `)` reports only the missing `)`; see [§10](#10-stage-split-and-core-operator-environment).

Amended 2026-12-01 (approved by the project owner): expression recovery rules found while implementing the expression parser (#69): only the first problem of a body is reported, dedicated messages for `;`, `(` and `{` in bodies, the ", found …" suffix of expected-token messages and a nesting depth limit for expressions; see [§8](#8-grammar), [§10](#10-stage-split-and-core-operator-environment) and the [examples](#examples).

Amended by [decision 0009](0009-compile-time-expressions.md) (Milestone 2): keywords ([§4](#4-keywords)), the `;` token ([§7](#7-punctuation-and-symbol-characters)) and the expression grammar of bodies, which gains `comptime let` statements and `comptime` expressions ([§8](#8-grammar)). The other rules of this record stay valid.

Amended 2026-12-04 (approved by the project owner, [#156](https://github.com/mgerhold/backseat/issues/156)): the list of design-record spellings in [§4](#4-keywords) follows the renaming of `Self` to `This` in [language design record §2.1](../language/language-design-decisions.md#21-core-spellings).

Amended 2026-12-26 (owner decision, [#379](https://github.com/mgerhold/backseat/issues/379), reverses #156): the list of design-record spellings in [§4](#4-keywords) follows the renaming of `this` and `This` to `self` and `Self` in [language design record §2.2](../language/language-design-decisions.md#22-receiver-syntax). Each stays an ordinary identifier until its feature reserves it: `Self` is reserved for the enclosing class since Milestone 3b ([decision 0020 §5](0020-classes-and-type-values.md#5-self)), `self` comes with receivers (Milestone 5), and `This` is an ordinary identifier again.

Amended 2026-12-14 (by [decision 0013](0013-compile-time-blocks.md), [#198](https://github.com/mgerhold/backseat/issues/198), approved by the project owner 2026-12-15): the keyword `unit` ([§4](#4-keywords)), the built-in type `Unit` ([§5](#5-i32)), compile-time blocks among the declarations, expression statements and the `unit` literal in the grammar ([§8](#8-grammar)), a body without a tail expression has type `Unit` ([§9](#9-body-without-a-tail-expression)), and `comptime` as a synchronization point of the structural parser ([§10](#10-stage-split-and-core-operator-environment)). The other rules of this record stay valid.

Amended 2026-12-15 (by [decision 0016](0016-token-sequences-and-inject.md), [#199](https://github.com/mgerhold/backseat/issues/199), approved by the project owner 2026-12-15): the tokens `` `{ `` and `` }` `` of token-sequence literals ([§7](#7-punctuation-and-symbol-characters), [§8](#8-grammar)), the built-in type `TokenSequence` ([§5](#5-i32)), and the matching of `{ … }` and `` `{ … }` `` by kind in the structural stage ([§10](#10-stage-split-and-core-operator-environment)). The other rules of this record stay valid.

Amended 2026-12-22 (by [decision 0020](0020-classes-and-type-values.md), [#319](https://github.com/mgerhold/backseat/issues/319), approved by the project owner 2026-12-22): classes of Milestone 3b. `class`, `public`, `private` and `protected` become keywords ([§4](#4-keywords)), `::` becomes a two-character token ([§7](#7-punctuation-and-symbol-characters)), the grammar gains class declarations, fields, paths and type positions with calls, paths and anonymous classes ([§8](#8-grammar)), and `class` becomes a synchronization point of the structural parser ([§10](#10-stage-split-and-core-operator-environment)). The other rules of this record stay valid.

Amended 2026-12-22 (by [decision 0021](0021-reflection.md), [#320](https://github.com/mgerhold/backseat/issues/320), approved by the project owner 2026-12-22): the splice opener `$(` of Milestone 3b is a two-character token (longest match) and joins the fixed multi-character symbol tokens ([§7](#7-punctuation-and-symbol-characters), [decision 0021 §3](0021-reflection.md#3-the-splice-token)).

Rules marked **provisional** apply to Milestone 1 only. They are expected to be replaced or extended by the decisions of the features that need them, and they must not be read as long-term language semantics. The other rules are intended to remain valid when the language grows.

Amended 2026-12-20 (by [decision 0017](0017-first-output-slice.md), [#241](https://github.com/mgerhold/backseat/issues/241), approved by the project owner 2026-12-20): parameters `name: Type`, extern declarations `unsafe extern function …;` and `unsafe { … }` blocks of Milestone 3a.1. `unsafe` and `extern` become keywords ([§4](#4-keywords)), `Punct(:)` separates a parameter's name and type ([§7](#7-punctuation-and-symbol-characters)), the grammar gains parameters, extern declarations and unsafe blocks, and "parameters are not supported yet" is removed ([§8](#8-grammar)); `unsafe` and `extern` become synchronization points of the structural parser ([§10](#10-stage-split-and-core-operator-environment)). The other rules of this record stay valid.

Amended 2026-12-27 (by [decision 0026](0026-initialization-hooks-and-edit-ownership.md), [#377](https://github.com/mgerhold/backseat/issues/377), *accepted* 2026-12-27): `init` becomes a keyword ([§4](#4-keywords); [decision 0026 §1](0026-initialization-hooks-and-edit-ownership.md#1-the-initialization)).

Amended 2026-12-29 (by [decision 0031](0031-milestone-4-plan.md), [#475](https://github.com/mgerhold/backseat/issues/475), *accepted* 2026-12-29): every maximal run of adjacent symbol characters is one token, the fixed multi-character tokens and the reserved hygiene marker are matched first, and tokenization never depends on the active operators ([§7](#7-punctuation-and-symbol-characters); [decision 0031 §2](0031-milestone-4-plan.md#2-tokenization)); calls, paths and grouping parentheses are built-in syntax, so the expectation that the call operator comes from a library in Milestone 4 no longer holds ([§10](#10-stage-split-and-core-operator-environment); [decision 0031 §3](0031-milestone-4-plan.md#3-built-in-expression-syntax)); the keyword or keywords of operator declarations are reserved ([§4](#4-keywords); [decision 0031 §4](0031-milestone-4-plan.md#4-operator-declarations)). The other rules of this record stay valid.

Amended 2026-12-29 (by [decision 0032](0032-operator-syntax.md), [#477](https://github.com/mgerhold/backseat/issues/477), *accepted* 2026-12-29): the run characters are `+ - * / % < > = & | ^ ~ :`; every other ASCII symbol character is a one-character `Punct` that is never combined, and a run ends where `//`, `/*`, `~>` or `::` begins ([§7](#7-punctuation-and-symbol-characters); [decision 0032 §1](0032-operator-syntax.md#1-symbol-characters-and-runs)); Milestone 4 reserves no keyword: the words of operator and precedence declarations are contextual ([§4](#4-keywords); [decision 0032 §4](0032-operator-syntax.md#4-keywords-and-how-declarations-are-recognized)); the expression grammar gains infix and prefix operators and grouping parentheses ([§8](#8-grammar); [decision 0032, Grammar](0032-operator-syntax.md#grammar)); the operator environment holds infix and prefix entries with precedence groups, calls and paths are built in, and each operator and each pair of parentheses adds a level toward the nesting limit ([§10](#10-stage-split-and-core-operator-environment); [decision 0032 §13](0032-operator-syntax.md#13-the-operator-environment), [§14](0032-operator-syntax.md#14-parsing-recovery-and-depth)). The other rules of this record stay valid.

Amended 2026-12-29 (by [decision 0033](0033-core-library-and-prelude.md), [#478](https://github.com/mgerhold/backseat/issues/478), *accepted* 2026-12-29): `true` and `false` become reserved keywords, usable only in the prelude directive `prelude = false;` for now, and `prelude` is a contextual keyword ([§4](#4-keywords); [decision 0033 §8](0033-core-library-and-prelude.md#8-the-prelude-directive)); the provisional built-in scope is replaced by the module `core` and its default prelude: `I32`, `Unit`, `TokenSequence`, `Type` and the intrinsics are declared in `core` with intrinsic attributes and reach every module through the prelude, below the module's declarations and imports, as built-in names do today ([§5](#5-i32); [decision 0033 §3](0033-core-library-and-prelude.md#3-intrinsic-declarations), [decision 0033 §4](0033-core-library-and-prelude.md#4-cores-contents-and-the-prelude), [decision 0033 §9](0033-core-library-and-prelude.md#9-names-from-the-prelude)).

Amended 2026-12-29 (by [decision 0036](0036-attributes.md), [#483](https://github.com/mgerhold/backseat/issues/483), *accepted* 2026-12-29): an attribute list `[[path]]`, two `[` and two `]` tokens recognized by the structural parser, may stand before a declaration; `[` directly followed by `[` is a synchronization point at the top level and in class bodies, and the help of a stray top-level token names attributes ([§10](#10-stage-split-and-core-operator-environment); [decision 0036 §1](0036-attributes.md#1-the-brackets-and-the-path), [§6](0036-attributes.md#6-parsing-and-recovery)). The lexer does not change.

## Context

[Milestone 1](../architecture/roadmap.md#3-milestone-1--first-native-executable) compiles the reference program `examples/answer.bs`:

```text
function answer() ~> I32 {
    42
}

function main() ~> I32 {
    answer()
}
```

It also requires structured diagnostics for invalid syntax, an unresolved function call and a return type mismatch, the rejection of out-of-range `I32` literals, and a lossless CST that preserves whitespace and comments. The lexer (#67), the structural parser (#68), the expression parser (#69), the AST (#70, #71), name resolution and type checking (#72, #73) and the formatting rules (#82) need concrete rules for this.

The existing documents leave these rules open:

- The [language design record](../language/language-design-decisions.md) lists core spellings ([§2.1](../language/language-design-decisions.md#21-core-spellings): `function`, `~>`, uppercase type names, lowercase value names), but all its snippets are illustrative and it specifies no lexical grammar. Comment syntax is unspecified ([decision 0002](0002-test-fixture-conventions.md), Context).
- Parsing is staged ([architecture §8](../architecture/architecture.md#8-extensible-parsing), Decision 6): a structural parse that keeps unresolved token groups, then an operator environment, then Pratt expression parsing. The tokenization of user-defined operator symbols is open and belongs to Milestone 4 ([architecture §14](../architecture/architecture.md#14-remaining-architecture-work)).
- Calls are among the operators intended to be library-defined later ([language design record §19](../language/language-design-decisions.md#19-operators-patterns-and-the-prelude), [§9.1](../language/language-design-decisions.md#91-lambdas-and-captures)).
- Early bootstrap mechanisms must be isolated and documented ([architecture §13](../architecture/architecture.md#13-standard-library-and-runtime-boundary)).
- The line index of `backseat-base` ([crate docs](../../crates/backseat-base/src/lib.rs)) treats `\n` and `\r\n` as line terminators and a lone `\r` as an ordinary character. Offsets are UTF-8 byte offsets; columns count Unicode scalar values.

Guiding principle for every open choice: **accept the smallest set of programs that runs the reference program and the roadmap's negative cases, and reject everything else.** A form that is rejected now can be given a meaning later without breaking any program that compiles today. A form that is accepted now constrains every later milestone.

## Decision

### Overview

| # | Question | Rule | Source |
| --- | --- | --- | --- |
| 1 | Comments | `//` line comments, nesting `/* */` block comments; no doc comments in Milestone 1 | owner (forms), proposed (details) |
| 2 | Whitespace | space, tab, `\n`, `\r\n`; lone `\r` and the byte order mark are errors | proposed |
| 3 | Identifiers | Unicode XID (UAX #31) plus leading `_`, must be NFC; naming convention not enforced | owner (XID, no enforcement), proposed (details) |
| 4 | Keywords | only `function` | owner |
| 5 | `I32` | ordinary name in a provisional built-in scope | owner |
| 6 | Integer literals | decimal, `0x`, `0o`, `0b`, `_` only between digits, no leading zeros in decimal, no suffixes; type `I32`; range check is semantic | owner (forms), proposed (details) |
| 7 | Punctuation | `(` `)` `{` `}` `,` `~>`; every other ASCII symbol character is a single-character `Punct` token | proposed |
| 8 | Grammar | see the EBNF below; bare function names are values; call arguments are parsed; comma-separated lists allow a trailing comma, except when empty | owner (bare names, arguments, trailing commas), proposed (rest) |
| 9 | Missing tail expression | semantic error at the block | proposed |
| 10 | Stage split | function bodies are unresolved token groups; the core operator environment contains only the postfix call | proposed |

### 1. Comments

- **Line comments** start with `//` and extend up to, but not including, the next line terminator (`\n` or `\r\n`) or the end of the file. The terminator is not part of the comment.
- **Block comments** start with `/*` and end with the matching `*/`. They **nest**: inside a block comment, every `/*` opens a further level and every `*/` closes one. The comment ends when the level returns to zero. The text is scanned from left to right, and the two-character sequences do not overlap (`/*/` opens one level and does not close it).
- Inside a comment, `//`, `/*` (in a line comment) and `*/` (in a line comment) have no meaning. There are no string literals in Milestone 1, so no other construct interacts with comment delimiters.
- A comment may contain any Unicode scalar value except a lone `\r` (see [§2](#2-whitespace-and-line-terminators)) and the bidirectional formatting characters U+202A–U+202E and U+2066–U+2069 ("Trojan Source", CVE-2021-42574). Each such character is reported as a lexical error with its own span; the comment token continues across it, so the CST stays lossless.
- An **unterminated block comment** is a lexical error. The comment token extends to the end of the file, and the primary label is on the opening `/*` of the outermost unclosed comment.
- Comments are trivia. They separate tokens: `~/* */>` is the token `~` followed by `>`, not `~>`.
- **Doc comments** are out of scope. `///`, `//!`, `/**` and `/*!` are ordinary comments in Milestone 1 (provisional). A later decision may give some of these spellings a meaning; since such text is a comment today, this can only change the meaning of comments, not of code. *Amended 2026-12-29 by [decision 0033 §13](0033-core-library-and-prelude.md#13-locations-inside-core) ([#478](https://github.com/mgerhold/backseat/issues/478), accepted 2026-12-29): a line comment starting with exactly `///` directly above a declaration is its **doc comment**, shown in hover; lexically it stays a line comment, so no program changes meaning. `//!`, `/**` and `/*!` stay ordinary comments.*
- `*/` outside a comment is not a comment token; it lexes as the two `Punct` tokens `*` and `/` and is rejected by the parser like any other unexpected symbol.

### 2. Whitespace and line terminators

- **Whitespace** is U+0020 (space), U+0009 (tab), U+000A (`\n`) and the pair U+000D U+000A (`\r\n`). These are exactly the characters that the line index of `backseat-base` treats as either ordinary column characters (space, tab) or line terminators (`\n`, `\r\n`).
- A **lone `\r`** (not followed by `\n`) is a lexical error everywhere, including in comments. The line index does not treat it as a line terminator, but some editors and terminals do, so code after a lone `\r` in a line comment could look like code while being part of the comment. Rejecting it keeps the compiler's view of lines and the editor's view consistent.
  - *Amendment:* every lone `\r` is reported with the same dedicated message inside and outside comments ("lone carriage return; use `\n` or `\r\n` line endings"), with the primary label on the `\r`. Outside comments, each lone `\r` is a single-character `Error` token of its own; it is not merged into a run of neighboring unexpected characters ([§7](#7-punctuation-and-symbol-characters)). Inside comments, the comment token continues across it ([§1](#1-comments)).
- Every other character with the Unicode `White_Space` or `Pattern_White_Space` property (form feed, vertical tab, U+0085, U+00A0, U+2028, U+2029, …) is not whitespace. Outside comments it is an unexpected character (lexical error). U+2028 and U+2029 are thereby excluded as line separators, consistent with the line index.
- **Byte order mark:** U+FEFF is not accepted, neither at the start of the file nor elsewhere outside comments (provisional). It is reported as a lexical error with the dedicated message "byte order mark is not allowed" when it is the first character, and as an unexpected character otherwise. *Amendment:* a byte order mark at the start of the file is always a single-character `Error` token with that dedicated diagnostic, even when further unexpected characters follow it; those form their own run with an "unexpected character" diagnostic ([§7](#7-punctuation-and-symbol-characters)). Inside comments, U+FEFF is allowed like any other character except those excluded in [§1](#1-comments). Backseat source is UTF-8 by definition, so a byte order mark carries no information, and accepting it would make the line index count it as column 1 of the first line while most editors hide it. Accepting it later (for example as a trivia token) is not a breaking change.
- **Source encoding:** source files are UTF-8. Invalid UTF-8 is rejected by the driver when the file is read, before a [`SourceMap`](../../crates/backseat-base/src/source.rs) entry exists; the lexer works on `&str` and never sees invalid UTF-8.
- A file need not end with a line terminator.
- Whitespace has no syntactic meaning in Milestone 1 other than separating tokens. In particular, line terminators are not statement separators.

### 3. Identifiers

```ebnf
identifier = id_start , { id_continue } ;
id_start   = ? character with the XID_Start property ? | "_" ;
id_continue = ? character with the XID_Continue property ? ;
```

- **Character set:** identifiers follow the default identifier syntax of [UAX #31](https://www.unicode.org/reports/tr31/) (UAX31-D1) with XID_Start and XID_Continue, extended by `_` as a start character. The Unicode version is the one of the property tables in use (for example the [`unicode-ident`](https://crates.io/crates/unicode-ident) crate). Unicode's identifier stability policy guarantees that characters are never removed from these properties, so updating the tables cannot invalidate an existing identifier.
- **A lone `_`** is not an identifier. It is a separate token (`Underscore`) that no Milestone 1 production accepts, so it is a syntax error wherever it appears (provisional). This keeps `_` free for a later meaning such as a wildcard pattern or discarded binding. Names that start with `_` and contain further characters (`_answer`, `__x`, `_1`) are ordinary identifiers.
- **Normalization:** an identifier must be in Unicode Normalization Form C (NFC). An identifier that is not in NFC is a lexical error whose message shows the NFC form. As a result, two identifiers are the same name exactly when their texts are equal; no stage needs to normalize names, and canonically equivalent spellings (precomposed `é` and `e` + combining acute accent) cannot denote two different names. Allowing non-NFC identifiers later (by normalizing them) is not a breaking change. NFKC is not used, because it would make, for example, fullwidth and ASCII letters the same name, which is a confusable question rather than an equivalence question.
- **Confusables, mixed scripts and invisible characters:** Milestone 1 applies no restrictions beyond XID and NFC. Since Unicode 15.1, U+200C (ZWNJ) and U+200D (ZWJ) are XID_Continue, so identifiers can contain invisible characters; fullwidth letters and letters of different scripts can look like ASCII letters. Detection of such cases ([UTS #39](https://www.unicode.org/reports/tr39/): confusable identifiers, mixed-script confusables, restricted characters) is deferred to the linter as warnings, similar to Rust's `confusable_idents`, `mixed_script_confusables` and `uncommon_codepoints` lints. The linter is not part of Milestone 1.
- **Case sensitivity:** identifiers and keywords are case-sensitive; `Function` is an identifier.
- **Length:** no limit beyond the maximum file size.
- **Naming convention:** the uppercase/lowercase convention of [language design record §2.1](../language/language-design-decisions.md#21-core-spellings) is **not enforced** in Milestone 1; it is decided when types become declarable. Case has no lexical or syntactic significance: the lexer and both parsing stages never look at the case of an identifier. For the later decision, this record proposes the following definition, which is not binding yet:
  - The **case of a name** is determined by its first character that is not `_`.
  - The name is **uppercase** if that character has the Unicode `Uppercase` property or the general category `Lt` (titlecase letter), **lowercase** if it has the `Lowercase` property, and **uncased** otherwise (letters of scripts without case, such as `数`, digits as in `_1`, or no such character as in `__`).
  - Whether uncased names are allowed for types, values or both is left to that decision, together with where the convention is checked. A semantic check (or a lint) at declarations is recommended over a lexical or syntactic one, so that the token grammar stays independent of case.
  - `I32` is uppercase under this definition; `answer` and `main` are lowercase.

### 4. Keywords

- `function` is the only keyword (reserved word) in Milestone 1. An identifier-shaped token whose text is exactly `function` is the keyword token; `functions` or `function_` are identifiers.
- All other spellings of [language design record §2.1](../language/language-design-decisions.md#21-core-spellings) (`let`, `mutable`, `self`, `Self`, `comptime`, `virtual`, `override`, `final`, `import`, `export`, `public`, `protected`, `private`, `and`, `or`, `not`) are ordinary identifiers in Milestone 1. Each becomes reserved together with the feature that uses it.
- Consequence: a Milestone 1 program may name a function, for example, `let`, and it stops compiling when `let` becomes a keyword. This is accepted; there is no compatibility guarantee before a stable release.
- *Milestone 2:* [decision 0009](0009-compile-time-expressions.md) §1 reserves `comptime` and `let`.
- *Milestone 3a:* [decision 0013](0013-compile-time-blocks.md) §6 reserves `unit` (provisional).
- *Milestone 3a.1:* [decision 0017](0017-first-output-slice.md#grammar) reserves `unsafe` and `extern`.
- *Milestone 3b:* [decision 0020](0020-classes-and-type-values.md#2-parsing-and-recovery) reserves `class`, `public`, `private` and `protected`.
- *Milestone 3c.1* (accepted 2026-12-27): [decision 0025](0025-modules-imports-and-the-scheduler.md#1-the-project-file) reserves `import` and `export`; `project` is only a contextual keyword of `project.bs` and stays an ordinary identifier elsewhere.
- *Milestone 3c.2* (accepted 2026-12-27): [decision 0026](0026-initialization-hooks-and-edit-ownership.md#1-the-initialization) reserves `init`.
- *Milestone 4* (accepted 2026-12-29, [decision 0031 §4](0031-milestone-4-plan.md#4-operator-declarations)): the keyword or keywords of operator and precedence declarations are reserved; record 0032 names them.
  *Accepted 2026-12-29 by [decision 0032 §4](0032-operator-syntax.md#4-keywords-and-how-declarations-are-recognized) (owner Q12 on #477):* no word is reserved; `infix`, `prefix`, `postfix`, `operator`, `precedence`, `left`, `right`, `above` and `below` are contextual keywords, recognized by the shapes `infix operator`, `prefix operator`, `postfix operator` and `precedence <Name>` at the start of a top-level item.
- *Milestone 4* (accepted 2026-12-29, [decision 0033 §8](0033-core-library-and-prelude.md#8-the-prelude-directive), owner Q9 on #478): `true` and `false` are reserved; `prelude` is a contextual keyword of the directive `prelude = false;`.

### 5. `I32`

- `I32` is an **ordinary identifier**, not a keyword. In type position it is resolved like any other name.
- A **provisional built-in scope** contains exactly one entry: the type `I32`. It is a bootstrap mechanism in the sense of [architecture §13](../architecture/architecture.md#13-standard-library-and-runtime-boundary): it is isolated in semantic analysis, documented there as provisional, and replaced by the `core` library and the prelude ([language design record §19.1](../language/language-design-decisions.md#191-prelude-rules)) when these exist.
- **Lookup (provisional):** Milestone 1 has a single namespace. A name is looked up first among the functions of the file, then in the built-in scope. File declarations therefore take precedence over built-in names, as explicit declarations take precedence over prelude names in the language design. A function named `I32` is allowed; `~> I32` then resolves to that function and is rejected because it is not a type.
- Unknown type names (`~> i32`) and names that resolve to something other than a type are semantic errors with the primary label on the type name (#72).
- *Milestone 3a:* [decision 0013](0013-compile-time-blocks.md) §4 adds the built-in type `Unit` to this scope.
- *Milestone 3a:* [decision 0016](0016-token-sequences-and-inject.md) §2 adds the built-in type `TokenSequence` (provisional name) to this scope.
- *Milestone 4* (accepted 2026-12-29, [decision 0033 §4](0033-core-library-and-prelude.md#4-cores-contents-and-the-prelude), [§9](0033-core-library-and-prelude.md#9-names-from-the-prelude)): the scope is replaced by the module `core`, which declares these names with intrinsic attributes, and its default prelude, which keeps this lookup order: the file's declarations and imports first, then the prelude.

### 6. Integer literals

#### Token shape

An integer literal token is a maximal sequence that starts with an ASCII digit `0`–`9` and continues with XID_Continue characters (which include ASCII letters, digits and `_`):

```ebnf
integer_token = ascii_digit , { id_continue } ;
```

The lexer first takes the whole sequence as one token and then checks it against the valid forms. As a result, `0b102`, `0x`, `12abc` and `42u8` are each one malformed literal token with one diagnostic, not a literal followed by an identifier. A token that starts with a non-ASCII digit (such as `٣`) is not a literal; it is an unexpected character, since non-ASCII digits are XID_Continue but not XID_Start. A literal never contains `.` (there are no floating-point literals; `1.5` lexes as `1`, `Punct(.)`, `5` and is rejected by the parser).

#### Valid forms

```ebnf
integer_literal = decimal_literal | hex_literal | octal_literal | binary_literal ;
decimal_literal = "0" | nonzero_digit , { [ "_" ] , decimal_digit } ;
hex_literal     = "0x" , hex_digit , { [ "_" ] , hex_digit } ;
octal_literal   = "0o" , octal_digit , { [ "_" ] , octal_digit } ;
binary_literal  = "0b" , binary_digit , { [ "_" ] , binary_digit } ;

nonzero_digit = "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" ;
decimal_digit = "0" | nonzero_digit ;
octal_digit   = "0" | "1" | "2" | "3" | "4" | "5" | "6" | "7" ;
binary_digit  = "0" | "1" ;
hex_digit     = decimal_digit
              | "a" | "b" | "c" | "d" | "e" | "f"
              | "A" | "B" | "C" | "D" | "E" | "F" ;
```

- **Prefixes** are lowercase only: `0x`, `0o`, `0b`. `0X`, `0O` and `0B` are malformed literals; the message suggests the lowercase prefix. Lowercase avoids the `0O`/`00` confusion, and uppercase prefixes can be allowed later without breakage.
- **Hexadecimal digits** may be lowercase or uppercase, also mixed. Whether the formatter normalizes their case is left to [#82](https://github.com/mgerhold/backseat/issues/82).
- **Digit separators:** a single `_` is allowed only **between two digits** of the same literal. A leading separator after the prefix (`0x_ff`), a trailing separator (`1_000_`) and consecutive separators (`1__000`) are malformed. Placement is otherwise free (`1_0000`, `0b1010_1010` and `0xFFFF_FFFF` are all valid). Relaxing the rule later is not a breaking change.
- **Leading zeros:** a decimal literal that starts with `0` consists of that single digit only. `00`, `007` and `0_1` are malformed; the message suggests `0o` for an octal value or removing the zeros. This avoids the C-family reading of `017` as octal. After a prefix, leading zeros are allowed (`0x00FF`, `0b0001`), because the digit count is meaningful for bit patterns.
- **Empty digit sequences:** a prefix without digits (`0x`, `0b`, `0o`) is malformed.
- **Digits invalid for the base:** a decimal digit that is not valid for the base (`0b102`, `0o78`) is malformed ("invalid digit `2` in binary literal").
- **Suffixes:** there are no literal suffixes in Milestone 1 (provisional). From the first character that is neither a valid digit of the base, a decimal digit nor `_`, the rest of the token is an unsupported suffix (`42u8`, `12abc`, `0x1g`, `42é`) and the literal is malformed. A later decision may introduce suffixes (for example for other integer types); since every such token is rejected today, this is not breaking.
- **Error reporting:** malformed literals are **lexical** errors. The lexer reports at most one diagnostic per literal token (the first problem from left to right), with the primary label on the offending part (the uppercase prefix, the separator, the invalid digit, the suffix or, for an empty digit sequence, the prefix). The token keeps the integer literal kind, so the parser does not produce follow-up errors. Lowering ([#71](https://github.com/mgerhold/backseat/issues/71)) turns a malformed literal into an error expression without a value, which suppresses semantic diagnostics for it.
- **Edge cases** (*amendment*), each following the principle of one diagnostic per token for the first problem from left to right:
  - A prefix followed directly by a character that is neither a digit nor `_` has an empty digit sequence: `0xg` is "missing digits after `0x`" with the label on the prefix, not an unsupported suffix. A decimal digit that is invalid for the base directly after the prefix is still an invalid digit (`0b2`), and a `_` directly after the prefix is still a misplaced separator (`0x_`).
  - A separator that is not followed by a digit is misplaced even when a suffix follows: `1_u8` and `0x1_g` report the `_`, not the suffix.
  - The leading-zero rule applies when a decimal digit follows the initial `0`, possibly after separators (`00`, `007`, `0_1`). `0_` without a further digit reports the misplaced `_`.
  - The label of a leading-zero error covers the digits and separators of the literal, but not a suffix (`007u8` is labeled on `007`). The message suggests `0o` only when all digits are octal digits and the value is not zero (`007` → `0o7`); otherwise the help suggests the digits without the leading zeros (`08` → `8`, `00` → `0`).
- **Value:** the value of a valid literal is the number denoted by its digits in its base, ignoring separators. It is unbounded at the lexical and syntactic level: the lexer does not compute it, and the AST stores it in a representation that can hold values beyond `I32` (#70, #71).
- **Type (provisional):** an integer literal has type `I32`. Milestone 1 has no other integer type. How literals are typed once other integer types exist (suffixes, inference from context) is decided with those types.
- **Range (semantic):** a literal's value must lie in **0 to 2³¹ − 1 = 2 147 483 647**. Literals cannot be negative because Milestone 1 has no negation operator. A larger value is a **semantic** error reported by type checking ([#73](https://github.com/mgerhold/backseat/issues/73)) with the primary label on the literal, independent of the base: `0x7FFF_FFFF` is valid, `0x8000_0000` and `0xFFFF_FFFF` are out of range (there is no reinterpretation as a two's complement bit pattern). Arbitrarily long literals do not cause a panic. How the minimum value −2³¹ is written is decided together with the negation operator; this record does not anticipate it (in particular, `2147483648` is out of range even though it would be valid after a negation).

The range check is semantic and not lexical because the permitted range depends on the literal's type, which only type checking knows once more than one integer type exists.

### 7. Punctuation and symbol characters

| Token | Spelling | Use in Milestone 1 |
| --- | --- | --- |
| `LParen`, `RParen` | `(` `)` | empty parameter list; call argument list |
| `LBrace`, `RBrace` | `{` `}` | function body |
| `Comma` | `,` | separates call arguments |
| `Arrow` | `~>` | introduces the return type |
| `Punct` | one character of `` ! " # $ % & ' * + - . / : ; < = > ? @ [ \ ] ^ ` \| ~ `` | none; always a syntax error in Milestone 1 |

- `~>` is a single token (longest match), because it is fixed core syntax needed by the structural parser. A `~` not followed by `>` is a `Punct`.
- *Milestone 2:* [decision 0009](0009-compile-time-expressions.md) §2 makes `;` the dedicated token `Semicolon`; `=` stays a `Punct`.
- *Milestone 3a:* [decision 0016](0016-token-sequences-and-inject.md) §1: a backtick immediately followed by `{` is the token `` `{ ``, and `}` immediately followed by a backtick is the token `` }` ``; they open and close a token-sequence literal. Every other backtick stays a `Punct`. Both join the fixed multi-character symbol tokens named below.
- *Milestone 3a.1:* [decision 0017 §2](0017-first-output-slice.md#2-function-parameters): `:` stays a `Punct`; the structural parser accepts it between a parameter's name and its type.
- *Milestone 3b:* [decision 0020 §8](0020-classes-and-type-values.md#8-paths): `::` is a two-character token (longest match), like `~>`.
- *Milestone 3b:* [decision 0021 §3](0021-reflection.md#3-the-splice-token): `$` immediately followed by `(` is the token `$(`, which opens a splice inside a token-sequence literal; `$ (` is not a splice, and a `$` not followed by `(` stays a `Punct`. `$(` joins the fixed multi-character symbol tokens named below; outside a literal it is an unexpected token (`E0021`).
- **Every other ASCII graphic character** that is not a letter, digit, `_` or one of the punctuation tokens above becomes a **single-character `Punct` token**, without a lexical diagnostic. Adjacent `Punct` tokens are not combined: `+=` is `Punct(+)` followed by `Punct(=)`. Whether two tokens are adjacent (written without trivia in between) is visible from their ranges.
- `//` and `/*` start comments and take precedence over `Punct(/)`.
- `Punct` tokens are rejected by the parser that meets them: by the structural parser outside function bodies, and by the expression stage inside them ("unsupported operator `+`"). The lexer does not decide which symbol characters form operators.
- **Any other character** outside comments (a non-ASCII character that cannot start an identifier, such as `€`, `→` or an emoji, an ASCII control character other than tab and line terminators, DEL, a lone `\r`, U+FEFF, non-ASCII whitespace) is an **unexpected character**: a lexical error and an `Error` token. A maximal run of consecutive unexpected characters forms one `Error` token with one diagnostic. *Amendment:* a lone `\r` and a byte order mark at the start of the file are exceptions; each is a single-character `Error` token with its dedicated message ([§2](#2-whitespace-and-line-terminators)) and ends a run.

Why this does not preempt the tokenization of user-defined operator symbols (Milestone 4, [architecture §8](../architecture/architecture.md#8-extensible-parsing)):

- No valid Milestone 1 program contains a `Punct` token, an `Error` token or a lone `_`. Any later rule for these characters can therefore only change the meaning of programs that are rejected today.
- Single-character `Punct` tokens keep the information that a later stage needs: the operator environment can combine adjacent symbol characters into operators by longest match against the registered operators, as Rust procedural macros do with `Punct` and `Spacing::Joint`.
- The only fixed multi-character symbol tokens are `~>` and the comment openers `//` and `/*`. A later user-defined operator cannot start with these sequences unless a later decision changes this.
- Non-ASCII symbol characters are rejected lexically. Allowing them as operator characters later is not a breaking change.

*Milestone 4* (accepted 2026-12-29, [decision 0031 §2](0031-milestone-4-plan.md#2-tokenization)): the owner chose **maximal runs in the lexer** (owner Q13 on #475): every run of adjacent symbol characters is one token, so `+=` is one token and adjacent `Punct` tokens are no longer the rule of this section. The fixed multi-character tokens (`::`, `~>`, `//`, `/*`, `$(`, `` }` ``) and the reserved hygiene marker are matched first and never part of a run. Adjacent operators need a space (`x * -1`; `x*-1` is the operator `*-`), diagnosed with the help "add a space". Tokenization never depends on the active operators. The set of characters that form runs is decided by record 0032. Non-ASCII symbol characters stay rejected.

*Accepted 2026-12-29 by [decision 0032 §1](0032-operator-syntax.md#1-symbol-characters-and-runs) (owner Q1, D1, D2 on #477):* runs are formed by `+ - * / % < > = & | ^ ~ :`; `! ? . @ # $ \ ' "`, the backtick, `[` and `]` stay one-character `Punct` tokens that are never combined; a run ends where `//`, `/*`, `~>` or `::` would begin (`~~>` is `~` `~>`, `:::` is `::` `:`); a run is one `Punct` token.

### 8. Grammar

#### Tokens

The lexer produces the following token kinds. Concatenating the texts of all tokens of a file, in order, gives back the file text exactly.

| Kind | Definition |
| --- | --- |
| `Whitespace` | maximal run of space, tab, `\n`, `\r\n` (trivia) |
| `LineComment` | [§1](#1-comments) (trivia) |
| `BlockComment` | [§1](#1-comments), including an unterminated one (trivia) |
| `Ident` | [§3](#3-identifiers), except `function` and `_` |
| `FunctionKw` | `function` |
| `Underscore` | `_` |
| `IntLiteral` | [§6](#6-integer-literals), valid or malformed |
| `LParen`, `RParen`, `LBrace`, `RBrace`, `Comma`, `Arrow` | [§7](#7-punctuation-and-symbol-characters) |
| `Punct` | [§7](#7-punctuation-and-symbol-characters) |
| `Error` | unexpected characters ([§2](#2-whitespace-and-line-terminators), [§7](#7-punctuation-and-symbol-characters)) |

The token names are illustrative; #67 chooses the Rust names.

*Milestone 3a:* [decision 0016](0016-token-sequences-and-inject.md) §1 adds the tokens `` `{ `` and `` }` `` of token-sequence literals.

#### Syntax

Trivia (whitespace and comments) may appear between any two tokens and is omitted from the grammar. Terminals in quotes are the tokens above; `IDENT` is an `Ident` token and `INT` an `IntLiteral` token.

```ebnf
(* Structural grammar: stage 1 *)
source_file    = { function_decl } ;
function_decl  = "function" , IDENT , "(" , ")" , "~>" , type_expr , block ;
type_expr      = IDENT ;                                    (* provisional *)
block          = "{" , token_group , "}" ;
token_group    = ? all tokens up to the "}" that matches the opening "{" ? ;

(* Expression grammar: stage 3, applied to each token_group *)
block_contents = [ expression ] ;                           (* the tail expression *)
expression     = primary , { call_suffix } ;
primary        = INT | IDENT ;
call_suffix    = "(" , [ arguments ] , ")" ;
arguments      = expression , { "," , expression } , [ "," ] ;
```

- **Source file:** zero or more function declarations. An empty file is syntactically valid; whether an executable needs `main` is decided by the entry-point decision ([#76](https://github.com/mgerhold/backseat/issues/76)).
- **Function declaration:** the parameter list must be empty (provisional). Any token between `(` and `)` is a syntax error ("parameters are not supported yet"), after which the parser resumes at the `)`. The return type is required (provisional); a missing `~>` or type is a syntax error. Return type inference ([language design record §9](../language/language-design-decisions.md#9-functions-calls-and-closures)) and functions without a return type come later and only make currently rejected forms valid.
- **Type expression (provisional):** a single identifier. Types are compile-time values in the language design ([§10](../language/language-design-decisions.md#10-type-expressions-type-factories-and-inference)), so later type expressions (`Array(I32, 3)`) will need a richer grammar, possibly via the expression stage.
- **Block:** contains at most one expression, the **tail expression**, which is the function's result. There are no statements and **no separators** in Milestone 1: `;` is a `Punct` and therefore rejected, and two expressions in a row (`{ 1 2 }`) are a syntax error ("expected `}`"). *Amendment:* a `;` anywhere in a body (after the tail expression as in `{ 42; }`, alone, or inside an argument list) has the dedicated message "`;` is not supported yet; the last expression of a body is its value", labeled on the `;`; every other `Punct` is an unsupported operator. The meaning of `;`, statements and `{ 42; }` is decided with the features that introduce them. An empty block is syntactically valid ([§9](#9-body-without-a-tail-expression)).
  *Milestone 2:* [decision 0009](0009-compile-time-expressions.md) §3 adds `comptime let` statements before the tail expression; every other `;` keeps the dedicated message above.
  *Milestone 3a:* [decision 0013](0013-compile-time-blocks.md) §1 adds compile-time blocks among the declarations, expression statements and the `unit` literal, and removes the dedicated `;` message.
  *Milestone 3b:* [decision 0020](0020-classes-and-type-values.md#grammar) adds class declarations with fields, static functions and blocks, paths `Point::seen()`, and type positions with calls, paths and anonymous class expressions.
  *Milestone 3a.1:* [decision 0017](0017-first-output-slice.md#grammar) allows parameters `name: Type` (removing "parameters are not supported yet"), extern declarations without a body and `unsafe { … }` blocks.
- **Expressions:** an integer literal, a name, or a call.
  - **Bare function names are valid expressions** (owner decision). A name that resolves to a function denotes that function as a value of a function type; it is not called implicitly. `function main() ~> I32 { answer }` is therefore a return type mismatch, not a syntax error.
  - **Calls** are a postfix operation on any expression. `answer()` calls `answer`; `answer()()` is syntactically valid and rejected semantically because `answer()` has type `I32`, which is not callable; `42()` is rejected semantically in the same way.
  - **Call arguments are parsed** as comma-separated expressions (owner decision) and rejected by semantic analysis with an arity error, because every Milestone 1 function has zero parameters. A trailing comma is allowed (`f(1,)`, see below); an empty argument list containing a comma (`f(,)`) and an empty argument (`f(1,,2)`, `f(,1)`) are syntax errors.
  - Parenthesized expressions (`(42)`), operators and nested blocks are not part of Milestone 1 and are syntax errors. *Amendment:* where an expression is expected, a `(` reports "parenthesized expressions are not supported yet" and a `{` reports "nested blocks are not supported yet", labeled on the `(` or `{`; any other `Punct` reports "unsupported operator `-`", as after an expression.
- **Trailing commas** (owner decision): every built-in comma-separated list allows an optional comma after its last element, and an empty list contains no comma. In Milestone 1 this applies to call arguments (`f(1,)` is valid, `f(,)` is not). The rule is intended to remain valid and applies to every built-in list-like construct introduced later, such as parameter lists (a trailing comma after the last parameter is valid, `function f(,)` is not), so that adding, removing and reordering elements of multi-line lists changes only one line each.

### 9. Body without a tail expression

A block without a tail expression (empty, or only trivia such as a comment) is syntactically valid. In a function declared `~> I32` it is a **semantic** error reported by type checking:

- Message (initial wording): "missing tail expression: function `main` must return a value of type `I32`".
- Primary label: the closing `}` of the block, with the label text "expected a value of type `I32` before here". Secondary label: the return type, "return type declared here".

The wording says nothing about a unit type or about what an empty block evaluates to; this is left to the decision that introduces statements or a unit type. Since every Milestone 1 function must return `I32`, an empty body is always an error in Milestone 1.

*Milestone 3a:* [decision 0013](0013-compile-time-blocks.md) §3 gives a body without a tail expression the type `Unit`; it is valid in a function returning `Unit`.

### 10. Stage split and core operator environment

**Stage 1 — structural parsing (#68)** handles everything outside function bodies: `function`, the name, the parameter list, `~>`, the type expression and the braces of the body. The **unresolved token group** of a function is every token (including trivia) between the body's `{` and the `}` that matches it. To find the matching `}`, the structural parser counts only `{` and `}` tokens; parentheses are matched by the expression stage, so a stray `(` cannot swallow the rest of the file. If the file ends before the matching `}`, the structural parser reports "unclosed `{`" with the primary label on the opening `{`, and the group extends to the end of the file. Recovery after other structural errors resynchronizes at the next `function` keyword or `}` (#68).

*Milestone 3a:* [decision 0016](0016-token-sequences-and-inject.md) §1: the structural parser matches `{ … }` and `` `{ … }` `` by kind with a stack of open delimiters. A closing delimiter closes the innermost open delimiter of its kind; delimiters of the other kind opened after it are unclosed (`E0022`), and a `` }` `` without an open `` `{ `` is `E0021` and closes the innermost `{`. Without token-sequence literals, the result is the same as counting braces. Recovery skips a literal as one unit.

*Amendment:* recovery in a **function header** (the name, `(`, `)`, `~>`, the type expression and the `{` of the body) follows these rules:

- If an expected header item is not found and the next token is a later header item, the expected item is **missing** and parsing continues with that token. For example, `function main() I32 { 42 }` reports "expected `~>`, found `I32`" and still parses `I32` as the return type, and `function main() { 42 }` reports only the missing `~>`.
- Any other unexpected token is skipped, together with the following tokens up to the next expected header item, so parsing **resumes at the next expected header item** as well: `function main() ~> I32 + 1 { 42 }` reports "expected `{`, found `+`" and keeps the body. The next `function` keyword, a `}` and the end of the file still end the function early, as above.
- **Only the first problem of a function header is reported**; further problems in the same header are reported once the first one is fixed. Parameters ("parameters are not supported yet", [§8](#8-grammar)) and an unclosed `{` are reported separately, because their recovery is exact.
- If no `)` follows the tokens after `(` before a `{`, a `}`, the next `function` keyword or the end of the file, the tokens need not be parameters, so only the missing `)` is reported: `function main(x ~> I32 {` reports "expected `)`, found `{`".
- If the function ends before the token that is found (the next `function` keyword or the end of the file), the primary label is empty and directly after the last token of the function, so that it lies within the function ([decision 0008 §7](0008-formatting-rules.md#7-syntax-errors)).

**Stage 2 — operator environment.** In Milestone 1 there are no operator declarations; the environment is the fixed **core environment** below, passed to the expression parser as data ([#69](https://github.com/mgerhold/backseat/issues/69)). It is provisional: in Milestone 4 the call operator is expected to come from a library ([language design record §19](../language/language-design-decisions.md#19-operators-patterns-and-the-prelude)).

| Operator | Fixity | Form | Precedence / associativity |
| --- | --- | --- | --- |
| call | postfix | `expression "(" [ expression { "," expression } ] ")"` | the only operator; repeated postfix application associates to the left (`f()()` is `(f())()`) |

Literals and names are atoms of the Pratt parser, not operators. Without the call entry, `answer()` is rejected ("unsupported operator `(`"), which shows that the call grammar comes from the environment (#69).

*Milestone 4* (accepted 2026-12-29, [decision 0031 §3](0031-milestone-4-plan.md#3-built-in-expression-syntax)): calls `f(…)`, paths `::` and grouping parentheses `( … )` stay **built-in** syntax of the expression stage (owner Q12 on #475); the expectation above that the call operator comes from a library in Milestone 4 no longer holds. Library operators are infix and prefix and come from the module's operator set; postfix library operators are decided in Milestone 5.

*Milestone 3b:* [decision 0020 §2](0020-classes-and-type-values.md#2-parsing-and-recovery): `class` starts a declaration at the top level and is a synchronization point; a class body is parsed structurally, with recovery at `;`, member keywords and `}`.

*Milestone 3a.1:* [decision 0017](0017-first-output-slice.md#grammar): `unsafe` and `extern` start declarations at the top level and are synchronization points like `function` and `comptime`; an erroneous parameter is skipped up to the next `,` or `)`; the expression stage parses the contents of an unsafe block recursively.

**Stage 3 — expression parsing (#69)** parses each token group according to `block_contents`. The group is empty or contains exactly one expression. Any remaining token (a second expression, a `Punct`, a stray `)` or `{`) is a syntax error with an error node; at most one such diagnostic is reported per group.

*Amendment:* recovery and diagnostics of the expression stage follow these rules:

- **Only the first problem of a body is reported**, as for function headers; further problems in the same body are reported once the first one is fixed. Characters that the lexer reported (`Error` tokens) are skipped without a syntax diagnostic and count as that first problem. If the body is not closed, its end is not reported again, because the structural parser reports the unclosed `{`.
- Inside an argument list, an erroneous argument is skipped up to the next `,` or `)` outside parentheses and braces, and parsing continues there. If the body ends first, the open argument lists end without `)`.
- **Expected-token messages name the token found**, like those of the structural parser: "expected an expression or `)`, found `,`", "expected `,` or `)`, found `2`", "expected `}`, found `2`", "expected an expression or `}`, found `_`". At the end of a body, the token found is the `}` that closes it, which carries the label.
- **Nesting depth limit:** the tree of an expression may be at most 256 nodes high. Each call adds a level to its callee and two levels (the call and its argument list) to its arguments, so `f(f(…f()…))` can nest 128 calls and `f()()…` can chain 255. A call beyond the limit is reported as "expression is nested too deeply" on its `(`, and the rest of the body is skipped. The limit keeps hostile input from overflowing the stack in tree operations that recurse over the depth.

### Error classes and where they are reported

| Class | Stage | Examples |
| --- | --- | --- |
| Lexical | lexer (#67) | unexpected character, lone `\r`, byte order mark, bidirectional formatting character in a comment, unterminated block comment, non-NFC identifier, malformed integer literal |
| Syntax | structural parser (#68), expression parser (#69) | missing or unexpected token, parameters, `Punct`, `_`, unclosed `{`, more than one expression in a body |
| Semantic | name resolution (#72), type checking (#73) | unresolved name, unknown type, not a type, not callable, arity, return type mismatch, missing tail expression, out-of-range literal |

### Examples

The reference program is derived from the grammar as `source_file` → two `function_decl`s; the token group of `answer` is `INT` (`42`), and that of `main` is `IDENT` (`answer`) followed by the `call_suffix` `()` without arguments. `I32` resolves through the built-in scope, `42` is in range, `answer` resolves to the function declared above (declaration order does not matter, #72), and both tail expressions have type `I32`.

One example per error class of the roadmap and this record follows. Message texts are the initial wordings and may be refined by the implementation; the stage, the class and the primary label position are what this record decides. Line and column are one-based, as in [decision 0002](0002-test-fixture-conventions.md).

**Invalid syntax** (missing `~>`):

```text
function main() I32 {
    42
}
```

Syntax error, primary label at 1:17 on `I32`: "expected `~>`, found `I32`".

**Unresolved call:**

```text
function main() ~> I32 {
    missing()
}
```

Semantic error, primary label at 2:5 on `missing`: "cannot find `missing` in this scope". The call itself has the error type and produces no further diagnostic.

**Return type mismatch via a bare function name:**

```text
function answer() ~> I32 {
    42
}

function main() ~> I32 {
    answer
}
```

Semantic error, primary label at 6:5 on `answer`: "mismatched types: expected `I32`, found function `answer`", with a secondary label on the return type `I32` of `main`. The message deliberately names "function `answer`" instead of spelling a function type, because no syntax for function types exists yet.

**Out-of-range literal:**

```text
function main() ~> I32 {
    2147483648
}
```

Semantic error, primary label at 2:5 on the literal: "integer literal `2147483648` is out of range for `I32`", with a note "the maximum value is 2147483647". `2147483647` (and `0x7FFF_FFFF`) is accepted.

**Missing tail expression:**

```text
function main() ~> I32 {
    // nothing here
}
```

Semantic error, primary label at 3:1 on `}`: "missing tail expression: function `main` must return a value of type `I32`", with a secondary label on the return type.

Further examples for the lexical rules:

| Source (in a body) | Result |
| --- | --- |
| `0x` | lexical: "missing digits after `0x`", label on `0x` |
| `0b102` | lexical: "invalid digit `2` in binary literal", label on `2` |
| `0X1F` | lexical: "uppercase prefix `0X`; use `0x`", label on `0X` |
| `1__000`, `1_000_`, `0x_FF` | lexical: "`_` is only allowed between digits", label on the `_` |
| `007` | lexical: "leading zeros are not allowed in decimal literals; use `0o7` for an octal value", label on the literal |
| `42u8` | lexical: "integer literal suffixes are not supported", label on `u8` |
| `0xg` | lexical: "missing digits after `0x`", label on `0x` (amendment) |
| `1_u8` | lexical: "`_` is only allowed between digits", label on the `_` (amendment) |
| lone `\r` | lexical: "lone carriage return; use `\n` or `\r\n` line endings", label on the `\r` (amendment) |
| `answer(1)` | semantic: "function `answer` takes 0 arguments but 1 argument was supplied", label on the argument list |
| `answer(1,)` | semantic: the same arity error; the trailing comma is valid |
| `answer(,)` | syntax: "expected an expression or `)`, found `,`", label on `,` (amendment: ", found …") |
| `answer()()` | semantic: "`answer()` of type `I32` is not callable", label on `answer()` |
| `/* /* */` at end of file | lexical: "unterminated block comment", label on the first `/*` |
| `1 + 2` | syntax: "unsupported operator `+`", label on `+` |
| `42;` | syntax: "`;` is not supported yet; the last expression of a body is its value", label on `;` (amendment) |
| `1 2` | syntax: "expected `}`, found `2`", label on `2` (amendment: ", found …") |
| `(42)` | syntax: "parenthesized expressions are not supported yet", label on `(` (amendment) |
| `{ 42 }` | syntax: "nested blocks are not supported yet", label on the inner `{` (amendment) |
| `f(f(…f(1)…))`, 129 nested calls | syntax: "expression is nested too deeply", label on the `(` of the 128th call (amendment) |

## Alternatives

### Comments

- *Non-nesting block comments* (C, C++, Java): simpler to lex, but commenting out code that contains a block comment fails. Rejected by the owner's preference.
- *Only line comments* (no block comments): rejected by the owner's preference.
- *Reserving doc comment spellings now* (as distinct token kinds or errors): would decide part of a documentation design that does not exist yet. Treating them as ordinary comments keeps every option open, because they cannot change the meaning of code.
- *Allowing bidirectional formatting characters in comments*: they are legitimate in right-to-left prose, but are the vector of the Trojan Source attack. Rust denies them by default through a lint. Rejecting them is the conservative choice and can be relaxed later.

### Whitespace and byte order mark

- *Unicode `Pattern_White_Space`* (Rust): includes U+0085, U+2028 and U+2029, which editors may show as line breaks while the line index does not, and vertical tab and form feed, which have no use in source text.
- *Lone `\r` as a line terminator* (classic Mac OS): would require changing the line index of `backseat-base` and the LSP position mapping for no current need.
- *Lone `\r` as ordinary whitespace or allowed in comments*: invisible inconsistency between editors and compiler (see [§2](#2-whitespace-and-line-terminators)).
- *Accepting a byte order mark as a trivia token at offset 0*: lossless and friendly to editors that write one, but it appears as column 1 of the first line in the line index while editors hide it, which shifts columns in diagnostics and LSP positions on that line. *Stripping it before the source map*: keeps columns right but makes the source map text differ from the file and the CST no longer lossless with respect to the file. Both remain possible later.

### Identifiers

- *ASCII only*: simplest, but rejected by the owner's preference for Unicode XID.
- *Normalizing to NFC* (Rust) instead of requiring NFC (C++23, [P1949](https://wg21.link/p1949)): accepts more input, but the CST text of a name then differs from the name used for resolution, so every stage that compares names, and every tool that renames, must normalize. Requiring NFC can be relaxed into normalizing later; the reverse would break programs.
- *NFKC* (Python): merges compatibility characters such as fullwidth letters and ligatures. This is better handled as a confusable warning than as silent identity.
- *Rejecting default-ignorable characters (ZWJ, ZWNJ, variation selectors) or applying the UTS #39 General Security Profile now*: safer against invisible differences, but it rejects legitimate words in some scripts and needs further Unicode tables. It can be added later as a lint or a restriction; adding a restriction later is breaking only for programs that use these characters.
- *A lone `_` as an identifier*: would make `function _() ~> I32` valid and later conflict with a wildcard meaning.
- *Enforcing the naming convention in Milestone 1*: rejected by the owner's preference; it would also fix the treatment of uncased scripts before types are declarable.

### Keywords

- *Reserving all §2.1 spellings now*: avoids later breakage of programs that use them as names, but reserves words whose features and exact spellings may still change. Rejected by the owner's preference.

### `I32`

- *`I32` as a keyword*: simplest to resolve, but it would make a primitive type part of the token grammar, contrary to the direction of keeping types first-class values and putting facilities in `core`. Rejected by the owner's preference.
- *Separate namespaces for types and functions*: would allow a function and a type with the same name, but types are compile-time values in the language design, which suggests a single namespace. Milestone 1 does not need to settle this; the provisional single namespace with built-ins searched last only matters for the corner case of a function named `I32`.
- *Built-in names that cannot be shadowed* (redeclaring `I32` is an error): also conservative, but it contradicts the prelude direction that explicit declarations take precedence over implicitly available names.

### Integer literals

- *Decimal only*: smallest, but rejected by the owner's preference.
- *Rust's separator rules* (`_` anywhere after the first digit, including trailing and after the prefix): more permissive than needed, allows unreadable forms such as `1___0_`, and can be adopted later without breakage.
- *Allowing leading zeros in decimal literals* (Rust): harmless in Backseat, but readers from C-family languages may read `017` as octal. Rejecting is conservative and can be relaxed.
- *Uppercase prefixes* (`0X`, Python, C): no benefit, `0O` is easily confused with `00`.
- *Lexing `0b102` as `0b10` followed by `2`* (no maximal munch): produces confusing follow-up errors at the parser instead of one clear literal error.
- *Range checking in the lexer or parser*: the range depends on the literal's type, which only type checking knows once several integer types exist; a lexical check would have to be moved later.
- *Reinterpreting hexadecimal literals as bit patterns* (`0xFFFF_FFFF` as −1, as some C compilers do): hides overflow and differs from decimal literals.

### Punctuation

- *Lexing maximal runs of symbol characters as one token* (Haskell, Swift operators): decides the tokenization of user-defined operators now, for example whether `+-` is one operator or two.
- *Reporting `Punct` characters as lexical errors*: also valid, but makes the lexer decide which characters may be operators; with `Punct` tokens, the expression stage rejects them based on the operator environment, which is the boundary that Milestone 4 extends.
- *Fixed multi-character operator tokens for the usual C operators* (`==`, `+=`, `->`): preempts the operator design.

### Grammar

- *Rejecting bare function names syntactically* or *call arguments syntactically*: rejected by the owner's preference; parsing them gives better diagnostics (return type mismatch, arity) and matches the later language.
- *Making an empty block a syntax error*: would put a type rule into the grammar, and a later unit type or functions without return type would have to change the grammar again.
- *Parsing the return type as a token group* (resolved by the expression stage): closer to later type expressions, but needs a rule for where the group ends before `{`, which Milestone 1 does not need.
- *Rejecting trailing commas*, or *allowing them only in multi-line lists*: a trailing comma would then have to be added or removed whenever an element is appended or the list is reflowed. Rejected by the owner's decision.
- *Allowing a comma in an empty list* (`f(,)`): has no use and looks like a missing argument. Rejected by the owner's decision.

### Stage split

- *Counting parentheses in the structural parser as well*: gives balanced token trees, but a stray `(` would make the group end only at end of file.
- *Parsing body expressions directly in the structural parser*: simpler for Milestone 1, but skips the configurable-parser boundary required by Decision 6 and #69.

## Consequences

- #67 (lexer), #68 (structural parser) and #69 (expression parser) implement [§1–§8](#1-comments) and [§10](#10-stage-split-and-core-operator-environment); #70 and #71 store and compute unbounded literal values and treat malformed literals as error expressions; #72 implements the provisional built-in scope of [§5](#5-i32); #73 implements the range rule, bare function names, arity, return types and the missing tail expression ([§6](#6-integer-literals), [§8](#8-grammar), [§9](#9-body-without-a-tail-expression)); #82 formats the comment forms of [§1](#1-comments).
- The lexer needs Unicode tables for XID_Start/XID_Continue and an NFC check. Candidate crates are [`unicode-ident`](https://crates.io/crates/unicode-ident) and [`unicode-normalization`](https://crates.io/crates/unicode-normalization); #67 adds and justifies them.
- The [language design record §2.3](../language/language-design-decisions.md#23-lexical-structure) summarizes the lexical rules and [§9](../language/language-design-decisions.md#9-functions-calls-and-closures) the bare function name rule. The [architecture document §8](../architecture/architecture.md#8-extensible-parsing) links this record for the Milestone 1 early grammar and core operator environment.
- Provisional rules to revisit with the features that replace them: the built-in scope and single-namespace lookup (core library and prelude), the type of integer literals and the absence of suffixes (further integer types), the empty parameter list, the required return type and the single-identifier type expression (parameters, return type inference, type expressions), the absence of statements and separators, the core operator environment (operator declarations, Milestone 4), doc comments, the byte order mark and the lone `_`.
- Keywords are added with their features, so programs that use future keywords as names will break; this is accepted before a stable release.
- Confusable and invisible characters in identifiers are not detected until the linter exists; a follow-up issue for UTS #39 lints is recommended when the linter is planned.
- [Decision 0002](0002-test-fixture-conventions.md) states in its Context that comment syntax is not yet specified. This describes the situation at the time of that decision and needs no amendment. Its Alternatives already note that inline comment annotations can be reconsidered once comment syntax is decided; switching would require a superseding record. No follow-up is required unless such a switch is wanted.
