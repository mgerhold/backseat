# Backseat documentation

Backseat is a compiled, statically typed systems programming language with first-class compile-time execution, reflection, code generation, explicit ownership and borrowing, deterministic destruction, and library-defined language extensions. The compiler and its tools are written in Rust and developed together in the [backseat repository](https://github.com/mgerhold/backseat).

This is the documentation published at <https://mgerhold.github.io/backseat/>. It is built from the `main` branch: the design documents in [`docs/`](https://github.com/mgerhold/backseat/tree/main/docs) and the API documentation of the Rust crates ([development §8.4](architecture/development.md#84-documentation-site)).

## Design documents

- [Language design decisions](language/language-design-decisions.md) — the reference for language semantics.
- [Compiler and toolchain architecture](architecture/architecture.md) — the reference for implementation structure and architectural invariants.
- [Implementation roadmap](architecture/roadmap.md) — vertical slices and their acceptance criteria.
- [Development guide](architecture/development.md) — repository layout, tooling, testing and conventions.
- [Decision records](decisions/README.md) — rationale for significant later decisions.

## API documentation

The rustdoc documentation of the workspace crates (built with `cargo doc --workspace --no-deps --locked`) exists in two variants:

- [Public API](https://mgerhold.github.io/backseat/api/backseat_driver/index.html) — what each crate exports.
- [With private items](https://mgerhold.github.io/backseat/api-private/backseat_driver/index.html) — additionally built with `--document-private-items`, for contributors.

Both links open the `backseat-driver` crate; the sidebar of every page lists all crates of the workspace.
