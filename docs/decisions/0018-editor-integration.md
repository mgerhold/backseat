# 0018 — Editor integration: a VS Code extension (Milestone 3a.2)

## Status

*Accepted* (approved by the project owner, 2026-12-21, [#276](https://github.com/mgerhold/backseat/issues/276)). The project owner decided to add the slice on 2026-12-21 and answered the questions of this record before drafting: the comments "Owner preferences (planning, 2026-12-21)" (the issue body) and "Owner preferences (design questions, 2026-12-21)" on #276. In the review of PR [#284](https://github.com/mgerhold/backseat/pull/284) (#276, comment "Owner preferences (review of PR #284, 2026-12-21)"), the owner accepted all proposed rules: the formatting service and its edit shape ([§4](#4-formatting)), the extension's libraries, commands and error handling ([§2](#2-the-extension), [§7](#7-binary-and-distribution)), the grammar tests ([§5](#5-syntax-highlighting)) and no end-to-end tests in CI ([§8](#8-environment-and-ci)). This record numbers those answers 1–9 in the order listed in [Overview](#overview). The column "Source" records where each rule comes from: "owner (n)" is answer n, "proposed" a rule proposed by this record and accepted by the owner with it.

This record amends the roadmap (§1 and a new section §5.1.2), [decision 0007](0007-lsp-library.md) (a new server capability), the [development guide](../architecture/development.md) (§2 repository layout, §3 technologies, §4 environment, §8 CI) and the [architecture](../architecture/architecture.md) (§12 shared tooling); see [§9](#9-amendments).

Amended 2026-12-22 ([#309](https://github.com/mgerhold/backseat/issues/309), approved by the project owner): [§7](#7-binary-and-distribution) names `npm run package` instead of `npx vsce package` as the packaging command of the README. The npm script runs `vsce package`, which compiles the extension first through the `vscode:prepublish` script.

Amended 2026-12-27 (by [decision 0028](0028-ide-semantic-services.md), [#395](https://github.com/mgerhold/backseat/issues/395), *accepted* 2026-12-27): "Backseat: Build and Run" ([§6](#6-build-and-run)) asks the language server for the project of the document (the request `backseat/project`) and sends `<backseat.server.path> run <project directory>` for a document of a project, or `<backseat.server.path> run <file name>` in the file's folder for a single file, instead of `build … && ./<stem>`; `backseat run` builds like `build` and runs the result. The extension gains no setting and no other command ([§2](#2-the-extension)); the new command lines get Node unit tests, and end-to-end tests stay out of CI ([§8](#8-environment-and-ci); [decision 0028 §14](0028-ide-semantic-services.md#14-backseat-run)–[§16](0028-ide-semantic-services.md#16-testing)).

Amended 2026-12-27 ([#277](https://github.com/mgerhold/backseat/issues/277), decided by the project owner): the extension is published, replacing "a local `.vsix` only" ([§7](#7-binary-and-distribution)). It is published as a preview, starting at version 0.1.0, to both the Visual Studio Marketplace and Open VSX under the publisher `mgerhold`, by the workflow `.github/workflows/release-vscode.yml` when a tag `vscode-v<version>` is pushed; the workflow runs the checks of the CI job "VS Code extension", checks that the tag matches the version of `package.json`, and publishes one `.vsix` with the repository secrets `VSCE_PAT` and `OVSX_PAT` and attaches it to a GitHub release. The extension's version is independent of the compiler's and its changes are recorded in `editors/vscode/CHANGELOG.md`. The `backseat` executable is still not bundled: users install it and set `backseat.server.path` if it is not on the `PATH`, and the error message says when the executable was not found. Bundled binaries come later with a compiler release ([#361](https://github.com/mgerhold/backseat/issues/361)). The release steps are in [development §8.5](../architecture/development.md#85-releasing-the-vs-code-extension).

Amended 2026-12-27 (by [decision 0030](0030-distributable-compiler.md), [#361](https://github.com/mgerhold/backseat/issues/361), *accepted* 2026-12-27): the compiler is released separately, as an archive `backseat-<version>-x86_64-unknown-linux-musl.tar.gz` with a `.sha256` file, by a workflow on tags `v<version>`; the archive contains a static `backseat`, a static `ld.lld` and the musl files ([§7](#7-binary-and-distribution); [decision 0030 §1](0030-distributable-compiler.md#1-platforms-and-format)–[§8](0030-distributable-compiler.md#8-releases)). The extension still does not bundle the compiler and `backseat.server.path` stays; a later task adds a command "Install compiler" that downloads the archive for the host, checks its SHA-256 and unpacks it into the extension's global storage ([decision 0030 §9](0030-distributable-compiler.md#9-the-extension-later)).

Amended 2026-12-27 ([#434](https://github.com/mgerhold/backseat/issues/434), decided by the project owner): the extension is bundled with esbuild into the single file `dist/extension.js`, which `main` names, replacing "No bundler" ([§2](#2-the-extension)) and the rejected alternative "A bundler (esbuild)": since the extension is published, `vsce` warns about its 247 files, most of them from `node_modules/`. `tsc` still type-checks the sources and compiles the unit tests to `out/`; the `.vsix` contains neither `out/` nor `node_modules/`.

## Context

Milestone 3a.1 made the first program with visible output possible: `backseat build examples/hi.bs && ./hi` prints `Hi`. The owner wants to write, format, build and run Backseat programs in an editor from now on (2026-12-21, #276).

What exists:

- `backseat lsp` speaks LSP over stdio with full document synchronization and negotiated position encodings ([decision 0007](0007-lsp-library.md)). It publishes syntax diagnostics and provides document symbols (functions and extern declarations, [decision 0017 §10](0017-first-output-slice.md#10-tooling)). It accepts the `--stdio` flag that VS Code's language client appends ([decision 0007 §4](0007-lsp-library.md#4-launch)).
- `backseat-fmt` formats a whole file and keeps erroneous parts verbatim ([decision 0008 §7](0008-formatting-rules.md#7-syntax-errors)); `backseat fmt` uses it on files.
- The development guide already plans the directory `editors/vscode/` (§2), lists VS Code as the *proposed* first editor integration (§3) and says Node.js and the extension's dependencies are added to the flake "when VS Code integration begins" (§4).

What is missing: VS Code starts a language server only through an extension, so today the server cannot be used from VS Code at all; there is no highlighting and no formatting from the editor.

**Out of scope** (owner 3, and this record): publishing to the VS Code Marketplace or Open VSX ([#277](https://github.com/mgerhold/backseat/issues/277)), bundled binaries, other editors, semantic tokens, hover, go-to-definition and other navigation (Milestone 3c), range formatting, a debugger, and Windows or macOS support (the only target is `x86_64-unknown-linux-gnu`).

## Decision

### Overview

| # | Question | Rule | Source |
| --- | --- | --- | --- |
| 1 | Roadmap | a new slice "Milestone 3a.2 — Editor integration" directly after 3a.1, as roadmap §5.1.2 | owner (1), proposed (section number, criteria) |
| 2 | Extension | a VS Code extension in `editors/vscode/`, written in TypeScript, that starts `backseat lsp` for `*.bs` | owner (1), proposed (language, libraries) |
| 3 | Language | the language ID `backseat` for `*.bs`; comments and brackets for the editor | owner (6), proposed (configuration details) |
| 4 | Formatting | the server answers `textDocument/formatting` with `backseat-fmt`; on demand only, no format-on-save default | owner (2, 8), proposed (service in `backseat-ide`, edit shape) |
| 5 | Highlighting | a static TextMate grammar; token-sequence contents highlighted as Backseat; built-in types and functions scoped separately | owner (2, 9), proposed (scopes) |
| 6 | Build and run | a command that saves, opens a terminal in the file's folder and runs `backseat build <file> && ./<name>` | owner (2, 7), proposed (command names) |
| 7 | Binary and distribution | the setting `backseat.server.path`, default `backseat` on the `PATH`; a local `.vsix` only | owner (3, 4), proposed (error handling) |
| 8 | Environment and CI | Node.js pinned in the flake, the npm lockfile committed; a CI job lints, tests, compiles and packages the extension | owner (5), proposed (job contents) |
| 9 | Amendments | the roadmap, decision 0007, the development guide and the architecture | proposed |

### 1. Roadmap placement

- **Name and position** (owner 1): "Milestone 3a.2 — Editor integration", directly after Milestone 3a.1 and before 3b. Milestones 3b and 3c keep their names.
- **Section** (proposed): roadmap **[§5.1.2](../architecture/roadmap.md#512-milestone-3a2--editor-integration)**, after §5.1.1, following the numbering of [decision 0017 §1](0017-first-output-slice.md#1-roadmap-placement); §5.2 and §5.3 keep their numbers. The note at the start of §5 names this slice as tooling, not metaprogramming.
- **§1** gets a row "3a.2 | Editor integration | Using the language from an editor" between 3a.1 and 3b.
- **Acceptance criteria** (proposed):
  1. The extension is built and packaged as a `.vsix` from `editors/vscode/` inside the Nix environment, installs into VS Code and starts `backseat lsp` when a `*.bs` file is opened.
  2. Syntax diagnostics and document symbols of `examples/hi.bs` and of a file with a syntax error appear in VS Code.
  3. "Format Document" formats a `*.bs` file through the server with the result of `backseat fmt`, also when the file has syntax errors (verbatim regions); a formatted file yields no edit.
  4. Keywords, literals, comments, built-in names and the contents of token sequences are highlighted; grammar tests cover every scope of [§5](#5-syntax-highlighting).
  5. The command "Backseat: Build and Run" prints `Hi` for `examples/hi.bs` in a VS Code terminal.
  6. A missing or wrong `backseat.server.path` produces an error message in VS Code, not a silent failure.
  7. CI lints, tests, compiles and packages the extension on every pull request.

### 2. The extension

- **Location** (owner 1, development §2): `editors/vscode/`, a self-contained npm package with `package.json`, `package-lock.json`, `tsconfig.json`, the sources in `src/`, the grammar in `syntaxes/` and a `README.md` with the install steps.
- **Language and libraries** (proposed): TypeScript, compiled with `tsc`; [`vscode-languageclient`](https://www.npmjs.com/package/vscode-languageclient) for the LSP connection, which is the standard client library and already the client that decision 0007 tested against; `@vscode/vsce` for packaging; ESLint with the TypeScript rules for linting. No bundler: the extension has a few small files and one runtime dependency.
- **Activation** (proposed): `onLanguage:backseat`. The client starts `<backseat.server.path> lsp` with the stdio transport (the client appends `--stdio`, which the server ignores).
- **Commands** (proposed): "Backseat: Build and Run" (`backseat.buildAndRun`, [§6](#6-build-and-run)) and "Backseat: Restart Language Server" (`backseat.restartServer`), which restarts the client, for example after rebuilding the compiler.
- **Version** (proposed): `0.1.0`, the same as the workspace's crates at the time; the extension is versioned by hand until publishing ([#277](https://github.com/mgerhold/backseat/issues/277)) decides a release process.

### 3. Language registration

- **Language ID** (owner 6): `backseat`, for the extension `.bs`, with the alias "Backseat".
- **BrightScript** (owner 6): the BrightScript extension also claims `.bs`. There is no workaround in the extension; when both are installed, the user decides with `files.associations`. The README of the extension says so.
- **Language configuration** (proposed): line comments `//`, block comments `/* */`; brackets `{}` and `()`; auto-closing and surrounding pairs for `{}`, `()` and the token-sequence delimiters `` `{ `` and `` }` ``. No indentation rules beyond the editor's defaults: indentation is the formatter's job.

### 4. Formatting

- **Server capability** (owner 2): the server announces `documentFormattingProvider` and answers `textDocument/formatting` for an open document.
- **Layering** (proposed, development §2.2: "IDE services consume source and semantic APIs. The LSP layer adapts those services to the protocol"): `backseat-ide` gains a formatting service over its document store that calls `backseat-fmt`, so `backseat-ide` depends on `backseat-fmt`; `backseat-lsp` only converts the result into protocol edits. Both stay buildable without LLVM.
- **Edit shape** (proposed): one `TextEdit` that replaces the whole document when the formatted text differs, and an empty list when it does not. The formatter works on whole files ([decision 0008](0008-formatting-rules.md)); a minimal diff adds code without changing what the user sees after formatting.
- **Options** (proposed): the request's `FormattingOptions` (tab size, spaces) are ignored. There is one style, fixed by decision 0008, exactly as for `backseat fmt`.
- **Syntax errors** (proposed): a document with syntax errors is formatted like by `backseat fmt`: erroneous parts stay verbatim (decision 0008 §7).
- **Errors** (proposed): a document too large for the formatter (`TextTooLargeError`) is answered with a protocol error that names the reason; the document is not changed.
- **Format on save** (owner 8): the extension sets no default. Formatting runs on demand ("Format Document", Shift+Alt+F); users who want it on save set `editor.formatOnSave` for `[backseat]` themselves.
- **Range formatting** is not supported: the formatter has no notion of a partial file.

### 5. Syntax highlighting

- **Mechanism** (owner 2): a static TextMate grammar `syntaxes/backseat.tmLanguage.json` with the scope name `source.backseat`. Semantic tokens from the server are a later alternative ([Alternatives](#alternatives)).
- **Scopes** (owner 9 for token sequences and built-ins; proposed for the scope names, which follow the TextMate conventions that VS Code themes color):

  | Element | Example | Scope |
  | --- | --- | --- |
  | Keywords | `function`, `comptime`, `let`, `unsafe`, `extern` | `keyword.other.backseat`, `storage.type.function.backseat` for `function` |
  | The unit value | `unit` | `constant.language.unit.backseat` |
  | Integer literals | `42` | `constant.numeric.integer.backseat` |
  | Comments | `// …`, `/* … */` | `comment.line.double-slash.backseat`, `comment.block.backseat` |
  | Return arrow | `~>` | `keyword.operator.arrow.backseat` |
  | Built-in types | `I32`, `Unit`, `TokenSequence` | `support.type.builtin.backseat` |
  | Built-in functions | `inject`, `read_env` | `support.function.builtin.backseat` |
  | Function names in declarations | `answer` in `function answer()` | `entity.name.function.backseat` |
  | Token-sequence delimiters | `` `{ `` and `` }` `` | `punctuation.section.embedded.begin.backseat`, `…end.backseat` |
  | Token-sequence contents | `` `{ function answer() ~> I32 { 42 } }` `` | `meta.embedded.token-sequence.backseat`, containing the Backseat rules |

- **Token sequences** (owner 9): the contents between the delimiters are highlighted with the rules of the language itself (an `include` of `$self`), since they are Backseat tokens; nested token sequences nest.
- **Built-in names** (owner 9): the lists are the built-in scope of the compiler at the time of the slice: the types `I32`, `Unit` and `TokenSequence` and the intrinsics `read_env` ([decision 0015](0015-capability-gate.md)) and `inject` ([decision 0016](0016-token-sequences-and-inject.md)). A user function that shadows a built-in name is still colored as a built-in; the grammar cannot resolve names. Semantic tokens would fix this later.
- **Tests** (proposed): grammar tests with [`vscode-tmgrammar-test`](https://www.npmjs.com/package/vscode-tmgrammar-test) cover every scope of the table, including nested token sequences and a comment inside a token sequence.

### 6. Build and run

- **Behavior** (owner 7): the command saves the active `*.bs` file, opens (or reuses) a terminal named "Backseat" in the file's folder and sends `<backseat.server.path> build <file name> && ./<stem>`, so the executable lands next to the source exactly as when the user types the command. The terminal shows the compiler's diagnostics and the program's output.

  *Accepted 2026-12-27* ([decision 0028 §15](0028-ide-semantic-services.md#15-the-vs-code-extension)): the command calls `backseat run`, with the project directory for a document of a project, as the server reports it.
- **Quoting** (proposed): the file name and the binary path are quoted for the shell, so names with spaces work.
- **Availability** (proposed): the command is offered in the command palette and the editor title bar for `backseat` files only. Without an active `*.bs` file it shows an information message.

### 7. Binary and distribution

- **Setting** (owner 4): `backseat.server.path`, a string, default `backseat` (looked up on the `PATH`, e.g. after `cargo install --path crates/backseat-cli` or inside the Nix shell). The same path is used for the language server and for "Build and Run". A change of the setting restarts the client (proposed).
- **Missing binary** (proposed): if the server cannot be started, the extension shows an error message with the configured path and an "Open Settings" action, instead of failing silently.
- **Distribution** (owner 3): a local `.vsix` only. The README describes `npm ci`, `npm run package` and `code --install-extension backseat-<version>.vsix`. Publishing is [#277](https://github.com/mgerhold/backseat/issues/277). *Superseded 2026-12-27* ([#277](https://github.com/mgerhold/backseat/issues/277), see the amendment under [Status](#status)): the extension is published as a preview to the Visual Studio Marketplace and Open VSX by a tag-triggered workflow; the local `.vsix` remains possible.

  *Amended 2026-12-27 (by [decision 0030 §9](0030-distributable-compiler.md#9-the-extension-later), #361, accepted 2026-12-27):* "bundled binaries come later with a compiler release" is decided: the compiler is released as its own archive, not inside the `.vsix`; `backseat.server.path` stays, and a later "Install compiler" command downloads, verifies and unpacks the archive.

### 8. Environment and CI

- **Nix** (owner 5, development §4): the flake pins Node.js (the current LTS release in the pinned nixpkgs) and npm; `editors/vscode/package-lock.json` pins every npm dependency. `npm ci` is the only install command used, also in CI.
- **CI** (owner 5, proposed contents): a new job "VS Code extension" in `.github/workflows/ci.yml` runs, inside `nix develop`, `npm ci`, the linter, the grammar tests, `tsc` and `vsce package`. The owner adds it to the required checks of the ruleset on `main`, and `AGENTS.md` §6 and §7 list it.
- **Rust tests** (proposed): the formatting service has tests in `backseat-ide`, and the protocol mapping a test in `backseat-lsp/tests/server.rs`, like the existing document symbols.
- **No end-to-end VS Code tests** (proposed): running VS Code in CI (`@vscode/test-electron`) needs a display server and a downloaded editor, which is out of proportion for a thin client. The acceptance criteria that need VS Code are validated by hand in the milestone's validation task and recorded as evidence.

### 9. Amendments

- **Roadmap:** §1 gets the 3a.2 row; a new §5.1.2 with the deliverables, the acceptance criteria of [§1](#1-roadmap-placement) and the exclusions of [Context](#context).
- **[Decision 0007](0007-lsp-library.md):** the server announces `documentFormattingProvider` ([§4](#4-formatting)); a note points to this record.
- **Development guide:** §2 marks `editors/vscode/` as existing; §2.2 or the crate table notes that `backseat-ide` depends on `backseat-fmt`; §3 changes "First editor integration | VS Code | Proposed" to agreed and adds TypeScript, `vscode-languageclient`, `vsce` and the grammar test tool; §4 lists Node.js; §8 describes the new CI job.
- **Architecture §12:** formatting is offered through the language server as well as the CLI.

## Alternatives

- **Semantic tokens instead of a TextMate grammar.** They would color names by what they resolve to, so a shadowed built-in would look like a user function. They need a server feature with name resolution in `backseat-ide`, which today has only syntax; a grammar works without the server and colors files before the server starts. Rejected for this slice (owner 2: "TextMate grammar"); semantic tokens can be added on top later.
- **Token sequences as one string-like literal.** Simpler, but hides the structure of injected code (owner 9).
- **Format on save by default.** Matches the idea of one style, but changes files on save without the user's choice (owner 8).
- **A temporary directory for "Build and Run".** Keeps the folder clean but hides where the executable is (owner 7).
- **Bundled binaries or publishing now.** Needs release builds and a publisher account, out of proportion for the current stage (owner 3, 4; [#277](https://github.com/mgerhold/backseat/issues/277)).
- **A minimal diff instead of one whole-document edit.** Smaller edits keep the cursor and folding more stable in some editors, but VS Code already keeps them for a whole-document replacement, and a diff algorithm is code without a visible benefit now.
- **A bundler (esbuild) for the extension.** Recommended by VS Code for published extensions with many dependencies; with one runtime dependency and a local `.vsix`, `tsc` is enough.
- **End-to-end tests in VS Code.** See [§8](#8-environment-and-ci).

## Consequences

- The project gets a second toolchain (Node.js, npm, TypeScript) and a CI job that must keep passing; npm dependencies need occasional updates through the lockfile.
- `backseat-ide` depends on `backseat-fmt`. Both build without LLVM, so the boundary of development §2.2 holds.
- New syntax in later milestones must be added to the TextMate grammar and its tests; the validation task of each milestone checks this.
- Proposed tasks, in dependency order:
  1. **Formatting in the language server:** the service in `backseat-ide`, the capability and request in `backseat-lsp`, tests, decision 0007 note.
  2. **Extension skeleton and environment:** Node.js in the flake, `editors/vscode/` with the language registration, the client, the setting and its error handling, the restart command, the README; packaging as `.vsix`.
  3. **Syntax highlighting:** the grammar and its tests. Depends on 2.
  4. **Build and Run:** the command. Depends on 2.
  5. **CI job:** lint, grammar tests, compile and package; `AGENTS.md` and development §8. Depends on 2; covers 3 once merged.
  6. **Validation:** documentation (README, development guide, roadmap status), the manual checks in VS Code and the evidence on the epic. Depends on 1–5.
