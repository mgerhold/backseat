# 0008 — Formatting rules for the Milestone 1 subset

## Status

*Accepted* (approved by the project owner, 2026-11-30). The owner gave preferences before drafting (issue #82, comment "Owner preferences") on indentation, line endings, blank lines between declarations, the layout of function bodies, comments, the line width, trailing commas, the behavior with syntax errors and configuration, and decided further details while the record was drafted: the final newline and trailing whitespace, blank lines at the start and end of the file and inside bodies, how the width is measured, how nested calls are split, where the closing parenthesis goes, what makes a function erroneous, and how multi-line block comments move. In review of the draft, the owner decided the formatting of files without elements, the precedence of byte-for-byte regions at the file boundaries, comments after `{`, inline comments at line breaks, continuation lines, trailing comments in the width check, the blank line between functions separated by comments, the definition of leading comments and which diagnostic labels count, and finally comments after the `(` of a call and comments on the same line before `function`. The owner accepted the remaining details as proposed. The column "Source" in the overview records where each answer came from.

Amended 2026-12-03 (approved by the project owner): clarifications found while implementing the formatter (#83): body contents are always one level deeper than the function, also when the header has continuation lines ([formatting model](#formatting-model)); blank lines next to comments in continuation positions are removed ([§3](#3-blank-lines)); each comment of a comment-only body is on its own line ([§4](#4-function-declarations-and-bodies)); a comment after `(` forces the split layout only if the call has arguments, and a multi-line block comment always ends its line ([§5](#5-comments)); the indentation of a split call whose `(` is on a continuation line, empty argument lists and comments between a call and its following token in the width check ([§6](#6-line-width-calls-and-trailing-commas)); the messages of `backseat fmt` ([§7](#7-syntax-errors)).

Amended 2026-12-03 (approved by the project owner): the `--check` message of `backseat fmt` carries the diagnostic code `E0035` ([§7](#7-syntax-errors), #116); its text is unchanged.

Amended 2026-12-04 (approved by the project owner, 2026-12-04; owner decisions recorded in [#127](https://github.com/mgerhold/backseat/issues/127), comment "Owner preferences"): the formatting of the compile-time syntax of [decision 0009](0009-compile-time-expressions.md). It records the basic rules of [decision 0009 §11](0009-compile-time-expressions.md#11-formatting) (spacing of `comptime` and `comptime let`, one statement per line, blank lines after statements) in the [formatting model](#formatting-model), [§3](#3-blank-lines) and [§4](#4-function-declarations-and-bodies), and adds the owner's refinements: comments inside a compile-time construct are in continuation positions ([§5](#5-comments)), there is no line break after `comptime` or `=`, and `;` is the token that must follow a call in the width check ([§6](#6-line-width-calls-and-trailing-commas)). The guarantees are also tested over the second reference program of Milestone 2 ([§9](#9-guarantees-and-how-83-tests-them)).

Amended 2026-12-15 (approved by the project owner, 2026-12-15; owner decisions recorded in [#204](https://github.com/mgerhold/backseat/issues/204), comments "Owner preferences (before starting, 2026-12-15)" and "Owner preferences (review of PR #236, 2026-12-15)"): the formatting of the Milestone 3a syntax of [decision 0013](0013-compile-time-blocks.md) and [decision 0016](0016-token-sequences-and-inject.md). The rules proposed in [decision 0013 §8](0013-compile-time-blocks.md#8-formatting) are adopted as written (owner): compile-time blocks, expression statements and the blank line between declarations ([§3](#3-blank-lines), [§4](#4-function-declarations-and-bodies)); a compile-time block is a declaration like a function for comments and syntax errors as well ([§5](#5-comments), [§7](#7-syntax-errors)). The contents of a token-sequence literal are formatted as declarations if they parse without errors, otherwise kept as written (owner, [§4](#4-function-declarations-and-bodies)). The details were proposed by #204 and accepted by the owner in the review of its pull request ([#204](https://github.com/mgerhold/backseat/issues/204#issuecomment-7751397104)): literals without contents and with comments only, comments in literals, kept contents and their line ends, nested literals, literals on continuation lines, blocks inside literals, erroneous blocks ([§7](#7-syntax-errors)), the width check ([§6](#6-line-width-calls-and-trailing-commas)) and the exemption of kept contents from the output form ([§9](#9-guarantees-and-how-83-tests-them)).

Amended 2026-12-20 (by [decision 0017](0017-first-output-slice.md), [#241](https://github.com/mgerhold/backseat/issues/241), approved by the project owner 2026-12-20): the formatting of the Milestone 3a.1 syntax, decided by the owner on [#241](https://github.com/mgerhold/backseat/issues/241) (answer 10): exactly one blank line between any two declarations, also between consecutive extern declarations ([§3](#3-blank-lines)); parameter lists are formatted like call arguments and `unsafe { … }` like a body ([§4](#4-function-declarations-and-bodies), [§6](#6-line-width-calls-and-trailing-commas)). The detailed rules are in [decision 0017 §9](0017-first-output-slice.md#9-formatting).

Amended 2026-12-22 (by [decision 0020](0020-classes-and-type-values.md), [#319](https://github.com/mgerhold/backseat/issues/319), approved by the project owner 2026-12-22): the formatting of classes, fields, paths and anonymous class expressions of Milestone 3b: exactly one blank line around static functions and blocks in a class, zero or one kept between two fields, no alignment, `class P { }`, `Point::seen()` without spaces, the same layout for `class { … }`, also in a field's type, and only an erroneous member kept verbatim with its leading comments ([§3](#3-blank-lines), [§4](#4-function-declarations-and-bodies), [§7](#7-syntax-errors)). The detailed rules are in [decision 0020 §12](0020-classes-and-type-values.md#12-formatting).

Amended 2026-12-22 (by [decision 0021](0021-reflection.md), [#320](https://github.com/mgerhold/backseat/issues/320), approved by the project owner 2026-12-22): the formatting of token-sequence literals with splices and with class members ([§4](#4-function-declarations-and-bodies)): the contents are parsed with each splice `$(…)` as one unit where an expression, a type or a name (of a field, function or class) may stand; contents that are not declarations but class members are formatted with the class-body rules of decision 0020 §12; a splice is written `$(expression)` and never split; `examples/reflect.bs` joins the prefix tests ([§9](#9-guarantees-and-how-83-tests-them)). The detailed rules are in [decision 0021 §15](0021-reflection.md#15-formatting-and-highlighting).

Amended 2026-12-25 (by [decision 0025](0025-modules-imports-and-the-scheduler.md), [#371](https://github.com/mgerhold/backseat/issues/371), *accepted* 2026-12-27): imports are sorted by path, one per line, with no blank line between them and exactly one after the last; an own-line comment directly above an import moves with it, a trailing comment stays on its import's line, and a section with an erroneous import is not sorted; `export` stays on the declaration's line; `project.bs` is formatted like a file; `backseat fmt` with a directory or `project.bs` formats `project.bs` and every module ([decision 0025 §18](0025-modules-imports-and-the-scheduler.md#18-formatting)).

Amended 2026-12-27 (by [decision 0026](0026-initialization-hooks-and-edit-ownership.md), [#377](https://github.com/mgerhold/backseat/issues/377), *accepted* 2026-12-27): `init { … }` is formatted like a compile-time block, with one blank line after the imports before it and one after it ([decision 0026 §15](0026-initialization-hooks-and-edit-ownership.md#15-formatting-and-editor)).

Rules marked **provisional** apply to Milestone 1 only. They are expected to be replaced or extended when the syntax grows (parameters, statements, operators, user-defined syntax), and they must not be read as long-term formatting policy. The other rules are intended to remain valid.

Amended 2026-12-29 (by [decision 0031](0031-milestone-4-plan.md), [#475](https://github.com/mgerhold/backseat/issues/475), *accepted* 2026-12-29): calls stay built-in syntax, so the call layout is no longer provisional because calls would become library-defined; the formatter uses each module's operator set, read syntactically, and keeps written parentheses ([Consequences](#consequences); [decision 0031 §3](0031-milestone-4-plan.md#3-built-in-expression-syntax), [decision 0031 §8](0031-milestone-4-plan.md#8-operator-sets-without-executing-code)). Record 0032 amends the rules for operators, parentheses and the new declarations. The other rules of this record stay valid.

Amended 2026-12-29 (by [decision 0032](0032-operator-syntax.md), [#477](https://github.com/mgerhold/backseat/issues/477), *accepted* 2026-12-29): one space on both sides of an infix operator; a prefix operator attached to its operand, with a space only when the operand starts with a run (`- -x`); no space inside parentheses, which are never inserted or removed; operator and precedence declarations on one line, never split, with exactly one blank line between declarations; a line that exceeds the width breaks before the operators of the loosest group of the outermost chain, one per line, one level deeper; a comment that forces a line break at the top level of that chain forces this layout ([decision 0032 §17](0032-operator-syntax.md#17-formatting)). The other rules of this record stay valid.

Amended 2026-12-29 (by [decision 0033](0033-core-library-and-prelude.md), [#478](https://github.com/mgerhold/backseat/issues/478), *accepted* 2026-12-29): the prelude directive `prelude = false;` comes first, followed by one blank line and the sorted imports; an operator import is written `import digits::operator <>;` and sorts with the other imports by its path text; `class Name;` and body-less intrinsic declarations stay on one line ([decision 0033 §15](0033-core-library-and-prelude.md#15-formatting-and-editor)).

Amended 2026-12-29 (by [decision 0035](0035-hygiene-bound-names.md), [#482](https://github.com/mgerhold/backseat/issues/482), *accepted* 2026-12-29): in formatted contents of a token-sequence literal, a marked path `#path` is one unit wherever a bound name may stand and is written without spaces (`#add_i32`, `#shapes::Point`); contents with a marked path elsewhere, and fragments, are kept as written ([§4](#4-function-declarations-and-bodies); [decision 0035 §8](0035-hygiene-bound-names.md#8-formatting-and-editor)).

Amended 2026-12-29 (by [decision 0036](0036-attributes.md), [#483](https://github.com/mgerhold/backseat/issues/483), *accepted* 2026-12-29): each attribute stands on its own line directly above its declaration, at the declaration's indentation, written `[[path]]` without spaces; no blank line between attributes or before the declaration; comments between attributes stay on their own lines; a declaration's extent starts at its first leading comment or attribute ([decision 0036 §15](0036-attributes.md#15-formatting)).

## Context

Milestone 1 delivers a `backseat fmt` command ([roadmap §3](../architecture/roadmap.md#3-milestone-1--first-native-executable), deliverables). Its acceptance criterion reads: "Formatting the supported subset is idempotent and preserves its syntax meaning and comments; incomplete or unsupported syntax is handled conservatively."

Constraints:

- The formatter operates on source syntax ([architecture §12](../architecture/architecture.md#12-shared-tooling-diagnostics-and-execution-policy)). It uses the shared lexer, parser and CST and the operator configuration, does not execute user code and builds without LLVM ([development §2.2](../architecture/development.md#22-dependency-boundaries)). It runs no semantic analysis, so semantic errors (unresolved names, arity, type mismatches, out-of-range literals) do not affect formatting.
- The syntax is exactly the subset of [decision 0005](0005-milestone-1-grammar.md): `//` line comments and nesting `/* */` block comments ([§1](0005-milestone-1-grammar.md#1-comments)); whitespace is space, tab, `\n` and `\r\n` and has no meaning other than separating tokens ([§2](0005-milestone-1-grammar.md#2-whitespace-and-line-terminators)); a file is a sequence of `function name() ~> Type { … }` declarations whose body holds at most one tail expression made of integer literals, names and calls with comma-separated arguments; a trailing comma after the last argument is valid, a comma in an empty list is not ([§8](0005-milestone-1-grammar.md#8-grammar)). Everything else (`Punct` tokens, `_`, parameters, parenthesized expressions, a second expression in a body, malformed literals, lone `\r`, …) is a lexical or syntax error.
- [Decision 0009](0009-compile-time-expressions.md) (Milestone 2, amendment of 2026-12-04) adds compile-time expressions `comptime <expression>` and the statement `comptime let <name> = <expression>;` before the tail expression of a body; `comptime` and `let` are keywords, `;` is the `Semicolon` token and `=` a `Punct` token ([§3](0009-compile-time-expressions.md#3-forms-statements-and-the-block-grammar)). `comptime { … }` and runtime `let` are syntax errors.
- [Decision 0013](0013-compile-time-blocks.md) (Milestone 3a, amendment of 2026-12-15) adds compile-time blocks `comptime { … }` among the declarations, whose contents are expression statements `expression;` and an optional tail expression, expression statements in function bodies, and the unit literal `unit` (a keyword). [Decision 0016](0016-token-sequences-and-inject.md) adds the token-sequence literal `` `{ … }` ``, an expression whose contents are unparsed tokens, trivia included, between the tokens `` `{ `` (`TokensOpen`) and `` }` `` (`TokensClose`); braces and nested literals inside it balance. The formatter does not execute compile-time code, so it never runs a block or an `inject`.
- [Decision 0005 §6](0005-milestone-1-grammar.md#6-integer-literals) left open whether the formatter normalizes the case of hexadecimal digits.
- The implementing task [#83](https://github.com/mgerhold/backseat/issues/83) needs rules that can be tested one by one, an idempotence test and a test that the non-trivia token sequence and all comments are preserved. The CST task [#68](https://github.com/mgerhold/backseat/issues/68) documents which node owns leading and trailing trivia.
- Columns of the line index of `backseat-base` count Unicode scalar values ([crate docs](../../crates/backseat-base/src/lib.rs)).

## Decision

### Overview

| # | Question | Rule | Source |
| --- | --- | --- | --- |
| 1 | Indentation | 4 spaces per level, never tabs | owner |
| 2 | Line endings | normalize to LF | owner |
| 2 | Final newline, trailing whitespace | exactly one final `\n`, also for an empty file; trailing whitespace removed from all lines, including lines inside block comments | owner |
| 3 | Blank lines between declarations | exactly one | owner |
| 3 | Blank lines at the start and end of the file | all removed | owner |
| 3 | Blank lines inside bodies | one or more between comments and the expression become exactly one; none directly after `{` or before `}` | owner |
| 3 | Blank lines between functions separated by comments | if the gap has none, the blank line goes directly after the first function | owner |
| 3 | Blank lines elsewhere (top-level comments, split argument lists) | the body rule applied by analogy ([§3](#3-blank-lines)) | proposed |
| 3 | Blank lines after statements | one or more between a statement and the next statement or the tail expression become exactly one, also without comments; none before `}` (amended 2026-12-04) | decision 0009 §11 |
| 4 | Function bodies | always multi-line; truly empty body is `{ }`; a comment-only body is multi-line, one comment per line (amended); a comment after `{` never stays on the `{` line | owner |
| 4 | Spacing in headers and calls | `function name() ~> Type {`; `f(a, b)` ([§4](#4-function-declarations-and-bodies)) | proposed |
| 4 | Compile-time syntax | `comptime answer()`; `comptime let name = initializer;`; each statement on its own line at the body's indentation, the tail expression on its own line; a body with statements is multi-line (amended 2026-12-04) | decision 0009 §11 |
| 5 | Comments inside compile-time constructs | continuation positions, as in a header: block comments inline with one space on each side; a line comment or a block comment that ends its line puts the rest on a continuation line one level deeper (amended 2026-12-04) | owner |
| 5 | Comments | keep their position, normalize spacing; trailing comments one space after the code; contents unchanged except trailing whitespace and the shift of following lines | owner |
| 5 | Multi-line block comments | following lines move by the same number of columns as the first line, never below column 1; the comment ends its line (amended) | owner |
| 5 | Comments at line breaks | inline comments at a layout line break move with the next element, except before `)` or `}`; comments that force a line break where the layout has none start a continuation line one level deeper | owner |
| 5 | Comment placement details | classification by line position ([§5](#5-comments)) | proposed |
| 5 | Comment after `(` | starts the first argument line and forces the split layout, as after `{`, if the call has arguments (amended) ([§5](#5-comments)) | owner |
| 6 | Line width | 100 columns, measured in Unicode scalar values | owner |
| 6 | Calls that do not fit | split one argument per line with a trailing comma, outermost call first; `)` on its own line at the indentation of the line that contains the call | owner |
| 6 | Trailing commas | by layout; an author's trailing comma forces the split layout | owner |
| 6 | Trailing comments in the width check | not counted | owner |
| 6 | Headers | never split because of the width ([§4](#4-function-declarations-and-bodies)) | proposed |
| 6 | Compile-time syntax and the width | no line break after `comptime` or `=`, only argument lists split; the text before the call on its line is counted (in `comptime let x = f(a);`, everything before `f`), and `;` must follow the call on its line, like `,` (amended 2026-12-04) | owner |
| 7 | Syntax errors | format valid functions only; erroneous functions, erroneous text between functions and their surrounding whitespace stay byte-for-byte, also at the start and end of the file; diagnostics reported, exit status 1 | owner |
| 7 | Erroneous function | any label (primary or secondary) of a lexical or syntax diagnostic overlapping the function including its leading comments (own-line comments directly above, up to the first blank line) | owner |
| 3, 4 | Compile-time blocks (amended 2026-12-15) | `comptime {` at column 1, contents as a body's, `}` alone at column 1; `comptime { }` if truly empty; exactly one blank line between two declarations, functions or blocks; comments between `comptime` and `{` as in a header | owner (decision 0013 §8) |
| 4 | Expression statements and `unit` (amended 2026-12-15) | `expression;`, whatever follows the `;` starts a new line, as for `comptime let`; `Unit` and `unit` need no rule | owner (decision 0013 §8) |
| 4 | Token-sequence literals (amended 2026-12-15) | contents that parse as declarations without errors are formatted by the rules of a file, one level deeper than the line that opens the literal, `` }` `` on its own line at that line's level; anything else is kept as written | owner |
| 4, 5 | Literal details (amended 2026-12-15) | no element: `` `{ }` ``; comments only: formatted like declarations; a comment on the `` `{ `` line moves into the contents; kept contents get LF line endings and lose trailing whitespace; nested literals follow the same rule, up to 16 levels | owner (review of #236) |
| 6 | Literals and the width (amended 2026-12-15) | a literal is measured up to its first line break; a literal with formatted contents does not force a split | owner (review of #236) |
| 8 | Configuration | none | owner |
| 9 | Guarantees | idempotence; non-trivia tokens unchanged except added trailing commas; comment text unchanged except whitespace at line ends and starts | proposed |

### Formatting model

The rules below are stated on the token sequence of [decision 0005 §8](0005-milestone-1-grammar.md#tokens), so they do not depend on the trivia attachment rule that #68 chooses:

- The formatter reads the file into the lossless CST and its lexical and syntax diagnostics. It then emits the **elements** of every valid function, that is its non-trivia tokens and its comments, in their original order. Between two consecutive elements it writes a **separator**: nothing, one space, a line break, or a line break followed by one blank line. Each line break is followed by the indentation of the next line.
- **Whitespace of the input is discarded and regenerated**, with two exceptions: whether a comment starts and ends a line in the input, and whether a blank line is next to it, is kept ([§5](#5-comments), [§3](#3-blank-lines)); and whether a blank line follows the `;` of a statement is kept (amended 2026-12-04, [decision 0009 §11](0009-compile-time-expressions.md#11-formatting)). Other line breaks and spaces between two non-trivia tokens with no comment between them carry no information and are never preserved.
- The **text of tokens is never changed**. In particular, the case of hexadecimal digits, digit separators and literal prefixes stay as written (this answers the question left open in [decision 0005 §6](0005-milestone-1-grammar.md#valid-forms)). The only token the formatter ever adds is a trailing comma in a split argument list ([§6](#6-line-width-calls-and-trailing-commas)); it never removes, reorders or merges tokens.
- **Token-sequence literals** (amended 2026-12-15): a literal, from its `` `{ `` to its `` }` ``, is **one element** of the code around it. Its contents are not elements of that code; they are laid out by the rules of [§4](#4-function-declarations-and-bodies) for literals, separately from the enclosing declaration.
- Each layout separator between two tokens is at least what keeps them two tokens. The formatter never writes two tokens next to each other where the lexer would read them as one (in the subset, the only adjacencies without a space are around `(`, `)` and before `,` and `;`, none of which can merge; `=` always has a space on both sides).
- **Indentation levels:** top-level elements are at level 0. The contents of a body are one level deeper than the function, that is at level 1, also when the header has continuation lines and the `{` is on one of them (owner, amended 2026-12-03; see the example of a line comment in a header in [Examples](#examples)), and its `}` is at the level of the function; statements and the tail expression each start a line at the body level (amended 2026-12-04); the arguments of a split call are one level deeper than the line with its `(`. A line break that a comment forces where the layout has none (for example inside a header) starts a **continuation line**, one level deeper than the first line of the construct (owner; provisional). For a statement or the tail expression, the construct's first line is its line at the body level, so its continuation lines outside argument lists are at level 2 (amended 2026-12-04). The contents of a compile-time block are at level 1 like a body's (amended 2026-12-15). The formatted contents of a token-sequence literal start at the level of the line that opens the literal plus one: a declaration in them is at that level, its body one level deeper, and so on; the `` }` `` is at the level of the opening line (owner, amended 2026-12-15), also when that line is a continuation line.

### 1. Indentation

Four spaces per indentation level (owner). The formatter never writes a tab outside comments. Tabs and spaces at the start of input lines are discarded together with all other whitespace.

### 2. Line endings, final newline and trailing whitespace

- **Line endings** are normalized to LF (owner). This includes the line terminators inside multi-line block comments: a `\r\n` in a comment becomes `\n`. The terminator is not part of the comment text in any meaningful sense, and a mixed result would contradict the rule.
- **Final newline:** every formatted file ends with exactly one `\n` (owner). This includes a file that contains no element at all (empty or only whitespace), which is formatted to a single `\n` (owner).
- **Trailing whitespace** (spaces and tabs before a line terminator or the end of the file) is removed from every line (owner). This includes the end of line comments, whose token in decision 0005 extends up to the terminator, and every line inside a multi-line block comment. This is the only change the formatter makes to the text of a comment besides the shift of [§5](#5-comments).
- Text kept byte-for-byte because of a syntax error ([§7](#7-syntax-errors)) is exempt from all three rules, also at the start and end of the file (owner). Until the errors are fixed, a file can therefore keep CRLF line endings, trailing whitespace or a missing final newline inside such text, next to formatted LF text.

### 3. Blank lines

- **Between two top-level functions:** exactly one blank line (owner). Amended 2026-12-15 (owner, decision 0013 §8): this applies between any two declarations, whether functions or compile-time blocks, and the rule for comments between two functions below applies to comments between any two declarations. Amended 2026-12-20 ([decision 0017 §9](0017-first-output-slice.md#9-formatting)): this includes extern declarations, also two consecutive ones.
- **Start and end of the file:** all blank lines are removed (owner). The first element is on line 1; the last line ends with the single final `\n`.
- **Inside a body:** one or more blank lines between two elements of the body contents (comments, statements and the tail expression) become exactly one; there is no blank line directly after the line with `{` or directly before the line with `}` (owner). Without statements, such blank lines are always next to a comment, since a body has at most one expression.
- **After statements** (amended 2026-12-04, [decision 0009 §11](0009-compile-time-expressions.md#11-formatting)): one or more blank lines between a statement and the next statement, or between the last statement and the tail expression, become exactly one, also when no comment is next to them. No blank line is added where the input has none, and none stays before `}`. Amended 2026-12-15 (owner, decision 0013 §8): this applies to expression statements as well, in function bodies and in compile-time blocks.
- **Inside formatted literal contents** (amended 2026-12-15, owner): the rules of a file apply, as if the contents were a file of their own: one blank line between declarations, the rules for comments at the top level, and no blank line directly after the `` `{ `` line or before the `` }` `` line.
- **Comments between two functions** (owner): one or more blank lines between two of these elements become exactly one. If the gap between the two functions contains no blank line, one is inserted directly after the first function (after its trailing comment, if any), so that the comments stay attached to the function that follows them, which is where they usually belong. This keeps "exactly one blank line between declarations" without moving comments.
- **Comments at the start or end of the file** (proposed): blank lines between them follow the same rule; blank lines before the first and after the last element are removed.
- **Split argument lists** (proposed, by analogy with bodies): one or more blank lines next to a comment become exactly one; none directly after the line with `(` or directly before the line with `)`.
- Blank lines that are not next to a comment (for example between `{` and `42`) are removed, except the one between functions and those after statements.
- **Continuation positions** (owner, amended 2026-12-03 and 2026-12-04): blank lines next to comments where the layout has no line break (inside a header, between a callee and `(`, between an argument and its `,`, inside a compile-time construct ([§5](#5-comments))) are removed. Blank lines are kept (as exactly one) only where the layout has a line break: at the top level, in body contents and in split argument lists.

### 4. Function declarations and bodies

**Header** (proposed spacing; the header form is fixed by decision 0005):

```text
function name() ~> Type {
```

One space after `function`, no space between the name and `(`, nothing between `(` and `)`, one space on both sides of `~>`, one space before `{`. The header is never split because of the width; it contains no list in Milestone 1 (provisional: parameter lists will need a split rule).

*Milestone 3b* ([decision 0020 §12](0020-classes-and-type-values.md#12-formatting)): `class Point {`, members one level deeper, `class P { }` when empty, fields `x: I32;`, `Point::seen()`, and the same layout for `class { … }`.

*Milestone 3a.1* ([decision 0017 §9](0017-first-output-slice.md#9-formatting)): a parameter is written `name: Type`; a parameter list is laid out flat or split like an argument list, with `) ~> Type {` after a split list; an extern declaration is written `unsafe extern function name(…) ~> Type;`; an `unsafe { … }` block is formatted like a body, one level deeper than the line on which `unsafe` stands, and `unsafe { }` when truly empty.

**Body** (owner):

- A body with a tail expression, with statements (amended 2026-12-04) or with comments is always multi-line: the header line ends with `{`, the contents follow at the next indentation level, and `}` stands alone at the indentation of the header's line.
- A **truly empty body** (no expression, no statement and no comment between the braces) is written on the header line with a single space between the braces: `function main() ~> I32 { }`.
- A **comment-only body** is multi-line, with each comment on its own indented line, as in a body with an expression. This takes precedence over the pairwise classification of comment sequences ([§5](#5-comments)) (owner, amended 2026-12-03): `{ /* a */ /* b */ }` gives `/* a */` and `/* b */` on two lines. Blank lines between the comments follow [§3](#3-blank-lines). In a body with an expression or statements, comment sequences stay classified pairwise.
- A comment after `{` never stays on the `{` line (owner): it belongs to the body and goes on its own line inside it, even if it was on the `{` line in the input. `{ // TODO` followed by `}` is a comment-only body.

**Calls** (proposed spacing): no space between the callee and `(`, none after `(` or before `)`, none before `,` and one space after `,` in the flat layout. `f()` stays `f()`. The split layout is in [§6](#6-line-width-calls-and-trailing-commas).

**Compile-time syntax** (amended 2026-12-04; the rules of [decision 0009 §11](0009-compile-time-expressions.md#11-formatting)):

- `comptime` is followed by exactly one space and its operand: `comptime answer()`, also inside an argument list: `f(comptime g())`.
- A statement is written `comptime let name = initializer;`: one space after `comptime`, after `let` and on both sides of `=`, and `;` directly after the initializer.
- Each statement stands on its own line at the body's indentation; the tail expression follows on its own line. Whatever follows the `;` of a statement starts a new line, also when the input has the next statement on the same line.
- A body with statements is always multi-line, also without a tail expression: `{ comptime let a = 1; }` becomes three lines.
- Blank lines after statements follow [§3](#3-blank-lines); comments in and between statements follow [§5](#5-comments).

**Compile-time blocks** (amended 2026-12-15; owner: the rules proposed in [decision 0013 §8](0013-compile-time-blocks.md#8-formatting), adopted as written):

- A block is written `comptime {`, with one space between `comptime` and `{`, starting at column 1. Its contents follow the rules for body contents: one level deeper, each statement on its own line, the tail expression on its own line, and `}` alone at column 1. A block with statements, a tail expression or comments is always multi-line, a comment-only block has one comment per line, and a truly empty block is `comptime { }`.
- Comments between `comptime` and `{` are in continuation positions, like those in a function header ([§5](#5-comments)).
- A block is a declaration: exactly one blank line separates it from the declaration before and after it ([§3](#3-blank-lines)), its leading comments are those of a function, and a block with a syntax error is kept byte-for-byte like an erroneous function ([§7](#7-syntax-errors)).

**Expression statements and the unit literal** (amended 2026-12-15; owner, decision 0013 §8):

- An expression statement is written as its expression followed directly by `;`, in function bodies and in compile-time blocks. Whatever follows the `;` starts a new line, as after a `comptime let`; blank lines after it follow [§3](#3-blank-lines), and `;` must follow a call on its line in the width check ([§6](#6-line-width-calls-and-trailing-commas)).
- `Unit` is a type name like `I32`, and `unit` an atom like a name; they need no rule of their own.

**Token-sequence literals** (amended 2026-12-15; owner, before starting and, for the details, in the review of #236). The formatter decides how to lay out the contents of a literal `` `{ … }` `` by parsing them on their own, with the shared lexer and parser, as the text of a source file. It never executes them, and the decision depends only on the contents, not on where the literal stands or how the file is laid out:

- **Declarations** (owner): if the contents parse as a source file **without any diagnostic**, they are formatted by the rules of this record for a file, one level deeper than the line that opens the literal (the line that contains the `` `{ ``). The `` `{ `` ends its line, and the closing `` }` `` stands on its own line at the opening line's indentation; whatever follows the literal (`)`, `,`, `;`) follows the `` }` `` directly. The contents may contain functions and compile-time blocks, which are formatted as blocks (owner); an injected block is rejected only when the program is compiled ([decision 0016 §4](0016-token-sequences-and-inject.md#4-what-may-be-injected)), which does not concern the formatter.
- **Anything else is kept as written** (owner): fragments that are not declarations (`` `{ PORT }` ``, `` `{ 42 }` ``), contents with lexical or syntax errors, and later the interpolation of Milestone 3b. The literal's text is copied from `` `{ `` to `` }` ``, including its line breaks, indentation and comments; when the opening line moves, the following lines of the literal do not move with it (owner). Only its line ends are normalized (owner, [§2](#2-line-endings-final-newline-and-trailing-whitespace)): `\r\n` becomes `\n`, and spaces and tabs at the end of its lines are removed. These are not errors of the file: the file's parser does not parse the contents (decision 0016 §1), so the file has no diagnostic, and the declaration that contains the literal is formatted.
- **No element** (owner): contents that are empty or only whitespace give `` `{ }` ``, with one space, like an empty body.
- **Comments only** (owner): contents without a declaration but with comments parse without errors, so they are formatted like declarations, on their own lines between `` `{ `` and `` }` ``, by the rules for comments at the top level of a file.
- **Comments in formatted contents** follow [§5](#5-comments) as at the top level of a file, with one addition (owner): nothing follows a `` `{ `` on its line, so a comment after it moves to the first line of the contents, as after `{` ([§5](#5-comments), opening delimiters).
- **Nested literals** (owner): a literal inside formatted contents follows the same rules, relative to its own opening line. The contents of a literal that is inside 16 other literals are kept as written, which keeps the formatter's work bounded on hostile input.
- An **unclosed literal** or a literal outside a declaration is a syntax error of the file ([decision 0016 §1](0016-token-sequences-and-inject.md#matching-the-delimiters)); the declaration or the text that contains it is kept byte-for-byte ([§7](#7-syntax-errors)).
- *Milestone 3b* ([decision 0021 §15](0021-reflection.md#15-formatting-and-highlighting)): when the contents are parsed, each splice `$(…)` of the literal is one unit where an expression, a type or a name may stand; contents that do not parse as declarations but as class members are formatted with the class-body rules of decision 0020 §12; anything else is kept as written. A splice is written `$(expression)`, never split; a syntax error in a splice is a diagnostic of the file.
- *Milestone 4* ([decision 0035 §8](0035-hygiene-bound-names.md#8-formatting-and-editor), *accepted* 2026-12-29): a marked path `#path` of the literal is one unit wherever a bound name may stand (a name that refers to something in an expression or type position, an attribute's path) and is written without spaces; a marked path elsewhere makes the contents fail to parse, so they are kept as written.

### 5. Comments

**Owner rules.** Comments keep their position and their spacing is normalized:

- A comment on its own line is re-indented to the level of its surroundings.
- A trailing comment stays on its line, separated from the code before it by exactly one space. The exception is a comment after `{`, which always moves into the body ([§4](#4-function-declarations-and-bodies)).
- Comments in unusual places (between `function` and the name, between the name and `(`, between `)` and `~>`, before `{`, between a callee and `(`, between arguments) stay where they are, separated from their neighbors by single spaces. A comment that shares a line with code gets exactly one space on each side, including next to `(`, `)` and `,`: `f( /* none */ )`, `a /* note */ ,`.
- **Comments inside a compile-time construct** (owner, amended 2026-12-04): the positions between `comptime` and `let`, `let` and the name, the name and `=`, `=` and the initializer, the initializer and `;`, and between `comptime` and its operand are continuation positions, like the positions inside a header. Block comments stay inline, with one space on each side: `comptime /* a */ let value /* b */ = answer() /* c */ ;`. A line comment, or a block comment that ends its line, puts the rest of the construct on a continuation line one level deeper ([Formatting model](#formatting-model)). Blank lines there are removed ([§3](#3-blank-lines)).
- **Comments between `comptime` and the `{` of a compile-time block** (amended 2026-12-15; owner, decision 0013 §8) are in continuation positions, like the positions inside a function header: `comptime /* a */ {`; a line comment there puts the `{` on a continuation line.
- **Comments inside a token-sequence literal** (amended 2026-12-15) are part of its contents: in formatted contents they follow these rules as at the top level of a file, and in contents kept as written they are kept with them ([§4](#4-function-declarations-and-bodies)).
- **Comments between statements** follow the rules for body contents: an own-line comment is re-indented to the body level, a trailing comment stays after the `;` with one space, and an inline comment between a `;` and the next statement on the same line moves with that statement to the start of its line, by the rule for inline comments at layout line breaks below (amended 2026-12-04).
- The contents of a block comment are never changed, except that trailing whitespace is removed from its lines ([§2](#2-line-endings-final-newline-and-trailing-whitespace)) and that the lines after the first move with the first line (below).
- **Multi-line block comments:** if the first line of the comment (the `/*`) moves by N columns, every following line of the comment moves by the same N columns, so its inner layout is preserved. Moving right prepends N spaces; moving left removes up to N whitespace characters from the start of the line, and never more than the line has (a line is never moved below column 1). Lines that are empty after removing trailing whitespace stay empty. Leading tabs count as one column each, consistent with [§6](#6-line-width-calls-and-trailing-commas).
- **A multi-line block comment ends its line** (owner, amended 2026-12-03), like a line comment: the element after it starts a new line. Where the layout has no line break there (inside a header, between a callee and `(`, at the top level before `function`), that line is a continuation line one level deeper ([Formatting model](#formatting-model)) or a new top-level line. Where the layout breaks anyway, nothing extra is added. For example, `function /* a` followed by `b */ main() ~> I32 {` puts `main() ~> I32 {` on a continuation line. Inside an argument list such a comment forces the split layout ([§6](#6-line-width-calls-and-trailing-commas)). Since the comment still contains its line break after formatting, the rule gives the same result again (idempotence).
- Comments are never reflowed, wrapped, joined, split or moved past a non-trivia token. A comment longer than the line width stays as it is.

**Placement details.** The classification is proposed; the rules for inline comments at line breaks, comments after `{` and continuation lines are owner decisions. Each comment is classified by its position in the input, where "element" means a non-trivia token or another comment:

| Class | In the input | In the output |
| --- | --- | --- |
| own-line | only whitespace before it on its line, and it ends the line (a line comment always ends its line) | on its own line, at the current indentation level |
| trailing | an element before it on its line, and it ends the line | at the end of the line of the preceding element, one space after it; after an opening delimiter, on its own line (below) |
| leading | only whitespace before it on its line, an element after it on the same line | starts a line at the current level; the following element follows after one space |
| inline | elements before and after it on the same line | between its neighbors, one space on each side |

- A sequence of comments is classified pairwise: between two comments there is a line break exactly when the input has one.
- **Inline comments and layout line breaks** (owner): if the layout puts a line break between the neighbors of an inline comment and the input has no line break in that gap, the comment moves with the following element to the start of its line, except when the following element is a closing `}` or `)`; then it stays at the end of the preceding element's line. Examples: `{ /* c */ 42 }` gives the content line `/* c */ 42`; `42 /* c */ }` gives the content line `42 /* c */`; `f(aaa, /* c */ bbb)` split gives the argument line `/* c */ bbb,`.
- **Opening delimiters:** nothing follows a `{` on its line (owner): every comment after it belongs to the body contents, and the first of them starts the first content line, so `{ /* c */ }` and `{ // c` followed by `}` are both comment-only bodies. The same applies to the `(` of a call (owner): `f( // c` followed by an argument becomes `f(`, then `// c` on the first argument line. A call is split in this case anyway, because the line comment forces it. A comment after `(` forces the split layout only if the call has arguments (owner, amended 2026-12-03). In an empty argument list, block comments stay on the line, as in the examples `f( /* none */ )` and `answer /* callee */ ( /* args */ )`. The list is split only if one of its comments forces a line break: `f( // c` followed by `)` becomes `f(`, `// c` one level deeper, and `)`.
- **Comments that force line breaks:** a line comment, or an own-line, trailing or leading comment, forces the line break that the table describes. Where the layout has no line break (inside a header, between a callee and `(`, inside a compile-time construct), the code after the break goes on a continuation line, one level deeper (owner; [Formatting model](#formatting-model)). Inside an argument list, such a comment, or a block comment that itself contains a line break, forces the split layout of that call ([§6](#6-line-width-calls-and-trailing-commas)), because the flat layout cannot keep it in place.

### 6. Line width, calls and trailing commas

**Width** (owner): the maximum line width is **100 columns**. A line's width is the number of Unicode scalar values (`char`s) on it, excluding the line terminator, the same unit as the columns of the line index. No display-width table (East Asian wide characters, combining marks) is used; a tab counts as one column. A line of exactly 100 columns fits.

**Call layouts:**

- **Flat:** `callee(a, b, c)`, no trailing comma.
- **Split:** `callee(` ends the line; each argument follows on its own line one level deeper, each followed by a comma, including the last; `)` stands on its own line at the indentation of the line that contains the call (owner). Whatever follows the call (`,` when it is itself an argument, the `(` of a chained call, the `;` of a statement) follows the `)` directly.

```text
callee(
    a,
    b,
)
```

**Choice of layout** (owner: outermost first). Layouts are chosen from the outermost call inwards. A call is laid out flat when all of the following hold, and split otherwise:

1. its argument list has no trailing comma written by the author (owner: an author's trailing comma forces, or keeps, the split layout, even if the call would fit);
2. its argument list contains no comment that forces a line break ([§5](#5-comments)) and no call that is split because of rule 1 or 2 (a flat call cannot contain a line break);
3. its flat text, together with the text before it on its line and the token that must follow it on the same line (`,`, `(` or, amended 2026-12-04, the `;` of a statement), ends at or before column 100. The text before it includes `comptime`, `let`, the name and `=` of a statement on the same line. A trailing comment after that is not counted (owner). Comments between the call's `)` and the following token are not counted either (owner, amended 2026-12-03).

An empty argument list is never split because of the width (amended 2026-12-03): there is no argument to put on its own line, so rule 3 does not apply to it.

If a comment between the callee and `(` puts the `(` on a continuation line, the arguments of the split call are one level deeper than the line on which the `(` stands, and the `)` is at that line's level (owner, amended 2026-12-03).

*Milestone 3a.1* ([decision 0017 §9](0017-first-output-slice.md#9-formatting)): a parameter list follows these rules, measured with the whole header line up to its `{` or `;`; an unsafe block in a call is measured up to its first line break, like a token-sequence literal with formatted contents.

Once a call is split, each argument is laid out on its own line, and an argument that is a call is split further only if it still does not fit there. In a chain such as `f(1)(2)`, the outer call is the last suffix; its callee `f(1)` is laid out by the same rules with `(` as the token that must follow it.

**Trailing commas** (owner, consistent with the trailing comma rule of [decision 0005 §8](0005-milestone-1-grammar.md#syntax)): there is no trailing comma in the flat layout and always one in the split layout. Since an author's trailing comma forces the split layout, the formatter only ever **adds** a comma (when it splits a call without one) and never removes one. The added comma follows the last token of the last argument directly, before any comment: `answer() // c` as the last argument becomes `answer(), // c`. An empty argument list never gets a comma (`f(,)` is a syntax error).

**Compile-time syntax and the width** (owner, amended 2026-12-04): there is no line break after `comptime` or after the `=` of a statement because of the width; only argument lists are split, by the rules above. For example, the statement `comptime let value = combine_all_values(first_contribution_value, second_contribution_value_two);` in a body is 101 columns wide, 100 without the `;`. Its line is too long, so the argument list of its initializer is split:

```text
    comptime let value = combine_all_values(
        first_contribution_value,
        second_contribution_value_two,
    );
```

**Token-sequence literals and the width** (amended 2026-12-15, owner): a literal is measured up to its first line break in the output. A literal with formatted contents is therefore measured as `` `{ `` (2 columns), `` `{ }` `` as 5 columns, and a literal kept as written as its text up to its first line break, or as a whole if it has none. If a literal of a call's argument list contains a line break, the measured text of rule 3 ends there: the text after the literal (further arguments, the `)` and the token that must follow it) is on another line and not counted. Unlike a multi-line block comment, a literal that contains a line break does not force the split layout: a call is laid out flat if the text up to the first `` `{ `` that is followed by a line break fits, as in `inject(` followed by `` `{ `` in the [examples](#examples). In a split argument list, a literal gets the trailing comma after its `` }` ``.

Lines can still exceed 100 columns where no call can be split: long headers, a long name or literal, a long statement without a call that can be split, long comments, argument lines that are too long even when split, the line of a `` }` `` together with what follows it, and the lines of literal contents kept as written (amended 2026-12-15). This is accepted.

### 7. Syntax errors

**Owner rules.** Functions without syntax errors are formatted; erroneous functions and erroneous text between functions are kept byte-for-byte. A function is **erroneous** if any lexical or syntax diagnostic has a span that overlaps the function, including its leading comments; the function and its surrounding whitespace are then kept byte-for-byte. Text outside functions that has errors is kept as well.

**Details** (owner where marked, otherwise proposed):

- **Leading comments** of a function (owner) are the own-line comments ([§5](#5-comments)) directly above its `function` keyword, walking backwards up to the first blank line, the first non-trivia token or the start of the file.
- **Compile-time blocks** (owner, amended 2026-12-15): every rule of this section for functions applies to compile-time blocks as well, with `comptime` in place of `function`: a block is erroneous if a diagnostic overlaps it or its leading comments, and its extent ends with the `}` that closes it. Stray tokens extend up to the next `function` or `comptime` keyword ([decision 0013 §1](0013-compile-time-blocks.md#rules)). A syntax error inside a token-sequence literal's contents is no diagnostic of the file ([§4](#4-function-declarations-and-bodies)); a lexical error inside them is, and makes the enclosing declaration erroneous ([decision 0016 §1](0016-token-sequences-and-inject.md#contents-trivia-and-spans)).
- A comment on the same line before `function` (`/* c */ function main() ~> I32 {`) is not a leading comment and not part of the extent (owner). It is formatted as an ordinary comment and stays on the `function` line; if it carries its own diagnostic, it is erroneous text outside functions (kept byte-for-byte together with the whitespace up to `function`), and the function itself is still formatted.
- The **extent** of a function is the range from the start of its first leading comment (or `function`) to the end of the `}` that closes its body, or to the end of the CST function node if the body is not closed.
- A diagnostic **overlaps** an extent if any of its labels, primary or secondary (owner), intersects it; a zero-length label counts if it lies within the extent or at one of its ends.
- **Erroneous text outside functions** is every maximal run of non-trivia tokens that does not belong to a function node (stray tokens), and every comment outside a function extent that carries a diagnostic (for example a bidirectional formatting character).
- A **verbatim region** is the extent of an erroneous function or of erroneous text, extended on both sides over the adjacent whitespace up to the neighboring element or the start or end of the file. Verbatim regions that are separated only by trivia are merged into one, so the trivia between them is kept as well. A file that ends inside an erroneous construct (an unclosed `{`, an unterminated block comment) has a verbatim region up to the end of the file.
- Text in a verbatim region is copied unchanged: its line endings, indentation, trailing whitespace and blank lines are not touched, also when the region touches the start or end of the file (owner). Everything else is formatted as usual; a valid function next to a verbatim region is formatted, and the separator rules of [§3](#3-blank-lines) are not applied at the borders of a verbatim region (its surrounding whitespace is part of it).
- The CST structure that decides which functions exist (recovery at the next `function` keyword or `}`, [decision 0005 §10](0005-milestone-1-grammar.md#10-stage-split-and-core-operator-environment)) depends only on non-trivia tokens, not on whitespace. Formatting the valid functions therefore cannot change how the erroneous parts are parsed, which keeps partial formatting idempotent.

**Command behavior** (owner, with proposed details):

- `backseat fmt <files>` formats each file and writes the result back. A file is rewritten only if its text changes (proposed). If any file has lexical or syntax diagnostics, the command still writes the partially formatted result, reports the diagnostics (rendered like the compiler's, [development §6](../architecture/development.md#6-diagnostics)) and exits with status 1.
- `backseat fmt --check <files>` writes nothing. It reports every file that would change and the diagnostics of every file with errors, and exits with status 1 if there is at least one of either.
- Otherwise the exit status is 0. Usage errors exit with status 2, as for every command ([development §5](../architecture/development.md#5-cli-and-developer-facing-tooling)). A file that cannot be read or is not valid UTF-8 is reported, left unchanged and makes the command exit with status 1 (proposed).
- Semantic diagnostics are never computed or reported by `backseat fmt`.
- **Messages** (owner, amended 2026-12-03): all output goes to stderr in the format of the other commands. A file's diagnostics are followed by the summary ``Error: could not format `<file>` completely due to <n> error(s)``, also with `--check`. With `--check`, a file that would change is reported as ``[E0035] Error: `<file>` would be reformatted`` (amended 2026-12-03: the code `E0035` of [development §6.1](../architecture/development.md#61-diagnostic-codes); the summary has no code). Per file, the order is diagnostics, summary, then "would be reformatted".

### 8. Configuration

None in Milestone 1 (owner): no configuration file, no command-line options that change the layout, and no comments that disable formatting for a region. Each of these can be added later without changing the default layout.

### 9. Guarantees and how #83 tests them

Let `fmt` be the formatting function and `x` any input text.

1. **Idempotence:** `fmt(fmt(x)) == fmt(x)`. Every layout decision depends only on the non-trivia tokens, on comment texts, on whether line breaks and blank lines are next to comments and on whether a blank line follows the `;` of a statement; the formatter's output reproduces each of these, and an added trailing comma selects the split layout that caused it. #83 tests this over every formatter test input, every `.bs` file in the repository and every prefix of the reference program (prefixes cover erroneous input); #127 adds every prefix of the second reference program of Milestone 2 (amended 2026-12-04); #204 adds every prefix of the two reference programs of Milestone 3a and of their formatted forms (amended 2026-12-15). Whether the contents of a literal are formatted depends only on its tokens, which formatting keeps, and formatted contents parse without errors again.
2. **Non-trivia tokens:** the sequence of non-trivia tokens (kind and text) of `fmt(x)` equals that of `x`, except that `,` tokens may be inserted directly before the `)` of a non-empty argument list, also inside formatted literal contents (amended 2026-12-15). #83 tests this by removing every `,` that is directly followed by `)` from both sequences and comparing them, and by checking that, outside verbatim regions, every `,` before `)` in the output ends its line apart from comments (it belongs to a split list). Since whitespace has no syntactic meaning ([decision 0005 §2](0005-milestone-1-grammar.md#2-whitespace-and-line-terminators)) and a trailing comma is optional, this guarantees that the syntax meaning is preserved.
3. **Comments:** the sequence of comment texts is unchanged after normalizing both sides in the same way: `\r\n` becomes `\n`, and whitespace is removed from the end of each line and from the start of every line after the first. #83 compares these sequences.
4. **Verbatim regions:** each verbatim region of `x` occurs unchanged, in order, in `fmt(x)`, and the lexical and syntax diagnostics of `fmt(x)` have the same messages, in the same order, as those of `x`.
5. **Output form** of a file without errors: only LF line endings, no trailing whitespace, no tab outside comments and outside the contents of token-sequence literals kept as written (amended 2026-12-15), no blank line at the start or end, exactly one final `\n` (a file without elements is a single `\n`).

Before/after tests cover each rule of [§1–§8](#1-indentation), including the examples below.

### Examples

Line and column numbers are one-based. The examples show the exact output.

**Reference program** (already formatted; `fmt` leaves it unchanged):

```text
function answer() ~> I32 {
    42
}

function main() ~> I32 {
    answer()
}
```

**Commented example.** Before:

```text
// The answer, computed the long way.
function   answer( )~>I32{42}
function main ( ) ~> I32
{
        // Delegate to `answer`.
    answer( )   // trailing comment


}
```

After:

```text
// The answer, computed the long way.
function answer() ~> I32 {
    42
}

function main() ~> I32 {
    // Delegate to `answer`.
    answer() // trailing comment
}
```

The leading comment stays above `answer` at level 0. Header spacing is normalized and `{` joins the header line. Both bodies become multi-line. Exactly one blank line separates the functions. The own-line comment is re-indented to level 1, the trailing comment keeps its line with one space before it, and the blank lines before `}` are removed.

**Empty body.** `function main() ~> I32 {}` and

```text
function main() ~> I32 {

}
```

both become `function main() ~> I32 { }`. (The missing tail expression is a semantic error, which the formatter does not report.)

**Comment-only body.** `function main() ~> I32 { /* nothing yet */ }` becomes:

```text
function main() ~> I32 {
    /* nothing yet */
}
```

A comment on the `{` line moves into the body as well:

```text
function main() ~> I32 { // TODO
}
```

becomes

```text
function main() ~> I32 {
    // TODO
}
```

An empty or whitespace-only file becomes a file containing a single `\n`.

**Comments in unusual positions.** Before:

```text
function/* kw */main/* name */(/* params */)~>/* type */I32/* body */{
    answer/* callee */(/* args */)
}
```

After (single spaces around every comment):

```text
function /* kw */ main /* name */ ( /* params */ ) ~> /* type */ I32 /* body */ {
    answer /* callee */ ( /* args */ )
}
```

A line comment inside the header forces a continuation line:

```text
function main() // explains the return type
~> I32 { 42 }
```

becomes

```text
function main() // explains the return type
    ~> I32 {
    42
}
```

A multi-line block comment whose first line moves left by 4 columns moves all its lines:

```text
function main() ~> I32 {
        /* first
           second */
    42
}
```

becomes

```text
function main() ~> I32 {
    /* first
       second */
    42
}
```

**Call split at 100 columns.** The tail expression line below is 101 columns wide:

```text
function main() ~> I32 {
    combine_all_values(first_contribution_value, second_contribution_value, third_contribution_value)
}
```

It becomes (trailing comma added):

```text
function main() ~> I32 {
    combine_all_values(
        first_contribution_value,
        second_contribution_value,
        third_contribution_value,
    )
}
```

With `third_contributionvalue` the line is exactly 100 columns wide and stays flat. (Arity is a semantic error and does not matter to the formatter.)

**Nested calls, outermost first.** `outer_combination(inner_lookup(alpha_value, beta_value), second_inner_lookup(gamma_value, delta_value))` in a body is 107 columns wide. The outer call is split; each inner call then fits on its own line and stays flat:

```text
    outer_combination(
        inner_lookup(alpha_value, beta_value),
        second_inner_lookup(gamma_value, delta_value),
    )
```

If an inner call still does not fit after the outer split, it is split as well, one level deeper:

```text
    outer(
        short,
        build_structure(
            first_component_identifier,
            second_component_identifier,
            third_component_identifier,
        ),
    )
```

**Short call kept split by the author's trailing comma.** `combine(answer(), answer(),)` and

```text
    combine(
        answer(),
        answer(),
    )
```

both give the second form. Without the trailing comma, the split input

```text
    combine(
        answer(),
        answer()
    )
```

becomes `combine(answer(), answer())`.

**Compile-time syntax** (amended 2026-12-04). The second reference program of Milestone 2 is already formatted:

```text
function answer() ~> I32 {
    42
}

function main() ~> I32 {
    comptime let value = answer();
    comptime value
}
```

Before:

```text
function main() ~> I32 {

    comptime   let value=answer( ) ; comptime let other = value;


    comptime/* the transfer */value

}
```

After:

```text
function main() ~> I32 {
    comptime let value = answer();
    comptime let other = value;

    comptime /* the transfer */ value
}
```

Each statement gets its own line, the blank lines before the tail expression become one, the blank lines after `{` and before `}` are removed, and the inline comment gets one space on each side. A line comment inside a statement puts the rest on a continuation line:

```text
function main() ~> I32 {
    comptime let value = // explains the initializer
    answer();
    comptime value
}
```

becomes

```text
function main() ~> I32 {
    comptime let value = // explains the initializer
        answer();
    comptime value
}
```

**Compile-time blocks and token sequences** (amended 2026-12-15). The first reference program of Milestone 3a ([decision 0016](0016-token-sequences-and-inject.md#reference-program-examplesinject-answerbs)) is formatted to:

```text
function main() ~> I32 {
    answer()
}

comptime {
    inject(`{
        function answer() ~> I32 {
            42
        }
    }`);
}
```

The contents of the literal parse as one function declaration, so they are formatted one level deeper than the line `    inject(`{`, and `` }` `` is on its own line at that line's indentation, followed directly by `);`. In the second reference program, the literal in `emit` is formatted in the same way, and `function main() ~> I32 { answer() }` gets a multi-line body. Before:

```text
// Emits the answer.
function emit()~>Unit{ inject(`{
    // generated
    function answer() ~> I32 { 42 } }`) ; }
comptime/* runs emit */{emit();
     read_env(`{   PORT }`)   // a fragment
}
comptime {}
```

After:

```text
// Emits the answer.
function emit() ~> Unit {
    inject(`{
        // generated
        function answer() ~> I32 {
            42
        }
    }`);
}

comptime /* runs emit */ {
    emit();
    read_env(`{   PORT }`) // a fragment
}

comptime { }
```

The leading comment stays with `emit`. The contents of the first literal are declarations with a comment; the fragment `` `{   PORT }` `` is not a declaration and is kept as written. Each declaration is separated from the next by one blank line, and the empty block is `comptime { }`. Contents with a syntax error are kept as written as well, including their line breaks:

```text
comptime {
    inject(`{ function answer() I32 {
        42 } }`);
}
```

is unchanged: `~>` is missing, so the contents do not parse.

**CRLF input.** The bytes `function answer() ~> I32 {\r\n    42\r\n}\r\n` become `function answer() ~> I32 {\n    42\n}\n`. A block comment `/* a\r\n   b */` becomes `/* a\n   b */`.

**One valid and one erroneous function.** Before:

```text
function answer()~>I32{42}

function main() I32 {
  answer( )
}
```

After:

```text
function answer() ~> I32 {
    42
}

function main() I32 {
  answer( )
}
```

`answer` is formatted. `main` has the syntax error "expected `~>`, found `I32`" (primary label at 3:17 in the input), so it is kept byte-for-byte together with the whitespace around it (the blank line before it and the final line break). `backseat fmt` writes this result, reports the diagnostic and exits with status 1; `backseat fmt --check` reports that the file would change and the diagnostic, writes nothing and exits with status 1.

## Alternatives

- **Leaving a file with syntax errors completely unchanged** (the conservative default of many formatters, and the wording of #83's requirement 4): simplest and safest, but an editor's format-on-save would stop working for the whole file while one function is being edited. Rejected by the owner's preference for formatting valid functions only.
- **Formatting around errors at a finer granularity than functions** (for example the header of a function whose body has an error): more output is normalized, but the formatter would have to trust the recovered structure of an erroneous function. Function granularity matches the recovery points of decision 0005 and is provisional.
- **Preserving the author's line breaks between tokens** (gofmt style): fewer surprises in edge cases, but the output then depends on the input layout, and the owner chose layout by width with the trailing comma as the only explicit signal.
- **Trailing comma removal or "keep as written"**: removing an author's comma would contradict the owner's rule that it forces the split layout; keeping commas as written would make the flat or split decision depend on two signals instead of one.
- **Display width** (the `unicode-width` crate) instead of scalar values: closer to what a terminal shows for wide characters, but it adds a dependency and a second column unit next to the line index. Rejected by the owner.
- **Re-indenting only the first line of a multi-line block comment** (leaving the following lines in place): changes nothing inside the comment, but breaks its inner alignment whenever the comment moves. Rejected by the owner in favor of moving all lines by the same amount.
- **Keeping trailing whitespace inside block comments** (strictly unchanged contents): trailing whitespace is invisible and editors usually strip it anyway; keeping it would make the "no trailing whitespace" property depend on comments. Rejected by the owner.
- **Formatting a file without elements to the empty file** (no newline): saves one byte, but makes an exception to the final newline rule. Rejected by the owner.
- **Keeping a trailing comment on the `{` line** (as for other trailing comments): treats `{` like any other token, but then `{ // TODO` followed by `}` would not look like the comment-only body that `{ /* TODO */ }` becomes. Rejected by the owner.
- **Counting trailing comments in the width check** (rustfmt reports such lines): a longer comment could then split code without making the comment line shorter in most cases, and editing a comment would reflow code. Prettier does not measure trailing comments either.
- **Normalizing integer literals** (hexadecimal digit case, separators): would change token text and make guarantee 2 weaker; it can be offered later as a lint or a configured rule.
- **A tab indentation or a two-space indentation, a width of 80 or no width limit, configuration in Milestone 1, format-disabling comments**: rejected by the owner's preferences or not needed by the subset.

## Consequences

- #83 implements [§1–§9](#1-indentation) in `backseat-fmt` and the `backseat fmt` command. Its requirement 4 ("files with syntax errors give diagnostics, stay unchanged") predates the owner's preference: with this record, files with errors are partially formatted and written, as [§7](#7-syntax-errors) describes. The issue text needs to be updated accordingly.
- The formatter depends on the CST of #68 for function extents, body braces and the diagnostics' spans, and on the expression parser of #69 with the core operator environment for call structure. It needs no particular trivia attachment rule, only access to the trivia between two consecutive non-trivia tokens. It relies on recovery being independent of whitespace, which decision 0005 already implies.
- The call layout is provisional: calls become library-defined operators in Milestone 4, where the formatter uses the operator environment ([roadmap §6](../architecture/roadmap.md#6-milestone-4--library-defined-language-extensions)). The rules for headers (never split), continuation lines, the single tail expression per body and function-granular partial formatting are provisional as well and will be revisited with parameters, statements and operators.
  *Milestone 4* (accepted 2026-12-29, [decision 0031 §3](0031-milestone-4-plan.md#3-built-in-expression-syntax), [decision 0031 §8](0031-milestone-4-plan.md#8-operator-sets-without-executing-code)): calls stay built in (owner Q12 on #475), so this reason no longer applies; the formatter uses the module's operator set, built from its imports without executing code (owner Q8), and preserves grouping. Record 0032 decides the formatting of operators and parentheses.
- [#127](https://github.com/mgerhold/backseat/issues/127) implements the amendment of 2026-12-04 in `backseat-fmt`: functions with compile-time syntax and without errors are formatted instead of kept byte-for-byte. Erroneous compile-time syntax (a malformed `comptime let`, a nested `comptime`, `comptime { … }`, runtime `let`) makes its function erroneous ([§7](#7-syntax-errors)). The statement rules will be revisited when further statements (runtime `let`, expression statements) or blocks are introduced.
- [#204](https://github.com/mgerhold/backseat/issues/204) implements the amendment of 2026-12-15 in `backseat-fmt`: compile-time blocks are formatted as declarations instead of kept byte-for-byte, and the contents of token-sequence literals are parsed with `backseat-syntax` to decide their layout. The literal rules will be revisited when token sequences gain interpolation (Milestone 3b).
- Indentation, LF line endings, the final newline, the width of 100 columns in scalar values, the comment rules, the trailing comma rule and the guarantees are intended to remain valid.
- [Development §5](../architecture/development.md#5-cli-and-developer-facing-tooling) links this record from the `backseat fmt` row.
