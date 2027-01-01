# 0032 — Operator syntax: tokenization, declarations, precedence and parsing (Milestone 4)

## Status

*Accepted* (approved by the project owner as a whole on 2026-12-29 in the review of PR [#479](https://github.com/mgerhold/backseat/pull/479); drafted 2026-12-29 for [#477](https://github.com/mgerhold/backseat/issues/477)). This is the first topic record of [decision 0031](0031-milestone-4-plan.md) ([§19](0031-milestone-4-plan.md#19-topic-records), item 1); its rules are what tasks 1, 2, 3 and 10 of [decision 0031 §20](0031-milestone-4-plan.md#20-task-plan) implement. Decision 0031 and the owner's answers on [#475](https://github.com/mgerhold/backseat/issues/475) are binding and are not decided again here, except where the owner changed them on #477 (the reserved keywords of decision 0031 §4, [§4](#4-keywords-and-how-declarations-are-recognized)).

The project owner answered the questions of this record before drafting, in comments on #477 (2026-12-29): "Owner decisions, round 1" holds Q1–Q4, "round 2" Q5, Q6 and Q8, the comment "Q7 answer and the defaults the draft will take" holds Q7 and the defaults D1–D20, and "round 3" holds Q9–Q12. In Q12 the owner confirmed D1–D20 as a block with one change to D7 and stated a **general rule on contextual keywords**. The column "Source" in the overview records where each rule comes from:

- "owner (Qn)" is answer Qn on #477;
- "owner (Dn)" is default Dn as confirmed by Q12 (D7 as changed by Q12);
- "owner (K)" is the general rule on contextual keywords of round 3: new syntax in Milestone 4 and later introduces contextual keywords instead of reserved ones wherever the grammar allows it; a word is reserved only when a contextual reading is impossible or ambiguous, and the record says why;
- "0031 §n" is a rule of decision 0031, restated so that this record is complete;
- "proposed" marks a rule that this record adds where the answers are silent, accepted with the record unless the review changes it; the ones that touch an answer's reading are listed again in [§20](#20-open-points-for-the-owner).

The code numbers **`E0076`–`E0079`** are fixed by this record; record 0033 continues at `E0080`. Message wordings are initial wordings, as in earlier records. The spellings of this record are **final** for Milestone 4 (decision 0031 left them to this record).

This record amends [decision 0005](0005-milestone-1-grammar.md) (§4 keywords, §7 symbol characters, §8 grammar, §10 the operator environment and the nesting limit), [decision 0008](0008-formatting-rules.md) (operators, parentheses, the new declarations and long operator chains), [decision 0009](0009-compile-time-expressions.md) (§2 `=`, §4 where `comptime` may stand), [decision 0017](0017-first-output-slice.md) (§2 the `:` of parameters), [decision 0031](0031-milestone-4-plan.md) (§2, §3, §4, §5, §17 and the grammar), the [language design record](../language/language-design-decisions.md) (§25.1 item 4) and the [architecture document](../architecture/architecture.md) (§8); see [§19](#19-amendments). Each amended document gets a dated note (2026-12-29, *proposed*) that links this record.

Amended 2026-12-29 (by [decision 0033](0033-core-library-and-prelude.md), [#478](https://github.com/mgerhold/backseat/issues/478), *accepted* 2026-12-29): operators are imported with `import path::operator <symbol>;`, so the examples' `import digits::<>;` reads `import digits::operator <>;` ([Examples](#examples)); the import helps of `E0024` and `E0077` and the operator sets that [§3](#3-runs-that-are-no-active-operator), [§6](#6-precedence-group-declarations) and [§13](#13-the-operator-environment) leave to record 0033 are decided there ([decision 0033 §10](0033-core-library-and-prelude.md#10-operator-imports), [decision 0033 §11](0033-core-library-and-prelude.md#11-operator-sets)).

Amended 2026-12-29 (by [decision 0034](0034-transformers-and-expansion.md), [#481](https://github.com/mgerhold/backseat/issues/481), *accepted* 2026-12-29): the transformer reference of [§5](#5-operator-declarations) is any function that the name or path resolves to in the declaring module, checked after construction (`E0084`, not a transformer); hover and go-to-definition on operator uses ([§18](#18-editor-and-dumps)) answer with the operator declaration; declarations in generated code are `E0083` (a grammar declaration in generated code), which replaces task 3's interim `E0023` ([§21](#21-diagnostics)); see [decision 0034 §1](0034-transformers-and-expansion.md#1-the-transformer-reference), [decision 0034 §9](0034-transformers-and-expansion.md#9-generated-code), [decision 0034 §12](0034-transformers-and-expansion.md#12-editor).

Amended 2026-12-29 (by [decision 0035](0035-hygiene-bound-names.md), [#482](https://github.com/mgerhold/backseat/issues/482), *accepted* 2026-12-29): the reserved `#` of [§1](#1-symbol-characters-and-runs) is the hygiene marker, followed directly by a name or path inside a token-sequence literal (`E0021` otherwise, `E0023` before a run); a negative value is spliced as a prefix `-` inside an invisible group ([§16](#16-negative-integers); [decision 0035 §2](0035-hygiene-bound-names.md#2-what-follows-the-marker), [decision 0035 §12](0035-hygiene-bound-names.md#12-splicing)).

## Context

Decision 0031 plans Milestone 4 and leaves to this record ([§19](0031-milestone-4-plan.md#19-topic-records), item 1):

- the set of symbol characters that form runs, the rule for fixed tokens inside runs, and the diagnostics for runs that are no active operator ("add a space");
- the spelling of the operator declaration and the precedence-group declaration, the keywords and contextual words, where declarations may stand, duplicates;
- the group relation (transitivity, cycles), associativity per operator or per group, non-associative operators, the precedence of prefix operators and their interplay with `comptime`;
- grouping parentheses in the CST, the AST and `(f)(x)`; the operator-application node;
- the extension of `OperatorEnvironment` to infix and prefix entries with groups, and recovery in the Pratt parser;
- the formatting of operators, parentheses and the new declarations (an amendment of decision 0008), and the TextMate grammar.

**Already decided by decision 0031** (restated where needed): maximal runs in the lexer, fixed tokens first, independent of the active operators ([§2](0031-milestone-4-plan.md#2-tokenization)); calls, paths and grouping parentheses built in, `comptime` the lowest prefix, library operators infix and prefix, postfix ones `E0023` (not supported yet) until Milestone 5 ([§3](0031-milestone-4-plan.md#3-built-in-expression-syntax)); a dedicated top-level declaration in any module, exportable, read without executing code ([§4](0031-milestone-4-plan.md#4-operator-declarations)); named precedence groups ordered relative to each other, unrelated groups need parentheses ([§5](0031-milestone-4-plan.md#5-precedence-groups)); a module's own operators are active in it ([§23](0031-milestone-4-plan.md#23-open-points-for-the-owner), point 4). How a module's operator set is built (the prelude, imports, the conservative fallback, the syntactic reading of other modules) is record 0033's; transformers, expansion and generated code are record 0034's.

**What the code has today:** every symbol character outside `~>`, `//`, `/*`, `::`, `$(`, `` `{ `` and `` }` `` is a one-character `Punct` token (`backseat-syntax/src/lexer.rs`); the expression stage is a non-recursive Pratt parser over an `OperatorEnvironment` that holds only the postfix call and path (`operator.rs`, with a numeric `Precedence(u16)`); a `Punct` in a body is `E0024` (``unsupported operator `+` ``), a `(` at an expression start is `E0023` (``parenthesized expressions are not supported yet``); the structural parser synchronizes at keyword tokens (`starts_declaration`); `project` is recognized by its shape `project IDENT ;` although it is no keyword (decision 0025 §1, owner R9.1 on #371), the only contextual keyword so far.

Guiding principle, as in decisions 0005, 0009, 0025 and 0031: **accept the smallest set of programs that runs the reference program and the companion fixtures of Milestone 4, and reject everything else.** A form rejected now can be given a meaning later without breaking any program that compiles today.

## Decision

### Overview

| # | Question | Rule | Source |
| --- | --- | --- | --- |
| 1 | Symbol characters and runs | runs of `+ - * / % < > = & \| ^ ~ :`; a run ends where a fixed token begins; every other ASCII symbol character is a one-character `Punct`, never combined; a run is one `Punct` token; spliced tokens stay separate | owner (Q1, D1, D2, D3) |
| 2 | Runs where the grammar expects text | `=`, `:` and the glob `*` are matched by their text; a longer run there is `E0021` with the help "add a space" | owner (D4) |
| 3 | Runs that are no active operator | "add a space" when the run splits into active operators, otherwise "unknown operator"; a symbol used with the wrong fixity; all `E0024`, extended | owner (D5, D16) |
| 4 | Keywords | no new reserved word: `infix`, `prefix`, `postfix`, `operator`, `precedence`, `left`, `right`, `above`, `below` are contextual; declarations recognized by their first two words; the same shapes are synchronization points | owner (Q12, D7 as changed, K) |
| 5 | Operator declarations | `[export] infix\|prefix operator <symbol> (<group>[, left\|right]) = <transformer>;` at the top level; symbol one run, not `=`, `:` or `=>` (`E0076` otherwise); postfix `E0023`; duplicates `E0004` | owner (Q2, Q7, D6, D7, D8, D9) |
| 6 | Precedence-group declarations | `[export] precedence <Name> [above <groups>] [below <groups>];`; uppercase names; one namespace with the module's declarations; references are names or paths, unknown ones `E0077` | owner (Q5, Q8, D9, D10) |
| 7 | The group relation | the transitive closure of all `above`/`below` edges of the program, identical everywhere; a cycle is `E0078`, reported once | owner (Q5, D11) |
| 8 | Associativity | per infix operator: `left`, `right` or omitted (non-associative); one group with different associativities, or a non-associative operator chained, needs parentheses (`E0079`) | owner (Q3) |
| 9 | Prefix operators | each has a group; its operand extends over infix operators of higher groups and ends before those of lower groups; unrelated groups need parentheses (`E0079`) | owner (Q4) |
| 10 | `comptime` | only at the start of an expression or an argument, or directly inside parentheses; never the operand of an operator (`E0021`) | owner (Q6, D15) |
| 11 | Grouping parentheses | `ParenExpr` in the CST, a group node in the AST, its contents for sema; `()` and `(a, b)` rejected; `E0023` for parentheses ends | owner (D12) |
| 12 | Operator applications | CST `InfixExpr`/`PrefixExpr`, AST `Expr::Operator { symbol, fixity, operands }`, unresolved | owner (D13) |
| 13 | The operator environment | infix and prefix entries keyed by symbol and fixity, groups with the precomputed relation; calls and paths leave it | owner (D14) |
| 14 | Parsing, recovery and depth | a Pratt parser that compares groups; first problem per body; each operator and each parenthesis adds a level (`E0025`) | owner (D15, D16, D17), proposed (algorithm) |
| 15 | Type positions | operators and parentheses at the top of a type position are `E0023`; inside call arguments of a type they are expressions | owner (Q9) |
| 16 | Negative integers | no negative literals; `-2147483648` is `E0009` on `2147483648`; the smallest `I32` is `-2147483647 - 1` | owner (Q10) |
| 17 | Formatting | spaced infix, attached prefix, parentheses kept, declarations on one line; long chains break before the operators of the loosest group of the outermost chain | owner (D18, D19, Q11), proposed (details) |
| 18 | Editor and dumps | TextMate scopes matching the lexer; document symbols for both declarations; dumps of the new nodes | owner (D20), proposed (dumps) |
| 19 | Amendments | decisions 0005, 0008, 0009, 0017, 0031; design record §25.1; architecture §8 | owner (Q1–Q12) |
| 20 | Open points | eight points where the answers meet a case they do not name | proposed |

### 1. Symbol characters and runs

- **Run characters** (owner Q1): the characters **`+ - * / % < > = & | ^ ~ :`** form runs. Every maximal sequence of adjacent run characters (no trivia between them) is **one token** (decision 0031 §2): `+=`, `<>`, `|>`, `*-` and `==` are one token each.
- **Reserved characters** (owner Q1): every other ASCII symbol character, **`! ? . @ # $ \ ' "`**, the backtick, **`[`** and **`]`**, stays a **one-character token that is never combined**. These characters are reserved for built-in syntax and later decisions: `@` and `!` for references in Milestone 5, `?`, `.`, indexing, attributes (record 0036), the hygiene marker `#` (record 0035) and splices. `!=`, `??` and `..` are therefore **not available in Milestone 4**. Adding a character to the run set later only makes rejected programs valid (owner Q1). The delimiters `( ) { }`, `,` and `;` keep their own token kinds (decisions 0005 §7, 0009 §2).
- **Fixed tokens inside runs** (owner D1): the fixed multi-character tokens are matched first, and **a run ends where a fixed token would begin**. Scanning from the left:
  - `~~>` is `~` followed by `~>`; `->` and `=>` are runs (neither contains a fixed token);
  - `+//x` is `+` followed by a line comment, `+/* c */` is `+` followed by a block comment;
  - `:::` is `::` followed by `:` (as decision 0020 §8 today), `a::-b` is `a`, `::`, `-`, `b`;
  - `*/` outside a comment is a run.
  The fixed tokens that can meet run characters are `//`, `/*`, `~>` and `::`; `$(`, `` `{ `` and `` }` `` start or end with a reserved character or a delimiter, so no run touches them.
- **Token kind** (owner D2): a run is one **`Punct`** token; the kind name is kept, so dumps show `Punct@3..5 "<>"`. Reserved characters are one-character `Punct` tokens as well. Whether a `Punct` is a run is decided by its first character.
- **Spliced tokens** (owner D3; decision 0021 §6, "no re-lexing"): tokens that splices or concatenation place next to each other **stay separate tokens**: a `-` from `$(a)` followed by a `-` from `$(b)` are two prefix operators, never the run `--`. Adjacency matters only for written text (0031 §2).
- **Independent of the active operators** (0031 §2): the lexer never looks at operator declarations or imports.
- **Non-ASCII symbol characters** stay unexpected characters (`E0014`, decision 0005 §7).

### 2. Runs where the grammar expects text

- **Text-matched positions** (owner D4): the built-in syntax matches some runs by their text: the `=` of `comptime let` (decision 0009 §2) and of an operator declaration ([§5](#5-operator-declarations)), the `:` of parameters and fields (decisions 0017 §2, 0020), the `*` of a glob import (`E0023`, decision 0025 §6). There each is a **run of one character**. The `"` of an ABI name (`E0023`, decision 0017 §3) is a reserved character and therefore always alone.
- **A longer run there** (owner D4) is `E0021` (an unexpected token), labeled on the run: ``expected `=`, found `=-` ``. When the run starts with the expected character, the help is ``add a space: `= -` ``, which splits the run after the expected character. Examples: `comptime let x =-1;` gives ``expected `=`, found `=-` `` with the help ``add a space: `= -` `` (this discharges the obligation in decision 0009's Consequences); in `function f(x:-I32)` the run `:-` stands where `:` is expected, so ``expected `:`, found `:-` `` with the help ``add a space: `: -` ``.
- **`::` where `:` is expected** keeps its message (decision 0020 §8, ``expected `:`, found `::` ``), without the help, since `::` is a fixed token, not a run.

### 3. Runs that are no active operator

The **active operators** of a module are its operator set (record 0033): for each symbol, at most one infix and at most one prefix operator. In an expression, a run is looked up **by its position**: after a complete operand it must be an active **infix** operator, at the start of an operand an active **prefix** operator.

- **Wrong fixity** (owner D5): a run that is active only with the other fixity is `E0024` (an operator that is not in the operator environment), ``` `*` is not a prefix operator ``` or ``` `~` is not an infix operator ```, labeled on the run, "not a prefix operator here". This includes an infix operator at the start of an expression (`{ * 2 }`, owner D16).
- **"Add a space"** (owner D5; 0031 §2): a run that is no active operator in its position but **splits** into an active operator of that position followed by one or more active **prefix** operators is `E0024`, ``unknown operator `*-` ``, with the help ``add a space between the operators: `* -` ``. After an operand the first piece must be an active infix operator; at the start of an operand every piece must be an active prefix operator (`--x` with prefix `-` active: ``add a space between the operators: `- -` ``). If several splits exist, the help shows **the first split from the left**: the one whose first piece is shortest, then whose second piece is shortest, and so on (proposed reading of "first from the left"). With `*`, `-` and `--` active, `x*--y` shows `* - -`.
- **Unknown** (owner D5): a run that is active with neither fixity and does not split is `E0024`, ``unknown operator `<>` ``, labeled "not an active operator here". The help naming an import that would activate it is record 0033's (0031 §7). When the run is active with the other fixity, the wrong-fixity message wins and the split help, if one exists, is added.
- **Reserved characters and reserved runs in expressions** (proposed): a reserved character (`!`, `?`, `.`, …) and the reserved runs `=`, `:` and `=>` ([§5](#5-operator-declarations)) can never become operators, so they are not `E0024` (whose help would suggest an import) but `E0021` (an unexpected token): ``expected `;` or `}`, found `=` ``, ``expected an expression, found `!` ``. The marker `#` and the attribute brackets keep the rules of records 0035 and 0036.
- **Not before the operator set exists** (0031 §20, task 2): until task 3 builds operator sets, every module's set is empty: every run in an expression is `E0024`, ``unknown operator `+` ``, and the "add a space" help never applies.

### 4. Keywords and how declarations are recognized

- **No new reserved word** (owner Q12, changing D7; owner K): **`operator`, `precedence`, `infix`, `prefix`, `postfix`, `left`, `right`, `above` and `below` are contextual keywords**. Each stays an ordinary identifier everywhere else: `function infix() ~> I32 { 0 }`, a parameter `left: I32` and a field `precedence: I32;` stay valid. This **changes decision 0031 §4** ("the keyword or keywords of the declaration are reserved", owner Q4 on #475), by the owner's later answer.
- **Why no word needs reserving** (owner K): every top-level item of a file starts today with a keyword (`function`, `unsafe`, `extern`, `class`, `comptime`, `init`, `import`, `export`), and an identifier at the start of a top-level item is always an error (``expected a declaration, found `infix` ``). A two-word shape that starts with an identifier can therefore be given a meaning there without changing any valid program, exactly as `project IDENT ;` was (decision 0025 §1). Inside the declarations, the words stand at positions where the grammar admits a fixed set of words only.
- **Recognition** (owner Q12): at the start of a top-level item, after an optional `export`:
  - the identifier `infix`, `prefix` or `postfix` **directly followed by the identifier `operator`** starts an **operator declaration**;
  - the identifier `precedence` **directly followed by an identifier** starts a **precedence-group declaration**.
  "Directly followed" means the next non-trivia token; comments may stand between them. Two-token lookahead suffices; the structural parser needs no backtracking. `infix` alone, `precedence;` or `precedence 1` remain stray tokens (`E0021`), now with the help ``an operator declaration starts with `infix operator` or `prefix operator`; a precedence group with `precedence <Name>` `` when the stray token is one of these words.
- **Inside a declaration** (owner D7): `left` and `right` are keywords only in the associativity slot after the group's `,`; `above` and `below` only after the group's name or after a complete group list of a precedence declaration. Elsewhere in a declaration they are identifiers, so `precedence Left above Right;` declares `Left` above a group `Right`.
- **Synchronization without reserved words** (proposed): the structural parser's recovery (skipping stray tokens, header recovery, member recovery in classes) also stops where one of the two shapes above begins, as it stops at `function` today. The shapes are synchronization points at the top level and in class bodies (where they are reported, [§5](#5-operator-declarations)); in bodies and token groups, which are token groups of the expression stage, they are not recognized. A shape inside an erroneous header (`function f(x: I32 precedence Low) ~> I32`) therefore ends the function early, as `class` does there today. The `project IDENT ;` shape keeps its rule (it is not a synchronization point).
- **CST tokens** (proposed): the contextual words stay `Ident` tokens; the node that contains them (`OperatorDecl`, `PrecedenceDecl`) marks their role, as for `project`. No `SyntaxKind` for them is added.
- **Postfix** (owner D7; 0031 §3): `postfix operator …` is recognized and parsed like an infix declaration and reported as `E0023`, ``postfix operators are not supported yet``, labeled on `postfix`. It declares nothing.

### 5. Operator declarations

- **Spelling** (owner Q7):

  ```text
  [export] infix operator <symbol> (<group>[, left|right]) = <transformer>;
  [export] prefix operator <symbol> (<group>) = <transformer>;
  ```

  For example `export infix operator ~~ (Chaining, right) = chain;` and `export prefix operator - (Negation) = negate;`. The parentheses hold the **precedence group** ([§6](#6-precedence-group-declarations)) and, for infix operators, the **associativity** ([§8](#8-associativity)); omitted, the operator is **non-associative**. The right-hand side names the **transformer**, the compile-time function that gives the operator its meaning (0031 §9).
- **The `=`** (owner Q7) is matched by its text ([§2](#2-runs-where-the-grammar-expects-text)), so it must not touch another run character: a run character written next to it joins it into a longer run (`~~=` is one run, and `(Chaining)=-f` gives ``expected `=`, found `=-` ``). The formatter always writes one space on each side of it ([§17](#17-formatting)).
- **The symbol** (owner D8, Q2): the symbol is **exactly one run** of [§1](#1-symbol-characters-and-runs), and not one of the **reserved runs** **`=`, `:` and `=>`** (`=>` is planned for lambdas and `match` arms, design record §8, §9.1). Further runs are reserved by the milestone that needs them; compound assignment (`+=`) stays free until assignment exists (owner Q2). The parser takes as the symbol the token after `operator` **together with every token adjacent to it** (without trivia between) that is a `Punct` or a fixed symbol token (`::`, `~>`); if that is not exactly one allowed run, it is the new code **`E0076`** (an invalid operator symbol), labeled on the whole sequence, with a note on the reason:
  - `` `=`, `:` and `=>` are reserved for built-in syntax `` for a reserved run;
  - `` `!` is reserved for built-in syntax and cannot be part of an operator `` for a reserved character;
  - `` `~>` is a built-in token and cannot be part of an operator `` for `infix operator ~~> …` (lexed `~` `~>`) or `infix operator :: …`;
  - and always the note ``an operator symbol is one run of the characters `+ - * / % < > = & | ^ ~ :` ``.
  An identifier as the symbol (`infix operator and (Logic, left) = f;`) is `E0023`, ``word operators are not supported yet`` (0031 §14, §17). Anything else where the symbol is expected (`infix operator (Additive) = f;`, `infix operator ;`) is `E0021`, ``expected an operator symbol, found `(` ``.
- **The group and the transformer** (owner D10, proposed for the transformer): each is a **name or a path** (`Additive`, `core::Additive`, `join`, `digits::join`). How group names are found is record 0033's (the operator-set rule); how the transformer is found, which functions qualify and whether it must be exported is record 0034's (0031 §19, item 3). The parser only requires the shape.
- **Associativity on a prefix operator** (proposed): `prefix operator - (Negation, left) = negate;` is `E0021`, ``expected `)`, found `,` ``, with the help ``prefix operators have no associativity``.
- **Malformed declarations** (proposed; 0031 §17's row "a malformed operator or precedence declaration"): a missing or unexpected part is `E0021` with the expected-token messages of the structural parser (``expected `(`, found `=` ``, ``expected `left` or `right`, found `up` ``, ``expected `;`, found `function` ``); only the first problem of a declaration is reported, as for function headers (decision 0005 §10), and recovery resumes at the `;` or the next synchronization point. No new code is needed beyond `E0076`.
- **Position** (owner D6): at the **top level among the declarations**, that is after the imports and `init` (an import after it is `E0021`, decision 0025 §6), with `export` first. **Not in a class, an anonymous class or a block**: in a class body the shape is recognized and reported as `E0021`, ``operator declarations are only allowed at the top level of a file`` (``precedence declarations …`` for groups), labeled on the first word, and the member is skipped to its `;`. In a body or a compile-time block the words are expressions, and the second word is the unexpected token (``expected `;` or `}`, found `operator` ``) with the same help. In generated code (injected tokens, transformer output) they are rejected with record 0034's code (0031 §10).
- **Duplicates** (owner D9): **one declaration per symbol and fixity per module**. A second one is `E0004` (a name defined more than once), extended: ``the infix operator `<>` is declared more than once in this module``, primary label "declared again here" on the second symbol, secondary label "first declared here". An infix and a prefix declaration of one symbol **coexist** (`-`). A postfix declaration (`E0023`) and a declaration with `E0076` do not count.
- **Export** (0031 §4): `export` makes the operator importable (record 0033). In single-file mode `export` has no effect, as for other declarations (decision 0024 §3).

### 6. Precedence-group declarations

- **Spelling** (owner Q8): **one line**:

  ```text
  [export] precedence <Name> [above <groups>] [below <groups>];
  ```

  with comma-separated lists, `above` before `below`, for example `export precedence Joining above Additive below Multiplicative;` and `precedence Mixing;`. The declaration holds only relations; associativity belongs to the operators (owner Q3, Q8).
- **Lists** (proposed; decision 0005 §8): a group list follows the trailing-comma rule of built-in lists: `above A, B,` is valid, `above ,` and `above A,, B` are `E0021`. An empty list (`above;`) is `E0021`, ``expected a precedence group, found `;` ``. `below … above …` is `E0021`, ``expected `;`, found `above` ``, with the help ``write `above` before `below` ``.
- **Names** (owner D9): a group's name is an identifier that **starts with an uppercase letter**; `precedence additive;` is `E0055` (a name that violates the naming convention), extended: ``precedence group `additive` must start with an uppercase letter``, with the help ``rename it to `Additive` ``.
- **Namespace** (owner D9): groups **share the module's namespace of declarations**: a class `Additive` beside a group `Additive`, or two groups `Additive`, is `E0004`, extended: ``the name `Additive` is defined more than once``, with the labels "declared again here" and "first declared here". A group is a declaration, exported and imported like one (0031 §5; record 0033).
- **References** (owner D10): the groups after `above` and `below` are **names or paths**, found by record 0033's rule (the module's own groups, its imports, the prelude, `core::Additive`). A reference that names nothing, or names something that is not a group, is the new code **`E0077`** (an unknown precedence group), labeled on the reference: ``unknown precedence group `Additiv` ``, or ``` `Point` is not a precedence group ```, with the declaration as a secondary label in the second case. The same code applies to the group of an operator declaration ([§5](#5-operator-declarations)).
- **No relation required** (owner D10): a group may have no relation at all (`precedence Mixing;`); its operators can then only be combined with other operators through parentheses ([§7](#7-the-group-relation)).
- **Redundant relations** (proposed): a relation that is also implied (a group named twice, or `above Additive, Pipeline` where `Additive` is above `Pipeline`) is no error; it adds nothing.

### 7. The group relation

- **Definition** (owner Q5): `precedence A above B` declares that **A binds tighter than B** (`A > B`); `precedence A below C` declares `C > A`. Relations are declared **only in a group's own declaration**, naming existing groups. The relation between two groups is the **transitive closure** of all these edges.
- **Over the whole program** (owner Q5: "the transitive closure over all group declarations"): the closure is taken over **every precedence declaration of the program**, that is of every module of the project and of `core`, exported or not, and it is **identical in every module, the formatter and the language server**. Two groups can become related through a third group's declaration that neither of them names (`precedence M above A below B;` in a module that the user of `A` and `B` never imports relates `B > A`). Record 0033's syntactic reading of declarations must therefore read the precedence declarations of all modules (a structural parse), not only those of imported modules ([§20](#20-open-points-for-the-owner), point 4).
- **Comparing two groups**: for groups G and H exactly one holds: `G = H` (the same group), `G > H`, `G < H`, or **unrelated**.
- **Cycles** (owner D11): an edge that would make the relation cyclic, including `precedence A above A;` and `precedence A above B below B;`, is the new code **`E0078`** (a cycle among precedence groups). The edges are added in a fixed order: by the module-path order of the declaring module (decision 0025 §13), then by source position of the group reference; the **first edge that closes a cycle** carries the primary label, ``the precedence of `A` depends on itself``, "closes the cycle here", every other edge of the cycle gets a secondary label, and the note names the cycle: ``cycle: A above B above C above A``. The cycle is **reported once**; the edge that closed it is dropped, so the relation stays acyclic and analysis continues. Further cycles are reported by the same rule.
- **Stage** (proposed): `E0004` for operators and groups, `E0077` and `E0078` are reported where the operator sets are built (stage 2 of architecture §8, record 0033), by `backseat check` and the language server's semantic diagnostics. `backseat fmt` reports only lexical and syntax diagnostics (decision 0008 §7) and uses the same relation without dropped edges.
- **A declaration with errors** (proposed): an operator whose group is unknown (`E0077`) stays active with an **error group** unrelated to every group. Where the parser would need its relation to another operator, it stops parsing the body there silently, and the error node counts as the body's first problem, as for the characters that the lexer reported (decision 0005 §10). The formatter keeps such a body as written ([§17](#17-formatting)).

### 8. Associativity

- **Per operator** (owner Q3, as Haskell's `infixl`/`infixr`): each infix operator declares **`left`**, **`right`** or neither. `a - b - c` with `-` left-associative is `(a - b) - c`; `a ~~ b ~~ c` with `~~` right-associative is `a ~~ (b ~~ c)`.
- **Non-associative** (owner Q3): an operator without associativity cannot be chained with an operator of its own group without parentheses: `a == b == c` is `E0079`; `(a == b) == c` and `a == (b == c)` are valid. Chaining it with an operator of a related group is unaffected: `a == b + c` is fine if the groups are related.
- **Different associativities in one group** (owner Q3): two operators of one group with different associativity, or one of them non-associative, **cannot be chained without parentheses**: with `<+` left and `+>` right in one group, `a <+ b +> c` is `E0079`.
- **The code** (proposed): **`E0079`** (operators that need parentheses), ``the operators `<+` and `+>` cannot be combined without parentheses``, primary label on the second operator, secondary label on the first, with a note on the reason (``both are in group `Shift`, and `<+` is left-associative while `+>` is right-associative``, `` `==` is non-associative ``) and the help ``add parentheses around the operation that comes first``. One code for every case of [§7](#7-the-group-relation)–[§9](#9-prefix-operators) whose fix is parentheses.

### 9. Prefix operators

- **A group for every prefix operator** (owner Q4): a prefix operator belongs to a precedence group like an infix operator; `core` declares a group for its prefix `-` (record 0033). This is **not** decision 0031 §5's proposal that a prefix operator binds more tightly than every infix operator.
- **The operand extends over higher groups** (owner Q4): the operand of a prefix operator **extends over infix operators of higher groups** and **ends before infix operators of lower groups**: with `Negation` below a library group `Power` and `Negation` above `Multiplicative`, `-x ** 2` is `-(x ** 2)` (math-style), and `-a * b` is `(-a) * b`.
- **Unrelated groups** (owner Q4): a prefix operator followed, after its operand, by an infix operator of an **unrelated group** cannot be combined without parentheses: `-a <> b` with `Joining` unrelated to `Negation` is `E0079`, with the note ``` `-` is in group `Negation` and `<>` in group `Joining`, which have no declared relation ```.
- **The same group** (proposed; [§20](#20-open-points-for-the-owner), point 1): a prefix operator followed by an infix operator of **its own group** is `E0079` as well, with the note ``` `-` and `+` are in the same group `Additive`; a prefix operator has no associativity ```. `core` gives its prefix `-` a group of its own, so this arises only for library groups.
- **As an operand** (proposed; [§20](#20-open-points-for-the-owner), point 2): a prefix operator that stands **as the right operand** of an infix operator needs **no relation** to it, since there is only one reading: `a <> -b` is `a <> (-b)` and `2 ** -1` is `2 ** (-1)` whatever the groups. Its operand still extends over operators of higher groups than its own: `a * -b ** 2` is `a * (-(b ** 2))`, and if a library placed its prefix operator `~` below `Multiplicative`, `a * ~b * c` would be `a * (~(b * c))`.
- **Nested prefix operators** need no relation either: `- -x` and `-~x` apply from the inside out; an infix operator after the operand is compared with the innermost one first ([§14](#14-parsing-recovery-and-depth)).
- **Not `comptime`** (owner Q6): the operand of a prefix operator is never a `comptime` expression ([§10](#10-comptime-and-operators)).

### 10. `comptime` and operators

- **Strictest rule** (owner Q6): `comptime` may stand **only at the start of an expression** (a tail expression, an expression statement, the initializer of a `comptime let`, a splice), **at the start of a call argument**, or **directly inside parentheses**. It is never the operand of an infix or a prefix operator: `x * comptime y` and `-comptime f()` are `E0021` (an unexpected token), ``expected an expression, found `comptime` ``, labeled on `comptime`, with the help ``put the `comptime` expression in parentheses: `(comptime …)` `` (owner D15). Write `x * (comptime y)` and `-(comptime f())`. This is **not** decision 0031 §3's proposal ("a prefix operator's operand may be a `comptime` expression").
- **Lowest precedence** (decision 0009 §4, unchanged): where it may stand, `comptime` takes the whole expression to its right: `comptime a + b` evaluates `a + b`, `f(comptime a + b, c)` evaluates `a + b`. A library operator therefore never takes a `comptime` expression apart.
- **Parentheses** (owner D12): `(comptime f)(x)` applies `comptime` to the callee alone (decision 0009 §4 can now be written); `(comptime a) + b` evaluates only `a`.
- **Nested `comptime`** keeps `E0037` (a `comptime` inside a compile-time context, decision 0009 §5).

### 11. Grouping parentheses

- **CST** (owner D12): `( expression )` at the start of an operand is a **`ParenExpr`** node holding `(`, the expression and `)`. Parentheses are built-in syntax, not an operator-set entry (0031 §3).
- **AST** (owner D12): the AST keeps a **group node** (`Expr::Group { inner }`, name illustrative) for the written structure: spans, dumps and the later edit API. Semantic analysis treats it **as its contents**: its type, value and checks are those of `inner`, and a diagnostic about the value labels the contents, not the parentheses.
- **`(f)(x)`** (owner D12): a call whose callee is a group calls the contents: `(f)(x)` calls `f`, as the pipeline needs (0031 §12). Sema looks through any number of groups (`((f))(x)`).
- **A path after parentheses** (proposed): `(Point)::seen()` is `E0021`, ``unexpected `::` ``, with the help of decision 0020 §8 (``the left side of `::` is a type name or a call that returns a type``); the group joins that rule's list of left sides. It can be allowed later.
- **`()`** (owner D12): `E0021`, ``expected an expression, found `)` ``, with the help ``the unit value is `unit` ``.
- **`(a, b)`** (owner D12): `E0023`, ``tuples are not supported yet``, labeled on the first `,`.
- **Unclosed** (proposed): a `(` without its `)` before the end of the body is `E0021`, ``expected `)`, found `}` `` (decision 0005 §10's message form).
- **`E0023` ends** (owner D12): ``parenthesized expressions are not supported yet`` is removed.

### 12. The operator-application node

- **CST** (owner D13): an infix application is an **`InfixExpr`** node (left operand, operator token, right operand), a prefix application a **`PrefixExpr`** node (operator token, operand). The CST is lossless, so the operator token keeps its text and span.
- **AST** (owner D13): one variant **`Expr::Operator { symbol, fixity, operands }`**: the symbol's text, `Infix` or `Prefix`, and the operands in source order. It is **unresolved**: which declaration it uses and its expansion are records 0033 and 0034's. Its span is from the first token of the first operand to the last token of the last operand.
- **Dumps** (owner D13): `dump ast` prints symbol and fixity, `dump cst` the node kinds ([§18](#18-editor-and-dumps)).

### 13. The operator environment

- **Contents** (owner D14): `OperatorEnvironment` holds
  - **infix entries** and **prefix entries**, keyed by symbol (the run's text) and fixity; each with its **group** and, for an infix entry, its **associativity** (`Left`, `Right` or `None`);
  - the **groups** with the **precomputed relation** of [§7](#7-the-group-relation), so the parser compares two groups in constant time.
  Groups are identified by a typed ID; the environment keeps each group's printable name (`core::Additive`) for diagnostics.
- **Calls and paths leave the environment** (owner D14; 0031 §3): `Operator::CALL`, `Operator::PATH`, `OperatorForm` and the numeric `Precedence` are removed; calls and paths are parsed as built-in postfix forms with the highest precedence, as today. The messages ``unsupported operator `(` `` and ``unsupported operator `::` `` disappear. The doc comments of `operator.rs` that expect the call from a library are corrected (0031 Consequences).
- **Built by stage 2** (0031 §8): the environment of a module is built from its operator set (record 0033) without executing code, and the expression parser receives it as data, as today. An environment can be built in tests directly from entries.
- **The empty environment** has no operators; [§3](#3-runs-that-are-no-active-operator) then reports every run.

### 14. Parsing, recovery and depth

**Expression grammar** (built-in forms and the environment): an operand is a prefix operator followed by an operand, or a primary with its call and path suffixes; operands are joined by infix operators; `comptime` only where [§10](#10-comptime-and-operators) allows it. **Operands** (owner D15): every expression form of today except a `comptime` expression: literals, names, calls, paths, token-sequence literals, `unit`, unsafe blocks, anonymous classes and parenthesized expressions.

**Algorithm** (proposed; the existing non-recursive Pratt parser with frames). The parser keeps a stack of **open frames**: an infix frame for an infix operator whose right operand is being parsed, a prefix frame for a prefix operator whose operand is being parsed, and the frames that today's parser has (`comptime`, call arguments, parentheses, splices). When an infix operator `O` follows a complete operand, it is compared with the innermost open frame:

1. **No operator frame** (the start of an expression, an argument, the contents of parentheses, or a `comptime` frame, which is lowest): **shift**: `O` takes the operand as its left operand and opens an infix frame.
2. **Infix frame `C`**: if `group(O) > group(C)`, shift (`O` binds into `C`'s right operand). If `group(O) < group(C)`, **reduce**: close `C` with the operand as its right operand and compare `O` with the next frame. If the groups are equal: both `left`, reduce; both `right`, shift; otherwise (`None` or different associativities) `E0079` ([§8](#8-associativity)). If unrelated, `E0079`.
3. **Prefix frame `P`**: if `group(O) > group(P)`, shift (the prefix operand extends); if `group(O) < group(P)`, reduce (close `P`) and compare with the next frame; equal or unrelated, `E0079` ([§9](#9-prefix-operators)).

A prefix operator at the start of an operand always opens a prefix frame, whatever the frame around it ([§9](#9-prefix-operators)). At the end of the expression (`,`, `)`, `;`, `}`, the end of a splice) every operator frame is reduced. `E0079` is reported on `O`, with a secondary label on the operator of the frame it was compared with.

Because every reduction compares the two operators whose order decides the tree, the parse is unambiguous exactly when every such pair is related; operators that never meet need no relation: with `Additive` below both `%%` and `*`, and `%%` unrelated to `*`, `a %% b + c * d` is `(a %% b) + (c * d)`.

**Recovery** (owner D16; decision 0005 §10): **only the first problem of a body is reported**. A missing right operand is `E0021`, ``expected an expression, found `}` `` (labeled on the `}`, or on the `,` or `)` that follows in an argument list); an infix operator at an expression start is `E0024` ([§3](#3-runs-that-are-no-active-operator)); after an `E0079` the rest of the body is skipped. Inside an argument list or parentheses, an erroneous argument is skipped up to the next `,` or `)` as today.

**Depth** (owner D17; decision 0005 §10): an **operator application is one level higher than its highest operand**, and a **parenthesized expression one level higher than its contents**. The limit of 256 levels stays, so a chain of about 255 left-associative operators (or 255 nested parentheses) reaches it. The operator or `(` at which the tree would exceed it is `E0025` (an expression nested too deeply), labeled on that token, and the rest of the body is skipped. Accepted, as for calls (owner D17). The help of `E0025` becomes ``the syntax tree of an expression can be at most 256 levels deep; each call, each operator, each pair of parentheses and each `comptime` adds a level, and each argument list another``.

### 15. Type positions

- **Not at the top** (owner Q9): an infix operator, a prefix operator or a `(` **at the top of a type position** (a return type, a parameter type, a field type) is `E0023`: ``operators in type positions are not supported yet`` (labeled on the operator) and ``parenthesized types are not supported yet`` (labeled on the `(`). `function f() ~> I32 + 1 {`, `x: -I32` and `x: (I32);` are examples.
- **Inside call arguments of a type** (owner Q9): the arguments of a call in a type position are ordinary expressions: `x: Array(I32, 2 * 5);` parses its arguments with the module's operator set.
- **Unchanged** (owner Q9): the structural parser still decides where a type position ends (at `{`, `,`, `)`, `;`), as today; header and field parsing stay as they are.

### 16. Negative integers

- **No negative literals** (owner Q10): `-` is always the prefix operator. `-2147483648` is the prefix `-` applied to `2147483648`, which is `E0009` (an integer literal out of range for `I32`), labeled on `2147483648`.
- **The smallest `I32`** (owner Q10) is written `-2147483647 - 1`. This is documented in the language reference of `core` (record 0033) and in the help of `E0009` (proposed): when the out-of-range literal is the written operand of a prefix `-`, the help is ``the smallest `I32` is written `-2147483647 - 1` ``.
- **Splicing a negative value** (`E0057`) stays record 0035's question (0031 §19, item 4). *Decided 2026-12-29 by [decision 0035 §12](0035-hygiene-bound-names.md#12-splicing) (accepted 2026-12-29):* a prefix `-` and the digits inside an invisible group, with task 7.

### 17. Formatting

These rules amend decision 0008 (owner D18, D19, Q11). Whitespace is regenerated, and tokens are never changed or reordered (decision 0008 formatting model). The formatter parses each body with the module's operator set (0031 §8; record 0033 decides how it is obtained and the fallback); a body with an `E0024` (an inactive operator) or `E0079` (operators that need parentheses), or with a silent stop of [§7](#7-the-group-relation), is erroneous and kept as written (decision 0008 §7).

**Operators** (owner D18):

- **Infix:** one space on both sides: `a + b * c`, `x |> f`.
- **Prefix:** attached to its operand: `-x`, `-f(1)`, `-(a + b)`, **except** that one space is kept when the operand starts with a run, so that the two runs stay two tokens: `- -x`, `- ~x` (`--x` would be one token). This applies to every pair of adjacent runs, so the formatter never writes two runs next to each other (decision 0008: "each layout separator … keeps them two tokens"); since `/` and `*` are run characters, it also never writes `/` before `*` or `/` (no comment can appear).
- **Parentheses:** no space inside: `(a + b)`; **never inserted or removed**; idempotent.
- **Comments** (owner D18; decision 0008 §5): positions inside an operator application and inside parentheses are **continuation positions**: a block comment stays inline with one space on each side (`a + /* c */ b`, `- /* c */ x`); a comment that forces a line break puts the rest on a continuation line one level deeper. The exception is the top level of a broken chain, below.

**Long operator chains** (owner Q11): when a line exceeds the width (100 columns, decision 0008 §6), the formatter **breaks before the operators of the loosest group of the outermost chain, one operator per line, the continuation one level deeper** (rustfmt style):

```text
    comptime let total = first_contribution_value * weight_of_the_first
        + second_contribution_value * weight_of_the_second
        + third_contribution_value;
```

The details (proposed, working out Q11):

- **The outermost chain** of an expression is the tree of operator applications at its top: below a `comptime`, through prefix operators, and not inside parentheses, call arguments, literals or blocks. Each call argument, each statement initializer, each expression statement and each tail expression is an expression of its own with its own outermost chain.
- **Its loosest operators** are the operators of the root application's group on the chain's **spine**: the root and, for a left-associative group, its left operands of the same group (`a + b - c + d` breaks before `+`, `-`, `+`), for a right-associative group its right operands. By [§8](#8-associativity), the spine has one associativity; a non-associative root has a single operator.
- **Choice of layout** (outermost first, extending decision 0008 §6): the constructs that can break are argument lists and outermost chains; they are chosen from the outermost inwards. An outermost chain is **flat** when no comment at its top level forces a line break and its flat text, together with the text before it on its line and the token that must follow it (`,`, `)`, `;`), ends at or before column 100. As for literals (decision 0008 §6), the text is measured **up to the first line break that the output must contain** (a call split by an author's trailing comma or a forcing comment, a literal with formatted contents, an unsafe block, an anonymous class, a multi-line block comment). Otherwise the chain is **broken**.
- **The broken layout:** the first operand stays on the line where the expression starts; each loosest operator starts a new line, followed by one space and its operand; these lines are **one level deeper than the line on which the expression starts** (a tail expression at body level 1 gives operator lines at level 2; a split argument at level 2 gives level 3). Whatever must follow the expression (`;`, `,`, `)`) follows the last operand directly.
- **Inside a broken chain:** each operand is laid out by the same rules on its line: a call in it is split if the line still does not fit (its `)` at the operator line's level); a chain of a tighter group inside an operand, and the contents of parentheses, are **never broken at operators** (Q11 names only the outermost chain); a line that still does not fit is accepted (decision 0008 §6).
- **Comments at the top level of the chain** (proposed; [§20](#20-open-points-for-the-owner), point 3): a comment there that forces a line break (a line comment, an own-line comment, a multi-line block comment) forces the broken layout, as it forces the split layout of a call (decision 0008 §6, rule 2). In the broken layout, a trailing comment after an operand stays at the end of that operand's line (`a // why` then `+ b`); an own-line comment before an operator stands on its own line at the operator lines' level; a comment between an operator and its operand stays after the operator (`+ /* c */ b`), and a line comment there puts the operand on a continuation line one level deeper than the operator line; an inline comment between an operand and the next operator moves with the operator to the start of its line (decision 0008 §5, inline comments at layout line breaks). Blank lines next to comments inside a chain are removed (continuation positions, decision 0008 §3).
- **Guarantees** (decision 0008 §9): the choice depends only on the tokens, the comments and their line-break classification, and the width of the flat text, all of which formatting preserves, so formatting stays idempotent; the token sequence is unchanged (no token is added for chains).

**Declarations** (owner D19):

- Each declaration on **one line** as written in [§5](#5-operator-declarations) and [§6](#6-precedence-group-declarations): `export infix operator <> (Joining, left) = join;`, `prefix operator - (Negation) = negate;`, `export precedence Joining above Additive below Multiplicative;`. One space between the words, before `(` and on both sides of `=`; none inside the parentheses; a comma followed by one space in the parentheses and the group lists; `;` directly after the last token. An author's trailing comma in a group list is kept (the formatter never removes a token).
- **Never split by the width**, like a function header without a parameter list (decision 0008 §4); a long line is accepted. Comments inside a declaration are continuation positions, as in a header.
- **Blank lines** (owner D19; decision 0008 §3, decision 0017 §9): **exactly one blank line between declarations**, also between consecutive operator or group declarations. Leading comments and erroneous declarations follow decision 0008 §7 as for functions.

**Literal contents** (proposed; [§20](#20-open-points-for-the-owner), point 7): when the formatter parses the contents of a token-sequence literal (decision 0008 §4), it uses the operator set of the module in which the literal is written; the rule "formatted only if they parse without any diagnostic" is unchanged, so `` `{ $(lhs) * 2 }` `` (a fragment) stays as written.

### 18. Editor and dumps

- **TextMate grammar** (owner D20; task 10): runs as `keyword.operator.backseat`, matching the lexer (a run never contains `//`, `/*`, `~>` or `::`, so `~~>` is highlighted as `~` and `~>`); the contextual words **only inside the two declaration shapes** of [§4](#4-keywords-and-how-declarations-are-recognized) (`infix`, `prefix`, `postfix`, `operator`, `precedence` at the start of a top-level line, optionally after `export`; `left`, `right` in the parentheses; `above`, `below` in a precedence declaration) as `keyword.other.backseat` (following the grammar's existing scope for keywords); the group name of a declaration as a type name.
- **Document symbols** (owner D20; proposed kinds): an operator declaration as **`infix <>`** or **`prefix -`** with the kind `Operator`; a group by its name with the kind `Operator` and the detail "precedence group" (LSP has no kind for groups).
- **Dumps** (owner D2, D13; proposed layout):
  - `dump tokens`: `Punct@3..5 "<>"`.
  - `dump cst`: the nodes `OperatorDecl`, `PrecedenceDecl`, `ParenExpr`, `InfixExpr`, `PrefixExpr`.
  - `dump ast`, in the style of today's dumps:

    ```text
      operator: op0 export infix "<>" @ 52..92
        group: path "Joining" @ 75..82
        associativity: left
        transformer: path "join" @ 88..92
      precedence: group0 export "Joining" @ 0..62
        above: path "Additive" @ 34..42
        below: path "Multiplicative" @ 49..63
    …
          tail: expr5 operator infix "+" @ 66..80
            operand: expr2 group @ 66..73
              inner: expr1 operator infix "*" @ 67..72
                …
            operand: expr4 operator prefix "-" @ 76..80
              operand: expr3 int 10 @ 77..79
    ```

- **Hover, go-to-definition and semantic diagnostics on operator uses** are record 0034's (0031 §19, item 3).

### 19. Amendments

Each amended document gets a dated note (2026-12-29, by this record, *proposed*) that links the section of this record:

- **[Decision 0005](0005-milestone-1-grammar.md)** §4: no keyword is reserved by Milestone 4's declarations; the words are contextual ([§4](#4-keywords-and-how-declarations-are-recognized)). §7: the run characters, the reserved characters, fixed tokens inside runs ([§1](#1-symbol-characters-and-runs)). §8: the expression grammar with operators and parentheses ([Grammar](#grammar)). §10: the environment's entries and groups, calls and paths built in ([§13](#13-the-operator-environment)); operators and parentheses count toward the nesting limit ([§14](#14-parsing-recovery-and-depth)).
- **[Decision 0008](0008-formatting-rules.md):** operators, parentheses, declarations, long chains and literal contents ([§17](#17-formatting)).
- **[Decision 0009](0009-compile-time-expressions.md)** §2: `=` is matched as a run of one character; a longer run is `E0021` with "add a space" ([§2](#2-runs-where-the-grammar-expects-text)). §4: `comptime` stands only at the start of an expression or an argument, or directly inside parentheses; it is never an operator's operand ([§10](#10-comptime-and-operators)).
- **[Decision 0017](0017-first-output-slice.md)** §2: the `:` of a parameter is a run of one character; `x:-1` is `E0021` with "add a space" ([§2](#2-runs-where-the-grammar-expects-text)).
- **[Decision 0031](0031-milestone-4-plan.md)** §2: the run set is that of owner Q1, narrower than proposed there ([§1](#1-symbol-characters-and-runs)). §3: the operand of a prefix operator is never a `comptime` expression (owner Q6, [§10](#10-comptime-and-operators)). §4: the spellings are fixed, the keywords are contextual (owner Q12), the reserved runs are `=`, `:` and `=>`, and the transformer is a name or a path whose rules are record 0034's ([§4](#4-keywords-and-how-declarations-are-recognized), [§5](#5-operator-declarations)). §5: the spelling of group declarations is fixed; a prefix operator's operand extends over higher groups instead of binding tighter than every infix operator (owner Q4, [§9](#9-prefix-operators)). §17: the codes `E0076`–`E0079` and the extended meanings of [§21](#21-diagnostics). Grammar: replaced by this record's for these parts. Context: Milestone 4 reserves no new keyword.
- **[Language design record](../language/language-design-decisions.md)** §25.1 item 4: the operator declaration syntax and the tokenization of user-defined symbols are decided.
- **[Architecture](../architecture/architecture.md)** §8: the `OperatorEnvironment` holds infix and prefix entries with groups and a relation instead of forms with numeric precedence; calls and paths are built in.
- **Development §6.1** lists the new codes and the changed descriptions when the implementing tasks add them, as for earlier records.

### 20. Open points for the owner

The answers cover the questions; these points are cases that no answer names, or readings of an answer that the owner should confirm. The record proposes a resolution for each and is written with it.

**Resolved 2026-12-29:** the owner accepted all eight proposed resolutions (#477, "Owner decisions, round 4"); point 5 is settled by record 0033's operator-import spelling `import path::operator <symbol>;` (#478 Q10).

1. **A prefix operator and an infix operator of the same group** (Q4 names related and unrelated groups only). Proposed: `E0079`, parentheses needed ([§9](#9-prefix-operators)). Alternative: the prefix operator acts like a left-associative operator of the group (`-a + b` = `(-a) + b`, as in Haskell).
2. **A prefix operator as the right operand of an infix operator** (Q4: "cannot be combined without parentheses"). Proposed: no relation is needed there, since there is only one reading (`a <> -b`, `2 ** -1`); the relation is checked where the parse depends on it ([§9](#9-prefix-operators)). Alternative: require a relation there too, so `a <> -b` needs `a <> (-b)` when the groups are unrelated.
3. **Comments and parentheses in broken chains** (Q11). Proposed: a comment that forces a line break at the top level of the outermost chain forces the broken layout; blank lines inside a chain are removed; chains inside parentheses and in operands of tighter groups are never broken ([§17](#17-formatting)). Alternative: break only for the width, and let comments make continuation lines as D18 says for other positions.
4. **The relation over the whole program** (Q5 "over all group declarations" with Q8 "read imports syntactically"). Proposed: every precedence declaration of the program counts, so record 0033's syntactic reading covers the precedence declarations of all modules, not only of imported ones ([§7](#7-the-group-relation)). Alternative: only the groups reachable from a module's operators count, which would make the relation differ between modules (against Q5).
5. **`import core::*;`** (D4 keeps `*` after `::` in an import as the glob, `E0023`) against an operator import of `*` (0031 §7, provisional spelling `import digits::<>;`). Proposed: record 0033 chooses an operator-import spelling that cannot be read as a glob; this record keeps D4.
6. **Operators whose declaration has errors** ([§7](#7-the-group-relation)). Proposed: such an operator stays active with an error group, and a body that needs its relation stops silently (no cascade). Alternative: leave it out of the operator set, so its uses add `E0024` (an inactive operator).
7. **Literal contents in the formatter** ([§17](#17-formatting)). Proposed: parsed with the operator set of the module where the literal is written. Alternative: with `core`'s prelude only.
8. **Reserved runs and characters in expressions** ([§3](#3-runs-that-are-no-active-operator)). Proposed: `E0021` (an unexpected token), not `E0024` (an inactive operator), since no import can activate them.

### 21. Diagnostics

**Codes fixed here:** the new codes **`E0076`–`E0079`** (after `E0075`, the highest code on `main`; record 0033 continues at `E0080`) and the extended meanings below. Message texts are initial wordings; the code, the stage and the primary label are what this record decides.

| Code | Stage | Problem | Message | Primary label | Secondary label, note, help | Example |
| --- | --- | --- | --- | --- | --- | --- |
| `E0076` | syntax | an operator declaration's symbol is not one allowed run (new) | ``invalid operator symbol `::` `` | the symbol (with adjacent symbol tokens) | note on the reason (reserved run, reserved character, built-in token) and ``an operator symbol is one run of the characters `+ - * / % < > = & \| ^ ~ :` `` | `infix operator => (A, left) = f;` |
| `E0077` | operator sets (stage 2) | a group reference names no group, or something that is not a group (new) | ``unknown precedence group `Additiv` ``; ``` `Point` is not a precedence group ``` | the reference | for a non-group, the declaration: "declared here"; the import help is record 0033's | `precedence A above Additiv;` |
| `E0078` | operator sets (stage 2) | a cycle among precedence groups (new) | ``the precedence of `A` depends on itself`` | the edge that closes the cycle: "closes the cycle here" | each other edge of the cycle; note ``cycle: A above B above A`` | `precedence A above B; precedence B above A;` |
| `E0079` | syntax, expression stage | operators that need parentheses: unrelated groups, a non-associative operator chained, one group with different associativities, a prefix operator followed by an operator of its own or an unrelated group (new) | ``the operators `+` and `%%` cannot be combined without parentheses`` | the later operator | the earlier operator; note on the reason (groups and their relation, associativity); help ``add parentheses around the operation that comes first`` | `1 + 2 %% 3` with `Mixing` unrelated |
| `E0004` | operator sets (stage 2) | a second operator of one symbol and fixity in a module; a group name defined twice or also used by another declaration (extended) | ``the infix operator `<>` is declared more than once in this module``; ``the name `Additive` is defined more than once`` | "declared again here" | "first declared here" | two `infix operator <>` |
| `E0009` | semantic, type checking | `-2147483648` (help added) | as today | the literal | help ``the smallest `I32` is written `-2147483647 - 1` `` when the literal is the written operand of a prefix `-` | `-2147483648` |
| `E0021` | syntax | a longer run where `=`, `:` or `*` is expected; `comptime` as an operator's operand; `()`; a missing operand or `)`; a reserved character or run in an expression; a malformed or misplaced operator or precedence declaration; associativity on a prefix operator; a path after parentheses (extended) | ``expected `=`, found `=-` ``; ``expected an expression, found `comptime` ``; ``expected an expression, found `)` ``; ``operator declarations are only allowed at the top level of a file``; ``expected an operator symbol, found `(` `` | the token | helps ``add a space: `= -` ``; ``put the `comptime` expression in parentheses: `(comptime …)` ``; ``the unit value is `unit` ``; ``prefix operators have no associativity``; ``write `above` before `below` ``; for stray contextual words, the shape of the declaration | `comptime let x =-1;` |
| `E0023` | syntax | postfix operator declarations, word operators as symbols, tuples, operators and parentheses at the top of a type position; no longer parenthesized expressions (extended) | ``postfix operators are not supported yet``; ``word operators are not supported yet``; ``tuples are not supported yet``; ``operators in type positions are not supported yet``; ``parenthesized types are not supported yet`` | `postfix`; the word; the first `,`; the operator; the `(` | — | `x: Array(I32, 2) + 1;` |
| `E0024` | syntax, expression stage | a run that is no active operator in its position: unknown, splittable ("add a space") or of the other fixity; no longer `(` and `::` (extended) | ``unknown operator `*-` ``; ``` `*` is not a prefix operator ``` | the run: "not an active operator here" | help ``add a space between the operators: `* -` `` when it splits; the import help is record 0033's | `x*-1` |
| `E0025` | syntax, expression stage | the nesting limit, now also through operators and parentheses (extended) | as today | the operator or `(` that exceeds the limit | help names operators and parentheses ([§14](#14-parsing-recovery-and-depth)) | 256 nested parentheses |
| `E0055` | semantic, name checks | a precedence group whose name does not start with an uppercase letter (extended) | ``precedence group `additive` must start with an uppercase letter`` | the name | help ``rename it to `Additive` `` | `precedence additive;` |

- **Operator, precedence and prelude declarations in generated code** are record 0034's code (0031 §10); the prelude directive and import conflicts are record 0033's.
- **Cascades** (proposed): an operator declaration with `E0076` or `E0023` declares nothing; a group with `E0077` in its own `above`/`below` list keeps its other edges; an operator with an unknown group follows [§7](#7-the-group-relation).

### Grammar

Changes to the grammar of decisions 0005, 0009, 0020, 0025, 0026 and 0031 (provisional there, decided here):

```ebnf
(* Tokens *)
RUN_CHAR        = "+" | "-" | "*" | "/" | "%" | "<" | ">" | "=" | "&" | "|" | "^" | "~" | ":" ;
RUN             = RUN_CHAR , { RUN_CHAR } ;      (* maximal; ends where "//", "/*", "~>" or "::" begins *)
RESERVED_CHAR   = "!" | "?" | "." | "@" | "#" | "$" | "\" | "'" | '"' | "`" | "[" | "]" ;  (* never combined *)
PUNCT           = RUN | RESERVED_CHAR ;          (* one token kind, Punct *)

(* Structural grammar: stage 1 *)
declaration     = [ "export" ] , ( function_decl | extern_decl | class_decl
                                 | operator_decl | precedence_decl )
                | comptime_block ;
operator_decl   = fixity , "operator" , RUN ,
                  "(" , qualified_name , [ "," , associativity ] , ")" ,
                  "=" , qualified_name , ";" ;
fixity          = "infix" | "prefix" ;           (* contextual; "postfix" parses and is E0023 *)
associativity   = "left" | "right" ;             (* contextual; infix only; omitted: non-associative *)
precedence_decl = "precedence" , IDENT ,
                  [ "above" , group_list ] , [ "below" , group_list ] , ";" ;
group_list      = qualified_name , { "," , qualified_name } , [ "," ] ;
qualified_name  = IDENT , { "::" , IDENT } ;

(* Expression grammar: stage 3, driven by the module's operator environment *)
expression      = "comptime" , expression | operator_expr ;
operator_expr   = operand , { INFIX_OP , operand } ;       (* grouped by §14, not by this rule *)
operand         = PREFIX_OP , operand | postfix_expr ;      (* never "comptime" (§10) *)
postfix_expr    = primary , { call_suffix | path_suffix } ; (* built in; no path after paren_expr *)
primary         = INT | IDENT | "unit" | token_sequence | class_expr | unsafe_block
                | paren_expr ;
paren_expr      = "(" , expression , ")" ;                  (* built in; "()" and "(a, b)" rejected *)
INFIX_OP        = ? a RUN that is an active infix operator of the module ? ;
PREFIX_OP       = ? a RUN that is an active prefix operator of the module ? ;
```

- **Keywords** (owner Q12, K): every quoted word of `operator_decl` and `precedence_decl` is contextual ([§4](#4-keywords-and-how-declarations-are-recognized)); `export` and `comptime` keep their reserved status.
- **Unsafe blocks** (amended 2026-12-30, owner, [#510](https://github.com/mgerhold/backseat/issues/510)): `unsafe_block` is a primary, so call and path suffixes may follow it as after the other primaries; this amends [decision 0017 §5](0017-first-output-slice.md#5-unsafe-blocks) ("Not a primary"). `unsafe { f }()` calls the block's value; a path after the block stays ``unexpected `::` `` (`E0021`), since its left side is no type name or call ([decision 0020 §8](0020-classes-and-type-values.md#8-paths)).
- **Grouping:** the EBNF shows which tokens form an expression; how operands group is the algorithm of [§14](#14-parsing-recovery-and-depth), since a partial order of groups cannot be written as grammar levels.
- **Type positions** (owner Q9): `type_expr` is unchanged; an operator or `(` at its top is `E0023`, while call arguments inside it are `expression`s.
- **Constraints the grammar admits and later checks reject:** reserved runs and invalid symbols (`E0076`), unknown groups (`E0077`), cycles (`E0078`), operators that need parentheses (`E0079`), duplicates (`E0004`), lowercase group names (`E0055`), declarations in generated code (record 0034).

### Examples

The examples use illustrative groups; `core`'s groups, their names and relations are record 0033's (0031 §5 proposes `Pipeline`, `Additive`, `Multiplicative` and a group for prefix `-`). Here `Pipeline < Additive < Multiplicative < Negation`, with `+` and `-` left-associative in `Additive`, `*` left-associative in `Multiplicative`, prefix `-` in `Negation` and `|>` left-associative in `Pipeline`.

#### Tokenization

| Text | Tokens |
| --- | --- |
| `a+=b` | `a`, `+=`, `b` |
| `x*-1` | `x`, `*-`, `1` (``unknown operator `*-` ``, help ``add a space between the operators: `* -` ``) |
| `x * -1` | `x`, `*`, `-`, `1` |
| `~~>` | `~`, `~>` |
| `a::-b` | `a`, `::`, `-`, `b` |
| `+//c` | `+`, line comment |
| `a!=b` | `a`, `!`, `=`, `b` (`!` is reserved, never combined) |
| `x..y` | `x`, `.`, `.`, `y` |

#### Declarations

```text
// src/digits.bs
export precedence Joining above Additive below Multiplicative;

export infix operator <> (Joining, left) = join;

precedence Chaining above Additive;

infix operator ~~ (Chaining, right) = chain;

function join(lhs: TokenSequence, rhs: TokenSequence) ~> TokenSequence {
    `{ #combine($(lhs), $(rhs)) }`
}
```

`<>` is active in `digits` itself and, by `import digits::<>;` (record 0033), in other modules; `~~` and `Chaining` are not exported.

#### Precedence, associativity and fixity

| Expression | Parse |
| --- | --- |
| `2 + 3 * 4 - -1 - 5` | `((2 + (3 * 4)) - (-1)) - 5`, value 10 (0031 §15) |
| `-a * b` | `(-a) * b` (`Negation` above `Multiplicative`) |
| `-x ** 2` with `precedence Power above Negation;` and `**` right | `-(x ** 2)` |
| `2 ** -1` | `2 ** (-1)` |
| `fields() <> sum() * (1 + 1) + -10 \|> double` | `((fields() <> (sum() * (1 + 1))) + (-10)) \|> double` (0031 §15) |
| `1 ~~ 2 ~~ 3` | `1 ~~ (2 ~~ 3)` |
| `a == b == c` (`==` non-associative) | `E0079` (operators that need parentheses) |
| `1 + 2 %% 3` with `precedence Mixing;` | `E0079`; `(1 + 2) %% 3` and `1 + (2 %% 3)` are valid |
| `-a %% b` | `E0079` (`Negation` and `Mixing` unrelated) |
| `a %% -b` | `a %% (-b)` ([§9](#9-prefix-operators)) |
| `x * comptime y` | `E0021` (an unexpected token), help ``put the `comptime` expression in parentheses`` |
| `comptime a + b` | `comptime (a + b)` |
| `(comptime f)(x)` | `comptime` applies to `f` alone |
| `-2147483648` | `E0009` (an integer literal out of range) on `2147483648` |

#### A cycle

```text
// src/a.bs
export precedence A above b::B;

// src/b.bs
import a::A;

export precedence B above A;
```

The edges are added in module-path order: `A > B` (from `a`), then `B > A` (from `b`), which closes the cycle: `E0078` (a cycle among precedence groups) on `A` in `b.bs`, "closes the cycle here", with a secondary label on `b::B` in `a.bs` and the note ``cycle: B above A above B``. The edge `B > A` is dropped.

#### Formatting

```text
function main() ~> I32 { 1+2*( 3-4 ) }
```

formats to

```text
function main() ~> I32 {
    1 + 2 * (3 - 4)
}
```

and stays unchanged when formatted again (0031 §15, C15). `- -x` keeps its space; `-(a+b)` becomes `-(a + b)`. A chain whose line is too long:

```text
function total() ~> I32 {
    first_contribution_value * weight_of_the_first_contribution
        + second_contribution_value * weight_of_the_second_contribution
        - correction(third_contribution_value, fourth_contribution_value)
}
```

The tail expression's chain breaks before `+` and `-`, the operators of its loosest group (`Additive`); the `*` chains of `Multiplicative` inside the operands are not broken. With a line comment:

```text
    base // the starting value
        + offset
```

the comment forces the broken layout and stays after its operand.

## Alternatives

The owner chose among options on #477; the alternatives below are those not chosen, followed by those of the proposed details.

- **Run characters** (owner Q1): **every ASCII symbol character except delimiters** (0031 §2's proposal) would give `!=`, `??` and `..` now, but would preempt `@`/`!` for references, `?`, `.` and the brackets; the set can still grow later without breaking programs.
- **Reserved runs** (owner Q2): **reserving more runs now** (`+=`, `->`, `==`) would block libraries without a feature that needs them; **reserving none** would let a library declare `=` and break `comptime let`.
- **Associativity per group** (owner Q3; the recommendation): simpler declarations, but a group could not hold both a left- and a right-associative operator, and the associativity would not be visible at the operator.
- **Prefix operators tighter than every infix operator** (owner Q4; the recommendation, 0031 §5): simple and as in Swift and Rust, but `-x ** 2` would be `(-x) ** 2`, against mathematical convention.
- **Relations declared anywhere** (owner Q5): a third module could reorder two groups of others; with relations only in a group's own declaration, a group's position is visible where it is declared.
- **`comptime` anywhere, extending to the right** (owner Q6; the recommendation): `x * comptime y + z` would read as `x * comptime (y + z)`, which looks like `(x * y) + z`; the strict rule makes the extent explicit with parentheses.
- **Other declaration spellings** (owner Q7): a keyword form without parentheses (`infix operator <> group Joining left = join;`) needs more contextual words; an attribute on the transformer function would tie the grammar to attributes (0031, Alternatives).
- **A block form for groups** (owner Q8): `precedence Joining { above Additive; below Multiplicative; }` is longer for a declaration that holds only relations.
- **Operators in type positions now** (owner Q9): `~> I32 + 1` has no meaning yet, and type positions are parsed by the structural parser up to `{`, `,`, `)` or `;`.
- **Negative integer literals** (owner Q10): would make `-2147483648` valid, but `a -1` would then be two operands, and `- 1` and `-1` would differ.
- **Never breaking at operators** (owner Q11; the recommendation): simpler and safe, but long arithmetic would stay on one line far beyond the width.
- **Reserved keywords** (D7 before Q12): `operator` and `precedence` as reserved synchronization points would make recovery simpler but invalidate every function, parameter or field with these names; the shapes of [§4](#4-keywords-and-how-declarations-are-recognized) serve as synchronization points instead.
- **Proposed details:**
  - **A new code for every reason that needs parentheses:** the fix is always the same, so one code (`E0079`) with a note on the reason follows the "one code per kind of fix" rule (decision 0025, Alternatives).
  - **`E0024` for reserved characters:** its import help would suggest something that cannot work.
  - **A token kind per run or per contextual word:** a run's meaning depends on the module's operator set, and the words are identifiers outside their shapes; one `Punct` kind and `Ident` tokens keep the lexer independent of both.
  - **Leaving the parentheses out of the AST:** sema would not need them, but spans, dumps and the edit API of Milestone 6 would lose the written structure.

## Consequences

- **Documents changed with this record:** this record, the book's summary, the dated notes of [§19](#19-amendments) in decisions 0005, 0008, 0009, 0017 and 0031, the language design record §25.1 and the architecture document §8. Development §6.1 follows with the implementing tasks.
- **Tasks** (decision 0031 §20) that implement this record:
  - **Task 1, tokenization:** runs and reserved characters ([§1](#1-symbol-characters-and-runs)), text-matched positions ([§2](#2-runs-where-the-grammar-expects-text)); the lossless corpus.
  - **Task 2, expression parser:** the environment ([§13](#13-the-operator-environment)), the algorithm, recovery and depth ([§14](#14-parsing-recovery-and-depth)), parentheses ([§11](#11-grouping-parentheses)), operator nodes ([§12](#12-the-operator-application-node)), `comptime` ([§10](#10-comptime-and-operators)), type positions ([§15](#15-type-positions)), `E0024`, `E0025`, `E0079`; formatting of operators, parentheses and chains ([§17](#17-formatting)). Every operator use is `E0024` until task 3 builds operator sets.
  - **Task 3, declarations and operator sets** (with record 0033): the contextual shapes and synchronization ([§4](#4-keywords-and-how-declarations-are-recognized)), the declarations ([§5](#5-operator-declarations), [§6](#6-precedence-group-declarations)), the relation and its diagnostics ([§7](#7-the-group-relation)); `E0004`, `E0055`, `E0076`–`E0078`; formatting of declarations. A declaration in generated code gets record 0034's code; if that code does not exist yet when task 3 lands, `E0023` (not supported yet) stands in until task 7 (0031 §20, listed in its PR).
  - **Task 10, formatter and editor:** the TextMate grammar and document symbols ([§18](#18-editor-and-dumps)).
- **Behavior that changes for existing programs:** none that compiles today (a run of two or more symbol characters, a `(` at an expression start and every `Punct` in a body are rejected today). The messages of rejected programs change: ``unsupported operator `+` `` becomes ``unknown operator `+` ``, reserved characters become `E0021` (an unexpected token), and ``parenthesized expressions are not supported yet`` disappears; snapshots that show them change with tasks 1 and 2. Functions, parameters and fields named like the contextual words stay valid.
- **Left to later records:** how operator sets are built, imported and activated, `core`'s groups and operators, conflicts between imports (0033); transformers, expansion, generated code, hover and go-to-definition on operator uses (0034); splicing negative values (0035); attribute brackets (0036); postfix operators and further run characters (Milestone 5 and later).
