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
| 4 | Library-defined language extension | Configurable grammar and transformation bootstrap |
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
./answer
echo $?
# 42
```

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

Milestone 3a.1 ([§5.1.1](#511-milestone-3a1--first-output), [decision 0017](../decisions/0017-first-output-slice.md)) is inserted after 3a. It is not part of metaprogramming: it makes the first program with visible output possible, through function parameters and calls of C functions. It is placed here because it needs nothing from 3b and 3c, and Milestones 3b and 3c keep their names and section numbers. Milestone 3a.2 ([§5.1.2](#512-milestone-3a2--editor-integration), [decision 0018](../decisions/0018-editor-integration.md)) follows 3a.1. It is tooling, not metaprogramming: a VS Code extension that makes the language usable from an editor. Milestone 3b ([§5.2](#52-milestone-3b--types-as-values-reflection-classes-and-factories)) is planned in [decision 0019](../decisions/0019-milestone-3b-plan.md).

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

The identity criterion (rename, move, replacement) is validated at the level of the AST store's API. A source-level edit API (rename and replace from compile-time code) was planned with reflection in Milestone 3b; it is deferred to [Milestone 4](#6-milestone-4--library-defined-language-extensions), whose library-defined transformations rewrite ASTs from compile-time code, and does not come before Milestone 3c ([decision 0019 §13](../decisions/0019-milestone-3b-plan.md#13-the-source-level-edit-api)). The guarantee that injections are not replayed is covered by the transaction criteria above.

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
./hi
# Hi
echo $?
# 0
```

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
        inject(`{ function seen() ~> I32 { $(field_count(This)) } }`);
    }

    y: I32;
}

function main() ~> I32 {
    Point::seen()
}
```

The compile-time block sees the field `x`, which is written before it, but not `y`, so `field_count(This)` is 1. The block splices that value into the static function `seen`, which it injects into `Point`. Expected workflow:

```sh
backseat build examples/reflect.bs
./reflect
echo $?
# 1
```

Companion fixtures cover the module half of the first criterion below (a block observes a class injected by an earlier block), fresh identity (`same_type(Box(I32), Box(I32))` is 0), sharing (with `memoize(Box)` it is 1) and identity kept when an evaluation that created a type runs again after an injection ([decision 0019 §14](../decisions/0019-milestone-3b-plan.md#14-reference-program-and-companion-fixtures)).

#### Deliverables

- First-class compile-time type values and basic reflection handles. In 3b: the built-in type `Type`, type names as compile-time values of type `Type`, and a small fixed set of reflection intrinsics (`field_count`, `field_type`, `field_name`, `same_type`) instead of a handle hierarchy.
- Minimal type factory support preserving fresh nominal identity; explicit sharing/memoization tested once a minimal facility exists. In 3b: compile-time-only functions that return an anonymous `class { … }`, type positions that accept names and compile-time calls (each call its own invocation), the built-in intrinsic `memoize(F)` keyed by its arguments, and the creation of a fresh type as an action logged per evaluation site and occurrence, so that re-analysis reuses the type.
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
- Two factory calls with the same arguments yield two types, and two calls of `memoize(F)` with equal arguments yield one type; a type created by an evaluation keeps its identity when the evaluation runs again after an injection, and a memoized result is not recomputed.
- Static functions are called at runtime and at compile time with the same results; no class value reaches LLVM.
- An out-of-range field index, a value that cannot be spliced, a class used as a value type, a path to a missing static function, a value that cannot be memoized, a name that violates the naming convention and a compile-time-only operation reachable at runtime produce diagnostics.
- The formatter, the dumps, the language server's document symbols and the TextMate grammar support the new syntax; formatting stays idempotent.

The criterion on partially constructed declarations covers a class and the single-file module; multi-file modules add nothing new to it.

Define a minimal reflection API without treating provisional language spellings as settled.

#### Explicitly out of scope

Instances and class values (construction, field access, initialization; Milestone 5), methods with receivers, `Bool` and operators, the reflection handle hierarchy (`MetaInfo`, `ClassInfo`, `FieldInfo`), `reflect`, `TypeOf` and `ReturnTypeOf`, the source-level edit API (Milestone 4), `std` paths such as `std::comptime::memoize`, universal function call syntax ([#316](https://github.com/mgerhold/backseat/issues/316)), lifecycle hooks and modules (Milestone 3c), hygiene (Milestone 4), inheritance, concepts and access modifiers.

### 5.3 Milestone 3c — Modules, imports, hooks, the scheduler and IDE features

**Goal:** Process programs of several files with modules, imports, initialization and lifecycle hooks under a sequential declaration scheduler with declaration-level dependency tracking, and support generated declarations in the IDE.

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
