# 0004 — Test coverage measurement and gating

## Status

*Accepted* (approved by the project owner, 2026-11-29): `cargo-llvm-cov`, a 90 % total line coverage floor, no external service. Branch coverage via a nightly toolchain was considered and deferred (see Alternatives).

## Context

CI ([development §8.1](../architecture/development.md#81-ci-workflow)) runs fmt, Clippy, build and test inside the pinned Nix environment, but it does not measure which compiler code the tests execute. Issue #41 asks for coverage on every pull request and on `main`, measured in the same environment, with a reproducible local command, a visible report and a recorded gating policy.

Forces and constraints:

- The toolchain is pinned by [decision 0001](0001-toolchain-versions.md): nixpkgs `rustc` 1.99.1 (stable) built against LLVM 23.1.5, and `llvmPackages_23` 23.1.5 in the dev shell. There is no rustup, so rustup's `llvm-tools` component is not available.
- The test suite contains tests that run the built `backseat` executable as a child process (`CARGO_BIN_EXE_backseat`, `crates/backseat-cli/tests/executable.rs`) and tests that link `libLLVM.so` through Inkwell (`crates/backseat-codegen-llvm/tests/smoke.rs`). Both must be measured.
- No secrets and no third-party services without the owner's approval.
- A threshold must not encourage meaningless tests ([development §7](../architecture/development.md#7-testing-strategy)).

Both candidates named in the issue are in the pinned nixpkgs revision: `cargo-llvm-cov` 0.9.2 and `cargo-tarpaulin` 0.37.6. They were measured on the workspace as of `main` at b891558 (crates `backseat-base`, `backseat-cli`, `backseat-codegen-llvm`):

| Criterion | `cargo-llvm-cov` 0.9.2 | `cargo-tarpaulin` 0.37.6, ptrace engine | `cargo-tarpaulin` 0.37.6, LLVM engine |
| --- | --- | --- | --- |
| Method | rustc `-C instrument-coverage`, reports with upstream `llvm-profdata`/`llvm-cov` | breakpoints via `ptrace` on debug-info lines | rustc `-C instrument-coverage`, own profile parser (`llvm_profparser`) |
| Metrics | regions, lines, functions; branches only on nightly | lines only | lines only |
| Tests running `backseat` as a child process | measured (the child writes its own profile; `main.rs` 100 %) | **failed**: segfault in `tests/executable.rs` with `--follow-exec`, also with `--test-threads=1` | measured (`main.rs` 13/13 lines) |
| LLVM-linked tests | measured (`backseat-codegen-llvm/src/lib.rs` 100 %) | not reached (run aborted) | measured |
| Report formats | text table, HTML, LCOV, JSON, Cobertura, Codecov JSON | text, HTML, LCOV, XML, JSON | same as ptrace |
| Local run time (warm dependencies) | ≈ 6 s | aborted after ≈ 7 s | ≈ 7 s |
| Available from the pinned flake | yes | yes | yes |

## Decision

### Tool

Use **`cargo-llvm-cov`** (source-based coverage, rustc `-C instrument-coverage`).

- It is added to the dev shell in `flake.nix` (`pkgs.cargo-llvm-cov`), so the command CI runs is available locally.
- The dev shell sets `LLVM_COV` and `LLVM_PROFDATA` to `llvmPackages_23.llvm`'s `bin/llvm-cov` and `bin/llvm-profdata`. These come from the same LLVM release (23.1.5) as `rustc -vV` reports, which is what the profile format requires. When the LLVM major changes ([decision 0001, update procedure](0001-toolchain-versions.md#update-procedure)), both follow automatically because they reference the same `llvmPackages` attribute; check that `rustc -vV`, `llvm-cov --version` and `llvm-profdata --version` still agree.
- The coverage command is

  ```sh
  cargo llvm-cov --workspace --locked --fail-under-lines 90
  ```

  inside `nix develop`. It runs every test target of the workspace (unit tests, integration tests including the executable tests, LLVM smoke tests) in a separate target directory (`target/llvm-cov-target`), so it does not invalidate the normal build.

### CI

Coverage runs in a separate job, **Coverage**, in `.github/workflows/ci.yml`, on the same triggers as **Rust checks** (pull requests, pushes to `main`, manual dispatch). It runs in parallel with **Rust checks**, which stays unchanged.

The coverage job does not replace the `cargo test` step:

- An instrumented build is a different build (other `RUSTFLAGS`, separate target directory), so replacing `cargo test` would not save a compilation, only a test run of a few seconds.
- On stable, `cargo llvm-cov` does not run doctests (`--doctests` needs nightly), so `cargo test` is still needed for them.
- A separate job keeps **Rust checks** exactly as fast and as deterministic as before, and coverage-specific failures (e.g. tooling or threshold) are reported separately from test failures.

The cost is one more runner and a second Nix installation and test run per CI run; the added time is stated in the pull request that introduced this record. The job has its own Cargo cache key (`coverage-…`).

### Reporting

Without secrets and without third-party services:

- The **job summary** of every run contains a per-file table of line, region and function coverage with totals, and the list of measured test targets.
- The artifact **`coverage-report`** (kept 14 days) contains the HTML report (`html/index.html`), `lcov.info`, the JSON summary and the test output.

External services (Codecov, Coveralls) and pull request comments are not used. See *Alternatives* and the owner decisions below.

### Gating policy

1. **Tests under instrumentation must pass.** A failing instrumented test fails the job.
2. **Floor of 90 % total line coverage** for the workspace (`--fail-under-lines 90`). At the time of writing the workspace is at 98.63 % lines. The floor catches large untested additions (e.g. a new module without tests) but leaves room for the occasional line that is not worth a test, such as an ignored write error on a closed pipe.
3. **No "no decrease" rule and no per-file thresholds.** A percentage that must never decrease makes a pull request fail for removing well-tested code or adding one defensive branch, and pushes authors to write tests that execute lines without checking behavior.
4. **Review instead of ratchet for new code.** New and changed code is expected to be covered by tests that check behavior. Reviewers (and agents, see `AGENTS.md`) use the job summary and the HTML report to look for uncovered new code; code that is left uncovered on purpose is named in the pull request description with a reason.

Line coverage is used for the floor because it is the easiest metric to read and is computed the same way by all reporting tools. Region coverage is reported as well and is the more precise metric.

Raising the floor (e.g. to 95 %) once the compiler has more code is a later decision; lowering it requires updating this record.

### Exclusions

Nothing in the workspace is excluded.

- By default `cargo llvm-cov` reports only workspace sources, not dependencies, and it leaves out files in `tests/`, `benches/` and `examples/` directories. Integration test files therefore do not count, but the library and binary code they execute does.
- `#[cfg(test)]` modules inside `src/` files are counted. They are executed whenever the tests pass, so they raise the percentage slightly. Excluding individual functions or modules needs `#[coverage(off)]` (written as `#[cfg_attr(coverage_nightly, coverage(off))]`), which is unstable and does not work with the pinned stable compiler.
- If an exclusion becomes necessary, the stable mechanism is a whole-file exclusion with `--ignore-filename-regex '<regex>'` added to the coverage command in CI and in [development §7.2](../architecture/development.md#72-test-coverage), with the reason recorded in this record. Code must not be compiled out with `#[cfg(not(coverage))]`, since that changes the code that is tested.

## Alternatives

- **`cargo-tarpaulin`, ptrace engine**: segfaulted on the tests that run the `backseat` executable (with `--follow-exec`, also single-threaded), so it fails the integration-test requirement. It also reports lines only and depends on `ptrace`, which some CI sandboxes restrict.
- **`cargo-tarpaulin`, LLVM engine**: measured the same code correctly, but reports only lines and reads the profile data with its own reimplementation of the LLVM profile format instead of the `llvm-profdata`/`llvm-cov` that match the pinned compiler. Every LLVM bump would then depend on tarpaulin supporting the new format. Its default of not counting `#[cfg(test)]` code is an advantage that does not outweigh this.
- **Replacing `cargo test` in Rust checks with `cargo llvm-cov`**: would not run the tests twice, but it would make the main job slower (an instrumented build instead of reusing the build from `cargo build`), drop doctests, and mix coverage tooling problems into the main check. Rejected, see *CI*.
- **Report only (no floor)**: no risk of meaningless tests, but large untested additions would go unnoticed unless a reviewer opens the report. Rejected in favor of a floor well below the current value.
- **"No decrease" on pull requests** (compare against the last `main` run): the strictest option, but noisy for the reasons above and it needs the baseline from another workflow run (artifact download with `actions: read`, or an external service). Rejected for now.
- **Branch coverage**: needs nightly rustc (`-Z coverage-options=branch`, `cargo llvm-cov --branch`); `cargo llvm-cov --branch` fails with the pinned stable compiler. Revisit when it is stabilized. Region coverage partially covers the same ground.
- **Nightly toolchain for coverage only** (for branch coverage, doctests and `coverage(off)`): would add a second Rust toolchain to the flake and measure code with a compiler that is not used anywhere else, contrary to [decision 0001](0001-toolchain-versions.md).
- **Codecov / Coveralls**: provide history, per-PR diff coverage and PR comments. They send source paths and coverage data to a third party and, for reliable uploads, need a token stored as a repository secret. Not added; this is an owner decision.
- **PR comments from the workflow** (e.g. a sticky comment with the table): need `pull-requests: write`, which does not work for pull requests from forks without `pull_request_target` and its security risks. The job summary shows the same table without extra permissions.

## Consequences

- `nix develop --command cargo llvm-cov --workspace --locked --fail-under-lines 90` reproduces the numbers of the CI job locally.
- Every CI run has a coverage table in its job summary and a downloadable HTML/LCOV report.
- CI uses one more runner per run; **Rust checks** is unchanged.
- Doctests and branch coverage are not measured until the relevant `cargo llvm-cov` features work on stable.
- The floor can make a pull request fail even though all tests pass. The fix is to add meaningful tests, or, if the code really should not be tested, to discuss it in the pull request; the floor is changed only by updating this record.
- Owner decisions needed before this record can become *Accepted*: the tool, the gating policy (floor value, no ratchet), whether **Coverage** becomes a required status check, and whether an external service (Codecov/Coveralls) or PR comments should be added later.
