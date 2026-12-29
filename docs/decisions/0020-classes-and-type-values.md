# 0020 — Classes and type values (Milestone 3b)

## Status

*Accepted* (approved by the project owner, 2026-12-22, [#319](https://github.com/mgerhold/backseat/issues/319)). This is the first topic record of [decision 0019](0019-milestone-3b-plan.md) ("classes and type values", [Consequences](0019-milestone-3b-plan.md#consequences), record 1). Decision 0019 and the owner's answers on [#315](https://github.com/mgerhold/backseat/issues/315) are binding and are not decided again here. The project owner answered the questions of this record before drafting (#319, comment "Owner preferences (before drafting, 2026-12-22)"; the answers are numbered 1–11 there). In the review of PR [#322](https://github.com/mgerhold/backseat/pull/322) (#319, comment "Owner preferences (review of PR #322, decision 0020)"), the owner accepted that the left side of a path in a compile-time-only function must be known in advance (1), allowed an anonymous `class { … }` directly in a type position, as a site of its own (2), asked for the follow-up changes of the roadmap, the language design record and decision 0005 in the same pull request (3), and accepted all other proposed rules (4). The column "Source" in the overview records where each rule comes from: "0019 §n" is a rule of decision 0019, restated so that this record is complete; "owner #319 (n)" is answer n before drafting, "owner #319 (review n)" answer n of the review; "proposed" marks a rule proposed by this record and accepted by the owner with it. All spellings are provisional unless a rule says otherwise (#315).

This record amends [decision 0019](0019-milestone-3b-plan.md) (the spellings of two intrinsics, paths and anonymous classes in type positions, `Self` in type positions, the representation of types, the symbols of anonymous classes), [decision 0008](0008-formatting-rules.md) (the formatting of classes and paths), [decision 0005](0005-milestone-1-grammar.md) (keywords, the token `::`, the grammar and the synchronization points), the roadmap (§5.2) and the [language design record](../language/language-design-decisions.md) (§2.3, §10, §13); see [§16](#16-amendments). The other two topic records of Milestone 3b build on it: **record 2**, reflection ([#320](https://github.com/mgerhold/backseat/issues/320)), and **record 3**, factories and identity ([#321](https://github.com/mgerhold/backseat/issues/321)).

Amended 2026-12-22 (by [decision 0021](0021-reflection.md), [#320](https://github.com/mgerhold/backseat/issues/320), approved by the project owner 2026-12-22): the types of a declared class's fields, names included, are fixed once, in source order during construction or earlier at a request ([§7](#7-type-positions), [decision 0021 §9](0021-reflection.md#9-construction-order)); injected static functions are numbered in member order ([§4](#4-static-functions), [decision 0021 §11](0021-reflection.md#11-injection-into-a-class)); literals with splices and with class members are formatted ([§12](#12-formatting), [decision 0021 §15](0021-reflection.md#15-formatting-and-highlighting)); splices are highlighted as embedded code ([§14](#14-document-symbols-and-editor), [decision 0021 §15](0021-reflection.md#15-formatting-and-highlighting)). The other rules of this record stay valid.

Amended 2026-12-22 (by [decision 0022](0022-factories-and-identity.md), [#321](https://github.com/mgerhold/backseat/issues/321), approved by the project owner 2026-12-22): a field's type may be any type except one that makes the class contain itself by value, so `next: Self` and `next: Point` in `class Point` are `E0061` ([§3](#3-fields), [§9](#9-class-values); [decision 0022 §5](0022-factories-and-identity.md#5-self-containing-classes)); `#n` counts in the fixed order of [decision 0022 §9](0022-factories-and-identity.md#9-printing-and-numbering), with one counter per source position for copies of injected code ([§11](#11-printing-types)); `E0058` in a header of an anonymous class's static function is reported at creation, and a path on an anonymous `Self` is `E0023` outside the bodies of its runtime static functions ([§15](#15-diagnostics); [decision 0022 §3](0022-factories-and-identity.md#3-creating-an-anonymous-type), [§4](0022-factories-and-identity.md#4-what-the-members-of-an-anonymous-class-see)). The other rules of this record stay valid.

Amended 2026-12-24 (owner review of [PR #353](https://github.com/mgerhold/backseat/pull/353)): one general rule decides when the left side of `::` is evaluated ([§8](#8-paths), "Evaluation of the left side"): in runtime code it is its own site `type@L:C`; in code that is itself evaluated at compile time it is a nested evaluation while that code is built, without a unit of its own. `E0007` uses the wording ``expected a type, found function `answer` `` everywhere, also for names in parameter, return and field types ([§15](#15-diagnostics)). The note of `E0059` for a field is `` `x` is a field of `Point`, not a static function `` ([§8](#8-paths), [§15](#15-diagnostics)). The other rules of this record stay valid.

Amended 2026-12-25 (by [decision 0025](0025-modules-imports-and-the-scheduler.md), [#371](https://github.com/mgerhold/backseat/issues/371), *accepted* 2026-12-27): in a project, the symbols of static functions and the printed names of created types are qualified by the module path (`@"shapes::Point::seen"`, `b::class@2:5#1`) ([§4](#4-static-functions), [§11](#11-printing-types)); the rule that a path must be called applies only to paths whose left side is a type, since module-qualified names may stand wherever a plain name may ([§8](#8-paths); [decision 0025 §7](0025-modules-imports-and-the-scheduler.md#7-paths-and-name-lookup), [§9](0025-modules-imports-and-the-scheduler.md#9-symbols-and-code-generation), [§10](0025-modules-imports-and-the-scheduler.md#10-names-of-units-and-created-types)).

Amended 2026-12-26 (owner decision, [#379](https://github.com/mgerhold/backseat/issues/379), reverses [#156](https://github.com/mgerhold/backseat/issues/156)): the enclosing type is spelled `Self` and the instance receiver `self`, instead of `This` and `this` ([language design record §2.2](../language/language-design-decisions.md#22-receiver-syntax)). `Self` keeps exactly the rules that `This` had ([§5](#5-self), [§10](#10-naming-convention), [§15](#15-diagnostics)): a name, not a keyword, reserved for the enclosing class, with the same diagnostics and codes. `This` is an ordinary name again, and `self` stays one until receivers come with instances (Milestone 5). The TextMate grammar highlights `Self` with the scope `variable.language.self.backseat` ([§14](#14-document-symbols-and-editor)). The rules and examples of this record use the new spelling. The other rules of this record stay valid.

Amended 2026-12-27 (by [decision 0029](0029-parameter-dependent-paths.md), [#359](https://github.com/mgerhold/backseat/issues/359), *accepted* 2026-12-27): rule 39 is replaced: in the body of a compile-time-only function, a parameter, a compile-time binding, a call or a chain on the left of `::` makes a dependent path, which is looked up when the function runs, and whose uses are checked per call with the static codes; the anonymous `Self` in field types and headers stays `E0023`, and a left side whose static type is not `Type` is `E0007` ([§7](#7-type-positions), [§8](#8-paths); [decision 0029 §2](0029-parameter-dependent-paths.md#2-left-sides)–[decision 0029 §6](0029-parameter-dependent-paths.md#6-what-a-lookup-sees)). A binding initialized by a dependent path call takes the case of the path's last segment ([§10](#10-naming-convention); [decision 0029 §12](0029-parameter-dependent-paths.md#12-the-naming-convention)). The diagnostics change as listed in [decision 0029 §17](0029-parameter-dependent-paths.md#17-diagnostics) ([§15](#15-diagnostics)).

Amended 2026-12-29 (by [decision 0033](0033-core-library-and-prelude.md), [#478](https://github.com/mgerhold/backseat/issues/478), *accepted* 2026-12-29): `class Name;` is a general shorthand for the empty class `class Name {}` ([§2](#2-parsing-and-recovery); [decision 0033 §3](0033-core-library-and-prelude.md#3-intrinsic-declarations)).

Amended 2026-12-29 (by [decision 0036](0036-attributes.md), [#483](https://github.com/mgerhold/backseat/issues/483), *accepted* 2026-12-29): attribute lists may stand before fields and static functions, where they are `E0023` (not supported yet) in Milestone 4; `[[` is a synchronization point of member recovery, and the class-body help names attributes ([§2](#2-parsing-and-recovery); [decision 0036 §4](0036-attributes.md#4-where-attribute-lists-may-stand), [§6](0036-attributes.md#6-parsing-and-recovery)).

## Context

Milestone 3b ([roadmap §5.2](../architecture/roadmap.md#52-milestone-3b--types-as-values-reflection-classes-and-factories)) adds classes, a type of types, reflection and type factories. Decision 0019 fixed the plan and split the details into three topic records. This record decides the part that the other two depend on:

- the syntax of classes and their members, and how they are parsed, recovered and formatted;
- the built-in type `Type` and type values;
- type positions as evaluation sites, now including paths ([§7](#7-type-positions));
- `Self`, the token `::` and paths;
- class values (`E0058`), static functions and their symbols;
- the naming convention (`E0055`) and the path error `E0059`;
- how types are printed, the dumps and the document symbols.

**Not decided here** (cross-references only):

- **Record 2** ([#320](https://github.com/mgerhold/backseat/issues/320)): the reflection intrinsics (`E0056`), splicing `$(…)` (`E0057`) and the formatting of token-sequence literals with splices, class-level blocks in the construction order (including when the type positions of a class's fields are evaluated relative to its blocks), injection into classes and injected classes, the state of a partially built class.
- **Record 3** ([#321](https://github.com/mgerhold/backseat/issues/321)): the semantics of anonymous class expressions `class { … }`, compile-time-only functions (the `E0054` and `E0038` amendments, evaluation per call), the creation log of fresh types, `Memoize` (`E0060`, the `E0040` amendment), and which static functions of anonymous classes become part of the program.

Guiding principle, as in decisions 0005, 0009, 0013, 0017 and 0019: **accept the smallest set of programs that runs the reference program and the milestone's companion fixtures, and reject everything else.** A form rejected now can be given a meaning later without breaking any program that compiles today.

## Decision

### Overview

| # | Question | Rule | Source |
| --- | --- | --- | --- |
| 1 | Class declarations | `class Name { members }` among the declarations; `class` is a keyword; a named class only at the top level | 0019 §2; owner #319 (10: function bodies) |
| 2 | Parsing and recovery | a class body runs to its matching `}`; recovery in it stops at `;`, member keywords and `}`; an unclosed class ends before the next `class` at its member level or at the end of the file; `public`, `private` and `protected` become reserved keywords, and a member that uses one is `E0023` | owner #319 (1), proposed (details) |
| 3 | Fields | `name: Type;`; any type; no initializer (a plain syntax error); the `;` is required | 0019 §2; owner #319 (4) |
| 4 | Static functions | written like module-level functions; no member scope, members reached through `Self::` or `Point::`; a static `main` is not the entry point; symbols `Point::seen` | 0019 §2, §11; owner #319 (10: `main`), proposed (symbols of anonymous classes, numbering) |
| 5 | `Self` | the enclosing class, as a name; declaring anything named `Self` is an error | 0019 §2; owner #319 (10), proposed (code, type positions) |
| 6 | `Type` and type values | the built-in type `Type`; a name that denotes a type is a value of type `Type`; compile-time-only; an opaque handle in the interpreter | 0019 §3, proposed (representation, native code) |
| 7 | Type positions | names, calls, paths and anonymous class expressions (both now allowed); each type position that contains a call or an anonymous class expression is one evaluation site `type@L:C` | 0019 §4; owner #319 (8, 9; review 2), proposed (sites, order) |
| 8 | Paths | the token `::`; `type :: name`, called; chains after a call; `I32::x()` is `E0059`; in a compile-time-only function, a left side that is not known in advance is `E0023` | 0019 §11; owner #319 (5, 8; review 1), proposed (details) |
| 9 | Class values | a class type as a parameter or return type is `E0058`, reported once the type position's value is known | 0019 §3, proposed (stage) |
| 10 | Naming convention | `E0055` as in decision 0019 §12; the intrinsics `FieldType` and `Memoize` | 0019 §12; owner #319 (11) |
| 11 | Printing types | `Point`, `I32`, `class@L:C`, with `#n` when one class expression created several types | owner #319 (6), proposed (numbering) |
| 12 | Formatting | one blank line around functions and blocks, zero or one kept between fields; `class P { }`; `Point::seen()`; only an erroneous member stays verbatim | owner #319 (2, 3), proposed (details) |
| 13 | Dumps | `class` nodes in the AST dump; static functions with their path and `const Point: Type` in the BIR dump; units `type@L:C` | owner #319 (9), proposed (details) |
| 14 | Document symbols | nested: Class with Field and Function children; blocks, anonymous classes and injected members are not symbols | owner #319 (7) |
| 15 | Diagnostics | `E0055`, `E0058`, `E0059` fixed here; extended meanings of existing codes | 0019 §15, proposed (messages, labels) |
| 16 | Amendments | decisions 0005, 0008 and 0019, the roadmap §5.2 and the language design record §2.3, §10 and §13 | owner #319 (11; review 3), proposed |

### 1. Class declarations

- **Form** (0019 §2): `class Name { members }` is a declaration of a file, among functions, extern declarations and compile-time blocks, in any order. The members are **fields**, **static functions** and **class-level compile-time blocks**. There are no instances, no class values, no field access, no initialization and no methods with receivers (0019 §2).
- **Keyword** (0019 §2): `class` becomes a keyword (token name chosen by the syntax task). As in decision 0005 §4, a token is the keyword only if its whole text is `class`. No Backseat program of the repository uses `class` as a name (0019).
- **Only at the top level** (owner #319 (10)): a named class is declared only among the declarations of a file. A named class in a function body, a compile-time block or an unsafe block is a syntax error, ``classes are only declared at the top level`` (`E0021`, proposed code, [§15](#15-diagnostics)). Only the anonymous `class { … }` is an expression (record 3).
- **Nested classes** (0019 §2): a class declaration among the members of a class is "not supported yet" (`E0023`).
- **Namespace** (0019 §2): classes share the namespace of the file with functions and extern declarations; a class and a function with the same name are `E0004`. The members of one class share one member namespace: two fields, two static functions, or a field and a static function with the same name are `E0004`.
- **AST** (proposed): a class is a declaration node with its own node kind and typed ID, its provenance, its name and its **members in member order** (owner #319 (9)): fields, static functions and compile-time blocks as they stand in the class. The file root lists the classes with the other declarations in source order. A static function is a function node like a module-level one, with the class as its parent. Node and ID names are chosen by the AST task.

### 2. Parsing and recovery

- **The body** (owner #319 (1)): the body of a class runs from its `{` to the `}` that matches it, with the delimiter matching of decision 0005 §10 as amended by decision 0016 §1 (`{ … }` and `` `{ … }` `` matched by kind). Unlike a function body, the class body is parsed by the **structural stage**: its members are declarations (0019, Grammar). The bodies of static functions and blocks inside it are token groups, as at the top level.
- **Member keywords** (proposed list): `function`, `comptime`, `class`, `unsafe`, `extern`, `public`, `private` and `protected`. A field starts with a name and is not a synchronization point.
- **Recovery inside a class** (owner #319 (1)): after a syntax error in a member, the parser skips to the next `;`, member keyword or the `}` that closes the class, whichever comes first. A `;` is consumed as the end of the erroneous member; a member keyword starts the next member; the `}` closes the class. Braces and token-sequence literals inside the skipped tokens are skipped as one unit (proposed, as for stray top-level tokens).
- **Function headers in a class** (proposed): the header recovery of decision 0005 §10 applies unchanged; the member keywords and the `}` that closes the class end a function early, as `function`, `comptime` and `}` do at the top level. As at the top level, only the first problem of a header is reported.
- **Other tokens at the member level** (proposed): a token that cannot start a member (`42`, `(`, `~>`, a second `;`) is `E0021`, ``expected a member, found `42` ``, with the help ``a member is a field `name: Type;`, a `function` or a `comptime { … }` block``; the tokens up to the next `;` (included), member keyword or `}` form one error node, reported once.
- **Unclosed class** (owner #319 (1)): if the file ends before the `}` that matches the class's `{`, the `{` is reported as unclosed (`E0022`, as for a body), and the class ends **before the next `class` keyword at its member level** (not inside the braces of a member), or at the end of the file if there is none. That `class` keyword starts the next top-level declaration. Example: in `class A { x: I32;` followed by `class B { }` and the end of the file, `A` is unclosed and ends before `class B`, which is a declaration of its own.
- **The top level** (proposed): `class` becomes a synchronization point of the structural parser, like `function`, `comptime`, `unsafe` and `extern`; in a function header and a parameter list, a `class` keyword ends the function early. Stray top-level tokens are reported as ``expected a declaration, found `42` `` with the help ``a declaration starts with `function`, `unsafe extern function`, `class` or `comptime` ``. A `class` that is not followed by a name is ``expected a class name, found `{` `` (`E0021`); the parser then continues as if the name were present, so the body is parsed.
- **Access modifiers** (owner #319 (1)): `public`, `private` and `protected` become **reserved keywords now** (token names chosen by the syntax task). A member that starts with one is "not supported yet": `E0023`, ``access modifiers are not supported yet``, labeled on the keyword (proposed message and help: ``members are private by default once classes have instances; remove `public` ``). Recovery (proposed): the keyword is skipped and the member that follows is parsed as if it were absent; the member is erroneous for the formatter ([§12](#12-formatting)). Several modifiers in a row are reported once, on the first.
  - **Elsewhere** (proposed): at the top level, an access keyword is a stray token (`E0021`, ``expected a declaration, found `public` ``, with the help ``access modifiers apply to class members``). In every other position (a name, an expression, a parameter) it is an unexpected keyword (`E0021`), like `function` in those positions.
  - **Consequence** (research for this record): no Backseat program of the repository (the examples, the fixtures under `tests/`, and the Backseat sources embedded in Rust tests and in the VS Code extension's tests) uses `public`, `private` or `protected` as a name; the words occur only in Rust comments. Reserving them breaks no program. The comment of the fixture `tests/codegen/keyword-like-names`, which lists the keywords, is updated by the syntax task.
- **Other members that are not supported** (0019 §2): an extern declaration (`unsafe extern function …;`) in a class is `E0023`, ``extern declarations in classes are not supported yet`` (proposed message; help ``declare it among the declarations of the file``), labeled on `unsafe`; recovery skips the declaration as the top level would parse it. A nested class is `E0023`, ``nested classes are not supported yet``, labeled on `class`; its body is skipped as one unit. A `comptime` that is not followed by `{` is `E0021`, as at the top level (decision 0013 §1).
- **Depth** (proposed): classes are not nested, so the structural stage needs no depth limit for classes. The expression stage counts an anonymous class expression as one level of the nesting limit of decision 0005 §10.

### 3. Fields

- **Form** (0019 §2; owner #319 (4)): `name: Type;`. `:` is the `Punct` token `:` as in a parameter (decision 0017 §2); the type is a [type position](#7-type-positions). The `;` is **required** after every field, also after the last one.
- **Any type** (owner #319 (4)): every type may be the type of a field, including `Self`, the class's own name, another class, an anonymous class (written directly, `inner: class { x: I32; };`, or through a factory call; record 3) and `Type`. Fields have no values in 3b, so `E0058` ([§9](#9-class-values)) does not apply to them.
- **No initializer** (owner #319 (4)): `x: I32 = 0;` is a **plain syntax error**, not "not supported yet": by the current plan, fields never get initializers, because objects are built with `Self { field: value }`. The error is `E0021`, ``expected `;`, found `=` ``, labeled on `=` (proposed help: ``fields have no initializers; values are given when an object is built``). Recovery skips to the `;` (owner #319 (1)).
- **Missing `;`** (proposed): ``expected `;`, found `y` `` (`E0021`), labeled on the token found; if it is a name followed by `:`, the parser treats the `;` as missing and continues with the next field, so `x: I32 y: I32;` reports only the missing `;`.
- **Duplicates** (0019 §2): two fields with the same name are `E0004`, ``field `x` is declared more than once`` (proposed message), with the secondary label on the first.
- **Fields are not values** (0019 §2): a field is not found by a plain name anywhere (no member scope), and `Point::x()` is `E0059` with a note ([§8](#8-paths)).

### 4. Static functions

- **Form** (0019 §2): a function in a class is written like a module-level function, `function seen() ~> I32 { … }`, with parameters, a return type and a body. It has no receiver, so it is static (design record §2.2). Unsafe and extern functions are not members ([§2](#2-parsing-and-recovery)).
- **Lookup** (0019 §2, owner review 4 on #315): a plain name inside a class (in a static function's header or body, a block or a field type) does **not** find the class's members. It is looked up as in a module-level function: bindings in scope, parameters, the declarations of the file, the built-in scope. Members are reached through a path: inside the class preferably `Self::helper()`, but `Point::helper()` is valid as well. A future linter flags `Point::…` inside `class Point` (0019 §17).
- **Checking** (proposed): a static function is checked exactly like a module-level function, in the same namespace, with `Self` in scope ([§5](#5-self)). It can be called at runtime and at compile time (`comptime Point::seen()`), with the same results.
- **Compile-time-only** (0019 §11): a static function whose signature involves `Type` or `TokenSequence` is compile-time-only; a call of it reachable at runtime is `E0048`, and code generation gives it the trapping body of decision 0016 §2.
- **A static `main`** (owner #319 (10)): a static function named `main` (`P::main`) is allowed. It is **not the entry point**: the entry point is only the module-level `function main` (decision 0006). A file whose only `main` is static has no entry point (`E0001`), with the note `` `P::main` is a static function of `P`, not the entry point `` (proposed).
- **Program table** (proposed): every static function of a declared class has a `FuncId` in the program table, like a module-level function; `fnN` in the BIR dump keeps numbering all functions of the program table, static functions included, in the order in which the analysis attaches them (written functions in source order, a class's static functions at the class's position in member order; injected functions as decided by decision 0016 and record 2).
  *Milestone 3b* ([decision 0021 §11](0021-reflection.md#11-injection-into-a-class)): injected static functions are numbered in member order, at their class's position; the static functions of an injected class at the class's position in the root.
- **Symbols** (0019 §11): a static function is lowered as an ordinary function with **internal linkage** (decision 0006 §3) and a generated symbol name: the class's name, `::` and the function's name, for example `Point::seen`. No Backseat function can have that name, so it cannot collide with a module-level function, an extern symbol or the C `main` wrapper (also for `P::main`).
  - **Anonymous classes** (proposed; amends the example `class.0::get` of 0019 §11): the class part is the printed name of the anonymous type ([§11](#11-printing-types)), always with its number, for example `class@3:5#1::get`. The exact spelling is the implementing task's choice, reviewed in the LLVM dump snapshot. Which static functions of anonymous classes are part of the program is decided by record 3.
- **No class values in LLVM** (0019 §11): types have no runtime representation; nothing of a class reaches LLVM except its static functions.

### 5. `Self`

- **Meaning** (0019 §2): inside a class, the name `Self` denotes the enclosing class: in type positions, as the left side of `::` and, as an expression, as a value of type `Type`. Inside means anywhere between the class's `{` and `}`: its field types, the headers and bodies of its static functions and its blocks. In an anonymous class it denotes the anonymous class (record 3). In tokens injected into a class, `Self` is resolved at the injection site (decision 0016 §9), so it denotes that class.
- **A name, not a keyword** (0019, Grammar): `Self` is an identifier. It is looked up before the bindings and parameters of the code that uses it (proposed), so nothing can shadow it, since nothing may be declared with that name (below).
- **Outside a class** (0019 §2): an unresolved name, with the note `` `Self` is only available inside a class ``. In an expression it is `E0005`, as 0019 states; in a type position it is `E0006` (proposed refinement), like every unresolved name in a type position.
- **Declaring `Self`** (owner #319 (10)): declaring anything named `Self` is an error: a class, a function, a static function, an extern function, a field, a parameter or a `comptime let` binding. Proposed code: `E0055` ([§10](#10-naming-convention)), since the fix is the same (rename), with the message `` the name `Self` is reserved for the enclosing class ``, labeled on the name. The declaration is otherwise checked normally; its uses resolve to the declaration where `Self` would not resolve (outside a class), so that no cascade of `E0005` follows.
- **Design record §2.2** (research for this record): the illustrative `function create() ~> Self { /* static method */ }` of the design record is `E0058` in 3b, because its return type is a class ([§9](#9-class-values)). It stays valid as an illustration of the language design for Milestone 5.

### 6. The type `Type` and type values

- **`Type`** (0019 §3): the type of types is the built-in type `Type`, a name of the built-in scope next to `I32`, `Unit` and `TokenSequence`, looked up like them (decision 0005 §5): a declared class named `Type` takes precedence. `Type` is itself a type, so `Type` as an expression is a value of type `Type`.
- **Type values** (0019 §3): a name that denotes a type (a built-in type, a declared class, `Self`, a compile-time binding or parameter whose value is a type) is, used as an expression, a value of type `Type`. `E0008` ("a name in an expression denotes a type, not a value") is no longer reported for type names; it stays for intrinsics that are not called.
- **Calling a type** (proposed): `Point()` calls a value of type `Type`, which is not a function: `E0011`, with the note ``classes have no constructors yet`` for a class.
- **Compile-time-only** (0019 §3):
  - a function whose signature involves `Type` (a parameter or the return type) is compile-time-only, like one whose signature involves `TokenSequence`;
  - a **type value expression** (a name that denotes a type, used as an expression) in a runtime context of a function reachable at runtime is a compile-time-only operation, reported by `E0048` (proposed message ``a type can only be used as a value at compile time``, label "used as a value at runtime here"). Type positions and the left side of `::` are compile-time contexts, not runtime uses, so `Point::seen()` in `main` is valid;
  - a `Type` value cannot be transferred: `comptime I32` in a runtime context is `E0039`, ``cannot transfer a value of type `Type` to runtime``;
  - a `comptime let` may bind a type in any function (`comptime let A = Point;`); its use in a runtime context is `E0038`, except in compile-time-only functions (record 3).
- **Interpreter** (proposed; 0019 §3 left the representation to this record): a type is an opaque, `Copy` handle to a host-owned type, like `TokenSequenceHandle` (decision 0016 §2):

  ```rust
  // backseat-ir, re-exported by backseat-interpreter (illustrative names)
  /// An opaque reference to a type that the host owns.
  #[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
  pub struct TypeHandle(u32);

  pub enum Type     { /* … */ Type }            // the type of types; variant name chosen by the task
  pub enum Constant { /* … */ Type(TypeHandle) }

  // backseat-interpreter
  pub enum Value { /* … */ Type(TypeHandle) }
  ```

  - **Identity:** two handles denote the same type exactly when they are equal. Sema keeps a table from handle to type: the built-in types, each declared class (keyed by its AST ID, which gives its identity, 0019 §10), and the types created by anonymous class expressions (record 3). A type name in BIR becomes the constant `Constant::Type(handle)`.
  - **Lifetime:** as for token-sequence handles, the table only grows within an input revision and is not discarded by internal revisions, so a frame that holds a handle from before an injection can still use it. A new input revision starts a new table.
  - The interpreter copies handles, never looks into them, and passes them to host methods (the reflection intrinsics of record 2). The conversion between `Value` and `Constant` stays total.
- **Native code** (proposed; extends decision 0016 §2): `Type` has no runtime representation. Code generation lowers every function whose BIR contains a local, a constant or a return type of type `Type` with the trapping body of decision 0016 §2, and a `Type` return type as `void`. `E0048` guarantees that the native program never executes them.

### 7. Type positions

- **What may stand there** (0019 §4; owner #319 (8)): a type position is
  - a **name**: a built-in type, a class, `Self`, or a compile-time name that holds a type (a `comptime let` binding, a parameter `T: Type` of a compile-time-only function, record 3);
  - a **compile-time call** that returns a type, `Box(I32)`, including calls of calls, `Memoize(Box)(I32)` (record 3);
  - a **path call** (owner #319 (8), new): `P::Make()`, a static function of a class that returns a type, and **chains** whose left side is a call that returns a type, `Outer(I32)::Make()`;
  - an **anonymous class expression** (owner #319 (review 2), new): `inner: class { x: I32; };`. Its semantics (members, `Self`, the type positions inside it, the creation of the type) follow record 3. It may also appear as an argument of a call in a type position. As the left side of `::` it is not allowed ([§8](#8-paths)), and as a parameter or return type it is a class value (`E0058`, [§9](#9-class-values)).
- **Where** (0019 §4): the type of a field, the type of a parameter, the return type, and the left side of `::` ([§8](#8-paths)). There are no type annotations on bindings yet. Parameter names stay invisible in the types of their own header (decision 0017 §2).
- **Arguments** (proposed): the arguments of a call in a type position are ordinary expressions in a compile-time context: `x: Box(I32);` passes the type value `I32`. A `comptime` keyword inside a type position is nested (`E0037`), with the secondary label "compile-time context starts here" on the type position.
- **Result** (0019 §4): the value of a type position must have type `Type`. A name that does not denote a type is `E0007`; a call or path whose value is not a `Type` is `E0007` as well (an anonymous class expression always gives a `Type`), ``expected a type, found a value of type `I32` ``.

#### Evaluation sites

- **Names** (proposed): a type position that contains neither a call nor an anonymous class expression is not evaluated. Name resolution resolves it when the declaration or body that contains it is checked; a compile-time binding's value is known then (its site was evaluated before, decision 0009 §9).
- **Each type position that contains a call or an anonymous class expression is one evaluation site** (owner #319 (8, 9; review 2); 0019 §4), named `type@L:C`, the one-based line and column of its first token as diagnostics show them. It is evaluated by a synthesized zero-parameter unit, like a `comptime` site (decision 0010 §5), whose return type is `Type`. The whole position is one site: in `x: Box(Box(I32));` both calls run in the one evaluation of `type@L:C`, and in `x: P::Make();` the path and its call are one site. Each call is its own factory invocation (0019 §4). An anonymous class expression directly in a type position is evaluated like a call there (owner #319 (review 2)): each occurrence is its own site, and each evaluation creates its own type, so `a: class { };` and `b: class { };` are two types (identity per site and occurrence, record 3).
- **Which positions are sites** (proposed, precise list):
  1. the type of each field of a **declared** class (written, or injected into it, record 2) that contains a call or an anonymous class expression;
  2. each parameter type and the return type that contain a call or an anonymous class expression, in the header of a function, a static function of a declared class or an extern declaration;
  3. each left side of `::` that contains a call ([§8](#8-paths)), in the body of a function or static function that is not compile-time-only, including inside its `comptime` operands and `comptime let` initializers, in the body of a compile-time block, and inside the arguments of another type position.
- **Not sites** (0019 §4; record 3): type positions inside an anonymous class expression (also one that is itself a type position) are evaluated as part of the evaluation that evaluates the class expression. In the body of a compile-time-only function, a left side of `::` that would need an evaluation is `E0023` ([§8](#8-paths)).
  *Amended 2026-12-27 (by [decision 0029 §2](0029-parameter-dependent-paths.md#2-left-sides), [decision 0029 §8](0029-parameter-dependent-paths.md#8-bir-and-the-interpreter), #359, accepted 2026-12-27):* such a left side is no longer `E0023`: it makes a dependent path, looked up per call by the terminator `PathCall` in the function's BIR. It is still not a site.
- **When** (proposed): a site is evaluated before the code that contains it is type-checked, at most once per internal revision, like a `comptime` site (decision 0010 §5); a site inside another evaluation (rule 3: inside a `comptime` operand or another type position) is evaluated as a nested evaluation when the enclosing unit is built, under the nesting limit of decision 0011. Header sites are evaluated when the signature is first needed (to check the function or a call of it).
- **Field sites and blocks** (proposed; the order is left to record 2): the sites of a declared class's fields are evaluated at the latest by the analysis of the constructed program, so that `E0007` and other errors in them are reported for every field, whether or not anything reflects on it. Whether and when the run of a class-level or module-level block evaluates them, and in which order relative to the blocks of the class, is decided by **record 2** ([#320](https://github.com/mgerhold/backseat/issues/320)).
  *Decided by [decision 0021 §9](0021-reflection.md#9-construction-order):* construction fixes each field's type when it reaches the field, before any later block, or earlier when it is requested; names are resolved then as well, and the result is recorded once.
- **Failure** (proposed): an evaluation that fails (a program error, a limit, a refusal) reports its diagnostic at the site, with the site label "evaluated at compile time here" on the type position, as for a `comptime` site; the declaration that contains it has errors, and the type position has the error type, so that no cascade follows (decision 0017 §11, cascades).
- **Identity** (0019 §10): a type created during a site's evaluation is logged per site and occurrence (record 3); a declared class has the identity of its AST ID.

### 8. Paths

- **Token** (0019 §11): `::` is a new two-character token (longest match), like `~>`. A single `:` stays a `Punct`. `x::I32` where a parameter's `:` is expected is now `E0021`, ``expected `:`, found `::` `` (proposed). No Backseat program of the repository contains `::`.
- **Form** (0019 §11): a path is `left :: name`. Its **left side is a type position** ([§7](#7-type-positions)): a name, a call, or a path call (a chain). The name after `::` names a static function of the type.
- **Must be called** (0019 §11): in 3b a path is always the callee of a call. A path that is not called (`Point::seen` as a value, `x: P::Make;`) is `E0023`, ``paths that are not called are not supported yet`` (proposed message), labeled on the path.
- **Chains** (owner #319 (8)): `Box(I32)::get()` and `Outer(I32)::Make()::get()` are valid when each left side is a call that returns a type. A path whose left side is a literal, `unit`, a token sequence, an anonymous class expression, a `comptime` expression or an unsafe block is `E0021`, ``unexpected `::` `` (proposed), with the help ``the left side of `::` is a type name or a call that returns a type``.
- **Resolution** (0019 §11; proposed stage): the left side is resolved (a name) or evaluated (a site, [§7](#7-type-positions)); then the name after `::` is looked up among the static functions of the class as it stands then (record 2 decides what a class that is still being built contains). The call is then checked like a call of a function (`E0010`, `E0012`).
- **Evaluation of the left side** (owner review of PR #353, 2026-12-24): the left side of `::` is evaluated when the code that contains it is built (paths are resolved statically, because the call's signature is needed for type checking). In runtime code it is its own site `type@L:C`. In code that is itself evaluated at compile time (a `comptime` operand, a `comptime let` initializer, a compile-time block, another site) it is a nested evaluation while that code is built, without a unit of its own; its failures carry the enclosing evaluation's label.
- **Errors** (0019 §11; owner #319 (8)):
  - an unresolved name on the left is `E0006`; a left side that is not a type is `E0007` (for example a function: ``expected a type, found function `answer` ``);
  - a type that is not a class has no static functions: `I32::x()` is `E0059`, ``type `I32` has no static functions`` (owner #319 (8)); the same holds for `Unit`, `TokenSequence` and `Type`;
  - a name that is not a static function of the class (missing, or a field) is `E0059`, ``no static function `seen` in class `Point` ``, with the note `` `x` is a field of `Point`, not a static function `` if a field has that name (owner review of PR #353, 2026-12-24).
- **Stage of `E0059`** (proposed): it is reported **once the left side's value is known**: by name resolution for a name, and after the evaluation of the site for a call. It is not a plain name-resolution error.
- **Paths that depend on a parameter** (owner #319 (5)): in a compile-time-only function, `T::get()` with a parameter `T: Type` is `E0023`, ``paths that depend on a parameter are not supported yet``. Generalization (proposed; accepted by the owner, #319 (review 1)): in the body of a compile-time-only function, the left side of a path must be **statically known**: a name that denotes a built-in type, a declared class or the `Self` of a declared class. A parameter, a `comptime let` binding (evaluated per call, 0019 §8) or a call (which would be evaluated per call) on the left is `E0023`, with the message above and the note ``this type is only known when the function is called``. The body is type-checked once, before any call, so these paths cannot be checked.
  *Amended 2026-12-27 (by [decision 0029 §2](0029-parameter-dependent-paths.md#2-left-sides), [decision 0029 §3](0029-parameter-dependent-paths.md#3-positions-and-two-phase-checking), [decision 0029 §6](0029-parameter-dependent-paths.md#6-what-a-lookup-sees), #359, accepted 2026-12-27):* rule 39 is replaced. A parameter, a compile-time binding, a call or a chain on the left whose static type is `Type` makes a **dependent path**: the body is still checked once, but the lookup and every check of the call's value run each time the function runs, with the static codes and call-stack labels. The anonymous `Self` in the field types and headers of its class stays `E0023` with the wording of decision 0022 §4. A left side whose static type is not `Type` is `E0007` instead of `E0023`. "Stage of `E0059`": for a dependent path it is reported when the lookup runs, per call, worded "so far" for an incomplete class and with a note for a type that is still being created.
- **Runtime parameters** (proposed): in a function that is not compile-time-only, a parameter on the left side of `::` (`x::f()`) is used in a compile-time context: `E0054` (decision 0017 §2), before any type check.
- **Inside a class** (0019 §2): `Self::helper()` and `Point::helper()` both resolve to the static function; there is no member scope.

### 9. Class values

- **Rule** (0019 §3): there are no class values. A class type (a declared class, `Self`, an anonymous class) as the **type of a parameter** or as the **return type** of a function, a static function or an extern declaration is **`E0058`**, ``class values are not supported yet``, in runtime and compile-time-only functions alike. For an extern declaration, `E0058` is reported instead of `E0053` (proposed).
- **Fields** (0019 §3; owner #319 (4)): a class type as a field's type is allowed.
- **Stage** (proposed; research gap): `E0058` is reported **after the type position is evaluated**, not by plain name resolution: by name resolution when the type position is a name (`p: Point`, `~> Self`), and after the evaluation of the site when it contains a call (`p: Box(I32)`, `~> P::Make()`). The function's signature then has the error type at that position, and its calls cause no further diagnostic (decision 0017 §11, cascades).
- **Labels** (proposed): the primary label is on the type position, "a class type"; the note `` `Point` is a class, and classes have no values yet ``; the help ``pass the class itself as a compile-time parameter `T: Type` ``.
- **Built-in types** are not classes: `I32`, `Unit`, `TokenSequence` and `Type` keep their rules (`Type` makes a function compile-time-only).
- **Design record §2.2:** `function create() ~> Self` is `E0058` in 3b ([§5](#5-self)).

### 10. Naming convention

- **Rule** (0019 §12, binding): enforced as an error for both halves, code **`E0055`**, reported by name resolution at the name in its declaration (for bindings, after the initializer's type is known). Uppercase: classes, type-producing functions and static functions (return type `Type`), parameters of type `Type`, bindings whose value is a type or a type-producing function. Lowercase: other functions and static functions, other parameters and bindings, and **fields, whatever their type**. Case is decided by the first character that is not `_`; caseless names satisfy both rules; extern function names and names whose type has an error are not checked (0019 §12).
  *Amended 2026-12-27 (by [decision 0029 §12](0029-parameter-dependent-paths.md#12-the-naming-convention), #359, accepted 2026-12-27):* a binding initialized by a dependent path call must have the case of the path's last segment (`comptime let X = T::Get();`, `comptime let n = T::get();`); a caseless callee name satisfies both rules; a binding initialized from such a binding inherits its case. This is checked once, statically, never per call.
- **Classes** (0019 §12): `class point { }` is `E0055`, ``class `point` must start with an uppercase letter``, help ``rename it to `Point` ``. A field `X: I32;` is ``field `X` must start with a lowercase letter``.
- **`Self`** (owner #319 (10); proposed code): declaring a name `Self` is `E0055` with its own message ([§5](#5-self)).
- **Built-in names** (owner #319 (11)): the built-ins follow the rule. The two intrinsics that produce types are spelled **`FieldType(Point, 0)`** and **`Memoize(Box)`**, not `field_type` and `memoize`; `field_count`, `field_name` and `same_type` stay lowercase. This amends the spellings of decision 0019 (§5, §9, §14, §15; [§16](#16-amendments)); records 2 and 3 use the new spellings.
- **Existing programs** (0019 §12): the sema tests that shadow built-in type names with ordinary declarations (`function I32`, `function Unit`, `function TokenSequence`, `comptime let I32`) become `E0055` errors and are changed by the implementing task; one syntax test (`comptime let I32 = 1;` in `expression_diagnostics.rs`) checks only syntax and is unaffected.

### 11. Printing types

- **Named types** (proposed): a built-in type or a declared class is printed by its name: `I32`, `Type`, `Point`. Two declared classes cannot have the same name (`E0004`).
- **Anonymous types** (owner #319 (6)): a type created by an anonymous class expression is printed `class@L:C`, the one-based line and column of the expression's `class` keyword as diagnostics show them. For injected code, that is the position of the token inside the literal (decision 0016 §4).
- **`#n`** (owner #319 (6); numbering proposed): when one class expression has created more than one type, each of its types is printed with `#n` appended, `class@3:5#1`, `class@3:5#2`, where `n` counts the types of that expression from 1 in the order of the creation log (record 3). A dump is printed after the analysis, so all names in it agree; a diagnostic uses the numbering at the time it is created (proposed). LLVM symbols always carry the number ([§4](#4-static-functions)).
- **Where:** in every diagnostic message and label that names a type (`` no static function `get` in class `class@3:5#2` ``), in the BIR dump and in internal errors.

### 12. Formatting

These rules amend [decision 0008](0008-formatting-rules.md) ([§16](#16-amendments)). They follow the style of decision 0008: whitespace is regenerated, tokens are never changed, and the guarantees of decision 0008 §9 extend to classes.

- **Class layout** (owner #319 (3); proposed spacing): `class Point {` at column 1, with one space after `class` and before `{`; each member on its own line one level deeper; `}` alone at column 1. A truly empty class (no member, no comment) is `class P { }`. A class with members or comments is always multi-line; a comment-only class has one comment per line, as a comment-only body (decision 0008 §4). A comment after `{` moves into the class, as after the `{` of a body. Comments between `class`, the name and `{` are in continuation positions, as in a function header. The class header is never split.
- **Blank lines between members** (owner #319 (3)):
  - **exactly one** blank line between a static function or a block and the member before or after it, whatever kind it is;
  - between **two consecutive fields**, the author's choice of **zero or one** blank line is kept; two or more become one;
  - none after the line with `{` and none before the `}`;
  - comments between members (proposed): as between declarations (decision 0008 §3): where exactly one blank line is required and the gap has comments but no blank line, the blank line goes directly after the first member; between two fields, blank lines next to comments become at most one, and none is added.
  - **Exactly one blank line** separates a class from the declarations before and after it (decision 0008 §3, decision 0017 §9).
- **Fields** (owner #319 (3); proposed spacing): `x: I32;`, with no space before `:`, one after it and `;` directly after the type. Types are **not aligned** across fields. Comments between the name, `:`, the type and `;` are in continuation positions.
- **Static functions and blocks** in a class are formatted like their module-level forms, one level deeper: the body is one level deeper than the `function` or `comptime` line, and `}` at that line's level.
- **Paths** (owner #319 (3)): `Point::seen()`, with no space around `::`. A comment around `::` is in a continuation position (proposed).
- **Type positions with calls** (proposed): the calls in a type position are written like calls (`Box(I32)`). In a field, the argument lists follow the layout rules of decision 0008 §6, with the field's `;` as the token that must follow on the same line. In a header, the header rule of decision 0017 §9 applies: a header is never split because of the width, so an argument list in a parameter type or the return type is split only when an author's trailing comma or a comment forces it (rules 1 and 2 of decision 0008 §6).
- **Anonymous classes** (owner #319 (3)): `class { … }` uses the same layout, one level deeper than the line on which `class` stands, with `}` at that line's level; `class { }` when truly empty. As an argument or a tail expression, whatever follows its `}` (`)`, `,`, `;`) follows directly. For the width check, it is measured up to its first line break, like an unsafe block (decision 0017 §9): `class {` is 7 columns, `class { }` 9.
- **Anonymous classes in type positions** (owner #319 (review 2); proposed layout): the same layout. In a field, `inner: class {` ends the line, the members follow one level deeper than the field, and `}` stands at the field's level, followed directly by the field's `;`: `};`. A truly empty one is `inner: class { };`. For the width check, the field line is measured up to `class {`. In a header (where it is `E0058`, which the formatter does not know), it is laid out the same way, one level deeper than the header's line.
- **Syntax errors** (owner #319 (2)): only the **erroneous member** stays verbatim, **with its leading comments**; the rest of the class is formatted. Details (proposed), following decision 0008 §7 with members in place of declarations:
  - a member's **leading comments** are the own-line comments directly above it, up to the first blank line, the previous member, or the class's `{`;
  - a member's **extent** runs from its first leading comment (or its first token, including an access keyword) to its `;` or the `}` of its body;
  - a member is **erroneous** if a label of a lexical or syntax diagnostic overlaps its extent; a stray-token run inside the class ([§2](#2-parsing-and-recovery)) is erroneous text between members;
  - the **verbatim region** extends over the adjacent whitespace up to the neighboring element, and regions separated only by trivia merge; the separator rules are not applied at its borders;
  - a diagnostic whose labels overlap only the **class header** (from `class` to `{`) or its closing `}`, and an **unclosed class** (`E0022` on its `{`), make the whole class verbatim, as an erroneous declaration;
  - a member that is valid next to an erroneous one is formatted.
- **Token-sequence literals** (decision 0008 §4, unchanged): contents that parse as a source file without errors are formatted as declarations, so a literal containing a class is formatted by these rules. Whether contents that are class members (`` `{ x: I32; }` ``) or contain splices are formatted is decided by record 2.
  *Decided by [decision 0021 §15](0021-reflection.md#15-formatting-and-highlighting):* literals with splices are formatted, with each splice a unit where an expression, a type or a name may stand; contents that are class members are formatted with the class-body rules.
- **Guarantees** (proposed): idempotence, unchanged non-trivia tokens (except trailing commas) and unchanged comments (decision 0008 §9) hold for the new syntax; the formatter task tests them over every prefix of `examples/reflect.bs` and its formatted form, as for earlier reference programs.

### 13. Dumps

Spellings are illustrative; the implementing tasks choose them and the snapshots are reviewed.

- **`dump tokens` and `dump cst`** (proposed): the new tokens (`class`, `::`, the access keywords) and nodes (class, members, fields, type positions with calls and paths).
- **`dump ast`** (owner #319 (9)): `class` nodes with their members in member order, for example:

  ```text
    class: class0 "Point" @ …
      field: field0 "x" @ …
        type: type0 name "I32" @ …
      comptime block: comptime0 comptime@4:5 @ … committed
        …
      function: fn0 @ … injected by comptime@4:5 at 5:9
        name: "seen" @ …
        …
      field: field1 "y" @ …
        type: type1 name "I32" @ …
  ```

  A type position with calls is shown as its expression tree; a path as `path` with its left side and name.
- **`dump bir`** (owner #319 (9)): a static function is printed with its path, `function fn0 Point::seen() ~> I32 {`; a type value is the constant `const Point: Type` (`const I32: Type`, `const class@3:5#2: Type`).
- **`dump bir --comptime`** (owner #319 (9)): only type positions that **contain a call** are evaluation units, printed in source order with the other units as `function type@L:C() ~> Type {`. Type positions that are names are not units.
- **`dump llvm-ir`** (proposed): static functions as internal functions with their generated symbols, for example `define internal i32 @"Point::seen"()`.

### 14. Document symbols and editor

- **Document symbols** (owner #319 (7)): symbols are **nested**. A class is a symbol of kind **Class**, with the range of the whole class and its name's range; its **fields** (kind **Field**) and **static functions** (kind **Function**) are its children, in member order. Compile-time blocks, anonymous classes and injected members are not symbols (symbols come from the CST, which has no injected members). The kind **Method** is kept for methods with receivers, later. `backseat-ide` gains the kinds `Class` and `Field` and children on `DocumentSymbol` (proposed); `backseat-lsp` maps them to the LSP kinds `Class`, `Field` and `Function`.
- **Syntax highlighting** (proposed, for the editor task of decision 0019): the keywords `class`, `public`, `private` and `protected`; `Type` among the built-in types; `field_count`, `field_name`, `same_type`, `FieldType` and `Memoize` among the built-in functions; `::` as an operator; class names in declarations as `entity.name.type.class.backseat`; `Self` as `variable.language.self.backseat`. Splices are record 2's.
  *Decided by [decision 0021 §15](0021-reflection.md#15-formatting-and-highlighting):* a splice is highlighted as embedded code, `meta.embedded.splice.backseat`.

### 15. Diagnostics

**Codes fixed here:** `E0055`, `E0058` and `E0059` (0019 §15), with the stages, messages and labels below. As in earlier records, message texts are initial wordings; the code, the stage and the primary label position are what this record decides. Development §6.1 lists the codes and the changed descriptions when the implementing tasks add them.

| Code | Stage | Problem | Message | Primary label | Secondary label, note, help | Example |
| --- | --- | --- | --- | --- | --- | --- |
| `E0055` | semantic, name resolution (for bindings after the initializer's type) | naming convention (new) | ``class `point` must start with an uppercase letter``; ``field `X` must start with a lowercase letter``; ``function `Make` must start with a lowercase letter`` | the name | help: ``rename it to `Point` `` | `class point { }`, label at 1:7 |
| `E0055` | semantic, name resolution | a declaration named `Self` (new; proposed code) | `` the name `Self` is reserved for the enclosing class `` | the name | help: `choose another name` | `function Self() ~> I32 { 0 }`, label at 1:10 |
| `E0058` | semantic, after the type position is known | a class type as a parameter or return type (new) | `class values are not supported yet` | the type position: "a class type" | note: `` `Point` is a class, and classes have no values yet ``; help: ``pass the class itself as a compile-time parameter `T: Type` `` | `function f(p: Point) ~> I32 { 0 }`, label at 1:15 |
| `E0059` | semantic, after the left side is known | a path names no static function (new) | ``no static function `seen` in class `Point` ``; ``type `I32` has no static functions`` | the name after `::`: "not a static function of `Point`" | for a field: note `` `x` is a field of `Point`, not a static function ``; for a built-in type: note `only classes have static functions` | `function main() ~> I32 { I32::x() }`, label at 1:31 |
| `E0001` | semantic, entry point | only a static `main` (note added) | as today | as today | note: `` `P::main` is a static function of `P`, not the entry point `` | `class P { function main() ~> I32 { 0 } }` |
| `E0004` | semantic, name resolution | duplicate class, class and function, duplicate members (extended) | ``class `Point` is defined more than once``; ``field `x` is declared more than once``; ``static function `seen` is defined more than once`` | the duplicate's name | the first declaration's name | `class P { x: I32; x: I32; }` |
| `E0005` | semantic, name resolution | `Self` outside a class in an expression (note added) | ``cannot find `Self` in this file`` | the name | note: `` `Self` is only available inside a class `` | `function main() ~> I32 { Self; 0 }` |
| `E0006` | semantic, name resolution | unknown name in a field type or on the left of `::`; `Self` outside a class in a type position (extended) | ``cannot find type `Pont` in this file`` | the name | for `Self`: the note above | `function main() ~> I32 { Pont::seen() }` |
| `E0007` | semantic, name resolution or after evaluation | a type position whose value is not a type, including the left of `::` (extended); one wording for names and sites (owner review of PR #353, 2026-12-24) | ``expected a type, found a value of type `I32` ``; ``expected a type, found function `answer` ``; ``expected a type, found intrinsic `read_env` `` | the type position | for a site: the site label "evaluated at compile time here" | `class P { x: answer(); }` |
| `E0008` | semantic, name resolution | no longer reported for type names in expressions; stays for intrinsics that are not called | — | — | — | — |
| `E0011` | semantic, type checking | calling a type (extended) | ``a value of type `Type` is not a function`` | the callee | note: ``classes have no constructors yet`` | `Point()` |
| `E0021` | syntax | named class outside the top level; field initializer; missing `;`; stray member tokens; missing class name; unexpected `::`; `::` for `:` (new messages) | ``classes are only declared at the top level``; ``expected `;`, found `=` `` (help: ``fields have no initializers; values are given when an object is built``); ``expected a member, found `42` ``; ``expected a class name, found `{` ``; ``unexpected `::` ``; stray top-level tokens with `class` in the help | the token found (for a named class: the name) | as listed in [§2](#2-parsing-and-recovery), [§3](#3-fields), [§7](#7-type-positions), [§8](#8-paths) | `function f() ~> I32 { class P { } 0 }`, label at 1:29 |
| `E0022` | syntax | unclosed class (extended) | ``unclosed `{` `` | the class's `{` | note: ``the class ends before the next `class` or at the end of the file`` (proposed) | `class P { x: I32;` |
| `E0023` | syntax; semantic for parameter-dependent paths and uncalled paths | access modifiers, nested classes, extern declarations in classes, paths that are not called, paths that depend on a parameter (new messages) | ``access modifiers are not supported yet``; ``nested classes are not supported yet``; ``extern declarations in classes are not supported yet``; ``paths that are not called are not supported yet``; ``paths that depend on a parameter are not supported yet`` | the keyword; `class`; `unsafe`; the path; the left side | helps as listed in [§2](#2-parsing-and-recovery) and [§8](#8-paths) | `class P { public x: I32; }`, label at 1:11 |
| `E0037` | syntax | `comptime` inside a type position (extended) | ``nested `comptime` is not allowed`` | the inner `comptime` | the type position: "compile-time context starts here" | `class P { x: Box(comptime I32); }` |
| `E0039` | semantic, type checking | transfer of a type (extended) | ``cannot transfer a value of type `Type` to runtime`` | the `comptime` expression | as today | `function main() ~> I32 { comptime I32 }` |
| `E0048` | semantic, after all blocks | a type value, or a call of a function whose signature involves `Type`, reachable at runtime (extended) | ``a type can only be used as a value at compile time``; `` `Make` can only be called at compile time `` | the expression: "used as a value at runtime here" | chain labels and note as decision 0015 §10; note for calls: `` `Make` returns a `Type`, which exists only at compile time `` | `function main() ~> I32 { Point; 0 }` |
| `E0054` | semantic, name resolution | a runtime parameter on the left of `::` (extended) | ``parameter `x` cannot be used at compile time`` | the name | the path: "compile-time context starts here" | `function f(x: I32) ~> I32 { x::g() }` |

*Amended 2026-12-27 (by [decision 0029 §17](0029-parameter-dependent-paths.md#17-diagnostics), #359, accepted 2026-12-27):* `E0023` no longer covers parameters, bindings and calls on the left of `::` in compile-time-only bodies; `E0007` covers a left side there whose static type is not `Type`; `E0007`, `E0010`, `E0012`, `E0057` and `E0059` gain a per-call stage for dependent paths; `E0011` covers, statically, a call whose callee is known per call; `E0055` covers bindings initialized by dependent path calls.

- **Cascades** (proposed): a declaration whose type position has an error (`E0006`, `E0007`, `E0058`, a failed site) keeps the error type at that position, and its uses cause no further diagnostic. A class with an erroneous field is still a class; its other members are checked.
- **Codes of records 2 and 3:** `E0056`, `E0057` and `E0060` are fixed by them.

### 16. Amendments

Each amended record has a dated note in its Status that links the section of this record; the roadmap and the language design record are updated in place.

- **[Decision 0019](0019-milestone-3b-plan.md):** the intrinsics that produce types are spelled `FieldType` and `Memoize` ([§10](#10-naming-convention), owner #319 (11)); type positions also accept path calls and anonymous class expressions, and each type position with a call or an anonymous class expression is a site `type@L:C` ([§7](#7-type-positions), owner #319 (8, 9; review 2)); `Self` outside a class in a type position is `E0006` ([§5](#5-self)); the representation of types ([§6](#6-the-type-type-and-type-values)); the symbols of static functions of anonymous classes ([§4](#4-static-functions)). Its body keeps its text; the note says which spellings and rules are replaced.
- **[Decision 0008](0008-formatting-rules.md):** the formatting of classes, fields, paths and anonymous class expressions ([§12](#12-formatting)).
- **[Decision 0005](0005-milestone-1-grammar.md):** the keywords `class`, `public`, `private` and `protected` (§4), the token `::` (§7), the grammar (§8) and `class` as a synchronization point of the structural parser (§10) ([§2](#2-parsing-and-recovery), [§8](#8-paths), [Grammar](#grammar)).
- **[Roadmap](../architecture/roadmap.md) §5.2:** the spellings `FieldType` and `Memoize` (owner #319 (review 3)).
- **[Language design record](../language/language-design-decisions.md):** the Milestone 3b notes of §10 and §13 use `FieldType` and `Memoize`, and §10's note names paths and anonymous classes in type positions; the keyword list of §2.3 names `class` and the reserved access keywords (owner #319 (review 3)).
- **Development §6.1** lists the new codes and changed descriptions when the implementing tasks add them.

### Grammar

The grammar of [decision 0017](0017-first-output-slice.md#grammar), with the class syntax of decision 0019 and the paths and anonymous classes in type positions of [§7](#7-type-positions), becomes (splices in token sequences: record 2):

```ebnf
(* Structural grammar: stage 1 *)
source_file     = { declaration } ;
declaration     = function_decl | extern_decl | class_decl | comptime_block ;
class_decl      = "class" , IDENT , class_body ;
class_body      = "{" , { member } , "}" ;
member          = field | function_decl | comptime_block ;
field           = IDENT , ":" , type_expr , ";" ;
function_decl   = "function" , IDENT , parameters , "~>" , type_expr , block ;
extern_decl     = "unsafe" , "extern" , "function" , IDENT , parameters , "~>" , type_expr , ";" ;
parameters      = "(" , [ parameter , { "," , parameter } , [ "," ] ] , ")" ;
parameter       = IDENT , ":" , type_expr ;
comptime_block  = "comptime" , block ;
type_expr       = IDENT , { type_suffix } | class_expr ;     (* names, calls, paths, anonymous classes *)
type_suffix     = "(" , argument_group , ")" | "::" , IDENT ;
argument_group  = ? all tokens up to the ")" that matches the opening "(" ? ;
block           = "{" , token_group , "}" ;
token_group     = ? all tokens up to the "}" that matches the opening "{" ? ;

(* Expression grammar: stage 3 *)
body_contents   = { statement } , [ expression ] ;
block_contents  = { expr_stmt } , [ expression ] ;
unsafe_contents = { expr_stmt } , [ expression ] ;
type_arguments  = [ arguments ] ;                            (* an argument_group *)
statement       = comptime_let | expr_stmt ;
comptime_let    = "comptime" , "let" , IDENT , "=" , expression , ";" ;
expr_stmt       = expression , ";" ;
expression      = comptime_expr | unsafe_block | postfix_expr ;
comptime_expr   = "comptime" , expression ;
unsafe_block    = "unsafe" , "{" , unsafe_contents , "}" ;
postfix_expr    = primary , { call_suffix | path_suffix } ;
call_suffix     = "(" , [ arguments ] , ")" ;
path_suffix     = "::" , IDENT ;
arguments       = expression , { "," , expression } , [ "," ] ;
primary         = INT | IDENT | "unit" | token_sequence | class_expr ;
token_sequence  = "`{" , token_group , "}`" ;
class_expr      = "class" , class_body ;                     (* members: the rules of §2 *)
```

- **Tokens and keywords** (0019; owner #319 (1)): `class`, `public`, `private` and `protected` are keywords; `::` is a two-character token. `Type` and `Self` are names.
- **Structural stage** (proposed): a type position that starts with `class` is an anonymous class expression; its body is matched like a class body and parsed with the member rules of [§2](#2-parsing-and-recovery) (owner #319 (review 2)). Otherwise it delimits a type position as a name followed by any number of suffixes: an argument list up to the `)` that matches its `(` (counting only parentheses inside the type position), or `::` and a name. If no matching `)` comes before a `{`, `}`, `;` or a synchronization keyword, the type position ends there with ``expected `)`, found … `` (`E0021`), and the header recovery continues. The expression stage parses each argument group as `type_arguments`.
- **Expression stage** (proposed): `::` is a postfix entry of the core operator environment (decision 0005 §10), with the precedence of the call suffix and left associativity, so `Box(I32)::get()` is `((Box(I32))::get)()`. A `path_suffix` is accepted only after a name or a call suffix ([§8](#8-paths)). The contents of a class expression are parsed recursively with the member rules of [§2](#2-parsing-and-recovery); the entry point is the syntax task's choice.
- **Constraints the grammar admits and later checks reject:** a path that is not called (`E0023`), a named class in a body (`E0021`, by the parser), an anonymous class as a parameter or return type (`E0058`), and type positions whose value is not a type (`E0007`).

### Examples

**The reference program** `examples/reflect.bs` (0019 §14), in the formatting of [§12](#12-formatting):

```text
class Point {
    x: I32;

    comptime {
        inject(`{ function seen() ~> I32 { $(field_count(Self)) } }`);
    }

    y: I32;
}

function main() ~> I32 {
    Point::seen()
}
```

- **This record's part:** `class Point` is a declaration with the members `x`, a block and `y` (record 2 runs the block and injects `seen`). `x` and `y` are lowercase fields; `Point` is uppercase. The type positions `I32` are names, not sites. In `main`, the left side of `Point::seen()` is the type position `Point`, a declared class; `seen` is its static function, of type `() ~> I32`. `Point` in `main` is not a runtime use of a type value.
- **Native code:** `Point::seen` is an internal function `@"Point::seen"` that returns 1; `main` calls it. The BIR dump shows `function fnN Point::seen() ~> I32 {`.

**A type position with a path call:**

```text
class P {
    function Make() ~> Type {
        I32
    }
}

class Q {
    value: P::Make();
}
```

`P::Make` returns `Type`, so it is uppercase and compile-time-only. `value: P::Make();` is one site `type@8:12`, whose unit calls `P::Make` and returns `I32`. `P::Make()` called from `main` would be `E0048`.

**An anonymous class in a type position** (owner #319 (review 2)):

```text
class Outer {
    inner: class {
        x: I32;
    };

    other: class { };
}
```

`inner` and `other` have two distinct anonymous types, created by the sites `type@2:12` and `type@6:12` and printed `class@2:12` and `class@6:12`. `field_count(FieldType(Outer, 0))` is 1 (record 2).

**Lookup inside a class:**

```text
class Counter {
    function helper() ~> I32 {
        1
    }

    function twice() ~> I32 {
        Self::helper()
    }
}
```

`helper()` without the path would be `E0005`: there is no member scope.

**A class value:**

```text
class Point {
    function origin() ~> Self {
        0
    }
}
```

`E0058` at 2:26 on `Self`: the return type is a class. This is the design record's `create() ~> Self` example in 3b.

**A missing static function:**

```text
class Point {
    x: I32;
}

function main() ~> I32 {
    Point::x()
}
```

`E0059` at 6:12 on `x`, ``no static function `x` in class `Point` ``, with the note that `x` is a field.

**Syntax errors in a class** (owner #319 (1, 2, 4)):

```text
class Point {
    x: I32 = 0;

    public function seen() ~> I32 {
        1
    }

    y: I32;
}
```

`E0021` at 2:12 on `=` (a field has no initializer); recovery skips to the `;`. `E0023` at 4:5 on `public`; the function is parsed as if `public` were absent. The formatter keeps the lines of `x` and of `seen` (with its leading comments, if any) verbatim and formats the rest of the class.

## Alternatives

The owner chose among options on #319; the alternatives below are the options that were not chosen, followed by those of the proposed details.

- **Access modifiers** (owner 1): **leaving `public`, `private` and `protected` as identifiers** until access control is designed, as decision 0005 §4 did for other spellings. Reserving them now costs nothing (no program uses them) and lets the parser name the problem (`E0023`) instead of reporting an unknown token.
- **Unclosed classes** (owner 1): **extending an unclosed class to the end of the file**, as an unclosed function body does. Every following class would become a nested class with a second diagnostic.
- **Erroneous classes in the formatter** (owner 2): **keeping the whole class verbatim**, as an erroneous function is. Classes are larger units than functions; one typo would stop formatting a whole class.
- **Blank lines** (owner 3): **exactly one blank line between every two members**, or **fields always without blank lines**. Grouping fields is information that the author gives; the formatter keeps it. **Aligned field types** would change many lines when one name changes.
- **Field initializers** (owner 4): **"not supported yet" (`E0023`)** would promise a feature that the plan excludes.
- **Paths in type positions** (owner 8): **rejecting them** (only names and calls, as 0019 §4 planned). Allowed by the owner; a path call is a call and needs no rule of its own.
- **Anonymous classes in type positions** (owner review 2): **rejecting them** (`E0021`, proposed in the draft), so that an anonymous type comes only from a factory. The owner allowed them: the expression already exists, and evaluating it like a call needs no new rule.
- **Printing anonymous types** (owner 6): **a generated counter name** (`class.0`), as 0019 §11 suggested for symbols. It says nothing about where the type comes from and changes when unrelated factories are added.
- **Document symbols** (owner 7): **a flat list** with qualified names (`Point::seen`). The outline would lose the class structure.
- **Intrinsic spellings** (owner 11): **exempting built-ins from the naming rule**. A built-in that produces a type would read like a value and teach the wrong convention.
- **Proposed details:**
  - **`Self` as a keyword.** It would make declaring it a syntax error without a rule, but `Self` is a type name and design record §2.1 lists it as a name; 0019 decided it is a name.
  - **Evaluating each call in a type position as its own site.** The owner decided "each type position that contains a call" is a unit (owner 9); splitting it further would give one position several units without any benefit.
  - **Allowing parameter-dependent paths in compile-time-only functions** by checking them per call. It needs type checking during evaluation, which no other construct needs (owner 5: not in 3b).
  - **A separate code for `Self` declarations.** The fix is a rename, as for `E0055`.
  - **`E0053` for a class type in an extern signature.** `E0058` is more specific: no function can take a class value.

## Consequences

- **Documents changed with this record:** this record, the book's summary, the notes of [§16](#16-amendments) in decisions 0005, 0008 and 0019, the roadmap §5.2 and the language design record (§2.3, §10, §13). Development §6.1 lists the new codes and changed descriptions when the implementing tasks add them.
- **Records 2 and 3** use the spellings `FieldType` and `Memoize`, the type representation of [§6](#6-the-type-type-and-type-values), the evaluation sites of [§7](#7-type-positions) and the printing of [§11](#11-printing-types). Record 2 decides when the field sites of a declared class are evaluated relative to its blocks, and whether class-member contents of token-sequence literals are formatted. Record 3 decides the semantics of anonymous class expressions, including their `Self` and the type positions inside them, and which of their static functions become part of the program.
- **Implementation tasks** (decision 0019, Consequences): the syntax task (1) implements §2, §3, the grammar and the formatter-relevant CST; the AST task (2) the class nodes and their dump; the sema task (3) §4–§11 and the diagnostics; the formatter task (7) §12; the editor task (8) §14.
- **Existing tests** that shadow built-in type names change with the sema task ([§10](#10-naming-convention)); the comment of `tests/codegen/keyword-like-names` changes with the syntax task.
