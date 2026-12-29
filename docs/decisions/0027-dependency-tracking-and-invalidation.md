# 0027 — Dependency tracking and invalidation (Milestone 3c.3)

## Status

*Accepted* (approved by the project owner as a whole on 2026-12-27, [#382](https://github.com/mgerhold/backseat/issues/382); drafted 2026-12-27 for #382). This is the third topic record of [decision 0024](0024-milestone-3c-plan.md) ([§17](0024-milestone-3c-plan.md#17-topic-records), item 3); its rules are what sub-slice 3c.3 implements for dependency tracking (the IDE services are record 0028's). It builds on [decision 0025](0025-modules-imports-and-the-scheduler.md) (modules and the scheduler) and [decision 0026](0026-initialization-hooks-and-edit-ownership.md) (initialization and hooks), both accepted. Decisions 0024–0026 and the owner's answers on [#364](https://github.com/mgerhold/backseat/issues/364), [#371](https://github.com/mgerhold/backseat/issues/371) and [#377](https://github.com/mgerhold/backseat/issues/377) are binding and are not decided again here. The project owner answered the questions of this record before drafting, in four rounds on #382 (2026-12-27), recorded in the comment "Owner decisions on record 0027, rounds 1–4". The column "Source" in the overview records where each rule comes from: "owner (Qn)" is answer Qn of that comment; "owner (Dn)" is default Dn of the block of defaults D1–D13 that the owner confirmed as a block; "0024 §n" and the like are rules of earlier records, restated so that this record is complete; In a fifth round ([comment of 2026-12-27](https://github.com/mgerhold/backseat/issues/382#issuecomment-8117229326)) the owner reviewed the draft (PR [#383](https://github.com/mgerhold/backseat/pull/383)): the two questions it left open were answered as recommended, cited as "owner (review Q1)" and "owner (review Q2)", and every rule that the draft proposed was accepted, cited as "owner (review Rn)", item n of that comment; "owner (review)" marks a detail that no item names, accepted with the rest. The names of types, methods and counters remain the implementing task's choice.

This record amends [decision 0014](0014-transactions-and-compile-time-blocks.md) (§3, §4, §5), [decision 0016](0016-token-sequences-and-inject.md) (§8), [decision 0021](0021-reflection.md) (§9, §10, §14), [decision 0024](0024-milestone-3c-plan.md) (§11), [decision 0025](0025-modules-imports-and-the-scheduler.md) (§14), [decision 0026](0026-initialization-hooks-and-edit-ownership.md) (§9) and the [architecture document](../architecture/architecture.md) (§6, §9); see [§15](#15-amendments). Each amended document gets a dated note (2026-12-27, *accepted* 2026-12-27) that names this record.

Amended 2026-12-27 (by [decision 0029](0029-parameter-dependent-paths.md), [#359](https://github.com/mgerhold/backseat/issues/359), *accepted* 2026-12-27): a lookup that the host makes during an evaluation (the static function of a dependent path, `T::Make()`) records its member slot, found or not, for a declared class of a module that is not Finalized, the class's completeness key when the "so far" wording is used, and the callee's signature and BIR; lookups on created types and Finalized modules record nothing ([§3](#3-which-results-record-dependencies); [decision 0029 §10](0029-parameter-dependent-paths.md#10-memoize-creations-and-dependency-tracking)).

Amended 2026-12-28 ([#408](https://github.com/mgerhold/backseat/issues/408), owner decision): a field fixed at its walk step before a block is not one of the block's requests, so the program of #375 loses the label "needed when this compile-time block runs" ([§9](#9-kept-diagnostics)).

Amended 2026-12-29 (by [decision 0034](0034-transformers-and-expansion.md), [#481](https://github.com/mgerhold/backseat/issues/481), *accepted* 2026-12-29): the expansion of an operator use (Milestone 4) is a **derived result of its use** with a dependency record: the transformer's signature and BIR, those of every function the run called, and what the run read (bound-name lookups, host lookups, reflection on classes still under construction); the operand tokens are fixed for the input revision and are no key; the checked result of a use reads the expansions in its output ([§2](#2-the-changing-state-and-its-keys), [§3](#3-which-results-record-dependencies); [decision 0034 §8](0034-transformers-and-expansion.md#8-caching-and-representation)).

Amended 2026-12-29 (by [decision 0035](0035-hygiene-bound-names.md), [#482](https://github.com/mgerhold/backseat/issues/482), *accepted* 2026-12-29): a marked name `#name` inside a literal is resolved with the name resolution of the enclosing body and records the same keys as the same name written there; code that holds a bound token depends on its referent's signature but records no name slot of the insertion site ([§3](#3-which-results-record-dependencies); [decision 0035 §10](0035-hygiene-bound-names.md#10-dependency-tracking)).

## Context

Decision 0024 §11 fixes the scope (owner 9 on #364):

- **Per declaration, within one input revision:** derived results record the declarations they depend on, **including negative lookups** ("there is no `a`", needed for universal function call syntax, [#316](https://github.com/mgerhold/backseat/issues/316), design record [§25.4](../language/language-design-decisions.md#254-language-features-under-consideration)). An injection, a commit or a rollback discards only the results that depend on what changed, instead of every result.
- **A new input rebuilds everything:** decision 0014 §6 is unchanged. Reuse across input revisions, and a replay policy for reads and creations, are not part of 3c.
- **Not observable** (0024, accepted with it): dependency tracking changes no program's meaning; criteria C5 and C6 keep holding; tests observe it only through test-only counters of the database. The creation log, the read log and the memo tables keep their lifetimes (decisions 0015 §6, 0022 §7–§8).

The acceptance criterion of 3c.3 for this record (0024 §1): **after an injection, the results of declarations that do not depend on it are reused, and a result that depended on the absence of a name is recomputed when the name is injected** (tests of `backseat-sema`). Decision 0024 §17 lists what this record decides: the granularity and the representation of negative lookups, also "class `T` has no member `f`"; what an injection, a commit and a rollback discard, and the interaction with the transactional view, the journal of #159 and the internal revisions (C6); dependencies across modules; how tests observe reuse; what stays out.

**What the code does today** (`crates/backseat-sema`, conservative invalidation, decision 0014 §5 and the #211 note of architecture §6):

- While the program is constructed, the database keeps a **chain of analyses, one per internal revision** (`Analyses`, `database.rs:256`; `Analysis`, `database.rs:291`). Every injection (`inject.rs:144`), every commit and rollback (`construct.rs:589`), the end of every block (`construct.rs:460`) and the end of the construction (`construct.rs:476`) call `advance_internal_revision` (`database.rs:1442`), which starts an empty analysis: nothing derived before the event is read after it. The analysis of the constructed program is separate (`database.rs:238`).
- Each analysis reads the program store through an `Rc` snapshot taken on first use (`Database::program_now`, `Construction::snapshot`, `construct.rs:413`); since every edit advances the revision, the snapshot is the store as it stands.
- The evaluation state of each analysis holds the memoized evaluation results and BIR, a **memo journal** of these memoizations (`EvaluationState::journal`, `evaluation.rs:734`), used to roll back the results that depend on a cycle that an abandoned operation dropped (#159, architecture §6), and **one list of evaluation diagnostics** (`evaluation.rs:736`). The active stack and its pending cycles are shared by all analyses (`evaluation.rs:739`); its invariant (`evaluation.rs:744–750`) is that the internal revision advances only while a block's run is the only entry of the stack (an injection) or the stack is empty.
- The kept diagnostics of a failed block are those of the functions built, header sites evaluated and evaluations nested **in the current internal revision** (`kept_diagnostics`, `construct.rs:631`), which a fresh analysis per event makes exactly what the run requested since its last injection.
- Sema edits the program store only with `insert_decl` (`inject.rs:172`) and `insert_member` (`inject.rs:245`).
- Evaluation units are validated under the ID `unit_id`, one past the largest function ID of the program (`bir.rs:389`), so every injected function changes it.
- Tests pin the conservative behavior: `every_edit_commit_rollback_and_the_end_of_the_construction_advance_the_revision` (`database.rs:2567`) and `a_commit_discards_what_the_transaction_derived` (`database.rs:2620`).

The code is single-file; decisions 0025 and 0026 add modules, nested constructions and hook runs, implemented by 3c.1 and 3c.2 before this record's task. [§1](#1-terms)–[§13](#13-the-safety-net) describe the changes at the level of a decision; the implementing task chooses the code.

Guiding principle, as in decisions 0024–0026: **the smallest design that meets the criterion, and nothing observable.** Tracking is an optimization of a correct conservative design; where it is unsure, it discards.

## Decision

### Overview

| # | Question | Rule | Source |
| --- | --- | --- | --- |
| 1 | Terms | keys, events, dependency records; "per declaration" names which results record, not the granularity of keys; "the journal of #159" is sema's memo journal | owner (D6, review) |
| 2 | The changing state and its keys | a (namespace, name) slot per name, found or not; (class, name) member slots, a member list and a completeness key per class; a key per field record; a lifecycle key per module; logs, memo tables and created types are not keys | owner (Q1, Q2, Q9, Q11, D1, D4, review R1) |
| 3 | Which results record dependencies | every per-declaration result, transitively; separate keys for signatures and bodies/BIR; whole-file lists stay one-shot; every database lookup records its key, those for notes and helps included | owner (Q3, Q4, D2, D3, review R2) |
| 4 | Events | only `insert_decl` and `insert_member` edit; a finished block, the class-complete event, a fixed or discarded field record and a module becoming Finalized change only their keys | owner (Q11, D10, review R3) |
| 5 | Injection, commit, rollback | an injection discards the dependents of its slots; a commit discards nothing; a rollback is the reverse edits, a canceled run too; no early cutoff; discarded results stay allocated | owner (Q5, Q6, D7, D8, review R4) |
| 6 | Context-dependent results | marked, and discarded when the unit's transaction ends, or the walk step without a transaction | owner (Q7, review Q1) |
| 7 | Transactional view, memo journal, internal revisions | one analysis for the construction; the memo journal stays separate; evaluation diagnostics stored per result; snapshots per edit; C5 and C6 restated | owner (D6, D9, review R5–R8) |
| 8 | Across modules | reading a Finalized module records nothing; observing a module that is not Finalized records its lifecycle key; a nested construction invalidates nothing of the requester's work | owner (Q9) |
| 9 | Kept diagnostics | collected from the results the unit read, from its own dependency record | owner (Q10, review Q2) |
| 10 | The final analysis | computed once from scratch, without tracking; a unit validation ID independent of the program | owner (Q8, D11, review R9) |
| 11 | What stays out | reuse across input revisions, replay, early cutoff, persistence, Salsa, parallelism | owner (D12), 0024 §11, §19 |
| 12 | Observing reuse | `#[cfg(test)]` counters per kind and key, read by unit tests of `backseat-sema` | owner (Q12, review R10) |
| 13 | The safety net | a hidden conservative-invalidation option; all fixtures and examples run both ways with identical results | owner (Q13, review R10) |
| 14 | Diagnostics | no new codes | owner (review R10) |
| 15 | Amendments | decisions 0014, 0016, 0021, 0024, 0025, 0026; architecture §6, §9 | owner (D13) |

### 1. Terms

- **Input revision** (decision 0014 §6): one value of the database's input; `set_input`, `set_execution_policy` and `set_environment` start a new one, which discards everything derived (unchanged, owner 9 on #364).
- **Derived result:** a memoized answer of a query of the analysis (a scope, a check's diagnostics, a type, an evaluation result, a function's BIR). Not derived: the construction record, the logs and tables of [§2](#2-the-changing-state-and-its-keys).
- **Key:** a piece of the state that changes within an input revision ([§2](#2-the-changing-state-and-its-keys)). Each key has a version, which an event that changes it advances.
- **Dependency record:** the keys, with their versions, that a derived result read, directly or through the results it read. A result is **valid** while none of these keys has changed since it was computed.
- **Event:** a change of the state; it advances the versions of the keys it changes, and discards the results whose dependency records hold them ([§4](#4-events)).
- **"Per declaration"** (decision 0024 §11; gap G8 of the research): the phrase says **which results carry a dependency record**, the results computed for one declaration or one part of it ([§3](#3-which-results-record-dependencies)). It does not say that keys are declarations: keys are finer, a name slot, a member slot, a field record ([§2](#2-the-changing-state-and-its-keys)).
- **"The journal of #159"** (decision 0014 §3, §4 and §5; gap G5): **sema's memo journal** (`EvaluationState::journal`), which records memoizations of evaluation results, BIR and evaluation diagnostics so that those depending on a dropped cycle can be rolled back (architecture §6, Cancellation). It is **not** the AST journal of decision 0014 §2 (the undo log of `begin`, `commit` and `roll_back`), which this record does not change.

### 2. The changing state and its keys

**What changes within an input revision** (owner D1): the program store (by injections and their rollback), the state of each class during the walk (its revealed members, its completeness), the record of each fixed field, and the lifecycle state of each module. Everything else that a query reads is fixed for the input revision: the input itself, the written declarations, the execution policy, and the written exported names of every module.

The keys (owner Q1, Q2, Q9, Q11):

- **Name slots** (owner Q1): one key per **(namespace, name)**, where the namespace is a module's namespace (its written and injected declarations and its imports, decision 0025 §7). A lookup reads the slot whether it finds a declaration or not; **a negative lookup ("there is no `a`") is the same key as a positive one**. Any insertion into or removal from the slot changes it. In single-file mode, the one namespace is the file's.
- **Member slots** (owner Q2): one key per **(class, name)**, read by every member lookup, positive or negative: a path `Point::seen()`, the duplicate check, and the negative lookup "class `T` has no member `f`" that universal function call syntax needs (#316).
- **Member list** (owner Q2): one key per class for the results that depend on the class's members as a whole: `field_count`, `field_name`, `FieldType`, the range of `E0056`, a splice of the class's fields. **One key covers all members** (owner review R1): any member insertion or revealed member changes it; name lookups use their own member slots.
- **Completeness** (owner Q2): one key per class, read by the "so far" wording of `E0056` and `E0059` (decision 0021 §2, decision 0026 §6), and changed by the class's event "class complete".
- **Field records** (owner Q11): one key per field whose type construction fixes (decision 0021 §9), read by every result that uses the field's type.
- **Module lifecycle** (owner Q9): one key per module, changed when the module becomes Finalized ([§8](#8-across-modules)).

**Not keys** (owner D4): the **read log** (decision 0015 §6), the **memo tables** of `Memoize` and the **creation log** (decision 0022 §7–§8), the **type table** and the **created types** (decision 0020 §6), and the table of host-created token sequences (decision 0021 §7). Each belongs to the input revision, only grows, and makes the operation that reads it a function of its inputs: a recorded read gives the same answer, a memo entry is fixed for the input revision, and a re-created type is reused exactly when its inputs are equal (decision 0022 §7). A result that holds a created type's handle depends on nothing more.

**The construction record is not derived** (owner D5): the outcomes of blocks and hook runs, their rollback records and kept diagnostics, the units, the hook tables (decision 0026 §5) and the state of the walk are records of actions. No query recomputes them, and no event discards them; the field records are part of the record, and their key is what results depend on.

### 3. Which results record dependencies

- **Every per-declaration result** (owner Q4) records its dependencies: the **name resolution per owner** (a body or a type position), the **root types** (the types of each root expression, `Analysis::types`), the **check of each declaration** (`Analysis::checks`, functions, static functions, extern declarations and classes), the **header sites and signatures**, the **site values** (`comptime_value`), the **BIR** of each function, and the **per-created-type analyses** (`Analysis::instances`). The namespace and member tables (`FileScope`, `Members`) are the **keyed state** itself, updated in place by the events of [§4](#4-events), not results with a record.
- **Signature and body separately** (owner Q3): a function's signature result and its body's results (check, BIR) have **separate keys**. Checking a call depends on the **callee's signature** result, not on its body. Running code depends on the **BIR of every function the host serves** to it, transitively: a result computed by an evaluation (a site value) records the BIR of each function the evaluation called, and through it their dependencies.
- **Whole-file lists stay one-shot** (owner Q4): the file's diagnostic lists (`diagnostics`, `semantic_diagnostics`, `check_diagnostics`), the program table, the evaluation units and the BIR program are computed for the constructed program only ([§10](#10-the-final-analysis)), as today. They have no dependency record.
- **Every database lookup records its key** (owner D2): a lookup made for a note or a help (the imports help of decision 0025 §7, "did you mean", the hint that a name is a field, not a static function) records its slot like one made for the result itself, since the diagnostic is part of the result.
- *Amended 2026-12-27 (by [decision 0029 §10](0029-parameter-dependent-paths.md#10-memoize-creations-and-dependency-tracking), #359, accepted 2026-12-27):* **lookups made by the host** during an evaluation are database lookups too: the result of an evaluation that looked up the static function of a dependent path records the member slot (class, name), found or not, for a declared class of a module that is not Finalized, the class's completeness key when the "so far" wording of `E0059` is used, and the callee's signature result and BIR. Lookups on created types and on classes of Finalized modules record nothing ([§2](#2-the-changing-state-and-its-keys), [§8](#8-across-modules)). The factory's own check and BIR depend on no lookup.
- **The scope chain** (owner D3): a plain name in a body is looked up in its local scopes (parameters and compile-time bindings), then the module's namespace, then the built-in scope (decision 0005 §5, decision 0015 §5). Local scopes belong to the body and are no keys. A name found in the built-in scope **records the negative module slot** of the name, since a declaration of that name would take precedence (decision 0015 §5); a name found locally records nothing more. `Self` and paths on a class record the class's member slots; the first segment of a path in a project records the module slot of its name (the check against top-level modules reads the module tree, which is fixed).
- **Records are transitive** (owner review R2): a result that reads another result inherits that result's dependency record (or refers to it; the implementing task chooses), so that discarding a result discards everything computed from it.

### 4. Events

- **Only two edits** (owner D10): sema edits the program store only with `insert_decl` (a declaration into a module's root) and `insert_member` (a member into a class), and the AST journal undoes them on rollback (decision 0014 §2). The other edits of the store (remove, rename, move, replace) are not used by sema; a later use adds its events.
- **The events and the keys they change** (owner Q11; details: owner review R3):

| Event | Keys changed |
| --- | --- |
| an injected declaration (`insert_decl`), or its undoing on rollback | the name slot (module, name) |
| an injected member (`insert_member`), by a block or a hook run (owner Q11: hook injections are member edits), or its undoing | the member slot (class, name) and the class's member list |
| a class-level block finishes (committed, rolled back or not performed), so the class's state reveals the written members up to its next unfinished block (decision 0021 §10) | the member slots of the revealed members and the class's member list |
| the class's event "class complete" (decision 0026 §6) | the class's completeness key |
| a field's type is fixed, or a field record is discarded by a rollback (`end_field_records`, `construct.rs:382`) | that field's key |
| a module becomes Finalized (decision 0025 §14) | the module's lifecycle key |

- **Only these keys** (owner Q11): the end of a block, the class-complete event and a discarded field record change **only that class's keys**; nothing else is discarded by them. Today they advance the internal revision and discard everything ([Context](#context)).
- **A fixed field** (owner review R3): fixing a field's type records it; no valid result can have read the field before, since a request for an unfixed field's type fixes it at the request (decision 0021 §9). The event exists so that a field fixed again after a discarded record is seen afresh.

### 5. Injection, commit and rollback

- **Injection** (decision 0024 §11; owner Q1, Q2): an injection discards the results whose dependency records hold a key it changed ([§4](#4-events)) and nothing else.
- **Commit** (owner Q5): a commit **discards nothing by itself**. The edits it keeps were already events when they were made; the results computed in the transaction were computed in the state that the commit keeps. Only context-dependent results end with the transaction ([§6](#6-context-dependent-results)).
- **Rollback** (owner Q6): a rollback is treated as **the reverse edits**: undoing each injection is the event of [§4](#4-events) for its slot, member slot and member list, and the discarded field records are events of their fields. It discards the results that read a key the transaction changed; **everything else is kept**, including results computed during the run. The results computed during the run that read an injected name read its slot, so they are discarded with it.
- **Cancellation** (owner review R4): a canceled run rolls back (decision 0014 §4), so it is a rollback like any other; the operations that the cancellation abandoned store no result ("nothing canceled is memoized", architecture §6, unchanged). This amends "Everything memoized in its transaction is discarded" of decision 0014 §4: what the canceled transaction completed and did not depend on its edits is kept.
- **No early cutoff** (owner D7): a discarded result discards every result that read it, transitively, even if recomputing it would give an equal value; comparing values to stop the propagation is not part of 3c. Whether discarding is **eager** (at the event) or **lazy** (by checking versions when a result is read) is left to the implementing task; both give the same answers.
- **Discarded results stay allocated** (owner D8): as the analyses of earlier internal revisions do today, a discarded result is no longer read, but stays in memory until the input changes, because queries take `&self` and return references that may still be borrowed.

### 6. Context-dependent results

- **What they are** (owner Q7): results that depend on the run's context, not only on the keys they read:
  - an **`E0044`** caused by the nesting depth at which an evaluation started inside a block's or hook's run, where no deferral happens (decision 0014 §3, decision 0026 §7);
  - a **failure caused by a module that is Processing**, a cycle across modules (`HostError::Cycle`, decision 0025 §14), and the results that inherit it (a function's BIR whose build failed by it).
- **Rule** (owner Q7): such results are **marked context-dependent** and **discarded when the unit's transaction ends** (commit, rollback or cancellation), as every transaction-local result is today. A result that reads a context-dependent result is context-dependent itself.
- **Outside a transaction** (owner review Q1): a context-dependent result produced by a step of the walk that has no transaction, the fixing of a field's type at its walk step (decision 0021 §9), is discarded when that step ends.
- **Not context-dependent:** the failure of a `Memoize` miss is cached by its key (decision 0022 §8), except the failures that decision already excludes (`E0044` and cancellation), which stay uncached.

### 7. The transactional view, the memo journal and internal revisions

- **One analysis for the construction** (owner D6, D9, review R5): the chain of analyses per internal revision is replaced by **one analysis for the construction** whose results carry dependency records. The internal revision of decision 0014 §5 no longer discards anything; the implementing task may keep it as a counter of events. The analysis of the constructed program stays separate ([§10](#10-the-final-analysis)).
- **The transactional view** (decision 0014 §5, unchanged): queries during a run read the store as it stands, with the running transaction's uncommitted edits. A result computed from uncommitted edits read their keys, so a rollback discards it ([§5](#5-injection-commit-and-rollback)).
- **Snapshots per edit** (owner review R6; amends the #211 note): the analysis reads the store through a shared `Rc` snapshot, and **each edit makes the next read take a new snapshot**, instead of each internal revision. A valid result computed from an earlier snapshot stays valid: sema's edits only insert ([§4](#4-events)), nodes keep their IDs and contents, and the result recorded every key that an insertion changes. The store still copies itself at most once per edit while a snapshot shares it; the AST journal stays the only rollback mechanism.
- **The memo journal of #159 stays separate** (owner D6): it keeps recording memoizations for the rollback of results that depend on a dropped cycle. Rolling back a memoization that an event already discarded is a no-op (owner review R7); it never brings a discarded result back. Dependency tracking and the memo journal answer different questions: which results an event invalidates, and which results an abandoned operation left behind.
- **Evaluation diagnostics per result** (owner D6): the diagnostics of failed evaluations are stored **with the result** that produced them (the site value, the build), not in one list of the evaluation state (`evaluation.rs:736`), so that discarding a result discards its diagnostics, and a reused result brings them along.
- **Events with operations in progress** (owner review R8; generalizes the invariant at `evaluation.rs:744–750`): an event may happen while other operations are on the active stack (a block's run below its own injection; the requester's run below a nested construction's events, decision 0025 §14, R9.18), provided that it discards no result that an operation in progress still needs. This holds because an injection is made by the innermost run, whose frames keep their `Rc` of the BIR they started with (decision 0014 §5, unchanged), and because the events of a nested construction change only keys of the nested module, which the requester has not read ([§8](#8-across-modules)). A pending cycle whose memo-journal segment spans an event is handled by the no-op rule above; the implementing task checks with a test that rolling back such a segment never restores a discarded result.
- **C5 and C6 restated** (owner D9): **C5** (a query sees the modification): a result that read a key is discarded when the key changes, so a query after an injection sees the injected name; a negative lookup is a key ([§2](#2-the-changing-state-and-its-keys)), so "there is no `a`" is not read again after `a` is injected. **C6** (no stale results): a result is read only while it is valid, that is while none of the keys in its dependency record has changed since it was computed, and while its transaction is open if it is context-dependent. The tests at `database.rs:2567` and `database.rs:2620` pin conservative invalidation and are **rewritten**: the first counts events instead of analyses; the second asserts that a commit discards nothing, so `probe` is built once for both blocks ([Examples](#examples)).

### 8. Across modules

- **Finalized modules** (owner Q9): reading a **Finalized** module (its declarations, members, signatures, BIR) **records nothing**: a Finalized module never changes again in the input revision (decision 0026 §12: Finalized modules reject edits).
- **Written exported names** (owner D1): resolving an import or a qualified name reads the written exported declarations, which are fixed, and records nothing either (decision 0025 §6–§7).
- **Modules that are not Finalized** (owner Q9): a result that **observed a module that was not Finalized** records that module's **lifecycle key**, which changes when the module becomes Finalized. In 3c such an observation is a request into a Processing module, a cycle, whose failures are also context-dependent ([§6](#6-context-dependent-results)).
- **Nested constructions** (owner Q9): a nested module's injections and commits **invalidate nothing of the requester's work in progress**. The requester is suspended in its host call while the nested construction runs (decision 0025 §14), and it reads the nested module only once it is Finalized.
- **The own module** (decision 0025 §14, unchanged): uses of the module's own declarations follow the keys of [§2](#2-the-changing-state-and-its-keys).
- **Note for 3c.1** (gap G4, recorded on #382): nested module construction (decision 0025 §14, R9.18) breaks today's invariant that the internal revision advances only with a lone block run on the active stack or an empty stack (`evaluation.rs:744–750`), and the store must allow one transaction per module. Until this record is implemented, 3c.1 handles this **conservatively**: an event in a nested construction discards every derived result of the construction, as an advance does today, and the requester's run keeps only what its frames hold. [§7](#7-the-transactional-view-the-memo-journal-and-internal-revisions) states the invariant that replaces it.

### 9. Kept diagnostics

- **What a unit requested** (owner Q10): "the code a unit requested" (decision 0016 §8, decision 0021 §14, decision 0026 §9) becomes **the set of derived results that the unit read**, taken from **its own dependency record**, whether each was computed in the run or reused from earlier. The kept diagnostics of a failed or not performed block or hook run, and of a field's fixing, are collected from those results.
- **Mechanism only** (owner Q10): which diagnostics are kept, when they are reported, their labels, notes and helps, and the rule "unless the analysis of the constructed program reports the same code at the same primary span" are unchanged. Today's mechanism, the results of the current internal revision (`kept_diagnostics`, `construct.rs:631`), relies on a fresh analysis per event, which reuse removes.
- **Results still valid** (owner review Q2): the set is the results the unit read that are **still valid when the unit ends**, before its rollback detaches injected code. A result that an injection of the same run discarded described a state that no longer exists, for example "there is no `a`" before the run injected `a`; keeping its diagnostic would report an error the program does not have. Since a request for code with errors fails the run at once, this set has the same errors as today's.
- *Amended 2026-12-28 ([#408](https://github.com/mgerhold/backseat/issues/408), owner decision):* a field whose type its walk step fixes before a block runs is **not** one of the block's requests: the block did not read it. Today's mechanism kept it only because fixing a field was no event, so the fixing and the block shared an internal revision. This is the one change of output of this record: in the program of #375 (`y: Make(x);` before `comptime { helper(); }` in a class), the `E0005` (a name that is not found) at `y`'s type is still reported once, as the field's own diagnostic, and loses the label "needed when this compile-time block runs".

### 10. The final analysis

- **From scratch** (owner Q8): the analysis of the constructed program is **computed once, from scratch**, as today: its `FuncId`s number the functions in declaration order instead of by arena index (decision 0014 §5), and it sees complete classes. Tracking applies within construction only; nothing of the construction's analysis is carried over.
- **A unit ID independent of the program** (owner D11): evaluation units are validated under an ID that does not depend on the number of functions of the program (today one past the largest, `bir.rs:389`), so that an injected function does not change every unit's validation. The implementing task chooses the ID (for example a reserved value of the ID space).
- **Validation by callee** (owner review R9): validating a function's BIR against the program table reads the signatures of the functions it calls, and records them, not the whole table.

### 11. What stays out

(owner D12; 0024 §11, §19)

- **Reuse across input revisions** and a **replay policy** for reads and creations: a new input rebuilds everything (decision 0014 §6).
- **Early cutoff** ([§5](#5-injection-commit-and-rollback)).
- **Tracking in the final analysis** ([§10](#10-the-final-analysis)).
- **Keys below the declaration's parts:** expressions, statements and the parts of a signature are not tracked separately.
- **Persistent caches, Salsa** (architecture §9) and **parallel analysis** (architecture §10).
- **Incremental IDE analysis:** the language server analyzes each version anew (record 0028).

### 12. Observing reuse

- **Test-only counters** (owner Q12): the database keeps **`#[cfg(test)]` counters**: computations per kind of result and key (for example "BIR of `twice`", "check of `probe`", "lookup slot (`main`, `answer`)") and invalidations per kind and key. They are read by **unit tests in `backseat-sema`**, which compute nothing else from them; in other builds they do not exist, so no program and no dump can observe reuse. The existing test-only trace of block runs (`Construction::runs`, `construct.rs:266`) is a precedent.
- **Required tests** (owner review R10; each a unit test of `backseat-sema`):
  1. reuse after an injection: a function built before an unrelated injection is not built again ([Examples](#examples));
  2. a negative lookup: a check that did not find `answer` is recomputed after `answer` is injected, and then finds it;
  3. member slots: a check that did not find `Point::seen` is recomputed after `seen` is injected into `Point`; one that used `Point::other` is not;
  4. member list: a site using `field_count(Point)` is recomputed after a field is injected into `Point`, not after a static function is injected into another class;
  5. commit discards nothing; rollback discards the dependents of its edits only;
  6. a finished class-level block, a class-complete event and a discarded field record change only that class's keys;
  7. context-dependent results (`E0044` at a depth) do not survive their transaction;
  8. across modules: reading a Finalized module records nothing, and a nested construction invalidates nothing of the requester;
  9. kept diagnostics are the same with reuse as without.

### 13. The safety net

- **A conservative option** (owner Q13): the database gets a **hidden option** that restores conservative invalidation: every event discards every derived result of the construction, as today. It is not reachable from the CLI or the language server (owner review R10: a `#[doc(hidden)]` setter of `Database` and of the driver's `Compilation`, named by the implementing task).
- **A differential test** (owner Q13): a test runs **every fixture and every example both ways** and requires **identical diagnostics, dumps and exit statuses**. A difference is a tracking bug: a missing key shows as a stale result, which conservative mode does not have.

### 14. Diagnostics

No new codes (owner review R10): dependency tracking is not observable ([§12](#12-observing-reuse)), so no diagnostic changes. A violated invariant of the tracking (a result read after an event discarded it) is an internal error, like a violated invariant of the AST journal (decision 0014 §2).

### 15. Amendments

Each amended document gets a dated note (2026-12-27, by this record, *accepted* 2026-12-27) that names this record and links its section. The texts below are the substance of the notes.

- **[Decision 0014](0014-transactions-and-compile-time-blocks.md)** §5: invalidation tracks dependencies: an injection discards the results that read its keys, a commit discards nothing, a rollback is the reverse edits; context-dependent results end with the transaction; the internal revisions no longer discard; one analysis with dependency records replaces the analysis per internal revision ([§4](#4-events)–[§7](#7-the-transactional-view-the-memo-journal-and-internal-revisions)). §3 and §4: "the journal of #159" is sema's memo journal and stays separate; a canceled transaction is a rollback and keeps what does not depend on its edits.
- **[Decision 0016](0016-token-sequences-and-inject.md)** §8 and **[decision 0021](0021-reflection.md)** §14: the code a unit requested is the set of results it read, from its dependency record; the kept diagnostics themselves are unchanged ([§9](#9-kept-diagnostics)). Decision 0021 §9 and §10: a finished class-level block, the event "class complete" and a discarded field record change only that class's keys ([§4](#4-events)).
- **[Decision 0024](0024-milestone-3c-plan.md)** §11: the keys, events and rules of this record; "per declaration" names which results record dependencies ([§1](#1-terms)–[§3](#3-which-results-record-dependencies)).
- **[Decision 0025](0025-modules-imports-and-the-scheduler.md)** §14 (R9.18): "derived results memoized in either are discarded when that transaction ends" now applies to context-dependent results only; reading a Finalized module records nothing; a nested construction invalidates nothing of the requester's work ([§6](#6-context-dependent-results), [§8](#8-across-modules)).
- **[Decision 0026](0026-initialization-hooks-and-edit-ownership.md)** §9: the code a hook run requested, for its kept diagnostics, is the set of results it read ([§9](#9-kept-diagnostics)); hook injections are member edits ([§4](#4-events)).
- **[Architecture](../architecture/architecture.md)** §6 (the #211 paragraph): one analysis with dependency records replaces the analysis per internal revision; snapshots are taken per edit ([§7](#7-the-transactional-view-the-memo-journal-and-internal-revisions)). §9: dependency tracking within an input revision as decided here, with the conservative option as a safety net.

## Examples

Single files unless noted; the counters are those of [§12](#12-observing-reuse).

### Reuse after an injection, and a negative lookup

```text
function main() ~> I32 { 0 }
function base() ~> I32 { 1 }
function twice() ~> I32 { base() + base() }
function probe() ~> I32 { answer() }

comptime {
    twice();
    inject(`{ function answer() ~> I32 { 42 } }`);
    probe();
}

comptime {
    twice();
}
```

1. The first block's body check reads the slots `twice`, `inject` (absent in the namespace, found among the built-ins, [§3](#3-which-results-record-dependencies)) and `probe`.
2. Its run builds the BIR of `twice`, which reads the slot `base`, the signature of `base` and, for running, the BIR of `base`.
3. Suppose a test asked for the check of `probe` before the run: `E0005`, ``cannot find `answer` ``, with the **negative** slot (`main` module, `answer`) in its record.
4. The injection inserts `answer`: the slot `answer` changes. The check of `probe` is discarded; the BIR of `twice` and `base` and the block's own check are not.
5. `probe()` builds `probe`'s BIR: its check is computed again, finds `answer`, and has no error.
6. The commit discards nothing (owner Q5). The second block's run reuses the BIR of `twice`.

Counters: "BIR of `twice`" computed once, "BIR of `base`" once, "check of `probe`" twice, "invalidations of slot `answer`" one. Under conservative invalidation (the safety net), `twice` is built twice; the diagnostics, dumps and exit status are the same.

### Members and the member list

```text
class Point {
    x: I32;
    comptime {
        inject(`{ function seen() ~> I32 { $(field_count(Point)) } }`);
    }
    y: I32;
}

function main() ~> I32 { Point::seen() }
```

- While the block runs, `Point`'s state is `x` and the run's injections (decision 0021 §10). A check that looks up `Point::seen` before the injection reads the member slot (`Point`, `seen`) and fails; the injection changes that slot and `Point`'s member list, so it is discarded.
- The splice `$(field_count(Point))` reads `Point`'s member list. When the block finishes, the state reveals `y`: the member slot (`Point`, `y`) and the member list change ([§4](#4-events)), so a value of `field_count(Point)` computed during the run is discarded; results that read only module slots are kept.
- When the walk passes `y` and the event "class complete" is raised, only `Point`'s completeness key changes: an `E0056` worded "so far" is discarded, nothing else.

### A rollback

```text
function main() ~> I32 { 0 }
function base() ~> I32 { 1 }
function uses() ~> I32 { helper() }

comptime {
    base();
    inject(`{ function helper() ~> I32 { base() } }`);
    uses();
    inject(`{ function helper() ~> I32 { 2 } }`);
}
```

The run builds `base`'s BIR, injects `helper`, and builds the BIR of `uses`, whose check finds `helper` in its slot. The second injection is a duplicate (`E0004`); the host refuses, and the block rolls back. Undoing the first injection is the event on the slot `helper`: the results that read it (the check and BIR of `uses`, the check and BIR of `helper`) are discarded. `base`'s BIR, computed during the run, is kept (owner Q6). The final analysis checks `uses` again and reports its `E0005`. The kept diagnostics of the block are collected from the results its run read that are still valid before the rollback ([§9](#9-kept-diagnostics)).

### Across modules (a project)

```text
// src/a.bs
import b::count;

comptime {
    count();
}
```

```text
// src/b.bs
export function count() ~> I32 {
    1
}
```

Module-path order constructs `a` first. Its block requests `count`'s signature and BIR, a request into `b`, which is NotStarted: `b` is constructed inside the host call (decision 0025 §14) and becomes Finalized, which changes `b`'s lifecycle key; nothing of `a` read it. The block's results then read `count` in the Finalized `b` and **record nothing** for it (owner Q9). Had `b`'s construction requested `a`, which is Processing, the cycle's failures would be context-dependent and record `a`'s lifecycle key; they end with the transaction.

### A test-only counter (sketch)

```rust
#[test]
fn a_function_built_before_an_unrelated_injection_is_reused() {
    let db = database(EXAMPLE); // the first example above
    db.program().unwrap();
    let twice = function(&db, "twice");
    assert_eq!(db.counters().computations(Kind::Bir, twice), 1);
    assert_eq!(db.counters().invalidations(Kind::Bir, twice), 0);
}
```

The names are the implementing task's choice.

## Alternatives

The owner chose among options on #382; the alternatives below are the ones not chosen, followed by those of the review.

- **Separate keys for a declaration and for an absent name, or one key per namespace** (owner Q1): two kinds of key would need a rule for the moment a name appears; one key per namespace makes every injection discard every lookup, which is conservative invalidation again for names.
- **One key per class, or member slots only** (owner Q2): one key per class would discard every member lookup on every injection into the class; slots alone cannot express `field_count`, which depends on all members.
- **One key per function for signature and body** (owner Q3): a change in a callee's body would discard the checks of all its callers, whose types depend only on its signature.
- **Recording only BIR and sites, or making every result incremental** (owner Q4): the first leaves name resolution and checks conservative, which the 3c.3 criterion needs; the second would need tracking for the whole-file lists, which are computed once for the constructed program.
- **A commit discarding everything since `begin`** (owner Q5): the results in the transaction were computed in the state that the commit keeps.
- **A rollback discarding everything since `begin`, plus dependents** (owner Q6): results that did not read the rolled-back edits are valid in the restored state.
- **The nesting depth in the key, or never memoizing context-dependent results** (owner Q7): the depth in the key multiplies entries for a rare failure; never memoizing would change the #159 behavior during a run.
- **Carrying tracking into the final analysis** (owner Q8): its `FuncId` numbering and complete classes differ, so few results could be reused, for a second set of rules.
- **Uniform keys across modules, or discarding everything on any module change** (owner Q9): a Finalized module never changes, so keys for it would only cost; the second would make nested constructions discard the requester's work.
- **Never reusing kept diagnostics across units** (owner Q10): a unit that reused a result with an error would lose the diagnostic that it needed.
- **One key per class for walk progress, or walk steps that discard everything** (owner Q11): the first discards every member lookup at each finished block; the second keeps the cost of today's advances at every block.
- **A `#[doc(hidden)]` counting API, or dumping dependencies** (owner Q12): either makes reuse observable outside tests.
- **Targeted tests only, or a debug assertion that recomputes** (owner Q13): targeted tests miss keys nobody thought of; recomputing in debug builds doubles every test's cost without covering the dumps and exit statuses.
- **Review (owner review Q1, Q2, R1):**
  - **Discarding context-dependent results of a field's fixing at the module's next event:** the walk step is the unit that produced them, and the next event may be far away.
  - **Keeping the diagnostics of every result a unit read, discarded ones included:** an `E0005` for a name that the run itself injected would describe no state the program was in when the unit failed.
  - **Separate member-list keys for fields and static functions:** one key is simpler and costs only rare recomputations.

## Consequences

- **Documents changed with this record:** this record, the book's summary and the dated notes of [§15](#15-amendments) in decisions 0014, 0016, 0021, 0024, 0025 and 0026 and in architecture §6 and §9.
- **The implementation task of 3c.3 for dependency tracking** (created with the story of 3c.3, after 3c.2 is validated and records 0027 and 0028 are accepted; it adds its tests and documentation, and every bug fix a regression test):
  - keys and versions ([§2](#2-the-changing-state-and-its-keys)); dependency records on every per-declaration result, transitive ([§3](#3-which-results-record-dependencies)); the events of `insert_decl`, `insert_member`, their undoing, finished blocks, class completion, field records and Finalized modules ([§4](#4-events));
  - one analysis for the construction instead of the chain of `Analyses`; snapshots per edit; evaluation diagnostics per result; the memo journal kept, with no-op rollback of discarded results; context-dependent marks ([§5](#5-injection-commit-and-rollback)–[§7](#7-the-transactional-view-the-memo-journal-and-internal-revisions));
  - lifecycle keys and Finalized reads across modules, and the replacement of 3c.1's conservative handling of nested constructions ([§8](#8-across-modules));
  - kept diagnostics from the units' dependency records ([§9](#9-kept-diagnostics));
  - the unit validation ID independent of the program and validation by callee ([§10](#10-the-final-analysis));
  - the `#[cfg(test)]` counters and the tests of [§12](#12-observing-reuse); the tests at `database.rs:2567` and `database.rs:2620` rewritten;
  - the hidden conservative option and the differential test over all fixtures and examples ([§13](#13-the-safety-net));
  - the crate documentation of `backseat-sema` (`construct.rs`, `database.rs`, `evaluation.rs`) and architecture §6 and §9 updated to what is implemented.
- **Note for the 3c.1 implementation** (gap G4; to be added to the 3c.1 issue): nested module construction breaks the invariant at `evaluation.rs:744–750`, and the store must allow one transaction per module; 3c.1 handles events in nested constructions conservatively until this record is implemented ([§8](#8-across-modules)).
- **Behavior that changes for existing programs:** none. Analysis does less work after injections, commits, finished blocks and class completions; the differential test checks that nothing else changes.
- **Left to later records:** reuse across input revisions and a replay policy, early cutoff, incremental IDE analysis (record 0028 and later), Salsa (architecture §9).

