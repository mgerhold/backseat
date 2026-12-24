# 0012 — Roadmap amendment: Milestone 3 in three slices

## Status

*Accepted* (approved by the project owner, 2026-12-14, [#219](https://github.com/mgerhold/backseat/issues/219)). The project owner decided to split Milestone 3 while planning it ([#189](https://github.com/mgerhold/backseat/issues/189), 2026-12-14) and answered the questions of this record before drafting ([#197](https://github.com/mgerhold/backseat/issues/197), comment "Owner preferences", 2026-12-14).

Amended 2026-12-22 (by [decision 0019](0019-milestone-3b-plan.md), [#315](https://github.com/mgerhold/backseat/issues/315), approved by the project owner 2026-12-22): the deliverables of Milestone 3b are refined in roadmap §5.2, as the [Consequences](#consequences) anticipated ([decision 0019 §1](0019-milestone-3b-plan.md#1-roadmap-and-records)); criteria C3 and C7 keep their texts.

The column "Source" in the overview records where each answer came from.

Amended 2026-12-24 (by [decision 0024](0024-milestone-3c-plan.md), [#364](https://github.com/mgerhold/backseat/issues/364), *proposed*, pending the project owner's approval): the deliverables of Milestone 3c are refined in roadmap §5.3, which is split into three sequential sub-slices, 3c.1, 3c.2 and 3c.3, each validated by one of the criteria C8, C9 and C10 with its own fixtures ([decision 0024 §1](0024-milestone-3c-plan.md#1-roadmap-sub-slices-and-records)), as the [Consequences](#consequences) anticipated; C8–C10 keep their texts.

## Context

[Roadmap §5](../architecture/roadmap.md#5-milestone-3--metaprogramming-proof-of-concept) lists nine deliverables and eleven acceptance criteria for Milestone 3. Together they cover most of the metaprogramming model:
- compile-time injection, AST edits with identity and transactions with rollback;
- the capability gate of the compiler host interface, moved there from Milestone 2 by [decision 0011 §7](0011-execution-policy.md#7-roadmap-amendment);
- types as values, reflection, classes and type factories with nominal identity;
- file-based modules, imports, initialization, lifecycle hooks and the declaration scheduler;
- declaration-level dependency tracking and IDE features for generated declarations.

The roadmap's strategy is small vertical slices, each producing an observable, tested capability ([roadmap §1](../architecture/roadmap.md#1-strategy)). Milestone 3 as written would be one long slice with several independent risks: transactional state, reflection and nominal identity, and semantic dependencies across files. The roadmap has been amended by a decision record before (decision 0011 §7 moved a criterion from Milestone 2 to Milestone 3).

This record splits Milestone 3 into three slices and assigns every deliverable and criterion to one of them. It makes no language or architecture decision, and it does not plan Milestones 3b and 3c in detail; only Milestone 3a is planned now (#189).

## Decision

### Overview

| # | Question | Rule | Source |
| --- | --- | --- | --- |
| 1 | Slices | **3a** injection, transactions and the capability gate, within one file; **3b** types as values, reflection, classes and factories; **3c** modules, imports, hooks, the scheduler and IDE features | owner (planning, #189) |
| 2 | Deliverables | each deliverable goes to the slice it depends on; three are split (§2) | owner (#197) |
| 3 | Criteria | 1, 2, 4, 5, 6 and 11 → 3a; 3 and 7 → 3b in full; 8, 9 and 10 → 3c; texts kept verbatim | owner (planning: 3a and criterion 10; #197: criteria 3 and 7) |
| 4 | Notes of §5 | split by topic: visibility and checkpoint rules → 3c, injection API → 3a, reflection API → 3b | owner (#197) |
| 5 | Structure | §5 keeps its title and goal and gets §5.1–§5.3; later sections keep their numbers; §1 gets three rows; references point to the subsection | owner (#197) |
| 6 | Follow-ups | #181 is absorbed into 3a; #110 and #93 stay unscheduled | owner (planning, #197) |

### 1. Slices

- **Milestone 3a — injection, transactions and the capability gate** (roadmap §5.1): compile-time code in one file injects declarations inside an AST transaction that can be rolled back, and the program then compiles and runs natively. External capabilities requested by compile-time code are granted or denied explicitly. It addresses the transactional-state part of the milestone's risk.
- **Milestone 3b — types as values, reflection, classes and factories** (roadmap §5.2): it addresses reflection and nominal identity.
- **Milestone 3c — modules, imports, hooks, the scheduler and IDE features** (roadmap §5.3): it addresses semantic dependencies across files and declaration scheduling.

The order 3a → 3b → 3c follows the dependencies: reflection and factories (3b) inspect and generate declarations through the injection and transaction machinery of 3a, and the scheduler, modules and hooks (3c) order compile-time actions whose single-file form 3a and 3b establish.

### 2. Deliverables

Deliverables are split by dependency (owner). Three deliverables are split; the others move whole.

| Former deliverable (§5) | Slice | Note |
| --- | --- | --- |
| D1 First-class compile-time type values and basic reflection handles. | 3b | |
| D2 Minimal type factory support preserving fresh nominal identity; explicit sharing/memoization tested once a minimal facility exists. | 3b | |
| D3 Token sequence construction and `inject(...)` using the originating compile-time call site. | 3a | |
| D4 Stable AST IDs, provenance, capability-checked edits and transactions with rollback. | 3a, 3c | **split:** the deliverable stays in 3a, where edits run inside the capability gate; edit capabilities tied to module ownership → 3c |
| D5 Revision-aware semantic database and dependency invalidation, initially conservative. | 3a, 3c | **split:** the transactional view and conservative invalidation → 3a; declaration-level dependency tracking → 3c |
| D6 File-based module discovery, imports, initialization, lifecycle state, sequential declaration scheduling and declaration-level dependency tracking. | 3c | |
| D7 Minimal class/module lifecycle hooks and partial declaration reflection sufficient to validate the design. | 3b, 3c | **split:** partial declaration reflection → 3b; lifecycle hooks → 3c |
| D8 Basic IDE navigation/hover for supported declarations, including source provenance of generated declarations where feasible. | 3c | |
| D9 A capability gate in the compiler host interface: granted and denied capabilities, with diagnostics. | 3a | moved from Milestone 2 by decision 0011 §7 |

Added by this record (owner, review of PR [#218](https://github.com/mgerhold/backseat/pull/218)): compile-time blocks among the declarations of a file, with expression statements and a minimal unit type, as a 3a deliverable. The former §5 had no such item; it is a prerequisite of criteria C1 and C2, and its spellings are decided by [#198](https://github.com/mgerhold/backseat/issues/198).

### 3. Acceptance criteria

Every criterion keeps its text verbatim; none is split (owner). Numbers are the positions in the former §5.

| Former criterion (§5) | Slice | Note |
| --- | --- | --- |
| C1 A compile-time block injects a function; a later declaration resolves and calls it, … | 3a | |
| C2 A helper invoked by a compile-time block injects at that originating call site. | 3a | |
| C3 Reflection observes the declarations introduced so far in a partially constructed class or module. | 3b | in full: it covers a class and the single-file module; multi-file modules add nothing new to it |
| C4 A rename or move preserves AST node identity. … | 3a | validated at the level of the AST store's API; a source-level edit API comes with reflection in 3b |
| C5 A semantic query sees modifications within an active transaction. … | 3a | |
| C6 Queries after rollback or commit cannot return stale results … | 3a | |
| C7 Independent factory invocations yield distinct nominal types … | 3b | in full: it comes with factories; 3a's own guarantee that injections are not replayed is covered by C5 and C6 |
| C8 Legal circular imports are accepted in the supported subset; … | 3c | |
| C9 Module initialization precedes ordinary processing … | 3c | |
| C10 IDE analysis can cancel or report a blocked evaluation … | 3c | with the other IDE features (owner, planning) |
| C11 Unsupported compiler intrinsics or external capabilities are rejected … | 3a | moved from Milestone 2 by decision 0011 §7 |

### 4. Notes of §5

The two closing notes of §5 are split by topic (owner):
- "Before implementing the complete scheduler, specify the minimum cross-module declaration visibility and checkpoint rules required by these examples." → 3c, which has the scheduler, with a remark that 3a fixes only the order of compile-time blocks within one file ([#199](https://github.com/mgerhold/backseat/issues/199)).
- "Define a minimal reflection and injection API without treating provisional language spellings as settled." → the injection API to 3a, the reflection API to 3b. Both keep the caution about provisional spellings.

### 5. Roadmap structure and references

- **§1:** the row of Milestone 3 becomes three rows, 3a, 3b and 3c, each with its outcome and the part of the main architectural risk it addresses.
- **§5** keeps its heading "Milestone 3 — Metaprogramming proof of concept" and the overall goal, followed by a note naming this record. It gets the subsections §5.1 (3a), §5.2 (3b) and §5.3 (3c), each with its goal, deliverables and acceptance criteria; split items name their other part.
- **Later sections keep their numbers** (owner), so links to §6–§9 stay valid.
- **References** to Milestone 3 elsewhere point to the subsection where the referenced item now lives: the capability gate and AST transactions to §5.1 (architecture §4.1, §12 and §14; decisions 0010 and 0011; the crate documentation of `backseat-ast`), the remaining items to §5. The README names Milestone 3a as next.

### 6. Follow-ups

- [#181](https://github.com/mgerhold/backseat/issues/181) (the review items bound by decision 0010) is absorbed into Milestone 3a: decided in [#201](https://github.com/mgerhold/backseat/issues/201) and implemented by [#212](https://github.com/mgerhold/backseat/issues/212).
- [#110](https://github.com/mgerhold/backseat/issues/110) (no network in fixture runs) and [#93](https://github.com/mgerhold/backseat/issues/93) (portable native executables) stay unscheduled: the capability of Milestone 3a acts only at compile time, and the fixture programs do no runtime I/O.

## Alternatives

- **One milestone, as written.** No amendment is needed, but the slice would combine three independent risks, take a long time to show an observable result, and contradict the slice strategy of roadmap §1.
- **Two slices** (for example, 3a with injection, transactions, the gate, reflection and factories, and 3b with modules, the scheduler and IDE features; or 3a with everything in one file and 3b with everything across files). Fewer planning rounds, but the first slice would still combine transactional state with reflection and nominal identity, which need different decisions (AST transactions versus type values and factory identity).
- **Other cuts:**
  - **By layer** (all AST edits and transactions first, then the semantic database, then evaluation): a layer alone produces no observable capability, against roadmap §1.
  - **Four slices, with the IDE features separate:** the IDE criterion (C10) and provenance (D8) are small and depend on the scheduler and on generated declarations across files; a slice of their own would add planning without a separate risk.
  - **The capability gate as its own slice or as a Milestone 2 follow-up:** decision 0011 §7 moved it to Milestone 3 so that the gate has a compile-time counterpart to test against; 3a is the first slice in which compile-time code performs actions.
- **Splitting criteria 3 and 7** (C3 into a class part in 3b and a module part in 3c; C7 into a no-replay part in 3a and a factory part in 3b). Rejected by the owner: C3 needs nothing from multi-file modules, and 3a's no-replay guarantee for injections is already covered by C5 and C6.
- **Criterion 10 in 3a**, since cancellation of a blocked evaluation matters for effectful blocks too. Rejected by the owner: the IDE features belong together in 3c, and the language server reports new syntax only through the existing path in 3a.
- **D5 entirely in 3a** (the whole revision-aware database with dependency invalidation). Declaration-level dependency tracking needs declarations across files and the scheduler; within one file, conservative invalidation suffices.
- **Renumbering:** separate top-level sections for 3a–3c (§5–§7), moving Milestones 4–6 to §8–§10. It would break links to §6–§9 throughout the documents; rejected by the owner in favor of subsections.

## Consequences

- **[Roadmap](../architecture/roadmap.md)** §1 and §5 are amended as described in §5 of this record; the note of §4 on the moved criterion names Milestone 3a.
- **References** to Milestone 3 in the architecture document, decisions 0010 and 0011, the README and the crate documentation of `backseat-ast` point to the subsection where the referenced item now lives (§5).
- **Epic [#189](https://github.com/mgerhold/backseat/issues/189)** plans Milestone 3a. Its acceptance criteria are criteria 1, 2, 4, 5, 6 and 11. Milestones 3b and 3c are planned later and may refine their own deliverables when they are planned, by amending this split.
- This record blocks [#198](https://github.com/mgerhold/backseat/issues/198), [#200](https://github.com/mgerhold/backseat/issues/200), [#201](https://github.com/mgerhold/backseat/issues/201) and [#217](https://github.com/mgerhold/backseat/issues/217).
