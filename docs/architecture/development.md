# Backseat — Development Guide

**Status:** Initial development baseline; repository layout and conventions are proposals unless identified as agreed  
**Date:** 2026-11-29  
**Related documents:** [Architecture](architecture.md) · [Roadmap](roadmap.md)

## 1. Scope

Backseat's compiler, interpreter, standard library and developer tools are maintained in one repository. The implementation language is Rust, with a Cargo workspace. The agreed development environment uses Nix Flakes and direnv. The initial supported compilation target is x86-64 Linux.

The Milestone 0 setup described in this guide exists in the repository: the Cargo workspace, the pinned Nix flake with direnv integration, CI, the fixture harness and the lint configuration. The exact toolchain versions are recorded in [decision 0001](../decisions/0001-toolchain-versions.md). The Milestone 1 pipeline is implemented as well: the crates of [§2](#2-repository-layout), the commands `check`, `build`, `dump`, `fmt` and `lsp` ([§5](#5-cli-and-developer-facing-tooling)) and the tests of [§7](#7-testing-strategy). The compile-time execution of Milestone 2 is implemented on top of it and validated ([§10](#10-initial-setup-checklist)): the compile-time syntax, the interpreter crate `backseat-interpreter`, compile-time evaluation in `backseat-sema`, the execution policy of the driver API ([§5](#5-cli-and-developer-facing-tooling)), `backseat dump bir --comptime` ([§5.1](#51-inspecting-the-compiler)) and differential execution of the fixtures ([§7.1](#71-fixture-conventions)). The injection, transactions and capability gate of Milestone 3a are implemented and validated as well: compile-time blocks and token sequences in `backseat-syntax` and `backseat-ast`, AST edits with identity and the transaction journal in `backseat-ast`, blocks as scheduled actions, `inject` and the transactional view of the queries in `backseat-sema`, the capability gate and the granted capabilities of the driver API ([§5](#5-cli-and-developer-facing-tooling)), injected declarations in `backseat dump` ([§5.1](#51-inspecting-the-compiler)) and the injection fixtures ([§7.1](#71-fixture-conventions)). The first output of Milestone 3a.1 is implemented and validated as well: parameters, extern declarations and unsafe blocks in `backseat-syntax` and `backseat-ast`, their checks, the parameters at compile time and the refusal of extern calls at compile time in `backseat-sema`, parameter locals and extern functions in the BIR of `backseat-ir`, extern declarations and calls of C functions in `backseat-codegen-llvm`, the differential comparison that is not applicable to a program whose interpretation reaches an extern call ([§7.1](#71-fixture-conventions)), and formatting and document symbols for the new syntax. The editor integration of Milestone 3a.2 is implemented and validated as well ([decision 0018](../decisions/0018-editor-integration.md)): formatting of open documents in `backseat-ide` and `textDocument/formatting` in `backseat-lsp`, Node.js and npm in the development shell ([§4](#4-reproducible-development-environment)), the VS Code extension in `editors/vscode/` (the language `backseat`, the language client with the setting `backseat.server.path`, the restart command, the TextMate grammar and the command "Backseat: Build and Run") and the CI job **VS Code extension** ([§8.1](#81-ci-workflow)). Parts of this guide that describe later milestones (further crates, CLI commands, editor integrations other than VS Code) remain intended designs and are marked as such.

## 2. Repository layout

The proposed target structure is:

```text
backseat/
├── Cargo.toml
├── Cargo.lock
├── LICENSE
├── flake.nix
├── flake.lock
├── .envrc
├── .github/
│   ├── dependabot.yml
│   ├── scripts/
│   └── workflows/
├── crates/
│   ├── backseat-base/
│   ├── backseat-diagnostics/
│   ├── backseat-syntax/
│   ├── backseat-ast/
│   ├── backseat-ir/
│   ├── backseat-sema/
│   ├── backseat-interpreter/
│   ├── backseat-codegen-llvm/
│   ├── backseat-fmt/
│   ├── backseat-lint/
│   ├── backseat-ide/
│   ├── backseat-lsp/
│   ├── backseat-driver/
│   ├── backseat-cli/
│   └── backseat-fixtures/
├── library/
│   ├── core/
│   └── std/
├── editors/
│   └── vscode/
├── tests/
│   ├── syntax/
│   ├── semantics/
│   ├── comptime/
│   ├── inject/
│   ├── ownership/
│   ├── codegen/
│   ├── formatter/
│   ├── ide/
│   └── integration/
├── examples/
├── benchmarks/
└── docs/
    ├── README.md
    ├── SUMMARY.md
    ├── book.toml
    ├── language/
    ├── architecture/
    │   ├── architecture.md
    │   ├── roadmap.md
    │   └── development.md
    └── decisions/
```

This is the intended destination, not a requirement to create fifteen crates immediately. The workspace contains these crates (the repository also has `examples/` and the fixture directories `tests/syntax/`, `tests/semantics/` and `tests/codegen/` from Milestone 1; Milestone 2 added the fixture directory `tests/comptime/` and the examples `comptime-answer.bs` and `comptime-let.bs`; Milestone 3a added the fixture directory `tests/inject/` and the examples `inject-answer.bs` and `inject-helper.bs`; Milestone 3a.1 added the example `hi.bs`; Milestone 3a.2 added the VS Code extension in `editors/vscode/`, an npm package described in its [README](../../editors/vscode/README.md) and in [decision 0018 §2](../decisions/0018-editor-integration.md#2-the-extension)); crates and parts added in Milestones 2, 3a, 3a.1 and 3a.2 are marked as such:

| Crate | State |
| --- | --- |
| `backseat-base` | Source files and source map, spans, line index, the target configuration |
| `backseat-diagnostics` | The structured diagnostic model and its Ariadne renderer |
| `backseat-syntax` | The lexer, the structural parser, the expression stage and the lossless CST of the Milestone 1 grammar ([decision 0005](../decisions/0005-milestone-1-grammar.md)); Milestone 2: the compile-time syntax of [decision 0009](../decisions/0009-compile-time-expressions.md); Milestone 3a: compile-time blocks, expression statements, `unit` and token-sequence literals ([decision 0013](../decisions/0013-compile-time-blocks.md), [decision 0016](../decisions/0016-token-sequences-and-inject.md)) and parsing injected tokens; Milestone 3a.1: parameters, extern declarations, unsafe blocks and the keywords `unsafe` and `extern` ([decision 0017](../decisions/0017-first-output-slice.md)) |
| `backseat-ast` | AST storage with typed IDs, provenance, edits with stable identity and transactions, lowering from the CST; Milestone 3a.1: parameters, extern declarations and unsafe blocks, also as targets of the declaration edits |
| `backseat-sema` | The semantic database for one file: name resolution, type checking, entry-point validation and BIR construction; Milestone 2: per-function BIR, compile-time evaluation through `backseat-interpreter`, cancelable queries and `Database::interpret` ([decision 0010](../decisions/0010-interpreter-and-host-interface.md), [decision 0011](../decisions/0011-execution-policy.md)); Milestone 3a: compile-time blocks as scheduled actions, `inject`, the transactional view of the queries and the capability gate ([decision 0014](../decisions/0014-transactions-and-compile-time-blocks.md), [decision 0015](../decisions/0015-capability-gate.md), [decision 0016](../decisions/0016-token-sequences-and-inject.md)); Milestone 3a.1: parameters at runtime and at compile time, extern functions in the namespace of the file, unsafe contexts and the refusal of extern calls at compile time (`Refusal::Extern`, [decision 0017](../decisions/0017-first-output-slice.md)) |
| `backseat-ir` | BIR for constants, calls and returns, its validator and dump; Milestone 3a: the types `Unit` and `TokenSequence` and intrinsic calls; Milestone 3a.1: parameter locals with their names and extern functions in the program table |
| `backseat-interpreter` | Milestone 2: the compile-time interpreter of [decision 0010](../decisions/0010-interpreter-and-host-interface.md) — values, frames as data, the evaluator and the `Host` trait (Milestone 3a: unit and token-sequence values, intrinsic calls through the host; Milestone 3a.1: arguments fill the parameter slots of a frame, and the host's refusal `Refusal::Extern` of an extern function); depends only on `backseat-ir`, `backseat-base` and `thiserror` |
| `backseat-codegen-llvm` | LLVM lowering, the LLVM verifier, the target machine and object emission; Milestone 3a.1: parameters, and extern functions as LLVM declarations called with the C calling convention; the only crate that depends on LLVM |
| `backseat-driver` | Checking, dumping and building one source file, native linking with `clang -fuse-ld=lld` ([decision 0006](../decisions/0006-entry-point-and-linking.md)); Milestone 2: the execution policy of a compilation and interpreting `main` for differential tests; Milestone 3a: granted capabilities and the environment provider (`ProcessEnvironment`); Milestone 3a.1: `InterpretOutcome::ExternCall` for a run that reaches an extern call; static musl executables for the default target `x86_64-unknown-linux-musl`, linked with `ld.lld` ([decision 0023](../decisions/0023-portable-executables.md)); its tests need `clang`, `ld.lld`, `BACKSEAT_MUSL_DIR` and `unshare` from the dev shell |
| `backseat-fmt` | The formatter of [decision 0008](../decisions/0008-formatting-rules.md); Milestone 3a.1: the amendment of decision 0017 §9 (parameter lists, extern declarations, unsafe blocks); Milestone 3b: classes, paths, anonymous classes and splices ([decision 0020 §12](../decisions/0020-classes-and-type-values.md#12-formatting), [decision 0021 §15](../decisions/0021-reflection.md#15-formatting-and-highlighting)); builds without LLVM and without `backseat-interpreter` |
| `backseat-ide` | The document store, syntax diagnostics and document symbols; Milestone 3a.1: extern declarations as document symbols; Milestone 3a.2: formatting of an open document through `backseat-fmt`, on which it depends ([decision 0018 §4](../decisions/0018-editor-integration.md#4-formatting)); builds without LLVM and without `backseat-interpreter` |
| `backseat-lsp` | The language server over `backseat-ide` ([decision 0007](../decisions/0007-lsp-library.md)); Milestone 3a.2: `textDocument/formatting` ([decision 0018 §4](../decisions/0018-editor-integration.md#4-formatting)); builds without LLVM and without `backseat-interpreter` |
| `backseat-cli` | The `backseat` executable ([§5](#5-cli-and-developer-facing-tooling)) |
| `backseat-fixtures` | The test-support harness for program-level fixtures ([§7.1](#71-fixture-conventions)); Milestone 3a.1: `ObservedInterpretation::NotApplicable`, for which only the native result is checked |

`lint`, `library/` and `benchmarks/`, editor integrations other than `editors/vscode/`, and the fixture directories other than the five above do not exist yet. Start with the crates needed for the current vertical slice, group closely related code until separation becomes useful, and extract components as their responsibilities stabilize. Do not populate speculative directories with empty abstractions.

### 2.1 Crate responsibilities

| Crate (prefix `backseat-`) | Responsibility |
| --- | --- |
| `base` | Shared source file model, text ranges, common IDs and interning |
| `diagnostics` | Structured diagnostic model and rendering integration; Ariadne for terminal output |
| `syntax` | Handwritten lexer, staged parser, configurable Pratt parsing and lossless CST |
| `ast` | Transformable AST, node storage, provenance, lowering from the CST and transaction primitives |
| `ir` | BIR definitions, structural validation and debug output |
| `sema` | Semantic database, queries, resolution, checking, BIR construction, reflection, lifecycle orchestration and ownership analysis |
| `interpreter` | Checked BIR evaluation, execution state, virtual memory and host interface |
| `codegen-llvm` | LLVM lowering, LLVM verifier, target-specific backend work and object emission |
| `fmt` | Source formatting using shared syntax and operator configuration |
| `lint` | Optional syntax-based and semantic lint rules |
| `ide` | Editor-independent analysis, navigation, completion, hover and refactoring services |
| `lsp` | Language Server Protocol adapter and document synchronization |
| `driver` | Build configuration, compiler orchestration, linking and artifact production |
| `cli` | Unified command-line interface, command dispatch and terminal presentation |
| `fixtures` | Test-support harness for program-level fixtures (discovery, expectation parsing, comparison); `publish = false`, used only as a dev-dependency ([decision 0002](../decisions/0002-test-fixture-conventions.md)) |

Ownership checking, layout analysis and other large subsystems may initially reside within `sema`; extract them only when their interfaces justify a crate boundary.

### 2.2 Dependency boundaries

The following are architectural constraints:

- Only `backseat-codegen-llvm` directly depends on LLVM bindings. LLVM-specific types do not appear in the shared AST, BIR, interpreter or semantic interfaces.
- The interpreter depends on shared representations and a compiler host interface, not the concrete semantic database. The semantic engine provides the implementation of this interface. Concretely ([decision 0010 §1](../decisions/0010-interpreter-and-host-interface.md#1-crate-and-dependencies)): `backseat-interpreter` depends only on `backseat-ir`, `backseat-base` and `thiserror`. `backseat-sema` is the only crate that depends on it; no other crate (driver, CLI, fixtures, IDE crates) depends on it, and those that need compile-time results use sema's queries instead.
- The formatter uses the shared lexer/parser/CST and operator configuration; it does not depend on executing user compile-time code.
- IDE services consume source and semantic APIs. The LSP layer adapts those services to the protocol; it is not the owner of the language model. Formatting is such a service: `backseat-ide` depends on `backseat-fmt` and formats open documents, and `backseat-lsp` only converts the result into protocol edits ([decision 0018 §4](../decisions/0018-editor-integration.md#4-formatting)). The formatter, IDE and LSP crates build without LLVM and without `backseat-interpreter`; a dependency test in each crate checks this with `cargo tree`.
- Structured diagnostics are independent of their rendering target. Neither terminal presentation nor LSP transport determines the compiler's internal error representation.
- Mandatory language checks belong to the semantic engine. Optional style or quality rules belong to the linter.

Prefer thin applications over duplicated infrastructure. A combined CLI can include LLVM-dependent commands while formatter and language-server libraries and eventual standalone binaries remain buildable without LLVM. The precise binary/feature arrangement remains an implementation choice.

## 3. Technologies

The following technology choices reflect the architecture discussion. All external packages must be evaluated for actual compatibility when introduced. The toolchain versions (nixpkgs, Rust, LLVM, Inkwell) are recorded in [decision 0001](../decisions/0001-toolchain-versions.md); crate versions are pinned in `Cargo.toml` and `Cargo.lock`.

| Component | Technology | Status |
| --- | --- | --- |
| Implementation | Rust | Agreed |
| Build and workspace | Cargo | Agreed |
| Environment | Nix Flakes + direnv (`nix-direnv` recommended) | Agreed environment; integration recommendation |
| Terminal diagnostics | Ariadne | Agreed, from the start; in use (`backseat-diagnostics`) |
| CST | Rowan | Recommended; in use (`backseat-syntax`) |
| Lexer | Handwritten | Accepted direction; in use (`backseat-syntax`) |
| Parser | Recursive descent + configurable Pratt parser | Agreed |
| AST storage | Specialized ID-based arenas, ECS-inspired | Agreed; no generic ECS framework |
| Incremental computation | Internal query interfaces; Salsa evaluation later | Agreed; Salsa not an initial dependency |
| LLVM interface | Inkwell; `llvm-sys` where required | Agreed; in use (`backseat-codegen-llvm`, [decision 0001](../decisions/0001-toolchain-versions.md)) |
| LSP transport and protocol types | `lsp-server` + `gen-lsp-types`; position encoding negotiated in the order UTF-8, UTF-32, UTF-16, full document synchronization, `backseat lsp` over stdio | Agreed ([decision 0007](../decisions/0007-lsp-library.md)); replaces the earlier candidate `tower-lsp-server`; in use (`backseat-lsp`) |
| CLI | `clap` | Recommended; in use (`backseat-cli`) |
| Instrumentation | `tracing` | Recommended |
| Snapshot testing | `insta` | Recommended; in use (`backseat-ast`, `backseat-cli`, `backseat-codegen-llvm`, `backseat-diagnostics`, `backseat-ir`, `backseat-sema`, `backseat-syntax`) |
| First editor integration | VS Code: an extension in TypeScript (compiled with `tsc`, linted with ESLint) that starts `backseat lsp` through `vscode-languageclient`, packaged as a local `.vsix` with `@vscode/vsce`; no bundler; a TextMate grammar for highlighting, tested with `vscode-tmgrammar-test` | Agreed ([decision 0018](../decisions/0018-editor-integration.md)); in use (`editors/vscode/`) |

Introduce dependencies when their first vertical slice needs them, rather than installing every candidate during workspace initialization. Record decisions involving library substitution, architectural impact or significant maintenance cost.

## 4. Reproducible development environment

The Nix flake ([`flake.nix`](../../flake.nix), versions in [decision 0001](../decisions/0001-toolchain-versions.md)) pins the compatible versions of:

- Rust, Cargo, rustfmt, Clippy and rust-analyzer.
- LLVM, Clang and LLD, including what the Rust bindings need (`LLVM_SYS_231_PREFIX` points at the Nix LLVM).
- The musl C library, for the default target `x86_64-unknown-linux-musl` ([decision 0023](../decisions/0023-portable-executables.md#3-discovery-of-musl-and-lld)): the shell sets `BACKSEAT_MUSL_DIR` to its `lib` directory. musl is not one of the shell's packages, so that its headers and libraries do not reach the Nix compiler wrapper.
- `cargo-llvm-cov` and the matching LLVM coverage tools ([§7.2](#72-test-coverage)).
- mdBook, which builds the documentation site ([§8.4](#84-documentation-site)).
- util-linux, whose `unshare` runs fixture programs without network access ([§7.1](#71-fixture-conventions)).
- Node.js (the current LTS release) with npm, which build, lint, test and package the VS Code extension in `editors/vscode/` ([decision 0018 §8](../decisions/0018-editor-integration.md#8-environment-and-ci)). The extension's npm dependencies are pinned in `editors/vscode/package-lock.json` and installed with `npm ci` only; see the extension's [README](../../editors/vscode/README.md).

Still to be added when needed: debugging and profiling tools.

The LLVM major version and corresponding Inkwell feature selection must match. Configure the workspace to use the LLVM installation provided by Nix, not an unrelated system installation. Add environment variables such as the version-specific `LLVM_SYS_<major>_PREFIX` only where required by the chosen binding configuration.

Commit both `flake.lock` and `Cargo.lock`. CI uses the same pinned environment as local development. Avoid undocumented host dependencies. Prefer a single development shell initially; splitting shells or adding more platforms is deferred until useful.

### 4.1 Entering the environment

The repository's `flake.nix` provides the development shell; the toolchain versions are recorded in [decision 0001](../decisions/0001-toolchain-versions.md). With Nix installed and flakes enabled (`experimental-features = nix-command flakes`), enter it with:

```sh
nix develop
```

For automatic shell activation, the repository contains a minimal `.envrc`:

```sh
use flake
```

With direnv installed and its shell hook configured, review and authorize it. [`nix-direnv`](https://github.com/nix-community/nix-direnv) is recommended because it caches the environment and keeps it from being garbage-collected, but it is not required; plain direnv's built-in `use flake` works too:

```sh
direnv allow
```

A developer can use `nix develop` directly without direnv. The initial supported development/build configuration is native x86-64 Linux. Other host and target environments have not yet been committed to.

### 4.2 Common Rust commands

The baseline commands, identical to the **Rust checks** CI job ([§8.1](#81-ci-workflow)):

```sh
cargo build --workspace --locked
cargo test --workspace --locked
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --locked --document-private-items
RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --locked
```

Use the locked dependency graph in CI. The lint configuration (`[workspace.lints]` in `Cargo.toml` and `clippy.toml`) is defined by [decision 0003](../decisions/0003-workspace-lints.md); change it only by amending that record.

## 5. CLI and developer-facing tooling

The Backseat source file extension is **`.bs`** and the program entry point is **`main()`**. The unified CLI is `backseat` (crate `backseat-cli`). It implements `--help` (also shown without arguments), `--version`, the commands `check` and `build` (#80), the internal command `dump` (#81), `fmt` (#83) and `lsp` (#86); the other commands below are intended and not implemented yet. Command spellings other than the fixed language conventions and the implemented commands are provisional.

| Command | Purpose | Status |
| --- | --- | --- |
| `backseat check <file>` | Analyze a program without native code generation and report its diagnostics | Implemented |
| `backseat build <file> [-o\|--output <path>] [--target <triple>]` | Compile and link a program | Implemented |
| `backseat dump <stage> <file> [--comptime] [--target <triple>]` | (internal) Print an intermediate representation for debugging ([§5.1](#51-inspecting-the-compiler)) | Implemented |
| `backseat run` | Build and execute a program | Intended |
| `backseat test` | Execute Backseat-language tests when the test mechanism is implemented | Intended |
| `backseat fmt <file>... [--check]` | Format Backseat source files in place (rules: [decision 0008](../decisions/0008-formatting-rules.md)) | Implemented |
| `backseat lint` | Run optional lint checks | Intended |
| `backseat lsp [--stdio]` | Start the language server | Implemented |

`check` and `build` take one source file with the extension `.bs`. `build` writes the executable to `-o`/`--output` (relative to the working directory) or by default to the file name without `.bs` in the working directory, and links it for the target of `--target` ([decision 0023](../decisions/0023-portable-executables.md)): the default `x86_64-unknown-linux-musl` produces a static executable that runs on any x86-64 Linux system, linked with `ld.lld` (or the program named by `BACKSEAT_LLD`) and the musl C library in the directory `BACKSEAT_MUSL_DIR`, which the dev shell sets; `x86_64-unknown-linux-gnu` produces a dynamic executable linked against the toolchain's glibc with `clang` or the program named by `BACKSEAT_LINKER` ([decision 0006 §7–§8](../decisions/0006-entry-point-and-linking.md#8-output-and-temporary-files)). Empty variables count as unset; a missing musl directory or linker is `E0032`, naming the variable. `dump` lowers the LLVM IR for the target of `--target` (same default). Another triple is a usage error. Both commands print nothing on success except warnings. Diagnostics and error messages go to stderr only, rendered with the Ariadne renderer of `backseat-diagnostics`; errors that are not diagnostics of the program (an unreadable input file, a linker failure, an internal compiler error) are rendered in the same format without a source excerpt, with the diagnostic code of their cause ([§6.1](#61-diagnostic-codes)), and internal compiler errors carry a note that they are a compiler bug. The message of an internal compiler error reads `internal compiler error: <description>`, e.g. `internal compiler error: LLVM lowering: …` (owner decision, #184); the errors nested in it carry no prefix, so it appears once. If a command fails because of errors in the program, the diagnostics are followed by a summary in the same format, ``Error: could not compile `<file>` due to <n> error(s)``, where `<file>` is the path as given on the command line and `<n>` counts only error diagnostics (the summary has no code); successful commands and failures outside the program (such as a missing input file or a linker failure) print no summary.

`check`, `build` and `dump` evaluate compile-time code with the default execution policy of [decision 0011](../decisions/0011-execution-policy.md#2-configuration): 10 000 000 steps and a call depth of 1024 per evaluation, at most 64 levels of nested evaluations, and no cancellation. The CLI has no options for it. Library callers set a policy for a compilation with `Compilation::set_execution_policy` of `backseat-driver` (#136), which re-exports `ExecutionPolicy` and `CancellationFlag`; setting it starts a new revision of the semantic database, and a canceled analysis is the internal error `E0034` ([§6.1](#61-diagnostic-codes)). The policy's grant set `capabilities` ([decision 0015 §9](../decisions/0015-capability-gate.md#9-driver-api)) is empty by default and is set through the same method only; the CLI grants nothing, so a compile-time `read_env` is denied with `E0045`. The driver re-exports `Capability` and `Environment`: `Compilation::load` installs `ProcessEnvironment`, which reads granted variables from the process environment, and `Compilation::set_environment` (#215) replaces it, e.g. with a fixed `BTreeMap<String, String>` in tests; setting it also starts a new revision. See the driver's [crate documentation](../../crates/backseat-driver/src/lib.rs).

`fmt` (#83) takes one or more files, each with the extension `.bs` (no directories, no standard input; without files it is a usage error). It formats each file with `backseat-fmt` and rewrites it only if its text changes; with `--check`, it writes nothing and reports every file that would change as ``[E0035] Error: `<file>` would be reformatted``. In a file with lexical or syntax errors, only the declarations (functions and compile-time blocks) without errors are formatted ([decision 0008 §7](../decisions/0008-formatting-rules.md#7-syntax-errors)); the file is still written (not with `--check`), and its diagnostics are reported, followed by ``Error: could not format `<file>` completely due to <n> error(s)``. A file that cannot be read, is not valid UTF-8 or has another extension is reported and left unchanged, and the other files are still processed. `fmt` exits with status 1 if any file was reported, including with `--check` a file that would change. It never runs semantic analysis.

`lsp` runs the language server of `backseat-lsp` over stdin and stdout ([decision 0007 §4](../decisions/0007-lsp-library.md#4-launch)); it accepts and ignores `--stdio`, which editor clients append. Stdout carries only protocol messages, and the server sets up no logger; problems with a document notification are reported to the client as `window/logMessage`. It exits with status 0 after the client's `shutdown` and `exit`, and with status 1 after an `exit` without `shutdown` or if the client closes stdin without `exit` (then with an error message on stderr). The supported messages, the diagnostic conversion and the position encodings are documented in the [crate documentation](../../crates/backseat-lsp/src/lib.rs).

Color is controlled by the global option `--color auto|always|never` (default `auto`). `auto` colors stderr only if it is a terminal and the environment variable `NO_COLOR` is unset or empty ([no-color.org](https://no-color.org)); `always` and `never` ignore both. Help, version and usage errors are printed by `clap`, which applies its own terminal detection.

Exit statuses (also listed by `--help`):

| Status | Meaning |
| --- | --- |
| 0 | Success, also with warnings; help or version printed |
| 1 | Compile errors, I/O errors (missing, unreadable or non-`.bs` input), output and linker failures, internal compiler errors; for `fmt` also syntax errors and, with `--check`, files that would be reformatted |
| 2 | Invalid command line (usage error) |

New commands are added as a variant of the command enum in `backseat-cli` with their own argument struct; the global `--color` option and the exit-status mapping are shared.

The CLI is a thin application over reusable libraries. A standalone language server or formatter may be distributed later without changing their shared implementation.

### 5.1 Inspecting the compiler

`backseat dump <stage> <file>` prints one intermediate representation of a `.bs` file to stdout. It is listed in `--help` and marked as internal. The stages are:

```sh
backseat dump tokens examples/answer.bs
backseat dump cst examples/answer.bs
backseat dump ast examples/answer.bs
backseat dump bir examples/answer.bs
backseat dump llvm-ir examples/answer.bs
```

`backseat dump bir --comptime <file>` (#142) also prints the compile-time evaluation units ([decision 0010 §5](../decisions/0010-interpreter-and-host-interface.md#5-evaluation-unit-and-results)), which are not part of the program: after the BIR come an empty line, the heading `// compile-time evaluation units` and every unit of the file in source order (since #209 also the unit of each compile-time block that was run, a zero-parameter function returning `Unit`, at the block's position), each preceded by an empty line and printed in the function format of the BIR dump with its name `comptime@L:C` in place of ID and name (`function comptime@6:5() ~> I32 {`). Sema returns the units as built during analysis (`Database::evaluation_units`), and `backseat_ir::Function::dump` formats them. A file without compile-time code ends with the heading. A file with errors behaves exactly as with `dump bir`. `--comptime` with any other stage is a usage error (exit status 2).

Since #215, `dump ast` prints the **constructed program**, the one that is compiled: the AST after every compile-time block has run in its transaction. Each `comptime block` line ends with the block's outcome (`committed`, `rolled back` or `not performed`), and every function that a committed block injected appears after its block and the block's earlier injections, its line ending with its origin, the block's name and the line and column of the `inject` call:

```text
  comptime block: comptime0 comptime@5:1 @ 41..104 committed
    …
  function: fn1 @ 66..97 injected by comptime@5:1 at 6:5
    name: "answer" @ 75..81
    …
```

The other lines of an injected function keep their byte ranges, which point into the token-sequence literal. An injected extern declaration (decision 0017 §3) is marked the same way, `extern function: extern0 @ 50..96 injected by comptime@2:1 at 2:12`. Since #251, `dump ast` also shows extern declarations (`extern function: extern0`, with the line `unsafe @ 0..6` for their `unsafe`), parameters (`param: param0` with their `name` and `type`) and unsafe blocks (`expr3 unsafe` with their `body`); the format is described in the [crate documentation of `backseat-ast`](../../crates/backseat-ast/src/lib.rs). `dump bir` marks the header of an injected function with a trailing comment, `function fn1 answer() ~> I32 { // injected by comptime@5:1 at 6:5`. The diagnostics of `dump ast` stay lexical and syntax: a block that is rolled back or not performed is shown with its outcome, and `check` reports why.

Since #331, `dump ast` also shows the syntax of Milestone 3b: classes (`class: class0 "Point"`, with their fields, static functions and compile-time blocks as children in member order), fields (`field: field0 "x"` with their `type`), type positions that are expressions (`type0 expression` with the child `expression`, such as the call `Box(I32)`), paths (`expr6 path` with the left side as the type position `left` and the `name`), anonymous classes (`expr1 class` with the child `class: class0 anonymous`) and the splices of a token-sequence literal (`splice @ 113..133` after its tokens, with its `expression`). The `main` of `examples/reflect.bs` is dumped as:

```text
  function: fn0 @ 183..227
    name: "main" @ 192..196
    params: params0 @ 196..198
    return type: type2 name "I32" @ 202..205
    body: block1 @ 206..227
      tail: expr7 call @ 212..225
        callee: expr6 path @ 212..223
          left: type3 name "Point" @ 212..217
          name: "seen" @ 219..223
        arguments: list @ 223..225
```

Since #332, the type positions of a function header that contain a call (`function f(x: Pick()) ~> I32`) are compile-time evaluation units of their own ([decision 0020 §7 and §13](../decisions/0020-classes-and-type-values.md#evaluation-sites)), named `type@L:C` after the position of the type and printed by `dump bir --comptime` as zero-parameter functions returning `Type` (`function type@4:15() ~> Type {`); the units of a function's header come before those of its body. Type values appear in the BIR as constants with the name of their type, `%0 = const I32: Type`, and `dump llvm-ir` lowers every function whose signature involves `Type` with a body that traps, as for `TokenSequence`.

Since #333, the static functions of declared classes are functions of the program, numbered `fnN` at their class's position in member order and printed with their path, `function fn0 Point::seen() ~> I32 {`; a class used as a value appears as a type constant, `%0 = const Point: Type`, and nothing else of a class is part of the BIR. A field type with a call and a path in runtime code whose left side is a call are units `type@L:C` of their own, listed by `dump bir --comptime` in source order with the other units; the left side of a path inside a type position or another compile-time context (`x: Outer(I32)::Make()`, `comptime Make()::get()`) is evaluated while that unit runs and has no unit of its own. `dump llvm-ir` defines every static function with internal linkage under its path, `define internal i32 @"Point::seen"()`, which collides with no function, extern symbol or the C `main` wrapper (also for `P::main`).

Since #336, a class is constructed in source order ([decision 0021 §9](../decisions/0021-reflection.md)): the compile-time blocks of a class run in the walk order of all blocks, module-level and class-level alike, and each field's type is fixed when the construction reaches it, by the first block that asks for it or after the class's last block. A class-level block is an evaluation unit `comptime@L:C` like a module-level one and is listed by `dump bir --comptime` in source order; `dump ast` shows its outcome on its line and the members it injected into its class after it, with their origin (`injected by comptime@4:5 at 5:9`). An injection may contain classes, whose fields are fixed after the injecting block commits.

Since #337, an anonymous class expression creates a type in three steps of the class terminator ([decision 0022 §3](../decisions/0022-factories-and-identity.md#3-creating-an-anonymous-type)): `%2 = class begin class0() on_return bb1` allocates the type that `This` denotes, `%2 = class member 0 class0(copy %2, copy %1) on_return bb2` appends a member with the evaluated types of its type positions, and `%0 = class end class0(copy %2) on_return bb5` completes it; `class0` refers to the class expression. A created type is printed `class@L:C`, the position of its `class` keyword, with `#n` when the class expressions at that position created several logged types (`class@2:38#1`). A type position that contains an anonymous class expression is a site `type@L:C` like one with a call. The `comptime` code of a compile-time-only function is built into its own BIR and evaluated per call, so such functions have no units. A path whose left side is a complete created type, or `This` in a body of one of its class's static functions, calls a static function of that type ([decision 0022 §6](../decisions/0022-factories-and-identity.md#6-static-functions-of-anonymous-classes)). Its body is checked, and its `comptime` code evaluated, once per created type that requests it, in a separate analysis per type; the units of its sites are printed with the type, always numbered, `function class@2:5#1::comptime@6:13() ~> I32 {` in `dump bir --comptime`. The functions that the program calls at runtime are lowered after the declared functions with internal linkage, as `function fn3 class@2:5#1::get() ~> I32 {` in `dump bir` and `@"class@2:5#1::get"` in LLVM IR. A diagnostic from such a body has the note ``in `get` of `class@2:5#1` ``, and identical diagnostics of several types are reported once, for the first type; a body that is never requested is not checked. Diagnostics and dumps print the names of created types and units as they stand at the end of the analysis, so a type created after a diagnostic was found can still add `#n` to a name in it.

The dump formats come from the crates that own the representations (`backseat-syntax`, `backseat-ast`, `backseat-ir`, `backseat-codegen-llvm`), and the driver exposes them through `Compilation::dump`. Diagnostics, errors and the summary go to stderr in the format of `check`, but only the diagnostics of the requested stage are shown, counted in the summary and decide the exit status (`Compilation::dump_diagnostics`):

| Stage | Diagnostics |
| --- | --- |
| `tokens` | Lexical (from lexing the file again) |
| `cst`, `ast` | Lexical and syntax (structural parser and expression stage); AST lowering adds none |
| `bir`, `llvm-ir` | All, including semantic |

So `dump tokens` of a file whose only error is an unresolved name prints no diagnostics and exits with status 0. Tokens, CST and AST are printed also for a file with errors in their stage, which still exits with status 1 after the summary. BIR and LLVM IR need a file without errors: otherwise nothing is printed to stdout and the command exits with status 1. LLVM IR is lowered for the target of `--target`, by default `x86_64-unknown-linux-musl` ([decision 0023](../decisions/0023-portable-executables.md)), and has passed the LLVM verifier. If stdout is closed early (a broken pipe, e.g. `backseat dump cst a.bs | head`), the rest of the dump is dropped quietly and the exit status is the one the command would otherwise have (0 for a successful dump); any other failure to write the dump is reported as `[E0031] Error: cannot write the dump to stdout: …` with exit status 1.

The output is intended for development and tests; its format is not a stable public interface initially. Make dumps deterministic enough for snapshot tests by avoiding unstable pointer addresses and accidental hash iteration order. Include provenance and generated-node identity where useful.

Use structured `tracing` instrumentation for phase transitions, semantic query execution, invalidation and interpreter activity. Keep logging separate from compiler diagnostics. The language server must not emit ordinary logs on a stream reserved for protocol messages.

### 5.2 Editor integration

The first editor integration is the VS Code extension in `editors/vscode/` ([decision 0018](../decisions/0018-editor-integration.md), Milestone 3a.2): it starts `backseat lsp` for `.bs` files, highlights them with a TextMate grammar (since Milestone 3b also classes, `This`, paths, `Type`, the reflection intrinsics and splices as embedded code, decisions [0020 §14](../decisions/0020-classes-and-type-values.md#14-document-symbols-and-editor) and [0021 §15](../decisions/0021-reflection.md#15-formatting-and-highlighting)) and builds and runs the current file in a terminal; building, installing and its settings are described in its [README](../../editors/vscode/README.md). The language server grows with the compiler: syntax diagnostics, document symbols (nested since Milestone 3b: a class with its fields and static functions) and formatting first; navigation and references with name resolution; hover and completion with type checking; generated declaration inspection with metaprogramming; ownership diagnostics and refactoring as relevant analyses mature.

The server operates on the editor's current document versions, including unsaved edits. Protocol-specific text position conversion belongs at the LSP boundary. Since Milestone 2, compile-time execution has resource limits and a cancellation hook, provided by the driver API ([§5](#5-cli-and-developer-facing-tooling)); the language server does not use them yet, since it runs no semantic analysis. Normal editor analysis must not grant arbitrary external capabilities to interpreted code.

The formatter should be usable even for incomplete source. It preserves comments, uses the relevant fixed operator grammar and avoids guessing expression grouping when grammar information is unavailable. Format changes must be idempotent and preserve program meaning for the supported subset.

## 6. Diagnostics

Use Ariadne to print readable compiler diagnostics in the terminal from the first milestone. Keep the compiler's structured model independent of Ariadne. A proposed minimal diagnostic carries:

- Severity and a message, with an optional stable diagnostic identifier.
- Primary source location and additional labeled locations.
- Notes, help text and related information.
- Optional structured suggested edits when supported.
- Provenance connecting generated code to its source or transformation when available.

Source spans refer to compiler-owned source files and ranges. Terminal and LSP rendering convert these to their respective presentation conventions. Internal IDs and source offsets should have a consistent, documented representation, with Unicode and multi-file cases tested explicitly.

Messages, labels, notes and helps describe the case at hand. A help is given only where its fix applies; otherwise it is adapted or left out. Wording that depends on state names the actual state: being created, incomplete (naming the block), or complete.

Invalid user input should produce a recoverable diagnostic, not a Rust panic. Distinguish invalid source, blocked or failed compile-time evaluation, environmental/toolchain errors and genuine internal compiler invariant violations. Avoid duplicate cascading diagnostics where the originating error can explain downstream failures.

The initial diagnostic model is implemented in `backseat-diagnostics`, including terminal rendering with Ariadne; the general code numbering scheme, a diagnostic catalog and public formatting conventions remain open. Test diagnostic semantics (severity, message and spans) separately from terminal appearance.

### 6.1 Diagnostic codes

The codes assigned so far follow the format of [decision 0006 §2](../decisions/0006-entry-point-and-linking.md#2-accepted-signatures-and-diagnostics): `E` followed by four decimal digits, assigned once in order of introduction and never reused or given a different meaning. If the open numbering decision chooses a different format, these codes are renamed with it.

Every diagnostic that the toolchain reports has a code (#116). Codes are grouped by cause, one code per kind of fix rather than one per message; each diagnostic keeps its specific message, notes and help. Errors outside the program that the CLI renders as diagnostics without a source location (`E0026`–`E0036`) have codes as well. The summary that follows the diagnostics of a failed command (``could not compile `<file>` due to <n> error(s)``, ``could not format `<file>` completely due to <n> error(s)``) is not a diagnostic of its own and has no code; neither have usage errors of the command line (printed by `clap`) and the log messages of the language server.

| Code | Meaning | Defined / reported by |
| --- | --- | --- |
| `E0001` | no `main` function found (since decision 0017 not reported when the only `main` is an extern declaration, which is `E0053`, #253; since decision 0020 a static function named `main` is not the entry point, and each one gets the note `` `P::main` is a static function of `P`, not the entry point ``, in source order, #333) | decision 0006, decision 0017 §6, decision 0020 §13; entry-point validation in `backseat-sema` (#73, #253, #333) |
| `E0002` | `main` has parameters (reachable since decision 0017, #252; also an erroneous parameter, and a `TokenSequence` parameter without `E0048`; not if the parameter list has no `)`, which reports only the missing `)`, #311) | decision 0006, decision 0017 §2 and §11; entry-point validation in `backseat-sema` (#252) |
| `E0003` | `main` does not return `I32` (since decision 0013 reachable: `main ~> Unit`, #207; since decision 0016 also `main ~> TokenSequence`, #208) | decision 0006, decision 0013 §4, decision 0016 §2; entry-point validation in `backseat-sema` (#73, #207, #208) |
| `E0004` | a function is defined more than once (since decision 0016 also an injected function whose name an attached function or an earlier function of the same `inject` call has, #210; since decision 0017 also a parameter declared more than once in one function or extern declaration, #252, #253, and an extern function with the name of a function or another extern function, also an injected one, #253; since decision 0020 also a class with the name of another class, ``class `P` is defined more than once``, a class and a function or extern declaration with the same name, also an injected function, with the neutral message ``the name `P` is defined more than once`` and the help ``rename one of them``, and duplicate members of a class in its member namespace: ``field `x` is declared more than once``, ``static function `f` is defined more than once``, or the neutral message for a field and a static function; the later declaration in source or member order is the duplicate, #333; since #336 also a member injected by a class-level block whose name the class already has, and every source labels a duplicate by one rule ([decision 0016 §6](../decisions/0016-token-sequences-and-inject.md)): the primary label "declared again here" or, for an injected duplicate, "injected again here", and the secondary label "first injected here" (with "injected here" on its `inject` call) if the first declaration was injected, otherwise "first declared here" for fields and parameters and "first defined here" for functions and classes) | decision 0016 §6 and §10, decision 0017 §2, §3, §6 and §11, decision 0020 §1 and §15; `backseat-sema` name resolution and injection (#72, #210, #252, #253, #333) |
| `E0005` | a name in an expression is not declared (since decision 0020 also `This` outside every class, with the note `` `This` is only available inside a class ``, and a member of the enclosing class used without `This::`, which a plain name never finds: a static function with the help ``use `This::helper()` ``, a field with the note `` `x` is a field of `Counter`; a static function has no object whose fields it could read ``, #333; since #336 every diagnostic of code that a block or a field type requested while the class was incomplete is kept and reported after the last block with the label "needed when this compile-time block runs" or "needed when this type is fixed", unless the final analysis reports the same code at the same primary span, rendered against the constructed program: a name that a later block injects gets the help ``move that block before this one``, decision 0021 §12); since decision 0022 a name in the body of a static function of an anonymous class that only an enclosing parameter or binding has gets the note `` `T` is a parameter of `Box`, which the bodies of its class's static functions cannot see `` (``a compile-time binding of `Box` ``), and the help ``reach the class through `This`, for example `FieldType(This, 0)` `` only if that name holds a `Type`, reported once when the enclosing function is checked (#337) | decision 0020 §4 and §5; `backseat-sema` name resolution (#72, #333) |
| `E0006` | a type name is not declared (since decision 0017 also a parameter type, #252; since decision 0020 also a field type and the left side of a path, and `This` outside every class, with the note `` `This` is only available inside a class ``, #333; since #336 also kept for a field type that names a class only a later block injects, with the help ``move that block before `P` ``, decision 0021 §12) | decision 0020 §5 and §8, decision 0021 §12; `backseat-sema` name resolution (#72, #252, #333) |
| `E0007` | a name in type position does not denote a type (since decision 0015 also an intrinsic, #213; since decision 0017 also in a parameter type, #252; since decision 0020 also a type position with a call whose value is not a type, ``expected a type, found a value of type `I32` ``, #332; since #333 also a field type and the left side of a path, and one wording for every type position, ``expected a type, found function `answer` ``, ``expected a type, found intrinsic `read_env` ``, which replaces `` `answer` is not a type ``) | decision 0020 §7 and §8; `backseat-sema` name resolution (#72, #213, #252, #333), type checking (#332, #333) |
| `E0008` | a name in an expression denotes a type, not a value (since decision 0013 with a help for `Unit`, #207; since decision 0015 also an intrinsic that is not called, #213); since decision 0020 only an intrinsic that is not called, as a type name is a value of type `Type` (#332) | `backseat-sema` name resolution (#72, #207, #213, #332) |
| `E0009` | an integer literal is out of range for `I32` | `backseat-sema` type checking (#73) |
| `E0010` | a call has the wrong number of arguments (since decision 0015 also a call of an intrinsic, #213; since decision 0017 with nonzero expected counts for functions with parameters, and the only diagnostic of the call's arguments against its parameters, #252) | `backseat-sema` type checking (#73, #213, #252) |
| `E0011` | a called value is not a function (since decision 0013 also the unit value, #207; since decision 0016 also a token sequence, #208; since decision 0020 also a type, `` `I32` of type `Type` is not callable ``, #332, and for a class with the note ``classes have no constructors yet``, #333) | `backseat-sema` type checking (#73, #207, #208, #332, #333) |
| `E0012` | a tail expression's type differs from the declared return type (since decision 0013 also between `Unit` and another type, #207; since decision 0016 also between `TokenSequence` and another type, #208; since decision 0015 also the argument of an intrinsic, #213, and since decision 0016 of `inject`, #210; since decision 0017 also an argument of a function whose type differs from its parameter's type, with the label "parameter declared here", #252; since decision 0020 the type `Unit` where a `Unit` value is expected, with the help ``the unit value is written `unit` ``, #332) | `backseat-sema` type checking (#73, #207, #208, #213, #210, #252, #332) |
| `E0013` | a body has no tail expression (since decision 0013 only in a function that does not return `Unit`, with a label on a removable `;`, #207) | `backseat-sema` type checking (#73, #207) |
| `E0014` | unexpected character(s) | `backseat-syntax` lexer (#116) |
| `E0015` | malformed integer literal (uppercase prefix, missing digits, misplaced `_`, leading zeros, invalid digit) | `backseat-syntax` lexer (#116) |
| `E0016` | unterminated block comment | `backseat-syntax` lexer (#116) |
| `E0017` | lone carriage return | `backseat-syntax` lexer (#116) |
| `E0018` | byte order mark | `backseat-syntax` lexer (#116) |
| `E0019` | bidirectional formatting character in a comment | `backseat-syntax` lexer (#116) |
| `E0020` | identifier not in Unicode Normalization Form C | `backseat-syntax` lexer (#116) |
| `E0021` | unexpected token ("expected …, found …"; since decisions 0013 and 0016 also a top-level `comptime` without `{`, an empty statement, `unit` in type position and a `` }` `` without an open token sequence, #202; in injected tokens, also an empty token sequence, at its `` }` ``, #210; since decision 0017 also a malformed parameter list, a body after an extern header, a missing body, `unsafe` without `{` or `extern`, and stray top-level tokens as "expected a declaration, found …", #250; since decisions 0020, 0021 and 0022 also a class without a name, a token that cannot start a member, a malformed field or a field initializer, an access keyword outside a class, `x::I32` in a parameter, an unclosed argument group of a type position, "unexpected `::`" after a left side that is no name or call, a `::` without a name, a named class outside the top level, `class` without `{`, "unexpected `$(`" outside a token-sequence literal and an empty splice, #330; since #336 an empty injected sequence is "expected a declaration, found the end of the token sequence" with the help `inject one or more declarations`, and in a class-level block "expected a member, …" with the help `inject one or more fields or static functions`) | `backseat-syntax` structural parser and expression stage (#116, #202, #250, #330); `backseat-sema` injection (#210) |
| `E0022` | unclosed delimiter (`{`; since decision 0016 also a token sequence, and a `{` that a `` }` `` leaves unclosed, #202; also in injected tokens, #210; since decisions 0020 and 0021 also the `{` of a class, which ends before the next `class`, and a splice `$(`, #330) | `backseat-syntax` structural parser (#116, #202, #330) and expression stage (#330), parsing injected tokens (#210) |
| `E0023` | syntax not supported yet (parenthesized expressions, nested blocks, integer literal suffixes; since decision 0009 also runtime `let` and compile-time blocks in function bodies, #125; since decision 0013 also bindings in compile-time blocks, and no longer a `;`, #202; since decision 0016 also an injected compile-time block, #210; since decision 0017 also unsafe functions, ABI names and bindings in unsafe blocks, and no longer parameters, #250; since decisions 0020 and 0022 also access modifiers, extern declarations in classes, nested classes and compile-time blocks in anonymous classes, #330; from #332 until #337 also anonymous classes in expressions and, since #333, in field types; since decision 0020 also, reported by `backseat-sema`, a path that is not called, ``paths that are not called are not supported yet``, and a path whose left side in the body of a compile-time-only function is not known in advance, ``paths that depend on a parameter are not supported yet``, since decision 0022 also a path whose left side is the `This` of an anonymous class in its field types and headers, with the label "not known before the class is created" and the note ``this type is only known when the class is created``, until #336 also a compile-time block of a class and an injection that contains a class, #333; since #336 an injected compile-time block is ``injecting compile-time blocks is not supported yet``, also inside an injected class or injected by a class-level block) | `backseat-syntax` lexer, structural parser and expression stage (#116, #125, #202, #250, #330); `backseat-sema` injection (#210, #333), class checks (#333) and type checking (#332, #333) |
| `E0024` | operator not in the operator environment ("unsupported operator …") | `backseat-syntax` expression stage (#116) |
| `E0025` | expression nested too deeply | `backseat-syntax` expression stage (#116) |
| `E0026` | input is not a Backseat source file (extension not `.bs`) | `backseat-driver` (`DriverError::code`), reported by `backseat-cli` (`check`, `build`, `dump`, `fmt`) (#116) |
| `E0027` | source file cannot be read | `backseat-driver`, reported by `backseat-cli` (`check`, `build`, `dump`, `fmt`) (#116) |
| `E0028` | source file is not valid UTF-8 | `backseat-driver`, reported by `backseat-cli` (`check`, `build`, `dump`, `fmt`) (#116) |
| `E0029` | source file exceeds a compiler limit (file size, number of files) | `backseat-driver`, reported by `backseat-cli` (`check`, `build`, `dump`, `fmt`) (#116) |
| `E0030` | invalid output path (no file name can be derived, or it is the source file) | `backseat-driver`, reported by `backseat-cli` (`build`) (#116) |
| `E0031` | output cannot be written (temporary directory, object file, dump on stdout, formatted source file) | `backseat-driver` and `backseat-cli` (`build`, `dump`, `fmt`) (#116) |
| `E0032` | linker driver cannot be run (not found, cannot be started; since decision 0023 also the LLD linker of the musl target and a musl build without `BACKSEAT_MUSL_DIR`, #93) | decision 0023 §3; `backseat-driver`, reported by `backseat-cli` (`build`) (#116, #93) |
| `E0033` | linking failed (since #255 also a call of an extern function that no linked library defines, reported with the linker's message) | `backseat-driver`, reported by `backseat-cli` (`build`) (#116) |
| `E0034` | internal compiler error (since #134 also an internal error of a compile-time evaluation, `BirBuildError::Evaluation`; since #159 also a canceled analysis, `InternalError::Canceled`; since #208 a token-sequence literal without a handle, `BirBuildError::MissingTokenSequenceHandle`; since #209 an internal error of a compile-time block, `BirBuildError::Block`, including an AST transaction that cannot begin, commit or roll back, and a block that failed in a file without errors, `BirBuildError::UnexpectedBlockFailure`; the interim messages of #251–#255 for extern declarations, unsafe blocks, parameters and extern calls no longer occur) | `backseat-driver`, reported by `backseat-cli` (#116) |
| `E0035` | file would be reformatted (`fmt --check`) | `backseat-cli` (#116) |
| `E0036` | the language server's connection to the client failed | `backseat-cli` (`lsp`) (#116) |
| `E0037` | `comptime` inside a compile-time context (nested `comptime`; since decision 0013 also anywhere in a compile-time block; since decisions 0020 and 0021 also in a type position and in a splice of a literal in a compile-time context, #330) | decision 0009 §5, decision 0013 §5, decision 0020 §7, decision 0021 §4; `backseat-syntax` expression stage (#125, #202, #330) |
| `E0038` | a compile-time-only binding is used at runtime; since decision 0022 not reported in the body of a compile-time-only function, whose `comptime` code is evaluated per call (#337) | decision 0009 §7; `backseat-sema` name resolution (#133) |
| `E0039` | a value that is not `I32` is transferred to runtime (since decision 0013 also a `Unit` value, #207; since decision 0016 also a token sequence, #208; since decision 0020 also a type, #332); since decision 0022 not reported in the body of a compile-time-only function, where `comptime e` has the type of `e` (#337) | decision 0009 §8, decision 0013 §4, decision 0016 §2, decision 0020 §6; `backseat-sema` type checking (#133, #207, #208, #332) |
| `E0040` | a function is called through a compile-time binding (not supported yet) | decision 0009 §8; `backseat-sema` type checking (#133) |
| `E0041` | a compile-time evaluation depends on its own result (evaluation cycle; since decision 0020 also through the type positions of a function header that are evaluated at compile time, labeled ``needs the signature of `f` ``, #332; since #336 also through field types, labeled ``needs the type of field `b` `` and ``…, which is still being fixed`` on the last one, with the note `cycle: type@2:8 → type@3:8 → type@2:8`, and a field type that asks for a field of its own class at or after its own position) | decision 0010 §7, decision 0020 §7, decision 0021 §10 and §11; `backseat-sema` compile-time evaluation (#134, #332, #336) |
| `E0042` | a compile-time evaluation exceeded its step budget (since decision 0014 also the run of a compile-time block, at its `comptime`) | decision 0011 §6, decision 0014 §4; `backseat-sema` compile-time evaluation (#134, #209) |
| `E0043` | a compile-time evaluation exceeded the call depth limit (since decision 0014 also the run of a compile-time block) | decision 0011 §6, decision 0014 §4; `backseat-sema` compile-time evaluation (#134, #209) |
| `E0044` | a compile-time evaluation is nested more deeply than the nesting limit (also a cycle with more evaluations than the limit; since decision 0014 also the run of a compile-time block, which counts as one level) | decision 0011 §1 and §6 (amendment), decision 0014 §3; `backseat-sema` compile-time evaluation (#162, #209) |
| `E0045` | a compile-time read of an environment variable without the capability `ReadEnv` of the execution policy | decision 0015 §4 and §10; `backseat-sema` capability gate (#213) |
| `E0046` | a compile-time read of an environment variable that is not set or whose value is not valid Unicode or not an `I32` | decision 0015 §4 and §10; `backseat-sema` capability gate (#213) |
| `E0047` | the argument of `read_env` is not a single identifier | decision 0015 §4 and §10, decision 0016 §3; `backseat-sema` capability gate (#213) |
| `E0048` | a compile-time-only operation is reachable at runtime from `main`: a call of a function whose signature involves `TokenSequence` or a token-sequence literal (#208; since decision 0017 also a function with a `TokenSequence` parameter, with a note naming the parameter, #252), a call of the intrinsic `read_env` (#213) or `inject` (#210); since decision 0020 also a type used as a value (help: ``a type can be used in a type position or inside `comptime` ``) and a call of a function whose signature involves `Type`, with a note naming the type (help: ``call it in a type position, e.g. `x: Make()`, or inside `comptime` `` for a function that returns `Type`, otherwise ``call it inside `comptime` ``, #332); since decision 0022 also an anonymous class expression, ``a class can only be created at compile time``, labeled at its `class` keyword (#337), and `This` used as a value in a static function of a created type that the program calls at runtime, with the call chain through ``class@2:5::get`` | decision 0015 §5 and §10, decision 0016 §2 and §10, decision 0017 §2 and §11, decision 0020 §6; `backseat-sema` runtime call graph, after all compile-time blocks (#208, #213, #210, #252, #332) |
| `E0049` | `inject` is executed by an evaluation that is not the run of a compile-time block (a `comptime` expression or a `comptime let` initializer; since #336 also a field type) | decision 0016 §3 and §10; `backseat-sema` injection (#210) |
| `E0050` | an extern function is called at compile time: a `comptime` expression, a `comptime let` initializer or a compile-time block reaches a call of an extern function, which the interpreter cannot call (detected when the call is executed) | decision 0017 §7 and §11; `backseat-sema` compile-time evaluation (#254) |
| `E0051` | a call of an extern function outside an unsafe context (an `unsafe { … }` block) | decision 0017 §4 and §11; `backseat-sema` type checking (#253) |
| `E0052` | an extern declaration without `unsafe` | decision 0017 §3 and §11; `backseat-syntax` structural parser (#250) |
| `E0053` | an extern declaration without a C counterpart: an extern function named `main`, a parameter of type `Unit`, `TokenSequence` as a parameter or return type; since decision 0020 also `Type`, written or as the value of a type position, with the note `types exist only at compile time` (#332) | decision 0017 §3, §6 and §11, decision 0020 §6; `backseat-sema` name resolution (#253, #332) |
| `E0054` | a parameter is used in a compile-time context (the operand of `comptime`, the initializer of a `comptime let`; since decision 0020 also the left side of a path, `x::g()`, whose secondary label "compile-time context starts here" is on the path, #333); since decision 0022 not reported in the body of a compile-time-only function (#337) | decision 0017 §2 and §11, decision 0020 §8; `backseat-sema` name resolution (#252, #333) |
| `E0055` | a name that violates the naming convention: a class, a function or static function returning `Type`, a parameter of type `Type` or a `comptime let` binding holding a `Type` or a function that returns `Type` that does not start with an uppercase letter, or any other function, static function, parameter, binding or field that does not start with a lowercase letter (``class `point` must start with an uppercase letter``); the first character that is not `_` decides, and caseless names pass; extern function names, the module-level `main` and names whose type has an error are not checked; labeled on the name, with the help ``rename it to `Point` `` (the first letter converted by the full Unicode case mapping), or `choose another name` with a note if that gives a keyword, `This` or the same name, and a note with the reason wherever the type decides the case (`` `box` returns `Type`, so it names a type ``, `` `Make` returns `I32`, not `Type` ``; not for classes and fields); a name that came through a splice gets no rename help but the note `the name comes from this splice`, and the splice gets that label if the name was taken over from another literal (#335); also any declaration named `This`, `` the name `This` is reserved for the enclosing class `` with the help `choose another name`; independent of the other checks, so the declaration is still built and evaluated; since decision 0022 also the members of anonymous classes: a field is lowercase, also if its type depends on a value, and a static function is checked by its return type if that is known before the class is created (#337) | decision 0019 §12, decision 0020 §5, §10 and §15; `backseat-sema` name resolution (#334) |
| `E0056` | a field index out of range in `FieldType` or `field_name`: ``field index 2 is out of range for `P`, which has 2 fields`` (`has no fields`, `has 1 field`; `so far` while the class still has an unfinished block, with a note that names the block if written fields come after it, and the note `only classes have fields` for a type that is not a class), labeled "out of range" on the index argument, with the call-stack labels and the site label; it fails the evaluation (a block rolls back); since decision 0022 also on a type being created, which has the fields appended so far (``which has 1 field so far``), with the call-stack and site labels and without a block note (#337) | decision 0021 §1, §10 and Diagnostics; `backseat-sema` compile-time evaluation (#336) |
| `E0057` | a value that cannot be spliced into a token sequence: at type checking a value of type `Unit` (``a value of type `Unit` cannot be spliced into a token sequence``) or a function or extern function (``the function `main` cannot be spliced into a token sequence``), with the note ``only `I32`, `TokenSequence` and named types can be spliced``; at evaluation a negative `I32` (``a negative value cannot be spliced: `-3` ``), with the call-stack labels, the site label and the help `the language has no unary minus yet`, which fails the evaluation (a block rolls back); the primary label "cannot be spliced" is on the splice from `$(` to its `)`; since decision 0022 at evaluation also an anonymous type, ``the anonymous type `class@3:5` cannot be spliced: it has no name`` (#337) | decision 0021 §6 and Diagnostics; `backseat-sema` type checking and evaluation (#335) |
| `E0058` | a class value: a class type (a declared class, `This`, or the value of a type position) as a parameter or return type of a function, a static function or an extern declaration (there instead of `E0053`), reported once the type position's value is known, labeled "a class type", with the note `` `Point` is a class, and classes have no values yet `` and the help ``pass the class itself as a compile-time parameter `T: Type` ``; the signature has the error type there; since decision 0022 also an anonymous class expression as a parameter or return type, and at the creation of an anonymous type a class type in the header of one of its static functions, with the call-stack and site labels, which fails the creation (#337) | decision 0020 §9 and §15; `backseat-sema` name resolution (#333) |
| `E0059` | a path names no static function: ``type `I32` has no static functions`` (note `only classes have static functions`) or ``no static function `seen` in class `Point` `` on the name after `::`, with the note `` `x` is a field of `Point`, not a static function `` if a field has the name; since #337 also for a created type, ``no static function `nothing` in class `class@2:5` ``; reported once the left side's value is known; since #336 kept like `E0005` when a block or field type needs a static function that is written after an unfinished block of its class (secondary label "written after the block", note ``a class is built in source order: `later` is written after `comptime@2:5`, which had not finished``, help `move it before the block`) or that only a later block injects (help ``move that block before this one``) | decision 0020 §8 and §15, decision 0021 §9 and §12; `backseat-sema` type checking (#333, #336) |
| `E0061` | a class contains itself by value: ``class `Node` contains itself``, labeled on the type position of the first field of the cycle, "contains `B`", with one label per further field, "`B` contains `A` here", the note ``cycle: A.b → B.a → A`` (a created type by its printed name, `class@2:5`) and the help ``a field holds its value directly, so the class would have infinite size; remove the field``; for declared classes once per strongly connected component, at the class that comes first, after the last block; for an anonymous type at the completion of its creation, with the call-stack and site labels, which fails the creation | decision 0022 §5 and §11; `backseat-sema` (#337) |

## 7. Testing strategy

Compiler development requires whole-program fixtures as well as ordinary Rust unit tests. Keep focused unit tests alongside implementation code. Use a shared fixture harness for program-level tests, initially in the workspace or a dedicated test package as appropriate. The repository-wide `tests/` directories are fixture organization; Cargo will not automatically discover them without a test target or harness.

| Test category | Purpose |
| --- | --- |
| Rust unit tests | Validate isolated algorithms, data structures and interfaces |
| Syntax snapshots | Tokens, CST structure, losslessness and error recovery |
| Semantic tests | Name resolution, typing, visibility, effects and conformance |
| AST snapshots | Transformations, generated declarations, provenance and transactions |
| BIR snapshots | Control flow, places, ownership operations and cleanup |
| Compile-pass / compile-fail | Accepted and rejected Backseat programs with expected diagnostics |
| Compile-time execution | Interpreter behavior, capability restrictions and resource limits |
| Native execution | Build, link, run and verify exit status or observable output |
| Differential execution | Compare interpreted and compiled behavior for the same supported program |
| Formatter tests | Comment preservation, idempotence and semantic preservation |
| IDE tests | Queries, incomplete input, edits, invalidation and protocol behavior |
| Fuzzing (later) | Ensure malformed source cannot easily crash or hang the frontend |

Use `insta` snapshots where inspecting structured output helps. Do not replace meaningful semantic assertions with indiscriminate snapshotting. Snapshot changes must be reviewed as behavioral changes, rather than blindly accepted.

### 7.1 Fixture conventions

Use `.bs` programs as the main end-to-end fixture format, with adjacent expectation files for output, exit status, required diagnostics and relevant configuration. Keep negative cases small and focused; a test for an ownership error should not pass merely because parsing failed first.

The concrete convention is defined in [decision 0002](../decisions/0002-test-fixture-conventions.md) and implemented by the `backseat-fixtures` crate. Its crate documentation (`cargo doc -p backseat-fixtures --open`) explains the expectation format, how to add a fixture and how a test target plugs in its outcome function.

The fixtures live in `tests/syntax/`, `tests/semantics/`, `tests/comptime/` (compile-time code: passing programs evaluated at compile time and rejected ones, such as a runtime use of a compile-time-only binding, an ineligible transfer, unbounded recursion and an evaluation cycle), `tests/classes/` (classes, static functions and paths), `tests/inject/` (compile-time blocks that inject declarations: passing programs that call an injected function before and after the block, run several blocks in source order, inject through helpers, and see an earlier block's or their own injections; rejected ones with a duplicate injection, a block that fails after an injection and rolls back, a denied capability, a name only injected by a later block, a syntax error in injected tokens, an injected block, an injected class and an injected function that collides with a class, `inject` outside a block, an unsupported intrinsic and an error in injected code) and `tests/codegen/`. The fixtures of Milestone 3a.1 ([decision 0017](../decisions/0017-first-output-slice.md)) are spread over these categories: in `tests/codegen/`, the reference program `hi` and the examples `pick` and `print`, parameters of type `Unit` and `TokenSequence`, parameters passed on at runtime and at compile time, a C `void` function, unsafe blocks in every position and an extern call only in a function that `main` never reaches; in `tests/semantics/`, `tests/comptime/` and `tests/syntax/`, the rejected programs of `E0050`–`E0054`, of the extended `E0002`, `E0004`, `E0010`, `E0012` and `E0048` and of the new `E0021` and `E0023` messages. The syntax of Milestone 3b ([decisions 0020–0022](../decisions/0020-classes-and-type-values.md), #330) has a fixture in `tests/syntax/` for each new or changed `E0021`, `E0022`, `E0023` and `E0037` diagnostic of classes, type positions, paths, anonymous classes and splices. The type `Type` and type values (#332) have the passing program `tests/codegen/type-positions` (header type positions with calls, built, run and interpreted) and rejected programs in `tests/semantics/` (`E0007`, `E0011`, `E0039` and `E0048`; the interim `E0023` of a path in a type position became the passing program `tests/semantics/path-in-type-position` with #333). Classes, static functions and paths (#333) have fixtures in `tests/classes/`: passing programs where `main` calls a static function at runtime and inside `comptime` with the same result, and a static `main` beside the entry point; rejected programs with `E0058`, `E0059`, `E0001` for a static `main` and `E0006` for `This` outside a class. Class construction and reflection (#336) have fixtures in `tests/reflection/`: the passing programs `reflect` (`examples/reflect.bs`) and `module-half` (a module-level block that injects a class and a later one that reflects on it), built, run and interpreted; rejected programs with the kept `E0005` of the swapped module half, `E0056`, `E0041` of a field type, `E0049` in a field type, `E0004` of an injected member, the empty member injection (`E0021`), an injected block in a class (`E0023`), `E0059` for a static function written after a block and for one injected later, and the kept `E0006` of a field type. Splices (#335) have fixtures in `tests/inject/`: the passing program `splices`, whose block injects a sequence that splices a type name, the tokens of another literal and an integer, built, run and interpreted; rejected programs with `E0057` for a `Unit` value and for a function, and an `E0005` labeled at tokens taken over from another literal. A negative value, the other `E0057`, needs a granted capability to reach a splice and is covered by `backseat-sema/tests/splices.rs` instead. The naming convention (#334) has the rejected program `tests/semantics/lowercase-type-producing-function` (`E0055`, decision 0019 §14), and `tests/inject/spliced-name-violates-convention` (#335) the `E0055` of a function name taken over through a splice, without rename help. Anonymous classes, compile-time-only functions and self-containing classes (#337) have fixtures in `tests/factories/`: the passing programs `freshness` (exit 0), `identity-after-injection` (exit 1) and `compile-time-only-size`, built, run and interpreted; rejected programs with `E0056` during a creation, `E0061` of declared classes and of a created type, `E0048` for a class created at runtime, the `E0005` of a factory's parameter in a static function body, `E0058` at creation, `E0057` for an anonymous type and `E0055` for a member; and for the static functions of created types the passing programs `static-function-at-runtime` and `static-function-at-compile-time` (the same function called at runtime and inside `comptime`, exit 2), rejected programs with `E0059` for a created type, `E0048` for `This` at runtime in such a function, one `E0012` reported once for two types, and `E0055` and `E0005` for an anonymous class in a compile-time block. Discovery walks `tests/` recursively, so a new category directory needs no registration. They are run by the `fixtures` test target of `backseat-driver` (`crates/backseat-driver/tests/fixtures.rs`, `harness = false`), which compiles each fixture through the driver API, builds every program without errors (also without a `[run]` table, so back-end errors fail every fixture) and runs it if the fixture has a `[run]` table, with empty standard input and the fixture's timeout. Every fixture with a `[run]` table is also a differential test: the target interprets `main` with `Compilation::interpret_main` (the compile-time interpreter with the default execution policy), and the harness checks that the low 8 bits of the result equal the expected exit status ([decision 0002 §4](../decisions/0002-test-fixture-conventions.md#4-matching-rules), [decision 0010 §9](../decisions/0010-interpreter-and-host-interface.md#9-differential-execution)). If the interpretation stops at a call of an extern function, which the interpreter cannot call (`InterpretOutcome::ExternCall`), the comparison is not applicable (`ObservedInterpretation::NotApplicable`): the differential check passes, and only the native result, the exit status and `stdout`, is checked ([decision 0017 §8](../decisions/0017-first-output-slice.md#8-testing-and-differential-execution)). A fixture needs no key for this, and a program whose `main` never reaches an extern call is compared as before. The program runs without network access ([decision 0002 §3](../decisions/0002-test-fixture-conventions.md#3-expectation-kinds), [#110](https://github.com/mgerhold/backseat/issues/110)): the target starts it with `unshare --user --map-root-user --net -- <program>` (util-linux, from the dev shell), so it runs in a new network namespace whose only interface is a loopback interface that is down. `unshare` replaces itself with the program, so the timeout kills the program itself. If the namespaces cannot be created, the program is not run and the fixture fails with a message that names the cause; this needs unprivileged user namespaces, which Ubuntu 23.10 and later restrict through AppArmor (allow them with `sudo sysctl -w kernel.apparmor_restrict_unprivileged_userns=0`, as CI does, [§8.1](#81-ci-workflow)). The trial `run-step/no-network` of the same target runs a probe through the same run step and checks that it sees only the interface `lo` and that connecting a UDP socket to a TEST-NET-1 address fails with "network unreachable". It links with `clang` from `PATH` (the dev shell's), regardless of `BACKSEAT_LINKER`. `.gitattributes` checks out `.bs` files with LF line endings, except in `tests/syntax/line-endings/`, whose files keep their bytes verbatim. `cargo test --workspace --locked` runs every fixture as its own test; to run only the fixtures, or a single one by its test name:

```sh
cargo test -p backseat-driver --test fixtures
cargo test -p backseat-driver --test fixtures -- semantics/unresolved-call
cargo test -p backseat-driver --test fixtures -- --list
```

The reference program `examples/answer.bs` ([roadmap §3](roadmap.md#reference-program)) is built and run by a test of `backseat-driver` (`tests/build.rs`) and is also the fixture `tests/codegen/answer`. The same test builds and runs the compile-time examples `examples/comptime-answer.bs` and `examples/comptime-let.bs` ([roadmap §4](roadmap.md#4-milestone-2--compile-time-execution)), expects exit status 42 from all three and checks that the BIR of `main` in both compile-time examples contains the constant 42 and no call of `answer`. It also builds and runs the Milestone 3a reference programs `examples/inject-answer.bs` and `examples/inject-helper.bs` ([roadmap §5.1](roadmap.md#51-milestone-3a--injection-transactions-and-the-capability-gate)), expects exit status 42 and checks that the injected `answer`, which `main` calls, is marked with its originating block and `inject` call in the BIR. It builds and runs the Milestone 3a.1 reference program `examples/hi.bs` ([roadmap §5.1.1](roadmap.md#511-milestone-3a1--first-output)), expects `Hi` and a line feed on standard output and exit status 0, and checks that `main` calls the extern function `putchar` in the BIR; the same program is the fixture `tests/codegen/hi`, which checks its standard output. The tests that use the examples read them from `examples/`, not from copies.

Tests should be reproducible without network access or interactive input. External capabilities needed by tests should use explicit policies and controlled temporary resources. Set time or instruction bounds for potentially nonterminating test programs.

### 7.2 Test coverage

Coverage of the Rust compiler code is measured with [`cargo-llvm-cov`](https://github.com/taiki-e/cargo-llvm-cov) (source-based, rustc `-C instrument-coverage`); the tool choice, the gating policy and the exclusion rules are defined in [decision 0004](../decisions/0004-test-coverage.md). The dev shell provides `cargo llvm-cov` and points `LLVM_COV` and `LLVM_PROFDATA` at the pinned LLVM, whose version matches rustc's (`rustc -vV`). The command that CI runs is:

```sh
nix develop --no-update-lock-file --command cargo llvm-cov --workspace --locked --fail-under-lines 90
```

It runs all test targets of the workspace (unit tests, the tests that run the `backseat` executable and the LLVM-linked tests), prints a per-file table of region, function and line coverage, and fails if total line coverage is below 90 %. The instrumented build uses its own target directory, `target/llvm-cov-target`. Further reports reuse the collected profile data without rerunning the tests:

```sh
cargo llvm-cov report --html --output-dir target/coverage   # target/coverage/html/index.html
cargo llvm-cov report --lcov --output-path target/coverage/lcov.info
```

Doctests and branch coverage are not measured, since both need a nightly compiler. Write tests that check behavior, not tests that only execute lines; use the report to find untested behavior in new code.

### 7.3 Test suites

`cargo test --workspace --locked` runs all of them; besides the unit tests in the crates, they are:

| Area | Tests |
| --- | --- |
| Syntax | `backseat-syntax/tests/`: `insta` snapshots of tokens, CSTs and diagnostics, and `lossless.rs`, which checks over a corpus (including compile-time blocks, expression statements, `unit` and token sequences of decisions 0013 and 0016, parameters, extern declarations and unsafe blocks of decision 0017, and classes, members, type positions, paths, anonymous classes and splices of decisions 0020–0022), every prefix of the reference programs of Milestones 1, 2, 3a and 3b (`examples/reflect.bs`) and of the example programs of decision 0017, and generated inputs that the tokens and the CST reproduce the input byte for byte, including whitespace and comments, and that parsing does not panic; `class_syntax.rs` snapshots the CST and the diagnostics (code, message, labels, notes and help) of the syntax of Milestone 3b: classes and their recovery, type positions, paths, anonymous classes, splices and the member entry point `parse_members` (#330); `origins.rs` parses tokens with origins (`parse_with_origins`, #335): spans of taken-over and created tokens, a node over tokens of several literals, the end of the tokens at the given closer, tokens without spans and the members fragment |
| AST | `backseat-ast/tests/`: storage, provenance, edits and identity (`edit.rs`), transactions with generated edit sequences whose rollback restores the store (`transaction.rs`) and lowering snapshots, also of the Milestone 3a reference programs, read from `examples/inject-answer.bs` and `examples/inject-helper.bs`, and of the Milestone 3a.1 reference program and the examples `pick` and `print` of decision 0017 (#251); classes, fields, type positions, paths, anonymous classes and splices with their IDs, parents and provenance, erroneous members, injected members and classes, the building methods and expression slots of the new nodes, deep nesting and snapshots, also of the Milestone 3b reference program, read from `examples/reflect.bs` (`classes.rs`, #331); `tests/common/mod.rs` holds the node builders shared by `edit.rs` and `transaction.rs` |
| Semantics and BIR | `backseat-sema/tests/` (name resolution, type checking, entry point, BIR construction, compile-time code and its evaluation: values, constants in the BIR, cycles, budgets and their rendered diagnostics, the evaluation units, cancellation of the queries; unit tests in `evaluation.rs` cancel deterministically at a chosen evaluation or host request and check that nothing canceled is memoized; unit tests in `walk.rs` check the order of the events of the shared walk of expression trees, the skipping of children and a walk of a tree far deeper than the parser accepts), `capability_gate.rs` in `backseat-sema/tests/` (the intrinsic `read_env` with a deterministic environment provider, never the process environment: granted and denied reads, `E0045`–`E0048` and their rendered diagnostics, the uses of the intrinsic that name resolution and type checking reject, an unsupported intrinsic as an unresolved name, and the read log: one read per variable and revision, kept by a rolled-back block, after cancellation and across repeated runs, and a new read in a new revision), `unit.rs` in `backseat-sema/tests/` (the unit type and expression statements of decision 0013: their types, evaluation and interpretation, the BIR of the evaluation units and their diagnostics), `token_sequences.rs` in `backseat-sema/tests/` (the type `TokenSequence`, literals, their handles and compile-time values, every rejected use, and the runtime call graph of `E0048`), `types.rs` in `backseat-sema/tests/` (the type `Type` and type values of decision 0020 §6 and §7: type names as values, `E0008`, `E0011`, `E0038`, `E0039`, `E0048` with its notes and `E0053`; header type positions with calls as evaluation sites, evaluated once, their units, `E0007`, unknown names, a failing site without cascade, cycles through signatures, the nesting limit, anonymous classes as type positions, and diagnostics kept by a compile-time block that needs a header site), `classes.rs` in `backseat-sema/tests/` (declared classes of decision 0020: the shared namespace and the member namespace with `E0004`, a class named `Type`, type handles keyed by declaration, field types and field sites with their errors for every field, lookup inside a class, static functions checked like module-level functions with the same results at runtime and at compile time, qualified names, `E0048`, a static `main` and `E0001`, `fnN` numbering, `This` inside and outside a class, `E0058` without cascades and `E0011` for a class), `class_blocks.rs` in `backseat-sema/tests/` (class construction of decision 0021 §9–§14, #336: blocks and fields in walk order, the members a block sees, fixed field types and their records, injected fields, static functions and classes, duplicates, the empty injection, injected blocks, kept diagnostics with their labels, notes and help, `E0041` through field types and the revision steps of construction), `reflection.rs` in `backseat-sema/tests/` (the intrinsics `field_count`, `FieldType`, `field_name` and `same_type`: on complete and incomplete classes and other types, `E0056` with its wordings, `examples/reflect.bs` and its constructed program), `paths.rs` in `backseat-sema/tests/` (paths: `This::` and `Point::`, the checks of the call, bindings, sites and chains on the left, nested left sides without a unit and their failures labeled at the outer site, `E0006`, `E0007`, `E0054` and `E0059` with their notes, `E0059` after a site's value is known, and the interim `E0023` of uncalled and parameter-dependent paths), `blocks.rs` in `backseat-sema/tests/` (compile-time blocks as scheduled actions: the check of a block's body, its run with fresh budgets, its outcome, the diagnostics of a failed block, the constructed program and the cancelable queries), `transactions.rs` in `backseat-sema/tests/` (the transactional view: a block's run reads the store as it stands, a temporarily inconsistent state is a recoverable result, and no query returns a result derived in another transaction state after a rollback or commit), `inject.rs` in `backseat-sema/tests/` (the intrinsic `inject`: both reference programs of #189, read from `examples/inject-*.bs`, with `main` calling the injected `answer` in the runtime BIR, the order of insertion, handles of injected literals, syntax errors in injected tokens, injected blocks, injected classes and their members, empty sequences, duplicates, also of a class and an injected function, a block that fails after an injection and is rolled back, a denied `read_env` that rolls back the block's injections, `E0049`, `E0048`, kept `E0005` diagnostics reported with a note after the last block, and errors in injected code labeled by provenance); `parameters.rs` in `backseat-sema/tests/` (parameters of decision 0017: their types, scope and shadowing, duplicates, `E0054` in every compile-time context, argument counts and types, `E0048` for a `TokenSequence` parameter, and the same results at runtime and at compile time), `externs.rs` in `backseat-sema/tests/` (extern functions and unsafe blocks: `E0051` and the lexical unsafe context, `E0053`, the shared namespace, an extern `main`, `E0050` with its call chain in a `comptime` expression and in a compile-time block, which rolls back, interpreting a run that reaches an extern call, and injected extern declarations), `splices.rs` in `backseat-sema/tests/` (splices of decision 0021 §4–§8, #335: injected integers, sequences and type names, the splice terminator in the BIR, evaluation from left to right with a new handle per evaluation, tokens side by side that stay separate, origins through several splices and nested literals, the handle table across revisions, `E0038`, `E0054` and `E0048` in and around splices, `E0057` at type checking and at evaluation with rollback and their rendered diagnostics, the step cost, errors and syntax errors at created and taken-over tokens, the end of a created sequence at its creating literal's closer, and `Provenance::splice` of injected names); `factories.rs` in `backseat-sema/tests/` (anonymous classes and compile-time-only functions of decision 0022, #337: freshness, creation order and reflection during creation, the scope of the members with the `E0005` note and help, per-call evaluation without units, the `Outer` example, `E0048`, `E0055`, `E0057`, `E0058`, `E0061` of declared classes, through a factory and of a created type; unit tests in `created.rs` check the creation log: reuse after an injection with one created type, a new type when a reflected class grew, failed creations and the numbering of copies of an injected literal); `backseat-sema/tests/common/mod.rs` holds the `Analyzed` harness with its label positions and function lookup, shared by `blocks.rs`, `capability_gate.rs`, `classes.rs`, `evaluation.rs`, `externs.rs`, `inject.rs`, `naming.rs`, `nesting.rs`, `parameters.rs`, `paths.rs`, `splices.rs` and `transactions.rs`; `naming.rs` in `backseat-sema/tests/` (the naming convention, `E0055`, #334: each kind of declaration in both halves, type-valued parameters and bindings, underscores, caseless and titlecase names, the exceptions, the help and its adaptations, the notes, declarations named `This` without a cascade, injected declarations, names from a splice with the splice note and without rename help (#335) and the independence from the other checks); `parse_tokens.rs` in `backseat-syntax/tests/` (parsing injected tokens with spans in the file), `backseat-ir/tests/` (BIR dump, also of a single function, intrinsic calls and copies, splices, the steps of a class creation, parameter locals and extern functions) |
| Native code | `backseat-codegen-llvm/tests/` (LLVM smoke test, lowering snapshots, also of parameters, of extern functions declared and called with the C calling convention and of static functions named by their path, a function that splices lowered as a trap, object emission), `backseat-driver/tests/` (`check`, `dump` and `build` through the driver API, including checking the compile-time examples, building and running `examples/answer.bs`, `examples/comptime-answer.bs` and `examples/comptime-let.bs` with the constant instead of the call of `answer` in the BIR of `main`, checking, building and running `examples/inject-answer.bs` and `examples/inject-helper.bs` with `main` calling the injected `answer`, building and running `examples/hi.bs` with its standard output, an extern function that no library defines as a linker error, an unused one that needs no definition, the fixture `codegen/extern-call-in-unreached-function`, whose interpretation returns instead of stopping at an extern call, a canceled analysis as an internal error, and since [decision 0023](../decisions/0023-portable-executables.md#7-tests) static musl executables of the default target (static PIE without interpreter, identical relinks, `hi` run in an empty root with `unshare --user --map-root-user --mount --root`), smoke tests of `answer` and `hi` on `x86_64-unknown-linux-gnu`, and the errors for a missing musl directory or LLD), `capabilities.rs` in `backseat-driver/tests/` (a capability granted through the execution policy with a fixed environment works in `check`, `dump` and `build`, a read without a grant is `E0045`, and changing the grants or the environment recomputes), `dump.rs` in `backseat-driver/tests/` (also: the AST and BIR dumps show the outcomes of blocks and the injected functions with their origin), `backseat-driver/tests/common/mod.rs` (loading a program and dumping it, shared by `capabilities.rs` and `dump.rs`), `execution_policy.rs` in `backseat-driver/tests/` (a policy set with `Compilation::set_execution_policy` applies to checking, building and dumping: a small step budget, call-depth limit and nesting limit report `E0042`, `E0043` and `E0044`, and setting a policy after a query recomputes), unit tests of `Compilation::interpret_main` in `backseat-driver` (a returned value, not performed for errors or a missing `main`, an exhausted step budget and an exceeded call-depth limit with their messages, a refused intrinsic call, which is not named as a frame, a run that stops at an extern call, also an injected one, and one that never reaches it, cancellation as an internal error) |
| Program fixtures | the `fixtures` target of `backseat-driver` ([§7.1](#71-fixture-conventions)), which builds, runs and interprets the fixtures (differential execution), including those of compile-time code in `tests/comptime/`, of injection in `tests/inject/` and of Milestone 3a.1, whose programs that call C functions check their standard output; the harness's self-tests in `backseat-fixtures/tests/` (every mismatch kind, including a differential mismatch whose message names the interpreted value, the expected exit status and the native termination, and the not-applicable comparison of a run that stops at an extern call) |
| CLI | `backseat-cli/tests/`, which run the built executable: `check` and `build`, with snapshots of the diagnostics of the fixtures `inject/name-injected-by-later-block` and `inject/denied-capability` (the command line grants no capability), `dump` snapshots of every stage of the reference program and of `dump bir` with and without `--comptime` for the Milestone 2 reference programs, read from `examples/comptime-answer.bs` and `examples/comptime-let.bs`, of `dump ast` and `dump bir` of the Milestone 3a reference program, read from `examples/inject-answer.bs`, with the injected `answer` and its origin, of `dump ast` with the three block outcomes, of every stage of the Milestone 3a.1 reference program, read from `examples/hi.bs`, and of `dump bir --comptime` and `dump llvm-ir` of a program with parameters, and of an injected extern declaration, and `dump tokens`, `dump cst` (#330) and `dump ast` (#331) of the Milestone 3b reference program, read from `examples/reflect.bs`, and `dump bir --comptime` and `dump llvm-ir` of a program whose header type positions call functions returning `Type` (#332), and `dump bir` with and without `--comptime` and `dump llvm-ir` of a program with classes, static functions and paths (#333), and `dump ast` with the injected members, `dump bir` with and without `--comptime` and `dump llvm-ir` of `examples/reflect.bs` (#336); `dump bir` with and without `--comptime` and `dump llvm-ir` of a program whose created types have static functions called at runtime, and `dump bir` of the fixture `factories/identity-after-injection` with a single `get` (#337); a `check` snapshot of `E0055` (the fixture `semantics/lowercase-type-producing-function`, #334); `build` of `examples/hi.bs` with its output `Hi`, an unresolved extern function as a linking failure, and snapshots of `E0050` with its call chain (the fixture `comptime/extern-call-at-compile-time`) and of `E0051` (the fixture `semantics/extern-call-outside-unsafe-block`); `fmt` and an `lsp` session over stdio |
| Formatter | `backseat-fmt/tests/`: a before/after case for each rule of decision 0008 and of its amendment by decision 0017 §9 (#256), and the guarantees of its §9 (idempotence, preserved tokens and comments, verbatim regions) over every `.bs` file in the repository, every prefix of the reference program, of the second reference program of Milestone 2 (#127), of the two reference programs of Milestone 3a and their formatted forms (#204), of the reference program and the examples of Milestone 3a.1 (#256), and of the reference program of Milestone 3b, its compressed form and the examples of decisions 0020 and 0021 (#339), and generated inputs; `classes.rs` has the cases of decision 0020 §12 and decision 0021 §15 (classes, paths, anonymous classes, member-level syntax errors, splices); `tests/support/` holds the guarantee checks (`guarantees.rs`), the `cases!` macro with `assert_formats` (`cases.rs`) and the input generator (`generate.rs`) shared by these files |
| IDE and language server | `backseat-ide/tests/` (document store, syntax diagnostics and document symbols, also of extern declarations and for every prefix of the reference programs of Milestones 1 and 3a.1; `class_symbols.rs`: the nested symbols of classes of decision 0020 §14, of `examples/reflect.bs` and every prefix of it, static functions in member order, anonymous classes and classes without a name, erroneous and unsupported members and an unclosed class (#340); formatting, compared with `backseat_fmt::format`) and `backseat-lsp/tests/server.rs` (an in-process client: syntax diagnostics published after `didOpen` and updated after `didChange`, document symbols, also of extern declarations and hierarchical symbols of classes in UTF-16 and UTF-8, formatting edits, position encodings, protocol errors) |
| Interpreter | `backseat-interpreter/tests/evaluate.rs`: evaluation of hand-built BIR through a test host (the reference program, nested calls, arguments passed to parameters, host errors and internal errors with their frame stacks, including the refusal of an extern function, a call chain 100 000 frames deep on a 64 KiB thread stack, the step budget and the call-depth limit including zero limits, cancellation before the start, from another thread through a blocking test host, and through a request the host refuses with `HostError::Canceled`, with the same stack; an abandoned request; the entry frame executing the passed `Rc<Function>` without a copy), `backseat-interpreter/tests/intrinsics.rs` (intrinsic calls through a test host: the answer stored in the destination at the cost of one step and without a frame, a refused call with the intrinsic call as innermost stack entry, copied arguments, and the internal errors for an unassigned copy and mismatched arguments), `backseat-interpreter/tests/token_sequences.rs` (the constant of a token-sequence literal evaluates to its handle, which the interpreter copies through calls and returns without looking into it, and which only the host resolves), `backseat-interpreter/tests/splices.rs` (a splice passes its values in order to the host at the cost of one step and without a frame and stores the returned handle; a refused splice has the splice as innermost stack entry), `backseat-interpreter/tests/reflection.rs` (the reflection intrinsics pass the type handle and index to the host, `same_type` compares handles without it, the default host methods refuse as internal errors, and arguments of the wrong kind are internal errors), `backseat-interpreter/tests/classes.rs` (the steps of a class creation pass their type values to the host and store the returned type, a refused step has the terminator as innermost stack entry, the default host refuses as an internal error, and a value that is not a type is an internal error); `tests/common/mod.rs` holds the test-host helpers shared by these files |
| Host resources | `backseat-interpreter/tests/host_resources.rs` ([decision 0015 §7](../decisions/0015-capability-gate.md#7-no-other-path-to-host-resources)): the interpreter has no path to host resources other than through the host interface. The test lists the packages in the normal dependency tree of `backseat-interpreter` that are not proc-macro crates with `cargo metadata --locked --offline --filter-platform x86_64-unknown-linux-gnu` (the project target; without the filter, the sources of other platforms' dependencies would be needed offline), asserts that they are exactly the reviewed `backseat-interpreter`, `backseat-ir`, `backseat-base`, `text-size` and `thiserror` (a new linked package fails until it is reviewed and added), and scans every `.rs` file under the directory of each package's library target, `#[cfg(test)]` modules included. After dropping comments and literals, it rejects paths of `std` or an alias of it (`extern crate std as x;`, `use std as x;`, `use std::{self as x}`) into `fs`, `net`, `process`, `env`, `time`, `io` or `os`, also in grouped, nested and glob imports, the printing macros `print!`, `println!`, `eprint!`, `eprintln!` and `dbg!`, and foreign blocks; a failure names the package, the file, the line and the form. Unit tests of the scanner over fixture strings show each rejected form and the forms it must accept (comments, literals, lifetimes, `std::fmt`, `stdx::fs`, `env!`) |
| VS Code extension | `editors/vscode/src/test/`, run by `npm test` ([§8.1](#81-ci-workflow)), without VS Code: unit tests with Node's test runner of the logic that needs no VS Code API, `server.test.ts` (the setting `backseat.server.path`: trimming, the fallback to `backseat`, a relative path resolved against the workspace folder; the server command `<path> lsp`; the error message with the path, the reason and the setting) and `buildAndRun.test.ts` (shell quoting, the executable name, the command line `<path> build <file> && ./<name>` and the change of folder), and grammar tests with `vscode-tmgrammar-test` in `src/test/grammar/` (`keywords.bs`, `comments.bs`, `declarations.bs`, `token-sequences.bs`, `classes.bs`, `splices.bs`), which cover every scope of the grammar ([decision 0018 §5](../decisions/0018-editor-integration.md#5-syntax-highlighting)), including nested token sequences and comments inside them, and the syntax of Milestone 3b (#340): classes, access keywords, `This`, `::`, `Type` and the reflection intrinsics, and splices with calls, nested literals with their own splices, an unclosed splice, `$ (` and `$(` outside a literal |
| Dependency boundaries | `dependencies.rs` in `backseat-fmt`, `backseat-ide` and `backseat-lsp`: their `cargo tree` contains neither `inkwell` nor `llvm-sys`, and that of `backseat-fmt` not `backseat-interpreter` either; `dependencies.rs` in `backseat-interpreter`: its `cargo tree` contains neither `backseat-sema`, `backseat-ast`, `backseat-syntax`, `inkwell` nor `llvm-sys` |

## 8. CI and contribution conventions

Use GitHub Actions for the initial CI workflow, running inside the pinned Nix environment. The proposed baseline includes Rust formatting checks, Clippy, workspace builds and tests, native LLVM smoke tests and representative end-to-end Backseat programs. The formatter, LSP, interpreter and differential tests ([§7.1](#71-fixture-conventions), [§7.3](#73-test-suites)) run as part of the workspace tests. Pin third-party CI actions to reviewed immutable revisions where practical.

### 8.1 CI workflow

[`.github/workflows/ci.yml`](../../.github/workflows/ci.yml) runs on pushes to `main`, on pull requests and on manual dispatch (`workflow_dispatch`). It has three jobs that run in parallel: **Rust checks**, **Coverage** and **VS Code extension**. All run on GitHub-hosted x86-64 Ubuntu runners. **Rust checks** installs Nix and runs every Rust command through the flake's development shell, so CI uses exactly the toolchain pinned in `flake.lock`; no rustup or apt packages are involved. The steps are:

1. `nix flake check --no-update-lock-file` and `git diff --exit-code flake.lock`: fails if the flake needs lock file changes that were not committed.
2. `cargo fmt --all -- --check`
3. `cargo clippy --workspace --all-targets --locked -- -D warnings`, with the lint configuration from [decision 0003](../decisions/0003-workspace-lints.md)
4. `cargo doc --workspace --no-deps --locked`, once with and once without `--document-private-items`, both with `RUSTDOCFLAGS="-D warnings"` (rustdoc lints and broken intra-doc links)
5. `cargo build --workspace --locked`
6. `cargo test --workspace --locked`, after `sudo sysctl -w kernel.apparmor_restrict_unprivileged_userns=0`: the fixture runs need unprivileged user namespaces ([§7.1](#71-fixture-conventions)), which Ubuntu 24.04 restricts through AppArmor.
7. A final check that the steps left the working tree unmodified.

`--locked` makes Cargo fail if `Cargo.lock` is missing or out of date, and `--no-update-lock-file` (passed to every `nix` command) does the same for `flake.lock`. The job sets `INSTA_UPDATE=no`, so `insta` never writes or accepts snapshots and a snapshot mismatch fails the test. The workflow needs no secrets and its token is limited to `contents: read`. All actions are pinned to full commit SHAs with the release tag in a comment; update the SHA and the comment together. Cargo's registry and `target/` are cached with `actions/cache`, keyed on `flake.lock` and the Cargo manifests; the Nix store itself is not cached and is fetched from `cache.nixos.org`. A new push to a pull request cancels the older runs for it.

**Coverage** ([§7.2](#72-test-coverage), [decision 0004](../decisions/0004-test-coverage.md)) runs `cargo llvm-cov --workspace --locked --fail-under-lines 90` in the same development shell, after the same `sysctl` step as **Rust checks**, so it fails if an instrumented test fails or total line coverage is below 90 %. It then writes a per-file table of line, region and function coverage and the list of measured test targets to the job summary, and uploads the HTML report, `lcov.info` and a JSON summary as the `coverage-report` artifact (kept 14 days). It has its own Cargo cache (key prefix `coverage-`) and does not change the working tree. No coverage data is sent to external services.

**VS Code extension** ([decision 0018 §8](../decisions/0018-editor-integration.md#8-environment-and-ci)) checks the extension in `editors/vscode/` with the Node.js and npm of the same development shell. It builds no Rust code and starts no VS Code; there are no end-to-end tests in VS Code. In `editors/vscode/`, it runs:

1. `npm ci`: installs exactly the versions of `package-lock.json` and fails if the lockfile does not match `package.json`.
2. `npm run lint`: ESLint.
3. `npm test`: compiles the sources, runs the unit tests with Node's test runner (`node --test`) and the grammar tests with `vscode-tmgrammar-test` ([§7.3](#73-test-suites)).
4. `npm run compile`: `tsc`.
5. `npm run package`: `vsce package`, which writes the `.vsix` (not uploaded).
6. A final check that the steps left the working tree unmodified.

npm's download cache (`~/.npm`) is cached with `actions/cache`, keyed on `editors/vscode/package-lock.json` (key prefix `npm-`); `node_modules/` is not cached.

To reproduce the CI job locally, run the same commands from the repository root:

```sh
nix flake check --no-update-lock-file
git diff --exit-code flake.lock
export INSTA_UPDATE=no
nix develop --no-update-lock-file --command cargo fmt --all -- --check
nix develop --no-update-lock-file --command cargo clippy --workspace --all-targets --locked -- -D warnings
RUSTDOCFLAGS="-D warnings" nix develop --no-update-lock-file --command cargo doc --workspace --no-deps --locked --document-private-items
RUSTDOCFLAGS="-D warnings" nix develop --no-update-lock-file --command cargo doc --workspace --no-deps --locked
nix develop --no-update-lock-file --command cargo build --workspace --locked
nix develop --no-update-lock-file --command cargo test --workspace --locked
git status --porcelain   # must print nothing
nix develop --no-update-lock-file --command cargo llvm-cov --workspace --locked --fail-under-lines 90
cd editors/vscode
nix develop --no-update-lock-file --command npm ci
nix develop --no-update-lock-file --command npm run lint
nix develop --no-update-lock-file --command npm test
nix develop --no-update-lock-file --command npm run compile
nix develop --no-update-lock-file --command npm run package
```

Inside an already active shell (`nix develop` or direnv), the `cargo` commands can be run directly, as listed in [§4.2](#42-common-rust-commands).

### 8.2 Contribution conventions

Suggested development conventions:

- Use idiomatic Rust and workspace-wide formatting. Prefer explicit domain-specific IDs and types over loosely typed integers or strings at subsystem boundaries.
- Keep `unsafe` narrowly scoped and document the invariants it relies on, particularly around foreign interfaces.
- Keep dependency directions explicit; do not make a frontend crate depend on code generation for convenience.
- Implement the smallest useful vertical slice first. Avoid scaffolding speculative features or generic frameworks without a concrete use case.
- Include regression tests for fixed bugs and both positive and negative examples for new language behavior.
- Keep changes focused, with tests passing. Review compiler dumps and diagnostics when behavior changes.
- Update design documentation when introducing or changing language semantics, architectural invariants or agreed implementation decisions.

Branch, pull request and commit message conventions are established in [AGENTS.md §6](../../AGENTS.md#6-branches-and-pull-requests) and enforced by the [commit policy workflow](../../.github/workflows/commit-policy.yml). Pull requests start as drafts and are marked ready only when they can be merged. The ruleset on `main` requires every check of CI ([§8.1](#81-ci-workflow)), the documentation site ([§8.4](#84-documentation-site)) and the commit policy to pass. Release, licensing and governance policies are not defined yet.

### 8.3 Dependency updates

[`.github/dependabot.yml`](../../.github/dependabot.yml) makes Dependabot open version-update pull requests once per quarter for four ecosystems, all from the repository root except `npm`:

| Ecosystem | Updates | Commit prefix | Grouping |
| --- | --- | --- | --- |
| `cargo` | `Cargo.toml` / `Cargo.lock` of the whole workspace (direct dependencies) | `build(deps)` | minor and patch updates in one pull request; breaking updates separately |
| `npm` | `package.json` / `package-lock.json` of the VS Code extension in `editors/vscode/` (direct dependencies) | `build(deps)` | minor and patch updates in one pull request; major updates separately |
| `github-actions` | the SHA pins in `.github/workflows/` and their version comments | `ci(deps)` | all updates in one pull request |
| `nix` | `flake.lock` (the `nixpkgs` revision) | `build(nix)` | single input |

The prefixes end with `)`, so Dependabot adds `: ` and its commit subjects (for example `build(deps): bump clap from 4.6.10 to 4.6.11`) pass the [commit policy workflow](../../.github/workflows/commit-policy.yml). Dependabot pull requests run the normal CI, which validates them in the pinned environment. An update that links a new package into `backseat-interpreter` fails `tests/host_resources.rs` until a reviewer has checked the package and added it to the test's allowlist ([§7.3](#73-test-suites), [decision 0015 §7](../decisions/0015-capability-gate.md#7-no-other-path-to-host-resources)); version changes of the listed packages don't.

Toolchain updates stay coordinated as described in [decision 0001](../decisions/0001-toolchain-versions.md#update-procedure):

- Breaking (semver-major) updates of `inkwell` and `llvm-sys` are ignored, because they belong to an LLVM major change. Compatible updates within the current release line are proposed normally.
- Minor and major updates of `@types/vscode` are ignored: its version must not exceed `engines.vscode` in the extension's `package.json`, or `vsce package` fails. Both are raised together by hand.
- Major updates of `@types/node` are ignored: VS Code runs the extension on its built-in Node.js, so the types must match the Node.js major version of the minimum `engines.vscode` (VS Code 1.91 runs Node.js 20), not the Node.js of the development shell. Newer types would let `tsc` accept APIs that fail at runtime. The types are raised by hand together with `engines.vscode`.
- For `nixpkgs`, Dependabot only moves `flake.lock` to a newer revision of the pinned branch (`nixos-26.11`). Proposals to switch `flake.nix` to a newer `nixos-YY.MM` branch are ignored (`versions: [">= 26.12"]`). Switching branches or LLVM majors remains a manual update that follows the procedure in decision 0001.
- A `nixpkgs` revision bump can still change the `rustc` or LLVM minor version within the branch. Before merging such a pull request, check the versions (step 2 of the procedure) and, if the `rustc` minor version changed, update `rust-version` on the same branch (step 4). If a version in the [decision table](../decisions/0001-toolchain-versions.md#decision) of decision 0001 changed, update the record on the same branch or right after the merge (step 6).

### 8.4 Documentation site

The design documents and the API documentation are published at <https://mgerhold.github.io/backseat/>. The site has three parts:

- The design documents as a book built with [mdBook](https://rust-lang.github.io/mdBook/) at the site root. `docs/` is the book source: [`book.toml`](../book.toml) configures it and [`SUMMARY.md`](../SUMMARY.md) lists the chapters; the documents stay where they are. The introduction, [`docs/README.md`](../README.md), is the landing page and links to the documents and both rustdoc variants. A new document needs an entry in `SUMMARY.md`.
- `api/`: the rustdoc documentation of the public API, built with `cargo doc --workspace --no-deps --locked`.
- `api-private/`: the same with `--document-private-items`, for contributors.

[`.github/scripts/build-pages.sh`](../../.github/scripts/build-pages.sh) builds the site into `target/pages/site`. It copies `docs/` to `target/pages/book-src` and rewrites every relative link to a repository file that is not a document of the book (sources, workflows, `flake.nix`, `AGENTS.md`, `docs/book.toml`) to its page on GitHub (`https://github.com/mgerhold/backseat/blob/main/<path>`, directories under `/tree/main/`); the documents themselves keep their relative links, so they work on GitHub as well. It then builds the book and both rustdoc variants (with `RUSTDOCFLAGS="-D warnings"`, as in CI) and checks every link of the book pages: links between documents, links into the API documentation and their anchors must exist. Any broken link or a link to a missing repository file fails the build. Anchors in the rewritten links to repository files are not checked. To build and check the site locally, run in the repository root:

```sh
nix develop --no-update-lock-file --command .github/scripts/build-pages.sh
```

Open `target/pages/site/index.html` in a browser to view the result.

[`.github/workflows/pages.yml`](../../.github/workflows/pages.yml) runs the script in the pinned development shell on pushes to `main`, on pull requests and on manual dispatch (`workflow_dispatch`). On pull requests it only builds and checks the site; there are no preview deployments. On `main` (push or dispatch), a second job deploys the site with `actions/upload-pages-artifact` and `actions/deploy-pages`. The workflow's token is limited to `contents: read`; only the deploy job gets `pages: write` and `id-token: write`. Its actions are pinned like those of CI ([§8.1](#81-ci-workflow)), and it has its own Cargo cache (key prefix `pages-`). The repository's Pages source must be set to "GitHub Actions" (Settings → Pages).

## 9. Documentation and decision records

Maintain a distinction between:

- **Language design:** what Backseat means and guarantees; language syntax and semantics.
- **Architecture:** how the implementation is structured and which invariants it preserves.
- **Roadmap:** which vertical slices to implement and how to verify them.
- **Development:** repository organization, tooling and contributor workflows.
- **Decision records:** rationale for significant choices, alternatives, status and consequences.

A proposed decision-record format is a short Markdown document containing context, decision, alternatives, consequences and status. Record decisions when they are made; avoid treating a proposed library, an illustrative example or an unresolved design question as an accepted language rule.

The initial language design record is dated 2026-11-29. The architecture document captures subsequent decisions resolving its high-level architectural questions. Keep the language record and architecture synchronized when a later decision affects both (including the fixed early operator grammar, `.bs` extension and `main()` entry point).

## 10. Initial setup checklist

- [x] Create Cargo workspace and initial crates.
- [x] Create and lock Nix flake; configure direnv.
- [x] Select and verify compatible LLVM, Inkwell, Clang and LLD versions ([decision 0001](../decisions/0001-toolchain-versions.md)).
- [x] Introduce source management, structured diagnostics and Ariadne.
- [x] Establish CI and fixture harness.
- [x] Add language and architecture documents to the repository.
- [x] Validate the milestone 0 acceptance criteria in the roadmap (evidence on the Milestone 0 epic, issue #1).
- [x] Implement the first native executable vertical slice (Milestone 1).
- [x] Validate the Milestone 1 acceptance criteria in the roadmap (evidence on the Milestone 1 epic, issue #56).
- [x] Implement compile-time execution (Milestone 2).
- [x] Validate the Milestone 2 acceptance criteria in the roadmap (evidence on the Milestone 2 epic, issue #118).
- [x] Implement injection, transactions and the capability gate (Milestone 3a).
- [x] Validate the Milestone 3a acceptance criteria in the roadmap (evidence on the Milestone 3a epic, issue #189).
- [x] Implement the first output: parameters and calls of C functions (Milestone 3a.1).
- [x] Validate the Milestone 3a.1 acceptance criteria in the roadmap (evidence on the Milestone 3a.1 epic, issue #244).
- [x] Implement the editor integration: formatting through the language server and the VS Code extension (Milestone 3a.2).
- [x] Validate the Milestone 3a.2 acceptance criteria in the roadmap (evidence on the Milestone 3a.2 epic, issue #285).
