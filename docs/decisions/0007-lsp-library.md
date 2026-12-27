# 0007 — LSP library, position encoding, document synchronization and launch

## Status

*Accepted* (approved by the project owner, 2026-11-30): `lsp-server` with `gen-lsp-types`, position encoding negotiated in the order UTF-8, UTF-32, UTF-16, full document synchronization, and `backseat lsp` over stdio (accepting and ignoring `--stdio`). The owner gave the position-encoding preference before drafting (issue #84) and decided UTF-32 support, the `--stdio` flag, the absence of a logger and the handling of a lone `\r` in review.

Amended 2026-12-21 (by [decision 0018](0018-editor-integration.md), [#289](https://github.com/mgerhold/backseat/issues/289), approved by the project owner 2026-12-21): the server also announces the capability `documentFormattingProvider` and answers `textDocument/formatting` with one edit that replaces the whole document by the result of `backseat-fmt`, or with an empty list if the document is already formatted or not open; the request's formatting options are ignored ([decision 0018 §4](0018-editor-integration.md#4-formatting)). The positions of the edit use the negotiated encoding of [§2](#2-position-encoding).

Amended 2026-12-27 (by [decision 0028](0028-ide-semantic-services.md), [#395](https://github.com/mgerhold/backseat/issues/395), *accepted* 2026-12-27): the snapshot and cancellation API of [§1](#1-library) is decided. Each analyzed project has one worker thread, which builds a fresh database from a `Send` snapshot of the project's inputs (the project directory and the texts of its open documents), publishes the diagnostics and answers the project's semantic requests in order; any change of a project's inputs sets the analysis's own cancellation flag at once and starts a new analysis; `$/cancelRequest` is answered with `RequestCanceled` without stopping the analysis. The server now sends a request, `client/registerCapability`, to watch `**/*.bs`. Synchronization ([§3](#3-document-synchronization-in-milestone-1)) stays full; open documents override the files on disk of their project ([decision 0028 §2](0028-ide-semantic-services.md#2-project-loading)–[§5](0028-ide-semantic-services.md#5-files-on-disk-and-watching), [§12](0028-ide-semantic-services.md#12-the-protocol)).

## Context

Milestone 1 needs a basic language server: document synchronization, syntax diagnostics and document symbols for an open `.bs` document, updated after an edit without LLVM code generation ([roadmap §3](../architecture/roadmap.md#3-milestone-1--first-native-executable)). The server is a protocol adapter over editor-independent IDE services ([architecture §12](../architecture/architecture.md#12-shared-tooling-diagnostics-and-execution-policy), [development §2.2](../architecture/development.md#22-dependency-boundaries)): `backseat-ide` (#85) owns documents and analysis, `backseat-lsp` (#86) converts between the protocol and those services. [Development §3](../architecture/development.md#3-technologies) listed `tower-lsp-server` as a candidate to validate.

Forces and constraints:

- Later semantic analysis, and eventually compile-time execution, must be cancelable and must not freeze the editor; an incomplete result is preferable to a frozen editor ([architecture §12](../architecture/architecture.md#12-shared-tooling-diagnostics-and-execution-policy)).
- The compiler is synchronous Rust. Nothing in the workspace uses an async runtime.
- Strict lints ([decision 0003](0003-workspace-lints.md)) apply to every crate, including `clippy::multiple_crate_versions`; an unavoidable duplicate must be listed in `clippy.toml`.
- The toolchain is Rust 1.99.1 ([decision 0001](0001-toolchain-versions.md)).
- `backseat-base` stores UTF-8 byte offsets; its columns count Unicode scalar values, and protocol-specific position conversion belongs at the LSP boundary ([development §5.2](../architecture/development.md#52-editor-integration)).
- Owner preferences collected on #84: no prior library preference; negotiate UTF-8 through `positionEncoding` (LSP 3.17) and fall back to UTF-16, with both paths tested.

### Evaluation

Data from crates.io and GitHub on 2026-11-30. "New crates" counts the packages that the library (plus the runtime it needs) adds to the workspace `Cargo.lock` of `main` at 024512d, measured by adding a crate with only these normal dependencies and diffing the lockfile; `serde`, `syn` 3 and the proc-macro basics are already in the lockfile.

| Criterion | `lsp-server` 0.10.0 + `gen-lsp-types` 0.11.0 | `tower-lsp-server` 0.23.0 (0.24.0-rc.1) | `async-lsp` 0.2.4 |
| --- | --- | --- | --- |
| Maintainer | rust-analyzer team, in the rust-analyzer repository; used by rust-analyzer, Ruff/ty, Cairo, Nushell, StyLua, vhdl_ls (299 dependents) | community fork of the unmaintained `tower-lsp` (last release 2023); one main maintainer (102 dependents) | one maintainer (38 dependents) |
| Release activity | `lsp-server`: 0.8.0, 0.9.0, 0.10.0 in June–July 2026, commits in November 2026. `gen-lsp-types`: first release April 2026, 12 releases since (0.7–0.11 between May and July 2026), commits in November 2026 | 0.23.0 in December 2025; 0.24.0-rc.1 in September 2026, no stable 0.24 yet | 0.2.3 and 0.2.4 in 2026; last commit August 2026 |
| Protocol types | `gen-lsp-types` (generated from the official LSP 3.18 metamodel; `lsp-server` itself is type-agnostic) | 0.23: `ls-types` 0.0.6, a fork of `lsp-types`, **archived in August 2026** and superseded by `gen-lsp-types`; 0.24.0-rc.1: `gen-lsp-types` 0.11 | `lsp-types` 0.95.1 (last upstream release 0.97.0 in June 2024); the switch to `gen-lsp-types` was declined (async-lsp#27) |
| LSP 3.17 coverage, `positionEncoding` | complete (3.18 superset), `PositionEncodingKind` and `general.positionEncodings` present; distinguishes `null` from absent fields | complete for 3.17, `positionEncoding` present; 0.24 adds 3.18 methods | complete for 3.17, `positionEncoding` present; known type errors of `lsp-types` are not fixed |
| Model | synchronous: a `Connection` of two `crossbeam-channel` channels; stdio reader/writer threads; the server writes its own main loop and dispatch | async, `LanguageServer` trait with one method per LSP message, `tower::Service` | async, `tower` layers with a main loop; notifications are handled in order with `&mut` state, requests return futures |
| Runtime | none (standard threads) | `tokio` (default) or runtime-agnostic via `futures` I/O | runtime-agnostic, `tokio` integration optional |
| Message ordering | in order; the server decides what runs concurrently | handlers run concurrently (`buffer_unordered`, default 4), so `didChange` can overtake or be overtaken by other messages; open issue tower-lsp-server#36 (from tower-lsp#284) | ordered notifications by design |
| Cancellation | none built in; the main loop maps `$/cancelRequest` to the server's own cancellation flags (rust-analyzer's model with cooperative cancellation) | `$/cancelRequest` drops the request future; synchronous work inside a handler is not interrupted and blocks the serve loop unless moved to `spawn_blocking` | `$/cancelRequest` drops the request future; same limitation for synchronous work |
| In-process testing | `Connection::memory()` gives a connected client/server pair; tests are plain `#[test]` with a server thread (prototype below) | call the `LspService` as a `tower::Service` and read the `ClientSocket` stream; needs an async test runtime (prototype below) | client and server main loops over in-memory streams; needs an async test runtime |
| MSRV vs. 1.99 | not declared; edition 2024 (≥ 1.85). Builds with 1.99.1 | 1.85 (0.23), 1.87 (0.24.0-rc.1). Builds with 1.99.1 | 1.66 |
| License | MIT OR Apache-2.0; `gen-lsp-types` MIT | MIT OR Apache-2.0; `ls-types` MIT | MIT OR Apache-2.0; `lsp-types` MIT |
| New crates in `Cargo.lock` | **9**: `lsp-server`, `gen-lsp-types`, `crossbeam-channel`, `crossbeam-utils`, `log`, `serde_json`, `itoa`, `memchr`, `zmij` | **41** (0.24.0-rc.1: 35), including `tokio`, `tower`, `futures-*`, `dashmap`, `tracing` | **59**, including `tokio`, `futures-*`, `url` with the ICU/IDNA stack |
| Duplicate versions (`multiple_crate_versions`) | none | `syn` 2 next to `syn` 3 (through `tracing-attributes`) | `syn` 2, `bitflags` 1 next to 2 |
| Workspace lints (decision 0003) on the prototype | clean, no `#[expect]` | `syn` duplicate needs an `allowed-duplicate-crates` entry; trivial handlers trip `clippy::unused_async_trait_impl` and must return `std::future::ready(…)` | not measured |
| Fit with "thin adapter over IDE services" | good: the main loop translates messages into synchronous `backseat-ide` calls; concurrency and cancellation are decided by the IDE layer, not the transport | the trait shape fits, but the editor-independent services are synchronous, so every handler bridges async to sync work, and state shared across concurrent handlers needs locking | ordered state fits well, but the async bridge remains and the types crate is outdated |

Other crates considered: `tower-lsp` (unmaintained since 2023, superseded by `tower-lsp-server`), `lspower` (unmaintained since 2021), `lsp-max` (young, few users), and Microsoft's `lsprotocol` Rust types (only alpha releases, last in 2025). Plain `lsp-types` 0.97 with `lsp-server` adds 12 crates but has not been released since June 2024.

### Prototype

A prototype was built outside the repository in a copy of `main` (024512d), as a workspace crate with `[lints] workspace = true`, inside `nix develop` (rustc 1.99.1):

- `lsp-server` + `gen-lsp-types` (favored): negotiates the position encoding, answers `initialize` with `positionEncoding` and full document synchronization, publishes a diagnostic after `didOpen` whose range depends on the encoding (multi-byte characters before the error), and handles `shutdown`/`exit`. A fourth test runs a long request on a worker thread, checks that a `didOpen` sent meanwhile is still answered with diagnostics, and cancels the request with `$/cancelRequest` (`RequestCanceled`, −32800). `cargo test`: 4 passed; `cargo clippy --workspace --all-targets -- -D warnings`: clean.
- `tower-lsp-server` 0.23.0 (runner-up): the same server and the two encoding tests through `LspService` and `ClientSocket`. `cargo test`: 2 passed; Clippy fails on the `syn` duplicate until it is allowed in `clippy.toml`.

The commands and outputs are in the pull request for #84. The prototype code is not part of the repository.

## Decision

### 1. Library

Use **`lsp-server`** for the transport and **`gen-lsp-types`** for the protocol types, in `backseat-lsp` only.

- `gen-lsp-types` is used with default features: URIs are plain strings, which avoids the `url`/IDNA dependency stack. `backseat-lsp` converts them to and from file identifiers.
- The LSP crate keeps its main loop small: it reads messages, converts parameters, calls `backseat-ide` and converts results. It owns no language model.
- Milestone 1 handles every message on the main loop: syntax analysis of one small file is fast and synchronous.
- When semantic requests arrive (later milestones), long-running requests run on worker threads against an analysis snapshot, with a cancellation flag owned by the IDE services (editor-independent). The main loop sets the flag on `$/cancelRequest` and when an edit invalidates the snapshot, and the analysis checks it cooperatively. The prototype's cancellation test shows that this shape keeps the main loop responsive. The exact snapshot and cancellation API is decided with the first semantic IDE feature, not here.

  *Accepted 2026-12-27:* decided by [decision 0028 §3](0028-ide-semantic-services.md#3-the-worker) and [§4](0028-ide-semantic-services.md#4-cancellation) (see the Status note). The flag belongs to an analysis, not to a request: an edit sets it, while `$/cancelRequest` only answers the request with `RequestCanceled` and leaves the analysis running, since the diagnostics and other requests need it.
- `lsp-server` logs through `log`; without a logger it writes nothing. Milestone 1 sets up no logger (owner decision); `tracing` can pick up `log` records when instrumentation is introduced. Nothing may write ordinary logs to stdout, which carries the protocol ([development §5.1](../architecture/development.md#51-inspecting-the-compiler)).

### 2. Position encoding

During `initialize`, the server reads `capabilities.general.positionEncodings`:

- If the client offers `utf-8`, the server answers `positionEncoding: "utf-8"`.
- Otherwise, if the client offers `utf-32`, it answers `positionEncoding: "utf-32"` (owner decision). Columns of `backseat-base` already count Unicode scalar values, so this needs no extra conversion work.
- Otherwise (no list, or a list with neither `utf-8` nor `utf-32`) it answers `positionEncoding: "utf-16"`, the encoding every server must support.

The order of the client's list does not matter; the server prefers UTF-8, then UTF-32, then UTF-16.

The negotiated encoding is stored per connection and used for every position in both directions. Conversion happens in `backseat-lsp` from the byte offsets of `backseat-base`; IDE services never see LSP positions. All three paths are tested, including multi-byte characters before a diagnostic (#86). VS Code, the first editor integration, offers only UTF-16, so the fallback is the path the first editor takes; Neovim and Helix offer UTF-8.

### 3. Document synchronization in Milestone 1

**Full synchronization**: `textDocumentSync` with `openClose: true` and `change: Full` (each `didChange` carries the whole text), matching the document store of #85 (open, change with full text, close). Incremental synchronization is deferred until incremental reparsing exists (excluded from Milestone 1); switching later only changes the advertised capability and the `didChange` handler.

*Accepted 2026-12-27* ([decision 0028 §5](0028-ide-semantic-services.md#5-files-on-disk-and-watching)): synchronization stays full in Milestone 3c; files of a project that are not open are read from disk by every analysis, and changes to them are reported by `workspace/didChangeWatchedFiles`.

### 4. Launch

The server is started with **`backseat lsp`** and speaks LSP over **stdin/stdout** (`Connection::stdio()`), with no further options in Milestone 1. The command accepts and ignores a `--stdio` flag (owner decision), because editor clients such as VS Code's `TransportKind.stdio` append it to the command line. After `shutdown` and `exit` the process exits with status 0; an `exit` without a preceding `shutdown` exits with status 1, as the protocol specifies. Diagnostics about the server itself go to stderr, never to stdout. `backseat-lsp` builds without LLVM; only the combined CLI links both ([development §5](../architecture/development.md#5-cli-and-developer-facing-tooling)).

## Alternatives

- **`tower-lsp-server`** (the candidate from development §3; runner-up): the most convenient API (one trait method per message, built-in `$/cancelRequest` handling) and active maintenance. Not chosen because:
  - the stable 0.23 depends on `ls-types`, which is archived; the move to `gen-lsp-types` exists only as 0.24.0-rc.1;
  - concurrent handler execution can reorder `didChange` relative to other messages, which a document store must then guard against (open upstream issue);
  - its cancellation drops futures, which does not stop synchronous analysis; the compiler's analysis is synchronous, so cooperative cancellation is needed anyway, plus an async-to-sync bridge for every handler;
  - it brings `tokio`, `tower`, `futures` and `tracing` (41 new crates) and a `syn` 2 duplicate that needs a lint exception.
  It becomes the better choice if the server later needs substantial async I/O; `backseat-ide` stays independent of the transport, so a later switch is limited to `backseat-lsp`.
- **`async-lsp`**: ordered notifications and runtime independence are attractive, but it is tied to `lsp-types` 0.95 (two releases behind an upstream that stopped in 2024), declined the move to `gen-lsp-types`, has a single maintainer and the largest footprint (59 crates, `syn` and `bitflags` duplicates).
- **`lsp-server` with `lsp-types` 0.97**: three more crates than `gen-lsp-types` and the most widely used types crate, but unreleased since June 2024 with known type errors; rust-analyzer and `tower-lsp-server` have moved to `gen-lsp-types`.
- **Own transport and types**: the JSON-RPC framing is small, but the protocol types are large; maintaining them would duplicate generated code. Not justified.
- **UTF-16 only**: simplest, but discards the owner's preference and forces a conversion for clients that can use byte offsets directly.
- **UTF-8 and UTF-16 only, without UTF-32**: few clients offer UTF-32, but supporting it costs almost nothing because `backseat-base` columns are Unicode scalar values. Rejected by the owner's decision.
- **Rejecting unknown command-line flags such as `--stdio`**: stricter, but breaks editor clients that append it. Rejected by the owner's decision.
- **Incremental synchronization in Milestone 1**: needs range edits in the negotiated encoding and gains nothing without incremental reparsing.
- **TCP/socket transport or a standalone binary**: no editor integration needs them yet; `lsp-server` supports sockets if that changes.

## Consequences

- `backseat-lsp` (#86) depends on `lsp-server` and `gen-lsp-types` (and `serde_json`); 9 crates are added to `Cargo.lock`, with no duplicates and no async runtime.
- `backseat-lsp` writes its own dispatch for the handful of Milestone 1 messages (`initialize`, `initialized`, `shutdown`, `exit`, `didOpen`, `didChange`, `didClose`, `documentSymbol`) and answers unknown requests with `MethodNotFound`. Milestone 3a.2 adds `formatting` ([decision 0018 §4](0018-editor-integration.md#4-formatting)). This is more code than a trait-based framework, but it is explicit and easy to test with `Connection::memory()`.
- Both libraries are pre-1.0 and had several breaking releases in 2026, so updates may need small code changes. The LSP types stay confined to `backseat-lsp`, which keeps such changes local. `lsp-server` itself is independent of the types crate.
- `lsp-server` panics if its internal channel is closed while it sends during initialization (`unwrap` in `initialize_finish`). This only happens if the client disconnects mid-handshake; Backseat code itself stays free of panics.
- LSP also treats a lone `\r` as a line terminator, while `backseat-base` does not. Since [decision 0005](0005-milestone-1-grammar.md) makes every lone `\r` a lexical error, line numbers agree for every document without lexical errors. In a document that contains a lone `\r`, the editor counts one more line after each one. So that diagnostics still appear on the right characters, the position conversion in #86 counts a lone `\r` as a line break, as LSP does (owner decision); this conversion is confined to `backseat-lsp`.
- [Development §3](../architecture/development.md#3-technologies) lists the outcome as *Agreed*.
