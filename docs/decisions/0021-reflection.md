# 0021 — Reflection (Milestone 3b)

## Status

*Accepted* (approved by the project owner, 2026-12-22, [#320](https://github.com/mgerhold/backseat/issues/320)). This is the second topic record of [decision 0019](0019-milestone-3b-plan.md) ("reflection", [Consequences](0019-milestone-3b-plan.md#consequences), record 2). Decisions 0019 and [0020](0020-classes-and-type-values.md) and the owner's answers on [#315](https://github.com/mgerhold/backseat/issues/315) and [#319](https://github.com/mgerhold/backseat/issues/319) are binding and are not decided again here. The project owner answered the questions of this record before drafting (#320, comment "Owner preferences (before drafting, 2026-12-22)"; the answers are numbered 1–11 there), and decided the spellings `FieldType` and `Memoize` (#320, comment on #319 answer 11). In the review of PR [#323](https://github.com/mgerhold/backseat/pull/323) (#320, comment "Owner preferences (review of PR #323, decision 0021)"), the owner accepted that a field type requested before construction reaches the field is fixed at the request (1), extended the formatting of splices to name positions (2), and accepted all other proposed rules (3). The column "Source" in the overview records where each rule comes from: "0019 §n" and "0020 §n" are rules of those records, restated so that this record is complete; "owner #320 (n)" is answer n before drafting, "owner #320 (review n)" answer n of the review; "proposed" marks a rule proposed by this record and accepted by the owner with it. All spellings are provisional unless a rule says otherwise (#315).

This record amends [decision 0008](0008-formatting-rules.md) (§4, literals with splices and with class members), [decision 0016](0016-token-sequences-and-inject.md) (§1, §2, §4, §5, §6, §8), [decision 0019](0019-milestone-3b-plan.md) (§5, §6, §7, §15, Grammar), [decision 0020](0020-classes-and-type-values.md) (§4, §7, §12, §14), and, in smaller points, [decision 0005](0005-milestone-1-grammar.md) (§7), [decision 0014](0014-transactions-and-compile-time-blocks.md) (§3) and the [language design record](../language/language-design-decisions.md) (§13, §15, §16). The amended documents carry dated notes that link the sections of this record ([§17](#17-amendments)). The third topic record, **record 3** (factories and identity, [#321](https://github.com/mgerhold/backseat/issues/321)), builds on this one.

Amended 2026-12-24 (owner preferences on [#336](https://github.com/mgerhold/backseat/issues/336), comment "Owner preferences (pre-start questions, 2026-12-24)"): field types are fixed in strict member order, so a field type that asks for its own or a later field of its class is `E0041` ([§9](#9-construction-order)); every diagnostic of code that a block or a field type requested is kept and reported after the last block unless the final analysis reports the same code at the same place, and kept diagnostics are rendered against the constructed program ([§9](#9-construction-order), [§14](#14-names-that-are-not-introduced-yet)); the `E0056` message says "so far" only while the class is incomplete ([§2](#2-errors-of-the-intrinsics)); one rule labels every `E0004` ([§12](#12-duplicates-in-a-class), [decision 0016 §6](0016-token-sequences-and-inject.md#6-duplicates)).

Amended 2026-12-24 (by [decision 0024](0024-milestone-3c-plan.md), [#364](https://github.com/mgerhold/backseat/issues/364), *accepted* 2026-12-25): a class is complete only after its event "class complete", raised when construction has passed its written members and blocks; the members that its hooks inject are added then, each hook in its own transaction. Until then its state follows [§10](#10-the-state-of-a-partially-built-class); "a class without blocks is complete from the start" holds only for a class to which no hook applies ([decision 0024 §9](0024-milestone-3c-plan.md#9-hooks), [§16](0024-milestone-3c-plan.md#16-conflicts-with-existing-decisions)). The other rules of this record stay valid.

Amended 2026-12-26 (owner decision, [#379](https://github.com/mgerhold/backseat/issues/379), reverses [#156](https://github.com/mgerhold/backseat/issues/156)): the enclosing type is spelled `Self` and the instance receiver `self`, instead of `This` and `this` ([language design record §2.2](../language/language-design-decisions.md#22-receiver-syntax)). `Self` keeps exactly the rules that `This` had ([decision 0020 §5](0020-classes-and-type-values.md#5-self)): a name, not a keyword, reserved for the enclosing class, with the same diagnostics and codes. `This` is an ordinary name again, and `self` stays one until receivers come with instances (Milestone 5). The rules and examples of this record use the new spelling. The other rules of this record stay valid.

Amended 2026-12-27 (by [decision 0026](0026-initialization-hooks-and-edit-ownership.md), [#377](https://github.com/mgerhold/backseat/issues/377), *accepted* 2026-12-27): the walk raises "class complete" when it passes a class's last member and runs the class's hooks before moving on ([§9](#9-construction-order)); a class is incomplete until its event, also without blocks, so the "so far" wording applies until then ([§10](#10-the-state-of-a-partially-built-class)); a hook injects fields and static functions at the end of its class ([§11](#11-injection-into-a-class)); `E0059` gets a note and the help ``register it in `init` `` for a member that a hook registered too late would have injected, and hook runs keep diagnostics like blocks ([§14](#14-names-that-are-not-introduced-yet)); see [decision 0026 §6](0026-initialization-hooks-and-edit-ownership.md#6-the-event-class-complete), [§8](0026-initialization-hooks-and-edit-ownership.md#8-what-a-hook-sees-and-may-inject), [§9](0026-initialization-hooks-and-edit-ownership.md#9-names-and-reports-of-hook-runs), [§13](0026-initialization-hooks-and-edit-ownership.md#13-hooks-registered-too-late). The other rules of this record stay valid.

Amended 2026-12-27 (by [decision 0027](0027-dependency-tracking-and-invalidation.md), [#382](https://github.com/mgerhold/backseat/issues/382), *accepted* 2026-12-27): the code that a block or a field's fixing requested, whose diagnostics are kept ([§14](#14-names-that-are-not-introduced-yet)), is the set of derived results that it read, from its own dependency record; the kept diagnostics and their report are unchanged. A finished class-level block, the event "class complete" and a discarded field record change only that class's keys ([§9](#9-construction-order), [§10](#10-the-state-of-a-partially-built-class); [decision 0027 §4](0027-dependency-tracking-and-invalidation.md#4-events), [§9](0027-dependency-tracking-and-invalidation.md#9-kept-diagnostics)). The other rules of this record stay valid.

Amended 2026-12-29 (by [decision 0031](0031-milestone-4-plan.md), [#475](https://github.com/mgerhold/backseat/issues/475), *accepted* 2026-12-29): hygiene does not change the splice table of [§6](#6-what-may-be-spliced): `$(…)` keeps its meaning, and names are bound by a marker on the name inside the literal instead ([decision 0031 §11](0031-milestone-4-plan.md#11-hygiene)). The other rules of this record stay valid.

Amended 2026-12-29 (by [decision 0035](0035-hygiene-bound-names.md), [#482](https://github.com/mgerhold/backseat/issues/482), *accepted* 2026-12-29): the splice table of [§6](#6-what-may-be-spliced) is final; a negative `I32` is spliced as a prefix `-` and its digits inside an invisible group (record 0034's operand groups, task 7), the smallest as `-2147483647 - 1`, and stays `E0057` (a value that cannot be spliced) until then, with the help ``splicing a negative value is not supported yet``; a bound token keeps its origin and its referent through splices ([§8](#8-provenance-of-spliced-tokens); [decision 0035 §6](0035-hygiene-bound-names.md#6-the-bound-token), [decision 0035 §12](0035-hygiene-bound-names.md#12-splicing)).

## Context

Milestone 3b ([roadmap §5.2](../architecture/roadmap.md#52-milestone-3b--types-as-values-reflection-classes-and-factories)) must show criterion **C3**: "Reflection observes the declarations introduced so far in a partially constructed class or module." Decision 0019 planned the surface (four intrinsics, splicing `$(…)`, sequential classes); decision 0020 fixed classes, `Type`, type positions, paths and the naming convention. This record decides the part that makes the reference program `examples/reflect.bs` run:

```text
class Point {
    x: I32;

    comptime {
        inject(`{ function seen() ~> I32 { $(field_count(Self)) } }`);
    }

    y: I32;
}

function main() ~> I32 {
    Point::seen()
}
```

**Decided here:**

- the intrinsics `field_count`, `FieldType`, `field_name` and `same_type`, their BIR and host methods, and `E0056`;
- splicing `$(…)`: the token, parsing, evaluation, what may be spliced (`E0057`), host-created token sequences and the provenance of their tokens;
- the construction order of a class: its field types and its blocks, in source order;
- the state of a partially built class, as seen from its own blocks and from elsewhere;
- injection into classes and injected classes: position, parsing, duplicates, numbering;
- the diagnostics for names that are not introduced yet;
- the formatting of literals with splices and with class members, and the highlighting of splices.

**Not decided here** (record 3, [#321](https://github.com/mgerhold/backseat/issues/321)): anonymous class expressions, compile-time-only functions, the creation log and identity of fresh types, `Memoize`. This record also does not decide how the copies of a literal that is injected more than once are named and identified ([§16](#16-open-for-record-3)).

Guiding principle, as in decisions 0005, 0009, 0013, 0017, 0019 and 0020: **accept the smallest set of programs that runs the reference program and the milestone's companion fixtures, and reject everything else.**

## Decision

### Overview

| # | Question | Rule | Source |
| --- | --- | --- | --- |
| 1 | Intrinsics | `field_count`, `FieldType`, `field_name`, `same_type` in the built-in scope; compile-time-only; intrinsic terminators; host methods for the first three, handle comparison for `same_type` | 0019 §5, 0020 §10; proposed (BIR, host, non-classes) |
| 2 | Errors of the intrinsics | index out of range is `E0056`; `FieldType` on a field whose type has an error fails without a diagnostic of its own; `field_count` still counts it | 0019 §5; owner #320 (6; review 1: cycles); proposed (non-classes, note) |
| 3 | The splice token | `$(` is one two-character token (longest match); `$ (` is not a splice | owner #320 (7) |
| 4 | Parsing splices | a splice belongs to the innermost literal; it runs to its matching `)`; its expression is parsed by the expression stage and has the context of its literal | 0019 §6; proposed (matching, recovery, context) |
| 5 | Evaluating splices | left to right, each time the literal is evaluated; a host method creates a new sequence; tokens are never lexed again | 0019 §6; proposed (host method, no re-lexing) |
| 6 | What may be spliced | `I32` (not negative), `TokenSequence`, named `Type`; everything else `E0057` | 0019 §6; proposed (messages) |
| 7 | Host-created sequences | the handle table holds literals, splice results and `field_name` results; it only grows within an input revision | proposed (amends 0016 §2) |
| 8 | Provenance | tokens created by a splice point to the `$(…)`; tokens taken over from a sequence keep their spans; a token without a span gets the splice's | owner #320 (11); proposed (tokens without a span, node spans) |
| 9 | Construction order | construction walks the file in source order; it fixes each field's type when it reaches the field and runs each block when it reaches it; a field's type is fixed once | 0019 §7; owner #320 (1; review 1: early requests); proposed (names too, transactions) |
| 10 | A partially built class | its written members up to its first unfinished block, plus its committed and running injections; a failed block counts as finished | 0019 §7; owner #320 (2, 4); proposed (one state per class) |
| 11 | Injection into a class | parsed as class members; inserted after the block and its earlier injections; field types fixed at insertion; `FuncId`s in member order; an empty injection is `E0021` | 0019 §2; proposed (details) |
| 12 | Duplicates in a class | an injection is checked against the members introduced so far; a **written** member after the block that repeats an injected name is the duplicate | owner #320 (3); proposed (exclusion, labels) |
| 13 | Injected classes | parsed with the member rules; fields fixed at insertion; duplicates among their members reject the injection | 0019 §2; proposed |
| 14 | Names not introduced yet | `E0059` gets the later-block hint of 0016 §8, and a "written after the block" hint; field types and field sites keep their diagnostics like blocks | owner #320 (2, 5); proposed (texts, field sites, `E0006`) |
| 15 | Formatting and highlighting | a splice is a unit where an expression, a type or a name may stand; literals with class members are formatted as class bodies; splices are embedded code in the TextMate grammar | owner #320 (8, 9, 10; review 2: names); proposed (details) |
| 16 | Open for record 3 | names and provenance of copies of a literal injected more than once | flagged, not decided |
| 17 | Amendments | decisions 0005, 0008, 0014, 0016, 0019, 0020; the language design record | proposed |

### 1. The reflection intrinsics

- **Names and signatures** (0019 §5; spellings 0020 §10, owner #319 (11)):

  ```text
  field_count(type: Type) ~> I32
  FieldType(type: Type, index: I32) ~> Type
  field_name(type: Type, index: I32) ~> TokenSequence
  same_type(first: Type, second: Type) ~> I32
  ```

- **Built-in scope** (0019 §5, decision 0015 §5): the four names are intrinsics of the built-in scope, looked up after the declared functions; a declared or injected function of the same name takes precedence. Used as a value, an intrinsic is `E0008`. Arity is `E0010`, a wrong argument type `E0012` (as for `inject`, decision 0016 §3).
- **Compile-time-only** (0019 §5): their signatures involve `Type`, so a call reachable at runtime from `main` is `E0048`, statically on the complete program (decision 0015 §5).
- **Read-only** (0019 §5): the intrinsics inspect; they never edit. `same_type` and the three field intrinsics may be called by any compile-time run, not only by a block's run (unlike `inject`, decision 0016 §3).
- **Meaning:**
  - `field_count(T)` is the number of fields of `T` **introduced so far** ([§10](#10-the-state-of-a-partially-built-class)). A type that is not a class (`I32`, `Unit`, `TokenSequence`, `Type`) has 0 fields (0019 §5). An anonymous class has all its fields from its creation on (record 3).
  - **Field order** (0019 §5): the order of the class's fields in member order, written and injected; index 0 is the first field. A written member that is a duplicate is not a field ([§12](#12-duplicates-in-a-class)).
  - `FieldType(T, i)` is the fixed type of field `i` ([§9](#9-construction-order)).
  - `field_name(T, i)` is a **new token sequence** holding exactly one identifier token, the field's name (0019 §5). The token has no span ([§8](#8-provenance-of-spliced-tokens)).
  - `same_type(A, B)` is `1` if `A` and `B` are the same type and `0` otherwise (0019 §5). Two type values are the same type exactly when their handles are equal (0020 §6).
- **BIR** (proposed; decision 0015 §2): each call is the intrinsic terminator of decision 0015 §2, with the new variants `Intrinsic::FieldCount`, `Intrinsic::FieldType`, `Intrinsic::FieldName` and `Intrinsic::SameType` (names chosen by the implementing task). Executing one costs one step and pushes no frame.
- **Host methods** (proposed; decision 0010 §4: one method per operation): the interpreter serves the three field intrinsics through new host methods; it compares the handles of `same_type` itself, since handle equality is type identity (0020 §6) and needs nothing the host owns:

  ```rust
  // backseat-interpreter (illustrative names)
  pub trait Host {
      // `function`, `inject` and `read_env` as before.
      /// Serves `field_count`: the number of fields of `ty` introduced so far.
      fn field_count(&self, ty: TypeHandle) -> Result<i32, HostError>;
      /// Serves `FieldType`: the fixed type of field `index` of `ty`.
      fn field_type(&self, ty: TypeHandle, index: i32) -> Result<TypeHandle, HostError>;
      /// Serves `field_name`: a new sequence holding the field's name.
      fn field_name(&self, ty: TypeHandle, index: i32) -> Result<TokenSequenceHandle, HostError>;
  }
  ```

- **Native code** (decision 0015 §5, 0020 §6): every intrinsic call is lowered as a trap; functions whose BIR involves `Type` or `TokenSequence` get the trapping body.
- **After construction** (proposed, a consequence of §10): in the constructed program every declared class is complete, so `comptime field_count(Point)` in `main` of the reference program is `2`.

### 2. Errors of the intrinsics

- **Index out of range** (0019 §5): an index below 0, or not below the number of fields introduced so far, is the program error **`E0056`**, reported when the call is executed. The host refuses with `HostError::Rejected` and records why (decision 0014 §8). The primary label is on the **index argument**; the call-stack labels and the site label of decision 0010 §8 follow. The evaluation fails; in a block, the block rolls back (decision 0014 §7).
  - Message (0019 §15): ``field index 2 is out of range for `Point`, which has 1 field so far``.
  - **Types that are not classes** (proposed): ``field index 0 is out of range for `I32`, which has no fields``, with the note `only classes have fields`.
  - **Fields written later** (proposed): if the class has written fields after its first unfinished block ([§10](#10-the-state-of-a-partially-built-class)), the note ``a class is built in source order; fields written after `comptime@4:5` are not introduced yet`` names that block.
  - **Wording** (owner, #336 (3), 2026-12-24): the count is "has no fields" for 0, "has 1 field" and "has 2 fields" otherwise; "so far" is added only while the class is incomplete (it has a block that has not finished), so a complete class reads ``field index 2 is out of range for `P`, which has 2 fields``.
- **A field whose type has an error** (owner #320 (6)): `FieldType` on a field whose fixed type is the error type (`a: Nope;`, a failed site, a cycle) **fails the evaluation without a diagnostic of its own**, and a block rolls back. Only the field's own error is shown. Proposed mechanism: the host returns `HostError::HasErrors`, which decisions 0010 §8 and 0014 §7 already define as a failure without a diagnostic. `field_count` still counts the field, and `field_name` still returns its name.
- **Cycles** (owner #320 (review 1); mechanism proposed): fixing a field's type can request the type of a field that is being fixed (`class P { a: FieldType(Self, 0); }`). The active stack of decision 0010 §7 gains the entry *fixing the type of field f*; a request for a field whose entry is on the stack closes a cycle. It is reported once as **`E0041`** ("compile-time evaluation depends on its own result"), with the primary label on the type position of the field that is first in source order and the chain of sites as the note (`cycle: type@1:14 → type@1:14`). The fields on the cycle get the error type.

### 3. The splice token

- **Token** (owner #320 (7)): `$` immediately followed by `(` is the two-character token **`$(`** (longest match), like `` `{ `` and `::`. No trivia may come between the two characters: `$ (` is ``Punct($)``, whitespace and `(`, and is not a splice. A `$` not followed by `(` stays a `Punct` (decision 0005 §7). The token's kind name is chosen by the syntax task.
- **Fixed symbol token** (proposed): `$(` joins the fixed multi-character symbol tokens of decision 0005 §7 (`~>`, `//`, `/*`, `` `{ ``, `` }` ``, `::`), which a later user-defined operator cannot start with.
- **Compatibility:** `$` was a `Punct` without meaning, so no valid program changes its meaning; no Backseat program of the repository contains `$`.
- **Outside literals** (proposed): `$(` outside the contents of a token-sequence literal is an unexpected token, `E0021`, ``unexpected `$(` ``, with the help ``a splice `$(…)` is only allowed inside a token-sequence literal``. Recovery treats it like any other unexpected token.

### 4. Parsing splices

- **Belongs to the innermost literal** (0019 §6): a `$(` among the contents of a literal, and not inside a nested literal, starts a splice of that literal. A splice inside a nested literal belongs to the nested one and is evaluated when that literal is evaluated.
- **Extent** (proposed): the splice runs from `$(` to the `)` that matches it. Matching counts `(`, `$(` and `)` tokens of the splice; a token-sequence literal inside the splice counts as one unit (decision 0016 §1), so parentheses inside it don't count. Braces inside the splice must balance like all braces in a literal (decision 0016 §1, unchanged): the structural stage keeps matching only braces and literals.
- **Expression** (0019 §6): the tokens between `$(` and its `)` are parsed by the **expression stage** as one `expression`. Unlike the rest of the contents, a splice is parsed with the file, so a syntax error in it is a diagnostic of the file, with the stage's message and code. An empty splice `$()` is `E0021`, ``expected an expression, found `)` ``.
- **Unclosed splice** (proposed): if the literal's `` }` `` comes before the matching `)`, the splice is unclosed: `E0022`, ``unclosed `$(` ``, labeled on the `$(` ("this splice is never closed"), with the help ``add `)` to close the splice``. The splice ends there, and the `` }` `` closes the literal.
- **Recovery** (proposed): wherever a stage skips or counts tokens of a literal as one unit (decision 0016 §1), the splices inside it are part of that unit.
- **Context** (0019 §6; proposed wording): a splice has the context of **its literal**. It sees the bindings and parameters that the literal sees, under the same rules:
  - in a compile-time context (a block, the operand of `comptime`, a `comptime let` initializer), a `comptime` inside the splice is nested (`E0037`);
  - in a runtime context of a function, a parameter may be used in a splice (it is not a compile-time context, so `E0054` does not apply), and a `comptime let` binding used in it is `E0038`, except in compile-time-only functions (0019 §8);
  - inside a class (a class-level block or a static function), `Self` in a splice denotes the class (0020 §5).
- **Checking** (proposed): the splice's expression is type-checked with the literal's function or block. A literal reachable at runtime is still `E0048` (decision 0016 §2); its splices are not reported again.
- **AST** (proposed): the literal node keeps its tokens (decision 0016 §1) and gains, for each splice, a child expression node with the splice's span; node names are chosen by the AST task. The AST dump shows the splices as children of the literal.

### 5. Evaluating splices

- **When** (0019 §6): a literal with splices evaluates its splices **from left to right each time it is evaluated** and creates a **new token sequence** on every evaluation. A literal without splices keeps one handle per literal (decision 0016 §2).
- **BIR** (proposed): the splice expressions are evaluated by ordinary BIR into locals; then an intrinsic terminator `Intrinsic::Splice` (illustrative), which names the literal and takes the splice values as operands in order, creates the sequence. Executing it costs one step. It is not a constant: a literal with splices has no `Constant::TokenSequence`.
- **Host method** (proposed):

  ```rust
  // backseat-interpreter (illustrative names)
  /// Serves the evaluation of a literal with splices: a new sequence with
  /// the literal's tokens and the spliced values in place of its splices.
  fn splice(&self, literal: SpliceLiteral, values: &[Constant]) -> Result<TokenSequenceHandle, HostError>;
  ```

  `SpliceLiteral` is an opaque reference to the literal, like a handle, mapped by sema's table to the literal's AST node; its name is the implementing task's choice. `values` uses `Constant`, because the conversion from `Value` is total (decision 0010 §2).
- **Result** (proposed): the literal's tokens in order, trivia included, with each splice (from `$(` to its `)`) replaced by the tokens of its value ([§6](#6-what-may-be-spliced)). The trivia around a splice is kept; a splice adds no trivia of its own.
- **No re-lexing** (proposed): spliced tokens stay the tokens they are. They are never joined with their neighbors: `` `{ x$(1) }` `` gives the two tokens `x` and `1`, not the identifier `x1`, and two spliced sequences side by side stay separate tokens. Decision 0016 §5 already parses injected tokens without lexing them again.
- **Not an edit, not logged** (proposed): creating a sequence edits nothing, so any compile-time run may do it (evaluations, blocks, field sites). It is not a logged action: token sequences have no identity that a program can observe, and creating the same sequence again after an internal revision changes nothing a program can see.
- **Failure:** a program error in a splice's expression fails the literal's evaluation like any other expression. A value that cannot be spliced is `E0057` ([§6](#6-what-may-be-spliced)).

### 6. What may be spliced

The table of 0019 §6, provisional until hygiene in Milestone 4 (final since [decision 0035 §12](0035-hygiene-bound-names.md#12-splicing), *accepted* 2026-12-29, with the row for a negative `I32` changed):

| Value | Spliced as | Error |
| --- | --- | --- |
| `I32`, 0 or more | one integer literal token in decimal, without separators: `$(field_count(Self))` with 1 field gives `1` | — |
| `I32`, negative | the prefix `-` followed by the digits, inside one invisible group (record 0034's operand groups), resolved at the insertion site; the smallest value as `-2147483647 - 1` (decision 0035, *accepted* 2026-12-29; with task 7) | `E0057` at evaluation until task 7; afterwards `E0024` at the insertion site if `-` is not active there |
| `TokenSequence` | its tokens, as they are (concatenation), trivia included; each keeps its origin ([§8](#8-provenance-of-spliced-tokens)) | — |
| `Type` of a **named** type (a declared class, a built-in type) | one identifier token holding the type's name, resolved at the injection site like every injected name (decision 0016 §9) | — |
| `Type` of an **anonymous** type (record 3) | — | `E0057` at evaluation: it has no name that the injection site could resolve |
| `Unit`, a function, a memoized factory | — | `E0057` at type checking |

- **Diagnostics** (0019 §6, §15; proposed messages): `E0057` has its primary label on the **splice** (from `$(` to its `)`).
  - At type checking, when the type alone rules the value out: ``a value of type `Unit` cannot be spliced into a token sequence``, with the note ``only `I32`, `TokenSequence` and named types can be spliced``. The expression has the error type then, and no cascade follows.
  - At evaluation (the host refuses with `Rejected`, decision 0014 §8): ``a negative value cannot be spliced: `-3` `` (help: `the language has no unary minus yet`; from task 6 ``splicing a negative value is not supported yet``, and removed by task 7, decision 0035 §12, *accepted* 2026-12-29); ``the anonymous type `class@3:5` cannot be spliced: it has no name``. The call-stack labels and the site label of decision 0010 §8 follow; the evaluation fails, and a block rolls back.
- **No hygiene** (0019 §6, decision 0016 §9): a spliced type name means what the name means at the injection site. If a declaration there shadows it (a declared class named `Type` hides the built-in `Type`), the injected code refers to the declaration. Explicitly bound names come with hygiene in Milestone 4.
- *Milestone 4* (accepted 2026-12-29, [decision 0031 §11](0031-milestone-4-plan.md#11-hygiene)): the table is no longer provisional because of hygiene: hygiene comes through a marker on a name inside the literal (owner Q10 on #475), and `$(Point)` keeps inserting the name `Point`, resolved where the code is inserted. Whether a negative `I32` may be spliced now that prefix `-` exists is decided by record 0035. *Decided 2026-12-29 by [decision 0035 §12](0035-hygiene-bound-names.md#12-splicing) (accepted 2026-12-29):* yes, as a prefix `-` inside an invisible group; the table is final.

### 7. Host-created token sequences

Decision 0016 §2 kept "one handle per literal" and a table from handle to the literal's AST node, because Milestone 3a created no sequences. Splicing and `field_name` create sequences, so the table changes (proposed; amends decision 0016 §2 as 0020 §6 did for type handles):

| Kind | Created by | Handles | Contents |
| --- | --- | --- | --- |
| a literal **without** splices | sema, when it builds BIR (decision 0016 §2, unchanged) | one per literal; `Constant::TokenSequence` | the literal's tokens in the AST |
| the result of a literal **with** splices | `Host::splice`, at each evaluation ([§5](#5-evaluating-splices)) | one per evaluation | a list of tokens, each with its kind, text and origin |
| the result of `field_name` | `Host::field_name`, at each call ([§1](#1-the-reflection-intrinsics)) | one per call | one identifier token without a span |

- **Uniform use:** `inject`, `read_env` and splicing accept every kind alike. `read_env(field_name(P, 0))` reads the variable named like field 0, since its argument is one identifier (decision 0015 §2).
- **Lifetime** (proposed, as for type handles in 0020 §6): the table only grows within an **input revision**. Internal revisions, commits and rollbacks do not discard entries, so a frame that holds a handle from before an injection can still use it, and a sequence created during a block that rolls back is simply never used again. A new input revision (`set_input`, `set_execution_policy`, `set_environment`) starts a new table. Handles are never reused within a table.
- **Bound** (proposed): every creation costs a step of the run that creates it, so the step budget (decision 0011) bounds the number of host-created sequences per run.

### 8. Provenance of spliced tokens

- **Origin of a token** (owner #320 (11); proposed representation): every token of a sequence carries an origin:
  - a token of a literal as written has its **source span** (decision 0016 §1);
  - a token **created by a splice** (an integer, a type's name) has the span of the **splice** that created it, from `$(` to its `)` (owner #320 (11));
  - a token **taken over from a token sequence** keeps its own origin (owner #320 (11)): a token of another literal keeps its span in that literal, also through several splices;
  - a token **created by the host** without source text (`field_name`) has no span (0019 §5). When a splice takes it over, it gets the **span of that splice** (proposed refinement of owner #320 (11)), and keeps it through later splices. So every token that reaches `inject` through a splice has a span.
- **Spans of injected nodes** (proposed; refines `Provenance::Injected::span` of decision 0016 §4): the span of a node parsed from injected tokens runs from its first token's span to its last token's span if both lie in the same literal and in order; otherwise it is its first token's span. A node none of whose tokens has a span (only possible when `field_name`'s sequence is injected directly) has `span: None`, and its labels fall back to the `inject` call.
- **Diagnostics** (owner #320 (11)): diagnostics in injected code put their labels at the tokens' origins, so an error at a spliced name or integer points at the `$(…)` that produced it, and an error at a token taken over from another literal points into that literal. The injection labels of decision 0016 §10 follow as before.

### 9. Construction order

Decision 0014 §3 runs every block of the input in source order; decision 0019 §7 adds class-level blocks. Owner #320 (1) puts the field types of a class into the same order and amends 0020 §7, which treated them as derived results.

- **The walk** (0019 §7; owner #320 (1)): the action "construct the program" walks the declarations of the input in source order:
  - a **module-level block** runs (decision 0014 §3: check, run, finish);
  - a **class** is walked member by member, in member order: for a **field**, its type is **fixed** (below), unless an earlier request already fixed it; a **class-level block** runs like a module-level one, in its own transaction; a **static function** is skipped;
  - a **function** or an **extern declaration** is skipped.

  Injected declarations and members are not walked: their field types are fixed when they are inserted ([§11](#11-injection-into-a-class), [§13](#13-injected-classes)), and they contain no blocks. After the walk, the program is constructed (decision 0014 §3, unchanged).
- **Fixing a field's type** (owner #320 (1); proposed for names): a field's type is determined **once** and recorded with the field; later analysis never determines it again.
  - A type position that is a **site** (0020 §7) is evaluated, with the class in its state at that point ([§10](#10-the-state-of-a-partially-built-class)).
  - A type position that is a **name** is resolved at that point (proposed; amends 0020 §7, which resolves names when the declaration is checked). Otherwise a name's meaning could change after a block observed it: a block that sees `x: Type;` as the built-in `Type` would be contradicted by a later block that injects a class named `Type`.
  - The result is the type, or the error type with the diagnostic of the failure (`E0006`, `E0007`, a failed evaluation reported at the site as in 0020 §7). Diagnostics are reported with the constructed program.
- **Not a block** (proposed): fixing a field's type is an **evaluation**, not a block's run. It has no transaction of its own and cannot inject: `inject` executed by it is `E0049` (decision 0016 §3).
- **Early requests** (owner #320 (review 1); needed by 0019 §7): a module-level block written before a class, or a function that a run requests, can see fields that construction has not reached yet ([§10](#10-the-state-of-a-partially-built-class)). When `FieldType`, or the check of anything that needs a field's type, requests the type of such a field, it is fixed at that request, in the program as it stands, and recorded; construction does not fix it again. A field's type is never fixed while the type of a field before it in the same class is unfixed: the request fixes the earlier fields first, in member order.
- **Fixing inside a transaction** (proposed): when a field's type is fixed during a block's run (an early request, or a field injected by that run), the record belongs to the block's transaction: it is kept when the block commits and discarded when it rolls back. After a rollback, construction fixes a written field again when it reaches it, in the program without the rolled-back injections. Whether a type that the discarded evaluation created is reused is record 3's question (the creation log and its reuse, #321).
- **Kept diagnostics** (proposed; as 0016 §8 for blocks): fixing a field's type can request functions whose check fails because a name is not introduced yet. The record keeps the `E0005`, `E0006` and `E0059` diagnostics of those checks, and the hints of [§14](#14-names-that-are-not-introduced-yet) report them after the last block, with the secondary label ``needed when this type is fixed`` on the field's type position.
  - *Amended 2026-12-24* (owner, #336 (2)): the record keeps **every** diagnostic of the code that fixing the type requested (functions, header sites, nested evaluations), not only `E0005`, `E0006` and `E0059`; see [§14](#14-names-that-are-not-introduced-yet).
- **Strict member order** (owner, #336 (1), 2026-12-24): fields are always fixed in member order. A field type that asks for the type of its own field or of a later field of the same class (`a: FieldType(Self, 1);` before `b: I32;`) closes a cycle through the earlier field that is still being fixed: `E0041`, with the note naming the requested field's type position too, `cycle: type@2:8 → type@3:8 → type@2:8`.
- **Static function headers** (0020 §7, unchanged): the sites in the headers of static functions are evaluated when the signature is first needed, as for module-level functions.
- **Units** (0020 §13): the evaluation of a field site is the unit `type@L:C`; `dump bir --comptime` lists the units of field sites and of class-level blocks with the other units in source order.

### 10. The state of a partially built class

- **One state per class** (proposed; 0019 §7): at each point of the construction, a declared class has one state, which every run sees alike, whether it names the class `Self` or `Point`:
  - its **written members up to its first block that has not finished**, all written members if there is none;
  - plus the members injected by its **committed** blocks and, while one of its blocks runs, by that run so far.

  The state only grows. A class without blocks is complete from the start (0019 §7). After the last block, every class is complete. A written member that is a duplicate is never part of the state ([§12](#12-duplicates-in-a-class)).
- **Seen from its own blocks** (0019 §7, owner #320 (2)): while a class-level block runs, its class has the members written before it plus earlier injections, which is the **sequential rule**. It covers **all members**, static functions too: a path `Self::later()` or `Point::later()` to a static function written after the running block finds nothing, `E0059` ([§14](#14-names-that-are-not-introduced-yet)).
- **Seen from its field types:** a field's type is fixed in the state at that point, so a field before the first block sees the written members up to that block, also those after the field; fields after a block see that block's injections.
- **Seen from elsewhere** (0019 §7): a module-level block written before `class P`, a block of another class, or a function checked during either, sees `P` in its current state: `P` with the members up to its first block before that block runs, and more after.
- **Field types** of the members in the state are fixed or fixed on request ([§9](#9-construction-order)).
- **A failed block** (owner #320 (4)): a block that fails, or is not performed, **counts as finished**. Its injections are rolled back (decision 0014 §7), and the class's state moves on to the written members up to its next block. The class's later blocks run and see the written members and the injections of committed blocks, as later module-level blocks do after a failure (0014 §3).
- **Functions** (decision 0016 §8, unchanged): a function, a static function included, is checked when a run first requests it, in the program as it stands; its paths see the classes in their current state. The final analysis sees complete classes, so `Point::seen()` in `main` finds the injected `seen`.
- **The module** (0019 §7, unchanged): a module-level block sees every written declaration of the file plus the injections of earlier blocks and its own run so far (decision 0016 §8). Classes are part of the file's namespace from the start; their members follow the rules above.

### 11. Injection into a class

- **Originating block** (0019 §2, decision 0016 §7): `inject`, executed during the run of a class-level block, also in a helper that the block calls, injects into that block's class. The same helper called by a module-level block injects declarations into the file.
- **Parsing** (0019 §2; proposed details): the tokens are parsed as **one or more class members**, with the member rules of 0020 §2 (the structural stage, the core operator environment and the expression stage, without lexing again, decision 0016 §5). Fields and static functions are allowed. Each of the following is reported with its code and message from 0020 §2 and rejects the call:
  - a compile-time block, `E0023`, ``injecting compile-time blocks is not supported yet`` (decision 0016 §4);
  - a nested class, an extern declaration or an access modifier, `E0023` (0020 §2);
  - any other syntax error, for example a field with an initializer (`E0021`).
- **Empty injection** (proposed): tokens without a member (empty, or only trivia) are `E0021`, ``expected a member, found the end of the token sequence``, labeled on the closer `` }` `` ("expected a member"), with the help ``inject one or more fields or static functions``. Stray tokens are ``expected a member, found `42` `` (0020 §2).
- **All or nothing** (decision 0016 §5): the host checks the whole call (syntax, then duplicates, [§12](#12-duplicates-in-a-class)) before it inserts anything, with the primary label at the offending token's origin ([§8](#8-provenance-of-spliced-tokens)) and the injection labels of decision 0016 §10. A rejected call refuses with `Rejected`, and the block rolls back.
- **Position** (0019 §2): the members are inserted in their order **after the block and after the members that its run injected before**.
- **Field types** (proposed): after inserting the members of one call, the host fixes the types of the inserted fields in member order ([§9](#9-construction-order)), as part of serving the call. A field's type position sees the class with all members of the call. An error in it (`E0006`, `E0007`, a failed site) is an error in injected code: it does not reject the call (decision 0014 §7); the field has the error type, and the diagnostic is reported with the constructed program, or kept in the block's outcome if the block rolls back (decision 0014 §7).
- **`FuncId` order** (proposed; 0020 §4 left it to this record): during construction, a static function's `FuncId` is its arena index, as for every function (decision 0014 §6). The constructed program numbers its functions in declaration order: the declarations of the file root in order, and the static functions of a class at the class's position in **member order**, so an injected static function is numbered after the static functions before its block and before those after it. In the reference program, `Point::seen` is `fn0` and `main` is `fn1`.
- **Provenance** (decision 0016 §4): injected members have `Provenance::Injected` with the class-level block, the `inject` call and their span ([§8](#8-provenance-of-spliced-tokens)). `Self` in injected members denotes the class (0020 §5).

### 12. Duplicates in a class

- **Against the members introduced so far** (owner #320 (3)): an injection into a class is checked against the class's members **introduced so far**: the written members before the block, the members injected by earlier blocks of the class and earlier by the same run, and the other members of the same call. A clash is `E0004` (decision 0016 §6): the primary label on the injected name, "injected again here", a secondary label on the existing member's name, "first declared here" (at its provenance span if it was injected), and the injection labels. The host refuses, and the block rolls back.
- **The written member is the duplicate** (owner #320 (3)): a member **written after** the block whose name an injected member already has is the duplicate:

  ```text
  class P {
      comptime {
          inject(`{ y: I32; }`);
      }

      y: I32;
  }
  ```

  The injection is valid: when it is served, `P` has no member `y`. The written `y` at 6:5 is `E0004`, ``field `y` is declared more than once``, primary label "declared again here"; secondary labels on the injected `y` at 3:19, "first injected here", and on the `inject` call at 3:9, "injected here". The block commits.
- **When** (proposed): construction checks a written member when it reaches it ([§9](#9-construction-order)): against the members introduced so far. A duplicate does not fail any block; its diagnostic is reported with the constructed program.
- **The duplicate is not a member** (proposed): a duplicate written member is excluded from the class: it is not part of the state, not counted or returned by the intrinsics, and not found by paths. Its own contents are still checked, so that their errors are reported. The same holds for two written members with the same name (0020 §3): the later one in member order is the duplicate. Inside a class, the **later member in member order** is always the duplicate.
- **Difference from the module level** (owner #320 (3)): at the module level, decision 0016 §6 checks an injection against every attached declaration, including written ones after the block, and the injection is the duplicate. A module-level block sees all written declarations (decision 0016 §8), so it can avoid the clash; a class-level block cannot see the members written after it, so the clash is reported at the member that comes later.
- **Rolled-back injections** (decision 0014 §7): after a rollback, the injected members are detached and no longer count; a written member that repeats one of their names is not a duplicate.
- **Labels** (*amended 2026-12-24*, owner, #336 (5)): one rule labels every `E0004`, written or injected, at the module level or in a class, replacing the wordings above, of decision 0016 §6 and of #333. The primary label on the duplicate is "declared again here", or "injected again here" if the duplicate was injected. The secondary label on the first declaration is "first injected here" if it was injected (with "injected here" on its `inject` call, unless the call is the duplicate's own); otherwise "first declared here" for fields and parameters, and "first defined here" for functions and classes.

### 13. Injected classes

- **At the module level** (0019 §2): `inject` in a module-level block may generate class declarations next to functions and extern declarations. A class's body is parsed with the member rules of 0020 §2; a compile-time block in it is `E0023` and rejects the call (0019 §2).
- **Duplicates** (decision 0016 §6; proposed for members): the class's name is checked against every attached declaration, as for functions. Two members of the injected class with the same name are duplicates within the call (`E0004`, decision 0016 §6) and reject it; no member of it is written later.
- **State and field types** (proposed): an injected class has no blocks, so it is complete when it is inserted. The host fixes its field types after inserting the call's declarations, in order, as for fields injected into a class ([§11](#11-injection-into-a-class)).
- **`FuncId`s** (proposed): its static functions are numbered at the class's position in the root, in member order ([§11](#11-injection-into-a-class)).
- **Example:** the module half of C3 (0019 §14): the first block injects `class Early { a: I32; b: I32; }`; the second block sees it, and `field_count(Early)` is `2`.

### 14. Names that are not introduced yet

A run that needs a member or declaration that construction has not introduced yet gets an ordinary error. Decision 0016 §8 keeps such `E0005` diagnostics in a failed block's outcome and reports them after the last block with a hint; this record extends that to classes.

*Amended 2026-12-24* (owner, #336 (2) and (4)), replacing the list `E0005`, `E0006`, `E0059` and the case "Otherwise" below:

- **Keep all** (#336 (2)): every diagnostic of code that a block requested (the check of its body, the functions whose BIR its run requested, header sites, nested evaluations and field types) or that fixing a field's type requested is kept, and reported after the last block with the label "needed when this compile-time block runs" on the block's `comptime` or "needed when this type is fixed" on the field's type position, unless the analysis of the constructed program reports the same code at the same primary span. A block never fails silently; this covers, for example, an `E0056` that only exists while a class is incomplete.
- **Rendered on the constructed program** (#336 (4)): a kept diagnostic gets the order hints below only if its name now denotes something of the expected kind, and it always gets the notes and helps that the constructed program would give, such as `` `y` is a field of `P`, not a static function `` or ``use `Self::helper()` ``.
- For `E0059`, the later block of the first case is a block of the class; the case "a module-level block that injected the class" cannot occur, because the left side of the path is then an unknown type (`E0006`).

- **Kept** (proposed, extends decision 0016 §8): the outcome of a block that is not performed or fails, and the record of a field's type ([§9](#9-construction-order)), keep every `E0005`, `E0006` and `E0059` from the check of the block's body and from the checks of the functions that the run requested.
- **After the last block** each kept diagnostic is resolved again in the constructed program:
  - **Injected by a later block** (owner #320 (5) for `E0059`; decision 0016 §8 for `E0005`): if the name now denotes a member or declaration injected by a **later** block, the diagnostic gets the note ``injected only by a later compile-time block; blocks run in source order``, a secondary label on that block's `comptime`, ``injected by this later compile-time block``, and the help ``move that block before this one``. For `E0059`, the later block is a block of the class, or a module-level block that injected the class.
  - **Written after the block** (owner #320 (2); proposed texts): if the name now denotes a **written** static function of the class that the class's state did not contain, the `E0059` gets the note ``a class is built in source order: `later` is written after `comptime@2:5`, which had not finished``, a secondary label on the function's name, ``written after the block``, and the help ``move it before the block`` (owner #320 (2)). The block named is the class's first unfinished block at the time of the check.
  - **Field types** (proposed): for a kept `E0006` in a field's type whose name now denotes a class injected by a later module-level block, the note and label of the first case, with the help ``move that block before `P` ``.
  - If the use is in a function rather than in the block's body or the field's type, a further secondary label is on the failing block's `comptime`, ``needed when this compile-time block runs`` (decision 0016 §8), or on the field's type position, ``needed when this type is fixed``.
  - **Otherwise** (decision 0016 §8): a kept diagnostic from a block's body or a field's type is reported unchanged; one from a function is dropped, because the final analysis reports it at the same place.
- **Fields** are not found by paths at all (0020 §8), so they need no hint; a field index that is not introduced yet is `E0056` with its note ([§2](#2-errors-of-the-intrinsics)).

### 15. Formatting and highlighting

#### Formatting token-sequence literals

These rules amend [decision 0008 §4](0008-formatting-rules.md#4-function-declarations-and-bodies) ([§17](#17-amendments)). Decision 0008 parses the contents of a literal on their own and formats them as declarations if they parse as a source file without a diagnostic; it keeps everything else as written, "and later the interpolation of Milestone 3b".

- **Splices are units** (owner #320 (9; review 2)): when the formatter parses a literal's contents, each splice of that literal (not of a nested one) is **one unit**, accepted wherever an **expression**, a **type** or a **name** may stand. The name positions are the names of fields, functions (also static functions and extern declarations) and classes, as in `` `{ $(field_name(P, 0)): I32; }` `` or `` `{ function $(name)() ~> I32 { 1 } }` `` (owner #320 (review 2)). A splice in any other position (a parameter name, the name after `::`, in place of a keyword or a delimiter) makes the contents fail to parse, so they are kept as written (proposed).
- **Only the formatter's parse** (proposed): the formatter does not evaluate splices, so it cannot know whether a spliced value gives one token. Accepting a splice as a name is a layout decision; whether the tokens that the splice produces form a valid name is checked when the sequence is injected ([§11](#11-injection-into-a-class), decision 0016 §5).
- **Order of the attempts** (owner #320 (9, 10)): the contents are
  1. formatted as **declarations** if they parse as a source file without a diagnostic (decision 0008 §4);
  2. otherwise formatted as **class members** if they parse as one or more class members (0020 §2) without a diagnostic (owner #320 (10)), by the class-body rules of 0020 §12: each member on its own line one level deeper than the line that opens the literal, one blank line around static functions and blocks, zero or one kept between two fields;
  3. otherwise **kept as written** (decision 0008 §4).

  Contents that parse both ways (only functions, only comments, nothing) are formatted as declarations; for them the two sets of rules give the same layout (proposed).
- **A splice in formatted contents** (owner #320 (9); proposed spacing): written `$(` expression `)`, with no space after `$(` or before `)`. The expression is formatted like an expression in that position, by the rules for calls, paths, literals and anonymous classes. The splice itself is never split and gets no trailing comma; a call inside it may be split by decision 0008 §6, with the splice's `)` as the token that must follow on the same line. Comments inside a splice are in continuation positions. A literal inside a splice is formatted by these rules relative to its own opening line and counts toward the nesting limit of 16 literals.
- **Syntax errors** (proposed): a splice is parsed with the file ([§4](#4-parsing-splices)), so a syntax error in it is a diagnostic of the file, and the erroneous declaration or member is kept verbatim (decision 0008 §7, 0020 §12).
- **Width** (decision 0008 §6, unchanged): a literal is measured up to its first line break.
- **Guarantees** (decision 0008 §9): idempotence holds, because formatted contents parse again in the same way; splices keep their tokens. The formatter task tests every prefix of `examples/reflect.bs` and of its formatted form (0020 §12).
- **The reference program** (owner #320 (9)): `examples/reflect.bs` becomes multi-line and is committed in its formatted form:

  ```text
  class Point {
      x: I32;

      comptime {
          inject(`{
              function seen() ~> I32 {
                  $(field_count(Self))
              }
          }`);
      }

      y: I32;
  }

  function main() ~> I32 {
      Point::seen()
  }
  ```

- **A spliced name** (owner #320 (review 2)): before and after.

  ```text
  function mirror(T: Type) ~> TokenSequence {
      `{ $(field_name(T, 0)): I32; function $(field_name(T, 0))() ~> I32 { 0 } }`
  }
  ```

  ```text
  function mirror(T: Type) ~> TokenSequence {
      `{
          $(field_name(T, 0)): I32;

          function $(field_name(T, 0))() ~> I32 {
              0
          }
      }`
  }
  ```

  The contents parse as class members with the splices as names, so they are formatted with the class-body rules. (Injecting them into a class would give a field and a static function with the same name, `E0004`; the formatter does not check this.)

- **Class members** (owner #320 (10)): before and after.

  ```text
  class Pair {
      comptime {
          inject(`{ a: I32; b: I32; function size() ~> I32 { 2 } }`);
      }
  }
  ```

  ```text
  class Pair {
      comptime {
          inject(`{
              a: I32;
              b: I32;

              function size() ~> I32 {
                  2
              }
          }`);
      }
  }
  ```

  The contents are not declarations, but they parse as class members. The two fields had no blank line between them, which is kept; the function is separated by one blank line.

#### Highlighting

- **Embedded code** (owner #320 (8)): in the TextMate grammar of decision 0018 §5, a splice inside a token-sequence literal is highlighted as **embedded code**. Proposed rule, part of the patterns of `token-sequence` before `$self`:

  | Element | Example | Scope |
  | --- | --- | --- |
  | Splice delimiters | `$(` and its `)` | `punctuation.section.embedded.splice.begin.backseat`, `…end.backseat` |
  | Splice | `$(field_count(Self))` | `meta.embedded.splice.backseat`, containing the Backseat rules |

- **Balanced parentheses** (proposed): inside a splice, a rule for parentheses (`(` to `)`, including itself and `$self`) keeps the `)` of a call from ending the splice; a literal inside a splice nests through `$self`.
- **Only in literals** (proposed): `$(` outside a literal is not highlighted as a splice; `$ (` is never one.
- **Tests** (decision 0018 §5): grammar tests cover a splice, a call inside a splice, a literal inside a splice with its own splice, `$ (` and `$(` outside a literal.

### 16. Open for record 3

**Flagged, not decided** (record 3, [#321](https://github.com/mgerhold/backseat/issues/321), decides the naming and identity of such copies): a literal can be injected more than once, by two blocks that call one helper, by two calls in one block, or once per evaluation of a literal with splices whose values differ. Every injection allocates new nodes with new AST IDs, so their identity is distinct, but:

- the **names** `type@L:C` of field sites (0020 §7) and `class@L:C` of anonymous classes (0020 §11) come from the position of the token inside the literal (0020 §11), so two copies have the same name, in diagnostics, in `dump bir --comptime` and in the generated symbols `class@L:C#n::name` (0020 §4);
- the **provenance spans** of the copies' nodes are the same, so diagnostics in two copies point at the same source text and differ only in the `inject` call or block labels;
- `comptime@L:C` is not affected: injected blocks are rejected.

Example: a helper `` function add() ~> Unit { inject(`{ inner: class { }; }`); } ``, called by the blocks of `class A` and `class B`, gives two sites `type@1:43` and two anonymous classes `class@1:43` with the same names.

### 17. Amendments

Each amended record has a dated note in its Status that links the section of this record, and short *Milestone 3b* notes in the amended sections; the texts below summarize them.

- **[Decision 0008](0008-formatting-rules.md):**
  - Status note: "Amended (by decision 0021, #320): the contents of a token-sequence literal are parsed with each splice `$(…)` as one unit where an expression, a type or a name may stand; contents that are not declarations but class members are formatted with the class-body rules of decision 0020 §12; splices are written `$(expression)` and never split (§4). The detailed rules are in decision 0021 §15."
  - §4, the bullet "Anything else is kept as written": "fragments that are not declarations or class members (`` `{ PORT }` ``, `` `{ 42 }` ``), contents with lexical or syntax errors, and contents with a splice where no expression, type or name may stand"; a new bullet "**Class members** (decision 0021 §15)" and a new bullet "**Splices** (decision 0021 §15)".
  - Overview row 4: "contents that parse as declarations, or else as class members, with splices as units, are formatted …".
  - §9: the reference program `examples/reflect.bs` joins the prefix tests (0020 §12).
  - Consequences: "The literal rules will be revisited when token sequences gain interpolation (Milestone 3b)" is replaced by a pointer to decision 0021 §15.
- **[Decision 0016](0016-token-sequences-and-inject.md):**
  - Status note: "Amended (by decision 0021, #320): splices are written with the token `$(` and parsed with the file (§1); the handle table also holds sequences created by splices and by `field_name`, with the lifetime of an input revision (§2); tokens carry an origin, and a spliced token without a span gets the splice's span (§4); `inject` in a class-level block parses class members and inserts them into the class, and an empty injection at the module level is ``expected a declaration, found the end of the token sequence`` (§4, §5); inside a class, a written member after the block is the duplicate of an injected one (§6); classes are built sequentially, and `E0059` gets the later-block hint (§8)."
  - §1: "Contents, trivia and spans": splices are the exception to "unparsed tokens" ([§4](#4-parsing-splices)); "Spans": "every injected token has a source span" holds for tokens of literals; created tokens follow decision 0021 §8.
  - §2: "One handle per literal" applies to literals without splices; the table of [§7](#7-host-created-token-sequences) replaces the sentence "no host method creates or resolves a sequence".
  - §4: the empty-injection message at the module level becomes ``expected a declaration, found the end of the token sequence``, help ``inject one or more declarations`` (proposed; decision 0017 allows extern declarations and decision 0019 classes to be injected, and decision 0020 §2 changed the stray-token message to "expected a declaration"); `Provenance::Injected::span` follows [§8](#8-provenance-of-spliced-tokens).
  - §5: in a class-level block, the tokens are parsed as class members ([§11](#11-injection-into-a-class)).
  - §6: inside a class, [§12](#12-duplicates-in-a-class) applies.
  - §8: kept diagnostics and hints also for `E0059`, `E0006` and field types ([§14](#14-names-that-are-not-introduced-yet)).
  - §9: spliced names resolve at the injection site; no hygiene ([§6](#6-what-may-be-spliced)).
- **[Decision 0019](0019-milestone-3b-plan.md):**
  - Status note: "Amended (by decision 0021, #320): `$(` is one token instead of `$` directly followed by `(` (§6, Grammar); a spliced token without a span gets the splice's span, and tokens taken over keep their spans (§5, §6); the types of a class's fields are fixed in source order during construction, and a class has one state that every run sees (§7); `E0056` for types that are not classes, `E0057` and their messages (§5, §15)."
  - §6, "Recognition": replaced by [§3](#3-the-splice-token) and [§4](#4-parsing-splices); "Spans and provenance": replaced by [§8](#8-provenance-of-spliced-tokens).
  - §7, "Order of runs" and "A class seen from elsewhere": construction also fixes field types ([§9](#9-construction-order)); the state of [§10](#10-the-state-of-a-partially-built-class). The last bullet ("The topic record on reflection decides the remaining details") is answered by [§10](#10-the-state-of-a-partially-built-class) and [§14](#14-names-that-are-not-introduced-yet).
  - Grammar: `splice = "$(" , expression , ")" ;` with `"$("` a token.
- **[Decision 0020](0020-classes-and-type-values.md):**
  - Status note: "Amended (by decision 0021, #320): the types of a declared class's fields, names included, are fixed once, in source order during construction (§7); injected static functions are numbered in member order (§4); literals with splices and with class members are formatted (§12); splices are highlighted as embedded code (§14)."
  - §7, "Names": except for the fields of a declared class, whose names are resolved when the type is fixed; "Field sites and blocks": replaced by [§9](#9-construction-order).
  - §4, "Program table": "injected functions as decided by decision 0016 and record 2" becomes "injected static functions in member order (decision 0021 §11)".
  - §12, "Token-sequence literals": the question left to record 2 is answered by [§15](#15-formatting-and-highlighting).
  - §14, "Syntax highlighting": "Splices are record 2's" points to [§15](#highlighting).
- **[Decision 0005](0005-milestone-1-grammar.md) §7:** a *Milestone 3b* note: `$(` is a two-character token (longest match) and joins the fixed multi-character symbol tokens ([§3](#3-the-splice-token)).
- **[Decision 0014](0014-transactions-and-compile-time-blocks.md) §3:** a *Milestone 3b* note: the action walks classes member by member, fixes field types and runs class-level blocks in source order ([§9](#9-construction-order)).
- **[Language design record](../language/language-design-decisions.md):** the Milestone 3b notes of §13 (the intrinsics, link to this record), §15 (splicing `$(…)`, link to [§3](#3-the-splice-token)–[§8](#8-provenance-of-spliced-tokens)) and §16 (the state of a partially built class, link to [§10](#10-the-state-of-a-partially-built-class)).
- **Development §6.1** lists `E0056` and `E0057` and the changed descriptions of `E0004`, `E0005`, `E0006`, `E0021`, `E0022`, `E0023`, `E0041` and `E0059` when the implementing tasks add them.

### Diagnostics

**Codes fixed here:** `E0056` and `E0057` (0019 §15), with the stages, messages and labels below. As in earlier records, message texts are initial wordings; the code, the stage and the primary label position are what this record decides.

"Injection labels" are those of decision 0016 §10: "these tokens are injected here" (or "injected here") on the `inject` call, the call-stack labels and the site label on the block's `comptime`.

| Code | Stage | Problem | Message | Primary label | Further labels, note, help | Example |
| --- | --- | --- | --- | --- | --- | --- |
| `E0056` | semantic, evaluation | field index out of range (new) | ``field index 2 is out of range for `Point`, which has 1 field so far``; ``field index 0 is out of range for `I32`, which has no fields`` | the index argument | call-stack labels, site label; note for non-classes: `only classes have fields`; note when fields are written later: ``a class is built in source order; fields written after `comptime@4:5` are not introduced yet`` | `class P { x: I32; comptime { FieldType(Self, 1); } y: I32; }`, label at 1:46 |
| `E0057` | semantic, type checking | a value whose type cannot be spliced (new) | ``a value of type `Unit` cannot be spliced into a token sequence`` | the splice `$(…)` | note: ``only `I32`, `TokenSequence` and named types can be spliced`` | ``inject(`{ function f() ~> Unit { $(unit) } }`)`` |
| `E0057` | semantic, evaluation | a negative `I32` or an anonymous type spliced (new) | ``a negative value cannot be spliced: `-3` ``; ``the anonymous type `class@3:5` cannot be spliced: it has no name`` | the splice `$(…)` | call-stack labels, site label; help for `I32`: `the language has no unary minus yet` | `` `{ $(read_env(`{ N }`)) }` `` with `N=-3` |
| `E0004` | injection; semantic, construction | a member injected into a class repeats a member introduced so far; a written member repeats an injected one (extended) | ``field `y` is declared more than once``; ``static function `seen` is defined more than once`` | the injected name: "injected again here"; the written name: "declared again here" | the first member: "first declared here" or "first injected here"; injection labels | [§12](#12-duplicates-in-a-class) |
| `E0005`, `E0059` | semantic, after the last block | a name injected only by a later block (labels added for `E0059`) | as today | the name | the later block: "injected by this later compile-time block"; note and help as decision 0016 §8 | [Examples](#examples) |
| `E0059` | semantic, after the last block | a static function written after the block (note, label, help added) | ``no static function `later` in class `Point` `` | the name after `::` | the function's name: "written after the block"; note ``a class is built in source order: `later` is written after `comptime@2:5`, which had not finished``; help ``move it before the block`` | [Examples](#examples) |
| `E0006` | semantic, after the last block | a field type naming a class injected by a later module-level block (note added) | ``cannot find type `Later` in this file`` | the name | the later block; note as decision 0016 §8; help ``move that block before `P` `` | `class P { x: Later; }` followed by a block that injects `class Later { }` |
| `E0021` | injection | no member in tokens injected into a class (new message) | ``expected a member, found the end of the token sequence`` | the closer `` }` ``: "expected a member" | injection labels; help ``inject one or more fields or static functions`` | ``class P { comptime { inject(`{ }`); } }`` |
| `E0021` | injection | no declaration in tokens injected at the module level (changed message) | ``expected a declaration, found the end of the token sequence`` | the closer `` }` `` | injection labels; help ``inject one or more declarations`` | ``comptime { inject(`{ }`); }`` |
| `E0021` | syntax | `$(` outside a literal; an empty splice (new messages) | ``unexpected `$(` ``; ``expected an expression, found `)` `` | the token | help: ``a splice `$(…)` is only allowed inside a token-sequence literal`` | `function main() ~> I32 { $(1) }` |
| `E0022` | syntax | unclosed splice (extended) | ``unclosed `$(` `` | the `$(`: "this splice is never closed" | help: ``add `)` to close the splice`` | `` `{ $(f( }` `` |
| `E0023` | injection | a block, nested class, extern declaration or access modifier injected into a class (extended) | as decision 0016 §10 and 0020 §2 | as there | injection labels | ``class P { comptime { inject(`{ comptime { } }`); } }`` |
| `E0041` | semantic, construction | the type of a field depends on itself (extended) | `compile-time evaluation depends on its own result` | the type position first in source order | note: ``cycle: type@1:14 → type@1:14`` | `class P { a: FieldType(Self, 0); }` |
| `E0049` | semantic, evaluation | `inject` executed while a field's type is fixed (extended) | as decision 0016 §10 | as there | as there | `class P { x: Emit(); }` with `Emit` calling `inject` |

- **No diagnostic of their own:** `FieldType` on a field whose type has an error ([§2](#2-errors-of-the-intrinsics), owner #320 (6)), and every failure through `HasErrors` or `Cycle` (decision 0014 §7).
- **Errors in injected code** at spliced tokens are labeled at the `$(…)` (owner #320 (11)).

### Grammar

Changes to the grammar of [decision 0020](0020-classes-and-type-values.md#grammar):

```ebnf
(* Lexical: a new two-character token, longest match, no trivia inside *)
SPLICE_OPEN     = "$(" ;

(* Expression grammar: stage 3 *)
token_sequence  = "`{" , { token | splice } , "}`" ;   (* splices of this literal; braces balance *)
splice          = "$(" , expression , ")" ;            (* ")" matched as in §4 *)

(* Injected tokens *)
injected_file    = declaration , { declaration } ;     (* module-level block: functions, extern declarations, classes *)
injected_members = member , { member } ;               (* class-level block: fields and static functions *)
```

- **Structural stage** (unchanged): a literal's group is still found by matching braces and literals (decision 0016 §1); splices need no structural rule.
- **Where a splice may stand:** anywhere among a literal's tokens; the file's parser does not parse the rest of the contents (decision 0016 §1). The tokens that a splice produces replace it before the sequence is parsed at an `inject` call ([§5](#5-evaluating-splices)), so a splice may produce a name, an expression, a type or any other tokens (0019 §6: a `TokenSequence` or a named `Type` gives identifier tokens). Only the formatter restricts its own parse to expression, type and name positions ([§15](#15-formatting-and-highlighting)).
- **Constraints that later checks reject:** a splice whose type cannot be spliced (`E0057`), a compile-time block, nested class, extern declaration or access modifier among injected members (`E0023`).

### Examples

**The reference program** `examples/reflect.bs`, in its formatted form ([§15](#15-formatting-and-highlighting)):

1. **Lexer:** line 7 contains `$(` at 7:17; the splice runs to the `)` at 7:36.
2. **Parsing:** the class has the members `x`, `comptime@4:5` and `y`. The literal's contents stay tokens; its splice is parsed as the call `field_count(Self)`.
3. **Construction** (§9): the root is `[class Point, main]`. The walk reaches `x` and fixes its type, the name `I32`. It reaches `comptime@4:5`: the body is checked (`Self` is `Point`; the splice has type `I32`, which can be spliced; `inject` takes a `TokenSequence`), and it runs. The splice calls `Host::field_count(Point)`: `Point`'s state is `x`, so the value is `1`. `Host::splice` creates the sequence `function seen() ~> I32 { 1 }`, whose `1` has the span 7:17–7:36. `inject` parses one static function, finds no member `seen` so far, and inserts it after the block: `[x, comptime@4:5, seen, y]`. The block commits. The walk reaches `y` and fixes its type. `main` is skipped.
4. **Constructed program:** `Point::seen()` resolves to the injected `seen`, of type `() ~> I32`. `fn0` is `Point::seen` and `fn1` is `main` (§11).
5. **Run:** exit status `1`; the differential run gives the same.

**A static function written after the block** (owner #320 (2)):

```text
class Point {
    comptime {
        Self::later();
    }

    function later() ~> I32 {
        1
    }
}
```

The body of `comptime@2:5` is checked when the block starts; `Point`'s state is empty, so `Self::later()` is `E0059` at 3:15, and the block is not performed. After the last block, `later` is a written static function of `Point`: the diagnostic gets the label "written after the block" at 6:14, the note and the help ``move it before the block``.

**A static function injected by a later block** (owner #320 (5)):

```text
class Point {
    comptime {
        Self::seen();
    }

    comptime {
        inject(`{ function seen() ~> I32 { 1 } }`);
    }
}
```

`E0059` at 3:15; the first block is not performed. The second block injects `seen`. After the last block, `seen` was injected by a later block: the label ``injected by this later compile-time block`` at 6:5, the note ``injected only by a later compile-time block; blocks run in source order`` and the help ``move that block before this one``.

**A failed block** (owner #320 (4)):

```text
class P {
    x: I32;

    comptime {
        inject(`{ y: I32; }`);
        FieldType(Self, 5);
    }

    comptime {
        inject(`{ function count() ~> I32 { $(field_count(Self)) } }`);
    }
}
```

The first block injects `y`; then `FieldType(Self, 5)` fails with `E0056` at 6:25, ``field index 5 is out of range for `P`, which has 2 fields so far``. The block rolls back and `y` is detached. The block counts as finished, so the second block runs and sees `x` only: `count` returns `1`.

**`FieldType` on an erroneous field** (owner #320 (6)):

```text
class P {
    a: Nope;

    comptime {
        inject(`{ function size() ~> I32 { $(field_count(Self)) } }`);
        FieldType(Self, 0);
    }
}
```

Construction fixes `a`'s type: `Nope` is `E0006` at 2:8, and `a` has the error type. The block injects `size` (its splice gives `1`: `field_count` counts `a`), then `FieldType(Self, 0)` fails without a diagnostic of its own, and the block rolls back. The only diagnostic is the `E0006`.

**A spliced name in injected code** (owner #320 (11)):

```text
class P {
    x: I32;

    comptime {
        inject(`{ function seen() ~> I32 { $(field_name(Self, 0)) } }`);
    }
}
```

`field_name` creates a sequence with the token `x` and no span; the splice takes it over and gives it its own span, 5:44–5:65. The injected `seen` has the body `x`, which names nothing in the file (fields are not values, 0020 §3): `E0005` ``cannot find `x` in this file`` with the primary label on the `$(…)` at 5:44, and the labels "injected here" on the `inject` call and "injected by this compile-time block" on `comptime@4:5`.

**Splicing a value that cannot be spliced:**

```text
function emit() ~> Unit {
    inject(`{ function f() ~> Unit { $(unit) } }`);
}
```

`E0057` at type checking, ``a value of type `Unit` cannot be spliced into a token sequence``, on the splice at 2:38.

## Alternatives

The owner chose among options on #320; the alternatives below are the options that were not chosen, followed by those of the proposed details.

- **Field types** (owner 1): **derived results**, evaluated whenever needed (0020 §7 as drafted): a field's type could change between two blocks that observe it, and a factory call in it would create a new type on every analysis. **Evaluated after all blocks**: `FieldType` in a block would need the type before the walk reaches it anyway.
- **Static functions and the sequential rule** (owner 2): **only fields are sequential**, static functions are visible wherever they are written. Two rules for one class, and a block could call a function whose own reflection would see a different class.
- **Duplicates** (owner 3): **the injection is the duplicate**, as at the module level. The block would fail for a member it cannot see.
- **A failed block** (owner 4): **stop building the class** after a failed block (its later blocks are not run). Every later block would report a cascade.
- **The later-block hint** (owner 5): **a plain `E0059`**. The cause, the order of blocks, would stay hidden, unlike at the module level.
- **`FieldType` on an erroneous field** (owner 6): **its own diagnostic**, or **returning the error type**. The first repeats the field's error; the second lets an error type escape into injected code.
- **The splice token** (owner 7): **`$` directly followed by `(`** checked by the parser (0019 §6 as planned). It needs adjacency checks in the expression stage, while a token is how `` `{ `` and `::` work.
- **Highlighting** (owner 8): **no rule**, so a splice reads like the code around it. A splice runs at a different time than the code it sits in, so it should look different.
- **Splices in name positions** (owner review 2): **only where an expression or a type may stand** (the draft). Generators that build names with `field_name` would stay unformatted.
- **Formatting literals with splices** (owner 9): **keeping them as written**, as decision 0008 did in Milestone 3a. The reference program, and every generator that uses splices, would stay unformatted.
- **Formatting class members** (owner 10): **keeping them as written**. Literals in class-level blocks would never be formatted.
- **Provenance** (owner 11): **every token of a splice points at the `$(…)`**. Errors in a sequence built elsewhere would point at the splice instead of the token's literal.
- **Proposed details:**
  - **`same_type` as a host method.** Uniform with the other intrinsics, but handle equality is identity (0020 §6) and needs nothing the host owns.
  - **Splicing with re-lexing** (token pasting: `x$(1)` as `x1`). Powerful, but lexing would depend on values, and spans of pasted tokens would have no meaning. Building names needs hygiene and strings, Milestone 4.
  - **Splicing a negative `I32` as two tokens `-` and the digits.** There is no unary minus, so the result would never parse.
  - **Keeping a spliced token without a span spanless.** Diagnostics at it would have no place in the source; the splice is where it entered the code.
  - **One state per viewer** (a field site sees only the members before it). It shrinks when construction moves from outside the class into it, and two runs at one point could disagree about the class.
  - **Keeping a field's early record after a rollback.** It would be computed from injections that no longer exist.
  - **Keeping a duplicate written member in the class.** Reflection would see two fields with one name.
  - **Trying class members before declarations** in the formatter. Contents that are both give the same layout; trying the file first keeps the rule of decision 0008 unchanged for every literal of Milestone 3a.
  - **A new code for names not introduced yet.** The fix is the same as for any unknown name, and the note says why (decision 0016 §8).

## Consequences

- **Documents changed with this record:** this record, the book's summary, the notes of [§17](#17-amendments) in decisions 0005, 0008, 0014, 0016, 0019 and 0020, and the language design record (§13, §15, §16). Development §6.1 lists `E0056`, `E0057` and the changed descriptions when the implementing tasks add them.
- **Record 3** ([#321](https://github.com/mgerhold/backseat/issues/321)) decides the names and identity of copies of an injected literal ([§16](#16-open-for-record-3)), and whether a type that a discarded field record created is reused ([§9](#9-construction-order)). It uses the intrinsics, splicing and the state of classes of this record; an anonymous class is complete when it is created.
- **Implementation tasks** (decision 0019, Consequences):
  - **syntax (1):** the token `$(`, splices in literals with their matching and recovery, `E0021` and `E0022` for splices, the entry point that parses injected tokens as class members;
  - **AST (2):** splice nodes in literals and their dump;
  - **splicing (4):** `Intrinsic::Splice`, `Host::splice`, the handle table of §7, token origins and provenance (§8), `E0057`;
  - **class-level blocks and reflection (5):** the construction walk and field records (§9), the state of classes (§10), injection into classes and injected classes (§11–§13), the hints (§14), the intrinsics with `E0056`, `examples/reflect.bs` in its formatted form and the module-half fixture;
  - **formatter (7):** §15 and the amendment of decision 0008;
  - **editor (8):** the splice rule of §15 and its grammar tests;
  - **validation (9):** fixtures for each example of this record and each diagnostic of the table.
- **Existing behavior that changes:** the module-level empty-injection message (`E0021`, [§11](#11-injection-into-a-class)) and its test in `backseat-sema`; the literal formatting of decision 0008 for literals with splices or class members.
