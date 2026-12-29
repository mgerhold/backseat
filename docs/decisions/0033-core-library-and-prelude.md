# 0033 — The `core` library, arithmetic, the prelude and activation (Milestone 4)

## Status

*Accepted* (approved by the project owner as a whole on 2026-12-29 in the review of PR [#480](https://github.com/mgerhold/backseat/pull/480); drafted 2026-12-29 for [#478](https://github.com/mgerhold/backseat/issues/478)). This is the second topic record of [decision 0031](0031-milestone-4-plan.md) ([§19](0031-milestone-4-plan.md#19-topic-records), item 2); its rules are what tasks 3, 4, 5, 8 and 10 of [decision 0031 §20](0031-milestone-4-plan.md#20-task-plan) implement. Decision 0031, the owner's answers on [#475](https://github.com/mgerhold/backseat/issues/475) and [decision 0032](0032-operator-syntax.md) (accepted 2026-12-29) are binding and are not decided again here, except where the owner changed them on #478.

The project owner answered the questions of this record before drafting, in comments on #478 (2026-12-29): "Owner decisions, round 1" holds Q2–Q4, "round 1 continued" Q1 and the amended Q4, "round 2" Q5–Q8, "round 3" Q9–Q12, the comment "Defaults the draft will take" the defaults D1–D17, and "round 4" Q13 and Q14, in which the owner confirmed D1–D17 as a block. The column "Source" in the overview records where each rule comes from:

- "owner (Qn)" is answer Qn on #478 (Q4 as amended in "round 1 continued");
- "owner (Dn)" is default Dn as confirmed by Q14;
- "owner (K)" is the general rule on contextual keywords of [decision 0032](0032-operator-syntax.md) (#477, round 3): new syntax introduces contextual keywords wherever the grammar allows it, and a word is reserved only when a contextual reading is impossible or ambiguous; the owner's explicit exception is `true` and `false` (Q9);
- "0031 §n" and "0032 §n" are rules of those records, restated so that this record is complete;
- "proposed" marks a rule that this record adds where the answers are silent, accepted with the record unless the review changes it; the ones that touch an answer's reading are listed again in [§17](#17-open-points-for-the-owner).

The code numbers **`E0080`–`E0082`** are fixed by this record (record 0032 ended at `E0079`). Message wordings are initial wordings, as in earlier records. The spellings of this record are **final** for Milestone 4 (decision 0031 left them to this record), except the spelling of attributes, which is record 0036's ([§3](#3-intrinsic-declarations)).

This record amends [decision 0002](0002-test-fixture-conventions.md) (§3, §4: trapping runs), [decision 0005](0005-milestone-1-grammar.md) (§4: `true` and `false`; §5: the built-in scope), [decision 0008](0008-formatting-rules.md) (the prelude directive and operator imports), [decision 0010](0010-interpreter-and-host-interface.md) (§8, §9: the overflow error), [decision 0015](0015-capability-gate.md) (§5: intrinsics declared in `core`, compile-time-only per intrinsic, lowering), [decision 0020](0020-classes-and-type-values.md) (§2: `class Name;`), [decision 0025](0025-modules-imports-and-the-scheduler.md) (§4, §6, §7, §9, §10, §11, §17, §18), [decision 0028](0028-ide-semantic-services.md) (§3, §8, §9, §10, §12, §15), [decision 0031](0031-milestone-4-plan.md) (§6, §7, §12, §15, §17, §20 and the grammar), [decision 0032](0032-operator-syntax.md) (the operator-import spelling and the import helps), the [language design record](../language/language-design-decisions.md) (§19.1, §25.2), the [architecture document](../architecture/architecture.md) (§3.3, §13) and the [development guide](../architecture/development.md) (§2, §2.2); see [§16](#16-amendments). Each amended document gets a dated note (2026-12-29, *proposed*) that links this record.

Amended 2026-12-29 (by [decision 0034](0034-transformers-and-expansion.md), [#481](https://github.com/mgerhold/backseat/issues/481), *accepted* 2026-12-29): for `core`'s operators, a label that would point into `core`'s literal moves to the use, the overflow label of `E0082` (arithmetic overflow) included, and a syntax error in the output of a `core` transformer is `E0034` (an internal compiler error) ([§6](#6-overflow), [§17](#17-open-points-for-the-owner) point 6); a prelude directive in generated code is `E0083` (a grammar declaration in generated code) ([§8](#8-the-prelude-directive)); `core`'s private transformers named by plain name stay valid; see [decision 0034 §9](0034-transformers-and-expansion.md#9-generated-code), [decision 0034 §11](0034-transformers-and-expansion.md#11-labels-and-traces).

Amended 2026-12-29 (by [decision 0036](0036-attributes.md), [#483](https://github.com/mgerhold/backseat/issues/483), *accepted* 2026-12-29): attributes stand before `export`, each on its own line, so `core`'s intrinsic declarations take two lines each (`[[intrinsic::I32]]`, then `export class I32;`), and this record's one-line examples are read that way ([§3](#3-intrinsic-declarations), [§15](#15-formatting-and-editor), [Examples](#examples)); task 9a no longer needs task 1, only record 0036 ([§3](#3-intrinsic-declarations)); `attribute_list` in the [Grammar](#grammar) is `{ attribute }` of [decision 0036](0036-attributes.md#grammar); see [decision 0036 §15](0036-attributes.md#15-formatting), [§18](0036-attributes.md#18-tasks-and-interim-states).

## Context

Decision 0031 plans Milestone 4 and leaves to this record ([§19](0031-milestone-4-plan.md#19-topic-records), item 2):

- the layout of `library/core/`, the embedding crate and the dependency boundary for the formatter, the reserved name, `core` in single-file mode and in source maps, dumps and diagnostics;
- whether the bootstrap built-in scope moves into `core` (decided yes by the owner, 0031 §23 point 3), and how intrinsics are declared there;
- the arithmetic intrinsics: names, signatures, BIR form, interpreter semantics, LLVM lowering with overflow checks, the program error and its code, the trapping run in the fixture convention;
- the prelude's contents, the directive's spelling and position, opt-out, operator imports, activation and conflicts and their diagnostics;
- building a module's operator set syntactically (the API shared by the compiler, `backseat fmt` and the language server), the conservative fallback, and the reading of project files by the syntax services (an amendment of decision 0028 §3).

**Already decided** (restated where needed): `core` is written in Backseat in `library/core/`, embedded in the compiler and mounted as the module root `core`, a reserved module name (`E0064`), available in single-file mode, where an import from `core` is no `E0065` (0031 §6); a default prelude activates `core`'s operators, other operators are activated by explicit import, a module opts out by a directive, and replacing means opting out and importing explicitly (0031 §7, §23 points 2 and 4); a module's own operators are active in it (0031 §23 point 4); operator sets are built from the preamble, the prelude and a structural parse, without executing code (0031 §8); arithmetic `+`, `-`, `*`, prefix `-` over narrow intrinsics that both the interpreter and native code implement, overflow a program error at compile time and a trap at runtime, and the pipeline `x |> f` (0031 §12); the run characters, the declarations, the group relation over every precedence declaration of the program, the operator environment and `E0076`–`E0079` (decision 0032).

**What the code has today:** a provisional built-in scope in `backseat-sema/src/builtins.rs` holds `I32`, `Unit`, `TokenSequence`, `Type` and the eight intrinsics (`read_env`, `inject`, `field_count`, `FieldType`, `field_name`, `same_type`, `Memoize`, `on_class_complete`), consulted after the file's names (decision 0005 §5); every `Intrinsic` is compile-time-only and native code lowers its terminator as a trap (decision 0015 §5); the runtime call graph exists in `backseat-sema/src/runtime.rs` for `E0048`; the checked BIR program holds every checked function, and `dump bir`, `dump llvm-ir` and native code contain all of them, compile-time-only ones with a trapping body; the fixture format knows only an exit status (decision 0002 §3).

Guiding principle, as in decisions 0005, 0025, 0031 and 0032: **accept the smallest set of programs that runs the reference program and the companion fixtures of Milestone 4, and reject everything else.**

## Decision

### Overview

| # | Question | Rule | Source |
| --- | --- | --- | --- |
| 1 | Layout and embedding | one module `core` from the single file `library/core/core.bs`, embedded with `include_str!` and an explicit file list; the release build reads `library/` | owner (Q2, D1) |
| 2 | `core` in every program | loaded, checked and lowered with every compilation and IDE analysis; no prelude in `core` itself; a failure in `core`'s own sources is `E0034`; symbols `core::…` | owner (D2–D5), 0031 §6 |
| 3 | Intrinsic declarations | compiler-recognized attributes `[[intrinsic::<name>]]`, valid only in `core`; `class Name;` is a general shorthand; bodyless and signature-less intrinsic functions; checked against the compiler's table; `E0080`, `E0081` | owner (Q1), proposed (details) |
| 4 | `core`'s contents and the prelude | four types, eight exported intrinsics, four groups, `+ - *`, prefix `-`, `\|>`; four private arithmetic intrinsics; the prelude is everything `core` exports | owner (Q3, Q5, D10) |
| 5 | The arithmetic intrinsics | `add_i32`, `sub_i32`, `mul_i32`, `neg_i32`; the existing intrinsic terminator; computed by the interpreter, lowered with LLVM's overflow intrinsics and a trap; compile-time-only per intrinsic | owner (Q5, Q6) |
| 6 | Overflow | a program error `E0082` at compile time and in `interpret_main`, a trap in native code | owner (Q6, D11, Q8) |
| 7 | Trapping runs in fixtures | `trap = true` in `[run]`, exclusive with `exit-status`; the differential check expects a program error | owner (Q7) |
| 8 | The prelude directive | `prelude = false;` as the first item of a file; `prelude = true;` is the default; `true` and `false` become reserved keywords | owner (Q9, K) |
| 9 | Names from the prelude | lowest priority; printed plain when reached through the prelude, with their path otherwise; imports help for `core` | owner (Q3, Q4, D6, D8, D17) |
| 10 | Operator imports | `import path::operator <symbol>;` brings every exported fixity; conflicts `E0004`; no glob reading | owner (Q10, D7) |
| 11 | Operator sets | own declarations, explicit imports, then the prelude; groups resolved in the declaring module; known-but-unresolved symbols; import helps; the builder's API and stage | owner (D9, D12, D13), proposed (API) |
| 12 | The crate | `backseat-library`: the embedded sources and the operator-set builder; depends only on `backseat-base`, `backseat-diagnostics` and `backseat-syntax` | owner (Q11) |
| 13 | Locations inside `core` | the source name `<core>/core.bs` in the CLI; the read-only virtual document `backseat-core:/core.bs` in the editor; hover with the leading comments | owner (Q12, Q1), proposed (protocol) |
| 14 | Runtime-reachable lowering | only `main` and the functions it reaches at runtime are lowered, dumped as BIR and emitted, for every module; `dump bir --comptime` adds the functions compile-time evaluation called; dumps of tokens, CST and AST show only the program's modules | owner (Q13), proposed (BIR dump, roots) |
| 15 | Formatting and editor | the directive first, then the sorted imports; `backseat fmt <file>` stays single-file; TextMate scopes | owner (D14, D15, D16), proposed (editor) |
| 16 | Amendments | decisions 0002, 0005, 0008, 0010, 0015, 0020, 0025, 0028, 0031, 0032; design record; architecture; development | owner (Q1–Q14) |
| 17 | Open points | points where the answers meet a case they do not name | proposed |

### 1. Layout and embedding

- **One module** (owner Q2): `core` is **one module** in Milestone 4, read from the single file **`library/core/core.bs`**; every name it declares is `core::<name>`. `library/core/` plays the role that `src/` plays for a project (decision 0025 §3): children such as `core::text` can follow later as `library/core/core/text.bs`, under decision 0025's rule that a file and a directory of one name are both allowed (proposed reading of "under decision 0025's rule for `src/`").
- **Embedding** (owner D1): the compiler embeds the sources with **`include_str!`** and an **explicit list of files**; no new external crate. A test of the embedding crate ([§12](#12-the-crate)) walks `library/core/` and checks that the list names exactly its `.bs` files, so a file added to the directory but not to the list fails the tests.
- **Release build** (owner D1): the source filter of `backseat-dist` (`nix/backseat-dist.nix`, development §4.3) includes `library/`, so the release archive builds with the same sources.
- **Formatted and documented** (owner D16): `core`'s sources are formatted (a test runs the formatter's check on them, as `backseat fmt --check` does), and each type and intrinsic has a leading comment that documents it ([§13](#13-locations-inside-core)) and a row in development §6 (C17), added by the implementing tasks.

### 2. `core` in every program

- **A module of every program** (owner D2): `core` is loaded, lowered into the program store and checked with **every compilation** (both modes) and **every analysis of the language server**, as every project module is (decision 0025 Q26). Nothing about `core` is cached across analyses (decision 0028 §3, D2). Requests into `core` (running one of its transformers, record 0034) are ordinary module requests (decision 0025 §14), and dependency tracking treats `core` as a module (decision 0027).
- **Its place among the modules** (proposed): `core` takes its place in the module-path order (decision 0025 §13) like a top-level module, so it is constructed between `census` and `derive`, for example; it has no compile-time blocks, so its construction only fixes its declarations. Its file is added to the source map **after** the program's own files ([§13](#13-locations-inside-core)), so the file IDs of `project.bs` and the modules do not change.
- **No prelude in `core`** (owner D3): `core`'s own module has no default prelude, as if it began with `prelude = false;`; its own declarations, operators and groups are active in it (0031 §23 point 4), so its sources name `I32` and `Additive` without a path.
- **Failures in `core`'s own sources** (owner D4): a lexical, syntax or semantic diagnostic of `core`'s written sources, and every failed check of an intrinsic declaration ([§3](#3-intrinsic-declarations)), is an **internal compiler error** (`E0034`), never a user diagnostic; tests of the embedding crate and of sema catch it. This concerns `core` as written. Diagnostics about code that `core`'s transformers produce at a use site (an operand of the wrong type, an overflow) are the program's diagnostics, with labels as record 0034 decides (see [§17](#17-open-points-for-the-owner), point 6).
- **Symbols** (owner D5): functions of `core` are qualified `core::…` in BIR names and LLVM symbols in **both** modes; single-file mode keeps plain names for the file's own declarations (decision 0025 Q15). In Milestone 4 no function of `core` is reachable at runtime ([§14](#14-runtime-reachable-lowering)), so no `core` symbol appears in native code; the rule shows in `dump bir --comptime` (`core::add`).
- **Restated** (0031 §6): `core` is a reserved module name (`src/core.bs`, `src/core/` are `E0064`, an invalid module name); `core` is a top-level module in both modes for the first-segment rule (`E0068`, an ambiguous first segment); an import from `core` is allowed in a single file (no `E0065`, an import in a single file).

### 3. Intrinsic declarations

- **Intrinsic attributes** (owner Q1): `core` declares the primitive types and the intrinsics with **compiler-recognized attributes** in the built-in attribute namespace **`intrinsic::`**:

  ```text
  [[intrinsic::I32]] export class I32;
  [[intrinsic::read_env]] export function read_env(name: TokenSequence) ~> I32;
  [[intrinsic::Memoize]] export function Memoize;
  ```

  The compiler recognizes `intrinsic::<name>` itself and runs no handler, unlike the class attributes of decision 0031 §13. The attribute brackets and their position (before `export`, as the owner's example writes it) are **record 0036's**: if record 0036 places attributes differently, `core`'s sources follow it, and this record's examples are read with 0036's spelling.
- **Valid only in `core`** (owner Q1): an `intrinsic::` attribute in any other module or a single file is the new code **`E0080`** (an intrinsic declaration outside `core`), ``intrinsic declarations are only allowed in the `core` library``, labeled on the attribute's path, with the note ``attributes in `intrinsic::` mark the compiler's built-in types and functions``. The declaration it is attached to declares nothing further (a body-less function then gets no `E0081`).
- **The namespace is recognized by its first segment** (proposed): an attribute path whose first segment is `intrinsic` is always the built-in namespace, in every module. To keep this unambiguous, **`intrinsic` becomes a reserved top-level module name**, like `core`: `src/intrinsic.bs` and `src/intrinsic/` are `E0064` (an invalid module name), with the note ``reserved for intrinsic attributes`` ([§17](#17-open-points-for-the-owner), point 1).
- **`class Name;`** (owner Q1): **a general shorthand for an empty class** `class Name {}`, in every module and for every class, not only intrinsic ones: `export class Marker;` declares a class without fields, static functions or blocks. It is a declaration form of the top level and of class bodies wherever a class declaration may stand (decision 0020 §2); an anonymous class expression keeps its braces (`class;` in a type position is `E0021`, an unexpected token). A class written `class Name;` is complete when its declaration has been processed; hooks and class attributes apply to it as to `class Name {}`, and they may inject members into it. The formatter keeps the form that was written (it never adds or removes tokens): `class Marker;` on one line.
- **Intrinsic types** (owner Q1): `[[intrinsic::I32]] export class I32;` declares that `core::I32` **is the built-in type** `I32` (and likewise `Unit`, `TokenSequence` and `Type`). The declaration must use the shorthand; such a type is no user class: it has no fields (`field_count(I32)` stays 0), no static functions (`E0059`, a path that names no static function, ``type `I32` has no static functions``, as today), no "class complete" event and no hooks; reflection on it stays as today. Its identity is the built-in type's, so `same_type(I32, core::I32)` is 1.
- **Intrinsic functions** (owner Q1): a **function declaration without a body** (ending in `;` after its signature) is allowed **only with an intrinsic attribute**. Two intrinsics whose signature depends on the call, **`Memoize`** and **`on_class_complete`**, are declared **without a signature** (`function Memoize;`), again only with the attribute. An intrinsic function keeps the rules of decision 0015 §5: it is no value (`E0008`, an intrinsic that is not called), it can only be called, and its special argument rules (`Memoize(Box)`, `on_class_complete(handler)`, `read_env`'s identifier) are those of decisions 0015, 0022 and 0026. A declaration of the program that shadows an intrinsic's name shadows it as today (decision 0015 §5).
- **The table** (owner Q1; details proposed): the compiler keeps one table of intrinsics, each with its name, its kind (type, function with a signature, function without a signature) and, for functions with a signature, its parameter types and return type. For each `intrinsic::` attribute in `core` it checks that the name is in the table, that the declaration's kind and its declared name match the entry (`[[intrinsic::I32]] class I32;`, not `class Int;`), and that the **written signature** has the table's parameter types (in order) and return type; parameter names are free and show in hover. Every intrinsic of the table is declared exactly once. A failed check is an internal compiler error (`E0034`, [§2](#2-core-in-every-program)), since only `core` can hold the attribute.
- **Body-less functions elsewhere** (proposed): the structural parser accepts a top-level function declaration that ends in `;` instead of a body, with or without a signature; semantic analysis reports every one that is not an intrinsic declaration of `core` as the new code **`E0081`** (a function without a body), ``function `f` has no body``, labeled on the `;`, with the help ``add a body: `{ … }` `` and the note ``only the intrinsic declarations of `core` have no body``. Before this record such a declaration was `E0021` (``expected `{`, found `;` ``); a rejected program gets a new message. In a class body, a static function without a body stays `E0021`. Extern declarations keep their own form (decision 0017 §3).
- **Source locations** (owner Q1): every intrinsic has a source location in `core`, its leading comment as documentation, hover and go-to-definition ([§13](#13-locations-inside-core)).
- **Task order** (owner Q1): the **syntax part of attributes** (attribute lists before declarations, their AST node, dumps and formatting; record 0036) moves **before** the `core` task. This amends [decision 0031 §20](0031-milestone-4-plan.md#20-task-plan): task 9 is split into **9a, attribute syntax** (needs task 1 and record 0036; attribute lists before `class` and `function` declarations at the top level, the AST node, formatting and dumps) and **9b, class handlers** (needs 9a; the handler run of decision 0031 §13); **task 4 needs 9a**. Between 9a and 9b, an attribute other than `intrinsic::` on a class is `E0023` (not supported yet), ``attribute handlers are not supported yet``, an interim state listed by task 9a's PR. **Record 0036** must therefore decide the syntax of attributes before `function` declarations as well as before `class` declarations (its rules for other attributes on functions, `E0023` in 0031 §13, stay its own), and its acceptance is needed before task 4 starts.
  *Amended 2026-12-29 (by [decision 0036 §18](0036-attributes.md#18-tasks-and-interim-states), #483, accepted 2026-12-29):* task 9a needs only record 0036, not task 1, since attributes need no lexer change; it covers every position of [decision 0036 §4](0036-attributes.md#4-where-attribute-lists-may-stand). Attributes stand before `export` on their own lines, so the examples above are formatted as two lines each ([decision 0036 §15](0036-attributes.md#15-formatting)).

### 4. `core`'s contents and the prelude

- **Exported** (owner D10, Q3):
  - the **four types** `I32`, `Unit`, `TokenSequence` and `Type`;
  - the **eight existing intrinsics** `read_env`, `inject`, `field_count`, `FieldType`, `field_name`, `same_type`, `Memoize` and `on_class_complete`, with today's signatures (written with parameter names that follow the naming convention, `field_count(T: Type) ~> I32`, decision 0020 §10);
  - the **groups** `Pipeline` < `Additive` < `Multiplicative` < `Negation`, where `Negation` is the group of prefix `-` (decision 0032 §9): `-a * b` is `(-a) * b`;
  - the **operators** `+`, `-` and `*` infix and left-associative (`+`, `-` in `Additive`, `*` in `Multiplicative`), prefix `-` in `Negation`, and `|>` in `Pipeline`, left-associative: `x |> f |> g` is `g(f(x))`.
- **Not exported** (owner Q5, D10): the **four arithmetic intrinsics** `add_i32`, `sub_i32`, `mul_i32` and `neg_i32` ([§5](#5-the-arithmetic-intrinsics)), and the **transformers** of the operators (`add`, `subtract`, `multiply`, `negate`, `pipe`; 0031 §4: a transformer need not be exported). Users reach arithmetic only through the operators; the transformers reach the intrinsics through bound names (`#add_i32`, 0031 §11, record 0035). Prefix `-` expands to `neg_i32` (owner Q5).
- **The prelude** (owner Q3): the default prelude is **everything `core` exports**: its names (types and intrinsics), its groups and its operators. It is active in every module and single file, except `core` itself ([§2](#2-core-in-every-program)) and a file with `prelude = false;` ([§8](#8-the-prelude-directive)), which loses **all** of it, `I32` included.
- **The smallest `I32`** (owner Q8; 0032 Q10): there are no negative literals; `-2147483648` is `E0009` (an integer literal out of range) with the help of decision 0032 §16 ``the smallest `I32` is written `-2147483647 - 1` ``; the leading comment of `I32` in `core` says so.
- **The language reference of `core`** (C17) is its source with its leading comments and the rows in development §6; no separate document is written.

### 5. The arithmetic intrinsics

- **Names and signatures** (owner Q5):

  | Intrinsic | Signature | Meaning |
  | --- | --- | --- |
  | `add_i32` | `(lhs: I32, rhs: I32) ~> I32` | `lhs + rhs`, checked |
  | `sub_i32` | `(lhs: I32, rhs: I32) ~> I32` | `lhs - rhs`, checked |
  | `mul_i32` | `(lhs: I32, rhs: I32) ~> I32` | `lhs * rhs`, checked |
  | `neg_i32` | `(operand: I32) ~> I32` | `-operand`, checked; overflows only for `-2147483647 - 1` |

  They are declared in `core` without `export` ([§3](#3-intrinsic-declarations), [§4](#4-cores-contents-and-the-prelude)) and are the **only new intrinsics** of Milestone 4 (C17).
- **BIR** (owner Q6): the **existing intrinsic call**, `TerminatorKind::Intrinsic`, with four new `Intrinsic` variants; `dump bir` shows `%3 = intrinsic add_i32(copy %1, copy %2) on_return bb1`. No new instruction or terminator is added.
- **Compile-time-only per intrinsic** (owner Q6): "compile-time-only" becomes a **property of each intrinsic** instead of every intrinsic. The four arithmetic intrinsics are **not** compile-time-only; the eight others stay compile-time-only. `E0048` (a compile-time-only operation reachable at runtime) no longer applies to the arithmetic ones, and a function that calls them is no compile-time-only function.
- **The interpreter** (owner Q6): computes them **itself**, without the host, as it does `same_type`: two's-complement `I32` arithmetic with an overflow check. An overflow fails the evaluation with the new **overflow program error** ([§6](#6-overflow)).
- **Native code** (owner Q6): codegen lowers them with LLVM's overflow-checking intrinsics **`llvm.sadd.with.overflow.i32`**, **`llvm.ssub.with.overflow.i32`** and **`llvm.smul.with.overflow.i32`**; negation is lowered as **`0 - x`** with `llvm.ssub.with.overflow.i32`. The overflow flag branches to a block that calls `llvm.trap` followed by `unreachable`; otherwise the result is stored and control continues at the terminator's return block. Only the overflowing path traps, not the whole function: these are the first intrinsics that native code implements (amending decision 0015 §5). The other intrinsics keep their trapping lowering.

### 6. Overflow

- **The code** (owner D11): the new code **`E0082`** (arithmetic overflow), a **program error** (decision 0010 §8): ``arithmetic overflow: `2147483647 + 1` does not fit in `I32` `` for addition, ``… `-2147483647 - 2` …`` for subtraction, ``… `65536 * 65536` …`` for multiplication, with the operands' values, and the **negation-specific** message ``arithmetic overflow: the negation of `-2147483648` does not fit in `I32` `` for `neg_i32` (owner Q5).
- **Labels** (owner D11): the primary label on the **operation**, ``overflows here``, which record 0034's provenance maps to the operator's **use site** (`a + b` as written), followed by the program-error frame labels of decision 0010 §8 (``in `f`, called here``). A label never points into `core`'s literal when the use site is known (point 6 of [§17](#17-open-points-for-the-owner)).
- **At compile time**: a `comptime` expression, a `comptime let` initializer, a block or a type position whose evaluation overflows reports `E0082` like every program error; `function main() ~> I32 { comptime 2147483647 + 1 }` fails to compile.
- **The interpreter's structure** (proposed): `EvaluationErrorKind` gains a variant for an arithmetic overflow that names the intrinsic and its operand values, so sema writes the message. `interpret_main` (decision 0010 §9) returns it as `InterpretError::Failed`, which the differential check of a trapping fixture expects ([§7](#7-trapping-runs-in-fixtures)).
- **At runtime** (owner D11, 0031 §12): `function main() ~> I32 { 2147483647 + 1 }` builds; the executable **traps without a message** (on x86-64 Linux, `llvm.trap` is `ud2`, so the process ends by `SIGILL`). Provisional until an `Optional` type exists (design record §20).

### 7. Trapping runs in fixtures

These rules amend decision 0002 §3 and §4 (owner Q7).

- **The key** (owner Q7): `trap = true` in `[run]`, **exclusive with `exit-status`** (one of the two is required; both, or `trap = false`, are harness errors):

  ```toml
  [compile]
  outcome = "success"

  [run]
  trap = true
  program-error = "E0082"   # optional
  ```

- **The native run** (owner Q7): must end by the **target's trap signal**; the harness takes the signal from the target configuration (`SIGILL` for `x86_64-unknown-linux-musl` and `x86_64-unknown-linux-gnu`). An exit with a status, another signal or a timeout fails the fixture. `stdout` and `timeout-seconds` keep their meaning; output that the program had not flushed when it trapped is lost, which is the program's behavior.
- **The differential check** (owner Q7): passes when the interpreted `main` **fails with a program error** (`InterpretError::Failed`); with the optional key **`program-error`** (proposed name; only with `trap = true`), its code must be the one named. A result value, `NotPerformed`, an internal error or an extern-call stop (decision 0017 §8, which then checks only the native run) are handled as today: the first three are mismatches.

### 8. The prelude directive

- **Spelling** (owner Q9): **`prelude = false;`** opts the file out of the default prelude. **`prelude = true;`** is valid and means the default (owner Q9, "proposed for the draft"); later the directive can accept other values, such as a prelude bundle.
- **Position** (owner Q9): the directive is the **first item of the file**: only comments may stand before it; imports, `init` and declarations follow. It is allowed in modules and single files, and in neither `project.bs` (`E0063`, a malformed project file) nor generated code (record 0034's code, 0031 §10).
- **Recognition** (owner Q9, K): `prelude` stays a **contextual keyword**: at the start of a top-level item, the identifier `prelude` directly followed by the run `=` (decision 0032 §2, a text-matched position) starts the directive; elsewhere `prelude` is an identifier (`function prelude() ~> I32 { 0 }` stays valid). The shape is a synchronization point of the structural parser, like the shapes of decision 0032 §4.
- **Errors** (owner Q9; details proposed), all `E0021` (an unexpected token):
  - after an import, `init` or a declaration: ``the prelude directive must be the first item of the file``, labeled on `prelude`, with the help ``move it before the imports``; it is **still applied**, so the file causes no cascade;
  - a second directive: ``the prelude directive can appear only once``, labeled on the second `prelude`, with the secondary label "first written here"; only the first counts;
  - another value: ``expected `true` or `false`, found `none` ``; the directive then counts as `prelude = true;`;
  - a missing `;` or `=`: the expected-token messages of the structural parser.
- **`true` and `false` become reserved keywords** (owner Q9; the owner's explicit exception to rule K: Boolean values are fundamental for control flow and will not come from a library). Outside the directive they **cannot be used yet**: in an expression, `true` or `false` is `E0023` (not supported yet), ``Boolean values are not supported yet``; as a name (a function, a parameter, a field, a binding, a class, a module file `src/true.bs`) it is a keyword where a name is expected: `E0021` as for every keyword (``expected a name, found `true` ``), and `E0064` (an invalid module name) for a file or directory. No program or fixture of the repository uses these names.

### 9. Names from the prelude

- **Lookup and shadowing** (owner D6; decision 0005 §5, decision 0025 R9.8): a plain name is looked up among the module's declarations and imports, **then in the prelude**. The prelude has the **lowest priority**: a declaration or an import shadows a prelude name silently, as a declaration shadows a built-in name today. The same holds for operators and groups ([§11](#11-operator-sets)): a module's infix `+` shadows `core`'s infix `+` there silently.
- **Paths** (design record §19.1): `core::I32` and `core::Additive` are always available, with or without the prelude.
- **The first-segment rule** (owner D8): a prelude name counts as a **built-in name** of decision 0025 §7: `inject::x()` with a module `inject` in the project is `E0068` (an ambiguous first segment), with the help ``import the declarations you need from module `inject` ``, as today. Under `prelude = false;` the prelude names are no names of the file, so no ambiguity arises.
- **Printing** (owner Q4, as amended): a name that a module reaches **through the prelude prints plain**, as today: ``expected `I32`, found `Unit` ``. A `core` declaration that the module **shadows**, or reaches after `prelude = false;` through an import or a path, **prints with its path** (`core::I32`), by decision 0025 R9.14 (declarations of another module by their path). The rule is applied for the module of the diagnostic's primary label. Existing messages and snapshots keep their texts.
- **Dumps** (proposed, following Q4 as amended): BIR and LLVM dumps print `core`'s types by their plain names, as today (`local %0: I32`), and `core`'s functions by their qualified names (`core::add`, owner D5). Dumps of tokens, CST and AST show only the program's modules ([§14](#14-runtime-reachable-lowering)).
- **The imports help** (owner Q3; decision 0025 R9.7): `core`'s exported declarations count among the exported declarations of the program for the help of `E0005` and `E0006` (an undeclared name or type). Under `prelude = false;`, `I32` gets ``import it: `import core::I32;` `` with its structured suggested edit (decision 0028 §10). Since imports from `core` are allowed in a single file, a single file gets this help too, for `core`'s names only.
- **Splicing** (owner D17; decision 0021 §6): `$(I32)` inserts the plain name `I32`, resolved at the insertion site; at a site with `prelude = false;` and no import of `I32` that fails (`E0006`). Accepted; hygiene is record 0035's.

### 10. Operator imports

- **Spelling** (owner Q10): **`import path::operator <symbol>;`**, for example `import digits::operator <>;` and `import core::operator -;`. `operator` is a **contextual keyword** after the last `::` of an import: `import a::operator;` and `import a::operator::b;` keep their meaning (a declaration or a module named `operator`), and only `operator` followed by a run (one token of decision 0032 §1) is an operator import. The symbol follows the rule of decision 0032 §5: one run, adjacent symbol tokens included; anything else is `E0076` (an invalid operator symbol).
- **Every exported fixity** (owner Q10): the import brings **every exported fixity** of that symbol from that module: `import core::operator -;` brings infix and prefix `-`. A fixity the module declares without `export` is not brought and is no error as long as another fixity is exported.
- **No glob** (owner Q10): the spelling keeps `*` free for a future glob import: `import m::*;` stays `E0023` (glob imports are not supported yet, decision 0032 D4), and `import m::operator *;` imports the operator `*`. This **settles open point 5 of decision 0032**.
- **Resolution** (proposed; decision 0025 §6, §8): the path before `operator` names a **module**, resolved from the root as for other imports. A missing module is `E0066` (a path names no module or declaration), ``no module `digit` in this project``; a module that declares no operator of that symbol is `E0066`, extended, ``no operator `<>` in module `digits` ``; a symbol declared only without `export` is `E0067` (not exported), extended, ``the infix operator `<>` of module `digits` is not exported``, with the secondary label "declared here without `export`" and the help ``add `export` to its declaration``. In a single file, an operator import from another module than `core` is `E0065` (an import in a single file), as other imports are.
- **Groups are not imported** (owner D9): an operator import brings no group name; the operator set carries the relations its operators need ([§11](#11-operator-sets)). A group is imported by name, `import digits::Joining;` (decision 0025 §6), only to name it in the module's own declarations (decision 0032 D9: groups are declarations).
- **Conflicts** (owner D7; decision 0025 Q12): **`E0004`** (defined more than once), extended, with the label scheme of decision 0025 Q12:
  - two explicit operator imports that bring one symbol with the **same fixity** from different modules: ``the infix operator `<>` is imported more than once``, "imported again here", "first imported here"; an import that brings infix `-` from one module and one that brings prefix `-` from another do not conflict;
  - an import against the module's **own declaration** of that symbol and fixity: ``the infix operator `<>` is defined more than once``, "declared again here", "first imported here" (imports come first);
  - the **same operator import twice**: as for names.
  An unused operator import gets no diagnostic (decision 0025 Q12). An explicit import beats the prelude silently ([§9](#9-names-from-the-prelude)), also `import core::operator +;` while the prelude is active.
- **Position and sorting**: operator imports are imports: before `init` and the declarations, after the directive; the formatter sorts them with the others ([§15](#15-formatting-and-editor)).

### 11. Operator sets

The **operator set** of a module is what decision 0032 §13's `OperatorEnvironment` is built from: for each symbol at most one infix and one prefix operator with its group and associativity, and the global group relation (decision 0032 §7).

- **Sources and priority** (owner D6, D7; 0031 §7, §23 point 4): for each symbol and fixity, the operator is taken from
  1. the module's **own declarations** (active in the module without an import);
  2. its **explicit operator imports** ([§10](#10-operator-imports));
  3. the **prelude** (`core`'s exported operators), unless `prelude = false;`.
  A higher source shadows a lower one silently; a conflict within sources 1 and 2 is `E0004` ([§10](#10-operator-imports)).
- **Groups of operators** (owner D9): an operator's group and associativity are those of its **declaration**, resolved **in the declaring module** (its own groups, its imports, its prelude, paths), transitively through the preambles of the modules involved. The importing module never needs the group's name.
- **Group references** (decision 0032 D10; proposed details): a group named in a module's own operator or precedence declaration is found like a name: the module's own groups, its imported group names, the prelude's groups, or a path (`core::Additive`, `digits::Joining`, checked for `export` except for the own module, decision 0025 R9.11). A reference that finds nothing is `E0077` (an unknown precedence group); when exactly one module of the program exports a group of that name, the help ``import it: `import digits::Joining;` `` is added (a note lists several), with a suggested edit. A reference whose name comes from a failed import (`E0065`–`E0067`) gets no `E0077`.
- **The relation** (decision 0032 §7, owner Q5 on #477): built from every precedence declaration of the program, `core`'s included, and identical in every module.
- **Known but unresolved** (owner D13): an operator import whose module or declaration is missing (`E0066`), not exported (`E0067`) or not available in a single file (`E0065`) still makes its symbol **known but unresolved** in the module's set, with every fixity. A use of such a symbol gets **no `E0024`**: the parser stops parsing that body silently there (the import's diagnostic counts as the first problem, as for decision 0032 §7's error group), the expression is an error node, and the formatter keeps the body unchanged.
- **The inactive-operator help** (0031 §7; decision 0032 §3 left it here): an `E0024` (an operator that is not active) whose symbol some module of the program exports with the needed fixity gets ``import it: `import digits::operator <>;` `` when exactly one module does, or a note listing them (``exported by `digits` and `joins` ``), with a structured suggested edit per module that the language server offers as a quick fix (decision 0028 §10). `core`'s exports count: under `prelude = false;`, `1 + 2` gets ``import it: `import core::operator +;` ``. In a single file, only `core` can be named.
- **Who builds them, and when** (proposed; architecture §8, stage 2): the **operator-set builder** of `backseat-library` ([§12](#12-the-crate)) takes the **stage-1 parse** of every module of the program (the directive, the imports, the operator and precedence declarations and the names of the other declarations) and of `core`, and returns for each module its operator set, the known-but-unresolved symbols and the index of exported operators and groups for the helps, together with its diagnostics. It reads no file itself and executes no code; its callers pass the modules ([§12](#12-the-crate)). The expression stage (stage 3) then parses each module's bodies with its set.
- **Which component reports what** (proposed): the builder reports `E0004` for operators, groups and operator imports, `E0077`, `E0078` (decision 0032 §7) and the import diagnostics of **operator** imports (`E0065`–`E0067`, `E0076`); sema reports the diagnostics of **name** imports, group-name imports included, and treats groups as declarations for name resolution without repeating the builder's diagnostics. Each diagnostic is reported once.
- **The compiler** (proposed): the project loader (`backseat-project`), for projects and single files, parses stage 1 of every module and of `core`, calls the builder, then the expression stage, and hands the parses and the builder's diagnostics to sema, as it hands the syntax diagnostics today.
- **The formatter** (owner D14; 0031 §8): `backseat fmt` on a project builds the sets from the project's modules, which the CLI discovers and reads (decision 0025 §2) and passes in; `backseat fmt <module file>` stays **single-file mode** (decision 0025 Q4, no search of parent directories), so its set holds the prelude, the file's own operators and imports from `core`, and bodies that use other imported operators are kept as written. The formatter reports only lexical and syntax diagnostics (decision 0008 §7).
- **The language server** (owner D12; amends decision 0028 §3): the main loop keeps, **per project**, the stage-1 parse of each module, refreshed when a document of the project changes or a watched file of it changes (decision 0028 §5); the builder reads **open documents first, then disk** (decision 0028 §2's overlay rule). The syntax services (syntax diagnostics, formatting, document symbols) parse each document with its module's set; a single-file document uses `core` and its own declarations. The worker's analysis loads the project as the CLI does, so the builder's diagnostics are published as semantic diagnostics.

### 12. The crate

- **`backseat-library`** (owner Q11; the name is fixed by this record): one new small crate holding **the embedded `core` sources** ([§1](#1-layout-and-embedding)) and **the operator-set builder** ([§11](#11-operator-sets)).
- **Dependencies** (owner Q11): only **`backseat-base`**, **`backseat-diagnostics`** and **`backseat-syntax`**; no LLVM, no `backseat-sema`, no `backseat-interpreter`. A dependency test checks this with `cargo tree`, as the formatter's does.
- **Users** (owner Q11): `backseat-sema` (the module `core` and its intrinsic declarations), `backseat-project` (loading and building the sets), `backseat-fmt` and `backseat-ide`/`backseat-lsp` (the syntax services). The formatter's rule (no interpreter, no LLVM) holds because the crate depends on neither.
- **File reading** (owner Q11): passed in by the caller: the builder takes the modules' texts or parses; the CLI reads from disk, the language server from its overlay and disk.

### 13. Locations inside `core`

- **The CLI** (owner Q12): `core`'s file has the reserved source name **`<core>/core.bs`** in the source map; diagnostics render its lines from the embedded text (a secondary label "operator declared here", record 0034, shows `<core>/core.bs:12:1`). No file of that name is ever read, and nothing is written to disk.
- **The editor** (owner Q12): a **read-only virtual document** with the URI **`backseat-core:/core.bs`**. The language server serves its text with the custom request **`backseat/coreDocument`** (proposed name; parameter `{ "uri": … }`, answer `{ "text": … }`), and the VS Code extension registers a text-document content provider for the scheme `backseat-core` that asks for it, so the document opens read-only. Locations into `core` (go-to-definition, related information of diagnostics) carry this URI. The extension's document selector includes the scheme, so the server answers the syntax services (document symbols) for the document; it publishes no diagnostics for it.
- **Hover and go-to-definition** (owner Q1; amends decision 0028 §8, §9): a name that resolves to a declaration of `core`, also through the prelude (`I32`, `inject`), has a hover like other declarations: its signature as written (`class I32`, `function read_env(name: TokenSequence) ~> I32`), the provenance line ``in module `core` `` with a link into the virtual document, and **its documentation: its doc comments**, as Markdown text ([§17](#17-open-points-for-the-owner), point 3).
- **Doc comments** (owner, 2026-12-29, #478 round 5): a line comment that starts with exactly three slashes, `///`, is a doc comment. The consecutive doc-comment lines directly above a declaration (above its attributes, if any) are that declaration's documentation; the text after `/// ` is joined into Markdown. **Only doc comments are part of the hover** (if present); ordinary `//` comments never are. This holds for every declaration of the program, not only `core`'s, and amends decision 0028 §8 (hover). Lexically a doc comment stays a line comment (decision 0005 §7), so every program keeps its meaning; the formatter keeps doc comments as written (decision 0008 §7). `////` and more slashes are ordinary comments. A doc comment that is not directly above a declaration is an ordinary comment (no diagnostic). Go-to-definition opens the virtual document at the declaration. The hover text "built in" of decision 0028 §8 ends with the built-in scope.

### 14. Runtime-reachable lowering

- **The rule** (owner Q13): **only functions reachable at runtime are lowered, for every module** (the project's and `core`): native code and `dump llvm-ir` contain the entry point `main` and the functions it reaches at runtime, by the runtime call graph of decision 0015 §5 (`backseat-sema/src/runtime.rs`): calls in runtime contexts, static functions through paths, both modes.
- **How functions count** (owner Q13 left it to this record; proposed):
  - **Exported functions** are no roots: an executable has one entry, and `export` concerns other modules of the same program, which are lowered by the same rule. An exported function that `main` does not reach is not lowered.
  - **Extern functions** are declared in LLVM only when a lowered function calls them (decision 0025 Q16 merging unchanged).
  - **Compile-time-only functions** are never lowered: a reachable call of one is `E0048`, so a program that builds reaches none.
  - **Intrinsics** have no BIR body; the arithmetic ones are lowered at their calls ([§5](#5-the-arithmetic-intrinsics)).
  - **Function references** do not reach runtime in Milestone 4 (calls through a binding are `E0040`), so the graph is exact; when function values reach runtime, every function whose reference escapes to runtime counts as reachable (decision 0015 §5).
- **What is still checked**: every function of every module is still **checked**, and its diagnostics are reported whether it is reachable or not; the interpreter (compile-time evaluation and `interpret_main`) uses the checked BIR of any function, as today. Only lowering and the dumps change.
- **`dump bir`** (owner Q13 left it to this record; proposed): follows **the same rule**, so it shows exactly what is lowered: the checked BIR program (`Database::bir`, which codegen lowers) holds the entry and the functions reachable at runtime. Function IDs stay those of the analysis (`fn3`, `fn4`, with gaps), so references from the compile-time part below match.
- **`dump bir --comptime`** (proposed): after the runtime program and the compile-time evaluation units (as today), a section `// functions called at compile time` lists the checked BIR of every function that an evaluation called and that the runtime part does not show, in ID order: helpers of blocks, hook handlers, factories, and the transformers that expansions ran (`core::add`), so `core`'s functions appear only when they ran. A function that neither runtime nor an evaluation reaches appears in no BIR dump.
- **Dumps of tokens, CST and AST** (owner Q13) show only the program's modules (the file in single-file mode, `project.bs` and the modules in a project), never `core`.
- **Trapping bodies** (proposed): codegen's lowering of functions that involve `TokenSequence`, `Type` or values known per call with a trapping body (decisions 0016 §2, 0020 §6, 0029 §8) stays for the BIR it is given, but the runtime program of a program that builds contains no such function (they are compile-time-only), so native code from the compiler holds no trapping body. The overflow traps of [§5](#5-the-arithmetic-intrinsics) are branches, not bodies.
- **Snapshots** (owner Q13): this changes the output of every program with a function that `main` does not reach at runtime. The task reviews each change as a behavior change. The candidates are the BIR and LLVM IR snapshots of `backseat-cli` (`dump__dumps_bir_*`, `dump__dumps_llvm_ir_*`, `project__dump_bir*`, `project__dump_llvm-ir`) and the BIR snapshots of `backseat-sema` (`bir__*`) whose programs have functions other than `main`, for example the compile-time helper `answer` of `comptime-answer.bs` and the exported but unused `census::count` of `shapes_demo` ([Examples](#examples)). The lowering snapshots of `backseat-codegen-llvm` build their BIR by hand and do not change.

### 15. Formatting and editor

These rules amend decision 0008 (owner D15).

- **The preamble**: the directive on the **first line** of the file's items (after a file header comment, which stays first as for imports, decision 0025 R9.21), then **exactly one blank line**, then the **sorted imports**: `prelude = false;` with one space on each side of `=`.
- **Operator imports**: `import digits::operator <>;` with **one space** between `operator` and the symbol and none elsewhere. They **sort with the other imports** by their path text: the module path, then `operator <>` compared as a last segment by Unicode scalar values (`import digits::join;` < `import digits::operator <>;`).
- **`class Name;`**: on one line, `export class Marker;`; one blank line between it and other declarations (decision 0008 §3).
- **Intrinsic declarations**: a body-less function on one line, `export function read_env(name: TokenSequence) ~> I32;`, split like a header if long (decision 0017 §9); attributes as record 0036 decides.
- **`backseat fmt <module file>`** (owner D14): single-file mode ([§11](#11-operator-sets)); the editor formats with the project's operator sets.
- **TextMate grammar** (proposed; task 10): `true` and `false` as `constant.language.boolean.backseat` everywhere (they are reserved); `prelude` as a keyword only in the directive shape at the start of a line; `operator` as a keyword only between `::` and a run in an import line.
- **Document symbols** (proposed): the directive and imports are no document symbols (decision 0025 R9.23); `core`'s declarations are symbols of the virtual document.

### 16. Amendments

Each amended document gets a dated note (2026-12-29, by this record, *proposed*) that links the section of this record:

- **[Decision 0002](0002-test-fixture-conventions.md)** §3, §4: `trap = true` and `program-error` in `[run]` ([§7](#7-trapping-runs-in-fixtures)).
- **[Decision 0005](0005-milestone-1-grammar.md)** §4: `true` and `false` are reserved; `prelude` is contextual ([§8](#8-the-prelude-directive)). §5: the built-in scope is replaced by `core` and the prelude, with the same priority ([§4](#4-cores-contents-and-the-prelude), [§9](#9-names-from-the-prelude)).
- **[Decision 0008](0008-formatting-rules.md):** the directive, operator imports, `class Name;` and body-less intrinsic declarations ([§15](#15-formatting-and-editor)).
- **[Decision 0010](0010-interpreter-and-host-interface.md)** §8: the overflow program error `E0082`; §9: `interpret_main` reports it ([§6](#6-overflow)).
- **[Decision 0015](0015-capability-gate.md)** §5: intrinsics are declared in `core` with intrinsic attributes and reach modules through the prelude; compile-time-only is a property of each intrinsic; only functions reachable at runtime are lowered ([§3](#3-intrinsic-declarations), [§5](#5-the-arithmetic-intrinsics), [§14](#14-runtime-reachable-lowering)).
- **[Decision 0020](0020-classes-and-type-values.md)** §2: `class Name;` declares an empty class ([§3](#3-intrinsic-declarations)).
- **[Decision 0025](0025-modules-imports-and-the-scheduler.md)** §4: `intrinsic` is a reserved module name; §6: operator imports and their conflicts; the prelude below imports; §7: prelude names are built-in names of the first-segment rule, and the imports help names `core`; §9: `core`'s symbols; §10: names reached through the prelude print plain; §11: `core` in the source map; §17: dumps; §18: the directive and operator imports in the formatter ([§9](#9-names-from-the-prelude)–[§15](#15-formatting-and-editor)).
- **[Decision 0028](0028-ide-semantic-services.md)** §3: the main loop keeps the stage-1 parses of each project for the operator sets; §8, §9: hover and go-to-definition into `core`; §10: the operator-import quick fix; §12: `backseat/coreDocument`; §15: the content provider ([§11](#11-operator-sets), [§13](#13-locations-inside-core)).
- **[Decision 0031](0031-milestone-4-plan.md)** §6: `core`'s file, contents and crate; §7: `prelude = false;` and `import path::operator <symbol>;`; §12: four intrinsics, among them `neg_i32`; §15: the reference program imports `<>` with `import digits::operator <>;`; §17: the codes `E0080`–`E0082`; §20: task 9 split, task 4 needs 9a, runtime-reachable lowering in task 4; Grammar ([§3](#3-intrinsic-declarations), [§5](#5-the-arithmetic-intrinsics), [§8](#8-the-prelude-directive), [§10](#10-operator-imports), [Consequences](#consequences)).
- **[Decision 0032](0032-operator-syntax.md):** the operator-import spelling of its examples (`import digits::operator <>;`), and the import helps of `E0024` and `E0077` are decided here ([§10](#10-operator-imports), [§11](#11-operator-sets)).
- **[Language design record](../language/language-design-decisions.md)** §19.1: the prelude is everything `core` exports, `prelude = false;` opts out, operators are imported with `import path::operator <symbol>;`; §25.2: the directive's spelling is decided.
- **[Architecture](../architecture/architecture.md)** §3.3: arithmetic in BIR is an intrinsic call; §13: `core` is one file, declares the primitive types and intrinsics with intrinsic attributes, and is embedded by `backseat-library`.
- **[Development](../architecture/development.md)** §2: the planned crate `backseat-library`; §2.2: its dependency boundary. Development §6.1 lists the new codes, and §6 the intrinsics, when the implementing tasks add them.

### 17. Open points for the owner

The answers cover the questions; these points are cases that no answer names, or readings of an answer that the owner should confirm. The record proposes a resolution for each and is written with it.

**Resolved 2026-12-29** (#478, "Owner decisions, round 5"): the owner accepted the proposed resolutions of points 1, 2, 4, 5, 6 and 7 and resolved point 3 differently (`///` doc comments, [§13](#13-locations-inside-core)).

1. **Reserving the module name `intrinsic`** ([§3](#3-intrinsic-declarations)). Proposed: reserved like `core`, so `[[intrinsic::x]]` can never mean a handler of a module `intrinsic`. Alternative: no reservation; `intrinsic::` in an attribute always means the built-in namespace, and a module `intrinsic` cannot be used in attributes.
2. **`dump bir` and `dump bir --comptime`** (Q13). Proposed: `dump bir` shows exactly what is lowered; `--comptime` adds the functions that evaluations called, so `core`'s transformers appear only there and only when they ran ([§14](#14-runtime-reachable-lowering)). Alternative: `dump bir` keeps every checked function of the program's modules and only `core` is restricted.
3. **Documentation of `core`'s declarations** (Q1 "doc comment"). **Resolved differently by the owner:** doc comments start with three slashes, `///`, and only they are part of the hover, for every declaration (see [§13](#13-locations-inside-core)). Originally proposed: the own-line comments directly above a declaration of `core` are its documentation in hover; no doc-comment syntax is introduced ([§13](#13-locations-inside-core)). Alternative: the same for every declaration of the program, or a doc-comment syntax (`///`) in Milestone 4.
4. **Body-less functions outside `core`** ([§3](#3-intrinsic-declarations)). Proposed: the parser accepts them at the top level, and sema reports `E0081` (a function without a body); today's `E0021` message for them changes. Alternative: keep `E0021` for functions without attributes and accept the body-less form only after an attribute list.
5. **`prelude = true;`** (Q9, "proposed for the draft"). Proposed: valid, meaning the default; a malformed value counts as `true` ([§8](#8-the-prelude-directive)).
6. **Labels of diagnostics in `core`'s expansions** (D4 with 0031 §9). D4 makes diagnostics in `core`'s own sources internal errors; diagnostics in code that `core`'s transformers produce are the program's. Proposed: for the operators of `core`, record 0034 puts the primary label at the use site (`a + b`) and the transformer's literal in a secondary label, so a user never has to read `core` to understand `unit + 1` or an overflow. Record 0034 decides.
   *Decided 2026-12-29 by [decision 0034 §11](0034-transformers-and-expansion.md#11-labels-and-traces) (#481, accepted 2026-12-29):* the primary label stays where the offending tokens come from; a label in `core`'s literal moves to the use, and "operator declared here" still points into `core`.
7. **Attribute position** ([§3](#3-intrinsic-declarations)). This record writes `[[intrinsic::I32]] export class I32;` as the owner's example does; record 0036 decides the position for all attributes, and `core` follows it.

### 18. Diagnostics

**Codes fixed here:** the new codes **`E0080`–`E0082`** and the extended meanings below.

| Code | Stage | Problem | Message | Primary label | Secondary label, note, help | Example |
| --- | --- | --- | --- | --- | --- | --- |
| `E0080` | semantic, name resolution | an `intrinsic::` attribute outside `core` (new) | ``intrinsic declarations are only allowed in the `core` library`` | the attribute's path | note ``attributes in `intrinsic::` mark the compiler's built-in types and functions`` | `[[intrinsic::I32]] class Int;` |
| `E0081` | semantic, name resolution | a top-level function without a body that is not an intrinsic declaration of `core` (new) | ``function `f` has no body`` | the `;` | note ``only the intrinsic declarations of `core` have no body``; help ``add a body: `{ … }` `` | `function f() ~> I32;` |
| `E0082` | compile-time evaluation (program error); `interpret_main` | an arithmetic intrinsic overflows (new) | ``arithmetic overflow: `2147483647 + 1` does not fit in `I32` ``; ``arithmetic overflow: the negation of `-2147483648` does not fit in `I32` `` | the operation, at the operator's use site: "overflows here" | the frame labels of decision 0010 §8 | `comptime 2147483647 + 1` |
| `E0004` | operator sets (stage 2) | two operator imports of one symbol and fixity, an operator import against the module's declaration, the same operator import twice (extended) | ``the infix operator `<>` is imported more than once``; ``the infix operator `<>` is defined more than once`` | "imported again here"; "declared again here" | "first imported here" | `import a::operator <>; import b::operator <>;` |
| `E0005`, `E0006` | semantic, name resolution | a name that `core` exports, under `prelude = false;` or in a single file (help extended) | as today | as today | help ``import it: `import core::I32;` `` with a suggested edit | `prelude = false;` then `~> I32` |
| `E0021` | syntax | a misplaced, repeated or malformed prelude directive; `true`/`false` as a name; `class;` in a type position (extended) | ``the prelude directive must be the first item of the file``; ``the prelude directive can appear only once``; ``expected `true` or `false`, found `none` ``; ``expected a name, found `true` `` | `prelude`; the value; the keyword | help ``move it before the imports``; "first written here" | `import a::b; prelude = false;` |
| `E0023` | syntax; semantic for handler attributes between tasks 9a and 9b | `true`/`false` in an expression; an attribute handler before task 9b (interim) (extended) | ``Boolean values are not supported yet``; ``attribute handlers are not supported yet`` | the keyword; the attribute | — | `function main() ~> I32 { true }` |
| `E0024` | syntax, expression stage | an inactive operator that a module of the program exports (help added) | as decided by 0032 | as decided by 0032 | help ``import it: `import digits::operator <>;` `` or a note listing the modules; a suggested edit per module | `1 <> 2` without the import |
| `E0034` | any | a failure in `core`'s own sources or intrinsic declarations (extended) | internal compiler error | — | — | — |
| `E0048` | semantic | no longer for the arithmetic intrinsics (narrowed) | as today | as today | as today | — |
| `E0064` | driver, discovery | `intrinsic` as a module name; `true`/`false` as module names (extended) | as today | — | note ``reserved for intrinsic attributes``; `` `true` is a keyword `` | `src/intrinsic.bs` |
| `E0066`, `E0067` | operator sets (stage 2) | an operator import whose module has no such operator, or only without `export` (extended) | ``no operator `<>` in module `digits` ``; ``the infix operator `<>` of module `digits` is not exported`` | the symbol | for `E0067`, "declared here without `export`" and help ``add `export` to its declaration`` | `import digits::operator <<>>;` |
| `E0077` | operator sets (stage 2) | an unknown group that another module exports (help added) | as decided by 0032 | the reference | help ``import it: `import digits::Joining;` `` | `precedence X above Joining;` |

- **Cascades** (proposed): an unresolved operator import makes its symbol known but unresolved ([§11](#11-operator-sets)); a declaration with `E0080` declares nothing; a misplaced or repeated directive is applied once.

### Grammar

Changes to the grammar of decisions 0025, 0031 and 0032 (the attribute syntax is record 0036's; `attribute_list` stands for it):

```ebnf
(* Structural grammar: stage 1 *)
source_file       = [ prelude_directive ] , { import_decl } , [ init_block ] , { declaration } ;
prelude_directive = "prelude" , "=" , ( "true" | "false" ) , ";" ;      (* "prelude" contextual *)
import_decl       = "import" , IDENT , { "::" , IDENT } ,
                    [ "::" , "operator" , RUN ] , ";" ;                  (* "operator" contextual *)
declaration       = attribute_list , [ "export" ] , ( function_decl | intrinsic_function
                                                    | extern_decl | class_decl
                                                    | operator_decl | precedence_decl )
                  | comptime_block ;
class_decl        = "class" , IDENT , ( class_body | ";" ) ;            (* "class Name;" is "class Name {}" *)
intrinsic_function = "function" , IDENT , [ parameters , [ "~>" , type_expr ] ] , ";" ;
                                                                         (* only with [[intrinsic::…]] in core *)
```

- **Keywords:** `true` and `false` are reserved (owner Q9); `prelude` and the `operator` of an import are contextual (owner K).
- **Constraints the grammar admits and later checks reject:** body-less functions outside `core`'s intrinsic declarations (`E0081`), `intrinsic::` attributes outside `core` (`E0080`), intrinsic declarations that do not match the table (`E0034` in `core`), `true`/`false` outside the directive (`E0023`, `E0021`).

### Examples

#### `core`'s source (illustrative excerpt)

```text
// library/core/core.bs

/// A 32-bit signed integer in two's complement. There are no negative literals:
/// the smallest value is written `-2147483647 - 1`.
[[intrinsic::I32]] export class I32;

/// The type of `unit`, the value of a body without a tail expression.
[[intrinsic::Unit]] export class Unit;

[[intrinsic::TokenSequence]] export class TokenSequence;

[[intrinsic::Type]] export class Type;

/// The value of the environment variable `name`, if the execution policy grants
/// reading it. Compile-time only.
[[intrinsic::read_env]] export function read_env(name: TokenSequence) ~> I32;

[[intrinsic::field_count]] export function field_count(T: Type) ~> I32;

[[intrinsic::Memoize]] export function Memoize;

[[intrinsic::on_class_complete]] export function on_class_complete;

// … inject, FieldType, field_name, same_type

/// Checked arithmetic; overflow is a program error at compile time and a trap at runtime.
[[intrinsic::add_i32]] function add_i32(lhs: I32, rhs: I32) ~> I32;

[[intrinsic::neg_i32]] function neg_i32(operand: I32) ~> I32;

// … sub_i32, mul_i32

export precedence Pipeline;

export precedence Additive above Pipeline;

export precedence Multiplicative above Additive;

export precedence Negation above Multiplicative;

export infix operator + (Additive, left) = add;

export infix operator - (Additive, left) = subtract;

export infix operator * (Multiplicative, left) = multiply;

export prefix operator - (Negation) = negate;

export infix operator |> (Pipeline, left) = pipe;

function add(lhs: TokenSequence, rhs: TokenSequence) ~> TokenSequence {
    `{ #add_i32($(lhs), $(rhs)) }`
}

function negate(operand: TokenSequence) ~> TokenSequence {
    `{ #neg_i32($(operand)) }`
}

function pipe(lhs: TokenSequence, rhs: TokenSequence) ~> TokenSequence {
    `{ $(rhs)($(lhs)) }`
}
```

#### Opting out of the prelude

```text
// src/main.bs
prelude = false;

import core::I32;
import core::operator +;
import digits::operator <>;

function main() ~> I32 {
    1 + 2 <> 3
}
```

`+` and `<>` are active, with their groups' relation (`Joining` above `Additive`, declared in `digits`): `1 + (2 <> 3)`. Without `import core::I32;`, `~> I32` is `E0006` (an undeclared type) with the help ``import it: `import core::I32;` ``; without `import core::operator +;`, `+` is `E0024` (an operator that is not active) with the help ``import it: `import core::operator +;` ``. A message about `I32` in this file prints `core::I32`, since the file reaches it through an import, not the prelude.

#### Conflicting operator imports

```text
// src/main.bs
import digits::operator <>;
import joins::operator <>;
```

With both modules exporting an infix `<>`: `E0004` at 2:24, ``the infix operator `<>` is imported more than once``, "imported again here", with "first imported here" at 1:25. If `joins` exported only a prefix `<>`, both imports would be valid.

#### Overflow

`function main() ~> I32 { comptime 2147483647 + 1 }`: `E0082` at 1:35, ``arithmetic overflow: `2147483647 + 1` does not fit in `I32` ``. Without `comptime`, the program builds; the fixture

```toml
[compile]
outcome = "success"

[run]
trap = true
program-error = "E0082"
```

passes: the executable ends by `SIGILL`, and `interpret_main` fails with `E0082`. Its LLVM IR holds `call { i32, i1 } @llvm.sadd.with.overflow.i32(i32 2147483647, i32 1)` with a branch to a block that calls `@llvm.trap()`.

#### Runtime-reachable lowering

For `shapes_demo` (the reference program of Milestone 3c), `dump bir` shows only `fn3 main::main` and `fn4 shapes::Point::fields`: `census::count` is exported but not called at runtime, and `derive::add_tag` and `derive::add_fields` are hook handlers. `dump bir --comptime` adds the hook units, as today, and the section `// functions called at compile time` with `fn1 derive::add_tag` and `fn2 derive::add_fields`; `census::count` appears in neither. The LLVM IR holds `@backseat.main`, `@"shapes::Point::fields"` and the C `main` wrapper.

## Alternatives

The owner chose among options on #478; the alternatives below are those not chosen, followed by those of the proposed details.

- **One module or a tree** (owner Q2): **a tree** (`core::ops`, `core::types`) would need re-exports for a prelude that names everything, which Milestone 4 does not have.
- **The prelude's contents** (owner Q3): **only the operators** would leave two mechanisms (the built-in scope and the prelude) side by side; **an opt-out that keeps the types** would make `prelude = false;` mean less than it says.
- **Always `core::I32` in messages** (owner Q4, the round-1 answer the owner amended): would change nearly every type diagnostic and snapshot for names that a module never wrote with a path.
- **Declaring intrinsics only in a compiler table, without source** (owner Q1): would leave intrinsics without source locations, hover and go-to-definition; attributes make the bootstrap visible and keep the declarations in Backseat.
- **Three arithmetic intrinsics** (owner Q5; the recommendation), with prefix `-` expanding to a subtraction: smaller, but the overflow of a negation would be reported as a subtraction.
- **Exported arithmetic intrinsics** (owner Q5): would give users two ways to add.
- **A new BIR instruction for arithmetic** (owner Q6): would need validator, interpreter and codegen support that the intrinsic terminator already has.
- **An expected signal or a numeric status in the fixture** (owner Q7): would tie fixtures to the platform's numbering; `trap = true` names the intent, and the harness knows the target.
- **`prelude none;`** (owner Q9; decision 0031's provisional spelling): reads as a statement; `prelude = false;` leaves room for other values, and `false` is needed for `Bool` anyway.
- **`import digits::<>;`** (owner Q10; decision 0031's provisional spelling): cannot tell `import m::*;` (a glob) from an import of `*`.
- **The builder in `backseat-syntax` or `backseat-fmt`** (owner Q11): the syntax crate would hold `core`'s sources, and the formatter would become a dependency of sema.
- **Files on disk for `core` in the editor** (owner Q12): a temporary file can drift from the compiler and could be edited.
- **Restricting only `core`'s functions** (owner Q13; the recommendation): keeps today's dumps, but leaves trapping bodies of compile-time-only functions in every executable.
- **Proposed details:**
  - **A new code for every misplaced or repeated directive:** the fix is moving or removing a token, as for misplaced imports (`E0021`).
  - **Global functions of `core` as roots of lowering:** no runtime function of `core` exists in Milestone 4, and a root that nothing calls only adds code.
  - **Re-numbering functions in the runtime dump:** would make the units' `const fn4()` references disagree with the program part.

## Consequences

- **Documents changed with this record:** this record, the book's summary, the dated notes of [§16](#16-amendments) in decisions 0002, 0005, 0008, 0010, 0015, 0020, 0025, 0028, 0031 and 0032, the language design record §19.1 and §25.2, the architecture document §3.3 and §13, and the development guide §2 and §2.2. Development §6 and §6.1 follow with the implementing tasks.
- **Tasks** (decision 0031 §20, as amended by [§3](#3-intrinsic-declarations)):
  - **Task 3, declarations and operator sets** (with record 0032): the directive and `true`/`false` ([§8](#8-the-prelude-directive)), operator imports ([§10](#10-operator-imports)), the builder and its diagnostics in `backseat-library` ([§11](#11-operator-sets), [§12](#12-the-crate)), the helps of `E0024` and `E0077`; the prelude is empty until task 8 fills `core` with operators (0031 §20).
  - **Task 4, `core` mounted** (needs 9a): the crate and the embedded file ([§1](#1-layout-and-embedding)), `core` in every program ([§2](#2-core-in-every-program)), intrinsic attributes, `class Name;`, body-less functions, `E0080`, `E0081`, the reserved names `core` and `intrinsic` ([§3](#3-intrinsic-declarations)), the built-in scope moved into `core` and the prelude of names with the printing rule ([§4](#4-cores-contents-and-the-prelude), [§9](#9-names-from-the-prelude)), locations, hover and the virtual document ([§13](#13-locations-inside-core)), and runtime-reachable lowering with its snapshot changes ([§14](#14-runtime-reachable-lowering)).
  - **Task 5, arithmetic intrinsics:** the four variants, the interpreter, codegen, `E0082`, the per-intrinsic compile-time-only property and `E0048`, and the fixture key `trap` ([§5](#5-the-arithmetic-intrinsics)–[§7](#7-trapping-runs-in-fixtures)); tested through `backseat-ir`, the interpreter and codegen; declarable in `core` once task 4 has landed.
  - **Task 8, `core`'s operators:** the groups, operators and transformers of [§4](#4-cores-contents-and-the-prelude); arithmetic and overflow fixtures.
  - **Task 9a, attribute syntax** (record 0036) before task 4; **task 9b, class handlers** after it; between them, `E0023` for handler attributes.
  - **Task 10, formatter and editor:** project operator sets in `backseat fmt` and the syntax services, the preamble formatting, the TextMate scopes, the content provider of the virtual document ([§11](#11-operator-sets), [§13](#13-locations-inside-core), [§15](#15-formatting-and-editor)).
- **Behavior that changes for existing programs:** `true` and `false` become keywords; `function f() ~> I32;` gets `E0081` instead of `E0021`; `dump bir`, `dump llvm-ir` and native code leave out functions that `main` does not reach at runtime; the hover of built-in names shows `core`. Messages that name built-in types keep their texts (owner Q4 as amended).
- **Left to later records:** expansion, the trace labels and the use-site labels of `core`'s expansions (0034); the marker of bound names (0035); the attribute syntax and position (0036); prelude bundles, `Bool` and the standard library (later milestones).
