# 0028 — IDE semantic services (Milestone 3c.3)

## Status

*Accepted* (approved by the project owner as a whole on 2026-12-27, [#395](https://github.com/mgerhold/backseat/issues/395); drafted 2026-12-27 for #395). This is the fourth topic record of [decision 0024](0024-milestone-3c-plan.md) ([§17](0024-milestone-3c-plan.md#17-topic-records), item 4); its rules are what sub-slice 3c.3 implements for the language server, the VS Code extension and the new command `backseat run` (dependency tracking is [decision 0027](0027-dependency-tracking-and-invalidation.md)'s, [#382](https://github.com/mgerhold/backseat/issues/382)). It builds on [decision 0025](0025-modules-imports-and-the-scheduler.md) (modules, the project file, the scheduler) and [decision 0026](0026-initialization-hooks-and-edit-ownership.md) (initialization and hooks), both accepted. Decisions 0024–0026 and the owner's answers on [#364](https://github.com/mgerhold/backseat/issues/364), [#371](https://github.com/mgerhold/backseat/issues/371) and [#377](https://github.com/mgerhold/backseat/issues/377) are binding and are not decided again here. The project owner answered the questions of this record before drafting, on #395 (2026-12-27): the comment ["Owner decisions, round 1"](https://github.com/mgerhold/backseat/issues/395#issuecomment-8116261169) holds Q17, Q1, Q2 and Q3, ["round 2"](https://github.com/mgerhold/backseat/issues/395#issuecomment-8116323924) Q4–Q7, and ["rounds 3–5"](https://github.com/mgerhold/backseat/issues/395#issuecomment-8116822755) Q8–Q16, Q15b, Q15c and the block of defaults D1–D19, which the owner confirmed as a block. The column "Source" in the overview records where each rule comes from: "owner (Qn)" is answer Qn; "owner (Dn)" is default Dn of that block; "0024 §n" and the like are rules of earlier records, restated so that this record is complete; "owner (review Qn)" and "owner (review Rn)" are the answers of the owner's review of the draft (PR [#396](https://github.com/mgerhold/backseat/pull/396), [comment of 2026-12-27, review](https://github.com/mgerhold/backseat/issues/395#issuecomment-8117359239)): Qn answers question n that the draft left open, Rn accepts or changes the n-th group of the rules that the draft proposed; "owner (review)" marks a detail that no item names, accepted with the record as a whole. In the review the owner accepted every recommendation with one change: a document inside a project directory but outside `src/` gets syntax diagnostics only (review R3), which overrides D6 for that case. Only the message wordings remain initial wordings. Q15 is the one answer that differs from the recommendation of the research: Build and Run calls a new CLI command, `backseat run`. Q17 was decided first, because the 3c.1 task [#388](https://github.com/mgerhold/backseat/issues/388) creates the crate it names. All spellings are provisional unless a rule says otherwise (#364).

This record amends [decision 0007](0007-lsp-library.md) (§1, §3), [decision 0015](0015-capability-gate.md) (§9, §10), [decision 0018](0018-editor-integration.md) (§2, §6, §8), [decision 0024](0024-milestone-3c-plan.md) (§1, §12), [decision 0025](0025-modules-imports-and-the-scheduler.md) (§7, §11, §19), [decision 0026](0026-initialization-hooks-and-edit-ownership.md) (§15), the [architecture document](../architecture/architecture.md) (§12), the [development guide](../architecture/development.md) (§2.2, §5, §5.2) and the [roadmap](../architecture/roadmap.md) (§5.3.3); see [§20](#20-amendments). Each amended document gets a dated note (2026-12-27, *accepted* 2026-12-27) that names this record.

Amended 2026-12-27 (by [decision 0029](0029-parameter-dependent-paths.md), [#359](https://github.com/mgerhold/backseat/issues/359), *accepted* 2026-12-27): hover shows the type of a binding whose value is known per call as `known per call`; the name after `::` of a dependent path (`T::Make`) has no hover and no definition ([§8](#8-hover), [§9](#9-go-to-definition); [decision 0029 §13](0029-parameter-dependent-paths.md#13-headers-and-the-ide)).

Amended 2026-12-29 (by [decision 0031](0031-milestone-4-plan.md), [#475](https://github.com/mgerhold/backseat/issues/475), *accepted* 2026-12-29): the syntax services on the main loop build each document's operator set from its preamble, `core`'s prelude and a structural parse of the imported modules' operator declarations, read from open documents or from disk, without executing code ([§3](#3-the-worker); [decision 0031 §8](0031-milestone-4-plan.md#8-operator-sets-without-executing-code)). The other rules of this record stay valid.

Amended 2026-12-29 (by [decision 0033](0033-core-library-and-prelude.md), [#478](https://github.com/mgerhold/backseat/issues/478), *accepted* 2026-12-29): the main loop keeps, per project, the stage-1 parse of each module and builds the operator sets from open documents first, then disk ([§3](#3-the-worker); [decision 0033 §11](0033-core-library-and-prelude.md#11-operator-sets)); hover and go-to-definition reach `core`'s declarations in the read-only virtual document `backseat-core:/core.bs`, served by the custom request `backseat/coreDocument` and shown by a content provider of the extension, and hover shows a `core` declaration's leading comments ([§8](#8-hover), [§9](#9-go-to-definition), [§12](#12-the-protocol), [§15](#15-the-vs-code-extension); [decision 0033 §13](0033-core-library-and-prelude.md#13-locations-inside-core)); an inactive operator that a module exports gets an import quick fix, and the import help of `core`'s names applies in single files too ([§10](#10-quick-fixes-that-add-imports); [decision 0033 §9](0033-core-library-and-prelude.md#9-names-from-the-prelude), [decision 0033 §11](0033-core-library-and-prelude.md#11-operator-sets)).

Amended 2026-12-29 (by [decision 0034](0034-transformers-and-expansion.md), [#481](https://github.com/mgerhold/backseat/issues/481), *accepted* 2026-12-29): hover on an **operator use**, on the symbol of an operator import and on the symbol of an operator declaration answers with the operator declaration as written, the provenance line ``in module `digits` `` and its `///` doc comments; go-to-definition leads to the declaration's symbol, and the transformer is one more go-to-definition away; names in operands keep their hover and definition, positions in a transformer's literal have none ([§8](#8-hover), [§9](#9-go-to-definition); [decision 0034 §12](0034-transformers-and-expansion.md#12-editor)).

Amended 2026-12-29 (by [decision 0035](0035-hygiene-bound-names.md), [#482](https://github.com/mgerhold/backseat/issues/482), *accepted* 2026-12-29): hover and go-to-definition answer on a marked name `#name` inside a token-sequence literal as for the same name outside it, since a bound name refers to one declaration wherever the literal is inserted; every other position inside a literal keeps no hover and no definition (owner D11) ([§8](#8-hover), [§9](#9-go-to-definition); [decision 0035 §9](0035-hygiene-bound-names.md#9-hover-and-go-to-definition)).

Amended 2026-12-29 (by [decision 0036](0036-attributes.md), [#483](https://github.com/mgerhold/backseat/issues/483), *accepted* 2026-12-29): hover and go-to-definition answer on an attribute's path as on a callee; a declaration's signature as written leaves its attributes out; a member injected by an attribute run has the provenance line ``injected by `shapes::Point::attribute@1:3` (`derive::add_fields`) `` ([§8](#8-hover), [§9](#9-go-to-definition); [decision 0036 §17](0036-attributes.md#17-editor)).

## Context

Decision 0024 §12 fixes the scope (owner 10 on #364): a **semantic language server** whose analysis runs on a **worker thread** and is **canceled by the next edit**; **semantic diagnostics**; **hover** with the kind, the signature and the provenance of a declaration; **go-to-definition** across files and **into injected code**; **open documents override the files on disk**; the server **never grants a capability**, and a blocked evaluation is reported by its budget diagnostics or ended by cancellation; **no completion and no semantic tokens** in 3c. Decision 0025 left the project of an open document, semantic diagnostics across files, per-file setters of the database and the quick fixes that add imports to this record ([§11](0025-modules-imports-and-the-scheduler.md#11-the-database-the-ast-and-the-driver), [§19](0025-modules-imports-and-the-scheduler.md#19-editor), R9.7 in [§7](0025-modules-imports-and-the-scheduler.md#7-paths-and-name-lookup)); decision 0026 left hover and go-to-definition on hook-injected members ([§15](0026-initialization-hooks-and-edit-ownership.md#15-formatting-and-editor)).

The acceptance criteria of 3c.3 for this record ([0024 §1](0024-milestone-3c-plan.md#3c3--dependency-tracking-and-the-ide-c10)):

- **C10:** "IDE analysis can cancel or report a blocked evaluation without hanging or silently granting external permissions."
- An edit during a long analysis cancels it; the server keeps answering requests and publishes the diagnostics of the new version.
- A compile-time read of an environment variable in the language server is reported as denied (`E0045`), "whatever the execution policy of the CLI grants". The CLI grants nothing ([decision 0015 §9](0015-capability-gate.md#9-driver-api)), so this record restates the criterion as what it tests: **the server reports `E0045` even when the variable is set in its process environment, and nothing can grant it** ([§7](#7-the-execution-policy-of-the-server)).
- Hover and go-to-definition work across the files of the reference program and on members that its hooks injected.
- Semantic diagnostics are published for every file of a project.

Decision 0024 §17 lists what this record decides: threading and cancellation; projects (the project of a document, documents outside any project, several workspace folders, unopened files, file watching); semantic diagnostics per file, for unopened files and for injected code; hover and go-to-definition; the execution policy of the server; changes to the VS Code extension.

**What the code does today:**

- **`backseat-lsp`** handles every message on its main loop, in order; `$/cancelRequest` is ignored because every request is answered before the next message is read (`crates/backseat-lsp/src/server.rs:147–149`). The server sends no requests and drops responses (`server.rs:82–83`). It announces full synchronization, document symbols and formatting (`server.rs:168–182`). Each secondary label becomes `relatedInformation` **in the same document** (`crates/backseat-lsp/src/convert.rs:67–78`).
- **`backseat-ide`** owns the open documents; each document version has its own single-file source map (`crates/backseat-ide/src/lib.rs:55–68`, `document.rs:110`). A `Document` is `Send + Sync`, and the semantic API is "decided with the first semantic feature" (`lib.rs:70–80`). It depends on `backseat-base`, `backseat-diagnostics`, `backseat-syntax` and `backseat-fmt`; its dependency test, like that of `backseat-lsp`, forbids `backseat-interpreter` anywhere in the dependency tree (`crates/backseat-ide/tests/dependencies.rs:39`, `crates/backseat-lsp/tests/dependencies.rs:39`).
- **`backseat-driver`** loads one file into a new source map, builds the database and installs `ProcessEnvironment` (`crates/backseat-driver/src/compilation.rs:132–160`, `:153`); it depends on `backseat-codegen-llvm`, so the server cannot use it. Decision 0025 §11 placed project loading in the driver; owner Q17 moves it into a new crate without LLVM, which #388 creates in 3c.1.
- **`backseat-sema`**: `Database` takes one file's text, AST and syntax diagnostics (`crates/backseat-sema/src/database.rs:540`, `:559`; decision 0025 §11 replaces it by the project input in 3c.1). It holds `Rc` values (e.g. `database.rs:294`), so it is `!Send`. A new database has an **empty environment** in which every variable is unset; sema never reads the process environment (`crates/backseat-sema/src/environment.rs:17–21`, `:93–98`). The `CancellationFlag` is an `Arc<AtomicBool>` (`crates/backseat-interpreter/src/policy.rs:84–91`), checked by the interpreter before every step and by sema before each block run (`crates/backseat-sema/src/construct.rs:520`), each evaluation (`evaluation.rs:1828`) and each memo miss (`evaluation.rs:3410`); parsing, lowering, name resolution and type checking do not check it. A test-only `CancelPoint` sets the flag at chosen points (`evaluation.rs:761–775`). The public queries resolve names and types of AST nodes (`database.rs:711–895`), but there is no query from a source position to a node.
- **`E0045`** has the fixed note "capabilities are granted through the execution policy of the driver API; the command line grants none" and the help ``grant `Capability::ReadEnv("PORT")` to read `PORT` `` (`crates/backseat-sema/src/intrinsics.rs:243–249`).
- **The VS Code extension**'s "Build and Run" saves the active file and sends `<backseat> build <file name> && ./<stem>` to a terminal in the file's folder (`editors/vscode/src/buildAndRun.ts:44–53`, `editors/vscode/src/extension.ts:123–148`), which does not work for a module of a project.

Guiding principle, as in decisions 0024–0027: **the smallest design that meets the criteria.** Every analysis starts from scratch for the whole project (owner D2; reuse across input revisions is out of scope, 0024 §19); the server adds threads and project handling, not a second analysis.

## Decision

### Overview

| # | Question | Rule | Source |
| --- | --- | --- | --- |
| 1 | Projects and documents | a document belongs to the nearest ancestor directory with `project.bs` whose `src/` contains it; a document inside a project directory but outside `src/` gets syntax diagnostics only; other documents are single files with a worker of their own; a project is analyzed while one of its files is open; workspace folders play no role | owner (Q3, Q4, D6, D7, D8; review R2, R3, R4) |
| 2 | Project loading | a new crate without LLVM, provisionally `backseat-project`, used by the driver and the server; amends decision 0025 §11 | owner (Q17; review R1) |
| 3 | The worker | one worker thread per analyzed project; a fresh `Database` from a `Send` snapshot of the whole input; one source map per analysis; the worker answers the project's semantic requests in order | owner (Q1, D1, D2, D9; review R5) |
| 4 | Cancellation | any change of a project's inputs cancels its analysis at once, no debounce; a fresh flag per analysis; `$/cancelRequest` answers `RequestCanceled`; loading, lowering and type checking are not interruptible in 3c | owner (Q2, D3; review Q3, R5) |
| 5 | Files on disk | every analysis walks `src/` again and reads unopened files from disk; the server watches `**/*.bs` | owner (Q5; review) |
| 6 | Publishing diagnostics | syntax diagnostics of an edited document at once, on the main thread; the full set for every file of the project when an analysis completes; one place per diagnostic, secondary labels as related information; location-less ones on `project.bs` | owner (Q6, Q7, D4; review R5) |
| 7 | The execution policy | the CLI's default budgets; no grants and an empty environment; `E0045` with the note "the language server grants no capabilities"; no progress reports | owner (Q8, Q9, Q10, D5; review R8), 0024 §12 |
| 8 | Hover | declarations and names: kind, signature, module, provenance; a class lists its members with their origins; Markdown with a fenced signature and file links | owner (Q11, Q12, D11, D12; review R9) |
| 9 | Go-to-definition | one location: the declaration's name; for an injected declaration its name tokens in the literal, the splice, or the `inject` call | owner (Q13, D10, D11; review R10) |
| 10 | Import quick fixes | in 3c.3; structured suggested edits in the diagnostic; one `quickfix` per exporting module, none preferred | owner (Q14; review R6) |
| 11 | Sema queries for the IDE | public queries from a position to a node, the definitions of paths and members, modules, and origins | owner (D18) |
| 12 | The protocol | the announced capabilities, the request `backseat/project`, logging through `window/logMessage` | owner (D14, D19, Q15b; review R7) |
| 13 | The dependency boundary | `backseat-ide` depends on sema; "no LLVM, no direct interpreter dependency"; decision 0015 §9's "the language server does not depend on sema" is superseded | owner (D15) |
| 14 | `backseat run` | a new CLI command: builds like `build`, passes the arguments after `--`, exits with the program's status, runs nothing on a failed build; `E0075` when the program cannot be started | owner (Q15, Q15c; review Q2, R11) |
| 15 | The VS Code extension | Build and Run asks the server for the project and calls `backseat run`; no new settings; saves the project's modified documents and runs in the project directory | owner (Q15, Q15b, D16; review Q1, Q4, R11) |
| 16 | Testing | a test-only pause point in the worker; in-memory projects with cursor markers; the server over an in-memory connection; Node unit tests; no end-to-end tests in CI | owner (Q16) |
| 17 | Out of scope | completion, semantic tokens, references, rename and the rest of the list | owner (D13), 0024 §12, §19 |
| 18 | Outlook: grants in the server | not decided; a note for the record that introduces capability values | owner (Q10, question for later) |
| 19 | Diagnostics | no new codes in the server; `E0045` and `E0005`/`E0006` changed; the new code `E0075` of `backseat run` | owner (review Q2, R8) |
| 20 | Amendments | decisions 0007, 0015, 0018, 0024, 0025, 0026; architecture §12; development §2.2, §5, §5.2; roadmap §5.3.3 | owner (D17) |

### 1. Projects and documents

- **The project of a document** (owner Q3): a document belongs to the **nearest ancestor directory `P` that holds `project.bs` and whose `src/` contains the document's file**. A document **inside a project directory but outside `src/`**, that is, below a directory with `project.bs` but in no project by this rule, gets **syntax diagnostics only** (owner review R3, which overrides D6 for this case): no worker and no semantic analysis. A document **outside every project directory** is analyzed in **single-file mode** (owner D6), as `backseat check <file>` would analyze it: on its own, its imports `E0065` (decision 0025 §6).
  - Ancestors are searched up to the root of the file system. The rule does not depend on the workspace folders of the editor, so **several workspace folders** need no rule of their own: each document finds its project by its path.
  - `P/README.bs` or `P/tests/a.bs` is not in `P/src/`, so the search goes on above `P`; usually it finds nothing, and since `P` has a `project.bs`, the file gets syntax diagnostics only (owner review R3). Analyzing it as a single file would report its imports as `E0065`, which only misleads in a project.
  - A nested project (decision 0025 §3): for `root/src/vendor/src/a.bs` with `root/src/vendor/project.bs`, the nearest project is `root/src/vendor`. The file is also the module `vendor::src::a` of `root`; while `root` is analyzed for another open document, the file is read as a module of `root` too, with its open text ([§3](#3-the-worker)), and diagnostics of both analyses would land on one URI. The server publishes for a URI only the diagnostics of the document's own project, `root/src/vendor` (owner review R2).
  - The rule is the language server's only. The CLI keeps "no search of parent directories" (decision 0025 §2, owner Q15b).
- **`project.bs`** (owner D7): a document named `project.bs` belongs to the project of its own directory. It is parsed as a project file (decision 0025 §19), and its changes are changes of the project's input.
  - *Note (2026-12-27, [owner answers on #409](https://github.com/mgerhold/backseat/issues/409#issuecomment-8121164423), 1):* this holds also for a nested project file such as `root/src/vendor/project.bs`: it belongs to `root/src/vendor` and is parsed as a project file, and only that project's diagnostics are published on its URI. `root` still reads it as its module `vendor::project`, but `root`'s diagnostics for it (such as `E0063`, a `project` declaration outside `project.bs`) are not shown there, as for other nested files (owner review R2).
- **Documents that are not modules** (owner review): a document of a project that the walk does not make a module (a name that is `E0064`, below a directory whose name starts with `.`, not ending in `.bs`) belongs to the project by the rule above, but only its syntax diagnostics are published for it; `E0064` itself is placed on `project.bs` ([§6](#6-publishing-diagnostics)).
- **Lifetime** (owner Q4): a project is analyzed **once one of its files is open** (a module or `project.bs`), and diagnostics are published for **all of its files**, open or not. When the last open document of the project closes, the project's diagnostics are **cleared** (an empty list for every file that has some) and its **worker stops**. A single-file document is a project of its own with one module: it gets a worker when it is opened, which stops when it closes (owner review R4).
- **The project changes** (owner review R4): when a watched `project.bs` is created or deleted ([§5](#5-files-on-disk-and-watching)), the server finds the project of every open document again; a document whose project changes leaves the old project (which stops if no document is left) and joins the new one.
- **URIs** (owner D8): only `file:` URIs have a path. The server converts `file:` URIs to paths and back itself (percent-decoding and -encoding of the path), without the `url` crate, as decision 0007 §1 keeps URIs as strings. A document with another scheme (`untitled:`) has no path: it is a single file without a project, and its diagnostics name it by its URI (owner review R4).

### 2. Project loading

- **A new crate without LLVM** (owner Q17; amends [decision 0025 §11](0025-modules-imports-and-the-scheduler.md#11-the-database-the-ast-and-the-driver), which put loading in the driver): the crate **`backseat-project`** (provisional name) holds the parse of `project.bs`, the walk of `src/`, the module-name checks, `E0062`–`E0064`, the load errors `E0027`–`E0029` of a project, the lowering of all modules into one store and the in-memory constructor. The driver and the language server both use it; the driver keeps `Compilation::load_project`, the CLI, the output paths and rendering. It is created by the 3c.1 task [#388](https://github.com/mgerhold/backseat/issues/388), whose requirements already follow the answer; whether it also builds the database's project input or hands the loaded modules to its caller is settled on #388. Either way it depends on neither `inkwell` nor `llvm-sys`.
- **Open documents over files on disk** (0024 §12): the loader takes an **overlay**, the texts of the open documents by path, which take the place of the files on disk (owner review R1: an argument of the loader, which the server passes; the CLI passes none). An open document below `src/` that does not exist on disk (a new file not yet saved) is a module as if it were on disk, if its name is valid (owner review R1). If #388 does not add the overlay, the IDE workspace task of 3c.3 adds it ([Consequences](#consequences)).
- **Per-file setters** (owner D2; decision 0025 §11 left them to this record): **none in 3c.** Each analysis loads the whole project and builds a new database from it; the database's input stays replaced as a whole.

### 3. The worker

- **One worker per project** (owner Q1): each analyzed project has **one worker thread**. For each analysis it builds a **fresh `Database`** from a **`Send` snapshot** of the inputs, publishes the diagnostics, **keeps that database** and answers the project's **semantic requests** (hover, go-to-definition, code actions) **in order**. A request sent during an analysis is answered when the analysis ends, from its database.
- **The snapshot** (owner D1): the database is `!Send`, so the main thread never hands one to a worker. It sends a snapshot of plain data: the project directory, the overlay of the open documents of the project (path, text and version) and the cancellation flag of the analysis ([§4](#4-cancellation)). The worker loads the project from it ([§2](#2-project-loading)) and builds the database on its own thread.
- **The whole input per analysis** (owner D2): every analysis loads, parses, lowers and analyzes the whole project, and runs every block, initialization and hook again (decision 0024 §11: a new input rebuilds everything). Dependency tracking ([decision 0027](0027-dependency-tracking-and-invalidation.md)) applies within the analysis, not across analyses.
- **One source map per analysis** (owner D9): each analysis has its own source map, `project.bs` first, then the modules in module-path order (decision 0025 §11), dropped with the analysis's database. The main thread keeps the single-file source map of each open document for the syntax services ([§6](#6-publishing-diagnostics)); the two are never mixed. A result of the worker is converted with the source map and the texts of its own analysis and names files by path, never by `FileId` (owner D9). Memory thus stays proportional to the open projects, as the per-document maps of architecture §12 do.
- **What the main loop keeps** (owner D4): the document store, the syntax services of open documents (syntax diagnostics, document symbols, formatting) and the projects with their workers. Syntax services are answered on the main loop, as today.
  *Milestone 4* (accepted 2026-12-29, [decision 0031 §8](0031-milestone-4-plan.md#8-operator-sets-without-executing-code)): to parse and format a document, the syntax services read the operator and precedence declarations of the modules it imports (owner Q8 on #475), structurally and without semantic analysis; record 0033 decides the API and the conservative fallback.
- **Results to the main loop** (owner review R5): the worker sends its results (the diagnostics to publish, the answers) through a channel that the main loop of `backseat-lsp` waits on together with the client connection; the channel and the conversion into protocol messages are the implementing task's choice. The worker lives in `backseat-ide` and knows nothing about the protocol (decision 0007 §1, development §2.2).

### 4. Cancellation

- **What cancels** (owner Q2): **any change of a project's inputs** cancels its running analysis **at once** and starts a new one: opening, changing or closing a document of the project, and a watched change below the project directory ([§5](#5-files-on-disk-and-watching)). There is **no debounce** in 3c.
- **The flag** (owner D3): each analysis has a **fresh `CancellationFlag`**, part of its execution policy ([§7](#7-the-execution-policy-of-the-server)). The main loop sets it; nothing resets it. A canceled analysis **publishes nothing** (owner Q6) and is discarded; the worker then starts the next one.
- **`$/cancelRequest`** (owner D3): a request that the client cancels before its answer is sent is answered with the error **`RequestCanceled`** (−32800), as decision 0007's prototype did. The cancel does not stop the analysis, which other requests and the diagnostics need. A request still waiting when its worker stops ([§1](#1-projects-and-documents)) is answered with an empty result (`null`) (owner review R5).
- **Latency** (owner review Q3): the flag is checked by the interpreter before every step and by sema before every block run, evaluation and memo miss (decision 0011 §3). **Loading, lowering, name resolution and type checking are not interruptible in 3c**; the loader checks the flag **between files** and the worker **between loading and analysis**, so a canceled analysis ends at the latest after the parse and lowering of one file, or after the type checking that runs between two evaluations. For the projects of 3c that takes milliseconds; a long analysis is long because of compile-time evaluation, which stops within one step. Checks inside name resolution and type checking are left until a project needs them.
- **Never hanging** (0024 §12, C10): an evaluation that does not end exhausts its budgets (`E0042`–`E0044`) or is canceled; the main loop never waits for a worker, so the server keeps answering syntax requests during any analysis.

### 5. Files on disk and watching

- **Unopened files** (owner Q5): every analysis **walks `src/` again** and **reads unopened files from disk**; open documents come from the overlay ([§2](#2-project-loading)). Nothing is cached between analyses.
- **Watching** (owner Q5): the server **registers `workspace/didChangeWatchedFiles` dynamically** for the glob `**/*.bs` (a `client/registerCapability` request after `initialized`), if the client supports dynamic registration of it. A watched change (created, changed, deleted) of a file below the directory of an analyzed project starts a new analysis of that project; a change of a file that is open is ignored, since the document's text is its input (owner review).
  - *Note (2026-12-27, [owner answers on #409](https://github.com/mgerhold/backseat/issues/409#issuecomment-8121164423), 2):* the server registers a **second watcher, `**/src/**`**, in the same registration, so that the creation, deletion or renaming of a directory below `src/` (which the client reports without the files in it) also starts a new analysis: any watched event below the `src/` of an analyzed project does.
- **Without watching** (owner review): a client without dynamic registration gets no file events; the projects are then analyzed again only when one of their documents changes.

### 6. Publishing diagnostics

- **At once** (owner Q6, D4): when a document is opened or changed, the main loop publishes its **syntax diagnostics** at once, as today. Since publishing replaces a file's list, the edited document shows only syntax diagnostics until the analysis completes.
- **On completion** (owner Q6): when an analysis completes, the server publishes the **full set for every file of the project**, syntax and semantic diagnostics together, including an empty list for each file that had diagnostics before and has none now. **Semantic diagnostics of other files stay until replaced.** A canceled analysis publishes nothing.
- **Versions** (owner review R5): a list for an open document carries the version that the analysis read; a list for an unopened file carries none.
- **Placement** (owner Q7): a diagnostic is published **once**, in the file of its **primary label**; each **secondary label** becomes `relatedInformation` **in its own file** (amends the same-document conversion of `convert.rs:67–78`). Diagnostics **without a location** (`E0064`, `E0062`, load errors such as `E0027` for a module) are published on **`project.bs` at 1:1**. In single-file mode, load errors are published on the document.
- **Injected code** (0024 §17): a diagnostic in injected code is placed by its spans, which point into the token-sequence literal (decision 0016 §4); so it lands in the file of the literal, with the injection labels as related information. Nothing is published at a position without source text.
- **The order** within a file is that of decision 0025 §12 (by position, location-less first).
- *Note (2026-12-27, [owner answers on #409](https://github.com/mgerhold/backseat/issues/409#issuecomment-8121164423), 3):* **file names in messages** (`E0027`, a file that cannot be read; `E0064`, a file name that is not a valid module name) are relative to the project directory (`src/b.bs`, `project.bs`), as in the CLI when it runs in the project directory. A single file uses its file name; an `untitled:` document uses its URI.

### 7. The execution policy of the server

- **Budgets** (owner Q9): the **same defaults as the CLI**: 10 000 000 steps and a call depth of 1024 per evaluation, at most 64 levels of nested evaluations (decision 0011). There are **no settings** for them.
- **No grants, empty environment** (owner D5; 0024 §12): the policy's grant set is **empty**, and the database keeps sema's **empty environment**, in which every variable is unset; the server never installs `ProcessEnvironment` of the driver. No message, setting or file grants a capability in 3c.
- **C10, restated:** a compile-time `read_env` in the server is reported as **`E0045` even when the variable is set in the server's process environment, and nothing can grant it.** The policy is not consulted for "what the CLI grants": the CLI grants nothing either (decision 0015 §9).
- **`E0045` in the server** (owner Q10): the note is **"the language server grants no capabilities"**, and there is **no help**. The CLI's note and help are unchanged. Sema chooses the note from an input of the database, set by its caller (owner review R8: a value that says whether it runs in the language server, the driver's setting by default), not by the IDE rewriting diagnostics. `E0045` in an initialization keeps its own note, "initializations are granted nothing" (decision 0026 §16).
- **A blocked evaluation** (0024 §12): is reported by `E0042`–`E0044`, as in the CLI, and published like any diagnostic.
- **No progress** (owner Q8): the server reports **no work-done progress** in 3c.

### 8. Hover

- **Targets** (owner Q11, D12): hover answers on
  - the **name of a declaration**: a function, an extern function, a class, a field, a static function, a parameter;
  - a **name that resolves to one**, in a body, a type position, a path or an import; for a path, each segment answers for what it names;
  - a **module segment** of a path or an import: the module and its file (owner review R9);
  - a **built-in name** (`I32`, `Type`, `inject`, `read_env`, `on_class_complete`, …): its kind and signature, "built in" (owner review R9).

  Elsewhere (keywords, literals, punctuation, unresolved names) there is no hover (`null`).
- **Nothing inside literals** (owner D11): positions inside a token-sequence literal (between `` `{ `` and `` }` ``) give no hover and no definition, also where the tokens became an injected declaration: one literal can be injected several times, into different places.
  *Amended 2026-12-29 (by [decision 0035 §9](0035-hygiene-bound-names.md#9-hover-and-go-to-definition), accepted 2026-12-29):* except a **marked name** `#name`: hover and go-to-definition answer on it as for the same name outside the literal, since it refers to one declaration wherever the literal is inserted.
- **Content** (owner Q11): the **kind**, the **signature**, the **module** and the **provenance**. On a **class**, hover also lists its **members, injected ones included, each with its origin**. Everything is answered from the **constructed program** (the analysis of the finished program, [decision 0027 §10](0027-dependency-tracking-and-invalidation.md#10-the-final-analysis)), so a class shows its complete state.
- **Format** (owner Q12): **Markdown**: a fenced code block (language `backseat`) with the signature, then **one provenance line** that uses the **unit names of the dumps** (decision 0025 §10, decision 0026 §9) and **clickable file links**:
  - written: ``in module `shapes` `` with a link to the declaration (in single-file mode, no module: the link alone, owner review R9);
  - injected by a block: ``injected by `shapes::comptime@5:1` `` with a link to the `inject` call;
  - injected by a hook: ``injected by `shapes::Point::hook@7:5` (`derive::add_fields`) `` with a link to the `inject` call.

  A link names the file and position as `src/derive.bs:6:5` and targets the file's URI with the fragment `#L6,5` (owner review R9). The signature is the declaration as written, without its body: `export function count() ~> I32`, `x: I32`, `unsafe extern function putchar(c: I32) ~> I32`, `class Point`; types that compile-time evaluation produced are printed by their names (decision 0020 §11, 0025 §10). The kind follows in words on the provenance line where the signature does not show it: ``field of `shapes::Point` ``, ``static function of `shapes::Point` ``, ``parameter of `derive::add_tag` `` (owner review R9; initial wording).
- **The member list** (owner Q11): one line per member in member order, its signature and its origin (``written``, ``injected by `…` ``), as a Markdown list (owner review R9) after the provenance line.
- *Amended 2026-12-27 (by [decision 0029 §13](0029-parameter-dependent-paths.md#13-headers-and-the-ide), #359, accepted 2026-12-27):* the type of a compile-time binding whose value is known per call (`comptime let k = T::size();`) is shown as `known per call`. The name after `::` of a dependent path (`T::Make`) has no hover: the function is known only per call.

### 9. Go-to-definition

- **One location** (owner Q13): go-to-definition answers **one location** or none.
- **Written declarations** (owner D10): the **name token** of the declaration, in its file. An imported name leads to the declaration in the exporting module, not to the import. A module segment leads to the module's file at 1:1; a module without a file (a directory only, decision 0025 §3) has no location (owner review R10). A parameter leads to its name; a compile-time binding to its name in its `comptime let` (owner review R10). A built-in name has no location.
- **Injected declarations** (owner Q13): an injected declaration has no text of its own; its location is
  1. its **name tokens in the literal**, when the name was written in the token sequence (`fields` in `` `{ function fields() ~> I32 { … } }` ``);
  2. the **splice**, when the name was spliced (`$(name)`);
  3. the **`inject` call**, when there is no source text at all.

  The rule holds for members injected by blocks and by hooks (decision 0026 §15); the literal may be in another module than the class, as `derive.bs` is for `Point`.
- **Where it answers** (owner D10, D11): on the same names as hover ([§8](#8-hover)), except inside literals (*amended 2026-12-29 by [decision 0035 §9](0035-hygiene-bound-names.md#9-hover-and-go-to-definition), accepted 2026-12-29:* marked names `#name` inside literals answer).
- *Amended 2026-12-27 (by [decision 0029 §13](0029-parameter-dependent-paths.md#13-headers-and-the-ide), #359, accepted 2026-12-27):* the name after `::` of a dependent path has no definition.

### 10. Quick fixes that add imports

- **In 3c.3** (owner Q14; decision 0025 R9.7 left them to this record): an `E0005` or `E0006` whose name another module exports (the "import it" help or the note of decision 0025 §7) carries a **structured suggested edit** for **each exporting module**: inserting `import <module>::<Name>;` in the file.
- **Where the import goes** (owner Q14): in **sorted position** by the order of decision 0025 §18, before the first import whose path sorts after it, otherwise after the last import. Without imports it goes before the first declaration or `init`, after a file header comment (decision 0025 §18), followed by one blank line (owner review R6). The edit does not reorder or format anything else.
- **The model** (owner review R6; architecture §12): `backseat-diagnostics` gains **suggestions**: a diagnostic may carry suggestions, each a message and one or more edits, each edit a span (empty for an insertion) and its new text, in the files of the diagnostic's source map. Sema creates them where it creates the help; the terminal renderer keeps showing only the help and notes, so the CLI's output does not change.
- **In the server** (owner Q14): the server answers `textDocument/codeAction` with one action of kind **`quickfix`** per suggestion of the diagnostics at the requested range, titled with the suggestion's message, ``import `Point` from `shapes` `` (initial wording); **none is preferred**, also when only one module exports the name. The edit is a workspace edit with the document's version, so the client rejects it if the document has changed since the analysis (owner review).
- **Single-file mode** (decision 0025 R9.7): no help, so no quick fix.
  - *Note (2026-12-27, [owner answers on #411](https://github.com/mgerhold/backseat/issues/411#issuecomment-8121680679)):* (1) the **file header** is the formatter's: the comments up to the last blank line before the first declaration. A comment that directly touches the first declaration is not a header, so the import is inserted above it (at 1:1 if it starts the file), followed by one blank line, and the comment stays with its declaration. (2) **One code action per distinct (title, edit)** at the requested range, not one per diagnostic; its `diagnostics` list the diagnostics that it fixes. (3) **Defaults:** diagnostics are matched by the worker's own diagnostics whose primary span intersects the range, not by `context.diagnostics`; if `context.only` excludes `quickfix`, the answer is empty; the capability is `codeActionKinds: ["quickfix"]` without `resolveProvider`; suggestions are tested in sema's tests, and the fixture format is not extended.
  - *Note (2026-12-28, [owner answer on #411](https://github.com/mgerhold/backseat/issues/411#issuecomment-8155331501)):* names in code **injected from a literal of the same module** (the module that receives the code) get the import quick fix, as their `E0005`/`E0006` gets the import help; names in code injected from a literal of **another module** get none ([decision 0026 §11](0026-initialization-hooks-and-edit-ownership.md#11-names-in-hook-injected-code)), and keep that section's note and help.

### 11. Sema queries for the IDE

Owner D18: `backseat-sema` gains public queries for the IDE services, answered from the constructed program; the names and signatures are the implementing task's choice:

- **from a position to a node:** the name, path segment or declaration at a byte offset of a file;
- **definitions:** what a name, a path segment or a member path resolves to, including members of classes and module segments;
- **modules:** the module of a declaration, the file of a module, the modules that export a name (for [§10](#10-quick-fixes-that-add-imports));
- **origins:** the provenance of an injected declaration (decision 0026 §10): its origin (block or hook run with its unit name), the span of the `inject` call, the name's tokens in the literal and the splice, if any;
- **signatures** of declarations and members, printed as in [§8](#8-hover).

They return `Result<_, Canceled>` like the other queries.

### 12. The protocol

- **Capabilities** (owner D14): the server announces, besides those of decisions 0007 and 0018, **`hoverProvider`**, **`definitionProvider`** and **`codeActionProvider`** with the kind `quickfix`. File watching is registered dynamically ([§5](#5-files-on-disk-and-watching)), so the server now **sends a request** (`client/registerCapability`) and accepts its response (amends `server.rs:82–83`).
- **The project of a document** (owner Q15b, review R7): a custom request **`backseat/project`** with the parameter `{ "textDocument": { "uri": … } }` answers `{ "directory": "<file URI of the project directory>", "name": "<project name>", "executable": "<file URI of build/<name>>" }` for a document of a project, by the rule of [§1](#1-projects-and-documents), and `null` for a document in no project. Without a valid `project` declaration, `name` and `executable` are `null` (owner review). It is answered on the main loop.
- **Logging** (owner D19): problems that are not diagnostics of the program, such as an internal error of an analysis (`E0034`) or a project that cannot be loaded, are reported to the client with **`window/logMessage`**, as rejected notifications are today. Nothing is written to stdout except protocol messages, and nothing to stderr (decision 0007 §4).
  - *Note (2026-12-27, [owner answers on #409](https://github.com/mgerhold/backseat/issues/409#issuecomment-8121164423), 4):* a **panicking analysis** is caught per analysis (`catch_unwind`) and logged as an internal compiler error `E0034`. It publishes nothing, requests waiting on it are answered with `null`, and the next change starts a new analysis. The panic message is not written to stderr.
- **Synchronization** stays full (decision 0007 §3).

### 13. The dependency boundary

Owner D15:

- **`backseat-ide` depends on `backseat-sema`**, and through it on `backseat-interpreter`. `backseat-lsp` depends on `backseat-ide` as before, and both depend on `backseat-project` ([§2](#2-project-loading)) where they load projects.
- **The rule** of development §2.2 for the IDE and LSP crates becomes **"no LLVM, and no direct dependency on `backseat-interpreter`"**; their dependency tests check that `inkwell` and `llvm-sys` are absent from the whole tree and `backseat-interpreter` from the direct dependencies. Compile-time results come from sema's queries, as for every other crate (decision 0010 §1). `backseat-fmt` keeps its rule: no interpreter at all.
- **Decision 0015 §9**'s statement "the language server does not depend on sema" is **superseded**. What it protected stays true: the server grants nothing ([§7](#7-the-execution-policy-of-the-server)), and the interpreter still reaches the host only through sema's `Host` (decision 0015 §7).

### 14. `backseat run`

A new CLI command (owner Q15, Q15c; amends development §5, where `run` is listed as intended):

- **Form:** `backseat run [<path>] [-o|--output <path>] [--target <triple>] [-- <arguments>…]`. `<path>` is selected like for `build` (decision 0025 §2): a `.bs` file, a project directory or `project.bs`, or, without it, the current directory. The options are those of `build` (owner review R11).
- **Building** (owner Q15c): `run` **builds exactly like `build`**, with the **same output paths**: `<project directory>/build/<name>` for a project, next to the source for a single file, or the path of `-o`.
- **Running** (owner Q15c): the **arguments after `--`** are passed to the program. The program inherits the working directory, the environment and the standard streams of `backseat run`, and `run` **exits with the program's status**. A program ended by a signal makes `run` exit with 128 plus the signal's number, as shells report it (owner review R11).
- **A failed build runs nothing** (owner Q15c): with errors, `run` reports them like `build`, with the summary, and exits with status 1.
- **Output** (owner review): on success `run` prints nothing of its own; everything after the build is the program's output.
- **A program that cannot be started** (owner review Q2): the executable exists but cannot be started (for example on a file system mounted `noexec`). It is the new code **`E0075`** ([§19](#19-diagnostics)), and `run` exits with status 1. The fix (where the output goes, its permissions) differs from a missing linker (`E0032`), and development §6.1 gives one code per kind of fix.
- **Where:** `backseat-cli` starts the program; the build is the driver's, unchanged.

### 15. The VS Code extension

- **Build and Run** (owner Q15, Q15b; amends [decision 0018 §6](0018-editor-integration.md#6-build-and-run)): the command asks the server for the document's project (`backseat/project`, [§12](#12-the-protocol)) and sends to the terminal "Backseat"
  - for a project: `<backseat.server.path> run <project directory>`, with the terminal in the project directory (owner review Q4), so the program's working directory does not depend on which module was active;
  - for a document in no project (`null`): `<backseat.server.path> run <file name>`, with the terminal in the file's folder, as today; a document inside a project directory but outside `src/` is run this way too, on its own.

  Paths are quoted for the shell as today. `build … && ./<stem>` is no longer sent.
- **Saving** (owner review Q1): before running a project, the command saves every modified Backseat document below the project directory, since `backseat run` reads the files from disk; for a single file, the active file, as today.
- **Without a server** (owner review R11): if the server is not running or does not answer the request, the command shows an error message with the action "Restart Language Server", and runs nothing; guessing the project in the extension would duplicate the rule of [§1](#1-projects-and-documents).
  - *Note (2026-12-27, owner answers on #413, [round 1](https://github.com/mgerhold/backseat/issues/413#issuecomment-8121681307) and [round 2](https://github.com/mgerhold/backseat/issues/413#issuecomment-8121748031)):* "does not answer" means **no answer within 5 seconds**. A server that answers the request with `MethodNotFound` belongs to a `backseat` without `backseat run`; the command then shows ``This `backseat` (<path>) is too old for Build and Run; it needs `backseat run` `` with the action **"Open Settings"** instead, since a restart cannot help, and runs nothing. "Restart Language Server" only restarts the server and does not run the command again. `untitled:` and other non-`file:` documents and a failed save keep the messages of decision 0018 §6; the extension does not use `executable`, and a `null` `name` or `executable` still runs `backseat run <directory>`, whose diagnostics report the problem. The extension's version is raised with this change, and its tag is pushed only after the validation of Milestone 3c.
- **No new settings** (owner D16): `backseat.server.path` stays the only setting; the extension gains no other feature. Hover, go-to-definition and quick fixes come through the language client without code in the extension.

### 16. Testing

Owner Q16:

- **Cancellation** is tested deterministically with a **test-only pause point** in the worker of `backseat-ide`: a test stops the worker at a chosen point of an analysis (after loading, before a block run, inside an evaluation), sends an edit, and checks that the analysis is canceled, nothing is published for it and the next analysis publishes the new version's diagnostics. Like sema's `CancelPoint` (`evaluation.rs:761–775`), it exists only in tests.
- **Services** are tested in `backseat-ide` on **in-memory projects** (through the overlay, [§2](#2-project-loading)) with **cursor markers** in the source texts, and snapshots of the answers (`insta`).
- **The protocol** is tested in `backseat-lsp` over an **in-memory connection** (`Connection::memory()`, decision 0007), including hover, definitions, code actions, `backseat/project`, the dynamic registration, publishing across files and `RequestCanceled`.
- **The extension**: Node unit tests for the command lines of Build and Run, as for today's `buildAndRun.ts`.
- **No end-to-end tests in CI** (decision 0018 §8); the validation task of 3c.3 checks the editor by hand and records the evidence.
- **The C10 criteria** are tests: a long evaluation canceled by an edit; `E0045` with the variable set in the test process's environment and its note; hover and go-to-definition on the reference program, also on `Point::fields` and `tag`; diagnostics published for every file of a project.

### 17. Out of scope

Owner D13 (with 0024 §12, §19): completion, semantic tokens, find references, rename, document highlights, workspace symbols, signature help, inlay hints, code lenses, other code actions than the import quick fixes, incremental synchronization, work-done progress, settings for budgets or grants, debouncing, reuse of analysis across edits, and grants of any kind.

### 18. Outlook: granting capabilities to the language server

**Not decided** (owner Q10, a question for later). The owner asked how capabilities could be granted to the language server in the future. This record notes an outlook for the record that introduces **capability values** (Milestones 4 and 5, decision 0024 §19):

- grants **declared in `project.bs`**, which decision 0025 §1 lets grow into compile-time configuration, read by the CLI and the language server alike;
- **honored by the server only in a trusted workspace** (VS Code's Workspace Trust), so that opening a folder never runs code with grants that its author chose;
- a CLI flag such as `--allow-env` as a CLI-only addition;
- editor settings only as a weaker alternative, since the CLI would not see them.

### 19. Diagnostics

**No new codes in the language server**; one new code of the CLI, **`E0075`**, fixed by this record (owner review Q2; after `E0074` of decision 0026). Message texts are initial wordings. Changes:

| Code | Stage | Change | Message | Note, help | Example |
| --- | --- | --- | --- | --- | --- |
| `E0045` | semantic, evaluation | in the language server (owner Q10) | as today | note: ``the language server grants no capabilities``; no help | `read_env` in a block, with `PORT` set in the server's environment |
| `E0005`, `E0006` | semantic, name resolution | a structured suggestion per exporting module (owner Q14) | as today | as today (decision 0025 §7) | `Point` in `census.bs` without the import |
| `E0075` | CLI (no location), `run` | the built program cannot be started (new; owner review Q2) | ``could not start `shapes_demo/build/shapes_demo` `` with the system's reason | — | `run` on a file system mounted `noexec` |

The exit status of `run` is the program's when it ran, otherwise that of `build` (development §5); a program's status 1 or 2 is therefore not distinguishable from the CLI's own, as with other `run` commands.

### 20. Amendments

Each amended document gets a dated note (2026-12-27, by this record, *accepted* 2026-12-27) that names this record and links its section. The texts below are the substance of the notes (owner D17).

- **[Decision 0007](0007-lsp-library.md)** §1: the snapshot and cancellation API is decided: one worker per project with a fresh database from a `Send` snapshot, a fresh flag per analysis, `RequestCanceled` for `$/cancelRequest`; the server sends `client/registerCapability` ([§3](#3-the-worker), [§4](#4-cancellation), [§12](#12-the-protocol)). §3: synchronization stays full; open documents override the files on disk of their project, and `**/*.bs` is watched ([§2](#2-project-loading), [§5](#5-files-on-disk-and-watching)).
- **[Decision 0015](0015-capability-gate.md)** §9: "the language server does not depend on sema" is superseded; the server grants nothing and uses an empty environment ([§7](#7-the-execution-policy-of-the-server), [§13](#13-the-dependency-boundary)). §10: in the language server, the note of `E0045` is "the language server grants no capabilities", without help ([§7](#7-the-execution-policy-of-the-server)).
- **[Decision 0018](0018-editor-integration.md)** §6: Build and Run asks the server for the project and calls `backseat run`; §2: no new settings or commands; §8: Node unit tests for the new command lines ([§15](#15-the-vs-code-extension), [§16](#16-testing)).
- **[Decision 0024](0024-milestone-3c-plan.md)** §1: the 3c.3 criterion on `E0045` is tested as "even when the variable is set in the server's process environment, and nothing can grant it"; 3c.3 also delivers the import quick fixes and `backseat run`. §12: the targets and presentation of hover and go-to-definition are decided ([§7](#7-the-execution-policy-of-the-server)–[§10](#10-quick-fixes-that-add-imports), [§14](#14-backseat-run)).
- **[Decision 0025](0025-modules-imports-and-the-scheduler.md)** §11: project loading lives in `backseat-project`, not in the driver; no per-file setters in 3c. §19: the project of a document in the language server. §7 (R9.7): the import quick fixes ([§1](#1-projects-and-documents), [§2](#2-project-loading), [§10](#10-quick-fixes-that-add-imports)).
- **[Decision 0026](0026-initialization-hooks-and-edit-ownership.md)** §15: hover and go-to-definition on hook-injected members ([§8](#8-hover), [§9](#9-go-to-definition)).
- **[Architecture](../architecture/architecture.md)** §12: the semantic language server as decided here; diagnostics may carry structured suggested edits; the outlook on grants ([§10](#10-quick-fixes-that-add-imports), [§18](#18-outlook-granting-capabilities-to-the-language-server)).
- **[Development guide](../architecture/development.md)** §2.2: the IDE and LSP crates build without LLVM and without a direct dependency on the interpreter ([§13](#13-the-dependency-boundary)). §5: `backseat run` ([§14](#14-backseat-run)). §5.2: the server runs semantic analysis with the CLI's budgets, without grants.
- **[Roadmap](../architecture/roadmap.md)** §5.3.3: the deliverables add the import quick fixes, `backseat run` and the extension's Build and Run for projects; the criterion on `E0045` as restated.
- **Development §6.1** lists `E0075` and the changed `E0045` when the implementing tasks add them.

## Examples

The reference program of decisions 0024–0026 in `/home/u/shapes_demo` (project `shapes_demo`, modules `census`, `derive`, `main`, `shapes`), opened in VS Code. Positions are line:column.

### Opening a module

The user opens `src/main.bs`. The server finds `/home/u/shapes_demo` (it has `project.bs`, and `src/` contains the file), publishes the syntax diagnostics of `main.bs` at once and starts the project's worker. The worker walks `src/`, reads `census.bs`, `derive.bs` and `shapes.bs` from disk and `main.bs` from the overlay, constructs the program (initializations, the hook runs for `Point`) and publishes an empty list for every file: the program has no errors. Opening `src/shapes.bs` as well is a change of the project's input: the analysis runs again, with the same result.

### An edit cancels a long analysis

```text
// src/census.bs
import shapes::Point;

function spin(n: I32) ~> I32 {
    spin(n)
}

export function count() ~> I32 {
    Point::fields()
}

comptime {
    spin(0);
}
```

The analysis evaluates the block, which recurses until the call depth limit; suppose the user types in `main.bs` while it runs. The main loop publishes `main.bs`'s syntax diagnostics, sets the analysis's flag and sends a new snapshot; the interpreter stops before its next step, the canceled analysis publishes nothing, and the next one reports `E0043` at the block in `census.bs` and the diagnostics of the new `main.bs`. Meanwhile document symbols and formatting are answered at once, and a hover request waits for the new analysis.

### A denied read

```text
// src/main.bs
function port() ~> I32 {
    read_env(`{ PORT }`)
}

comptime {
    port();
}

function main() ~> I32 {
    0
}
```

With `PORT=8080` in the environment of the editor and the server, the server publishes on `main.bs`: `E0045` at 2:5, ``reading the environment variable `PORT` at compile time is not permitted``, with "evaluated at compile time here" on `comptime` and "in `port`, called here" on `port()` as related information, and the note ``the language server grants no capabilities``, without help. `backseat check shapes_demo` reports the same code with the CLI's note and help.

### Hover on a hook-injected member

Hovering over `fields` in `Point::fields()` (`src/main.bs:4:12`) shows:

````markdown
```backseat
function fields() ~> I32
```
static function of `shapes::Point`, injected by `shapes::Point::hook@7:5` (`derive::add_fields`) at [src/derive.bs:6:5](file:///home/u/shapes_demo/src/derive.bs#L6,5)
````

Hovering over `Point` in `import shapes::Point;` shows:

````markdown
```backseat
export class Point
```
in module `shapes`, [src/shapes.bs:10:14](file:///home/u/shapes_demo/src/shapes.bs#L10,14)

- `x: I32`, written
- `y: I32`, written
- `tag: I32`, injected by `shapes::Point::hook@6:5` (`derive::add_tag`)
- `function fields() ~> I32`, injected by `shapes::Point::hook@7:5` (`derive::add_fields`)
````

### Go-to-definition

- `Point` in `main.bs` leads to `Point` in `src/shapes.bs:10:14` (through the import, not to it).
- `fields` in `Point::fields()` leads to the name `fields` in the literal of `add_fields`, `src/derive.bs:6:24`.
- `shapes` in `import shapes::Point;` leads to `src/shapes.bs` at 1:1.
- `inject` leads nowhere: it is built in.

### An import quick fix

```text
// src/census.bs
export function count() ~> I32 {
    Point::fields()
}
```

`E0006` at 2:5, ``unknown type `Point` `` (decision 0025 §7: help ``import it: `import shapes::Point;` ``), carries one suggestion: insert `import shapes::Point;` and a blank line at 1:1. The server offers the quick fix ``import `Point` from `shapes` ``, not preferred. With a second module `geometry::shapes` that exports `Point`, the note lists both, and the server offers two quick fixes, one per module.

### Diagnostics across files

`main.bs` with `import census::helper;`, and a `census.bs` that starts with `function helper() ~> I32 { 1 }`, without `export`: `E0067` is published on `main.bs` at 1:16, with "declared here without `export`" as related information at `src/census.bs:1:10`; nothing is published for it on `census.bs`. A file `src/My-Shapes.bs` gives `E0064` without location, published on `project.bs` at 1:1.

### Build and Run

With `src/shapes.bs` active, Build and Run saves the modified Backseat documents of the project, asks `backseat/project`, receives the directory `file:///home/u/shapes_demo`, the name `shapes_demo` and the executable `file:///home/u/shapes_demo/build/shapes_demo`, and sends `backseat run /home/u/shapes_demo` to the terminal in `/home/u/shapes_demo`. The program is built to `build/shapes_demo` and exits with status 3, which `run` returns. With `examples/hi.bs` active (no project), it sends `backseat run hi.bs` in `examples/`, which prints `Hi`.

### A file outside the project

`/home/u/shapes_demo/tests/scratch.bs` is not in `src/`, and no directory above has a `project.bs` whose `src/` contains it. Since `/home/u/shapes_demo` has a `project.bs`, the document gets syntax diagnostics only, and no worker (owner review R3). `/home/u/notes/scratch.bs`, outside every project directory, is a single file with its own worker; an `import` in it is `E0065`.

## Alternatives

The owner chose among options on #395; the alternatives below are the ones not chosen.

- **Loading in the driver with code generation behind a feature, or a copy of it in the IDE** (owner Q17): a feature makes the driver's build depend on who uses it and keeps LLVM one flag away from the server; a copy would let the CLI and the server disagree on what a project is.
- **A shareable (`Send`) database, or one worker for all projects** (owner Q1): making the database `Send` changes every `Rc` and `RefCell` of sema for a thread model that 3c does not need; one worker would let one project's long analysis delay every other.
- **A fixed debounce or a setting** (owner Q2): delays every result to save work that cancellation already saves; a setting is a knob nobody needs yet.
- **The nearest `project.bs`, or workspace roots only** (owner Q3): the nearest `project.bs` would put `P/tests/a.bs` into a project whose modules it is not; workspace roots would make the result depend on how the editor was opened.
- **Analyzing every project in the workspace at once, or keeping projects until exit** (owner Q4): the first analyzes code nobody looks at; the second keeps stale diagnostics and threads.
- **A client-side watcher, or no watching** (owner Q5): the client's watcher needs configuration in the extension, which every other editor would have to repeat; without watching, a branch switch would leave stale results.
- **Publishing only on completion, or clearing semantic diagnostics on every edit** (owner Q6): the first delays syntax errors behind long analyses; the second makes the problems list flicker with every keystroke.
- **Duplicating a diagnostic into every file it mentions, or `window/showMessage` for location-less ones** (owner Q7): duplicates count one problem several times; a message box interrupts and disappears.
- **Work-done progress, or progress plus logging** (owner Q8): no analysis of 3c takes long enough to need it; it can be added without changing anything else.
- **Smaller budgets, or settings** (owner Q9): different budgets would make the server report `E0042` where the CLI does not, or the reverse.
- **The CLI's `E0045` text unchanged, or both texts** (owner Q10): the CLI's help names an API the editor user cannot reach.
- **No member list, or also the outcomes of blocks and hooks** (owner Q11): without the list, injected members are invisible where the class is used; outcomes are the dumps' job.
- **Plain text, or Markdown without links** (owner Q12): the provenance is most useful as a jump to the code that injected.
- **Several locations, or always the `inject` call** (owner Q13): several locations make the editor show a picker for every jump; the call is further from the text the user wants to see.
- **Quick fixes computed in the IDE, or later** (owner Q14): the IDE would repeat sema's lookup of exporting modules; later would leave the help without its natural action.
- **A custom request with the build command in the extension, or the project rule in TypeScript** (owner Q15, Q15b; the research recommended the first): `backseat run` makes "build and run a project" one command that works without an editor; the rule in TypeScript would duplicate §1.
- **A slow test program, or a public cancellation hook** (owner Q16): timing-based tests are flaky; a public hook would be API for tests only.

## Consequences

- **Documents changed with this record:** this record, the book's summary and the dated notes of [§20](#20-amendments) in decisions 0007, 0015, 0018, 0024, 0025 and 0026, architecture §12, development §2.2, §5 and §5.2, and roadmap §5.3.3.
- **The loading crate:** `backseat-project` is created in 3c.1 by [#388](https://github.com/mgerhold/backseat/issues/388) (owner Q17), whose requirements already name the server as a user. If #388 does not add the overlay of open documents ([§2](#2-project-loading)) and the check of the flag between files ([§4](#4-cancellation)), the IDE workspace task below adds them.
- **The implementation tasks of 3c.3 for this record** (created with the story of 3c.3, after 3c.2 is validated and records 0027 and 0028 are accepted; each adds its tests and documentation, and every bug fix a regression test):
  1. **IDE workspace:** the project of a document, single files, project lifetimes, the overlay, the worker per project with its snapshot, cancellation and the pause point, file watching, publishing across files with related information in other files, the server's policy and `E0045`'s note, `backseat/project`, logging; the dependency boundary and the dependency tests of `backseat-ide` and `backseat-lsp`.
  2. **Hover and go-to-definition:** the sema queries of [§11](#11-sema-queries-for-the-ide), hover with the member list and links, definitions into literals, splices and calls; in `backseat-ide` and `backseat-lsp`. Depends on 1.
  3. **Import quick fixes:** suggestions in `backseat-diagnostics`, their creation for `E0005` and `E0006` in sema, code actions in the server. Depends on 1.
  4. **`backseat run`:** the command in `backseat-cli`, its tests (arguments, status, a failed build, a signal), `E0075`, development §5 and the README. Independent of 1–3.
  5. **VS Code extension:** Build and Run through `backseat/project` and `backseat run`, saving, the error without a server, Node unit tests, the extension's README. Depends on 1 and 4.
  6. **Validation of 3c.3** (C10) together with record 0027's task, and the milestone's evidence on its epic.
- **Behavior that changes:** Build and Run sends `backseat run …` instead of `backseat build … && ./…`; the server publishes diagnostics for unopened files of open projects; `E0045` reads differently in the editor than in the terminal.
- **Left to later records:** capability values and grants in the server ([§18](#18-outlook-granting-capabilities-to-the-language-server)), completion, semantic tokens and the other services of [§17](#17-out-of-scope), incremental analysis across edits.

