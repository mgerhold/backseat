# 0037 — Salsa evaluation (Milestone 4)

## Status

*Accepted* (approved by the project owner as a whole on 2027-01-02 in the review of PR [#536](https://github.com/mgerhold/backseat/pull/536), with the outcome of [§13](#13-the-result) as proposed; drafted 2027-01-02 for [#501](https://github.com/mgerhold/backseat/issues/501)). This is task 12 of [decision 0031 §20](0031-milestone-4-plan.md#20-task-plan), the closing evaluation that [decision 0031 §14](0031-milestone-4-plan.md#14-deferred-items) puts into Milestone 4 (owner Q14 on [#475](https://github.com/mgerhold/backseat/issues/475)): architecture [§9](../architecture/architecture.md#9-incremental-computation) and [§14](../architecture/architecture.md#14-remaining-architecture-work) and [roadmap §6](../architecture/roadmap.md#6-milestone-4--library-defined-language-extensions) defer the Salsa decision until representative examples exist, and ask that its result be recorded before anything is adopted.

The project owner answered the questions of this evaluation before drafting, in one round on #501, recorded in the comment ["Owner decisions, question round (2027-01-02)"](https://github.com/mgerhold/backseat/issues/501#issuecomment-8302575485); the recommended option was chosen for every question. The column "Source" in the overview cites them as "owner (Qn)". Rules of earlier records are cited by their section. Everything else, in particular the outcome of [§13](#13-the-result), is what this evaluation found and proposes; it becomes binding when the owner accepts the record.

The evidence is a written comparison backed by five small programs against **salsa 0.29.0**, kept on the unmerged branch [`501-salsa-spikes`](https://github.com/mgerhold/backseat/tree/501-salsa-spikes/spikes/salsa) at commit [`528d182`](https://github.com/mgerhold/backseat/commit/528d1825b33b0d86d0fc598c1010107719b102cd) ([§4](#4-the-spikes)). Neither `main` nor this record's pull request has Salsa in any `Cargo.toml` or `Cargo.lock`.

## Context

Architecture §9 (Decision 7, *Agreed*): "Design for incremental analysis from the beginning; prioritize correctness, initially permit conservative invalidation, and defer the Salsa decision." It continues: "Evaluate Salsa after representative examples exist for transactional AST changes, reflection, identity-sensitive type factories and cyclic semantic dependencies. Salsa is not an initial required dependency." It also requires that "any replay of externally observable actions must follow the execution policy and language semantics rather than being an incidental cache behavior". `AGENTS.md` §2 and [development §3](../architecture/development.md#3-technologies) state that there is no initial Salsa dependency.

**What exists** (architecture §9; the state of `main` when this record was drafted):

- `Database` in `backseat-sema` (`database.rs`) answers queries through internal interfaces; it is `!Send` and shares its results through `Rc` and `RefCell` ([decision 0028 §3](0028-ide-semantic-services.md#3-the-worker)).
- **Construction** (decisions [0014 §3](0014-transactions-and-compile-time-blocks.md#3-blocks-as-scheduled-actions), [0021 §9](0021-reflection.md#9-construction-order), [0025 §14](0025-modules-imports-and-the-scheduler.md#14-the-scheduler)): the scheduler walks each module; every compile-time block, hook and attribute handler runs in its own transaction of the program store, which its run edits with `inject`; a failed run rolls back by the AST journal; a block is an action that is never replayed by query recomputation.
- **Dependency tracking within one input revision** ([decision 0027](0027-dependency-tracking-and-invalidation.md), implemented by #408): keys for (namespace, name) slots, found or not, member slots, member lists, completeness, field records and module lifecycle; a commit discards nothing, a rollback is the reverse edits; no early cutoff; `#[cfg(test)]` counters and a hidden conservative option with the differential test `crates/backseat-driver/tests/conservative.rs`.
- **Conservative invalidation across input revisions** ([decision 0014 §6](0014-transactions-and-compile-time-blocks.md#6-database-input)): a new input rebuilds the whole program and reruns every block.
- **Logs of actions that are no keys** ([decision 0027 §2](0027-dependency-tracking-and-invalidation.md#2-the-changing-state-and-its-keys)): the read log of granted external reads ([decision 0015 §6](0015-capability-gate.md#6-recording-reads-and-invalidation)), the creation log and the `Memoize` tables ([decision 0022 §7, §8](0022-factories-and-identity.md#7-the-creation-log)).
- **Budgets and cancellation** through `Result<_, Canceled>` ([decision 0011](0011-execution-policy.md)); a canceled block rolls back and runs again from the start ([decision 0014 §4](0014-transactions-and-compile-time-blocks.md#4-budgets-and-cancellation)).
- **The final analysis** of the constructed program is computed once, from scratch, without tracking ([decision 0027 §10](0027-dependency-tracking-and-invalidation.md#10-the-final-analysis)).
- **The language server** builds a fresh database for every analysis and reuses nothing across edits ([decision 0028 §3](0028-ide-semantic-services.md#3-the-worker), [§17](0028-ide-semantic-services.md#17-out-of-scope)).
- **Milestone 4** adds expansions of operator uses as derived results per use with a dependency record ([decision 0034 §8](0034-transformers-and-expansion.md#8-caching-and-representation)) and marked names as lookups of their enclosing body ([decision 0035 §10](0035-hygiene-bound-names.md#10-dependency-tracking)).

## Decision

### Overview

| # | Question | Rule | Source |
| --- | --- | --- | --- |
| 1 | Method, version and scope | a written comparison backed by five spikes against salsa 0.29.0; semantic analysis, the final analysis and the language server; syntax only where files become inputs; code generation out | owner (Q1, Q8, Q9) |
| 2 | The evidence | spikes on the unmerged branch `501-salsa-spikes`, standalone crates; the record quotes them | owner (Q2) |
| 3 | The criteria | three hard requirements (semantics, the execution policy, the project's constraints); seven weighed criteria; extra recomputation is a cost | owner (Q4) |
| 4 | The spikes | what each checks and what it showed | proposed |
| 5 | Salsa 0.29.0 in brief | the model, as far as it meets Backseat, from the source | proposed |
| 6–11 | The kinds of examples | for each: today's mechanism, Salsa's expression, what fits, what would change | owner (Q3) |
| 12 | The baseline | what the own mechanism would need for reuse across revisions, early cutoff, durability and eviction | owner (Q7) |
| 13 | The result | **do not adopt**: keep and extend decision 0027's mechanism; no Salsa dependency | owner (Q5) for the outcomes; proposed: the outcome |
| 14 | Re-evaluation | four triggers, each naming what to revisit | owner (Q6) |
| 15 | Salsa after 0.29.0 | the changes on `master` that matter here, checked 2027-01-02 | owner (Q8) |
| 16 | Amendments | dated notes in architecture §9, §14 and roadmap §6; development §3 unchanged | owner (Q5) |

### 1. Method, version and scope

- **Method** (owner Q1): a written comparison of Backseat and Salsa for each kind of example, citing documentation and source, in which every claim that decides the outcome is checked by a minimal program against salsa 0.29.0 ([§4](#4-the-spikes)). No measurements: the open points are semantic fits, not speed.
- **Version** (owner Q8): the release **0.29.0** (published 2026-12-16), with a dated note on `master` ([§15](#15-salsa-after-0290)). Paths such as `src/storage.rs:216` point into the 0.29.0 crate source as published on crates.io.
- **Scope** (owner Q9): the semantic level of architecture §9, **including the final analysis and the language server's use of it**. The syntactic level is discussed only where a semantic adoption would make files Salsa inputs; native code generation is out.

### 2. The evidence

- **The spike branch** (owner Q2): [`501-salsa-spikes`](https://github.com/mgerhold/backseat/tree/501-salsa-spikes/spikes/salsa), commit `528d182`, holds five crates in `spikes/salsa/`, each with its own `Cargo.toml` (`salsa = "=0.29.0"`, an empty `[workspace]` table) and `Cargo.lock`, none a member of the Backseat workspace. The branch is never merged and has no pull request.
- **Reproducing:** inside the pinned environment (Rust 1.99.1), `cargo run --locked` and `cargo test --locked` in each crate. Each program asserts what it prints and ends with `ok`; the compile-time claims are `compile_fail` doctests with the expected error code.

### 3. The criteria

**Hard requirements** (owner Q4): an adoption must meet all three.

1. **Observable semantics are unchanged**, to the standard of the differential test (identical diagnostics, dumps and exit statuses, [decision 0027 §13](0027-dependency-tracking-and-invalidation.md#13-the-safety-net)), including deterministic factory identity ([decision 0022](0022-factories-and-identity.md)) and `E0041` (a circular compile-time dependency) once per cycle with its fixed labels ([decision 0025 §14](0025-modules-imports-and-the-scheduler.md#cycles)).
2. **The execution policy holds:** cache behavior never replays or skips an external action (architecture §9, decision 0015 §6).
3. **The project's constraints hold:** the crate boundaries ([development §2.2](../architecture/development.md#22-dependency-boundaries)), the lints ([decision 0003](0003-workspace-lints.md)) and the Nix pin ([decision 0001](0001-toolchain-versions.md)).

**Weighed qualitatively** (owner Q4): cancellation in the language server, reuse across edits, performance, maintenance and code size, API stability, dependency footprint, and migration effort (including `Rc` → `Arc`). **Extra recomputation is a cost, not a failure.**

### 4. The spikes

| Spike | Claim | Result |
| --- | --- | --- |
| `write-in-query` | a running query can write an input (an injection) | **no**: the setter needs `&mut` of the database; a write from another handle cancels the running query, which runs again from the start |
| `undo-write` | undoing a write discards only the dependents of the changed input | **yes, as another write**: setters never compare values; backdating stops the cascade |
| `tracked-struct-identity` | a type created again with different members can coexist with the old one | **no**: with `#[tracked]` members the ID stays and the members change in place; with the members in the identity the old struct is deleted; no struct can be held across a write |
| `cycle-result` | `cycle_result` can produce `E0041` (a circular compile-time dependency) once per cycle | **no**: every query of the cycle gets the fallback, which sees only its own input and is called more than once; a diagnostic accumulated inside the cycle panics |
| `cancel-unwind` | cancellation and re-execution keep external actions to once per revision | **only with a log outside Salsa**: cancellation unwinds, a canceled query stores nothing, and eviction executes a query again |

**`write-in-query`.** The direct write does not compile (`src/lib.rs`, a `compile_fail,E0308` doctest):

```rust
#[salsa::tracked]
fn run_block(db: &dyn salsa::Database, program: Program) -> usize {
    // inject(`{ function answer() ~> I32 { 42 } }`)
    program.set_names(db).to(vec!["answer".to_string()]);
    program.names(db).len()
}
```

```text
error[E0308]: mismatched types
 6 |     program.set_names(db).to(vec!["answer".to_string()]);
   |             --------- ^^ types differ in mutability
   = note: expected mutable reference `&mut _`
                      found reference `&(dyn salsa::Database + 'static)`
```

`src/main.rs` runs the block `comptime { read_env("PORT"); inject(answer); answer(); }` as a query on a clone of the database and lets the host write the injection through the original handle. The write blocks until the clone is dropped (`Storage::cancel_others`, `src/storage.rs:216–246`); the block unwinds; the next query runs it again:

```text
first run of the block: Err("PendingWrite")
second run of the block: Ok(2)
block executions: 2
external actions: ["run 1: read_env(\"PORT\")", "run 2: read_env(\"PORT\")"]
```

The block never reads its own injection in the run that made it, and everything it did before the injection happens twice. Writing from the thread that runs the query would deadlock; Salsa guards it only with a `debug_assert!` ("attempted to cancel within query computation, this is a deadlock", `src/storage.rs:217–222`).

**`undo-write`.** The rollback example of [decision 0027](0027-dependency-tracking-and-invalidation.md#a-rollback), with one input per (module, name) slot as in decision 0027 §2. Executions after each step:

```text
A1 before the block: base built, `uses` checked            bir_base 1 check_uses 1 error_count 1
A2 injection, the run reads `uses`: base reused            bir_base 1 check_uses 2 error_count 2
A3 rollback: dependents of `helper` again, base kept       bir_base 1 check_uses 3 error_count 3
B  edit and undo, no read between: backdated               bir_base 1 check_uses 4 error_count 3
C  a write of the same value still re-executes             bir_base 1 check_uses 5 error_count 3
```

The setter marks the field changed in the new revision without comparing (`IngredientImpl::set_field`, `src/input.rs:180–211`; the revision starts in `setup_input_struct.rs:166–169` of `salsa-macro-rules`). Salsa keeps one memo per query and argument, so the result from before the edit is not revived by the undo; backdating (`src/function/backdate.rs`) stops at the first equal result, which decision 0027 §5 does not do at all (no early cutoff).

**`tracked-struct-identity`.** In 0.29.0 the fields of a tracked struct are part of its identity unless marked `#[tracked]`; the identity is a hash of the untracked fields plus a disambiguator in creation order within the creating query (`new_struct`, `src/tracked_struct.rs:515–557`).

```text
run 1: Id(80) members ["I32", "I32"]
run 2: Id(80) members ["Bool", "Bool"]
members in the identity: run 1 Id(100), run 2 Id(101)
discarded: ["CreatedTypeById(Id(100))"]
block run 1: [Id(81), Id(82), Id(83)]
block run 2: [Id(81), Id(82), Id(83)]
```

A struct that is not created again is deleted. Two equal creations in one query get distinct IDs, and the creations of a nested query (a memo entry) do not shift the outer query's numbering. Holding a struct across a write does not compile (`src/lib.rs`, a `compile_fail,E0502` doctest): a struct borrows the database for `'db`.

**`cycle-result`.** The requests of `tests/modules/cross-module-cycle` as one query per module:

```text
default strategy: panic: Some("dependency graph cycle when querying run_block_default(Id(0)), set cycle_fn/cycle_initial to fixpoint iterate.\nQuery stack:\n[\n    run_block_default(Id(0)),\n    run_block_default(Id(1)),\n]")
cycle_result: a Failed, b Failed, fallback called for ["a", "b", "a", "b", "a"]
accumulated in a cycle: panic: Some("Fixpoint iteration doesn't support accumulated values because it doesn't preserve the original query dependency tree.")
```

The fallback's signature is `fn(db, id, input) -> Output`: it learns neither the other members of the cycle nor their order. `cycle_result` runs through the same machinery as fixpoint iteration (`CycleRecoveryStrategy::FallbackImmediate`, `src/function/execute.rs:68–78`, `229–247`), so the assertion against accumulators (`src/function/execute.rs:977–985`) applies to it as well.

**`cancel-unwind`.**

```text
canceled run: Err("Local")
rerun: "PORT=8080", executions 2, provider calls 1
five reads with eviction: provider calls direct 4, through the read log 1
```

`Cancelled` is a panic payload thrown with `resume_unwind` (`src/cancelled.rs:25–29`) and caught with `Cancelled::catch`; a `CancellationToken` per handle cancels without a write. The canceled execution stored no result. A query with `lru = 1` is executed again after `trigger_lru_eviction`, so an external action in it repeats unless a log outside Salsa's storage answers it. A tracked function cannot return `Rc<str>` (`src/lib.rs`, a `compile_fail,E0277` doctest; `Arc<str>` compiles): stored values must be `Send + Sync` (`src/function.rs`, `src/tracked_struct.rs`, `src/input.rs`, `src/interned.rs`), and the database `Send` (`src/database.rs:38`).

### 5. Salsa 0.29.0 in brief

- **Inputs, tracked functions, tracked structs, interned values, accumulators.** Inputs change only between revisions; every write path takes `&mut` of the database: the setters, `synthetic_write`, `trigger_cancellation` and eviction (`src/database.rs:44–83`).
- **Purity.** Salsa's book: "Salsa assumes that `your_program` is a purely deterministic function of its inputs, or else this whole setup makes no sense. The mutation of inputs always happens outside of `your_program`" ([`book/src/overview.md`](https://github.com/salsa-rs/salsa/blob/master/book/src/overview.md)). Besides its result, a query can only accumulate values, `specify` the result of another query, create tracked and interned values, and report an untracked read (`report_untracked_read`, `src/database.rs:94`). There is **no transaction or rollback** concept.
- **Revisions and reuse.** A write starts a new revision; a query is reused if its dependencies did not change since it was verified, and backdated if its new value is equal. Durability levels (`LOW`, `MEDIUM`, `HIGH`, `NEVER_CHANGE`, `src/durability.rs`) let Salsa skip verification; `lru = N` evicts memos; interned values are collected after 3 revisions without a read unless declared immortal (`DEFAULT_REVISIONS`, `src/interned.rs:30`).
- **Cycles** (`src/cycle.rs`): by default a cycle panics; `cycle_initial` with `cycle_fn` iterates to a fixpoint (at most `MAX_ITERATIONS = 200`); `cycle_result` alone gives every query of the cycle its fallback.
- **Cancellation and threads:** unwinding ([§4](#4-the-spikes)); `Send + Sync` values.
- **Footprint:** 14 required direct dependencies, 17 with the default features (`rayon`, `inventory`, the macros); a lockfile of 39 crates, 26 of which Backseat's `Cargo.lock` does not have (among them `rayon`, `parking_lot`, `crossbeam-*`, `tracing`, `inventory`). MSRV 1.95, edition 2024.
- **Releases:** 0.25 (2025-12), 0.26 (2026-02), 0.27 (2026-06), 0.28 (2026-07, patches to 0.28.7 in 2026-11), 0.29 (2026-12): five breaking releases in twelve months. rust-analyzer depends on 0.28.6, ruff and ty (one repository) on 0.29.0.

### 6. Transactions and rollback

*Programs:* [`examples/inject-answer.bs`](../../examples/inject-answer.bs), [`examples/inject-helper.bs`](../../examples/inject-helper.bs), the fixtures of `tests/inject/`: [`own-injection.toml`](../../tests/inject/own-injection.toml) (the run calls `check`, which reads the `answer` that the run injected), and the rollbacks [`rollback-after-injection.toml`](../../tests/inject/rollback-after-injection.toml) (an `E0043`, the call-depth limit, after an injection) and [`duplicate-injection.toml`](../../tests/inject/duplicate-injection.toml) (an `E0004`, a duplicate definition, that detaches an earlier injection).

- **Today:** a block's run is an action, not a query (decision 0014 §3). It edits the program store inside its transaction; queries during the run read the store as it stands, with the uncommitted edits (decision 0014 §5); an event may happen while operations are on the active stack (decision 0027 §7, R8). A rollback undoes the AST journal and discards the dependents of the changed keys (decision 0027 §5).
- **In Salsa:** the program store would be inputs (one per slot, member list and field record, as the keys of decision 0027 §2), each injection a write, and each reverse edit another write. A write needs `&mut` and no running query, so it cannot happen inside the block's run; a write from outside cancels the run ([§4](#4-the-spikes), `write-in-query`).
- **What fits:** invalidation by reverse writes. The `undo-write` spike reproduces decision 0027's rollback example with the same reuse (`base` kept, the dependents of `helper` discarded), and backdating would spare the dependents of an edit that was undone before anything read it.
- **What does not fit:** the transactional view. In `own-injection.toml` the run injects `answer` and then needs `check`, whose check reads it; in `inject-helper.bs` the injection happens inside a helper that the run called. Under Salsa, the run would have to end before the write, and the next revision would run it again from the start, repeating what it did before the injection, which decision 0014 §3 forbids ("never replayed"). The AST journal, the rollback record and the construction record have no Salsa counterpart and stay outside in any case.
- **What would have to change:** construction, with its walk, transactions and journal, stays outside Salsa, as decision 0027 §2 (D5) already keeps the construction record out of the derived results. Construction could only *call* Salsa queries between events, with a new revision per event, and a block's run could not read its own edits through them. Hard requirement 1 fails for any design that puts the run inside a query.

### 7. Reflection on classes under construction

*Programs:* [`examples/reflect.bs`](../../examples/reflect.bs) (`field_count(Self)` in a block between `x` and `y`), [`examples/shapes_demo/`](../../examples/shapes_demo/) (hooks and `derive`, reflecting on classes of another module), [`tests/reflection/field-type-cycle.toml`](../../tests/reflection/field-type-cycle.toml).

- **Today:** the state of a class during the walk is keyed state: member slots, a member list, a completeness key and field records (decision 0027 §2), changed by events (a finished block reveals the next members, "class complete", a fixed or discarded field record, decision 0027 §4).
- **In Salsa:** each of these keys is an input field, and each event a write. A reflection query (`field_count`) is a tracked function of the member list.
- **What fits:** the keys themselves: decision 0027 already chose inputs that Salsa could represent one to one, and a reflection result depends on them as a tracked function would.
- **What does not fit:** the events happen inside construction, between and during runs: a finished block, a hook run's `insert_member` ([decision 0026 §9](0026-initialization-hooks-and-edit-ownership.md)), a field record fixed at a request from a running evaluation (decision 0021 §9). These are writes during queries again ([§6](#6-transactions-and-rollback)). The field-type cycle is a cycle of the active stack ([§9](#9-cycles)).
- **What would have to change:** nothing in the keys; everything in who writes them. Reflection fits Salsa only as far as the construction that drives it stays outside.

### 8. Identity-sensitive factories

*Programs:* [`examples/factories.bs`](../../examples/factories.bs) (`same_type(Box(I32), Box(I32))` is false, with `Memoize(Box)` true), the fixtures of `tests/factories/` (for example `creation-order.toml`, `freshness.toml`).

- **Today:** creating a type is an action recorded in the creation log under (owner, occurrence), the owner being the innermost unit; a memo hit creates nothing and shifts nothing; an owner that runs again reuses its k-th type only if the re-evaluated member types are equal, otherwise it creates a new type, and **the old type keeps its members for every frame that still holds it** (decision 0022 §7). The `Memoize` tables are fixed for the input revision (decision 0022 §8). Log and tables are no keys (decision 0027 §2, D4).
- **In Salsa:** a created type is a tracked struct created by its owner's query, `Memoize(F)` a tracked function of its key.
- **What fits:** the occurrence numbering: Salsa's disambiguator counts creations in order within the creating query, and a nested query (a memo entry, a nested site) owns its creations, so they do not shift the outer numbering ([§4](#4-the-spikes), `tracked-struct-identity`). With the member types as untracked fields, equal inputs give the same ID, as decision 0022 §7 reuses the type.
- **What does not fit:** with unequal inputs, Salsa either keeps the ID and changes the members in place (`#[tracked]` members) or deletes the old struct (members in the identity); neither leaves an old type with its old members. Backseat needs that within one input revision, because owners run again after events while frames still hold the old handle; Salsa re-executes owners only in a new revision, across which no struct can be held. `Memoize` entries that survive rollbacks and are never re-run (decision 0022 §8) are not memos in Salsa's sense: an input change would re-execute them.
- **What would have to change:** the creation log and the `Memoize` tables stay side tables outside Salsa, as they are no keys today, and their reads become untracked reads. This is consistent with hard requirement 1 only while construction stays outside ([§6](#6-transactions-and-rollback)).

### 9. Cycles

*Programs:* [`tests/comptime/evaluation-cycle.toml`](../../tests/comptime/evaluation-cycle.toml) (two functions whose compile-time code needs each other's body), [`tests/modules/cross-module-cycle.toml`](../../tests/modules/cross-module-cycle.toml), [`tests/hooks/hook-cycle.toml`](../../tests/hooks/hook-cycle.toml) (a cycle through a hook run), [`tests/operators/cycle.toml`](../../tests/operators/cycle.toml) (an expansion that requests a module waiting on the use). All report `E0041` (a circular compile-time dependency): "compile-time evaluation depends on its own result" within a module, "circular compile-time dependency between modules …" across modules.

- **Today:** the active stack detects a cycle among evaluations ([decision 0010 §7](0010-interpreter-and-host-interface.md#7-reentrancy-and-cycles)), the scheduler one across modules (decision 0025 §14). Every unit of the cycle fails without a diagnostic of its own, the modules continue their walks, and one `E0041` is reported, normalized to start at the cycle's unit first in module-path order, then source order, with step labels and a chain note (`cycle: a::comptime@5:1 → module b → b::comptime@5:1 → module a`). Cycle failures are context-dependent results that end with their transaction (decision 0027 §6).
- **In Salsa:** by default a cycle panics; `cycle_result` gives every query of the cycle a fallback.
- **What fits:** "every unit of the cycle fails" is what `cycle_result` does ([§4](#4-the-spikes), `cycle-result`).
- **What does not fit:** the diagnostic. The fallback sees only its own query's input, not the chain; it is called several times per query (five calls for a cycle of two); a diagnostic accumulated inside a cycle panics. The normalized primary label, the step labels and the note need the chain, which only the panic message of the default strategy contains. Across modules, the cycle is a request into a Processing module, a state of the scheduler, which is construction again.
- **What would have to change:** cycle detection and `E0041` (the cycle diagnostic) stay with the active stack and the scheduler. A Salsa query could at most carry a cycle marker that the code outside turns into the one diagnostic, deduplicated by the chain it computes itself.

### 10. Milestone 4: expansions and marked names

*Programs:* [`examples/operators/`](../../examples/operators/) (the reference program: `core`'s operators, `digits`' `<>` with the bound helper `#combine`, a block in `Point` injecting code that uses `+`, the attribute `[[derive::add_fields]]`), the fixtures of `tests/operators/` and `tests/hygiene/`.

- **Today:** an expansion is a derived result of its use with a dependency record (the transformer's signature and BIR, the functions its run called, bound-name and host lookups, reflection on classes under construction); its output is lowered into the program store as a detached subtree that is not an edit, with fresh node IDs when recomputed (decision 0034 §8). A marked name is a lookup of its enclosing body (decision 0035 §10). Expansions run under the budgets and do not `inject` ([decision 0031 §9](0031-milestone-4-plan.md#9-transformers-and-expansion)).
- **In Salsa:** an expansion is a tracked function of the use; its lowered nodes would be tracked structs created by it.
- **What fits:** this is the purest compile-time execution in Backseat: no external actions, no edits, a result determined by what its record holds. A tracked function per use with backdating would express it directly, and marked names are ordinary name lookups.
- **What does not fit:** an expansion runs during construction whenever a block's run or a field's type needs the expanded code, and may reflect on classes under construction (decision 0034 §8); its inputs change by events inside runs ([§6](#6-transactions-and-rollback), [§7](#7-reflection-on-classes-under-construction)). `tests/operators/cycle.toml` is a cross-module cycle through an expansion ([§9](#9-cycles)). Fresh node IDs per recomputation would become tracked structs keyed by creation order, which Salsa deletes and re-creates ([§8](#8-identity-sensitive-factories)).
- **What would have to change:** nothing that Milestone 4 decided; expansions inherit the position of construction.

### 11. Across modules, the final analysis and the language server

*Programs:* [`examples/modules/`](../../examples/modules/), [`examples/shapes_demo/`](../../examples/shapes_demo/), and the language server's analysis of them.

- **Today:** a Finalized module never changes within the input revision, and reading it records nothing (decision 0027 §8). The final analysis of the constructed program is computed once, from scratch (decision 0027 §10). The language server rebuilds everything for every analysis, reparsing and relowering every module (decision 0028 §3, D2); its worker already catches panics around each analysis (`crates/backseat-ide/src/worker.rs:289`).
- **In Salsa:** files as inputs (the syntactic level, owner Q9), the constructed program of each module as the input of the final analysis, and the final analysis as tracked functions; the language server would keep one database across edits and cancel an analysis with a write.
- **What fits:** the final analysis performs no actions and has no transactions, so it is the part closest to Salsa's model, and the language server's worker could absorb unwinding cancellation. An edit to `examples/modules/src/main.bs` would then reuse the final analysis of `census.bs`.
- **What does not fit, yet:** every new input reruns construction from the start (decision 0014 §6): every block, hook and attribute handler runs again, and expansions and created types get fresh nodes and handles. The constructed program is therefore a new value in every revision, and the final analysis would find nothing to reuse unless construction itself is reused across revisions, which needs a **replay policy** for blocks, reads and creations (decision 0027 §11, "left to later records"). That policy is Backseat's own design problem; Salsa does not solve it, and Salsa's re-execution would have to be kept from replaying actions ([§4](#4-the-spikes), `cancel-unwind`).
- **What would have to change:** a replay policy first; then stable IDs of the constructed program across revisions; then `Rc` → `Arc` in the results of the final analysis and a `Send` database (decision 0028 §3, D1), which touches 18 of the 44 source files of `backseat-sema`.

### 12. The baseline: extending the own mechanism

For each feature that Salsa has and Backseat lacks (owner Q7), what decision 0027's mechanism would need. Rough efforts: *small* is one task, *medium* one to three tasks, *large* a sub-slice. This designs nothing.

| Feature | What the own mechanism would need | Effort |
| --- | --- | --- |
| **Reuse across input revisions** | A replay policy for construction (which blocks may be skipped when their inputs are unchanged; how the read log and the creation log carry over), then keeping the dependency records and results of the final analysis across revisions, keyed by stable IDs, and validating them against the keys of the new revision. The replay policy is needed with Salsa as well. | large (with Salsa: the same replay policy, plus the migration) |
| **Early cutoff** | Storing a comparable value with each result and, on recomputation, not advancing the version of a result whose value is equal; decision 0027 already discards lazily by version (architecture §9, #408), which is the place to compare. | medium |
| **Durability** | Marking keys of `core` and the embedded library, which never change in a session, so that results depending only on them skip validation; as a Finalized module, `core` already records nothing during construction (decision 0027 §8). | small |
| **Eviction** | Dropping results of closed documents in the language server; today each analysis's database is dropped whole (decision 0028 §3), so memory is bounded per analysis. Needed only with reuse across edits. | small to medium |

### 13. The result

**Outcome** (the four outcomes are owner Q5; the choice is proposed here): **do not adopt.** Backseat keeps decision 0027's mechanism and extends it when reuse across revisions, early cutoff, durability or eviction are planned ([§12](#12-the-baseline-extending-the-own-mechanism)). No Salsa dependency is added, and development §3's row "Incremental computation" stays as it is.

**Why:**

- **Hard requirements 1 and 2** fail for every design that puts construction into Salsa: a block's run cannot read its own edits ([§6](#6-transactions-and-rollback)), an old created type cannot keep its members ([§8](#8-identity-sensitive-factories)), `E0041` (the cycle diagnostic) cannot be built once with its chain ([§9](#9-cycles)), and re-execution would replay actions unless they are logged outside ([§4](#4-the-spikes)). Construction, the creation log, the read log, the `Memoize` tables, the scheduler and cycle detection would all stay outside Salsa.
- **What remains for Salsa**, the final analysis and the language server ([§11](#11-across-modules-the-final-analysis-and-the-language-server)), gains nothing until construction can be reused across revisions, which needs a replay policy that is Backseat's own design, not Salsa's.
- **The weighed criteria** lean against it today: cancellation works already (`Result<_, Canceled>`, a worker that catches panics); reuse across edits is not possible yet for the reason above; performance is not measured and not a complaint; maintenance would split incremental state between two mechanisms at the border of construction; the API broke with each of the five releases 0.25–0.29 within twelve months and four more times on `master` since 0.29.0 ([§15](#15-salsa-after-0290)); the footprint is 26 new crates, among them a thread pool; the migration moves `backseat-sema` from `Rc`/`RefCell` to `Arc` and a `Send` database.
- **Hard requirement 3** was checked only as far as the toolchain: salsa 0.29.0 builds with the pinned Rust 1.99.1 inside the Nix environment. Whether its macro output passes the workspace lints of decision 0003 without local `#[expect]`s was not checked, since the outcome does not depend on it; a re-evaluation that considers adoption checks it.

**Adopt for a part only** was the closest alternative: Salsa for the final analysis and the language server, construction on decision 0027. It is not chosen now because its benefit depends on a replay policy that does not exist; once that policy is designed, the trigger of [§14](#14-re-evaluation) reopens exactly this option, with the own extension of [§12](#12-the-baseline-extending-the-own-mechanism) as the comparison.

**What Milestone 5 and later inherit:**

- No Salsa dependency; `AGENTS.md` §2 and development §3 unchanged.
- The internal query interfaces of architecture §9 stay, so that either mechanism can sit behind them later.
- Construction is the part that no query framework of Salsa's kind can hold: any future incremental design keeps the walk, the transactions, the logs and the scheduler as actions outside the query layer, as decisions 0014 §3 and 0027 §2 (D5) already do.
- A design for reuse across revisions starts with the replay policy ([§11](#11-across-modules-the-final-analysis-and-the-language-server)), not with a framework.

### 14. Re-evaluation

Any of these reopens the question (owner Q6); each names what to revisit first.

| Trigger | Revisit |
| --- | --- |
| Reuse across input revisions or across edits in the language server is planned | decision 0027 §11, decision 0028 §3 and §17; [§11](#11-across-modules-the-final-analysis-and-the-language-server) and [§12](#12-the-baseline-extending-the-own-mechanism) here: compare "adopt for a part only" with the own extension |
| Early cutoff or parallel analysis is planned | decision 0027 §5 (D7), architecture §10; [§12](#12-the-baseline-extending-the-own-mechanism) here, and the `Send` migration of [§11](#11-across-modules-the-final-analysis-and-the-language-server) |
| A Salsa release supports writes during a query or transactions, or has a stable 1.0 API | [§6](#6-transactions-and-rollback)–[§9](#9-cycles) here, with the spikes run again against that release |
| Measured analysis times on real projects make the conservative rebuild unacceptable | decision 0014 §6; [§12](#12-the-baseline-extending-the-own-mechanism) here, with measurements |

### 15. Salsa after 0.29.0

Checked 2027-01-02 (owner Q8): `master` has 56 commits after the 0.29.0 release (commit `f7cb8dc`, 2026-12-16). Four are marked breaking: "require SalsaValue to be Sized" (#1582), "check custom interned IDs for SalsaValue" (#1584), "preserve cycle assignments and remove obsolete discard events" (#1601) and "support SmallVec 1 and 2 through separate Cargo features" (#1610). The ones that touch this record are #1601 (cycles) and the interner changes (#1583, #1584, #1595): none adds writes during a query, transactions or a cycle callback that sees the chain, so [§6](#6-transactions-and-rollback)–[§9](#9-cycles) are unaffected. The churn counts under API stability ([§13](#13-the-result)).

### 16. Amendments

Dated notes (2027-01-02, by this record, *accepted*) that name this record: architecture [§9](../architecture/architecture.md#9-incremental-computation) and [§14](../architecture/architecture.md#14-remaining-architecture-work) (the Salsa row), and [roadmap §6](../architecture/roadmap.md#6-milestone-4--library-defined-language-extensions). Development §3's row "Incremental computation" stays unchanged, since nothing is adopted (owner Q5). `AGENTS.md` §2 stays unchanged.

## Alternatives

The owner chose among options on #501; the alternatives not chosen there are listed first, then the outcomes this record did not choose.

- **A written comparison only, a prototype that ports a slice of `backseat-sema`, or a prototype with measurements** (owner Q1): the first leaves misread behavior to surface after adoption; a prototype is large in a crate of about 41,000 lines and says little about construction, where the conflicts are; measurements compare reuse within one revision with reuse across revisions.
- **Spikes only quoted, or in a workspace-excluded directory** (owner Q2): the first makes them hard to rerun; the second changes the workspace `Cargo.toml` and puts a Salsa lockfile on `main`.
- **`examples/` only, or equal depth for every kind** (owner Q3): no example has a cycle or a failed run; reflection fits Salsa well and needs less text than rollback.
- **Hard requirements only for correctness, or numeric scores** (owner Q4): lints and boundaries are agreed constraints; weights would need agreeing too.
- **Only "adopt later" or "do not adopt", or outcomes left open** (owner Q5): a partial adoption had to be reachable; leaving the outcomes open goes against the rule that nothing decidable is left for review.
- **One trigger or none** (owner Q6), **today's mechanism only or a full design as the baseline** (owner Q7), **`master` or both versions** (owner Q8), **the syntactic level in full or construction only** (owner Q9).
- **Adopt** (as a task of a later milestone): fails hard requirements 1 and 2 for construction ([§13](#13-the-result)).
- **Adopt later, under conditions:** the conditions would be a replay policy and stable IDs across revisions ([§11](#11-across-modules-the-final-analysis-and-the-language-server)); committing to Salsa before that policy exists would prejudge the comparison with the own extension ([§12](#12-the-baseline-extending-the-own-mechanism)). The first trigger of [§14](#14-re-evaluation) covers the same moment without the commitment.
- **Adopt for a part only** (the final analysis and the language server): its benefit needs reuse across revisions, which does not exist yet ([§13](#13-the-result)).

## Consequences

- **Documents changed with this record:** this record, the book's summary, and the dated notes of [§16](#16-amendments) in architecture §9 and §14 and roadmap §6.
- **No dependency:** no `Cargo.toml` or `Cargo.lock` changes; `AGENTS.md` §2 and development §3 unchanged.
- **The spike branch** `501-salsa-spikes` stays as evidence and is never merged; a re-evaluation ([§14](#14-re-evaluation)) reruns it against the release it considers.
- **No task issue** follows from this record, since nothing is adopted (owner Q5).
- **Behavior that changes:** none.
- **Left to later records:** reuse across input revisions and its replay policy, early cutoff, durability and eviction in the own mechanism ([§12](#12-the-baseline-extending-the-own-mechanism)), each when a milestone plans it, and a re-evaluation of Salsa on a trigger of [§14](#14-re-evaluation).
