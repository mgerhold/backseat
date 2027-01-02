# Backseat — Implementation Roadmap

**Status:** Proposed milestone plan; vertical-slice strategy agreed  
**Date:** 2026-11-29  
**Related documents:** [Architecture](architecture.md) · [Development](development.md)

## 1. Strategy

Develop the compiler and tooling in vertical slices. Each slice must produce an observable, tested capability spanning the relevant layers rather than completing one compiler subsystem in isolation. The first native program deliberately avoids features that would require extensive language or standard-library infrastructure. Metaprogramming is then validated early because it strongly influences the compiler architecture.

The milestone ordering and acceptance criteria below are proposed planning details, not new language decisions. They refine the earlier roadmap in section 26 of the language design record. Within each milestone, small changes should remain buildable and testable. Unsupported features must produce diagnostics or remain explicitly outside the supported subset; do not silently implement conflicting temporary semantics.

| Milestone | Outcome | Main architectural risk addressed |
| --- | --- | --- |
| 0 | Reproducible project skeleton | Toolchain and test infrastructure |
| 1 | First native executable | Complete source-to-native pipeline |
| 2 | Compile-time execution | Shared BIR semantics and interpreter boundary |
| 3a | Compile-time injection in one file | Transactional state and the capability gate |
| 3a.1 | First output | Calls into C and the runtime/compile-time boundary for external code |
| 3a.2 | Editor integration | Using the language from an editor |
| 3b | Reflection and type factories | Reflection and nominal identity |
| 3c | Modules and metaprogramming tooling | Semantic dependencies and declaration scheduling |
| 3c.1 | Modules, imports and the scheduler | Cross-module construction and compile-time cycles |
| after 3c.1 | Distributable compiler ([decision 0030](../decisions/0030-distributable-compiler.md); in parallel with 3c.2) | A compiler that runs and links on any x86-64 Linux system |
| 3c.2 | Initialization, hooks and lifecycle | Ordering of initialization and lifecycle hooks |
| 3c.3 | Dependency tracking and the IDE | Fine-grained invalidation and cancelable IDE analysis |
| after 3c | Parameter-dependent paths ([decision 0029](../decisions/0029-parameter-dependent-paths.md)) | Two-phase checking of compile-time-only functions |
| 4 | Library-defined language extension | Configurable grammar and transformation bootstrap |
| 4.1 | Everyday programs ([decision 0038](../decisions/0038-milestone-4-1-everyday-programs.md), *proposed*) | Control flow shared by the interpreter and native code |
| 5 | Ownership and borrowing proof | Sound control-flow and destruction model |
| 6 | Language expansion | Rich type system, libraries and runtime capabilities |

## 2. Milestone 0 — Project infrastructure

**Goal:** A reproducible Rust workspace ready for the first implementation slice.

### Deliverables

- Cargo workspace with the first necessary crates and a minimal unified CLI.
- Pinned Nix flake and direnv setup with Rust, LLVM, Clang and LLD; compatible Inkwell configuration.
- Structured diagnostic types and Ariadne terminal renderer.
- Shared source file and text-range abstractions.
- Initial test harness, CI configuration and project documentation.
- Explicit initial target configuration for x86-64 Linux; no multi-target support required yet.

### Acceptance criteria

- A developer with Nix can enter the environment via `nix develop`; direnv can activate the same environment.
- The workspace builds and runs tests using the pinned environment locally and in CI.
- A backend smoke test constructs and verifies a minimal LLVM module, confirming the Rust bindings link against the selected LLVM version.
- A diagnostic smoke test displays an annotated source error using Ariadne; diagnostic data can also be inspected without terminal rendering.
- The CLI supports basic help/version output and gives a nonzero exit status for invalid invocation.
- Both lockfiles are committed. Formatting, Clippy and tests run in CI.

## 3. Milestone 1 — First native executable

**Goal:** Compile and run a minimal Backseat program through CST, AST, BIR and LLVM IR.

### Reference program

`examples/answer.bs`:

```text
function answer() ~> I32 {
    42
}

function main() ~> I32 {
    answer()
}
```

Expected workflow (proposed CLI spelling):

```sh
backseat build examples/answer.bs
./examples/answer
echo $?
# 42
```

