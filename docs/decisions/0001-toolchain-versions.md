# 0001 — Toolchain versions (nixpkgs, Rust, LLVM, Inkwell)

## Status

*Accepted* (approved by the project owner, 2026-11-29). The owner explicitly accepted the beta `nixos-26.11` branch, `rust-version = "1.99"` and the `target-x86` Inkwell feature.

Updated 2026-12-22 ([#309](https://github.com/mgerhold/backseat/issues/309)): the Dependabot nixpkgs update [#305](https://github.com/mgerhold/backseat/pull/305) moved the pin from `113c616` to `d33083e` on the same branch. The [Decision](#decision) table lists the new revision and versions: LLVM, Clang and LLD 23.1.5 → 23.1.6 (also the LLVM of the pinned `rustc`), Node.js 26.13.1 → 26.15.1 and npm 11.20.0 → 11.21.3. Rust, rustfmt, Clippy and rust-analyzer are unchanged. The [Context](#context) section still records the facts as of 2026-11-29.

Updated 2027-01-01 ([#520](https://github.com/mgerhold/backseat/issues/520)): the Dependabot nixpkgs update [#516](https://github.com/mgerhold/backseat/pull/516) moved the pin from `d33083e` to `c0e0185` on the same branch. The [Decision](#decision) table lists the new revision. Every version in it is unchanged: Rust 1.99.1, cargo 1.99.0, rustfmt, Clippy, LLVM, Clang and LLD 23.1.6, Node.js 26.15.1, npm 11.21.3 and util-linux 2.42.4.

Amended 2026-12-27 (by [decision 0030](0030-distributable-compiler.md), [#361](https://github.com/mgerhold/backseat/issues/361), *accepted* 2026-12-27): the linking mode below stays dynamic for every development build. The release build of a distributable compiler, a separate flake output built with `pkgsStatic`, links LLVM 23.1.6 statically with Inkwell's `llvm23-1-force-static`, selected by a Cargo feature of `backseat-codegen-llvm` (illustratively `llvm-static`; `llvm-dynamic` is the default), with every library static or disabled ([decision 0030 §2](0030-distributable-compiler.md#2-a-fully-static-compiler)). The update procedure renames that feature too, and the release output builds static LLVM unless the project's binary cache has it ([decision 0030 §7](0030-distributable-compiler.md#7-the-build)).

## Context

[Development §3–§4](../architecture/development.md#3-technologies) and [architecture §11](../architecture/architecture.md#11-native-backend-and-target-model) (Decision 9) require a single pinned Nix flake that provides Rust, rustfmt, Clippy, rust-analyzer, LLVM, Clang and LLD, with the LLVM major version matching the Inkwell feature selection. No exact versions had been chosen. Constraints: `x86_64-linux` only, no system LLVM, all packages available as substitutes from `cache.nixos.org`, and a Rust version that satisfies the MSRV of Inkwell, `llvm-sys` and the planned Milestone 0 dependencies.

Relevant upstream facts as of 2026-11-29:

| Item | Fact |
| --- | --- |
| `inkwell` | latest 0.11.0; supports LLVM 12–23 via `llvmNN-M` features; edition 2024, requires Rust 1.85+ |
| `llvm-sys` | 231.0.3 for LLVM 23.1 (`rust-version` 1.65) |
| `clap` | 4.6.10, `rust-version` 1.85 |
| `insta` | 1.49.0, `rust-version` 1.66 |
| `ariadne` | 0.6.0, no declared `rust-version` (edition 2018) |
| LLVM upstream | 23.1.x is the current release series (only the latest series receives fixes) |
| nixpkgs `nixos-26.11` | Rust 1.99.1, `llvmPackages_18` … `llvmPackages_23` (23.1.5); branch is in beta (`26.11-beta` tag), final release imminent |
| nixpkgs `nixos-26.05` | Rust 1.95.0, LLVM up to 23.1.6; supported only until about one month after the 26.11 release |
| nixpkgs `nixos-unstable` | Rust 1.99.1, LLVM up to 23.1.5 |

## Decision

| Item | Choice |
| --- | --- |
| nixpkgs | branch `nixos-26.11`, pinned in `flake.lock` to revision `c0e0185d28c3e3e945c9a937dc59cc1f7ea5c684` (`lib.version` 26.11.20261228.c0e0185) |
| Rust toolchain | nixpkgs `rustc` 1.99.1 and `cargo` 1.99.0 from the pinned revision; no overlay, no `rust-toolchain.toml`, no rustup |
| rustfmt / Clippy / rust-analyzer | nixpkgs `rustfmt` 1.99.1 (reports `rustfmt 1.10.0`), `clippy` 1.99.1, `rust-analyzer` 2026-11-16 from the same revision. rust-analyzer is built with the same `rustc-wrapper-1.99.1` and its wrapper sets `RUST_SRC_PATH` to the same `rust-lib-src` |
| LLVM | `llvmPackages_23.llvm` 23.1.6 (the pinned `rustc` also uses LLVM 23.1.6) |
| Clang | `llvmPackages_23.clang` 23.1.6 |
| LLD | `llvmPackages_23.lld` 23.1.6 |
| Inkwell | `inkwell = { version = "0.11.0", default-features = false, features = ["llvm23-1", "target-x86"] }` (pulls in `llvm-sys` 231.0.3); the linking mode comes from the Cargo features of `backseat-codegen-llvm`: `llvm-dynamic` (the default) enables `inkwell/llvm23-1-force-dynamic`, `llvm-static` (the release build only) enables `inkwell/llvm23-1-force-static` (amended 2026-12-27 by [decision 0030 §2](0030-distributable-compiler.md#2-a-fully-static-compiler), #436) |
| Direct `llvm-sys` use | not needed for Milestones 0–1; if needed later, use the same `llvm-sys` 231.x that Inkwell selects |
| Linking mode | dynamic: `force-dynamic` against `libLLVM.so.23.1` from the Nix `llvm` package; no extra native libraries need to be listed (libffi, zlib, libxml2 come in as dependencies of the shared library through its RPATH) |
| Linking mode of the release build | static: `llvm-static` against `pkgsStatic.llvmPackages_23.llvm` 23.1.6 with only the X86 backend and without libxml2, libffi, zlib and zstd, in the flake output `backseat-dist` ([development §4.3](../architecture/development.md#43-the-release-archive)); every library is static, nothing is loaded at run time (added 2026-12-27 by [decision 0030 §2](0030-distributable-compiler.md#2-a-fully-static-compiler), #436) |
| Environment variables | `LLVM_SYS_231_PREFIX = "${llvmPackages_23.llvm.dev}"` (the output that contains `llvm-config`). Nothing else is required. The release build sets it to the `dev` output of the static LLVM. |
| Node.js and npm | `nodejs_26` 26.15.1 (the current LTS release line, "Lithium") with its bundled npm 11.21.3, from the same revision; added for the VS Code extension ([decision 0018 §8](0018-editor-integration.md#8-environment-and-ci)) |
| util-linux | `util-linux` 2.42.4 from the same revision; added for `unshare`, which runs fixture programs without network access ([decision 0002 §3](0002-test-fixture-conventions.md#3-expectation-kinds), [#110](https://github.com/mgerhold/backseat/issues/110)) |
| Rust edition | 2024 |
| `rust-version` (MSRV) | `"1.99"`, equal to the pinned compiler, which is the only version that is built and tested |

The decision was checked with a throwaway prototype (flake dev shell + a crate that builds `define i32 @main() { ret i32 42 }` with Inkwell and runs the LLVM verifier). All packages came from `cache.nixos.org`, and LLVM was not built locally. The commands and output are in the pull request that introduced this record.

### Update procedure

Bump nixpkgs, LLVM and Inkwell together, in one pull request:

1. Point the `nixpkgs` input at the new branch or revision and run `nix flake update nixpkgs`.
2. Check the versions in the new revision (`rustc`, `rust-analyzer`, `llvmPackages_NN`). Use the newest `llvmPackages_NN` that the current Inkwell release supports. Use the `nodejs_NN` of the newest Node.js LTS release line in the revision.
3. If the LLVM major changes, update `llvmPackages_NN` in the flake and in `nix/backseat-dist.nix`, rename `LLVM_SYS_<NNN>_PREFIX` in both, and change the Inkwell features in `crates/backseat-codegen-llvm/Cargo.toml`: `llvmNN-M` in the dependency, `llvmNN-M-force-dynamic` in the feature `llvm-dynamic` and `llvmNN-M-force-static` in the feature `llvm-static` (bump Inkwell if needed).
4. Set `rust-version` to the new pinned `rustc` version.
5. Run `nix build --dry-run .#devShells.x86_64-linux.default` and confirm that no LLVM, Clang or Rust derivation will be built locally.
6. Run the quality gates (`cargo fmt`, `cargo clippy`, `cargo test`, all `--locked`), commit `flake.lock` and `Cargo.lock`, and update this record or supersede it.
7. The pull request runs the workflow `dist.yml`, which builds the release output `backseat-dist`. After a nixpkgs or LLVM update the Cachix cache `backseat` does not have the new static LLVM and LLD yet, so the first run compiles them (about 50 minutes on a GitHub-hosted runner, measured for LLVM 23.1.6) and pushes them to the cache; later runs substitute them. `dist.yml` is not a required check, so the update does not wait for it, but check its result before the next release (added 2026-12-27 by [decision 0030 §7](0030-distributable-compiler.md#7-the-build), #436).

*Amended 2026-12-27 (by [decision 0030 §2](0030-distributable-compiler.md#2-a-fully-static-compiler), [decision 0030 §7](0030-distributable-compiler.md#7-the-build), #361, accepted 2026-12-27):* step 3 also changes the static Inkwell feature of the release build (`llvmNN-M-force-static`). Step 5 applies to the dev shell only: the release output `backseat-dist` uses `pkgsStatic` LLVM, which cache.nixos.org does not provide, so it is built once in CI and substituted from the project's binary cache afterwards.

## Alternatives

- **`nixos-26.05`** (Rust 1.95.0, LLVM 23.1.6): already released and stable, but its support ends about one month after 26.11 is released, so it would need a branch bump almost at once.
- **`nixos-unstable`**: has the same Rust and LLVM today, but it changes all the time, there are no stable-branch guarantees, and every bump pulls in more churn. Pinning a revision makes it reproducible, but updates would be noisier than on a release branch.
- **`rust-overlay` / `fenix` with `rust-toolchain.toml`**: these allow any Rust release and make it easy to match a rustup setup, but they add a second flake input. rust-analyzer would have to be matched by hand, and the nixpkgs toolchain already meets every MSRV. Revisit this if a newer Rust than nixpkgs provides becomes necessary.
- **LLVM 22 (`llvm22-1`) or LLVM 21 (nixpkgs default)**: both are supported by Inkwell and both are cached, but upstream no longer maintains them. LLVM 23 is the current series, and the pinned `rustc` also uses it.
- **Static linking (`force-static` / `prefer-static`, the `llvm-sys` default)**: the static archives exist in the Nix package and the prototype links. However, the binary then depends on `libffi`, `libz` and `libxml2` (`llvm-config --link-static --system-libs`: `-lrt -ldl -lm -lz -lxml2`) that are not on its RPATH: at runtime it failed with `libffi.so.8: cannot open shared object file`. Fixing that means listing these libraries in the shell, and it also makes binaries larger and links slower.
  *Amended 2026-12-27 (by [decision 0030 §2](0030-distributable-compiler.md#2-a-fully-static-compiler), #361, accepted 2026-12-27):* still rejected for the dev shell; adopted for the release build, where `pkgsStatic` makes every library static (or LLVM is built without libxml2 and libffi), so nothing is loaded at run time.
- **`prefer-dynamic`**: this would fall back to static linking without telling anyone. `force-dynamic` fails loudly instead if the expected shared library is missing.
- **Inkwell default features (`target-all`)**: these would initialize every LLVM target. Only x86-64 is supported for now ([architecture §11](../architecture/architecture.md#11-native-backend-and-target-model), Decision 10), so `target-x86` is enough. Add more targets when they are supported.
- **`rust-version = "1.85"`** (the minimum that the dependencies and edition 2024 need): this would claim compatibility with versions that CI never tests.

## Consequences

- One flake input (`nixpkgs`) supplies the entire toolchain. rust-analyzer, rustc and Clippy always come from the same build.
- The pin starts out on a beta release branch. Once 26.11 is released, move it to a revision on the released `nixos-26.11` channel (this record does not need to change unless the versions change).
- Every nixpkgs bump that changes `rustc` also bumps `rust-version`. Every LLVM major bump renames `LLVM_SYS_<NNN>_PREFIX` and changes the Inkwell feature.
- Binaries that use LLVM depend on `libLLVM.so` in the Nix store through their RPATH. This is fine for a development tool built inside the flake. A redistributable release build would need a separate decision. *Amended 2026-12-27 (by [decision 0030](0030-distributable-compiler.md), #361, accepted 2026-12-27):* decided there: a fully static musl `backseat` with static LLVM, built as a separate flake output.
- CI fetches about 705 MiB (3.6 GiB unpacked) of substitutes on a cold cache. A Nix store cache in CI would reduce that.
- Follow-up tasks apply these values: #13 (flake and direnv), #14 (Cargo workspace: edition, `rust-version`) and #20 (`backseat-codegen-llvm` with Inkwell).
