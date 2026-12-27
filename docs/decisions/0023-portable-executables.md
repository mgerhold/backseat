# 0023 — Portable executables: static musl as the default target

## Status

*Accepted* (approved by the project owner, 2026-12-24, in the review of [PR #363](https://github.com/mgerhold/backseat/pull/363); [#93](https://github.com/mgerhold/backseat/issues/93)). In that review the owner also accepted the proposed details: `E0032` for missing toolchain configuration, the message "cannot run the linker", and no check of the musl directory's files before linking. The project owner answered the questions of this record after the research, before drafting: the comment "Owner preferences (after the research, 2026-12-24)" on #93. The column "Source" of the [overview](#overview) records where each rule comes from: "owner (n)" is decision n of that comment, "proposed" a rule that this record proposes.

This record amends [decision 0006](0006-entry-point-and-linking.md) (§5, §6, §7, Consequences), the [architecture](../architecture/architecture.md) (§11 and §13) and the [development guide](../architecture/development.md) (§2, §4, §5, §6.1); see [§8](#8-amendments).

Amended 2026-12-27 (by [decision 0030](0030-distributable-compiler.md), [#361](https://github.com/mgerhold/backseat/issues/361), *accepted* 2026-12-27): bundling ([§3](#3-discovery-of-musl-and-lld)) is decided: a release archive ships musl's `rcrt1.o`, `crti.o`, `crtn.o` and `libc.a` in `lib/backseat/x86_64-unknown-linux-musl/` and a static `ld.lld` executable, both found relative to the `backseat` binary; nothing is embedded in the compiler and LLD stays out of process. The lookup order is the variable if set, then the bundled file, then `ld.lld` on `PATH` (musl has no `PATH` step), and the `E0032` messages (the linker cannot be run, or a part of the toolchain that linking needs is not configured) of the musl target end with "or reinstall backseat" ([decision 0030 §3](0030-distributable-compiler.md#3-the-linker)–[§5](0030-distributable-compiler.md#5-lookup-order), [§14](0030-distributable-compiler.md#14-diagnostics)).

## Context

[Decision 0006](0006-entry-point-and-linking.md#6-linking) links every executable with `clang --target=x86_64-unknown-linux-gnu -fuse-ld=lld -pie`, dynamically against the toolchain's glibc. Inside the pinned Nix environment, the executable's program interpreter is a Nix store path (`/nix/store/…-glibc-2.44-79/lib/ld-linux-x86-64.so.2`), so it runs only where that store path exists. Since Milestone 3a.1 programs print text, and since Milestone 3a.2 they are built and run from an editor; the owner wants executables that also run on other machines (#93).

Constraints:

- Host and target are distinct, and the target is explicit ([architecture §11](../architecture/architecture.md#11-native-backend-and-target-model), Decision 10). The target model in `backseat-base` knows one target, `x86_64-unknown-linux-gnu`.
- A native runtime is added only where needed ([architecture §13](../architecture/architecture.md#13-standard-library-and-runtime-boundary)); so far the C library is the runtime: the C-ABI `main` wrapper of decision 0006 §1 is called by the C runtime, and extern functions such as `putchar` resolve against the C library ([decision 0017 §6](0017-first-output-slice.md#6-symbol-names-namespace-and-linkage)).
- The flake pins the toolchain ([decision 0001](0001-toolchain-versions.md)); CI runs every command inside it.

### Research

All packages come from the pinned nixpkgs revision and are substituted from `cache.nixos.org`; nothing is built locally, and `flake.lock` does not change. The relevant versions: Clang and LLD 23.1.6, musl 1.2.6 (`lib/` holds `rcrt1.o`, `crt1.o`, `Scrt1.o`, `crti.o`, `crtn.o`, `libc.a`), `glibc-2.44-79-static`, zig 0.17.1. The objects of the reference programs `examples/answer.bs` (exit status 42) and `examples/hi.bs` (prints `Hi`) were emitted by the compiler and linked with each variant twice; the variants script prints size, exit status, whether the relink was byte-identical, the program interpreter, the `NEEDED` libraries and the required glibc symbol versions.

| Variant | Link command (object `program.o`) | `answer` / `hi` size | Interpreter, libraries | Runs on |
| --- | --- | --- | --- | --- |
| today (decision 0006) | `clang --target=x86_64-unknown-linux-gnu -fuse-ld=lld -pie` | 5 864 / 5 928 B | `/nix/store/…-glibc-2.44-79/lib/ld-linux-x86-64.so.2`, `libc.so.6` (`GLIBC_2.34`) | only where that store path exists |
| standard interpreter path | as above `-Wl,--dynamic-linker=/lib64/ld-linux-x86-64.so.2` | 5 800 / 5 880 B | `/lib64/ld-linux-x86-64.so.2`, `libc.so.6` (`GLIBC_2.34`) | Ubuntu 24.04; **not** Debian 11 (``version `GLIBC_2.34' not found``), Alpine (`not found`, no glibc), NixOS without `nix-ld` |
| static glibc | `clang … -static -L<glibc-static>/lib` | 812 288 / 812 864 B | none | everywhere tried, but embeds 10 `/nix/store` strings (NSS and locale paths) |
| static-PIE glibc | `clang … -static-pie -L<glibc-static>/lib` | 846 960 / 847 664 B | none | as static glibc |
| musl through the Nix `clang` | `clang --target=x86_64-unknown-linux-musl -static-pie -nostdlib <musl objects> -lc` | 7 640 / 12 472 B | none | everywhere; the Nix `clang-wrapper` warns and adds glibc `-L` directories, so it must not be used for musl |
| **musl, `ld.lld` directly (chosen)** | `ld.lld -static -pie --no-dynamic-linker -o out $MUSL/rcrt1.o $MUSL/crti.o program.o $MUSL/libc.a $MUSL/crtn.o` | 7 456 / 12 080 B | none | an empty root, Debian 11, Ubuntu 24.04, Alpine, `FROM scratch` |
| musl, `ld.lld`, non-PIE | as above with `-static` and `crt1.o` | 6 160 / 10 496 B | none | as above (not position-independent) |
| zig `cc -target x86_64-linux-musl` | `zig cc -target x86_64-linux-musl -static` | 1 114 632 / 1 151 552 B | none | everywhere; zig is a 461 MiB second toolchain |
| zig `cc -target x86_64-linux-gnu.2.17` | `zig cc -target x86_64-linux-gnu.2.17` | 6 984 / 7 392 B | `/lib64/ld-linux-x86-64.so.2`, `libc.so.6` (`GLIBC_2.2.5`) | conventional distributions; not Alpine, not NixOS without `nix-ld` |

Every variant relinked byte-identically, and every executable returned 42 or printed `Hi` on the build machine. Link times (mean of 40 links of `answer`, `hyperfine -N --warmup 5`): 87 ms through the Nix `clang-wrapper` (today), 86 ms with the standard interpreter path, 99 ms static glibc, 89 ms musl through `clang`, **14 ms** musl with `ld.lld` directly (static-PIE; 13.7 ms non-PIE). The difference is the shell-script overhead of the wrapper, as in decision 0006.

Evidence for the chosen variant, rerun with the implementation of this record (`backseat build examples/hi.bs`, default target):

```text
$ file hi
hi: ELF 64-bit LSB pie executable, x86-64, version 1 (SYSV), static-pie linked, not stripped
$ readelf -d hi | head -3
Dynamic section at offset 0x1990 contains 15 entries:
 0x000000006ffffffb (FLAGS_1)            Flags: PIE
$ mkdir root && cp hi root/ && unshare --user --map-root-user --mount --root=root /hi
Hi
$ cp hi.gnu root/ && unshare --user --map-root-user --mount --root=root /hi.gnu   # --target x86_64-unknown-linux-gnu
unshare: failed to execute /hi.gnu: No such file or directory
$ docker run --rm -v $PWD:/w:ro debian:11 sh -c '/w/answer; echo $?; /w/hi'
42
Hi
$ docker run --rm -v $PWD:/w:ro alpine:latest /w/hi          # likewise ubuntu:24.04
Hi
$ docker run --rm backseat-p93-hi                             # FROM scratch, COPY hi /hi
Hi
```

The gnu executable fails in every container (`not found`, exit status 127), because the Nix store path of its interpreter is missing.

## Decision

### Overview

| # | Question | Rule | Source |
| --- | --- | --- | --- |
| 1 | Default target | `x86_64-unknown-linux-musl`, static; `x86_64-unknown-linux-gnu` stays the dynamic option, unchanged | owner (1) |
| 2 | Choosing the link mode | the target triple alone decides; `--target <triple>` on `build` and `dump`; no `--static`/`--dynamic` | owner (2) |
| 3 | Finding musl and LLD | `BACKSEAT_MUSL_DIR` (set by the dev shell), `ld.lld` on `PATH`, override `BACKSEAT_LLD`; missing variables are structured errors | owner (3), proposed (error codes and wording) |
| 4 | The musl link | `ld.lld` directly, static-PIE, musl's `rcrt1.o`, `crti.o`, `libc.a`, `crtn.o`; libcall builtins deferred | owner (4) |
| 5 | Target model | a second target and the target fact `Libc`; the default target is a driver setting | proposed |
| 6 | musl at run time | no `dlopen`, 128 KiB thread stacks, extern C functions resolve against musl | proposed (documentation) |
| 7 | Tests | default target for build and fixture tests; gnu smoke tests; one empty-root test | owner (4) |
| 8 | Amendments | decision 0006, architecture §11 and §13, development guide | proposed |

### 1. Default target

- `backseat build` and `backseat dump` use **`x86_64-unknown-linux-musl`** unless `--target` names another target. Its executables are static and run on any x86-64 Linux system: they need no program interpreter, no shared library and no file of the build machine.
- **`x86_64-unknown-linux-gnu`** remains as the dynamic option, linked exactly as in [decision 0006 §6–§7](0006-entry-point-and-linking.md#6-linking) (`clang`, `BACKSEAT_LINKER`, the toolchain's program interpreter). Inside Nix its executables still run only where the Nix store path of their interpreter exists.
- **Rust differs here:** rustc's default target on Linux is `x86_64-unknown-linux-gnu`, and musl is an opt-in target. Rust programs commonly use shared libraries (OpenSSL, system libraries through `-sys` crates), which a static musl executable cannot load, and glibc is what most distributions provide. Backseat programs use no shared library yet: the only external symbols are C functions such as `putchar`, which musl's `libc.a` provides. A static default makes every executable portable at no cost today. **Revisit** the default when dynamically loaded C libraries become central (for example a C-library interop slice beyond libc).

### 2. The triple decides the link mode

- The target's C library decides how an executable is linked: musl statically, glibc dynamically. There is no `--static` or `--dynamic` flag; a static glibc or dynamic musl executable would be a different target (and is not offered).
- `backseat build <FILE> [--target <TRIPLE>]` and `backseat dump <STAGE> <FILE> [--target <TRIPLE>]` accept the canonical triples `x86_64-unknown-linux-musl` and `x86_64-unknown-linux-gnu`. Another value is a usage error (exit status 2) that lists the supported triples. `dump` uses the target only for the LLVM IR (`target triple = "…"`); the two dumps differ only in that line, because the data layout is the same. `check` has no `--target`, since it generates no code.

### 3. Discovery of musl and LLD

- **`BACKSEAT_MUSL_DIR`** names the directory with musl's `rcrt1.o`, `crti.o`, `crtn.o` and `libc.a`. The flake's dev shell sets it to `${pkgs.musl}/lib` (musl 1.2.6 of the pinned nixpkgs). musl is **not** added to the shell's `packages`: there it would add its headers and libraries to the flags of the Nix compiler wrapper (`NIX_CFLAGS_COMPILE`, `NIX_LDFLAGS`), which compiles for glibc, for example C code in build scripts.
- **`ld.lld`** is looked up on `PATH`; **`BACKSEAT_LLD`** overrides it with a program name or path. The `ld.lld` of the dev shell is LLD 23.1.6 itself, not a Nix wrapper.
- As for `BACKSEAT_LINKER` (decision 0006 §7), an empty variable counts as unset. The driver reads no environment variable itself: `BuildOptions::from_environment` reads all three, and tests pass explicit values.
- **Errors** (proposed), with the code `E0032` ("the linker cannot be run, or a part of the toolchain that linking needs is not configured"), which already covers a missing `clang`; the fix is the same kind, installing or configuring the toolchain:
  - a musl build without musl directory: ``the target `x86_64-unknown-linux-musl` needs the musl C library; set BACKSEAT_MUSL_DIR to the directory with its `rcrt1.o`, `crti.o`, `crtn.o` and `libc.a` ``;
  - a missing LLD: ``linker `ld.lld` not found; install LLD or set BACKSEAT_LLD``;
  - a linker that cannot be started for another reason: ``cannot run the linker `…`: <cause>`` (also for `clang`; before, "the linker driver").
  - A musl directory without these files is not checked by the driver: LLD reports the missing file (`E0033`, "linking failed", with its message, which names the path).
- **Bundling** musl and LLD with the compiler, so that a distributed `backseat` needs neither variable, is follow-up [#361](https://github.com/mgerhold/backseat/issues/361). It needs the musl files embedded in the compiler (about one day) and LLD in process (several days of C++ FFI; decision 0006 rejected LLD as a library for now).

  *Amended 2026-12-27 (by [decision 0030 §4](0030-distributable-compiler.md#4-musl-in-the-archive), [decision 0030 §5](0030-distributable-compiler.md#5-lookup-order), #361, accepted 2026-12-27):* the sketch above is replaced. The musl files ship as files in the release archive and `ld.lld` as a bundled static executable (`lib/backseat/bin/ld.lld`), both found relative to the directory of `current_exe()`; no `include_bytes!`, no temporary files, no LLD in process. For each part the variable wins if it is set and not empty, then the bundled file if it exists, then `ld.lld` on `PATH`; a missing musl directory stays `E0032` (a part of the toolchain that linking needs is not configured). `BuildOptions::from_environment` also receives the installation directory, which the CLI determines; the driver still reads no environment variable itself, and tests pass explicit values. The gnu target and `BACKSEAT_LINKER` are unchanged.

### 4. The musl link

```sh
ld.lld -static -pie --no-dynamic-linker -o <output> \
    <musl>/rcrt1.o <musl>/crti.o <object> <musl>/libc.a <musl>/crtn.o
```

- **`ld.lld` directly, without `clang`.** The objects are fixed and live in one directory, so the compiler driver has nothing to discover. The Nix `clang-wrapper` must not be used for musl: it warns and adds glibc library directories. Calling LLD directly also takes 14 ms instead of 87 ms.
- **Static-PIE** (`-static -pie --no-dynamic-linker` with `rcrt1.o`, which relocates the executable itself before `main`): the object is already PIC (decision 0006 §5), and the executable keeps address-space layout randomization. The non-PIE variant (`crt1.o`) is 1.3 KB smaller and was rejected for that reason.
- The C-ABI `main` wrapper of decision 0006 §1 is unchanged: musl's `__libc_start_main` calls it and passes its result to `exit`, so the exit status is the `I32` result modulo 256 as before.
- The driver removes `NIX_LDFLAGS` from the environment of `ld.lld` as it does for `clang` (decision 0006 §7). The unwrapped `ld.lld` ignores it; a wrapped one would otherwise add the dev shell's `-rpath`.
- **LLVM libcall builtins** (`compiler-rt`'s `libclang_rt.builtins.a`, for example for 128-bit division) are not linked. No feature can make LLVM emit a libcall yet; they are added together with the deferred libcall naming rule of [decision 0006 §3](0006-entry-point-and-linking.md#3-symbol-naming-and-linkage), when the first such feature is planned.
- Relinks are byte-identical, and the executable contains no path of the build machine.

### 5. Target model

- `backseat_base::Target` gains `Target::x86_64_unknown_linux_musl()` and the fact `Target::libc()` with the values `Libc::Musl` and `Libc::Glibc`. The two targets share pointer size, alignment and endianness, and the LLVM target machine has the same data layout for both. `Target::SUPPORTED_TRIPLES` lists musl first.
- Which target a build uses when none is given is not a fact of the target model but a setting of the driver: `backseat_driver::DEFAULT_TARGET`, used by `BuildOptions::default()` and the CLI. It is a constant, never derived from the host.
- `BuildOptions` gains `lld` (the LLD program) and `musl_dir`; `linker` stays the linker driver of the gnu target. Each build uses only the settings of its target's C library.

### 6. musl at run time

Executables of the default target run on musl. For today's programs (exit status, `putchar`) nothing changes. Limits that later runtime features must take into account (documented in [architecture §13](../architecture/architecture.md#13-standard-library-and-runtime-boundary)):

- **No dynamic loading:** a static executable cannot `dlopen` shared libraries. Programs that need a shared C library use the gnu target.
- **Thread stacks:** threads created through musl's `pthread_create` get 128 KiB of stack by default (glibc: usually 8 MiB, from `ulimit -s`). The main thread is not affected.
- **Extern C functions** resolve against musl's `libc.a`. Functions that exist only in glibc (GNU extensions, `_chk` variants) are undefined symbols (`E0033` at `build`). musl implements no NSS (name service switch) and supports only UTF-8 and the C locale.

### 7. Tests

- The build tests of the driver, the CLI tests and the fixture tests use the default target. The fixtures take the musl directory from `BACKSEAT_MUSL_DIR` (the only configuration they take from the environment, because it has no fixed location) and ignore `BACKSEAT_LINKER` and `BACKSEAT_LLD`.
- Smoke tests build `answer` and `hi` for `x86_64-unknown-linux-gnu`; the ELF test of decision 0006 (PIE, `libc.so.6`, no `RUNPATH`) runs on the gnu target, and a new one checks that a musl executable is a static PIE without interpreter, `NEEDED` libraries or `RUNPATH`, and that relinks are identical.
- One test runs `hi` of the default target in an empty root: `unshare --user --map-root-user --mount --root=<dir> /program`, where the directory holds only the executable. As a control, the gnu executable fails there because its interpreter is missing. Like the fixture runs (decision 0002 §3), this needs unprivileged user namespaces, which CI already enables.
- Error tests: a missing `BACKSEAT_MUSL_DIR` (unset and empty), a missing and an unexecutable LLD, an empty musl directory, and an unsupported `--target`.

### 8. Amendments

- **[Decision 0006](0006-entry-point-and-linking.md):** a dated amendment note in the status; §5 (the triple comes from the selected target), §6 and §7 (the rules apply to `x86_64-unknown-linux-gnu`, the musl link is here), the portability paragraph of §7 and the Consequences point here.
- **[Architecture](../architecture/architecture.md):** §11 (two targets, the default, the link modes) and §13 (the musl limits of [§6](#6-musl-at-run-time)).
- **[Development guide](../architecture/development.md):** §2 (crate responsibilities of `backseat-driver`), §4 (the musl library and the variables of the dev shell), §5 (`--target` and the variables of `build` and `dump`), §6.1 (`E0032`).
- The README and the VS Code extension's README name the requirements of `backseat build`.

## Alternatives

- **gnu as the default, musl opt-in** (Rust's choice). Rejected for now (owner 1): the default executable would not run outside the Nix store, which is the problem of #93, and Backseat programs need no shared library yet.
- **glibc with the standard interpreter path** (`--dynamic-linker=/lib64/ld-linux-x86-64.so.2`). Linked against the Nix glibc 2.44, the executable needs `GLIBC_2.34` (`__libc_start_main`), so it fails on Debian 11 and on Alpine (no glibc), and on NixOS without `nix-ld`. Lowering the required version needs an older glibc sysroot.
- **Static glibc.** 812 KB per executable, `glibc.static` in the flake, 10 embedded `/nix/store` paths (NSS and locale files that a static glibc still loads at run time), and glibc discourages static linking (NSS, `dlopen`, `iconv`).
- **zig as the linker** (`zig cc`, musl or glibc 2.17). It solves discovery and old glibc versions in one tool, but it is a second, 461 MiB toolchain next to LLVM, its musl executables are 1.1 MB (it links its own `compiler-rt` and unwinding support), and its versioning is outside our LLVM pin.
- **Freestanding executables without libc** (own `_start`, system calls). Every libc facility (I/O, allocation, threads) would become Backseat runtime code, against [architecture §13](../architecture/architecture.md#13-standard-library-and-runtime-boundary); decision 0006 rejected it for the same reason.
- **musl through `clang`** (`clang --target=x86_64-unknown-linux-musl`). Works with `-nostdlib` and the explicit objects, but the Nix wrapper warns and adds glibc directories, and it adds 70 ms per link for no discovery benefit.
- **A `--static` / `--dynamic` flag** independent of the triple. Rejected (owner 2): it doubles the configurations (static glibc, dynamic musl), and the triple already names the C library.
- **Discovering musl by path search** (e.g. `/usr/lib/musl`). Distributions place it differently (Debian `/usr/lib/x86_64-linux-musl`, Alpine `/usr/lib`), and Nix has no fixed path. An explicit variable is predictable; bundling (#361) removes it later.
- **Bundling musl and LLD now.** Removes both variables, but costs embedding (about one day) and in-process LLD (several days of C++ FFI); deferred to #361 (owner 3).

## Consequences

- `backseat build` produces static executables by default that run on any x86-64 Linux system; the dev shell provides everything they need, so CI and local builds need no change beyond the flake.
- Outside the dev shell, the default target needs `BACKSEAT_MUSL_DIR` and `ld.lld`; the error says so. The gnu target keeps the requirements of decision 0006.
- The LLVM IR dumps of the default target show `target triple = "x86_64-unknown-linux-musl"`; snapshot tests that dump LLVM IR through the CLI change in that line only.
- The VS Code command "Backseat: Build and Run" passes no target and therefore builds for musl; its terminal needs `ld.lld` and `BACKSEAT_MUSL_DIR`, which the dev shell provides.
- Programs that call C functions get musl's implementations. Features that need `dlopen`, large thread stacks or glibc-only functions must use the gnu target or revisit the default ([§1](#1-default-target)).
- Follow-ups: bundling musl and LLD ([#361](https://github.com/mgerhold/backseat/issues/361); *amended 2026-12-27 by [decision 0030](0030-distributable-compiler.md), #361, accepted 2026-12-27:* decided there, with a distributable static compiler); LLVM libcall builtins with the libcall naming rule (decision 0006 §3); more targets (other architectures, a dynamic musl target) when needed.
