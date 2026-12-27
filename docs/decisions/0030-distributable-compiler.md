# 0030 — Distributable compiler

## Status

*Accepted* (approved by the project owner as a whole on 2026-12-27, [#361](https://github.com/mgerhold/backseat/issues/361); drafted 2026-12-27 for #361). This record decides how a `backseat` compiler is built, packaged and released so that it runs on any x86-64 Linux system and links executables for the default target without anything from the system. It builds on decisions [0001](0001-toolchain-versions.md) (toolchain versions), [0006](0006-entry-point-and-linking.md) (linking), [0018](0018-editor-integration.md) (the VS Code extension) and [0023](0023-portable-executables.md) (static musl as the default target), all accepted; their rules are binding unless this record amends them. The project owner answered the questions of this record before drafting, in the comment ["Owner answers (2026-12-27)"](https://github.com/mgerhold/backseat/issues/361#issuecomment-8121859221) on #361, after a research round. The column "Source" in the [overview](#overview) records where each rule comes from: "owner (Qn)" is answer Qn of that comment, for example "owner Q3, 2026-12-27"; "0023 §n" and the like are rules of earlier records, restated so that this record is complete; "owner review" marks one of the nine open points of the draft that the owner accepted as proposed on PR [#433](https://github.com/mgerhold/backseat/pull/433) and #361, recorded in [owner review, 2026-12-27](#owner-review-2026-12-27); "owner approval" marks a rule that no answer settled and that the owner accepted with the record as a whole (2026-12-27). Names of Cargo features, Rust types, workflow files and secrets are illustrative where marked so; the implementing tasks choose them.

This record amends [decision 0001](0001-toolchain-versions.md) (Decision, Update procedure, Alternatives, Consequences), [decision 0018](0018-editor-integration.md) (§7), [decision 0023](0023-portable-executables.md) (§3, Consequences), the [roadmap](../architecture/roadmap.md) (§1, a new §5.5, §9) and the [development guide](../architecture/development.md) (§3, §4, §6.1, §8.1, §8.2); see [§15](#15-amendments). Each amended document gets a dated note (2026-12-27, by this record, #361, *accepted* 2026-12-27) that names this record.

## Context

[Decision 0023](0023-portable-executables.md) made static musl executables the default: `backseat build` links them with `ld.lld` and the musl files in `BACKSEAT_MUSL_DIR`, both provided by the Nix dev shell. [Decision 0023 §3](0023-portable-executables.md#3-discovery-of-musl-and-lld) left bundling musl and LLD with the compiler to #361 and sketched it as musl files embedded in the compiler (about one day) and LLD in process (several days of C++ FFI). The VS Code extension is published ([decision 0018 §7](0018-editor-integration.md#7-binary-and-distribution), #277), but users must build `backseat` themselves (`nix develop --command cargo install --path crates/backseat-cli`); "bundled binaries come later with a compiler release (#361)".

**What exists** (verified for this record at `21c6ab1`):

- **The musl link** (`crates/backseat-driver/src/link.rs`, `link_command`): `ld.lld -static -pie --no-dynamic-linker -o <output> <musl>/rcrt1.o <musl>/crti.o <object> <musl>/libc.a <musl>/crtn.o`. Without a musl directory the build fails with `E0032` (the linker cannot be run, or a part of the toolchain that linking needs is not configured). The gnu target runs `clang --target=… -fuse-ld=lld -pie`.
- **Configuration** (`crates/backseat-driver/src/config.rs`): `DEFAULT_TARGET` is musl; `DEFAULT_LLD = "ld.lld"` with the override `BACKSEAT_LLD`; `BACKSEAT_MUSL_DIR`; `DEFAULT_LINKER_DRIVER = "clang"` with `BACKSEAT_LINKER`. `BuildOptions::from_environment` reads the variables; nothing looks up files relative to the compiler's own location.
- **The flake** (`flake.nix`) has a dev shell only, no `packages` output. It provides LLVM, Clang and LLD 23.1.6 and sets `BACKSEAT_MUSL_DIR = "${pkgs.musl}/lib"` (musl 1.2.6).
- **CI** runs every command inside `nix develop` on `ubuntu-latest`. The only release workflow is `release-vscode.yml`, on tags `vscode-v*`. The workspace version is `0.1.0`, the license MIT. There is no root `CHANGELOG.md`.

**The compiler itself is not distributable today.** `crates/backseat-codegen-llvm` links LLVM with Inkwell's `llvm23-1-force-dynamic` ([decision 0001](0001-toolchain-versions.md#decision)). `ldd target/debug/backseat` lists `libLLVM.so.23.1` (196 MiB, all LLVM targets), `libffi`, `libz`, `libxml2`, `libstdc++` and glibc, all from `/nix/store`. The program interpreter is `/nix/store/…-glibc-2.44-79/lib/ld-linux-x86-64.so.2`, so the binary runs only where these store paths exist. Even with the paths patched it would need a glibc that provides the symbol versions it was linked against: the debug build requires `GLIBC_2.39` (`readelf -V`), the Nix glibc is 2.44, and Debian 12 ships 2.36. Decision 0001 rejected static LLVM for the dev shell because the static binary still needed `libffi.so.8` at run time ([decision 0001, Alternatives](0001-toolchain-versions.md#alternatives)). Bundling musl and LLD is therefore only useful together with a compiler that is itself portable; the owner decided both together (owner Q1–Q2, 2026-12-27).

**Rust's precedent.** rustc ships musl's `crt*.o` and `libc.a` as "self-contained" files of its musl targets and picks `rcrt1.o` for static-PIE ([`crt_objects.rs`](https://doc.rust-lang.org/stable/nightly-rustc/src/rustc_target/spec/crt_objects.rs.html), [`linux_musl.rs`](https://doc.rust-lang.org/stable/nightly-rustc/src/rustc_target/spec/base/linux_musl.rs.html)), and it ships `rust-lld` as a separate executable inside its installation. This record follows that model.

## Decision

### Overview

| # | Question | Rule | Source |
| --- | --- | --- | --- |
| 1 | Platforms and format | x86-64 Linux only (WSL2 included); one `.tar.gz` named by the host triple, `backseat-<version>-x86_64-unknown-linux-musl.tar.gz` | owner (Q1) |
| 2 | A portable compiler | a fully static musl binary with static LLVM, built with `pkgsStatic` from the flake; CI builds static LLVM once into a binary cache | owner (Q2); owner review (the feature switch, the mimalloc rule); owner approval (the static LLVM contents) |
| 3 | The linker | a bundled static `ld.lld` executable inside the installation, as Rust's `rust-lld`; the command line is unchanged; LLD stays out of the compiler process | owner (Q3); owner review (its directory) |
| 4 | musl | the startup files and `libc.a` of the pinned `pkgs.musl` in `lib/backseat/x86_64-unknown-linux-musl/`, found relative to the `backseat` binary; no temporary files | owner (Q4) |
| 5 | Lookup order | the variable if set, then the bundled file, then `PATH`; the gnu target and `BACKSEAT_LINKER` unchanged; `E0032` (the linker cannot be run) gains "or reinstall backseat" | owner (Q5) |
| 6 | Licenses | a generated `THIRD-PARTY-NOTICES` (`cargo-about` plus musl, LLVM and the other linked C/C++ libraries); the docs state that built programs contain musl | owner (Q6); owner review (where the docs say it) |
| 7 | The build | a flake output `packages.x86_64-linux.backseat-dist` with `pkgsStatic.rustPlatform`, from the existing nixpkgs input; a binary cache (Cachix) | owner (Q7); owner review (cache details) |
| 8 | Releases | `release-compiler.yml` on tags `v<version>`; version and changelog checks; smoke test; archive plus `.sha256`; first version `0.1.0`, a preview | owner (Q8); owner review (the tag pattern, the release flags) |
| 9 | The extension, later | `backseat.server.path` stays; a later "Install compiler" command downloads, verifies and unpacks the archive | owner (Q9) |
| 10 | Tests | lookup unit tests with a fake installation; a smoke test in plain `debian:12`; the static-executable checks of decision 0023 | owner (Q10); owner review (where the archive is built) |
| 11 | Scheduling | a slice of its own, without a milestone number, after 3c.1 and in parallel with 3c.2 | owner (Q11) |
| 12 | This record first | decision 0030 before any implementation | owner (Q12) |
| 13 | Slice plan | three tasks; the first is the static build with a go/no-go result | owner approval (under the owner's rule on slicing); owner review (the go/no-go criteria and fallbacks) |
| 14 | Diagnostics | no new codes; `E0032` (the linker cannot be run) gains the reinstall hint | owner (Q5) |
| 15 | Amendments | decisions 0001, 0018, 0023; roadmap; development guide | owner (Q12) |

### 1. Platforms and format

(owner Q1, 2026-12-27)

- The first release supports one **host**, x86-64 Linux, which includes WSL2. This matches [architecture §11](../architecture/architecture.md#11-native-backend-and-target-model), Decision 10 ("Initially support native x86-64 Linux"). aarch64 Linux, macOS and Windows are not offered.
- The release is one **`.tar.gz`** archive, named by the version and the **host triple** of the compiler binary, like Rust's archives:

  ```text
  backseat-0.1.0-x86_64-unknown-linux-musl.tar.gz
  ```

  The host triple is `x86_64-unknown-linux-musl` because the compiler itself is a static musl binary ([§2](#2-a-fully-static-compiler)); it is not the default **target** of `backseat build`, which happens to be the same triple. Host and target stay distinct concepts (architecture §11).
- The archive holds one top-level directory with the same name as the archive without `.tar.gz` (layout in [§4](#4-musl-in-the-archive)). Installing is unpacking it anywhere:

  ```sh
  tar -xzf backseat-0.1.0-x86_64-unknown-linux-musl.tar.gz -C ~/.local/opt
  ln -s ~/.local/opt/backseat-0.1.0-x86_64-unknown-linux-musl/bin/backseat ~/.local/bin/backseat
  backseat build hi.bs && ./hi
  ```

### 2. A fully static compiler

(owner Q2, 2026-12-27)

- **`bin/backseat` is a fully static musl executable** with LLVM linked in statically: no program interpreter, no `NEEDED` library, no `RUNPATH`. It runs on any x86-64 Linux system, independent of the installed glibc.
- It is built from the flake with **`pkgsStatic`** of the pinned nixpkgs ([§7](#7-the-build)): `pkgsStatic.rustPlatform` for the Rust build and `pkgsStatic.llvmPackages_23.llvm` for LLVM 23.1.6, the same LLVM version as the dev shell ([decision 0001](0001-toolchain-versions.md#decision)). The dev shell stays as it is: dynamic LLVM, glibc host binaries.
- **Static LLVM is not in cache.nixos.org** (checked with `nix path-info` at nixpkgs `d33083e` for `pkgsStatic.llvmPackages_23.llvm`, `pkgsStatic.llvmPackages_23.lld` and `pkgsStatic.rustc`; `pkgsStatic.musl` is cached). CI therefore builds it once and stores it in a **binary cache** ([§7](#7-the-build)); later builds substitute it.
- **The Inkwell linking mode** (owner review, 2026-12-27): `backseat-codegen-llvm` keeps `llvm23-1-force-dynamic` for every development build, and the release build alone selects `llvm23-1-force-static`. Both features cannot be enabled together, so the crate gets two Cargo features, illustratively `llvm-dynamic` (default, mapping to Inkwell's `llvm23-1-force-dynamic`) and `llvm-static` (mapping to `llvm23-1-force-static`), which `backseat-cli` forwards. The flake output builds `backseat-cli` with `--no-default-features --features llvm-static`. This amends decision 0001's "Linking mode" for the release build only ([§15](#15-amendments)).
- **What static LLVM links** (owner approval, 2026-12-27): the static build disables what the compiler does not use, to shorten the LLVM build and shrink the binary, through overrides of the `pkgsStatic` derivation in the flake: `LLVM_TARGETS_TO_BUILD=X86` (decision 0001 uses only `target-x86`), and no libxml2 and no libffi (`LLVM_ENABLE_LIBXML2=OFF`, `LLVM_ENABLE_FFI=OFF`; neither is used by code generation). zlib, if kept, is the static `pkgsStatic.zlib`. Task 1 ([§13](#13-slice-plan)) records the final set, because it decides the license notices ([§6](#6-licenses)).
- **The allocator** (owner review, 2026-12-27): musl's `malloc` is known to be slow for allocation-heavy programs ([risks](#risks)). Task 1 benchmarks the static build against the dev build. If the static build is **more than 10 % slower** in wall time on the benchmark, it adds the `mimalloc` crate as the `#[global_allocator]` of `backseat-cli` in every build (one allocator for tests and releases), with its option to replace `malloc` for C and C++ code as well, so that LLVM's allocations are covered; otherwise musl's allocator stays and the numbers are recorded on #361. Benchmark: `backseat build` of `examples/*.bs` and the reference project of Milestone 3c, and `backseat check` over the fixture corpus, each the mean of at least 10 runs with `hyperfine`.

### 3. The linker

(owner Q3, 2026-12-27)

- The archive contains a **static `ld.lld` executable** (LLD 23.1.6, `pkgsStatic.llvmPackages_23.lld` with the same overrides as LLVM), like Rust's `rust-lld`. It is found by the lookup of [§5](#5-lookup-order).
- **The command line stays the same** as in [decision 0023 §4](0023-portable-executables.md#4-the-musl-link): `ld.lld -static -pie --no-dynamic-linker -o <output> <musl>/rcrt1.o <musl>/crti.o <object> <musl>/libc.a <musl>/crtn.o`. Only the program path and the musl directory change.
- **LLD stays out of the compiler process**, as [decision 0006](0006-entry-point-and-linking.md) decided: no C++ shim, no LLD static archives in `backseat-codegen-llvm`, and concurrent links stay safe because each link is its own process.
- **Its directory** (owner review, 2026-12-27): `lib/backseat/bin/ld.lld`, inside the installation but not in `bin/`. The owner's answer says "next to `backseat`, as Rust's `rust-lld`"; Rust keeps `rust-lld` in `lib/rustlib/<host>/bin/`, not in `bin/`, so that adding the installation's `bin/` to `PATH` does not shadow a system `ld.lld`. This record does the same.

### 4. musl in the archive

(owner Q4, 2026-12-27)

- The archive ships musl's **`rcrt1.o`, `crti.o`, `crtn.o` and `libc.a`** in `lib/backseat/x86_64-unknown-linux-musl/`, copied from the pinned `pkgs.musl` (musl 1.2.6), the same files the dev shell uses through `BACKSEAT_MUSL_DIR`. The directory is named by the **target** triple, so later targets (or `libclang_rt.builtins.a`, [risks](#risks)) get their own directories.
- The files are **found relative to the `backseat` binary**: the directory of `std::env::current_exe()`, then `../lib/backseat/<target triple>/`. On Linux `current_exe()` reads `/proc/self/exe`, which resolves symbolic links, so a link in `~/.local/bin` to the installed binary works ([§1](#1-platforms-and-format)). A copy of `bin/backseat` alone outside its installation finds no bundled files and falls back as in [§5](#5-lookup-order).
- **No embedding and no temporary files**: the files are not compiled into `backseat` with `include_bytes!`, so `cargo build` needs no musl at build time and a link writes nothing but its output. This replaces the sketch of [decision 0023 §3](0023-portable-executables.md#3-discovery-of-musl-and-lld) ([§15](#15-amendments)).

The layout of the archive (the release of [§8](#8-releases); `ld.lld` in its directory, [§3](#3-the-linker)):

```text
backseat-0.1.0-x86_64-unknown-linux-musl/
├── bin/
│   └── backseat                       static musl executable (§2)
├── lib/
│   └── backseat/
│       ├── bin/
│       │   └── ld.lld                 static LLD 23.1.6 (§3)
│       └── x86_64-unknown-linux-musl/
│           ├── crti.o                 musl 1.2.6 (§4)
│           ├── crtn.o
│           ├── libc.a
│           └── rcrt1.o
└── share/
    └── doc/
        └── backseat/
            ├── LICENSE                Backseat's MIT license
            └── THIRD-PARTY-NOTICES    generated (§6)
```

The path `bin/backseat` below the top-level directory is stable across versions; the extension's later install command relies on it ([§9](#9-the-extension-later)).

### 5. Lookup order

(owner Q5, 2026-12-27)

For the musl target, each part is looked up in this order; the first that applies wins:

| Part | 1. Variable (set and not empty) | 2. Bundled file (exists) | 3. Fallback |
| --- | --- | --- | --- |
| LLD | `BACKSEAT_LLD` | `<exe dir>/../lib/backseat/bin/ld.lld`, a file | `ld.lld` on `PATH` |
| musl directory | `BACKSEAT_MUSL_DIR` | `<exe dir>/../lib/backseat/x86_64-unknown-linux-musl/`, a directory | none: `E0032` (a part of the toolchain that linking needs is not configured) |

- **The variable comes first**, so the dev shell keeps working unchanged: it keeps `BACKSEAT_MUSL_DIR`, and its `ld.lld` stays on `PATH`. The fixture tests keep taking the musl directory from `BACKSEAT_MUSL_DIR` and ignore an installation (decision 0023 §7). As before, an empty variable counts as unset.
- **The bundled file is used only if it exists**: a file for LLD, a directory for musl. The directory's contents are not checked (decision 0023 §3): an incomplete installation fails at the link with `E0033` (linking failed), whose message names the missing file. If `current_exe()` fails, step 2 is skipped.
- **musl has no `PATH` step**: there is no search path for C runtime files (decision 0023 rejected path guessing), so a missing musl directory is `E0032` (a part of the toolchain that linking needs is not configured) as today.
- **The driver still reads no environment itself** (decision 0023 §3): `BuildOptions::from_environment` reads the variables and also receives the **installation directory**, which the CLI determines from `current_exe()` at its edge. Tests pass explicit values, including a fake installation directory ([§10](#10-tests)). Spelling illustrative: `BuildOptions::from_environment(installation: Option<&Installation>)` with `Installation::from_current_exe()`.
- **The gnu target is unchanged**: `clang` (overridden by `BACKSEAT_LINKER`) links it against the system's glibc; nothing is bundled for it, so it still needs Clang, LLD and a glibc toolchain on the system (decision 0006 §6–§7).
- **The reinstall hint**: the `E0032` (the linker cannot be run) messages of the musl target end with "or reinstall backseat" ([§14](#14-diagnostics)).

Examples, with the installation in `/opt/backseat`:

```text
$ BACKSEAT_LLD=/usr/bin/ld.lld /opt/backseat/bin/backseat build hi.bs   # step 1: /usr/bin/ld.lld
$ /opt/backseat/bin/backseat build hi.bs                                # step 2: /opt/backseat/lib/backseat/bin/ld.lld
$ cp /opt/backseat/bin/backseat /tmp/ && /tmp/backseat build hi.bs      # step 3: ld.lld on PATH; musl only with the variable
error[E0032]: the target `x86_64-unknown-linux-musl` needs the musl C library; set BACKSEAT_MUSL_DIR to the directory with its `rcrt1.o`, `crti.o`, `crtn.o` and `libc.a`, or reinstall backseat
```

### 6. Licenses

(owner Q6, 2026-12-27)

- The archive contains Backseat's `LICENSE` (MIT) and a generated **`THIRD-PARTY-NOTICES`** in `share/doc/backseat/` ([§4](#4-musl-in-the-archive)).
- **Rust crates:** the notices of every crate linked into `backseat` are generated with **`cargo-about`** (0.9.0 in the pinned nixpkgs) from a committed configuration (`about.toml` with the list of accepted licenses, and a template). It runs inside the flake build ([§7](#7-the-build)), offline, from the vendored crate sources; a crate with a license that is not on the list fails the build, so a new dependency with an unexpected license is noticed in CI.
- **C and C++ code:** the build appends the license texts from the Nix sources of everything else that is linked in: musl's `COPYRIGHT` (MIT) for `libc.a` and the musl code inside `backseat` and `ld.lld`; LLVM's `LICENSE.TXT` (Apache-2.0 WITH LLVM-exception, with the legacy NCSA text) for LLVM and LLD; the C++ runtime of the static build (`pkgsStatic` uses GCC's `libstdc++` and `libgcc`, GPL-3.0 with the GCC Runtime Library Exception); and zlib if it stays linked ([§2](#2-a-fully-static-compiler)). Task 1 records the final list.
- **The LLVM exception** waives the attribution conditions only for LLVM code embedded in compiled output ([SPDX LLVM-exception](https://spdx.org/licenses/LLVM-exception.html)); it does not cover shipping LLVM itself, so the notice is required for `backseat` and `ld.lld`.
- **Programs built with Backseat**: the docs state that executables of the default target statically contain musl, under the MIT license, whose notice is kept in copies; users who distribute their programs should include musl's copyright notice. They say so in the root `README.md`, where it describes `backseat build`, and in the release notes of each release (owner review, 2026-12-27).

### 7. The build

(owner Q7, 2026-12-27)

- The flake gains a package output **`packages.x86_64-linux.backseat-dist`**, built from the existing `nixpkgs` input; no new flake input. It builds `backseat` with `pkgsStatic.rustPlatform.buildRustPackage` (`cargoLock` from `Cargo.lock`), the static `ld.lld`, the notices, and the archive:

  ```sh
  nix build --no-update-lock-file .#backseat-dist
  ls result/
  # backseat-0.1.0-x86_64-unknown-linux-musl.tar.gz
  ```

  The version comes from `[workspace.package]` in `Cargo.toml`. The archive is reproducible: `tar --sort=name --mtime=@$SOURCE_DATE_EPOCH --owner=0 --group=0 --numeric-owner`, `gzip -n`, binaries stripped.
- The `devShells` output is unchanged. `nix flake check`, which CI runs on every pull request, evaluates the new output but does not build it, so the Rust checks do not start an LLVM build; task 1 confirms this.
- **The binary cache** (owner review, 2026-12-27): a public Cachix cache named `backseat`. The workflows that build `backseat-dist` ([§8](#8-releases), [§10](#10-tests)) read from it and push to it with the repository secret `CACHIX_AUTH_TOKEN`, which the owner creates. Its public read key goes into the workflows, so anyone can substitute the static LLVM; contributors do not need it for the dev shell.

### 8. Releases

(owner Q8, 2026-12-27)

- A workflow **`.github/workflows/release-compiler.yml`** runs when a tag `v<version>` is pushed. Steps:
  1. Check that the tag is `v` followed by the `version` of `[workspace.package]` in `Cargo.toml`, and that the new root **`CHANGELOG.md`** has a heading `## <version>` (optionally followed by more text, such as `## 0.1.0 — preview`, as in `editors/vscode/CHANGELOG.md`).
  2. `nix build --no-update-lock-file .#backseat-dist`, with the binary cache of [§7](#7-the-build).
  3. The checks and the smoke test of [§10](#10-tests).
  4. Write `backseat-<version>-x86_64-unknown-linux-musl.tar.gz.sha256` in `sha256sum` format.
  5. Create the GitHub release of the tag with the archive and the `.sha256` as assets and the changelog section as its text.
- **The release's flags** (owner review, 2026-12-27): the compiler's GitHub release is marked as the repository's latest release and not as a pre-release, so that a later install command can find it ([§9](#9-the-extension-later)); "preview" is said in its text and by the version `0.x`.
- **The tag pattern** (owner review, 2026-12-27): GitHub matches tag filters from the start, so `v*` would also match `vscode-v0.1.0`, the extension's tags. The workflow therefore filters `v[0-9]+.[0-9]+.[0-9]+*` (a digit after the `v`), which `vscode-v…` never matches, and step 1 rejects any tag that does not equal `v<workspace version>`. The owner's intent, separate triggers for the two release kinds, is kept.
- **Permissions and concurrency** as in `release-vscode.yml`: the default token permission is `contents: read`, the release step gets `contents: write`, the Cachix secret is passed only to the build step, actions are pinned to full SHAs, and two pushes of the same tag never release concurrently.
- **The first version is `0.1.0`**, a preview; the changelog entry and the release text say so. The compiler's version is independent of the extension's (decision 0018, amended 2026-12-27).
- The release steps are documented in a new development guide **§8.6**, written by task 3 ([§13](#13-slice-plan)). Example:

  ```sh
  git tag v0.1.0 <merge commit on main>
  git push origin v0.1.0
  ```

### 9. The extension, later

(owner Q9, 2026-12-27)

- The setting `backseat.server.path` stays the way to name the compiler ([decision 0018 §7](0018-editor-integration.md#7-binary-and-distribution)); the `.vsix` stays platform-neutral and does not contain the compiler.
- A **later task**, not part of this slice, adds an "Install compiler" command: it downloads the release archive for the host, checks it against its `.sha256`, unpacks it into the extension's global storage (`context.globalStorageUri`) and uses `<storage>/backseat-<version>-x86_64-unknown-linux-musl/bin/backseat`. That task decides which release it picks and how the setting and the installed copy interact.
- What this record fixes for it now: the archive name, the single top-level directory, the stable path `bin/backseat` ([§4](#4-musl-in-the-archive)), and the `.sha256` file next to each archive ([§8](#8-releases)).

### 10. Tests

(owner Q10, 2026-12-27)

- **Unit tests of the lookup order** in `backseat-driver`, with a fake installation in a temporary directory (`bin/`, `lib/backseat/bin/ld.lld` as a plain file, `lib/backseat/x86_64-unknown-linux-musl/`). They cover, for LLD and for the musl directory: the variable wins over the bundled file; an empty variable counts as unset; the bundled file wins over `PATH`; without a bundled file the fallback applies; a missing musl directory is `E0032` (the linker cannot be run) with the reinstall hint; no installation (as when `current_exe()` fails) skips step 2. The tests pass every value explicitly and never read the process environment.
- **A smoke test** of the archive in a plain `debian:12` container, without Nix, LLVM, Clang, LLD or musl, with no network:

  ```sh
  archive=backseat-0.1.0-x86_64-unknown-linux-musl.tar.gz
  docker run --rm --network none \
    -v "$PWD/result/$archive:/archive.tar.gz:ro" \
    -v "$PWD/examples:/examples:ro" \
    debian:12 sh -euc '
      ! command -v ld.lld
      mkdir /opt/backseat
      tar -xzf /archive.tar.gz -C /opt/backseat --strip-components=1
      cd /tmp
      /opt/backseat/bin/backseat --version
      /opt/backseat/bin/backseat build /examples/hi.bs -o hi
      test "$(./hi)" = Hi
      /opt/backseat/bin/backseat build /examples/answer.bs -o answer
      status=0; ./answer || status=$?; test "$status" -eq 42'
  ```

  It also checks that `--version` prints the workspace version. The image is pinned by digest, as actions are pinned by SHA.
- **The static-executable checks of [decision 0023 §7](0023-portable-executables.md#7-tests)**, with `llvm-readelf` of the dev shell, outside the container: `bin/backseat`, `lib/backseat/bin/ld.lld` and the built `hi` have no program interpreter, no `NEEDED` library and no `RUNPATH`; `hi` is a static PIE.
- **Where they run** (owner review, 2026-12-27): the unit tests run with `cargo test` in the CI jobs Rust checks and Coverage. The build, the checks and the smoke test run in the release workflow and in a workflow `dist.yml` (illustrative name) on pushes to `main`, on manual dispatch, and on pull requests that change `flake.nix`, `flake.lock`, `Cargo.lock`, `crates/backseat-driver/` or the two workflows. `dist.yml` is **not** a required check of the ruleset on `main`: a pull request that bumps nixpkgs invalidates the cache and rebuilds LLVM for hours, which must not block unrelated merges. The fixture tests stay on the variables (decision 0023 §7) and do not run against the archive.

### 11. Scheduling

(owner Q11, 2026-12-27)

- The work is **a slice of its own, without a milestone number**, like the slice of [decision 0029](0029-parameter-dependent-paths.md#16-slice-plan); it gets a GitHub milestone when its tasks are created. It follows Milestone 3c.1 and **may run in parallel with 3c.2**: it touches only the driver's lookup, the flake, CI and the documentation, none of which 3c.2 changes. It adds no criterion to Milestone 3c.
- It is placed in the roadmap as §5.5 ([§15](#15-amendments)). Roadmap §9 keeps distribution out of the numbered milestones; this slice is the first, narrow step of distribution and does not change that.

### 12. This record first

(owner Q12, 2026-12-27)

This record is accepted before any task of the slice starts. It amends [decision 0023 §3](0023-portable-executables.md#3-discovery-of-musl-and-lld) (shipped files and a bundled `ld.lld` instead of embedded musl and LLD in process), [decision 0001](0001-toolchain-versions.md) (static LLVM for the release build) and [decision 0018 §7](0018-editor-integration.md#7-binary-and-distribution) (distribution of the compiler); see [§15](#15-amendments).

### 13. Slice plan

(owner approval, 2026-12-27, following the owner's standing rule: split tasks only along real dependencies, never only for size when the split would create an interim state that a later task removes)

Whether static LLVM 23 builds with `pkgsStatic` at the pinned revision, and links into a working `backseat`, is not known ([risks](#risks)). Every other part depends on it, so the first task answers that question and nothing else is built on an assumption. Each task adds its tests and documentation, and every bug fix a regression test.

1. **Static build (go/no-go).** The flake output `packages.x86_64-linux.backseat-dist` of [§7](#7-the-build): the overrides of [§2](#2-a-fully-static-compiler), the Inkwell feature switch, the static `ld.lld`, the archive layout of [§4](#4-musl-in-the-archive) with the musl files, `LICENSE` and the generated `THIRD-PARTY-NOTICES` ([§6](#6-licenses)); the Cachix cache and a workflow that builds the output and pushes to the cache (the first part of `dist.yml`); the benchmark and, if its rule says so, `mimalloc` ([§2](#2-a-fully-static-compiler)); the static checks of [§10](#10-tests); the amendments to decision 0001's table and update procedure, and development §3 and §4. The go/no-go criteria and the fallbacks below are confirmed (owner review, 2026-12-27). Result: **go** or **no-go**, posted on #361 with the build time on a GitHub-hosted runner, the sizes of `backseat`, `ld.lld` and the archive, the benchmark numbers and the linked C/C++ libraries.
   - **Go** if `nix build .#backseat-dist` succeeds from the committed `flake.lock` with overrides of nixpkgs derivations only (no patches to LLVM's sources), the binaries pass the static checks, the archive's `backseat` builds and runs `hi.bs` in `debian:12` with `BACKSEAT_LLD` and `BACKSEAT_MUSL_DIR` pointing into the unpacked archive (the lookup comes in task 2), and the cold build fits one GitHub-hosted job (6 hours) or can be split so that the cache fills.
   - **No-go** otherwise: the task stops with its findings, merges nothing that only serves the static build, and the slice pauses. The fallbacks need a new owner decision and an amendment of this record: (a) a glibc host binary with static LLVM, built against an old glibc in a container outside the flake ([Alternatives](#alternatives), Q2 (b)); (b) a smaller static build that keeps LLVM dynamic in the archive with an `$ORIGIN` run path, which needs an old glibc as well. Task 2 stays valid in every fallback, because the archive layout and the lookup do not depend on how the binary is linked.
2. **Lookup and hint** (independent of task 1; may start at once): the lookup order of [§5](#5-lookup-order) with the installation directory, the `E0032` (the linker cannot be run) hint ([§14](#14-diagnostics)), the unit tests of [§10](#10-tests), the amendment of development §6.1, and the README's text on the bundled files and on musl in built programs ([§6](#6-licenses)). It is useful on its own (a hand-made installation works) and leaves nothing for a later task to remove.
3. **Release** (after go and task 2): `release-compiler.yml` ([§8](#8-releases)), the smoke test in `dist.yml` and the release workflow ([§10](#10-tests)), the root `CHANGELOG.md` with `## 0.1.0 — preview`, development §8.1, §8.2 and the new §8.6, the README's installation section, and the release of `v0.1.0` by the owner.

Tasks 2 and 3 are not merged: task 2 has no dependency on the static build and can run while task 1's LLVM build is being worked out, and neither task leaves an interim state for another to remove. Task 1 and 3 are not merged because task 1 may end with no-go, and then a release workflow would be code for a build that does not exist.

**The slice's acceptance criterion:** a release archive built by CI from a `v<version>` tag, unpacked on a plain `debian:12` system without Nix, LLVM or musl, builds `examples/hi.bs` into an executable that prints `Hi`, and the archive carries the license notices of everything it contains.

### 14. Diagnostics

(owner Q5, 2026-12-27) **No new codes.** Message texts are initial wordings.

| Code | Meaning | Change | Message (musl target) |
| --- | --- | --- | --- |
| `E0032` | the linker cannot be run, or a part of the toolchain that linking needs is not configured | the messages of the musl target end with the reinstall hint; the gnu target's messages (`clang`, `BACKSEAT_LINKER`) are unchanged | ``linker `ld.lld` not found; install LLD or set BACKSEAT_LLD, or reinstall backseat``; ``the target `x86_64-unknown-linux-musl` needs the musl C library; set BACKSEAT_MUSL_DIR to the directory with its `rcrt1.o`, `crti.o`, `crtn.o` and `libc.a`, or reinstall backseat``; for a bundled `ld.lld` that cannot be started: ``cannot run the linker `/opt/backseat/lib/backseat/bin/ld.lld`: <cause>; reinstall backseat`` |
| `E0033` | linking failed | none; it also covers an incomplete installation, with LLD's message naming the missing file | as today |

The hint is part of the message, as the owner put it, and not a separate help line; it is shown whether or not the compiler came from an archive, since the driver cannot tell a missing installation from a broken one. Development §6.1 lists the extended description of `E0032` (the linker cannot be run) ([§15](#15-amendments)).

### 15. Amendments

Each amended document gets a dated note (2026-12-27, by this record, #361, *accepted* 2026-12-27) that names this record and links its section. The texts below are the substance of the notes.

- **[Decision 0001](0001-toolchain-versions.md):** the "Linking mode" stays dynamic for every development build; the release build of [§2](#2-a-fully-static-compiler) links LLVM statically with `pkgsStatic` and Inkwell's `llvm23-1-force-static`. The "Static linking" alternative, rejected for the dev shell, is adopted for releases, where all libraries are static. The update procedure also renames the static Inkwell feature and accepts that the release output builds static LLVM unless the binary cache has it. The Consequence "a redistributable release build would need a separate decision" is decided by this record.
- **[Decision 0018](0018-editor-integration.md)** §7: the compiler is released as an archive for x86-64 Linux; the extension still does not bundle it; `backseat.server.path` stays, and a later "Install compiler" command downloads the archive ([§9](#9-the-extension-later)).
- **[Decision 0023](0023-portable-executables.md)** §3: bundling is decided: the musl files ship in the archive and `ld.lld` is a bundled executable, both found relative to the `backseat` binary; nothing is embedded and LLD stays out of process. The lookup order is variable, bundled file, `PATH`, and the `E0032` (the linker cannot be run) messages of the musl target gain the reinstall hint ([§5](#5-lookup-order)). Consequences: the follow-up "bundling musl and LLD" is decided here.
- **[Roadmap](../architecture/roadmap.md)** §1: a row "after 3c.1" for this slice; a new **§5.5** with its goal, deliverables, the three tasks and the acceptance criterion of [§13](#13-slice-plan); §9: a note that this slice is the first, narrow distribution step.
- **[Development guide](../architecture/development.md)** §3: the release build's technologies (`pkgsStatic`, Cachix, `cargo-about`); §4: the package output beside the unchanged dev shell; §6.1: the `E0032` (the linker cannot be run) description ([§14](#14-diagnostics)); §8.1 and §8.2: the planned workflows and the compiler's release policy, with the release steps in a new §8.6 written by task 3.

Decision 0006 is not amended: its rejection of LLD as a library stands, and its remark that LLD in process "is worth reconsidering for a self-contained distributable compiler" is answered by [§3](#3-the-linker).

## Risks

- **Static LLVM is not in cache.nixos.org.** `nix path-info` at nixpkgs `d33083e` finds no substitute for `pkgsStatic.llvmPackages_23.llvm`, `pkgsStatic.llvmPackages_23.lld` or `pkgsStatic.rustc` (research on #361, 2026-12-27). The first CI build compiles LLVM, LLD and possibly the Rust standard library for the musl host. On a 4-vCPU `ubuntu-latest` runner this may take several hours, near the 6-hour job limit of GitHub-hosted runners. `LLVM_TARGETS_TO_BUILD=X86` ([§2](#2-a-fully-static-compiler)) shortens it; the binary cache ([§7](#7-the-build)) pays it once per nixpkgs or LLVM bump, and every Dependabot nixpkgs update ([development §8.3](../architecture/development.md#83-dependency-updates)) pays it again.
- **Static LLVM linking failed before.** [Decision 0001](0001-toolchain-versions.md#alternatives) found that `force-static` linked, but the binary needed `libffi.so.8` at run time, because `llvm-config --link-static --system-libs` names `-lz -lxml2` and LLVM depends on libffi as shared libraries. With `pkgsStatic` every library must be static or disabled ([§2](#2-a-fully-static-compiler)), and whether `llvm-sys` finds the static `llvm-config` of `pkgsStatic` cleanly is unverified. This is what task 1's go/no-go decides.
- **musl's `malloc` is slow** for allocation-heavy programs, which a compiler with LLVM is: [Tweag, "Rust static linking with mimalloc" (2023)](https://tweag.io/blog/2023-08-10-rust-static-link-with-mimalloc) and the [Rust forum thread "Why is linux-musl much slower than linux-gnu?"](https://users.rust-lang.org/t/why-is-linux-musl-much-slower-than-linux-gnu/136263). No source measures LLVM itself, hence the benchmark and the `mimalloc` rule of [§2](#2-a-fully-static-compiler).
- **The size of the archive.** Both `backseat` and `ld.lld` contain parts of LLVM, so the code is partly duplicated. The dynamic `libLLVM.so.23.1` of the dev shell is 196 MiB with all targets; a static build with only the X86 target, unused sections removed and stripped is much smaller, but the size is unmeasured. Task 1 reports it; no limit is set. LLD in process would avoid the duplication ([Alternatives](#alternatives)).
- **compiler-rt builtins come later.** [Decision 0023 §4](0023-portable-executables.md#4-the-musl-link) defers `libclang_rt.builtins.a`. Once code generation emits libcalls (for example `__udivti3` for 128-bit division), the archive must also contain it, built from the same LLVM, in the target directory of [§4](#4-musl-in-the-archive); Rust's self-contained set also contains `libunwind.a` ([rust-lang/rust#96884](https://github.com/rust-lang/rust/pull/96884)). The layout leaves room for both.
- **License scope.** The notices of [§6](#6-licenses) follow the licenses' texts; a legal review is the owner's call.

## Alternatives

The owner chose among options on #361; the alternatives below are the ones not chosen.

- **Platforms** (Q1): aarch64 Linux needs an aarch64 target model first; macOS or Windows as cross-compilers to Linux need fully self-contained linking and a CI matrix; Nix only (`nix run github:mgerhold/backseat`) requires Nix from every user.
- **Portability** (Q2): (b) a glibc host binary with static LLVM, built against an old glibc (for example 2.28) in a manylinux-style container: a fast allocator, but a second toolchain outside the pinned flake; (c) the dynamic `libLLVM.so` in the archive with an `$ORIGIN` run path and a patched interpreter: about 200 MiB, and the Nix glibc's symbol versions still exclude Debian 12. Both remain the fallbacks of a no-go ([§13](#13-slice-plan)).
- **The linker** (Q3): LLD in process (`lld::lldMain` through a C++ shim in `backseat-codegen-llvm`): one file and no duplicated LLVM, but several days of FFI, a C++ toolchain in the Cargo build, no concurrent links, and it contradicts the reasons of decision 0006. Keeping the system `ld.lld` and bundling musl only leaves users to install LLD.
- **musl** (Q4): embedding with `include_bytes!` and writing the files to a temporary directory per link (#361's original sketch): needs musl at build time and only pays off with LLD in process; downloading a sysroot on first use: needs a network, checksums and a cache directory.
- **Lookup order** (Q5): the bundled file first and the variables as explicit overrides only, which would make the dev shell's settings lose to a stale installation; removing `BACKSEAT_MUSL_DIR` and `BACKSEAT_LLD`, which breaks the dev workflow and the fixture tests.
- **Licenses** (Q6): a hand-maintained notices file drifts; a `backseat --licenses` output is possible later but not needed.
- **The build** (Q7): `crane` or `naersk` as a new flake input (incremental caching, but a new dependency); a CI script with `cargo build --target x86_64-unknown-linux-musl` (less hermetic, and the nixpkgs `rustc` has no musl standard library).
- **Releases** (Q8): tags `backseat-v<version>`, asymmetric with Cargo's conventions; releases by manual dispatch.
- **The extension** (Q9): platform-specific `.vsix` files with the compiler inside, which couple the two versions and need a target matrix; documentation only.
- **Tests** (Q10): running the whole fixture suite against the archive (slower, and the fixtures' configuration is explicit by design); unit tests only.
- **Scheduling** (Q11): before 3c.2, since the published extension needs a compiler; after Milestone 4.
- **The record** (Q12): amending decision 0023 only.

## Consequences

- **Documents changed with this record:** this record, the book's summary and the dated notes of [§15](#15-amendments).
- **The slice of [§13](#13-slice-plan)**: three tasks, created when this record is accepted; task 2 may start at once, task 3 after task 1's go.
- **For users:** after the first release, `backseat` runs on any x86-64 Linux system after unpacking one archive, and `backseat build` needs nothing from the system for the default target. The gnu target still needs the system's Clang, LLD and glibc.
- **For contributors:** nothing changes in the dev shell. Development builds keep dynamic LLVM; the release build is a separate flake output that CI builds outside the required checks.
- **Costs:** a binary cache and its secret; an LLVM build after every nixpkgs or LLVM bump; two Inkwell linking configurations of `backseat-codegen-llvm`; a notices configuration to maintain when dependencies change; possibly `mimalloc`.
- **Behavior that changes for existing users:** none for the dev shell; outside it, the `E0032` (the linker cannot be run) messages of the musl target end with "or reinstall backseat".
- **Left to later records or tasks:** the extension's "Install compiler" command ([§9](#9-the-extension-later)); compiler-rt builtins and `libunwind` in the archive; more hosts (aarch64 Linux, macOS, Windows); signing of release archives beyond the SHA-256 file.

## Owner review, 2026-12-27

The owner answered the nine open points of the draft on PR [#433](https://github.com/mgerhold/backseat/pull/433) and [#361](https://github.com/mgerhold/backseat/issues/361) (owner review, 2026-12-27) and accepted each as proposed:

1. **The directory of `ld.lld`** ([§3](#3-the-linker)): `lib/backseat/bin/ld.lld`, as Rust keeps `rust-lld` out of `bin/` (owner review, 2026-12-27).
2. **The Inkwell feature switch** ([§2](#2-a-fully-static-compiler)): two Cargo features in `backseat-codegen-llvm`, forwarded by `backseat-cli`: `llvm-dynamic` by default, `llvm-static` for the release build (spellings illustrative). This amends decision 0001's linking mode for releases (owner review, 2026-12-27).
3. **The allocator rule** ([§2](#2-a-fully-static-compiler)): `mimalloc` (also replacing `malloc` for LLVM's C++ code) is added to every build if the static build is more than 10 % slower on the benchmark; otherwise musl's allocator stays (owner review, 2026-12-27).
4. **The binary cache** ([§7](#7-the-build)): a public Cachix cache named `backseat`, written with the secret `CACHIX_AUTH_TOKEN`, which the owner creates (owner review, 2026-12-27).
5. **Where the archive is built outside releases** ([§10](#10-tests)): `dist.yml` on pushes to `main`, on manual dispatch and on pull requests that touch the flake, `Cargo.lock`, the driver or the workflows; not a required check (owner review, 2026-12-27).
6. **The release's flags** ([§8](#8-releases)): marked as the repository's latest release, not as a pre-release; "preview" is said in the text and by the version `0.x` (owner review, 2026-12-27).
7. **The tag pattern** ([§8](#8-releases)): `v[0-9]+.[0-9]+.[0-9]+*` instead of `v*`, because `v*` also matches the extension's tags `vscode-v…` (owner review, 2026-12-27).
8. **Where the docs mention musl in built programs** ([§6](#6-licenses)): the root `README.md` and each compiler release's notes (owner review, 2026-12-27).
9. **The go/no-go criteria and the fallbacks** of task 1 ([§13](#13-slice-plan)): no patches to LLVM's sources, static binaries, `hi.bs` runs in `debian:12`, the cold build fits a 6-hour job; a no-go pauses the slice until the owner decides on a fallback (owner review, 2026-12-27).

The owner then approved the record as a whole on 2026-12-27, including the two rules that no answer settled: the contents of the static LLVM build ([§2](#2-a-fully-static-compiler): only the X86 backend, no libxml2 and no libffi) and the three-task split of the slice ([§13](#13-slice-plan)).
