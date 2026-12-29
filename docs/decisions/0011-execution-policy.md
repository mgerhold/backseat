# 0011 — Execution policy: budgets and cancellation in Milestone 2

## Status

*Accepted* (approved by the project owner, 2026-12-04). The owner gave preferences in the conversation, before and while drafting, recorded on [#129](https://github.com/mgerhold/backseat/issues/129) as "Owner preferences", "second round" and "third round":
- **While planning Milestone 2** ([#118](https://github.com/mgerhold/backseat/issues/118)): budgets per evaluation, set through the driver API, with no CLI flags.
- **Before drafting:** the default budgets, the budgets of nested evaluations, cancellation and its API, postponing the structural guarantee to Milestone 3, no time limit, and the codes and texts.
- **Second and third rounds:** budgets in tests, the policy as input of the database, collapsing repeated frames in call-stack labels, which amends [decision 0010](0010-interpreter-and-host-interface.md) §8, and the primary label text of the budget errors.

The column "Source" in the overview records where each answer came from.

Amended 2026-12-11 (approved by the project owner): the policy gains a nesting limit of compile-time evaluations, `max_evaluation_nesting`, 64 by default, with the diagnostic `E0044` ([#162](https://github.com/mgerhold/backseat/issues/162), comments "Owner preferences", "Owner preferences, second round" and "Owner preferences, third round"); see [§1](#1-budgets), [§2](#2-configuration) and [§6](#6-diagnostics). It also amends [decision 0010](0010-interpreter-and-host-interface.md) §7, which accepted nesting bounded only by the number of functions.

Amended 2026-12-12 (approved by the project owner, [#136](https://github.com/mgerhold/backseat/issues/136), comment "Owner preferences"): the driver method that sets the policy is `Compilation::set_execution_policy`; see [§2](#2-configuration).

Amended 2026-12-13 (approved by the project owner, [#176](https://github.com/mgerhold/backseat/issues/176), comment "Owner preferences"): editorial correction without a change of the decision: the texts of `E0044` use the singular for one level ("1 level"), as implemented in [#171](https://github.com/mgerhold/backseat/issues/171); see [§6](#6-diagnostics).

Amended 2026-12-14 (approved by the project owner, [#197](https://github.com/mgerhold/backseat/issues/197), comment "Owner preferences"): editorial update without a change of the decision: [decision 0012](0012-milestone-3-slices.md) splits Milestone 3 into three slices, and the references to Milestone 3 in [§1](#1-budgets) and [§4](#4-structural-guarantee) name and link the slice where the referenced item now lives, Milestone 3a for the capability gate and effectful compile-time code. [§7](#7-roadmap-amendment) notes that its deliverable and criterion now belong to Milestone 3a.

Amended 2026-12-14 (by [decision 0014](0014-transactions-and-compile-time-blocks.md), [#200](https://github.com/mgerhold/backseat/issues/200), approved by the project owner 2026-12-15): effectful compile-time blocks of Milestone 3a. Each block's run has the full step budget and call-depth limit; inside it no evaluation is deferred, the block counts as one level of nesting, and "computed once per revision" is read per internal revision ([§1](#1-budgets)). A canceled block rolls back its transaction and runs again from the start in the next analysis of the same revision, and the queries that read the constructed program become cancelable ([§3](#3-cancellation)). The other rules of this record stay valid.

Amended 2026-12-14 (by [decision 0015](0015-capability-gate.md), [#201](https://github.com/mgerhold/backseat/issues/201), approved by the project owner 2026-12-15): the capability gate. The policy gains the grant set `capabilities`, empty by default, set through `Compilation::set_execution_policy`, and the driver gains `Compilation::set_environment` for the environment provider ([§2](#2-configuration)); the structural guarantee is proven by a source scan of the interpreter and the crates linked into it, and requested capabilities are rejected by the gate ([§4](#4-structural-guarantee)); the environment is an input, recorded once per revision ([§5](#5-determinism)); the criterion moved to Milestone 3a is met as described in decision 0015 §5 ([§7](#7-roadmap-amendment)). The other rules of this record stay valid.

Amended 2026-12-22 (by [decision 0022](0022-factories-and-identity.md), [#321](https://github.com/mgerhold/backseat/issues/321), approved by the project owner 2026-12-22): a `Memoize` miss is a nested evaluation with its own budgets and counts as one level of the nesting height; a miss abandoned by the deferral records nothing, and a failure from the nesting limit or a cancellation is not cached ([§1](#1-budgets); [decision 0022 §8](0022-factories-and-identity.md#8-memoize)). The other rules of this record stay valid.

Amended 2026-12-25 (by [#373](https://github.com/mgerhold/backseat/issues/373), approved by the project owner in the review of [PR #376](https://github.com/mgerhold/backseat/pull/376)): the help of `E0042` reads "this may be endless recursion or a very long computation", because the language has no loops yet; it is revisited when loops are added ([§6](#6-diagnostics)).

Amended 2026-12-25 (by [decision 0025](0025-modules-imports-and-the-scheduler.md), [#371](https://github.com/mgerhold/backseat/issues/371), *accepted* 2026-12-27): the active stack continues across modules: a module constructed on demand inside a request counts each of its blocks as one level of `max_evaluation_nesting`, and `E0044`'s chain names the modules ([§1](#1-budgets); [decision 0025 §14](0025-modules-imports-and-the-scheduler.md#14-the-scheduler)).

Amended 2026-12-27 (by [decision 0026](0026-initialization-hooks-and-edit-ownership.md), [#377](https://github.com/mgerhold/backseat/issues/377), *accepted* 2026-12-27): each hook run starts with fresh budgets and counts as one level of the nesting limit, like a block's run ([§1](#1-budgets); [decision 0026 §7](0026-initialization-hooks-and-edit-ownership.md#7-hook-runs)). The other rules of this record stay valid.

Amended 2026-12-29 (by [decision 0034](0034-transformers-and-expansion.md), [#481](https://github.com/mgerhold/backseat/issues/481), *accepted* 2026-12-29): a transformer run of Milestone 4 is an evaluation with a call-depth limit of its own; **all runs of one outermost operator use share one step budget**, so an expansion whose output doubles ends with `E0042` (the step budget exceeded); expansions nest at most 256 levels, beyond which `E0025` (an expression nested too deeply) is reported at the outermost use; a run that starts during another evaluation counts as one level of the nesting limit (`E0044`) ([§1](#1-budgets), [§6](#6-diagnostics); [decision 0034 §5](0034-transformers-and-expansion.md#5-transformer-runs), [decision 0034 §6](0034-transformers-and-expansion.md#6-limits)). The other rules of this record stay valid.

## Context

[Roadmap §4](../architecture/roadmap.md#4-milestone-2--compile-time-execution) asks for a minimal execution policy, instruction and call-depth budgets, and cancellation hooks suitable for IDE use. One of its acceptance criteria is that nonterminating evaluation is bounded by the configured budget and reports a recoverable diagnostic.

[Architecture §12](../architecture/architecture.md#12-shared-tooling-diagnostics-and-execution-policy) proposes that IDE analysis runs compile-time code with bounded resources, that limits and cancellation come with the interpreter, and that an incomplete result is preferable to a frozen editor.

[Decision 0010](0010-interpreter-and-host-interface.md) defines the interpreter:
- One **step** is one executed BIR statement or terminator (§3).
- **Evaluations nest:** a function called at compile time may need its own evaluations (§7). Results are memoized per site and revision (§5).
- **Errors** carry the stack of frames, innermost first, and the failing call is the innermost entry (#130).
- **Call-stack labels:** program errors show at most 8 of them (§8).

It left the budgets, cancellation and their diagnostics to this record.

Milestone 2 has no loops and no branches. Every call graph is a chain, so any recursion is endless and the call-depth limit catches it quickly. The default step budget can't be reached at all (see the examples).

## Decision

### Overview

| # | Question | Rule | Source |
| --- | --- | --- | --- |
| 1 | Budgets | 10 000 000 steps and a call depth of 1024 per evaluation; a nested evaluation has its own budgets; at most 64 levels of nested evaluations (amendment) | owner (planning: per evaluation; before drafting: values, nesting; #162: nesting limit) |
| 2 | Configuration | `ExecutionPolicy` as input of the database, set through the driver API; tests use the same API; fixtures use the defaults | owner (planning: driver API, no CLI flags; second round: tests, input) |
| 3 | Cancellation | a shared flag checked before every step; queries that can evaluate return `Result<_, Canceled>`; nothing canceled is memoized | owner (before drafting) |
| 4 | Structural guarantee | the host trait offers no external operation; the proof and the capability criterion move to Milestone 3 | owner (before drafting: postponed) |
| 5 | Determinism | no time limit, no clock, no host layout | owner (before drafting: no time limit), proposed (details) |
| 6 | Diagnostics | `E0042` (steps) and `E0043` (call depth) with a cause hint; repeated frames collapse into one label; `E0044` (nesting, amendment) | owner (before drafting: codes, texts; third round: collapsing, primary label; #162: `E0044`) |
| 7 | Roadmap | criterion 5 of Milestone 2 moves to Milestone 3 | owner (planning: amendment; before drafting: whole criterion) |

### 1. Budgets

- **Step budget:** 10 000 000 steps per evaluation by default (owner). At the roughly 50–200 million steps per second of a simple interpreter, a runaway evaluation fails within about a tenth of a second, which is acceptable in an editor and leaves room for substantial computation.
- **Call-depth limit:** 1024 frames per evaluation by default (owner), counting the entry frame. A call that would push frame 1025 fails. Frames are heap data (decision 0010 §3), so the limit protects against endless recursion, not against a Rust stack overflow.
- **Per evaluation** (owner, planning): every evaluation (decision 0010 §5) and every run of `Database::interpret` starts with the full budgets.
- **Nested evaluations** (owner): an evaluation that runs inside a host call of an outer evaluation (decision 0010 §7) gets its own fresh budgets, and its steps don't count against the outer evaluation. Its result is memoized and shared, so it must not depend on which evaluation happened to trigger it first. The work of one top-level evaluation is bounded by the budgets times the number of evaluation sites in the file, because each site is evaluated at most once per revision.
- **Nesting limit** (owner, amendment of 2026-12-11, #162): a nested evaluation is Rust recursion (decision 0010 §7), which overflowed a 2 MiB thread in a debug build at about 300 levels. The policy limits it:
  - **Rule: nesting height.** The *height* of an evaluation is the number of evaluations on its longest chain of nested evaluations, itself included. An evaluation fails if its height exceeds `max_evaluation_nesting` (default 64). The height is a property of the site, so the result doesn't depend on which query starts first (Nested evaluations above). With N = 1, a single `comptime f()` of an `f` without compile-time code is fine; with 0, every evaluation fails without running.
  - **Exactly one site per chain fails.** With N = 64 and a chain `f0 → … → f70` in which every function evaluates the next one at compile time and `f70` has compile-time code of its own, the site in `f6` fails, the one 65 levels above the bottom of the chain. The evaluations below it succeed; the ones above it need a function with errors and are not performed, so there is no cascade.
  - **Mechanism** (owner, second round): every memoized result is stored with its height, in the journal that rolls back abandoned work (#159). Sema checks the limit when it starts a nested evaluation: the active stack holds at most N evaluations. When it is full, the stacked evaluations are abandoned without memoizing them, the blocked site is evaluated from an empty stack through a worklist of deferred sites, and the original query is retried. An evaluation fails when the host serves it a function whose memoized height is at least N; it stops at the first such function. Abandoned runs are repeated, but every site's result is computed and memoized once per revision; for Milestone 2, this is how "evaluated exactly once" (decision 0009 §9) is read (owner, third round). Effectful evaluation ([Milestone 3a](../architecture/roadmap.md#51-milestone-3a--injection-transactions-and-the-capability-gate)) must not be repeated, so deferral has to be revisited there: effects are scheduled actions, not memoized queries ([architecture §6](../architecture/architecture.md#6-semantic-state-management)). The host stops a run with `HostError::Abandoned` (decision 0010 §4), not with `Canceled`.
  - *Milestone 3a:* [decision 0014](0014-transactions-and-compile-time-blocks.md) §3 and §4 revisit the deferral for effectful code. A compile-time block's run starts with the full budgets, and the helpers it calls count against them; it is a root of the active stack and counts as one level. Inside it, an evaluation that would start on a full stack fails with `E0044` instead of being deferred, so the block is never abandoned or repeated for the nesting limit. Results memoized in a transaction are discarded with it, so "computed and memoized once per revision" is read per internal revision.
  - **Cycles longer than N** can't close on the capped stack. They are reported once as `E0044` on the cycle member that comes first in source order, the same normalization as for `E0041` (decision 0010 §7). The other members fail without a diagnostic of their own, and evaluations that only call into the cycle are not performed. A cycle of at most N evaluations is reported as `E0041`.
  - The interpreter ignores the limit; it only bounds sema's nesting. `Database::interpret` is not an evaluation, so the limit doesn't apply to its run, only to the evaluations it triggers.
  - *Amended 2026-12-28* (owner, [#470](https://github.com/mgerhold/backseat/issues/470)): the limit alone does not make the nesting fit every thread, since the frames of one level grow with the compiler. Sema grows the stack on demand at each level of nesting (the crate `stacker`): every run of the interpreter starts with a check, and one that would start with less than a red zone of 1 MiB left runs on a new stack segment of 4 MiB. So nesting up to the limit ends in `E0044` (an evaluation nested too deeply), never in a stack overflow, on the CLI's main thread, the language server's worker threads and test threads alike, without explicit thread stack sizes. The budget is documented in `backseat-sema`'s compile-time evaluation ("Stack").
- **Order of checks before each step:** first cancellation (§3), then the step budget. The depth check happens when a call is about to push a frame.
- **Errors:** the interpreter's `EvaluationErrorKind` gains `StepBudgetExhausted { budget: u64 }`, `CallDepthExceeded { limit: u32 }` and `Canceled`. The stack follows decision 0010 §8 and #130: for the depth error, the innermost entry is the call that would exceed the limit.

### 2. Configuration

- **Type:** `ExecutionPolicy`, defined in `backseat-interpreter` and re-exported by `backseat-sema`. It is the new parameter of `evaluate` (decision 0010 §3), added by [#131](https://github.com/mgerhold/backseat/issues/131):

  ```rust
  pub struct ExecutionPolicy {
      pub max_steps: u64,           // default 10_000_000
      pub max_call_depth: u32,      // default 1024
      pub max_evaluation_nesting: u32, // default 64 (amendment, #162)
      pub cancellation: CancellationFlag,
  }
  ```

  `ExecutionPolicy::default()` has the defaults and a fresh flag.
  - *Milestone 3a:* [decision 0015](0015-capability-gate.md) §1 adds the field `capabilities: BTreeSet<Capability>`, the capabilities granted to compile-time code, empty by default; `Capability` (`ReadEnv(String)`, provisional) is defined next to the policy and re-exported by sema and the driver.
- **Input of the database** (owner): `Database::new` uses the default policy. `Database::set_execution_policy` replaces it, increments the revision and discards all derived results, like `set_input`, because evaluation results and their diagnostics depend on the budgets. The cancellation flag is shared, not compared: canceling through it changes no revision (§3).
- **Driver API** (owner, planning): the driver lets its callers set the policy for a compilation; `check`, `build` and `dump` use the same defaults. There are no CLI flags in Milestone 2. The exact driver method is part of [#136](https://github.com/mgerhold/backseat/issues/136).
  - *Amended 2026-12-12 (owner, #136):* `Compilation::set_execution_policy(&mut self, ExecutionPolicy)` forwards to `Database::set_execution_policy`, so it starts a new revision. `Compilation::load` uses the default policy, and the CLI is unchanged. The driver re-exports `ExecutionPolicy` and `CancellationFlag`, so its callers don't depend on `backseat-sema`. A canceled analysis stays the driver's internal error `E0034` (#159).
  - *Milestone 3a:* [decision 0015](0015-capability-gate.md) §9: grants are set through `set_execution_policy` only, with no new method for grants and no CLI flag. `Compilation::set_environment` sets the environment provider (by default the process environment), and `Database::set_environment` starts a new revision like `set_execution_policy`.
- **Tests** (owner):
  - Rust tests in sema and the driver set a small policy through the same API, for example a step budget of 100 to reach `E0042` with a chain of calls (see the examples), or a small nesting limit to reach `E0044`.
  - Program fixtures (`tests/comptime/`) always run with the defaults. `E0043` is reachable there through endless recursion; `E0042` is tested only in Rust tests.
  - The fixture format of [decision 0002](0002-test-fixture-conventions.md) doesn't change.
  - *Milestone 3a:* Rust tests grant capabilities and pass a fixed environment through the same API; program fixtures run with the default policy, so they show denied capabilities only ([decision 0015](0015-capability-gate.md) §9).

### 3. Cancellation

- **Hook** (owner): `CancellationFlag` wraps a shared `Arc<AtomicBool>`. Cloning it shares the flag.
  - It has `cancel()`, `is_canceled()` and `reset()`.
  - The interpreter checks the flag **before every step** (a relaxed atomic load, negligible next to the step). Sema checks it before starting each evaluation, including nested ones.
  - Cancellation therefore takes effect within one step.
- **Result** (owner): the interpreter stops with `EvaluationErrorKind::Canceled`. Sema queries that can evaluate return `Result<_, Canceled>`; the queries that don't evaluate keep their signatures:

  | Query | New result |
  | --- | --- |
  | `diagnostics`, `semantic_diagnostics` | `Result<&[Diagnostic], Canceled>` |
  | `has_errors` | `Result<bool, Canceled>` |
  | `bir` | `Result<CheckedBir, Canceled>` |
  | `function_bir` | `Result<CheckedFunctionBir, Canceled>` |
  | `comptime_value` | `Result<Option<Result<Value, EvaluationFailure>>, Canceled>` |
  | `interpret` | `Result<Result<Value, InterpretError>, Canceled>` |
  | `evaluation_units` (#142) | `Result<Vec<(String, Rc<Function>)>, Canceled>` |

  `Canceled` is a unit error type in `backseat-sema` (`thiserror`, "the analysis was canceled").
- **Nothing canceled is memoized:** a result that depends on a canceled evaluation is not stored. This covers the evaluation itself, the BIR of the function containing it, the diagnostics and every result in between. After the caller resets the flag, the same query recomputes, and the results that were memoized before cancellation stay valid.
- *Milestone 3a:* [decision 0014](0014-transactions-and-compile-time-blocks.md) §4 and §6: a canceled compile-time block rolls back its transaction and records no outcome; earlier blocks stay committed, and the next analysis of the same revision runs the canceled block and the later ones again from the start. Every query that reads the constructed program can run blocks, so it returns `Result<_, Canceled>`: `declared_functions`, `lookup`, `resolve_name`, `resolve_type`, `function_signature`, `function_of`, `type_of` and `entry_point_diagnostics` join the table above, with the new `program` and `block_outcomes`.
- **Who cancels:** the owner of the flag, typically the IDE when a newer document version arrives. In Milestone 2 nothing cancels: the CLI never sets the flag, and the driver treats a `Canceled` result as an internal error. Cancellation is **not a diagnostic** and has no code.

### 4. Structural guarantee

- The interpreter performs no external operation, and its host trait (decision 0010 §4) offers none: the only operation is `function`. Decision 0010 §4 also names where the capability gate of [Milestone 3a](../architecture/roadmap.md#51-milestone-3a--injection-transactions-and-the-capability-gate) attaches: a check inside the host and an error kind `HostError::Denied`.
- **Postponed** (owner): proving the guarantee with a test (for example a scan of the interpreter's sources for `std::fs`, `std::net`, `std::process`, `std::env` and `std::time`), and the rejection of requested capabilities, move to Milestone 3 together with the **whole capability criterion** (§7). The dependency test of #130, which keeps `backseat-sema`, the AST, the syntax and LLVM out of the interpreter's dependency tree, stays.
- *Milestone 3a:* [decision 0015](0015-capability-gate.md) §7 proves the guarantee with an integration test of `backseat-interpreter` that scans the sources of the interpreter and of every non-proc-macro package linked into it for `std::fs`, `std::net`, `std::process`, `std::env` and `std::time` (and further forms), and checks an allowlist of those packages; `clippy.toml` is unchanged. §4 and §5 reject requested capabilities through the gate, and unsupported or misused intrinsics statically.

### 5. Determinism

- **No wall-clock time limit** (owner). The interpreter never reads the clock, and budgets count steps and frames only. The same program and policy produce the same result on every machine and under any load.
- The interpreter uses no host layout or endianness (decision 0010 §2) and no randomness. The order of evaluations is deterministic (decision 0010 §6).
- Cancellation is the only nondeterministic input. It never produces a memoized result or a diagnostic (§3).
- *Milestone 3a:* environment variables read by granted capabilities are an input of the database through its environment provider, like the source text, and each is read at most once per revision ([decision 0015](0015-capability-gate.md) §6); this keeps cancellation the only nondeterministic input.

### 6. Diagnostics

- **`E0042`** (owner): "compile-time evaluation exceeded its budget of 10000000 steps", with the budget of the policy in use. Help: "this may be an endless loop or a very long computation" (since the amendment of 2026-12-25: "this may be endless recursion or a very long computation", as the language has no loops yet). It becomes reachable with the default policy once loops or branching calls exist.
- **`E0043`** (owner): "compile-time evaluation exceeded the call depth limit of 1024", with the limit of the policy in use. Help: "this may be endless recursion".
- **`E0044`** (owner, amendment of 2026-12-11, #162): "compile-time evaluation is nested more than 64 levels deep", with the limit of the policy in use; for a limit of 1 the text reads "more than 1 level deep", and the level count in the note is singular for one level as well (amended 2026-12-13, editorial, #171). The primary label is on the failing site: "evaluated at compile time here". A note names the function containing each evaluation of the chain, at most 8 of them (a longer chain shows the first three, "…" and the last), with the number of levels: "nesting: f6 → f7 → f8 → … → f70 (65 levels)". For a cycle longer than the limit, the note follows the cycle from the reported member back to it: "nesting: a → b → c → a → … (more than 2 levels)". Help: "a function evaluated at compile time evaluates further compile-time code".

  ```text
  error[E0044]: compile-time evaluation is nested more than 64 levels deep
    ╭─[ chain.bs:7:5 ]
  7 │     comptime f7()
    │     ──────┬──────
    │           ╰── evaluated at compile time here
    │ note: nesting: f6 → f7 → f8 → … → f70 (65 levels)
    │ help: a function evaluated at compile time evaluates further compile-time code
  ```
- `E0042` and `E0043` are errors of the program at the evaluation's site (decision 0009 §9). The primary label is on the site and reads "evaluated at compile time here" (owner), followed by the call-stack labels of decision 0010 §8. There is no hint at raising the limits, since no CLI flag exists yet.
- **Repeated frames** (owner, amending decision 0010 §8): consecutive stack entries with the same function and the same call site collapse into one label, "in `f`, called here (1023 times)". The cap of 8 labels counts labels after collapsing, and the note "… and N more compile-time frames" counts the frames not shown.
- **`interpret`** returns these errors as `InterpretError::Failed` (decision 0010 §9); its caller formats them.

### 7. Roadmap amendment

- **Roadmap §4** (Milestone 2): the acceptance criterion "Unsupported compiler intrinsics or external capabilities are rejected rather than accessing host resources implicitly." moves to Milestone 3, with a note naming this record. The deliverable "Minimal execution policy, instruction/call-depth budgets and cancellation hooks suitable for IDE use" stays.
- **Roadmap §5** (Milestone 3):
  - New deliverable: "A capability gate in the compiler host interface: granted and denied capabilities, with diagnostics."
  - The moved criterion, extended by: "a test shows that the interpreter has no path to host resources other than through the host interface."
- The epic #118 notes the amendment.
- Since [decision 0012](0012-milestone-3-slices.md) split Milestone 3 (amendment of 2026-12-14), the deliverable and the criterion belong to [Milestone 3a](../architecture/roadmap.md#51-milestone-3a--injection-transactions-and-the-capability-gate).
- *Milestone 3a:* [decision 0015](0015-capability-gate.md) §5 describes how the criterion is met: unknown intrinsics are unresolved names (`E0005`), calls of compile-time-only intrinsics reachable at runtime are `E0048`, capabilities that are not granted are denied (`E0045`), and the source scan of §7 is the test.

### Examples

**Endless recursion:**

```text
function f() ~> I32 {
    f()
}

function main() ~> I32 {
    comptime f()
}
```

1. The evaluation `comptime@6:5` calls `f` from its entry frame, and `f` calls itself.
2. With the entry frame and 1023 frames of `f` on the stack, the next call would push frame 1025, so the evaluation stops with `CallDepthExceeded`.
3. The error's stack, innermost first:
   - the failing call, with call site `f()` in `f`;
   - 1022 frames of `f`, called from `f` at the same site;
   - the frame of `f` called from the unit at 6:14;
   - the entry frame, which has no call site.
4. Collapsing repeated frames turns the first 1023 entries into one label:

```text
error[E0043]: compile-time evaluation exceeded the call depth limit of 1024
  ╭─[ recursion.bs:6:5 ]
2 │     f()
  │     ─┬─
  │      ╰── in `f`, called here (1023 times)
  │
6 │     comptime f()
  │     ─────┬──┬──
  │          │  ╰──── in `f`, called here
  │          ╰─────── evaluated at compile time here
  │ help: this may be endless recursion
```

**Step budget:** a body holds at most one expression, and functions have no parameters yet, so every Milestone 2 call graph is a chain. An evaluation then executes at most about three steps per frame, which stays far below 10 000 000 within the depth limit: **`E0042` can't occur with the default policy in Milestone 2**. A Rust test therefore sets `max_steps = 100` and evaluates `comptime g49()` over a chain `g49` → `g48` → … → `g0`. The evaluation fails with "compile-time evaluation exceeded its budget of 100 steps", followed by the call-stack labels, collapsed where frames repeat.

## Alternatives

- **Step budget of 1 million or 100 million.** The first fails legitimate table generation later; the second blocks an editor for about a second per runaway evaluation.
- **Call-depth limit of 256 or 10 000.** The first limits legitimate recursive algorithms; the second leaves endless recursion mostly to the step budget.
- **Nested evaluations sharing the outer budget.** This bounds the total work per top-level evaluation, but the same site could succeed or fail depending on the order of analysis, which breaks memoization.
- **A canceled revision instead of `Result<_, Canceled>`.** Query signatures would stay unchanged, but every caller would have to remember to check a flag after each query; the type system wouldn't enforce it.
- **Checking the flag every 1024 steps.** Slightly cheaper per step, but less immediate and harder to test exactly.
- **A wall-clock time limit in the IDE.** An extra safety net, but a program could then compile on one machine and fail on a slower one.
- **One code for both limits.** Fewer codes, but the typical causes (a long or endless computation versus endless recursion) and their fixes differ.
- **A fixture option for the policy.** It would make `E0042` a program fixture, but it changes the fixture format for a single case.
- **Testing the structural guarantee in Milestone 2** with a source scan or clippy `disallowed-methods`. The owner postponed it to Milestone 3, where the capability gate gives the guarantee a counterpart to test against.

## Consequences

- **[#131](https://github.com/mgerhold/backseat/issues/131)** adds `ExecutionPolicy`, `CancellationFlag`, the policy parameter of `evaluate` and the three new error kinds, with tests for each limit and for cancellation.
- **[#134](https://github.com/mgerhold/backseat/issues/134)** gives `Database` the policy input and `set_execution_policy`, fresh budgets per evaluation, `Canceled` on the queries of §3 without memoizing canceled results, and `E0042`/`E0043` with collapsed call-stack labels.
  - Split (owner decision, 2026-12-05, #134 "Owner preferences"): `Canceled` on the queries and "nothing canceled is memoized" move to [#159](https://github.com/mgerhold/backseat/issues/159); until then, sema treats an interpreter `Canceled` error as an internal error.
- **[#136](https://github.com/mgerhold/backseat/issues/136)** exposes the policy in the driver API and maps `Canceled` to an internal error.
  - Owner decision, 2026-12-05 (#134 "Owner preferences"): #159 maps `Canceled` to the driver's internal error; #136 only exposes the policy.
- `Database::diagnostics` and the other queries of §3 change their signatures. Their callers in the driver, the CLI and the tests are adapted in #134 (moved to #159 by the split above).
- **Documentation:**
  - Architecture §12 and §14 record the settled policy.
  - Roadmap §4 and §5 are amended (§7).
  - The development guide lists `E0042` and `E0043`.
- **[#162](https://github.com/mgerhold/backseat/issues/162)** (amendment) adds `max_evaluation_nesting` and `E0044`; the development guide lists `E0044`.
