# 0006 — Entry-point ABI, symbol naming, object emission and native linking

## Status

*Accepted* (approved by the project owner, 2026-11-30). The owner gave these preferences before the draft (issue #76): a generated C-ABI `main` wrapper, internal linkage with plain names for all Backseat functions, and the executable in the current directory by default, and asked for a broader linker investigation before a linking strategy was proposed. In review, the owner decided that the driver removes `NIX_LDFLAGS` from the linker environment, deferred the libcall naming rule and portable executables ([#93](https://github.com/mgerhold/backseat/issues/93)), asked for diagnostic codes for the entry-point diagnostics, and accepted the remaining details as proposed.

Amended 2026-12-02 (approved by the project owner): inputs must have the extension `.bs`; an explicit `-o` naming the input is rejected as well; an empty `BACKSEAT_LINKER` counts as unset (#79); see [§7](#7-linker-discovery-and-environment) and [§8](#8-output-and-temporary-files).

Amended 2026-12-20 (by [decision 0017](0017-first-output-slice.md), [#241](https://github.com/mgerhold/backseat/issues/241), approved by the project owner 2026-12-20): extern C functions of Milestone 3a.1. `E0002` becomes reachable with parameters ([§2](#2-accepted-signatures-and-diagnostics)); an extern function is an LLVM declaration with external linkage under its verbatim C name, and an extern function named `main` is rejected (`E0053`) ([§3](#3-symbol-naming-and-linkage)); extern functions use the C calling convention ([§4](#4-calling-convention)). The other rules of this record stay valid.

Amended 2026-12-24 (by [decision 0023](0023-portable-executables.md), [#93](https://github.com/mgerhold/backseat/issues/93), approved by the project owner): the default target is `x86_64-unknown-linux-musl`, whose executables `ld.lld` links statically against musl, without `clang` ([decision 0023 §4](0023-portable-executables.md#4-the-musl-link)). The linking rules of [§6](#6-linking) and [§7](#7-linker-discovery-and-environment) apply unchanged to `x86_64-unknown-linux-gnu`, the dynamic option, selected with `--target`; [§5](#5-object-emission) applies to both targets. Portable executables are decided there.

Amended 2026-12-25 (by [decision 0025](0025-modules-imports-and-the-scheduler.md), [#371](https://github.com/mgerhold/backseat/issues/371), *proposed*, pending the project owner's approval): projects of several modules. The entry point of a project is `function main` in `src/main.bs`; without that file, `E0001` is labeled at the `project` declaration of `project.bs` ([§2](#2-accepted-signatures-and-diagnostics); [decision 0025 §5](0025-modules-imports-and-the-scheduler.md#5-the-entry-point)). In a project every internal symbol is the module path, `::` and the name (`@"census::count"`), the Backseat `main` stays `backseat.main`, the BIR program records its entry function instead of lowering finding it by name, and extern declarations of one C name with one signature are merged into one declaration ([§3](#3-symbol-naming-and-linkage); [decision 0025 §9](0025-modules-imports-and-the-scheduler.md#9-symbols-and-code-generation)). The LLVM module of a project is named after the project ([§5](#5-object-emission)). Single-file mode is unchanged.

Amended 2026-12-26 (by [decision 0025](0025-modules-imports-and-the-scheduler.md), owner answer on [#371](https://github.com/mgerhold/backseat/issues/371#issuecomment-8090256474), *proposed*, pending the project owner's approval): the default output of `build` ([§8](#8-output-and-temporary-files); [decision 0025 §2](0025-modules-imports-and-the-scheduler.md#2-selecting-the-mode)). A project's executable is written to `<project directory>/build/<name>`, with `build/` created when missing; a single file's executable is written next to the source file (`backseat build examples/answer.bs` → `examples/answer`). `-o` still overrides it, relative to the working directory; a derived path that is an existing directory, or a `build` that is a file, is `E0030`; the object file stays in the system temporary directory. Until 3c.1 implements it, the CLI writes to the working directory.

## Context

Milestone 1 ([roadmap §3](../architecture/roadmap.md#3-milestone-1--first-native-executable)) must turn the reference program

```text
function answer() ~> I32 {
    42
}

function main() ~> I32 {
    answer()
}
```

into a native x86-64 Linux executable that exits with status 42. The entry-point ABI is an open detail of slice 1 ([architecture §14](../architecture/architecture.md#14-remaining-architecture-work)); ABI, linker and interop rules are open in the [language design record §25.2](../language/language-design-decisions.md#252-syntax-or-library-api-details-that-can-be-refined-during-development). The roadmap names `main()` returning `I32` as the proposed first signature, not as a full specification of entry-point or exit-code semantics.

Constraints:

- Host and target are distinct, and the target configuration is explicit ([architecture §11](../architecture/architecture.md#11-native-backend-and-target-model), Decision 10). The only target is `x86_64-unknown-linux-gnu`.
- LLVM is used only in `backseat-codegen-llvm`, through Inkwell 0.11 against LLVM 23.1.5 ([decision 0001](0001-toolchain-versions.md)).
- A native runtime is added only where it is needed for platform integration, allocation or failure handling ([architecture §13](../architecture/architecture.md#13-standard-library-and-runtime-boundary)).
- The pinned dev shell already provides Clang 23.1.5 (Nix `clang-wrapper`) and LLD 23.1.5. CI runs inside it.
- Downstream tasks need concrete rules: type checking of the entry point (#73), LLVM lowering (#77), object emission (#78), the driver and linking (#79), the CLI (#80) and the fixtures (#87).

### Linker investigation

All linkers below come from the pinned nixpkgs revision (`nixos-26.11`, `113c616`). Each one is available as a substitute from `cache.nixos.org`, so nothing is built locally. Timings are the mean of 40 links of the reference object (`hyperfine -N --warmup 5`) on a 32-thread WSL2 machine. With a 928-byte object, these numbers mostly measure process start-up and the shell-script overhead of the Nix `clang-wrapper` (about 70 ms), not the linkers. Every variant produced an executable that exits with status 42, and two links of the same object gave identical bytes in every case. The commands and outputs are in the pull request that introduced this record.

| Linker / approach | Version in pinned nixpkgs | In dev shell | License | Maturity and maintenance | Link time | Executable size |
| --- | --- | --- | --- | --- | --- | --- |
| `clang` driver, default linker (GNU `ld.bfd` through the Nix `ld-wrapper`) | binutils 2.46 | yes | GPL-3.0-or-later | the reference Linux linker; actively maintained | 83 ms | 15 736 B |
| `clang -fuse-ld=lld` | LLD 23.1.5 | yes | Apache-2.0 WITH LLVM-exception | mature; same release and project as our LLVM; actively maintained | 79 ms | 5 936 B |
| `clang -fuse-ld=mold` | mold 3.0.0 | no | MIT (since mold 2.0) | mature for x86-64 Linux; mostly one maintainer | 96 ms | 7 800 B |
| `clang -fuse-ld=gold` | binutils 2.46 | yes (part of binutils) | GPL-3.0-or-later | **deprecated** upstream: since binutils 2.44 it is only in a separate `binutils-with-gold` tarball and will be removed unless someone takes over maintenance | 82 ms | 7 696 B |
| `clang --ld-path=wild` | wild 0.11.0 | no | MIT OR Apache-2.0 | young (0.x), Linux only, fast-moving | 94 ms (± 42) | 6 544 B |
| `ld.lld` directly, with explicit `Scrt1.o`, `crti.o`, `crtn.o`, `-lc` and dynamic linker | LLD 23.1.5 | yes | as LLD | as LLD | 12 ms | 4 064 B |
| LLD as a library (in process, `lld::lldMain`), freestanding `_start` | `lld-23.1.5-lib` (`liblldELF.a`, `liblldCommon.a`) and `-dev` headers | yes (static archives only) | as LLD | stable C++ entry point since LLVM 17; no C API and no maintained Rust binding | (in process) | 1 120 B |
| `ld.lld -static`, freestanding `_start`, no libc | LLD 23.1.5 | yes | as LLD | as LLD | 10 ms | 1 120 B |
| `clang -static` against `glibc.static` | glibc 2.44 | no (`glibc.static` would have to be added) | LGPL (glibc) | glibc discourages static linking (NSS, `dlopen`) | — | 812 280 B |
| musl (static) | musl 1.2.6 | no | MIT | mature | — | — |

Further findings:

- **The Nix `clang-wrapper` reads the dev-shell environment.** It applies `NIX_LDFLAGS`, `NIX_HARDENING_ENABLE` and similar variables. In particular, `mkShell` puts `-rpath <checkout>/outputs/out/lib` into `NIX_LDFLAGS`, so every executable linked inside the shell has a `RUNPATH` that names the directory where `nix develop` was started. The executable then depends on the checkout path (for example a different worktree or CI directory), although two links in the same shell are identical. Setting `NIX_NO_SELF_RPATH = "1"` in the dev shell removes this entry. With `-fuse-ld=lld` the executable then has no `RUNPATH` at all; this was verified with a modified copy of the flake. With the default `ld.bfd`, the Nix `ld-wrapper` also adds `RUNPATH` entries for glibc and the GCC runtime.
- **Running outside the Nix shell.** The executable's program interpreter is `/nix/store/…-glibc-2.44-57/lib/ld-linux-x86-64.so.2`. It runs outside the dev shell (`env -i ./answer` → 42) as long as this store path exists. It fails on a machine without that store path: with `/nix` hidden in a mount namespace it exits with `not found` (127). An executable linked with `-Wl,--dynamic-linker=/lib64/ld-linux-x86-64.so.2` runs on the Ubuntu 24.04 host (glibc 2.39), even though it was linked against glibc 2.44. That works only because it needs nothing newer than `__libc_start_main@GLIBC_2.34`, and it would not run on NixOS without `nix-ld`. Static executables (freestanding or static glibc) and the host's own `cc` ran in every case.
- **Missing tools.** If `clang` is missing, spawning it fails with `NotFound`. If `ld.lld` is missing, `clang -fuse-ld=lld` exits with status 1 and prints `clang: error: invalid linker name in argument '-fuse-ld=lld'`.
- **The dev shell sets `CC=gcc` and `LD=ld`,** so these variables are not suitable for choosing the Backseat linker driver.
- **LLD as a library** links (a 0.7 s build of a C++ shim against `liblldELF.a`, `liblldCommon.a`, `libLLVM.so`, `-lz` and `-lzstd`). It linked twice in one process (`canRunAgain = 1`), and the result was byte-identical to an `ld.lld` run. Using it from Rust would need a C++ shim compiled in a build script (the `cc` crate) and a C++ toolchain at build time, because LLD has no C API. It is also not thread-safe for concurrent links. It still needs the C runtime objects and libc paths, so it does not remove the discovery problem; it only removes the process spawn.
- **Freestanding `_start`.** A generated `_start` that calls the Backseat `main` and then the `exit_group` system call (inline assembly) links with `ld.lld -static` alone. It needs the `stackrealign` attribute (or an assembly stub), because the stack at `_start` is 16-byte aligned without a return address. This is already a small runtime written by hand: anything beyond the exit status (arguments, environment, I/O, allocation, thread-local storage, stack protector, signal handling) would need either more of it or libc after all.
- **Plain internal names and libcalls.** A user function named `exit` with internal linkage is harmless: libc's own call to `exit` is resolved inside `libc.so`, and the prototype still exits with 42. However, LLVM resolves *libcalls that it generates itself* by name inside the object. In the prototype, an internal function named `memset` and a 4 KiB `llvm.memset` (lowered to a `memset` call at `-O0`) produced `R_X86_64_PLT32 memset` against the **local** symbol, so the compiler-generated call went to the user function instead of libc. The Milestone 1 subset cannot trigger libcalls (only `I32` constants and calls), but later features (aggregate copies, 128-bit division, floating-point operations) can.
- **Object emission needs the LLVM asm printer.** The existing `initialize_x86` in `backseat-codegen-llvm` sets `asm_printer: false`. Object emission then fails with `TargetMachine can't emit a file of this type`; with `asm_printer: true` it works. Emitting the same module twice, to memory and to a file, gave identical bytes.

## Decision

### 1. Entry point and exit status

- The Backseat `main` is an ordinary internal function (see §3). The compiler generates a separate **C-ABI wrapper** `int main(void)`: LLVM `define i32 @main()`, external linkage, default visibility, C calling convention. The wrapper calls the Backseat `main` and returns its value unchanged. The wrapper is the only externally visible symbol.
- The C runtime (`Scrt1.o` → `__libc_start_main`) calls the wrapper and passes the return value to `exit`. The kernel keeps only the low 8 bits, so the **observed exit status is the `I32` value modulo 256** (two's complement, i.e. `value & 0xFF`). Verified: 42 → 42, 255 → 255, 256 → 0, 2 147 483 647 → 255, −1 → 255. The compiler does not check, clamp or warn about values outside 0–255. A dedicated exit-status type or API is left to the later entry-point specification.
- The wrapper is generated in the same LLVM module, after lowering, by `backseat-codegen-llvm`. BIR does not contain it.

### 2. Accepted signatures and diagnostics

- Milestone 1 accepts exactly one entry-point signature: `function main() ~> I32` (no parameters, declared return type `I32`). `main` is otherwise an ordinary function and may also be called from Backseat code.
- Entry-point validation is a separate semantic query (#73) that runs after name resolution and type checking of signatures. Because every Milestone 1 program is an executable, **both `check` and `build` run it**: `check` fails exactly when `build` would fail for a semantic reason. Diagnostics (initial wording, may be refined by the implementation; tests check message substrings and codes):

  | Code | Case | Message | Primary label |
  | --- | --- | --- | --- |
  | `E0001` | no function named `main` | ``no `main` function found`` + help ``add `function main() ~> I32 { … }` `` | empty span at the end of the file (so fixtures can pin a line and column) |
  | `E0002` | `main` has parameters | `` `main` must not have parameters`` | the parameter list |
  | `E0003` | return type is not `I32` (or is omitted, if a later grammar allows that) | `` `main` must return `I32` `` | the return type (or the function name, if the type is omitted) |

- **Diagnostic codes** (the owner asked for codes for these diagnostics): the entry-point diagnostics carry the codes above, so fixtures and tools can match them independently of the wording. The format is `E` followed by four decimal digits, as in rustc: `E` marks an error, and the number is an opaque identifier that is assigned once, in order of introduction, and never reused or reassigned to a different meaning. These are the first codes in the project. The general code-numbering scheme and catalog remain open ([development §6](../architecture/development.md#6-diagnostics)); if that later decision chooses a different format, these three codes are renamed with it.

- *Milestone 3a.1:* [decision 0017 §2](0017-first-output-slice.md#2-function-parameters) introduces parameters, so `E0002` can occur.

- An erroneous return type (for example an unknown type name, already reported by name resolution) does not produce another entry-point diagnostic, so errors do not cascade. A duplicate `main` is reported by the general duplicate-function check (#72), not by the entry-point query.

### 3. Symbol naming and linkage

- Every Backseat function gets **internal linkage** and its **plain source name** as its LLVM name (`answer` → `@answer`).
- **Exception:** the Backseat `main` is named `backseat.main`, because the wrapper takes the LLVM name `main` in the same module. The `.` cannot occur in a Backseat identifier ([decision 0005](0005-milestone-1-grammar.md) §3: `.` is not an XID character), so this name never collides with a user function. Names of later compiler-generated symbols also use the `backseat.` prefix.
- Lowering adds functions under exactly these names and treats any renaming by LLVM (`name.1`) as an internal error. Name resolution already rejects duplicate functions.
- Internal names appear only as local (`STB_LOCAL`) symbols in the symbol table (useful for debugging). They cannot clash with C library symbols at link time.
- **Known limitation:** an internal user function whose name matches a libcall that LLVM generates (`memset`, `memcpy`, `__divti3`, …) captures that libcall (see the investigation). This cannot happen in Milestone 1. The owner deferred the rule: before the first feature that can make LLVM emit libcalls, a mangling scheme or a reserved prefix for Backseat functions must be decided.
- *Milestone 3a.1:* [decision 0017 §6](0017-first-output-slice.md#6-symbol-names-namespace-and-linkage): an extern function `unsafe extern function putchar(c: I32) ~> I32;` becomes the LLVM declaration `declare i32 @putchar(i32)` with external linkage under its verbatim name, resolved by the linker against libc; it shares the namespace of the other functions. The wrapper stays the only externally visible symbol that the object defines. An extern function named `main` is rejected (`E0053`).
- A mangling scheme for exported symbols is decided when multi-module builds or separate compilation need exported symbols. Plain names only work while a program is one LLVM module.

### 4. Calling convention

Provisionally, all Backseat functions use LLVM's default C calling convention (`ccc`, System V AMD64 on the target). Lowering sets no function attributes. LLVM may still switch internal functions whose address is not taken to `fastcc` when optimizations are enabled later. A Backseat-specific convention is decided together with FFI and function values.

*Milestone 3a.1:* [decision 0017 §3](0017-first-output-slice.md#3-extern-declarations): extern functions always use the C calling convention of the target; `I32` is C `int` and a `Unit` return type is `void`.

### 5. Object emission

| Setting | Value | Rationale |
| --- | --- | --- |
| Objects | one LLVM module and one ELF relocatable object per build (Milestone 1: one source file) | whole-program module keeps internal linkage and plain names valid |
| Triple | from `backseat_base::Target` (`x86_64-unknown-linux-gnu`; since [decision 0023](0023-portable-executables.md) by default `x86_64-unknown-linux-musl`, with the same settings) | explicit target, never the host |
| CPU / features | `x86-64` / none (the existing `CPU` and `FEATURES` constants) | generic baseline; never `get_host_cpu_name()` or `-march=native` |
| Relocation model | PIC (`RelocMode::PIC`) | the executable is linked as PIE (the toolchain default and the hardened default on current distributions) |
| Code model | default (small on x86-64) | sufficient for programs below 2 GiB of code and data |
| Optimization level | none (`OptimizationLevel::None`) | no user option in Milestone 1; adding `-O` is a later task |
| LLVM initialization | x86 target with `asm_printer: true` | required for object emission (see the investigation) |
| Module name / `source_filename` | the source file's name without directories (`answer.bs`) | ends up in the object's `STT_FILE` symbol; avoids absolute paths in the output |
| Emission | to a memory buffer, then written to the temporary object file | the same bytes for the same input (verified) |

Debug information and unwind-table policy are out of scope. LLVM currently emits `.eh_frame` by default.

### 6. Linking

*Amended 2026-12-24 ([decision 0023](0023-portable-executables.md#2-the-triple-decides-the-link-mode)):* this section and §7 apply to the target `x86_64-unknown-linux-gnu`. The default target `x86_64-unknown-linux-musl` is linked statically with `ld.lld -static -pie --no-dynamic-linker` and musl's C runtime objects, found through `BACKSEAT_MUSL_DIR` and `BACKSEAT_LLD` ([decision 0023 §3–§4](0023-portable-executables.md#3-discovery-of-musl-and-lld)).

The driver links with **`clang` as the linker driver and LLD as the linker**:

```sh
clang --target=x86_64-unknown-linux-gnu -fuse-ld=lld -pie -o <output> <object>
```

- `--target` is passed explicitly from `backseat_base::Target`, so the driver never relies on clang's host default. `-pie` is explicit, so the result does not depend on clang's defaults.
- The executable links dynamically against the toolchain's glibc (`libc.so.6`, the only `NEEDED` entry) and the C runtime objects that clang selects (`Scrt1.o`, `crti.o`, `crtbeginS.o`, `crtendS.o`, `crtn.o`).
- The driver captures the linker's stdout and stderr. A non-zero exit status becomes a structured error that contains the command, the exit status and stderr (#79). The object file is never passed through the CLI's own diagnostics.

Rationale:

- clang knows where the C runtime objects, libc and the dynamic linker are on Nix and on other distributions. Calling `ld.lld` directly would mean reimplementing this per distribution, or adding paths to the flake for the compiler to read.
- LLD is part of the pinned toolchain and comes from the same LLVM release as the code generator. It is deterministic (byte-identical relinks), fast, permissively licensed and a cross linker by design (no host-specific build), which suits the host/target separation. Because `-fuse-ld=lld` bypasses the Nix `ld-wrapper`, the wrapper adds no `RUNPATH` entries.
- This approach needs no new packages or crates, and it keeps libc available for the runtime facilities that later milestones will need (§13).

### 7. Linker discovery and environment

- The linker driver is the program `clang`, looked up on `PATH`. The environment variable **`BACKSEAT_LINKER`** overrides it (a program name or path). An empty `BACKSEAT_LINKER` counts as unset (amendment, #79). `CC` is not used, because the dev shell sets it to `gcc`. The driver API takes the linker driver as an explicit configuration value, so tests can point it at a missing path (#79). A CLI option is not added in Milestone 1.
- Missing linker driver: a structured error naming the program that was tried and the override variable (for example ``linker driver `clang` not found; install Clang and LLD or set BACKSEAT_LINKER``). Missing LLD is reported through the clang failure above (stderr included).
- The flake already provides `clang` and `lld`, so no new package is needed. CI needs nothing else, because it already runs every command inside `nix develop`.
- **The driver removes `NIX_LDFLAGS`** (owner decision) from the environment of the linker process, so that the Nix `clang-wrapper` does not add the dev shell's `-rpath <checkout>/outputs/out/lib` and executables get no `RUNPATH` that depends on the directory where the shell was started. This works wherever the compiler runs, without a flake setting. Verified inside `nix develop`: linking with `NIX_LDFLAGS` set produces that `RUNPATH`; linking the same object with `env -u NIX_LDFLAGS` produces none, and the executable still exits with 42, also under `env -i`. The driver leaves all other variables unchanged. A test in #79 asserts that a linked executable has no `RUNPATH`.
- *Amended 2026-12-24:* decided by [decision 0023](0023-portable-executables.md): the default target `x86_64-unknown-linux-musl` produces static executables that run on any x86-64 Linux system; the following paragraph still describes `x86_64-unknown-linux-gnu`. Of the options listed, static musl was chosen, and the standard interpreter path was rejected (it needs glibc 2.34).
- Produced executables run outside the dev shell on any machine where their glibc store path exists. They are **not portable** to machines without that Nix store path. This is a property of the Nix toolchain, not of this approach: with a system Clang on a conventional distribution, executables use the standard interpreter path. Because Milestone 1 builds and tests everything inside the Nix environment, the owner accepted this for Milestone 1 and deferred portable executables to a separate decision ([#93](https://github.com/mgerhold/backseat/issues/93)). Options are the standard interpreter path, static linking against glibc, static linking against musl (a second target) and freestanding executables; from today's view, static musl is the preferred long-term option, possibly combined with the standard interpreter path for dynamic builds.

### 8. Output and temporary files

- Input: the source file must have the extension `.bs`, compared exactly and case-sensitively (`answer.BS` and `answer` are rejected). The driver checks this when it loads the input, so `check`, `build` and `dump` accept the same files, and reports a structured error otherwise (for example ``expected a Backseat source file with the extension `.bs`, found `prog.txt` ``) (amendment, #79).
- *Proposed 2026-12-26 by [decision 0025 §2](0025-modules-imports-and-the-scheduler.md#2-selecting-the-mode) (see the Status note): next to the source file in single-file mode, `<project directory>/build/<name>` for a project.*
- Default output: `./<stem>` in the **current working directory**, where `<stem>` is the source file name without its `.bs` extension (`backseat build examples/answer.bs` → `./answer`). `-o <path>` overrides this, relative to the working directory.
- If the output path is the input file itself, the driver reports an error instead of overwriting the source. This applies to an explicit `-o` as well as to the derived path (amendment, #79). The comparison resolves symbolic links and different spellings of the same path; since inputs end in `.bs`, the derived path can only be the input through a symbolic link.
- The object file is written to a fresh, uniquely named temporary directory under the system temporary directory (`std::env::temp_dir()`, which honors `TMPDIR`), and the directory is removed after linking, whether linking succeeded or failed. Nothing is written next to the source or the output. (#79 uses the `tempfile` crate for this.) An option to keep intermediate files is not part of Milestone 1.
- If a build has errors, no object and no executable is produced. LLD writes the output through a temporary file and a rename, so a failed link leaves no partial executable.

## Alternatives

- **Emit the Backseat `main` directly as the C `main` symbol** (no wrapper). This was rejected by the owner's preference: it ties the Backseat function to the C ABI. A wrapper keeps that function an ordinary internal function and gives later entry-point signatures (arguments, a result type, `Never`) one place for the adaptation.
- **Mangle all names now** (for example `_BS…` or `backseat.<module>.<name>`). This would fix the libcall issue in advance, but the owner prefers plain internal names until exported symbols are needed. It is deferred, with the libcall trigger recorded above.
- **Rename the wrapper instead of the Backseat `main`.** This is not possible: the C runtime calls the symbol `main`.
- **`clang` with its default linker (`ld.bfd` through the Nix `ld-wrapper`).** It works, but the wrapper adds `RUNPATH` entries for glibc and the GCC runtime, the executable is larger, and the result depends on more environment variables. The linker is also GPL-licensed, which does not matter for an external process but would matter for in-process use.
- **`clang -fuse-ld=mold` / `wild`.** Both work and are fast on large links, but neither is in the dev shell (adding one means a new flake package), the reference program is too small to benefit, and `-fuse-ld=mold` needs `-B<dir>` or `--ld-path`. wild is still 0.x. Revisit them if link time becomes significant.
- **`clang -fuse-ld=gold`.** Deprecated upstream; not suitable for new work.
- **`ld.lld` directly with explicit runtime objects.** This is the fastest option (12 ms instead of 79 ms, which is mostly wrapper overhead) and gives the most control over the command line and the smallest output. However, the compiler would have to know `Scrt1.o`, `crti.o`, `crtn.o`, the libc directory and the dynamic linker for every distribution (Nix store paths, Debian multiarch paths, `lib64`), or the flake would have to provide them through extra variables. This is the job of the C compiler driver. Revisit it together with static or portable linking.
- **LLD as a library.** This avoids a process spawn, and the prototype shows that it works with the pinned LLVM. It was rejected for now: it needs a C++ shim and a C++ toolchain in the Cargo build, it links LLD's static archives into the compiler, it is not safe for concurrent links, and it still needs the C runtime paths. It is worth reconsidering for a self-contained distributable compiler.
- **Freestanding `_start` without libc** (static, `ld.lld` or LLD in process only). This produces tiny, fully static executables that run on any x86-64 Linux, needs no libc discovery and has the simplest determinism story. It was rejected for now because it contradicts the chosen C-ABI `main` wrapper (nothing calls `main`). It is also already a minimal hand-written runtime (system-call exit, stack realignment), and every later platform facility (arguments, I/O, allocation, failure handling) would grow that runtime instead of using libc. [Architecture §13](../architecture/architecture.md#13-standard-library-and-runtime-boundary) asks for a runtime only where needed, and libc already provides it.
- **Static linking against glibc.** This runs without the Nix store but needs `glibc.static` in the flake, produces 0.8 MB executables, and glibc does not support it fully (NSS, `dlopen`). It is deferred to the portability decision.
- **musl.** This would mean a different target (`x86_64-unknown-linux-musl`), which is out of scope; it is a candidate for portable static executables later.
- **The standard interpreter path** (`--dynamic-linker=/lib64/ld-linux-x86-64.so.2`). This makes executables run on other distributions with a new enough glibc, but it breaks them on NixOS. It is deferred to the portability decision.
- **`NIX_NO_SELF_RPATH = "1"` in the dev shell** instead of the driver removing `NIX_LDFLAGS`. It works, but only when the compiler runs inside this flake's shell; the driver should not depend on the environment it is started from. Rejected by the owner's decision.
- **Descriptive diagnostic codes** (for example `missing-main`) instead of `E` numbers. Readable without a catalog, but long, and a renamed concept would need a renamed code; numbered codes stay stable when wording changes. A later code-numbering decision can still change the format.
- **Use `CC` or a fixed `cc`.** In the dev shell, `CC=gcc` and `cc` resolve by `PATH` order, so the selected toolchain would be ambiguous.
- **Place the object next to the output (`answer.o`).** This could overwrite user files and leaves files behind after failures.

## Consequences

- #73 implements the entry-point query and diagnostics of §2, including the codes `E0001`–`E0003`; `check` and `build` both report them. #87's entry-point fixtures can pin the codes.
- #77 lowers functions with internal linkage and plain names, emits the Backseat `main` as `backseat.main`, and generates the `main` wrapper.
- #78 enables the asm printer during x86 initialization and emits objects with the settings of §5. The documentation of the provisional defaults on `TargetMachine` is updated to reference this record.
- #79 creates the linker invocation of §6–§8 (`BACKSEAT_LINKER`, structured errors including stderr, temporary directory, removal of `NIX_LDFLAGS` from the linker environment).
- #80 adds `-o` and the default output path. #87 can rely on the modulo-256 rule (2 147 483 647 → exit status 255).
- Executables built in the Nix environment depend on the Nix store glibc path; portable executables are decided in [#93](https://github.com/mgerhold/backseat/issues/93) (*amended 2026-12-24:* by [decision 0023](0023-portable-executables.md), static musl executables by default). Portability, static linking, alternative linkers and LLD as a library can be revisited without changing the entry-point and naming rules.
- Before any feature that can make LLVM emit libcalls, a mangling or reserved-prefix rule for Backseat functions must be decided (deferred by the owner).
- The exit-status rule and the accepted `main` signature should also be reflected in the language design record when the entry-point specification is written.
