# 0031 — Plan of Milestone 4: library-defined language extensions

## Status

*Accepted* (approved by the project owner as a whole on 2026-12-29 in the review of PR [#476](https://github.com/mgerhold/backseat/pull/476); drafted 2026-12-29 for [#475](https://github.com/mgerhold/backseat/issues/475)). The project owner answered the planning questions of this record before drafting (2026-12-29, #475), in four rounds of comments: "Owner decisions, round 1" holds the answers Q1–Q4, "round 2" Q5–Q8, "round 3" Q9 and Q11, "round 3 continued" Q10 and Q12, and "round 4" Q13–Q15. The column "Source" in the overview records where each rule comes from: "owner (Qn)" is answer Qn on #475; a record named as the source is an earlier rule that this record restates; "proposed" marks a rule proposed by this record, accepted with it unless the review changes it. **All spellings are provisional** unless a rule says otherwise: the owner fixed concepts, not syntax, and the topic records ([§19](#19-topic-records)) decide the spellings, among them the operator declaration, the precedence-group declaration, the prelude directive, the operator import, the hygiene marker `#` and the attribute brackets `[[…]]`.

This record plans the milestone. It fixes the scope, the rules that the plan cannot leave open, the reference program, the numbering of the acceptance criteria and the order of the tasks. The details are decided by five topic records, written by later tasks ([§19](#19-topic-records)). Where this record and a topic record differ, the topic record amends this one explicitly.

This record amends the [roadmap](../architecture/roadmap.md) (§5.1 note, §6), [decision 0005](0005-milestone-1-grammar.md) (§7, §10), [decision 0008](0008-formatting-rules.md) (Consequences), [decision 0009](0009-compile-time-expressions.md) (§2, §4, Consequences), [decision 0015](0015-capability-gate.md) (§5), [decision 0016](0016-token-sequences-and-inject.md) (§5, §9), [decision 0019](0019-milestone-3b-plan.md) (§13), [decision 0021](0021-reflection.md) (§6), [decision 0024](0024-milestone-3c-plan.md) (§3, §10, §19), [decision 0025](0025-modules-imports-and-the-scheduler.md) (§4, §7), [decision 0026](0026-initialization-hooks-and-edit-ownership.md) (§6), [decision 0028](0028-ide-semantic-services.md) (§3), the [language design record](../language/language-design-decisions.md) (§2.3, §15, §18, §19, §19.1, §20, §25.1, §25.2, §25.4) and the [architecture document](../architecture/architecture.md) (§8, §13, §14); see [§21](#21-amendments). Each amended document has a dated note naming this record.

Amended 2026-12-29 (by [decision 0032](0032-operator-syntax.md), [#477](https://github.com/mgerhold/backseat/issues/477), *accepted* 2026-12-29): the topic record of operator syntax fixes the spellings of [§4](#4-operator-declarations) and [§5](#5-precedence-groups) and amends this record where the owner answered differently on #477: the run characters are `+ - * / % < > = & | ^ ~ :` only ([§2](#2-tokenization)); the operand of a prefix operator is never a `comptime` expression ([§3](#3-built-in-expression-syntax), owner Q6); **no keyword is reserved**: the words of both declarations are contextual ([§4](#4-operator-declarations), owner Q12; so Milestone 4 reserves no new keyword, [Context](#context)); the reserved runs are `=`, `:` and `=>`, and the transformer is a name or a path whose rules are record 0034's ([§4](#4-operator-declarations)); associativity is declared per operator, and a prefix operator's operand extends over infix operators of higher groups instead of binding tighter than every infix operator ([§5](#5-precedence-groups), owner Q3, Q4); the codes `E0076`–`E0079` ([§17](#17-diagnostics)); and the grammar of [decision 0032](0032-operator-syntax.md#grammar) replaces the illustrative one for these parts ([Grammar](#grammar)).

Amended 2026-12-29 (by [decision 0033](0033-core-library-and-prelude.md), [#478](https://github.com/mgerhold/backseat/issues/478), *accepted* 2026-12-29): `core` is the single file `library/core/core.bs`, embedded by the new crate `backseat-library` together with the operator-set builder, and declares the primitive types and intrinsics with intrinsic attributes ([§6](#6-the-core-library)); the directive is `prelude = false;` and operators are imported with `import path::operator <symbol>;` ([§7](#7-activation-and-the-prelude)); the arithmetic intrinsics are `add_i32`, `sub_i32`, `mul_i32` and `neg_i32`, not exported ([§12](#12-the-example-convenience)); the reference program imports `<>` with `import digits::operator <>;` ([§15](#15-reference-program-and-companion-fixtures)); the codes `E0080`–`E0082` ([§17](#17-diagnostics)); task 9 is split into 9a (attribute syntax) and 9b (class handlers), task 4 needs 9a and also makes lowering runtime-reachable ([§20](#20-task-plan)); the grammar of the preamble ([Grammar](#grammar)); see [decision 0033 §3](0033-core-library-and-prelude.md#3-intrinsic-declarations), [decision 0033 §8](0033-core-library-and-prelude.md#8-the-prelude-directive), [decision 0033 §10](0033-core-library-and-prelude.md#10-operator-imports), [decision 0033 §14](0033-core-library-and-prelude.md#14-runtime-reachable-lowering).

Amended 2026-12-29 (by [decision 0034](0034-transformers-and-expansion.md), [#481](https://github.com/mgerhold/backseat/issues/481), *accepted* 2026-12-29): the transformer is **any function that its name or path resolves to in the declaring module** (own, imported, a module path, a static function; not an extern function, an intrinsic or an injected function), with the export rules of paths and without `export` in its own module (owner Q1 on #481, against the proposal of [§4](#4-operator-declarations)); the signatures, invisible operand groups as primaries, outside-in expansion when sema checks the expression, the insertion site, the refined caching per use, the provenance kind and the labels of [§9](#9-transformers-and-expansion) are decided; the frozen grammar of [§10](#10-generated-code-and-the-frozen-grammar) covers operator imports and every injected fragment, with `E0083`; the codes `E0083` and `E0084`, `E0025` (an expression nested too deeply) for more than 256 levels of expansion and one shared step budget per outermost use instead of counting expansions as nesting levels ([§17](#17-diagnostics)); see [decision 0034 §1](0034-transformers-and-expansion.md#1-the-transformer-reference), [decision 0034 §6](0034-transformers-and-expansion.md#6-limits), [decision 0034 §9](0034-transformers-and-expansion.md#9-generated-code).

Amended 2026-12-29 (by [decision 0035](0035-hygiene-bound-names.md), [#482](https://github.com/mgerhold/backseat/issues/482), *accepted* 2026-12-29): the hygiene marker is `#`, final; a marked name is resolved statically when the enclosing body is checked; functions, extern functions, static functions, classes and intrinsics can be bound, while a marker on a parameter, binding, module or group is the new code `E0086`, and `#Self` in an anonymous class and `#` before an operator run are `E0023` ([§11](#11-hygiene)); `E0086` and the extended meanings, and a negative `I32` is spliced as a grouped prefix `-` ([§17](#17-diagnostics)); task 6's scope, and task 7 also splices negative values ([§20](#20-task-plan)); the marked path in the grammar ([Grammar](#grammar)); see [decision 0035 §4](0035-hygiene-bound-names.md#4-what-may-be-bound), [decision 0035 §12](0035-hygiene-bound-names.md#12-splicing), [decision 0035 §13](0035-hygiene-bound-names.md#13-interim-states-and-tasks).

Amended 2026-12-29 (by [decision 0036](0036-attributes.md), [#483](https://github.com/mgerhold/backseat/issues/483), *accepted* 2026-12-29): the attribute syntax is final: two `[` and two `]` tokens around a name or a path, one attribute per pair, before `export`, each on its own line; lists are accepted before every declaration and every field and static function, supported on classes (and as `intrinsic::` attributes in `core`) and `E0023` elsewhere; arguments are `E0023`; no reflection in Milestone 4 ([§13](#13-attributes)); no new code, `E0074` extended ([§17](#17-diagnostics)); task 1 has no attribute work, task 9a needs only record 0036, and task 11 needs 9b ([§20](#20-task-plan)); the grammar of attributes is record 0036's ([Grammar](#grammar)); see [decision 0036](0036-attributes.md).

## Context

[Milestone 4](../architecture/roadmap.md#6-milestone-4--library-defined-language-extensions) addresses the architectural risk "configurable grammar and transformation bootstrap" (roadmap §1). Its goal is to implement at least one meaningful language convenience in Backseat itself rather than in Rust. Its acceptance criteria have no numbers yet; this record numbers them after decision 0012's C1–C11, in their order in roadmap §6, and keeps their texts:

- **C12:** An activated library operator parses according to its declared precedence, associativity and fixity.
- **C13:** A generated expression can use that operator, and semantic transformation produces valid checked BIR.
- **C14:** An inactive or conflicting operator is diagnosed appropriately. Attempts to modify module grammar after the early parsing phase are rejected.
- **C15:** The formatter preserves operator grouping and remains idempotent without executing arbitrary code.
- **C16:** A representative library transformation can be traced to its source and diagnosed when invalid.
- **C17:** The example is implemented through the intended extension mechanism, with any necessary compiler intrinsic narrowly documented.

**Already decided** (#475, "Already decided"): staged parsing with the grammar fixed per module after the early phase, operator syntax discoverable without arbitrary execution, and a formatter that executes no user code (architecture [§8](../architecture/architecture.md#8-extensible-parsing), Decision 6; development [§2.2](../architecture/development.md#22-dependency-boundaries)); the separation of intrinsics, `core` and `std`, with bootstrap mechanisms isolated and documented (architecture [§13](../architecture/architecture.md#13-standard-library-and-runtime-boundary)); provenance for generated code (architecture §3, §12); the design record's small core and library-defined operators with explicit activation ([§1](../language/language-design-decisions.md#1-goals-and-overall-philosophy), [§19](../language/language-design-decisions.md#19-operators-patterns-and-the-prelude)), the prelude concept ([§19.1](../language/language-design-decisions.md#191-prelude-rules)), the mixed identifier model ([§15](../language/language-design-decisions.md#15-token-sequences-asts-and-generated-declarations)), attributes as reflectable AST nodes ([§18](../language/language-design-decisions.md#18-attributes-and-source-transformations)), checked arithmetic ([§20](../language/language-design-decisions.md#20-errors-optional-values-and-arithmetic)); `comptime` as the lowest-precedence core prefix ([decision 0009 §4](0009-compile-time-expressions.md#4-operand-of-comptime-and-core-syntax)); the rules of Milestone 3c (decisions 0024–0028) and of parameter-dependent paths (decision 0029).

**What exists** (#475, "What the code has today"): a Pratt parser over an `OperatorEnvironment` that holds only the postfix call and the path; no infix or prefix operator, no grouping parentheses (`E0023`, not supported yet); every symbol character outside the fixed multi-character tokens is a single-character `Punct` token (decision 0005 §7); no arithmetic, `Bool` or branches in BIR, and native code lowers every intrinsic as a trap (decision 0015 §5); a provisional built-in scope (`I32`, `Unit`, `TokenSequence`, `Type` and the intrinsics) instead of `core` and a prelude (decision 0005 §5); token sequences with `$(…)` splices, injected code parsed with the core environment and resolved at the injection site without hygiene (decisions 0016 §5, §9, 0021 §6); a syntax-only, single-file formatter; a semantic language server whose syntax services stay on its main loop (decision 0028 §3).

**Conflicts and gaps** (#475, items 1–17) are resolved in [§18](#18-conflicts-and-gaps).

**Out of scope** ([§22](#22-out-of-scope)): the items of owner Q14, postfix library operators (Q12), conditional compilation, effect attributes and compile-time I/O (Q11), and the implementation.

Guiding principle, as in decisions 0005, 0009, 0019 and 0024: **accept the smallest set of programs that runs the reference program and the milestone's companion fixtures, and reject everything else.** A form rejected now can be given a meaning later without breaking any program that compiles today. Milestone 4 changes tokenization ([§2](#2-tokenization)) and reserves new keywords and the hygiene marker; it changes the meaning of no program that compiles today except for the cases named in [§2](#2-tokenization) and [§11](#11-hygiene).

## Decision

### Overview

| # | Question | Rule | Source |
| --- | --- | --- | --- |
| 1 | Slicing, records and criteria | one milestone without sub-slices; criteria numbered C12–C17; one plan record, five topic records, one validation at the end | owner (Q1), proposed (numbering, record cut) |
| 2 | Tokenization | maximal runs of symbol characters are one token; fixed tokens and the hygiene marker first; independent of the active operators; amends decisions 0005 §7 and 0009 §2 | owner (Q13) |
| 3 | Built-in expression syntax | calls, paths and grouping parentheses are built in; `comptime` stays the lowest prefix; library operators are infix and prefix | owner (Q12) |
| 4 | Operator declarations | a top-level declaration in any module, exportable and importable, read syntactically; new keywords | owner (Q4) |
| 5 | Precedence | named precedence groups with relative order; unrelated groups need parentheses | owner (Q5) |
| 6 | `core` | Backseat sources in `library/core/`, embedded in the compiler, mounted as the module root `core`; a reserved module name; also in single-file mode | owner (Q6) |
| 7 | Activation | a default prelude activates `core`'s operators; other operators by explicit import; opt-out and replacement by a directive | owner (Q7) |
| 8 | Operator sets without execution | built from the preamble, the prelude and a structural parse of the imported modules; used by the compiler, `backseat fmt` and the language server's syntax services | owner (Q8) |
| 9 | Transformers | each operator names a compile-time transformer function: operands as token sequences, each spliced as one unit, returning the replacement; per use, under the budgets, no capabilities, no `inject` | owner (Q3), proposed (when and where expansion runs) |
| 10 | Generated code | parsed with the operator set of the insertion site; operator, precedence and prelude declarations in generated code are rejected | owner (Q9) |
| 11 | Hygiene | a marker on a name inside a literal binds it where the literal is written; plain names keep resolving at the insertion site; `$(…)` unchanged | owner (Q10) |
| 12 | The example convenience | checked `I32` arithmetic `+`, `-`, `*`, prefix `-` in `core` over narrow intrinsics that the interpreter and native code implement; the pipeline `x \|> f` | owner (Q2) |
| 13 | Attributes | `[[path]]` before `class` runs the named function as a "class complete" handler, before the registered hooks | owner (Q11) |
| 14 | Deferred items | edit API, edit capabilities, injected `export`, patterns, `Bool` and lazy operators, word operators, postfix operators, prelude bundles stay out; the Salsa evaluation is in | owner (Q14) |
| 15 | Reference program | the project `examples/operators/`, exit status 32; companion fixtures per criterion | owner (Q15), proposed (programs, exit status) |
| 16 | Acceptance criteria | the refined criteria of roadmap §6, each tied to C12–C17 | proposed |
| 17 | Diagnostics | new codes from `E0076`, assigned by the topic records; extended meanings of existing codes | proposed |
| 18 | Conflicts and gaps | the 17 items of #475 resolved or assigned | owner (Q1–Q15), proposed |
| 19 | Topic records | 0032 operator syntax; 0033 `core`, arithmetic and activation; 0034 transformers and generated code; 0035 hygiene; 0036 attributes | proposed |
| 20 | Task plan | thirteen tasks along their dependencies, ending with a Salsa evaluation and the validation | owner (Q1, Q14), proposed (tasks, order) |
| 21 | Amendments | decisions 0005, 0008, 0009, 0015, 0016, 0019, 0021, 0024, 0025, 0026, 0028; design record; architecture; roadmap | owner (Q2, Q6–Q14), proposed |
| 22 | Out of scope | see the list | owner (Q11, Q12, Q14) |
| 23 | Open points for the owner | five points where the answers meet agreed text they do not cover | proposed |

### 1. Roadmap, records and criteria

- **No sub-slices** (owner Q1): Milestone 4 is one slice, roadmap §6, with its name and section number, as Milestone 3b was (decision 0019 §1). It has one plan record (this one), topic records as needed ([§19](#19-topic-records)) and **one validation at the end** ([§20](#20-task-plan)). Interim states between tasks default to `E0023` (not supported yet) (owner Q1).
- **Criteria** (proposed): the six criteria of roadmap §6 are **C12–C17**, in their order there, with their texts kept ([Context](#context)). The refined criteria below them in roadmap §6 make each one testable; each is validated by the fixtures of [§15](#15-reference-program-and-companion-fixtures).
- **Roadmap structure** (proposed): §6 keeps its goal, deliverables and criteria, followed by a note naming this record, the reference program, the refined deliverables and criteria, the exclusions and the tasks, as §5.2 does for Milestone 3b. Later sections keep their numbers.
- **Start** (proposed): the topic records start once this record is accepted; each task starts once the records it needs are accepted ([§20](#20-task-plan)).

**Mapping** of the owner's answers and the deliverables of roadmap §6 to the criteria:

| Owner answer or deliverable | Criteria |
| --- | --- |
| Q2 arithmetic and pipeline in `core` | C12, C13, C17 |
| Q3 transformer functions | C13, C16, C17 |
| Q4 operator declarations | C12, C14 |
| Q5 precedence groups | C12, C14 |
| Q6 `core` embedded | C17 |
| Q7 prelude, imports and opt-out | C14 |
| Q8 operator sets without execution | C15 |
| Q9 insertion-site operators, frozen grammar | C13, C14 |
| Q10 hygiene marker | C13, C16; D6 |
| Q11 attributes | D3 ("preferably also one pattern or attribute transformation") |
| Q12 built-in syntax, grouping parentheses | C12, C15 |
| Q13 maximal runs | C12, C15 |
| Q14 Salsa evaluation | the closing note of roadmap §6 |
| Q15 reference program and fixtures | C12–C17 |
| D1 declarative operator syntax metadata and explicit activation/prelude handling | C12, C14 |
| D2 staged parsing with module-specific operator environments | C12, C14 |
| D3 a library-defined operator with semantic transformation; an attribute transformation | C13, C16, C17 |
| D4 minimal `core` and narrowly documented intrinsics | C17 |
| D5 formatter and editor integration without executing user code | C15 |
| D6 injection-site names and generation-site bound identifiers | C13 |

### 2. Tokenization

- **Maximal runs** (owner Q13): every run of adjacent symbol characters is **one token**. `+=`, `<>`, `|>` and `*-` are one token each. This **amends decision 0005 §7** (single-character `Punct` tokens, adjacent ones never combined) and **decision 0009 §2** (`=` stays a single-character `Punct`).
- **Fixed tokens first** (owner Q13): the built-in multi-character tokens `::`, `~>`, `//`, `/*`, `$(` and `` }` `` and the reserved hygiene marker ([§11](#11-hygiene)) are matched first; a run never includes them. The topic record 0032 fixes the exact rule (proposed: a run ends where a fixed token would begin) and the set of symbol characters that form runs (proposed: the ASCII symbol characters except the delimiters, `,` and `;`, the quotes, the backtick and the marker; whether `[`, `]`, `.`, `@` and `!` take part is decided with the attribute brackets of [§13](#13-attributes) and the postfix forms of Milestone 5, [§3](#3-built-in-expression-syntax)).
- **Adjacent operators need a space** (owner Q13): `x * -1` is two operators, `x*-1` is the one operator `*-`. A run that is no active operator but splits into active ones is diagnosed with the help "add a space" (record 0032 decides the code; proposed: `E0024`, an operator that is not in the operator environment, extended).
- **`comptime let`** (owner Q13): `comptime let x =-1;` lexes `=-` and is an error with that help, never silently an operator `=-`. This discharges the obligation of decision 0009 (Consequences). The `=` of `comptime let` and the `:` of parameters and fields stay matched by their text (decisions 0009 §2, 0017 §2), now as runs of one character.
- **Independent of the active operators** (owner Q13): tokenization never depends on which operators a module activates, so activating an operator can never change how existing code is tokenized (the deciding upside over longest match in the parser, #475 round 4).
- **Spliced tokens** (proposed; decision 0021 §6, "no re-lexing"): tokens that splices or concatenation place next to each other stay separate tokens; adjacency matters only for written text.
- **Programs that change** (proposed): no program that compiles today contains a run of two or more symbol characters outside a token-sequence literal, since every such `Punct` is rejected. Inside a literal that is never injected, a run that was several tokens becomes one; this is visible only in dumps.

### 3. Built-in expression syntax

- **Built in** (owner Q12): calls `f(…)`, paths `::` and **grouping parentheses** `( … )` are core syntax of the expression stage, not entries of an operator set. `comptime` stays the lowest-precedence prefix (decision 0009 §4): `comptime a + b` evaluates `a + b`.
- **The call stays built in** (owner Q12): this **amends the expectation of decision 0005 §10** that the call operator comes from a library in Milestone 4. Whether calls move into a library later is not decided by this record ([§23](#23-open-points-for-the-owner), point 1).
- **Grouping parentheses** (owner Q12): `(a + b) * c`; they end `E0023` for parenthesized expressions. Proposed: a parenthesized expression means its contents, so `(f)(x)` calls `f` (needed for the pipeline, [§12](#12-the-example-convenience)); the CST keeps the parentheses for the formatter ([§8](#8-operator-sets-without-executing-code)).
- **Library operators are infix and prefix** (owner Q12). **Postfix library operators** are not forbidden for good: they are decided in Milestone 5 together with the built-in postfix forms for references (`@`, `!`, design record §4), including the rule for a symbol that could be both postfix and infix (`a ! - b`). Until then a postfix operator declaration is `E0023`.
- **`comptime` and prefix operators** (proposed; record 0032 decides): a prefix operator's operand may be a `comptime` expression, which then extends as far as it does today (`-comptime a + b` is `-(comptime (a + b))`), so a library operator still never takes a `comptime` expression apart (decision 0009 §4).

### 4. Operator declarations

- **Form** (owner Q4): a **dedicated top-level declaration in any module**, exportable and importable like other declarations. It names the **symbol**, the **fixity** (infix or prefix), the **precedence group** ([§5](#5-precedence-groups)), the **associativity** (infix only) and the **transformer** ([§9](#9-transformers-and-expansion)). It is **read syntactically**, without executing code (architecture §8, stage 2).
- **Spelling** (provisional; record 0032 decides):

  ```text
  export infix operator <> (Joining, left) = join;
  export prefix operator - (Prefix) = negate;
  ```

- **Keywords** (owner Q4): the keyword or keywords of the declaration are reserved from Milestone 4 on. Proposed: `operator` and `precedence` are reserved; `infix`, `prefix`, `left`, `right`, `above` and `below` are contextual. Record 0032 decides.
- **Proposed rules for record 0032:** a symbol is one token of [§2](#2-tokenization) and is never a fixed token, the hygiene marker, `=` alone or `:` alone; one module declares a symbol at most once per fixity; the transformer is a function of the declaring module, found by name, which need not be exported (the operator's `export` is what other modules use); a declaration stands among the declarations of a file, not in a class or a block.

  *Amended 2026-12-29 (by [decision 0034 §1](0034-transformers-and-expansion.md#1-the-transformer-reference), #481, accepted 2026-12-29):* the transformer is any function that the name or path resolves to in the declaring module: its own functions, imported functions, module paths and static functions, with the export rules of paths; not an extern function, an intrinsic or an injected function (owner Q1 on #481). It needs no `export` in its own module.

### 5. Precedence groups

- **Named groups with relative order** (owner Q5): every infix operator belongs to a **named precedence group**. `core` declares its groups (provisionally `Pipeline`, `Additive`, `Multiplicative` and `Prefix`); a library declares its own groups **above or below existing ones**.
- **Unrelated groups** (owner Q5): operators whose groups have no declared relation **cannot be mixed without parentheses**; mixing them is diagnosed (C14).
- **Spelling** (provisional; record 0032 decides): `export precedence Joining above Additive below Multiplicative;`.
- **Proposed rules for record 0032:** the relation is the transitive closure of the declared `above`/`below` edges, and a cycle is an error; a group is a declaration that is exported and imported like an operator, and the prelude brings `core`'s groups ([§7](#7-activation-and-the-prelude)); associativity belongs to the operator ([§4](#4-operator-declarations)), and two operators of one group with different associativity cannot be chained without parentheses; prefix operators have a group as well, and a prefix operator binds more tightly than every infix operator unless its group says otherwise.

### 6. The `core` library

- **Location and loading** (owner Q6): `core` is written in Backseat, in **`library/core/`**, **embedded in the compiler binary** and **mounted as a module root `core`** next to the project's modules. It behaves identically in the CLI, the language server and tests.
- **Reserved name** (owner Q6): `core` is a reserved top-level module name: a project module `src/core.bs` (or a directory `src/core/`) is an error. This **amends decision 0025 §4** (proposed: `E0064`, an invalid module name, with the note "reserved for the core library").
- **Single-file mode** (owner Q6): `core` is available in single-file mode. This fulfills "except later the standard library" of [decision 0024 §3](0024-milestone-3c-plan.md#3-the-project-file-and-single-file-mode). Proposed: an import from `core` is allowed in a single file (it is no `E0065`, an import in a single file), and `core` is a top-level module for the first-segment rule of [decision 0025 §7](0025-modules-imports-and-the-scheduler.md#7-paths-and-name-lookup) in both modes, so `core::x` next to a declaration named `core` is `E0068` (an ambiguous first segment).
- **Contents** (owner Q2, Q5; proposed details): `core`'s precedence groups, the arithmetic operators and the pipeline ([§12](#12-the-example-convenience)), their transformers, and the declarations of the arithmetic intrinsics.
- **The bootstrap built-in scope** (proposed; record 0033 decides): the provisional built-in scope of decision 0005 §5 (`I32`, `Unit`, `TokenSequence`, `Type` and the intrinsics) is to be replaced by the `core` library and the prelude "when these exist" (decision 0005 §5). This record proposes the replacement in Milestone 4: the names move into `core` and reach every module through the prelude, with today's precedence kept (a declaration or an import shadows a prelude name, decision 0005 §5, decision 0025 §7 R9.8; design record §19.1). No answer covers this; see [§23](#23-open-points-for-the-owner), point 3.
- **Crate** (proposed; record 0033 decides): the sources are embedded by a small crate that the semantic database, the project loader and the formatter can depend on, so that the formatter still neither executes code nor depends on `backseat-sema` (development §2.2). The release build (development §4.3) must then read `library/` as well.

### 7. Activation and the prelude

- **Default prelude** (owner Q7): a default prelude is **active in every module** and **activates `core`'s operators** (design record §19.1).
- **Other operators** (owner Q7): every other operator is activated by an **explicit import of the operator**. Proposed spelling: `import digits::<>;`. Proposed: an operator or group declared in a module is active in that module without an import (the declaration is explicit); see [§23](#23-open-points-for-the-owner), point 4.
- **Opt-out and replacement** (owner Q7): a module may **opt out of** or **replace** the default prelude with a **directive next to its imports**. Proposed spelling: `prelude none;`. Proposed reading of "replace" in Milestone 4: opting out and importing the wanted operators explicitly; a directive that names another prelude waits with third-party prelude bundles (owner Q14). See [§23](#23-open-points-for-the-owner), point 2.
- **Third-party prelude bundles wait** (owner Q7, Q14).
- **Conflicts** (design record §19.1): an explicit import beats the prelude; two explicit imports of one symbol with the same fixity are an error unless resolved (C14). Proposed: an infix and a prefix operator of one symbol (`-`) coexist.
- **Inactive operators** (C14): a run that names no active operator is diagnosed (proposed: `E0024`, extended), with a help naming the import when a module of the program declares such an operator.

### 8. Operator sets without executing code

- **Read the imports syntactically** (owner Q8): a module's operator set is built from its **preamble** (its imports and prelude directive), **`core`'s prelude** and a **structural parse of the imported modules' operator and precedence declarations**, without executing code and without semantic analysis (architecture §8, stage 2; development §2.2).
- **Who uses it** (owner Q8): the compiler, **`backseat fmt`** and the **language server's syntax services** read the project's files for that. This amends [decision 0028 §3](0028-ide-semantic-services.md#3-the-worker): the syntax services on the main loop read the declarations of the imported modules (from open documents or from disk).
- **Conservative fallback** (architecture §8; proposed, record 0033 decides): when a declaration cannot be read (a missing or unparsable module, a single file whose imports are not available), the operators it would provide are unknown: the compiler reports them, and the formatter keeps the affected expressions as they are (decision 0008 §7). Proposed: `backseat fmt` on a single `.bs` file keeps the single-file mode of [decision 0025 §2](0025-modules-imports-and-the-scheduler.md#2-selecting-the-mode) and therefore formats only what `core`'s prelude makes parsable; formatting a project uses the project's operators.
- **Formatting** (owner Q12, C15; record 0032 decides, amending decision 0008): the formatter **preserves grouping**: it keeps written parentheses and never inserts or removes any; it spaces infix operators and keeps prefix operators attached; formatting stays idempotent.

### 9. Transformers and expansion

- **A transformer function per operator** (owner Q3): the declaration names a **compile-time function** that is called with the **operands as token sequences** and returns the **replacement tokens**. Proposed signatures: `(lhs: TokenSequence, rhs: TokenSequence) ~> TokenSequence` for infix and `(operand: TokenSequence) ~> TokenSequence` for prefix operators; record 0034 decides the checks.
- **Operands keep their grouping** (owner Q3): each operand is **spliced as one unit**, so `` `{ $(lhs) * 2 }` `` with the operand `a + b` means `(a + b) * 2`. Proposed: an operand sequence carries invisible group delimiters, like the `None`-delimited groups of Rust's procedural macros, so `$(…)` keeps its meaning (decision 0021 §6, owner Q10) and the grouping is a property of the value.
- **Runs** (owner Q3): a transformer **runs per use**, under the usual **budgets** (`E0042`–`E0044`: step budget, call depth, nesting), **in the IDE with no capabilities** (decision 0028 §7), and it **does not `inject`** (proposed: `E0049`, `inject` outside a block's run, extended).
- **When** (proposed; record 0034 decides): the parser records an operator use as an operator-application node; semantic analysis **expands** it when it checks the expression, as a nested evaluation, parses the result as an expression with the insertion site's operator set ([§10](#10-generated-code-and-the-frozen-grammar)) and checks the result in place. Running a transformer of another module is a request into that module (decision 0025 §14). The expansion depends only on the operand tokens, so a use is expanded once per input revision and its result reused; dependency tracking (decision 0027) records it like a `comptime` site, and two-phase checking (decision 0029) expands uses in the first phase.
- **Provenance and traces** (C16; proposed, record 0034 decides): nodes of an expansion get a **new provenance kind** naming the use site, the operator declaration and the transformer (architecture §3.2, §12; #475 item 14). A diagnostic in expanded code keeps its code, puts its primary label in the transformer's literal, and adds "expanded from this use of `<>`" at the use and "operator declared here" at the declaration.

*Amended 2026-12-29 (by [decision 0034 §2](0034-transformers-and-expansion.md#2-signature-and-checks)–[decision 0034 §11](0034-transformers-and-expansion.md#11-labels-and-traces), #481, accepted 2026-12-29):* the proposals are decided: the signatures are checked once per declaration after construction (`E0084`, not a transformer); every operand is an invisible group that acts as a primary; uses expand outside-in when sema checks the expression, with the operator set of the use's module; each expansion is a derived result of its use with a dependency record, so "depends only on the operand tokens" is refined: it also depends on what the run read; a run is granted no capability whatever the policy grants; running a transformer of another module during construction is a request into the module that declares the function; expansion belongs to the static phase; `Provenance::Expanded` holds the use, the declaration, the transformer and the token spans; the primary label stays where the offending tokens come from, and for `core`'s transformers it moves to the use.

### 10. Generated code and the frozen grammar

- **Insertion site's operators** (owner Q9): **injected tokens and transformer output are parsed with the operator set of the module where the code is inserted**, as names resolve there (decision 0016 §9). This **amends decision 0016 §5** (injected tokens parsed with the core environment) and architecture §8.
- **Grammar fixed after the early phase** (owner Q9; architecture §8): **operator, precedence-group and prelude declarations in generated code** (injected code, compile-time blocks, hooks and transformer output) are **rejected with a new diagnostic** (C14). Record 0034 assigns the code.

*Amended 2026-12-29 (by [decision 0034 §9](0034-transformers-and-expansion.md#9-generated-code), #481, accepted 2026-12-29):* the code is `E0083` (a grammar declaration in generated code); it also covers operator imports, applies in every injected fragment (declarations and class members, from blocks and hooks) and rejects the `inject` call; in transformer output, which is an expression, the words are ordinary tokens (`E0021`, an unexpected token).

### 11. Hygiene

- **A marker on the name** (owner Q10; spelling illustrative): inside a token-sequence literal, `#name` (or `#path::name`) marks a name: ``` `{ #combine($(lhs), $(rhs)) }` ```. The name is **resolved in the scope where the literal is written, when the literal is evaluated**, and becomes **one bound token** that refers to that declaration wherever the code is inserted.
- **What it binds** (owner Q10): functions, types and classes, **including non-exported ones**. Proposed (record 0035 decides): a marker on a parameter or binding is an error, since they have no meaning at the insertion site; intrinsics can be bound like functions.
- **Reserved character** (owner Q10): the marker character is reserved and can never be a library operator symbol ([§2](#2-tokenization)); `@` is excluded because design record §4 plans it for references. Proposed: a marker outside a literal, or not followed by a name, is `E0021` (unexpected token). No program in the repository has a `#` in a literal; a program with a lone `#` in a literal that is never injected stops compiling, which is accepted (decision 0005 §4).
- **Unchanged** (owner Q10): plain names keep resolving at the insertion site (decision 0016 §9), and `$(…)` keeps its meaning (decision 0021 §6): `$(Point)` still inserts the name `Point`, resolved where the code is inserted. This **amends decision 0016 §9** and **decision 0021 §6** only in that "provisional until hygiene in Milestone 4" ends: hygiene comes through the marker, not through splicing.
- **Discussion** (#475, round 3 continued): letting `$(helper)` bind a function would give splicing two meanings depending on the value's type; the owner dropped that recommendation.
- *Decided 2026-12-29 by [decision 0035](0035-hygiene-bound-names.md) (accepted 2026-12-29):* the marker is `#`; a marked name is resolved statically when the enclosing body is checked; parameters, bindings, modules and groups cannot be bound (`E0086`), `#Self` in an anonymous class and `#` before an operator run are `E0023`; export is checked at the literal's site only ([decision 0035 §4](0035-hygiene-bound-names.md#4-what-may-be-bound), [decision 0035 §5](0035-hygiene-bound-names.md#5-visibility)).

### 12. The example convenience

- **Both** (owner Q2): **checked `I32` arithmetic** and **a pipeline operator**, both declared in `core`.
- **Arithmetic** (owner Q2): `+`, `-` and `*` and **prefix `-`**, backed by **narrow intrinsics that both the interpreter and native code implement**: the first intrinsics that native code generation lowers to code rather than a trap. This **amends decision 0015 §5** (every intrinsic is compile-time-only and lowered as a trap); `E0048` (a compile-time-only operation reachable at runtime) does not apply to them. Their transformers expand to calls of the intrinsics through bound names ([§11](#11-hygiene)), so the operators use the intended extension mechanism (C17). Record 0033 decides the intrinsics' names, signatures and BIR form and documents them narrowly (C17).
- **Overflow** (owner Q2): an overflow is a **program error at compile time** and a **trap at runtime**, provisional until an `Optional` type exists (design record §20). Proposed: the runtime trap uses `llvm.trap`, as the trapping bodies of decision 0015 §5 do, so the process ends by a signal; the fixture convention for a trapping run is record 0033's.
- **Pipeline** (owner Q2): `x |> f` expands to `f(x)`, a pure token transformation: ``` `{ $(rhs)($(lhs)) }` ```, which relies on `(f)(x)` meaning `f(x)` ([§3](#3-built-in-expression-syntax)). Proposed: `|>` is the only operator of the group `Pipeline`, the lowest group of `core`.
- **Not in Milestone 4** (owner Q14): `Bool`, comparisons, lazy operators (`and`, `or`) and word operators.

### 13. Attributes

- **Class handlers** (owner Q11): an attribute **`[[path]]` before `class`** (provisional syntax) names a function `(T: Type) ~> Unit`, which **runs as a "class complete" handler of that class**, **before the module's registered hooks**, reusing 3c.2's event, transaction and edit ownership (decision 0026 §6, §7, §12). This **amends decision 0026 §6** ("What runs") and decides **#350 item 3** (design record §25.4).
- **AST nodes** (owner Q11; design record §18): attributes are AST nodes with provenance.
- **Proposed rules for record 0036:** several attributes run in written order; the handler is checked as a hook handler (decision 0026 §4, `E0074`, a handler that is not `(T: Type) ~> Unit`); an attribute on another declaration or with arguments is `E0023`; an attribute on an injected class applies when that class's event is raised; whether `[[…]]` stands before or after `export`.
- **Milestone 6** (owner Q11): conditional compilation, effect attributes and compile-time I/O (#350 items 2 and 4).

*Amended 2026-12-29 (by [decision 0036](0036-attributes.md), #483, accepted 2026-12-29):* the proposed rules are decided: attributes are written `[[path]]` (two `[` and two `]` tokens), one per pair, before `export`, run in written order; the handler is checked with `E0074`, extended; attributes on other declarations, fields and static functions and attribute arguments are `E0023`; an attribute on an injected class runs at that class's event. Duplicates run twice, without a diagnostic (owner Q7 on #483).

### 14. Deferred items

**Out of Milestone 4** (owner Q14):

- the **source-level edit API**: decision 0019 §13's target moves (proposed: to Milestone 6, with the AST values it needs; [§23](#23-open-points-for-the-owner), point 5);
- **edit capabilities as values** (decision 0024 §10, §19), which also need the moves of Milestone 5;
- **`export` in injected code**;
- **library patterns**, which need enums and `match`;
- **`Bool` and lazy operators**, and **word operators** (`and`, `or`, `not`, design record §2.1);
- **postfix library operators** ([§3](#3-built-in-expression-syntax), owner Q12);
- **third-party prelude bundles**.

**In Milestone 4** (owner Q14): a **closing task that evaluates Salsa** against the examples of Milestones 3 and 4 and records the result (roadmap §6, architecture §14). Proposed: the result is a decision record with the next free number; no Salsa dependency is added by Milestone 4 (architecture §9, AGENTS.md), adopting it needs that record's acceptance.

**Unchanged** (owner Q14): UFCS ([#316](https://github.com/mgerhold/backseat/issues/316)) and nested classes ([#343](https://github.com/mgerhold/backseat/issues/343)) stay with Milestone 5.

### 15. Reference program and companion fixtures

#### The reference program

A project **`examples/operators/`** (owner Q15; name provisional) of four modules plus `project.bs` (`project operators;`). Every spelling is provisional.

```text
// src/main.bs
import digits::<>;
import shapes::Point;

function double(x: I32) ~> I32 {
    x * 2
}

function main() ~> I32 {
    Point::fields() <> Point::sum() * (1 + 1) + -10 |> double
}
```

```text
// src/digits.bs
export precedence Joining above Additive below Multiplicative;

export infix operator <> (Joining, left) = join;

function join(lhs: TokenSequence, rhs: TokenSequence) ~> TokenSequence {
    `{ #combine($(lhs), $(rhs)) }`
}

function combine(high: I32, low: I32) ~> I32 {
    high * 10 + low
}
```

```text
// src/shapes.bs
[[derive::add_fields]]
export class Point {
    x: I32;
    y: I32;

    comptime {
        inject(`{ function sum() ~> I32 { $(field_count(Self)) + 1 } }`);
    }
}
```

```text
// src/derive.bs
export function add_fields(T: Type) ~> Unit {
    inject(`{ function fields() ~> I32 { $(field_count(T)) } }`);
}
```

What each module shows:

- **`core`** (implicit, through the prelude): the arithmetic operators and their groups, prefix `-`, and `|>` (owner Q2, Q7).
- **`digits`**: a library operator `<>` with its own precedence group between `Additive` and `Multiplicative`, whose transformer uses the bound helper `#combine`, a function that is not exported (owner Q10, Q15).
- **`shapes`**: a class whose block injects code that uses `+`, parsed with `shapes`' operator set (owner Q9, Q15), and an attribute that runs `derive::add_fields` when `Point` is complete (owner Q11).
- **`main`**: an explicit operator import, grouping parentheses, precedence across four groups, prefix `-` and the pipeline.

Evaluation:

- The block in `Point` sees `x` and `y`, so `sum` is `function sum() ~> I32 { 2 + 1 }`, which returns 3.
- When `Point` is complete, the attribute's handler sees two fields and injects `function fields() ~> I32 { 2 }`.
- `main` parses as `((fields() <> (sum() * (1 + 1))) + (-10)) |> double`: `sum() * 2` is 6, `2 <> 6` is `combine(2, 6)` = 26, `26 + -10` is 16, and `16 |> double` is `double(16)`.
- **Exit status 32** (proposed; owner Q15 leaves it to this record) on x86-64 Linux; the interpreter gives the same result.

#### Companion fixtures

One or more per criterion (owner Q15); the programs are proposed and may be refined by the tasks that add them.

- **Precedence, associativity and fixity** (C12): `function main() ~> I32 { 2 + 3 * 4 - -1 - 5 }` exits with 10 (with `-` right-associative it would be 20); a project whose library declares a right-associative `~~` that expands to `#combine` exits with 33 for `1 ~~ 2 ~~ 3` (left-associative: 123).
- **Unrelated groups** (C12, C14): an operator of a group without a relation to `Additive` mixed with `+` without parentheses is diagnosed; with parentheses the program builds.
- **An inactive operator and a conflicting import** (C14): `main.bs` using `<>` without `import digits::<>;` is diagnosed with a help that names the import; importing `<>` from two modules is a conflict.
- **An operator declaration in injected code** (C14): ``comptime { inject(`{ infix operator <+> (Additive, left) = f; }`); }`` is rejected with the diagnostic of [§10](#10-generated-code-and-the-frozen-grammar); so are a precedence declaration and a prelude directive there.
- **Formatter grouping and idempotence** (C15): `1+2*( 3-4 )` formats to `1 + 2 * (3 - 4)` and stays unchanged when formatted again; the reference program is formatted unchanged; a project whose transformer never terminates is formatted all the same, which shows that no code runs.
- **An invalid transformer output with its trace** (C16): a transformer returning `` `{ $(lhs) + } `` gives the syntax error in its literal with the labels of [§9](#9-transformers-and-expansion); one returning `` `{ unit } `` where `I32` is expected gives `E0012` (a type mismatch of the tail expression) with the same trace.
- **Hygiene against a shadowing name** (C13): `main.bs` declares its own `function combine(a: I32, b: I32) ~> I32 { 0 }`; `function main() ~> I32 { 1 <> 2 }` still exits with 12.
- **Overflow** (owner Q2, Q15): `function main() ~> I32 { comptime 2147483647 + 1 }` is a program error at compile time; `function main() ~> I32 { 2147483647 + 1 }` builds, and the executable traps; the interpreter reports the program error.
- **A generated expression** (C13): the reference program's `sum` (injected code using `+`) and the expansions of `<>` and `|>`; a `dump bir` snapshot shows the checked BIR of the expansions.
- **An attribute** (Q11): the reference program; with the block removed and the attribute kept, `Point::fields()` is 2 and `Point::sum()` is `E0059` (a path that names no static function).

### 16. Acceptance criteria

The refined criteria of roadmap §6, each with the criterion it makes testable:

- **C12–C17**, verbatim ([Context](#context)).
- The reference program builds and exits with status 32 on x86-64 Linux; the interpreter gives the same result (C12, C13, C17).
- The precedence, associativity and fixity fixtures give their exit statuses; mixing unrelated groups without parentheses is diagnosed (C12).
- Code injected by a block and the output of a transformer use operators of the insertion site, and their checked BIR is valid (C13).
- An inactive operator, a conflicting import and an operator, precedence or prelude declaration in generated code are diagnosed (C14).
- The formatter preserves parentheses and grouping, is idempotent on every fixture, and formats a project without running a transformer (C15).
- An invalid transformer output is diagnosed in the transformer's literal with labels at the use and the declaration (C16).
- `core`'s operators are declared in `library/core/` and expand through transformers; the arithmetic intrinsics are documented in development §6 or their record, and are the only new intrinsics (C17).
- A bound name refers to its declaration where the literal is written, also when the insertion site declares the same name (C13; D6).
- Overflow is a program error at compile time and a trap at runtime.
- The formatter, the dumps, the language server's document symbols and syntax services and the TextMate grammar support the new syntax.
- The Salsa evaluation is recorded.

### 17. Diagnostics

**New codes** (all proposed): numbered from **`E0076`** by the topic records, with stages, messages and labels.

| Problem | Example | Record |
| --- | --- | --- |
| a malformed operator or precedence declaration, a postfix declaration (or `E0023`) | `infix operator ( (Additive, left) = f;` | 0032 |
| an unknown precedence group, or a cycle among groups | `precedence A above A;` | 0032 |
| operators of unrelated groups mixed without parentheses | `1 + 2 %% 3` | 0032 |
| two operators of one symbol and fixity in one module | two `infix operator <>` | 0032 (or `E0004`, a duplicate definition, extended) |
| a prelude directive that is malformed or misplaced | `prelude none;` after a declaration | 0033 |
| conflicting operator imports | `import a::<>; import b::<>;` | 0033 (or `E0004`, extended) |
| a program error in arithmetic at compile time (overflow) | `comptime 2147483647 + 1` | 0033 |
| an operator, precedence or prelude declaration in generated code | an injected `infix operator` | 0034 |
| a transformer whose signature does not fit its operator | `= main` | 0034 |
| a marker on something that cannot be bound | `` `{ #x } `` for a parameter `x` | 0035 (`E0086`) |
| an attribute whose handler is not `(T: Type) ~> Unit` | `[[main]]` | 0036 (or `E0074`, not a hook handler, extended) |

**Existing codes with extended meanings** (proposed): `E0004` (operator and group declarations); `E0005` and `E0006` (names after the marker); `E0012` and the other checks of expanded code, with the expansion trace; `E0021` (the marker outside a literal); `E0023` (parenthesized expressions no longer; postfix operators, attributes in other positions or with arguments, word operators); `E0024` (an inactive operator, a run that splits into active operators with the help "add a space"); `E0041`–`E0044` (transformer runs: cycles and budgets); `E0045` (a transformer that requests a capability); `E0048` (no longer for the arithmetic intrinsics); `E0049` (`inject` in a transformer); `E0057` (unchanged; whether a negative `I32` may now be spliced as a grouped `-n` is record 0035's question; decided there: yes, with task 7); `E0064` (`core` as a module name); `E0065` (not for imports from `core`); `E0068` (`core` as a first segment); `E0074` (attribute handlers).

*Amended 2026-12-29 (by [decision 0034 §6](0034-transformers-and-expansion.md#6-limits) and [decision 0034 §16](0034-transformers-and-expansion.md#16-diagnostics), #481, accepted 2026-12-29):* record 0034 fixes `E0083` (a grammar declaration in generated code) and `E0084` (not a transformer); more than 256 levels of expansion is `E0025` (an expression nested too deeply), and all runs of one outermost use share one step budget (`E0042`); an expansion counts as a level of the evaluation nesting (`E0044`) only when it runs during another evaluation.

### 18. Conflicts and gaps

| # (#475) | Item | Resolution | Where |
| --- | --- | --- | --- |
| 1 | No semantics for an operator to expand to | Both: arithmetic over narrow intrinsics that native code implements, and the pipeline over calls | owner Q2; [§12](#12-the-example-convenience), record 0033 |
| 2 | No grouping parentheses | Built-in grouping parentheses | owner Q12; [§3](#3-built-in-expression-syntax), record 0032 |
| 3 | Spliced operands lose grouping | Operands are spliced as one unit | owner Q3; [§9](#9-transformers-and-expansion), record 0034 |
| 4 | Injected tokens use the core environment | The insertion site's operator set; amends decision 0016 §5 | owner Q9; [§10](#10-generated-code-and-the-frozen-grammar) |
| 5 | The call operator in a library | Calls stay built in; amends decision 0005 §10 | owner Q12; [§3](#3-built-in-expression-syntax) |
| 6 | Tokenization | Maximal runs, independent of activation; `=-` diagnosed; word operators out | owner Q13, Q14; [§2](#2-tokenization) |
| 7 | Formatter dependency boundary | Operator sets read syntactically from the project's files; conservative fallback | owner Q8; [§8](#8-operator-sets-without-executing-code), record 0033 |
| 8 | Where `core` lives | `library/core/`, embedded, module root `core`, reserved name, single-file mode | owner Q6; [§6](#6-the-core-library) |
| 9 | Built-in scope versus prelude | Proposed: moved into `core` and the prelude, shadowing kept | proposed; [§6](#6-the-core-library), record 0033, [§23](#23-open-points-for-the-owner) point 3 |
| 10 | Hygiene mechanism | A marker on the name; non-exported declarations included | owner Q10; [§11](#11-hygiene), record 0035 |
| 11 | Rejecting grammar changes | Declarations in generated code rejected with a new code | owner Q9; [§10](#10-generated-code-and-the-frozen-grammar), record 0034 |
| 12 | Attributes | Class handlers; #350 items 2 and 4 to Milestone 6 | owner Q11; [§13](#13-attributes), record 0036 |
| 13 | Edit API and generated exported API | Out of Milestone 4 | owner Q14; [§14](#14-deferred-items) |
| 14 | Provenance of expansions | A new provenance kind | proposed; [§9](#9-transformers-and-expansion), record 0034 |
| 15 | When transformations run | Per use, during checking, under the budgets, no capabilities, no `inject` | owner Q3, proposed; [§9](#9-transformers-and-expansion), record 0034 |
| 16 | Salsa | A closing evaluation task | owner Q14; [§14](#14-deferred-items), [§20](#20-task-plan) |
| 17 | Interim states | `E0023` between tasks | owner Q1; [§20](#20-task-plan) |

### 19. Topic records

Five topic records decide the details, each starting with owner questions, as for decisions 0020–0022 and 0025–0028. **Cut** (proposed): along the tasks of [§20](#20-task-plan), so that independent tasks can start once their own record is accepted.

1. **0032 — Operator syntax: tokenization, declarations, precedence and parsing** (Q4, Q5, Q12, Q13). Must decide:
   - the set of symbol characters that form runs, the rule for fixed tokens inside runs, and the diagnostics for runs that are no active operator ("add a space");
   - the spelling of the operator declaration and the precedence-group declaration, the keywords and contextual words, where declarations may stand, duplicates;
   - the group relation (transitivity, cycles), associativity per operator or per group, non-associative operators, the precedence of prefix operators and their interplay with `comptime`;
   - grouping parentheses in the CST, the AST and `(f)(x)`; the operator-application node;
   - the extension of `OperatorEnvironment` to infix and prefix entries with groups, and recovery in the Pratt parser;
   - the formatting of operators, parentheses and the new declarations (an amendment of decision 0008), and the TextMate grammar.
2. **0033 — The `core` library, arithmetic, the prelude and activation** (Q2, Q6, Q7, Q8). Must decide:
   - the layout of `library/core/`, the embedding crate and the dependency boundary for the formatter, the reserved name, `core` in single-file mode and in source maps, dumps and diagnostics;
   - whether the bootstrap built-in scope moves into `core` ([§6](#6-the-core-library)), and how intrinsics are declared there;
   - the arithmetic intrinsics: names, signatures, BIR form, interpreter semantics, LLVM lowering with overflow checks, the program error and its code, the trapping run in the fixture convention;
   - the prelude's contents, the directive's spelling and position, opt-out, operator imports, activation and conflicts and their diagnostics;
   - building a module's operator set syntactically (the API shared by the compiler, `backseat fmt` and the language server), the conservative fallback, and the reading of project files by the syntax services (an amendment of decision 0028 §3).
3. **0034 — Transformers, expansion and generated code** (Q3, Q9). Must decide:
   - the transformer's signature and checks, compile-time-only status, how it is named in the declaration and whether it must be exported;
   - the operand sequences (invisible groups), expansion during checking, caching per use, requests into the declaring module, cycles, budgets, cancellation and capabilities;
   - parsing transformer output and injected tokens with the insertion site's operator set (amending decision 0016 §5), and the rejection of declarations in generated code;
   - the provenance kind of expansions, the trace labels, dumps, hover and go-to-definition on operator uses;
   - dependency tracking (decision 0027) and two-phase checking (decision 0029) of expansions.
4. **0035 — Hygiene: bound names** (Q10). Must decide:
   - the marker's spelling (`#` illustrative), the token, where it may stand (names and paths), and errors outside literals;
   - resolution in the literal's scope at evaluation, statically checked where possible; what may be bound (functions, types, classes, intrinsics; not parameters or bindings); export rules;
   - the bound token's representation, its dumps, its formatting inside literals, and how name resolution, dependency tracking, hover and go-to-definition treat it;
   - the end of "provisional until hygiene" in decision 0021 §6, and whether a negative `I32` may be spliced now that prefix `-` exists.
5. **0036 — Attributes** (Q11). Must decide:
   - the syntax (`[[path]]` provisional) and its position relative to `export`, arguments (`E0023` proposed), several attributes;
   - the AST node and its reflection, its provenance;
   - the order with registered hooks (amending decision 0026 §6), handler checks, attributes on injected classes, transactions and edit ownership;
   - formatting, dumps, document symbols and the TextMate grammar.

Proposed: 0032 and 0033 first (the parsing tasks need them), 0034–0036 next; 0035 and 0036 may be written while the parsing tasks run.

### 20. Task plan

No sub-slices (owner Q1); the tasks follow their real dependencies. Every task adds its diagnostics, tests and documentation, and every bug fix a regression test; a state between tasks that a later task completes is reported as `E0023` (not supported yet) (owner Q1).

| # | Task | Record | Needs | Interim state |
| --- | --- | --- | --- | --- |
| 1 | **Tokenization:** maximal runs, the marker token, `[[` as decided, the "add a space" diagnostic | 0032 (0035 for the marker) | — | the marker in a literal is `E0023` until task 6 |
| 2 | **Expression parser:** grouping parentheses, infix and prefix entries with groups in the operator environment, the operator-application node, formatting of operators and parentheses | 0032 | 1 | — (no operator set has entries yet, so operator uses stay `E0024`) |
| 3 | **Operator and precedence declarations and operator sets:** syntax and AST, exports and imports, the prelude directive, the syntactic operator set per module, activation and conflict diagnostics | 0032, 0033 | 2 | a use of a declared operator is `E0023` until task 7 expands it; the prelude is empty until task 8 |
| 4 | **`core` mounted:** the embedded library, the module root `core`, the reserved name, single-file mode, the built-in scope moved (if accepted) | 0033 | — (parallel with 1–3) | — |
| 5 | **Arithmetic intrinsics:** BIR, interpreter, LLVM with overflow checks, the program error, `E0048` | 0033 | — (parallel) | tested through `backseat-ir`, the interpreter and codegen; not reachable from source until task 8 |
| 6 | **Hygiene:** bound tokens, resolution, dumps, hover and go-to-definition | 0035 | 1 | — |
| 7 | **Transformers and expansion:** checks, expansion per use, operand groups, insertion-site parsing of injected code and output, rejection of declarations in generated code, provenance and traces, dependency tracking | 0034 | 3, 4 | — |
| 8 | **`core`'s operators:** groups, `+`, `-`, `*`, prefix `-` and `\|>` in `library/core/`, the prelude's contents; arithmetic and overflow fixtures | 0033 | 5, 6, 7 | — |
| 9 | **Attributes:** syntax, AST node, handler runs before the registered hooks | 0036 | 1 | — |
| 10 | **Formatter and editor:** `backseat fmt` and the language server's syntax services with project operator sets, the TextMate grammar (declarations, operators, the marker, attributes), document symbols for operator and precedence declarations | 0032, 0033 | 3 | — |
| 11 | **The reference program** `examples/operators/` and the companion fixtures | — | 8, 9, 10 | — |
| 12 | **Salsa evaluation** against the examples of Milestones 3 and 4; a decision record with the result | — | 11 | — |
| 13 | **Validation** of C12–C17 with the evidence on the epic, including the manual VS Code checks | — | 1–12 | — |

*Amended 2026-12-29 (by [decision 0036 §18](0036-attributes.md#18-tasks-and-interim-states), #483, accepted 2026-12-29):* task 1 has no attribute work ("`[[` as decided" is struck: attributes need no lexer change); task 9 is split into 9a and 9b by decision 0033 §3; **9a needs only record 0036**, not task 1; 9b needs 9a; task 4 needs 9a; task 11 needs 9b.

- *Amended 2026-12-29 by [decision 0035 §13](0035-hygiene-bound-names.md#13-interim-states-and-tasks) (accepted 2026-12-29):* task 6 also corrects the help of `E0057` for a negative splice and gives the help ``bind it where the literal is written`` in injected code; task 7 also splices a negative `I32` as a grouped prefix `-`, which removes that `E0057`.
- **Parallel work** (proposed): tasks 4 and 5 can start at once; task 6 and task 9 after task 1, in parallel with tasks 2 and 3; task 10 after task 3, in parallel with tasks 7 and 8; task 12 may run in parallel with task 13.
- **Manual checks** (owner, 2026-12-28): task PRs never wait for checks in VS Code; their checklists go to task 13, which does them (highlighting of declarations, operators, the marker and attributes; formatting on save with imported operators; diagnostics, hover and go-to-definition on operator uses and bound names).

### 21. Amendments

Each amended document gets a dated note (2026-12-29, by this record, *accepted* 2026-12-29) that links the section of this record:

- **[Decision 0005](0005-milestone-1-grammar.md) §7** (owner Q13): maximal runs replace single-character `Punct` tokens; the fixed multi-character tokens and the marker are matched first. **§10** (owner Q12): calls stay built in; the expectation that the call operator comes from a library in Milestone 4 no longer holds.
- **[Decision 0009](0009-compile-time-expressions.md) §2 and Consequences** (owner Q13): `=` is a run like any other; `comptime let x =-1;` lexes `=-`, an error with the help "add a space", which discharges the Consequence. **§4** (owner Q12): grouping parentheses exist, so the sentence that `comptime` cannot apply to the callee of a call alone "while parenthesized expressions are not supported" no longer holds; `comptime` stays the lowest prefix.
- **[Decision 0008](0008-formatting-rules.md) Consequences** (owner Q12): the call layout is not provisional because of library-defined calls any more, since calls stay built in; the formatter uses the module's operator set (record 0032 amends the rules).
- **[Decision 0015](0015-capability-gate.md) §5** (owner Q2): the arithmetic intrinsics are not compile-time-only, and native code implements them.
- **[Decision 0016](0016-token-sequences-and-inject.md) §5** (owner Q9): injected tokens are parsed with the insertion site's operator set, not the core environment. **§9** (owner Q10): hygiene comes through a marker on the name; unmarked names keep resolving at the injection site.
- **[Decision 0019](0019-milestone-3b-plan.md) §13** (owner Q14): the edit API is not part of Milestone 4.
- **[Decision 0021](0021-reflection.md) §6** (owner Q10): the splice table stays as it is; hygiene does not change it.
- **[Decision 0024](0024-milestone-3c-plan.md) §3** (owner Q6): `core` is available in single-file mode; **§10 and §19** (owner Q14): edit capabilities as values are not part of Milestone 4.
- **[Decision 0025](0025-modules-imports-and-the-scheduler.md) §4 and §7** (owner Q6): `core` is a reserved module name and a top-level module in both modes.
- **[Decision 0026](0026-initialization-hooks-and-edit-ownership.md) §6** (owner Q11): attribute handlers of a class run before the registered hooks.
- **[Decision 0028](0028-ide-semantic-services.md) §3** (owner Q8): the syntax services read the operator declarations of imported modules.
- **[Language design record](../language/language-design-decisions.md):** §2.3 (tokenization, owner Q13), §15 (the hygiene marker, owner Q10), §18 (attributes, owner Q11), §19 (calls built in; infix and prefix library operators with groups and transformers, owner Q3–Q5, Q12), §19.1 (the default prelude, imports and the directive, owner Q7), §20 (overflow traps until `Optional`, owner Q2), §25.1 item 4 (owner Q4, Q5, Q7, Q13), §25.2 (the prelude directive, owner Q7), §25.4 (#350 item 3 decided, owner Q11).
- **[Architecture](../architecture/architecture.md):** §8 (tokenization, insertion-site operators, operator sets read syntactically, owner Q8, Q9, Q13), §13 (`core` embedded, owner Q6), §14 (the rows on operators and Salsa, owner Q14).
- **[Roadmap](../architecture/roadmap.md):** §6 gets the note, the reference program, the refined deliverables and criteria, the tasks and the exclusions ([§1](#1-roadmap-records-and-criteria)); the note of §5.1 on the edit API says that it is not part of Milestone 4 either ([§14](#14-deferred-items)). The out-of-scope lists of §5.2 and §5.3.2, which name Milestone 4, keep their history.
- **Left to the topic records** (each amends when it decides): decision 0002 (a trapping run in fixtures), decision 0008 (formatting operators, parentheses, declarations, attributes), decision 0010 (arithmetic values and program errors), decision 0011 (budgets of transformer runs), decision 0027 (dependency records of expansions), decision 0029 (expansion in two-phase checking), architecture §3.2 and §3.3 (the provenance kind, the arithmetic in BIR) and development §6.1 (the new codes, with the implementing tasks).

### 22. Out of scope

- The deferred items of [§14](#14-deferred-items) (owner Q14).
- **Postfix library operators** (owner Q12): Milestone 5.
- **Conditional compilation, effect attributes and compile-time I/O** (owner Q11): Milestone 6.
- **UFCS and nested classes** (owner Q14): Milestone 5.
- **Qualified operator uses** (an operator named by a path at its use): not part of Milestone 4; a qualified path still reaches the transformer function itself.
- **Operator overloading** (design record §2.1: no overloading): an operator has exactly one transformer.
- **Non-ASCII operator symbols** (decision 0005 §7): still rejected lexically.
- **The standard library `std`.**

### 23. Open points for the owner

The answers cover the plan; these points touch agreed text that the answers do not cover, or read an answer in a way the owner should confirm. The record proposed a resolution for each.

**Resolved 2026-12-29:** the owner accepted all five proposed resolutions (#475, "Owner decisions, round 5"); the rules below are decided as written.

1. **Calls and design record §19.** Q12 keeps calls built in; design record §19 lists "call" among the operators that are standard-library-defined. Proposed: a note in §19 that calls are built-in core syntax from Milestone 4 on, leaving the long-term direction of §19 as is. Alternatively the owner amends §19 itself.
2. **"Replace the default prelude"** (Q7) while third-party prelude bundles wait (Q7, Q14). Proposed: in Milestone 4, replacing means opting out and importing operators explicitly; a directive that names another prelude comes with the bundles.
3. **The bootstrap built-in scope.** No answer says whether `I32`, `Unit`, `TokenSequence`, `Type` and the intrinsics move into `core` in Milestone 4 (#475 item 9). Proposed: yes, through the prelude, with today's shadowing kept (decision 0005 §5 names exactly this replacement). Alternatively the built-in scope stays until a later milestone, and `core` holds only operators, groups and the arithmetic intrinsics.
4. **A module's own operators.** Q7 activates "any other operator" by import; it does not say whether a module may use the operators it declares itself. Proposed: they are active in their own module.
5. **The edit API's new target.** Q14 moves decision 0019 §13's target out of Milestone 4 without naming a new one. Proposed: Milestone 6, with the AST values it needs and the capability values that need Milestone 5's moves.

### Grammar

Illustrative (proposed); the topic records fix the grammar. Changes to the grammar of decisions 0024–0026:

```ebnf
(* Tokens *)
OP              = symbol_char , { symbol_char } ;           (* maximal run; fixed tokens first *)
MARKER          = "#" ;                                     (* reserved hygiene marker *)

(* Structural grammar: stage 1 *)
file            = [ prelude_directive ] , { import_decl } , [ init_block ] , { declaration } ;
prelude_directive = "prelude" , "none" , ";" ;
import_decl     = "import" , IDENT , { "::" , IDENT } , "::" , ( IDENT | OP ) , ";" ;  (* import digits::<>; *)
declaration     = [ "export" ] , ( function_decl | extern_decl | class_decl
                                 | operator_decl | precedence_decl )
                | comptime_block ;
class_decl      = { attribute } , "class" , IDENT , class_body ;
attribute       = "[[" , qualified_name , "]]" ;
operator_decl   = ( "infix" | "prefix" ) , "operator" , OP ,
                  "(" , IDENT , [ "," , ( "left" | "right" ) ] , ")" , "=" , IDENT , ";" ;
precedence_decl = "precedence" , IDENT , [ "above" , IDENT ] , [ "below" , IDENT ] , ";" ;

(* Expression grammar: stage 3, driven by the module's operator set *)
expression      = "comptime" , expression | infix_expr ;
infix_expr      = prefix_expr , { OP , prefix_expr } ;     (* Pratt, by precedence groups *)
prefix_expr     = OP , ( prefix_expr | "comptime" , expression ) | postfix_expr ;
postfix_expr    = primary , { call_suffix | path_suffix } ; (* built in *)
primary         = INT | IDENT | qualified_name | "unit" | token_sequence | class_expr
                | "(" , expression , ")" ;                 (* grouping, built in *)
token_sequence  = "`{" , { token | splice | MARKER , qualified_name } , "}`" ;
```

## Alternatives

The owner chose among options on #475; the alternatives below are the options that were not chosen, followed by those of the proposed details.

- **Slicing** (owner Q1): **sub-slices** (operators and `core` first, hygiene and attributes second) would add a planning round and a validation without a separate risk; the tasks of [§20](#20-task-plan) already run along the dependencies.
- **The convenience** (owner Q2): **arithmetic only** meets §20's `Optional` question without a token transformation; **the pipeline only** needs no new intrinsic but shows no runtime semantics. Both together exercise the transformation and the backend.
- **The meaning of an operator** (owner Q3): **a fixed mapping to a function** (`+` means `add(a, b)`) cannot express laziness or control flow (design record §19); **AST transformations on reflected nodes** need AST values that do not exist yet.
- **Declarations** (owner Q4): **only `core` may declare operators** would not show a library operator; **attributes on functions** as declarations would make the grammar depend on the attribute mechanism.
- **Precedence** (owner Q5): **numeric levels** make every library pick numbers that collide; **a fixed table of levels** in `core` cannot place a new group between two existing ones without a free slot.
- **`core`** (owner Q6): **files next to the binary** (as `lib/backseat/<triple>/` of decision 0030) can drift from the compiler and are missing in tests; **a project module `src/core.bs`** would collide with the first-segment rule.
- **Activation** (owner Q7): **activation by importing the module** would let an import of a library change the parsing of a file without naming the operator (against design record §19.1).
- **Operator sets in tools** (owner Q8): **semantic analysis in the formatter** breaks development §2.2; **only `core`'s operators in the formatter** would leave library operators unformatted.
- **Generated code** (owner Q9): **the generating module's operators** would make the same text parse differently from the same text written by hand at the insertion site, unlike names.
- **Hygiene** (owner Q10): **binding through `$(helper)`** gives splicing two meanings by type (#475, round 3 continued); **hygiene by default** would change the meaning of every injected name that compiles today.
- **Attributes** (owner Q11): **all of #350 now** (conditional compilation, effects) needs the effect taxonomy of Milestone 6; **attributes as plain reflectable data without a phase** would not show a transformation.
- **Built-in syntax** (owner Q12): **the call from a library** would make every program depend on the prelude for calls and leave nothing for the formatter without it; **postfix library operators now** meet the undecided postfix forms of Milestone 5 and the ambiguity `a ! - b`.
- **Tokenization** (owner Q13): **longest match in the parser against the active operators** keeps `x*-1` working, but activating an operator such as `--` would silently change how existing code like `1--1` parses, and tokenization would depend on imports (#475, round 4).
- **Deferred items** (owner Q14): **the edit API in Milestone 4** adds AST values and edit semantics to a milestone that already introduces operators, `core`, hygiene and attributes.
- **Reference program** (owner Q15): **one single file** cannot show an operator import, the insertion-site rule across modules or a non-exported bound helper.
- **Proposed details:**
  - **Expanding at parse time:** the parser would have to run code, against architecture §8.
  - **Operand grouping by real parentheses inserted into the tokens:** visible in dumps and formatting of generated code, and it would change what `$(…)` means for operand sequences; invisible group delimiters keep `$(…)` as concatenation.
  - **Keeping the built-in scope:** smaller, but it leaves two mechanisms (built-ins and the prelude) side by side; see [§23](#23-open-points-for-the-owner), point 3.
  - **One topic record for all of Milestone 4:** too large; **one per owner answer:** too many records for small topics.

## Consequences

- **Documents changed with this record:** the roadmap (§6), decisions 0005, 0008, 0009, 0015, 0016, 0019, 0021, 0024, 0025, 0026 and 0028 (dated notes), the language design record (§2.3, §15, §18, §19, §19.1, §20, §25.1, §25.2, §25.4), the architecture document (§8, §13, §14) and the book's summary. The README is updated when Milestone 4 is validated.
- **Topic records** (written next, [§19](#19-topic-records)): 0032–0036, each starting with owner questions. New diagnostic codes start at `E0076`.
- **The epic, stories and tasks** are created after the topic records that a task needs are accepted ([§20](#20-task-plan)).
- **The doc comments** of `crates/backseat-syntax/src/operator.rs` (the call operator "expected to come from a library") are updated by task 2.
- **Not decided by this milestone:** the deferred items of [§14](#14-deferred-items), postfix operators, the long-term place of calls (design record §19), the standard library.
