# 0016 — Token sequences and `inject` in Milestone 3a

## Status

*Accepted* (approved by the project owner, 2026-12-15, [#199](https://github.com/mgerhold/backseat/issues/199)). The project owner gave preferences while planning Milestone 3a ([#189](https://github.com/mgerhold/backseat/issues/189), 2026-12-14), in the review of decision 0013 ([#199](https://github.com/mgerhold/backseat/issues/199), comment "Owner preferences (early)", 2026-12-14) and before drafting ([#199](https://github.com/mgerhold/backseat/issues/199), comment "Owner preferences", 2026-12-15). The column "Source" in the overview records where each answer came from; rules marked "proposed" were proposed by this record and accepted with it.

This record builds on the accepted decisions [0013](0013-compile-time-blocks.md) (compile-time blocks, `Unit`, `unit`), [0014](0014-transactions-and-compile-time-blocks.md) (transactions, blocks as scheduled actions, `Host::inject`, `TokenSequenceHandle`, `Rejected`) and [0015](0015-capability-gate.md) (intrinsics in the built-in scope, the intrinsic BIR terminator, `Refusal`, `E0045`–`E0048`). Rules fixed there are cited, not decided again.

Amended 2026-12-22 (by [decision 0019](0019-milestone-3b-plan.md), [#315](https://github.com/mgerhold/backseat/issues/315), approved by the project owner 2026-12-22): interpolation, which the [Context](#context) left to Milestone 3b, is splicing with `$(…)` ([decision 0019 §6](0019-milestone-3b-plan.md#6-splicing)); a literal with splices creates a new token sequence on each evaluation instead of one handle per literal ([§2](#2-the-type-tokensequence)); `inject` may also generate classes at the module level, and fields and static functions in a class ([§4](#4-what-may-be-injected), [decision 0019 §2](0019-milestone-3b-plan.md#2-classes)). The other rules of this record stay valid.

Amended 2026-12-22 (by [decision 0021](0021-reflection.md), [#320](https://github.com/mgerhold/backseat/issues/320), approved by the project owner 2026-12-22): splices are opened by the token `$(` and parsed with the file ([§1](#1-token-sequence-literals), [decision 0021 §3](0021-reflection.md#3-the-splice-token), [decision 0021 §4](0021-reflection.md#4-parsing-splices)); the handle table also holds the sequences created by splices and by `field_name`, for the lifetime of an input revision ([§2](#2-the-type-tokensequence), [decision 0021 §7](0021-reflection.md#7-host-created-token-sequences)); tokens carry an origin, and a spliced token without a span gets the splice's span ([§4](#4-what-may-be-injected), [decision 0021 §8](0021-reflection.md#8-provenance-of-spliced-tokens)); `inject` in a class-level block parses class members and inserts them into the class ([§5](#5-parsing-injected-tokens), [decision 0021 §11](0021-reflection.md#11-injection-into-a-class)); the empty-injection message at the module level becomes ``expected a declaration, found the end of the token sequence`` ([§4](#4-what-may-be-injected)); inside a class, a written member after the block is the duplicate of an injected one ([§6](#6-duplicates), [decision 0021 §12](0021-reflection.md#12-duplicates-in-a-class)); kept diagnostics and the later-block hint extend to `E0059`, `E0006` and field types ([§8](#8-order-and-visibility), [decision 0021 §14](0021-reflection.md#14-names-that-are-not-introduced-yet)). The other rules of this record stay valid.

Amended 2026-12-24 (owner preferences on [#336](https://github.com/mgerhold/backseat/issues/336)): one rule labels every duplicate (`E0004`), written or injected ([§6](#6-duplicates), [decision 0021 §12](0021-reflection.md#12-duplicates-in-a-class)).

Amended 2026-12-25 (by [decision 0025](0025-modules-imports-and-the-scheduler.md), [#371](https://github.com/mgerhold/backseat/issues/371), *accepted* 2026-12-27): the kept diagnostics of [§8](#8-order-and-visibility) ("injected only by a later compile-time block", "move that block before this one") apply within a module only; a name of another module is found among its written exports or not at all ([decision 0025 §7](0025-modules-imports-and-the-scheduler.md#7-paths-and-name-lookup)).

Amended 2026-12-27 (by [decision 0026](0026-initialization-hooks-and-edit-ownership.md), [#377](https://github.com/mgerhold/backseat/issues/377), *accepted* 2026-12-27): a hook's run may inject fields and static functions into its class, inserted at the end of the class; `inject` in an initialization is a static `E0049`, and its message names hook runs ([§3](#3-inject), [§7](#7-originating-call-site)); `Provenance::Injected` names its origin, a block or a hook run ([§4](#4-what-may-be-injected)); kept diagnostics of hook runs get ``needed when this hook runs for `Point` `` ([§8](#8-order-and-visibility)); names in injected code still resolve at the injection site, and a failing lookup in tokens of another module's literal gets a note naming both modules ([§9](#9-resolution-at-the-injection-site)); see [decision 0026 §2](0026-initialization-hooks-and-edit-ownership.md#2-what-an-initialization-contains), [§8](0026-initialization-hooks-and-edit-ownership.md#8-what-a-hook-sees-and-may-inject)–[§11](0026-initialization-hooks-and-edit-ownership.md#11-names-in-hook-injected-code). The other rules of this record stay valid.

It amends [decision 0005](0005-milestone-1-grammar.md) (punctuation §7, tokens §8, the structural stage §10), [decision 0009](0009-compile-time-expressions.md) (compile-time contexts §5, transfer §8, evaluation §9), [decision 0010](0010-interpreter-and-host-interface.md) (values §2, a function's own errors §6, program errors §8), [decision 0013](0013-compile-time-blocks.md) (the grammar §1), [decision 0014](0014-transactions-and-compile-time-blocks.md) (provenance §1, blocks as actions §3, diagnostics of a failed block §7, the host's steps of `inject` §8) and [decision 0015](0015-capability-gate.md) (the argument of `read_env` §2, compile-time-only calls §5, diagnostics §10); see [§11](#11-amendments).

Rules marked **provisional** apply to Milestone 3a only. They are expected to be replaced or extended by the decisions of the features that need them (reflection and AST values in Milestone 3b, hygiene in Milestone 4), and must not be read as long-term language semantics.

Amended 2026-12-27 (by [decision 0027](0027-dependency-tracking-and-invalidation.md), [#382](https://github.com/mgerhold/backseat/issues/382), *accepted* 2026-12-27): "the code a block requested", whose diagnostics are kept ([§8](#8-order-and-visibility)), is the set of derived results that the run read, from its own dependency record, computed or reused; the kept diagnostics and their report are unchanged ([decision 0027 §9](0027-dependency-tracking-and-invalidation.md#9-kept-diagnostics)). The other rules of this record stay valid.

Amended 2026-12-29 (by [decision 0031](0031-milestone-4-plan.md), [#475](https://github.com/mgerhold/backseat/issues/475), *accepted* 2026-12-29): injected tokens are parsed with the operator set of the module where the code is inserted, not with the core environment, and operator, precedence and prelude declarations in injected code are rejected ([§5](#5-parsing-injected-tokens); [decision 0031 §10](0031-milestone-4-plan.md#10-generated-code-and-the-frozen-grammar)); hygiene comes through a marker on a name inside the literal, which binds it where the literal is written, while unmarked names keep resolving at the injection site ([§9](#9-resolution-at-the-injection-site); [decision 0031 §11](0031-milestone-4-plan.md#11-hygiene)). The other rules of this record stay valid.

Amended 2026-12-29 (by [decision 0034](0034-transformers-and-expansion.md), [#481](https://github.com/mgerhold/backseat/issues/481), *accepted* 2026-12-29): injected tokens are parsed with the **operator set of the insertion site** in every fragment (`parse_with_origins`, `parse_tokens`, `parse_members`); an operator, precedence or prelude declaration or an operator import in injected tokens is the new code `E0083` (a grammar declaration in generated code), which rejects the `inject` call; a name import in injected tokens stays `E0023` (not supported yet) ([§5](#5-parsing-injected-tokens); [decision 0034 §9](0034-transformers-and-expansion.md#9-generated-code)).

Amended 2026-12-29 (by [decision 0035](0035-hygiene-bound-names.md), [#482](https://github.com/mgerhold/backseat/issues/482), *accepted* 2026-12-29): hygiene is no longer provisional: a name or path marked `#name` inside a literal is resolved when the literal's enclosing body is checked, by the rules of the same name written there, and becomes one bound token that refers to that declaration wherever the code is inserted; unmarked names keep resolving at the injection site ([§9](#9-resolution-at-the-injection-site); [decision 0035 §3](0035-hygiene-bound-names.md#3-resolution), [decision 0035 §6](0035-hygiene-bound-names.md#6-the-bound-token)).

## Context

[Milestone 3a](../architecture/roadmap.md#51-milestone-3a--injection-transactions-and-the-capability-gate) lets a compile-time block among the declarations of a file inject declarations into the same file. The reference programs of [#189](https://github.com/mgerhold/backseat/issues/189) wrote the token sequence with the placeholder `⟨tokens⟩ … ⟨/tokens⟩`. With the spellings of this record they are:

```text
function main() ~> I32 {
    answer()
}

comptime {
    inject(`{ function answer() ~> I32 { 42 } }`);
}
```

```text
function emit() ~> Unit {
    inject(`{ function answer() ~> I32 { 42 } }`);
}

comptime {
    emit();
}

function main() ~> I32 { answer() }
```

Already decided:
- **Language design record [§15](../language/language-design-decisions.md#15-token-sequences-asts-and-generated-declarations):** compile-time code creates and combines token sequences; `inject(...)` is a compile-time-only function or intrinsic, not statement syntax; a helper's injections happen at the originating compile-time call site; duplicate declarations are errors; ordinary generated identifiers resolve at the injection site, explicitly bound identifiers preserve their generation-site referents (hygiene); one `comptime` block is one AST-edit transaction.
- **Decision 0005 §10:** the structural stage finds each body as an unresolved token group by counting `{` and `}`; the expression stage parses each group with the operator environment.
- **Decision 0013:** `comptime { … }` is an unnamed declaration of the file, named `comptime@L:C`; its contents are a compile-time context of expression statements; `Unit` and `unit`. It left open whether `inject` can generate a block.
- **Decision 0014:** the action "construct the program" runs every block of the input once, in source order, each in its own transaction; a block's body is checked at its start, and a block with errors of its own is not performed; helpers join the block's transaction; queries in a transaction read the store as it stands, and every edit advances an internal revision; only the run of a block may edit, anything else is refused with `Rejected`; `Host::inject(TokenSequenceHandle)` inserts after the block and its earlier injections; injected nodes have `Provenance::Injected`; errors in injected code are ordinary diagnostics, while a failed intrinsic rolls the block back; after the last block, ordinary analysis (including the evaluations of decision 0009) answers for the constructed program, and block bodies are not checked again.
- **Decision 0015:** intrinsics are names of the built-in scope, looked up after the declared functions; `inject` and `read_env` are compile-time-only; a call of one in a runtime context of a function reachable at runtime from `main` is `E0048`, checked statically on the complete program; an intrinsic call is a BIR terminator of its own (`TerminatorKind::Intrinsic`), which code generation lowers as a trap; `read_env` takes a token sequence holding one identifier; the code of a wrong argument type of an intrinsic is left to this record.

**Out of scope:** transactions and the journal ([#200](https://github.com/mgerhold/backseat/issues/200), decision 0014); capabilities ([#201](https://github.com/mgerhold/backseat/issues/201), decision 0015); reflection and AST values other than token sequences (Milestone 3b); operations on token sequences (concatenation, interpolation, inspection; Milestone 3b); hygiene and explicitly bound identifiers (Milestone 4); the formatting of token sequences ([#204](https://github.com/mgerhold/backseat/issues/204)); the dump formats of injected declarations ([#215](https://github.com/mgerhold/backseat/issues/215)); implementation.

## Decision

### Overview

| # | Question | Rule | Source |
| --- | --- | --- | --- |
| 1 | Literal | `` `{ … }` ``: two new two-character tokens, `` `{ `` and `` }` ``; contents are unparsed tokens, trivia included, with their spans; inner braces and nested literals must balance; the structural stage matches both kinds of delimiters by kind; a literal is an expression and may appear wherever an expression may | owner (before drafting: tokens, balancing, position), proposed (lexing details, matching, recovery) |
| 2 | Type and values | built-in compile-time-only type `TokenSequence` (provisional name); returned from functions, bound by `comptime let`, never transferred (`E0039`); the interpreter's value is a `TokenSequenceHandle` of a host-owned sequence; one handle per literal | owner (type, return, binding, no transfer, handle), proposed (handle per literal, BIR form, lowering) |
| 3 | `inject` | intrinsic of the built-in scope (decision 0015 §5): `inject(tokens: TokenSequence) ~> Unit`; the intrinsic terminator of decision 0015 §2 with `Intrinsic::Inject`; a runtime-reachable call is `E0048` (static); a call in any compile-time run other than a block's is refused (`E0049`, at execution) | 0014, 0015 (cited), owner (signature), proposed (`E0049`, argument type `E0012`) |
| 4 | What may be injected | one or more module-level function declarations per call; injected functions may contain `comptime` expressions and `comptime let`; no compile-time blocks (`E0023`); provenance: block, `inject` call and the tokens' spans | owner (before drafting, early comment), proposed (provenance field, codes) |
| 5 | Parsing | at the `inject` call, with the structural stage, the core operator environment and the expression stage, as a source file; tokens are not lexed again; syntax errors put the primary label in the literal, a label on the `inject` call, and fail the block | owner (before drafting), proposed (stages, all-or-nothing) |
| 6 | Duplicates | against every attached declaration (original and injected, earlier blocks and the same block) and within the call; `E0004` with the primary label on the injected name and a secondary label on the existing declaration; fails the block | owner (before drafting), proposed (reuse of `E0004`) |
| 7 | Originating call site | the block whose run is active; a helper's `inject` inserts at that block; helpers join its transaction | 0014 (cited) |
| 8 | Order and visibility | blocks run first, in source order; a block needs the names resolved in its body and, transitively, in every function whose BIR its run requests; a name injected only by a later block is `E0005` with a note, a label on the later block and a help; ordinary `comptime` expressions are evaluated in the constructed program after all blocks; then the namespace is order-independent | owner (before drafting), 0014 (cited), proposed (what is kept and when it is reported) |
| 9 | Resolution | names in injected code resolve in the file's namespace when the injected declaration is checked, as if written there; no hygiene | owner (planning) |
| 10 | Diagnostics | one new code, `E0049`; new messages or labels of `E0004`, `E0005`, `E0012`, `E0021`, `E0022`, `E0023`, `E0039`, `E0047` and `E0048` | owner (`E0005`, labels), proposed (rest) |

### 1. Token-sequence literals

#### Tokens

- **Two new tokens** (owner): a backtick immediately followed by `{` is the token **`` `{ ``**, which opens a literal; `}` immediately followed by a backtick is the token **`` }` ``**, which closes one. Their kind names are chosen by [#202](https://github.com/mgerhold/backseat/issues/202) (written `TokensOpen` and `TokensClose` here).
- **Longest match, left to right** (proposed): the lexer stays context-free. At a backtick it checks whether `{` follows; at a `}` it checks whether a backtick follows. No trivia may come between the two characters: `` ` { `` is ``Punct(`)``, whitespace and `{`.
  - `}` followed by a backtick is always `` }` ``, also where the `}` was meant to close a block: in `` `{ function f() ~> I32 { 42 }` `` the last `}` and the backtick form the closing token, and the body's `{` is unclosed ([matching](#matching-the-delimiters)). Another `}` before the closer, as in `` { 42 } }` ``, closes both.
  - `` }`{ `` is `` }` `` followed by `{`; ``` ``{ ``` is ``Punct(`)`` followed by `` `{ ``.
  - A backtick that is neither preceded by `}` nor followed by `{` stays a `Punct` (decision 0005 §7) and is rejected by the parser that meets it.
- **Compatibility:** the backtick was a `Punct` without meaning, so no valid program changes its meaning. Decision 0005 §7 names the fixed multi-character symbol tokens that a later user-defined operator cannot start with; `` `{ `` and `` }` `` join `~>`, `//` and `/*`.
- **Inside comments** the sequences have no meaning, as all tokens: `` `{ /* }` */ }` `` is one literal whose contents are a block comment, and in `` `{ // }` `` the line comment hides the closer.

#### Grammar

The grammar of [decision 0013 §1](0013-compile-time-blocks.md#grammar) gains:

```ebnf
primary        = INT | IDENT | "unit" | token_sequence ;
token_sequence = "`{" , token_group , "}`" ;   (* contents: unparsed tokens *)
```

`"`{"` and `"}`"` are the two tokens above; `token_group` is every token, trivia included, between the opener and the closer that matches it. A literal is an **atom** of the expression stage, like an integer literal; it takes no operator environment entry.

#### Matching the delimiters

The structural stage finds the end of a body or block group (decision 0005 §10). With literals, it matches two kinds of delimiters, `{ … }` and `` `{ … }` `` (proposed):

- It keeps a **stack** of open delimiters. `{` and `` `{ `` push.
- A **closing delimiter closes the innermost open delimiter of its own kind**: `}` closes the innermost `{`, `` }` `` the innermost `` `{ ``. Delimiters of the other kind opened after it are **unclosed**: each is reported as `E0022` ([§10](#10-diagnostics)) and ends there.
- A **`` }` `` without an open `` `{ ``** is an unexpected token (`E0021`) and closes the innermost `{` like a `}`, since it is almost always a `}` followed by a stray backtick.
- If the group ends at the end of the file, every delimiter still open is unclosed, as today for `{`.
- **Without literals nothing changes:** with one kind of delimiter, the innermost open `{` is the one that counting matches.
- **Parentheses are not matched** by the structural stage (decision 0005 §10), also not inside a literal: `` `{ ( }` `` is a valid literal whose tokens fail to parse when they are injected.
- **Balanced contents** (owner): braces inside a literal must balance, and nested literals are matched like any other: `` `{ function make() ~> TokenSequence { `{ x }` } }` `` is one literal that contains another.

The **expression stage** uses the same matching: where an expression may start and it finds `` `{ ``, it takes every token up to the matching `` }` `` as the literal's contents, without parsing them, and continues after the closer. Wherever a parsing stage skips or counts tokens for recovery (the stray tokens at the top level, an erroneous argument, the rest of a body), a literal counts as **one unit** whose contents are never inspected (proposed): `` `{ function f() ~> I32 { 1 } }` `` at the top level is one run of stray tokens, and no declaration is parsed from it. A delimiter problem that the structural stage reported is not reported again by the expression stage.

#### Contents, trivia and spans

- **Unparsed tokens** (owner): the CST keeps the tokens of a literal as tokens of the literal's node; the expression stage does not parse them. Node names are chosen by #202, the AST node by [#203](https://github.com/mgerhold/backseat/issues/203), which keeps the tokens with their kinds, texts and spans.
- **No compile-time context:** the contents of a literal are not part of the enclosing context. A `comptime` keyword inside a literal is not nested `comptime` (`E0037`), and none of the rules for bodies (statements, `let`, nested blocks) applies to them, because they are not parsed until they are injected ([§5](#5-parsing-injected-tokens)).
- **Trivia** (proposed): the sequence keeps its whitespace and comment tokens (decision 0005 §8: `Whitespace`, `LineComment`, `BlockComment`), with their spans, so that the CST stays lossless and a tool can show the literal as written. Trivia has **no meaning** for any consumer: `inject` parses with trivia between tokens as a file does, and "one identifier" of `read_env` (decision 0015 §2) means one token that is not trivia.
- **Spans** (owner): every token keeps its span in the source file. In Milestone 3a every token sequence is a literal, so every injected token has a source span.
- **Formatting** (Milestone 3a, [#204](https://github.com/mgerhold/backseat/issues/204)): the formatter lays out contents that parse as declarations without errors by the rules for a file, one level deeper than the line that opens the literal, and keeps any other contents as written; see the amendment of 2026-12-15 of [decision 0008 §4](0008-formatting-rules.md#4-function-declarations-and-bodies).
- **Lexical errors** inside a literal are reported by the lexer with the file, as everywhere. By the span rule of [decision 0010 §6](0010-interpreter-and-host-interface.md#6-checked-bir-per-function), they are errors of the function or block containing the literal, so a block that contains or calls such a literal is not performed or fails with `HasErrors`.

#### Position

- **Anywhere an expression may appear** (owner): as a tail expression, an expression statement, an argument, the operand of `comptime`, the initializer of `comptime let`, and in compile-time blocks. A helper `` function make() ~> TokenSequence { `{ … }` } `` is valid.
- A literal in code that the native program would execute is rejected statically ([§2](#2-the-type-tokensequence)).
- Where no expression may appear, `` `{ `` is an unexpected token (`E0021`), for example after a complete expression: `` f() `{ x }` ``.

### 2. The type `TokenSequence`

- **Type** (owner, provisional name): `TokenSequence` is a built-in type of the provisional built-in scope ([decision 0005 §5](0005-milestone-1-grammar.md#5-i32)), next to `I32`, `Unit` and the intrinsics of decision 0015 §5, looked up like them: a declared or injected function named `TokenSequence` takes precedence. A literal has type `TokenSequence`. Used as a value, the name is a type (`E0008`).
- **Compile-time-only** (owner): a value of type `TokenSequence` exists only during compile-time execution.
  - **Return:** a function may declare `~> TokenSequence` and return a literal or the result of another such function.
  - **Binding:** `comptime let tokens = make();` binds one in a function body. The binding is compile-time-only (decision 0009 §7), so it can be used in compile-time contexts only, for example `comptime let port = read_env(tokens);`; `inject(tokens)` in a runtime context is `E0038`.
  - **Transfer:** `comptime make()` in a runtime context is `E0039`, "cannot transfer a value of type `TokenSequence` to runtime"; only `I32` values can be transferred (decision 0009 §8, decision 0013 §4).
- **Compile-time-only functions** (owner; "involves" defined here, proposed): a function is compile-time-only if its **signature involves `TokenSequence`**: its declared return type is `TokenSequence`, or, once functions have parameters, the type of a parameter is. Containing a literal or calling `inject` does not make a function compile-time-only by itself (`emit` of the reference program returns `Unit`): such a function is an error only if the native program could execute the literal or call, as for `read_env`.
- **Runtime use is `E0048`** (owner), statically, on the complete program after all blocks have committed, with the runtime call graph of [decision 0015 §5](0015-capability-gate.md#5-intrinsics-and-criterion-11). The **compile-time-only operations** are:
  1. a call of a compile-time-only intrinsic (`inject`, `read_env`; decision 0015);
  2. a call of a compile-time-only function;
  3. a token-sequence literal.

  Each such operation in a runtime context of a function reachable at runtime is reported once, unless it lies in the argument list of another reported operation (`` inject(`{ … }`) `` is one diagnostic, on the call). The runtime call graph does not continue through a reported call, so the body of `make` is not reported again through `main → make` (proposed). The diagnostic is not one of the function's own errors (decision 0015 §5).
- **Interpreter** (owner): the interpreter sees a token sequence only as a **handle** to a host-owned object ([decision 0010 §2](0010-interpreter-and-host-interface.md#2-values), growth path), the `TokenSequenceHandle` of decision 0014 §8. Proposed representation, implemented by [#208](https://github.com/mgerhold/backseat/issues/208):

  ```rust
  // backseat-ir, re-exported by backseat-interpreter
  /// An opaque reference to a token sequence that the host owns.
  #[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
  pub struct TokenSequenceHandle(u32);

  pub enum Type     { /* … */ TokenSequence }
  pub enum Constant { /* … */ TokenSequence(TokenSequenceHandle) }
  pub enum Intrinsic { ReadEnv, Inject }

  // backseat-interpreter
  pub enum Value { /* … */ TokenSequence(TokenSequenceHandle) }
  ```

  - **One handle per literal** (proposed): when sema builds BIR, a literal becomes the constant `Constant::TokenSequence(handle)`. Sema keeps a table from handle to the literal's AST node. Since token sequences are immutable and Milestone 3a has no operation that creates one, a literal denotes the same sequence every time it is evaluated, and no host method creates or resolves a sequence for the interpreter. AST IDs are never reused, so the table only grows within a revision of the input and is not discarded by internal revisions: a frame that holds a constant from before an injection can still pass it to `inject` (decision 0014 §5).
  - *Milestone 3b* ([decision 0021 §7](0021-reflection.md#7-host-created-token-sequences)): one handle per literal holds for literals without splices. A literal with splices creates a new sequence at each evaluation (`Host::splice`), and `field_name` creates one per call; these host-created sequences are lists of tokens with their origins, and the table keeps them for the input revision.
  - The interpreter copies handles like other `Copy` values, never looks into them, and passes them to `Host::inject` and `Host::read_env`. The conversion between `Value` and `Constant` stays total (decision 0010 §2).
  - The BIR dump form of the constant is chosen by #208.
- **Native code** (proposed, extends the lowering rule of decision 0015 §5): `TokenSequence` has no runtime representation. Code generation lowers every function whose BIR contains a local, a constant or a return type of type `TokenSequence` with a body that only traps (`llvm.trap`, then `unreachable`), and a `TokenSequence` return type as `void`. Every intrinsic call has a token-sequence argument, so this covers the trap of decision 0015 §5. The functions keep their `FuncId`s and stay part of the program (decision 0010 §5); `E0048` guarantees that the native program never executes them. A function that calls such a function without involving the type itself (for example one that calls `port() ~> I32`, which calls `read_env`) is lowered normally.

### 3. `inject`

- **Name** (decision 0015 §5): `inject` is an intrinsic of the built-in scope, not a keyword. A declared or injected function named `inject` takes precedence; an unknown name such as `injekt(…)` is `E0005`; `inject` used as a value is `E0008` ("intrinsic `inject` is not a value").
- **Signature** (owner):

  ```text
  inject(tokens: TokenSequence) ~> Unit
  ```

  Arity is checked like a call of a declared function (`E0010`). A **wrong argument type** is `E0012`, "mismatched types: expected `TokenSequence`, found `I32`", labeled on the argument (proposed; it settles the code that decision 0015 §2 left open, also for `read_env`, [§10](#10-diagnostics)). The call has type `Unit` and its value is `unit`.
- **BIR** (decision 0015 §2): the intrinsic terminator with `Intrinsic::Inject`, for example `%0 = intrinsic inject(const tokens…) on_return bb1`. Executing it costs one step and pushes no frame; the interpreter calls `Host::inject(handle)` and stores `unit` in the destination. It is not a `Call`, and `inject` has no `FuncId`.
- **Compile-time only** (decisions 0014, 0015): it runs only during compile-time execution, and edits only during a **block's run**:
  - **At runtime:** a call reachable at runtime from `main` is `E0048`, statically on the complete program (decision 0015 §5). The function's BIR is still built.
  - **In another compile-time run:** a call executed by a `comptime` expression or a `comptime let` initializer, also one nested in a block's run (decision 0014 §8, step 1), is refused with `Refusal::Rejected`. Proposed: this is the new program error **`E0049`**, reported when the call is executed, at the evaluation's site with the call-stack labels of [decision 0010 §8](0010-interpreter-and-host-interface.md#8-errors); the evaluation fails as for `E0045`. The rule is dynamic because the host knows exactly which run it serves, and a static approximation of the compile-time call graph would add a second analysis for the same answer. Example: `comptime let done = emit();` in a function body.

### 4. What may be injected

- **Function declarations only** (owner): the tokens of one call contain **one or more module-level function declarations**, in the syntax of a source file. They are inserted in their order, after the block and after the declarations that the block injected before (decision 0014 §8).
- **Compile-time code inside** (owner): an injected function is an ordinary function. Its body may contain `comptime` expressions and `comptime let`, which are evaluated like those of any other function ([§8](#8-order-and-visibility)), and literals, including calls of `inject`, which only a later block's run can execute.
- **No compile-time blocks** (owner, provisional): a `comptime { … }` among the injected declarations is "not supported yet" (`E0023`). A generated block would have no source position for its name `comptime@L:C`, and the action of decision 0014 never runs an injected block.
- **No empty injection** (proposed, following "one or more"): tokens without a declaration (empty, or only trivia) are `E0021`, "expected `function`, found the end of the token sequence", labeled on the closer `` }` ``. Other tokens at the top level are the stray tokens of decision 0013 §1 (`E0021`, "expected `function` or `comptime`, found `42`").
- *Milestone 3b* ([decision 0021 §8](0021-reflection.md#8-provenance-of-spliced-tokens), [decision 0021 §11](0021-reflection.md#11-injection-into-a-class), [decision 0021 §13](0021-reflection.md#13-injected-classes)): at the module level, `inject` may also generate classes; in a class-level block it generates fields and static functions, parsed as class members, and an empty injection there is ``expected a member, found the end of the token sequence``. The module-level message becomes ``expected a declaration, found the end of the token sequence``, help ``inject one or more declarations`` (changed by the implementing task). `Provenance::Injected::span` follows the token origins of [decision 0021 §8](0021-reflection.md#8-provenance-of-spliced-tokens).
- **Provenance** (decision 0014 §1; the call is proposed here): every node of an injected declaration, the declaration included, has

  ```rust
  Provenance::Injected {
      /// The originating block (decision 0014 §1).
      block: ComptimeBlockId,
      /// The span of the `inject` call that injected the node, also when
      /// the call is in a helper (new).
      call: Span,
      /// The span of the node's tokens inside the literal (decision 0014 §1).
      span: Option<Span>,
  }
  ```

  Together these name the block, the `inject` call and the literal that the tokens come from. `span` is always `Some` in Milestone 3a ([§1](#contents-trivia-and-spans)); `None` stays for sequences without source text (Milestone 3b). The call is needed for the label "injected here" in diagnostics about injected code ([§10](#10-diagnostics)): with a helper, the block alone does not say which call injected a declaration.

### 5. Parsing injected tokens

- **When** (owner): when the host serves the `inject` call, during the block's run.
- **Stages** (proposed): the tokens of the sequence, as lexed with the file, are parsed as a **source file**: the structural stage (decision 0005 §10, as amended by decision 0013 and [§1](#matching-the-delimiters)), the **core operator environment** (stage 2), and the expression stage. The tokens are not lexed again, because they have been lexed with the file and their lexical errors are reported there. The resulting CST is lowered into the program store with `Provenance::Injected`. The entry point that parses a slice of tokens is chosen by #202 and [#210](https://github.com/mgerhold/backseat/issues/210).
- **Syntax errors** (owner): each syntax diagnostic of the stages keeps its code and message (`E0021`–`E0025`, `E0037`), with the **primary label at the offending token inside the literal** (the tokens keep their spans) and a secondary label on the **`inject` call**, "these tokens are injected here", followed by the call-stack labels and the site label of decision 0015 §10 (the block's `comptime`). The recovery rules of the stages apply as for a file, so at most one problem is reported per header and per body.
- **Failure** (owner): any syntax error, an injected block or an empty sequence makes the host refuse the call with `Refusal::Rejected`. The block fails and rolls back its transaction (decision 0014 §7).
- **All or nothing** (proposed): the host checks the whole sequence (syntax, blocks, emptiness, then duplicates, [§6](#6-duplicates)) before it inserts anything, and reports every problem it finds in the first failing check. A call either inserts all its declarations or none.
- **Not the function's own errors** (proposed clarification of decision 0014 §7): these diagnostics belong to the block's outcome, not to the file's syntax diagnostics. The span rule of decision 0010 §6 applies only to the diagnostics of the file's parse, so a syntax error reported inside the literal in `emit` does not make `emit` erroneous.
- *Milestone 4* (accepted 2026-12-29, [decision 0031 §10](0031-milestone-4-plan.md#10-generated-code-and-the-frozen-grammar)): the operator stage uses the **operator set of the insertion site** (owner Q9 on #475), as names resolve there; operator, precedence-group and prelude declarations in injected code are rejected with a new diagnostic, because a module's grammar is fixed after the early phase.
  *Amended 2026-12-29 (by [decision 0034 §9](0034-transformers-and-expansion.md#9-generated-code), #481, accepted 2026-12-29):* decided by record 0034: the operator set of the insertion site is used in every fragment, also for class members; the rejected shapes are operator, precedence and prelude declarations and operator imports, with the code `E0083` (a grammar declaration in generated code), which takes precedence over `E0021` and `E0023` and rejects the call as a whole.

### 6. Duplicates

- **Rule** (owner): an injected function whose name is already declared is an error. "Already declared" means a function **attached** to the file root when the call is served: an original declaration (before or after the block in the file), a function injected by an earlier block, or one injected earlier by the same block. Detached declarations of a rolled-back block are not part of the program and don't count. Two functions with the same name in **one call** are duplicates as well.
- **Code** (proposed): `E0004`, the existing code of a function defined more than once, with its message ``function `answer` is defined more than once``. The fix is the same.
- **Labels** (owner): the primary label is on the **injected name** inside the literal, "injected again here"; a secondary label is on the **existing declaration's name**, "first defined here" (for an injected one, at its provenance span; within one call, the first of the two). As for syntax errors, a label on the `inject` call, the call-stack labels and the site label follow.
- **Failure** (owner): the host refuses with `Rejected`, and the block rolls back (decision 0014 §7). A name of the built-in scope (`I32`, `Unit`, `TokenSequence`, `inject`, `read_env`) is not a duplicate: an injected function with such a name takes precedence (decision 0005 §5, decision 0015 §5).
- **Original duplicates** stay as before: two original declarations of the same name are reported by name resolution (`E0004`) and don't fail a block.
- *Milestone 3b* ([decision 0021 §12](0021-reflection.md#12-duplicates-in-a-class)): inside a class, an injection is checked only against the members introduced so far; a member written after the block that repeats an injected name is the duplicate (`E0004`), not the injection.
- *Amended 2026-12-24* (owner, [#336](https://github.com/mgerhold/backseat/issues/336) (5)): one rule labels every `E0004` ([decision 0021 §12](0021-reflection.md#12-duplicates-in-a-class), "Labels"), replacing the labels above: the primary label is "declared again here", or "injected again here" for an injected duplicate; the secondary label is "first injected here" (with "injected here" on its `inject` call) if the first declaration was injected, otherwise "first declared here" for fields and parameters and "first defined here" for functions and classes.

### 7. Originating call site

As decided by decision 0014 §8 and the language design record §15 (cited):
- The **originating call site** is the compile-time block whose run the host serves. It is not an argument of `inject`.
- A helper called by the block, directly or through other functions, runs in the block's interpreter run and **joins its transaction**; its `inject` inserts after the block, not inside or after the helper (criterion 2).
- A run that is not a block's run cannot inject (`E0049` at execution, `E0048` statically at runtime, [§3](#3-inject)).

### 8. Order and visibility

**Blocks first** (owner, decision 0014 §3): all blocks of the input run first, in source order, each in its own transaction. Each block sees the original declarations plus what earlier blocks, and its own run so far, injected.

**What a block needs** (owner; precise form proposed):
- the names resolved in its **body**, which is checked once at the block's start (decision 0014 §3); and
- transitively, the names resolved while the run **builds the checked BIR of a function**: every function the run calls (directly or through other functions), and the functions called by the evaluations of `comptime` expressions in their bodies. Each is checked when the run first requests it, in the program as it stands at that point (decision 0014 §5).

A name that is not declared at that point is `E0005`. In the body, the block is not performed; in a function, the function has errors, the run's request fails with `HasErrors`, and the block fails and rolls back (decision 0014 §7). Within a block, order matters as well: `inject(… function a …); a();` in a block's body is `E0005`, because the body is checked before it runs, while a helper called after the `inject` sees `a`.

**A name injected only by a later block** (owner): the error is the ordinary **`E0005`** at the use, with
- the note ``injected only by a later compile-time block; blocks run in source order``,
- a secondary label on that later block's `comptime` keyword, ``injected by this later compile-time block`` (label text proposed),
- the help ``move that block before this one``.

How it is found and reported (proposed, amends decision 0014 §3 and §7):
- **Kept:** the outcome of a block that is not performed or fails keeps every `E0005` from the check of its body (decision 0014 already keeps these) and from the checks of the functions whose BIR its run requested.
- **After the last block**, each kept `E0005` is resolved again in the constructed program:
  - If the name now denotes a function **injected by a later block**, the diagnostic is reported with the note, the label and the help above. If the use is in a function rather than in the block's body, a further secondary label on the failing block's `comptime` reads ``needed when this compile-time block runs`` (proposed), since the final analysis checks that function without error.
  - Otherwise, a kept diagnostic from the block's body is reported unchanged, and one from a function is dropped, because the final analysis reports it at the same place. Diagnostics about detached declarations stay as decided by decision 0014 §7.
- The note is given only for names that a later block's committed injections declare. A name that a later block would have injected but rolled back is a plain `E0005`.

**Ordinary `comptime` expressions** (owner): the `comptime` expressions and `comptime let` initializers of function bodies (decision 0009) are evaluated **in the constructed program**, after every block has committed (decision 0014 §3), so the order of functions and blocks does not matter for them. If a block's run calls a function, that function's evaluations run during the block, in the state at that point, as part of building its BIR; their results are transaction-local and discarded at the end of the transaction (decision 0014 §5). The constructed program evaluates them again, and its results are the ones the program uses (amends the "exactly once per compilation" of [decision 0009 §9](0009-compile-time-expressions.md#9-evaluation); the read log of decision 0015 §6 keeps both evaluations' reads consistent).

**After all blocks** (owner, decision 0014 §3): the namespace of the constructed program is order-independent: every ordinary declaration, original or injected, sees every attached function, wherever it is in the file. `main` may come before the block that injects `answer` (criterion 1).

*Milestone 3b* ([decision 0021 §14](0021-reflection.md#14-names-that-are-not-introduced-yet)): the kept diagnostics also include `E0006` and `E0059`, and those of field types fixed during construction. A static function injected by a later block of the class gets the same note, label and help for `E0059`; one written after the block gets the help ``move it before the block``.

### 9. Resolution at the injection site

- **Injection site** (owner, planning): the names in injected code resolve in the **namespace of the file** into which the declaration is inserted, under the visibility rules of [§8](#8-order-and-visibility), exactly as if the declaration had been written there by hand: first the bindings in scope in its own body, then the functions of the file, then the built-in scope (decision 0009 §6).
- **When:** names are resolved when the injected declaration is checked (in a later block's run, or in the constructed program), not when it is injected. `inject` itself resolves no names; it only parses and checks duplicates.
- **No hygiene** (owner, Milestone 4): a generated identifier is never bound to a referent at the generation site. A literal's tokens are constant; there is no interpolation in Milestone 3a, so a binding of the function that contains the literal (for example a `comptime let` in `emit`) can't be referred to by the injected code. An injected name that equals a name of the file or of the built-in scope means what that name means there.
- *Milestone 4* (accepted 2026-12-29, [decision 0031 §11](0031-milestone-4-plan.md#11-hygiene); final text 2026-12-29 by [decision 0035 §3](0035-hygiene-bound-names.md#3-resolution), *accepted* 2026-12-29): a name or path marked `#name` inside the literal is resolved where the literal is written, statically, when the literal's enclosing body is checked (owner Q1 on #482), and becomes one bound token that refers to that declaration wherever the code is inserted (owner Q10 on #475); functions, extern functions, static functions, classes and intrinsics can be bound, also non-exported ones. Unmarked names keep the rule above; it is no longer provisional, since hygiene comes through the marker ([decision 0035 §6](0035-hygiene-bound-names.md#6-the-bound-token)).

### 10. Diagnostics

**One new code** (proposed): `E0049`, after the codes of decision 0015. Every other error has the kind of fix of an existing code, and codes are grouped by cause ([development §6.1](../architecture/development.md#61-diagnostic-codes)). As in decisions 0009, 0013 and 0015, message texts are initial wordings that the implementation may refine; the code, the stage and the primary label position are what this record decides. Development §6.1 lists `E0049`, and the changed descriptions of `E0004`, `E0012`, `E0021`, `E0022`, `E0023` and `E0048`, when the implementing task adds them, as for `E0045`–`E0048` (decision 0015 §10).

"Injection labels" below means: a secondary label on the `inject` call, "these tokens are injected here" (or "injected here" for `E0004`); the call-stack labels of decision 0010 §8, "in `emit`, called here"; and the site label of decision 0015 §10 on the block's `comptime`, "evaluated at compile time here".

| Code | Stage | Problem | Message | Primary label | Further labels, note, help | Example |
| --- | --- | --- | --- | --- | --- | --- |
| `E0022` | syntax (#202) | unclosed literal | `unclosed token sequence` | the `` `{ ``: this `` `{ `` is never closed | help: add `` }` `` to close the token sequence | the body `` { inject(`{ function f() ~> I32 { 1 } ); } `` in a block; the body's `}` closes the block, label on the `` `{ `` |
| `E0022` | syntax (#202) | `{` inside a literal closed by `` }` `` (newly applies) | ``unclosed `{` `` | the `{`: ``this `{` is never closed`` | help: ``a `}` directly followed by a backtick closes the token sequence; add another `}` before it to close the block first`` | ``` `` `{ function f() ~> I32 { 42 }` `` ```, label on the body's `{` |
| `E0021` | syntax (#202) | `` }` `` without an open literal | unexpected `` }` `` | the `` }` ``: "no token sequence is open here" | help: ``to close a block, write `}` without a backtick`` | `` function main() ~> I32 { 42 }` ``, label at 1:29 |
| `E0021` | syntax (#202) | literal where no expression may appear (newly applies) | expected `;` or `}`, found `` `{ `` | the `` `{ `` | as for other tokens | `` function main() ~> I32 { f() `{ x }` } ``, label on the `` `{ `` |
| `E0021`–`E0025`, `E0037` | injection (#210) | syntax error in injected tokens | the stage's message, e.g. ``expected `~>`, found `I32` `` | the offending token inside the literal, the stage's label | injection labels | [Examples](#a-syntax-error-in-injected-tokens) |
| `E0021` | injection (#210) | no declaration in the injected tokens | ``expected `function`, found the end of the token sequence`` | the closer `` }` ``: ``expected `function` `` | injection labels; help: ``inject one or more function declarations`` | ``comptime { inject(`{ }`); }``, label on `` }` `` |
| `E0023` | injection (#210) | injected compile-time block | `injecting compile-time blocks is not supported yet` | the injected `comptime`: "not supported yet" | injection labels; help: `call the block's code from the injecting block instead` | ``comptime { inject(`{ comptime { } }`); }`` |
| `E0004` | injection (#210) | injected function already declared | ``function `answer` is defined more than once`` | the injected name: "injected again here" | the existing name: "first defined here"; injection labels | [Examples](#a-duplicate) |
| `E0005` | semantic, after the last block (#210) | name injected only by a later block (labels added) | ``cannot find `answer` in this file`` | the name | the later block's `comptime`: "injected by this later compile-time block"; if the use is in a function, the failing block's `comptime`: "needed when this compile-time block runs"; note: ``injected only by a later compile-time block; blocks run in source order``; help: ``move that block before this one`` | [Examples](#a-name-injected-by-a-later-block) |
| `E0012` | semantic (#208) | argument of an intrinsic of the wrong type (meaning extended) | ``mismatched types: expected `TokenSequence`, found `I32` `` | the argument: ``expected `TokenSequence` `` | note: ``the parameter of `inject` has type `TokenSequence` `` | ``comptime { inject(42); }``, label at 1:19 |
| `E0039` | semantic (#208) | transfer of a token sequence (newly applies) | ``cannot transfer a value of type `TokenSequence` to runtime`` | the `comptime` expression: "evaluated at compile time" | note as today | ``function main() ~> I32 { comptime make(); 0 }`` |
| `E0048` | semantic, after all blocks (#208, extends #213) | call of a compile-time-only function reachable at runtime | `` `make` can only be called at compile time `` | the call: "called at runtime here" | as decision 0015 §10 (chain labels, note on the chain, help); note: `` `make` returns a `TokenSequence`, which exists only at compile time `` | [Examples](#runtime-use) |
| `E0048` | semantic, after all blocks (#208) | literal reachable at runtime | `a token sequence can only be created at compile time` | the literal: "created at runtime here" | chain labels and note as decision 0015 §10; help: ``create it in a function that only compile-time code calls`` | ``function main() ~> I32 { `{ x }`; 0 }`` |
| `E0049` | semantic, evaluation (#210) | `inject` executed by a run that is not a block's | `` `inject` can only be called while a compile-time block runs `` | the `inject` call: "called outside a compile-time block" | call-stack labels; the site: "evaluated at compile time here"; note: ``only compile-time blocks among the declarations can inject declarations; `comptime` expressions and `comptime let` cannot``; help: ``call it from a `comptime { … }` block`` | [Examples](#inject-outside-a-block) |
| `E0047` | semantic, evaluation (#213) | argument of `read_env` (help spelled) | as decision 0015 | as decision 0015 | help: write the name as the only token: `` read_env(`{ PORT }`) `` | |

- **No diagnostic of their own:** a block that fails through `HasErrors` (an injected or called function with errors) reports nothing at the block (decision 0014 §7); the cause is reported where it is, or kept as in [§8](#8-order-and-visibility).
- **Cascades** (decision 0014 §7): after a block rolls back, a use of a name it would have injected is a plain `E0005`, reported by the final analysis.
- **Errors in injected code** that are not syntax errors or duplicates (types, arity, unknown names, evaluation failures) are ordinary diagnostics of the constructed program, labeled by provenance at the tokens inside the literal (decision 0014 §7). The secondary label "injected by this compile-time block" on the block (decision 0014 §7) is joined by "injected here" on the `inject` call from `Provenance::Injected::call` (proposed).

### 11. Amendments

Each amended record gets a dated note in its Status and short notes in the amended sections, marked *Milestone 3a*.

- **[Decision 0005](0005-milestone-1-grammar.md):** §7 (`` `{ `` and `` }` `` are tokens; the backtick otherwise stays a `Punct`), §8 (the token table), §10 (the structural stage matches both kinds of delimiters by kind; literals are units for recovery), §5 (the built-in scope gains `TokenSequence`).
- **[Decision 0009](0009-compile-time-expressions.md):** §5 (the contents of a literal are not part of any context), §8 (`TokenSequence` values can be bound and are not transferable), §9 (an evaluation can also run during a block's run; the constructed program evaluates it again and uses that result).
- **[Decision 0010](0010-interpreter-and-host-interface.md):** §2 (`Value::TokenSequence(TokenSequenceHandle)` and `Constant::TokenSequence`), §6 (the diagnostics of a failed injection are not syntax diagnostics of the file), §8 (the program errors of a rejected injection and `E0049`).
- **[Decision 0013](0013-compile-time-blocks.md):** §1 (the grammar gains `token_sequence`; `inject` cannot generate a block).
- **[Decision 0014](0014-transactions-and-compile-time-blocks.md):** §1 (`Provenance::Injected` gains `call`), §3 and §7 (kept `E0005` diagnostics and their report after the last block), §8 (the host's step 2: parsing, blocks, emptiness, duplicates; all or nothing; `E0049` for step 1).
- **[Decision 0015](0015-capability-gate.md):** §2 (`⟨Tokens⟩` is `TokenSequence`, the literal is spelled `` `{ … }` ``, trivia is defined here, a wrong argument type is `E0012`, `Intrinsic::Inject`), §5 (`E0048` covers compile-time-only functions and literals; the trap lowering covers functions involving `TokenSequence`), §10 (spelled examples and the help of `E0047`).
- **[Language design record](../language/language-design-decisions.md):** §15 and §25.2 point to this record.

### Examples

#### Reference program `examples/inject-answer.bs`

```text
function main() ~> I32 {
    answer()
}

comptime {
    inject(`{ function answer() ~> I32 { 42 } }`);
}
```

1. **Lexer:** line 6 contains `` `{ `` at 6:12 and `` }` `` at 6:47; between them, the tokens of `function answer() ~> I32 { 42 }` with their trivia.
2. **Structural stage:** the block at 5:1 opens its group with `{`. In it, `` `{ `` pushes, the body `{` at 6:40 pushes, the `}` at 6:45 closes it, the `` }` `` closes the literal, and the `}` at 7:1 closes the block.
3. **Expression stage:** the block's group is one expression statement: the call of `inject` with one argument, the literal 6:12–6:48, whose contents stay unparsed.
4. **Construction** (decision 0014 §3): the input root is `[main, comptime@5:1]`. The block's body is checked: `inject` resolves to the intrinsic, the argument has type `TokenSequence`, the call `Unit`. Its unit is `bb0: %0 = intrinsic inject(const tokens…) on_return bb1`, `bb1: return`.
5. **Run:** the interpreter executes the terminator and calls `Host::inject(handle)`. The host serves the block's run with only the block on the active stack, resolves the handle to the literal, and parses its tokens as a source file: one function `answer`, no syntax error, no block, no duplicate. It lowers it with `Injected { block: comptime@5:1, call: <6:5–6:49>, span: <6:15–6:45> }` and inserts it after the block: `[main, comptime@5:1, answer]`. The internal revision advances; the terminator stores `unit`. The block commits.
6. **Constructed program:** `main`'s `answer()` resolves to the injected function. `E0048`: the runtime call graph is `main → answer`, which contain no compile-time-only operation (the literal is in the block, which is not a function). No function involves `TokenSequence`. The program builds and exits with 42.

#### Reference program `examples/inject-helper.bs`

```text
function emit() ~> Unit {
    inject(`{ function answer() ~> I32 { 42 } }`);
}

comptime {
    emit();
}

function main() ~> I32 { answer() }
```

The block at 5:1 calls `emit`. Its run requests `emit`'s BIR, which contains the constant of the literal at 2:12 and the intrinsic terminator. The `inject` in `emit` is served by the block's host, so `answer` is inserted after the block (`[emit, comptime@5:1, answer, main]`) with `block: comptime@5:1` and `call` the span of the call at 2:5. In the constructed program, `emit` is not reachable at runtime (`main → answer`), so its literal and call are not `E0048`. Code generation lowers `emit` with a trapping body, because its BIR contains a `TokenSequence` constant. The program exits with 42.

#### A syntax error in injected tokens

```text
function emit() ~> Unit {
    inject(`{ function answer() I32 { 42 } }`);
}

comptime {
    emit();
}
```

The host parses the tokens; the structural stage reports ``expected `~>`, found `I32` `` (`E0021`). The host refuses the call with `Rejected`, and the block rolls back (nothing was inserted). Diagnostic: primary label at 2:33 on `I32`, "expected `~>`"; "these tokens are injected here" at 2:5; "in `emit`, called here" at 6:5; "evaluated at compile time here" at 5:1. `emit` itself has no error.

#### A duplicate

```text
function answer() ~> I32 { 42 }

comptime {
    inject(`{ function helper() ~> I32 { 1 } }`);
    inject(`{ function answer() ~> I32 { 7 } }`);
}

function main() ~> I32 { helper() }
```

The first call inserts `helper`. The second parses `answer`, finds the original `answer` attached and refuses: `E0004`, primary label at 5:24 on the injected `answer`, "injected again here"; "first defined here" at 1:10; "injected here" at 5:5; "evaluated at compile time here" at 3:1. The block rolls back and detaches `helper` (decision 0014 §2). The final analysis reports a plain `E0005` for `helper` at 8:26.

#### A name injected by a later block

```text
function main() ~> I32 { answer() }

comptime {
    show();
}

function show() ~> Unit {
    answer();
}

comptime {
    inject(`{ function answer() ~> I32 { 42 } }`);
}
```

1. `comptime@3:1` is checked (`show` is declared) and runs. Its run requests `show`'s BIR; `answer` is not declared yet, so the check of `show` reports `E0005` at 8:5, the request fails with `HasErrors`, and the block fails and rolls back. Its outcome keeps the `E0005`.
2. `comptime@11:1` injects `answer` and commits.
3. In the constructed program, `answer` resolves to the function injected by `comptime@11:1`, a later block. The kept diagnostic is reported: `E0005` ``cannot find `answer` in this file`` at 8:5; "injected by this later compile-time block" at 11:1; "needed when this compile-time block runs" at 3:1; the note and the help ``move that block before this one``. `show` and `main` have no other error, but the program has one and is not built.

If the use is in the block's body (`comptime { later(); }` before `` comptime { inject(`{ function later() ~> Unit { } }`); } ``), the first block is not performed (decision 0014 §3), and its `E0005` at 1:12 gets the note, the label on the second block and the help.

#### Runtime use

```text
function make() ~> TokenSequence {
    `{ function answer() ~> I32 { 42 } }`
}

function main() ~> I32 {
    make();
    0
}
```

`make` is compile-time-only (it returns `TokenSequence`), and `main` calls it in a runtime context: `E0048` `` `make` can only be called at compile time `` at 6:5, with the note that `make` returns a `TokenSequence`. The call graph does not continue into `make`, so its literal is not reported again. In a block, `comptime { inject(make()); }`, the same `make` is valid.

#### `inject` outside a block

```text
function emit() ~> Unit {
    inject(`{ function answer() ~> I32 { 42 } }`);
}

function main() ~> I32 {
    comptime let done = emit();
    0
}
```

The initializer is an evaluation, not a block's run. The host refuses the `inject` call with `Rejected`: `E0049` with the primary label at 2:5, "in `emit`, called here" at 6:25, and the site at 6:5. The evaluation fails, so `main` has no BIR, and the program is not built. `emit` is not reachable at runtime, so `E0048` is not reported.

## Alternatives

- **Delimiter:**
  - **`quote { … }`**, a keyword followed by a block (as in Rust's `quote!` or Julia's `quote`). Familiar, but it reserves a word, and `quote` followed by a body could not be told from a call of a function named `quote` without a keyword. Rejected by the owner.
  - **`tokens { … }`.** The same as `quote`, with a word that is a likely variable name. Rejected by the owner.
  - **`~{ … }~`.** Reuses the tilde of `~>`, but `~` is a candidate operator character, and `}~` followed by `>` would interact with `~>`. Rejected by the owner in favor of the backtick, which is unused.
  - **A backtick as a token of its own**, with the parser combining `` ` `` and `{`. It would let trivia come between the two characters, and the lexer could not tell where a literal ends. The owner chose dedicated two-character tokens.
  - **A string-like literal** (`` `…` `` as raw text, lexed when injected). It would lose the token spans and lexical errors at their place, and the structural stage could not balance braces in it. Not chosen: the owner's preference is a quoted token group.
- **Matching:**
  - **One counter for both kinds** (`{` and `` `{ `` increment, `}` and `` }` `` decrement). Simpler, but `` `{ } }` `` would end a literal at the wrong token, and a missing `` }` `` would swallow the rest of the file.
  - **A closer that closes whatever is innermost.** Also simple, but a missing `` }` `` would make the body's `}` close the literal, and the body would extend to the end of the file. Matching by kind keeps the damage inside the body.
  - **Literals at the top level parsed as stray tokens up to the next `function`.** It would parse declarations out of a misplaced literal. Skipping it as a unit is proposed.
- **Trivia dropped from the sequence.** A smaller value, but the CST would no longer be lossless at the literal, and a tool could not show the literal as written. Consumers ignore trivia anyway.
- **Type:**
  - **A literal-only type** (literals usable only as the direct argument of `inject`, no named type). Smaller, but a helper could not return a sequence. Rejected by the owner: `TokenSequence` can be returned and bound.
  - **Literals only in compile-time contexts.** It would reject `make` and the literal in `emit`, whose body is a runtime context. Rejected by the owner: literals may appear anywhere, and runtime use is `E0048`.
  - **Rejecting every function that involves `TokenSequence` at runtime by an own error of the function.** It would make a block unable to call such a function. `E0048` (decision 0015 §5) only rejects what the native program would execute.
  - **A runtime representation of `TokenSequence`** in native code (a pointer or an integer handle). It would let code generation lower bodies that use it, but nothing at runtime could use the value, and `E0048` already guarantees that these bodies never run. Trapping is the rule of decision 0015 §5 for intrinsic calls.
  - **A host method that creates a sequence at each evaluation of a literal.** More general, and needed once sequences are computed (Milestone 3b), but in Milestone 3a every sequence is a literal, so a handle per literal is enough and needs no new host method.
- **`inject`:**
  - **One function per call.** Simpler to label, but two declarations that belong together would need two literals. Rejected by the owner.
  - **No `comptime` in injected code.** It would avoid evaluations in injected functions, but the evaluation in the constructed program needs no special case for them. Rejected by the owner.
  - **Injected compile-time blocks.** A generated block has no source position for `comptime@L:C`, and decision 0014 never runs an injected block. Rejected by the owner (early comment).
  - **An empty injection as a no-op.** Harmless, but the owner's rule is "one or more", and an empty sequence is more likely a mistake. Proposed as an error; allowing it later is not breaking.
  - **A static check of `inject` in evaluations** (reject a `comptime` expression whose compile-time call graph reaches `inject`). It would report errors without running code, but it needs a second call-graph analysis whose answer the host has exactly when it serves the call.
  - **Reusing `E0048` for a call in an evaluation.** Related, but the fix differs: move the call into a block, not out of runtime code.
  - **A new code for a wrong argument type.** `E0012` already reports "mismatched types" for the return type; the fix is the same kind.
- **Parsing:**
  - **Primary label on the `inject` call** for syntax errors in the tokens. Simpler, but it hides the offending token, which has a span. Rejected by the owner: the primary label is in the literal.
  - **Parsing at the literal** (as part of the file's parse). It would report errors without running the block, but a sequence that is not injected need not be a declaration (`read_env` takes one identifier), and the owner's preference keeps the contents unparsed.
  - **Inserting the valid declarations of a call and reporting the rest.** Partial results would depend on the order of checks; the block rolls back anyway.
- **Duplicates:**
  - **The last injection wins** (replacing the earlier declaration). Convenient for generators, but decided against by the language design record §15: duplicates are errors.
  - **Reporting duplicates in the final analysis** instead of failing the block. It would keep the block's other injections, but the owner decided that a duplicate fails the block.
- **Order and visibility:**
  - **A new code for a name injected by a later block.** Precise, but the fix is the same as for any unknown name, and the note says why. Rejected by the owner: `E0005` with a note.
  - **Interleaved evaluation**, evaluating the `comptime` expressions of the functions between the blocks that precede them. It would make the result of an evaluation depend on its position relative to blocks. Rejected by the owner: they are evaluated after all blocks.
  - **Running blocks until a fixpoint** (retrying failed blocks after later blocks). It would accept blocks in any order, but runs effectful code repeatedly, against "never replayed" (decision 0014 §3).
- **Hygiene in Milestone 3a.** It needs explicitly bound identifiers, which are Milestone 4's (owner, planning).

## Consequences

- **[#202](https://github.com/mgerhold/backseat/issues/202)** adds the tokens `` `{ `` and `` }` `` to the lexer, the matching by kind with its recovery to the structural stage, the literal atom to the expression stage, and the syntax diagnostics of [§10](#10-diagnostics) (`E0021`, `E0022`); it provides the entry point that parses a token slice for #210, and updates the comment of the fixture `tests/codegen/keyword-like-names` only if needed (no keyword is added).
- **[#203](https://github.com/mgerhold/backseat/issues/203)** adds the literal node with its tokens and spans, and the AST dump of it.
- **[#204](https://github.com/mgerhold/backseat/issues/204)** decides how the contents of a literal are formatted (amendment of 2026-12-15 of [decision 0008](0008-formatting-rules.md)).
- **[#208](https://github.com/mgerhold/backseat/issues/208)** adds `TokenSequence` to the built-in scope and to typing, `TokenSequenceHandle`, `Type::TokenSequence`, `Constant::TokenSequence` and `Value::TokenSequence`, the handle table in sema, the trapping lowering, `E0012` for arguments, `E0039` for transfers and the extension of `E0048` (on top of #213). *Order reversed* (owner, [#208](https://github.com/mgerhold/backseat/issues/208), comment "Owner preferences (before starting)", 2026-12-15): #208 builds the runtime call graph of decision 0015 §5 and `E0048` for compile-time-only functions and literals, together with the trap lowering, and lists `E0048` in development §6.1; #213 then only adds the calls of `read_env` and `inject` as further compile-time-only operations. No intrinsic exists yet in #208, so `E0012` for the argument of an intrinsic comes with the intrinsics (#210, #213). The BIR dump form of the constant chosen by #208 is `const tokens0` (the handle's number in source order).
- **[#209](https://github.com/mgerhold/backseat/issues/209)** keeps the `E0005` diagnostics of a failed block's function checks in its outcome.
- **[#210](https://github.com/mgerhold/backseat/issues/210)** implements `Intrinsic::Inject` and the host's steps: `E0049`, parsing with the three stages, injected blocks, empty sequences, duplicates, all or nothing, `Provenance::Injected::call`, the injection labels, and the report of kept `E0005` diagnostics after the last block; it lists `E0049` in development §6.1.
- **[#213](https://github.com/mgerhold/backseat/issues/213)** uses `` `{ PORT }` `` and the trivia rule for `read_env`, and `E0012` for its argument type.
- **[#215](https://github.com/mgerhold/backseat/issues/215)** shows `Provenance::Injected`, including the call, in the dumps.
- **[#216](https://github.com/mgerhold/backseat/issues/216)** adds fixtures for the reference programs and the negative cases of [Examples](#examples).
- **Documentation:** the amended records carry notes; the language design record §15 and §25.2 point here; the crate documentation of `backseat-syntax`, `backseat-ast` and `backseat-sema` is updated by the implementing tasks.
- **Later:** operations on token sequences, sequences without source text (`span: None`), hygiene, injected blocks and other declaration kinds each extend these rules; none of them changes the meaning of a program that compiles under this record.
