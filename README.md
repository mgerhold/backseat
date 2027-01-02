# Backseat

[![CI](https://github.com/mgerhold/backseat/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/mgerhold/backseat/actions/workflows/ci.yml)
[![Docs](https://img.shields.io/badge/docs-GitHub%20Pages-blue)](https://mgerhold.github.io/backseat/)

**Documentation:** <https://mgerhold.github.io/backseat/>

Backseat is a compiled, statically typed systems programming language with first-class compile-time execution, reflection, code generation, explicit ownership and borrowing, deterministic destruction, and library-defined language extensions. The compiler and its tools (language server, formatter, linter) are written in Rust, target LLVM, and are developed together in this repository.

## Status

The compiler translates a single `.bs` file or a project of several modules through a lossless CST, an AST and the typed intermediate representation BIR into a native x86-64 Linux executable, and runs compile-time code with an interpreter that executes the same checked BIR. Completed milestones:

- **Milestone 0** ([project infrastructure](docs/architecture/roadmap.md#2-milestone-0--project-infrastructure)): the Cargo workspace, the pinned Nix environment, CI, the fixture harness, the lints and the coverage gate ([decision 0001](docs/decisions/0001-toolchain-versions.md), [decision 0002](docs/decisions/0002-test-fixture-conventions.md), [decision 0003](docs/decisions/0003-workspace-lints.md), [decision 0004](docs/decisions/0004-test-coverage.md)).
- **Milestone 1** ([first native executable](docs/architecture/roadmap.md#3-milestone-1--first-native-executable)): the type `I32`, integer literals, functions, calls, implicit tail-expression returns and comments; the entry point `main()`, whose return value becomes the exit status; the CLI with `check`, `build`, `dump`, `fmt` and a basic language server ([decision 0005](docs/decisions/0005-milestone-1-grammar.md), [decision 0006](docs/decisions/0006-entry-point-and-linking.md), [decision 0007](docs/decisions/0007-lsp-library.md), [decision 0008](docs/decisions/0008-formatting-rules.md)).
- **Milestone 2** ([compile-time execution](docs/architecture/roadmap.md#4-milestone-2--compile-time-execution)): `comptime <expression>` and `comptime let <name> = <expression>;` evaluate ordinary functions at compile time, bounded by an execution policy (step budget, call-depth and nesting limits); every fixture that is run natively is also interpreted and compared (differential tests) ([decision 0009](docs/decisions/0009-compile-time-expressions.md), [decision 0010](docs/decisions/0010-interpreter-and-host-interface.md), [decision 0011](docs/decisions/0011-execution-policy.md)).
- **Milestone 3a** ([injection, transactions and the capability gate](docs/architecture/roadmap.md#51-milestone-3a--injection-transactions-and-the-capability-gate)): compile-time blocks `comptime { … }` inject declarations from token sequences `` `{ … }` `` with `inject`; each block runs in an AST transaction that a failure rolls back; compile-time code reaches host resources only through capabilities that the driver API grants ([decision 0012](docs/decisions/0012-milestone-3-slices.md), [decision 0013](docs/decisions/0013-compile-time-blocks.md), [decision 0014](docs/decisions/0014-transactions-and-compile-time-blocks.md), [decision 0015](docs/decisions/0015-capability-gate.md), [decision 0016](docs/decisions/0016-token-sequences-and-inject.md)).
- **Milestone 3a.1** ([first output](docs/architecture/roadmap.md#511-milestone-3a1--first-output)): parameters, and C functions such as `putchar` declared with `unsafe extern function` and called in `unsafe { … }` blocks; the interpreter cannot call them, so such a call at compile time is an error ([decision 0017](docs/decisions/0017-first-output-slice.md)).
- **Milestone 3a.2** ([editor integration](docs/architecture/roadmap.md#512-milestone-3a2--editor-integration)): a VS Code extension that starts the language server, formats documents, highlights the syntax and builds and runs the current file ([decision 0018](docs/decisions/0018-editor-integration.md), [below](#editor-integration-vs-code)).
- **Milestone 3b** ([types as values, reflection, classes and factories](docs/architecture/roadmap.md#52-milestone-3b--types-as-values-reflection-classes-and-factories)): types are compile-time values of type `Type`; classes have fields, static functions called as `Point::seen()` and class-level compile-time blocks, but no instances yet; a class is built in source order, so a block sees only the members written before it; the reflection intrinsics `field_count`, `FieldType`, `field_name` and `same_type`; `$(…)` splices compile-time values into token sequences; compile-time-only functions that return an anonymous `class { … }` are factories, each call of which creates a fresh type, and `Memoize(F)` shares one type per argument; the naming convention is enforced as an error ([decision 0019](docs/decisions/0019-milestone-3b-plan.md), [decision 0020](docs/decisions/0020-classes-and-type-values.md), [decision 0021](docs/decisions/0021-reflection.md), [decision 0022](docs/decisions/0022-factories-and-identity.md), [below](#reflection-and-factories)). Since [decision 0023](docs/decisions/0023-portable-executables.md), `build` produces static executables by default.
- **Milestone 3c.1** ([modules, imports and the scheduler](docs/architecture/roadmap.md#531-milestone-3c1--modules-imports-and-the-scheduler)): a project is a directory with the project file `project.bs` and its modules in `src/`; single-name imports (`import census::count;`), qualified paths (`geometry::shapes::Point`) and `export` on functions, classes and extern functions; the modules are constructed one by one in a fixed order, a compile-time block that uses a declaration of another module sees that module finished first, and a circular compile-time dependency between modules is reported with its chain, while circular imports alone are allowed; `build` writes a project's executable to `<project>/build/<name>` and a single file's next to the source file; the formatter, the dumps, the outline and the highlighting support the new syntax ([decision 0025](docs/decisions/0025-modules-imports-and-the-scheduler.md), [below](#modules-and-projects)).
- **Milestone 3c.2** ([initialization, hooks and lifecycle](docs/architecture/roadmap.md#532-milestone-3c2--initialization-hooks-and-lifecycle)): a module may have one initialization `init { … }` directly after its imports, which only registers hooks with `on_class_complete(<handler>);` and is checked before any module is constructed; a module-level compile-time block may register hooks too, for the classes after it; when a class of the module is complete, each hook runs once for it in registration order, in its own transaction, and may inject fields and static functions into it; a hook edits only its own module; the dumps show the hook runs and what they injected, and the formatter, the outline and the highlighting support `init` and `on_class_complete` ([decision 0026](docs/decisions/0026-initialization-hooks-and-edit-ownership.md), [below](#initialization-and-hooks)).

- **Milestone 3c.3** ([dependency tracking and the IDE](docs/architecture/roadmap.md#533-milestone-3c3--dependency-tracking-and-the-ide)): within one analysis, an injection, commit or rollback discards only the results that depend on what it changed, including lookups that found nothing ([decision 0027](docs/decisions/0027-dependency-tracking-and-invalidation.md)); the language server analyzes the project of every open document on a worker thread, which the next edit cancels, publishes semantic diagnostics for every file of the project, open or not, and answers hover (signature, module and provenance, with the members of a class and the hooks that injected them) and go-to-definition across files and into injected code, offers quick fixes that add imports, and grants compile-time code no capability; `backseat run` builds and runs a file or a project, and the extension's Build and Run uses it ([decision 0028](docs/decisions/0028-ide-semantic-services.md), [below](#editor-integration-vs-code)).

Milestone 3c ([modules, imports, hooks, the scheduler and IDE features](docs/architecture/roadmap.md#53-milestone-3c--modules-imports-hooks-the-scheduler-and-ide-features)) is complete with these three sub-slices. Two slices of their own followed it:

- **Parameter-dependent paths** ([roadmap §5.4](docs/architecture/roadmap.md#54-parameter-dependent-paths-after-milestone-3c)): a compile-time-only function may call the static functions of its type arguments (`T::Make()`) in every position, which makes factory composition work; what does not depend on the argument is checked once, and each call checks the rest with the static error codes and call-stack labels; lookups reach classes of other modules, and hook handlers may use `T::f()` ([decision 0029](docs/decisions/0029-parameter-dependent-paths.md)).
- **Distributable compiler** ([roadmap §5.5](docs/architecture/roadmap.md#55-distributable-compiler-after-milestone-3c1)): `backseat` is released as one archive for x86-64 Linux that bundles a static `ld.lld` and musl, so it builds executables without Nix, LLVM or musl on the system ([decision 0030](docs/decisions/0030-distributable-compiler.md), [below](#installation)).

- **Milestone 4** ([library-defined language extensions](docs/architecture/roadmap.md#6-milestone-4--library-defined-language-extensions)): operators come from libraries. A module declares infix and prefix operators, `export infix operator <> (Joining, left) = join;`, in named precedence groups ordered relative to each other, `export precedence Joining above Additive below Multiplicative;`; another module activates one with an operator import, `import digits::operator <>;`, and operators of unrelated groups need parentheses. Each use is expanded by the operator's transformer function, which receives the operands as token sequences and returns the replacement, parsed with the operators of the module where it is inserted. The library `core`, embedded in the compiler and mounted as the module `core` in every program, declares the built-in types and intrinsics and provides through its prelude checked `I32` arithmetic, `+`, `-`, `*` and prefix `-` (an overflow is an error at compile time and a trap at runtime), and the pipeline `x |> f`; `prelude = false;` at the top of a module opts out of the prelude. Grouping parentheses are built in; a marker `#name` inside a token-sequence literal binds the name where the literal is written, also a declaration that is not exported; an attribute `[[path]]` before a class runs the named function when the class is complete, before the registered hooks; `true` and `false` are reserved. The formatter (with each module's operators, without running a transformer), the dumps, the outline, the highlighting and the language server support the new syntax ([decision 0031](docs/decisions/0031-milestone-4-plan.md), [decision 0032](docs/decisions/0032-operator-syntax.md), [decision 0033](docs/decisions/0033-core-library-and-prelude.md), [decision 0034](docs/decisions/0034-transformers-and-expansion.md), [decision 0035](docs/decisions/0035-hygiene-bound-names.md), [decision 0036](docs/decisions/0036-attributes.md), [below](#library-operators)).

Milestone 4 is implemented and validated ([#502](https://github.com/mgerhold/backseat/issues/502)); the evaluation of Salsa against the examples of Milestones 3 and 4 is recorded in [decision 0037](docs/decisions/0037-salsa-evaluation.md) ([#501](https://github.com/mgerhold/backseat/issues/501)): Salsa is not adopted. Next is the ownership and borrowing proof ([Milestone 5](docs/architecture/roadmap.md#7-milestone-5--ownership-and-borrowing-proof)).

## Installation

The compiler is released as a preview for **x86-64 Linux** (WSL2 included): one archive per version on the [releases page](https://github.com/mgerhold/backseat/releases), with a `.sha256` file next to it ([decision 0030](docs/decisions/0030-distributable-compiler.md)). It needs nothing from the system: `backseat` is a static executable with LLVM linked in, and the archive brings its own `ld.lld` and the musl C library that `backseat build` links against; no Nix, LLVM, C compiler or linker has to be installed. The changes of each version are in the [changelog](CHANGELOG.md).

Download the archive and its `.sha256` file, verify the archive, unpack it anywhere and link `bin/backseat` into a directory on the `PATH`:

```sh
version=0.1.0
archive=backseat-$version-x86_64-unknown-linux-musl.tar.gz
curl -LO "https://github.com/mgerhold/backseat/releases/download/v$version/$archive"
curl -LO "https://github.com/mgerhold/backseat/releases/download/v$version/$archive.sha256"
sha256sum --check "$archive.sha256"   # backseat-0.1.0-x86_64-unknown-linux-musl.tar.gz: OK
mkdir -p ~/.local/opt ~/.local/bin
tar -xzf "$archive" -C ~/.local/opt
ln -sf ~/.local/opt/backseat-$version-x86_64-unknown-linux-musl/bin/backseat ~/.local/bin/backseat
backseat --version                    # backseat 0.1.0
```

If `~/.local/bin` is not on the `PATH` yet, add it in your shell's start-up file (`export PATH="$HOME/.local/bin:$PATH"`).

The archive holds one directory, `backseat-<version>-x86_64-unknown-linux-musl/`, with `bin/backseat`, the bundled linker and musl files in `lib/backseat/`, and Backseat's `LICENSE` and the `THIRD-PARTY-NOTICES` of everything it contains in `share/doc/backseat/`. Keep the directory together: `backseat` finds the bundled files relative to its own location, also through the symbolic link ([below](#building-and-running-the-reference-program)). To uninstall, delete the directory and the link; to update, unpack the new version and point the link at it. Executables built with it contain musl; see [below](#building-and-running-the-reference-program) for what that means when you distribute them.

## Getting started

To work on Backseat itself, build the compiler from source in the pinned development environment.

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

`build` produces a static executable for the default target `x86_64-unknown-linux-musl`, which runs on any x86-64 Linux system, also without Nix ([decision 0023](docs/decisions/0023-portable-executables.md)). It links with `ld.lld` and the musl C library (`rcrt1.o`, `crti.o`, `crtn.o` and `libc.a`). Each is found in this order ([decision 0030 §5](docs/decisions/0030-distributable-compiler.md#5-lookup-order)):

1. the variable, if it is set and not empty: `BACKSEAT_LLD` names the linker, `BACKSEAT_MUSL_DIR` the musl directory;
2. the file bundled with the compiler: an installed `backseat` in `<installation>/bin/` uses `<installation>/lib/backseat/bin/ld.lld` and `<installation>/lib/backseat/x86_64-unknown-linux-musl/`, also when it is started through a symbolic link;
3. `ld.lld` on `PATH`; the musl directory has no such step, and without it `build` fails with `E0032` (a part of the toolchain that linking needs is not configured).

The development environment sets `BACKSEAT_MUSL_DIR` and puts `ld.lld` on `PATH`, so a `backseat` built with `cargo` needs no installation. If a part is missing, the `E0032` (the linker cannot be run) message ends with "or reinstall backseat".

Executables of the default target contain musl statically, which is distributed under the [MIT license](https://git.musl-libc.org/cgit/musl/tree/COPYRIGHT); its copyright notice must be kept in copies. If you distribute programs built with Backseat, include musl's copyright notice with them ([decision 0030 §6](docs/decisions/0030-distributable-compiler.md#6-licenses)).

`--target x86_64-unknown-linux-gnu` links a dynamic executable against glibc with `clang` instead ([decision 0006](docs/decisions/0006-entry-point-and-linking.md)); inside Nix it runs only where the Nix store is present.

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

`build` writes the executable `hi` next to the source file, `examples/hi` ([decision 0025 §2](docs/decisions/0025-modules-imports-and-the-scheduler.md#2-selecting-the-mode)), and `putchar` is resolved against the C library when it is linked:

```sh
cargo run -q -p backseat-cli -- build examples/hi.bs
./examples/hi
# Hi
echo $?   # 0
```

`run` builds the same executable and runs it, and exits with the program's status:

```sh
cargo run -q -p backseat-cli -- run examples/hi.bs
# Hi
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

### Reflection and factories

The reference program of Milestone 3b, [`examples/reflect.bs`](examples/reflect.bs), injects a static function into a class that is still being built ([roadmap §5.2](docs/architecture/roadmap.md#52-milestone-3b--types-as-values-reflection-classes-and-factories)):

```text
class Point {
    x: I32;

    comptime {
        inject(`{
            function seen() ~> I32 {
                $(field_count(Self))
            }
        }`);
    }

    y: I32;
}

function main() ~> I32 {
    Point::seen()
}
```

The class-level compile-time block sees the field `x`, which is written before it, but not `y` ([decision 0021 §9](docs/decisions/0021-reflection.md#9-construction-order)). `field_count(Self)` is therefore 1, and the splice `$(…)` puts that value into the static function `seen`, which `inject` inserts into `Point` after the block. `main` calls it at runtime; no class value exists in the executable:

```sh
cargo run -q -p backseat-cli -- build examples/reflect.bs
./examples/reflect
echo $?   # 1
cargo run -q -p backseat-cli -- dump bir examples/reflect.bs
# function fn0 Point::seen() ~> I32 { // injected by comptime@4:5 at 5:9
```

[`examples/factories.bs`](examples/factories.bs) shows fresh types and sharing ([decision 0022](docs/decisions/0022-factories-and-identity.md)). `Box` returns `Type`, so it is a compile-time-only function and its name is uppercase; each call creates a new anonymous class:

```text
function Box(T: Type) ~> Type {
    class {
        value: T;
    }
}

function fresh() ~> I32 {
    comptime same_type(Box(I32), Box(I32))
}

function shared() ~> I32 {
    comptime same_type(Memoize(Box)(I32), Memoize(Box)(I32))
}

function main() ~> I32 {
    shared()
}
```

The two direct calls in `fresh` create two distinct types, so `same_type` is 0. `Memoize(Box)` records the type of the first call with the argument `I32` and returns it for the second, so `shared` returns 1, which `main` returns. Both `comptime` expressions are evaluated at compile time, so the BIR dump shows their results as constants; it holds only the functions that `main` reaches at runtime:

```sh
cargo run -q -p backseat-cli -- build examples/factories.bs
./examples/factories
echo $?   # 1
cargo run -q -p backseat-cli -- dump bir examples/factories.bs
# in `shared`: %0 = const 1: I32 (`fresh` is not reached at runtime)
```

The fixtures in [`tests/classes/`](tests/classes/), [`tests/reflection/`](tests/reflection/) and [`tests/factories/`](tests/factories/) show more cases with their diagnostics, for example a field index out of range (`E0056`), a value that cannot be spliced (`E0057`), a class used as a parameter type (`E0058`), a missing static function (`E0059`), an argument that cannot be memoized (`E0060`) and a class that contains itself (`E0061`).

### Modules and projects

A program of several files is a **project**: a directory with the project file `project.bs`, which holds `project <name>;`, and its modules, the `.bs` files below `src/` ([decision 0025](docs/decisions/0025-modules-imports-and-the-scheduler.md)). A module is named by its path below `src/`, with `::` for `/`, and the entry point is `main` in `src/main.bs`. The example project [`examples/modules/`](examples/modules/) has three modules:

```text
// examples/modules/project.bs
project modules;

// examples/modules/src/main.bs
import census::count;

function main() ~> I32 {
    count()
}

// examples/modules/src/census.bs
comptime {
    inject(`{
        function fields() ~> I32 {
            $(field_count(geometry::shapes::Point))
        }
    }`);
}

export function count() ~> I32 {
    fields()
}

// examples/modules/src/geometry/shapes.bs
export class Point {
    x: I32;
    y: I32;

    comptime {
        inject(`{
            z: I32;
        }`);
    }
}
```

`main` imports the exported function `count` of the module `census`; `census` names the class `Point` of the module `geometry::shapes` by its qualified path, without an import. The modules are constructed one by one in the order of their paths (`census`, `geometry::shapes`, `main`). The block of `census` reflects on `Point`, so `geometry::shapes` is constructed first, inside that request, and its own block has injected `z` before `field_count` counts three fields. `build` writes the executable to the project's `build/` directory, named after the project:

```sh
cargo run -q -p backseat-cli -- build examples/modules
./examples/modules/build/modules
echo $?   # 3
cargo run -q -p backseat-cli -- run examples/modules; echo $?   # builds and runs it: 3
cargo run -q -p backseat-cli -- dump bir --comptime examples/modules
# function fn0 census::fields() ~> I32 { // injected by census::comptime@1:1 at 2:5
```

Every function is named with its module path, and the units are listed in the order of the module paths. Two modules may import each other: imports are resolved against the declarations as written, so a circular import alone is no dependency ([`tests/modules/circular-import`](tests/modules/circular-import/), exit status 1). A circular compile-time dependency, in which the blocks of two modules each need the other module finished, is one diagnostic with its chain:

```text
[E0041] Error: circular compile-time dependency between modules `a` and `b`
   ╭─[ cross-module-cycle/src/a.bs:6:5 ]
   │
 6 │     two();
   │     ──┬──
   │       ╰──── needs module `b` finalized
   │
   ├─[ cross-module-cycle/src/b.bs:6:5 ]
   │
 6 │     one();
   │     ──┬──
   │       ╰──── needs module `a` finalized
   │
   │ Note: cycle: a::comptime@5:1 → module b → b::comptime@5:1 → module a
───╯
```

A single `.bs` file is still compiled on its own, as one module without imports; an import there is `E0065` (imports are not available in a single file). The fixtures in [`tests/modules/`](tests/modules/), each a project beside a `.toml` file, show more cases with their diagnostics, for example a missing module or declaration (`E0066`), a declaration that is not exported (`E0067`), a name that is both a declaration of the file and a module (`E0068`), an exported class that exposes a class without `export` (`E0069`), an extern function declared with different signatures in two modules (`E0070`), an exported entry point (`E0071`), a conflicting import (`E0004`) and an unsupported import form such as `import shapes::*;` (`E0023`).

### Initialization and hooks

A module may start, directly after its imports, with an **initialization** `init { … }`, which registers hooks for the event "class complete" of the module's classes ([decision 0026](docs/decisions/0026-initialization-hooks-and-edit-ownership.md)). Each statement of `init` is a registration `on_class_complete(<handler>);`, whose handler is a function `(T: Type) ~> Unit`. The initializations are checked before any module is constructed and run no code, so they may not inject (`E0049`, `inject` outside a running block or hook), read the environment (`E0045`, a capability that is not granted, whatever the policy grants) or call anything else (`E0072`, an initialization can only register hooks). When the construction has passed the last member of a class, each hook registered for its module runs once for the class, in registration order and in its own transaction, with the class as `T`, and may inject fields and static functions into it. Other code sees the class with these members.

The example project [`examples/shapes_demo/`](examples/shapes_demo/) is the reference program of Milestone 3c:

```text
// examples/shapes_demo/project.bs
project shapes_demo;

// examples/shapes_demo/src/main.bs
import shapes::Point;

function main() ~> I32 {
    Point::fields()
}

// examples/shapes_demo/src/shapes.bs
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

// examples/shapes_demo/src/census.bs
import shapes::Point;

export function count() ~> I32 {
    Point::fields()
}

// examples/shapes_demo/src/derive.bs
export function add_tag(T: Type) ~> Unit {
    inject(`{ tag: I32; }`);
}

export function add_fields(T: Type) ~> Unit {
    inject(`{ function fields() ~> I32 { $(field_count(T)) } }`);
}
```

`shapes` and `census` import each other, a legal circular import. When `Point` is complete, `add_tag` injects the field `tag`, and `add_fields` sees three fields and injects `function fields() ~> I32 { 3 }`, which `main` calls. With the two registrations swapped, `add_fields` sees two fields and the program exits with 2 ([`tests/hooks/shapes-demo-swapped`](tests/hooks/shapes-demo-swapped/)). `dump ast` ends the class with one `hook:` line per run, and `dump bir --comptime` lists the hook units `shapes::Point::hook@6:5` and `@7:5`:

```sh
cargo run -q -p backseat-cli -- run examples/shapes_demo; echo $?   # builds and runs it: 3
cargo run -q -p backseat-cli -- dump ast examples/shapes_demo
# field: field2 "tag" @ file #2 57..66 injected by shapes::Point::hook@6:5 at src/derive.bs:2:5
# hook: shapes::Point::hook@6:5 derive::add_tag committed
# hook: shapes::Point::hook@7:5 derive::add_fields committed
```

A module-level compile-time block may also register hooks; they apply to the classes after the block, not to those before it, which are complete already. In a single file:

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
    After::fields()   // 2; `Before::fields()` is `E0059`, a static function that does not exist
}
```

`Before::fields()` is reported with the registration, ``registered after `Before` was complete``, and the help ``register it in `init` ``. A registration anywhere else, in a function body or a class-level block, is `E0073` (a registration outside `init` and the module-level blocks), and a handler that is not `(T: Type) ~> Unit` is `E0074` (not a hook handler). A hook whose injection fails rolls back on its own, and its diagnostic names the class, the registration and the hook's module, for example in two files:

```text
[E0004] Error: field `tag` is declared more than once
   ╭─[ hook-injects-duplicate/src/shapes.bs:7:14 ]
   │
 4 │     on_class_complete(add_tag);
   │                       ───┬───
   │                          ╰───── registered here
   │
 7 │ export class Point {
   │              ──┬──
   │                ╰──── this class is complete here; the hook `derive::add_tag` runs for it
 8 │     tag: I32;
   │     ─┬─
   │      ╰─── first declared here
   │
   ├─[ hook-injects-duplicate/src/derive.bs:2:5 ]
   │
 2 │     inject(`{ tag: I32; }`);
   │     ───────────┬───────────
   │                ╰───────────── injected again here
   │                │
   │                ╰───────────── injected here
───╯
```

The fixtures in [`tests/hooks/`](tests/hooks/) show more cases with their diagnostics.

### Library operators

The example project [`examples/operators/`](examples/operators/) is the reference program of [Milestone 4](docs/architecture/roadmap.md#6-milestone-4--library-defined-language-extensions) ([decision 0031 §15](docs/decisions/0031-milestone-4-plan.md#15-reference-program-and-companion-fixtures)). Its module `digits` declares the operator `<>` in a precedence group of its own, whose transformer function turns each use into a call of its helper `#combine`; `main` imports it with `import digits::operator <>;` and combines it with the operators `+`, `*`, prefix `-` and `|>` that the library `core` provides through its prelude:

```text
// examples/operators/src/main.bs
import digits::operator <>;
import shapes::Point;

function double(x: I32) ~> I32 {
    x * 2
}

function main() ~> I32 {
    Point::fields() <> Point::sum() * (1 + 1) + -10 |> double
}
```

`main` parses as `((fields() <> (sum() * (1 + 1))) + (-10)) |> double`. `sum` is injected by a compile-time block of `shapes::Point` and returns 3, and `fields` by the attribute `[[derive::add_fields]]` on `Point` and returns 2, so `main` returns `double(26 + -10)`:

```sh
cargo run -q -p backseat-cli -- run examples/operators; echo $?   # builds and runs it: 32
cargo run -q -p backseat-cli -- dump bir examples/operators        # the expanded uses: calls and core's arithmetic intrinsics
cargo run -q -p backseat-cli -- fmt --check examples/operators     # formatted, without running a transformer
```

The fixtures in [`tests/operators/`](tests/operators/), [`tests/arithmetic/`](tests/arithmetic/), [`tests/hygiene/`](tests/hygiene/) and [`tests/attributes/`](tests/attributes/) show more cases with their diagnostics.

### Using the CLI

In the commands below, `backseat` stands for the built executable `target/debug/backseat` (after `cargo build`) or for `cargo run -q -p backseat-cli --`.

```sh
backseat --help
backseat --version
backseat check program.bs               # report diagnostics, without generating code
backseat build program.bs               # writes program next to program.bs (or -o <path>)
backseat run program.bs -- <arguments>  # builds like build, runs it, exits with its status
backseat dump <stage> program.bs        # (internal) print tokens, cst, ast, bir or llvm-ir
backseat dump bir --comptime program.bs # (internal) BIR plus the compile-time evaluation units
backseat fmt program.bs...              # format in place (--check: only report)
backseat lsp                            # language server over stdin and stdout
```

`check`, `build`, `run`, `dump` and `fmt` also take a **project**: a directory with the project file `project.bs`, which holds `project <name>;`, and its modules, the `.bs` files below `src/` ([decision 0025](docs/decisions/0025-modules-imports-and-the-scheduler.md)). The kind of the argument selects the mode: a `.bs` file is compiled on its own, a directory or a `project.bs` is a project, and without an argument the current directory must hold `project.bs` (parent directories are not searched). A module's path is its file's path below `src/` with `::` for `/` (`src/geometry/shapes.bs` is `geometry::shapes`), and the entry point is `main` in `src/main.bs`:

```sh
backseat check shapes_demo              # or `shapes_demo/project.bs`, or no argument inside it
backseat build shapes_demo              # writes shapes_demo/build/shapes_demo (or -o <path>)
./shapes_demo/build/shapes_demo
backseat run shapes_demo                # builds shapes_demo/build/shapes_demo and runs it
backseat dump tokens shapes_demo        # project.bs, then every module under a heading
backseat fmt shapes_demo                # formats project.bs and every module
```

Diagnostics of a project are ordered by file (`project.bs` first, then the modules by path) and position, and the summary names the project (``could not compile `shapes_demo` due to 2 errors``). A file or directory below `src/` whose name is not a lowercase identifier (`my-shapes.bs`, `Shapes/`) is reported with `E0064` and left out.

`backseat lsp` speaks the Language Server Protocol over stdin and stdout, so the VS Code extension ([below](#editor-integration-vs-code)) or an editor with a generic LSP client can start it for `.bs` files; it reports syntax diagnostics at once (a document named `project.bs` is parsed as a project file), lists functions, extern declarations, classes (with their fields and static functions), operators and precedence groups as document symbols and formats documents like `backseat fmt`, each module with the operators of its project. For an open module of a project it analyzes the whole project on a worker thread, with the files that are not open read from disk, and publishes the semantic diagnostics of every file of the project; any edit cancels a running analysis and starts a new one. It answers hover and go-to-definition, also on members that blocks, hooks and attributes injected, on operators and operator imports, on the transformer of an operator declaration, on bound names `#path` and on attribute paths, and leads into `core`'s declarations in the read-only document `backseat-core:/core.bs`; diagnostics in expanded code name the operator's use and declaration. It offers quick fixes that add a missing import, also of an operator or, under `prelude = false;`, of a type of `core`, and that move an attribute written after `export` before it. It grants compile-time code no capability, so a compile-time `read_env` is `E0045` (reading an environment variable without the capability) with the note "the language server grants no capabilities", even when the variable is set. A document outside every project is analyzed on its own, like `backseat check <file>`; one inside a project directory but outside `src/` gets syntax diagnostics only. The global option `--color auto|always|never` controls colored diagnostics. Exit statuses: 0 success, 1 compile, I/O or link errors (for `fmt` also files with syntax errors and, with `--check`, files that would be reformatted), 2 usage errors. The details of every command are in [development §5](docs/architecture/development.md#5-cli-and-developer-facing-tooling).

### Editor integration (VS Code)

The VS Code extension in [`editors/vscode/`](editors/vscode/) registers the language "Backseat" for `.bs` files and starts `backseat lsp` for them: syntax and semantic errors appear as diagnostics, for a project in every file of it; hover, "Go to Definition" and the quick fixes that add imports work through the language server ([above](#using-the-cli)); functions, extern declarations, classes with their members, operators and precedence groups in the outline, `core` as the read-only document `backseat-core:/core.bs`, and "Format Document" formats the file like `backseat fmt` (on demand; the extension does not turn on format-on-save). It highlights keywords (also `import`, `export` and `init`, and `project` in the declaration `project <name>;` of `project.bs`), literals, comments, the built-in types and functions (also `on_class_complete`), `Self` and `::`, operator runs, operator and precedence declarations, operator imports, the directive `prelude = false;`, `true` and `false`, attributes `[[path]]`, the contents of token sequences with the splices and bound names `#path` in them as embedded code, and the command "Backseat: Build and Run" (command palette or the play button in the editor title bar) asks the language server for the file's project, saves the modified Backseat files below the project directory and runs `backseat run <project directory>` in a terminal in the project directory, or, for a file in no project, saves it and runs `backseat run <file>` in the file's folder. It is published as a preview to the [Visual Studio Marketplace](https://marketplace.visualstudio.com/items?itemName=mgerhold.backseat-language) and [Open VSX](https://open-vsx.org/extension/mgerhold/backseat-language) as `mgerhold.backseat-language` ([decision 0018](docs/decisions/0018-editor-integration.md)); install it from there, or build a local `.vsix` as shown below.

The extension does not include the `backseat` executable. Install the release archive ([above](#installation)), or install it from the repository root inside the environment, or build it with `cargo build` and use the setting below:

```sh
cargo install --path crates/backseat-cli   # installs `backseat` into ~/.cargo/bin
```

To use the extension from the checkout instead of a registry, build the `.vsix` inside the environment and install it into VS Code:

```sh
cd editors/vscode
npm ci
npm run package                                   # writes backseat-language-0.2.0.vsix
code --install-extension backseat-language-0.2.0.vsix
```

The setting `backseat.server.path` names the `backseat` executable that the extension starts with `lsp` and uses for "Backseat: Build and Run". The default `backseat` is looked up on the `PATH`; an absolute path is used as it is, and another relative path, such as `target/debug/backseat` after `cargo build`, is resolved against the workspace folder. Changing it restarts the language server; "Backseat: Restart Language Server" restarts it by hand, for example after rebuilding the compiler. A `backseat` from the release archive brings its linker and musl, so "Backseat: Build and Run" needs nothing else. A `backseat` built with `cargo` links with `ld.lld` and the musl C library in `BACKSEAT_MUSL_DIR`, so it needs both in the terminal: use the environment there (direnv loads it when the terminal enters the repository) or start VS Code from `nix develop`. If the server cannot be started, the extension shows an error with the configured path and an "Open Settings" action; it says when the executable was not found. The BrightScript extension also uses `.bs`; with both installed, set `"files.associations": {"*.bs": "backseat"}`. The extension's [README](editors/vscode/README.md) describes the features, the npm scripts and the settings in detail.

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
