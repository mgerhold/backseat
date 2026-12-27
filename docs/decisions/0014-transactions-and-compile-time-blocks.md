# 0014 — AST transactions and effectful compile-time blocks in Milestone 3a

## Status

*Accepted* (approved by the project owner, 2026-12-15, [#200](https://github.com/mgerhold/backseat/issues/200)). The project owner gave preferences before drafting ([#200](https://github.com/mgerhold/backseat/issues/200), comment "Owner preferences", 2026-12-14), some of them while planning Milestone 3a ([#189](https://github.com/mgerhold/backseat/issues/189), 2026-12-14). The column "Source" in the overview records where each answer came from; rules marked "proposed" were proposed by this record and accepted with it.

This record amends [decision 0010](0010-interpreter-and-host-interface.md) (host interface §4, evaluation units and memoization §5, checked BIR per function §6, reentrancy §7) and [decision 0011](0011-execution-policy.md) (budgets and the nesting deferral §1, cancellation §3), and settles open points of [architecture §6, §7 and §9](../architecture/architecture.md#6-semantic-state-management).

Amended 2026-12-15 (by [decision 0016](0016-token-sequences-and-inject.md), [#199](https://github.com/mgerhold/backseat/issues/199), approved by the project owner 2026-12-15): `Provenance::Injected` gains the span of the `inject` call ([§1](#1-edits-and-identity)); the outcome of a block that is not performed or fails keeps the `E0005` diagnostics of the functions its run requested, and those whose name a later block injected are reported with a note after the last block ([§3](#3-blocks-as-scheduled-actions), [§7](#7-temporary-inconsistency-and-failure)); the host's steps of `inject` are fixed ([§8](#8-host-interface)). The other rules of this record stay valid.

Amended 2026-12-20 (note of [#209](https://github.com/mgerhold/backseat/issues/209), approved by the project owner 2026-12-20): a block whose chain exceeds the nesting limit fails with `E0044` at its `comptime` keyword ([§3](#3-blocks-as-scheduled-actions)).

Amended 2026-12-21 (note of [#211](https://github.com/mgerhold/backseat/issues/211), approved by the project owner 2026-12-21): the analysis of each internal revision reads the program store through a shared `Rc` snapshot; the journal stays the only rollback mechanism ([§5](#5-queries-in-a-transaction)).

Amended 2026-12-21 (note of [#262](https://github.com/mgerhold/backseat/issues/262), approved by the project owner 2026-12-21): the AST dump shows only each block's outcome, not its rolled-back declarations ([§2](#2-journal-commit-and-rollback)).


Amended 2026-12-22 (by [decision 0019](0019-milestone-3b-plan.md), [#315](https://github.com/mgerhold/backseat/issues/315), approved by the project owner 2026-12-22): the action "construct the program" also runs the compile-time blocks of classes, together with the module-level blocks in source order ([§3](#3-blocks-as-scheduled-actions), [decision 0019 §7](0019-milestone-3b-plan.md#7-introduced-so-far)). The other rules of this record stay valid.

Amended 2026-12-22 (by [decision 0021](0021-reflection.md), [#320](https://github.com/mgerhold/backseat/issues/320), approved by the project owner 2026-12-22): the action "construct the program" walks each class member by member, fixes each field's type once when it reaches the field (or earlier, at a request) and runs class-level blocks in source order with the module-level ones ([§3](#3-blocks-as-scheduled-actions), [decision 0021 §9](0021-reflection.md#9-construction-order)).

Amended 2026-12-24 (by [decision 0024](0024-milestone-3c-plan.md), [#364](https://github.com/mgerhold/backseat/issues/364), *accepted* 2026-12-25): construction is per module. Every module's initialization runs first; each module's walk runs its blocks in source order and raises the event "class complete" at the end of each class, whose hooks run as scheduled actions, each in its own transaction, like block runs; a compile-time request into another module first constructs that module to Finalized ([§3](#3-blocks-as-scheduled-actions); [decision 0024 §7](0024-milestone-3c-plan.md#7-cross-module-construction), [§9](0024-milestone-3c-plan.md#9-hooks)). Invalidation is no longer conservative within an input revision: an edit, commit or rollback discards only the derived results that depend on what changed, tracked per declaration including negative lookups; a new input still discards everything ([§5](#5-queries-in-a-transaction), [§6](#6-database-input) unchanged; [decision 0024 §11](0024-milestone-3c-plan.md#11-dependency-tracking)). The other rules of this record stay valid.

Amended 2026-12-25 (by [decision 0025](0025-modules-imports-and-the-scheduler.md), [#371](https://github.com/mgerhold/backseat/issues/371), *accepted* 2026-12-27): a module requested during construction is constructed inside the requester's host call, in its own transactions; a rollback of the requester does not undo it. A cancellation rolls back the running blocks only, and the next analysis resumes the interrupted walks at their canceled blocks ([§3](#3-blocks-as-scheduled-actions), [§4](#4-budgets-and-cancellation); [decision 0025 §14](0025-modules-imports-and-the-scheduler.md#14-the-scheduler)).

Amended 2026-12-27 (by [decision 0026](0026-initialization-hooks-and-edit-ownership.md), [#377](https://github.com/mgerhold/backseat/issues/377), *accepted* 2026-12-27): `Provenance::Injected` names its origin, a block or a hook run (registration and class) ([§1](#1-edits-and-identity)); the walk raises "class complete" when it passes a class's last member, and for a class injected at the module level when its block commits; each hook run is an action in its own transaction with an outcome, fresh budgets and cancellation like a block's ([§3](#3-blocks-as-scheduled-actions), [§4](#4-budgets-and-cancellation)); the host's `inject` also serves hook runs, inserting at the end of the hook's class, and checks before every edit that the target is the run's own module and not Finalized, a violation being an internal error ([§8](#8-host-interface)); see [decision 0026 §6](0026-initialization-hooks-and-edit-ownership.md#6-the-event-class-complete)–[§8](0026-initialization-hooks-and-edit-ownership.md#8-what-a-hook-sees-and-may-inject), [§10](0026-initialization-hooks-and-edit-ownership.md#10-provenance-and-the-creation-log), [§12](0026-initialization-hooks-and-edit-ownership.md#12-edit-ownership). The other rules of this record stay valid.

Amended 2026-12-27 (by [decision 0027](0027-dependency-tracking-and-invalidation.md), [#382](https://github.com/mgerhold/backseat/issues/382), *accepted* 2026-12-27): invalidation tracks dependencies within an input revision: an injection discards only the results that read the name slot, member slot or member list it changes; a commit discards nothing; a rollback is treated as the reverse edits and discards only their dependents, also for a canceled run; context-dependent results (an `E0044` at a nesting depth, a failure caused by a module that is Processing) are discarded when the transaction ends. The internal revisions no longer discard results; one analysis with dependency records replaces the analysis per internal revision. "The journal of #159" is sema's memo journal, not the AST journal of [§2](#2-journal-commit-and-rollback), and stays separate ([§3](#3-blocks-as-scheduled-actions), [§4](#4-budgets-and-cancellation), [§5](#5-queries-in-a-transaction); [decision 0027 §1](0027-dependency-tracking-and-invalidation.md#1-terms), [§5](0027-dependency-tracking-and-invalidation.md#5-injection-commit-and-rollback)–[§7](0027-dependency-tracking-and-invalidation.md#7-the-transactional-view-the-memo-journal-and-internal-revisions)). The other rules of this record stay valid.

## Context

[Milestone 3a](../architecture/roadmap.md#51-milestone-3a--injection-transactions-and-the-capability-gate) lets a compile-time block among the declarations of a file inject declarations into the same file. Its reference program `examples/inject-helper.bs` ([#189](https://github.com/mgerhold/backseat/issues/189)) is, with the spellings of [#198](https://github.com/mgerhold/backseat/issues/198) and the token-sequence delimiter of [#199](https://github.com/mgerhold/backseat/issues/199) still shown as the placeholder `⟨tokens⟩ … ⟨/tokens⟩`:

```text
function emit() ~> Unit {
    inject(⟨tokens⟩ function answer() ~> I32 { 42 } ⟨/tokens⟩);
}

comptime {
    emit();
}

function main() ~> I32 { answer() }
```

Agreed architecture:
- **Decision 5** ([architecture §7](../architecture/architecture.md#7-ast-storage-and-transactions)): ID-based AST storage with stable identities and transactional edits. Rename and move keep a node's identity; removal and replacement detach the original as an independently owned value, and a replacement has its own identity. Each `comptime` block defines an AST transaction whose changes are visible to queries inside it. An uncaught error rolls them back and preserves the original subtree in an error wrapper for diagnostics and tooling; temporary semantic invalidity doesn't cause rollback; external side effects are not rolled back. The mechanism (journal, copy-on-write, snapshots) is open.
- **Decision 4** ([architecture §6](../architecture/architecture.md#6-semantic-state-management)): injecting a declaration and executing an effectful compile-time block are state-changing actions, scheduled and tracked; ordinary query invalidation must not replay them.
- **Decision 7** ([architecture §9](../architecture/architecture.md#9-incremental-computation)): conservative invalidation is allowed; compile-time action scheduling is distinct from query recomputation.
- The [language design record §15](../language/language-design-decisions.md#15-token-sequences-asts-and-generated-declarations): one `comptime` block is one AST-edit transaction; a helper called by compile-time code injects at the originating compile-time call site.

Current state:
- **`backseat-ast`** has one arena per node kind with typed IDs that are never reused, a provenance column with only `Provenance::Source(Span)`, the file root as a list of functions, allocation bottom-up, and one edit, `Ast::set_function_name`. At most one parent per node is not enforced; removal, replacement and transactions are not implemented.
- **`backseat-sema`** owns one input (text, AST, syntax diagnostics, execution policy) with a `Revision`; `set_input` discards all derived results. Evaluations are memoized per site and revision ([decision 0010 §5](0010-interpreter-and-host-interface.md#5-evaluation-unit-and-results)). Every memoization is journaled so that abandoned work can be rolled back ([#159](https://github.com/mgerhold/backseat/issues/159)), and an evaluation that would start on a full active stack is deferred: the stack is abandoned and repeated later ([decision 0011 §1](0011-execution-policy.md#1-budgets), [#162](https://github.com/mgerhold/backseat/issues/162)). Decision 0011 §1 notes that effectful evaluation must not be repeated, so deferral has to be revisited here.
- **Grammar** ([#198](https://github.com/mgerhold/backseat/issues/198), decision 0013, accepted): `comptime { … }` is an unnamed declaration of the file with its own node kind, ID and provenance, named `comptime@L:C`; its body is a block of expression statements; `Unit` and the literal `unit` exist. The file root lists functions and blocks in source order.

**Out of scope:** the grammar (#198); token sequences, `inject` and its language rules, the visibility of names between blocks, and whether `inject` can generate a block (#199); capabilities and how the results of external reads are recorded ([#201](https://github.com/mgerhold/backseat/issues/201)); a source-level edit API (Milestone 3b); edit capabilities and module ownership (Milestone 3c); implementation.

## Decision

### Overview

| # | Question | Rule | Source |
| --- | --- | --- | --- |
| 1 | Edits and identity | insert, remove, replace, rename and move for declarations; replace and move for expressions; rename and move keep the ID, replacement gets a new one and detaches the original, which stays in the store with its ID; generated nodes have `Provenance::Injected` naming the block | owner (#200: operations, node kinds, identity), proposed (API, provenance) |
| 2 | Journal | an undo journal in `Ast`; `begin`, `commit`, `roll_back`; edits require an active transaction; no nesting, misuse is an `AstError` that sema reports as an internal error; rollback detaches the transaction's declarations, which stay in the store | owner (planning: journal; #200: misuse, no nesting), proposed (API, contents) |
| 3 | Blocks as actions | the database runs the action "construct the program" once per revision, before ordinary analysis: every block of the input in source order, each in its own transaction; never memoized, never replayed, never deferred | owner (planning, #200) |
| 4 | Budgets and cancellation | fresh step and call-depth budgets per block; a canceled block rolls back, and the next analysis runs it and the later blocks again from the start | owner (planning, #200) |
| 5 | Queries in a transaction | queries read the store as it stands; derived results belong to an internal revision that every edit, commit and rollback advances, which discards them | owner (#200: discard at commit and rollback), proposed (discard at every edit) |
| 6 | Database input | the lowered AST stays the input; the constructed program is derived by the action; a new input or policy reruns every block | owner (#200) |
| 7 | Inconsistency and failure | invalid intermediate states are recoverable query results; only an uncaught execution failure rolls back; errors in injected code are ordinary diagnostics | owner (#200), proposed (diagnostics of a failed block) |
| 8 | Host interface | `Host::inject(handle)` with an opaque token-sequence handle; the originating site is the block whose run the host serves; `HostError::Rejected` | owner (#200: `inject` uses insert), proposed (method, error) |
| 9 | Amendments | decision 0010 §4–§7, decision 0011 §1 and §3, architecture §6, §7, §9 and §14 | owner (issue), proposed (0010 §6) |

### 1. Edits and identity

**Node kinds** (owner): Milestone 3a edits **declarations** (functions and compile-time blocks) and **expression subtrees**. Statements, bindings, blocks, parameter lists and type expressions have no edits of their own; they change only as parts of a declaration or expression subtree. `inject` uses only *insert*; the other operations are needed for criterion 4 and are tested at the level of the store's API (owner, planning), until a source-level edit API comes with reflection in Milestone 3b.

**Types** (proposed; names of the block node and its ID are chosen by [#203](https://github.com/mgerhold/backseat/issues/203), written `ComptimeBlockId` here):

```rust
/// A declaration of the file root.
pub enum DeclId {
    Function(FunctionId),
    ComptimeBlock(ComptimeBlockId),
}

/// A position in the file root, for inserting or moving a declaration.
pub enum DeclPosition {
    Before(DeclId),
    After(DeclId),
    End,
}

/// A place in a parent node that holds an expression.
pub enum ExprSlot {
    /// The tail expression of a block.
    Tail(BlockId),
    /// The expression of a statement: the initializer of a `comptime let`
    /// or the expression of an expression statement.
    Stmt(StmtId),
    /// The callee of a call.
    Callee(ExprId),
    /// The argument at `index` of a call.
    Argument { call: ExprId, index: u32 },
    /// The operand of a compile-time expression.
    Operand(ExprId),
}
```

**Methods of `Ast`** (proposed). Each edit requires an active transaction (§2) and is journaled:

| Method | Effect | Identity |
| --- | --- | --- |
| `insert_decl(decl: DeclId, at: DeclPosition)` | attaches a detached declaration to the file root | keeps the ID of `decl` |
| `remove_decl(decl: DeclId)` | detaches an attached declaration | the original keeps its ID |
| `replace_decl(old: DeclId, new: DeclId)` | the detached `new` takes the position of `old`, which is detached | `new` has its own ID; `old` keeps its ID |
| `rename_function(function: FunctionId, name: Option<Ident>)` | replaces the name (the former `set_function_name`) | keeps the ID |
| `move_decl(decl: DeclId, to: DeclPosition)` | moves an attached declaration within the file root | keeps the ID |
| `replace_expr(old: ExprId, new: ExprId)` | the detached `new` takes the slot of `old`, which is detached with its subtree | `new` has its own ID; `old` keeps its ID |
| `move_expr(expr: ExprId, to: ExprSlot)` | moves an expression into an open slot: a block's absent tail, or a new argument at `index` ≤ the argument count; it leaves a slot that may be empty (a tail or an argument) or is detached | keeps the ID |

- **Blocks** have no name, so *rename* applies to functions only.
- **Mandatory slots** (a callee, an operand, a statement's expression) can't be left empty: an expression in one of them is edited with `replace_expr`, and the detached original can then be moved elsewhere.
- **Allocation:** `alloc_function` and the allocation of a block (#203) allocate a declaration detached; `insert_decl` attaches it. The building methods that allocate and append in one step (`add_function`, used by lowering) are refused inside a transaction. The other `alloc_*` methods work with or without a transaction.
- **Invariants** the store now enforces: every node has at most one parent, recorded in a new parent column, so an allocation or edit that would give an attached node a second parent fails. A node can't be moved into its own subtree. IDs are never reused.

**Identity** (owner; the rules of architecture §7):
- Rename and move keep the ID of the node and of every node in its subtree.
- A replacement is a different node with its own ID.
- Removal and replacement **detach** the original: it stays in the store with its ID and its whole subtree, without a parent. It is an independently owned AST value: it can be inserted again (a remove followed by an insert keeps its identity) or stay detached. A detached node is not part of the program: no query reaches it from the file root. In Milestone 3b, reflection handles are how compile-time code holds such a value.
- IDs stay meaningful only within one store (unchanged, `backseat-ast` crate documentation).

**Errors** (proposed): `AstError` (already `#[non_exhaustive]`, `thiserror`) gains variants for misuse of the edit API instead of a new error type:
- `NoTransaction`: an edit without an active transaction.
- `TransactionActive`: `begin` while a transaction is active, or a building method inside one.
- `Attached { node }`: the node must be detached (the argument of an insert, or the replacement).
- `Detached { node }`: the node must be attached (the argument of a remove, a move or the replaced node).
- `SlotRequired { slot }` and `SlotOccupied { slot }`: a move would leave a mandatory slot empty, or the target slot is not open.
- `ContainsItself { node }`: a move or insert into the node's own subtree.

The exact set is fixed by [#205](https://github.com/mgerhold/backseat/issues/205) and [#206](https://github.com/mgerhold/backseat/issues/206). `UnknownNode` and `TooManyNodes` stay.

**Provenance of generated nodes** (proposed): `Provenance` (already `#[non_exhaustive]`) gains

```rust
pub enum Provenance {
    Source(Span),
    /// The node was injected by a compile-time block.
    Injected {
        /// The originating block, the injection site of [language design
        /// record §15]; also when a helper called by the block injected it.
        block: ComptimeBlockId,
        /// The source text the node's tokens come from, if the token
        /// sequence has one (#199).
        span: Option<Span>,
    },
}
```

`Provenance::span` returns the source span or the tokens' span. Where it returns `None`, sema uses the span of the originating block. Every node of an injected declaration has this provenance, the declaration included.

*Milestone 3a:* [decision 0016](0016-token-sequences-and-inject.md) §4 adds the field `call: Span`, the span of the `inject` call that injected the node, also when the call is in a helper.

### 2. Journal, commit and rollback

**Mechanism** (owner, planning): a **change journal** in the AST store, settling the open choice of architecture §7.

```rust
impl Ast {
    pub fn begin(&mut self) -> Result<(), AstError>;
    pub fn commit(&mut self) -> Result<(), AstError>;
    pub fn roll_back(&mut self) -> Result<RolledBack, AstError>;
    pub fn in_transaction(&self) -> bool;
}

/// The result of a rollback.
pub struct RolledBack {
    /// The declarations that the transaction had attached to the file
    /// root and that the rollback detached, in their order in the root.
    pub detached: Vec<DeclId>,
}
```

- **`begin`** starts an empty journal. **`commit`** drops the journal; the edits stay. **`roll_back`** undoes the journal's entries, latest first, and drops it.
- **What is journaled** (proposed): each structural edit, as its inverse: a declaration inserted into, removed from or moved within the file root (with its index); a renamed function (with the old name); an expression slot that changed (with the old occupant), including the parent links involved. Not journaled: allocations, which only append to the arenas and are unreachable while detached; provenance, which never changes.
- **Rollback keeps the nodes.** Nodes allocated in a rolled-back transaction stay in their arenas, detached, and keep their IDs, because IDs are never reused and the rollback record refers to them. Truncating the arenas would reuse IDs (see the alternatives).
- **No nesting** (owner): a helper called by a block runs in the block's interpreter run and joins its transaction. `begin` while a transaction is active returns `AstError::TransactionActive`, and an edit without one `AstError::NoTransaction`. Both are violated invariants of sema: sema reports them as an internal compiler error, never a panic and never a program diagnostic (owner).

**"Retains the original subtree for tooling"**, concretely (owner):
- **The original subtree** is the state before the transaction, which the rollback restores in place: the block stays in the file root, and every declaration and expression that the transaction edited is back where it was.
- **The error wrapper** is the block's **rollback record**, part of the outcome of the block in sema's construction record (§3): the failure (its diagnostic, if it has one, §7) and the declarations of `RolledBack::detached`. They stay in the program store, detached, with their IDs and provenance.
- **Who sees it:** tools and tests, through the outcome of each block (`Database::block_outcomes`, §6); diagnostics, which can label nodes of the record by their provenance span; and dumps, which can show them (proposed: the AST dump of the constructed program lists the rolled-back declarations below their block, marked as rolled back; [#215](https://github.com/mgerhold/backseat/issues/215)). **Analysis never sees them:** every query walks the file root, which no longer contains them.
  *Note (#262, owner, 2026-12-21):* the AST dump implemented by [#215](https://github.com/mgerhold/backseat/issues/215) shows only each block's outcome at the end of its line (`committed`, `rolled back` or `not performed`), not the rolled-back declarations; the owner kept this. Tools and tests still reach the declarations through `Database::block_outcomes`.

### 3. Blocks as scheduled actions

**The action "construct the program"** (owner): the semantic database, not the driver or the IDE, runs it once per revision of the input, before ordinary analysis:

1. The **program store** starts as a copy of the input AST. Every node of the input keeps its ID in it.
2. **Every compile-time block of the input** runs, in source order, each in its own transaction:
   1. **Check:** the block's body is checked (name resolution and types) in the program as it stands. If it has errors of its own, the block is **not performed**; its outcome records these diagnostics. A block that needs a name that only a later block injects is diagnosed here ([#189](https://github.com/mgerhold/backseat/issues/189)).
   2. **Run:** `begin`, build the block's evaluation unit `comptime@L:C` (a zero-parameter function returning `Unit`, standalone like the units of [decision 0010 §5](0010-interpreter-and-host-interface.md#5-evaluation-unit-and-results)), and run it with the interpreter through a host that serves this block (§8).
   3. **Finish:** `commit` if the run succeeded, `roll_back` if it failed (§7). The outcome (*committed*, *rolled back* with its record, or *not performed*) is recorded.
3. After the last block, the program is **constructed**: ordinary analysis (names, types, BIR, compile-time evaluations of [decision 0009](0009-compile-time-expressions.md), diagnostics, the program's BIR) answers for it, memoized for the revision as before.

**Rules:**
- **When:** lazily, when the first query of a revision needs the program (§6). Each query that reads the program runs the action to its end first. Ordinary analysis never runs before or between blocks; inside a block's run, only the analysis that the run requests happens, in the transactional view (§5).
- **Which blocks:** the blocks of the input, in source order. Whether `inject` can generate a block, and when such a block would run, is decided by #199 (decided in decision 0016: it cannot, `E0023`); the action as decided here never runs an injected block.
- **Not memoized** (owner): a block's run is not a query. Its outcome is the record of an action that happened, not a derived result: no query recomputes it, and invalidation never replays it.
- **Never replayed** (owner): within a revision, a block runs at most once to completion. The only exception is cancellation, where a run that left no trace is started again from the start (§4).
- **Block bodies in the final analysis** (proposed): ordinary analysis of the constructed program does not check the bodies of blocks again. A block's body was checked in the view at its start, and the namespace of the final program would hide that a name was only injected later. The diagnostics of the check are part of the block's outcome.
- *Milestone 3a:* [decision 0016](0016-token-sequences-and-inject.md) §8: the outcome of a block that is not performed or fails also keeps the `E0005` diagnostics from the checks of the functions whose BIR its run requested. After the last block, a kept `E0005` whose name a later block injected is reported with the note "injected only by a later compile-time block; blocks run in source order", a label on that block and the help "move that block before this one"; the other kept diagnostics of functions are dropped, because the final analysis reports them.
- *Milestone 3b:* [decision 0021 §9](0021-reflection.md#9-construction-order) and [decision 0021 §10](0021-reflection.md#10-the-state-of-a-partially-built-class): the walk visits a class's members in member order; a field's type is fixed once (a site is evaluated, a name resolved) and recorded with the field; a class-level block runs like a module-level one; injected declarations are not walked. A failed or not performed class-level block counts as finished, and the class's later blocks run.
- **Units:** a block's unit is kept in its outcome and listed by `Database::evaluation_units` in source order together with the other units (proposed; it appears in `backseat dump bir --comptime`).

**Nesting and the #159 and #162 machinery during a block** (owner: evaluations called from a block are never deferred or abandoned by the nesting rule):
- **The block's run is a root.** It is an entry of the active stack like an evaluation (proposed: it counts as one level of the nesting limit, so a block whose callee has height `max_evaluation_nesting` fails with `E0044`). It is never deferred and never abandoned for the nesting limit.
- **No deferral inside a block's run** (proposed): when an evaluation would start on a full active stack while a block runs, it **fails with `E0044`** instead of being deferred. On a single chain, a full stack means that some evaluation of the chain exceeds the limit anyway (decision 0011 §1), so the block fails in both designs. Only *which* site fails can differ, and that result is a transaction-local memo, discarded at the end of the transaction (§5). The final analysis reports the nesting error at the site that decision 0011 §1 names.

  *Note (#209, owner, 2026-12-20):* when the chain from a block exceeds the nesting limit, because an evaluation would start on a full active stack during its run or a function served to it has a height that reaches the limit, the block fails with `E0044` at its `comptime` keyword, "evaluated at compile time here", with the chain from the block as the note (`nesting: comptime@7:1 → f0 → f1 (3 levels)`). The inner `E0044` is transaction-local and discarded with the transaction, and the chain from the block exists only during construction, so otherwise no diagnostic would be reported. With the limit `0`, the block fails without running (`nesting: comptime@L:C (1 level)`).

- **The journal of #159** keeps working inside a transaction. It records the memoizations of the transaction's derived results and rolls back the results that depend on a dropped cycle. When the transaction ends, all of them are discarded anyway (§5).
- **Cycles** among the evaluations that a block's run needs are detected and reported as in [decision 0010 §7](0010-interpreter-and-host-interface.md#7-reentrancy-and-cycles). The block can't be a member: it is not callable. Its request fails with `HostError::Cycle` or `HasErrors`, so the block fails (§7).

### 4. Budgets and cancellation

- **Budgets per block** (owner): a block's run starts with the full step budget and call-depth limit of the execution policy. The steps and frames of the helpers it calls count against it, since they run in the same interpreter run. Evaluations nested in it (a `comptime` expression in the body of a function that the block calls, built on demand) keep their own fresh budgets ([decision 0011 §1](0011-execution-policy.md#1-budgets)). Exhausting the block's budget fails the block with `E0042` or `E0043`. The primary label is the block's `comptime` keyword, "evaluated at compile time here" (proposed), followed by the call-stack labels of decision 0010 §8.
- **Cancellation** (owner): sema checks the policy's flag before it starts a block, and the interpreter checks it before every step ([decision 0011 §3](0011-execution-policy.md#3-cancellation)).
  - A **canceled block rolls back** its transaction. Its run records no outcome: it is neither committed nor failed. Everything memoized in its transaction is discarded (§5), as for #159: nothing of the canceled run is memoized. The query returns `Canceled`.
  - **Earlier blocks stay committed.** Their outcomes and the program store as it stood before the canceled block remain for the revision.
  - **The next analysis of the same revision** (after `CancellationFlag::reset`) runs the canceled block and every later block again **from the start**, then the ordinary analysis.
- **External effects are not rolled back** (architecture §7): if a canceled or failed block performed a granted external operation, such as reading an environment variable, the rollback doesn't undo it, and a block that runs again performs it again. How the result of such a read is recorded, so that a rerun is reproducible or diagnosed, is decided by #201 (decided in decision 0015: the read log of its §6, so a rerun sees the recorded value).

### 5. Queries in a transaction

- **Transactional view** (owner): while a block runs, every query that the run triggers (name lookup, types, `function_bir`, nested evaluations) reads the program store **as it stands**, including the uncommitted edits of the transaction. There is no second copy of the AST; the journal only records how to undo.

  *Note (#211, owner, 2026-12-21):* refined in the implementation: the journal stays the only mechanism for rollback, but the analysis of each internal revision reads the program store through a shared `Rc` snapshot taken on first use. Every edit advances the internal revision, so the snapshot is always the store as it stands; an edit copies the store only while a snapshot still shares it, at most once per edit or block. Queries take `&self` and return references that live as long as the database borrow, so the analysis needs an `&Ast` with that lifetime; the alternative was a `RefCell` guard on every AST borrow in sema.
- **Internal revisions** (owner, proposed for edits): derived results belong to an **internal revision** of the database. These events advance it, and each discards all derived results memoized so far:
  - **commit** and **rollback** (owner);
  - **every edit** inside a transaction (proposed). An injection changes the namespace, so a scope or a function's BIR memoized earlier in the same transaction would be stale. Criterion 5 asks that a query sees the modification.

  The **active stack**, the pending cycles of the current run and the **construction record** (outcomes, rollback records, block units, kept diagnostics) are not derived results and survive. An edit happens only while the block's own run is the only entry of the active stack (§8), so no operation in progress depends on a discarded result. The interpreter frames that hold a function's BIR keep their `Rc` and finish with the code they started.
- **Function numbering during construction** (proposed, amends [decision 0010 §6](0010-interpreter-and-host-interface.md#6-checked-bir-per-function)): until the program is constructed, a `FuncId` is the **arena index** of its function (`FunctionId::index`). This numbering doesn't change when a declaration is inserted before others, so a running frame's `const fnN` still names the same function after an injection. The constructed program numbers its functions in declaration order as before, so `backseat dump bir` and code generation are unchanged.
- **Revisions:** `Database::revision()` keeps meaning the revision of the input. Internal revisions are private.
- **Conservative invalidation** (architecture §9): no dependency tracking; each advance discards everything. The cost is at most one analysis per edit and per block; declaration-level dependency tracking comes with Milestone 3c.
- **No stale results (criterion 6):** a derived result is stored in, and read from, the table of the current internal revision only. Commit and rollback replace that table, so no query can return a result computed in another transaction state. Tests ([#211](https://github.com/mgerhold/backseat/issues/211)) query a name inside a transaction after an injection (found), after a rollback (not found) and after a commit (found).

### 6. Database input

- **The input stays the lowered source** (owner): `Database::new`, `set_input` and `set_execution_policy` are unchanged. The constructed program is **derived** from the input by the action (§3), not a second input: nothing outside the database can set it.
- **A new revision is conservative** (owner): `set_input` or `set_execution_policy` discards the derived results, the construction record and the program store, together with every injected declaration. The next query constructs the program from the new input: every block runs again from the start, and its external effects happen again (§4). Rerunning only the affected blocks is rejected (see the alternatives).
- **Queries** (proposed):
  - `Database::ast()` keeps returning the input AST, as lowered.
  - New: `Database::program() -> Result<&Ast, Canceled>` constructs the program if needed and returns it. IDs of input nodes are valid in it, because the program store starts as a copy of the input.
  - New: `Database::block_outcomes() -> Result<&[BlockOutcome], Canceled>` returns the outcome of every block in source order: `Committed`, `RolledBack { detached }`, or `NotPerformed`.
  - Every query that reads the program can now run blocks, so by the rule of [decision 0011 §3](0011-execution-policy.md#3-cancellation) it returns `Result<_, Canceled>`. This adds `declared_functions`, `lookup`, `resolve_name`, `resolve_type`, `function_signature`, `function_of`, `type_of` and `entry_point_diagnostics` to the queries of that table. Their IDs refer to the program.

### 7. Temporary inconsistency and failure

- **Recoverable states** (architecture §7): during a transaction the program may be semantically invalid, for example a function that calls a name that a later block injects. Queries answer such states with their existing recoverable results: no definition, the error type, `CheckedFunctionBir::HasErrors`, `EvaluationFailure::NotPerformed`. They never return an internal error for them and never cause a rollback.
- **What rolls back** (owner): only an **uncaught execution failure** of the block's run:
  - an exhausted budget (`E0042`, `E0043`) or nesting limit (`E0044`);
  - a cycle, or a callee with errors (`HostError::Cycle`, `HostError::HasErrors`);
  - a denied capability (`HostError::Denied`, #201);
  - a failed intrinsic (`HostError::Rejected`, §8), such as a duplicate or unparsable injection (#199).

  An internal error also rolls back and is reported as an internal compiler error. A canceled block rolls back without failing (§4).
- **What does not roll back** (owner): errors in injected code. The block commits, and the injected declarations are analyzed with the program. Their errors are ordinary diagnostics whose labels come from the nodes' provenance (§1). Proposed: a secondary label on the originating block reads "injected by this compile-time block".
- **Diagnostics of a failed block** (proposed):
  - A budget, nesting, denied or rejected failure is reported at the block, with the call-stack labels of [decision 0010 §8](0010-interpreter-and-host-interface.md#8-errors); the codes and texts of `Denied` and of the rejected intrinsics are #201's and #199's (decided in decisions 0015 and 0016).
  - A failure through `HasErrors` or `Cycle` has **no diagnostic of its own**, as in decision 0010 §7–§8: the cause is reported where it is.
  - **Kept diagnostics:** at a rollback, the transaction's diagnostics about nodes of the detached declarations are moved into the block's outcome and reported. Analysis of the program never sees these declarations again, so without this a failure caused by an error in code that the block itself injected would have no diagnostic.
- **Own errors of a function** (proposed, amends [decision 0010 §6](0010-interpreter-and-host-interface.md#6-checked-bir-per-function)): injected nodes have spans inside other declarations, such as the token sequence in the body of `emit`. The span rule would therefore count an error of an injected `answer` as an error of `emit`. Semantic diagnostics are attributed to the declaration whose check produced them; the span rule stays for syntax diagnostics, which exist only for source text, because an unparsable injection fails the intrinsic.
- *Milestone 3a:* [decision 0016](0016-token-sequences-and-inject.md) §5 and §6: the diagnostics of a rejected injection (syntax errors, an injected block, an empty sequence, a duplicate `E0004`) have their primary label at the tokens inside the literal and labels on the `inject` call, the call stack and the block; they belong to the block's outcome, not to the function that contains the literal.

### 8. Host interface

The interpreter stays free of AST and sema types ([decision 0010 §4](0010-interpreter-and-host-interface.md#4-host-interface)): an edit reaches it only as a host method with an opaque handle.

```rust
pub trait Host {
    fn function(&self, function: FuncId) -> Result<Rc<Function>, HostError>;

    /// Injects the declaration that the token sequence `tokens` spells at
    /// the originating site of the run that this host serves.
    fn inject(&self, tokens: TokenSequenceHandle) -> Result<(), HostError>;
}

pub enum HostError {
    // HasErrors, Cycle, Internal, Canceled, Abandoned as before;
    // Denied from #201.
    /// The host rejected the request, for example an injection it could
    /// not perform; it recorded why and reports it.
    Rejected,
}
```

- **The handle** is the interpreter's value of a token sequence, an ID of a host-owned object ([decision 0010 §2](0010-interpreter-and-host-interface.md#2-values), growth path). Its type, the BIR form of the `inject` call and its result value are decided by #199 (decided in decision 0016) and implemented by [#208](https://github.com/mgerhold/backseat/issues/208) and [#210](https://github.com/mgerhold/backseat/issues/210). This record decides only the edit side.
- **The originating site is not an argument.** A host serves one run (decision 0010 §4), and the run of a block is served by a host that knows the block. Frames of a helper are frames of the same run, so an `inject` in `emit` injects at the block that called it (language design record §15, criterion 2).
- **Steps of `inject` in sema's host** (proposed):
  1. Refuse with `Rejected` unless the host serves a block's run and only the block's entry is on the active stack. An evaluation nested in a block (a `comptime` expression in a function that the block calls), a transfer's evaluation and `Database::interpret` are memoized or effect-free by decision 0010 §5, so they can't edit. The language-level diagnostic is #199's.
  2. Apply #199's rules (parsing the tokens, duplicates) and #201's gate, if one applies (decided in decisions 0016 and 0015).
  3. Allocate the declaration's nodes with `Provenance::Injected`, and `insert_decl` it **after the block and after the declarations that the block injected before**, so that the injections of one block keep their order.
  4. Advance the internal revision (§5).
- *Milestone 3a:* [decision 0016](0016-token-sequences-and-inject.md) §3–§6: step 1's refusal is the diagnostic `E0049`; in step 2 the tokens are parsed as a source file with the structural stage, the core operator environment and the expression stage, an injected compile-time block (`E0023`) and an empty sequence (`E0021`) are rejected, duplicates are `E0004`, and a call inserts all its declarations or none.
- **`HostError::Rejected`** follows the pattern of `Abandoned`: the interpreter turns it into a program error `EvaluationErrorKind::Host(HostError::Rejected)` with its frame stack, and the host builds the diagnostic from its own record. `Denied` (#201) works the same way.
- **No default implementation:** sema's host and the interpreter's test host implement `inject`. Further edit methods (remove, replace, rename, move from compile-time code) come with reflection in Milestone 3b.

### 9. Amendments

- **[Decision 0010](0010-interpreter-and-host-interface.md):**
  - §4: the method `inject`, `HostError::Rejected`, and edits only from a block's run.
  - §5: a block is an action with a unit `comptime@L:C` that is never memoized; `comptime_value` covers the effect-free evaluations, memoized per internal revision; `evaluation_units` lists block units.
  - §6: `FuncId`s during construction are arena indices, and semantic diagnostics are attributed by declaration.
  - §7: a block's run is a root of the active stack, and no deferral happens inside it.
- **[Decision 0011](0011-execution-policy.md):**
  - §1: budgets per block; no deferral inside a block's run; the block counts as one level; "computed once per revision" is read per internal revision, since repeating an effect-free evaluation in a later transaction state is not observable.
  - §3: a canceled block rolls back and runs again from the start; the queries that read the program become cancelable.
- **Architecture:**
  - §6: the action "construct the program", internal revisions and the transactional view.
  - §7: the journal settles the mechanism; identity, the rollback record and provenance.
  - §9: conservative invalidation per revision and per transaction state, and the rule that a new input reruns every block.
  - §14: the transaction mechanism is no longer open.

### Examples

**Reference program `examples/inject-helper.bs`** (see the context). The input root is `[emit, comptime@5:1, main]`; by arena index `emit` is `fn0` and `main` is `fn1` during construction.

1. `Database::diagnostics` needs the program, so the action starts. The program store is a copy of the input.
2. **Check:** the body of `comptime@5:1` resolves `emit` and has no errors.
3. **Run:** sema calls `begin`, builds the unit `comptime@5:1() ~> Unit` (`bb0: %0 = call const fn0() on_return bb1`, `bb1: return`), pushes the block's entry and runs the unit with fresh budgets.
4. The interpreter requests `fn0`. `function_bir(emit)` is built in the transactional view, memoized in the current internal revision and served.
5. Executing `emit`, the interpreter reaches `inject` and calls `host.inject(handle)`. The host checks that it serves a block's run and that only the block is on the active stack.
6. The host parses the tokens (#199) into `function answer() ~> I32 { 42 }`, allocating nodes with `Injected { block: comptime@5:1, span: <the tokens' span inside emit> }`, and finds no duplicate.
7. It calls `insert_decl(answer, After(comptime@5:1))`; the root becomes `[emit, comptime@5:1, answer, main]` and the journal holds the inverse. The internal revision advances, so `emit`'s memoized BIR is discarded; the running frame keeps its `Rc`.
8. `emit` returns, then the unit returns: the run succeeded. Sema pops the block's entry and calls `commit`. The outcome is *committed*, and the internal revision advances again.
9. There are no more blocks, so the program is constructed. Ordinary analysis numbers the functions in declaration order: `emit` `fn0`, `answer` `fn1`, `main` `fn2`. `main`'s `answer()` resolves to the injected function. The body of the block is not checked again. With no diagnostics, `Database::bir` assembles the program, and the native program exits with 42.

**A block that fails after an injection** (the duplicate is a failed intrinsic of #199):

```text
function answer() ~> I32 { 42 }

comptime {
    inject(⟨tokens⟩ function helper() ~> I32 { 1 } ⟨/tokens⟩);
    inject(⟨tokens⟩ function answer() ~> I32 { 7 } ⟨/tokens⟩);
}

function main() ~> I32 { helper() }
```

1. The block is checked and run as above. The first `inject` inserts `helper` after the block: `[answer, comptime@3:1, helper, main]`.
2. The second `inject` parses `answer`, finds the existing declaration and returns `HostError::Rejected`, recording the duplicate. Its nodes were allocated but never attached. The interpreter stops with `Host(Rejected)` and the frame stack.
3. The run failed, so sema calls `roll_back`. The journal's inverse detaches `helper`, and the root is `[answer, comptime@3:1, main]` again. `RolledBack { detached: [helper] }`.
4. The internal revision advances and the transaction's derived results are discarded. The outcome is *rolled back*: the duplicate diagnostic (code and text by #199), at the block with its call-stack labels, and the detached `helper`, whose nodes keep their IDs and provenance. Diagnostics may label them, and the AST dump shows them below the block (see the note of #262 in §2: the implemented dump shows only the outcome).
5. The program is constructed. Analysis never sees `helper`, so `main`'s `helper()` is an unknown name. `block_outcomes` reports the rollback record, and the program has no BIR.

**A block that needs a later injection:**

```text
comptime { later(); }

comptime { inject(⟨tokens⟩ function later() ~> Unit { } ⟨/tokens⟩); }
```

The first block is checked before the second runs: `later` is unknown, so the first block is not performed, and its outcome holds the name diagnostic. The second block commits `later`. The final analysis doesn't check block bodies again, so the diagnostic of the first block is reported from its outcome, although the constructed program declares `later`.

**Cancellation** during the second of three blocks: the second block's transaction is rolled back and its derived results are discarded. The query returns `Canceled`. The first block stays committed. After `reset`, the next query runs the second block from the start, then the third, then the ordinary analysis.

## Alternatives

- **Orchestration in the driver** (a driver loop that runs blocks and feeds the result back as a new input). It would keep the database query-only, but every client (CLI, fixtures, IDE) would have to repeat the loop, and the transactional view would need a second input path. Rejected by the owner: the database runs the action.
- **Rerunning only the affected blocks** on a new input. Cheaper for large files, but it needs dependency tracking between blocks, edits and the source, which Milestone 3a doesn't have, and it would decide which external effects replay. Rejected by the owner; declaration-level dependency tracking is Milestone 3c's.
- **Discarding rollbacks completely** (no record of the detached declarations). Simpler, but it loses what architecture §7 asks for: tools couldn't show what a failed block had produced, and diagnostics couldn't point at it. Rejected by the owner.
- **Keeping unaffected results across a commit.** It saves recomputation, but deciding what an edit affects is dependency tracking, and a wrong guess returns a stale result (criterion 6). Rejected by the owner: everything memoized in a transaction is discarded.
- **Edits for declarations only, or for every node kind.** Declarations alone can't show that a move of an expression preserves identity; every node kind is more API than Milestone 3a or its tests need. The owner chose declarations and expression subtrees.
- **Failing the block when injected code has type errors.** It would surface errors at the block, but contradicts architecture §7 (temporary invalidity doesn't roll back) and would make a block's success depend on the analysis of code it doesn't run. Rejected by the owner.
- **Marking a canceled block as failed.** Cancellation is not a property of the program (decision 0011 §5) and would leave a failure diagnostic that a rerun would not reproduce. Rejected by the owner.
- **Implicit transactions** (every edit opens a transaction if none is active, or the store has no transaction state). Misuse would go unnoticed, and an edit outside a block, such as from a memoized evaluation, would become permanent. Rejected by the owner: edits require an active transaction, and misuse is an internal error.
- **Nested transactions** (a helper opens its own). They would let a helper's failure roll back only the helper's edits, but the language decides that one block is one transaction, and inject happens at the originating block. Rejected by the owner.
- **Copy-on-write** of the AST (architecture §7). Edits would go to a copy that replaces the original at commit, and rollback would drop the copy. Copying per transaction is more work than undoing a few edits, and IDs allocated in a dropped copy would be reused unless allocation stayed in the shared store anyway. Not chosen (owner: a journal).
- **Snapshots** (architecture §7): a full copy at `begin` restored at rollback. Simple, but each block copies the whole file, and the rollback record would have to be taken from the copy before it is dropped. Not chosen (owner: a journal).
- **Truncating the arenas at rollback.** It frees the nodes of a failed block, but IDs would be reused, and the rollback record could not refer to the detached declarations.
- **Memoizing a block like an evaluation.** One mechanism for both, but a block has effects, and decision 4 forbids replaying or skipping them as an incidental cache behavior.
- **Keeping the nesting deferral inside blocks** by abandoning and repeating the block's run. It would keep the exact failing site of decision 0011 §1 during construction, but repeats effects. Rejected by the owner ("never deferred or abandoned").
- **Discarding derived results only at commit and rollback.** Fewer discards, but a scope or BIR memoized before an injection would be stale for the rest of the transaction, against criterion 5.
- **Numbering `FuncId`s by declaration order during construction.** One numbering everywhere, but an injection before other functions would change what a running frame's `fnN` names.
- **Re-checking block bodies in the final analysis.** One analysis path, but a block that used a name injected only later would pass silently, against the visibility rule of #189.
- **Allowing edits from memoized evaluations** (a transfer `comptime f()` whose `f` injects). It would make a memoized query effectful, which decision 0010 §5 and architecture §6 exclude.
- **Non-cancelable queries that answer for the input until the program is constructed.** No signature changes, but a query would answer differently depending on whether another query had already constructed the program.

## Consequences

- **[#205](https://github.com/mgerhold/backseat/issues/205)** adds `DeclId`, `DeclPosition`, `ExprSlot`, the parent column, the edit methods of §1 with their identity rules, the new `AstError` variants and `Provenance::Injected`, and replaces `set_function_name` with `rename_function`. Criterion 4 is tested at this level.
- **[#206](https://github.com/mgerhold/backseat/issues/206)** adds the journal, `begin`, `commit`, `roll_back` and `RolledBack`, with tests that a rollback restores the tree, keeps IDs and detaches the transaction's declarations.
- **[#209](https://github.com/mgerhold/backseat/issues/209)** implements the action of §3, the budgets and cancellation of §4, the no-deferral rule inside a block's run, `Database::program`, `block_outcomes`, the cancelable signatures of §6, and the diagnostics of a failed block (§7).
- **[#210](https://github.com/mgerhold/backseat/issues/210)** implements `Host::inject` and `HostError::Rejected` with #199's rules; the interpreter's test host implements the method.
- **[#211](https://github.com/mgerhold/backseat/issues/211)** implements internal revisions, the transactional view, the numbering by arena index and the attribution of semantic diagnostics by declaration, with tests for criteria 5 and 6.
- **[#215](https://github.com/mgerhold/backseat/issues/215)** shows rolled-back declarations in the AST dump. *Note (#262, owner, 2026-12-21):* it shows only each block's outcome; see §2.
- **Cost:** each edit and each block discards the derived results, so a file with many blocks is analyzed many times. This is acceptable for single files in Milestone 3a and is the first target of Milestone 3c's dependency tracking.
- **Documentation:** decisions 0010 and 0011 carry notes on the amended sections; architecture §6, §7, §9 and §14 record the decision; the crate documentation of `backseat-ast` and `backseat-sema` is updated by the implementing tasks.
