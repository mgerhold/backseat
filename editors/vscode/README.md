# Backseat for Visual Studio Code

Language support for [Backseat](https://github.com/mgerhold/backseat) source files (`*.bs`). The extension starts the Backseat language server (`backseat lsp`), which shows syntax diagnostics and lists functions and extern declarations in the outline.

The extension is distributed only as a local `.vsix` file for now; it is not published to the Visual Studio Marketplace. Its design is recorded in [decision 0018](https://github.com/mgerhold/backseat/blob/main/docs/decisions/0018-editor-integration.md).

## Features

- The language "Backseat" (ID `backseat`) for files ending in `.bs`, with line comments `//`, block comments `/* */`, the brackets `{}` and `()`, and auto-closing and surrounding pairs for them and for the token-sequence delimiters `` `{ `` and `` }` ``.
- Syntax diagnostics and document symbols (the outline) from the language server.
- Syntax highlighting with a TextMate grammar (`syntaxes/backseat.tmLanguage.json`):
  - the keywords `function`, `comptime`, `let`, `unsafe` and `extern`, the unit value `unit` and the return arrow `~>`;
  - integer literals such as `42`, `1_000` and `0xff`;
  - line comments `//` and nesting block comments `/* */`;
  - the built-in types `I32`, `Unit` and `TokenSequence` and the built-in functions `inject` and `read_env`;
  - function names in declarations, such as `answer` in `function answer()`, also in extern declarations;
  - token sequences: the delimiters `` `{ `` and `` }` ``, and their contents as Backseat code, so nested token sequences are highlighted too.

  The grammar does not resolve names: a function that the program itself declares with a built-in name, such as `inject`, is still colored as a built-in.
- The command **Backseat: Restart Language Server** (`backseat.restartServer`), for example after rebuilding the compiler.
- The command **Backseat: Build and Run** (`backseat.buildAndRun`), which builds the active file and runs the program in a terminal (see below).

## Build and Run

**Backseat: Build and Run** is offered in the command palette and as a play button in the editor title bar while a Backseat file is open. It saves the file, opens the terminal "Backseat" in the file's folder (or reuses it) and sends the commands one would type there, for example for `hi.bs`:

```sh
backseat build hi.bs && ./hi
```

The executable is written next to the source file. The terminal shows the compiler's diagnostics, or else the program's output. `backseat` stands for the setting `backseat.server.path` (a relative path is resolved against the file's workspace folder, see [Settings](#settings)); it and the file name are quoted for the shell when needed (`backseat build 'my program.bs' && './my program'`). When the terminal is reused, the commands are preceded by `cd <folder> &&`, because the terminal may be in another folder. A file that was never saved cannot be built; the command then shows a message, as it does when no Backseat file is active. The command line is written for a POSIX shell (Linux). Since `backseat build` links with `clang` and `ld.lld`, the terminal needs them on its `PATH`, for example through the repository's development environment (`nix develop` or direnv).

## Requirements

The extension needs the `backseat` executable. Build and install it from the repository root inside the development environment (`nix develop` or direnv):

```sh
cargo install --path crates/backseat-cli
```

Alternatively, build it with `cargo build` and point the setting `backseat.server.path` at `target/debug/backseat` (relative to the workspace folder of the repository) or at its absolute path.

## Building and installing

Inside the development environment, from `editors/vscode/`:

```sh
npm ci
npm run package
code --install-extension backseat-0.1.0.vsix
```

`npm run package` compiles the extension and writes `backseat-<version>.vsix`. Instead of `code --install-extension`, the `.vsix` can also be installed with the command **Extensions: Install from VSIX…** in VS Code.

The other npm scripts are used during development:

| Script | Purpose |
| --- | --- |
| `npm run compile` | Compiles the TypeScript sources in `src/` to `out/` |
| `npm run lint` | Runs ESLint |
| `npm test` | Compiles the sources, runs the unit tests in `src/test/` with Node's test runner and the grammar tests in `src/test/grammar/` with `vscode-tmgrammar-test` |
| `npm run package` | Compiles the sources and packages the extension as a `.vsix` |

## Settings

| Setting | Default | Description |
| --- | --- | --- |
| `backseat.server.path` | `backseat` | The `backseat` executable. The extension starts the language server with `<path> lsp` and builds with `<path> build`; the default is looked up on the `PATH`. A change restarts the language server. |

The path is used in one of three ways:

- An absolute path, such as `/home/me/.cargo/bin/backseat`, is used as it is.
- A name without a slash, such as the default `backseat`, is looked up on the `PATH`.
- Any other path, such as `target/debug/backseat`, is relative to the workspace folder: for **Build and Run** the workspace folder of the file, for the language server (one for the whole window) the first workspace folder. Without a workspace folder it is left as it is.

If the language server cannot be started, for example because the path is wrong, the extension shows an error message with the configured path and an **Open Settings** action.

## BrightScript and `.bs` files

The BrightScript extension also uses the file extension `.bs`. If both extensions are installed, choose the language for `.bs` files with `files.associations` in the settings:

```json
"files.associations": {
    "*.bs": "backseat"
}
```

## License

MIT, see [LICENSE](LICENSE).
