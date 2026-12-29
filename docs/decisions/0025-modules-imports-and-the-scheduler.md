# 0025 — Modules, imports, the project file, visibility and the scheduler (Milestone 3c.1)

## Status

*Accepted* (approved by the project owner as a whole on 2026-12-27, [#371](https://github.com/mgerhold/backseat/issues/371); drafted 2026-12-25 for #371). This is the first topic record of [decision 0024](0024-milestone-3c-plan.md) ([§17](0024-milestone-3c-plan.md#17-topic-records), item 1); its rules are what sub-slice 3c.1 implements. Decision 0024 and the owner's answers on [#364](https://github.com/mgerhold/backseat/issues/364) are binding and are not decided again here. The project owner answered the 28 questions of this record before drafting, in seven rounds on #371 (2026-12-25): the issue body holds round 1 (Q1–Q4), and the comments "Owner decisions, round 2" to "round 7" hold Q5–Q28. The column "Source" in the overview records where each rule comes from: "owner (Qn)" is answer Qn on #371; "0024 §n" is a rule of decision 0024, restated so that this record is complete; "owner (R8.n)" and "owner (R9.n)" are the answers of the review rounds below. The six questions that the draft left open (PR [#372](https://github.com/mgerhold/backseat/pull/372)) were answered by the owner on #371 ([comment of 2026-12-26](https://github.com/mgerhold/backseat/issues/371#issuecomment-8090256474)); these answers are cited as "owner (R8.n)", answer n of that eighth round. In that round the owner also decided, on #371 (2026-12-25), how copies of a literal from another module are named ([§10](#10-names-of-units-and-created-types)). In a ninth round ([comment of 2026-12-26, round 9](https://github.com/mgerhold/backseat/issues/371#issuecomment-8095682440)) the owner reviewed every rule that the draft proposed and accepted them, changing three: `project` is only a contextual keyword (R9.1), a qualified path to one's own module is not checked for `export` (R9.11), and `export function main` in `src/main.bs` is the new code `E0071` (R9.12). These are cited as "owner (R9.n)", item n of that comment; "owner (R9)" marks a detail that no item names, accepted with the rest. With the approval of the record as a whole ([comment of 2026-12-27](https://github.com/mgerhold/backseat/issues/371#issuecomment-8105279100)) the owner settled the two points that round 9 had left to the record: `E0071` applies in single-file mode too, and `src/project.bs` is a valid module while a nested project's `project y;` is `E0063`; these answers are cited as "owner (R10)". The code numbers `E0062`–`E0071` are fixed by this record; message wordings are initial wordings, as in earlier records. All spellings are provisional unless a rule says otherwise (#364).

This record amends [decision 0024](0024-milestone-3c-plan.md) (§2, §3, §14: the project file is `project.bs` and the modules live in `src/`), [decision 0002](0002-test-fixture-conventions.md) (§1, §3: multi-file fixtures), [decision 0005](0005-milestone-1-grammar.md) (§4: keywords), [decision 0006](0006-entry-point-and-linking.md) (§2, §3, §5, §8: the entry point, symbols, the module name and the output of a project), [decision 0008](0008-formatting-rules.md) (imports, `export`, `project.bs`), [decision 0010](0010-interpreter-and-host-interface.md) (§5, §7: unit names and the cycle across modules), [decision 0011](0011-execution-policy.md) (§1: the nesting limit across modules), [decision 0014](0014-transactions-and-compile-time-blocks.md) (§3, §4: nested constructions and cancellation), [decision 0016](0016-token-sequences-and-inject.md) (§8: kept diagnostics within a module), [decision 0020](0020-classes-and-type-values.md) (§4, §8, §11: symbols, paths and printed names), [decision 0022](0022-factories-and-identity.md) (§9: names and order across modules), the [language design record](../language/language-design-decisions.md) (§17) and the [roadmap](../architecture/roadmap.md) (§5.3.1); see [§20](#20-amendments). Each amended document gets a dated note (2026-12-25, *proposed*) that links this record.

Amended 2026-12-27 (by [decision 0026](0026-initialization-hooks-and-edit-ownership.md), [#377](https://github.com/mgerhold/backseat/issues/377), *accepted* 2026-12-27): `init` becomes a keyword ([§1](#1-the-project-file)); hook runs are units named `<class>::hook@L:C`, qualified like other units (`shapes::Point::hook@6:5`, [§10](#10-names-of-units-and-created-types)); the walk raises the event "class complete" at the end of each class and runs its hooks, a handler of another module is a request into it, and a cycle through a hook run names its unit in the chain ([§14](#14-the-scheduler)); `dump ast` shows `init` and hook runs ([§17](#17-dumps)); `init` follows the imports with one blank line ([§18](#18-formatting)); see [decision 0026 §1](0026-initialization-hooks-and-edit-ownership.md#1-the-initialization), [§7](0026-initialization-hooks-and-edit-ownership.md#7-hook-runs), [§9](0026-initialization-hooks-and-edit-ownership.md#9-names-and-reports-of-hook-runs), [§14](0026-initialization-hooks-and-edit-ownership.md#14-dumps), [§15](0026-initialization-hooks-and-edit-ownership.md#15-formatting-and-editor).

Amended 2026-12-27 (by [decision 0027](0027-dependency-tracking-and-invalidation.md), [#382](https://github.com/mgerhold/backseat/issues/382), *accepted* 2026-12-27): in [§14](#14-the-scheduler) (R9.18), "derived results memoized in either are discarded when that transaction ends" applies only to context-dependent results; other results are discarded only when a key they read changes. Reading a Finalized module records no dependency, and a nested construction's injections and commits invalidate nothing of the requester's work in progress ([decision 0027 §6](0027-dependency-tracking-and-invalidation.md#6-context-dependent-results), [§8](0027-dependency-tracking-and-invalidation.md#8-across-modules)).

Amended 2026-12-27 (by [decision 0028](0028-ide-semantic-services.md), [#395](https://github.com/mgerhold/backseat/issues/395), *accepted* 2026-12-27): project loading ([§11](#11-the-database-the-ast-and-the-driver)), the parse of `project.bs`, the walk of `src/`, the module-name checks, `E0062`–`E0064`, the lowering of all modules and the in-memory constructor, lives in a new crate without LLVM, provisionally `backseat-project`, which the driver and the language server use (owner Q17 on #395, applied by [#388](https://github.com/mgerhold/backseat/issues/388) in 3c.1); the database gets no per-file setters in 3c. In the language server ([§19](#19-editor)), a document belongs to the nearest ancestor directory with `project.bs` whose `src/` contains it; a document inside a project directory but outside `src/` gets syntax diagnostics only, and documents outside every project directory are single files. The import help of [§7](#7-paths-and-name-lookup) (R9.7) carries a structured suggested edit per exporting module, which the server offers as a quick fix ([decision 0028 §1](0028-ide-semantic-services.md#1-projects-and-documents), [§2](0028-ide-semantic-services.md#2-project-loading), [§10](0028-ide-semantic-services.md#10-quick-fixes-that-add-imports)).

Amended 2026-12-29 (by [decision 0031](0031-milestone-4-plan.md), [#475](https://github.com/mgerhold/backseat/issues/475), *accepted* 2026-12-29): `core` is a reserved top-level module name (`src/core.bs` is `E0064`, an invalid module name) and a top-level module in both modes, so the first-segment rule and `E0068` (an ambiguous first segment) apply to it in a single file as well ([§4](#4-module-names), [§7](#7-paths-and-name-lookup); [decision 0031 §6](0031-milestone-4-plan.md#6-the-core-library)). The other rules of this record stay valid.

Amended 2026-12-29 (by [decision 0033](0033-core-library-and-prelude.md), [#478](https://github.com/mgerhold/backseat/issues/478), *accepted* 2026-12-29): `intrinsic` is a reserved module name like `core` ([§4](#4-module-names)); operators are imported with `import path::operator <symbol>;`, which brings every exported fixity, and conflicting operator imports are `E0004`; prelude names rank below imports and declarations ([§6](#6-imports)); prelude names are built-in names of the first-segment rule, and the imports help of `E0005`/`E0006` names `core`'s exports, also in a single file ([§7](#7-paths-and-name-lookup)); `core`'s functions are qualified `core::…` in both modes ([§9](#9-symbols-and-code-generation)); a name reached through the prelude prints plain, a shadowed `core` name or one reached after `prelude = false;` with its path ([§10](#10-names-of-units-and-created-types)); `core`'s file is in every source map as `<core>/core.bs` ([§11](#11-the-database-the-ast-and-the-driver)); dumps of tokens, CST and AST show only the program's modules, and BIR and LLVM IR only `main` and the functions it reaches at runtime ([§17](#17-dumps)); the prelude directive comes before the imports in the formatter ([§18](#18-formatting)); see [decision 0033 §9](0033-core-library-and-prelude.md#9-names-from-the-prelude)–[decision 0033 §15](0033-core-library-and-prelude.md#15-formatting-and-editor).

## Context

Decision 0024 fixes the scope of Milestone 3c.1: every file is a module below a project file ([§2](0024-milestone-3c-plan.md#2-modules-and-files), [§3](0024-milestone-3c-plan.md#3-the-project-file-and-single-file-mode)); single-name imports and qualified paths absolute from the root, `export` on functions, classes and extern functions, imports resolved against written exports ([§4](0024-milestone-3c-plan.md#4-imports-exports-and-paths)); every module may import every other module, with no member access control ([§5](0024-milestone-3c-plan.md#5-visibility-and-member-access)); one LLVM module with module-qualified internal symbols ([§6](0024-milestone-3c-plan.md#6-symbols-and-code-generation)); finalize on demand, the cycle diagnostic with its chain and a fixed order ([§7](0024-milestone-3c-plan.md#7-cross-module-construction)). Its acceptance criterion is **C8**: "Legal circular imports are accepted in the supported subset; an actual circular compile-time dependency produces a diagnostic with the dependency chain."

Decision 0024 §17 lists what this record decides: the project file; the hierarchy below the root; the entry point; imports and paths; exports; symbols; the database input and the driver API; multi-file fixtures; the scheduler; dumps and formatting.

**Already settled by decision 0024** (accepted with it, so restated here as decided, although §17 lists some of them as open): imports come before the declarations of a file ([§4](0024-milestone-3c-plan.md#4-imports-exports-and-paths)); `export` in a single file is accepted without effect, and `export` on a block, an `init`, a member or in injected code is `E0023`; globs, aliases, relative paths and re-exports are `E0023`; one program store holds every module ([§16](0024-milestone-3c-plan.md#16-conflicts-with-existing-decisions)); modules are constructed in the order of their module paths ([§7](0024-milestone-3c-plan.md#7-cross-module-construction)); the cycle diagnostic is `E0041`, extended; kept diagnostics ("move that block", decision 0016 §8) apply within a module only; in single-file mode symbols stay as today.

**What the code assumes today** (single file throughout): `Compilation::load` reads one file and `Compilation` holds one `FileId` and one `Parse`; `Database::new` and `set_input` take one text, one `Ast` and its syntax diagnostics; `Ast` has one file root (`root_provenance`, `items`); code generation finds the entry point by the BIR name `main` (`find_main`), names the LLVM module after the source file (decision 0006 §5) and treats a renamed symbol as an internal error (`check_name`); the CLI takes exactly one `.bs` file for `check`, `build` and `dump`; the fixture harness pairs one `.bs` file with one `.toml` and pins diagnostics by line and column in that file. Unit names (`comptime@5:1`) and created-type names (`class@2:5#1`) are unique only within one file. [§11](#11-the-database-the-ast-and-the-driver), [§9](#9-symbols-and-code-generation) and [§16](#16-multi-file-fixtures) describe the changes at the level of a decision; the implementing tasks choose the code.

**Conflicts with earlier records that this record resolves:** decision 0002 §1 requires kebab-case fixture names, while module files must be identifiers (resolved by owner Q21, [§16](#16-multi-file-fixtures)); decision 0020 §8 makes every uncalled path `E0023`, while qualified names may stand anywhere (owner Q10, [§7](#7-paths-and-name-lookup)); decision 0006 §2 labels `E0001` at the end of "the file", which a project without `src/main.bs` does not have ([§5](#5-the-entry-point)); decision 0006 §3 and decision 0020 §4 give plain symbol names, which collide across modules (owner Q15, Q16, [§9](#9-symbols-and-code-generation)); unit and created-type names collide across modules (owner Q17, [§10](#10-names-of-units-and-created-types)); decision 0024 §3 left the project file's name and format open and assumed the modules directly below it (owner Q1, Q3, [§1](#1-the-project-file)).

Guiding principle, as in decisions 0005, 0009, 0013, 0017, 0019 and 0024: **accept the smallest set of programs that runs the companion fixtures of 3c.1, and reject everything else.** A form rejected now can be given a meaning later without breaking any program that compiles today.

## Decision

### Overview

| # | Question | Rule | Source |
| --- | --- | --- | --- |
| 1 | The project file | `project.bs`, written in Backseat, holding exactly `project <name>;`; the name names the executable, the LLVM module and the error summary; parsed by the existing lexer and parser; `project` is a contextual keyword | owner (Q1, Q2, R8.4, R9.1, R9.2) |
| 2 | Selecting the mode | by the kind of the argument: a `.bs` file is single-file mode, a directory or a `project.bs` a project; without an argument only the current directory is checked; no search of parent directories; a project's executable goes to `build/<name>` in the project directory, a single file's next to the source | owner (Q4, R8.6, R9) |
| 3 | The module tree | the modules live in `src/`; a recursive walk in sorted order; names starting with `.` skipped, only `.bs` counts, symbolic links not followed; a file and a directory of one name are both allowed | owner (Q3, Q5, Q6, R9.3, R9) |
| 4 | Module names | every path component is a lowercase identifier in NFC that is not a keyword; `self`, `this` and `super` are reserved; otherwise the new code `E0064`, without location, names the file | owner (Q7, R8.2, R8.5, R9) |
| 5 | The entry point | `function main` of the module `main` (`src/main.bs`); a `main` elsewhere is an ordinary function; a missing `src/main.bs` or a `main.bs` without `main` is `E0001`; `export function main` is `E0071`, in single files too | owner (Q8, R9.4, R9.12, R10) |
| 6 | Imports | `import a::b::Name;` before the first declaration; only module-level declarations; conflicts and duplicates `E0004`; unused imports silent; an import in single-file mode `E0065` | owner (Q11, Q12, R9.5, R9.6, R9.8), 0024 §3, §4 |
| 7 | Paths and name lookup | a qualified name may stand wherever a plain name may; its first segment is looked up among the file's names and the top-level modules, and both matching is the ambiguity error `E0068`; a missing module or declaration `E0066`; a declaration without `export` `E0067` | owner (Q9, Q10, R9.6, R9.7, R9.11), 0024 §4, §5 |
| 8 | Exports and exposed types | `export` comes first, before every declaration form; a field of an exported class whose type is a class that is not exported is `E0069` | owner (Q13, Q14, R9.10, R9.12), 0024 §4, §5 |
| 9 | Symbols and code generation | in projects every internal symbol is the module path, `::` and the existing name (`@"census::count"`, `@"main::helper"`); `main` stays `backseat.main`; extern functions of one C name with one signature are merged, different signatures `E0070`; single-file symbols unchanged | owner (Q15, Q16, R9.13) |
| 10 | Names of units and created types | qualified by the module path in projects (`a::comptime@5:1`, `b::class@2:5#1`), copies of a literal by the module of the literal's file; `#n` per module and source position; the fixed order is module-path order, then position | owner (Q17; #371, 2026-12-25: copies; R9.14) |
| 11 | Database, AST and driver | one program store with one root per module; the input is the whole project, replaced as a whole; `Compilation::load_project` and an in-memory constructor; unreadable files fail the load with `E0027`/`E0028` | owner (Q18, Q19, R9) |
| 12 | Diagnostics across files | ordered by module path, then source position; a syntax error in one module does not stop the others | owner (Q20, R9.15) |
| 13 | Module-path order | segment by segment, by Unicode scalar values, a parent before its children (`a` < `a::b` < `a_c` < `b`) | 0024 §7, owner (R9.15) |
| 14 | The scheduler | NotStarted → Processing → Finalized; modules constructed in module-path order or on demand; a request is anything beyond names and class identity; the requested module is constructed inside the host call, in its own transactions, under the shared nesting limit; a request into a module that is Processing is a cycle (`E0041`, extended); a failed block counts as finished; every module is constructed | owner (Q22–Q26, R9.16–R9.18), 0024 §7 |
| 15 | The cycle diagnostic | one `E0041` per cycle; primary label on the request of the unit first in module-path order, then source order; one secondary label per other request; the note alternates units and modules | owner (Q23, R9.19) |
| 16 | Multi-file fixtures | a directory with `project.bs` and `src/`, plus a sibling `.toml` of the same stem; every expected diagnostic has a `file` key | owner (Q21, R9.20) |
| 17 | Dumps | `tokens`, `cst` and `ast` print every module in module-path order after a heading; `bir` and `llvm-ir` one program with qualified names | owner (Q27, R9) |
| 18 | Formatting | imports sorted by path, one per line, no blank line between them, one after the last; `export` on the declaration's line; `fmt` on a project formats `project.bs` and every module | owner (Q28, R9.21, R9.22) |
| 19 | Editor | `import` and `export` in the TextMate grammar, `project` only in `project.bs`; imports are not document symbols; a document named `project.bs` is parsed as a project file | owner (R9.23) |
| 20 | Amendments | decisions 0024, 0002, 0005, 0006, 0008, 0010, 0011, 0014, 0016, 0020, 0022; design record §17; roadmap §5.3.1 | owner (Q1, Q3, Q8, Q15, Q17, Q21, Q28, R8.6, R9) |

### 1. The project file

- **Name and format** (owner Q1): the project file is **`project.bs`**, written in Backseat. In 3c it contains **exactly one declaration**, `project <name>;`, whose name is an identifier, for example `project shapes_demo;`. Anything else in the file is an error. It is read with the existing lexer and parser, so comments and whitespace follow decision 0005 §1–§2, and it can later grow into compile-time configuration. TOML (`backseat.toml`) and an empty marker file were rejected (owner Q1).
- **Contents** (owner Q2): **only the required name.** It names the **executable** (the default output, [§2](#2-selecting-the-mode)), the **LLVM module** ([§9](#9-symbols-and-code-generation)) and the **error summary** (``could not compile `shapes_demo` due to 2 errors``).
- **Not a module** (owner Q3): the project file is not part of the module tree; the modules live in `src/` ([§3](#3-the-module-tree)). `root/project.bs` with `root/src/shapes.bs` is a project whose module `shapes` is `root/src/shapes.bs`.
- **Keywords** (owner R9.1): `import` and `export` become keywords ([Grammar](#grammar)); `init` is decided by record 0026. A file whose function or class is named `import` or `export` stops compiling; no program or fixture of the repository uses these names. **`project` is only a contextual keyword:** it is recognized as the project declaration in `project.bs` and is an ordinary identifier elsewhere, so `function project() ~> I32 { 0 }` stays valid.
- **Parsing** (owner R9.2): `project.bs` is parsed with an entry of the parser for project files, which accepts `project IDENT ;` surrounded by comments and whitespace.
  - A token-level error (a missing name or `;`, `project shapes-demo;`) is the existing `E0021`, ``expected `;`, found `-` ``.
  - A missing `project` declaration, a second one and any other declaration or token in the file are the new code **`E0063`** ([§21](#21-diagnostics)). Without a valid declaration the project has no name: the error summary names the project directory instead, and `build` stops after the diagnostics.
  - A `project` declaration anywhere else (a module, a single file, injected code) is `E0063` as well, ``a `project` declaration is only allowed in `project.bs` `` (owner R9.1): at the top level of a file, the identifier `project` followed by an identifier and `;` is recognized by this shape, although `project` is no keyword there.
- **The name's convention** (owner R8.4): the name follows the lowercase convention of functions and modules; `project ShapesDemo;` is `E0055`, ``project `ShapesDemo` must start with a lowercase letter``.
- **Source map** (owner R9): `project.bs` is added to the source map like a module, so its diagnostics have spans and are rendered with its text.

### 2. Selecting the mode

- **By the kind of the argument, without a search** (owner Q4): `backseat check|build|dump <path>` is
  - **single-file mode** when `<path>` is a `.bs` file other than `project.bs`, as today (decision 0024 §3);
  - a **project** when `<path>` is a directory (the project directory) or a file named exactly `project.bs` (the project file in its directory);
  - **without an argument**, a project in the **current directory**: only the current directory is checked for `project.bs`; parent directories are never searched.
- **Errors** (owner R9):
  - A directory without `project.bs`, and the current directory without one when no argument is given, is the new code **`E0062`**, a diagnostic without location like `E0026`–`E0036`: ``no `project.bs` found in `shapes_demo` `` (``… in the current directory``), with the note ``a project is a directory with `project.bs` and its modules in `src/` `` and, without an argument, the help ``pass a source file, for example `backseat check main.bs` ``.
  - Any other path keeps the rule of decision 0006 §8: a path that does not end in `.bs` and is not a directory is `E0026`, whose message also names the other accepted form, ``expected a Backseat source file with the extension `.bs` or a project directory, found `prog.txt` ``.
  - An unreadable `project.bs` or module, or one that is not valid UTF-8, fails the load with the existing `E0027` or `E0028`, as for a single file (owner Q19); a file that exceeds the size limit, or more files than the source map holds, with `E0029`.
- **`fmt`** (owner R9): `backseat fmt` takes the same kinds of arguments, any number of them: a `.bs` file is formatted on its own, a directory or `project.bs` formats `project.bs` and every module of the project (owner Q28); without an argument the current directory is checked for `project.bs`. A file named by several arguments is formatted once.
- **The output of `build`** (owner R8.6; amends decision 0006 §8):
  - **project mode:** the default output is `<project directory>/build/<name>`, where `<name>` is the project's name; the directory `build/` is created when it is missing. It holds generated files and is not meant to be edited;
  - **single-file mode:** the default output is **next to the source file**, named by its stem: `backseat build examples/answer.bs` writes `examples/answer` (decision 0006 §8 wrote `./answer` in the working directory);
  - **`-o`** still overrides the default, relative to the working directory;
  - a derived path that is an **existing directory**, or a `build` in the project directory that is a file, is `E0030`, with the help ``choose the output path with `-o` ``; the output path may also not be `project.bs` or a module of the project (`E0030`, extended, owner R9);
  - the **object file** stays in a fresh directory below the system temporary directory (decision 0006 §8).

  The change of the single-file default is implemented with 3c.1 ([Consequences](#consequences)); until then the CLI writes to the working directory.
- **Single-file mode** (0024 §3): a single file is an implicit root without imports. It is also how a module file of a project is compiled when it is passed directly: `backseat check shapes_demo/src/shapes.bs` compiles `shapes.bs` alone, and its imports are `E0065` ([§6](#6-imports)).

### 3. The module tree

- **`src/`** (owner Q3): the modules are the `.bs` files below the directory `src` next to `project.bs`. Files elsewhere in the project directory (`README.md`, `tests/`, a `build.bs` next to `project.bs`) are not part of the program.
- **The walk** (owner Q5): `src/` is walked **recursively in sorted order**. An entry whose name starts with `.` is skipped (with everything below it); only files with the exact extension `.bs` count (`shapes.BS` and `shapes.bs.txt` do not); **symbolic links are not followed**: a symbolic link, to a file or to a directory, is skipped without a diagnostic. A missing `src/`, or a `src` that is not a directory, gives a project without modules, which is reported as the missing entry point (`E0001`, [§5](#5-the-entry-point)).
- **Module paths** (0024 §2, refined by owner Q3): a module's path is the path of its file relative to `src/`, without the extension, with `/` replaced by `::`: `src/shapes.bs` is `shapes`, `src/geometry/shapes.bs` is `geometry::shapes`.
- **A file and a directory of one name** (owner Q6): **both are allowed**. `src/geometry.bs` is the module `geometry`, and `src/geometry/` holds its children (`geometry::shapes`). A directory without a file of the same name is an **empty module** that only has children: it has no declarations, and an import from it finds nothing (`E0066`).
  - **Directories without modules** (owner R9.3): a directory below `src/` that contains no `.bs` file, directly or further down (after the skips above), is not part of the tree, and its name is not checked. A directory of images or notes therefore needs no module name.
- **A declaration with the name of a child module** (owner Q6): a module-level declaration whose name equals a child module of its module is an error: `function shapes()` in `geometry.bs` beside `geometry/shapes.bs`. It is `E0004`, extended (owner R9.9), labeled on the declaration's name, ``the name `shapes` is also the name of the module `geometry::shapes` ``, with the note ``a module's declarations and its child modules share one namespace`` and the help ``rename the function or the module``. This keeps every path segment after a module unambiguous ([§7](#7-paths-and-name-lookup)).
- **Nested projects** (owner Q5, adjusted by R9.1, confirmed by R10): need no rule of their own. Since `project` is no longer a keyword, `src/vendor/project.bs` is a valid module name (`vendor::project`); its `project <name>;` declaration is then a `project` declaration outside `project.bs`, `E0063` ([§1](#1-the-project-file)).
- **Limits** (owner R9; `E0029`): the limits of a single file apply to each file (its size), and the number of files is bounded by the source map (`u32` file IDs); there is no limit on the depth of the tree or the number of modules beyond that. A deep tree must not exhaust the compiler's stack.
- **Case-insensitive file systems** (owner R9): only Linux targets and hosts are supported ([decision 0023](0023-portable-executables.md)); two files whose names differ only in case cannot both be valid module names anyway ([§4](#4-module-names)).

### 4. Module names

- **Rule** (owner Q7): **every path component** of a module below `src/` (each directory name and the file stem) is a **lowercase identifier** (an identifier of decision 0005 §3 in NFC, starting with a lowercase letter or `_`, by the case rule of decision 0020 §10) **that is not a keyword**. `my-shapes.bs`, `2d.bs`, `import.bs` and `Shapes.bs` are rejected; `project.bs` below `src/` is a valid module name (`import project::x;`), since `project` is only a contextual keyword (owner R9.1, confirmed by R10).
- **Reserved names** (owner R8.5): `self`, `this` and `super` are **reserved** as module names, whether or not they are keywords, so that a later syntax for relative paths can use them: `src/self.bs`, `src/this/` and `src/super.bs` are `E0064`, with the note ``reserved for relative paths``. Which of them relative paths will use is decided by the record that introduces them ([Alternatives](#alternatives)). This extends the naming convention of `E0055` to modules and keeps `a::B` (a class) and `a::b` (a module) apart.
- *Milestone 4* (accepted 2026-12-29, [decision 0031 §6](0031-milestone-4-plan.md#6-the-core-library)): `core` is reserved as well (owner Q6 on #475): the `core` library is mounted as the module root `core` next to the project, so `src/core.bs` and `src/core/` are `E0064`, with a note that the name is reserved for the core library.
- **Code** (owner R9): a component that breaks the rule is the new code **`E0064`**, naming the file or directory: ``the file name `my-shapes.bs` is not a valid module name``, with a note on the reason (`` `my-shapes` is not an identifier ``, `` `import` is a keyword ``, ``reserved for relative paths``, `` `Shapes` starts with an uppercase letter ``, ``the name is not in Unicode Normalization Form C``) and, where a valid name follows from lowercasing the first letter or replacing `-` with `_`, the help ``rename it to `my_shapes.bs` ``. One code, not `E0055`, because the fix is renaming a file, not a declaration, and the diagnostic has no span in any source text.
- **Location** (owner R8.2): `E0064` has **no location**, like `E0026`–`E0036`; the file is neither read nor added to the source map. A directory with an invalid name is reported once, and nothing below it is part of the tree.
- **Consequences:** the module is left out, and the analysis of the other modules continues (owner Q20); an import of the left-out module is `E0066`.

### 5. The entry point

- **Rule** (owner Q8): the entry point of a project is **`function main` of the module `main`**, `src/main.bs`. Its signature rules are those of decision 0006 §2 (`E0002`, `E0003`).
- **A `main` elsewhere** (owner Q8) is an ordinary function, as a static `P::main` is (decision 0020 §4): `function main` in `src/shapes.bs` is the function `shapes::main`. `export function main` is allowed in any module other than `main` (owner R9.12).
- **An exported entry point** (owner R9.12, R10): `export function main` in `src/main.bs` is the new code **`E0071`**, ``the entry point cannot be exported``, labeled on `export`, with the help ``remove `export` ``. The rule applies in single-file mode too (owner R10): a single file's `main` is the entry point, and, as with `E0069` ([§8](#8-exports-and-exposed-types), owner R8.3), the file stays valid when it becomes `src/main.bs`.
- **Missing entry point** (owner Q8): a project without `src/main.bs`, and a `src/main.bs` without a module-level `function main`, is `E0001`, ``no `main` function found``.
  - **Labels** (owner R9.4; amends decision 0006 §2): without `src/main.bs` there is no file whose end could be labeled, so the primary label is on the **`project` declaration** in `project.bs`, with the note ``the entry point is `function main` in `src/main.bs`, which does not exist`` and the help ``add `src/main.bs` with `function main() ~> I32 { … }` ``. With `src/main.bs` but without `main`, the label stays the empty span at the end of `src/main.bs`, as today.
  - **Notes** (owner R9.4): each module-level `main` of another module adds the note ``function `main` of module `shapes` is not the entry point``, in module-path order, as decision 0020 §4 does for a static `main`.
- **Single-file mode:** unchanged; the module-level `main` of the file is the entry point.

### 6. Imports

- **Form** (0024 §4): `import a::b::Name;` names one declaration by its path, absolute from the root: zero or more module segments after the first, then the declaration's name. It makes `Name` a name of the importing module, as if it were declared there, for the whole file.
- **Position** (0024 §4): imports come **before the first declaration** of the file; comments may stand before and between them. An import after a declaration (a function, an extern function, a class or a compile-time block) is `E0021`, ``imports must come before the declarations of a file``, labeled on `import`, with the help ``move the import before the first declaration`` (owner R9.5); it is still resolved, so it causes no further diagnostics.
- **Segment rules** (owner R9.6): the path of an import is resolved from the root, never against the file's own names (owner Q9 concerns paths in code, [§7](#7-paths-and-name-lookup)):
  - the first segment is looked up among the top-level modules, each further one among the child modules and the declarations of the module reached so far (the two cannot both match, [§3](#3-the-module-tree));
  - a segment that names a **declaration** ends the module part. If it is the last segment, it is the imported declaration, which must be a **written, exported module-level declaration** (a function, a class or an extern function); a declaration without `export` is `E0067` ([§8](#8-exports-and-exposed-types)). If segments follow, the import names a class member (`E0023`, below);
  - a path whose last segment names a **module** imports a module (`E0023`, below);
  - a segment that names nothing is `E0066`, labeled on the segment: ``no declaration `Pointt` in module `shapes` `` for the last segment, otherwise ``no module `shape` in this project`` (``no module `geometry::shape` …``).
- **What may be imported** (owner Q11): **only module-level declarations.** Importing a module (`import geometry::shapes;`, `import shapes;`) or a class member (`import shapes::Point::fields;`) is `E0023`, ``importing modules is not supported yet`` and ``importing class members is not supported yet`` (provisional wordings), labeled on the path from the module or member on.
- **Unsupported forms** (0024 §4, §19): reported by the syntax stage as `E0023`, labeled on the first token of the unsupported part: a glob `import shapes::*;` (``glob imports are not supported yet``), an alias `import shapes::Point as P;` (``import aliases are not supported yet``, on `as`), a group `import shapes::{Point, Line};` (``import groups are not supported yet``), a re-export `export import shapes::Point;` (``re-exports are not supported yet``, on `export`), and an import in injected code (``imports in injected code are not supported yet``). Relative imports are reported by name resolution (owner R8.5): an import whose first segment is `self`, `this` or `super` is `E0023`, ``relative imports are not supported yet``, labeled on that segment (`import self::x;`, `import this::x;`, `import super::x;`); since these names are reserved ([§4](#4-module-names)), no module can have them. The same holds (owner R9) for the first segment of a path in code (`super::x()`) when the file has no declaration or import of that name.
- **Conflicts and duplicates** (owner Q12): **`E0004`**, with the existing label scheme of decision 0016 §6 and 0020 §15: an import against a declaration of the file, two imports of one name from different modules, and the same import twice. The later one in source order is the duplicate; since imports come first, a declaration is the duplicate of an import: ``the name `count` is defined more than once``, primary label "declared again here", secondary label "first imported here"; for two imports, "imported again here" and "first imported here". Importing a declaration of the module's own file is such a conflict (`import main::helper;` in `main.bs` beside `function helper`).
- **Unused imports** (owner Q12): **no diagnostic in 3c.**
- **Built-in names** (owner R9.8): an import shadows a built-in name, as a declaration does (decision 0005 §5): `import shapes::Type;` would make `Type` the class of `shapes` in that file. This is no exception to a rule: `Type` is built in today, but it will later live in the standard library and reach the global namespace through the prelude (design record [§19.1](../language/language-design-decisions.md#191-prelude-rules)), whose names explicit imports take precedence over.
- **Not a request** (0024 §4): resolving an import needs only the written exported declarations of the other module, so it never constructs that module ([§14](#14-the-scheduler)). A circular import is therefore never a compile-time dependency by itself.
- **Single-file mode** (0024 §3): an `import` in a single file is the new code **`E0065`**, ``imports are not available in a single file``, labeled on the import, with the note ``a single source file is compiled on its own; a project is a directory with `project.bs` and its modules in `src/` ``. There are no modules to search, and no help is given: no edit of the file makes the import valid. Every import of the file is reported, and the imported names are then unknown without further diagnostics (owner R9: a use of an imported name causes no `E0005`/`E0006`).

### 7. Paths and name lookup

- **Namespaces** (0024 §2): the declarations of a file, written and injected, and its imports form the module's namespace. A plain name is looked up there, then in the built-in scope (decision 0005 §5). Modules are not values or types: a plain name never finds a module (owner R9.6: `shapes` alone, with a module `shapes` and no such name in the file, is `E0005` with the note `` `shapes` is a module, which is not a value ``).
- **Qualified names anywhere** (owner Q10): a module-qualified name may stand **anywhere a plain name may stand**: in type positions (`p: shapes::Point;`), as a value (`census::count` as a function value), as a callee (`census::count()`), and on the left side of `::` (`shapes::Point::seen()`). It is resolved **exactly as if the name were imported**: the same declaration, the same `export` check.
- **The first segment** (owner Q9): the first segment of a path in code is looked up both among the **names of the file** (declarations, imports, built-ins) and among the **top-level modules**:
  - only a name of the file: the path is a path on that name, as in Milestone 3b (`Point::seen()`);
  - only a module: the path is module-qualified;
  - **both: the ambiguity error `E0068`**, ``the name `shapes` is ambiguous``, labeled on the segment, with a note on each candidate (``it can be the function `shapes` of this file`` with a secondary label on its declaration, ``it can be the module `shapes` (`src/shapes.bs`)``). The help names the fix that applies to the file's candidate: for a declaration of the file ``rename the function `shapes` ``; for an import ``remove the import of `shapes` ``; for a built-in name ``import the declarations you need from module `inject` `` (provisional wordings).
  - neither: `E0005` or `E0006`, as today.
  - Because modules are lowercase ([§4](#4-module-names)) and classes uppercase, only lowercase functions, extern functions, imports of them and the lowercase built-in functions (`inject`, `read_env`, `field_count`, `field_name`, `same_type`) can clash with a module. In single-file mode there are no modules, and the lookup is as today.
- **Further segments** (owner R9.6): after a module, each segment is looked up among that module's **child modules** and its **written exported declarations**; the two cannot both match ([§3](#3-the-module-tree)). A child module continues the module part; a declaration ends it, and what follows is a path on that declaration (decision 0020 §8). A segment that names neither is `E0066` (``no declaration `nope` in module `shapes` ``); a declaration without `export` of another module is `E0067`. A path that ends at a module (`x: geometry;`, `geometry::shapes()` where `shapes` is a module) is `E0023`, ``modules are not values or types`` (provisional wording).
- **Uncalled paths** (owner Q10; amends decision 0020 §8): the rule "a path that is not called is `E0023`" keeps applying **only to static-function paths whose left side is a type**: `shapes::Point::seen` as a value is `E0023`, while `census::count` as a value and `shapes::Point` as a type are valid.
- **One's own module** (owner R9.11; design record [§19.1](../language/language-design-decisions.md#191-prelude-rules): "Fully qualified paths remain available"): a path may name a declaration of its own module (`shapes::helper()` in `shapes.bs`). It means the same as the plain name and is **not checked for `export`**. Within `src/main.bs`, `main::helper()` stays ambiguous (`E0068`) whenever the file declares `function main` (the entry point does), so a qualified path to the module `main` is only useful from other modules.
- *Milestone 4* (accepted 2026-12-29, [decision 0031 §6](0031-milestone-4-plan.md#6-the-core-library)): `core` is a top-level module in projects and in single-file mode (owner Q6 on #475), so the first segment `core` follows the rule above in both modes; proposed: an import from `core` is no `E0065` (an import in a single file).
- **Imports help** (owner R9.7; `E0005`, `E0006` extended): when a plain name is not found and exactly one module has a written exported declaration of that name, the diagnostic gets the help ``import it: `import shapes::Point;` ``; when several have one, a note lists them (``exported by `shapes` and `geometry::shapes` ``). In single-file mode, nothing is added. Quick fixes of the language server that add the import are left to record 0028 (owner R9.7).

  *Accepted 2026-12-27:* decided by [decision 0028 §10](0028-ide-semantic-services.md#10-quick-fixes-that-add-imports): a structured suggested edit per exporting module, offered as a `quickfix`.
- **Splicing a class of another module** (owner R8.1): a splice of a declared class into a token sequence (decision 0021) produces the class's **path** (`tags::Tagged`, three tokens) when the class belongs to another module than the one the injection inserts into, and its plain name otherwise, so that the injected code names the same class wherever it lands. In single-file mode, splicing is unchanged.
- **Kept diagnostics** (0024 §16; amends decision 0016 §8): the note "injected only by a later compile-time block" and the help "move that block before this one" apply within a module only. A name of another module is found among its written exports or not at all ([§8](#8-exports-and-exposed-types)), so it never depends on the order of blocks.

### 8. Exports and exposed types

- **`export`** (0024 §4): marks a module-level **function**, **class** or **extern function** as visible to other modules. A declaration without `export` is **module-private**.
- **Position** (owner Q14): **`export` comes first**, before every declaration form: `export function count() ~> I32 { … }`, `export class Point { … }`, `export unsafe extern function putchar(c: I32) ~> I32;`. `unsafe export extern …` is `E0021` (owner R9.12), ``expected `extern`, found `export` ``, with the help ``write `export` first``.
- **Where it is rejected** (0024 §4): `export` on a compile-time block, on a class member, and in injected code is `E0023` (``exporting compile-time blocks is not supported yet``, ``class members cannot be exported``, ``injected declarations cannot be exported``; provisional wordings), labeled on `export`. `export` followed by `import` is a re-export ([§6](#6-imports)).
- **Written exports only** (0024 §4): the exported names of a module are exactly its **written** declarations with `export`. Injected module-level declarations are module-private.
- **Naming a private declaration** (0024 §5): naming a declaration without `export` of another module, through an import or a path, is the new code **`E0067`**, ``function `helper` of module `census` is not exported`` (``class `Hidden` …``, ``extern function `puts` …``), labeled on the name, with a secondary label on the declaration, "declared here without `export`", and the help ``add `export` to its declaration``. For a module-level declaration that a block of the other module injected, the help is replaced by the note ``it was injected by `census::comptime@7:1`, and injected declarations cannot be exported`` (owner R9; reported by the analysis of the constructed program, when the injected declaration exists).
- **Single-file mode** (0024 §3): `export` is accepted and has no effect, so the file can later become a module of a project unchanged; the exceptions are `export function main` (`E0071`, [§5](#5-the-entry-point)) and an exported class that exposes a non-exported one (`E0069`), which are rejected in a single file too (owner R10, R8.3).
- **Exposed types** (owner Q13): a **field of an exported class whose type is a class that is not exported** is rejected now, with the new code **`E0069`**: ``exported class `Shape` exposes the class `Hidden`, which is not exported``, labeled on the field's type position, "not exported", with a secondary label on the declaration of `Hidden`, "declared here without `export`", and the help ``export `Hidden` `` (left out when `Hidden` was injected, which cannot be exported).
  - **When** (owner Q13): when the field's type is fixed (decision 0021 §9), for **written and injected fields alike**; an injected field gets the injection labels of decision 0016 §10.
  - **Not exposure** (owner Q13): a `Type` value is not exposure: `export function Get() ~> Type { Hidden }` is valid. In 3c a class type can stand only as a field's type (class values are `E0058`), so fields are the only case.
  - **Anonymous types** (owner R9.10): a field whose type is an anonymous type (`b: Box(I32);`, `inner: class { };`) is not checked; an anonymous type has no declaration that could be exported. A field of an anonymous type nested in an exported class is not checked either.
  - **Single-file mode** (owner R8.3): the check applies in a single file too, so that the file stays valid when it becomes a module.
- **No member access control** (0024 §5): every member of a visible class is usable, including static functions that a block injected (`shapes::Point::seen()`).

### 9. Symbols and code generation

- **One LLVM module** (0024 §6): a project is lowered into one LLVM module and one object file.
- **Spelling** (owner Q15): in a project, **every** internal symbol is the **module path, `::`, and the existing name**, for every module, including `main`: `@"census::count"`, `@"shapes::Point::fields"`, `@"main::helper"`, `@"geometry::shapes::area"`. The Backseat `main` stays **`backseat.main`**, and the C `main` wrapper stays the only symbol with external linkage that the object defines (decision 0006 §1, §3).
- **Where the name is made** (owner Q15): sema puts the module path into the **BIR name** of each function, as decision 0020 §4 does for static functions, so `dump bir` shows `function fn2 census::count() ~> I32 {` and code generation names each LLVM function after its BIR function, as today.
- **The entry point in BIR** (owner R9.13): code generation no longer finds the entry point by the name `main` (in a project its BIR name is `main::main`). The checked BIR program records its **entry function**, which sema determines ([§5](#5-the-entry-point)); lowering names that function `backseat.main` and generates the wrapper for it. The interpreter's differential run (`interpret_main`) uses the same entry.
- **Single-file mode** (owner Q15): plain names, as today, so the existing LLVM snapshots do not change.
- **Extern functions** (owner Q16): extern functions keep their verbatim C names (decision 0017 §6). Several modules may declare the same C function:
  - with the **same signature** (the same parameter types and return type; parameter names do not matter), they become **one LLVM declaration**. Sema merges (owner R9.13) them into **one extern entry** of the BIR program, which every declaring module's calls use, so lowering's check that no symbol is renamed (`check_name`) stays an internal-error check;
  - with **different signatures**, the new code **`E0070`**, ``extern function `putchar` is declared with different signatures``, labeled on the later declaration's name (module-path order, then position), ``declared as `(c: I32) ~> Unit` here``, with a secondary label on the first, ``first declared as `(c: I32) ~> I32` here``, and the note ``all declarations of a C function share one symbol``. Within one module, two extern declarations of one name stay `E0004` (decision 0017).
  - An extern function named like a qualified internal symbol cannot exist: C names contain no `::`.
- **Libcalls** (owner R9): in a project, no internal symbol is a plain C name, so the libcall capture of decision 0006 §3 ("Known limitation") cannot happen there; in single-file mode it remains.
- **Module name** (owner R9.13; amends decision 0006 §5): the LLVM module name and `source_filename` of a project are the **project's name** (`shapes_demo`), with no directories. Single-file mode keeps the file name.

### 10. Names of units and created types

- **Qualified in projects** (owner Q17): every **unit** and **created-type** name is qualified by the module path: `a::comptime@5:1`, `a::type@3:8`, `b::class@2:5#1`, and the symbol of a static function of a created type is `@"b::class@2:5#1::get"`, matching [§9](#9-symbols-and-code-generation). Single-file mode is unchanged.
- **Counters** (owner Q17): the `#n` counters of decision 0022 §9 are **per module and source position**.
- **Copies of literals from another module** (owner, #371, 2026-12-25; refines Q17): a name that comes from a source position (a copy's `type@L:C#n` or `class@L:C#n`, decision 0022 §9) is qualified by the module of the **file that holds that position**, not by the module that receives the injected code, so that `L:C` points to existing text. A block of `main` that calls `derive::emit`, which injects a literal written in `derive.bs`, creates `derive::type@2:38#1` and `derive::class@2:38#1`. The counters are per (that module, position), so copies injected into several modules share one counter.
- **Fixed order** (owner Q17): the fixed order of decision 0022 §9 (owning unit in source order, then occurrence, memo entries at their first key) becomes **module-path order, then source position**; `dump bir --comptime` lists the units in this order.
- **Declarations in messages** (owner R9.14): a message, label or note names a declaration of the module that holds the diagnostic's primary label by its plain name (`Point`, `count`) and a declaration of another module by its path (`shapes::Point`, `census::count`), so that a diagnostic about one file reads as today. Chains (`cycle: f → census::count → f`) follow the same rule. Dumps always use the qualified names ([§17](#17-dumps)).

### 11. The database, the AST and the driver

- **One program store, one root per module** (owner Q18): the AST is one store with **one root per module**, each with its module path, the provenance of its file, its imports and its declarations. AST IDs are unique across modules, so the keys of the creation log (decision 0022 §7) and of provenance stay valid.
  - **Lowering** (owner R9): each module's parse is lowered into the shared store, in module-path order, so AST IDs are deterministic; the imports and `export` become AST data (import nodes with their segments and spans, an export flag on functions, classes and extern functions).
- **The input** (owner Q18): the database's input is the **whole project**: its name, and for each module its path, its file ID, its text and its syntax diagnostics, together with the one store. It is **replaced as a whole**; per-file setters are left to record 0028. Single-file mode is a project input with one module whose path is empty, which keeps every name unqualified.
- *Accepted 2026-12-27* ([decision 0028 §2](0028-ide-semantic-services.md#2-project-loading)): the loading described below lives in a new crate without LLVM, provisionally `backseat-project`, which the driver and the language server use; there are no per-file setters in 3c.
- **The driver** (owner Q19): **`Compilation::load_project(path)`** takes the project directory or its `project.bs`, reads and parses `project.bs`, walks `src/`, reads, parses and lowers every module, and builds the database. An **in-memory constructor** (the name is the implementing task's choice) takes the project file's text and the modules' paths and texts, for tests and the IDE. Both return the same `Compilation`, with the same `check`, `build`, `dump` and `interpret_main`; `Compilation::load` keeps its meaning for single files.
- **Source map** (owner R9): `project.bs` and every module are added to the compilation's source map, `project.bs` first, then the modules in module-path order. A file's display name is its path as reached from the argument (`shapes_demo/src/shapes.bs`), as single-file mode uses the path as given.
- **Errors while loading** (owner Q19): an unreadable file or one that is not valid UTF-8 fails the load with `E0027` or `E0028`, naming the file; nothing is analyzed then. A malformed `project.bs` does not fail the load: its diagnostics are reported with the program's ([§1](#1-the-project-file)).

### 12. Diagnostics across files

- **Order** (owner Q20): diagnostics are ordered **by module path, then source position** of their primary label. Diagnostics without a location (owner R9.15) (`E0064`) come first, then those of `project.bs`, then the modules; diagnostics at the same position keep the order in which they were produced.
- **Keep going** (owner Q20): a syntax error in one module does not stop the analysis of the others; each module recovers as a single file does today.
- **Rendering** (owner R9): every diagnostic is rendered with the file of its primary label; secondary labels in other files are rendered with theirs (Ariadne renders several files in one report).

### 13. Module-path order

- **Rule** (0024 §7; comparison: owner R9.15): module paths are compared **segment by segment**, each segment by **Unicode scalar values**; a path that is a prefix of another comes first. So a parent comes before its children, and its children before its next sibling: `a` < `a::b` < `a::c` < `a_c` < `b`.
- **Uses:** the fixed construction order ([§14](#14-the-scheduler)), the order of diagnostics ([§12](#12-diagnostics-across-files)), of dumps ([§17](#17-dumps)), of the units and `#n` ([§10](#10-names-of-units-and-created-types)), of lowering into the store ([§11](#11-the-database-the-ast-and-the-driver)), and, on the import paths, the sort order of imports ([§18](#18-formatting)).

### 14. The scheduler

#### States and the fixed order

- **States** (design record §16, 0024 §7): each module is **NotStarted**, **Processing** or **Finalized**. **Constructing** a module is the walk of decisions 0014 §3 and 0021 §9 over its own declarations: its compile-time blocks run in source order, each in its own transaction, and the types of its classes' fields are fixed in source order. When the walk has ended, the module is Finalized.
- **Fixed order** (0024 §7): the scheduler constructs the modules in **module-path order**: it takes each module in turn and constructs it if it is still NotStarted. A module that another module requested is constructed earlier, on demand, and skipped when its turn comes.
- **Every module** (owner Q26): **every module of the project is constructed and checked**, whether any module imports it or not.
- **Ordinary processing** (0024 §7): after the last module is Finalized, the analysis of the constructed program (function bodies, `comptime` expressions, BIR, diagnostics) runs over the whole program. A function body that refers to another module is a request only if a run checks it during construction.

#### Requests

- **What a request is** (owner Q22): during construction, **anything beyond the written exported names and the identity of a declared class** is a request into the other module:
  - a function's **signature** or **body**: type-checking a call of it (a block's body is checked before it runs, decision 0014 §3), building its checked BIR, running it;
  - a class's **state**, its **members** (a static function called through `shapes::Point::seen()`) or its **field types**;
  - **reflection** on a class (`field_count`, `field_name`, `FieldType`).
- **Not a request** (owner Q22): resolving an import or a qualified name, and **naming a class of another module as a type** (a field type `p: shapes::Point;`, a `Type` value `shapes::Point`, `same_type(shapes::Point, T)`, which compares identities). Classes that refer to each other across a legal circular import therefore never form a cycle.
- **The own module** (owner R9): a use of the module's own declarations is no request; it follows the sequential rules of decisions 0016 §8 and 0021 §10, unchanged.
- **Serving a request** (owner 5 on #364, 0024 §7): a request into a module that is
  - **Finalized** is served from the module as it stands;
  - **NotStarted** first constructs that module to Finalized, while the requester waits;
  - **Processing** is a **cycle** ([below](#cycles)). In the single-threaded scheduler, a module is Processing only while its walk runs or while it waits for a module it requested, so every Processing module other than the requester's own waits, directly or through others, on the requester (owner R9).

#### Nested construction

- **Inside the host call** (owner Q24): the requested module is **constructed inside the host call** of the requesting unit (the block run, or the evaluation that fixes a field's type), before the call returns; the requester's interpreter run is suspended in that call. Blocks are **never rerun**: a block that a nested construction finished is not run again when its module's turn comes.
- **Nesting limit** (owner Q24; amends decision 0011 §1): the active stack continues across modules. Each block of a waiting construction counts as **one level** of the existing `max_evaluation_nesting` (default 64), as a block does in decision 0014 §3, and the evaluations it starts stack on top. A module itself adds no level (owner R9.16). Exceeding the limit is **`E0044`**, as today, with a chain note that includes the modules: ``nesting: a::comptime@5:1 → module b → b::comptime@3:1 → b::f (3 levels)``.
- **Own transactions** (owner Q25): the requested module is constructed in **its own transactions**, one per block as always, independent of the requester's open transaction. A **rollback of the requester does not undo** it: the requested module stays Finalized with what its blocks committed. Creations of its units belong to them (decision 0022 §7), not to the requester. The program store therefore keeps (owner R9.18) one open transaction per module whose block is running, and the transactional view of each (decision 0014 §5) is that of its own block; derived results memoized in either are discarded when that transaction ends, as today.
- **Failed blocks** (owner Q26): a block that fails or is not performed **counts as finished** (decision 0021 §10), so the module becomes **Finalized**, and requests into it are served with what it has.
- **Cancellation** (owner Q25: "a cancellation reruns only the canceled block", decision 0014 §4; details: owner R9.18): when the analysis is canceled, every block that is running (the requester's and those of the nested constructions) is canceled, rolls back and records no outcome; committed blocks stay. The modules whose walks were interrupted return to a resumable state: the next analysis of the same revision continues each walk at its canceled block, and a request into such a module resumes its walk instead of reporting a cycle. Since the program and the order are the same, the requests are the same, and the result is the one an uncanceled analysis gives.

#### Cycles

- **When** (owner 5 on #364, 0024 §7): a request into a module that is **Processing** closes a cycle across modules. The chain is the sequence of waiting units and modules, from the module requested to the request that closed the cycle.
- **What fails** (owner Q23): **every unit of the cycle fails** (a block fails and rolls back, decision 0014 §7; a field-type evaluation leaves the error type), **without a diagnostic of its own**. A request whose nested construction closed a cycle through the requester fails as well, although the requested module became Finalized (owner R9.17; otherwise the block that started the chain would succeed). The modules of the cycle continue their walks and become Finalized.
- **The diagnostic** (owner Q23): **`E0041`, extended**, reported **once per cycle**:
  - **message** (owner R9.19): ``circular compile-time dependency between modules `a` and `b` `` (three or more: ``between modules `a`, `b` and `c` ``);
  - **primary label** (owner Q23): on the request of the cycle's unit that comes **first in module-path order, then source order**, ``needs module `b` finalized``;
  - **secondary labels** (owner Q23): one on every other request of the cycle, ``needs module `a` finalized``;
  - **note** (owner Q23): ``cycle: a::comptime@5:1 → module b → b::comptime@5:1 → module a``, alternating units (named as in [§10](#10-names-of-units-and-created-types)) and modules, starting at the unit of the primary label.
- **Within a module** (decision 0010 §7): cycles among the evaluations of one module keep their `E0041` as today, with unit names qualified in projects.

### 15. Requests by example

| During the construction of `a` | Request into `b`? |
| --- | --- |
| `import b::Point;`, `import b::count;` | no: names only |
| a field `p: b::Point;` | no: a class named as a type |
| `comptime { same_type(b::Point, I32); }` | no: class identity |
| `comptime { b::count(); }` | yes: the signature (checking the block) and the body (running it) |
| `comptime { field_count(b::Point); }` | yes: reflection |
| `comptime { b::Point::seen(); }` | yes: a member |
| a field `q: b::Make();` | yes: the field type runs a function of `b` |
| `function f() ~> I32 { b::count() }`, never called during construction | no: checked after construction |

### 16. Multi-file fixtures

These rules amend decision 0002 §1 and §3 (owner Q21; details: owner R9.20).

- **Layout** (owner Q21): a multi-file fixture is a **directory** that contains `project.bs` and `src/`, plus a **sibling `.toml` with the same stem** (the pair rule of decision 0002 §1):

  ```text
  tests/modules/import-cycle.toml
  tests/modules/import-cycle/project.bs
  tests/modules/import-cycle/src/a.bs
  tests/modules/import-cycle/src/b.bs
  tests/modules/import-cycle/src/main.bs
  ```

  The test name is the directory's path relative to `tests/` (`modules/import-cycle`).
- **Names** (owner Q21): the kebab-case rule applies to the fixture directory and the path above it; the files inside follow the module naming of [§4](#4-module-names) (`project.bs`, `src/main.bs`, `src/geometry/shapes.bs`). Files inside a fixture directory with invalid module names are part of the program under test, not harness errors.
- **Discovery** (owner R9.20): a directory with a sibling `.toml` of the same stem is a fixture and is not walked further; any other directory is a category or subdirectory and is walked as today. A directory that contains `project.bs` but has no sibling `.toml` is a harness error, so that no fixture is silently skipped; so is a `.toml` without a `.bs` file or a directory of its stem.
- **The `file` key** (owner Q21): every expected diagnostic of a multi-file fixture has a **`file` key**, the path of the file of its primary label relative to the fixture directory, with `/` separators (`file = "src/a.bs"`, `file = "project.bs"`); a diagnostic matches only in that file. The key is **forbidden in single-file fixtures**; a missing key in a multi-file fixture, an unknown file and an absolute path are harness errors.
- **Diagnostics without location** (owner R9.20): diagnostics without a location (`E0062`, `E0064`) cannot be pinned by a fixture, which requires `line` and `column`; they are tested by tests of `backseat-driver`, as `E0026`–`E0036` are.
- **Differential check** (owner Q21): unchanged: with `[run]`, the project's entry point is also interpreted, and its result must equal the expected exit status.
- **Category** (owner R9.20): the companion fixtures of 3c.1 live in a new category `tests/modules/`.

### 17. Dumps

Spellings are illustrative; the implementing tasks choose them and the snapshots are reviewed.

- **`tokens`, `cst` and `ast`** (owner Q27): for a project they print **every module in module-path order**, each after a **heading line**: `// module shapes (src/shapes.bs)`. `tokens` and `cst` (owner R9) start with `project.bs` under `// project file (project.bs)`; the AST has no node for the project file. A single file is dumped without a heading, so the existing snapshots do not change.
- **AST** (owner R9): import nodes with their paths and an export marker:

  ```text
  // module census (src/census.bs)
  import: import0 shapes::Point @ …
  function: fn0 export @ …
    name: "count" @ …
  ```
- **`bir` and `llvm-ir`** (owner Q27): **one program**, with the qualified names of [§9](#9-symbols-and-code-generation) and [§10](#10-names-of-units-and-created-types): `function fn1 census::count() ~> I32 {`, `define internal i32 @"census::count"()`. `bir --comptime` lists the units in the fixed order of [§10](#10-names-of-units-and-created-types).
- **No `--module`** (owner Q27): selecting one module is not part of 3c.

### 18. Formatting

These rules amend decision 0008 (owner Q28; details: owner R9.21, R9.22). They follow its style: whitespace is regenerated, and tokens are never changed, only reordered as described here.

- **Imports** (owner Q28): **sorted by path**; **one import per line**, `import shapes::Point;` with no spaces around `::` and none before `;`; **no blank lines between imports**; **exactly one blank line after the last import**, before the first declaration or comment that follows it.
  - **Sort key** (owner R9.21): the import's path, compared by the module-path order of [§13](#13-module-path-order), all segments including the declaration's name (`census::count` < `shapes::Point` < `shapes::geometry::area`). Equal paths keep their order (a duplicate import is `E0004`, which the formatter does not report).
- **Comments while sorting** (owner R9.21, as Q28 suggested):
  - an own-line comment **directly above an import** (no blank line between them), and every own-line comment above it up to a blank line, an earlier import or the start of the file, **moves with that import**, as the leading comments of decision 0008 §7 belong to their function;
  - a **trailing comment stays on its import's line**;
  - comments inside an import (`import shapes:: /* c */ Point;`) are continuation positions and move with it;
  - own-line comments **before the first import that a blank line separates from it** are a file header: they stay at the top, followed by exactly one blank line;
  - an own-line comment between two imports with blank lines on both sides moves with the import after it, and the blank lines are removed.
- **Syntax errors** (owner R9.22; decision 0008 §7): if any import of the file, including its leading comments, is erroneous, the imports are **not sorted**: each erroneous import is kept byte for byte, and the others are formatted in place. Sorting can therefore never move text of a verbatim region.
- **`export`** (owner Q28): `export` stays on the **declaration's line**, separated by one space: `export function count() ~> I32 {`, `export unsafe extern function putchar(c: I32) ~> I32;`. Comments between `export` and the next keyword are continuation positions, as inside a header.
- **Qualified names** (decision 0020 §12): `shapes::Point::seen()`, `p: shapes::Point;`, without spaces around `::`.
- **`project.bs`** (owner R9): `project shapes_demo;` on one line, with comments and blank lines by the rules of a file (decision 0008 §3, §5).
- **Projects** (owner Q28): `backseat fmt` with a directory or `project.bs` formats `project.bs` and every module of the project ([§2](#2-selecting-the-mode)). Files that the walk leaves out (an invalid name, a symbolic link) are not formatted; `E0062` and `E0064` are reported and make the exit status 1 (owner R9.22).
- **Guarantees** (decision 0008 §9): formatting stays idempotent; sorting a sorted section changes nothing.

### 19. Editor

- **TextMate grammar** (owner R9.23): `import` and `export` as keywords, `project` only in `project.bs`; module segments of qualified names are not given a scope of their own in 3c.1.
- **Document symbols** (owner R9.23): imports and the `project` declaration are not document symbols; exported declarations are symbols as before.
- **Project files in the language server** (owner R9.23): a document named `project.bs` is parsed as a project file ([§1](#1-the-project-file)), so its syntax diagnostics are those of `backseat check`. How the server finds the project of a document, and semantic diagnostics across files, are record 0028's.

  *Accepted 2026-12-27:* decided by [decision 0028 §1](0028-ide-semantic-services.md#1-projects-and-documents) and [§6](0028-ide-semantic-services.md#6-publishing-diagnostics).

### 20. Amendments

Each amended document gets a dated note (2026-12-25 or 2026-12-26, by this record, marked *accepted* 2026-12-27) that links the section of this record. The texts below are the substance of the notes.

- **[Decision 0024](0024-milestone-3c-plan.md)** (Status): the project file is `project.bs` with `project <name>;`; the modules live in `src/`, and module paths are relative to it; the entry point is `main` in `src/main.bs`; the mode is selected by the kind of the argument (§2, §3, [§1](#1-the-project-file)–[§5](#5-the-entry-point)); qualified names stand anywhere (§4, [§7](#7-paths-and-name-lookup)); in a single file, `export function main` is `E0071` (§3, [§5](#5-the-entry-point)); the reference program and the companion fixtures are laid out as in [Examples](#examples) (§14).
- **[Decision 0002](0002-test-fixture-conventions.md)** §1 and §3: multi-file fixtures and the `file` key ([§16](#16-multi-file-fixtures)).
- **[Decision 0005](0005-milestone-1-grammar.md)** §4: `import` and `export` become keywords; `project` is a contextual keyword of `project.bs` only ([§1](#1-the-project-file)).
- **[Decision 0006](0006-entry-point-and-linking.md)** §2: `E0001` in projects ([§5](#5-the-entry-point)); §3: qualified internal symbols in projects, the entry function recorded in BIR, merged extern declarations ([§9](#9-symbols-and-code-generation)); §5: the module name of a project; §8 (dated 2026-12-26, owner R8.6): the default output is `<project directory>/build/<name>` for a project and next to the source file in single-file mode ([§2](#2-selecting-the-mode)).
- **[Decision 0008](0008-formatting-rules.md):** imports, `export`, `project.bs` and `fmt` on projects ([§18](#18-formatting)).
- **[Decision 0010](0010-interpreter-and-host-interface.md)** §5 and §7: unit names qualified in projects; `E0041` across modules ([§10](#10-names-of-units-and-created-types), [§14](#14-the-scheduler)).
- **[Decision 0011](0011-execution-policy.md)** §1: the nesting limit spans nested constructions ([§14](#14-the-scheduler)).
- **[Decision 0014](0014-transactions-and-compile-time-blocks.md)** §3 and §4: a nested construction runs in its own transactions; cancellation resumes interrupted walks ([§14](#14-the-scheduler)).
- **[Decision 0016](0016-token-sequences-and-inject.md)** §8: kept diagnostics apply within a module ([§7](#7-paths-and-name-lookup)).
- **[Decision 0020](0020-classes-and-type-values.md)** §4: static-function symbols are module-qualified in projects; §8: only paths whose left side is a type must be called; §11: created-type names are module-qualified in projects ([§7](#7-paths-and-name-lookup), [§9](#9-symbols-and-code-generation), [§10](#10-names-of-units-and-created-types)).
- **[Decision 0022](0022-factories-and-identity.md)** §9: names qualified, counters per module, the fixed order by module path, then position ([§10](#10-names-of-units-and-created-types)).
- **[Language design record](../language/language-design-decisions.md)** §17: the project file is `project.bs`, and the modules live in `src/`.
- **[Roadmap](../architecture/roadmap.md)** §5.3.1: the modules are the `.bs` files below `src/`.
- **Development §6.1** lists the new codes and the changed descriptions when the implementing tasks add them, as for decisions 0020–0022.

### 21. Diagnostics

**Codes fixed here:** the new codes **`E0062`–`E0071`** (after `E0061`, the highest code on `main`; record 0026 continues at `E0072`) and the extended meanings below. As in earlier records, message texts are initial wordings; the code, the stage and the primary label position are what this record decides. Messages, labels, notes and helps describe the case at hand, and a help is given only where its fix applies (development §6).

| Code | Stage | Problem | Message | Primary label | Secondary label, note, help | Example |
| --- | --- | --- | --- | --- | --- | --- |
| `E0062` | driver (no location) | no project file where a project is expected (new) | ``no `project.bs` found in `shapes_demo` ``; ``no `project.bs` found in the current directory`` | — | note: ``a project is a directory with `project.bs` and its modules in `src/` ``; without an argument, help: ``pass a source file, for example `backseat check main.bs` `` | `backseat build shapes_demo` |
| `E0063` | syntax | a malformed project file, or a `project` declaration outside it (new) | ``the project file has no `project` declaration``; ``the project file contains only the `project` declaration``; ``a `project` declaration is only allowed in `project.bs` `` | the end of `project.bs` (empty span); the first extra token; the `project` keyword | for a missing declaration, help: ``add `project shapes_demo;` `` when the directory's name is a valid name, otherwise ``add `project <name>;` ``; for a second declaration, a secondary label on the first, "the project is named here" | `project a; project b;`, label at 1:12 |
| `E0064` | driver, discovery (no location) | a file or directory below `src/` whose name is not a valid module name (new) | ``the file name `my-shapes.bs` is not a valid module name``; ``the directory name `My Shapes` …`` | — | note on the reason (not an identifier, a keyword, ``reserved for relative paths`` for `self`, `this` and `super`, uppercase, not NFC); help ``rename it to `my_shapes.bs` `` where such a name follows | `src/Shapes.bs` |
| `E0065` | semantic, name resolution | an `import` in single-file mode (new) | ``imports are not available in a single file`` | the import | note: ``a single source file is compiled on its own; a project is a directory with `project.bs` and its modules in `src/` `` | `import shapes::Point;` in `backseat check a.bs`, label at 1:1 |
| `E0066` | semantic, name resolution | a path names no module, or a module has no such declaration (new) | ``no module `shape` in this project``; ``no declaration `Pointt` in module `shapes` `` | the segment | — | `import shape::Point;`, label at 1:8 |
| `E0067` | semantic, name resolution (with the injected note: analysis of the constructed program) | a declaration of another module that is not exported (new) | ``function `helper` of module `census` is not exported`` | the name | the declaration: "declared here without `export`"; help: ``add `export` to its declaration``; for an injected declaration, instead the note ``it was injected by `census::comptime@7:1`, and injected declarations cannot be exported`` | `import census::helper;` |
| `E0068` | semantic, name resolution | a path's first segment names both something of the file and a module (new) | ``the name `shapes` is ambiguous`` | the segment | a note per candidate; a secondary label on a declaration or import of the file; help by the file's candidate ([§7](#7-paths-and-name-lookup)) | `shapes::size()` beside `function shapes()` |
| `E0069` | semantic, when the field's type is fixed | an exported class exposes a class that is not exported through a field (new) | ``exported class `Shape` exposes the class `Hidden`, which is not exported`` | the field's type position: "not exported" | the declaration of `Hidden`: "declared here without `export`"; help: ``export `Hidden` `` (not for an injected class); injection labels for an injected field | `export class Shape { h: Hidden; }` |
| `E0070` | semantic, name resolution | extern functions of one C name with different signatures in several modules (new) | ``extern function `putchar` is declared with different signatures`` | the later declaration's name: ``declared as `(c: I32) ~> Unit` here`` | the first: ``first declared as `(c: I32) ~> I32` here``; note: ``all declarations of a C function share one symbol`` | see [Examples](#examples) |
| `E0071` | semantic, entry point | `export` on the entry point, in projects and single files (new; owner R9.12, R10) | ``the entry point cannot be exported`` | `export` | help: ``remove `export` `` | `export function main() ~> I32 { 0 }` in `src/main.bs`, label at 1:1 |
| `E0001` | semantic, entry point | no `main` in a project (extended) | ``no `main` function found`` | without `src/main.bs`: the `project` declaration; otherwise as today | without `src/main.bs`: note ``the entry point is `function main` in `src/main.bs`, which does not exist``, help ``add `src/main.bs` with `function main() ~> I32 { … }` ``; per `main` of another module: note ``function `main` of module `shapes` is not the entry point`` | a project without `src/main.bs` |
| `E0004` | semantic, name resolution | an import against a declaration or another import; a declaration named like a child module (extended) | ``the name `count` is defined more than once``; ``the name `shapes` is also the name of the module `geometry::shapes` `` | "declared again here", "imported again here"; the declaration's name | "first imported here", "first declared here"; for a child module: note ``a module's declarations and its child modules share one namespace``, help ``rename the function or the module`` | `import census::count;` and `function count()` |
| `E0005`, `E0006` | semantic, name resolution | a name that another module exports; a module used as a value (help and notes added) | as today | as today | help ``import it: `import shapes::Point;` `` (one exporting module) or a note listing them; note `` `shapes` is a module, which is not a value `` | `Point` without an import |
| `E0021` | syntax | an import after a declaration; `export` after `unsafe` (new messages) | ``imports must come before the declarations of a file``; ``expected `extern`, found `export` `` | `import`; `export` | help: ``move the import before the first declaration``; ``write `export` first`` | `function f() ~> I32 { 0 } import a::g;` |
| `E0023` | syntax; semantic for imported modules and members, and paths that end at a module | globs, aliases, groups, re-exports, imports in injected code, importing a module or a member, a relative import (`self`, `this`, `super`), a path that ends at a module, `export` on a block, a member or in injected code (extended) | ``glob imports are not supported yet``; ``relative imports are not supported yet``; ``import aliases are not supported yet``; ``import groups are not supported yet``; ``re-exports are not supported yet``; ``importing modules is not supported yet``; ``importing class members is not supported yet``; ``modules are not values or types``; ``injected declarations cannot be exported`` | the first token of the unsupported part; the path from the module or member on; `export` | — | `import shapes::*;`, label at 1:16 |
| `E0027`, `E0028`, `E0029` | driver | an unreadable, invalid-UTF-8 or too large `project.bs` or module (extended) | as today, naming the file | — | — | — |
| `E0026`, `E0030` | driver | a path that is neither a `.bs` file nor a directory; an output path that is `project.bs`, a module or an existing directory, or a `build` in the project directory that is a file (extended) | ``expected a Backseat source file with the extension `.bs` or a project directory, found `prog.txt` ``; as today | — | for an existing directory: help ``choose the output path with `-o` `` | `backseat build prog.txt` |
| `E0041` | semantic, construction | a cycle across modules (extended) | ``circular compile-time dependency between modules `a` and `b` `` | the request of the first unit: ``needs module `b` finalized`` | every other request: ``needs module `a` finalized``; note ``cycle: a::comptime@5:1 → module b → b::comptime@5:1 → module a`` | see [Examples](#examples) |
| `E0044` | semantic, construction | nesting across nested constructions (extended) | as today | as today | the chain note includes the modules: ``nesting: a::comptime@5:1 → module b → b::comptime@3:1 → b::f (3 levels)`` | — |
| `E0055` | driver, reading the project file | the project's name is not lowercase (extended) | ``project `ShapesDemo` must start with a lowercase letter`` | the name | help: ``rename it to `shapesDemo` `` | `project ShapesDemo;` |

- **Cascades** (owner R9): an unresolved import or path (`E0065`–`E0068`) gives its name the error type, and its uses cause no further diagnostic; a module left out by `E0064` causes `E0066` only where it is named.

### Grammar

Changes to the grammar of decisions 0017 and 0019–0022 (owner R9.1, R9.6; provisional spellings: `project`, `import`, `export`):

```ebnf
(* project.bs *)
project_file    = "project" , IDENT , ";" ;

(* Structural grammar: stage 1, a module or a single file *)
source_file     = { import_decl } , { declaration } ;
import_decl     = "import" , IDENT , { "::" , IDENT } , ";" ;
declaration     = [ "export" ] , ( function_decl | extern_decl | class_decl )
                | comptime_block ;

(* Type positions and expressions: a path suffix may follow a path suffix *)
type_expr       = IDENT , { type_suffix } | class_expr ;     (* unchanged: names, calls, paths *)
postfix_expr    = primary , { call_suffix | path_suffix } ;  (* unchanged *)
```

- **Keywords** (owner R9.1): `import` and `export` (decision 0005 §4); `project` is contextual: the project-file entry of the parser reads it as a keyword, and the structural stage recognizes `project IDENT ;` at the top level of a module to report `E0063`. `init` and the registration intrinsic are record 0026's.
- **Paths** (owner R9; amends decision 0020's Grammar notes): a `path_suffix` is now also accepted after a `path_suffix`, so `a::b::C` and `geometry::shapes::area()` parse; which segments are modules is decided by name resolution ([§7](#7-paths-and-name-lookup)). Type positions already admit `IDENT { "::" IDENT }`.
- **Structural stage** (owner R9): an `import` declaration ends at its `;`; an `import` after the first declaration is parsed as an import and reported (`E0021`). `export` is a prefix of the next declaration; `*`, `as`, `{` in an import and `export import` are parsed far enough to report `E0023` and to recover at the `;`. `import` and `export` are synchronization points of the structural parser, like `function`, `class` and `comptime`.
- **Constraints the grammar admits and later checks reject:** single-segment imports and imports of modules or members (`E0023`), paths that end at a module (`E0023`), imports in single-file mode (`E0065`).

### Examples

In the examples, `src/main.bs` is left out where it is only `function main() ~> I32 { 0 }`; every project needs it ([§5](#5-the-entry-point)).

#### The reference program

The reference program of decision 0024 §14, laid out as a project (`init` and the hooks are 3c.2's, record 0026):

```text
shapes_demo/project.bs
shapes_demo/src/main.bs
shapes_demo/src/shapes.bs
shapes_demo/src/census.bs
shapes_demo/src/derive.bs
```

```text
// project.bs
project shapes_demo;
```

The four modules are the files of decision 0024 §14 under `src/`. The module-path order is `census`, `derive`, `main`, `shapes`. `backseat build shapes_demo` writes the executable `shapes_demo/build/shapes_demo`, which exits with status 3; its symbols include `@"census::count"`, `@"shapes::Point::fields"` and `@backseat.main`.

#### A legal circular import (3c.1 companion, exit status 1)

```text
// src/main.bs
import shapes::Point;

function main() ~> I32 {
    Point::seen()
}
```

```text
// src/shapes.bs
import census::count;

export class Point {
    x: I32;

    comptime {
        inject(`{
            function seen() ~> I32 {
                $(field_count(Self))
            }
        }`);
    }

    y: I32;
}

export function total() ~> I32 {
    count()
}
```

```text
// src/census.bs
import shapes::Point;

export function count() ~> I32 {
    Point::seen()
}
```

`shapes` imports `census`, which imports `shapes`. The modules are constructed in the order `census`, `main`, `shapes`: neither import is a request, and the only block runs in `shapes`, on its own class, so nothing is constructed on demand. After construction, `Point::seen()` in `main` and `census` resolves to the injected static function, which returns 1. The LLVM module `shapes_demo` (with `project shapes_demo;`) holds `@"census::count"`, `@"shapes::Point::seen"`, `@"shapes::total"` and `@backseat.main`.

#### A cross-module cycle (3c.1 companion, rejected)

```text
// src/a.bs
import b::two;

export function one() ~> I32 { 1 }

comptime {
    two();
}
```

```text
// src/b.bs
import a::one;

export function two() ~> I32 { 2 }

comptime {
    one();
}
```

`a` comes first. Its block's body calls `two`, so checking the body requests the signature of `b`'s `two`: `b` is constructed inside that request. `b`'s block calls `one`, a request into `a`, which is Processing: a cycle. One `E0041` in `src/a.bs` at 6:5, ``circular compile-time dependency between modules `a` and `b` ``, labeled ``needs module `b` finalized``, with the secondary label ``needs module `a` finalized`` at 6:5 in `src/b.bs` and the note ``cycle: a::comptime@5:1 → module b → b::comptime@5:1 → module a``. Both blocks fail and roll back without diagnostics of their own; `b` and `a` become Finalized. The fixture's expectation:

```toml
[compile]
outcome = "failure"

[[diagnostics]]
severity = "error"
code = "E0041"
message = "circular compile-time dependency between modules"
file = "src/a.bs"
line = 6
column = 5
```

With `a`'s block removed, the program is valid: `a` is constructed first (it has no block), so `b`'s block finds it Finalized and succeeds.

#### Finalize on demand (3c.1 companion, exit status 2)

The program of decision 0024 §14 under `src/` (`src/main.bs` and `src/tags.bs`). `main` comes before `tags`; its block calls `field_count(Tagged)`, reflection on a class of `tags`, so `tags` is constructed inside that call, its class-level block injects `b`, and `field_count(Tagged)` is 2.

#### Imports and names

```text
// src/main.bs
import shape::Point;
import shapes::Pointt;
import census::helper;
import census::count;

function count() ~> I32 {
    0
}

function main() ~> I32 {
    count()
}
```

```text
// src/census.bs
function helper() ~> I32 {
    1
}

export function count() ~> I32 {
    helper()
}
```

With `src/shapes.bs` holding `export class Point { x: I32; }`: `E0066` at 1:8, ``no module `shape` in this project``; `E0066` at 2:16, ``no declaration `Pointt` in module `shapes` ``; `E0067` at 3:16, ``function `helper` of module `census` is not exported``, with the label "declared here without `export`" at 1:10 in `src/census.bs`; `E0004` at 6:10, ``the name `count` is defined more than once``, "declared again here", with "first imported here" at 4:16.

#### Unsupported forms

```text
import shapes::*;
import shapes::Point as P;
import geometry::shapes;
import shapes::Point::seen;
```

`E0023` at 1:16 (glob), at 2:22 (`as`), at 3:8 (``importing modules is not supported yet``, with `geometry::shapes` a module) and at 4:23 (``importing class members is not supported yet``, from `seen` on). In a single file, lines 1 and 2 keep their syntax errors, and lines 3 and 4 are `E0065` at column 1 (an import with a syntax error gets no `E0065`, owner R9).

#### An ambiguous first segment

```text
// src/census.bs
function shapes() ~> I32 {
    0
}

export function count() ~> I32 {
    shapes::size()
}
```

With `src/shapes.bs` exporting `function size`: `E0068` at 6:5, ``the name `shapes` is ambiguous``, with the notes ``it can be the function `shapes` of this file`` (secondary label at 1:10) and ``it can be the module `shapes` (`src/shapes.bs`)``, and the help ``rename the function `shapes` ``. `import shapes::size;` and a call `size()` would also work after renaming; an import's path never consults the file's names.

#### An exposed class

```text
// src/shapes.bs
class Hidden {
    x: I32;
}

export class Shape {
    h: Hidden;
}
```

`E0069` at 6:8, ``exported class `Shape` exposes the class `Hidden`, which is not exported``, with the label "declared here without `export`" at 1:7 and the help ``export `Hidden` ``. `export function Get() ~> Type { Hidden }` in the same file is valid.

#### Extern functions in several modules

```text
// src/a.bs
export unsafe extern function putchar(c: I32) ~> I32;
```

```text
// src/b.bs
unsafe extern function putchar(c: I32) ~> Unit;
```

`E0070` at 1:24 in `src/b.bs`, ``extern function `putchar` is declared with different signatures``, labeled ``declared as `(c: I32) ~> Unit` here``, with ``first declared as `(c: I32) ~> I32` here`` at 1:31 in `src/a.bs`. With `~> I32` in both, the program has one declaration `declare i32 @putchar(i32)`, which both modules' calls use.

#### A missing entry point

A project whose `src/` holds only `shapes.bs`, with `function main() ~> I32 { 0 }` in it: `E0001` at 1:1 in `project.bs`, ``no `main` function found``, with the notes ``the entry point is `function main` in `src/main.bs`, which does not exist`` and ``function `main` of module `shapes` is not the entry point``, and the help ``add `src/main.bs` with `function main() ~> I32 { … }` ``.

#### A declaration named like a child module

`src/geometry.bs` with `function shapes() ~> I32 { 0 }` beside `src/geometry/shapes.bs`: `E0004` at 1:10 in `src/geometry.bs`, ``the name `shapes` is also the name of the module `geometry::shapes` ``.

#### Formatting imports

```text
// geometry helpers

import shapes::Point; // the class
// counts the points
import census::count;
function main() ~> I32 {
    0
}
```

becomes

```text
// geometry helpers

// counts the points
import census::count;
import shapes::Point; // the class

function main() ~> I32 {
    0
}
```

The first comment is a header (a blank line separates it from the first import) and stays first; `// counts the points` moves with its import, and the trailing comment stays on its line. Without the blank line after `// geometry helpers`, it would be a leading comment of `import shapes::Point;` and move with it.

## Alternatives

The owner chose among options on #371; the alternatives below are the ones not chosen, followed by those of the details that the owner accepted in round 9.

- **Project file format** (owner Q1): **TOML** (`backseat.toml`) is familiar and has a parser crate, but it would be a second configuration language beside Backseat, which is meant to grow compile-time configuration; an **empty marker file** cannot hold the name and would need a format change later.
- **Contents** (owner Q2): an **entry module** or other settings in the project file add options that 3c does not need; a fixed `src/main.bs` and one name suffice.
- **Modules next to the project file** (owner Q3): `project.bs` would then sit among the modules and need an exception; `src/` keeps the module tree free of configuration and leaves room for other directories.
- **Finding the project by searching parent directories** (owner Q4): convenient, but it makes the meaning of `backseat build a.bs` depend on files outside the argument, and a single file inside a project could no longer be compiled on its own.
- **Only the top level of `src/`, or following symbolic links** (owner Q5): a flat tree would leave the hierarchy that module paths describe unused; following links can create loops and modules outside the project.
- **A file or a directory, but not both** (owner Q6): forbidding `geometry.bs` beside `geometry/`, or a file inside the directory (`geometry/mod.bs`), would need a second spelling of one module.
- **Any file name, or a mapping of `-` to `_`** (owner Q7): a name that is not an identifier could not be written in a path; a mapping makes the module's name differ from its file.
- **An entry module named in the project file, or `main` anywhere** (owner Q8): the first is a setting 3c does not need; the second would need a rule for several `main`s.
- **Modules first, or the file's names first, for a path's first segment** (owner Q9): either silently changes the meaning of a path when a module or a function is added; the ambiguity error reports it.
- **Qualified names only as callees** (owner Q10): would forbid `p: shapes::Point;` and need imports for every type of another module.
- **Importing modules and members** (owner Q11): needs rules for module values and member visibility that 3c does not have.
- **Warnings for unused imports, or a new code for conflicts** (owner Q12): warnings are a linter concern; a conflict is a name defined twice, which `E0004` already reports.
- **Checking exposed types later** (owner Q13): programs accepted now would break when the check came; rejecting now follows the guiding principle.
- **`export` after `unsafe`** (owner Q14): `unsafe extern` is one unit of the C declaration, and `export` concerns every declaration form alike.
- **A mangling scheme, or qualified names only for modules other than `main`** (owner Q15): mangling is needed for separate compilation, which 3c does not do; one rule for every module is simpler and keeps `main::helper` from colliding with an extern C function.
- **Rejecting every extern function declared in two modules** (owner Q16): would force all extern declarations of a C function into one module.
- **File names as prefixes of unit names** (owner Q17): `src/a.bs: comptime@5:1` mixes file system and language names; module paths match the symbols.
- **One store per module** (owner Q18): AST IDs would no longer be unique, and the creation-log keys would need a module part.
- **One `load` that detects the mode** (owner Q19): a separate entry point keeps single-file mode unchanged.
- **Stopping at the first module with a syntax error** (owner Q20): one typo would hide every other module's diagnostics.
- **Expectations inside the fixture directory** (owner Q21): would break the pair rule that every other fixture follows.
- **Treating imports as requests** (owner Q22): every circular import would become a cycle.
- **A queue of deferred blocks instead of nesting** (owner Q24): a suspended interpreter run would have to be stored and resumed, which the interpreter does not support; nesting reuses the host call, bounded by the existing limit.
- **Constructing the requested module inside the requester's transaction** (owner Q25): a rollback of the requester would undo another module's construction, which then would have to run again, and blocks would no longer run at most once.
- **Leaving a module with a failed block unfinalized, or constructing only imported modules** (owner Q26): the first makes every later request fail; the second would leave errors in unused modules unreported.
- **A new code for the cross-module cycle** (owner Q23): it is the same kind of fix as `E0041`: break the dependency.
- **A `--module` option for dumps** (owner Q27): useful for large projects, not needed for the fixtures of 3c.1.
- **Keeping the author's order of imports** (owner Q28): sorting gives one canonical form and fewer merge conflicts.
- **Reserving only `self` and `super`** (owner R8.5): the draft proposed these two, after Rust; the owner reserved `this` as well and left the spelling of relative paths to the record that introduces them. Backseat writes the instance `self` and the enclosing type `Self` ([#379](https://github.com/mgerhold/backseat/issues/379), owner 2026-12-26, which reverses #156), so with `self` as the receiver, Rust's `self::` is a natural candidate for relative paths later; the reservation of `self`, `this` and `super` stays as decided. **Input for that record** (survey, #371, 2026-12-26): `this` (C++, Java, C#, JavaScript/TypeScript, Kotlin, Dart) and `self` (Python, Rust, Swift, Carbon, Mojo) are both common for the instance; only Rust has keywords for module-relative paths (`self::`, `super::`); Python and Mojo use `.` and `..`, JavaScript/TypeScript and Nim `./` and `../`, and most other languages have no relative form; `super` names the base class in Java, Kotlin, Swift, Dart, JavaScript and Python, a meaning Backseat may want with inheritance.
- **The executable in the working directory** (owner R8.6): decision 0006 §8 wrote `./<stem>` into the working directory. For a project, `./<name>` collides with the project directory when `build` runs in its parent and both have the same name; a `build/` directory in the project never collides with the sources. Writing a single file's executable next to its source keeps both modes alike: the output depends on the input's location, not on where the command runs.
- **Details (owner R9):**
  - **`project` as a reserved keyword:** would invalidate every function or class named `project` for a word that only `project.bs` needs (R9.1).
  - **Checking `export` on paths to one's own module:** would make `shapes::helper()` in `shapes.bs` mean something else than `helper()` (R9.11).
  - **Allowing `export function main` in `src/main.bs`:** no module can use the entry point, so the `export` could only mislead (R9.12).
  - **`E0055` for module names:** the fix is renaming a file, and the diagnostic has no source span, so a code of its own fits the "one code per kind of fix" rule.
  - **Searching for a project file to improve `E0065`'s note:** contradicts owner Q4's "no search".
  - **A request into a Processing module that waits instead of failing:** in a single-threaded scheduler that module can only finish after the requester, so waiting would never end.
  - **An entry point found by BIR name:** the name `main::main` would hard-code the module `main` into code generation; recording the entry keeps the rule in sema.

## Consequences

- **Documents changed with this record:** this record, the book's summary, the dated notes of [§20](#20-amendments) in decisions 0002, 0005, 0006, 0008, 0010, 0011, 0014, 0016, 0020, 0022 and 0024, the language design record §17 and the roadmap §5.3.1. Development §6.1 follows with the implementing tasks.
- **Proposed implementation tasks of 3c.1** (the story and tasks are created after this record is accepted; each adds its diagnostics, tests and documentation, and every bug fix a regression test):
  1. **Syntax:** the keywords `import` and `export`, the contextual `project`; import declarations, `export`, paths with several segments; the project-file entry; recovery; `E0021`, `E0023`, `E0055` for the project name, `E0063`; the lossless corpus.
  2. **AST:** one store with one root per module, import nodes, the export flag, lowering into the shared store in module-path order; the AST dump with headings.
  3. **Driver and CLI:** the default output of `build` (owner R8.6): `<project directory>/build/<name>` for projects, next to the source file in single-file mode, with the CLI help, the README and the examples' commands updated; the project file, the walk of `src/`, module names (`E0064`), `E0062`, `Compilation::load_project` and the in-memory constructor, the multi-file source map, the order of diagnostics, the project's name in the output, the module and the summary; `check`, `build`, `dump` and `fmt` with directories, `project.bs` and no argument; `E0026`–`E0030` extended.
  4. **Name resolution across modules:** the project input of the database, module namespaces, imports, qualified paths, the first-segment rule, export checks, exposed types; `E0004`–`E0006` extended, `E0065`–`E0069`; `E0001` for projects, `E0071`.
  5. **The scheduler:** lifecycle states, per-module construction in module-path order, requests, nested construction inside the host call, one transaction per running block of each module, the nesting limit across modules, cancellation, `E0041` across modules; qualified unit and created-type names and the fixed order.
  6. **Code generation:** qualified BIR names, the recorded entry function, merged extern declarations (`E0070`), the module name.
  7. **Fixtures:** multi-file fixtures and the `file` key in `backseat-fixtures` and the driver's fixture runner; the companion fixtures of 3c.1 in `tests/modules/`.
  8. **Formatter and editor:** sorted imports, `export`, `project.bs`, `fmt` on projects; the TextMate grammar; document symbols; `project.bs` in the language server.
  9. **Validation of 3c.1** (C8) and its evidence on the epic.

  Tasks 1 and 2 come first; 3 and 4 depend on them; 5 on 4; 6 on 4; 7 on 3; 8 on 1. Tasks 5 and 6 can run in parallel.
- **Behavior that changes for existing programs:** in single-file mode, `import` and `export` become keywords, `export function main` becomes `E0071`, `E0026`'s message names directories, and `build` writes the executable next to the source file instead of into the working directory (owner R8.6), which changes the commands in the README, the roadmap and the editor's documentation (`backseat build examples/hi.bs && ./examples/hi`).
- **Left to later records:** initialization, hooks and edit ownership (0026); dependency tracking (0027); the language server's projects and semantic services, including quick fixes that add imports (0028, owner R9.7); relative imports, aliases, globs, re-exports, module visibility and member access control ([decision 0024 §19](0024-milestone-3c-plan.md#19-out-of-scope)).
