# Backseat

Backseat is a compiled, statically typed systems programming language with first-class compile-time execution, reflection, code generation, explicit ownership and borrowing, deterministic destruction, and library-defined language extensions. The compiler and its tools (language server, formatter, linter) are written in Rust, target LLVM, and are developed together in this repository.

## Status

Milestone 0 (project infrastructure) is complete: a reproducible Nix environment, a Cargo workspace with the first infrastructure crates (source files and positions, diagnostics with terminal rendering, the LLVM backend smoke test, the fixture harness), a minimal `backseat` CLI and CI. The compiler cannot compile Backseat programs yet; that is [Milestone 1](docs/architecture/roadmap.md#3-milestone-1--first-native-executable).

## Getting started

### Prerequisites

- x86-64 Linux.
- [Nix](https://nixos.org/download/) with flakes enabled (`experimental-features = nix-command flakes` in `nix.conf`). Nix provides the whole toolchain: Rust, LLVM, Clang and LLD in the versions pinned by [decision 0001](docs/decisions/0001-toolchain-versions.md). No system Rust or LLVM is needed.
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

### Using the CLI

```sh
cargo run -q -p backseat-cli -- --help
cargo run -q -p backseat-cli -- --version
cargo run -q -p backseat-cli -- check program.bs   # report diagnostics
cargo run -q -p backseat-cli -- build program.bs   # writes ./program (or -o <path>)
cargo run -q -p backseat-cli -- fmt program.bs     # formats in place (--check: only report)
```

Exit statuses: 0 success, 1 compile, I/O or link errors, 2 usage errors (details in [development §5](docs/architecture/development.md#5-cli-and-developer-facing-tooling)).

The built executable is `target/debug/backseat`.

### Contributing

Read the [development guide](docs/architecture/development.md), [AGENTS.md](AGENTS.md) (conventions for all contributors, including coding agents) and the [decision records](docs/decisions/README.md).

## Documentation

- [Language design decisions](docs/language/language-design-decisions.md)
- [Compiler and toolchain architecture](docs/architecture/architecture.md)
- [Implementation roadmap](docs/architecture/roadmap.md)
- [Development guide](docs/architecture/development.md)
- [Decision records](docs/decisions/README.md)
- [Instructions for coding agents](AGENTS.md)
