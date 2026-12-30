# 0026 — Initialization, hooks and edit ownership (Milestone 3c.2)

## Status

*Accepted* (approved by the project owner as a whole on 2026-12-27, [#377](https://github.com/mgerhold/backseat/issues/377); drafted 2026-12-27 for #377). This is the second topic record of [decision 0024](0024-milestone-3c-plan.md) ([§17](0024-milestone-3c-plan.md#17-topic-records), item 2); its rules are what sub-slice 3c.2 implements. It builds on [decision 0025](0025-modules-imports-and-the-scheduler.md) (modules, imports and the scheduler). Decisions 0024 and 0025 and the owner's answers on [#364](https://github.com/mgerhold/backseat/issues/364) and [#371](https://github.com/mgerhold/backseat/issues/371) are binding and are not decided again here. The project owner answered the questions of this record before drafting, in four rounds on #377 (2026-12-25): the issue body holds round 1 (A1, A2, B1, B2), and the comments "Owner decisions, round 2" to "round 4" hold B3, B4, C1, G1 (round 2), D1, D2, E1, E2 (round 3), H1, F1 and a block of defaults (round 4). The column "Source" in the overview records where each rule comes from: "owner (A1)" is answer A1 on #377; "owner (defaults)" is the block of defaults that the owner confirmed in round 4, which the owner confirmed as a block and accepted with this record; "0024 §n" and "0025 §n" are rules of those records, restated so that this record is complete. In a fifth round ([comment of 2026-12-27, round 5](https://github.com/mgerhold/backseat/issues/377#issuecomment-8115351402)) the owner reviewed the draft (PR [#381](https://github.com/mgerhold/backseat/pull/381)): the two questions it left open were answered as recommended, cited as "owner (R5.Q1)" and "owner (R5.Q2)", and every rule that the draft proposed was accepted, cited as "owner (R5.Rn)", item n of that comment; "owner (R5)" marks a detail that no item names, accepted with the rest. Only the code numbers, the message wordings and the dump spellings remain provisional. All spellings are provisional unless a rule says otherwise (#364).

This record amends [decision 0024](0024-milestone-3c-plan.md) (§8, §9, §10, §14, Grammar), [decision 0025](0025-modules-imports-and-the-scheduler.md) (§1, §10, §14, §17, §18), [decision 0005](0005-milestone-1-grammar.md) (§4: keywords), [decision 0008](0008-formatting-rules.md) (`init`), [decision 0010](0010-interpreter-and-host-interface.md) (§5: hook units), [decision 0011](0011-execution-policy.md) (§1: budgets and nesting of hook runs), [decision 0014](0014-transactions-and-compile-time-blocks.md) (§1, §3, §4, §8: provenance, the walk, hook runs, the host), [decision 0015](0015-capability-gate.md) (§10: `E0045` in an initialization), [decision 0016](0016-token-sequences-and-inject.md) (§3, §4, §7, §8, §9: `inject` in hooks and initializations, kept diagnostics, resolution), [decision 0021](0021-reflection.md) (§9, §10, §11, §14: the event in the walk, completeness, injection by hooks, `E0059`), [decision 0022](0022-factories-and-identity.md) (§7, §9: hook runs in the creation log), the [language design record](../language/language-design-decisions.md) (§16) and the [roadmap](../architecture/roadmap.md) (§5.3.2); see [§17](#17-amendments). Each amended document gets a dated note (2026-12-27, *accepted* 2026-12-27) that links this record.

Amended 2026-12-27 (by [decision 0027](0027-dependency-tracking-and-invalidation.md), [#382](https://github.com/mgerhold/backseat/issues/382), *accepted* 2026-12-27): the code a hook run requested, whose diagnostics are kept ([§9](#9-names-and-reports-of-hook-runs)), is the set of derived results that the run read, from its own dependency record; hook injections are member edits that change only the member slot and the member list of `T` ([decision 0027 §4](0027-dependency-tracking-and-invalidation.md#4-events), [§9](0027-dependency-tracking-and-invalidation.md#9-kept-diagnostics)). The other rules of this record stay valid.

Amended 2026-12-27 (by [decision 0028](0028-ide-semantic-services.md), [#395](https://github.com/mgerhold/backseat/issues/395), *accepted* 2026-12-27): hover and go-to-definition on hook-injected members ([§15](#15-formatting-and-editor)) are decided: hover names the hook run by its unit name (``injected by `shapes::Point::hook@7:5` (`derive::add_fields`) ``) with a link to the `inject` call, and a class lists its members with their origins; go-to-definition leads to the member's name tokens in the literal, the splice or the `inject` call ([decision 0028 §8](0028-ide-semantic-services.md#8-hover), [§9](0028-ide-semantic-services.md#9-go-to-definition)).

Amended 2026-12-27 (by [decision 0029](0029-parameter-dependent-paths.md), [#359](https://github.com/mgerhold/backseat/issues/359), *accepted* 2026-12-27): the sentence "`T::f` paths stay unsupported" of [§8](#8-what-a-hook-sees-and-may-inject) is struck: hook handlers are compile-time-only, so they may call `T::f()` in every position; a per-call failure in a hook run follows [§9](#9-names-and-reports-of-hook-runs), one diagnostic per class with the check's own label as a secondary label ([decision 0029 §11](0029-parameter-dependent-paths.md#11-runtime-functions-and-hooks)).

Corrected 2026-12-28 ([#406](https://github.com/mgerhold/backseat/issues/406), approved by the project owner 2026-12-28): in Milestone 3c.2 only `E0056` has a wording that depends on the state of a class ("so far"). The messages of `E0059` (``no static function `seen` in class `Point` ``) name no count or state, so the event changes nothing in them; [§6](#6-the-event-class-complete), the `E0056`, `E0059` row of [§16](#16-diagnostics) and the [Consequences](#consequences) apply to `E0059` only once its "so far" form exists, which [decision 0029 §17](0029-parameter-dependent-paths.md#17-diagnostics) introduces for parameter-dependent paths.

Amended 2026-12-29 (by [decision 0031](0031-milestone-4-plan.md), [#475](https://github.com/mgerhold/backseat/issues/475), *accepted* 2026-12-29): an attribute `[[path]]` (provisional syntax) before a class runs the named function as a "class complete" handler of that class **before** the module's registered hooks, with the event, transactions and edit ownership of this record ([§6](#6-the-event-class-complete); [decision 0031 §13](0031-milestone-4-plan.md#13-attributes)). The other rules of this record stay valid.

Amended 2026-12-29 (by [decision 0035](0035-hygiene-bound-names.md), [#482](https://github.com/mgerhold/backseat/issues/482), *accepted* 2026-12-29): for an unresolved name in injected code from a literal of another module, the help ``bind it where the literal is written: `#helper` `` replaces ``name it by its path: `derive::helper` ``, and it is also given for non-exported declarations of the literal's module; the note stays ([§11](#11-names-in-hook-injected-code); [decision 0035 §11](0035-hygiene-bound-names.md#11-unresolved-names-in-injected-code)).

Amended 2026-12-29 (by [decision 0036](0036-attributes.md), [#483](https://github.com/mgerhold/backseat/issues/483), *accepted* 2026-12-29): at a class's event, the handlers named by its attributes run first, in written order, then the hook table ([§6](#6-the-event-class-complete)); an attribute run is a hook run with its own unit `<class>::attribute@L:C` and the attribute labels ([§9](#9-names-and-reports-of-hook-runs)), the origin `Attribute { attribute, class }`, the creation-log owner `Attribute(attribute, class)` ordered before the hook units ([§10](#10-provenance-and-the-creation-log)), its own lines in the dumps ([§14](#14-dumps)); `E0074` (not a hook handler) and the run codes extend to attributes ([§16](#16-diagnostics)). The same attribute written twice runs twice, and an attribute that is also a registered hook runs as both, without a diagnostic; see [decision 0036 §9](0036-attributes.md#9-the-handler)–[§12](0036-attributes.md#12-provenance-the-creation-log-and-edit-ownership). The other rules of this record stay valid.

## Context

Decision 0024 fixes the scope of Milestone 3c.2: at most one `init { … }` per module; all initializations run before any processing, in a fixed order, and may only register hooks: no `inject`, no capabilities ([§8](0024-milestone-3c-plan.md#8-initialization)); one event, "class complete"; a handler is a function `(T: Type) ~> Unit`, registered in `init` and in module-level blocks for the module's own classes, with the provisional intrinsic `on_class_complete(handler)`; hooks run in registration order, each in its own transaction ([§9](0024-milestone-3c-plan.md#9-hooks)); edit ownership is an implicit rule of the host ([§10](0024-milestone-3c-plan.md#10-edit-ownership)). An initialization may name handlers of other modules without constructing them (review of PR #367, [§8](0024-milestone-3c-plan.md#8-initialization)). The acceptance criterion is **C9**: "Module initialization precedes ordinary processing and hooks execute in registration order for future events only."

Decision 0024 §17 lists what this record decides: `init` (spelling, position, duplicates, contents, failures, order); the registration intrinsic (argument, handler checks, where it is allowed, registering twice); the event (its point in the walk, which classes raise it, what a hook sees and may inject, failure); hook runs (transactions, budgets, cancellation, outcomes, kept diagnostics); provenance and the creation log; `inject` in hooks and initializations, capabilities in initializations; edit ownership; dumps and formatting.

Decision 0025 provides what this record builds on: modules constructed by the scheduler in module-path order or on demand, requests into other modules and nested construction ([§14](0025-modules-imports-and-the-scheduler.md#14-the-scheduler)); names of units and created types qualified by the module path, with copies of a literal qualified by the module of the literal's file ([§10](0025-modules-imports-and-the-scheduler.md#10-names-of-units-and-created-types)); diagnostics and dumps across files ([§12](0025-modules-imports-and-the-scheduler.md#12-diagnostics-across-files), [§17](0025-modules-imports-and-the-scheduler.md#17-dumps)). Its new codes end at `E0071`, so the new codes of this record start at **`E0072`**.

**What the code assumes today:** only the run of a compile-time block edits the program. `Provenance::Injected` names a `ComptimeBlockId`; `Database::block_outcomes` records one outcome per block; the active stack knows block runs (`Activity::Run`), field types, builds, evaluations and memo misses; the owner of a creation is a site, a block, a site of a created type or a memo entry (`created::Owner`); the construction walk has two steps, a block and a field (`construct::Step`); the host's `inject` refuses every run that is not a block's, and inserts after the running block or, in a class-level block, after the block in its class. A class without blocks is complete from the start ([decision 0021 §10](0021-reflection.md#10-the-state-of-a-partially-built-class)). [§7](#7-hook-runs)–[§11](#11-names-in-hook-injected-code) describe the changes at the level of a decision; the implementing tasks choose the code.

**Conflicts with earlier records that this record resolves** (the owner answer wins where it differs):

- decision 0024 §8 proposed that `init` holds "the statements of a compile-time block" and that its `inject` and capability requests are refused when they run; owner A1 makes the body registration statements only, checked statically, and nothing in it runs ([§2](#2-what-an-initialization-contains));
- decision 0024's Grammar let `init` stand among the declarations; owner A2 puts it directly after the imports ([§1](#1-the-initialization));
- decision 0025 §14 counts checking a function's signature as a request into its module; owner B2 keeps a registration from being a request by checking the handler's signature only in the analysis of the constructed program ([§4](#4-the-handler));
- decision 0016 §3 and §7 let only a block's run inject, at the block; a hook's run injects into its class (owner, defaults; [§8](#8-what-a-hook-sees-and-may-inject));
- decision 0016 §9 resolves injected code where it is inserted, which surprises when a handler of another module injects its own module's names; owner E2 keeps the rule and adds a note ([§11](#11-names-in-hook-injected-code));
- decision 0021 §10 makes a class without blocks complete from the start; with hooks, a class is incomplete until its event (owner, defaults; [§6](#6-the-event-class-complete)).

Guiding principle, as in decisions 0005, 0009, 0013, 0017, 0019, 0024 and 0025: **accept the smallest set of programs that runs the reference program and the companion fixtures of 3c.2, and reject everything else.**

## Decision

### Overview

| # | Question | Rule | Source |
| --- | --- | --- | --- |
| 1 | The initialization | `init { … }`, a keyword; directly after the imports, else `E0021`; a second one `E0004`; allowed in single-file mode; not exported, not injected | owner (A2, defaults, R5.R1), 0024 §4, §8 |
| 2 | What an initialization contains | only `on_class_complete(<name>);` statements, checked statically, nothing interpreted; `inject` is `E0049`, a capability intrinsic `E0045` with the note "initializations are granted nothing", anything else the new code `E0072` | owner (A1, F1) |
| 3 | Registration | the intrinsic `on_class_complete(handler)`, only as a statement directly in `init` or in a module-level block; elsewhere the new code `E0073`; a block's registration belongs to its transaction; the same handler twice in a module is `E0004` | owner (B1, B3, B4, R5.Q2, R5.R2) |
| 4 | The handler | a name or module path resolving to a declared function; static functions `E0023`; intrinsics, extern functions and other arguments the new code `E0074`; the signature `(T: Type) ~> Unit` checked after every module is Finalized (`E0074`); registration is no request | owner (B2, R5.R5, R5.R6) |
| 5 | Order | initializations in module-path order, before any construction; registrations of the initialization first, then those of blocks in run order | owner (defaults), 0024 §8, §9 |
| 6 | The event "class complete" | raised when the walk has passed the class's last member, and for a class injected at the module level when its block commits; none for anonymous classes; a class is incomplete until its event | owner (C1, defaults) |
| 7 | Hook runs | one run per class and registration, in registration order, each in its own transaction, with fresh budgets and one nesting level; a handler of another module is a request; never memoized or replayed; a failed run rolls back its own injections; cancellation reruns it | owner (defaults), 0024 §9 |
| 8 | What a hook sees and may inject | `T` as the walk left it plus earlier hooks' injections; fields and static functions into `T` only, at the end of the class; a duplicate fails the hook | owner (defaults) |
| 9 | Names and reports of hook runs | `<class>::hook@L:C`, `L:C` the registration; a failed run is reported on the class name, with "registered here" on the registration; kept diagnostics get "needed when this hook runs" | owner (D1, D2, defaults) |
| 10 | Provenance and the creation log | `Provenance::Injected` names its origin, a block or a hook run; labels "injected here" and "injected by this hook into `Point`"; the creation-log owner `Hook(registration, class)` | owner (E1) |
| 11 | Names in hook-injected code | resolved at the injection site (decision 0016 §9) with a note on the tokens' module; copies of literals qualified by the literal's module | owner (E2), 0025 §10 |
| 12 | Edit ownership | an invariant of the host, checked before every edit; a violation is an internal error, tested through the host API | owner (G1) |
| 13 | Hooks registered too late | `E0059` for a member that a hook registered after the class was complete would have injected, with a note and the help "register it in `init`" | owner (defaults, R5.R12) |
| 14 | Dumps | `hook:` lines at the end of each class; the `init` line lists its registrations; notes on hook-injected code name the hook run; `dump bir --comptime` lists hook units in the fixed order | owner (H1, R5.R9) |
| 15 | Formatting and editor | `init` formatted like a compile-time block; TextMate: `init` keyword, `on_class_complete` built-in; `init` is not a document symbol | owner (defaults) |
| 16 | Diagnostics | new codes `E0072`–`E0074`; extended `E0004`, `E0005`, `E0021`, `E0023`, `E0041`–`E0045`, `E0049`, `E0056`, `E0059` | owner (A1, A2, B1–B3, D2, defaults, R5) |
| 17 | Amendments | decisions 0024, 0025, 0005, 0008, 0010, 0011, 0014, 0015, 0016, 0021, 0022; design record §16; roadmap §5.3.2 | owner (A1, A2, E1, defaults, R5) |

### 1. The initialization

- **Spelling** (owner A2; provisional): `init { … }`. **`init` becomes a keyword** ([Grammar](#grammar)): a function, class or module named `init` stops compiling (`src/init.bs` is `E0064`, a keyword). No program or fixture of the repository uses the name.
- **Position** (owner A2): `init` stands **directly after the imports**, before every other declaration; in a file without imports it is the first declaration. Comments may stand before it. An `init` after a declaration (a function, an extern function, a class or a compile-time block) is `E0021`, ``an initialization must come directly after the imports``, labeled on `init`, with the help ``move `init` before the first declaration``. It is still checked and registers its hooks (owner R5.R1), so that it causes no further diagnostics, as a misplaced import does ([decision 0025 §6](0025-modules-imports-and-the-scheduler.md#6-imports)).
- **At most one** (owner A2; details: owner R5.R1): a second `init` in a module is **`E0004`**, extended: ``the module has more than one `init` ``, primary label on the second `init`, "declared again here", secondary label on the first, "first declared here". A second `init` that also stands after a declaration gets only `E0004`, since removing it fixes both; its statements are still checked, so that their errors are reported, and it registers nothing, as a duplicate member is excluded from its class ([decision 0021 §12](0021-reflection.md#12-duplicates-in-a-class)).
- **Single-file mode** (owner, defaults): `init` is allowed in a single file, which has no imports, so it is the file's first declaration.
- **Not exported** (0024 §4): `export init { … }` is `E0023`, ``initializations cannot be exported`` (provisional wording), labeled on `export`.
- **Not injected** (owner R5.R1): an `init` in tokens injected at the module level is `E0023`, ``injecting initializations is not supported yet``, labeled on `init`, with the injection labels; the call is rejected and the block fails, as for an injected compile-time block (decision 0016 §4). Since nothing in an injected `init` could run before construction, it has no meaning. In tokens parsed as class members, and in a class body, `init` is an unexpected token (`E0021`, ``expected a member, found `init` ``).
- **No name** (owner R5.R1): an initialization declares no name and is not part of the namespace. Diagnostics and dumps call it `init`; in a project, the module's `init` (`shapes::init` in dumps).

### 2. What an initialization contains

- **Registration statements only** (owner A1): the body of `init` consists of statements of the form **`on_class_complete(<name>);`**. Nothing in it is interpreted: its registrations are **recorded statically, in source order**, when the initialization is checked ([§5](#5-order)). An initialization therefore needs no transaction, no budget, no failure rule and no cancellation. This amends the proposal of decision 0024 §8 ("its body has the statements of a compile-time block").
- **Parsing** (owner R5.R2): the body is parsed as the contents of a compile-time block (decision 0013 §2), with its syntax errors (`E0021`, `E0023` for bindings, `E0037` for a nested `comptime`). An empty `init { }` is valid and registers nothing. A registration may also stand as the body's tail expression, without `;`, as a block's tail is discarded like a statement (decision 0013 §2).
- **Checking** (owner A1; the classification: owner R5): each statement is checked once, before construction ([§5](#5-order)):
  - a **registration** (a call whose callee resolves to the intrinsic `on_class_complete`): its argument is checked as in [§4](#4-the-handler), and if it is valid the registration is recorded;
  - a statement that contains a call of **`inject`**: **`E0049`** for each such call, statically (owner A1), labeled on the call, ``called in an initialization``, with the note ``an initialization can only register hooks`` and the help ``inject from a module-level `comptime { … }` block``;
  - a statement that contains a call of a **capability intrinsic** (in 3c only `read_env`): **`E0045`** for each such call, statically (owner A1), also when the execution policy grants the capability, with the note ``initializations are granted nothing`` and **no help** to grant the capability (owner F1). The message names the variable when the argument is a literal holding one identifier (``reading the environment variable `PORT` at compile time is not permitted``), otherwise ``reading an environment variable at compile time is not permitted`` (owner R5.R4);
  - **any other statement**: the new code **`E0072`**, ``an initialization can only register hooks``, labeled on the statement, ``not a registration``, with the note ``each statement of `init` is `on_class_complete(<handler>);` `` and no help (owner A1). A call of a function that would inject or read the environment is such a statement: nothing is interpreted, so the function's body does not matter. A declared or imported function named `on_class_complete` takes precedence over the intrinsic (decision 0015 §5), so calling it in `init` is `E0072` as well.
- **Names** (owner R5.R3): the names in `init` are resolved before construction, among the module's written declarations, its imports and the built-in names, and module-qualified paths ([decision 0025 §7](0025-modules-imports-and-the-scheduler.md#7-paths-and-name-lookup)). A function that a block of the module injects does not exist yet (`E0005`).
- **Partial validity** (owner R5.R2): a statement with an error registers nothing; the other registrations of the initialization are recorded, so that the diagnostics of their hook runs are reported too.

### 3. Registration

- **The intrinsic** (0024 §9; spelling provisional): `on_class_complete(handler)` is a compile-time-only intrinsic of the built-in scope, like `inject` (decision 0015 §5). Its call has type `Unit`; its arity is checked like any call (`E0010`); used as a value it is `E0008` (``intrinsic `on_class_complete` is not a value``).
- **Only directly in `init` or a module-level block** (owner B1): a registration is valid only as a **statement written directly** in an `init` or in a **module-level** compile-time block (owner R5.R2, as in [§2](#2-what-an-initialization-contains): also as the tail). A call of `on_class_complete` anywhere else (in a function body, also a helper that a block calls, in a class-level block, in a `comptime` expression or `comptime let` initializer, nested inside another expression, in a handler) is the new code **`E0073`** at type checking, ``hooks can only be registered in `init` or in a module-level compile-time block``, labeled on the call with a label naming the place (``registered in a function body``, ``registered in a class-level block``, ``registered in a `comptime` expression``, ``registered inside another expression``) (owner R5). No help: whether moving the call is right depends on which classes the hook should apply to. Each registration is therefore **one place in the source**.
- **A block's registration** (owner B1, B4): in a module-level block, the statement runs when the block's run reaches it, as an intrinsic call of the block's unit. The host records the registration **in the block's transaction** (through a host method that the implementing task names): it is **dropped with the block** when the block fails or is canceled, and a canceled block that reruns does not register twice (owner B4). Since no class of the module completes while one of its blocks runs (classes complete between walk steps, [§6](#6-the-event-class-complete)), a block's registrations take effect when it commits.
- **For the module's own classes** (0024 §9): a registration applies to the classes of the registering module, also when the handler belongs to another module.
- **Registering a handler twice** (owner B3): the same function registered twice in one module is **rejected**; the record decides the code (owner R5.Q2): **`E0004`**, extended, ``the handler `add_tag` is registered more than once``, primary label on the later registration's argument, "registered again here", secondary label on the earlier one, "first registered here" (the labels of owner B3). "The same function" means the same declaration, also when it is named once by an import and once by its path. When (owner R5.Q2):
  - within an `init`, statically: the later registration is not recorded;
  - in a block, when the host serves the registration, against the registrations recorded so far (the initialization's, those of committed blocks and those of the running block): the host refuses with `Rejected`, and the block fails and rolls back, as a duplicate injection does (decision 0016 §6). The diagnostic has the block's site label.
  Allowing a second registration later is not a breaking change (owner B3).

### 4. The handler

- **Argument** (owner B2): the argument is a **name or a module path that resolves to a declared function**, as for `Memoize` ([decision 0022 §8](0022-factories-and-identity.md#8-memoize)): a written or imported function, `derive::add_tag`, or (in a block, owner R5.R5) a function that an earlier block injected. Its resolution follows the ordinary rules, including `E0005`, `E0066`, `E0067` and `E0068` of decision 0025.
- **Rejected arguments** (owner B2; codes: owner R5.R5), reported by type checking of the registration (of the `init` before construction, of the block's body when the block starts):
  - a **static function** (`Point::make`): `E0023`, the path is not called ([decision 0020 §8](0020-classes-and-type-values.md#8-paths), as for `Memoize`, #338);
  - an **intrinsic**, an **extern function**, a class or another type, or any argument that is not a name or path (`on_class_complete(f())`): the new code **`E0074`**, ``the intrinsic `inject` cannot be a hook handler``, ``the extern function `putchar` cannot be a hook handler``, ``the argument of `on_class_complete` must name a function`` (bindings do not exist where registrations may stand).
- **Signature** (owner B2): the handler must have the signature **`(T: Type) ~> Unit`**: exactly one parameter, of type `Type`, and the return type `Unit`; the parameter's name does not matter (owner R5.R5). The signature is **checked in the analysis of the constructed program**, after every module is Finalized, with **`E0074`** at the argument, modeled on `E0060`: ``function `main` cannot be a hook handler: its signature is `() ~> I32`, not `(T: Type) ~> Unit` ``, primary label on the argument, ``expected `(T: Type) ~> Unit` ``, secondary label on the function's name, "declared here". No help: changing the function's signature may break its other uses. The check covers every registration statement (owner R5.R6) whose argument passed the checks above, also one in a block that failed or was not performed, since the mistake is in the source either way.
- **No request** (owner B2; resolves the conflict with decision 0025 §14, which counts checking a signature as a request): **registering a handler is no request** into its module. Resolving the name, and telling a function from an intrinsic or an extern function, needs only the written exported names (decision 0025 §6–§7). Running the hook is a request ([§7](#7-hook-runs)).
- **A mismatching handler never runs** (owner B2): when the hook would run, its unit checks the handler's signature first (part of the request into its module); if it does not match, the run is **not performed** and reports nothing of its own; the final analysis reports `E0074` once, at the registration.

### 5. Order

- **Initializations first** (0024 §8; owner, defaults): every module's initialization is checked and its registrations recorded **before any module is constructed**, each exactly once, in **module-path order** ([decision 0025 §13](0025-modules-imports-and-the-scheduler.md#13-module-path-order)). The order is not observable by programs, since an initialization only registers hooks of its own module; a test of `backseat-sema` observes it ([§16](#16-diagnostics), [Examples](#examples)).
- **Order of registrations** (owner, defaults; 0024 §9): a module's registrations form its **hook table**, in this order: the initialization's, in source order; then those of its module-level blocks, in the order of their runs, each block's in the order of its statements.
- **Future events only** (owner, defaults; C9): a registration applies to the classes **whose event is raised after it** takes effect: an initialization's to every class of the module; a block's to the classes after the block and to the classes that the block itself injects ([§6](#6-the-event-class-complete)).

### 6. The event "class complete"

- **When** (owner, defaults): for a **declared class**, the event is raised when the walk ([decision 0021 §9](0021-reflection.md#9-construction-order)) has passed the class's last member (its last field fixed, its last class-level block finished), **before the walk moves on** to the next declaration. A class without members or blocks raises it when the walk reaches it.
- **Injected classes** (owner C1): a class that a **module-level block injects** raises the event **when that block commits**, in injection order, with every hook registered so far (the block's own registrations included), before the walk continues. A rolled-back block's classes raise nothing.
- **Anonymous classes** (owner, defaults) raise no event: they are created by evaluations, not constructed (decision 0022).
- **What runs** (0024 §9; owner, defaults): for each registration of the module's hook table at that moment, in order, one **hook run** ([§7](#7-hook-runs)).
  *Milestone 4* (accepted 2026-12-29, [decision 0031 §13](0031-milestone-4-plan.md#13-attributes)): the handlers named by the class's attributes run first, then the registrations of the hook table (owner Q11 on #475). Record 0036 decides the details.
  *Amended 2026-12-29 (by [decision 0036 §10](0036-attributes.md#10-order-and-runs), #483, accepted 2026-12-29):* the attributes run in written order, each as its own hook run (`<class>::attribute@L:C`), before the hook table; the same attribute twice runs twice, and an attribute that is also a registered hook runs as both, without a diagnostic.
- **Incomplete until its event** (owner, defaults; amends [decision 0021 §10](0021-reflection.md#10-the-state-of-a-partially-built-class)): a class counts as **incomplete until its event's hook runs have finished**, also when it has no blocks and no hook applies. Its state is as in decision 0021 §10 (written members up to its first unfinished block, plus committed injections), plus the injections of the hooks that have run. The wording of `E0056` and `E0059` that depends on the state ("so far", [development §6](../architecture/development.md#6-diagnostics)) therefore says (for `E0059` only once decision 0029 adds its "so far" form; see the correction under Status) "so far" for a class whose event has not been raised, for example when a module-level block before it reflects on it. After its event, the class is complete; after its module's walk, every class of the module is complete.

### 7. Hook runs

- **One run per class and registration** (0024 §9): each run calls the handler with the class as `T`, as the evaluation unit `<class>::hook@L:C` ([§9](#9-names-and-reports-of-hook-runs)), a zero-parameter function returning `Unit` that calls the handler with the class's type value.
- **Own transaction** (0024 §9; owner, defaults): each run opens its own transaction (decision 0014 §2), commits if the run succeeds and rolls back if it fails. A **failed run rolls back only its own injections**; the later runs of the event still run; the class and its module still become complete and Finalized, as a failed block counts as finished (decision 0021 §10, decision 0025 §14).
- **Outcomes** (owner R5.R8, as decision 0014 §3): *committed*, *rolled back* (with its rollback record and diagnostics) or *not performed* (a mismatching or erroneous handler, [§4](#4-the-handler)); a canceled run records no outcome. The outcomes are recorded per module in walk order with the block outcomes, and are part of the construction record (`Database::block_outcomes` becomes a list of construction outcomes, or gains a sibling; the implementing task chooses).
- **Budgets and nesting** (owner, defaults; amends decision 0011 §1): each run starts with **fresh step and call-depth budgets** and is a **root of the active stack that counts as one nesting level**, like a block's run (decision 0014 §3–§4). It is never deferred or abandoned; an evaluation that would start on a full stack fails with `E0044`.
- **Requests** (owner, defaults; decision 0025 §14): running a handler of **another module** is a **request into it**: that module is constructed to Finalized first, inside the run (nested construction). A handler of the own module is checked when the run requests it, in the program as it stands (decision 0016 §8). A request that closes a cycle is **`E0041`, extended**, with the hook's unit in the chain: ``cycle: derive::comptime@8:1 → module shapes → shapes::Point::hook@6:5 → module derive``.
- **Never memoized, never replayed** (owner, defaults; decision 0014 §3): a hook run is an action, not a query.
- **Cancellation** (owner, defaults; decision 0025 §14): a canceled run rolls back and records no outcome; the next analysis of the same revision resumes the module's walk at the canceled run, which **reruns from the start**.
- **Capabilities** (owner R5.R8): a hook run is not an initialization; its capability requests follow the execution policy, as a block's do (decision 0015).

### 8. What a hook sees and may inject

- **What it sees** (owner, defaults): `T` **as the walk left it** (every written member, the injections of its committed blocks) **plus the injections of earlier hooks** of the same event. Other classes of the module have their current states (decision 0021 §10). `T::f` paths stay unsupported ([#359](https://github.com/mgerhold/backseat/issues/359), decision 0024 §13).
  *Amended 2026-12-27 (by [decision 0029 §11](0029-parameter-dependent-paths.md#11-runtime-functions-and-hooks), #359, accepted 2026-12-27):* the last sentence is struck. A handler may call `T::f()` in every position, also as a statement (`T::register();`); the lookup sees `T` as described here. A per-call failure follows [§9](#9-names-and-reports-of-hook-runs): the primary label on the class's name, the check's own label and the label naming what was found as secondary labels, then the call-stack labels.
- **What it may inject** (owner, defaults): **fields and static functions into `T` only**. `inject` executed in the hook's run, also by a helper that the handler calls, parses the tokens as class members (decision 0021 §11) and inserts them **at the end of the class**, after its members and the injections of earlier hooks, in the order of the injections. A class, an extern declaration, a block or an `init` in the tokens is rejected as in a class-level block (`E0023`). This amends decision 0016 §3 and §7: a hook's run, not only a block's, may inject, and its originating site is `T`.
- **Duplicates** (owner, defaults): a member whose name `T` already has (written, injected by a block or by an earlier hook, or earlier in the same run) is **`E0004`**, and the host refuses, so the hook fails and rolls back (decision 0021 §12).
- **Field types** (owner, defaults): the types of injected fields are fixed at insertion, as for a class-level block (decision 0021 §11).
- **`Self`** (owner, defaults): `Self` in hook-injected code is `T`, the class into which it is inserted (decision 0020 §5).

### 9. Names and reports of hook runs

- **Unit name** (owner D1): **`<class>::hook@L:C`**, where `L:C` is the position of the registration, the line and column of its `on_class_complete` (owner R5.R7): `Point::hook@6:5`, and in a project `shapes::Point::hook@6:5` (decision 0025 §10). The name is used in chains, `dump bir --comptime` and dump notes. It is unique because each registration is one place in the source (owner B1) and a handler is registered at most once per module (owner B3).
- **A failed run** (owner D2): one diagnostic per class whose hook run fails, with
  - the **primary label on the class's name** (for an injected class, at its name's tokens), ``this class is complete here; the hook `derive::add_tag` runs for it``;
  - a **secondary label on the registration's argument**, "registered here";
  - then the call-stack labels of decision 0010 §8.

  The label that the same failure has in a block's run (for example "injected again here" on a duplicate's name, or ``needs the capability `ReadEnv(PORT)` `` on the intrinsic call) becomes a secondary label (owner R5.Q1). These labels, the "hook labels", take the place of the block's site label ("evaluated at compile time here" on `comptime`). A handler that fails for several classes reports one diagnostic per class.
- **Kept diagnostics** (owner D2, defaults; decision 0021 §14): the outcome of a run that fails or is not performed keeps every diagnostic of the code it requested (the handler, its helpers, nested evaluations), reported after construction unless the analysis of the constructed program reports the same code at the same primary span, with the secondary label ``needed when this hook runs for `Point` `` on the registration's argument (owner R5.R10: naming the class, since one registration runs for several classes). A name that a **later module-level block** injects gets the order hint of decision 0016 §8, with the help ``move that block before `Point` ``, since the hook runs when `Point` is complete.

### 10. Provenance and the creation log

- **Origin** (owner E1): `Provenance::Injected` gets an **origin**, a **block** (as today) or a **hook run**, given by its **registration and class**. The fields `call`, `span` and `splice` stay (decisions 0016 §4, 0021 §8). Representation (the implementing task may refine it):

  ```rust
  pub enum Origin {
      /// A compile-time block's run (decision 0014 §1).
      Block(ComptimeBlockId),
      /// A hook run: the registration and the class it ran for.
      Hook { registration: RegistrationId, class: ClassId },
  }
  ```

  where `RegistrationId` names the registration statement (its call); the names are the implementing task's choice.
- **Labels** (owner E1): a diagnostic about hook-injected code gets **"injected here"** on the `inject` call and **"injected by this hook into `Point`"** on the registration's argument, in place of the block's "injected by this compile-time block". For an `E0004` whose first declaration a hook injected, "first injected here" is on the member's tokens (decision 0021 §12).
- **Creation-log owner** (owner E1; amends [decision 0022 §7](0022-factories-and-identity.md#7-the-creation-log)): a hook run is a unit that owns creations, keyed by **(registration, class)**: `Hook(registration, class)` beside `Block`, `Site`, `Instance` and `Memo`. Its creations follow decision 0022 §7 (occurrence, reuse, rollback, cancellation).
- **Fixed order** (owner E1; amends [decision 0022 §9](0022-factories-and-identity.md#9-printing-and-numbering)): a hook unit is ordered at the **class's closing `}`**, then by **registration order**. For a class injected (owner R5.R9) at the module level, whose closing `}` lies in a literal, the hook units are ordered at the injecting block's closing `}`, after the block's own unit, then by injection order, then by registration order.

### 11. Names in hook-injected code

- **Resolution at the injection site** (owner E2; decision 0016 §9 unchanged): names in hook-injected code resolve in the module where the code is inserted, the module of `T`, as if written there. A handler of `derive` that injects `helper()` into `shapes::Point` therefore names `shapes`' `helper`, not `derive`'s.
- **Note** (owner E2): when such a lookup fails and the tokens come from a literal of **another module**, the diagnostic gets the note ``these tokens come from module `derive`; injected code is resolved in module `shapes`, where it is inserted``. The note also applies to a block that injects a literal of another module (3c.1, decision 0025 §7). When the name is a written exported declaration of the literal's module (owner R5.R11), the help ``name it by its path: `derive::helper` ``; otherwise no help, since the path would be `E0067`. The import help of decision 0025 §7 is replaced by this help for names in injected code, since the fix belongs in the literal. *Amended 2026-12-29 (by [decision 0035 §11](0035-hygiene-bound-names.md#11-unresolved-names-in-injected-code), accepted 2026-12-29):* the help becomes ``bind it where the literal is written: `#helper` ``, given whenever the literal's module could bind the name (its declarations, exported or not, its imports and the prelude).
- **Copies** (owner E2; decided for 3c.1 in [decision 0025 §10](0025-modules-imports-and-the-scheduler.md#10-names-of-units-and-created-types)): created types and units in copies of a literal are qualified by the **module of the file that holds the literal**, `derive::type@2:38#1`, with counters per (that module, position); a hook's injections are such copies.
- **Splicing** (decision 0025 §7, unchanged): a splice of a class of another module than `T`'s produces its path, so injected code names the same class wherever it lands.

### 12. Edit ownership

- **Invariant** (0024 §10; owner G1): before **every edit**, the host checks that the **target module is the run's own module** (a block's module; for a hook run, the registering module, which owns `T`) and that it is **not Finalized**.
- **Not reachable from source** (0024 §10): `inject` inserts at the originating block or into `T`, which belongs to the registering module, and a module is Processing while its blocks and hooks run. So no source form violates the rule in 3c.
- **Internal error** (owner G1): a violation is an **internal compiler error**, never a program diagnostic; **no diagnostic code is reserved**. It is tested through the host API in a unit test of `backseat-sema`, as criterion C4 was tested at the level of the AST store.

### 13. Hooks registered too late

- **`E0059`, extended** (owner, defaults): when a path names a static function that a class lacks because the hook that would have injected it was registered **after the class was complete**, the `E0059` gets the note ``hooks apply only to classes completed after their registration: `Before` was complete before `add_fields` was registered``, a secondary label on the registration's argument, ``registered after `Before` was complete``, and the help ``register it in `init` ``.
- **Condition** (owner R5.R12): the class belongs to the module of a registration made by a module-level block, the class's event came before that registration, and the hook injected a static function of that name into another class of the module. The help is given only when an `init` could name the handler (a written or imported function, not one injected by a block); otherwise the note alone.

### 14. Dumps

Spellings are illustrative; the implementing tasks choose them and the snapshots are reviewed.

- **`dump ast`** (owner H1):
  - the **`init`** line lists its registrations in order: `init: init0 @ … registers add_tag (6:5), add_fields (7:5)`;
  - **one `hook:` line per run at the end of its class**, with the unit, the handler and the outcome: `hook: shapes::Point::hook@6:5 derive::add_tag committed` (dumps use qualified names in projects, decision 0025 §10; in a single file `hook: After::hook@10:5 add_fields committed`);
  - **notes on injected code** name the hook run, and the file when the literal lies in another file: `field: field2 "tag" @ … injected by shapes::Point::hook@6:5 at src/derive.bs:2:5`.
- **`dump bir --comptime`** (owner H1): lists the hook units with the other units in the fixed order of [§10](#10-provenance-and-the-creation-log): `function shapes::Point::hook@6:5() ~> Unit {`.
- **`dump bir`**: hook-injected static functions are part of the program like other static functions; initializations have no BIR.

### 15. Formatting and editor

- **Formatting** (owner, defaults; amends decision 0008): `init` is formatted **like a compile-time block** (decision 0013 §8): `init {` at column 1, one registration per line one level deeper, `}` alone at column 1, `init { }` when empty; comments between `init` and `{` are continuation positions. Exactly one blank line separates the last import from `init` (decision 0025 §18) and `init` from the next declaration.
- **TextMate grammar** (owner, defaults): `init` as a keyword; `on_class_complete` as a built-in function, like `inject`.
- **Document symbols** (owner, defaults): `init` is not a document symbol; neither are registrations.
- Hover and go-to-definition on hook-injected members are record 0028's (decision 0024 §12).

  *Accepted 2026-12-27:* decided by [decision 0028 §8](0028-ide-semantic-services.md#8-hover) and [§9](0028-ide-semantic-services.md#9-go-to-definition).

### 16. Diagnostics

**Codes fixed here:** the new codes **`E0072`–`E0074`** (provisional numbers, after `E0071` of decision 0025) and the extended meanings below. As in earlier records, message texts are initial wordings; the code, the stage and the primary label position are what this record decides. Messages, labels, notes and helps describe the case at hand, and a help is given only where its fix applies without causing another error ([development §6](../architecture/development.md#6-diagnostics)).

"Hook labels" are those of [§9](#9-names-and-reports-of-hook-runs): on the class's name, ``this class is complete here; the hook `derive::add_tag` runs for it``; on the registration's argument, "registered here"; then the call-stack labels.

| Code | Stage | Problem | Message | Primary label | Secondary label, note, help | Example |
| --- | --- | --- | --- | --- | --- | --- |
| `E0072` | semantic, initialization (before construction) | a statement in `init` that is not a registration (new) | ``an initialization can only register hooks`` | the statement: "not a registration" | note: ``each statement of `init` is `on_class_complete(<handler>);` `` | `init { helper(); }` |
| `E0073` | semantic, type checking | `on_class_complete` outside `init` and module-level blocks (new) | ``hooks can only be registered in `init` or in a module-level compile-time block`` | the call: ``registered in a function body`` (or the place at hand) | — | a registration in a class-level block |
| `E0074` | semantic, type checking (the argument's kind); analysis of the constructed program (the signature) | the argument of `on_class_complete` is not a hook handler (new) | ``function `main` cannot be a hook handler: its signature is `() ~> I32`, not `(T: Type) ~> Unit` ``; ``the intrinsic `inject` cannot be a hook handler``; ``the extern function `putchar` cannot be a hook handler``; ``the argument of `on_class_complete` must name a function`` | the argument: ``expected `(T: Type) ~> Unit` `` | for a function, its name: "declared here" | `on_class_complete(main);` |
| `E0004` | syntax/semantic (a second `init`); initialization or injection (a registration) | a second `init`; the same handler registered twice in a module; a member injected by a hook that `T` already has (extended) | ``the module has more than one `init` ``; ``the handler `add_tag` is registered more than once``; as decision 0021 §12 | "declared again here"; "registered again here"; for a hook: the class's name (hook labels) | "first declared here"; "first registered here"; for a hook, "injected again here" on the injected name and "first declared here" or "first injected here" | `init { } init { }` |
| `E0005` | semantic, analysis of the constructed program | a name in code injected from a literal of another module is not found (note added) | as today | the name's tokens | injection labels; note ``these tokens come from module `derive`; injected code is resolved in module `shapes`, where it is inserted``; help ``name it by its path: `derive::helper` `` if `helper` is exported by `derive` | see [Examples](#examples) |
| `E0005`, `E0006`, `E0059` | semantic, after construction | kept diagnostics of a hook run (label added) | as today | as today | ``needed when this hook runs for `Point` `` on the registration's argument; for a name a later block injects, help ``move that block before `Point` `` | — |
| `E0021` | syntax | `init` after a declaration (new message) | ``an initialization must come directly after the imports`` | `init` | help: ``move `init` before the first declaration`` | `function f() ~> I32 { 0 } init { }` |
| `E0023` | syntax; injection; type checking | `export init`; `init` in injected tokens; a static function as a handler (extended) | ``initializations cannot be exported``; ``injecting initializations is not supported yet``; as decision 0020 §8 | `export`; `init`; the path | injection labels for an injected `init` | `export init { }` |
| `E0041` | semantic, construction | a cycle through a hook run (extended) | as decision 0025 §14 | as decision 0025 §14 | the chain names the hook unit: ``cycle: derive::comptime@8:1 → module shapes → shapes::Point::hook@6:5 → module derive`` | — |
| `E0042`, `E0043`, `E0044` | semantic, evaluation | a hook run exceeds a budget or the nesting limit (extended) | as today | the class's name (hook labels) | registration, call-stack labels; the chain of `E0044` starts at the hook unit | — |
| `E0045` | semantic, initialization (static); evaluation in a hook run | a capability intrinsic in `init`, also when the policy grants it (extended); a denied capability in a hook run | as decision 0015 §10; without a literal identifier ``reading an environment variable at compile time is not permitted`` | in `init`: the intrinsic call; in a hook run: the class's name | in `init`: note ``initializations are granted nothing``, no help (owner F1); in a hook run: hook labels and the labels of decision 0015 §10 | `` init { read_env(`{ PORT }`); } `` |
| `E0049` | semantic, initialization (static) | `inject` in `init` (extended); the message names hook runs | `` `inject` can only be called while a compile-time block or a hook runs `` | the call: ``called in an initialization`` | note: ``an initialization can only register hooks``; help: ``inject from a module-level `comptime { … }` block`` | `` init { inject(`{ }`); } `` |
| `E0056`, `E0059` | as today | a class whose event has not been raised is incomplete (wording) | ``… which has 2 fields so far`` | as today | as today | a block before `P` reflects on `P` |
| `E0059` | semantic, analysis of the constructed program | a static function that a hook registered too late would have injected (note, label, help added) | ``no static function `fields` in class `Before` `` | the name after `::` | the registration: ``registered after `Before` was complete``; note ``hooks apply only to classes completed after their registration: `Before` was complete before `add_fields` was registered``; help ``register it in `init` `` where it applies ([§13](#13-hooks-registered-too-late)) | see [Examples](#examples) |

- **Cascades** (owner R5): a registration with an error registers nothing, and no hook runs for it; a hook run that fails through `HasErrors` or `Cycle` has no diagnostic of its own (decision 0014 §7); a mismatching handler's runs are not performed without diagnostics ([§4](#4-the-handler)).
- **Edit ownership** has no code ([§12](#12-edit-ownership)).

### 17. Amendments

Each amended document gets a dated note (2026-12-27, by this record, *accepted* 2026-12-27) that links the section of this record. The texts below are the substance of the notes.

- **[Decision 0024](0024-milestone-3c-plan.md)** (Status): `init` stands directly after the imports and contains only registration statements, checked statically, so nothing in it runs (§8, Grammar); a registration is valid only directly in `init` or a module-level block, and the handler's signature is checked after construction (§9); the event's point, injected classes and the incompleteness until the event (§9); a violation of edit ownership is an internal error (§10); the reference program's registrations and units (§14).
- **[Decision 0025](0025-modules-imports-and-the-scheduler.md)** (Status): `init` is a keyword (§1); hook units `<class>::hook@L:C` are qualified like other units (§10); the walk raises "class complete" and runs hooks, which are requests into their handlers' modules and appear in the cycle chain (§14); dumps of `init` and hook runs (§17); `init` after the imports in formatting (§18).
- **[Decision 0005](0005-milestone-1-grammar.md)** §4: `init` becomes a keyword.
- **[Decision 0008](0008-formatting-rules.md):** `init` is formatted like a compile-time block ([§15](#15-formatting-and-editor)).
- **[Decision 0010](0010-interpreter-and-host-interface.md)** §5: hook units `<class>::hook@L:C` ([§9](#9-names-and-reports-of-hook-runs)).
- **[Decision 0011](0011-execution-policy.md)** §1: a hook run has fresh budgets and counts as one nesting level ([§7](#7-hook-runs)).
- **[Decision 0014](0014-transactions-and-compile-time-blocks.md)** §1: `Provenance::Injected` names its origin, a block or a hook run; §3: the walk raises "class complete" and runs hooks as actions with outcomes; §4: budgets and cancellation of hook runs; §8: the host's `inject` serves hook runs, inserting at the end of `T`, and checks edit ownership before every edit ([§7](#7-hook-runs), [§10](#10-provenance-and-the-creation-log), [§12](#12-edit-ownership)).
- **[Decision 0015](0015-capability-gate.md)** §10: `E0045` is reported statically for a capability intrinsic in `init`, with the note ``initializations are granted nothing`` and no help ([§2](#2-what-an-initialization-contains)).
- **[Decision 0016](0016-token-sequences-and-inject.md)** §3 and §7: a hook's run may inject, into its class; `inject` in `init` is a static `E0049`; §4: the origin of `Provenance::Injected`; §8: kept diagnostics of hook runs; §9: the note on tokens of another module ([§2](#2-what-an-initialization-contains), [§8](#8-what-a-hook-sees-and-may-inject)–[§11](#11-names-in-hook-injected-code)).
- **[Decision 0021](0021-reflection.md)** §9: the walk raises the event at the end of each class; §10: a class is incomplete until its event; §11: hooks inject at the end of the class; §14: `E0059` for hooks registered too late and kept diagnostics of hook runs ([§6](#6-the-event-class-complete), [§8](#8-what-a-hook-sees-and-may-inject), [§13](#13-hooks-registered-too-late)).
- **[Decision 0022](0022-factories-and-identity.md)** §7: the owner `Hook(registration, class)`; §9: hook units are ordered at the class's closing `}`, then by registration order ([§10](#10-provenance-and-the-creation-log)).
- **[Language design record](../language/language-design-decisions.md)** §16: the 3c subset as decided here.
- **[Roadmap](../architecture/roadmap.md)** §5.3.2: `init` stands after the imports and only registers hooks, statically.
- **Development §6.1** lists the new codes and the changed descriptions when the implementing tasks add them, as for decisions 0020–0022 and 0025.

### Grammar

Changes to the grammar of decision 0025 (owner A1, A2; provisional spellings `init`, `on_class_complete`):

```ebnf
(* Structural grammar: stage 1, a module or a single file *)
source_file     = { import_decl } , [ init_block ] , { declaration } ;
init_block      = "init" , "{" , block_contents , "}" ;
```

- **Keyword** (owner A2): `init` (decision 0005 §4). `on_class_complete` is an intrinsic of the built-in scope, not a keyword.
- **Structural stage** (owner R5): `init` is a synchronization point of the structural parser, like `comptime`; its body is an unresolved token group, parsed with `block_contents` (decision 0013 §1). An `init` after a declaration and a second `init` are parsed as initializations and reported (`E0021`, `E0004`); `export init` is parsed far enough to report `E0023`.
- **Constraints the grammar admits and later checks reject:** statements of `init` that are not registrations (`E0072`, `E0049`, `E0045`), registrations elsewhere (`E0073`), arguments that are not handlers (`E0023`, `E0074`).

### Examples

#### The reference program

The reference program of decision 0024 §14, laid out as a project as in decision 0025; `src/main.bs` and `src/census.bs` are unchanged.

```text
// src/shapes.bs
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
// src/derive.bs
export function add_tag(T: Type) ~> Unit {
    inject(`{ tag: I32; }`);
}

export function add_fields(T: Type) ~> Unit {
    inject(`{ function fields() ~> I32 { $(field_count(T)) } }`);
}
```

1. **Initializations:** in module-path order (`census`, `derive`, `main`, `shapes`), only `shapes` has one. Its two statements are registrations of written exported functions of `derive`; nothing is run and `derive` is not constructed. The hook table of `shapes` is `add_tag` (6:5), `add_fields` (7:5).
2. **Construction:** `census`, `derive` and `main` have no blocks and no hooks apply to them (their classes, if any, raise events with an empty table). `shapes`' walk passes `Point`'s fields; at its closing `}` the event runs `shapes::Point::hook@6:5`, a request into `derive`, which is already Finalized. `add_tag` injects `tag` at the end of `Point`; the run commits. `shapes::Point::hook@7:5` runs `add_fields`: `field_count(T)` is 3, and it injects `function fields() ~> I32 { 3 }`. `Point` is complete, `shapes` Finalized.
3. **Checking:** the signatures of `add_tag` and `add_fields` are `(T: Type) ~> Unit` (no `E0074`). `Point::fields()` in `main` and `census` resolves to the injected function.
4. **Run:** exit status **3**; with the registrations swapped, `add_fields` runs first and sees two fields: status **2**. The differential run gives the same.
5. **Dumps:** `dump ast` shows `init: init0 @ … registers add_tag (6:5), add_fields (7:5)`, the injected members with `injected by shapes::Point::hook@6:5 at src/derive.bs:2:5` and `… hook@7:5 at src/derive.bs:6:5`, and at the end of `Point` the lines `hook: shapes::Point::hook@6:5 derive::add_tag committed` and `hook: shapes::Point::hook@7:5 derive::add_fields committed`.

#### Future events only (3c.2 companion, single file, exit status 2)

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

`Before` raises its event when the walk passes it, with an empty hook table. The block registers `add_fields` and commits. `After`'s event runs `After::hook@10:5`, which injects `fields` returning 2. With `Before::fields()` in `main` instead, the program is rejected: `E0059` at 19:13, ``no static function `fields` in class `Before` ``, with the label ``registered after `Before` was complete`` at 10:23, the note ``hooks apply only to classes completed after their registration: `Before` was complete before `add_fields` was registered`` and the help ``register it in `init` ``.

#### The initialization order (3c.2 companion, a test of `backseat-sema`)

A project whose modules `a`, `b::c` and `d` each have an `init` with one registration, built from the in-memory constructor of decision 0025 §11 with the modules passed in the order `d`, `a`, `b::c`. A test-only trace of the database shows each initialization exactly once, in the order `a`, `b::c`, `d`, before the first block or hook run.

#### What an initialization rejects

```text
init {
    inject(`{ function f() ~> I32 { 1 } }`);
    read_env(`{ PORT }`);
    helper();
}

function helper() ~> Unit { }
```

`E0049` at 2:5, labeled ``called in an initialization``, with the help ``inject from a module-level `comptime { … }` block``; `E0045` at 3:5, ``reading the environment variable `PORT` at compile time is not permitted``, with the note ``initializations are granted nothing`` and no help, also when the policy grants `ReadEnv(PORT)`; `E0072` at 4:5, ``an initialization can only register hooks``. Nothing is registered and nothing runs.

#### Registrations in the wrong place and wrong handlers

```text
function add_tag(T: Type) ~> Unit {
    inject(`{ tag: I32; }`);
}

function register() ~> Unit {
    on_class_complete(add_tag);
}

class P {
    comptime {
        on_class_complete(add_tag);
    }
}

comptime {
    on_class_complete(main);
    on_class_complete(add_tag);
    on_class_complete(add_tag);
}

function main() ~> I32 { 0 }
```

`E0073` at 6:5 (``registered in a function body``) and at 11:9 (``registered in a class-level block``). The module-level block registers `main` and `add_tag`; the third statement is `E0004` at 18:23, ``the handler `add_tag` is registered more than once``, "registered again here", with "first registered here" at 17:23: the host refuses, the block fails and rolls back, so neither registration of the block stays (owner B4). After construction, `E0074` at 16:23, ``function `main` cannot be a hook handler: its signature is `() ~> I32`, not `(T: Type) ~> Unit` ``, with "declared here" at 21:10.

#### A failed hook run

```text
// src/shapes.bs
import derive::add_tag;

init {
    on_class_complete(add_tag);
}

export class Point {
    tag: I32;
}
```

With `derive.bs` of the reference program, `shapes::Point::hook@4:5` injects `tag`, which `Point` has: `E0004` in `src/shapes.bs` at 7:14, ``field `tag` is declared more than once``, with the primary label ``this class is complete here; the hook `derive::add_tag` runs for it``, "registered here" at 4:23, "injected again here" at 2:15 and "injected here" at 2:5 in `src/derive.bs`, and "first declared here" at 8:5. The run rolls back; `Point` becomes complete with `tag` alone, and `shapes` Finalized.

#### A name of the handler's module

```text
// src/derive.bs
function helper() ~> I32 {
    1
}

export function add_one(T: Type) ~> Unit {
    inject(`{ function one() ~> I32 { helper() } }`);
}
```

Registered by `shapes` for `Point`, the hook injects `one` into `Point`, and `helper` is looked up in `shapes`: `E0005` at 6:39 in `src/derive.bs`, with "injected here" at 6:5, "injected by this hook into `Point`" on the registration in `src/shapes.bs`, and the note ``these tokens come from module `derive`; injected code is resolved in module `shapes`, where it is inserted``. No help: `derive::helper` is not exported, so its path would be `E0067`. With `export function helper`, the help ``name it by its path: `derive::helper` `` is added.

## Alternatives

The owner chose among options on #377; the alternatives below are the ones not chosen, followed by those of the details that the owner accepted in round 5.

- **An interpreted `init`** (owner A1): a block body run with a narrow host (b), with requests into other modules refused, or allowed (c). Running code before construction needs a transaction, budgets, failure and cancellation rules and a host that refuses most requests, for nothing that registration statements cannot express. Statements checked statically make initialization unobservable and its order irrelevant.
- **`init` anywhere among the declarations** (owner A2): its registrations apply to all classes anyway, so a position after the imports keeps the module's setup in one place, as the imports are.
- **A new code for a second `init`** (owner A2): the fix is removing a duplicate, which `E0004` reports.
- **Dynamic registration** (owner B1): `on_class_complete` callable from any compile-time code, like `inject`. A helper called twice would register twice, and a registration would have no single source position for the unit name.
- **Checking the handler's signature at registration, at its first run, or from a written header** (owner B2): at registration it is a request into the handler's module, which would turn a circular import between a module and its handlers' module into a cycle; at the first run it would make the diagnostic depend on whether a class exists; a written header would duplicate the signature.
- **Running a handler registered twice twice, or ignoring the second registration** (owner B3): both hide a likely mistake; rejecting it can be relaxed later without breaking programs.
- **Keeping a failed block's registrations** (owner B4): a failed block's injections are undone; its registrations would be the only effect that survives.
- **Raising the event of an injected class at its insertion, or never in 3c** (owner C1): at insertion, the block's later registrations and injections would race with it; never would make injected classes the only classes without hooks.
- **Unit names `derive::add_tag(shapes::Point)` or `hook@L:C`** (owner D1): the first is long and names the handler, not the place; the second is not unique across classes.
- **The primary label on the registration** (owner D2): the class is where the user looks for what is wrong with it.
- **The label on the class name only, or on both** (owner E1): the registration says which hook injected a member; the class name says nothing a hover does not.
- **Resolving hook-injected names in the literal's module** (owner E2): a partial hygiene that would make injected code mean something else than the same code written by hand, before Milestone 4 decides hygiene.
- **Naming copies by the receiving module** (owner E2): `L:C` would then point into a file that does not hold it.
- **A reserved diagnostic code for edit ownership** (owner G1): no source form reaches it in 3c.
- **A suffix on the class line in `dump ast`** (owner H1): several hook runs per class do not fit on one line.
- **Details (owner R5):**
  - **`E0072` for `inject` and `read_env` too:** one code for "not a registration" would hide that the program asks for an effect that initializations are denied; owner A1 keeps the effect codes.
  - **A static duplicate check over every registration statement:** it would report a duplicate in a block that never runs, and differs from duplicate injections, which the host reports when it serves them (owner R5.Q2).
  - **Requiring `;` after a registration:** a block's tail is discarded like a statement (decision 0013 §2), so excluding it would add a rule without a use.
  - **A new code for a static function as a handler:** a path that is not called is already `E0023` (decision 0020 §8), as for `Memoize`.

## Consequences

- **Documents changed with this record:** this record, the book's summary and the dated notes of [§17](#17-amendments) in decisions 0005, 0008, 0010, 0011, 0014, 0015, 0016, 0021, 0022, 0024 and 0025, the language design record §16 and the roadmap §5.3.2. Development §6.1 follows with the implementing tasks.
- **Proposed implementation tasks of 3c.2** (the story and tasks are created after 3c.1 is validated; each adds its diagnostics, tests and documentation, and every bug fix a regression test):
  1. **Syntax and AST:** the keyword `init`, its position (`E0021`), `export init` and injected `init` (`E0023`), the second `init` (`E0004`); the AST node with its statements; the lossless corpus; the AST dump of `init`.
  2. **Initialization:** the static check before construction in module-path order (`E0072`, `E0049`, `E0045`), the registration intrinsic, the argument checks (`E0023`, `E0074` for the kind), duplicate registrations (`E0004`), the hook table per module; the sema test of the order.
  3. **Hooks:** `E0073`; registration in a block's transaction through the host; the event in the walk and at a block's commit; hook runs with transactions, outcomes, budgets, nesting, requests, cycles and cancellation; `inject` into `T`; the origin of `Provenance::Injected` and its labels; the creation-log owner and the fixed order; kept diagnostics; the signature check (`E0074`) and not-performed runs; incompleteness until the event (`E0056`, `E0059` wording); `E0059` for late registrations; the note of [§11](#11-names-in-hook-injected-code); the edit-ownership invariant and its unit test.
  4. **The reference program and the fixtures of 3c.2** (new category `tests/hooks/`, owner R5.R13), the dumps (`hook:` lines, hook units in `dump bir --comptime`).
  5. **Formatter and editor:** formatting of `init`; the TextMate grammar; document symbols.
  6. **Validation of 3c.2** (C9) and its evidence on the epic.

  Task 1 comes first; 2 depends on it; 3 on 2; 4 on 3; 5 on 1.
- **Behavior that changes for existing programs:** `init` becomes a keyword; the `E0049` message names hook runs; `E0056` says "so far" for a class whose event has not been raised (and `E0059` once decision 0029 adds its "so far" form; see the correction under Status), also in single files without hooks (for example a block before a class without blocks).
- **Left to later records:** hover and go-to-definition on hook-injected members (0028); other lifecycle events, hooks on classes of other modules and edit capabilities as values (decision 0024 §19); hygiene (Milestone 4).
