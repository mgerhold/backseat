# 0029 — Parameter-dependent paths

## Status

*Accepted* (approved by the project owner as a whole on 2026-12-27, [#359](https://github.com/mgerhold/backseat/issues/359); drafted 2026-12-27 for #359). This record decides the item that [decision 0024 §13](0024-milestone-3c-plan.md#13-deferred-items) deferred: paths whose left side is only known when a compile-time-only function is called (`T::Make()` with `T: Type`), and factory composition. It builds on decisions [0020](0020-classes-and-type-values.md) (paths, rule 39), [0022](0022-factories-and-identity.md) (compile-time-only functions, created types, `Memoize`), [0025](0025-modules-imports-and-the-scheduler.md) (modules and the scheduler), [0026](0026-initialization-hooks-and-edit-ownership.md) (hooks) and [0027](0027-dependency-tracking-and-invalidation.md) (dependency tracking), all accepted; their rules are binding and are not decided again here. The project owner answered the questions of this record before drafting, on #359 (2026-12-27): the comment ["Owner answers, round 1"](https://github.com/mgerhold/backseat/issues/359#issuecomment-8119651028) holds Q1–Q4 and the follow-up to Q2 (two-phase checking), ["round 2"](https://github.com/mgerhold/backseat/issues/359#issuecomment-8120160183) Q5–Q8, and ["round 3"](https://github.com/mgerhold/backseat/issues/359#issuecomment-8120285359) Q9–Q13 and the block of defaults D1–D10, which the owner confirmed as a block. The column "Source" in the overview records where each rule comes from: "owner (Qn)" is answer Qn; "owner (Dn)" is default Dn of that block; "0022 §n" and the like are rules of earlier records, restated so that this record is complete; "owner (review X)" is answer X of the owner's review of the draft. Q11 (the naming convention) is the one answer that is none of the options of the research: the owner chose to infer the case from the callee's name. The owner then answered the open points of the draft (PR [#421](https://github.com/mgerhold/backseat/pull/421), 2026-12-27), cited as "owner (review A)", "owner (review B)" and "owner (review C)" and recorded in [owner review, 2026-12-27](#owner-review-2026-12-27): A replaces the per-call check of callees by a static `E0011`; B and C accept what the draft proposed, so no rule of this record is pending any more. Before the merge, the owner changed the slice plan from three tasks to two (owner, 2026-12-27; [§16](#16-slice-plan)). The spellings of IR types, instructions, host methods and error kinds are illustrative; the implementing tasks choose them (owner D9).

This record amends [decision 0010](0010-interpreter-and-host-interface.md) (§4, §8), [decision 0020](0020-classes-and-type-values.md) (§7, §8, §10, §15), [decision 0022](0022-factories-and-identity.md) (§1, §4, §11, Consequences), [decision 0024](0024-milestone-3c-plan.md) (§13), [decision 0026](0026-initialization-hooks-and-edit-ownership.md) (§8), [decision 0027](0027-dependency-tracking-and-invalidation.md) (§3), [decision 0028](0028-ide-semantic-services.md) (§8, §9), the [roadmap](../architecture/roadmap.md) (§1, §5.3.3, a new §5.4), the [development guide](../architecture/development.md) (§6.1) and the [language design record](../language/language-design-decisions.md) (§10); see [§18](#18-amendments). Each amended document gets a dated note (2026-12-27, by this record, #359, *accepted* 2026-12-27) that names this record.

Amended 2026-12-29 (by [decision 0034](0034-transformers-and-expansion.md), [#481](https://github.com/mgerhold/backseat/issues/481), *accepted* 2026-12-29): the expansion of an operator use (Milestone 4) belongs to the **static phase**: it depends only on tokens and the program, never on a value known per call; the output's own dependent paths are checked per call ([§3](#3-positions-and-two-phase-checking); [decision 0034 §4](0034-transformers-and-expansion.md#4-when-and-where-uses-expand)).

## Context

**Rule 39** ([decision 0020 §8](0020-classes-and-type-values.md#8-paths), "Paths that depend on a parameter"): in the body of a compile-time-only function, the left side of a path must be **statically known**, a name that denotes a built-in type, a declared class or the `Self` of a declared class (since #389 also a qualified name that resolves to a declared class, decision 0025 §7). A parameter, a `comptime let` binding or a call on the left is `E0023`, ``paths that depend on a parameter are not supported yet``, because "the body is type-checked once, before any call" ([decision 0022 §1](0022-factories-and-identity.md#1-compile-time-only-functions)). #337 lifted the rule only for the `Self` of an anonymous class in the bodies of its static functions, which are checked per created type ([decision 0022 §4](0022-factories-and-identity.md#4-what-the-members-of-an-anonymous-class-see)). So a factory cannot use what its type argument offers:

```text
function Wrap(T: Type) ~> Type {
    class { inner: T::Make(); }   // E0023 today
}
```

Decision 0024 §13 deferred #359 and "factory composition" to a record of their own; [decision 0026 §8](0026-initialization-hooks-and-edit-ownership.md#8-what-a-hook-sees-and-may-inject) says that `T::f` paths stay unsupported in hook handlers until then.

**What the code does today** (`crates/backseat-sema`, from the research on #359):

- `path.rs` `requires_static_left` and `is_statically_known` decide rule 39; `parameter_dependent` builds the `E0023`; the path then has the error type, so nothing cascades. `typeck.rs` `check_type_position` applies the same rule to type positions.
- `evaluation.rs` `ensure_left` skips the evaluation of such a left side; `bir.rs` `callee` resolves a path only through the static `path_callable`, so a dependent path never reaches BIR.
- The interpreter already calls through a function value (`backseat-interpreter` `eval.rs` `callee_frame`), but BIR is typed per function (`backseat-ir` `Type::Function(FuncId)`), and the interpreter treats a wrong argument count or type as an internal error (decision 0010 §8).
- `TerminatorKind::Class` (with `Host::class`, its dump, validation, interpreter step and codegen trap) is the precedent for a new terminator served by the host.
- The error type is not neutral: a function whose body has an error-typed node is `HasErrors` (decision 0010 §6), so reusing it for dependent expressions would make every factory with `T::f()` unbuildable.
- Interpreter values carry their type (`value.rs`, `Value::ty()`), so a type check at evaluation needs no host; `same_type` already compares in the interpreter (decision 0021 §1).

**The issue's sketch is not adopted as written.** Its example uses `return`, which Backseat does not have (bodies end with a tail expression); it scoped the feature to type positions, which would not help hooks (`T::register();` is a statement); and it proposed `Self` in field types with "so far" semantics, which conflicts with decision 0022 §3 ("no other code can observe it partially built") and with per-(type, site) memoization of created types (0022 §6, 0027 §2). The owner's answers replace it.

Guiding principle: **the same rules, applied later.** What can be checked before any call is still checked once; only what depends on a lookup is checked per call, with the codes that the static check would use.

## Decision

### Overview

| # | Question | Rule | Source |
| --- | --- | --- | --- |
| 1 | Terms | dependent path, value known per call, check point, the static and the per-call phase, factory composition | owner (review C) |
| 2 | Left sides | parameters, compile-time bindings, calls and chains whose static type is `Type`; the anonymous `Self` in field types and headers stays `E0023`; a left side that is not a `Type` is `E0007` | owner (Q1) |
| 3 | Positions and two-phase checking | everywhere; what does not depend on a lookup is checked once, before any call; what does is checked per call | owner (Q2, D3) |
| 4 | The type "known per call" | a new semantic type, not an error type; it passes through bindings, chains, `comptime` and `unsafe`; a comparison records a check point | owner (Q5, review A) |
| 5 | Operations | each operation checks per call exactly what it checks statically, with the same code; a callee known per call is a static `E0011` for now | owner (Q7, review A) |
| 6 | What a lookup sees | complete types only: a declared class as it stands, "so far" while incomplete; a created type only when complete; a type being created is `E0059` | owner (Q3, D5) |
| 7 | Modules | decision 0025 unchanged: qualified left sides are static; no member access control; a lookup is a request; messages name other modules' classes by path | owner (Q4) |
| 8 | BIR and the interpreter | one BIR per function; a per-call IR type; `PathCall` served by the host; `Check` compared by the interpreter; program errors for these two only; codegen traps; one step per lookup | owner (Q6, D4, D9) |
| 9 | Reporting | once per failing evaluation; the static code at the use site; a label naming what was found; then the call-stack and the site, block or hook labels | owner (Q8, D5) |
| 10 | `Memoize`, creations and dependency tracking | no new caches; a failed check fails a creation; memo misses cache per-call failures; a lookup records its member slot, completeness, the callee's signature and BIR | owner (Q9, D6, D7) |
| 11 | Runtime functions and hooks | runtime code unchanged (`E0054`); hook handlers may use `T::f()`, and per-call failures follow decision 0026 §9 | owner (Q10) |
| 12 | The naming convention | the case of a binding initialized by a dependent path call is that of the path's last segment, checked once, statically | owner (Q11, review B) |
| 13 | Headers and the IDE | headers unchanged (`~> T::Make()` stays `E0006`); hover shows "known per call"; go-to-definition after a dependent `::` shows nothing | owner (D2, D8) |
| 14 | Factory composition | defined as `~> Type { T::Make() }` and its generalizations; covered | owner (D10) |
| 15 | Tests | the full set | owner (Q12) |
| 16 | Slice plan | its own slice after Milestone 3c, before Milestone 4, in two tasks; no milestone number | owner (Q13, review C; two tasks: owner, 2026-12-27) |
| 17 | Diagnostics | no new codes; per-call stages for `E0007`, `E0010`, `E0012`, `E0057`, `E0059`; a static `E0011` for callees known per call; `E0023` narrowed; `E0055` extended | owner (Q7, Q8, Q11, review A, review C) |
| 18 | Amendments | decisions 0010, 0020, 0022, 0024, 0026, 0027, 0028; roadmap, development §6.1, design record §10 | owner (D1; review C for 0020 §10, 0028 and roadmap §1) |

### 1. Terms

- **Dependent path** (owner review C): a path `left::name` in the body of a compile-time-only function whose left side is not statically known in the sense of rule 39 ([§2](#2-left-sides)): its value is fixed for one call of the function but not before. `T::Make()`, `U::Make()` with `comptime let U = T;`, `Box(T)::Make()` and `T::Make()::Get()` are dependent paths; `Point::Make()` and `shapes::Point::Make()` are not.
- **Known per call** (owner Q5): the semantic type of a dependent path call and of everything its value flows into without a check ([§4](#4-the-type-known-per-call)). Printed `known per call` in hover and notes (owner D8; spelling initial).
- **Check point** (owner Q5): a place where a static check would compare the type of an expression that is known per call with an expected type or form; type checking records the expected type and the use site instead of comparing, and the per-call phase compares there.
- **The static phase and the per-call phase** (owner Q2): the body of a compile-time-only function is still type-checked **once, before any call** (the static phase). Check points and lookups are executed **each time the function runs** (the per-call phase), as part of the evaluation that runs it.
- **Factory composition** (owner D10): a factory that builds its result from what a type argument provides, through the argument's static functions: `function Pass(T: Type) ~> Type { T::Make() }`, and the forms of [§14](#14-factory-composition).

### 2. Left sides

(owner Q1)

- **Accepted:** every left side of `::` in the body of a compile-time-only function **whose static type is `Type`** (or known per call, for a chain) and whose value is fixed for one call:
  - a **parameter** `T: Type`;
  - a **compile-time binding** of the body, `comptime let U = T;`, `comptime let B = Box(T);`;
  - a **call** that returns a type, `Box(T)::Make()`, including calls of memoized factories, `Memoize(Box)(T)::Make()`;
  - a **chain**, `T::Make()::Get()`, whose left side is itself known per call ([§5](#5-operations)).
- **Statically known left sides keep their rule:** a built-in type, a declared class, the `Self` of a declared class, a qualified name of a declared class (`shapes::Point::Make()`, decision 0025 §7), and the anonymous `Self` in the bodies of its static functions (#337) are resolved and checked once, as today.
- **The anonymous `Self` in field types and headers stays `E0023`** (owner Q1, Q3): `class { a: Self::Make(); }` keeps the label "not known before the class is created" and the note of decision 0022 §4. The type is being created when these positions are evaluated, and a lookup on it would be `E0059` anyway ([§6](#6-what-a-lookup-sees)); the static `E0023` says so earlier.
- **A left side that is not a `Type`** (owner Q1): `n::f()` with `n: I32`, or with a binding holding a function, is a static **`E0007`**, ``expected a type, found a value of type `I32` `` (or ``found function `answer` ``), instead of `E0023`. This is the same error as on the left of `::` anywhere else (decision 0020 §8, "Errors").
- **Unchanged:** an unknown name on the left is `E0006`; a left side that is a literal, a token sequence, an anonymous class expression, a `comptime` expression or an unsafe block is `E0021` (decision 0020 §8, "Chains").

### 3. Positions and two-phase checking

- **Everywhere** (owner Q2): a dependent path call may stand in every position of the body where a call may stand: a type position, the left side of a further `::`, an argument (of a function, an intrinsic or a memoized factory), a splice, a callee position, a `comptime let` initializer, the operand of `comptime`, the tail of `unsafe`, the tail of the body, and a discarded expression statement (`T::register();`).
- **The static phase** (owner Q2, D3): everything that does not involve a type known per call is checked once, before any call, exactly as today, so errors in a factory that is never called are still reported. In particular:
  - `E0006` for an unknown left name and `E0007` for a left side whose static type is not `Type` ([§2](#2-left-sides));
  - the uncalled-path `E0023` (`Memoize(T::Make)`, `T::Make` as a value, owner D7) and the `E0023` for the anonymous `Self` in field types and headers;
  - the arguments' own errors (`T::f(missing())` reports `E0005` for `missing` once);
  - `E0040` for a call through a binding whose type is statically known, and `E0055` ([§12](#12-the-naming-convention));
  - every error of code that does not touch a value known per call.
- **The per-call phase** (owner Q2, Q5): the lookup of each dependent path and every check point run when the function runs, in execution order. Their failures are program errors of the evaluation that runs the function, with call-stack labels ([§9](#9-reporting)).
- **"Checked once" is amended, not dropped** (owner Q2, Q6): decision 0022 §1 now reads "type-checked once, before any call, except for the check points of values known per call, which are checked per call". There is still one check and **one BIR per function**; nothing is instantiated per argument ([Alternatives](#alternatives)).
- **A function that is never called reports nothing of its per-call phase** (owner Q8): its lookups and check points never run. Its static errors are reported as today.

### 4. The type "known per call"

(owner Q5)

- **A semantic type of its own**, not an error type: it reports nothing, it is not "already reported", and a function whose body contains it does **not** count as having errors (decision 0010 §6 is unchanged for it). It exists only in the bodies of compile-time-only functions.
- **Where it arises:** it is the type of a dependent path call ([§2](#2-left-sides)).
- **How it propagates:** it passes, without a check, through
  - a `comptime let` binding initialized with it (`comptime let k = T::size();` gives `k` the type known per call);
  - the operand of `comptime` and the tail of an `unsafe` block;
  - the left side of a chain (`T::Make()::Get()`: the left is checked, [§5](#5-operations); the result is known per call again).

  A call whose callee is known per call is a static `E0011` for now ([§5](#5-operations), owner review A), so its result has the error type, not the type known per call.
- **Check points:** wherever a static check would compare a type known per call with another type or form, type checking records a check point: the **expected type or form** and the **use site** (the span the static diagnostic would label). The kinds are listed in [§5](#5-operations).
- **No check point** for a discarded statement (`T::register();`), a binding initializer, a `comptime` operand or an `unsafe` tail: these accept every type statically, so they accept every type per call (owner Q5, Q7).
- **Everything else is static:** an expression that does not touch the type is checked once, as today, also when it stands next to one that does (`field_count(T)` in the same body is `I32`, statically).

### 5. Operations

(owner Q7) **General rule: each operation checks per call exactly what it checks statically, with the same code.** The table lists the operations of the language as it stands (it has no operators, no field access and no methods yet; [decision 0020 §8](0020-classes-and-type-values.md#8-paths)).

| Operation on a value known per call | Checked per call | Code | Static counterpart |
| --- | --- | --- | --- |
| argument of a function, a static function or an intrinsic | the parameter's type | `E0012` | decision 0017 §2, 0015 §10 |
| argument of a memoized factory | the parameter's type; the key must be a `Type` or an `I32`, as today | `E0012` | decision 0022 §8 |
| argument of another dependent path call | the callee's parameter count and types, once the callee is known ([§8](#8-bir-and-the-interpreter)) | `E0010`, `E0012` | decision 0020 §8 |
| a type position (a field type or header type of an anonymous class) | the value is a `Type` | `E0007` | decision 0020 §7 |
| the left side of `::` (a chain) | the value is a `Type` | `E0007` | decision 0020 §8 |
| a splice `$(…)` | the value can be spliced | `E0057` | decision 0021 §6 |
| the tail of the body | the declared return type | `E0012` | as today ([development §6.1](../architecture/development.md#61-diagnostic-codes)) |
| the callee of a call | not checked per call: a static `E0011` for now (see below) | `E0011` | decision 0020 §15 |
| a `comptime let` initializer, a `comptime` operand, an `unsafe` tail, a discarded statement | nothing | — | — |

- **Callees** (owner review A, replacing the per-call callee rule of Q7): a call whose callee is known per call (`comptime let K = T::Pick(); K(I32)`, or `T::Pick()(I32)`) is reported **statically, once, as `E0011`**, ``a value that is known per call is not a function`` (initial wording), labeled on the callee, with the note ``no function can return a function yet``. Q7 would have checked per call whether the value holds a memoized factory; but no return type can name a memoized factory (a type position must give a `Type`), so such a check could never succeed. The record that introduces function-typed return values restores the per-call check of callees. `E0040` is not reported for such a callee, since `E0011` explains it; a call through a binding whose type is statically known stays `E0040` (decision 0009 §8), except a binding of a memoized factory (decision 0022 §8).
- **Future operations** (owner Q7): operators, field access and methods follow this rule when they are introduced, unless their own record says otherwise.

### 6. What a lookup sees

(owner Q3, D5)

- **A declared class is seen as it stands** ([decision 0021 §10](0021-reflection.md#10-the-state-of-a-partially-built-class), the sequential rule): its written members up to its first unfinished block, plus committed injections and, during a run, that run's injections. A missing static function is **`E0059`**; while the class is incomplete (until its event "class complete", [decision 0026 §6](0026-initialization-hooks-and-edit-ownership.md#6-the-event-class-complete)) the message says "so far" (development §6, the #337 rule: wording names the actual state).
- **A created type is seen only when it is complete**: its static functions are those of decision 0022 §6, and their `FuncId`s come from the registry of created functions (`instance.rs`, owner D6).
- **A type that is still being created** (owner Q3): `Wrap(Self)` inside a class expression, where `Wrap` looks up `T::Make()`, is `E0059` at evaluation with the note ``class `class@3:5` is still being created; its static functions can be called once it is complete`` (initial wording). Decision 0022 §3, "Seen from outside", stays true: no code outside the creation sees a partial type.
- **A built-in type** has no static functions: `E0059`, ``type `I32` has no static functions``, per call, as statically.
- **A field of that name** gets the note `` `x` is a field of `Point`, not a static function `` per call, as statically.
- **The class is carried with the failure** (owner D5): the per-call `E0059` carries the class it looked in, so that the kept-diagnostic hints of [decision 0021 §14](0021-reflection.md#14-names-that-are-not-introduced-yet) ("written after the block", "injected by a later block", with their helps) can be rendered for it, as they are for the static `E0059`.

### 7. Modules

(owner Q4) Decision 0025 applies unchanged.

- **Qualified left sides are static:** `shapes::Point::Make()` is resolved as if imported (0025 §7) and checked once (implemented by #389).
- **No member access control** (0025 §8): `T::Make()` on a class of another module that is not exported is valid; a `Type` value is not exposure.
- **A lookup is a request** into the class's module (0025 §14 and its table in §15): a module that is NotStarted is constructed first, inside the host call; one that is Processing closes a cycle, **`E0041`** extended, with the lookup's step in the chain.
- **Messages** name a class of another module by its path, `` no static function `Make` in class `shapes::Hidden` `` (0025 §7, R9.14).

### 8. BIR and the interpreter

(owner Q6, D4, D9) The checks run in BIR, executed by the interpreter. Each function still has **one BIR**.

- **A per-call IR type** (illustrative spelling `PerCall`): the IR type of a local or operand whose value is known per call. Interpreter values already carry their type, so a value in such a local keeps its tag.
- **`PathCall`**, a new terminator (following `TerminatorKind::Class`): it holds the path (the name after `::` and its span), the left operand (a `Type`), the arguments, a per-call destination and the target block.
  - The interpreter asks the host to **look up the static function** on the left value (a new host method, decision 0010 §4: "each later operation becomes a method of its own"). The host serves [§6](#6-what-a-lookup-sees) and [§7](#7-modules): it returns the callee's `FuncId` or refuses with the diagnostic of `E0059` (or a cycle, a cancellation, an abandonment, as for other requests).
  - The interpreter then requests the callee's BIR as for `Call` and **checks the argument count and the argument types against the callee's parameters as program errors** (`E0010`, `E0012`), for this terminator only. Then it pushes the callee's frame.
  - **One step per lookup** (owner D4): the lookup costs one interpreter step and adds no nesting level; the callee's frame counts toward the call-depth limit, and the step and depth budgets are those of the evaluation.
- **`Check`** (illustrative spelling), one at each check point: it takes a per-call operand and the expected IR type or form, and assigns the value to a local of the expected type if it matches. The interpreter compares the value's tag itself, as it does for `same_type` (decision 0021 §1), and otherwise stops with a new error kind (illustrative `EvaluationErrorKind::Mismatch { check, found }`) that sema renders from the check point ([§9](#9-reporting)).
- **Validation** (owner review C): a per-call operand may appear only as the operand of `Check`, as an argument or the destination of `PathCall`, and in assignments between per-call locals. (A per-call callee cannot arise while it is a static `E0011`.)
- **Internal errors stay** (owner Q6): every other violated assumption of the interpreter (decision 0010 §8: a local read before assignment, a stored value of the wrong type, a callee that is not a function value, a wrong argument count on `Call`) stays an internal error. Only `PathCall` and `Check` turn a mismatch into a program error.
- **Codegen** (owner Q6): the new forms are lowered as **traps**, like `Class`; compile-time-only functions never run natively (decision 0016 §2).
- **Dumps** (owner D9): `dump bir` prints the new forms in spellings chosen by the implementing task and reviewed in snapshots, for example `%2 = path_call copy %0::Make() -> bb2` and `%3 = check copy %2 as Type (type position 3:20)`.
- **Lowering:** a dependent path call lowers to a `PathCall`; each check point to a `Check` before the use; a chain to `Check` (`E0007`) of the left, then `PathCall`. A function whose body has no dependent paths gets exactly the BIR it gets today.

### 9. Reporting

(owner Q8, D5)

- **Once per failing evaluation:** an evaluation is a unit run (a site, a block's run), a hook run per class, or a memo miss. It **stops at its first failing check**, so it reports one diagnostic. Two evaluations that fail the same way report twice, each with its own labels; there is no deduplication.
- **The diagnostic** has
  - the **static code** of the failed check ([§5](#5-operations)), with the message the static check would give;
  - the **primary label at the use site**, where the static check would put it: the argument, the type position, the tail, the left side of `::`, the name after `::` for `E0059`;
  - a **secondary label on the dependent expression naming what was found** in this call: ``T::size()` returns `I32` here (`T` is `Point`)``, or, for `E0059`, `` `T` is `Point` here `` on the left side (initial wordings; a class of another module by its path);
  - then the **call-stack labels** of decision 0010 §8 (at most 8, collapsed), and the **site label** "evaluated at compile time here", or the block's labels, or the hook labels of decision 0026 §9 ([§11](#11-runtime-functions-and-hooks)).
- **A callee with errors** fails silently (`HasErrors`, decision 0010 §6), as for every call: its errors are already reported.
- **Kept diagnostics** (owner D5): a per-call `E0059` in a block's or field type's evaluation is kept and rendered with the hints of decision 0021 §14, using the class it carries.
- **A function that is never called reports nothing** of its per-call phase ([§3](#3-positions-and-two-phase-checking)).

### 10. Memoize, creations and dependency tracking

(owner Q9, D6, D7) **No new caches.**

- **Part of the evaluation:** per-call checks and lookups belong to the evaluation that runs them. They are not units, own no creations (decision 0022 §7: calls of compile-time-only functions are not units) and have no cache of their own.
- **Creations:** a check that fails while a type is being created fails the creation, which logs nothing (decision 0022 §3).
- **`Memoize`:** a memo miss caches a per-call failure like any failure, and reports it once (decision 0022 §8), the "so far" `E0059` included: the entry is fixed for the input revision, as reflection in a miss already is. `E0044` and cancellation stay uncached.
- **`Memoize(T::Make)` stays `E0023`** (owner D7): a path that is not called (decision 0022 §8, #338).
- **Static functions of created types** found by a lookup count as **requested** (decision 0022 §6): their bodies are checked for that type then. Lowering is unchanged: only those reachable at runtime from `main` are part of the program (owner D6).
- **Dependency tracking** ([decision 0027 §3](0027-dependency-tracking-and-invalidation.md#3-which-results-record-dependencies)): the result of an evaluation that made a lookup records
  - the **member slot** (class, name) it looked up, **found or not**, for a declared class of a module that is not Finalized;
  - the class's **completeness key** when the "so far" wording was used;
  - the callee's **signature** result and its **BIR**, as for every function the evaluation called.

  Lookups on created types and on classes of Finalized modules record nothing (0027 §2, §8). The factory's own static check and BIR depend on no lookup. Check points read nothing.

### 11. Runtime functions and hooks

(owner Q10)

- **Runtime functions are unchanged:** values known per call arise only in compile-time-only bodies, compile-time-only static functions included. In a function that is not compile-time-only, the left side of `::` is a site evaluated before checking (decision 0020 §8, "Evaluation of the left side"), and a runtime parameter on the left stays **`E0054`**.
- **Hook handlers** (`(T: Type) ~> Unit`, decision 0026 §4) are compile-time-only, so `T::f()` is valid in them, as a statement (`T::register();`) and in every other position. The sentence "`T::f` paths stay unsupported" of decision 0026 §8 is struck.
- **A per-call failure in a hook run** follows [decision 0026 §9](0026-initialization-hooks-and-edit-ownership.md#9-names-and-reports-of-hook-runs): one diagnostic per class, the **primary label on the class's name** (``this class is complete here; the hook `derive::add_tag` runs for it``), "registered here" on the registration's argument, the **check's own label as a secondary label** (with the label naming what was found, [§9](#9-reporting)), then the call-stack labels. The run rolls back its own injections.

### 12. The naming convention

(owner Q11) `E0055` (decision 0020 §10) for a binding whose type is known per call:

- **The case is inferred from the callee's name** and checked **once, statically**: a binding initialized by a dependent path call must have the case of the **path's last segment**. `comptime let X = T::Get();` and `comptime let n = T::get();` are valid; `comptime let x = T::Get();` is `E0055`, ``binding `x` must start with an uppercase letter``, with the note `` `x` holds the result of `T::Get`, whose name starts with an uppercase letter `` (initial wording) and the help ``rename it to `X` ``. The callee's own declaration already obeys `E0055` (an uppercase static function returns `Type`), so the inferred case matches the value whenever the lookup succeeds.
- **A caseless callee name** (its first character that is not `_` has no case) satisfies both rules, so the binding is not checked.
- **A binding initialized from another per-call binding** inherits that binding's case: `comptime let Y = X;` must be uppercase, `comptime let m = n;` lowercase.
- **Pass-through forms** (owner review B): an initializer that is `comptime e` or an `unsafe` block whose tail is `e` decides as `e` does: `comptime let X = comptime T::Get();` is uppercase.
- **No callee name** (owner review B): a binding whose value is known per call but has no path segment to take the case from is not checked. While a callee known per call is a static `E0011` ([§5](#5-operations)), this cannot arise.
- **Nothing is checked per call.**

### 13. Headers and the IDE

- **Headers are unchanged** (owner D2): parameter names stay invisible in the types of their own header (decision 0020 §7), so `function Make(T: Type) ~> T::Make()` is `E0006` for `T`; there are no dependent signatures. Headers of the static functions of anonymous classes see the enclosing parameters (decision 0022 §4) and are evaluated at creation, so `T::Make()` there is a type position of [§5](#5-operations).
- **Hover** (owner D8): the type of a binding or expression known per call is shown as `known per call` ([decision 0028 §8](0028-ide-semantic-services.md#8-hover)).
- **Go-to-definition and hover on the name after `::` of a dependent path** (owner D8) give nothing: the function is known only per call, and the constructed program's analysis has no single answer.

### 14. Factory composition

(owner D10) **Defined and covered.**

- **Definition:** factory composition is a factory that builds its result from what a type argument provides, through the argument's static functions:
  - returning another factory's result, `function Pass(T: Type) ~> Type { T::Make() }`;
  - using it in its class, `function Wrap(T: Type) ~> Type { class { inner: T::Make(); } }`;
  - chaining, `function Inner(T: Type) ~> Type { T::Make()::Make() }`.
- **Covered** by [§2](#2-left-sides)–[§5](#5-operations): the tail of `Pass` is a check point (`E0012` against `Type`), the field type of `Wrap` one (`E0007`), and the chain checks its left side (`E0007`).
- **Composition through declared factories** (`Box(Box(T))`, `Memoize(Box)(Pair(T, T))`) needed no lookup and already worked (decision 0022); it is unchanged.
- With this record, the deferred item "#359 and factory composition" of decision 0024 §13 is decided.

### 15. Tests

(owner Q12) The full set:

- **Fixtures** (`tests/factories/`): positive, a field type `T::Make()`; a binding; `T::register();` as a statement; an argument (`field_count(T::Make())`); a chain; the tail against `~> Type` (factory composition); a binding and a call on the left. Negative, one per per-call code: `E0059` worded "so far" and "still being created", `E0010`, `E0012` (argument and tail), `E0007` (type position and left of `::`), `E0057`; the static `E0007` for a left side that is not a `Type`; the static `E0011` for a callee known per call; `E0055` per [§12](#12-the-naming-convention); two calls that fail differently.
- **Updated:** `tests/factories/parameter-dependent-path` (`comptime T::get()` in a function that is never called: no diagnostic) and `crates/backseat-sema/tests/paths.rs` (the `E0023` cases for `T::get();`, `U::get();` and `Pick(Inner)::get();`). The snapshots are reviewed as behavior changes. `tests/factories/anonymous-self-in-field-type` is unchanged.
- **`backseat-sema` tests:** the labels, including "`T` is `Point`"; a type known per call causes no cascade and no `HasErrors`; a memo failure reported once; a creation that fails a check and logs nothing; a hook report per class; a per-call `E0059` kept with its hint; a 0027 counter test: injecting the looked-up function discards the failed value, and an unrelated injection does not.
- **A project fixture:** `T` is a non-exported class of another module (a request), and one with a cycle (`E0041`).
- **`backseat-ir`:** validator tests for the per-call type, `Check` and `PathCall`. **`backseat-interpreter`:** tests with the test host: a mismatch at `Check` and `PathCall` is a program error, a mismatch at `Call` stays internal.
- **Snapshots:** `dump bir` and `dump llvm-ir` with the new forms (traps in LLVM IR).

### 16. Slice plan

(owner Q13) Record 0029 is accepted on its own and implemented as **its own slice after Milestone 3c, before Milestone 4** ([roadmap §5.4](../architecture/roadmap.md#54-parameter-dependent-paths-after-milestone-3c)), in two tasks. Each adds its tests and documentation, and every bug fix a regression test.

1. **IR and interpreter:** the per-call IR type, `Check`, `PathCall`, validation, the dump, the codegen traps, the new error kind and the host method, tested with the test host ([§8](#8-bir-and-the-interpreter)). No sema change.
2. **Two-phase checking in sema** (after task 1; needs [#390](https://github.com/mgerhold/backseat/issues/390), the scheduler, and [#408](https://github.com/mgerhold/backseat/issues/408), dependency tracking): the type known per call and check points ([§4](#4-the-type-known-per-call)); lowering to `PathCall` and `Check`; the host lookup ([§6](#6-what-a-lookup-sees)), also into other modules as a request, where a module that is still being constructed closes a cycle, `E0041` (an evaluation cycle, here across modules) ([§7](#7-modules)); the diagnostics and their labels ([§9](#9-reporting)); `Memoize`, creations and all dependency records of lookups ([§10](#10-memoize-creations-and-dependency-tracking)); hook handlers ([§11](#11-runtime-functions-and-hooks)); `E0055` (the naming convention) ([§12](#12-the-naming-convention)); hover ([§13](#13-headers-and-the-ide)); the removal of rule 39 except for the anonymous `Self` in field types and headers; all fixtures and tests of [§15](#15-tests) outside `backseat-ir` and `backseat-interpreter`, the project fixtures, the hook tests and the counter test included; development §6.1 and the diagnostics table of `backseat-sema`.

There is no third task (owner, 2026-12-27): task 1 waits for Milestone 3c, so the scheduler ([#390](https://github.com/mgerhold/backseat/issues/390)) and dependency tracking ([#408](https://github.com/mgerhold/backseat/issues/408)) are merged before task 2 starts. A separate task for other modules, tracking and hooks would only have added an interim `E0023` (not supported yet) for lookups into other modules and split the dependency records of lookups across two tasks.

The slice adds no criterion to Milestone 3c (decision 0024 §13, owner 11 on #364). Its acceptance criterion: **factory composition works: a factory may call the static functions of its type argument in every position, errors that do not depend on the argument are reported once, and each failing call reports the static code with call-stack labels.**

### 17. Diagnostics

**No new codes** (owner Q7, Q8). Message texts are initial wordings; the code, the stage and the primary label position are what this record decides. Changes:

| Code | Stage | Change | Message | Primary label | Secondary label, note, help | Example |
| --- | --- | --- | --- | --- | --- | --- |
| `E0007` | semantic, type checking (static); evaluation (per call) | a left side of `::` whose static type is not `Type` in a compile-time-only body (instead of `E0023`); per call, a value known per call in a type position or on the left of `::` that is not a `Type` | ``expected a type, found a value of type `I32` `` | the type position or left side | per call: ``T::size()` returns `I32` here (`T` is `Point`)``, call-stack and site labels | `class { x: T::size(); }` |
| `E0010` | semantic, evaluation (per call) | the argument count of a dependent path call | as today | the call | as for `E0007` per call | `T::Make(1)` with `Point::Make()` |
| `E0011` | semantic, type checking (static, once) | a callee known per call, for now (owner review A) | ``a value that is known per call is not a function`` | the callee | note: ``no function can return a function yet`` | `T::Pick()(I32)` |
| `E0012` | semantic, evaluation (per call) | an argument known per call, or the tail, whose type differs from the expected one; an argument of a dependent path call that does not match the callee's parameter | as today | the argument or the tail | as for `E0007` per call | `field_count(T::size())` |
| `E0023` | semantic | narrowed: no longer for parameters, bindings and calls on the left of `::` in compile-time-only bodies; stays for uncalled paths (also `Memoize(T::Make)`) and for the anonymous `Self` in field types and headers | as today | as today | as today | `class { a: Self::Make(); }` |
| `E0040` | — | not reported for a callee whose type is known per call (`E0011` instead) | — | — | — | `comptime let K = T::Pick(); K(I32)` |
| `E0041` | semantic, evaluation | extended: a lookup into a module that is Processing | as decision 0025 §14 | as decision 0025 §14 | the lookup's step in the chain | see [§7](#7-modules) |
| `E0055` | semantic, name resolution (static) | extended: a binding initialized by a dependent path call takes the case of the path's last segment; a copy inherits it | ``binding `x` must start with an uppercase letter`` | the name | note `` `x` holds the result of `T::Get`, whose name starts with an uppercase letter ``; help ``rename it to `X` `` | `comptime let x = T::Get();` |
| `E0057` | semantic, evaluation (per call) | a value known per call spliced that cannot be spliced | as today | the splice | as for `E0007` per call | `` `{ $(T::nothing()) }` `` with `~> Unit` |
| `E0059` | semantic, evaluation (per call) | a dependent path names no static function; "so far" while the class is incomplete; a type still being created | ``no static function `Make` in class `Plain` ``; ``… in class `Point` so far``; ``type `I32` has no static functions`` | the name after `::`: "not a static function of `Plain`" | `` `T` is `Plain` here `` on the left side; the field note; ``class `class@3:5` is still being created; its static functions can be called once it is complete``; the kept hints of decision 0021 §14; call-stack and site labels | see [Examples](#examples) |

In a hook run, every per-call diagnostic takes the shape of decision 0026 §9 ([§11](#11-runtime-functions-and-hooks)).

### 18. Amendments

Each amended document gets a dated note (2026-12-27, by this record, #359, *accepted* 2026-12-27) that names this record and links its section. The texts below are the substance of the notes.

- **[Decision 0010](0010-interpreter-and-host-interface.md)** §4: the host gains a method that looks up a static function on a type value for `PathCall` ([§8](#8-bir-and-the-interpreter)). §8: a mismatch at `PathCall` (argument count and types) and at `Check` is a program error with the static code; every other violated assumption stays an internal error.
- **[Decision 0020](0020-classes-and-type-values.md)** §7 and §8: rule 39 is replaced: in compile-time-only bodies, parameters, bindings, calls and chains on the left of `::` are dependent paths, looked up per call; the anonymous `Self` in field types and headers stays `E0023`; a left side that is not a `Type` is `E0007`; the "Stage of `E0059`" includes the per-call lookup ([§2](#2-left-sides)–[§6](#6-what-a-lookup-sees)). §10: the case of a binding initialized by a dependent path call ([§12](#12-the-naming-convention)). §15: the rows of [§17](#17-diagnostics).
- **[Decision 0022](0022-factories-and-identity.md)** §1: two-phase checking; one BIR per function ([§3](#3-positions-and-two-phase-checking)). §4: "every other left side … stays `E0023`" is replaced by [§2](#2-left-sides). §11: the rows of [§17](#17-diagnostics). Consequences: "paths on anonymous `Self` in compile-time-only functions" is decided for static function bodies (#337) and stays `E0023` in field types and headers.
- **[Decision 0024](0024-milestone-3c-plan.md)** §13: #359 and factory composition are decided by this record and implemented in their own slice after 3c ([§14](#14-factory-composition), [§16](#16-slice-plan)).
- **[Decision 0026](0026-initialization-hooks-and-edit-ownership.md)** §8: "`T::f` paths stay unsupported" is struck; per-call failures in hook runs follow §9 ([§11](#11-runtime-functions-and-hooks)).
- **[Decision 0027](0027-dependency-tracking-and-invalidation.md)** §3: lookups made by the host during an evaluation record their member slot, the completeness key when "so far" is used, and the callee's signature and BIR ([§10](#10-memoize-creations-and-dependency-tracking)).
- **[Decision 0028](0028-ide-semantic-services.md)** §8 and §9: hover shows `known per call`; the name after `::` of a dependent path has no hover and no definition ([§13](#13-headers-and-the-ide)).
- **[Roadmap](../architecture/roadmap.md)** §5.3.3: parameter-dependent paths and factory composition are decided by this record and stay out of 3c; a new §5.4 holds the slice, and §1's table lists it ([§16](#16-slice-plan)).
- **[Development guide](../architecture/development.md)** §6.1 lists the changed descriptions of [§17](#17-diagnostics) when the implementing tasks add them.
- **[Language design record](../language/language-design-decisions.md)** §10: a note that factories may call the static functions of their type parameters, checked per call.

## Examples

Single files unless noted. Positions are one-based line:column.

### A field type that depends on a parameter

```text
class Point {
    function Make() ~> Type { I32 }
}

class Plain {
    x: I32;
}

function Wrap(T: Type) ~> Type {
    class { inner: T::Make(); }
}

function main() ~> I32 {
    comptime field_count(Wrap(Point))
}
```

- **Static phase:** `Wrap`'s body is checked once. `T::Make()` is a dependent path; its type is known per call; the field type is a check point (`Type`, `E0007`). No diagnostic.
- **Per call:** `comptime field_count(Wrap(Point))` runs `Wrap` with `T = Point`. The creation evaluates the field type: `PathCall` looks up `Point::Make`, runs it, and `Check` finds a `Type`. The created type has one field; the exit status is **1**.
- **A failing call:** with `Wrap(Plain)`, the lookup fails: `E0059` at 10:23, ``no static function `Make` in class `Plain` ``, labeled "not a static function of `Plain`", with `` `T` is `Plain` here `` at 10:20, "in `Wrap`, called here" at 14:26 and "evaluated at compile time here" at 14:5. The creation fails and logs nothing.

### Two phases

```text
function Unused(T: Type) ~> Type {
    comptime let n = T::size();
    class { a: missing(); b: T::Make(); }
}
```

`Unused` is never called. `missing` is `E0005` (static phase, reported once); `n` is lowercase like `size` (no `E0055`); `T::size()` and `T::Make()` report nothing, since their lookups never run.

### Positions

```text
function Make(T: Type) ~> Type {
    comptime let n = T::size();              // binding: no check
    T::register();                           // statement: no check
    comptime let c = field_count(T::Make()); // argument: `Type` (E0012)
    comptime let s = `{ $(T::name()) }`;     // splice (E0057)
    comptime let G = T::Make()::Get();       // left of `::`: `Type` (E0007)
    class { x: G; y: T::Make(); }            // type position: `Type` (E0007)
}
```

Each lookup is one `PathCall`; each commented check is one `Check`. For `T = Point` where `Point::size` returns `I32` and `Point::register` returns `Unit`, nothing is checked for them; if `Point::Make` returns `I32`, the call fails at line 4 with `E0012`, ``T::Make()` returns `I32` here (`T` is `Point`)``, and stops there.

### Factory composition

```text
class Point {
    function Make() ~> Type { I32 }
}

function Pass(T: Type) ~> Type { T::Make() }

function main() ~> I32 {
    comptime same_type(Pass(Point), I32)
}
```

The tail of `Pass` is a check point against `Type` (`E0012` per call). The exit status is **1**.

### A type still being created

```text
function Wrap(T: Type) ~> Type { class { x: T::Make(); } }
function Outer() ~> Type {
    class {
        a: Wrap(Self);
        function Make() ~> Type { I32 }
    }
}
```

A call of `Outer` creates `class@3:5`; its field `a` runs `Wrap(Self)`, whose lookup finds a type that is being created: `E0059`, ``no static function `Make` in class `class@3:5` ``, with the note ``class `class@3:5` is still being created; its static functions can be called once it is complete``. Both creations fail and log nothing.

### A hook handler (a project)

```text
// src/derive.bs
export function add_tag(T: Type) ~> Unit {
    inject(T::tokens());
}
```

`inject` expects a `TokenSequence`: its argument is a check point. For a class whose `tokens` returns a token sequence, the hook injects it. For `shapes::Point`, whose `tokens` returns `I32`, the hook run fails: one `E0012` for `Point`, with the primary label ``this class is complete here; the hook `derive::add_tag` runs for it`` on `Point`'s name, "registered here", the check's label ``expected `TokenSequence` `` on the argument and ``T::tokens()` returns `I32` here (`T` is `shapes::Point`)`` as secondary labels, then the call-stack labels. The run rolls back.

### Memoize and "so far"

```text
comptime {
    Memoize(Wrap)(P);
}

class P {
    comptime { }
    function Make() ~> Type { I32 }
}
```

With `Wrap` from the first example: when the block runs, `P` is incomplete and has no `Make` yet (the sequential rule), so the miss fails with `E0059`, ``no static function `Make` in class `P` so far``, kept with the hint of decision 0021 §14. The failed entry is cached for the input revision and reported once (decision 0022 §8); the result records the member slot (`P`, `Make`) and `P`'s completeness key.

### The naming convention

```text
function f(T: Type) ~> I32 {
    comptime let X = T::Get();   // uppercase like `Get`
    comptime let y = T::Get();   // E0055 at 3:18
    comptime let n = T::count(); // lowercase like `count`
    comptime let m = n;          // inherits lowercase
    0
}
```

## Alternatives

The owner chose among options on #359; the alternatives below are the ones not chosen.

- **The template-like model** (the rejected alternative of #359, and Q6(b)): checking and building a compile-time-only function once per argument combination. It stays rejected: it gives a function several BIRs (breaking "one `FuncId`, one BIR", decision 0010 §6) or keyed IDs as for created types, needs a cache and 0027 keys of its own, and makes **every** error of the body depend on which calls happen. The two-phase model accepts "errors depend on which calls happen" only for the checks that depend on a lookup; everything else is still reported once, also in a factory that is never called. Chains (`T::Make()::Get()`) would also force such a pass to alternate with execution.
- **Left sides** (Q1): also the anonymous `Self` in field types with "so far" semantics, as the issue sketched: it conflicts with decision 0022 §3 and with per-(type, site) memoization of created types, which no key would discard (0027 §2). Parameters only: bindings and calls would stay `E0023` for no reason of their own.
- **Positions** (Q2): type positions only, or only positions with a statically expected type: hooks (`T::register();`), bindings and arguments of other dependent calls would stay `E0023`, and the rule would depend on the position.
- **What a lookup sees** (Q3): the static functions appended so far on a type being created needs a rule that discards per-type results when the type completes; `E0023` at evaluation for it would hide that the function exists later.
- **Modules** (Q4): `E0067` for a non-exported class reached through `T` contradicts "a `Type` value is not exposure" (0025 §8); lookups only within the own module would make factories module-bound.
- **Representation** (Q5): reusing the error type with a flag needs an exception at every place that treats it as reported or `HasErrors`; type variables solved by inference are much larger than the rules need.
- **Where checks run** (Q6): a per-call sema pass is the template-like model above; checks in the host only would make every `TypeMismatch` and `ArgumentCount` of the interpreter a program error and weaken the internal-error guarantee of decision 0010 §8 for all BIR.
- **Operations** (Q7): a static `E0023` for per-call callees, or no default rule for future operations, would make "everywhere" stop short.
- **Callees checked per call** (Q7, replaced by owner review A): a check whose only outcome today is `E0011`, reported per failing evaluation instead of once; it returns with function-typed return values.
- **Reporting** (Q8): deduplicating by code and span or by span alone would hide that two calls fail for different arguments.
- **Caching** (Q9): a cache per (function, resolved lookups) fits only the per-call pass; marking such results context-dependent would discard them at every transaction end.
- **Hooks** (Q10): keeping the check's label primary in hook runs deviates from decision 0026 §9; keeping `T::f` unsupported in hooks leaves the 0026 §8 gap open.
- **Naming** (Q11): not checking such bindings (like names whose type has an error) loses the convention where it is cheap to keep; checking per call, always or on the first call, makes a style error depend on which calls happen. The owner chose the static inference of [§12](#12-the-naming-convention).
- **Tests** (Q12): fixtures and snapshots only, or deferring the project fixture, leave rules and crate boundaries untested.
- **Roadmap** (Q13): one task after 3c is large across three crates and two 3c mechanisms; Milestone 6 delays factory composition without a reason.

## Consequences

- **Documents changed with this record:** this record, the book's summary and the dated notes of [§18](#18-amendments).
- **The slice of [§16](#16-slice-plan)** (two tasks, created when this record is accepted and Milestone 3c is closed; task 2 needs #390 and #408).
- **Behavior that changes for existing programs:** paths with a parameter, binding or call on the left in compile-time-only bodies are no longer `E0023`. `tests/factories/parameter-dependent-path` becomes a program without diagnostics (its function is never called), and the `E0023` cases of `paths.rs` change; a non-`Type` left side reports `E0007` instead of `E0023`. Every other program keeps its diagnostics and its BIR.
- **Costs:** compile-time-only bodies can fail per call, so a factory's errors depend in part on its arguments; one new semantic type, one IR type, two IR forms and one host method; the interpreter gains program errors for two forms.
- **Left to later records:** dependent signatures (`~> T::Make()` in a header), dependent paths on a type being created, hover that names the static function per call, function-typed return values (which restore the per-call check of callees, [§5](#5-operations)), operators, field access and methods on values known per call.

## Owner review, 2026-12-27

The owner answered the open points of the draft on PR [#421](https://github.com/mgerhold/backseat/pull/421) and #359 (owner, 2026-12-27):

- **A, callees known per call:** reported **statically, once, as `E0011`**, with the note that no function can return a function yet, since no return type can name a memoized factory and a per-call check could never succeed. This replaces the per-call callee rule of Q7 until function-typed return values exist; the record that introduces them restores per-call checking of callees ([§5](#5-operations), [§17](#17-diagnostics)). `E0040` for calls through bindings is otherwise unchanged.
- **B, `E0055` through pass-through forms:** accepted as proposed. `comptime e` and an `unsafe` tail take their case from `e`; a binding known per call with no callee name to take the case from is not checked, which cannot arise under A ([§12](#12-the-naming-convention)).
- **C, the remaining proposals:** all accepted: the initial wordings ("known per call", the "so far" form of `E0059`, the "still being created" note, the label naming what was found, the `E0055` note), the validator rule of [§8](#8-bir-and-the-interpreter), the acceptance criterion of [§16](#16-slice-plan) and roadmap §5.4, and no milestone number for the slice, which gets a GitHub milestone when its tasks are created.
