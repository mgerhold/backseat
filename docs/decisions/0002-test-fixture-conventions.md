# 0002 — Program-level test fixture conventions

## Status

Accepted (approved by the project owner, 2026-11-29)

Amended 2026-11-29 (approved by the project owner): stricter validation of fixture names and expectations, as implemented by the fixture harness (#24); see §1 and §3.

Amended 2026-12-02 (approved by the project owner): fixtures without `[run]` are built into an executable (lowered, emitted and linked) but not run, so back-end errors fail them (#87); see §3. The `.bs` files of `tests/syntax/line-endings/` keep their line endings verbatim (`.gitattributes`), all other `.bs` files are checked out with LF line endings; see §1.

Amended 2026-12-12 (approved by the project owner, [#135](https://github.com/mgerhold/backseat/issues/135), comment "Owner preferences"): every fixture with a `[run]` table is also interpreted, without a change to the expectation format. The low 8 bits of the interpreted `main`'s result must equal the expected exit status (differential check, [decision 0010 §9](0010-interpreter-and-host-interface.md#9-differential-execution)); see §3, §4 and §5.

Amended 2026-12-20 (by [decision 0017](0017-first-output-slice.md), [#241](https://github.com/mgerhold/backseat/issues/241), approved by the project owner 2026-12-20): a differential run that stops at a call of an extern C function is not applicable, and only the native result is checked; see §4.

Amended 2026-12-23 (approved by the project owner, [#110](https://github.com/mgerhold/backseat/issues/110), comment "Owner preferences"): the rule that programs run without network access is enforced. The `fixtures` target starts each program in new user and network namespaces with `unshare --user --map-root-user --net`; if they cannot be created, the fixture fails instead of running with network access. A harness-level trial shows that network access fails inside a fixture run; see §3.

Amended 2026-12-25 (by [decision 0025](0025-modules-imports-and-the-scheduler.md), [#371](https://github.com/mgerhold/backseat/issues/371), *accepted* 2026-12-27): multi-file fixtures ([§1](#1-location-and-layout), [§3](#3-expectation-kinds); [decision 0025 §16](0025-modules-imports-and-the-scheduler.md#16-multi-file-fixtures)). A multi-file fixture is a directory that contains `project.bs` and `src/`, plus a sibling `.toml` with the same stem; the kebab-case rule applies to the directory and the path above it, and the files inside follow the module naming of decision 0025 §4. Every expected diagnostic of a multi-file fixture has a `file` key, the path of its file relative to the fixture directory; the key is forbidden in single-file fixtures. The differential check is unchanged.

Amended 2026-12-29 (by [decision 0033](0033-core-library-and-prelude.md), [#478](https://github.com/mgerhold/backseat/issues/478), *accepted* 2026-12-29): a run that must trap is expected with `trap = true` in `[run]`, exclusive with `exit-status`: the native run must end by the target's trap signal (`SIGILL` on x86-64 Linux), and the differential check passes when the interpreted `main` fails with a program error, whose code the optional key `program-error` names ([§3](#3-expectation-kinds), [§4](#4-matching-rules); [decision 0033 §7](0033-core-library-and-prelude.md#7-trapping-runs-in-fixtures)).

## Context

[Development §7.1](../architecture/development.md#71-fixture-conventions) proposes `.bs` programs as the main end-to-end fixture format, with adjacent expectation files or fixture metadata, and requires the concrete convention to be defined in Milestone 0. Cargo does not discover the repository-level `tests/` directories without a test target or harness ([development §7](../architecture/development.md#7-testing-strategy)).

The first consumers are the [Milestone 1 acceptance criteria](../architecture/roadmap.md#acceptance-criteria-1): the reference program builds and exits with status 42; invalid syntax, an unresolved call and a return type mismatch produce structured diagnostics and a failing compiler exit status.

Constraints:

- Backseat comment syntax is not yet specified in the [language design record](../language/language-design-decisions.md), so expectations cannot be embedded in `.bs` source.
- Tests must be deterministic, use no network or interactive input, and have bounded execution time.
- A negative fixture must pin its expected failure, so that it cannot pass because of an earlier unrelated error.

## Decision

### 1. Location and layout

Fixtures live under the repository-level `tests/` directory, grouped by the categories proposed in [development §2](../architecture/development.md#2-repository-layout) (`syntax`, `semantics`, `comptime`, `ownership`, `codegen`, `formatter`, `ide`, `integration`). Create a category directory only when its first fixture is added. Further subdirectories within a category are allowed.

The repository's `.gitattributes` checks out every `.bs` file with LF line endings, so positions and behavior do not depend on `core.autocrlf`. The exception is `tests/syntax/line-endings/`, whose `.bs` files keep their bytes verbatim (for CRLF and lone carriage return fixtures).

A fixture is a pair of files with the same stem in the same directory:

```text
tests/codegen/answer.bs      # Backseat source
tests/codegen/answer.toml    # expectations
```

A `.bs` file without a matching `.toml` file, or vice versa, is a harness error, so no fixture is silently skipped. Fixture names are lowercase kebab-case, and this is enforced: every component of the path relative to the fixture root (directories and file stem) consists of ASCII lowercase letters and digits, in words separated by single hyphens. A fixture with another name is a harness error that names the file. The test name is the path relative to `tests/` without extension, using `/` separators (e.g. `codegen/answer`).

Multi-file fixtures (needed once modules and imports are implemented) are out of scope; their convention is added by a later decision record when the first such fixture is needed. *Accepted 2026-12-27 with [decision 0025 §16](0025-modules-imports-and-the-scheduler.md#16-multi-file-fixtures):* a directory with `project.bs` and `src/` and a sibling `.toml` of the same stem, with a `file` key on every expected diagnostic.

### 2. Expectation format

Expectations are written in an adjacent TOML file. This is independent of Backseat syntax, readable in review, and parseable with existing crates.

### 3. Expectation kinds

```toml
# Required. Whether compilation is expected to succeed or fail.
[compile]
outcome = "success"          # "success" | "failure"

# Optional; only allowed with outcome = "success".
# If present, the program is built and executed, and its `main` function
# is also interpreted (differential check, see §4).
# If absent, the program is built into an executable but not run
# (no native execution); a program with errors is not built.
[run]
exit-status = 42             # required within [run]
stdout = "…"                 # optional; exact match
timeout-seconds = 10         # optional; default 10

# Zero or more expected diagnostics.
[[diagnostics]]
severity = "error"           # severity name from the diagnostic model, e.g. "error", "warning", "note"
code = "…"                   # optional; exact match when given
message = "…"                # required; see matching rules
line = 2                     # required; one-based line of the primary label start
column = 5                   # required; one-based column of the primary label start
```

- Positions refer to the start of the diagnostic's primary label in the fixture's `.bs` file, displayed one-based. Columns count Unicode scalar values, matching the line index semantics of `backseat-base`.
- `outcome = "failure"` requires at least one expected diagnostic with `severity = "error"`. This pins the expected failure.
- A failing run is one where the compiler reports failure. A compiler crash or internal compiler error is never an expected outcome.
- The program runs with empty standard input, without network access and with the given timeout. Exceeding the timeout fails the fixture. Standard error is not compared.
  *Enforcement (2026-12-23):* the run step starts the program as `unshare --user --map-root-user --net -- <program>` (util-linux, from the Nix dev shell). The new network namespace has only a loopback interface, which is down, so no address is reachable, not even the host's loopback. The new user namespace lets an unprivileged user create it; the program runs as `root` inside, mapped to the calling user. `unshare` replaces itself with the program, so the timeout kills the program itself. If the namespaces cannot be created (no `unshare`, or unprivileged user namespaces disabled, as by Ubuntu's AppArmor restriction), the program is not run and the fixture fails with a message that names the cause and the requirements; it never runs with network access. CI allows unprivileged user namespaces with `sudo sysctl -w kernel.apparmor_restrict_unprivileged_userns=0` in the jobs that run fixtures. The trial `run-step/no-network` of the `fixtures` target runs a probe through the same run step and checks that it sees only the interface `lo` and that connecting a UDP socket to `192.0.2.1` (TEST-NET-1) fails with "network unreachable"; connecting a UDP socket sends no packet, so the check does not depend on the internet being reachable. Rejected alternatives: a seccomp filter (needs `unsafe` code before `exec` and blocks only the system calls it lists) and bubblewrap (the same namespaces as `unshare`, with an extra dependency).
- Unknown keys, wrong types and contradictory combinations (e.g. `[run]` with `outcome = "failure"`) are harness errors that name the fixture file. This prevents a misspelled key from silently disabling a check.
- The following are also harness errors, because each would let a fixture pass without checking what it claims to check:
  - an expected diagnostic with `severity = "error"` together with `outcome = "success"`;
  - an empty `message`, which would match every diagnostic;
  - `line`, `column` or `timeout-seconds` equal to `0` (positions are one-based, and a zero timeout can never pass).

### 4. Matching rules

- `message` matches if it is a case-sensitive **substring** of the observed message. Fixtures do not depend on exact wording, while still identifying the diagnostic.
- The diagnostic list is **exhaustive** for top-level diagnostics: every observed diagnostic must match exactly one expected entry, and every expected entry must match exactly one observed diagnostic. Unexpected extra diagnostics, including warnings, fail the fixture. Attached notes, help texts and secondary labels are not compared.
- **Differential check:** with a `[run]` table, the program's `main` function is also run by the compile-time interpreter with the default execution policy, also if the build failed. The low 8 bits of its `I32` result in two's complement (`result & 0xFF`) must equal the expected `exit-status`, which is the exit status the native executable produces ([decision 0006 §1](0006-entry-point-and-linking.md#1-entry-point-and-exit-status), [decision 0010 §9](0010-interpreter-and-host-interface.md#9-differential-execution)). It is compared with the expected status, not with the observed native one, whose mismatch the exit-status check already reports. An interpretation that was not performed or failed (e.g. an exhausted step budget) is a mismatch, and so is a missing interpretation. The mismatch names the interpreted value (or the failure), the expected exit status and the observed native termination. Without a `[run]` table, `main` is not interpreted.
  *Milestone 3a.1:* [decision 0017 §8](0017-first-output-slice.md#8-testing-and-differential-execution): if the interpretation stops at a call of an extern function (the condition of `E0050`), the differential check is not applicable and passes; the exit status and `stdout` of the native run are still checked.
- Matching is independent of emission order.
- All mismatches of a fixture are reported together, with the fixture path, expected and observed values.

### 5. Harness mechanics

- The harness is a `publish = false` test-support library crate, `crates/backseat-fixtures`, used as a dev-dependency. It handles discovery, expectation parsing and comparison. It does not invoke the compiler: callers supply a function that produces an observed outcome (compile success or failure, structured diagnostics, exit status or stdout when run, and the result of the interpreted `main` for the differential check). The comparison, including the differential check, lives in the harness; the outcome function only reports the results.
- Each consuming crate registers a test target with `harness = false` that calls the harness with its outcome function. The harness's own self-tests use dedicated fixtures inside the harness crate, not the repository `tests/` tree.
- Per-fixture reporting uses [`libtest-mimic`](https://crates.io/crates/libtest-mimic). Each fixture is one trial named by its test name, so `cargo test` shows per-fixture results and supports standard filtering, `--list`, `--ignored` and `--exact`.
- Expectation files are parsed with `serde` and `toml`, with unknown fields rejected.
- Discovery walks the fixture root in sorted path order, so results are deterministic.
- The fixture root is located relative to `CARGO_MANIFEST_DIR`, so tests run under `cargo test --workspace --locked` from any working directory.

### 6. Relationship to `insta` snapshots

Program-level fixtures express behavior through explicit expectations (outcome, exit status, diagnostic severity, message, location). They do not snapshot entire output.

Use `insta` snapshots for structured output whose full content is worth reviewing: token, CST, AST, BIR and LLVM IR dumps, and rendered terminal diagnostics. These are ordinary snapshot tests, separate from the fixture TOML format. Snapshot changes are reviewed as behavioral changes ([development §7](../architecture/development.md#7-testing-strategy)). A fixture may later gain a dump snapshot option through an amendment to this record, if a concrete need appears.

### Example: passing program with exit status

`tests/codegen/answer.bs` (the [Milestone 1 reference program](../architecture/roadmap.md#reference-program)):

```text
function answer() ~> I32 {
    42
}

function main() ~> I32 {
    answer()
}
```

`tests/codegen/answer.toml`:

```toml
[compile]
outcome = "success"

[run]
exit-status = 42
```

### Example: expected diagnostic

`tests/semantics/unresolved-call.bs`:

```text
function main() ~> I32 {
    missing()
}
```

`tests/semantics/unresolved-call.toml`:

```toml
[compile]
outcome = "failure"

[[diagnostics]]
severity = "error"
message = "missing"
line = 2
column = 5
```

The exact diagnostic message is chosen by the compiler implementation. The substring `missing` (the unresolved name) pins this fixture to the intended diagnostic, independent of wording.

## Alternatives

- **Inline comment annotations** (as in rustc `compiletest` / `ui_test`). Expectations sit next to the code, but this depends on comment syntax, which is not yet specified. It also mixes test metadata into source that the formatter and CST round-trip tests must preserve. Rejected for now. It can be reconsidered once comment syntax is decided.
- **Directory per fixture with a metadata file.** This scales to multi-file programs, but doubles the number of paths for the common single-file case. It is deferred as the likely extension for multi-file fixtures.
- **Full-output snapshots only** (e.g. snapshotting compiler stderr and exit status). Easy to add, but it couples tests to message wording and rendering. It invites blind snapshot acceptance and does not state which failure the test is about. `insta` is reserved for structured dumps instead.
- **Other metadata formats** (JSON, YAML, custom). JSON is noisy for hand-written files and lacks comments. YAML has error-prone typing. A custom format needs its own parser. TOML is already familiar from Cargo.
- **`datatest-stable`** instead of `libtest-mimic`. It is built on `libtest-mimic` and generates one test per matching file, but pairing `.bs` files with sidecar files and reporting unpaired files would be awkward. Using `libtest-mimic` directly keeps discovery under the harness's control at similar dependency cost.
- **Plain `harness = false` test without a reporting crate.** No extra dependency, but it reimplements filtering, listing and per-test reporting. Rejected.
- **Non-exhaustive diagnostic matching** (only listed diagnostics must appear). This lets cascading or spurious diagnostics pass unnoticed, which conflicts with avoiding duplicate cascading diagnostics ([development §6](../architecture/development.md#6-diagnostics)). Rejected.
- **Exact message matching.** Precise, but every wording improvement would require editing fixtures. Rejected in favor of substrings. An exact-match option can be added later if needed.

## Consequences

- #24 implements `crates/backseat-fixtures` with dependencies on `libtest-mimic`, `serde` and `toml`. Each dependency still needs justification in that pull request.
- Milestone 1 adds a `harness = false` test target (e.g. in the driver or CLI crate) that supplies an outcome function. Its `.bs` fixtures go under `tests/<category>/`.
- Diagnostic positions in fixtures depend on the one-based display form of the `backseat-base` line index (#17), and severity names depend on the diagnostic model (#18).
- Fixture authors cannot express multi-file programs, stderr or dump expectations yet. Each needs a later amendment or decision record.
- If comment syntax is later decided, inline annotations remain a possible future alternative. Switching would require a superseding record.
