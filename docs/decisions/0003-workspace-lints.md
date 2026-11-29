# 0003 — Strict workspace lint configuration

## Status

*Accepted* (approved by the project owner, 2026-11-29). The configuration below is applied in `Cargo.toml` and `clippy.toml`.

Amended 2026-11-29 (approved by the project owner): exception for `harness = false` test targets; see §5.

## Context

The project owner prefers strict linting. Until now, `[workspace.lints]` added only a small baseline to the default lints: `rust::unsafe_code`, `clippy::dbg_macro`, `clippy::todo` and `clippy::undocumented_unsafe_blocks`, all at `warn`. Every crate opts in with `[lints] workspace = true`, and CI runs `cargo clippy --workspace --all-targets --locked -- -D warnings` ([development §8.1](../architecture/development.md#81-ci-workflow)), so every enabled `warn` lint fails the build. The workspace is still small, so a strict configuration is cheapest now.

Relevant constraints:

- **No panics on invalid input.** Invalid user input must produce a recoverable diagnostic, not a Rust panic; only genuine internal invariant violations may panic ([development §6](../architecture/development.md#6-diagnostics)).
- **Toolchain.** The configuration must work with the pinned Clippy 1.99.1 (`clippy 0.1.99`) and rustc 1.99.1 from [0001](0001-toolchain-versions.md).
- **No blanket allows.** The current workspace must pass without crate-level `#![allow(...)]`.
- **No conflicts** between enabled lints, or with `rustfmt` defaults.
- **`publish = false`.** All crates are internal to the workspace; none is a published library with external API stability concerns.

### Evidence

All numbers below were measured on `main` at `b891558` (crates `backseat-base`, `backseat-cli`, `backseat-codegen-llvm`) inside `nix develop`, with `cargo clippy --workspace --all-targets --locked --message-format=json`, counting distinct diagnostics (lint, file, line, column). Lint names were checked against `cargo clippy -- -W help` of the pinned toolchain.

| Experiment | Findings |
| --- | --- |
| `clippy::pedantic` alone | 12: `must_use_candidate` 11, `cast_possible_truncation` 1 |
| `clippy::nursery` alone | 7: `missing_const_for_fn` 7 |
| `clippy::cargo` alone | 0 |
| Whole `clippy::restriction` group (for reference only) | 191 in 30 lints, dominated by `unwrap_used` 40 (all in unit tests), `implicit_return` 34, `missing_inline_in_public_items` 18, `tests_outside_test_module` 12, `non_ascii_literal` 12 |
| Every candidate from the issue at `warn`, no `clippy.toml` | 115 |
| **This proposal** (configuration and `clippy.toml` below) | **33** |

Further checks:

- `unreachable_pub` and the nursery lint `redundant_pub_crate` contradict each other: in a probe module, a `pub(crate) fn` triggered `redundant_pub_crate` and a `pub fn` triggered `unreachable_pub`.
- A lint group without `priority = -1` next to an individual lint triggers `clippy::lint_groups_priority`, which is deny-by-default and fails the build (checked for `clippy::pedantic` and `rust_2018_idioms`).
- `unqualified_local_imports` is unstable and reported as `unknown_lints` on the stable toolchain.
- `mod_module_files` fires on `src/<module>/mod.rs`, but not on `tests/common/mod.rs` (the Cargo convention for helpers shared by integration tests).
- `clippy.toml`'s `allow-*-in-tests` options cover `#[test]` functions and `#[cfg(test)]` code, but not helper functions at the root of an integration test file (`tests/*.rs`). Adding `#![cfg(test)]` to such a file makes Clippy treat the whole file as test code.
- `#[allow(...)]` triggers `allow_attributes`; `#[expect(...)]` without `reason` triggers `allow_attributes_without_reason`; an `#[expect(...)]` whose lint does not fire triggers `unfulfilled_lint_expectations`.
- `RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --locked` passes with and without `--document-private-items`. A broken intra-doc link in the docs of a private item is reported only with `--document-private-items`.

## Decision

### 1. Proposed configuration

```toml
[workspace.lints.rust]
unsafe_code = "warn"
missing_docs = "warn"
missing_debug_implementations = "warn"
unreachable_pub = "warn"
unnameable_types = "warn"
unused_qualifications = "warn"
unused_lifetimes = "warn"
redundant_lifetimes = "warn"
unused_import_braces = "warn"
unused_macro_rules = "warn"
unit_bindings = "warn"
trivial_casts = "warn"
trivial_numeric_casts = "warn"
non_ascii_idents = "warn"
rust_2018_idioms = { level = "warn", priority = -1 }

[workspace.lints.rustdoc]
missing_crate_level_docs = "warn"
unescaped_backticks = "warn"

[workspace.lints.clippy]
pedantic = { level = "warn", priority = -1 }
nursery = { level = "warn", priority = -1 }
cargo = { level = "warn", priority = -1 }

# Exceptions from the groups above (see decision record 0003).
redundant_pub_crate = "allow" # contradicts `rust::unreachable_pub`

# Selected `restriction` lints (the group itself is never enabled).
allow_attributes = "warn"
allow_attributes_without_reason = "warn"
clone_on_ref_ptr = "warn"
dbg_macro = "warn"
exit = "warn"
expect_used = "warn"
get_unwrap = "warn"
indexing_slicing = "warn"
missing_docs_in_private_items = "warn"
mod_module_files = "warn"
multiple_unsafe_ops_per_block = "warn"
panic = "warn"
print_stderr = "warn"
print_stdout = "warn"
rc_mutex = "warn"
rest_pat_in_fully_bound_structs = "warn"
str_to_string = "warn"
string_slice = "warn"
todo = "warn"
try_err = "warn"
undocumented_unsafe_blocks = "warn"
unimplemented = "warn"
unnecessary_safety_comment = "warn"
unnecessary_safety_doc = "warn"
unreachable = "warn"
unwrap_used = "warn"
verbose_file_reads = "warn"
wildcard_enum_match_arm = "warn"
```

`clippy.toml` at the workspace root:

```toml
# Test code may panic: a panic is how a test fails (decision record 0003).
allow-unwrap-in-tests = true
allow-expect-in-tests = true
allow-panic-in-tests = true
allow-indexing-slicing-in-tests = true
allow-print-in-tests = true
```

**Levels.** Every enabled lint is `warn`, not `deny`. CI's `-D warnings` turns all of them into errors, so nothing unlinted can be merged, while local `cargo build` and `cargo test` keep working during development. `deny` in `Cargo.toml` would add nothing in CI and would only block local iteration.

### 2. Clippy lint groups

| Group | Decision | Findings | Rationale |
| --- | --- | --- | --- |
| `pedantic` | enable, `warn`, `priority = -1` | 12 | Low false-positive rate; findings are real improvements. |
| `nursery` | enable, `warn`, `priority = -1` | 7 | Only `missing_const_for_fn` fires today, and its fixes are trivial. Nursery lints can have false positives, which are handled by the exception rules below. |
| `cargo` | enable, `warn`, `priority = -1` | 0 | `cargo_common_metadata` does not apply to `publish = false` crates; `multiple_crate_versions` keeps the dependency tree free of duplicates. |
| `restriction` | never as a group | 191 | Contains contradictory lints (e.g. `implicit_return` vs. `needless_return`) and Clippy itself warns against enabling it (`blanket_clippy_restriction_lints`). Lints are selected one by one (§3). |

Explicit exceptions from the groups:

| Lint | Group | Decision | Reason |
| --- | --- | --- | --- |
| `redundant_pub_crate` | nursery | `allow` | Contradicts `rust::unreachable_pub` (verified). `unreachable_pub` is kept because it is a rustc lint and states the intent (`pub(crate)` for items that are not reachable from outside the crate). |

Candidates from the issue that are **not** exceptions:

- `must_use_candidate` (pedantic, 11 findings): kept. The fix is a `#[must_use]` on pure getters and constructors, which `backseat-codegen-llvm` already does; it catches ignored results such as an unused `span.file()`.
- `missing_errors_doc`, `missing_panics_doc` (pedantic, 0 findings): kept; the code already writes `# Errors` sections.
- `module_name_repetitions`: moved to `restriction` in current Clippy; not enabled (§4).
- `multiple_crate_versions` (cargo, 0 findings): kept. If a duplicate is unavoidable because of transitive dependencies, it is listed in `clippy.toml` under `allowed-duplicate-crates` with a comment, rather than disabling the lint.

Further exceptions are added only when a lint has a demonstrated false positive or conflict, by amending this record.

### 3. Selected `restriction` lints

Enabled:

| Lint | Findings | Rationale |
| --- | --- | --- |
| `unwrap_used`, `expect_used` | 40 / 7, all in tests; 6 remain after `clippy.toml` (§5) | Invalid input must not panic ([development §6](../architecture/development.md#6-diagnostics)). Library code returns errors; a genuine invariant gets a local `#[expect(clippy::expect_used, reason = "…")]` that names the invariant. |
| `panic`, `unreachable`, `unimplemented`, `todo` | 1 (test, 0 after `clippy.toml`) | Same rationale; `todo` was already enabled. |
| `indexing_slicing`, `string_slice`, `get_unwrap` | 7 (tests, 0 after `clippy.toml`) / 1 / 0 | Out-of-bounds indexing and slicing inside a UTF-8 character are the most likely panics on malformed source text. Code uses `get()` and handles `None`. |
| `print_stdout`, `print_stderr`, `dbg_macro` | 3 (tests, 0 after `clippy.toml`) / 0 / 0 | Diagnostics and logging go through dedicated channels. `println!` also panics when stdout is closed (e.g. a closed pipe). |
| `allow_attributes`, `allow_attributes_without_reason` | 0 | Enforce the local-exception policy (§6). |
| `missing_docs_in_private_items` | 7 (private fields) | Consistent with the existing style, which already documents private functions and constants; compiler internals are read far more often than public API. |
| `undocumented_unsafe_blocks`, `multiple_unsafe_ops_per_block`, `unnecessary_safety_comment`, `unnecessary_safety_doc` | 0 | Keep `unsafe` narrowly scoped and documented ([development §8.2](../architecture/development.md#82-contribution-conventions)), relevant once FFI around LLVM grows. |
| `wildcard_enum_match_arm` | 0 | When an enum gains a variant (AST, IR, diagnostics), every `match` on it should be revisited. |
| `mod_module_files` | 0 | One module layout: `foo.rs` plus `foo/bar.rs`, no `mod.rs`. Matches the current code. Does not affect `tests/common/mod.rs`. |
| `clone_on_ref_ptr` | 0 | `Rc::clone(&x)` / `Arc::clone(&x)` makes cheap reference clones visible. |
| `exit` | 0 | `process::exit` skips destructors; `main` returns `ExitCode` instead. |
| `rc_mutex`, `rest_pat_in_fully_bound_structs`, `str_to_string`, `try_err`, `verbose_file_reads` | 0 | Cheap, unambiguous improvements without false positives on the current code. |

Not enabled:

| Lint | Findings | Reason |
| --- | --- | --- |
| `as_conversions` | 4 | Pedantic already flags the dangerous casts (`cast_possible_truncation`, `cast_sign_loss`, `cast_possible_wrap`, `cast_precision_loss`, `cast_lossless`). `as_conversions` would additionally ban lossless casts without a `From` impl, such as `u32 as usize`, forcing `try_from` with an impossible error path. |
| `shadow_unrelated` (and `shadow_reuse`, `shadow_same`) | 2 | Shadowing is idiomatic Rust; both findings are deliberate rebindings in tests. |
| `std_instead_of_core`, `alloc_instead_of_core`, `std_instead_of_alloc` | 1 | Only useful for `no_std` crates; all crates use `std`. |
| `exhaustive_enums`, `exhaustive_structs` | 1 | API-stability lints for published libraries. `#[non_exhaustive]` would also force wildcard arms in other workspace crates, contradicting `wildcard_enum_match_arm`. |
| `self_named_module_files` | 0 | Mutually exclusive with `mod_module_files`. |
| `module_name_repetitions` | 0 | Naming such as `diagnostics::DiagnosticKind` is often the clearest name. |
| `arithmetic_side_effects` | 0 | Would flag every `+` on offsets and counters; overflow is better handled by checked types at the boundaries (e.g. `TextSize`). Revisit if overflow bugs appear. |
| `missing_assert_message`, `tests_outside_test_module` | 0 / 12 | Noise in tests; the second fires on every integration test. |
| `empty_structs_with_brackets`, `impl_trait_in_params`, `let_underscore_must_use`, `let_underscore_untyped` | 1 / 2 / 2 / 2 | Each finding is deliberate, idiomatic code (`struct Cli {}` for clap, `impl Into<String>` parameters, explicitly ignored write errors). |
| Style-only `restriction` lints (`implicit_return`, `missing_inline_in_public_items`, `question_mark_used`, `pub_use`, `single_call_fn`, `min_ident_chars`, `arbitrary_source_item_ordering`, `absolute_paths`, `non_ascii_literal`, `default_numeric_fallback`, `map_err_ignore`, `multiple_inherent_impl`, `unused_trait_names`) | 96 in total | Contradict idiomatic Rust or other enabled lints, or prohibit things that the project uses on purpose. |

### 4. rustc lints

| Lint | Decision | Findings | Reason |
| --- | --- | --- | --- |
| `missing_docs` | enable | 0 | Every public item is documented. |
| `missing_debug_implementations` | enable | 0 | Public types should be debuggable in tests and dumps. |
| `unreachable_pub` | enable | 0 | `pub` means reachable from outside the crate; everything else is `pub(crate)`. |
| `unnameable_types` | enable | 0 | Catches public types that leak from private modules without a re-export. |
| `unused_qualifications` | enable | 0 | Removes redundant paths. |
| `rust_2018_idioms` (group, `priority = -1`) | enable | 0 | Includes `elided_lifetimes_in_paths` (forces `Formatter<'_>`, as the code already writes) and `explicit_outlives_requirements`. |
| `unused_lifetimes`, `redundant_lifetimes`, `unused_import_braces`, `unused_macro_rules`, `unit_bindings` | enable | 0 | Cheap dead-code checks without known false positives. |
| `trivial_casts`, `trivial_numeric_casts` | enable | 0 | Casts must change something. |
| `non_ascii_idents` | enable | 0 | Identifiers are American English ASCII ([AGENTS.md §11](../../AGENTS.md#11-language)); prevents homoglyphs. |
| `unsafe_code` | keep `warn` | 0 | `warn` (not `forbid`) so that FFI code can use a local, reasoned `#[expect(unsafe_code, reason = "…")]`. |
| `unused_results` | reject | 8 | Flags every ignored return value (e.g. the `FileId` of a setup `add` in tests); `#[must_use]` and `must_use_candidate` cover the results that matter. |
| `let_underscore_drop` | reject | 2 | Both findings are deliberate `let _ = …print()` in `backseat-cli`; the dangerous case, `let_underscore_lock`, is deny-by-default. |
| `meta_variable_misuse` | reject | 0 | Allow-by-default because of known false positives; there are no `macro_rules!` yet. |
| `single_use_lifetimes` | reject | 0 | Known false positives; Clippy's `needless_lifetimes` and `elidable_lifetime_names` (pedantic) cover the useful cases. |
| `variant_size_differences` | reject | 0 | Clippy's `large_enum_variant` (default) covers this with a better threshold. |
| `missing_copy_implementations` | reject | 0 | `Copy` is a deliberate commitment and should not be added because a lint suggests it. |
| `unused_crate_dependencies` | reject | 2 | False positives: each integration test is its own crate and does not use every dependency of its package. |
| `dead_code_pub_in_binary` | reject | 6 | False positives: the unit-test harness of a library is a binary, so every unused `pub` item is reported. |
| `unqualified_local_imports` | reject | 5 × `unknown_lints` | Unstable; not available on the pinned stable toolchain. |
| `redundant_imports`, `keyword_idents`, edition-migration lints | reject | 0 | Edition 2024 is in use; `unused_imports` already catches unused imports. |

### 5. Tests and binaries

- **Unit tests and `#[test]` functions.** `clippy.toml` allows `unwrap`, `expect`, `panic!`, indexing and printing in test code, because a panic is how a test fails and these lints would otherwise produce 52 findings (40 × `unwrap_used`, 7 × `indexing_slicing`, 3 × `print_stdout`, 1 × `panic`, 1 × `expect_used`) without improving anything. `dbg!` stays forbidden in tests too.
- **Integration tests (`tests/*.rs`).** Helper functions outside `#[test]` functions are not covered by `clippy.toml` (6 `expect_used` findings in `backseat-cli/tests/executable.rs` and `backseat-codegen-llvm/tests/smoke.rs`). Every integration test file starts with `#![cfg(test)]`, which is always true for an integration test and makes Clippy treat the whole file as test code (verified).
- **Custom test harnesses (`harness = false`).** Such targets, e.g. the fixture harness self-tests and consumers of `backseat-fixtures`, are compiled **without** `cfg(test)`. `#![cfg(test)]` would remove their whole content, including `main`, and the `allow-*-in-tests` options of `clippy.toml` do not apply to them. They are the documented exception to the `#![cfg(test)]` rule: their files (including shared helpers such as `tests/common/mod.rs` used by them) follow the rules for non-test code, i.e. no `unwrap`, `expect`, `panic!`, unchecked indexing or printing; failures are reported through the harness's results.
- **Shared test helpers** (`tests/common/mod.rs`) use `pub(crate)` instead of `pub` (`unreachable_pub`).
- **Doc tests** are not linted by Clippy; examples should still use `?` instead of `unwrap()`, as the existing ones do.
- **`backseat-cli`** gets no relaxation. Its normal output is written with `std::io::Write` to `std::io::stdout().lock()` / `stderr().lock()`, and write errors are handled instead of panicking (`print_stdout`/`print_stderr` do not flag `write!`). `anyhow` at the program edge ([AGENTS.md §9](../../AGENTS.md#9-external-dependencies-and-abstractions)) does not change this; `unwrap_used` and `expect_used` still apply.

### 6. Local exceptions

- A local exception uses `#[expect(<lint>, reason = "<why this case is fine>")]` on the smallest possible item or expression. `#[allow]` is not used (`clippy::allow_attributes`), and every `expect` has a reason (`clippy::allow_attributes_without_reason`).
- An `#[expect]` whose lint no longer fires is reported as `unfulfilled_lint_expectations` and fails CI, so stale exceptions are removed automatically.
- If a lint fires only under some `cfg`, use `#[cfg_attr(<cfg>, expect(<lint>, reason = "…"))]`. Do not put an `#[expect]` for a lint that `clippy.toml` already allows in test code.
- No crate-level `#![allow(...)]` or `#![expect(...)]` for lints of this configuration. A lint that is wrong for a whole crate or the whole workspace is changed in `[workspace.lints]` by amending this record.
- Code generated by external macros is not affected: `allow_attributes` ignores it.

### 7. Priority

Every lint group (`clippy::pedantic`, `clippy::nursery`, `clippy::cargo`, `rust::rust_2018_idioms`) has `priority = -1`; individual lints keep the default priority 0 and therefore override their groups. Without this, Cargo's order of the table is ignored and `clippy::lint_groups_priority` (deny-by-default) fails the build (verified).

### 8. rustdoc lints and CI

- `rustdoc::broken_intra_doc_links` and `rustdoc::private_intra_doc_links` are already `warn` by default and are not repeated.
- `rustdoc::missing_crate_level_docs` and `rustdoc::unescaped_backticks` are enabled (0 findings).
- Rustdoc lints are only checked by `cargo doc`, not by Clippy. CI therefore gets a new step, after `cargo clippy`:

  ```sh
  RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --locked --document-private-items
  RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --locked
  ```

  The first command checks the links in private items' docs, which `missing_docs_in_private_items` makes common; the second checks that public docs do not link to private items. Both pass on the current code and take a few seconds. The step is then also listed as a quality gate in [development §8.1](../architecture/development.md#81-ci-workflow) and [AGENTS.md §7](../../AGENTS.md#7-quality-gates).

### 9. Findings on the current code

The proposal produces 33 findings on `main` at `b891558`. All are mechanical:

| Lint | Findings | Where | Fix |
| --- | --- | --- | --- |
| `clippy::must_use_candidate` | 11 | `backseat-base` getters and constructors | add `#[must_use]` |
| `clippy::missing_docs_in_private_items` | 7 | private struct fields in `backseat-base` and `backseat-codegen-llvm` | add doc comments |
| `clippy::missing_const_for_fn` | 7 | `backseat-base` getters and `Span::new` | make the functions `const fn` |
| `clippy::expect_used` | 6 | helper functions in both integration test files | add `#![cfg(test)]` (§5) |
| `clippy::cast_possible_truncation` | 1 | `SourceMap::iter` (`index as u32`) | `#[expect(…, reason = "add() limits the number of files to u32::MAX")]` or a conversion that cannot truncate |
| `clippy::string_slice` | 1 | `SourceMap::resolve` (`&text[range]`) | `#[expect(…, reason = "bounds and character boundaries are checked above")]` or `str::get` |

`cargo doc` with `-D warnings` produces no findings.

For reference, the open pull requests produced the following totals under the same configuration on 2026-11-29 (each includes the 33 findings above; the branches are still changing): #44 (line index) 69, #43 (diagnostics) 77, #42 (target configuration) 33. Their additional findings are of the same kinds, plus `cast_possible_truncation` (10 in the line index), `indexing_slicing` and `string_slice` (2 each in the line index), `assert_is_empty` (2) and `single_match_else` (1).

## Alternatives

- **Only `pedantic`, no `nursery`.** Avoids nursery false positives, but would lose `missing_const_for_fn`, `use_self`, `derive_partial_eq_without_eq` and similar checks. Nursery false positives are handled by a reasoned workspace exception instead.
- **Cherry-picking individual pedantic/nursery lints.** Fine-grained, but new lints added by a Clippy upgrade would stay disabled silently. Enabling the groups surfaces them at the toolchain bump.
- **Allowing `must_use_candidate`**, as many projects do. Less noise, but `#[must_use]` on pure functions is cheap and already used in `backseat-codegen-llvm`. This is an owner decision (below).
- **`deny` instead of `warn` in `Cargo.toml`.** Same CI result, but blocks local builds and tests on lints during development.
- **Enabling `restriction` as a group and allowing the rest.** Contradictory lints and a long allow list that grows with every Clippy release.
- **`#[allow]` with a reason** instead of `#[expect]`. Stale exceptions would accumulate unnoticed.
- **Relaxing `unwrap_used`/`expect_used` only for `backseat-cli`.** Workspace lints cannot be overridden per crate (`[lints] workspace = true` excludes crate-level entries), and the CLI must not panic on bad input either.
- **Result-returning integration test helpers** (`fn stdout(…) -> Result<String, …>` and tests returning `Result`) instead of `#![cfg(test)]`. Works without the attribute, but adds `?` to every assertion.
- **Only one `cargo doc` run** (with or without `--document-private-items`). Either misses one class of broken links; the second run costs only seconds.

## Consequences

- The quality gates become: `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, the two `cargo doc` commands from §8, and `cargo test --workspace --locked`.
- Code is written without `unwrap`, `expect`, `panic!` and unchecked indexing outside tests; local exceptions carry a reason and disappear when they become unnecessary.
- Every Clippy upgrade can add pedantic and nursery lints. The update procedure in [0001](0001-toolchain-versions.md) already runs the quality gates; new findings are fixed, or an exception is added by amending this record.
- Follow-up work in the same pull request, after #17, #18 and #21 are merged and this record is accepted: apply the configuration and `clippy.toml`, fix the findings (§9 plus those of the merged crates), add the `cargo doc` step to CI and [development §8.1](../architecture/development.md#81-ci-workflow), and add the rules for agents (`#[expect(…, reason = "…")]` instead of `#[allow]`, `#![cfg(test)]` in integration tests, no `unwrap`/`expect`/indexing outside tests) to `AGENTS.md` with a link to this record.

### Owner decisions

The following points need explicit approval; the record proposes the first option in each case:

1. Enable `pedantic`, `nursery` and `cargo` as groups, with `redundant_pub_crate` as the only exception.
2. Keep `must_use_candidate` (11 findings now) instead of allowing it.
3. Enable `missing_docs_in_private_items` (7 findings now).
4. Forbid `expect` outside tests too (with reasoned local exceptions for genuine invariants), not only `unwrap`.
5. Enable `indexing_slicing` and `string_slice` outside tests.
6. Do not enable `as_conversions`.
7. Use `#![cfg(test)]` in integration test files.
8. Add both `cargo doc` runs with `RUSTDOCFLAGS="-D warnings"` to CI.
9. Use `warn` (with CI's `-D warnings`) rather than `deny` in `Cargo.toml`.
