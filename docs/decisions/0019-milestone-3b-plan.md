# 0019 — Plan of Milestone 3b: types as values, reflection, classes and factories

## Status

*Accepted* (approved by the project owner, 2026-12-22, [#315](https://github.com/mgerhold/backseat/issues/315)). The project owner answered the planning questions of this record before drafting (2026-12-22, #315, section "Owner decisions (2026-12-22)" of the issue; the answers are numbered 1–15 there). In the review of PR [#318](https://github.com/mgerhold/backseat/pull/318) (#315, comment "Owner preferences (review of PR #318, decision 0019)"), the owner decided that the identity after an injection is checked by a `backseat-sema` test and a `dump bir` snapshot (1), accepted the rules for compile-time-only functions of [§8](#8-factories) (2) and the naming details of [§12](#12-naming-convention) (3), decided that a class has no member scope and its members are reached through `Self::` (4), and accepted all other proposed rules (5). The column "Source" in the overview records where each rule comes from: "owner (n)" is answer n on #315, "owner (review n)" answer n of the review; "proposed" marks a rule proposed by this record and accepted by the owner with it. All spellings are provisional unless a rule says otherwise (#315).

This record plans the milestone (owner 1). It fixes the scope and the rules that the plan cannot leave open. The details of each topic are decided by three topic records, written by later tasks ([Consequences](#consequences)): classes and type values, reflection, and factories and identity. Where this record and a topic record differ, the topic record amends this one explicitly.

This record amends the roadmap (§5 and §5.2, and the note of §5.1 on the source-level edit API), [decision 0012](0012-milestone-3-slices.md) (the deliverables of 3b), [decision 0014](0014-transactions-and-compile-time-blocks.md) (blocks as scheduled actions §3), [decision 0016](0016-token-sequences-and-inject.md) (out-of-scope interpolation, the handle per literal §2, what may be injected §4), [decision 0017](0017-first-output-slice.md) (`E0054`, §2 and §11) and the [language design record](../language/language-design-decisions.md) (naming §2.1 and §2.3, §10, §13, §16); see [§16](#16-amendments). Each amended record has a dated note in its Status; the design record has notes in the amended sections.

Amended 2026-12-22 (by [decision 0020](0020-classes-and-type-values.md), [#319](https://github.com/mgerhold/backseat/issues/319), approved by the project owner 2026-12-22): the intrinsics that produce types are spelled `FieldType` and `Memoize` instead of `field_type` and `memoize` (§5, §9, §14, §15; [decision 0020 §10](0020-classes-and-type-values.md#10-naming-convention)); type positions also accept path calls such as `P::Make()` and anonymous class expressions such as `class { x: I32; }`, and each type position that contains a call or an anonymous class expression is one evaluation site `type@L:C` (§4, §11, Grammar; [decision 0020 §7](0020-classes-and-type-values.md#7-type-positions)); `Self` outside a class in a type position is `E0006` (§2; [decision 0020 §5](0020-classes-and-type-values.md#5-self)); the representation of types is fixed (§3; [decision 0020 §6](0020-classes-and-type-values.md#6-the-type-type-and-type-values)); a static function of an anonymous class has the symbol `class@L:C#n::name` (§11; [decision 0020 §4](0020-classes-and-type-values.md#4-static-functions)). The other rules of this record stay valid.

Amended 2026-12-22 (by [decision 0021](0021-reflection.md), [#320](https://github.com/mgerhold/backseat/issues/320), approved by the project owner 2026-12-22): `$(` is one token instead of a `$` directly followed by `(` (§6, Grammar; [decision 0021 §3](0021-reflection.md#3-the-splice-token)); spliced tokens point to the `$(…)`, tokens taken over from a sequence keep their spans, and a taken-over token without a span gets the splice's span (§5, §6; [decision 0021 §8](0021-reflection.md#8-provenance-of-spliced-tokens)); the types of a class's fields are fixed once, in source order during construction or earlier at a request, and a class has one state that every run sees (§7; [decision 0021 §9](0021-reflection.md#9-construction-order), [decision 0021 §10](0021-reflection.md#10-the-state-of-a-partially-built-class)); `E0056` also for types that are not classes, and the messages of `E0056` and `E0057` (§5, §15; [decision 0021 §2](0021-reflection.md#2-errors-of-the-intrinsics), [decision 0021 §6](0021-reflection.md#6-what-may-be-spliced)). The other rules of this record stay valid.

Amended 2026-12-22 (by [decision 0022](0022-factories-and-identity.md), [#321](https://github.com/mgerhold/backseat/issues/321), approved by the project owner 2026-12-22): a creation belongs to the **innermost unit** (a site, a block run, a site of an anonymous type's static function keyed by (type, site), or a memo entry), not the outermost evaluation, and a logged type is reused only if the class expression and the evaluated member types are the same, otherwise a new type replaces the entry (§10; [decision 0022 §7](0022-factories-and-identity.md#7-the-creation-log)); a class type as a field's type is allowed unless the class then contains itself by value, the new error `E0061` (§3, §15; [§5](0022-factories-and-identity.md#5-self-containing-classes)); the creation order of anonymous types and factories as any compile-time-only function returning `Type` (§8; [§1](0022-factories-and-identity.md#1-compile-time-only-functions), [§3](0022-factories-and-identity.md#3-creating-an-anonymous-type)); the argument form and type of `Memoize`, zero-parameter factories, misses as nested evaluations, cached failures, and re-entry and `Memoize(Memoize(F))` as `E0060` (§9, §15; [§8](0022-factories-and-identity.md#8-memoize)); only static functions of anonymous types reachable at runtime from `main` are part of the program (§11; [§6](0022-factories-and-identity.md#6-static-functions-of-anonymous-classes)). The other rules of this record stay valid.

Amended 2026-12-26 (owner decision, [#379](https://github.com/mgerhold/backseat/issues/379), reverses [#156](https://github.com/mgerhold/backseat/issues/156)): the enclosing type is spelled `Self` and the instance receiver `self`, instead of `This` and `this` ([language design record §2.2](../language/language-design-decisions.md#22-receiver-syntax)). `Self` keeps exactly the rules that `This` had (§2, [decision 0020 §5](0020-classes-and-type-values.md#5-self)): a name, not a keyword, reserved for the enclosing class, with the same diagnostics and codes. `This` is an ordinary name again, and `self` stays one until receivers come with instances (Milestone 5). The receivers of §17 are spelled `self`, `self@` and `self@mutable`. The rules and examples of this record use the new spelling. The other rules of this record stay valid.

Amended 2026-12-29 (by [decision 0031](0031-milestone-4-plan.md), [#475](https://github.com/mgerhold/backseat/issues/475), *proposed*, pending the project owner's approval): the source-level edit API is not part of Milestone 4; its target moves (proposed: Milestone 6) ([§13](#13-the-source-level-edit-api); [decision 0031 §14](0031-milestone-4-plan.md#14-deferred-items)). The other rules of this record stay valid.

## Context

[Milestone 3b](../architecture/roadmap.md#52-milestone-3b--types-as-values-reflection-classes-and-factories) addresses the architectural risks "reflection and nominal identity" ([decision 0012](0012-milestone-3-slices.md)). Its acceptance criteria, kept verbatim since decision 0012:

- **C3:** Reflection observes the declarations introduced so far in a partially constructed class or module.
- **C7:** Independent factory invocations yield distinct nominal types unless sharing was explicitly requested; invalidation does not accidentally change identity or replay observable actions within the same evaluation.

What exists after Milestones 3a–3a.2: compile-time expressions and `comptime let` ([decision 0009](0009-compile-time-expressions.md)), the interpreter and its host ([decision 0010](0010-interpreter-and-host-interface.md)), compile-time blocks among the declarations that run in source order, each in an AST transaction ([decisions 0013](0013-compile-time-blocks.md), [0014](0014-transactions-and-compile-time-blocks.md)), the capability gate and its read log ([decision 0015](0015-capability-gate.md)), token sequences with `inject` ([decision 0016](0016-token-sequences-and-inject.md)), function parameters and extern C functions ([decision 0017](0017-first-output-slice.md)), and the editor integration ([decision 0018](0018-editor-integration.md)).

What is missing (#315):

- classes, a type of types, `Bool`, operators and `::`;
- interpolation into token sequences, so `inject` takes only constant code.

Conflicts that the plan resolves (#315):

- **`E0054`** of decision 0017 forbids using parameters in compile-time contexts, but factories need compile-time parameters (language design record [§10](../language/language-design-decisions.md#10-type-expressions-type-factories-and-inference)). Resolved by [§8](#8-factories).
- **Conservative invalidation** re-evaluates compile-time sites after every injection, commit and rollback (decision 0014), which would mint a new type on every re-analysis. Resolved by [§10](#10-identity-across-re-analysis).
- **Roadmap §5.1** promises a source-level edit API "with reflection in 3b". Resolved by [§13](#13-the-source-level-edit-api).
- **`std::comptime::memoize`** (design record §10) needs a `std` library that doesn't exist yet. Resolved by [§9](#9-sharing-memoize).

**Out of scope** ([§17](#17-out-of-scope)): instances and class values, methods with receivers, `Bool` and operators, the reflection handle hierarchy, the edit API, `std` paths, universal function call syntax ([#316](https://github.com/mgerhold/backseat/issues/316), open), and the implementation.

Guiding principle, as in decisions 0005, 0009, 0013 and 0017: **accept the smallest set of programs that runs the reference program and the milestone's companion fixtures, and reject everything else.** A form rejected now can be given a meaning later without breaking any program that compiles today.

## Decision

### Overview

| # | Question | Rule | Source |
| --- | --- | --- | --- |
| 1 | Slicing and records | one milestone 3b (roadmap §5.2); this planning record plus one record per topic: classes and type values, reflection, factories and identity | owner (1) |
| 2 | Classes | `class Name { … }` among the declarations, with fields, class-level `comptime` blocks and static functions; no instances | owner (2; review 4: lookup), proposed (syntax details, injected classes) |
| 3 | Type of types | the built-in type `Type`; a type name in an expression is a value of type `Type`; `Type` values are compile-time-only | owner (3), proposed (values, runtime use) |
| 4 | Type positions | names (including compile-time names holding a type and factory parameters) and compile-time calls such as `Box(I32)`; each call is its own factory invocation | owner (4), proposed (evaluation sites) |
| 5 | Reflection | four intrinsics: `field_count`, `field_type`, `field_name`, `same_type`, returning `I32`, `Type` or `TokenSequence`; no `ClassInfo`/`FieldInfo` | owner (5), proposed (signatures, order, errors) |
| 6 | Splicing | `$(…)` inside a token-sequence literal splices a compile-time value; `I32`, named `Type` and `TokenSequence` values may be spliced | owner (6), proposed (what may be spliced, evaluation) |
| 7 | "Introduced so far" | a class is built sequentially: a block sees the members written before it and earlier injections; the module keeps decision 0016 §8 | owner (7), proposed (state of a class seen from outside) |
| 8 | Factories | compile-time-only functions (any `Type` in the signature) returning an anonymous `class { … }`; their parameters are compile-time values (amends `E0054`) | owner (8; review 2: evaluation per call, `E0038`, `TokenSequence`) |
| 9 | Sharing | the built-in intrinsic `memoize(F)`, keyed by the arguments (type identity or `I32` value) | owner (9), proposed (call forms, scope of the table) |
| 10 | Identity | creating a fresh type is a logged action per evaluation site and occurrence; re-analysis reuses the logged type | owner (10), proposed (key, lifetime of the log) |
| 11 | Static calls and code generation | `Point::seen()`; no class values in LLVM; static functions lowered as ordinary functions with generated symbol names | owner (11, 14), proposed (symbol names, paths) |
| 12 | Naming convention | enforced as an error, both halves | owner (13; review 3: what counts as type-valued, caseless names, extern names, one code) |
| 13 | Edit API | deferred; the roadmap §5.1 note is amended | owner (12), proposed (target milestone) |
| 14 | Reference program | `examples/reflect.bs`, exit status `1`, plus companion fixtures (module half of C3, freshness, `memoize`, identity) | owner (15; review 1: how identity is checked), proposed (fixture programs) |
| 15 | Diagnostics | new codes `E0055`–`E0060`; extended meanings of existing codes | owner (13: an error), proposed (codes, stages) |
| 16 | Amendments | the roadmap and decisions 0009, 0012, 0014, 0016 and 0017; the language design record | proposed |
| 17 | Out of scope | instances, receivers, `Bool` and operators, the reflection hierarchy, the edit API, `std` paths, UFCS | owner (2, 5, 9, 12; #316), proposed (list) |

### 1. Roadmap and records

- **One milestone** (owner 1): Milestone 3b stays one slice, roadmap §5.2, with its name and section number. It is not split into 3b.1, 3b.2.
- **Records** (owner 1): this planning record, then one record per topic, following the pattern of decisions 0013–0016 for Milestone 3a:
  - **classes and type values** ([§2](#2-classes), [§3](#3-the-type-type), [§4](#4-type-positions), [§11](#11-static-calls-and-code-generation), the [naming convention](#12-naming-convention));
  - **reflection** ([§5](#5-reflection-intrinsics), [§6](#6-splicing), [§7](#7-introduced-so-far));
  - **factories and identity** ([§8](#8-factories), [§9](#9-sharing-memoize), [§10](#10-identity-across-re-analysis)).
- **Roadmap §5.2** (proposed): the refined deliverables, the reference program, precise acceptance criteria next to C3 and C7, and an "explicitly out of scope" list, as for §5.1.1 and §5.1.2. C3 and C7 keep their texts (decision 0012 §3).
- **Start** (proposed): the topic records start after this record is accepted; the implementation tasks after the topic record they depend on ([Consequences](#consequences)).

### 2. Classes

- **Contents** (owner 2): a class has **fields**, **class-level compile-time blocks** and **static functions**. There are **no instances**: no class values, no field access, no initialization and no methods with receivers. Values, field access and initialization stay in [Milestone 5](../architecture/roadmap.md#7-milestone-5--ownership-and-borrowing-proof) ("simple value-semantic classes, local bindings, field access and initialization").
- **Declaration** (proposed): `class Name { members }` among the declarations of a file, in any order with functions, extern declarations and compile-time blocks. `class` becomes a keyword; no Backseat program of the repository uses it as a name.
- **Members** (proposed):
  - a **field** `name: Type;`, whose type is a [type position](#4-type-positions);
  - a **static function**, written like a module-level function (`function seen() ~> I32 { … }`). A function in a class has no receiver, so it is static (design record [§2.2](../language/language-design-decisions.md#22-receiver-syntax): "A method without a receiver is static");
  - a **class-level compile-time block** `comptime { … }`, with the rules of module-level blocks (decision 0013 §2: expression statements, no bindings), named `comptime@L:C` like them.
- **Not members in 3b** (proposed): nested classes, extern declarations and access modifiers (`public`, `private`, `protected`); each is "not supported yet" (`E0023`). Members are private by default in the design (§6), but without instances and without modules there is nothing that access control could protect yet.
- **Namespace** (proposed): classes share the namespace of the file with functions and extern declarations (decision 0005 §5, decision 0017 §6); a class and a function with the same name are `E0004`. The members of one class share one member namespace: two fields, two static functions or a field and a static function with the same name are `E0004` (design record §2.1: "Member names must resolve unambiguously").
- **Lookup inside a class** (owner, review 4): a plain name inside a class (in a static function's body, a block or a field type) does **not** find the class's members; it is looked up as in a module-level function (bindings, parameters, the file's declarations, the built-in scope). Members are reached through a path, inside the class preferably `Self::helper()` ([§11](#11-static-calls-and-code-generation)); `Point::helper()` is valid as well. One lookup rule avoids a member scope whose fields would be names without values. A future linter flags `Point::…` inside `class Point` and suggests `Self::…` ([§17](#17-out-of-scope)).
- **`Self`** (design record §2.1; proposed resolution): inside a class, the name `Self` denotes the enclosing class, as a value of type `Type` and in type positions. It is a name, not a keyword: outside a class it is an unresolved name (`E0005`, with the note `` `Self` is only available inside a class ``). In an anonymous class ([§8](#8-factories)) it denotes the anonymous class.
- **Injection into a class** (owner 6, 7; proposed scope): `inject` called during the run of a class-level block inserts into that class, after the block and after the members that its run injected before (the originating call site of decision 0016 §7, now a class block). The tokens are parsed as **class members**: fields and static functions. Injected compile-time blocks are rejected as at the module level (`E0023`, decision 0016 §4); nested classes and extern declarations are not members.
- **Injected classes** (proposed; amends decision 0016 §4): at the module level, `inject` may generate class declarations, as it may generate functions and extern declarations (decision 0017 §3). The reason of decision 0017's review (B) applies: a class has a name and a provenance like a function, and rejecting it needs a reason of its own. A compile-time block inside an injected class is rejected like an injected module-level block (`E0023`). The module-level companion fixture needs it ([§14](#14-reference-program-and-companion-fixtures)).

### 3. The type `Type`

- **Spelling** (owner 3): the type of types is `Type`, a name of the built-in scope next to `I32`, `Unit` and `TokenSequence`, looked up like them (decision 0005 §5): a declared class named `Type` takes precedence. Example: `function Box(T: Type) ~> Type`.
- **Type values** (proposed): a name that denotes a type (a built-in type, a class, `Self`, a compile-time name holding a type) is, used as an expression, a **value of type `Type`**. This amends `E0008` ("a name in an expression denotes a type, not a value"), which stays for intrinsics that are not called. `Type` itself is a type, so `Type` is a value of type `Type`.
- **Compile-time-only** (owner 8, proposed details): `Type` values exist only during compile-time execution, like `TokenSequence` values (decision 0016 §2):
  - a function whose **signature involves `Type`** (a parameter or the return type) is **compile-time-only** (owner 8), like one whose signature involves `TokenSequence`;
  - a `Type` value used in a runtime context of a function reachable at runtime is a **compile-time-only operation**, reported by `E0048` (extended), as are calls of the new intrinsics and anonymous class expressions;
  - a `Type` value cannot be transferred to runtime: `comptime I32` in a runtime context is `E0039`.
- **Interpreter** (proposed): the interpreter sees a type as an opaque **handle** to a host-owned type, like `TokenSequenceHandle` (decision 0016 §2). Its identity is the handle's: two handles are the same type exactly when they are equal. The topic record fixes the representation.
- **Class values** (owner 2, 11; proposed code): a class type cannot be the type of a parameter or the return type of a function, in a runtime or a compile-time-only function: there are no class values. Both are the new error **`E0058`**, "class values are not supported yet". A class type as the type of a **field** is allowed: fields have no values in 3b.

### 4. Type positions

- **What may stand there** (owner 4): a **name**, including a compile-time name that holds a type (a `comptime let` binding, a factory parameter `T: Type`, `Self`), or a **compile-time call** that returns a type, such as `x: Box(I32)` or `memoize(Box)(I32)`.
- **Where** (proposed): the type of a field, of a parameter and the return type; the left side of `::` ([§11](#11-static-calls-and-code-generation)). There are no type annotations on bindings yet. Parameter names stay invisible in the types of their own header (decision 0017 §2), so `function F(T: Type) ~> Box(T)` is `E0005` at the second `T`; types that depend on parameters are not part of 3b.
- **Compile-time contexts** (design record §10: "Type positions are implicitly compile-time contexts"; proposed details):
  - A type position in a declaration (a field of a declared class, a header, the left side of a `::` in a function body) is an **evaluation site** of its own, evaluated once per (internal) revision like a `comptime` expression (decision 0010 §5).
  - A type position inside code that already runs at compile time (the fields of an anonymous class expression, a header inside one) is evaluated **as part of that run**, when the class expression is evaluated.
  - The nesting rule `E0037` concerns the keyword `comptime`; a type position is not a nested `comptime`.
- **Each call is its own invocation** (owner 4): two positions `Box(I32)` are two evaluations and two calls of the factory, so they denote **two distinct types** unless the factory is memoized ([§9](#9-sharing-memoize)).
- **Result** (proposed): the value of a type position must be of type `Type`. A name that does not denote a type stays `E0007`; a call whose result is not a `Type` (`x: answer()`) is `E0007` as well, with the message ``expected a type, found a value of type `I32` ``.

### 5. Reflection intrinsics

- **Surface** (owner 5): a small fixed set of intrinsics over `Type` values, returning `I32`, `Type` or `TokenSequence`. There is no `MetaInfo`, `ClassInfo` or `FieldInfo` hierarchy and no pattern matching on reflection results (design record [§13](../language/language-design-decisions.md#13-reflection-and-type-inspection)); they follow once the language has the values to express them.
- **Signatures** (proposed):

  ```text
  field_count(type: Type) ~> I32
  field_type(type: Type, index: I32) ~> Type
  field_name(type: Type, index: I32) ~> TokenSequence
  same_type(first: Type, second: Type) ~> I32
  ```

  - `field_count` is the number of fields of a class **introduced so far** ([§7](#7-introduced-so-far)); a type that is not a class (`I32`, `Unit`, `TokenSequence`, `Type`) has 0 fields.
  - **Field order** is the order of the class's members as they stand: written fields in source order, an injected field at the place where it was inserted (after the injecting block and its earlier injections). Index 0 is the first field.
  - `field_type` is the field's type; `field_name` is a token sequence holding exactly the field's name as one identifier token, the form that `read_env` already takes (decision 0015 §2). It has no source span (`Provenance` span `None`, which decision 0016 §4 kept for this case).
  - `same_type` is `1` if both values are the same type (the same nominal identity, [§10](#10-identity-across-re-analysis)) and `0` otherwise. There is no `Bool` yet; `1` and `0` are provisional, until `Bool` exists.
- **Intrinsics** (decision 0015 §5): the four names are intrinsics of the built-in scope, looked up after the declared functions; they are compile-time-only (their signatures involve `Type`), so a call reachable at runtime is `E0048`. Arity and argument types are checked like other calls (`E0010`, `E0012`).
- **Index out of range** (proposed): an index below 0 or not below the number of fields introduced so far is the new program error **`E0056`**, reported when the call is executed, with the call-stack and site labels of decision 0010 §8. The evaluation fails; in a block, the block rolls back (decision 0014 §7).
- **Read-only** (owner 5): the intrinsics inspect; they do not edit. Edits stay with `inject` ([§13](#13-the-source-level-edit-api)).

### 6. Splicing

- **Form** (owner 6, provisional spelling): inside a token-sequence literal, `$(expression)` **splices** a compile-time value into the sequence: ``inject(`{ function seen() ~> I32 { $(field_count(Self)) } }`)``.
- **Recognition** (proposed, provisional): a `$` token directly followed by `(`, without trivia between them, inside the contents of a literal starts a splice; the splice ends at the matching `)`. A `$` not followed by `(` stays an ordinary token of the sequence. A splice belongs to the **innermost** literal that contains it: a splice inside a nested literal is evaluated when that nested literal is evaluated, not when the outer one is. Outside literals, `$` is an unexpected token as today.
- **Evaluation** (proposed): the expression of a splice is parsed by the expression stage and checked in the scope of the literal: it sees the parameters and bindings that the literal sees, under the same rules (a `comptime let` binding used in a splice in a runtime context is still `E0038`, except in compile-time-only functions, [§8](#8-factories)). A literal evaluates its splices from left to right **each time it is evaluated**, so a literal with splices creates a new token sequence on every evaluation (a host action; amends the "one handle per literal" rule of decision 0016 §2 for such literals; literals without splices keep it).
- **What may be spliced** (proposed, provisional until hygiene in Milestone 4):

  | Value | Spliced as |
  | --- | --- |
  | `I32` | one integer literal token, in decimal: `$(field_count(Self))` with 1 fields gives `1`. A negative value is `E0057`: the language has no unary minus. |
  | `TokenSequence` | its tokens, inserted as they are (this is concatenation); their spans and provenance are kept |
  | `Type` of a **named** type (a declared class, a built-in type) | one identifier token holding the type's name, resolved at the injection site like every injected name (decision 0016 §9, no hygiene) |
  | `Type` of an **anonymous** type ([§8](#8-factories)) | `E0057`: it has no name that the injection site could resolve |
  | `Unit`, a function, a memoized factory | `E0057` |

- **Diagnostics** (proposed): a value that cannot be spliced is **`E0057`**: statically by type checking when its type alone rules it out (`Unit`, functions), and when the splice is evaluated for a negative `I32` or an anonymous type, with the call-stack and site labels of decision 0010 §8.
- **Spans and provenance** (proposed): tokens created by a splice (an integer, a name) have no span of their own; nodes parsed from them have the splice's span (the `$(…)`) as their provenance span, so diagnostics in injected code point at the splice.
- *Amended by [decision 0021 §3](0021-reflection.md#3-the-splice-token)–[decision 0021 §8](0021-reflection.md#8-provenance-of-spliced-tokens):* `$(` is a token; a splice runs to its matching `)`; a spanless token taken over by a splice gets the splice's span.

### 7. "Introduced so far"

- **A class** (owner 7) is built **sequentially** (design record [§16](../language/language-design-decisions.md#16-classes-modules-and-lifecycle-hooks)): a class-level block sees the members written **before** it, plus the members that **earlier** blocks of the class and its own run so far injected. In `class P { x: I32; comptime { … field_count(Self) … } y: I32; }` the block sees `x`, not `y`.
- **The module** (owner 7) keeps [decision 0016 §8](0016-token-sequences-and-inject.md#8-order-and-visibility): a block sees **all written declarations** of the file plus what earlier blocks, and its own run so far, injected.
- **Order of runs** (proposed; amends decision 0014 §3): the action "construct the program" runs **every compile-time block of the input, module-level and class-level, in source order**, each in its own transaction. A class-level block inside a class runs at its position in the file.
- **A class seen from elsewhere** (proposed): while the program is constructed, the state of a class is its written members up to its first block that has not run yet, plus what its blocks that have run injected. A class without blocks is complete from the start. After the last block, every class is complete. So a module-level block written before `class P` sees `P` with `x` only, and one written after it sees `x`, the injections of `P`'s block and `y`.
- **Functions** (decision 0016 §8, unchanged): a function, a static function included, is checked when a run first requests it, in the program as it stands; ordinary analysis after the last block sees the complete program. Static functions called by `main` therefore see complete classes.
- The topic record on reflection decides the remaining details (kept `E0005` diagnostics of class blocks, a class's state during its own blocks' failed runs).
- *Decided by [decision 0021 §9](0021-reflection.md#9-construction-order), [decision 0021 §10](0021-reflection.md#10-the-state-of-a-partially-built-class) and [decision 0021 §14](0021-reflection.md#14-names-that-are-not-introduced-yet):* construction fixes each field's type once; a class has one state, its written members up to its first unfinished block plus its injections; a failed block counts as finished; kept `E0005`, `E0006` and `E0059` diagnostics get the hints of decision 0016 §8.

### 8. Factories

- **Shape** (owner 8): a **type factory** is a compile-time-only function (any `Type` parameter or result makes it so, [§3](#3-the-type-type)) whose body evaluates an **anonymous class expression** `class { … }`:

  ```text
  function Box(T: Type) ~> Type {
      class {
          value: T;
      }
  }
  ```

- **Anonymous class expression** (proposed): `class { members }` is an expression of type `Type`. Its members are fields and static functions; a compile-time block in it is "not supported yet" (`E0023`). Evaluating it **creates a fresh nominal type** (a host action, architecture [§6](../architecture/architecture.md#6-semantic-state-management): "Create a fresh nominal type"), with the fields' type positions evaluated as part of the creation ([§4](#4-type-positions)). It may stand in any compile-time context, not only in factories; in a runtime context of a function reachable at runtime it is `E0048`.
- **Compile-time parameters** (owner 8): the parameters of a compile-time-only function are **compile-time values**. They may be used in compile-time contexts of its body, including the type positions of an anonymous class. This **amends `E0054`** of decision 0017 for such functions; it stays for parameters of every other function. The amendment covers (owner, review 2) every compile-time-only function, including those that are compile-time-only through `TokenSequence`.
- **Evaluation per call** (owner, review 2): the body of a compile-time-only function runs only at compile time, so its `comptime` expressions and `comptime let` initializers are evaluated **as part of each call**, in the running frame, not as evaluation sites at BIR construction. Otherwise a compile-time context that uses a parameter would have no value for it.
- **Bindings** (owner, review 2): in a compile-time-only function, a `comptime let` binding may also be used in runtime contexts of the body (`E0038` is not reported there): the body never runs natively, so the boundary that `E0038` protects does not exist in it.
- **Fresh identity** (design record §10, criterion C7): every evaluation of a class expression creates a new type, so independent invocations of a factory yield distinct nominal types: `same_type(Box(I32), Box(I32))` is `0`.

### 9. Sharing: `memoize`

- **Intrinsic** (owner 9): sharing is requested with a built-in intrinsic `memoize(F)` of the built-in scope, not `std::comptime::memoize` (design record §10), because there is no `std` yet. It moves into `std` later.
- **Keys** (owner 9): the arguments of a call of the memoized factory. A `Type` argument is compared by type identity, an `I32` argument by value.
- **Call forms** (proposed): `memoize(F)` returns a **memoized factory**, a compile-time-only value with `F`'s signature. It is called directly, `memoize(Box)(I32)`, or through a `comptime let` binding, `comptime let SharedBox = memoize(Box);` and then `SharedBox(I32)`, also in type positions. The call through the binding amends `E0040` ("calling a function through a binding is not supported yet") for memoized factories only: the binding's value is known when the call is checked, so the call stays direct.
- **The table** (proposed): there is one memo table **per factory** (`memoize(Box)` in two places shares one table, design record §10: "keyed to the callable/factory"). The first call with a key calls `F` and records the result; every later call with an equal key returns the recorded type without calling `F`. So `same_type(memoize(Box)(I32), memoize(Box)(I32))` is `1`.
- **What may be memoized** (proposed): `F` must be a declared function whose return type is `Type` and whose parameters all have type `Type` or `I32`. Anything else (a function returning `I32`, a factory with a `TokenSequence` parameter, an intrinsic, a non-function) is the new error **`E0060`**, at the argument of `memoize`.
- **Not replayed** (proposed, C7): the memo table is a record of actions like the read log of decision 0015 §6: it survives internal revisions and the rollback of abandoned evaluations, and is discarded with the input revision ([§10](#10-identity-across-re-analysis)). A failed block's memo entries are kept, like its reads.

### 10. Identity across re-analysis

- **Rule** (owner 10): creating a fresh type is a **logged action** per **evaluation site and occurrence**. Re-analysis reuses the logged type and never creates another, like the read log of [decision 0015 §6](0015-capability-gate.md#6-recording-reads-and-invalidation).
- **Key** (proposed): the outermost evaluation that the creation runs in (a `comptime` expression, a `comptime let` initializer, a type position, or a compile-time block's run), identified by its AST ID, which is stable across edits (decision 0014 §1); and the **occurrence**: the number of types that this evaluation's run created before, counting from 0. In `comptime same_type(Box(I32), Box(I32))`, the two creations are occurrences 0 and 1 of one site, so they stay two types.
- **Re-analysis** (proposed): when an internal revision (an injection, a commit, a rollback) discards the derived results and an evaluation runs again, its k-th creation returns the logged type of occurrence k instead of creating one. The type keeps its members as created; the class expression is not evaluated again for it.
- **Lifetime** (proposed): the log belongs to the **input revision**, like the read log: internal revisions, the rollback of abandoned evaluations and failed blocks do not discard it; `set_input`, `set_execution_policy` and `set_environment` start a new revision, which discards it. Across input revisions types are created anew, which no program can observe, since types are compile-time-only.
- **Declared classes** (proposed): a declared class's identity is its declaration's AST ID; it needs no log.
- The topic record on factories and identity decides the representation and how the log interacts with cancellation.

### 11. Static calls and code generation

- **Call syntax** (owner 14): a static function is called with a path, `Point::seen()`. `.` stays free for calls on values and a possible universal function call syntax ([#316](https://github.com/mgerhold/backseat/issues/316)).
- **`::`** (proposed): a new two-character token `::`, like `~>` (design record §2.3), which decision 0017 §2 kept free. A path is `type :: name`; its left side is a [type position](#4-type-positions) (a name or a compile-time call), so `A::get()` works in runtime code for a `comptime let A` holding a type, and `Box(I32)::get()` is a fresh invocation. In 3b a path must be the callee of a call; a path that is not called is "not supported yet" (`E0023`).
- **Errors** (proposed): a left side that is not a type is `E0007`; a name that is not a static function of the class (missing, or a field) is the new error **`E0059`**, ``no static function `seen` in class `Point` ``, with a note naming a field of that name if there is one.
- **No class values in LLVM** (owner 11): types have no runtime representation; nothing of a class reaches LLVM except its static functions.
- **Static functions** (owner 11): each is lowered as an ordinary function with **internal linkage** (decision 0006 §3) and a **generated symbol name** (proposed): the class's name, `::` and the function's name (`Point::seen`), which no Backseat function name can collide with; for an anonymous class, a generated class name with a number unique in the program (for example `class.0::get`). The exact spelling is the implementing task's choice, reviewed in the LLVM dump snapshot.
- **Compile-time-only static functions** (proposed): a static function whose signature involves `Type` or `TokenSequence` is compile-time-only and gets the trapping body of decision 0016 §2.
- **Which static functions of anonymous types are part of the program** (proposed): at least those reachable at runtime from `main`; the topic record on factories decides how they are collected from the created types.

### 12. Naming convention

- **Enforced as an error, both halves** (owner 13; design record [§2.1](../language/language-design-decisions.md#21-core-spellings) and [§2.3](../language/language-design-decisions.md#23-lexical-structure)):
  - **uppercase:** names of types (classes) and of **type-producing** functions;
  - **lowercase:** ordinary functions, parameters and bindings, and fields.
- **Type-valued names** (owner, review 3): the rule follows what a name denotes, not its declaration kind:
  - a **parameter** of type `Type` (`T: Type`) is uppercase; other parameters are lowercase;
  - a **`comptime let` binding** whose value has type `Type` (`comptime let A = Box(I32);`) or is a type-producing function (`comptime let SharedBox = memoize(Box);`) is uppercase; other bindings are lowercase;
  - a **function or static function** whose return type is `Type` is uppercase (it produces a type); other functions are lowercase;
  - a **field** is lowercase, whatever its type.
- **Case of a name** (owner, review 3): the first character that is not `_` decides. It is uppercase if it has the Unicode property `Uppercase` or is titlecase, lowercase if it has the property `Lowercase`. A name whose deciding character is caseless (a CJK letter, or none, as in `_1`) satisfies both rules.
- **Exceptions** (owner, review 3): the names of **extern functions** are C symbols, written verbatim (decision 0017 §6), and are not checked. Names whose type has an error are not checked, to avoid cascades.
- **Code** (owner, review 3): one new code, **`E0055`**, for both halves, because the fix is the same (rename), reported by name resolution at the name in its declaration; for bindings, after the initializer's type is known. Message: ``function `answer` must start with a lowercase letter``, help: ``rename it to `answer` `` with the converted first letter.
- **Existing programs** (owner, review 3): tests that shadow built-in names with ordinary declarations (`function I32`, `comptime let I32`, `function TokenSequence` in `backseat-sema` tests) become `E0055` errors and are changed by the implementing task. Examples and fixtures follow the convention already.

### 13. The source-level edit API

- **Deferred** (owner 12): rename and replace from compile-time code are not part of 3b. The note of roadmap §5.1 ("a source-level edit API comes with reflection in Milestone 3b") is amended.
- **Target** (proposed): **Milestone 4**, whose library-defined transformations rewrite ASTs from compile-time code; not before Milestone 3c. Criterion C4 stays validated at the level of the AST store's API.
- *Milestone 4* (proposed, [decision 0031 §14](0031-milestone-4-plan.md#14-deferred-items), [decision 0031 §23](0031-milestone-4-plan.md#23-open-points-for-the-owner), pending the project owner's approval): the owner kept the edit API out of Milestone 4 (owner Q14 on #475): operators get their meaning from transformers that return tokens, not from AST edits. Proposed new target: Milestone 6, together with edit capabilities as values.

### 14. Reference program and companion fixtures

#### The reference program

`examples/reflect.bs` (owner 15), in the formatting that the classes topic record is expected to decide:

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

- **Construction:** the only block is `Point`'s. It sees `x`, not `y` ([§7](#7-introduced-so-far)); `field_count(Self)` is `1`, spliced as the token `1`; `inject` inserts `function seen() ~> I32 { 1 }` into `Point` after the block.
- **Checking:** after the last block `Point` has the fields `x` and `y` and the static function `seen`. `Point::seen()` resolves to it and has type `I32`.
- **Native code:** `Point::seen` is an ordinary internal function returning 1; `main` calls it; no class value exists.
- **Run:** exit status `1` (owner 15); the differential run gives the same.

#### Companion fixtures

Owner 15 names four; the programs are proposed and may be refined by the validation task.

**The module half of C3:** a module-level block observes a class that an earlier block injected; exit status 2.

```text
comptime {
    inject(`{ class Early { a: I32; b: I32; } }`);
}

comptime {
    inject(`{ function seen() ~> I32 { $(field_count(Early)) } }`);
}

function main() ~> I32 {
    seen()
}
```

Swapping the two blocks makes `Early` an unresolved name in the first block, `E0005` with the note of decision 0016 §8 ("injected only by a later compile-time block").

**Freshness:** two invocations are two types; exit status 0.

```text
function Box(T: Type) ~> Type {
    class {
        value: T;
    }
}

function main() ~> I32 {
    comptime same_type(Box(I32), Box(I32))
}
```

**`memoize`:** with sharing, both calls give one type; exit status 1. With `Box` as above:

```text
function main() ~> I32 {
    comptime same_type(memoize(Box)(I32), memoize(Box)(I32))
}
```

**Identity after an injection that follows `comptime let A = Box(I32)`** (owner 15): a function whose body binds `comptime let A = Box(I32);` is analyzed during a block's run; the block then injects, which discards the derived results; the constructed program analyzes the function again. Both analyses must see the same type (occurrence 0 of the site `comptime let A`).

```text
function Box(T: Type) ~> Type {
    class {
        function get() ~> I32 {
            1
        }
    }
}

function probe() ~> I32 {
    comptime let A = Box(I32);
    A::get()
}

comptime {
    probe();
    inject(`{ function marker() ~> I32 { 0 } }`);
}

function main() ~> I32 {
    probe()
}
```

The program exits with status 1 whether or not the type is reused: a type value cannot leave the analysis that created it (it cannot be transferred, and a `comptime let` value cannot leave its function), so no program can compare the types of two analyses. Owner (review 1): the fixture checks the run, and a test of `backseat-sema` checks the identity, by comparing the type that both analyses bind to `A` and by counting the created types (one). A `dump bir` snapshot shows a single `get` function.

#### Rejected programs

- `class P { x: I32; comptime { field_type(Self, 1); } y: I32; }`: `E0056` at `1`, since `P` has 1 field so far.
- `function main() ~> I32 { comptime I32 }`: `E0039`, a `Type` value cannot be transferred to runtime.
- `function size(T: Type) ~> I32 { comptime field_count(T) }` is valid, since `size` is compile-time-only; the same body in `function size(t: I32) ~> I32` is `E0054`.
- `function box(T: Type) ~> Type { class { } }`: `E0055` at `box`, which produces a type.

### 15. Diagnostics

**New codes** (all proposed; owner 13 decided that the naming convention is an error): `E0055`–`E0060`, after `E0054` (decision 0017), the highest code so far. As in decisions 0009 and 0013–0017, message texts are initial wordings; the topic records fix the codes, stages and primary labels, and may change this table.

| Code | Stage | Problem | Message | Primary label | Example |
| --- | --- | --- | --- | --- | --- |
| `E0055` | semantic, name resolution | a name violates the naming convention | ``class `point` must start with an uppercase letter``; ``parameter `t` of type `Type` must start with an uppercase letter``; ``function `Answer` must start with a lowercase letter`` | the name | `class point { }` |
| `E0056` | semantic, evaluation | reflection index out of range | ``field index 2 is out of range for `Point`, which has 1 field so far`` | the index argument, with the call-stack and site labels | `comptime field_type(Point, 2)` |
| `E0057` | semantic, type checking or evaluation | a value that cannot be spliced (`Unit`, a function, a memoized factory; a negative `I32`, an anonymous type) | ``a value of type `Unit` cannot be spliced into a token sequence`` | the splice `$(…)` | `` `{ $(unit) }` `` |
| `E0058` | semantic, name resolution | a class type as a parameter type or return type | `class values are not supported yet` | the type | `function f(p: Point) ~> I32 { 0 }` |
| `E0059` | semantic, name resolution | a path names no static function of the class | ``no static function `seen` in class `Point` `` | the name after `::` | `Point::x()` with a field `x` |
| `E0060` | semantic, type checking | the argument of `memoize` is not a memoizable factory | ``function `answer` cannot be memoized: it does not return `Type` `` | the argument | `memoize(answer)` |

**Existing codes with extended meanings** (proposed): `E0004` (classes, members); `E0005` (`Self` outside a class, with a note); `E0007` (a call in a type position that is not a type); `E0008` (no longer reported for type names, which are `Type` values); `E0010` and `E0012` (the new intrinsics); `E0023` (nested classes, members that are not supported, blocks in anonymous classes, paths that are not called, injected blocks in classes); `E0039` (a `Type` value transferred to runtime); `E0048` (`Type` values, anonymous class expressions, the reflection intrinsics and `memoize` reachable at runtime); `E0054` (no longer for compile-time-only functions).

### 16. Amendments

Each amended record has a dated note in its Status that links the section of this record:

- **[Roadmap](../architecture/roadmap.md):** the §5 note names this record; §5.2 gets the refined deliverables, the reference program, the precise acceptance criteria and the exclusions; the note of §5.1 on the edit API is amended ([§13](#13-the-source-level-edit-api)).
- **[Decision 0012](0012-milestone-3-slices.md) §2:** the deliverables of 3b are refined as decision 0012's Consequences anticipated; C3 and C7 keep their texts.
- **[Decision 0014](0014-transactions-and-compile-time-blocks.md) §3:** the action runs class-level blocks too, in source order with the module-level ones ([§7](#7-introduced-so-far)).
- **[Decision 0016](0016-token-sequences-and-inject.md):** interpolation, which its Context left to 3b, is splicing ([§6](#6-splicing)); a literal with splices creates a sequence per evaluation (§2); `inject` may generate classes at the module level and fields and static functions in a class (§4).
- **[Decision 0017](0017-first-output-slice.md) §2 and §11:** `E0054` is not reported for parameters of compile-time-only functions ([§8](#8-factories)).
- **[Decision 0009](0009-compile-time-expressions.md) §7, §8 and §9:** compile-time sites in compile-time-only functions are evaluated on each call; `E0038` is not reported in compile-time-only functions; `E0040` does not apply to memoized factories.
- **[Language design record](../language/language-design-decisions.md):** §2.1 and §2.3 (the naming convention is enforced, `class` is a keyword, `::` a token), §10 (`memoize` as a provisional built-in intrinsic; type positions), §13 (the 3b reflection subset), §15 (splicing), §16 (the sequential class subset). Notes in these sections link here; §25 is not changed by this record.
- **Development §6.1** lists the new codes when the implementing tasks add them.

### 17. Out of scope

- **Instances and class values:** construction, field access, initialization, class-typed parameters and return types (`E0058`); Milestone 5.
- **Methods with receivers** (`self`, `self@`, `self@mutable`); with instances.
- **`Bool` and operators**, including comparisons and unary minus: `same_type` returns `I32`.
- **The reflection handle hierarchy** (`MetaInfo`, `ClassInfo`, `FieldInfo`, `ModuleInfo`), `reflect(…)`, `TypeOf` and `ReturnTypeOf`.
- **The source-level edit API** ([§13](#13-the-source-level-edit-api)).
- **`std` paths** (`std::comptime::memoize`): no standard library.
- **Universal function call syntax:** an open question tracked by [#316](https://github.com/mgerhold/backseat/issues/316); not part of 3b.
- **Lints:** a future linter flags `Point::…` inside `class Point` and suggests `Self::…` (owner, review 4). This is future lint work, not a task of 3b.
- **Lifecycle hooks, modules and multi-file programs** (Milestone 3c), **hygiene** (Milestone 4), inheritance, concepts and access modifiers.

### Grammar

Illustrative (proposed); the topic records fix the grammar. Changes to the grammar of [decision 0017](0017-first-output-slice.md#grammar):

```ebnf
(* Structural grammar: stage 1 *)
declaration     = function_decl | extern_decl | class_decl | comptime_block ;
class_decl      = "class" , IDENT , class_body ;
class_body      = "{" , { member } , "}" ;
member          = field | function_decl | comptime_block ;
field           = IDENT , ":" , type_expr , ";" ;
type_expr       = IDENT , { "(" , token_group , ")" } ;      (* names and calls *)

(* Expression grammar: stage 3 *)
postfix_expr    = primary , { call_suffix | path_suffix } ;
path_suffix     = "::" , IDENT ;                             (* must be followed by a call *)
primary         = INT | IDENT | "unit" | token_sequence | class_expr ;
class_expr      = "class" , "{" , { field | function_decl } , "}" ;
token_sequence  = "`{" , { token | splice } , "}`" ;
splice          = "$(" , expression , ")" ;                  (* "$" directly followed by "(" *)
```

- **Keywords and tokens** (proposed): `class` becomes a keyword; `::` a two-character token. `Type` and `Self` are names, not keywords.
- **Structural stage** (proposed): `class` is a synchronization point at the top level; a class body is parsed structurally (its members are declarations), and the arguments of a call in a type position are a token group that the expression stage parses.

## Alternatives

The owner chose among options on #315; the alternatives below are the options that were not chosen, followed by those of the proposed details.

- **Slicing** (owner 1): **two slices** (classes and reflection first, factories and identity second). Smaller steps, but C3 and C7 share the type values and the class syntax, and a second planning round would add little. **One record for everything** would mix three topics with different risks.
- **Minimal class** (owner 2): **fields only**, with reflection at the module level, would not test a partially constructed class (C3). **Instances now** would pull ownership, initialization and layout forward from Milestone 5.
- **Type of types** (owner 3): **`TypeInfo`** or **`MetaType`** (design record §13 names `TypeInfo`) mix the type of types with the reflection hierarchy, which 3b does not have.
- **Type positions** (owner 4): **names only**, with factories called only in `comptime let`, would need a binding for every use and hide that each call is an invocation.
- **Reflection surface** (owner 5): **a handle hierarchy** (`ClassInfo`, `FieldInfo`) needs pattern matching, `Bool`, strings and lists, none of which exist.
- **Reporting observations** (owner 6): **returning values to runtime** works only for `I32` and cannot generate declarations; **string building** needs strings.
- **"Introduced so far"** (owner 7): **a class sees all its written members** (as the module does) would make the class half of C3 untestable and contradict design record §16.
- **Factory shape** (owner 8): **a `type` declaration form** or **class templates with parameters** (`class Box(T: Type) { … }`) would add a generics feature, which design record §10 rejects in favor of factories.
- **Sharing** (owner 9): **a memoization attribute on the factory** needs attributes (design record §18); **sharing by default** contradicts design record §10.
- **Identity** (owner 10): **memoizing the evaluation** that creates the type would make the creation a query, which architecture §6 forbids ("they must not be memoized solely because they lack external side effects"); **keying by the class expression alone** would make two invocations at one site one type.
- **Codegen** (owner 11): **lowering classes as LLVM struct types** prepares Milestone 5 but needs layout decisions without a user.
- **Edit API** (owner 12): **including it** would add AST values and edit semantics to a milestone that already has two risks.
- **Naming convention** (owner 13): **a warning**, or **enforcing only the type half**; the owner chose an error for both halves.
- **Static calls** (owner 14): **`Point.seen()`** would take `.` before calls on values and UFCS are designed.
- **Proposed details:**
  - **Splicing anonymous types as a token that denotes the type itself** (a resolved-type token). It would splice every type, but it is a token that the lexer never produces and a first form of hygiene, which is Milestone 4.
  - **One handle per literal also with splices**: impossible, since the contents differ per evaluation.
  - **A member scope** in which static functions are found by their plain name: shorter calls inside a class, but fields would then be names without values, and a later instance scope would change what a plain name means.
  - **`memoize` without calls through bindings** (only `memoize(Box)(I32)`): simpler, but every use repeats the wrapper.
  - **A log per internal revision**: would mint a new type after every injection, the problem #315 names.
  - **Separate codes per naming half**: the fix is the same.
  - **Edit API in Milestone 5, with methods**, or **unscheduled**: Milestone 5 is about ownership, and the edit API belongs with AST values; leaving it unscheduled hides a promise that the roadmap made.

## Consequences

- **Documents changed with this record:** the roadmap (§5, §5.1, §5.2), the README's "next" sentence and the book's summary. Notes in decisions 0009, 0012, 0014, 0016 and 0017 and in the language design record (§2.1, §2.3, §10, §13, §15, §16) record the amendments; development §6.1 follows with the implementing tasks.
- **Topic records** (written next; each starts with owner questions, as for 0013–0016):
  1. **Classes and type values:** class syntax and members, `Type` and type values, type positions as evaluation sites, `Self`, `::` and paths, class values (`E0058`), static functions and their symbols, the naming convention (`E0055`, `E0059`), formatting (an amendment of decision 0008), dumps and document symbols.
  2. **Reflection:** the intrinsics (`E0056`), splicing (`E0057`), class-level blocks in the construction order, injection into classes and injected classes, the state of a partially built class. Depends on 1.
  3. **Factories and identity:** anonymous class expressions, compile-time-only functions (the `E0054` and `E0038` amendments, evaluation per call), the creation log, `memoize` (`E0060`, the `E0040` amendment). Depends on 1.
- **Proposed implementation tasks** (the epic, stories and tasks are created after the topic records are accepted, #315). Every task adds its diagnostics, tests and documentation:
  1. **Syntax:** `class` and `::`; class declarations, fields, members and their recovery; type positions with calls; paths; anonymous class expressions; splices in token sequences; the lossless corpus. Depends on records 1–3.
  2. **AST:** the new nodes with IDs and provenance, lowering, the AST dump. Depends on 1.
  3. **Classes and type values in sema:** `Type` and type handles in the interpreter, type positions as sites, classes in the namespace, `Self`, paths, static functions in BIR and LLVM with generated symbols, `E0055`, `E0058`, `E0059` and the extended existing codes. Depends on 2.
  4. **Splicing:** splice evaluation, host-created token sequences, `E0057`. Depends on 3.
  5. **Class-level blocks and reflection:** blocks in the construction order, injection into classes and injected classes, the intrinsics, `E0056`, the reference program `examples/reflect.bs` and the module-half fixture. Depends on 3 and 4.
  6. **Factories and identity:** anonymous class expressions, compile-time-only parameters, the creation log, `memoize`, `E0060`; the freshness, memoize and identity fixtures and the identity test. Depends on 3; its fixtures need 4.
  7. **Formatter:** the formatting of classes, paths and splices. Depends on 1.
  8. **Editor:** the TextMate grammar (`class`, `Type`, the new intrinsics, `::`, splices) and document symbols for classes and their members (decision 0018: new syntax must be added to the grammar). Depends on 1.
  9. **Validation:** fixtures for every criterion and diagnostic, documentation and the evidence on the epic. Depends on 1–8.
- **Existing tests** that shadow built-in type names with ordinary functions or bindings change with task 3 ([naming convention](#12-naming-convention)).
- **Not decided by this milestone:** UFCS ([#316](https://github.com/mgerhold/backseat/issues/316)), the edit API (Milestone 4, [§13](#13-the-source-level-edit-api)), hygiene and resolved-type tokens (Milestone 4), class values and layout (Milestone 5), and the reflection hierarchy.
