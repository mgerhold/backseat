# Instructions for coding agents

These instructions apply to every task in this repository. They link to the design documents instead of restating them; read the linked sections when a task touches them.

## 1. Authoritative sources

- [Language design record](docs/language/language-design-decisions.md) — the reference for language **semantics**.
- [Architecture](docs/architecture/architecture.md) — the reference for **implementation structure** and architectural invariants.
- [Roadmap](docs/architecture/roadmap.md) — vertical slices and their acceptance criteria.
- [Development guide](docs/architecture/development.md) — repository layout, tooling, testing and conventions.
- [Decision records](docs/decisions/) — rationale for significant later decisions.

Distinguish **agreed decisions** (marked *Decided* / *Agreed*), **proposals** (marked *Proposed*, *Recommended*, *Candidate* or *Provisional*, and illustrative examples) and **open questions** (marked *Open*). Do not treat a proposal, an illustrative snippet or an open question as an accepted rule.

## 2. Established constraints and technology decisions

- Rust, organized as a single Cargo workspace monorepo ([development §1–§3](docs/architecture/development.md#3-technologies)).
- Reproducible environment via Nix Flakes + direnv ([development §4](docs/architecture/development.md#4-reproducible-development-environment)).
- Inkwell is the primary LLVM interface (`llvm-sys` only where necessary); LLVM is confined to `backseat-codegen-llvm` ([architecture §11](docs/architecture/architecture.md#11-native-backend-and-target-model)).
- Diagnostics are structured and independent of presentation; terminal output is rendered with Ariadne ([architecture §12](docs/architecture/architecture.md#12-shared-tooling-diagnostics-and-execution-policy), [development §6](docs/architecture/development.md#6-diagnostics)).
- The target configuration is explicit (initially `x86_64-unknown-linux-gnu`); host and target are distinct concepts ([architecture §11](docs/architecture/architecture.md#11-native-backend-and-target-model)).
- No initial Salsa dependency ([architecture §9](docs/architecture/architecture.md#9-incremental-computation)).
- No general-purpose ECS framework; AST storage is specialized and ID-based ([architecture §7](docs/architecture/architecture.md#7-ast-storage-and-transactions)).
- Respect the crate dependency boundaries in [development §2.2](docs/architecture/development.md#22-dependency-boundaries).

Where tooling described here does not exist yet in the repository, the rule still applies once it is introduced; do not assume it is already in place.

## 3. Vertical-slice strategy

Implement the smallest useful slice that satisfies the task. Do not create speculative crates, directories, abstractions or future language features ([roadmap §1](docs/architecture/roadmap.md#1-strategy), [development §2](docs/architecture/development.md#2-repository-layout)).

## 4. Task discipline

- Work on exactly one GitHub task issue at a time.
- Implement only what the issue specifies.
- Out-of-scope findings become new issues or notes in the pull request, not extra code.

## 5. Task dependencies

Before starting, check the issue's "blocked by" relationships and its *Dependencies* section. Do not start while a blocking issue is still open unless a maintainer explicitly says so.

## 6. Branches and pull requests

- One branch and one pull request per task.
- Branch name: `<issue-number>-<short-kebab-slug>`, e.g. `123-lexer-skeleton`.
- The PR description references the task with `Closes #<number>`, lists how each acceptance criterion was verified, and names every new dependency with its justification.
- Never push directly to `main`.
- Open every pull request as a draft (`gh pr create --draft`). Mark it ready for review only when CI passes and every review point is applied, so that "ready" means "ready to merge". GitHub cannot merge a draft.
- The ruleset on `main` requires every CI check to pass before merging: **Rust checks**, **Coverage**, **VS Code extension**, **Build site**, **Conventional commit messages** and **No fixup commits**.
- Commit messages follow [Conventional Commits](https://www.conventionalcommits.org/en/v1.0.0/): `<type>[(<scope>)][!]: <description>`.
  - Types: `build`, `chore`, `ci`, `docs`, `feat`, `fix`, `perf`, `refactor`, `revert`, `style`, `test`.
  - The optional scope is lowercase kebab-case, e.g. a crate name without the `backseat-` prefix (`fix(syntax): …`) or an area such as `nix` or `decisions`.
  - Mark breaking changes with `!` and a `BREAKING CHANGE:` footer.
- Fixup commits (`fixup!`, `squash!`, `amend!`) are fine while iterating, but squash them (`git rebase --autosquash`) before merge.
- The [commit policy workflow](.github/workflows/commit-policy.yml) enforces both rules on pull requests.

## 7. Quality gates

Before requesting review, run the same commands as CI ([development §8.1](docs/architecture/development.md#81-ci-workflow)) inside the pinned environment (`nix develop` or direnv):

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --locked --document-private-items
RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --locked
cargo build --workspace --locked
cargo test --workspace --locked
cargo llvm-cov --workspace --locked --fail-under-lines 90
```

When a change touches `docs/` (including `docs/SUMMARY.md`), also build the documentation site, which renders the book, builds both rustdoc variants and fails on broken links or anchors ([development §8.4](docs/architecture/development.md#84-documentation-site)):

```sh
.github/scripts/build-pages.sh
```

When a change touches the VS Code extension in `editors/vscode/`, also run the commands of the CI **VS Code extension** job in that directory:

```sh
npm ci
npm run lint
npm test
npm run compile
npm run package
```

- Lints ([decision 0003](docs/decisions/0003-workspace-lints.md)) are strict and enforced in CI:
  - No `unwrap`, `expect`, `panic!`, `unreachable!` or unchecked indexing/slicing outside tests; return errors or use `get()` instead. `clippy.toml` allows them in test code.
  - Every integration test file (`tests/*.rs`) starts with `#![cfg(test)]` (after its `//!` docs), so its helper functions count as test code. Exception: test targets with `harness = false` are compiled without `cfg(test)`, so they omit the attribute and follow the rules for non-test code (no `unwrap`, `expect`, panics, unchecked indexing or printing).
  - Document private items too (`missing_docs_in_private_items`).
  - Local exceptions use `#[expect(<lint>, reason = "…")]` on the smallest possible item; never `#[allow]` and never crate-level allows. Do not change `[workspace.lints]` or `clippy.toml` without amending the decision record.

- Add tests with every change.
- Coverage ([development §7.2](docs/architecture/development.md#72-test-coverage), [decision 0004](docs/decisions/0004-test-coverage.md)): the CI **Coverage** job (last command above) fails below 90 % total line coverage. Check its job summary for uncovered new code and cover it with tests that check behavior; never add tests that only execute lines to raise the number. Name intentionally uncovered code with a reason in the PR description.
- Update documentation affected by the change.
- Commit lockfile changes (`Cargo.lock`, `flake.lock`, `editors/vscode/package-lock.json`).
- Review snapshot changes as behavioral changes; never accept them blindly.

## 8. Uncertainty and conflicts

If requirements conflict with each other or with the design documents, or the task depends on an unresolved architectural or language question, stop and report it on the issue or pull request instead of guessing. Agreed decisions are changed only with explicit maintainer authorization, and the change is recorded in the design documents or in a [decision record](docs/decisions/).

## 9. External dependencies and abstractions

- Add an external crate only when the current task needs it.
- Prefer small, explicit domain types (e.g. typed IDs) over loosely typed integers or strings.
- Do not introduce generic frameworks without a concrete use case.
- Error handling: library code defines its error types with [`thiserror`](https://crates.io/crates/thiserror) (`#[derive(thiserror::Error)]`), never with hand-written `Display`/`Error` impls. [`anyhow`](https://crates.io/crates/anyhow) is used only at the program's edge (binaries such as `backseat-cli`), never in library APIs. Add either crate when the first code needs it.

## 10. Reporting

The PR description reports limitations, deviations from the task specification and unresolved questions.

## 11. Language

Use American English spelling in all project text: identifiers, comments, documentation, commit messages, issues and pull requests (e.g. "behavior", "initialize", "analyze", "canceled", "color").
