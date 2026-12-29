# 0024 — Plan of Milestone 3c: modules, imports, hooks, the scheduler and IDE features

## Status

*Accepted* (approved by the project owner as a whole on 2026-12-25 in the review of PR #367; drafted 2026-12-24 for [#364](https://github.com/mgerhold/backseat/issues/364)). The project owner answered the planning questions of this record before drafting (2026-12-24, #364): the table "Owner decisions (2026-12-24)" of the issue holds the answers 1–4 and F3, the comment "Owner decisions, round 2 (2026-12-24)" the answers 5–8, and the comment "Owner decisions, round 3 (2026-12-24)" the answers 9–12. The column "Source" in the overview records where each rule comes from: "owner (n)" is answer n on #364; "proposed" marks a rule proposed by this record, accepted with it unless the review changed it. In the review of PR #367 (2026-12-24) the owner decided that an initialization may name handlers of other modules without constructing them ([§8](#8-initialization)), and accepted the proposals on written exports only and `export` in injected code, the cut of the topic records, one LLVM module with module-qualified internal symbols, the module-path order, the spelling `on_class_complete(handler)` and testing the ownership rule at the API level. All spellings are provisional unless a rule says otherwise (#364).

This record plans the milestone (owner 1). It fixes the scope, the three sub-slices and the rules that the plan cannot leave open. The details of each topic are decided by four topic records, written by later tasks ([§17](#17-topic-records)). Where this record and a topic record differ, the topic record amends this one explicitly.

This record amends the [language design record](../language/language-design-decisions.md) (§17, with notes in §6, §16, §24 and §25), the [roadmap](../architecture/roadmap.md) (§1, §5 and §5.3), [decision 0012](0012-milestone-3-slices.md) (the deliverables of 3c), [decision 0014](0014-transactions-and-compile-time-blocks.md) (§3 and §5), [decision 0021](0021-reflection.md) (§10) and the [architecture document](../architecture/architecture.md) (§9, §10 and §12); see [§18](#18-amendments). Each amended document has a dated note naming this record.

Amended 2026-12-25 (by [decision 0025](0025-modules-imports-and-the-scheduler.md), [#371](https://github.com/mgerhold/backseat/issues/371), *accepted* 2026-12-27): the project file is `project.bs`, holding exactly `project <name>;`; the modules live in `src/` below it, and module paths are relative to `src/` ([§2](#2-modules-and-files), [§3](#3-the-project-file-and-single-file-mode); [decision 0025 §1](0025-modules-imports-and-the-scheduler.md#1-the-project-file), [§3](0025-modules-imports-and-the-scheduler.md#3-the-module-tree)). The entry point is `function main` in `src/main.bs`; the CLI selects a project by the kind of its argument (a directory or `project.bs`), without searching parent directories ([decision 0025 §2](0025-modules-imports-and-the-scheduler.md#2-selecting-the-mode), [§5](0025-modules-imports-and-the-scheduler.md#5-the-entry-point)). Qualified names may stand wherever a plain name may ([§4](#4-imports-exports-and-paths); [decision 0025 §7](0025-modules-imports-and-the-scheduler.md#7-paths-and-name-lookup)). In a single file, `export` keeps having no effect except on the entry point: `export function main` is `E0071` there too ([§3](#3-the-project-file-and-single-file-mode); [decision 0025 §5](0025-modules-imports-and-the-scheduler.md#5-the-entry-point)). The files of the reference program and the companion fixtures of [§14](#14-reference-program-and-companion-fixtures) live in `src/` of a project with a `project.bs`.

Amended 2026-12-27 (by [decision 0026](0026-initialization-hooks-and-edit-ownership.md), [#377](https://github.com/mgerhold/backseat/issues/377), *accepted* 2026-12-27): `init` is a keyword and stands directly after the imports; its body contains only registration statements `on_class_complete(<name>);`, checked statically, so nothing in it runs, and `inject` and capability intrinsics in it are static `E0049` and `E0045` ([§8](#8-initialization), [Grammar](#grammar); [decision 0026 §1](0026-initialization-hooks-and-edit-ownership.md#1-the-initialization), [§2](0026-initialization-hooks-and-edit-ownership.md#2-what-an-initialization-contains)). A registration is valid only as a statement directly in `init` or in a module-level block, and the handler's signature is checked in the analysis of the constructed program, so registration is no request; the event is raised when the walk passes the class's last member, and for a class injected at the module level when its block commits; a class is incomplete until its event ([§9](#9-hooks); [decision 0026 §3](0026-initialization-hooks-and-edit-ownership.md#3-registration)–[§6](0026-initialization-hooks-and-edit-ownership.md#6-the-event-class-complete)). A violation of edit ownership is an internal error ([§10](#10-edit-ownership); [decision 0026 §12](0026-initialization-hooks-and-edit-ownership.md#12-edit-ownership)). The other rules of this record stay valid.

Amended 2026-12-27 (by [decision 0027](0027-dependency-tracking-and-invalidation.md), [#382](https://github.com/mgerhold/backseat/issues/382), *accepted* 2026-12-27): dependency tracking ([§11](#11-dependency-tracking)) uses one key per (namespace, name) slot, found or not, per (class, name) member slot, a member list and a completeness key per class, a key per field record and a lifecycle key per module; "per declaration" names which results carry dependency records, not the granularity of the keys. A commit discards nothing, a rollback is the reverse edits, reading a Finalized module records nothing, the analysis of the constructed program is computed from scratch, and tests observe reuse through `#[cfg(test)]` counters, with a hidden conservative mode as a safety net ([decision 0027 §1](0027-dependency-tracking-and-invalidation.md#1-terms)–[§13](0027-dependency-tracking-and-invalidation.md#13-the-safety-net)). The other rules of this record stay valid.

Amended 2026-12-27 (by [decision 0028](0028-ide-semantic-services.md), [#395](https://github.com/mgerhold/backseat/issues/395), *accepted* 2026-12-27): the 3c.3 criterion on `E0045` ([§1](#3c3--dependency-tracking-and-the-ide-c10)) is tested as "the server reports `E0045` even when the variable is set in its process environment, and nothing can grant it", since the CLI grants nothing; 3c.3 also delivers quick fixes that add imports and the CLI command `backseat run`, which the extension's Build and Run calls. The language server of [§12](#12-the-ide) analyzes each project on a worker thread from a snapshot of its inputs, finds the project of a document by the nearest ancestor with `project.bs` whose `src/` contains it, and decides hover (Markdown with the kind, signature, module and provenance; a class lists its members with their origins) and go-to-definition (the name tokens of an injected declaration in its literal, the splice or the `inject` call) ([decision 0028](0028-ide-semantic-services.md)). The other rules of this record stay valid.

Amended 2026-12-27 (by [decision 0029](0029-parameter-dependent-paths.md), [#359](https://github.com/mgerhold/backseat/issues/359), *accepted* 2026-12-27): #359 and factory composition ([§13](#13-deferred-items)) are decided by decision 0029 and implemented in a slice of their own after Milestone 3c, before Milestone 4; they add no criterion to 3c ([decision 0029 §14](0029-parameter-dependent-paths.md#14-factory-composition), [decision 0029 §16](0029-parameter-dependent-paths.md#16-slice-plan)).

Amended 2026-12-29 (by [decision 0031](0031-milestone-4-plan.md), [#475](https://github.com/mgerhold/backseat/issues/475), *proposed*, pending the project owner's approval): the `core` library is available in single-file mode ([§3](#3-the-project-file-and-single-file-mode); [decision 0031 §6](0031-milestone-4-plan.md#6-the-core-library)); edit capabilities as values and the edit API are not part of Milestone 4 ([§10](#10-edit-ownership), [§19](#19-out-of-scope); [decision 0031 §14](0031-milestone-4-plan.md#14-deferred-items)). The other rules of this record stay valid.

## Context

[Milestone 3c](../architecture/roadmap.md#53-milestone-3c--modules-imports-hooks-the-scheduler-and-ide-features) addresses the architectural risks "semantic dependencies and declaration scheduling" ([decision 0012](0012-milestone-3-slices.md)). Its acceptance criteria, kept verbatim since decision 0012:

- **C8:** Legal circular imports are accepted in the supported subset; an actual circular compile-time dependency produces a diagnostic with the dependency chain.
- **C9:** Module initialization precedes ordinary processing and hooks execute in registration order for future events only.
- **C10:** IDE analysis can cancel or report a blocked evaluation without hanging or silently granting external permissions.

**Already decided** (#364): design record [§16](../language/language-design-decisions.md#16-classes-modules-and-lifecycle-hooks) (lifecycle hooks, module initialization, NotStarted → Processing → Finalized) and [§17](../language/language-design-decisions.md#17-modules-imports-visibility-and-tests) (file-based modules, imports, `export`, circular imports allowed, circular compile-time evaluation an error), and architecture decisions 3, 4, 7 and 8 ([§5](../architecture/architecture.md#5-compilation-model), [§6](../architecture/architecture.md#6-semantic-state-management), [§9](../architecture/architecture.md#9-incremental-computation), [§10](../architecture/architecture.md#10-modules-and-dependency-scheduling)).

**What exists after Milestone 3b:** compile-time expressions, blocks and the interpreter (decisions [0009](0009-compile-time-expressions.md), [0010](0010-interpreter-and-host-interface.md), [0013](0013-compile-time-blocks.md)), AST transactions and the action "construct the program" ([0014](0014-transactions-and-compile-time-blocks.md)), the capability gate ([0015](0015-capability-gate.md)), token sequences and `inject` ([0016](0016-token-sequences-and-inject.md)), extern C functions ([0017](0017-first-output-slice.md)), the editor integration ([0018](0018-editor-integration.md)), classes, type values, reflection, factories and the creation log (decisions [0019](0019-milestone-3b-plan.md)–[0022](0022-factories-and-identity.md)) and portable executables ([0023](0023-portable-executables.md)).

**What is missing** (#364): everything is single-file. `Compilation::load`, `Database::new` and `set_input`, the CLI, the fixtures ([decision 0002](0002-test-fixture-conventions.md#1-location-and-layout): multi-file fixtures are left to a later record) and the IDE's source map all handle one file. Symbols use plain names ([decision 0006 §3](0006-entry-point-and-linking.md#3-symbol-naming-and-linkage), [decision 0020 §4](0020-classes-and-type-values.md#4-static-functions)), so they would collide across modules. The language server has only syntax services ([architecture §12](../architecture/architecture.md#12-shared-tooling-diagnostics-and-execution-policy)).

**Conflicts that the plan resolves** (#364; [§16](#16-conflicts-with-existing-decisions)):

- construction runs "every block in source order" ([decision 0014 §3](0014-transactions-and-compile-time-blocks.md#3-blocks-as-scheduled-actions), [decision 0019 §7](0019-milestone-3b-plan.md#7-introduced-so-far)), and a class without blocks is "complete from the start" ([decision 0021 §10](0021-reflection.md#10-the-state-of-a-partially-built-class)), which hooks change;
- the kept diagnostics with the help "move that block" ([decision 0016 §8](0016-token-sequences-and-inject.md#8-order-and-visibility)) do not apply across modules;
- creation-log keys and provenance assume one AST store, and only block runs may edit (decision 0014);
- conservative invalidation discards everything on every injection ([decision 0014 §5](0014-transactions-and-compile-time-blocks.md#5-queries-in-a-transaction));
- "private by default" class members (design record [§6](../language/language-design-decisions.md#6-classes-members-and-inheritance), §17) would invalidate 3b's `Point::seen()` calls;
- exported `comptime let` (§17) presupposes module-level `comptime let`, which does not exist.

**Out of scope** ([§19](#19-out-of-scope)): globs, aliases, relative imports and re-exports; member access control; capability values; the items deferred by owner 11; reuse of analysis across input revisions; completion and semantic tokens; the implementation.

Guiding principle, as in decisions 0005, 0009, 0013, 0017 and 0019: **accept the smallest set of programs that runs the reference program and the milestone's companion fixtures, and reject everything else.** A form rejected now can be given a meaning later without breaking any program that compiles today. This milestone makes two **accepted exceptions** (owner 4, F3): restricting which modules may import a module, and member access control, will later reject programs that 3c accepts ([§5](#5-visibility-and-member-access)).

## Decision

### Overview

| # | Question | Rule | Source |
| --- | --- | --- | --- |
| 1 | Slicing and records | one plan record and three sequential sub-slices, 3c.1 (C8), 3c.2 (C9), 3c.3 (C10), each with its own fixtures; four topic records, cut along the sub-slices | owner (1), proposed (record cut, roadmap structure) |
| 2 | Modules and files | every file is a module; modules come from the file system, not from declarations in a parent; amends design record §17 | owner (2) |
| 3 | Project file and single-file mode | a project file marks the root; a single file is an implicit root without imports | owner (2), proposed (CLI, entry point) |
| 4 | Imports, exports and paths | `import shapes::Point;` and qualified paths absolute from the root; `export` on functions, classes and extern functions; no globs, aliases, relative paths or re-exports | owner (3), proposed (resolution against written exports, injected `export`) |
| 5 | Visibility and member access | every module may import every other module; no member access control; both restrictions later are accepted breaking changes | owner (4, F3) |
| 6 | Symbols and code generation | one LLVM module per program; internal symbols qualified by the module path | proposed |
| 7 | Cross-module construction | finalize on demand; a module waiting on the requester is a cycle with the chain; otherwise a fixed order | owner (5), proposed (what counts as a request) |
| 8 | Initialization | at most one `init { … }` per module; all run first, in a fixed order; registration only, no `inject`, no capabilities | owner (6) |
| 9 | Hooks | one event, "class complete"; handler `(T: Type) ~> Unit`; registered in `init` and module-level blocks, for the module's own classes; each run in its own transaction | owner (7), proposed (registration intrinsic) |
| 10 | Edit ownership | implicit host rule: a block edits only its own module, a hook only its registering module; Finalized modules reject edits; no capability values | owner (8) |
| 11 | Dependency tracking | per declaration, within one input revision, including negative lookups; a new input still rebuilds everything | owner (9) |
| 12 | IDE | semantic language server: worker thread, cancellation by the next edit, semantic diagnostics, hover, go-to-definition across files and into injected code; nothing granted | owner (10) |
| 13 | Deferred items | none of #359, factory composition, nested classes, #350 (except the IDE rule) and module-level `comptime let` | owner (11) |
| 14 | Reference program | four files plus the project file, exit status 3 (2 with the registration order reversed); companion fixtures per sub-slice | owner (12), proposed (programs) |
| 15 | Diagnostics | new codes and extended meanings, numbered by the topic records | proposed |
| 16 | Conflicts | each conflict of #364 resolved here or assigned to a topic record | owner (4, 5, 7, 8, 9, 11), proposed |
| 17 | Topic records | 0025 modules, imports and the scheduler; 0026 initialization, hooks and edit ownership; 0027 dependency tracking; 0028 IDE semantic services | proposed |
| 18 | Amendments | design record §17 (notes in §6, §16, §24, §25), roadmap, decisions 0012, 0014, 0021, architecture §9, §10, §12 | owner (2), proposed |
| 19 | Out of scope | see the list | owner (3, 4, 9, 10, 11), proposed |

### 1. Roadmap, sub-slices and records

- **One plan, three sequential sub-slices** (owner 1): Milestone 3c keeps its name and section number (roadmap §5.3). It is split into **3c.1**, **3c.2** and **3c.3**, in this order. Each sub-slice is validated by **one criterion** with its own fixtures: 3c.1 by C8, 3c.2 by C9, 3c.3 by C10. The criteria keep their texts (decision 0012 §3).
- **Roadmap structure** (proposed): §5.3 keeps its goal, the original deliverables and the three criteria, followed by a note naming this record, and gets the subsections §5.3.1 (3c.1), §5.3.2 (3c.2) and §5.3.3 (3c.3), each with its goal, deliverables, acceptance criteria and exclusions, as §5.1.1 and §5.1.2 do for 3a. Roadmap §1 gets a row per sub-slice. Later sections keep their numbers (decision 0012 §5).
- **Sequence** (proposed): a sub-slice starts after the previous one is validated, and its implementation after its topic records are accepted ([§17](#17-topic-records)). The topic records of a sub-slice may be written while the previous sub-slice is implemented.
- **Start** (proposed): 3c.1 starts after Milestone 3b is validated ([#325](https://github.com/mgerhold/backseat/issues/325)).

#### 3c.1 — Modules, imports and the scheduler (C8)

**Goal:** compile and run a program of several files, each a module, with imports, exports and qualified paths, constructed module by module under a deterministic scheduler that finalizes a module on demand and diagnoses a circular compile-time dependency across modules with its chain.

**Deliverables:**

- The project file that marks the root, discovery of the modules below it, and the single-file mode ([§2](#2-modules-and-files), [§3](#3-the-project-file-and-single-file-mode)).
- `import` of single names, qualified paths absolute from the root, and `export` on functions, classes and extern functions ([§4](#4-imports-exports-and-paths)).
- Multi-file input through the driver, the CLI (`check`, `build`, `dump`), the semantic database and the diagnostics renderer; the multi-file fixture convention ([§3](#3-the-project-file-and-single-file-mode), [§17](#17-topic-records)).
- Module lifecycle states NotStarted → Processing → Finalized, construction module by module, finalize on demand and the cross-module cycle diagnostic ([§7](#7-cross-module-construction)).
- Module-qualified symbols in one LLVM module ([§6](#6-symbols-and-code-generation)).
- Formatting, dumps, document symbols and the TextMate grammar for `import`, `export` and qualified paths.

**Acceptance criteria:**

- C8, verbatim.
- A project of several files with a legal circular import builds and exits with the expected status; the interpreter gives the same result.
- A circular compile-time dependency between two modules produces one diagnostic whose chain names the blocks and modules involved; the compiler does not hang.
- A block that uses a declaration of another module sees that module finalized, including what that module's blocks injected.
- The examples of the repository still build as single files, with unchanged results; an `import` in a single-file program is rejected.
- A missing module, a missing or unexported name, a conflicting import and an unsupported import form produce diagnostics.
- The formatter, the dumps, the language server's document symbols and the TextMate grammar support the new syntax; formatting stays idempotent.

#### 3c.2 — Initialization, hooks and lifecycle (C9)

**Goal:** register lifecycle hooks during module initialization and in module-level blocks, and let a hook complete a class of its module before other code sees the class as complete.

**Deliverables:**

- `init { … }`, at most one per module; all initializations run before any construction, in a fixed order; they may only register hooks ([§8](#8-initialization)).
- The registration intrinsic, the event "class complete", hook runs in registration order, each in its own transaction, and the provenance of hook-injected members ([§9](#9-hooks)).
- The implicit edit-ownership rule of the host ([§10](#10-edit-ownership)).
- The reference program and the companion fixtures of 3c.2 ([§14](#14-reference-program-and-companion-fixtures)).
- Formatting, dumps (initialization and hook outcomes), document symbols and the TextMate grammar for `init` and the registration intrinsic.

**Acceptance criteria:**

- C9, verbatim.
- The reference program builds and exits with status 3 on x86-64 Linux; with the two registrations swapped it exits with 2; the interpreter gives the same results.
- A hook registered by a module-level block applies to the classes after the block, not to those before it.
- A test of `backseat-sema` shows that every initialization runs exactly once, before any block or hook, in the fixed order, independent of the order in which the files were discovered.
- `inject` in an initialization, a capability requested by an initialization (also when the policy grants it), a registration outside an initialization or a module-level block, and a handler with the wrong signature produce diagnostics.
- The formatter, the dumps, the document symbols and the TextMate grammar support the new syntax.

#### 3c.3 — Dependency tracking and the IDE (C10)

**Goal:** track semantic dependencies per declaration within an input revision, and analyze projects in the language server on a worker thread that the next edit cancels, with semantic diagnostics, hover and go-to-definition across files and into generated code.

**Deliverables:**

- Dependency tracking per declaration within one input revision, including negative lookups; an injection, commit or rollback discards only the results that depend on what changed ([§11](#11-dependency-tracking)).
- The semantic language server ([§12](#12-the-ide)): projects and single files, open documents overriding the files on disk, analysis on a worker thread canceled by the next edit, semantic diagnostics, hover (kind, signature, provenance) and go-to-definition across files and into injected code, with no capability granted.
- The VS Code extension adapted where the server's new features need it (decided by record 0028).

**Acceptance criteria:**

- C10, verbatim.
- After an injection, the results of declarations that do not depend on it are reused, and a result that depended on the absence of a name is recomputed when the name is injected (tests of `backseat-sema`).
- An edit during a long analysis cancels it; the server keeps answering requests and publishes the diagnostics of the new version.
- A compile-time read of an environment variable in the language server is reported as denied (`E0045`), whatever the execution policy of the CLI grants.
- Hover and go-to-definition work across the files of the reference program and on members that its hooks injected.
- Semantic diagnostics are published for every file of a project.

### 2. Modules and files

- **Every file is a module** (owner 2): each `.bs` file of a project is one module. Modules come from the file system, not from declarations in a parent module. This **amends design record §17** ("Parent modules explicitly declare child modules and their visibility"); see [§18](#18-amendments).
- **Module paths** (proposed): a module's path is the path of its file relative to the root, without the extension, with `/` replaced by `::`: `shapes.bs` is `shapes`, `geometry/shapes.bs` is `geometry::shapes`. Directories therefore form the hierarchy. The details (which files belong to the project, a file and a directory with the same name, file names that are not identifiers, the naming convention for module names, limits) are record 0025's.
- **A module's declarations** (proposed): the declarations of a file form the module's namespace, as the declarations of the single file do today (decision 0005 §5, decision 0020 §1). Two modules may declare the same name.

### 3. The project file and single-file mode

- **Project file** (owner 2): a project file marks the **root** of a project; the modules are discovered below it. Its format and the hierarchy below it are decided in record 0025.
- **Entry point** (proposed): the entry point is the module-level `function main` of one module that the project determines (for example a fixed `main.bs`, or one named by the project file); record 0025 decides. A `main` in another module is an ordinary function.
- **Single-file mode** (owner 2): the compiler can still be called with a single file. The file is an **implicit root**, and no other files are discovered, so the program supports **no imports**, except later the standard library. This mode is for single-file projects; `examples/*.bs` keep working unchanged.
  *Milestone 4* (proposed, [decision 0031 §6](0031-milestone-4-plan.md#6-the-core-library), pending the project owner's approval): "except later the standard library" is fulfilled by the `core` library, embedded in the compiler and mounted as the module root `core` in both modes (owner Q6 on #475); proposed: imports from `core` are allowed in a single file.
  - An `import` in a single-file program is an error (proposed: a new code, [§15](#15-diagnostics)), whose note points to the project file.
  - `export` is accepted in a single file (proposed): it has no effect, and the file can later become a module of a project unchanged.
  - Proposed: in single-file mode the module has no module path, so its symbols stay as today and the existing LLVM snapshots do not change ([§6](#6-symbols-and-code-generation)).
- **Selecting the mode** (proposed; record 0025 decides the spelling): `backseat check|build|dump <file.bs>` keeps meaning single-file mode; a project is built through its project file or its directory. The language server finds the project of an open document by looking for the project file in the document's directory and its parents, and analyzes a document without one in single-file mode (record 0028).

### 4. Imports, exports and paths

- **Imports** (owner 3): single-name imports, absolute from the root: `import shapes::Point;` makes `Point` a name of the importing module. **No globs, aliases, relative paths or re-exports** in 3c; each is "not supported yet" (`E0023`, proposed).
- **Qualified paths** (owner 3): a declaration of another module can also be named by its path, absolute from the root: `shapes::Point::seen()`, `derive::add_tag`. Proposed: a qualified path needs no import (design record §19.1: "Fully qualified paths remain available").
- **`export`** (owner 3): `export` marks a **function**, a **class** or an **extern function** of a module as visible to other modules. Proposed: `export` on a compile-time block, an `init`, a class member or in injected code is rejected in 3c (`E0023`).
- **Imports resolve against written exports** (proposed): since injected code cannot export, the exported names of a module are exactly its written exported declarations. Resolving an import or the module part of a path therefore needs no construction of the other module, so a circular import is never a compile-time dependency by itself (architecture §10: "An import does not automatically require a module to have finalized"). Using what was imported during construction is a request into that module ([§7](#7-cross-module-construction)).
- **Position** (proposed): imports come before the declarations of a file, so that the structural stage finds them early (architecture [§8](../architecture/architecture.md#8-extensible-parsing), stage 1).
- **Record 0025 decides** the resolution of the first segment of a path (a module, an imported name or a declaration of the file), conflicts between imports and declarations, duplicate imports, and the grammar.

### 5. Visibility and member access

- **Who may import** (owner F3): every module may import every other module; visibility is controlled only by `export` on declarations. **Restricting module visibility later is an accepted breaking change**, an exception to the guiding principle that a form accepted now keeps its meaning.
- **No member access control in 3c** (owner 4): every member of a class (fields, static functions, injected members) is usable wherever its class is visible. `public`, `protected` and `private` stay "not supported yet" (`E0023`). Access control comes with instances (Milestone 5); then members are private by default (design record §6), and programs such as `examples/reflect.bs`, whose `main` calls `Point::seen()`, will need `public` on such members. This is the second accepted breaking change.
- **Private declarations of other modules** (proposed): a declaration without `export` named through an import or a path from another module is an error (a new code, [§15](#15-diagnostics)), with a note naming the declaration.
- **Exposed types** (proposed, record 0025 decides): design record §17 forbids exported APIs that expose inaccessible types. In 3c a class type can only appear as the type of a field (decision 0019 §3, `E0058`), so the rule concerns fields of exported classes whose type is a class that is not exported. Proposed: rejected in 3c, so that no program accepted now breaks when the rule is enforced.

### 6. Symbols and code generation

- **One LLVM module** (proposed): a program of several modules is lowered into one LLVM module and one object file, as today. Separate compilation is not part of 3c.
- **Qualified internal symbols** (proposed; amends [decision 0006 §3](0006-entry-point-and-linking.md#3-symbol-naming-and-linkage) and [decision 0020 §4](0020-classes-and-type-values.md#4-static-functions) when record 0025 fixes it): plain names would collide when two modules declare the same name. Each function and static function of a module gets a symbol qualified by the module path, for example `shapes::Point::fields` or `census::count`; the Backseat `main` stays `backseat.main` and the C `main` wrapper stays the only symbol with external linkage that the object defines. In single-file mode, symbols stay as today. Record 0025 decides the spelling, and how extern functions that several modules declare under the same C name are merged or rejected.

### 7. Cross-module construction

- **Lifecycle states** (design record §16, architecture §10): each module is **NotStarted**, **Processing** or **Finalized**. A module is constructed by the walk of decisions 0014 §3 and 0021 §9 over its own declarations; it is Finalized when the walk has ended, including the hooks of its classes ([§9](#9-hooks)).
- **Finalize on demand** (owner 5): a compile-time request into another module first constructs that module to **Finalized**, while the requester is **suspended**. So compile-time code sees another module only as finalized, with everything its blocks and hooks injected.
- **Cycles** (owner 5): a request into a module that is **already waiting on the requester** (directly or through a chain of suspended modules) is a **cycle diagnostic with the chain across modules** (C8). Proposed: the chain alternates the requesting units and the modules, for example `a.bs: comptime@5:1 → module b → b.bs: comptime@5:1 → module a`; every request of the cycle fails, so the blocks involved fail and roll back (decision 0014 §7). Proposed: `E0041` gets this meaning as well; record 0025 decides the code and the presentation.
- **Fixed order** (owner 5): modules without such dependencies are constructed in a fixed order. Proposed: the order of their module paths, so that the order does not depend on the file system. Record 0025 decides.
- **What counts as a request** (proposed; record 0025 decides): during construction, anything that needs more of another module than its written exported names: checking or running a function of it, the state or members of its class, the type of its field. Resolving an import does not ([§4](#4-imports-exports-and-paths)).
- **Ordinary processing** (proposed): ordinary analysis (function bodies, `comptime` expressions of decision 0009, BIR, diagnostics) runs after every module is Finalized, in the complete program, as decision 0016 §8 does after the last block. A function body that refers to another module is therefore not a request unless a run checks it during construction.
- **Initialization first** (owner 6): every module's initialization runs before the first module is constructed ([§8](#8-initialization)).

### 8. Initialization

- **Form** (owner 6, provisional spelling): at most one `init { … }` per module, among its declarations. Proposed: its body has the statements of a compile-time block (decision 0013 §2), and `init` becomes a keyword; record 0026 decides.
- **Order** (owner 6): all initializations run **before any processing**, each exactly once, in a **fixed order** (design record §16: "in an unspecified order"; architecture §5: "an implementation may choose a deterministic order"). Programs cannot observe the order: an initialization can only register hooks of its own module. Proposed: the order of the module paths.
- **Narrow** (owner 6, design record §16): an initialization may **only register hooks**. `inject` is rejected (proposed: `E0049`, extended), and **no capabilities are granted**: a request is denied (`E0045`) even if the execution policy grants it, with a note that initializations are granted nothing (proposed).
- **References to other modules** (owner, review of PR #367, 2026-12-24): an initialization may name handlers of other modules (`derive::add_tag` in the reference program). Registering a handler does not run it, so it is not a request into the handler's module: the name is resolved among the written exports ([§4](#4-imports-exports-and-paths)), and the handler's module is finalized on demand when the hook first runs. Record 0026 decides how much of the handler is checked at registration.

### 9. Hooks

- **One event** (owner 7): **"class complete"**, raised for a class after its written members and its class-level blocks, before other code sees the class as complete.
- **Handler** (owner 7): a function `(T: Type) ~> Unit`. It is compile-time-only (decision 0019 §3), and `T` is the class. It may **inject members into that class**, in **its own transaction**: `inject` executed by a hook's run inserts into `T`, after the class's members and the injections of earlier hooks (proposed).
- **Registration** (owner 7): hooks are registered in `init` and in **module-level blocks**, always for the **registering module's own classes**. A block's registration applies to the classes after it ("future events only", C9). Proposed: through a compile-time-only intrinsic of the built-in scope, provisionally `on_class_complete(handler)`, whose argument is the handler's name like the argument of `Memoize` (decision 0022 §8). A registration elsewhere (a class-level block, a `comptime` expression, a hook) is rejected; record 0026 decides the code.
- **Order** (owner 7, C9): the hooks of an event run in **registration order**: the hooks registered by the initialization first, then those of the module's blocks in the order of their runs.
- **Proposed details** (record 0026 decides): a hook that fails rolls back its own injections and the later hooks still run, as a failed block counts as finished (decision 0021 §10); each hook run has the budgets of a block's run (decision 0014 §4); the event is raised for declared classes and for classes injected at the module level, not for anonymous classes (decision 0022), which are created by evaluations, not constructed.
- **Provenance** (proposed): members injected by a hook have `Provenance::Injected` naming the hook's run (the registration, the handler and the class) instead of a block, so that diagnostics, hover and go-to-definition can show where they come from ([§12](#12-the-ide)).

### 10. Edit ownership

- **Implicit rule enforced by the host** (owner 8): a **block** may edit only **its own module**; a **hook** only the module that **registered** it. **Finalized modules reject edits.**
- **No capability values** (owner 8): edit capabilities as values (design record §17: "fine-grained, delegatable, narrowable, and non-copyable") need the edit API of Milestone 4 and the moves of Milestone 5.
  *Milestone 4* (proposed, [decision 0031 §14](0031-milestone-4-plan.md#14-deferred-items), pending the project owner's approval): neither the edit API nor capability values are part of Milestone 4 (owner Q14 on #475).
- **Reachability** (proposed): in 3c no source form can name another module as the target of an edit: `inject` inserts at the originating block or, in a hook, into the hook's class, which belongs to the registering module. The rule is therefore an invariant that the host checks before every edit; record 0026 decides whether a violation is a diagnostic or an internal error, and it is tested at the level of the host's API, as criterion C4 was at the level of the AST store ([roadmap §5.1](../architecture/roadmap.md#51-milestone-3a--injection-transactions-and-the-capability-gate)).

### 11. Dependency tracking

- **Per declaration, within one input revision** (owner 9): derived results record the declarations they depend on, **including negative lookups** ("there is no `a`", needed for universal function call syntax, [#316](https://github.com/mgerhold/backseat/issues/316), design record §25.4). An injection, a commit or a rollback discards only the results that depend on what changed, instead of every result (amends decision 0014 §5 and architecture §9).
- **A new input rebuilds everything** (owner 9): any file edit still rebuilds the whole program and reruns every block, initialization and hook (decision 0014 §6 unchanged). Reuse across input revisions, which needs a replay policy for reads and creations, is not part of 3c.
- **Not observable** (proposed): dependency tracking changes no program's meaning: criteria C5 and C6 (no stale results) keep holding, and the tests of 3c.3 observe it only through test-only counters of the database. The creation log, the read log and the memo tables keep their lifetimes (decisions 0015 §6, 0022 §7–§8).

### 12. The IDE

- **Semantic language server** (owner 10): analysis runs on a **worker thread** and is **canceled by the next edit** (the shape that decision 0007 §1 anticipated); **semantic diagnostics** are published; **hover** shows the kind, the signature and the provenance of a declaration; **go-to-definition** works across files and **into injected code**; **open documents override the files on disk**.
- **Nothing granted** (owner 10, C10): the language server never grants a capability; a denied one is reported (`E0045`). A blocked evaluation is reported by its budget diagnostics (`E0042`–`E0044`) or ended by cancellation, never by hanging.
- **Not in 3c** (owner 10): completion and semantic tokens.
- **Injected code** (proposed): injected declarations have no text of their own; go-to-definition leads to the source of their tokens (the token-sequence literal or splice of their provenance), and hover names the block or hook that injected them. Record 0028 decides the targets and the presentation.

### 13. Deferred items

None of the items under consideration is part of 3c (owner 11):

- **[#359](https://github.com/mgerhold/backseat/issues/359)** (parameter-dependent paths) and **factory composition** get a record of their own when a program needs them, otherwise Milestone 6.
  *Amended 2026-12-27 (by [decision 0029 §14](0029-parameter-dependent-paths.md#14-factory-composition), [decision 0029 §16](0029-parameter-dependent-paths.md#16-slice-plan), #359, accepted 2026-12-27):* decided by decision 0029; implemented in its own slice after Milestone 3c, before Milestone 4 (roadmap §5.4). Factory composition is defined there as `~> Type { T::Make() }` and its generalizations.
- **Nested classes** ([#343](https://github.com/mgerhold/backseat/issues/343), design record §25.4) stay `E0023` and are decided together with access modifiers, not with modules (amends the last sentence of that item).
- **[#350](https://github.com/mgerhold/backseat/issues/350)** (compile-time I/O, effects, conditional compilation): only the IDE rule that nothing is granted ([§12](#12-the-ide)).
- **Module-level and exported `comptime let`** (design record §17) come later.

### 14. Reference program and companion fixtures

#### The reference program

A project of four files plus the project file (owner 12; spellings provisional, the project file's name and format are record 0025's):

```text
// main.bs
import shapes::Point;

function main() ~> I32 {
    Point::fields()
}
```

```text
// shapes.bs
import census::count;
import derive::add_fields;
import derive::add_tag;

init {
    on_class_complete(add_tag);
    on_class_complete(add_fields);
}

export class Point {
    x: I32;
    y: I32;
}
```

```text
// census.bs
import shapes::Point;

export function count() ~> I32 {
    Point::fields()
}
```

```text
// derive.bs
export function add_tag(T: Type) ~> Unit {
    inject(`{ tag: I32; }`);
}

export function add_fields(T: Type) ~> Unit {
    inject(`{ function fields() ~> I32 { $(field_count(T)) } }`);
}
```

- **Imports:** `shapes` imports `census`, which imports `shapes`: a legal circular import (C8). Neither needs the other during construction, and the imports resolve against the written exports ([§4](#4-imports-exports-and-paths)).
- **Initialization:** `shapes`' `init` registers `add_tag` and then `add_fields` for its classes, before any module is constructed ([§8](#8-initialization)).
- **Construction:** the modules are constructed in the fixed order. When the walk of `shapes` passes the end of `Point`, the event "class complete" runs `add_tag` (a request into `derive`, which is finalized first) and then `add_fields`, each in its own transaction. `add_tag` injects the field `tag`; `add_fields` sees `x`, `y` and `tag`, so `field_count(T)` is 3, and injects `function fields() ~> I32 { 3 }` into `Point`.
- **Checking:** after every module is Finalized, `Point::fields()` in `main` (and in `census`) resolves to the injected static function.
- **Run:** exit status **3** (owner 12); with the two registrations swapped, `add_fields` sees `x` and `y` only and the status is **2**. The differential run gives the same.

#### Companion fixtures

Owner 12 names five; the programs are proposed and may be refined by the validation tasks. Each belongs to the sub-slice that it validates.

**3c.1, a cross-module compile-time cycle with its chain** (rejected):

```text
// a.bs
import b::two;

export function one() ~> I32 { 1 }

comptime {
    two();
}
```

```text
// b.bs
import a::one;

export function two() ~> I32 { 2 }

comptime {
    one();
}
```

Constructing `a` runs its block, which calls `b::two` and so finalizes `b` first. `b`'s block calls `a::one`, but `a` is waiting on `b`: the cycle diagnostic with the chain `a.bs: comptime@5:1 → module b → b.bs: comptime@5:1 → module a`. With `a`'s block removed, the program is valid: `a` no longer waits on `b`.

**3c.1, finalize on demand** (proposed, not named by the owner): a block sees another module finalized; exit status 2.

```text
// main.bs
import tags::Tagged;

comptime {
    inject(`{ function seen() ~> I32 { $(field_count(Tagged)) } }`);
}

function main() ~> I32 {
    seen()
}
```

```text
// tags.bs
export class Tagged {
    a: I32;

    comptime {
        inject(`{ b: I32; }`);
    }
}
```

In the fixed order `main` is constructed before `tags`; its block requests `Tagged`, so `tags` is finalized first and `field_count(Tagged)` is 2, not 1.

**3c.1, a legal circular import without hooks** (proposed): the reference program's import cycle, with `Point` written as in `examples/reflect.bs`; exit status 1. It validates the legal half of C8 before hooks exist.

**3c.2, future events only** (single-file; exit status 2):

```text
function add_fields(T: Type) ~> Unit {
    inject(`{ function fields() ~> I32 { $(field_count(T)) } }`);
}

class Before {
    a: I32;
}

comptime {
    on_class_complete(add_fields);
}

class After {
    a: I32;
    b: I32;
}

function main() ~> I32 {
    After::fields()
}
```

`Before` is complete before the block registers the hook, so the hook never runs for it: `Before::fields()` in `main` would be `E0059`.

**3c.2, the initialization order** (a test of `backseat-sema`): a project whose modules each have an `init`; the test checks that every initialization runs exactly once, before any block or hook, in the fixed order, also when the files are passed in another order.

**3c.3, IDE cancellation and denial** (tests of `backseat-ide` and `backseat-lsp`): an edit during an analysis whose block runs for a long time cancels it, and the diagnostics of the new version are published; a block that calls `read_env` gets `E0045` in the language server.

**3c.3, hover and go-to-definition into injected code** (tests of `backseat-ide` and `backseat-lsp`): in the reference program, hover on `fields` in `main.bs` shows a static function of `shapes::Point`, its signature and that the hook `add_fields` injected it; go-to-definition leads to the token-sequence literal in `derive.bs`.

#### Rejected programs

- `import shapes::Point;` in a single file: an import without a project ([§3](#3-the-project-file-and-single-file-mode)).
- `import shapes::*;`, `import shapes::Point as P;`, `import super::x;`: not supported yet (`E0023`).
- `census::helper()` where `helper` is not exported: a private declaration of another module ([§5](#5-visibility-and-member-access)).
- `` init { inject(`{ function f() ~> I32 { 1 } }`); } ``: `inject` in an initialization.
- `on_class_complete(main)`: a handler that is not `(T: Type) ~> Unit`.

### 15. Diagnostics

**New codes** (all proposed): the topic records fix the codes, numbered after the highest code at that time, with stages, messages and primary labels. Message texts are initial wordings.

| Problem | Example | Record |
| --- | --- | --- |
| the project file is missing, unreadable or malformed | a project directory without one | 0025 |
| an `import` in single-file mode | `import shapes::Point;` in `backseat build a.bs` | 0025 |
| a path names no module | `import shape::Point;` | 0025 |
| a module has no such declaration, or it is not exported | `import shapes::Hidden;` | 0025 |
| an import conflicts with a declaration or another import | `import a::f;` and `function f()` in one file | 0025 (or `E0004`, extended) |
| an exported class exposes a type that is not exported | `export class P { h: Hidden; }` | 0025 |
| two `init` in one module | `init { } init { }` | 0026 (or `E0004`, extended) |
| a registration outside an initialization or a module-level block | `on_class_complete(f)` in a class-level block | 0026 |
| a handler that is not `(T: Type) ~> Unit` | `on_class_complete(main)` | 0026 |
| an edit of another module or of a Finalized module, if it is a diagnostic | (not reachable from source in 3c, [§10](#10-edit-ownership)) | 0026 |

**Existing codes with extended meanings** (proposed): `E0004` (imports, `init`); `E0005` and `E0006` (names of other modules, with notes); `E0023` (globs, aliases, relative paths, re-exports, `export` where it is not allowed); `E0029` (limits on the files of a project); `E0041` (the cycle across modules, [§7](#7-cross-module-construction)); `E0045` (any request of an initialization, and every request in the language server); `E0049` (`inject` in an initialization); `E0059` (static functions that a hook injected, with notes on the registration).

### 16. Conflicts with existing decisions

| Conflict (#364) | Resolution | Where |
| --- | --- | --- |
| Construction runs "every block in source order" (0014 §3, 0019 §7) | Construction is per module: each module's walk runs its blocks in source order, and raises "class complete" at the end of each class; modules are constructed in the fixed order or on demand; all initializations run first. Hook runs are scheduled actions like block runs. Amends decision 0014 §3. | [§7](#7-cross-module-construction), [§9](#9-hooks), record 0025 (scheduler), record 0026 (hooks) |
| A class without blocks is "complete from the start" (0021 §10) | A class is complete only after its "class complete" event: until the walk reaches its end, its state is its written members up to its first unfinished block plus committed injections (0021 §10); the hooks' injections are added at the event. A class without blocks and without hooks is unchanged. Amends decision 0021 §10. | [§9](#9-hooks), record 0026 |
| Kept diagnostics with "move that block" (0016 §8) don't apply across modules | Within a module they apply unchanged. Across modules, a request finalizes the other module first, so no declaration of another module is "injected only by a later block"; the remaining case is a cycle, which has its own diagnostic. | [§7](#7-cross-module-construction), record 0025 |
| Creation-log keys and provenance assume one AST store; only block runs may edit (0014) | Proposed: one program store holds every module, so AST IDs stay unique and the keys of decision 0022 §7 stay valid; record 0025 decides. A hook run is a new owner of creations, keyed by its registration and class, and a new provenance; record 0026 decides and amends decision 0022 §7. Hook runs edit in their own transactions (owner 7). | [§9](#9-hooks), records 0025 and 0026 |
| Conservative invalidation discards everything on every injection (0014 §5) | Per-declaration dependency tracking within an input revision (owner 9). Amends decision 0014 §5 and architecture §9. | [§11](#11-dependency-tracking), record 0027 |
| "Private by default" class members (§6, §17) would invalidate 3b's `Point::seen()` | No member access control in 3c (owner 4); access control comes with instances, as an accepted breaking change. | [§5](#5-visibility-and-member-access) |
| Exported `comptime let` (§17) presupposes module-level `comptime let` | Both come later (owner 11). | [§13](#13-deferred-items) |

### 17. Topic records

The plan's rules leave details open; four topic records decide them, each starting with owner questions, as for decisions 0013–0016 and 0020–0022.

**Cut** (proposed): the records follow the sub-slices, so that each sub-slice can start once its own records are accepted. The cut suggested in #364 (0025 modules, imports, project file and visibility; 0026 scheduling, lifecycle, initialization and hooks) would put the scheduler, which 3c.1 needs for C8, into the record of 3c.2's hooks, so that 3c.1 would wait for the hook decisions. This record therefore moves scheduling and the module lifecycle states into record 0025. If record 0025 turns out too large, it may be split into two records (modules and imports; the scheduler) when it is drafted.

1. **0025 — Modules, imports, the project file, visibility and the scheduler** (3c.1). Open questions:
   - the project file: its name and format, its contents (an entry module, other settings), how the CLI finds it (a path argument, the current directory) and how a project is selected versus a single file;
   - the hierarchy below the root: which files belong to the project (recursion, hidden and build directories), a file and a directory with the same name, file names that are not identifiers, the naming convention for module names, the limits of `E0029`;
   - the entry point: which module holds `main`, and whether a `main` elsewhere is allowed;
   - imports and paths: the grammar and position of `import`, the resolution of a path's first segment (a module, an imported name or a declaration of the file), conflicts between imports and declarations, duplicate and unused imports;
   - exports: `export` with `unsafe extern`, the exposed-type rule of [§5](#5-visibility-and-member-access), `export` in a single file;
   - symbols: the spelling of module-qualified symbols, extern functions declared in several modules, the root module's prefix; amendments of decisions 0006 §3 and 0020 §4;
   - the semantic database's input: one program store for all modules (proposed) or one per module, file IDs in the source map, the driver API (`Compilation::load` and a project counterpart), diagnostics rendered across files;
   - multi-file fixtures: the layout (a directory with a project file), a `file` key for expected diagnostics, the differential check; an amendment of decision 0002 §1;
   - the scheduler: the fixed order, what counts as a request into another module, how a requester is suspended, the cycle diagnostic's code (`E0041` extended, or a new code) and chain across files, the nesting limit across modules (decision 0011 §1), and whether a module whose block failed is Finalized;
   - dumps per module, and the formatting of imports and exports (an amendment of decision 0008).
2. **0026 — Initialization, hooks and edit ownership** (3c.2). Open questions:
   - `init`: the spelling, the position among the declarations, duplicates, the statements it allows, the calls it may make (the question of [§8](#8-initialization)), failures, the fixed order;
   - the registration intrinsic: its name and signature, the argument form, the handler checks and their code, the places where it is allowed and the code elsewhere, registering a handler twice;
   - the event "class complete": the exact point in the walk, which classes raise it (injected classes, anonymous classes), the state of the class seen by a hook, what a hook may inject (fields and static functions), a hook that fails;
   - hook runs: transactions, budgets, cancellation, outcomes in the construction record, kept diagnostics and their hints;
   - provenance of hook-injected members and its labels; hook runs as owners in the creation log (an amendment of decision 0022 §7);
   - `inject` in a hook (an amendment of decision 0016 §3 and §7) and in an initialization (`E0049`), capabilities in an initialization (`E0045`);
   - edit ownership: how the host enforces it, and whether a violation is a diagnostic or an internal error;
   - dumps of initialization and hook outcomes; formatting of `init`.
3. **0027 — Dependency tracking and invalidation** (3c.3). Open questions:
   - the granularity: which declarations and results are tracked (functions, classes and members, blocks, sites, signatures, BIR), and the representation of negative lookups, including "class `T` has no member `f`";
   - what an injection, a commit and a rollback discard, and how this interacts with the transactional view, the journal of #159 and the internal revisions (criterion C6 keeps holding);
   - dependencies across modules;
   - how tests observe reuse without changing behavior;
   - what stays out: reuse across input revisions and a replay policy for reads and creations.
4. **0028 — IDE semantic services** (3c.3). Open questions:
   - threading: the database is `!Send`, so whether the worker thread owns a database built from a snapshot of the inputs, how the next edit cancels it (decision 0007 §1), and debouncing;
   - projects: finding the project of an open document, documents outside any project, several workspace folders, files that are not open (read from disk; file watching);
   - semantic diagnostics: per file, for files that are not open, and for injected code;
   - hover: content and format (kind, signature, provenance); go-to-definition: targets for written and injected declarations, across files;
   - the execution policy of the language server (no grants, budgets), and the report of a blocked evaluation;
   - changes to the VS Code extension (for example "Build and Run" for projects).

### 18. Amendments

Each amended document gets a dated note (2026-12-24, by this record, marked *proposed*, pending the owner's approval) that links the section of this record:

- **[Language design record](../language/language-design-decisions.md) §17** (owner 2, F3, 4): every file is a module and modules come from the file system, not from declarations in the parent; a project file marks the root; a single file is an implicit root without imports; every module may import every other module for now, and restricting module visibility later is an accepted breaking change; no member access control until instances. Notes in **§6** (no access control in 3c), **§16** (the 3c subset of initialization and hooks), **§24** (the ordering model of [§7](#7-cross-module-construction)) and **§25** (§25.1 items 1 and 6, §25.2 on submodule declaration syntax, §25.4 on nested classes, UFCS and #350).
- **[Roadmap](../architecture/roadmap.md):** §1 gets the rows 3c.1–3c.3; the note of §5 names this record; §5.3 gets the note and the subsections §5.3.1–§5.3.3 ([§1](#1-roadmap-sub-slices-and-records)).
- **[Decision 0012](0012-milestone-3-slices.md):** the deliverables of 3c are refined and split into three sub-slices, one criterion each; C8–C10 keep their texts.
- **[Decision 0014](0014-transactions-and-compile-time-blocks.md) §3 and §5:** construction is per module, with initializations first and hook runs as scheduled actions in their own transactions; invalidation becomes per-declaration within an input revision.
- **[Decision 0021](0021-reflection.md) §10:** a class is complete only after its "class complete" event.
- **[Architecture](../architecture/architecture.md) §9, §10 and §12:** dependency tracking within an input revision; finalize on demand as the cross-module visibility rule; the semantic language server.
- **Left to the topic records** (each amends when it decides): decision 0002 §1 (multi-file fixtures), decision 0006 §3 and decision 0020 §4 (symbols), decision 0008 (formatting), decision 0010 §7 (the cycle across modules), decision 0016 §3 and §7 (`inject` in hooks), decision 0022 §7 (hook runs in the creation log), decision 0007 §1 (the snapshot and cancellation API) and development §6.1 (the new codes, with the implementing tasks).

### 19. Out of scope

- **Import forms:** globs, aliases, relative paths and re-exports (owner 3).
- **Module visibility rules** beyond `export` (owner F3) and **member access control** (owner 4): `public`, `protected`, `private` stay `E0023`.
- **Capability values** for edits (owner 8): Milestones 4 and 5.
  *Milestone 4* (proposed, [decision 0031 §14](0031-milestone-4-plan.md#14-deferred-items), pending the project owner's approval): not Milestone 4 (owner Q14 on #475); proposed: Milestone 6, after the moves of Milestone 5.
- **Other lifecycle events** (owner 7): module events, member events, hooks on other modules' classes.
- **Reuse across input revisions** (owner 9).
- **Completion and semantic tokens** (owner 10).
- **The deferred items** of [§13](#13-deferred-items) (owner 11), including module-level and exported `comptime let`.
- **The standard library** and its import in single-file mode (owner 2: "later").
- **Separate compilation**, parallel module processing (architecture §10) and persistent caches.

### Grammar

Illustrative (proposed); the topic records fix the grammar. Changes to the grammar of decisions 0019–0022:

```ebnf
(* Structural grammar: stage 1 *)
file            = { import_decl } , { declaration } ;
import_decl     = "import" , path , ";" ;
path            = IDENT , "::" , IDENT , { "::" , IDENT } ;
declaration     = [ "export" ] , ( function_decl | extern_decl | class_decl )
                | comptime_block | init_block ;
init_block      = "init" , "{" , { statement } , "}" ;

(* Type positions and expressions: a name may be qualified *)
qualified_name  = IDENT , { "::" , IDENT } ;
```

- **Keywords** (proposed): `import`, `export` and `init` become keywords. `on_class_complete` is an intrinsic of the built-in scope.
- **Paths** (proposed): `shapes::Point::fields()` is a path whose module part is `shapes`; the left side of the last `::` is a type position (decision 0020 §8). An uncalled path stays `E0023`.

## Alternatives

The owner chose among options on #364; the alternatives below are the options that were not chosen, followed by those of the proposed details.

- **Slicing** (owner 1): **one slice** for the whole milestone would combine three independent risks (modules and the scheduler, hooks, dependency tracking and the IDE) and take long to show a result; **two slices** would still combine two of them. **One record for everything** would mix topics with different risks.
- **Modules from declarations** (owner 2): design record §17 as written, where parent modules declare their children and the children's visibility. It gives control over the hierarchy but needs a module declaration syntax (§25.2) and a second source of truth beside the file system; the owner chose files only and amended §17.
- **No project file** (owner 2): discovering modules from the directory of the file passed to the compiler would make the root depend on how the compiler is called; a project file fixes it.
- **Import forms** (owner 3): globs, aliases, relative paths and re-exports are conveniences that 3c does not need, and each has rules of its own (conflicts, shadowing, cycles of re-exports).
- **Restricted imports now** (owner F3): letting a parent control which modules see a child needs the parent declarations that the owner dropped.
- **Member access control now** (owner 4): `private` by default would make `Point::seen()` in `reflect.bs` an error and needs rules for injected members, all before instances exist.
- **Cross-module visibility during construction** (owner 5): **written declarations only** (another module seen without its injections) would make what a block sees depend on whether a name was written or injected; **constructing all modules in import order** fails on legal circular imports.
- **Initialization** (owner 6): **arbitrary compile-time code in `init`** (injections, capabilities) contradicts design record §16, which keeps initialization narrow.
- **Hook events** (owner 7): **more events** (module complete, member added) would add ordering rules that C9 does not need; one event validates the design.
- **Edit capabilities as values** (owner 8): they need the edit API (Milestone 4) and non-copyable values (Milestone 5).
- **Dependency tracking** (owner 9): **per module** is too coarse to exercise the negative lookups that UFCS needs; **reuse across input revisions** needs a replay policy for reads and creations, a design of its own.
- **IDE scope** (owner 10): **syntax only** would not test C10; **completion and semantic tokens** add features without a new risk.
- **Deferred items** (owner 11): including #359, factory composition or nested classes would add language features without a 3c criterion.
- **Proposed details:**
  - **Imports that wait for construction:** resolving imports against the finalized module would turn every circular import into a cycle; resolving against written exports, with injected exports rejected, avoids it.
  - **Separate LLVM modules per Backseat module:** needs external symbols and a mangling scheme for linkage, which separate compilation would need; one LLVM module keeps internal linkage.
  - **Records cut as suggested in #364:** see [§17](#17-topic-records).
  - **Initialization order by import graph:** observable by nothing (an initialization can only register hooks of its own module), so a simple fixed order suffices.

## Consequences

- **Documents changed with this record:** the language design record (§17, with notes in §6, §16, §24 and §25), the roadmap (§1, §5, §5.3), decisions 0012, 0014 and 0021, the architecture document (§9, §10, §12) and the book's summary. The README is updated when Milestone 3b is validated ([#341](https://github.com/mgerhold/backseat/issues/341)).
- **Topic records** (written next, [§17](#17-topic-records)): 0025 before 3c.1, 0026 before 3c.2, 0027 and 0028 before 3c.3. Each starts with owner questions.
- **Proposed implementation tasks** (the epic, stories and tasks are created after the topic records of a sub-slice are accepted). Every task adds its diagnostics, tests and documentation, and every bug fix a regression test.
  - **3c.1** (after record 0025):
    1. **Syntax:** `import`, `export`, qualified paths; recovery; the lossless corpus.
    2. **AST:** module and import nodes, `export`, one program store for several modules, lowering, the AST dump.
    3. **Driver and CLI:** the project file, discovery, single-file mode, multi-file source maps and rendering; `check`, `build` and `dump` on projects.
    4. **Name resolution across modules:** module namespaces, imports, qualified paths, export checks and their diagnostics.
    5. **The scheduler:** lifecycle states, per-module construction, finalize on demand, the cycle diagnostic.
    6. **Code generation:** module-qualified symbols.
    7. **Fixtures:** the multi-file convention in `backseat-fixtures`.
    8. **Formatter and editor:** formatting of imports and exports; TextMate grammar and document symbols.
    9. **Validation of 3c.1** (C8).
  - **3c.2** (after record 0026):
    1. **Syntax and AST:** `init`.
    2. **Initialization:** the run before construction, the fixed order, the narrow host.
    3. **Hooks:** the registration intrinsic, the hook table, the event "class complete" in the walk, hook transactions, provenance, the creation-log owner, edit ownership.
    4. **The reference program** and the fixtures of 3c.2; dumps.
    5. **Formatter and editor:** `init` and the intrinsic.
    6. **Validation of 3c.2** (C9).
  - **3c.3** (after records 0027 and 0028):
    1. **Dependency tracking** in `backseat-sema`.
    2. **IDE workspace:** projects, open documents over files on disk, the worker thread and cancellation, semantic diagnostics.
    3. **Hover and go-to-definition** in `backseat-ide` and `backseat-lsp`.
    4. **VS Code extension** changes, if record 0028 needs them.
    5. **Validation of 3c.3** (C10) and the milestone's evidence on its epic.
- **Accepted breaking changes:** restricting module visibility and member access control will reject programs that 3c accepts (owner 4, F3); their records must name the affected programs and fixtures.
- **Not decided by this milestone:** the deferred items of [§13](#13-deferred-items), the standard library, capability values, reuse across input revisions, separate compilation.
