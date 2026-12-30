# 0022 — Factories and identity (Milestone 3b)

## Status

*Accepted* (approved by the project owner, 2026-12-22, [#321](https://github.com/mgerhold/backseat/issues/321)). This is the third topic record of [decision 0019](0019-milestone-3b-plan.md) ("factories and identity", [Consequences](0019-milestone-3b-plan.md#consequences), record 3). Decisions 0019 and [0020](0020-classes-and-type-values.md) and the owner's answers on [#315](https://github.com/mgerhold/backseat/issues/315), [#319](https://github.com/mgerhold/backseat/issues/319) and [#320](https://github.com/mgerhold/backseat/issues/320) are binding and are not decided again here. The project owner answered the questions of this record before drafting (#321, comment "Owner preferences (before drafting, 2026-12-22)"; the answers are numbered 1–11 there). In the review of PR [#324](https://github.com/mgerhold/backseat/pull/324) (#321, comment "Owner preferences (review of PR #324, decision 0022)"), the owner accepted that copies of an injected literal share one `#n` counter per source position, in injection order (1), that a `Memoize` failure from the nesting limit (`E0044`) or a cancellation is not cached (2), and all other proposed rules (3). The column "Source" in the overview records where each rule comes from: "0019 §n" and "0020 §n" are rules of those decisions, restated so that this record is complete; "owner #321 (n)" is answer n on #321 before drafting, "owner #321 (review n)" answer n of the review, "owner #320 (n)" answer n on #320; "proposed" marks a rule proposed by this record and accepted by the owner with it. All spellings are provisional unless a rule says otherwise (#315).

This record amends [decision 0019](0019-milestone-3b-plan.md) (§3, §8, §9, §10, §11, §15), [decision 0020](0020-classes-and-type-values.md) (§3, §9, §11, §15), [decision 0009](0009-compile-time-expressions.md) (§8, §9), [decision 0010](0010-interpreter-and-host-interface.md) (§5), [decision 0011](0011-execution-policy.md) (§1), [decision 0017](0017-first-output-slice.md) (§2) and the [language design record](../language/language-design-decisions.md) (§10); see [§12](#12-amendments). Each amended record has a dated note in its Status; the design record has a note in §10. It builds on [decision 0021](0021-reflection.md), reflection (record 2, [#320](https://github.com/mgerhold/backseat/issues/320)).

*Amended* (2026-12-24, [#337](https://github.com/mgerhold/backseat/issues/337), comment "Owner preferences (pre-start questions, 2026-12-24)", answer 1): rule 39 is lifted for the `Self` of an anonymous class in the bodies of its static functions, compile-time-only ones included, since these bodies are checked per created type ([§4](#4-what-the-members-of-an-anonymous-class-see), [§6](#6-static-functions-of-anonymous-classes)). Every other left side that is not statically known stays `E0023` in the bodies of compile-time-only functions (parameters, bindings and calls), and so does an anonymous `Self` in the field types and headers of its class, with the label "not known before the class is created". The `E0023` row of [§11](#11-diagnostics) and the example "A path with an anonymous `Self`" are amended accordingly.

*Amended* (2026-12-24, [#338](https://github.com/mgerhold/backseat/issues/338), comment "Owner preferences (pre-start questions, 2026-12-24)", answers 1–3): a path as the argument of `Memoize` is `E0023` only, not `E0060`, so static functions cannot be memoized in Milestone 3b; "first" in the label ``first called with `(I32)` here``, in numbering rule 3 and for the location of a re-entry cycle means first in the fixed order of [§9](#9-printing-and-numbering), not first in time; and the `E0060` wording of type checking is refined: the help ``memoize the function itself: `Memoize(Box)` `` only where the argument holds a function, and own messages for a parameter of another type and for an intrinsic ([§8](#8-memoize), [§9](#9-printing-and-numbering), [§11](#11-diagnostics)).

*Amended* (2026-12-25, by [decision 0025](0025-modules-imports-and-the-scheduler.md), [#371](https://github.com/mgerhold/backseat/issues/371), *accepted* 2026-12-27): in a project, unit and created-type names are qualified by the module path, the `#n` counters are per module and source position (a copy of a literal is qualified by the module of the literal's file, `derive::type@2:38#1`), and the fixed order of [§9](#9-printing-and-numbering) is module-path order, then source position ([decision 0025 §10](0025-modules-imports-and-the-scheduler.md#10-names-of-units-and-created-types)).

*Amended* (2026-12-26, owner decision, [#379](https://github.com/mgerhold/backseat/issues/379), reverses [#156](https://github.com/mgerhold/backseat/issues/156)): the enclosing type is spelled `Self` and the instance receiver `self`, instead of `This` and `this` ([language design record §2.2](../language/language-design-decisions.md#22-receiver-syntax)). `Self` keeps exactly the rules that `This` had ([decision 0020 §5](0020-classes-and-type-values.md#5-self)): a name, not a keyword, reserved for the enclosing class, with the same diagnostics and codes. `This` is an ordinary name again, and `self` stays one until receivers come with instances (Milestone 5). The `Self` of an anonymous class keeps the rules of §3 and §4. The rules and examples of this record use the new spelling.

*Amended* (2026-12-27, by [decision 0026](0026-initialization-hooks-and-edit-ownership.md), [#377](https://github.com/mgerhold/backseat/issues/377), *accepted* 2026-12-27): a hook run is a unit that owns creations, keyed by (registration, class) ([§7](#7-the-creation-log)); in the fixed order, hook units are ordered at their class's closing `}`, then by registration order ([§9](#9-printing-and-numbering)); see [decision 0026 §10](0026-initialization-hooks-and-edit-ownership.md#10-provenance-and-the-creation-log).

*Amended* (2026-12-27, by [decision 0029](0029-parameter-dependent-paths.md), [#359](https://github.com/mgerhold/backseat/issues/359), *accepted* 2026-12-27): two-phase checking: the body of a compile-time-only function is still checked once, before any call, except for the check points of values known per call, which are checked each time the function runs; each function keeps one BIR ([§1](#1-compile-time-only-functions); [decision 0029 §3](0029-parameter-dependent-paths.md#3-positions-and-two-phase-checking), [decision 0029 §4](0029-parameter-dependent-paths.md#4-the-type-known-per-call)). Parameters, bindings, calls and chains on the left of `::` make dependent paths, looked up per call; the anonymous `Self` in field types and headers stays `E0023` ([§4](#4-what-the-members-of-an-anonymous-class-see); [decision 0029 §2](0029-parameter-dependent-paths.md#2-left-sides)). The diagnostics change as listed in [decision 0029 §17](0029-parameter-dependent-paths.md#17-diagnostics) ([§11](#11-diagnostics)). Factory composition is decided ([decision 0029 §14](0029-parameter-dependent-paths.md#14-factory-composition)).

*Amended* (2026-12-29, by [decision 0036](0036-attributes.md), [#483](https://github.com/mgerhold/backseat/issues/483), *accepted* 2026-12-29): an attribute run is a unit that owns creations, keyed by (attribute, class) ([§7](#7-the-creation-log)); in the fixed order, attribute units are ordered at their class's closing `}`, before the hook units, in written order ([§9](#9-printing-and-numbering)); see [decision 0036 §12](0036-attributes.md#12-provenance-the-creation-log-and-edit-ownership).

## Context

Milestone 3b ([roadmap §5.2](../architecture/roadmap.md#52-milestone-3b--types-as-values-reflection-classes-and-factories)) has to meet criterion **C7**: "Independent factory invocations yield distinct nominal types unless sharing was explicitly requested; invalidation does not accidentally change identity or replay observable actions within the same evaluation." Decision 0019 planned the means: compile-time-only functions whose parameters are compile-time values (§8), anonymous class expressions that create a fresh type on every evaluation (§8), the built-in intrinsic `Memoize` (§9) and a creation log that keeps identities across re-analysis (§10). Decision 0020 fixed the syntax of classes, the type `Type` and its handles, type positions as evaluation sites, paths and the printed names `class@L:C#n`, and left the semantics of anonymous classes to this record.

This record decides:

- compile-time-only functions: what a factory is, their parameters, evaluation per call, and the waived diagnostics `E0038`, `E0039` and `E0054`;
- anonymous class expressions: where they may stand, how a type is created, what their members can see;
- classes that contain themselves (a new error);
- static functions of anonymous classes: when they are checked, keyed and lowered;
- the creation log: the owner and occurrence of a creation, reuse on re-analysis, rollback and cancellation;
- `Memoize`: its type, calls, misses, failures and re-entry (`E0060`);
- the numbering `#n` and the names of copies of injected code.

**Not decided here:** the reflection intrinsics, splicing, class-level blocks, injection into classes and the construction order and the state of a partially built declared class ([decision 0021](0021-reflection.md), record 2, [#320](https://github.com/mgerhold/backseat/issues/320)); the class syntax, `Type`, type positions and paths (decision 0020).

Guiding principle, as in decisions 0005, 0009, 0013, 0017, 0019 and 0020: **accept the smallest set of programs that runs the reference program and the milestone's companion fixtures, and reject everything else.** A form rejected now can be given a meaning later without breaking any program that compiles today.

## Decision

### Overview

| # | Question | Rule | Source |
| --- | --- | --- | --- |
| 1 | Compile-time-only functions | a function whose signature involves `Type` or `TokenSequence`; a "factory" is any such function returning `Type`, not a kind of its own; parameters are compile-time values; `comptime` code runs per call; `E0038`, `E0039` and `E0054` are not reported in them | 0019 §3, §8; owner #321 (9), proposed (factory as a role, per-call details) |
| 2 | Anonymous class expressions | `class { … }` of type `Type` in any compile-time context; fields and static functions; each evaluation creates a fresh type | 0019 §8; 0020 §7, proposed (static errors once) |
| 3 | Creation order | the type exists before its members are evaluated; members are filled in order; reflection sees the fields so far; a failed creation logs nothing | owner #321 (7), proposed (headers in member order, `E0058` at creation) |
| 4 | What members see | field types and headers see the enclosing parameters and bindings; static function bodies do not (`E0005`, note on `Self`); `Self::f()` with an anonymous `Self` only in its runtime static function bodies | owner #321 (5); 0020 §8 rule 39, proposed (generalization) |
| 5 | Self-containing classes | a class that contains itself by value is the new error `E0061`, with the chain; checked once the field types are known | owner #321 (6), proposed (code, graph, when, labels) |
| 6 | Static functions of anonymous classes | checked once per created type when first requested; sites keyed by (type, site); only those reachable from `main` are lowered; errors of unrequested functions are not reported | owner #321 (4), proposed (requests, numbering, merged diagnostics) |
| 7 | The creation log | owner is the innermost unit; occurrence per owner; memo creations belong to the memo entry; reuse only on equal inputs; survives rollback; IDs are not reused | 0019 §10; owner #321 (1, 2, 3), proposed (equal inputs, re-creation, rollback, cancellation) |
| 8 | `Memoize` | one table per factory; misses are nested evaluations; failures cached and reported once; same-key re-entry and `Memoize(Memoize(F))` are `E0060`; zero parameters give a singleton; the type `Memoize(F)` names `F` | 0019 §9; owner #321 (8, 10; review 2: nesting failures and cancellation not cached), proposed (argument form, type spelling) |
| 9 | Printing and numbering | `#n` per class expression in a fixed order: owning unit in source order, then occurrence, memo entries at their first key; copies of injected code share the counter of their source position | 0020 §11; owner #321 (11; review 1: copies share a counter), proposed (unit names) |
| 10 | Dumps | lowered static functions of anonymous classes in `dump bir`; their units and the units of copies in `dump bir --comptime` | proposed |
| 11 | Diagnostics | new `E0061`; `E0060` extended; extended meanings of existing codes | owner #321 (6, 8, 10), proposed (messages, labels) |
| 12 | Amendments | decisions 0009, 0010, 0011, 0017, 0019 and 0020; the language design record §10 | proposed |

### 1. Compile-time-only functions

- **Definition** (0019 §3, §8; decision 0016 §2): a function is **compile-time-only** if its signature involves `Type` or `TokenSequence`: the type of a parameter or the return type. This holds for module-level functions and for static functions of declared and anonymous classes. A call of one in a runtime context of a function reachable at runtime is `E0048`; code generation gives it the trapping body of decision 0016 §2.
- **Factories are a role, not a kind** (proposed): a **type factory** is any compile-time-only function whose return type is `Type`. There is no factory declaration, keyword or attribute, and nothing in the language checks that a factory returns an anonymous class: `function Pick() ~> Type { I32 }` is a factory as well. The naming convention follows from the return type: it is uppercase (0019 §12, `E0055`).
- **Parameters are compile-time values** (0019 §8): a parameter of a compile-time-only function holds the argument of the current call. It may be used in every compile-time context of the body: `comptime` operands, `comptime let` initializers, and the type positions of anonymous class expressions in the body ([§4](#4-what-the-members-of-an-anonymous-class-see)). `E0054` (decision 0017 §2) is not reported for it. On the left side of `::`, the restriction of decision 0020 §8 (rule 39) stays: a parameter there is `E0023`.
  *Amended 2026-12-27 (by [decision 0029 §2](0029-parameter-dependent-paths.md#2-left-sides), #359, accepted 2026-12-27):* a parameter on the left of `::` makes a dependent path, looked up per call; it is no longer `E0023`.
- **Evaluation per call** (0019 §8): the body of a compile-time-only function runs only at compile time. Its `comptime` expressions and `comptime let` initializers are evaluated **as part of each call**, in the running frame:
  - they are **not evaluation units** (proposed): they have no `comptime@L:C` unit, are not listed by `Database::evaluation_units` and do not appear in `dump bir --comptime`; in the function's BIR, `comptime e` is the plain evaluation of `e`, and `comptime let x = e;` a local;
  - they are not owners of creations ([§7](#7-the-creation-log)): a type created by them belongs to the unit that called the function (owner #321 (1)).
- **`E0038` is not reported** (0019 §8): a `comptime let` binding may be used in runtime contexts of the body. The body never runs natively, so the boundary that `E0038` protects does not exist in it.
- **`E0039` is not reported** (owner #321 (9)): for the same reason, `comptime e` in a compile-time-only function is not a transfer to runtime. It has the type of `e`, whatever that is (`Type`, `TokenSequence`, a function, a memoized factory), so `function Pick() ~> Type { comptime I32 }` is valid and returns `I32`. In other functions, `E0039` keeps its rule (decision 0009 §8, 0020 §6).
- **Checking** (0020 §8): the body of a compile-time-only function is type-checked once, before any call; its values are known only per call. A type position inside it is checked for having type `Type` (`E0007` otherwise), not for its value.
  *Amended 2026-12-27 (by [decision 0029 §3](0029-parameter-dependent-paths.md#3-positions-and-two-phase-checking), [decision 0029 §4](0029-parameter-dependent-paths.md#4-the-type-known-per-call), [decision 0029 §8](0029-parameter-dependent-paths.md#8-bir-and-the-interpreter), #359, accepted 2026-12-27):* **two-phase checking.** Everything that does not involve a value known per call is still checked once, before any call, so errors in a function that is never called are reported. The type of a dependent path call is "known per call" (not an error type); where a static check would compare it, type checking records a check point, and the function's one BIR checks it each time the function runs (`PathCall`, `Check`). There is no instantiation per argument.

### 2. Anonymous class expressions

- **Form** (0019 §8; 0020 §2, Grammar): `class { members }` is an expression of type `Type`. Its members are **fields** and **static functions**, with the syntax and recovery of decision 0020 §2–§4. A compile-time block in it is `E0023` (0019 §8); nested named classes, extern declarations and access modifiers are rejected as in a declared class (0020 §2). Its members share one member namespace: duplicates are `E0004` (0020 §1).
- **Where** (0019 §8; 0020 §7): in any compile-time context: the operand of `comptime`, the initializer of a `comptime let`, any expression position of the body of a compile-time-only function, the body of a compile-time block, and a type position (owner #319 (review 2): `inner: class { x: I32; };`). In a runtime context of a function reachable at runtime it is a compile-time-only operation, `E0048` (0019 §3).
- **Fresh identity** (0019 §8, C7): every evaluation of a class expression **creates a new type**, so independent invocations of a factory yield distinct nominal types: `same_type(Box(I32), Box(I32))` is `0`. Sharing is requested only through `Memoize` ([§8](#8-memoize)). Re-analysis does not count as a new evaluation; it reuses the logged type ([§7](#7-the-creation-log)).
- **Static errors are reported once** (proposed): name and type errors that do not depend on values (`E0004`, `E0005`, `E0006`, `E0007`, `E0023`, `E0055`) are found when the code that contains the class expression is checked, once, not per creation. Errors that depend on values (`E0056`, `E0058` in a header, `E0061`, failed evaluations) occur at creation ([§3](#3-creating-an-anonymous-type)).

### 3. Creating an anonymous type

The **creation** of a type by an anonymous class expression (owner #321 (7); proposed details for headers) proceeds in three steps:

1. **The type exists first.** A fresh type handle is allocated (decision 0020 §6) in the state *being created*, with no members, and its occurrence is assigned ([§7](#7-the-creation-log)). From now on `Self` inside the class expression denotes it.
2. **Members in member order.** The members are processed in the order in which they stand in the class expression:
   - a **field**: its type position is evaluated, then the field (its name and the resulting type) is appended to the type;
   - a **static function** (proposed): its header's type positions (the parameter types, then the return type) are evaluated, then the function is appended with this signature. A header type that is a class is `E0058` (0020 §9); since the value is known only now, it is reported here (proposed), and the creation fails.

   A type position here is evaluated **as part of the creation** (0019 §4, 0020 §7): it is not a site of its own, and a call in it runs in the same evaluation, under the same budgets.
3. **Completion.** After the last member, the self-containment check of [§5](#5-self-containing-classes) runs; then the type is *complete*, the creation is logged ([§7](#7-the-creation-log)) and the class expression's value is the type.

Rules:

- **Seen from outside** ([0021 §1](0021-reflection.md#1-the-reflection-intrinsics)): once its creation is complete, an anonymous type has all its fields; no other code can observe it partially built. Only `Self` inside the creation sees a partial type.
- **Reflection during creation** (owner #321 (7)): `field_count(Self)` is the number of fields appended so far, and `FieldType(Self, i)` and `field_name(Self, i)` see those fields, so `b: FieldType(Self, 0)` in the second field gives the type of the first. An index that is not below the number of fields so far is `E0056` (0019 §5), as for a declared class built sequentially (0019 §7).
- **A failed creation logs nothing** (owner #321 (7)): if an evaluation in step 2 fails (a program error, a budget, a refusal, `E0058`), if the check of step 3 fails (`E0061`), or if the analysis is canceled, nothing is logged and the enclosing evaluation fails (or is canceled). The allocated handle is never reused and no successful evaluation returns it (proposed).
- **Nested creations** (proposed): a type position of a member may itself create types (`inner: Box(Self);`). Such a creation starts after the outer one has started, so its occurrence comes after the outer one's ([§7](#7-the-creation-log)), and it completes before the outer one does.
- **Static functions are not checked at creation** (owner #321 (4)): only their headers are evaluated; their bodies are checked on request ([§6](#6-static-functions-of-anonymous-classes)).

### 4. What the members of an anonymous class see

- **Field types and headers** (owner #321 (5)): the type positions of fields and of static function headers are looked up in the scope of the class expression: they see the **parameters and bindings** of the enclosing code (the factory's parameters `T: Type`, its earlier `comptime let` bindings), the file's declarations and the built-in scope, and `Self` ([§3](#3-creating-an-anonymous-type)). There is no member scope (0019 §2): a field's name is not visible.
- **Static function bodies** (owner #321 (5)): the body of a static function of an anonymous class does **not** see the parameters and bindings of the enclosing code. It is looked up like the body of a module-level function: its own parameters and bindings, the file's declarations, the built-in scope, and `Self`. There are no capture semantics in 3b. A name that would only resolve to an enclosing parameter or binding is `E0005` with the note `` `T` is a parameter of `Box`, which the bodies of its class's static functions cannot see `` (for a binding: ``a compile-time binding of `Box` ``) and the help ``reach the class through `Self`, for example `FieldType(Self, 0)` `` (proposed texts).
  - **Generalization** (proposed): the rule holds for every enclosing code, not only factories: a class expression in a `comptime let` of `main` hides `main`'s bindings from its static function bodies, and a class expression nested in a static function body hides that function's parameters.
- **`Self`** (0020 §5): inside an anonymous class, `Self` denotes the innermost enclosing class expression's type; in a nested `inner: class { … }` it denotes the inner one.
- **Paths with an anonymous `Self`** (0020 §8, rule 39; amended 2026-12-24, #337 owner preference 1): in the body of a static function of an anonymous class, compile-time-only or not, `Self::helper()` is valid: the body is checked per created type ([§6](#6-static-functions-of-anonymous-classes)), so its `Self` is known there. In the field types and headers of an anonymous class, the type does not exist when they are checked: `Self::helper()` there is `E0023`, ``paths that depend on a parameter are not supported yet``, labeled "not known before the class is created", with the note ``this type is only known when the class is created``. Every other left side that is not statically known stays `E0023` in the bodies of compile-time-only functions (rule 39).
  *Amended 2026-12-27 (by [decision 0029 §2](0029-parameter-dependent-paths.md#2-left-sides), #359, accepted 2026-12-27):* the last sentence is replaced: parameters, compile-time bindings, calls and chains on the left of `::` in the bodies of compile-time-only functions make dependent paths, looked up per call. The `E0023` for an anonymous `Self` in field types and headers stays.

### 5. Self-containing classes

- **Rule** (owner #321 (6)): a class that contains itself **by value** is an error, the new code **`E0061`** (proposed number), ``class `Node` contains itself``. Fields hold their values directly, so such a class would have infinite size once classes have values (Milestone 5). Indirection comes later, through references or pointer types. This **narrows** "any type, including `Self`" for fields (0020 §3, 0019 §3; [§12](#12-amendments)).
- **Containment** (proposed definition): a class type `A` **directly contains** a class type `B` if `A` has a field whose type is `B` (by type identity, declared or anonymous). **Contains** is the transitive closure. Built-in types (`I32`, `Unit`, `TokenSequence`, `Type`) contain nothing; a field of type `Type` holds a type, not a value of it, and contains nothing. A field whose type has an error contributes no edge. Static functions contribute nothing.
- **Examples**: `class Node { next: Node; }` and `class Node { next: Self; }` (direct); `class A { b: B; }` with `class B { a: A; }` (through other classes); `class A { b: Box(Self); }` with `Box` from [Examples](#examples), since the created type's field `value` has type `A`.
- **When** (owner #321 (6): once the field types are known; proposed details):
  - **Declared classes:** by the analysis of the **constructed program**, after the last block, when every field type is known (a field's type is fixed once, as construction reaches it, owner #320 (1), [0021 §9](0021-reflection.md#9-construction-order)). Reflection and blocks during construction are not affected. The containment graph includes the anonymous types that are field types of declared classes, so a cycle through a factory is found.
  - **Anonymous types:** at the **completion** of the creation (step 3 of [§3](#3-creating-an-anonymous-type)). A field type of an anonymous type exists before the type is complete, so every cycle through the new type is closed at that moment or never. If the new type contains itself, the creation fails with `E0061`, a program error of the evaluation (decision 0010 §8).
  - The two checks never report the same cycle: a cycle that passes through a declared class is closed only when that class's field is appended, which happens after the anonymous type is complete.
- **Reported once per cycle** (proposed): for declared classes, one diagnostic per strongly connected component of the containment graph that contains a cycle. It is reported at the class of the component that comes first in source order, on its first field (member order) whose type is in the component, like the normalization of `E0041` (decision 0010 §7). The chain is the shortest cycle through that field (fields in member order break ties).
- **Labels** (proposed): the primary label is on the field's type position, "contains `B`"; one secondary label on each further field of the chain, "`B` contains `A` here"; the note ``cycle: A.b → B.a → A`` (anonymous types by their printed names, ``cycle: class@2:5.next → class@2:5``); the help ``a field holds its value directly, so the class would have infinite size; remove the field``. For an anonymous type, the call-stack and site labels of decision 0010 §8 follow.
- **Cascades** (proposed): a declared class with `E0061` stays a class with all its fields; reflection, paths and static functions are unaffected, and nothing else is reported for it.

### 6. Static functions of anonymous classes

- **Signatures at creation** (owner #321 (5); [§3](#3-creating-an-anonymous-type)): the signature of each static function is known when the type is complete, so a path call `A::get()` with a created type `A` is type-checked against it.
- **Bodies on request** (owner #321 (4)): the body of a static function is checked **once per created type**, when it is first **requested**: when its checked BIR is first needed, for a compile-time call of it or for lowering (proposed definition). In the body, `Self` denotes that type; the body's names follow [§4](#4-what-the-members-of-an-anonymous-class-see).
- **Sites keyed by (type, site)** (owner #321 (4)): a `comptime` expression or `comptime let` in such a body is evaluated per created type; its unit and its creations are keyed by the pair of the type and the site's AST ID ([§7](#7-the-creation-log)). `comptime field_count(Self)` in `get` gives each created type its own value.
- **Lowering** (owner #321 (4)): only the static functions of anonymous types that are **reachable at runtime** from `main`, by the runtime call graph of decision 0015 §5, are part of the program and lowered, with internal linkage and the symbol `class@L:C#n::get` (0020 §4). Static functions of declared classes keep the rule of decision 0020 §4 (all are part of the program).
- **Numbering** (proposed): in the constructed program, the lowered static functions of anonymous types get `FuncId`s after all declared functions, ordered by their type's printed name ([§9](#9-printing-and-numbering)) and then by member order, so `fnN` in `dump bir` is deterministic.
- **Unreported errors** (owner #321 (4)): errors in a body that is never requested are not reported. This is accepted: the function cannot run.
- **Diagnostics of requested bodies** (proposed): a diagnostic from checking a body for a type has the note ``in `get` of `class@3:5#2` ``; identical diagnostics (same code, message and labels) from the bodies of several types are reported once, with the note naming the first type in the order of [§9](#9-printing-and-numbering).

### 7. The creation log

The creation log keeps the identity of created types across re-analysis (0019 §10, C7), modeled on the read log of [decision 0015 §6](0015-capability-gate.md#6-recording-reads-and-invalidation). Creating a type is a state-changing action (architecture [§6](../architecture/architecture.md#6-semantic-state-management)); the log is the record of these actions, not a derived result.

#### Owner and occurrence

- **Owner** (owner #321 (1)): a creation belongs to the **innermost unit** that contains the class expression's evaluation. The units are:
  - an **evaluation site**: a `comptime` expression, a `comptime let` initializer (decision 0010 §5) or a type-position site `type@L:C` (0020 §7), outside compile-time-only functions;
  - the **run of a compile-time block** (decision 0014 §3);
  - a **site in a static function body of an anonymous type**, keyed by (type, site) ([§6](#6-static-functions-of-anonymous-classes));
  - a **memo entry** of `Memoize` (owner #321 (2), [§8](#8-memoize)).

  Calls of compile-time-only functions are **not** units (owner #321 (1)): their `comptime` code runs per call ([§1](#1-compile-time-only-functions)). This amends "the outermost evaluation" of 0019 §10 ([§12](#12-amendments)).
- **Why innermost** (owner #321 (1)): a nested site is evaluated and memoized once per internal revision, whichever outer evaluation requests it first. Owning its creations itself makes identity independent of the order of analysis.
- **Occurrence** (0019 §10; owner #321 (2); proposed detail): the number of creations that the same owner's run started before this one, counting from 0. It is assigned when the creation **starts** (step 1 of [§3](#3-creating-an-anonymous-type)), so an outer creation precedes the creations of its member types. Creations owned by nested units and by memo entries do not advance it; a memo hit creates nothing and shifts nothing (owner #321 (2)).
- **Key** (proposed): (owner key, occurrence). The owner key is the AST ID of the site or block (stable across edits, decision 0014 §1), the pair (type handle, AST ID of the site) for a site in a static function body of an anonymous type, and (the memoized function, the key arguments) for a memo entry.

#### Entries and reuse

- **Entry** (proposed): each completed creation records, under its key: the AST ID of the class expression, the **evaluated member types** (for each member in member order: a field's type, or a static function's parameter types and return type), and the type handle.
- **Reuse only on equal inputs** (owner #321 (3)): when an owner runs again in a later internal revision (after an injection, a commit or a rollback, or when an abandoned evaluation is repeated), its k-th creation consults the entry of key (owner, k):
  - **no entry**, or an entry with a **different class expression**: a fresh type is created as in [§3](#3-creating-an-anonymous-type) and its entry replaces the old one;
  - **the same class expression**: the creation is a **re-creation** (proposed procedure). `Self` denotes the logged type, which is seen as being created again: reflection on it sees only the members re-evaluated so far. The members are evaluated in order as in [§3](#3-creating-an-anonymous-type). At the end:
    - **equal inputs** (proposed definition): the re-evaluated member types are, member by member, the **same types** (equal handles) as the logged ones. Since the class expression is the same AST node, the members' kinds, names and order are the same. The logged type is **reused**: it is complete again, with its logged members, and is the value of the class expression;
    - otherwise a **new type** is created with the re-evaluated members, and its entry replaces the old one. The logged type keeps its members for every frame that still holds it (decision 0020 §6). No member value depends on which handle `Self` denoted: a member that contains the type being created is `E0061` ([§5](#5-self-containing-classes)), and a header type cannot be a class (`E0058`).
  - A re-creation that **fails** leaves the entry as it is (owner #321 (7): a failed creation logs nothing).
- **Consequence:** a type is reused exactly when the program state it was built from is unchanged as far as its members can observe. In the identity fixture of 0019 §14, both analyses of `probe` create occurrence 0 of the site `comptime let A` from the same class expression with no members to compare, so they see the same type.

#### Lifetime, rollback and cancellation

- **Lifetime** (0019 §10): the log belongs to the **input revision**. Internal revisions do not discard it; `set_input`, `set_execution_policy` and `set_environment` start a new revision, which discards it with the type table (decision 0020 §6).
- **Not part of the journal** (proposed, as the read log of decision 0015 §6): the log survives the rollback of a failed block and of abandoned evaluations (the nesting deferral of decision 0011 §1, cancellation). A repeated evaluation therefore reuses the types of its first run.
- **Entries of detached code** (proposed): a failed block's rollback detaches the declarations it injected (decision 0014 §2); entries owned by sites inside them stay in the log but are never consulted again, because AST IDs are never reused (decision 0014 §2) and no later injection gets those IDs. They do not take part in the numbering ([§9](#9-printing-and-numbering)).
- **Cancellation** (proposed): a creation interrupted by cancellation logs nothing (owner #321 (7); decision 0011 §3: nothing canceled is memoized). A canceled block runs again from the start in the next analysis (decision 0014 §4); its own creations (owner: the block's AST ID) reuse their entries if their inputs are equal. Code that the canceled run injected was rolled back; the rerun injects new nodes with new IDs, whose sites create fresh types. No program can observe the difference, since the canceled run left no trace.
- **Declared classes** (0019 §10): a declared class's identity is its declaration's AST ID; it needs no log. The type of a field of a declared class is fixed once, as construction reaches it (owner #320 (1), [0021 §9](0021-reflection.md#9-construction-order)); its site owns its creations like every other site.
- **A discarded field record** (proposed; the question of [0021 §9](0021-reflection.md#9-construction-order)): when a field's type was fixed inside a block's transaction and the block rolls back, construction fixes the type again when it reaches the field. The site is the same AST node, so its creations consult the same entries and **reuse** their types if the inputs are equal, as for any re-analysis.

### 8. `Memoize`

- **Intrinsic** (0019 §9; 0020 §10): `Memoize(F)` is an intrinsic of the built-in scope, compile-time-only (`E0048` when reachable at runtime), until it moves into `std`.
- **The argument** (0019 §9; proposed form): `F` must be a **name that resolves directly to a declared function** whose return type is `Type` and whose parameters all have type `Type` or `I32`. Anything else is `E0060` at the argument, reported by type checking: a function that does not return `Type`, a parameter of another type, an intrinsic, a binding (also one holding a function), an extern function, or a memoized factory. *Amended 2026-12-24 (#338, answer 1):* a path, `Memoize(Point::Make)`, is not `E0060`: it is `E0023` only (a path that is not called, 0020 §8), so a static function cannot be memoized in Milestone 3b.
- **Zero parameters** (owner #321 (10)): a factory without parameters may be memoized. Its key is empty, so every call returns the same type: a **singleton**.
- **`Memoize(Memoize(F))`** (owner #321 (10)): `E0060`, ``a memoized factory cannot be memoized again`` (proposed message), also when the argument is a binding of a memoized factory.
- **The type of a memoized factory** (owner #321 (10)): `Memoize(F)` has a compile-time-only type that **names `F`**, printed `` `Memoize(Box)` `` (proposed spelling). All values `Memoize(Box)` have the same type and share one table (0019 §9). A call of a value of this type is checked against `F`'s signature (`E0010`, `E0012`) and returns `Type`.
- **Calls** (0019 §9): directly, `Memoize(Box)(I32)`, or through a `comptime let` binding, `comptime let SharedBox = Memoize(Box);` and `SharedBox(I32)`, also in type positions. Because the binding's type names `F`, the call is a direct call of `F`'s memo table (proposed: in BIR, a call of the memo intrinsic with `F` as a constant operand), and `E0040` is not reported for it ([§12](#12-amendments)). A memoized factory is compile-time-only: its binding used at runtime is `E0038` (outside compile-time-only functions), a transfer `E0039`, a splice `E0057` (0019 §6).
- **Keys** (0019 §9): the arguments, a `Type` compared by type identity and an `I32` by value. A direct call `Box(I32)` does not use the table and creates a fresh type.
- **A hit** returns the recorded type without calling `F`. It creates nothing and shifts no occurrence (owner #321 (2)).
- **A miss** (owner #321 (8)): the first call with a key runs `F` as a **nested evaluation** with its own budgets (decision 0011 §1), owned by the new **memo entry** ([§7](#7-the-creation-log)). It counts as one level of the nesting height. Inside a block's run, a miss that would start on a full active stack fails with `E0044` instead of being deferred (decision 0014 §3); outside a block, the deferral of decision 0011 §1 may abandon it, and an abandoned miss records no entry (proposed). The result is recorded under the key.
- **Failures are cached** (owner #321 (8)): a miss that fails records a **failed entry**. Every later call with the key fails at once, without calling `F` and without a diagnostic of its own, like a call of a function with errors (decision 0010 §6). Details (proposed):
  - The failed entry **keeps its diagnostic**: the program error of the nested evaluation, with its primary label and call-stack labels inside `F`, and a secondary label on the call that missed, ``first called with `(I32)` here``. *Amended 2026-12-24 (#338, answer 2):* the label is on the **first call of the key in the fixed order** of [§9](#9-printing-and-numbering) (hits included), not on the call that happened to miss, so the diagnostic does not depend on the order of queries; calls in detached code do not count. If that call is the primary label's span, the label is omitted. `Database::diagnostics` reports it **once**, whichever analysis caused the miss. This is needed because the evaluation that missed may be transaction-local, and its own diagnostics discarded (decision 0014 §5).
  - A failure through `HasErrors` (an error in `F`'s body, already reported) is cached without a diagnostic.
  - **Not cached** (owner #321 (review 2)): a failure caused by the nesting limit (`E0044`) and a cancellation. Both depend on where the call happened, not on the key; a later call misses again.
- **Re-entry with the same key** (owner #321 (8)): a call with a key whose miss is still running is `E0060`, ``the call of `Memoize(Again)` with `(I32)` depends on its own result`` (proposed message), a program error at the inner call with the call-stack labels of decision 0010 §8. The miss then fails, and its failed entry keeps this diagnostic, so it is reported once. Recursion with different keys is allowed and bounded by the nesting limit. *Amended 2026-12-24 (#338, answer 2):* a re-entry cycle is reported once, also when it passes through more than one factory (`Memoize(A)` calls `Memoize(B)`, which calls `Memoize(A)` with the same key); the primary label is on the cycle's call **first in source order**, and every entry of the cycle fails with the one diagnostic attached to the entry of that call. A cycle through more than one entry names the other calls, ``calls `Memoize(A)` with `(I32)` ``, with the note ``cycle: Memoize(B)(I32) → Memoize(A)(I32) → Memoize(B)(I32)``. The example `Again` below stays at 2:5.
- **The table** (0019 §9): one table per factory; it survives internal revisions, rollback and abandoned evaluations and is discarded with the input revision. A failed block's entries are kept, like its reads.
- **Not re-run** (proposed consequence): an entry is fixed for the input revision. If a later injection would make `F` produce different members (for example because `F` reflects on a class that grew), `Memoize(F)` still returns the recorded type; the direct call `F(…)` does not.

### 9. Printing and numbering

- **Names** (0020 §11): an anonymous type is printed `class@L:C`, the position of its expression's `class` keyword, with `#n` appended when one class expression has created more than one type.
- **Fixed order** (owner #321 (11)): `n` counts the logged types of one class expression from 1, in a fixed order:
  1. by **owning unit, in source order**: the position of the site's first token, or of the block's `comptime` keyword; a unit in a static function body of an anonymous type (keyed by (type, site)) is ordered by its type's order, then by the site's position (proposed);
  2. within a unit, by **occurrence**;
  3. **memo entries at their first key** (proposed reading): a memo entry's creations are ordered at the place of the call that first used its key, that is, within the unit that made that call, after that unit's earlier occurrences and before its later ones. *Amended 2026-12-24 (#338, answer 2):* "first" is the earliest call of the key in this fixed order, hits included (a use log records each call), not the call that missed; calls in detached code do not count, and an entry without a recorded call is ordered last.

  The numbering covers the entries in the log when the name is printed, excluding replaced entries and entries of detached code ([§7](#7-the-creation-log)). It depends only on the program and the input revision, not on the order of queries, so it is the same in the CLI and in the editor (owner #321 (11)). A dump is printed after the analysis, so its names agree with each other (0020 §11).
- **Copies of injected code** (owner #321 (review 1); flagged by [0021 §16](0021-reflection.md#16-open-for-record-3)): a literal can be injected more than once: by two blocks that call one helper, by two calls in one block, or with splices whose values differ (`class $(name) { inner: class { }; }`). Each injection creates new AST nodes, so the copies are **distinct class expressions and distinct sites**, with their own creations and identities (AST IDs are never reused). But their tokens have the positions inside the literal (decision 0016 §4), so their printed names would collide. Therefore:
  - `#n` counts per **source position** of the `class` keyword, not per AST node: all copies at one position share one counter, and the order above is extended by ordering copies by the order of their injections (construction order) before units at the same position;
  - the **names of evaluation units** that collide (`type@L:C` of field and header sites, and `comptime@L:C` of `comptime` expressions and `comptime let` in copies of injected functions; injected blocks are rejected, [0021 §16](0021-reflection.md#16-open-for-record-3)) get `#n` the same way, numbered by the order of the injections: `type@2:38#1`, `type@2:38#2`. A name that does not collide has no number.
- **Symbols** (0020 §4): a static function of an anonymous type has the symbol `class@L:C#n::get`, always with the number; with the numbering per source position, symbols are unique.

### 10. Dumps

Spellings are illustrative; the implementing task chooses them and the snapshots are reviewed.

- **`dump bir`** (proposed): the lowered static functions of anonymous types ([§6](#6-static-functions-of-anonymous-classes)) after the declared functions, with their paths: `function fn3 class@3:5#1::get() ~> I32 {`. A memoized factory value is printed by its type, `const Memoize(Box)`.
- **`dump bir --comptime`** (proposed): units are listed in the order of [§9](#9-printing-and-numbering). A unit of a site in a static function body of an anonymous type is printed with its type, `function class@3:5#1::comptime@4:20() ~> I32 {`. Memo entries are not units of the dump: a miss runs `F` itself. Compile-time-only functions have no units ([§1](#1-compile-time-only-functions)).

### 11. Diagnostics

**Codes fixed here:** the new code **`E0061`** (proposed number, after `E0060`) and the extended `E0060`. As in earlier records, message texts are initial wordings; the code, the stage and the primary label position are what this record decides. Development §6.1 lists the codes and changed descriptions when the implementing task adds them.

| Code | Stage | Problem | Message | Primary label | Secondary label, note, help | Example |
| --- | --- | --- | --- | --- | --- | --- |
| `E0061` | semantic: after construction (declared classes); evaluation, at the completion of a creation (anonymous types) | a class contains itself by value (new) | ``class `Node` contains itself`` | the type position of the first field of the cycle: "contains `Node`" | one label per further field, "`B` contains `A` here"; note ``cycle: A.b → B.a → A``; help ``a field holds its value directly, so the class would have infinite size; remove the field``; for anonymous types the call-stack and site labels | `class Node { next: Node; }`, label at 1:20 |
| `E0060` | semantic, type checking | the argument of `Memoize` is not a memoizable factory (0019 §15); a memoized factory as the argument (extended) | ``function `answer` cannot be memoized: it does not return `Type` `` (also an extern function); ``function `pick` cannot be memoized: its parameter `flag` has type `TokenSequence` ``; ``the intrinsic `FieldType` cannot be memoized``; ``a memoized factory cannot be memoized again``; ``the argument of `Memoize` must name a function`` (amended 2026-12-24, #338) | the argument | help: ``memoize the function itself: `Memoize(Box)` ``, only where the argument holds a function or a memoized factory (a binding of either, `Memoize(Memoize(Box))`); for a parameter, a secondary label on its declaration | `Memoize(Memoize(Box))` |
| `E0060` | semantic, evaluation | a memoized call re-enters itself with the same key (extended) | ``the call of `Memoize(Again)` with `(I32)` depends on its own result`` | the inner call, "called again with the same key" | the call-stack labels (decision 0010 §8); the outer call, "first called with `(I32)` here" | see [Examples](#examples) |
| `E0005` | semantic, name resolution | an enclosing parameter or binding in a static function body of an anonymous class (note added) | ``cannot find `T` in this file`` | the name | note: `` `T` is a parameter of `Box`, which the bodies of its class's static functions cannot see ``; help: ``reach the class through `Self`, for example `FieldType(Self, 0)` `` | see [Examples](#examples) |
| `E0023` | semantic | a path whose left side is the `Self` of an anonymous class in the field types and headers of its class (extended; amended 2026-12-24, #337) | ``paths that depend on a parameter are not supported yet`` | the left side: "not known before the class is created" | note: ``this type is only known when the class is created`` | see [Examples](#examples) |
| `E0058` | semantic, evaluation (at creation) | a class type in a header of a static function of an anonymous class (extended stage) | `class values are not supported yet` | the type position | as in decision 0020 §15, plus the call-stack and site labels | `class { function f() ~> Self { 0 } }` |
| `E0038`, `E0039`, `E0054` | — | not reported in compile-time-only functions (`E0039`: owner #321 (9)) | — | — | — | `function Pick() ~> Type { comptime I32 }` |
| `E0040` | — | not reported for a call through a binding of a memoized factory | — | — | — | `comptime let S = Memoize(Box); S(I32)` |
| `E0044` | semantic, evaluation | a `Memoize` miss nested too deeply (extended) | as today | as today | the chain counts the miss as one level | — |
| `E0048` | semantic, after all blocks | an anonymous class expression or a `Memoize` call reachable at runtime (0019 §15) | `` `Memoize` can only be called at compile time ``; ``a class can only be created at compile time`` | the expression | as decision 0020 §15 | `function main() ~> I32 { class { }; 0 }` |
| `E0056` | semantic, evaluation | reflection on a type being created, beyond the fields so far (extended) | as decision 0019 §15 | the index argument | call-stack and site labels | `b: FieldType(Self, 1);` as the second field |

*Amended 2026-12-27 (by [decision 0029 §17](0029-parameter-dependent-paths.md#17-diagnostics), #359, accepted 2026-12-27):* the `E0040` row also exempts a callee whose type is known per call, which is a static `E0011` instead; the `E0023` row stays as it is; `E0007`, `E0010`, `E0012`, `E0057` and `E0059` gain a per-call stage, and `E0055` covers bindings initialized by dependent path calls.

### 12. Amendments

Each amended record has a dated note in its Status that links the section of this record; the design record has a note in §10. The texts below are the substance of the notes.

- **[Decision 0019](0019-milestone-3b-plan.md):**
  - §10: the owner of a creation is the **innermost unit** (a site, a block run, a site of an anonymous type's static function keyed by (type, site), or a memo entry), not "the outermost evaluation"; calls of compile-time-only functions are not units; creations of a memo miss belong to its entry and do not advance the caller's occurrence ([§7](#7-the-creation-log)). "The class expression is not evaluated again for it" is replaced: re-analysis evaluates the members again and reuses the logged type only if the class expression and the evaluated member types are the same; otherwise a new type replaces the entry. The interaction with cancellation and rollback is decided ([§7](#7-the-creation-log)).
  - §3 and §8: a class type as a field's type is allowed **unless the class then contains itself** (`E0061`, [§5](#5-self-containing-classes)); the creation order of anonymous types ([§3](#3-creating-an-anonymous-type)); a factory is any compile-time-only function returning `Type` ([§1](#1-compile-time-only-functions)).
  - §9: the argument form, the type `Memoize(F)`, zero-parameter factories, misses as nested evaluations, cached failures, re-entry and `Memoize(Memoize(F))` as `E0060` ([§8](#8-memoize)).
  - §11: only static functions of anonymous types reachable at runtime from `main` are part of the program ([§6](#6-static-functions-of-anonymous-classes)).
  - §15: the new code `E0061`; `E0060` also at evaluation.
- **[Decision 0020](0020-classes-and-type-values.md):**
  - §3 (fields, "Any type") and §9 (fields): every type may be a field's type **except one that makes the class contain itself by value**: `next: Self` and `next: Point` in `class Point` are `E0061` ([§5](#5-self-containing-classes)). The examples of §3 ("including `Self`, the class's own name") are narrowed accordingly.
  - §11: `#n` counts in the fixed order of [§9](#9-printing-and-numbering) instead of "the order of the creation log", per source position for copies of injected code; colliding unit names get `#n`.
  - §15: `E0058` for a header of an anonymous class's static function is reported at creation; `E0023` for paths with an anonymous `Self` ([§4](#4-what-the-members-of-an-anonymous-class-see)).
- **[Decision 0009](0009-compile-time-expressions.md):** §8: `E0039` is not reported in compile-time-only functions, where `comptime e` has the type of `e` ([§1](#1-compile-time-only-functions)); `E0040` is not reported for calls through a binding whose type is a memoized factory, because the type names the function ([§8](#8-memoize)). §9: the `comptime` code of compile-time-only functions is evaluated per call and has no units.
- **[Decision 0010](0010-interpreter-and-host-interface.md) §5:** compile-time-only functions have no evaluation units; colliding unit names in copies of injected code get `#n`; units of anonymous types' static functions are named with their type ([§9](#9-printing-and-numbering), [§10](#10-dumps)).
- **[Decision 0011](0011-execution-policy.md) §1:** a `Memoize` miss is a nested evaluation with its own budgets and counts as one level of the nesting height; a miss abandoned by the deferral records nothing ([§8](#8-memoize)).
- **[Decision 0017](0017-first-output-slice.md) §2:** besides `E0054` not being reported for parameters of compile-time-only functions (0019), such parameters are visible in the field types and headers of anonymous classes in the body and invisible in their static function bodies (`E0005`, [§4](#4-what-the-members-of-an-anonymous-class-see)).
- **[Language design record](../language/language-design-decisions.md) §10:** the Milestone 3b note says that the creation of a fresh type is logged per **innermost unit** and occurrence, and that a class may not contain itself by value.
- **Development §6.1** lists `E0061` and the changed description of `E0060` when the implementing task adds them.

### Examples

**Freshness and sharing** (0019 §14): with

```text
function Box(T: Type) ~> Type {
    class {
        value: T;
    }
}
```

`comptime same_type(Box(I32), Box(I32))` is `0`: one unit (the transfer), occurrences 0 and 1. `comptime same_type(Memoize(Box)(I32), Memoize(Box)(I32))` is `1`: the first call misses and runs `Box` as the memo entry `(Box, (I32))`, which owns the creation; the second hits. The transfer's own occurrence count stays 0.

**Creation order** (owner #321 (7)):

```text
function Pair(T: Type) ~> Type {
    class {
        a: T;
        b: FieldType(Self, 0);
    }
}
```

`Pair(I32)` creates the type, appends `a: I32`, then evaluates `FieldType(Self, 0)`, which sees `a`, and appends `b: I32`. With `FieldType(Self, 1)` in `b`, the creation fails with `E0056` (1 field so far) and logs nothing.

**A factory parameter in a static function body** (owner #321 (5)):

```text
function Box(T: Type) ~> Type {
    class {
        value: T;

        function size() ~> I32 {
            comptime field_count(T)
        }
    }
}
```

`E0005` at 6:34 on `T`, with the note that `T` is a parameter of `Box` and the help to use `Self`. `comptime field_count(FieldType(Self, 0))` is valid: it is a site keyed by (type, site), evaluated once per created type that requests `size`.

**A path with an anonymous `Self`:**

```text
function Counter() ~> Type {
    class {
        function one() ~> I32 {
            1
        }

        function again() ~> I32 {
            Self::one()
        }

        function Me() ~> Type {
            Self::Same()
        }

        function Same() ~> Type {
            Self
        }
    }
}
```

`Self::one()` in `again` and `Self::Same()` in `Me` are valid: the bodies of the static functions are checked per created type, so their `Self` is known there, also in `Me`, which is compile-time-only (amended 2026-12-24, #337 owner preference 1; before, `Self::Same()` was `E0023` at 12:13 by rule 39). With `a: Self::Same();` as a field, the path is `E0023`: the type does not exist when its field types are checked.

**Self-containing classes** (owner #321 (6)):

```text
class A {
    b: B;
}

class B {
    a: A;
}
```

One `E0061` at 2:8 on `B`, ``class `A` contains itself``, with the label "`B` contains `A` here" at 6:8 and the note ``cycle: A.b → B.a → A``. `class Node { next: Self; }` is `E0061` at 1:20. In a factory, `class { next: Self; }` fails its creation with `E0061` at the field, with the call-stack labels.

**Same-key re-entry** (owner #321 (8)):

```text
function Again(T: Type) ~> Type {
    Memoize(Again)(T)
}

function main() ~> I32 {
    comptime same_type(Memoize(Again)(I32), I32)
}
```

The miss of `(I32)` runs `Again(I32)`, which calls `Memoize(Again)(I32)` while that miss is running: `E0060` at 2:5, reported once; the entry caches the failure, and the transfer fails without a further diagnostic.

**Identity after an injection** (0019 §14): in the fixture of 0019 §14, the site `comptime let A = Box(I32);` in `probe` is the owner. During the block's run it creates occurrence 0; the injection advances the internal revision, and the analysis of the constructed program re-creates occurrence 0 from the same class expression with no member types to compare, so it reuses the type. The `backseat-sema` test compares both handles and counts one created type.

**Copies of an injected literal** (proposed):

```text
function emit(name: TokenSequence) ~> Unit {
    inject(`{ class $(name) { inner: class { }; } }`);
}

comptime {
    emit(`{ First }`);
    emit(`{ Second }`);
}
```

`First.inner` and `Second.inner` are two sites and two types, both at the position of the inner `class` in the literal. They are printed `class@2:38#1` and `class@2:38#2` in the order of the injections, and their units `type@2:38#1` and `type@2:38#2`.

## Alternatives

The owner chose among options on #321; the alternatives below are the options that were not chosen, followed by those of the proposed details.

- **Owner of a creation** (owner 1): **the outermost evaluation** (0019 §10). A nested site's creations would then belong to whichever outer evaluation triggered it first, so identity would depend on the order of analysis.
- **Memo creations** (owner 2): **owned by the caller**, advancing its count. A hit would then shift the occurrences of all later creations of the caller between analyses.
- **Reuse** (owner 3): **always reuse the logged type** (0019 §10's "not evaluated again"). Simpler, but a type built from changed inputs (a class that grew by an injection) would keep stale members.
- **Static functions of anonymous classes** (owner 4): **checking every body at creation** reports more errors but checks bodies that never run, once per created type; **lowering all of them** would put unused code of every created type into the binary.
- **Factory parameters in bodies** (owner 5): **capturing them** needs closure semantics that the language has not designed (design record §9.1).
- **Self-containing classes** (owner 6): **allowing them in 3b** because fields have no values yet. The program would become invalid in Milestone 5, when layout exists; rejecting now keeps the rule that a form rejected now can get a meaning later.
- **Creation order** (owner 7): **creating the type after its members** would make `Self` unusable in field types and reflection during creation impossible.
- **`Memoize` misses** (owner 8): **running a miss in the caller's evaluation** would charge `F`'s steps to whichever caller came first; **not caching failures** would repeat the failure and its diagnostic at every call.
- **`E0039`** (owner 9): **keeping it** in compile-time-only functions would forbid `comptime` of a type in code that never runs natively.
- **`Memoize` details** (owner 10): **nesting `Memoize`** has no meaning beyond `Memoize(F)`; **rejecting zero-parameter factories** would remove the simplest way to name one shared type.
- **`#n`** (owner 11): **numbering in creation order** depends on which query ran first, so the CLI and the editor could differ.
- **Proposed details:**
  - **A `factory` keyword or declaration kind.** The plan (0019 §8) and the design record §10 make factories ordinary functions.
  - **Units for the `comptime` code of compile-time-only functions.** They would have no values for the parameters (0019 §8).
  - **A provisional handle during re-creation.** `Self` would denote a new handle while the members are compared, so a `Memoize(F)(Self)` in a member would miss and create a new type on every re-analysis, and no type would ever be reused.
  - **Detecting self-containment only for declared classes.** A factory's `class { next: Self; }` would be accepted and fail only in Milestone 5.
  - **One `E0061` per elementary cycle.** The number of cycles can grow exponentially with the number of classes; one per strongly connected component names the problem once.
  - **Caching nesting failures of `Memoize`.** Whether a miss exceeds the nesting limit depends on how deep the first call was, so the cached result would depend on the order of analysis.
  - **Numbering copies per AST node.** Two types would then print as the same `class@L:C#1`.

## Consequences

- **Documents changed with this record:** this record, the book's summary, the Status notes of [§12](#12-amendments) in decisions 0009, 0010, 0011, 0017, 0019 and 0020, and the language design record §10. Development §6.1 follows with the implementing task.
- **Implementation task 6** of decision 0019 ("factories and identity") implements §1–§9: anonymous class expressions and their creation, compile-time-only parameters and per-call evaluation, the creation log, static functions of anonymous types on demand, `Memoize`, `E0060` and `E0061`; the freshness, `Memoize` and identity fixtures and the identity test. The self-containment check of declared classes can land with task 3 or task 6; the dumps of §10 change with task 6.
- **Tests** (proposed): reuse across an injection (the identity fixture), a new type when a reflected class grew between analyses, a canceled block that reuses its own creations, a cached `Memoize` failure reported once, nesting failures not cached, `E0061` for direct, indirect and factory cycles, and the numbering of copies.
- **Later milestones:** captures of factory parameters in static function bodies, paths on anonymous `Self` in compile-time-only functions, references and pointers that break self-containment (Milestone 5), and `Memoize` in `std` (`std::comptime::memoize`).
  *Amended 2026-12-27 (by [decision 0029 §2](0029-parameter-dependent-paths.md#2-left-sides), [decision 0029 §16](0029-parameter-dependent-paths.md#16-slice-plan), #359, accepted 2026-12-27):* paths on the anonymous `Self` are decided: valid in the bodies of its static functions (#337), `E0023` in field types and headers. Paths on parameters, bindings and calls are decided by decision 0029 and implemented in their own slice after Milestone 3c.
