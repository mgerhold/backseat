# Backseat

[![CI](https://github.com/mgerhold/backseat/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/mgerhold/backseat/actions/workflows/ci.yml)
[![Docs](https://img.shields.io/badge/docs-GitHub%20Pages-blue)](https://mgerhold.github.io/backseat/)

**Documentation:** <https://mgerhold.github.io/backseat/>

Backseat is a compiled, statically typed systems programming language with first-class compile-time execution, reflection, code generation, explicit ownership and borrowing, deterministic destruction, and library-defined language extensions. The compiler and its tools (language server, formatter, linter) are written in Rust, target LLVM, and are developed together in this repository.

## Status

Milestone 0 (project infrastructure), Milestone 1 ([first native executable](docs/architecture/roadmap.md#3-milestone-1--first-native-executable)), Milestone 2 ([compile-time execution](docs/architecture/roadmap.md#4-milestone-2--compile-time-execution)), Milestone 3a ([injection, transactions and the capability gate](docs/architecture/roadmap.md#51-milestone-3a--injection-transactions-and-the-capability-gate)), Milestone 3a.1 ([first output](docs/architecture/roadmap.md#511-milestone-3a1--first-output)) and Milestone 3a.2 ([editor integration](docs/architecture/roadmap.md#512-milestone-3a2--editor-integration)) are complete. The compiler translates a single `.bs` file through a lossless CST, an AST, the typed intermediate representation BIR and LLVM IR into a native x86-64 Linux executable. The supported language subset is deliberately minimal: the type `I32`, integer literals, functions, calls, implicit tail-expression returns and comments ([decision 0005](docs/decisions/0005-milestone-1-grammar.md)); the entry point is `main()`, whose return value becomes the exit status ([decision 0006](docs/decisions/0006-entry-point-and-linking.md)). Since Milestone 2, `comptime <expression>` and `comptime let <name> = <expression>;` evaluate ordinary functions at compile time ([decision 0009](docs/decisions/0009-compile-time-expressions.md)): an interpreter executes the same checked BIR that the native backend compiles, and the `I32` result enters the program as a constant. Compile-time evaluation is bounded by an execution policy (step budget, call-depth and nesting limits) and reports exceeded limits and evaluation cycles as diagnostics ([decision 0010](docs/decisions/0010-interpreter-and-host-interface.md), [decision 0011](docs/decisions/0011-execution-policy.md)); every fixture that is run natively is also interpreted and compared (differential tests). Since Milestone 3a, the first slice of metaprogramming ([Milestone 3](docs/architecture/roadmap.md#5-milestone-3--metaprogramming-proof-of-concept)), compile-time blocks `comptime { … }` among the declarations of a file run expression statements (of the new unit type `Unit`) and inject declarations from token sequences `` `{ … }` `` with `inject` ([decision 0013](docs/decisions/0013-compile-time-blocks.md), [decision 0016](docs/decisions/0016-token-sequences-and-inject.md)). Each block runs in an AST transaction: a block that fails rolls back everything it injected, and queries never see results of an earlier transaction state ([decision 0014](docs/decisions/0014-transactions-and-compile-time-blocks.md)). Compile-time code reaches host resources only through capabilities that the driver API grants explicitly ([decision 0015](docs/decisions/0015-capability-gate.md)). Since Milestone 3a.1, programs can print text ([decision 0017](docs/decisions/0017-first-output-slice.md)): functions take parameters `name: Type`, at runtime and at compile time; `unsafe extern function putchar(c: I32) ~> I32;` declares a function of the C library, which is called inside an `unsafe { … }` block and linked under its own name. The compile-time interpreter cannot call C functions: such a call at compile time is an error (`E0050`), and the differential tests check only the native result, including the standard output, of a program whose interpretation reaches one. The `backseat` CLI checks, builds, dumps and formats programs and runs a basic language server (syntax diagnostics, document symbols and formatting). Since Milestone 3a.2, a VS Code extension in [`editors/vscode/`](editors/vscode/) starts the language server for `.bs` files, formats documents through it, highlights the syntax with a TextMate grammar and builds and runs the current file with the command "Backseat: Build and Run" ([decision 0018](docs/decisions/0018-editor-integration.md), [Editor integration](#editor-integration-vs-code)). Next are types as values, reflection, classes and factories ([Milestone 3b](docs/architecture/roadmap.md#52-milestone-3b--types-as-values-reflection-classes-and-factories)), planned in [decision 0019](docs/decisions/0019-milestone-3b-plan.md).

## Getting started

### Prerequisites

- x86-64 Linux.
- [Nix](https://nixos.org/download/) with flakes enabled (`experimental-features = nix-command flakes` in `nix.conf`). Nix provides the whole toolchain: Rust, LLVM, Clang, LLD and the musl C library in the versions pinned by [decision 0001](docs/decisions/0001-toolchain-versions.md), and Node.js with npm for the VS Code extension. No system Rust, LLVM or Node.js is needed.
- Optional: [direnv](https://direnv.net/) with [nix-direnv](https://github.com/nix-community/nix-direnv), to enter the environment automatically.

### Entering the environment

```sh
git clone https://github.com/mgerhold/backseat.git
cd backseat
nix develop
```

Or, with direnv, authorize the repository's `.envrc` once; the environment is then loaded whenever you enter the directory:

```sh
direnv allow
```

### Building and checking

Inside the environment, run the basic checks:

```sh
cargo build --workspace --locked
cargo test --workspace --locked
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
```

The full list, including the documentation and coverage checks, is in [AGENTS.md §7](AGENTS.md#7-quality-gates) and [development §8.1](docs/architecture/development.md#81-ci-workflow).

### Building and running the reference program

The reference program [`examples/answer.bs`](examples/answer.bs) returns 42 from `main()`:

```sh
cargo run -q -p backseat-cli -- build examples/answer.bs -o target/answer
./target/answer
echo $?   # 42
```

`build` produces a static executable for the default target `x86_64-unknown-linux-musl`, which runs on any x86-64 Linux system, also without Nix ([decision 0023](docs/decisions/0023-portable-executables.md)). It links with `ld.lld` and the musl C library in `BACKSEAT_MUSL_DIR`, both provided by the development environment. `--target x86_64-unknown-linux-gnu` links a dynamic executable against glibc with `clang` instead ([decision 0006](docs/decisions/0006-entry-point-and-linking.md)); inside Nix it runs only where the Nix store is present.

### Compile-time examples

Two examples compute the same value at compile time ([decision 0009](docs/decisions/0009-compile-time-expressions.md)). [`examples/comptime-answer.bs`](examples/comptime-answer.bs) calls `answer()` with `comptime`; [`examples/comptime-let.bs`](examples/comptime-let.bs) binds the result to a compile-time-only binding with `comptime let` and transfers its value to runtime with `comptime value`. Both exit with 42, like `examples/answer.bs`, but the executable contains the constant 42 instead of a call of `answer`, which the BIR dump shows:

```sh
cargo run -q -p backseat-cli -- build examples/comptime-answer.bs -o target/comptime-answer
./target/comptime-answer
echo $?   # 42
cargo run -q -p backseat-cli -- dump bir examples/comptime-answer.bs
# in `main`: %0 = const 42: I32 (no call of `answer`)
cargo run -q -p backseat-cli -- dump bir --comptime examples/comptime-let.bs   # also the compile-time evaluation units
```

### Injection examples

Two examples generate the function `answer` at compile time ([Milestone 3a](docs/architecture/roadmap.md#51-milestone-3a--injection-transactions-and-the-capability-gate), [decision 0016](docs/decisions/0016-token-sequences-and-inject.md)). In [`examples/inject-answer.bs`](examples/inject-answer.bs), a compile-time block `comptime { … }` among the declarations passes the token sequence `` `{ … }` `` to `inject`, which adds its declarations to the file; `main` calls `answer` although it comes before the block. In [`examples/inject-helper.bs`](examples/inject-helper.bs), the block calls the ordinary function `emit`, which calls `inject`; the declaration is injected at the block that started the call. Both exit with 42, and the dumps show the injected function with its origin:

```sh
cargo run -q -p backseat-cli -- build examples/inject-answer.bs -o target/inject-answer
./target/inject-answer
echo $?   # 42
cargo run -q -p backseat-cli -- dump bir examples/inject-helper.bs
# function fn1 answer() ~> I32 { // injected by comptime@9:1 at 2:5
cargo run -q -p backseat-cli -- dump ast examples/inject-answer.bs   # also the outcome of each block
```

A block that fails, for example because of a duplicate declaration or a denied capability, rolls back everything it injected. Compile-time code reaches host resources only through capabilities granted by the driver API; the command line grants none, so `read_env` fails with `E0045` there. The fixtures in [`tests/inject/`](tests/inject/) show these cases with their diagnostics.

### Printing text

The reference program of Milestone 3a.1, [`examples/hi.bs`](examples/hi.bs), declares the C function `putchar` and calls it in an unsafe block with the character codes of `H`, `i` and a line feed ([roadmap §5.1.1](docs/architecture/roadmap.md#511-milestone-3a1--first-output)):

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

`build` writes the executable `hi` into the working directory, and `putchar` is resolved against the C library when it is linked:

```sh
cargo run -q -p backseat-cli -- build examples/hi.bs
./hi
# Hi
echo $?   # 0
```

A call of `putchar` outside an unsafe block is `E0051`, and a declaration without `unsafe` is `E0052`. A safe function can wrap the unsafe call, so that its callers need no unsafe block:

```text
function print(c: I32) ~> Unit {
    unsafe {
        putchar(c);
    }
}
```

Calling such a function at compile time, for example in a compile-time block `comptime { print(72); }`, is `E0050`, which shows the call chain to `putchar`. The fixtures [`tests/codegen/hi`](tests/codegen/hi.bs), [`tests/codegen/print`](tests/codegen/print.bs) and [`tests/codegen/pick`](tests/codegen/pick.bs) (parameters at runtime and at compile time) and the rejected programs in [`tests/semantics/`](tests/semantics/), [`tests/comptime/`](tests/comptime/) and [`tests/syntax/`](tests/syntax/) show more cases.

### Using the CLI

In the commands below, `backseat` stands for the built executable `target/debug/backseat` (after `cargo build`) or for `cargo run -q -p backseat-cli --`.

```sh
backseat --help
backseat --version
backseat check program.bs               # report diagnostics, without generating code
backseat build program.bs               # writes ./program (or -o <path>)
backseat dump <stage> program.bs        # (internal) print tokens, cst, ast, bir or llvm-ir
backseat dump bir --comptime program.bs # (internal) BIR plus the compile-time evaluation units
backseat fmt program.bs...              # format in place (--check: only report)
backseat lsp                            # language server over stdin and stdout
```

`backseat lsp` speaks the Language Server Protocol over stdin and stdout, so the VS Code extension ([below](#editor-integration-vs-code)) or an editor with a generic LSP client can start it for `.bs` files; it reports syntax diagnostics, lists functions and extern declarations as document symbols and formats documents like `backseat fmt`. The global option `--color auto|always|never` controls colored diagnostics. Exit statuses: 0 success, 1 compile, I/O or link errors (for `fmt` also files with syntax errors and, with `--check`, files that would be reformatted), 2 usage errors. The details of every command are in [development §5](docs/architecture/development.md#5-cli-and-developer-facing-tooling).

### Editor integration (VS Code)

The VS Code extension in [`editors/vscode/`](editors/vscode/) registers the language "Backseat" for `.bs` files and starts `backseat lsp` for them: syntax errors appear as diagnostics, functions and extern declarations in the outline, and "Format Document" formats the file like `backseat fmt` (on demand; the extension does not turn on format-on-save). It highlights keywords, literals, comments, the built-in types and functions and the contents of token sequences, and the command "Backseat: Build and Run" (command palette or the play button in the editor title bar) saves the file and runs `backseat build <file> && ./<name>` in a terminal in the file's folder. It is distributed as a local `.vsix` only; it is not published to the Marketplace ([decision 0018](docs/decisions/0018-editor-integration.md)).

The extension needs the `backseat` executable. Install it from the repository root inside the environment, or build it with `cargo build` and use the setting below:

```sh
cargo install --path crates/backseat-cli   # installs `backseat` into ~/.cargo/bin
```

Build the `.vsix` inside the environment and install it into VS Code:

```sh
cd editors/vscode
npm ci
npm run package                                   # writes backseat-0.1.0.vsix
code --install-extension backseat-0.1.0.vsix
```

The setting `backseat.server.path` names the `backseat` executable that the extension starts with `lsp` and uses for "Backseat: Build and Run". The default `backseat` is looked up on the `PATH`; an absolute path is used as it is, and another relative path, such as `target/debug/backseat` after `cargo build`, is resolved against the workspace folder. Changing it restarts the language server; "Backseat: Restart Language Server" restarts it by hand, for example after rebuilding the compiler. Since `build` links with `clang` and `ld.lld`, "Backseat: Build and Run" needs them on the `PATH` of the terminal: use the environment there (direnv loads it when the terminal enters the repository) or start VS Code from `nix develop`. If the server cannot be started, the extension shows an error with the configured path and an "Open Settings" action. The BrightScript extension also uses `.bs`; with both installed, set `"files.associations": {"*.bs": "backseat"}`. The extension's [README](editors/vscode/README.md) describes the features, the npm scripts and the settings in detail.

### Contributing

Read the [development guide](docs/architecture/development.md), [AGENTS.md](AGENTS.md) (conventions for all contributors, including coding agents) and the [decision records](docs/decisions/README.md).

## Documentation

The design documents and the API documentation of the crates (public API and with private items) are published at <https://mgerhold.github.io/backseat/>, built from `main` ([development §8.4](docs/architecture/development.md#84-documentation-site)). The documents in the repository:

- [Language design decisions](docs/language/language-design-decisions.md)
- [Compiler and toolchain architecture](docs/architecture/architecture.md)
- [Implementation roadmap](docs/architecture/roadmap.md)
- [Development guide](docs/architecture/development.md)
- [Decision records](docs/decisions/README.md)
- [Instructions for coding agents](AGENTS.md)

## License

Backseat is licensed under the [MIT license](LICENSE).
