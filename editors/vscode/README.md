# Backseat for Visual Studio Code

Language support for [Backseat](https://github.com/mgerhold/backseat) source files (`*.bs`). The extension starts the Backseat language server (`backseat lsp`), which shows syntax diagnostics and lists functions, extern declarations, classes, operators and precedence groups in the outline.

The extension is a preview. Its design is recorded in [decision 0018](https://github.com/mgerhold/backseat/blob/main/docs/decisions/0018-editor-integration.md), its changes in the [changelog](CHANGELOG.md).

## Installation

1. Install the extension "Backseat Language" (`mgerhold.backseat-language`) from the [Visual Studio Marketplace](https://marketplace.visualstudio.com/items?itemName=mgerhold.backseat-language) or, for VSCodium and other editors that use it, from [Open VSX](https://open-vsx.org/extension/mgerhold/backseat-language): search for "Backseat Language" in the Extensions view, or run `code --install-extension mgerhold.backseat-language`.
2. Install the `backseat` executable (see [Requirements](#requirements)). The extension does not include it.
3. If `backseat` is not on the `PATH` of VS Code, set `backseat.server.path` to its path (see [Settings](#settings)).

If the extension cannot find the executable, it shows an error message that names the path it tried and the setting `backseat.server.path`, with an **Open Settings** action.

## Features

- The language "Backseat" (ID `backseat`) for files ending in `.bs`, with line comments `//`, block comments `/* */`, the brackets `{}` and `()`, and auto-closing and surrounding pairs for them and for the token-sequence delimiters `` `{ `` and `` }` ``.
- Syntax diagnostics and document symbols (the outline) from the language server. A class is shown with its fields and static functions nested below it; an operator declaration is shown as `infix <>` or `prefix -`, a precedence group by its name with the detail "precedence group"; compile-time blocks, initializations (`init { … }`) and their registrations, anonymous classes, members injected by compile-time code, the prelude directive, imports, attributes and the `project` declaration are not listed. Exported declarations are listed like the others. A file named `project.bs` is checked and formatted as a project file, unless it lies below the `src/` directory of a project, where it is the module `project`.
- Formatting (**Format Document**) with the rules of `backseat fmt`, which sorts the imports of a file by their paths, after the prelude directive. The language server parses and formats each module with the operators of its project: its own, those it imports from other modules (read from open editors first, then from disk, also when they are not saved yet) and `core`'s prelude. A file in no project has its own operators and `core`'s.
- The core library `core`, which is built into the compiler, opens as the read-only document `backseat-core:/core.bs`, for example by go-to-definition on `I32`; the extension asks the language server for its text (the request `backseat/coreDocument`), and the outline lists its declarations.
- Syntax highlighting with a TextMate grammar (`syntaxes/backseat.tmLanguage.json`):
  - the keywords `function`, `class`, `comptime`, `init`, `let`, `unsafe`, `extern`, `import` and `export`, the reserved access keywords `public`, `private` and `protected`, the unit value `unit`, the return arrow `~>` and the path operator `::`; the module segments of a qualified name such as `shapes::Point` are not colored;
  - `project` in the declaration `project shapes_demo;` of `project.bs`: the grammar cannot see the file name, so it recognizes this shape at the start of a line in every file (elsewhere the language server reports the declaration as an error); `project` as an ordinary name, such as `function project()`, is not colored;
  - integer literals such as `42`, `1_000` and `0xff`;
  - line comments `//` and nesting block comments `/* */`;
  - the built-in types `I32`, `Unit`, `TokenSequence` and `Type`, the built-in functions `inject`, `on_class_complete` and `read_env` and the reflection intrinsics `field_count`, `field_name`, `same_type`, `FieldType` and `Memoize`;
  - `Self`, the enclosing class;
  - function names in declarations, such as `answer` in `function answer()`, also in extern declarations and classes, and class names in declarations, such as `Point` in `class Point`;
  - token sequences: the delimiters `` `{ `` and `` }` ``, and their contents as Backseat code, so nested token sequences are highlighted too;
  - splices `$(…)` inside token sequences, as embedded Backseat code with the delimiters `$(` and `)`; the `)` of a call inside the splice does not end it, an unclosed splice ends at the `` }` `` of its token sequence, and `$(` outside a token sequence or `$ (` with a space is not a splice;
  - bound names such as `#add_i32` and `#core::I32` inside token sequences, each one token; `#` outside a token sequence is not colored;
  - operators: every run of the characters `+ - * / % < > = & | ^ ~ :`, such as `<>`, `|>`, `==` or the `:` of a field, as the lexer reads it: a run ends where `//`, `/*`, `~>` or `::` begin, so `~~>` is `~` followed by the arrow `~>`;
  - operator declarations such as `export infix operator <> (Joining, left) = join;` and precedence declarations such as `precedence Joining above Additive below Multiplicative;` at the start of a line: the words `infix`, `prefix`, `postfix`, `operator`, `precedence`, `left`, `right`, `above` and `below` are keywords only there, and the group names are colored as type names; elsewhere, such as in `function infix()` or a field `precedence: I32;`, they are ordinary names;
  - `true` and `false`; `prelude` in the directive `prelude = false;` at the start of a line, and `operator` in an operator import such as `import digits::operator <>;`;
  - attributes such as `[[derive::add_fields]]` on a line of their own: the brackets, also with whitespace or comments between them, and the path.

  The grammar does not resolve names: a function that the program itself declares with a built-in name, such as `inject`, is still colored as a built-in. A declaration whose keyword and name are on different lines does not get the name's color.
- The command **Backseat: Restart Language Server** (`backseat.restartServer`), for example after rebuilding the compiler.
- The command **Backseat: Build and Run** (`backseat.buildAndRun`), which builds and runs the project of the active file, or the file alone, in a terminal (see below).

## Build and Run

**Backseat: Build and Run** is offered in the command palette and as a play button in the editor title bar while a Backseat file is open. It asks the language server for the project of the file (the request `backseat/project`), saves the files that `backseat run` reads, opens the terminal "Backseat" (or reuses it) and sends the command one would type there:

- **A module of a project** (a file in the `src/` folder of a directory with a `project.bs`, or `project.bs` itself): it saves every modified Backseat file below the project directory and runs the whole project in the project directory, whichever module is active, for example for `/home/u/shapes_demo/src/shapes.bs`:

  ```sh
  backseat run /home/u/shapes_demo
  ```

  The executable is written to `build/<name>` in the project directory.
- **A file in no project** (also a file inside a project directory but outside its `src/` folder, such as `tests/scratch.bs`): it saves the file and runs it alone in its folder, for example for `examples/hi.bs`:

  ```sh
  backseat run hi.bs
  ```

  The executable is written next to the source file.

`backseat run` builds like `backseat build` and then runs the program. The terminal shows the compiler's diagnostics, or else the program's output. `backseat` stands for the setting `backseat.server.path` (a relative path is resolved against the file's workspace folder, see [Settings](#settings)); it and the paths are quoted for the shell when needed (`backseat run 'my program.bs'`). When the terminal is reused, the command is preceded by `cd <folder> &&`, because the terminal may be in another folder. A file that was never saved cannot be built; the command then shows a message, as it does when no Backseat file is active, and when a file cannot be saved. The command line is written for a POSIX shell (Linux).

The command needs the language server, which knows the projects. If the server is not running or does not answer within 5 seconds, the command shows an error with a **Restart Language Server** action and runs nothing (the action restarts the server; run the command again afterwards). A `backseat` older than `backseat run` (before Milestone 3c.3) does not know the request; the command then shows ``This `backseat` (<path>) is too old for Build and Run; it needs `backseat run` `` with an **Open Settings** action, and runs nothing.

`backseat run` links for its default target `x86_64-unknown-linux-musl` with `ld.lld` and the musl C library. A `backseat` from the release archive brings both and needs nothing else. A `backseat` built from source with `cargo` needs `ld.lld` on the terminal's `PATH` and the variable `BACKSEAT_MUSL_DIR`, for example through the repository's development environment (`nix develop` or direnv), which provides both.

## Requirements

The extension needs the `backseat` executable, which it does not include. The simplest way is the release archive for x86-64 Linux: download it from the [releases page](https://github.com/mgerhold/backseat/releases), verify it with its `.sha256` file, unpack it and link its `bin/backseat` into a directory on the `PATH`, as the repository's [README](https://github.com/mgerhold/backseat#installation) shows. Or set `backseat.server.path` to the absolute path of the unpacked `bin/backseat`.

To build it from source instead, clone the [repository](https://github.com/mgerhold/backseat) and build and install it from the repository root inside the development environment (`nix develop` or direnv), which needs [Nix](https://nixos.org/download/) with flakes enabled:

```sh
git clone https://github.com/mgerhold/backseat.git
cd backseat
nix develop --command cargo install --path crates/backseat-cli
```

`cargo install` puts `backseat` into `~/.cargo/bin`. If that directory is not on the `PATH` of VS Code, set `backseat.server.path` to its absolute path, such as `/home/me/.cargo/bin/backseat` (`~` is not expanded).

Alternatively, build it with `cargo build` and point the setting `backseat.server.path` at `target/debug/backseat` (relative to the workspace folder of the repository) or at its absolute path.

## Building the extension from source

Instead of installing the published extension, it can be built and installed as a local `.vsix`. Inside the development environment, from `editors/vscode/`:

```sh
npm ci
npm run package
code --install-extension backseat-language-0.2.0.vsix
```

`npm run package` bundles the extension into the single file `dist/extension.js` and writes `backseat-language-<version>.vsix`. Instead of `code --install-extension`, the `.vsix` can also be installed with the command **Extensions: Install from VSIX…** in VS Code.

The other npm scripts are used during development:

| Script | Purpose |
| --- | --- |
| `npm run compile` | Type-checks and compiles the TypeScript sources in `src/` to `out/` with `tsc`, and bundles the extension with esbuild into `dist/extension.js`, with a source map |
| `npm run bundle` | Bundles the extension with esbuild into `dist/extension.js`, without type-checking; `-- --minify` minifies it, `-- --sourcemap` adds a source map |
| `npm run lint` | Runs ESLint |
| `npm test` | Compiles the sources, builds the minified bundle, runs the unit tests in `src/test/` with Node's test runner and the grammar tests in `src/test/grammar/` with `vscode-tmgrammar-test` |
| `npm run package` | Type-checks the sources, builds the minified bundle and packages the extension as a `.vsix`; the `.vsix` contains the bundle, not `out/` or `node_modules/` |

Releases are published by a workflow when a tag `vscode-v<version>` is pushed; the steps are described in the [development guide §8.5](https://github.com/mgerhold/backseat/blob/main/docs/architecture/development.md#85-releasing-the-vs-code-extension).

## Settings

| Setting | Default | Description |
| --- | --- | --- |
| `backseat.server.path` | `backseat` | The `backseat` executable. The extension starts the language server with `<path> lsp`, and **Build and Run** builds and runs with `<path> run`; the default is looked up on the `PATH`. A change restarts the language server. |

The path is used in one of three ways:

- An absolute path, such as `/home/me/.cargo/bin/backseat`, is used as it is.
- A name without a slash, such as the default `backseat`, is looked up on the `PATH`.
- Any other path, such as `target/debug/backseat`, is relative to the workspace folder: for **Build and Run** the workspace folder of the file, for the language server (one for the whole window) the first workspace folder. Without a workspace folder it is left as it is.

If the language server cannot be started, the extension shows an error message with the configured path and an **Open Settings** action. When the executable does not exist, the message says so: a name such as `backseat` was not found on the `PATH`, or the configured path does not exist. Otherwise the message names the reason.

## BrightScript and `.bs` files

The BrightScript extension also uses the file extension `.bs`. If both extensions are installed, choose the language for `.bs` files with `files.associations` in the settings:

```json
"files.associations": {
    "*.bs": "backseat"
}
```

## License

MIT, see [LICENSE](LICENSE).
