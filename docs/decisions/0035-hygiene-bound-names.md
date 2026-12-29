# 0035 — Hygiene: bound names (Milestone 4)

## Status

*Accepted* (approved by the project owner as a whole on 2026-12-29 in the review of PR [#485](https://github.com/mgerhold/backseat/pull/485), with the resolutions of the open points as proposed; drafted 2026-12-29 for [#482](https://github.com/mgerhold/backseat/issues/482)). This is the fourth topic record of [decision 0031](0031-milestone-4-plan.md) ([§19](0031-milestone-4-plan.md#19-topic-records), item 4); its rules are what task 6 of [decision 0031 §20](0031-milestone-4-plan.md#20-task-plan) implements, together with the marker token of task 1 and the negative splice of task 7. Decision 0031, the owner's answers on [#475](https://github.com/mgerhold/backseat/issues/475) (Q9, Q10 and the discussion in "round 3 continued"), [decision 0032](0032-operator-syntax.md) and [decision 0033](0033-core-library-and-prelude.md) (both accepted 2026-12-29) are binding and are not decided again here.

The project owner answered the questions of this record before drafting, in comments on #482 (2026-12-29): "Owner decisions, round 1" holds Q1–Q4, the comment "Defaults the draft will take" holds the defaults D1–D17, and "Owner decision, defaults" confirms D1–D17 as a block. The column "Source" in the overview records where each rule comes from:

- "owner (Qn)" is answer Qn on #482;
- "owner (Dn)" is default Dn as confirmed on #482;
- "owner (K)" is the general rule on contextual keywords of [decision 0032](0032-operator-syntax.md) (#477, round 3): new syntax introduces contextual keywords wherever the grammar allows it, and a word or character is reserved only when a contextual reading is impossible or ambiguous;
- "0031 §n", "0032 §n" and "0033 §n" are rules of those records, restated so that this record is complete;
- "proposed" marks a rule that this record adds where the answers are silent, accepted with the record unless the review changes it; the ones that touch an answer's reading are listed again in [§15](#15-open-points-for-the-owner).

The code number **`E0086`** is fixed by this record; `E0083`–`E0085` are reserved for record 0034 and `E0087` for record 0036, which are prepared in parallel. Message wordings are initial wordings, as in earlier records. The spellings of this record are **final** for Milestone 4 (decision 0031 left the marker's spelling to this record).

This record amends [decision 0008](0008-formatting-rules.md) (§4: marked names in literal contents), [decision 0016](0016-token-sequences-and-inject.md) (§9: hygiene, no longer provisional), [decision 0021](0021-reflection.md) (§6: the splice table final, a negative `I32`; §8: bound tokens keep their origin), [decision 0026](0026-initialization-hooks-and-edit-ownership.md) (§11: the help for unresolved names in injected code), [decision 0027](0027-dependency-tracking-and-invalidation.md) (§3: marked names are lookups of their body), [decision 0028](0028-ide-semantic-services.md) (§8, §9: hover and go-to-definition on marked names inside literals), [decision 0031](0031-milestone-4-plan.md) (§11, §17, §20 and the grammar), [decision 0032](0032-operator-syntax.md) (§1: what may follow `#`; §16: the negative splice) and the [language design record](../language/language-design-decisions.md) (§15); see [§14](#14-amendments). Each amended document gets a dated note (2026-12-29, *accepted* 2026-12-29) that links this record.

## Context

Decision 0031 plans Milestone 4 and leaves to this record ([§19](0031-milestone-4-plan.md#19-topic-records), item 4):

- the marker's spelling (`#` illustrative), the token, where it may stand (names and paths), and errors outside literals;
- resolution in the literal's scope at evaluation, statically checked where possible; what may be bound (functions, types, classes, intrinsics; not parameters or bindings); export rules;
- the bound token's representation, its dumps, its formatting inside literals, and how name resolution, dependency tracking, hover and go-to-definition treat it;
- the end of "provisional until hygiene" in decision 0021 §6, and whether a negative `I32` may be spliced now that prefix `-` exists.

**Already decided** (restated where needed):

- **The mechanism** (owner Q10 on #475; 0031 §11; design record §15): inside a token-sequence literal, a marker on a name or path binds it: `` `{ #combine($(lhs), $(rhs)) }` ``. The marked name is resolved in the scope where the literal is written, when the literal is evaluated, and becomes **one bound token** that refers to that declaration wherever the code is inserted. It works for functions, types and classes, **including non-exported ones**.
- **The character** (owner Q10 on #475; 0032 §1): `#` is a reserved one-character token, never part of an operator run; `@` stays reserved for references (Milestone 5). Task 1 lexes it; until task 6, a `#` in a literal is `E0023` (not supported yet) (0031 §20).
- **Unmarked names and splices** (owner Q10 on #475; 0031 §11): plain names keep resolving at the insertion site (decision 0016 §9), and `$(…)` keeps its meaning: `$(Point)` inserts the plain name `Point`. Letting `$(helper)` bind a function was dropped (#475, "round 3 continued"): splicing would have two meanings depending on the value's type.
- **Generated code** (owner Q9 on #475; 0031 §10): injected tokens and transformer output are parsed with the **insertion site's operator set**; record 0034 decides the parsing, the operand groups and the expansion traces.
- **`core` needs it** (0033 §4–§6): `core`'s transformers reach the four non-exported arithmetic intrinsics only through bound names (`` `{ #add_i32($(lhs), $(rhs)) }` ``, `#neg_i32`), so binding a non-exported intrinsic must work. `$(I32)` under `prelude = false;` inserts the plain name and fails there with `E0006` (an undeclared type); this is accepted (0033 §9, owner D17 there).
- **Negative integers** (0032 §16): there are no negative literals; `-` is always the prefix operator, and the smallest `I32` is written `-2147483647 - 1`.
- **Acceptance** (0031 §15, §16): "A bound name refers to its declaration where the literal is written, also when the insertion site declares the same name" (C13), with the companion fixture "hygiene against a shadowing name".

**What the code has today:** the lexer makes every ASCII punctuation character a `SyntaxKind::Punct` token (`backseat-syntax/src/lexer.rs`); a literal's tokens are stored unparsed in the AST (`backseat_ast::TokenSequence`), with a child expression per splice (decision 0021 §4); a literal without splices is a BIR constant (`Constant::TokenSequence`), one with splices is evaluated by the host (`backseat-sema/src/splice.rs`), whose tokens carry a kind, a text and a `TokenOrigin` (`backseat-sema/src/tokens.rs`, `backseat-syntax/src/origin.rs`); injected tokens are parsed without lexing them again (`backseat_syntax::parse_with_origins`) and lowered with `Provenance::Injected`; names resolve to a `Definition` (`backseat-sema/src/database.rs`); a negative splice is rejected (`Rejection::NegativeSplice`, `E0057`, a value that cannot be spliced) with the help `the language has no unary minus yet`; the note and help of decision 0026 §11 for unresolved names in injected code live in `backseat-sema/src/hooks.rs`; IDE queries take no name from inside a literal (decision 0028 §8, owner D11 there).

**Other topic records:** record 0034 decides transformers, expansion, the **invisible operand groups**, parsing generated code and the expansion traces; this record uses the operand groups only for a negative splice ([§12](#12-splicing)). Record 0036 decides attributes; its default D1 (#483) leaves to this record whether an attribute's path in a literal may carry the marker ([§6](#6-the-bound-token), [§15](#15-open-points-for-the-owner), point 1).

Guiding principle, as in decisions 0005, 0031, 0032 and 0033: **accept the smallest set of programs that runs the reference program and the companion fixtures of Milestone 4, and reject everything else.**

## Decision

### Overview

| # | Question | Rule | Source |
| --- | --- | --- | --- |
| 1 | The marker | `#`, a reserved character; no contextual keyword is possible inside a literal; outside a literal `E0021` | owner (D1, K), 0032 §1 |
| 2 | What follows the marker | a name or a path directly after `#`; trivia between them, or anything else, `E0021`; an operator run `E0023` | owner (D2, D3, Q3) |
| 3 | Resolution | statically, when the enclosing body is checked, by the rules of the same name written at the literal's position; a typo is `E0005` even if the literal never runs; the literal stays a constant | owner (Q1) |
| 4 | What may be bound | functions, extern functions, static functions, classes (`core`'s types included), intrinsics; not parameters, bindings, modules or groups (`E0086`); `#Self` in an anonymous class and operators `E0023` | owner (Q2, Q3, D4) |
| 5 | Visibility | checked at the literal's site as for the same path written there; not checked again where the code is inserted; the other checks of the insertion site apply | owner (D5, D6) |
| 6 | The bound token | one token with the marked text and its referent, carried unchanged by splices and `inject`; valid where a name refers to something, `E0021` where it would declare one | owner (D7, D8), proposed (details) |
| 7 | Printing and dumps | syntax messages print `#add_i32`, semantic messages the referent by decision 0025 R9.14; `dump ast` shows `name #add_i32 → core::add_i32` | owner (D9, D10) |
| 8 | Formatting and editor | `#path` is one unit where a name may stand, without spaces; one TextMate token | owner (D11, D15) |
| 9 | Hover and go-to-definition | on a marked name inside a literal, as for the same name outside it | owner (D12) |
| 10 | Dependency tracking | a marked name is a lookup of its body | owner (D13) |
| 11 | Unresolved names in injected code | the help ``bind it where the literal is written: `#helper` `` | owner (D14) |
| 12 | Splicing | the table of decision 0021 §6 is final; a negative `I32` is spliced as a grouped prefix `-` (with task 7), `E0057` until then | owner (Q4, D16, D17) |
| 13 | Interim states and tasks | `#` in a literal `E0023` between tasks 1 and 6; a negative splice `E0057` until task 7 | owner (D17) |
| 14 | Amendments | decisions 0008, 0016, 0021, 0026, 0027, 0028, 0031, 0032; design record §15 | owner (Q1–Q4, D1–D17) |
| 15 | Open points | points where the answers meet a case they do not name | proposed |

### 1. The marker

- **Spelling** (owner D1): the marker is **`#`**, written directly before a name or a path inside a token-sequence literal: `` `{ #combine($(lhs), $(rhs)) }` ``. The spelling of decision 0031 §11 is final.
- **Why no contextual keyword** (owner D1, K): every word inside a literal is an output token, so a marker word could not be told from a name the code means to emit (`` `{ bind combine(…) }` `` could be a call of a function `bind`). A contextual reading is impossible, so the character that decision 0032 §1 reserved for this record is used.
- **The token** (0032 §1): `#` is a reserved one-character `Punct` token, never combined with its neighbors; the lexer does not change for this record.
- **Outside a literal** (0031 §11, 0032 §1): a `#` outside the contents of a token-sequence literal, including inside a splice's expression, is `E0021` (an unexpected token), ``unexpected `#` ``, with the help (proposed, as decision 0021 §3 for `$(`) ``a bound name `#name` is only allowed inside a token-sequence literal``.

### 2. What follows the marker

- **Adjacency** (owner D2): the name follows `#` **directly**. Whitespace or a comment between them is `E0021`, ``unexpected whitespace after `#` `` (``… a comment …``), labeled on the trivia, with the help ``write the name directly after `#` ``.
- **Anything but a name** (owner D2): `#` followed by anything that is not an identifier (`#(`, `#1`, `#$(x)`, `##x`, a keyword such as `#unit` or `#true`, the literal's `` }` ``) is `E0021`, ``expected a name after `#`, found `(` ``, labeled on the token after `#` (on `#` at the end of the literal). `Self` is a name (decision 0020 §5), so `#Self` is accepted here ([§4](#4-what-may-be-bound)).
- **An operator run** (owner Q3, D2): `#` followed by a run (decision 0032 §1), such as `#+` or `#<>`, is `E0023` (not supported yet), ``binding an operator is not supported yet``, labeled on `#` and the run. A module that wants an operation independent of the insertion site's operators binds a function it declares itself: `#helper(…)`.
- **Paths** (owner D3): `#a::b::c` marks the **whole path**, which is resolved like the same path written at the literal's position: module paths (decision 0025 §7: `#shapes::Point`), a class's static function (`#Point::make`), `#Self` and `#Self::make` in a named class. The bound token refers to the **final declaration**. Between the segments of a marked path, trivia is allowed as in every path (proposed; [§15](#15-open-points-for-the-owner), point 2).
- **Where it is parsed** (proposed; as splices, decision 0021 §4): the structural stage, which already scans a literal's contents for braces, nested literals and splices, recognizes `#` followed by a path as a **marked path** of the innermost literal, so the errors of this section are syntax diagnostics of the file. The literal's AST node keeps its tokens (decision 0016 §1) and gains, for each marked path, a child path node with the span from `#` to the end of the last segment, which semantic analysis resolves ([§3](#3-resolution)).
- **Nested literals** (proposed; as for splices, decision 0021 §4): a marked path inside a nested literal belongs to the **nested** literal. It is resolved when the code that holds the nested literal is checked, that is, where that code is inserted, by the same rules ([§15](#15-open-points-for-the-owner), point 5).

### 3. Resolution

- **Statically** (owner Q1): a marked name is resolved **when the enclosing body is checked**, by **the same rules** as the same name written at the literal's position: the local scopes (parameters and compile-time bindings, [§4](#4-what-may-be-bound)), the module's declarations and imports, the prelude (decision 0033 §9), paths (decision 0025 §7), `Self` in a class, and the "kept" diagnostics of blocks and hooks for names that only a later block or hook would introduce (decisions 0016 §8, 0021 §14, 0026 §9–§11).
- **Errors are found without running code** (owner Q1): a marked name that is not found is **`E0005`** (an undeclared name), labeled on the marked path, **even if the literal never runs**. The literal's contents do not tell whether the name will stand in an expression or a type position, so the code is always `E0005`, never `E0006`; the import help of decision 0025 §7 (R9.7) applies as for a written name. `E0066` (a path that names no module or declaration), `E0067` (a declaration that is not exported) and `E0068` (an ambiguous first segment) apply as for the same path written there ([§5](#5-visibility)).
- **Fixed in the literal** (owner Q1): the result of the resolution belongs to the literal. A literal without splices **stays a constant** (`Constant::TokenSequence`, the same sequence every evaluation), now with bound tokens in it; a literal with splices puts the same bound tokens into every sequence it creates (decision 0021 §5). "When the literal is evaluated" (0031 §11) holds, because a body is always checked before it runs.
- **Mismatched kinds are found where the code is inserted** (proposed): whether the referent fits its position (a class as a callee, a function in a type position) is checked where the bound token stands in inserted code, with the existing codes (`E0007`, a name in type position that does not denote a type; `E0008`, a name that denotes a type, not a value), labeled at the bound token's origin in the literal ([§6](#6-the-bound-token)).

### 4. What may be bound

- **Bindable** (owner D4): **functions**, **extern functions**, **static functions** (through a path), **classes**, also `core`'s types, which are classes through 0033's intrinsic attributes (`#I32`), and **intrinsics**, also the compile-time-only ones (`#inject`) and `core`'s non-exported arithmetic intrinsics in `core` itself (`#add_i32`, 0033 §4).
- **Parameters and bindings** (owner Q2): a marker that resolves to a **parameter** or a **compile-time binding** is the new code **`E0086`** (a marker on something that cannot be bound), ``the parameter `T` cannot be bound``, labeled on the marked path, with a secondary label "declared here" on the parameter's name, the note ``a parameter has no meaning where the code is inserted`` and the help ``insert its value with `$(T)` `` (for a binding: ``the compile-time binding `k` cannot be bound``, ``a compile-time binding has no meaning where the code is inserted``). A **dependent path** whose left side is a parameter or binding (`#T::Make`, decision 0029) is the same error, naming `T`. Binding the value of a `Type`-valued parameter can be added later without breaking programs (owner Q2).
- **Modules and groups** (owner D4): a marked path that ends at a **module** (`#shapes`, `#geometry::shapes`) or at a **precedence group** (`#Additive`) is `E0086` too: ``the module `shapes` cannot be bound``, ``the precedence group `Additive` cannot be bound``, labeled on the marked path, with the note ``only functions, classes and intrinsics can be bound``.
- **`#Self`** (owner Q2): in a **named** class (a static function or a class-level block), `#Self` binds that class and `#Self::make` its static function. Inside an **anonymous** class expression, whose `Self` is known only per created type (decision 0022 §3, §4), `#Self` is `E0023`, ``binding `Self` of an anonymous class is not supported yet``, labeled on the marked path.
- **Operators** (owner Q3): `#+` is `E0023` ([§2](#2-what-follows-the-marker)). An operator is never a name, so a marked path cannot reach one.
- **Fields** are no names (decision 0019 §2: there is no member scope): `#x` for a field `x` is `E0005`, and `#Point::x` is `E0059` (a path that names no static function), as written outside a literal.

### 5. Visibility

- **At the literal's site** (owner D5): "including non-exported" (owner Q10 on #475) means **what the literal's module itself can name**: its own declarations, exported or not, its imports and the prelude. A path to another module is checked for `export` as written outside the literal: `#other::private` is `E0067` (a declaration that is not exported), and so is `#core::add_i32` in a module of the program. In `core` itself, `#add_i32` is valid (0033 §4), and `#core::add_i32` too (a path to one's own module is not checked for `export`, decision 0025 R9.11). `E0066` and `E0068` apply unchanged.
- **Not again where the code is inserted** (owner D6): a bound token to a non-exported declaration of module `a` is valid in code inserted into module `b`, both in compile-time code and in runtime code. Neither `export` nor imports are checked for it there.
- **The other checks of the insertion site apply** (owner D6): a bound compile-time-only intrinsic or function reachable at runtime is `E0048` (a compile-time-only operation reachable at runtime); a call of a bound extern function outside `unsafe { … }` is `E0051` (an extern call outside an unsafe context), and at compile time `E0050` (an extern function called at compile time); the call is type-checked against the referent's signature (`E0012` and the other type errors). Their labels are at the bound token's origin in the literal, followed by the injection labels (decision 0016 §10) or record 0034's expansion trace.

### 6. The bound token

- **Representation** (owner D7): a **new token kind** for a bound name (`BoundName`, name illustrative). It carries
  - the **marked text** as written, `#add_i32` or `#shapes::Point`, for spans and messages; between the segments it is written without trivia (proposed, [§15](#15-open-points-for-the-owner), point 2);
  - its **origin**, the span of the marked path in the literal, from `#` to the end of the last segment (decision 0021 §8);
  - its **referent**, the resolved declaration ([§3](#3-resolution)).
- **One token, never split** (owner D7): `$(seq)` and `inject` carry a bound token **unchanged with its origin** (decision 0021 §8), and every later literal that splices the sequence keeps the binding. Transformer output carries it the same way (record 0034).
- **Where the parts live** (proposed; the implementing task chooses the names): the syntax crate knows the token kind and its text, so that `parse_with_origins` can parse a sequence that holds bound tokens; the referent is semantic and stays with sema's sequence token (`SequenceToken` gains an optional referent), and sema maps each bound token of a parsed sequence back to its referent when it lowers the injected or expanded code. A bound token never occurs in a file's text: the lexer never produces one.
- **Where a bound token may stand in generated code** (owner D8): wherever a name or a type name **refers** to something in an expression or type position: a callee, an argument, a value (`#helper` as a function value, `#Point` as a `Type` value), the type of a parameter, a field or a return, and the left side of a path (`$(seq)::make()` where `seq` is `` `{ #Point }` ``). It is resolved to its referent **without a lookup at the insertion site**, so a declaration there with the same name never shadows it.
- **An attribute's path** (proposed; record 0036 D1 leaves it here): an attribute's path in generated code (`` `{ [[#add_fields]] class Box { … } }` ``) refers to its handler, so a bound token may stand there too; record 0036's handler checks apply to the referent ([§15](#15-open-points-for-the-owner), point 1).
- **Where it may not stand** (owner D8): in a position that **declares** a name (the name of a function, class, field, parameter or binding), in an import's path, and **after `::`**, a bound token is `E0021`, ``expected a name, found the bound name `#f` ``, labeled at its origin, followed by the injection labels or the expansion trace. Operator and precedence declarations in generated code are rejected anyway (0031 §10, record 0034).
- **Text-reading intrinsics** (proposed): an intrinsic that reads a sequence's text treats a bound token as **no identifier**: `read_env` with a sequence that holds a bound token is `E0047` (the argument of `read_env` is not a single identifier), as today for any other token.

### 7. Printing and dumps

- **Messages** (owner D9): **syntax** messages print a bound token **as written**: ``expected a name, found the bound name `#add_i32` ``. **Semantic** messages print its **referent** by decision 0025 R9.14 and 0033 §9: plain in the referent's own module or when the module of the primary label reaches it through the prelude, with its path otherwise (``core::add_i32``, ``derive::helper``).
- **Dumps** (owner D10):
  - `dump tokens` and `dump cst` show `#` and the name as written in the literal (`Punct@41..42 "#"`, `Ident@42..49 "add_i32"`); the CST groups them into a node for the marked path (name illustrative, `MarkedPath`);
  - `dump ast` shows a literal's marked paths among its children (`marked: path "add_i32" @ 41..49`, as the splices of decision 0021 §4), and an **injected or expanded** bound name as **`name #add_i32 → core::add_i32`**; the exact layout is the task's;
  - BIR shows the call target **as today**: `core::add_i32` (0033 §9: `core`'s functions by their qualified names), `derive::helper`.

### 8. Formatting and editor

- **Formatting** (owner D11; amends decision 0008 §4, as decision 0021 §15 did for splices): when the formatter parses a literal's contents, each marked path is **one unit**, accepted wherever a bound token may stand ([§6](#6-the-bound-token): a name that refers to something in an expression or type position, and an attribute's path). It is written **without spaces**: `#add_i32`, `#shapes::Point`. A marked path in any other position makes the contents fail to parse, so they are kept as written. Contents that do not parse are kept as written anyway: `` `{ #add_i32($(lhs), $(rhs)) }` `` is an expression fragment and stays as written (decision 0008 §4). The formatter resolves nothing; idempotence holds because a marked path is a fixed sequence of tokens.
- **TextMate grammar** (owner D15; task 10): inside a literal, `#` with the following path is scoped as **one bound-name token**, `entity.other.bound-name.backseat` (proposed scope name); outside a literal `#` gets no scope.
- **Document symbols**: unchanged; a marked path is no declaration.

### 9. Hover and go-to-definition

These rules amend decision 0028 §8 and §9 (owner D11 there) **for marked names only** (owner D12).

- **Hover** (owner D12): on a marked path inside a literal, hover answers **as for the same name or path written outside the literal at that position**: the referent's kind, signature, module, provenance and documentation (decision 0033 §13); for a path, each segment answers for what it names (decision 0028 §8). The reason of owner D11 there, that one literal can be inserted at several places, does not apply: a bound name refers to **one** declaration wherever the literal is inserted.
- **Go-to-definition** (owner D12): on a marked path, the referent's location by decision 0028 §9 (into `core`'s virtual document for `#add_i32`, decision 0033 §13).
- **Everything else inside literals** (owner D12): plain names, splices' surroundings, keywords and other tokens of a literal keep **no** hover and no definition (decision 0028 §8, D11). The expressions of splices are code of the file and keep the hover they have today.
- **Without running code** (owner Q1): the answer comes from the check of the enclosing body ([§3](#3-resolution)), so it needs no evaluation and is available in the language server, which runs no code with capabilities (decision 0028 §7). A marked path with `E0086` answers for the parameter, binding, module or group it names, as the same name outside the literal would; an unresolved one has no hover.

### 10. Dependency tracking

- **A lookup of its body** (owner D13; decision 0027 §3): resolving a marked name is part of the **name resolution of the enclosing body** and records the same keys as the same name written there: the module slot of the name (also when it is found in the prelude, since a declaration would take precedence), member slots for `#Point::make` and `#Self::make`, and the module slots of a path's first segment. Changing what `#helper` resolves to (a block that injects a `helper` before the literal's body is checked again) invalidates the body's results, its BIR (and with it the constant sequence) and everything computed from them.
- **No lookup at the insertion site** (proposed): code that holds a bound token depends on the **referent's signature** result where it uses it (a call, decision 0027 §3), but records **no name slot** of the insertion site for it, since it does not look the name up there.

### 11. Unresolved names in injected code

This rule amends decision 0026 §11 (owner D14).

- **The help** (owner D14): where `E0005` or `E0006` (an undeclared name or type) for a plain name in injected code today gets the help ``name it by its path: `derive::helper` `` (the name is a written exported declaration of the literal's module), the help becomes ``bind it where the literal is written: `#helper` ``. Because binding works for non-exported declarations, the help is also given when the literal's module has a **non-exported** declaration of that name, which today gets no help (proposed reading: every name that a marker at the literal's top level could bind, that is, the module's declarations, its imports and the prelude; [§15](#15-open-points-for-the-owner), point 3).
- **The note stays** (owner D14): ``these tokens come from module `derive`; injected code is resolved in module `shapes`, where it is inserted``.
- **Same module** (decision 0026 §11, unchanged): when the literal's module is the insertion module, there is no note and no help of this kind; the ordinary diagnostics and helps apply.

### 12. Splicing

- **The table is final** (owner D16; amends decisions 0016 §9 and 0021 §6): "provisional until hygiene in Milestone 4" ends. Hygiene comes through the marker; `$(…)` keeps its meaning for every value (0031 §11): an `I32` of 0 or more gives one integer token, a token sequence its tokens, a named type one name resolved at the insertion site (or its path for a class of another module, decision 0025 §7), an anonymous type, `Unit` and functions stay `E0057` (a value that cannot be spliced). Only the row of a negative `I32` changes.
- **A negative `I32`** (owner Q4): `$(n)` with `n = -3` is spliced as the **prefix `-` followed by the digits, inside one invisible group** (record 0034's operand groups), so `$(n) * 2` means `(-3) * 2`, also when the insertion site has a group above `Negation`.
- **The smallest value** (owner Q4): `-2147483648` is spliced as the group **`-2147483647 - 1`**. Proposed: the prefix application inside it is grouped as well, `((-2147483647) - 1)` with invisible groups, so the value never depends on how the insertion site's groups order prefix and infix `-` ([§15](#15-open-points-for-the-owner), point 4).
- **Resolved at the insertion site** (owner Q4): the `-` tokens are unmarked tokens, so they mean what `-` means where the code is inserted (owner Q9 on #475). Under `prelude = false;` without `import core::operator -;`, the splice is `E0024` (an operator that is not active), labeled at the splice (the created tokens' origin, decision 0021 §8), with the import help ``import it: `import core::operator -;` `` (0033 §11), as `$(I32)` fails there (0033 §9). A module that declares its own prefix `-` gets its own.
- **Not an expression position**: where no expression may stand (a name position, `function f$(n)()`), the group is a syntax error at the insertion site, as any expression there.
- **What this record needs from record 0034** (the group mechanics are record 0034's): (1) a host-created sequence can hold an **invisible group** whose contents are tokens created by the splice; (2) the parser at the insertion site parses such a group in an operand position as **one operand**, so its neighbors cannot split it; (3) the group's tokens keep their origin, the splice; (4) a group passes through later splices, `inject` and transformer output unchanged, like a bound token; (5) a group where no expression may stand is a syntax error of the generated code with the usual labels. Their representation in the CST, the AST, dumps and messages is record 0034's.
- **Until task 7** (owner Q4, D17): the operand groups come with task 7, so until then a negative splice stays **`E0057`**, ``a negative value cannot be spliced: `-3` ``, with a **corrected help**: ``splicing a negative value is not supported yet`` instead of ``the language has no unary minus yet``, which no longer holds after decision 0032 ([§13](#13-interim-states-and-tasks)).

### 13. Interim states and tasks

- **Task 1, tokenization** (0031 §20; owner D17): lexes `#` as a reserved character (0032 §1). A `#` outside a literal is `E0021` ([§1](#1-the-marker)); a `#` inside a literal is **`E0023`**, ``bound names are not supported yet``, labeled on `#`, reported by the structural stage when it scans the literal's contents, until task 6.
- **Task 6, hygiene** (needs task 1): the marked paths and their errors ([§2](#2-what-follows-the-marker)), resolution and `E0086` ([§3](#3-resolution), [§4](#4-what-may-be-bound), [§5](#5-visibility)), the bound token through constants, splices, `inject` and the parse of injected code ([§6](#6-the-bound-token)), messages and dumps ([§7](#7-printing-and-dumps)), formatting of literal contents ([§8](#8-formatting-and-editor)), hover and go-to-definition ([§9](#9-hover-and-go-to-definition)), dependency tracking ([§10](#10-dependency-tracking)), the help of [§11](#11-unresolved-names-in-injected-code), and the corrected help of `E0057` ([§12](#12-splicing)). It is tested with `inject` from blocks and hooks; the bound tokens in transformer output follow with task 7.
- **Task 7, transformers and expansion** (record 0034): also splices a negative `I32` as a grouped prefix `-` ([§12](#12-splicing)) and removes the `E0057` row for it; without an active prefix `-` the result is `E0024`, which is the rule, not an interim state. Task 8 (`core`'s operators) adds a fixture in which the negative splice runs.
- **Task 10, formatter and editor:** the TextMate scope of [§8](#8-formatting-and-editor).
- **Task 13, validation** (owner, 2026-12-28): the manual VS Code checks of this record are the highlighting of the marker and hover and go-to-definition on bound names (0031 §20).
- **Interim states** (owner D17; the owner's rule on interim states): `#` in a literal between tasks 1 and 6 (`E0023`), and a negative splice until task 7 (`E0057` with the corrected help). Each implementing PR lists the state it adds or removes.

### 14. Amendments

Each amended document gets a dated note (2026-12-29, by this record, *accepted* 2026-12-29) that links the section of this record:

- **[Decision 0008](0008-formatting-rules.md)** §4: a marked path is one unit in formatted literal contents, written without spaces ([§8](#8-formatting-and-editor)).
- **[Decision 0016](0016-token-sequences-and-inject.md)** §9: hygiene is no longer provisional; marked names are resolved statically where the literal is written and become bound tokens ([§3](#3-resolution), [§6](#6-the-bound-token), [§12](#12-splicing)).
- **[Decision 0021](0021-reflection.md)** §6: the table is final, and a negative `I32` is spliced as a grouped prefix `-` (`E0057` until task 7, with a corrected help); §8: a bound token keeps its origin and referent through splices ([§6](#6-the-bound-token), [§12](#12-splicing)).
- **[Decision 0026](0026-initialization-hooks-and-edit-ownership.md)** §11: the help ``bind it where the literal is written: `#helper` `` replaces ``name it by its path`` ([§11](#11-unresolved-names-in-injected-code)).
- **[Decision 0027](0027-dependency-tracking-and-invalidation.md)** §3: a marked name is a lookup of its body; a bound token records no lookup at the insertion site ([§10](#10-dependency-tracking)).
- **[Decision 0028](0028-ide-semantic-services.md)** §8, §9: hover and go-to-definition answer on marked names inside literals; everything else inside literals keeps none ([§9](#9-hover-and-go-to-definition)).
- **[Decision 0031](0031-milestone-4-plan.md)** §11: the spelling `#` is final, resolution is static, and the rules of what may be bound are decided; §17: the code `E0086` and the extended meanings of [§16](#16-diagnostics), and the question about `E0057` is decided; §20: task 6's scope, task 7 also splices negative values; Grammar: the marked path ([§1](#1-the-marker)–[§13](#13-interim-states-and-tasks), [Grammar](#grammar)).
- **[Decision 0032](0032-operator-syntax.md)** §1: what may follow `#` ([§2](#2-what-follows-the-marker)); §16: a negative value is spliced as a grouped prefix `-` ([§12](#12-splicing)).
- **[Language design record](../language/language-design-decisions.md)** §15: the marker is `#`, resolved statically where the literal is written; a negative `I32` is spliced as a grouped prefix `-`.
- **Development §6.1** lists `E0086` and the changed descriptions of `E0005`, `E0021`, `E0023` and `E0057` when the implementing tasks add them, as for earlier records.

### 15. Open points for the owner

The answers cover the questions; these points are cases that no answer names, or readings of an answer that the owner should confirm. The record proposes a resolution for each and is written with it. The owner accepted every resolution as proposed (2026-12-29, review of PR #485).

1. **A bound name as an attribute's path** ([§6](#6-the-bound-token)). Record 0036 (D1 on #483) accepts a marker on an attribute's path in a literal where this record allows it. Proposed: allowed, since the path refers to a handler function like a callee; `` `{ [[#add_fields]] class Box { … } }` `` binds the handler where the literal is written, and record 0036's handler checks apply to the referent. Alternative: `E0021` there, so attributes in generated code name handlers by paths only.
2. **Trivia inside a marked path** ([§2](#2-what-follows-the-marker)). D2 forbids trivia only between `#` and the first name. Proposed: between the segments, trivia is allowed as in every path, and the bound token's text joins the segments without it (`#shapes::Point`); the formatter removes the spaces anyway. Alternative: no trivia anywhere in a marked path (`E0021`), so the marked text is always the written text.
3. **The scope of the new help** ([§11](#11-unresolved-names-in-injected-code)). D14 replaces the help ``name it by its path`` and says that binding also works for non-exported declarations. Proposed reading: the help is given whenever the literal's module could bind the name at its top level (its declarations, exported or not, its imports and the prelude), not only for exported declarations. Alternative: only where today's help is given.
4. **The smallest value as nested groups** ([§12](#12-splicing)). Q4 splices it as the group `-2147483647 - 1`. Proposed: the prefix application inside it is grouped too, `((-2147483647) - 1)`, so a module with its own `-` operators of other groups cannot change the value by its precedence. Alternative: one group, parsed by the insertion site's groups.
5. **Marked names in nested literals** ([§2](#2-what-follows-the-marker)). Proposed: as for splices (decision 0021 §4), a marker inside a nested literal belongs to the nested literal and is resolved where that literal's code is checked, that is, at its insertion site; it is not checked statically with the outer literal's body. Alternative: resolve it with the outer literal and carry a bound token inside the nested literal's contents.
6. **The interim help of `E0057`** ([§12](#12-splicing)). Proposed: task 6 changes the help to ``splicing a negative value is not supported yet``; task 7 removes the rejection. Alternative: keep today's help until task 7.

### 16. Diagnostics

**Codes fixed here:** the new code **`E0086`** and the extended meanings below.

| Code | Stage | Problem | Message | Primary label | Secondary label, note, help | Example |
| --- | --- | --- | --- | --- | --- | --- |
| `E0086` | semantic, name resolution (when the body is checked) | a marker on a parameter, a compile-time binding, a dependent path, a module or a precedence group (new) | ``the parameter `T` cannot be bound``; ``the compile-time binding `k` cannot be bound``; ``the module `shapes` cannot be bound``; ``the precedence group `Additive` cannot be bound`` | the marked path | "declared here" on a parameter or binding; note ``a parameter has no meaning where the code is inserted`` with help ``insert its value with `$(T)` ``; for modules and groups note ``only functions, classes and intrinsics can be bound`` | `` `{ #T } `` with a parameter `T` |
| `E0005` | semantic, name resolution | a marked name that is not found at the literal's position, also if the literal never runs; the help for unresolved names in injected code (extended) | as today | the marked path | the import help of decision 0025 §7; in injected code from another module, help ``bind it where the literal is written: `#helper` `` | `` `{ #helpr(1, 2) }` `` |
| `E0006` | semantic, name resolution | a type name in injected code from another module (help changed) | as today | as today | help ``bind it where the literal is written: `#Point` `` | — |
| `E0021` | syntax | `#` outside a literal; trivia or no name after `#`; a bound token in a declaring position, an import or after `::` (extended) | ``unexpected `#` ``; ``unexpected whitespace after `#` ``; ``expected a name after `#`, found `(` ``; ``expected a name, found the bound name `#f` `` | `#`; the trivia; the token after `#`; the bound token's origin | help ``a bound name `#name` is only allowed inside a token-sequence literal``; ``write the name directly after `#` ``; the injection labels or the expansion trace | `` `{ # helper() }` `` |
| `E0023` | syntax; semantic for `#Self` | `#` in a literal before task 6 (interim); `#` before an operator run; `#Self` in an anonymous class (extended) | ``bound names are not supported yet``; ``binding an operator is not supported yet``; ``binding `Self` of an anonymous class is not supported yet`` | `#`; `#` and the run; the marked path | — | `` `{ $(lhs) #+ $(rhs) }` `` |
| `E0024` | expression stage of the inserted code | a spliced negative `I32` where prefix or infix `-` is not active (extended) | as decided by 0032 | the splice | the import help of 0033 §11 | `$(n)` under `prelude = false;` |
| `E0047` | semantic, capability gate | `read_env` with a sequence that holds a bound token (extended) | as today | as today | as today | `read_env(`{ #x }`)` |
| `E0048`, `E0050`, `E0051` | semantic, at the insertion site | a bound compile-time-only operation reachable at runtime, a bound extern function called at compile time or outside `unsafe` (extended) | as today | the bound token's origin | the injection labels or the expansion trace | `#inject` in injected runtime code |
| `E0057` | compile-time evaluation | a negative `I32` until task 7 (help changed; the row is removed by task 7) | ``a negative value cannot be spliced: `-3` `` | the splice | help ``splicing a negative value is not supported yet`` | `$(0 - 3)` |
| `E0066`, `E0067`, `E0068` | semantic, name resolution | a marked path, checked at the literal's site (extended) | as today | the segment, as today | as today | `` `{ #core::add_i32(1, 2) }` `` in a program module |

- **Cascades** (proposed): a marked path with an error (`E0005`, `E0021`, `E0023`, `E0066`–`E0068`, `E0086`) is an error of the function or block that holds the literal (decision 0010 §6: its own syntax or semantic error), so its BIR is `HasErrors` and the literal is never evaluated; no injected or expanded code with an unresolved marker exists, and no further diagnostic follows from it.

### Grammar

Changes to the grammar of decisions 0016, 0021, 0031 and 0032:

```ebnf
(* Tokens: unchanged; "#" is a RESERVED_CHAR of decision 0032 *)

(* Structural grammar: the contents of a token-sequence literal *)
token_sequence  = "`{" , { token | splice | marked_path | token_sequence } , "}`" ;
marked_path     = "#" , IDENT , { "::" , IDENT } ;      (* no trivia between "#" and IDENT *)

(* Generated code: tokens of a sequence, parsed with the insertion site's operator set *)
BOUND_NAME      = ? one bound token, produced only by the evaluation of a marked_path ? ;
name_ref        = qualified_name | BOUND_NAME ;          (* positions that refer to a declaration *)
postfix_expr    = ( primary | BOUND_NAME ) , { call_suffix | path_suffix } ;
type_expr       = qualified_name | BOUND_NAME | … ;
attribute       = "[" , "[" , ( qualified_name | BOUND_NAME ) , "]" , "]" ;  (* record 0036's syntax *)
```

- **Keywords:** none; `#` is a reserved character (owner D1, K).
- **Constraints the grammar admits and later checks reject:** a marked path that resolves to a parameter, binding, module or group (`E0086`), to nothing (`E0005`, `E0066`–`E0068`), or to `Self` of an anonymous class (`E0023`); a bound token whose referent does not fit its position (`E0007`, `E0008`).
- **Rejected by the grammar:** `#` outside a literal, `#` not directly followed by a name, a bound token in a declaring position, an import or after `::` (`E0021`); `#` before a run (`E0023`).

### Examples

#### A non-exported helper, and a shadowing name at the insertion site

```text
// src/derive.bs
export function emit_answer() ~> TokenSequence {
    `{
        function answer() ~> I32 {
            #helper()
        }
    }`
}

function helper() ~> I32 {
    26
}
```

```text
// src/main.bs
import derive::emit_answer;

function helper() ~> I32 {
    0
}

comptime {
    inject(emit_answer());
}

function main() ~> I32 {
    answer()
}
```

`#helper` is resolved when `emit_answer`'s body is checked, in `derive`, where it is the non-exported `derive::helper`; the literal is a constant with one bound token. The injected `answer` calls `derive::helper` although `main.bs` declares its own `helper` and although `derive::helper` is not exported: the program exits with **26** (C13). `dump ast` shows the injected call's callee as `name #helper → derive::helper`, and `dump bir` shows `call derive::helper()`. Hover on `helper` after `#` in `derive.bs` shows `function helper() ~> I32` with ``in module `derive` ``.

Without the marker, the injected `helper()` would call `main`'s `helper` (exit status 0); with neither the marker nor a `helper` in `main.bs`, it is `E0005` (an undeclared name) at `helper` in the literal, with the note ``these tokens come from module `derive`; injected code is resolved in module `main`, where it is inserted`` and the help ``bind it where the literal is written: `#helper` ``.

#### Errors in marked names

```text
function wrap(T: Type) ~> TokenSequence {
    `{ function make() ~> #T { #helpr() } }`
}
```

`#T` is `E0086` (a marker on something that cannot be bound), ``the parameter `T` cannot be bound``, labeled on `#T`, with "declared here" on the parameter, the note ``a parameter has no meaning where the code is inserted`` and the help ``insert its value with `$(T)` ``. `#helpr` is `E0005` (an undeclared name), also if `wrap` is never called. `` `{ # helper() }` `` is `E0021` (an unexpected token) with the help ``write the name directly after `#` ``; `` `{ $(lhs) #+ $(rhs) }` `` is `E0023`, ``binding an operator is not supported yet``.

#### A bound name where a name is declared

```text
comptime {
    inject(`{ function #helper() ~> I32 { 1 } }`);
}
```

The literal resolves `#helper` (if a `helper` exists), but the injected tokens put the bound token where a function's name is declared: `E0021`, ``expected a name, found the bound name `#helper` ``, labeled on `#helper` in the literal, with the secondary label "these tokens are injected here" on the `inject` call.

#### `core`'s transformers

```text
// library/core/core.bs (excerpt of decision 0033)
function add(lhs: TokenSequence, rhs: TokenSequence) ~> TokenSequence {
    `{ #add_i32($(lhs), $(rhs)) }`
}
```

`#add_i32` binds `core`'s non-exported intrinsic. A use `a + b` in any module expands to a call of `core::add_i32`, also under `prelude = false;` with only `import core::operator +;`, and also where a module declares its own `add_i32`. Hover on `add_i32` after `#` opens `backseat-core:/core.bs`. The same literal in a program module is `E0005` (`add_i32` is not visible there), and `#core::add_i32` is `E0067` (not exported).

#### Splicing a negative value

```text
comptime {
    comptime let n = 0 - 3;
    inject(`{ function f() ~> I32 { $(n) * 2 } }`);
}
```

Once task 7 has landed, `$(n)` gives the tokens `-` `3` in an invisible group, so `f` returns `(-3) * 2`, that is -6, whatever groups the module declares. Under `prelude = false;` without `import core::operator -;`, it is `E0024` at the splice with the help ``import it: `import core::operator -;` ``. Until task 7, the block fails with `E0057`, ``a negative value cannot be spliced: `-3` ``, help ``splicing a negative value is not supported yet``.

## Alternatives

The owner chose among options on #482; the alternatives below are those not chosen, followed by those of the proposed details.

- **Resolving at each evaluation** (owner Q1): a typo would be found only when the literal runs, a literal with a marker could never be a constant, and hover would need a run. **Resolving both statically and at each evaluation:** two resolutions could disagree when a block injects a shadowing declaration between them.
- **Binding the value of a `Type`-valued parameter** (owner Q2): would give anonymous types a hygienic route, but the marker would mean "the declaration" for declarations and "the value" for bindings, the two-meanings concern that made the owner drop `$(helper)` (#475), and these markers could resolve only at evaluation. It can be added later.
- **`E0021` for `#+`** (owner Q3): would close the door on operator binding; **binding operators now** would make the insertion site's parser order groups it does not know, which decision 0032's relation does not cover.
- **Splicing a negative value as bound intrinsic calls** (owner Q4): `#neg_i32(3)` would not depend on the insertion site's operators, but it would expose `core`'s private intrinsics in user code and messages and need a call position. **Keeping `E0057`** with the help ``splice the absolute value and write the sign`` would leave no way to splice the smallest value.
- **A contextual keyword as the marker** (owner D1): impossible inside a literal, whose words are output tokens.
- **Splitting a bound token back into `#` and a name** (owner D7): the referent would be lost when a sequence is spliced again.
- **Hover on every name inside literals** (owner D12, decision 0028 D11): plain names mean something only where the code is inserted, which may be several places.
- **Proposed details:**
  - **A new code for marker syntax errors:** the fix is moving or removing a token, as for other unexpected tokens (`E0021`).
  - **`E0006` for a marked name in a type position:** the literal's contents are not parsed into positions before the code is inserted, so the position is unknown when the name is resolved.
  - **Checking `export` again at the insertion site:** would reject exactly the non-exported helpers that owner Q10 on #475 asks to bind.

## Consequences

- **Documents changed with this record:** this record, the book's summary, the dated notes of [§14](#14-amendments) in decisions 0008, 0016, 0021, 0026, 0027, 0028, 0031 and 0032, and the language design record §15. Development §6.1 follows with the implementing tasks.
- **Tasks** (decision 0031 §20): task 1 lexes `#` and reports it in a literal as `E0023` until task 6; **task 6** implements this record ([§13](#13-interim-states-and-tasks)); task 7 splices negative values with the operand groups of record 0034; task 10 adds the TextMate scope; task 13 does the manual checks.
- **Behavior that changes for existing programs:** a literal that contains `#` stops compiling (`E0023` until task 6, then the rules of [§2](#2-what-follows-the-marker)); no program or fixture of the repository has one (0031 §11). The help of `E0057` for a negative splice and the help of `E0005`/`E0006` in injected code from another module change their texts; snapshots that show them change with tasks 6 and 7.
- **Left to later records:** the invisible operand groups, transformer output and the expansion traces (0034); attributes and their handler checks (0036); binding the value of a `Type`-valued parameter, `Self` of an anonymous class and operators (later milestones).