*Note (accepted 2026-12-27 with [decision 0025 §2](../decisions/0025-modules-imports-and-the-scheduler.md#2-selecting-the-mode), implemented in Milestone 3c.1):* `build` writes the executable next to the source file (the workflow above originally ran `./answer` from the working directory); a project's executable goes to `build/<name>` in the project directory.

The source extension `.bs` and entry-point name `main()` are agreed. For this initial slice, the supported entry point is a zero-argument function returning `I32`, with its return value exposed as the process exit status for this example. This is the proposed first supported signature, not a complete specification of entry-point or exit-code semantics.

### Deliverables

- Handwritten lexer, structural parser and lossless CST with basic recovery; a minimal expression parser with the planned configurable-parser boundary.
- Separate AST and stable node IDs with source provenance.
- Primitive `I32`, integer literals, ordinary zero-argument functions, calls and implicit tail-expression returns.
- Minimal name resolution, type checking and query interfaces. Initially use conservative invalidation and a single source file; a full module scheduler is not required for this program.
- Typed BIR for constants, calls and returns, with room for later places and ownership operations.
- LLVM lowering, verifier, object emission and native linking through the driver.
- Initial `check`, `build`, internal dump and formatting commands.
- Basic LSP server with document synchronization, syntax diagnostics and document symbols; reuse the shared source and parsing libraries. Additional semantic tooling can follow the relevant slices.

### Acceptance criteria

- The reference program builds successfully and exits with status 42 on x86-64 Linux.
- Invalid syntax, an unresolved function call and a return type mismatch produce structured diagnostics and a failing compiler exit status rather than a crash. Out-of-range `I32` literals are rejected where applicable.
- CST round-tripping preserves original source, including whitespace and comments.
- CST, AST, BIR and LLVM IR can be inspected with debug commands or test harnesses.
- Formatting the supported subset is idempotent and preserves its syntax meaning and comments; incomplete or unsupported syntax is handled conservatively.
- The language server reports syntax errors for an open `.bs` document and updates them after an edit without requiring LLVM code generation.

### Explicitly out of scope

General arithmetic operators, variables, classes, references, full module processing, type factories, reflection, the standard library, allocation and I/O. Some infrastructure for these features is anticipated, but they are not required to run the reference program.

## 4. Milestone 2 — Compile-time execution

**Goal:** Execute the same ordinary checked BIR function at compile time and runtime.

Illustrative program using established compile-time syntax:

```text
function answer() ~> I32 {
    42
}

function main() ~> I32 {
    comptime answer()
}
```

Add a second example using `comptime let` and explicit value transfer to runtime. Exact test spellings must follow the supported language subset. Both examples exist as `examples/comptime-answer.bs` and `examples/comptime-let.bs`, in the spellings of [decision 0009](../decisions/0009-compile-time-expressions.md).

### Deliverables

- BIR interpreter with typed values, call frames and a virtual execution environment; allocation/reference operations are added when supported.
- Compile-time expressions and compile-time-only bindings.
- Explicit transfer of eligible values to runtime, initially `I32`.
- Compiler host interface for requesting checked BIR and later semantic operations.
- Minimal execution policy, instruction/call-depth budgets and cancellation hooks suitable for IDE use.
- Structured evaluation failures and compile-time source locations.

### Acceptance criteria

- The compile-time example produces the same exit status as its runtime counterpart; the runtime body contains the resulting constant rather than a call to `answer` at that site.
- Differential tests cover supported functions in both interpreter and native backend.
- Direct runtime access to a compile-time-only binding is rejected.
- Recursive or otherwise nonterminating evaluation is bounded by the configured execution budget and reports a recoverable diagnostic.

The criterion "Unsupported compiler intrinsics or external capabilities are rejected rather than accessing host resources implicitly" moved to Milestone 3 ([decision 0011 §7](../decisions/0011-execution-policy.md#7-roadmap-amendment), approved by the project owner), now [Milestone 3a](#51-milestone-3a--injection-transactions-and-the-capability-gate) ([decision 0012](../decisions/0012-milestone-3-slices.md)).

No JIT or separate bytecode format is required. Full virtual memory semantics need only grow with supported BIR operations.

## 5. Milestone 3 — Metaprogramming proof of concept

**Goal:** Generate, inspect and modify declarations at compile time and subsequently compile the resulting program.

Milestone 3 is split into three slices, 3a, 3b and 3c ([decision 0012](../decisions/0012-milestone-3-slices.md), amending this section). Every former deliverable and acceptance criterion of this section belongs to exactly one slice, or is split between slices as noted; the criteria keep their texts. The former section is mapped to the slices in decision 0012 §2–§4.

Milestone 3a.1 ([§5.1.1](#511-milestone-3a1--first-output), [decision 0017](../decisions/0017-first-output-slice.md)) is inserted after 3a. It is not part of metaprogramming: it makes the first program with visible output possible, through function parameters and calls of C functions. It is placed here because it needs nothing from 3b and 3c, and Milestones 3b and 3c keep their names and section numbers. Milestone 3a.2 ([§5.1.2](#512-milestone-3a2--editor-integration), [decision 0018](../decisions/0018-editor-integration.md)) follows 3a.1. It is tooling, not metaprogramming: a VS Code extension that makes the language usable from an editor. Milestone 3b ([§5.2](#52-milestone-3b--types-as-values-reflection-classes-and-factories)) is planned in [decision 0019](../decisions/0019-milestone-3b-plan.md). Milestone 3c ([§5.3](#53-milestone-3c--modules-imports-hooks-the-scheduler-and-ide-features)) is planned in [decision 0024](../decisions/0024-milestone-3c-plan.md) (*accepted* 2026-12-25) and split into three sequential sub-slices, 3c.1–3c.3.

### 5.1 Milestone 3a — Injection, transactions and the capability gate

**Goal:** Inject declarations at compile time into the same file inside an AST transaction that can be rolled back, and compile and run the resulting program natively. External capabilities requested by compile-time code are granted or denied explicitly.

#### Deliverables

- Compile-time blocks among the declarations of a file, with expression statements and a minimal unit type (added by [decision 0012](../decisions/0012-milestone-3-slices.md#2-deliverables)).
- Token sequence construction and `inject(...)` using the originating compile-time call site.
- Stable AST IDs, provenance, capability-checked edits and transactions with rollback. Edit capabilities tied to module ownership follow in [Milestone 3c](#53-milestone-3c--modules-imports-hooks-the-scheduler-and-ide-features).
- Revision-aware semantic database: a transactional view, with conservative invalidation. Declaration-level dependency tracking follows in Milestone 3c.
- A capability gate in the compiler host interface: granted and denied capabilities, with diagnostics (moved from Milestone 2, [decision 0011 §7](../decisions/0011-execution-policy.md#7-roadmap-amendment)).

#### Acceptance criteria

- A compile-time block injects a function; a later declaration resolves and calls it, and the generated native program runs correctly.
- A helper invoked by a compile-time block injects at that originating call site.
- A rename or move preserves AST node identity. Replacement receives a distinct identity and detaches the original node.
- A semantic query sees modifications within an active transaction. A temporary semantic inconsistency is recoverable; an uncaught execution error rolls back changes and retains the original subtree for tooling.
- Queries after rollback or commit cannot return stale results from the wrong revision or transaction.
- Unsupported compiler intrinsics or external capabilities are rejected rather than accessing host resources implicitly; a test shows that the interpreter has no path to host resources other than through the host interface (moved from Milestone 2).

The identity criterion (rename, move, replacement) is validated at the level of the AST store's API. A source-level edit API (rename and replace from compile-time code) was planned with reflection in Milestone 3b; it is deferred to [Milestone 4](#6-milestone-4--library-defined-language-extensions), whose library-defined transformations rewrite ASTs from compile-time code, and does not come before Milestone 3c ([decision 0019 §13](../decisions/0019-milestone-3b-plan.md#13-the-source-level-edit-api)). *Planned 2026-12-29* by [decision 0031](../decisions/0031-milestone-4-plan.md#14-deferred-items) (accepted 2026-12-29): the edit API is not part of Milestone 4 either. The guarantee that injections are not replayed is covered by the transaction criteria above.

Define a minimal injection API without treating provisional language spellings as settled.

### 5.1.1 Milestone 3a.1 — First output

**Goal:** Print text from a native program by calling a C library function, with function parameters and declarations of C functions ([decision 0017](../decisions/0017-first-output-slice.md)).

#### Reference program

`examples/hi.bs`:

```text
unsafe extern function putchar(c: I32) ~> I32;

function main() ~> I32 {
    unsafe {
        putchar(72);
        putchar(105);
        putchar(10);
        0
    }
}
```

Expected workflow:

```sh
backseat build examples/hi.bs
./examples/hi
# Hi
echo $?
# 0
```

*Note (accepted 2026-12-27 with [decision 0025 §2](../decisions/0025-modules-imports-and-the-scheduler.md#2-selecting-the-mode), implemented in Milestone 3c.1):* the executable is `examples/hi`, next to the source file (originally `./hi` in the working directory).

#### Deliverables

- Function parameters `name: Type` of every built-in type, with argument checking, at runtime and at compile time.
- Extern declarations `unsafe extern function name(parameters) ~> Type;` of C functions with `I32` (C `int`) parameters and `I32` or `Unit` (C `void`) return types, linked against the C library under their verbatim names.
- `unsafe { … }` blocks as expressions; calls of extern functions require one.
- Rejection of extern calls at compile time when they are evaluated, with the call chain.
- Differential execution that skips programs whose interpretation reaches an extern call and checks their native result, including standard output.
- Formatting, dumps and document symbols for the new syntax (an amendment of [decision 0008](../decisions/0008-formatting-rules.md)).

#### Acceptance criteria

- The reference program builds, prints `Hi` and a line feed, and exits with status 0 on x86-64 Linux; a fixture checks its standard output.
- Functions with parameters are called at runtime and at compile time with the same results (differential tests); wrong argument counts and types, duplicate parameters and a parameter used in a compile-time context produce diagnostics.
- An extern declaration without `unsafe` and a call of an extern function outside an unsafe context are rejected.
- A call of an extern function at compile time is rejected with a diagnostic that shows the call chain; the interpreter still has no path to host resources other than the host interface.
- Differential execution treats a program whose interpretation stops at an extern call as not applicable and checks its native result.
- The formatter, the dumps and the language server's document symbols support the new syntax; formatting stays idempotent.

#### Explicitly out of scope

Strings, pointers, C types other than `int` and `void`, variadic functions such as `printf`, character literals, user-defined unsafe functions, output at compile time, C header import, and a standard library or prelude.

### 5.1.2 Milestone 3a.2 — Editor integration

**Goal:** Write, format, build and run Backseat programs in VS Code through an extension that starts the language server ([decision 0018](../decisions/0018-editor-integration.md)).

#### Deliverables

- A VS Code extension in `editors/vscode/` that registers the language `backseat` for `*.bs` and starts `backseat lsp`, with the setting `backseat.server.path` (default `backseat` on the `PATH`), packaged as a local `.vsix`.
- Document formatting through the language server with `backseat-fmt`, on demand.
- Syntax highlighting with a TextMate grammar, including the contents of token sequences and the built-in types and functions.
- A command "Backseat: Build and Run" that builds the current file and runs it in a terminal.
- Node.js in the Nix environment and a CI job that lints, tests, compiles and packages the extension.

#### Acceptance criteria

- The extension is built and packaged as a `.vsix` from `editors/vscode/` inside the Nix environment, installs into VS Code and starts `backseat lsp` when a `*.bs` file is opened.
- Syntax diagnostics and document symbols of `examples/hi.bs` and of a file with a syntax error appear in VS Code.
- "Format Document" formats a `*.bs` file through the server with the result of `backseat fmt`, also when the file has syntax errors; a formatted file yields no edit.
- Keywords, literals, comments, built-in names and the contents of token sequences are highlighted; grammar tests cover every scope of the grammar.
- The command "Backseat: Build and Run" prints `Hi` for `examples/hi.bs` in a VS Code terminal.
- A missing or wrong `backseat.server.path` produces an error message in VS Code, not a silent failure.
- CI lints, tests, compiles and packages the extension on every pull request.

#### Explicitly out of scope

Publishing to the VS Code Marketplace or Open VSX ([#277](https://github.com/mgerhold/backseat/issues/277)), bundled binaries, other editors, semantic tokens, hover and navigation (Milestone 3c), range formatting, format-on-save by default, a debugger, and platforms other than x86-64 Linux.

### 5.2 Milestone 3b — Types as values, reflection, classes and factories

**Goal:** Inspect and generate declarations through compile-time type values and reflection, and create nominal types with type factories ([decision 0019](../decisions/0019-milestone-3b-plan.md)).

#### Reference program

`examples/reflect.bs`:

```text
class Point {
    x: I32;

    comptime {
        inject(`{ function seen() ~> I32 { $(field_count(Self)) } }`);
    }

    y: I32;
}

function main() ~> I32 {
    Point::seen()
}
```

The compile-time block sees the field `x`, which is written before it, but not `y`, so `field_count(Self)` is 1. The block splices that value into the static function `seen`, which it injects into `Point`. Expected workflow:

```sh
backseat build examples/reflect.bs
./examples/reflect
echo $?
# 1
```

Companion fixtures cover the module half of the first criterion below (a block observes a class injected by an earlier block), fresh identity (`same_type(Box(I32), Box(I32))` is 0), sharing (with `Memoize(Box)` it is 1) and identity kept when an evaluation that created a type runs again after an injection ([decision 0019 §14](../decisions/0019-milestone-3b-plan.md#14-reference-program-and-companion-fixtures)).

#### Deliverables

- First-class compile-time type values and basic reflection handles. In 3b: the built-in type `Type`, type names as compile-time values of type `Type`, and a small fixed set of reflection intrinsics (`field_count`, `FieldType`, `field_name`, `same_type`) instead of a handle hierarchy.
- Minimal type factory support preserving fresh nominal identity; explicit sharing/memoization tested once a minimal facility exists. In 3b: compile-time-only functions that return an anonymous `class { … }`, type positions that accept names and compile-time calls (each call its own invocation), the built-in intrinsic `Memoize(F)` keyed by its arguments, and the creation of a fresh type as an action logged per evaluation site and occurrence, so that re-analysis reuses the type.
- Partial declaration reflection sufficient to validate the design. In 3b: classes with fields, class-level compile-time blocks and static functions, but no instances; injection into a class; a class built sequentially (a block sees the members written before it and earlier injections), while a module-level block sees all written declarations and earlier injections. Minimal class/module lifecycle hooks follow in Milestone 3c.
- Splicing of compile-time values into token sequences with `$(…)` (provisional spelling).
- Static calls `Point::seen()`; static functions lowered as ordinary functions with generated symbol names; no class values in native code.
- The naming convention enforced as an error for both halves: types and type-producing functions uppercase, other functions, parameters, bindings and fields lowercase.
- Formatting, dumps, document symbols and syntax highlighting for the new syntax.

#### Acceptance criteria

- Reflection observes the declarations introduced so far in a partially constructed class or module.
- Independent factory invocations yield distinct nominal types unless sharing was explicitly requested; invalidation does not accidentally change identity or replay observable actions within the same evaluation.
- The reference program builds and exits with status 1 on x86-64 Linux; the interpreter gives the same result.
- A compile-time block in a class does not see the members written after it; a module-level block sees a class injected by an earlier block, and a class injected only by a later block is an unresolved name with a note.
- Two factory calls with the same arguments yield two types, and two calls of `Memoize(F)` with equal arguments yield one type; a type created by an evaluation keeps its identity when the evaluation runs again after an injection, and a memoized result is not recomputed.
- Static functions are called at runtime and at compile time with the same results; no class value reaches LLVM.
- An out-of-range field index, a value that cannot be spliced, a class used as a value type, a path to a missing static function, a value that cannot be memoized, a name that violates the naming convention and a compile-time-only operation reachable at runtime produce diagnostics.
- The formatter, the dumps, the language server's document symbols and the TextMate grammar support the new syntax; formatting stays idempotent.

The criterion on partially constructed declarations covers a class and the single-file module; multi-file modules add nothing new to it.

Define a minimal reflection API without treating provisional language spellings as settled.

#### Explicitly out of scope

Instances and class values (construction, field access, initialization; Milestone 5), methods with receivers, `Bool` and operators, the reflection handle hierarchy (`MetaInfo`, `ClassInfo`, `FieldInfo`), `reflect`, `TypeOf` and `ReturnTypeOf`, the source-level edit API (Milestone 4), `std` paths such as `std::comptime::memoize`, universal function call syntax ([#316](https://github.com/mgerhold/backseat/issues/316)), lifecycle hooks and modules (Milestone 3c), hygiene (Milestone 4), inheritance, concepts and access modifiers.

### 5.3 Milestone 3c — Modules, imports, hooks, the scheduler and IDE features

**Goal:** Process programs of several files with modules, imports, initialization and lifecycle hooks under a sequential declaration scheduler with declaration-level dependency tracking, and support generated declarations in the IDE.

*Completed* 2026-12-28: its three sub-slices are implemented and validated, 3c.1 by [#394](https://github.com/mgerhold/backseat/issues/394), 3c.2 by [#406](https://github.com/mgerhold/backseat/issues/406) and 3c.3 by [#414](https://github.com/mgerhold/backseat/issues/414); the evidence for every acceptance criterion and the milestone's definition of done is recorded on the epic [#384](https://github.com/mgerhold/backseat/issues/384).

#### Deliverables

- File-based module discovery, imports, initialization, lifecycle state, sequential declaration scheduling and declaration-level dependency tracking.
- Dependency invalidation of the revision-aware semantic database based on declaration-level dependency tracking (the transactional view and conservative invalidation are part of Milestone 3a).
- Edit capabilities tied to module ownership (capability-checked edits are part of Milestone 3a).
- Minimal class/module lifecycle hooks sufficient to validate the design (partial declaration reflection is part of Milestone 3b).
- Basic IDE navigation/hover for supported declarations, including source provenance of generated declarations where feasible.

#### Acceptance criteria

- Legal circular imports are accepted in the supported subset; an actual circular compile-time dependency produces a diagnostic with the dependency chain.
- Module initialization precedes ordinary processing and hooks execute in registration order for future events only.
- IDE analysis can cancel or report a blocked evaluation without hanging or silently granting external permissions.

Before implementing the complete scheduler, specify the minimum cross-module declaration visibility and checkpoint rules required by these examples. Milestone 3a fixes only the order of compile-time blocks within one file ([#199](https://github.com/mgerhold/backseat/issues/199)).

*Planned 2026-12-24* by [decision 0024](../decisions/0024-milestone-3c-plan.md) ([#364](https://github.com/mgerhold/backseat/issues/364); *accepted* 2026-12-25): Milestone 3c is split into three sequential sub-slices, each validated by one of the criteria above with its own fixtures: 3c.1 ([§5.3.1](#531-milestone-3c1--modules-imports-and-the-scheduler)) by the first, 3c.2 ([§5.3.2](#532-milestone-3c2--initialization-hooks-and-lifecycle)) by the second, 3c.3 ([§5.3.3](#533-milestone-3c3--dependency-tracking-and-the-ide)) by the third. The deliverables above are refined there; the criteria keep their texts. The minimum cross-module visibility rule is "finalize on demand" ([decision 0024 §7](../decisions/0024-milestone-3c-plan.md#7-cross-module-construction)). Edit capabilities tied to module ownership are an implicit rule of the host in 3c, without capability values ([decision 0024 §10](../decisions/0024-milestone-3c-plan.md#10-edit-ownership)).

#### Reference program

A project of four files plus a project file (spellings provisional; the project file's name and format are decided by record 0025):

```text
// main.bs
import shapes::Point;

function main() ~> I32 {
    Point::fields()
}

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

// census.bs
import shapes::Point;

export function count() ~> I32 {
    Point::fields()
}

// derive.bs
export function add_tag(T: Type) ~> Unit {
    inject(`{ tag: I32; }`);
}

export function add_fields(T: Type) ~> Unit {
    inject(`{ function fields() ~> I32 { $(field_count(T)) } }`);
}
```

`shapes` and `census` import each other, a legal circular import. The initialization of `shapes` registers two hooks for its classes before any module is constructed. When `Point` is complete, `add_tag` injects the field `tag`, and `add_fields` then sees three fields and injects `fields`, which returns 3. The program exits with status 3; with the two registrations swapped it exits with 2 ([decision 0024 §14](../decisions/0024-milestone-3c-plan.md#14-reference-program-and-companion-fixtures)). It is validated with Milestone 3c.2; Milestone 3c.3 validates hover and go-to-definition on it.

### 5.3.1 Milestone 3c.1 — Modules, imports and the scheduler

**Goal:** Compile and run a program of several files, each a module, with imports, exports and qualified paths, constructed module by module under a deterministic scheduler that finalizes a module on demand and diagnoses a circular compile-time dependency across modules with its chain ([decision 0024 §1](../decisions/0024-milestone-3c-plan.md#1-roadmap-sub-slices-and-records)).

*Implemented* by #386–#393 and *validated* by [#394](https://github.com/mgerhold/backseat/issues/394) (2026-12-27): every acceptance criterion below is covered by a test, a fixture in `tests/modules/` or a recorded manual check in VS Code; the example project [`examples/modules/`](../../examples/modules/) builds and exits with status 3.

#### Deliverables

- A project file that marks the root of a project; every `.bs` file below it is a module, named by its path; a single file passed to the compiler is an implicit root without imports. *Accepted 2026-12-27 with [decision 0025](../decisions/0025-modules-imports-and-the-scheduler.md#3-the-module-tree):* the project file is `project.bs`, and the modules are the `.bs` files below `src/`.
- Single-name imports (`import shapes::Point;`) and qualified paths absolute from the root (`shapes::Point::seen()`); `export` on functions, classes and extern functions.
- Multi-file input through the driver, the CLI, the semantic database and the diagnostics renderer; a convention for multi-file fixtures.
- Module lifecycle states (NotStarted, Processing, Finalized), construction module by module, finalize on demand and a diagnostic for a circular compile-time dependency across modules.
- Module-qualified symbols in one LLVM module.
- Formatting, dumps, document symbols and syntax highlighting for the new syntax.

#### Acceptance criteria

- Legal circular imports are accepted in the supported subset; an actual circular compile-time dependency produces a diagnostic with the dependency chain.
- A project of several files with a legal circular import builds and exits with the expected status on x86-64 Linux; the interpreter gives the same result.
- A circular compile-time dependency between two modules produces one diagnostic whose chain names the blocks and modules involved; the compiler does not hang.
- A block that uses a declaration of another module sees that module finalized, including what its blocks injected.
- The examples of the repository still build as single files with unchanged results; an import in a single-file program is rejected.
- A missing module, a missing or unexported name, a conflicting import and an unsupported import form produce diagnostics.
- The formatter, the dumps, the language server's document symbols and the TextMate grammar support the new syntax; formatting stays idempotent.

#### Explicitly out of scope

Glob imports, aliases, relative paths and re-exports; restrictions on which modules may import a module (a later, accepted breaking change); member access control (`public`, `protected`, `private` stay unsupported until instances, a later, accepted breaking change); module-level and exported `comptime let`; separate compilation and parallel module processing; a standard library.

### 5.3.2 Milestone 3c.2 — Initialization, hooks and lifecycle

**Goal:** Register lifecycle hooks during module initialization and in module-level blocks, and let a hook complete a class of its module before other code sees the class as complete ([decision 0024 §8–§10](../decisions/0024-milestone-3c-plan.md#8-initialization)).

*Implemented* by #401–#405 and *validated* by [#406](https://github.com/mgerhold/backseat/issues/406) (2026-12-28): every acceptance criterion below is covered by a test, a fixture in `tests/hooks/` or a recorded manual check in VS Code; the reference program [`examples/shapes_demo/`](../../examples/shapes_demo/) builds and exits with status 3, and with status 2 when its registrations are swapped.

#### Deliverables

- At most one `init { … }` per module (provisional spelling); all initializations run before any module is constructed, in a fixed order, and may only register hooks: no injection, no capabilities. *Accepted 2026-12-27 with [decision 0026](../decisions/0026-initialization-hooks-and-edit-ownership.md#2-what-an-initialization-contains):* `init` stands directly after the imports and contains only registration statements, checked statically before construction; nothing in it runs.
- One lifecycle event, "class complete", raised after a class's written members and blocks; handlers `(T: Type) ~> Unit` registered in `init` and in module-level blocks for the module's own classes, run in registration order, each in its own transaction, and may inject members into the class.
- Edit ownership as a rule of the host: a block edits only its own module, a hook only the module that registered it; Finalized modules reject edits.
- Provenance of members injected by hooks.
- The reference program and its companion fixtures; formatting, dumps, document symbols and syntax highlighting for the new syntax.

#### Acceptance criteria

- Module initialization precedes ordinary processing and hooks execute in registration order for future events only.
- The reference program builds and exits with status 3 on x86-64 Linux, and with status 2 when its two registrations are swapped; the interpreter gives the same results.
- A hook registered by a module-level block applies to the classes after the block, not to those before it.
- Every initialization runs exactly once, before any block or hook, in the fixed order, independent of the order in which the files were discovered.
- An injection or a capability request in an initialization, a registration outside an initialization or a module-level block, and a handler with the wrong signature produce diagnostics.
- The formatter, the dumps, the language server's document symbols and the TextMate grammar support the new syntax.

#### Explicitly out of scope

Other lifecycle events (module events, member events), hooks for classes of other modules, capability values for edits (Milestones 4 and 5), the source-level edit API (Milestone 4).

### 5.3.3 Milestone 3c.3 — Dependency tracking and the IDE

**Goal:** Track semantic dependencies per declaration within an input revision, and analyze projects in the language server on a worker thread that the next edit cancels, with semantic diagnostics, hover and go-to-definition across files and into generated code ([decision 0024 §11–§12](../decisions/0024-milestone-3c-plan.md#11-dependency-tracking)).

*Implemented* by #408–#413 and #461 and *validated* by [#414](https://github.com/mgerhold/backseat/issues/414) (2026-12-28): every acceptance criterion below is covered by a test of `backseat-sema`, `backseat-ide`, `backseat-lsp` or `backseat-cli`, by a scripted session with the built `backseat lsp` on a copy of the reference program [`examples/shapes_demo/`](../../examples/shapes_demo/) (`crates/backseat-cli/tests/lsp_session.rs`), or by a recorded manual check in VS Code; the differential test over every fixture and example shows that dependency tracking changes no result.

#### Deliverables

- Declaration-level dependency tracking within one input revision, including negative lookups; an injection, commit or rollback discards only the dependent results. Any change of the input still rebuilds the whole program.
- A semantic language server: projects and single files, open documents overriding the files on disk, analysis on a worker thread canceled by the next edit, semantic diagnostics, hover (kind, signature, provenance) and go-to-definition across files and into injected code; no capability is ever granted.

#### Acceptance criteria

- IDE analysis can cancel or report a blocked evaluation without hanging or silently granting external permissions.
- After an injection, the results of declarations that do not depend on it are reused, and a result that depended on the absence of a name is recomputed when the name is injected.
- An edit during a long analysis cancels it; the server keeps answering and publishes the diagnostics of the new version.
- A compile-time read of an environment variable in the language server is reported as denied.
- Hover and go-to-definition work across the files of the reference program and on members that its hooks injected; semantic diagnostics are published for every file of a project.

#### Explicitly out of scope

Reuse of analysis results across input revisions (a replay policy for reads and creations), completion, semantic tokens, persistent caches, and the deferred items of [decision 0024 §13](../decisions/0024-milestone-3c-plan.md#13-deferred-items) (parameter-dependent paths, factory composition, nested classes, compile-time I/O).

*Accepted 2026-12-27* by [decision 0028](../decisions/0028-ide-semantic-services.md) ([#395](https://github.com/mgerhold/backseat/issues/395)): the deliverables also include quick fixes that add imports, the CLI command `backseat run` and the extension's Build and Run for projects through it; the criterion on `E0045` is tested as "the server reports `E0045` even when the variable is set in its process environment, and nothing can grant it". Find references, rename and the other services of [decision 0028 §17](../decisions/0028-ide-semantic-services.md#17-out-of-scope) are out of scope as well.

*Accepted 2026-12-27* by [decision 0029](../decisions/0029-parameter-dependent-paths.md) ([#359](https://github.com/mgerhold/backseat/issues/359)): parameter-dependent paths and factory composition are decided by that record and stay out of 3c; they are implemented in their own slice after Milestone 3c ([§5.4](#54-parameter-dependent-paths-after-milestone-3c)).

### 5.4 Parameter-dependent paths (after Milestone 3c)

*Accepted 2026-12-27* by [decision 0029](../decisions/0029-parameter-dependent-paths.md) ([#359](https://github.com/mgerhold/backseat/issues/359)); a slice of its own after Milestone 3c and before Milestone 4, without a milestone number (it gets a GitHub milestone when its tasks are created) and with no criterion of 3c ([decision 0029 §16](../decisions/0029-parameter-dependent-paths.md#16-slice-plan)).

*Completed* 2026-12-29: implemented by [#430](https://github.com/mgerhold/backseat/issues/430) (the BIR forms) and [#431](https://github.com/mgerhold/backseat/issues/431) (two-phase checking), with the follow-up [#470](https://github.com/mgerhold/backseat/issues/470) (stack growth for nested compile-time evaluations); the evidence for every acceptance criterion, including the manual VS Code checks, is recorded on the story [#432](https://github.com/mgerhold/backseat/issues/432).

**Goal:** Let compile-time-only functions call the static functions of their type arguments (`T::Make()`), in every position, by checking once what does not depend on the argument and checking the rest each time the function runs ([decision 0029](../decisions/0029-parameter-dependent-paths.md)).

#### Deliverables

- A per-call IR type, the terminator `PathCall` and the instruction `Check` in BIR, with validation, dumps and codegen traps; the host lookup of a static function; program errors for mismatches at these two forms only.
- Two-phase checking in `backseat-sema`: the type "known per call", check points, lowering, per-call diagnostics with the static codes and call-stack labels, `Memoize` and creations, the naming convention for bindings, hover; rule 39 removed except for the anonymous `Self` in field types and headers.
- Lookups into other modules as requests (cycles as `E0041`), dependency records of lookups ([decision 0027](../decisions/0027-dependency-tracking-and-invalidation.md)), and `T::f()` in hook handlers.

Two tasks, in order: IR and interpreter; two-phase checking in sema, including lookups into other modules, the dependency records of lookups and hook handlers (needs the scheduler, [#390](https://github.com/mgerhold/backseat/issues/390), and dependency tracking, [#408](https://github.com/mgerhold/backseat/issues/408); owner, 2026-12-27).

#### Acceptance criteria

- Factory composition works: a factory may call the static functions of its type argument in every position (`~> Type { T::Make() }`, `class { inner: T::Make(); }`, chains, arguments, statements).
- Errors that do not depend on the argument are reported once, also in a factory that is never called.
- Each failing call reports the static code at the use site, with a label naming what was found and the call-stack labels; a hook run reports one diagnostic per class.

#### Explicitly out of scope

Dependent signatures (`~> T::Make()` in a header), lookups on a type that is still being created, per-call hover of the called function, and operators, field access and methods on values known per call.

### 5.5 Distributable compiler (after Milestone 3c.1)

*Accepted 2026-12-27* by [decision 0030](../decisions/0030-distributable-compiler.md) ([#361](https://github.com/mgerhold/backseat/issues/361)); a slice of its own after Milestone 3c.1 and in parallel with 3c.2, without a milestone number (it gets a GitHub milestone when its tasks are created) and with no criterion of 3c ([decision 0030 §11](../decisions/0030-distributable-compiler.md#11-scheduling), [§13](../decisions/0030-distributable-compiler.md#13-slice-plan)).

*Completed* 2026-12-28: release [v0.1.0](https://github.com/mgerhold/backseat/releases/tag/v0.1.0) was built by the release workflow and verified on a plain `debian:12` system; the evidence for every acceptance criterion is recorded on the story [#439](https://github.com/mgerhold/backseat/issues/439).

**Goal:** Release `backseat` as one archive that runs on any x86-64 Linux system and builds executables for the default target without Nix, LLVM, LLD or musl on the system ([decision 0030](../decisions/0030-distributable-compiler.md)).

#### Deliverables

- A flake output `backseat-dist`: a fully static musl `backseat` with static LLVM (`pkgsStatic`), a static `ld.lld`, musl's startup files and `libc.a`, `LICENSE` and a generated `THIRD-PARTY-NOTICES`, packed reproducibly as `backseat-<version>-x86_64-unknown-linux-musl.tar.gz`; a binary cache for the static LLVM build.
- The driver's lookup: for LLD and the musl directory, the variable if set, then the bundled file relative to the `backseat` binary, then `ld.lld` on `PATH`; `E0032` (the linker cannot be run, or a part of the toolchain that linking needs is not configured) of the musl target gains "or reinstall backseat".
- A release workflow on tags `v<version>` with version and changelog checks, a root `CHANGELOG.md`, the archive and a `.sha256` file; a smoke test in a plain `debian:12` container.

Three tasks: the static build, with a go/no-go result (first); the lookup and its hint (independent, may start at once); the release (after go and the lookup).

#### Acceptance criteria

- A release archive built by CI from a `v<version>` tag, unpacked on a plain `debian:12` system without Nix, LLVM or musl, builds `examples/hi.bs` into an executable that prints `Hi`.
- `bin/backseat`, the bundled `ld.lld` and the built executable have no program interpreter, no `NEEDED` library and no `RUNPATH`.
- The archive carries the license notices of everything it contains.
- In the dev shell, `backseat build` behaves as before: the variables win over an installation.

#### Explicitly out of scope

Other hosts (aarch64 Linux, macOS, Windows), bundling anything for the gnu target, LLD in process, compiler-rt builtins, the extension's "Install compiler" command, and package-manager packages.

## 6. Milestone 4 — Library-defined language extensions

**Goal:** Implement at least one meaningful language convenience in Backseat itself rather than hardcoding it in Rust.

### Deliverables

- Declarative operator syntax metadata and explicit activation/prelude handling.
- Staged parsing with module-specific operator environments and configurable Pratt expression parsing.
- One library-defined operator with semantic transformation; preferably also one pattern or attribute transformation.
- Minimal `core` library and initial compiler-recognized intrinsics needed for the example.
- Formatter and editor integration using the operator environment without executing arbitrary user code.
- Explicit handling of injection-site names and generation-site bound identifiers in the supported subset.

### Acceptance criteria

- An activated library operator parses according to its declared precedence, associativity and fixity.
- A generated expression can use that operator, and semantic transformation produces valid checked BIR.
- An inactive or conflicting operator is diagnosed appropriately. Attempts to modify module grammar after the early parsing phase are rejected.
- The formatter preserves operator grouping and remains idempotent without executing arbitrary code.
- A representative library transformation can be traced to its source and diagnosed when invalid.
- The example is implemented through the intended extension mechanism, with any necessary compiler intrinsic narrowly documented.

The full operator/pattern ecosystem is not required. Once milestones 3–4 provide representative transactional and identity-sensitive examples, evaluate Salsa against them. Document the result of that evaluation before adopting it.

*Planned 2026-12-29* by [decision 0031](../decisions/0031-milestone-4-plan.md) ([#475](https://github.com/mgerhold/backseat/issues/475); *accepted* 2026-12-29): Milestone 4 is one slice without sub-slices, validated once at the end; interim states between its tasks are "not supported yet" (`E0023`). The criteria above are numbered **C12–C17** in their order, after decision 0012's C1–C11, and keep their texts. The deliverables are refined below; the operator mechanism and the example convenience are decided in [decision 0031 §2–§13](../decisions/0031-milestone-4-plan.md#2-tokenization), and the details in five topic records, 0032–0036 ([decision 0031 §19](../decisions/0031-milestone-4-plan.md#19-topic-records)). All spellings below are provisional.

### Reference program

The project [`examples/operators/`](../../examples/operators/), with `project.bs` holding `project operators;`, in the final spellings of decisions 0033 §10 (`import digits::operator <>;`) and 0036 §3 (the attribute before `export`, on its own line), and formatted by `backseat fmt`, which lays out literals that hold declarations on several lines ([decision 0008 §4](../decisions/0008-formatting-rules.md#4-function-declarations-and-bodies)):

```text
// src/main.bs
import digits::operator <>;
import shapes::Point;

function double(x: I32) ~> I32 {
    x * 2
}

function main() ~> I32 {
    Point::fields() <> Point::sum() * (1 + 1) + -10 |> double
}

// src/digits.bs
export precedence Joining above Additive below Multiplicative;

export infix operator <> (Joining, left) = join;

function join(lhs: TokenSequence, rhs: TokenSequence) ~> TokenSequence {
    `{ #combine($(lhs), $(rhs)) }`
}

function combine(high: I32, low: I32) ~> I32 {
    high * 10 + low
}

// src/shapes.bs
[[derive::add_fields]]
export class Point {
    x: I32;
    y: I32;

    comptime {
        inject(`{
            function sum() ~> I32 {
                $(field_count(Self)) + 1
            }
        }`);
    }
}

// src/derive.bs
export function add_fields(T: Type) ~> Unit {
    inject(`{
        function fields() ~> I32 {
            $(field_count(T))
        }
    }`);
}
```

`core`'s prelude provides `+`, `-`, `*`, prefix `-` and `|>` with their precedence groups. `digits` declares the operator `<>` in its own group between `Additive` and `Multiplicative`; its transformer binds the helper `combine`, which is not exported, where the literal is written. The block in `Point` injects code that uses `+`, parsed with `shapes`' operators, so `sum` returns 3; the attribute runs `add_fields` when `Point` is complete, so `fields` returns 2. `main` computes `((2 <> (3 * 2)) + -10) |> double`, that is `double(26 + -10)`: the program exits with status **32** on x86-64 Linux, and the interpreter gives the same result ([decision 0031 §15](../decisions/0031-milestone-4-plan.md#15-reference-program-and-companion-fixtures)). Companion fixtures cover each criterion: precedence, associativity and fixity; unrelated groups; an inactive operator and a conflicting import; an operator declaration in injected code; formatter grouping and idempotence; an invalid transformer output with its trace; hygiene against a shadowing name; overflow at compile time and at runtime. *Added 2027-01-02* by [#500](https://github.com/mgerhold/backseat/issues/500): the example and its fixture copy `tests/operators/reference/`, and the companion fixtures listed in [development §7.1](development.md#71-fixture-conventions).

### Refined deliverables

- Tokenization by maximal runs of symbol characters, independent of the active operators; the fixed multi-character tokens and the reserved hygiene marker first; "add a space" for adjacent operators.
- Built-in calls, paths and grouping parentheses; infix and prefix library operators in the Pratt parser, with named precedence groups ordered relative to each other.
- Operator and precedence declarations in any module, exported and imported like other declarations; a default prelude that activates `core`'s operators, explicit operator imports and a directive to opt out of the prelude; each module's operator set built syntactically from its preamble, the prelude and the imported modules' declarations.
- `core` in `library/core/`, embedded in the compiler and mounted as the module root `core`, also in single-file mode; `core` a reserved module name.
- Checked `I32` arithmetic (`+`, `-`, `*`, prefix `-`) over narrow intrinsics that the interpreter and native code implement (overflow: a program error at compile time, a trap at runtime), and the pipeline `x |> f`.
- Transformer functions that receive the operands as token sequences, each spliced as one unit, and return the replacement; expansion per use under the budgets, without capabilities and without `inject`; a provenance kind and traces for expansions.
- Generated code parsed with the insertion site's operators; operator, precedence and prelude declarations in generated code rejected.
- Bound names: a marker on a name inside a token-sequence literal binds it where the literal is written.
- Attributes `[[path]]` before `class`, run as "class complete" handlers before the registered hooks.
- `backseat fmt` and the language server's syntax services with project operator sets; formatting that keeps parentheses; dumps, document symbols and the TextMate grammar for the new syntax.
- An evaluation of Salsa against the examples of Milestones 3 and 4, recorded in a decision record.

### Refined acceptance criteria

- C12–C17, as above.
- The reference program exits with status 32 on x86-64 Linux; the interpreter gives the same result.
- The precedence, associativity and fixity fixtures give their exit statuses; operators of unrelated groups mixed without parentheses are diagnosed.
- Injected code and transformer output use the operators of the insertion site, and their checked BIR is valid.
- An inactive operator, a conflicting import and an operator, precedence or prelude declaration in generated code are diagnosed.
- The formatter keeps parentheses and grouping, is idempotent, and formats a project without running a transformer.
- An invalid transformer output is diagnosed in the transformer's literal, with labels at the operator's use and declaration.
- `core`'s operators are declared in `library/core/` and expand through transformers; the arithmetic intrinsics are the only new intrinsics and are documented.
- A bound name refers to its declaration where the literal is written, also when the insertion site declares the same name.
- Overflow is a program error at compile time and a trap at runtime.
- The formatter, the dumps, the language server's document symbols and syntax services and the TextMate grammar support the new syntax.
- The result of the Salsa evaluation is recorded.

### Tasks

Thirteen tasks along their dependencies ([decision 0031 §20](../decisions/0031-milestone-4-plan.md#20-task-plan)): tokenization; the expression parser with grouping parentheses and operator entries; operator and precedence declarations with the module operator sets and the prelude; mounting `core`; the arithmetic intrinsics; hygiene; transformers and expansion; `core`'s operators; attributes; the formatter and the editor; the reference program and its fixtures; the Salsa evaluation; and the validation, which also does the manual checks in VS Code. Mounting `core` and the arithmetic intrinsics can start at once; hygiene and attributes need only tokenization.

*Accepted 2026-12-29* by [decision 0036](../decisions/0036-attributes.md#18-tasks-and-interim-states) ([#483](https://github.com/mgerhold/backseat/issues/483)): attributes need no lexer change, so their syntax part (task 9a) can start at once and comes before mounting `core` ([decision 0033 §3](../decisions/0033-core-library-and-prelude.md#3-intrinsic-declarations)); class handlers (task 9b) follow it.

*Proposed 2027-01-02* by [decision 0037](../decisions/0037-salsa-evaluation.md) ([#501](https://github.com/mgerhold/backseat/issues/501)): the Salsa evaluation (task 12) is recorded: a written comparison backed by spikes against salsa 0.29.0 on the unmerged branch `501-salsa-spikes`; the result is not to adopt Salsa, with triggers for a re-evaluation ([decision 0037 §13](../decisions/0037-salsa-evaluation.md#13-the-result), [§14](../decisions/0037-salsa-evaluation.md#14-re-evaluation)).

### Explicitly out of scope

The source-level edit API, edit capabilities as values, `export` in injected code, library patterns, `Bool` and lazy operators, word operators (`and`, `or`, `not`), postfix library operators (Milestone 5, with the built-in postfix forms for references), third-party prelude bundles, conditional compilation, effect attributes and compile-time I/O (Milestone 6), UFCS and nested classes (Milestone 5), qualified operator uses, non-ASCII operator symbols and the standard library `std` ([decision 0031 §14](../decisions/0031-milestone-4-plan.md#14-deferred-items), [§22](../decisions/0031-milestone-4-plan.md#22-out-of-scope)).

### 6.1 Milestone 4.1 — Everyday programs

*Proposed 2027-01-02* by [decision 0038](../decisions/0038-milestone-4-1-everyday-programs.md) ([#540](https://github.com/mgerhold/backseat/issues/540)).

**Goal:** Make it possible to write, run and try out ordinary small programs, at compile time and at runtime, before the ownership design of Milestone 5.

**Deliverables:** `Bool`, comparisons, `/` and `%`; `let`, `let mutable` and assignment; `if` as an expression, `while` and `loop`; `return`, `break`, `continue` and the type `Never`; word operators, with `and`, `or` and `not` in `core`; string literals for `print`, and `print_i32`; compile-time output as notes, `print_tokens` and `join_names`; formatter and editor support; a release of the compiler and the VS Code extension.

The acceptance criteria C18–C24, the reference program and the tasks are in [decision 0038 §20–§22](../decisions/0038-milestone-4-1-everyday-programs.md#20-reference-program).

**Explicitly out of scope:** `for` and iterators, further integer types, a string type, class values, `match`, compound assignment and effects ([decision 0038 §23](../decisions/0038-milestone-4-1-everyday-programs.md#23-out-of-scope)).

## 7. Milestone 5 — Ownership and borrowing proof

**Goal:** Implement a meaningful memory-safe subset with value-semantic classes and control-flow-sensitive ownership.

Ownership constructs should be anticipated in BIR from milestone 1. This milestone implements the proof rather than introducing ownership semantics for the first time into an incompatible representation.

### Deliverables

- Simple value-semantic classes, local bindings, field access and initialization.
- Destructive moves, explicit copy eligibility and move-path/partial initialization tracking.
- Explicit shared and mutable references, dereference and reborrows.
- Control-flow-sensitive borrow checking with non-lexical lifetimes for the supported subset.
- Deterministic destruction, cleanup elaboration and partial-initialization cleanup.
- Relevant diagnostic spans for move sites, borrow sites, conflicts and last uses.
- Matching interpreter and LLVM behavior for supported ownership operations.

### Acceptance criteria

- A valid move transfers ownership; use-after-move is rejected. Copyable values behave according to their opt-in guarantee; a custom destructor precludes copying.
- Conflicting mutable/shared borrows and references that outlive their referents are rejected.
- A borrow can end at its last relevant use, permitting a later valid conflicting operation. Mutable-to-immutable reborrowing follows the agreed semantics.
- Field moves, reinitialization and partial initialization are checked, including restrictions for immutable objects and custom destructors.
- Destructors and generated cleanup run exactly where required, in reverse initialization order, with no double destruction of moved values.
- Compile-pass and compile-fail tests cover control-flow joins, and execution tests observe deterministic cleanup. Interpreter/native differential tests cover supported cases.

The precise dataflow, lifetime constraint model and cleanup elaboration design must be documented before implementing the full proof. The first ownership slice does not establish support for all of Backseat's safety guarantees or complex inheritance cases.

## 8. Milestone 6 — Language expansion

**Goal:** Expand the validated architecture incrementally toward the language design baseline. This is a sequence of future vertical slices, not one monolithic implementation phase.

Candidate workstreams, with ordering to be refined as prerequisites become clear:

- Richer enums, match and destructuring; `Optional` and `Result`; checked arithmetic and library propagation operators.
- Concepts, conformance, type factories and opaque return identities.
- Multiple inheritance, virtual references, layout, dynamic dispatch and checked casts.
- Effects, permission policies and compile-time library facilities.
- Unsafe pointers, allocation, interior mutability, pinning and runtime integration.
- Closures, library-based async transformation, concurrency and cancellation semantics.
- Broader standard library, tooling, incremental performance and additional target platforms.

Each subsequent slice requires concrete language semantics, positive and negative tests, relevant tooling support, and a documented executable or inspectable example before being considered complete.

## 9. Cross-cutting completion rules

For each slice, keep shared representations and tools aligned. At a minimum, supported syntax should be handled consistently by the compiler, formatter and IDE; compiler errors must remain available as structured diagnostics; unsupported cases must not produce silently incorrect results. New semantic behavior should have focused regression tests and an end-to-end example where appropriate. Design changes must be recorded in the language or architecture documents according to their scope.

No delivery dates or effort estimates are implied by this roadmap. Package management, distribution, optimized builds, production hardening and extensive platform coverage are intentionally outside the initial milestones.

*Accepted 2026-12-27* by [decision 0030](../decisions/0030-distributable-compiler.md) ([#361](https://github.com/mgerhold/backseat/issues/361)): the slice of [§5.5](#55-distributable-compiler-after-milestone-3c1), a release archive of the compiler for x86-64 Linux, is a first, narrow distribution step outside the numbered milestones; the rest of this paragraph stands.
