# 0013 — Compile-time blocks, expression statements and the unit type in Milestone 3a

## Status

*Accepted* (approved by the project owner, 2026-12-15, [#198](https://github.com/mgerhold/backseat/issues/198)). The project owner gave preferences before drafting ([#198](https://github.com/mgerhold/backseat/issues/198), comment "Owner preferences", 2026-12-14), some of them while planning Milestone 3a ([#189](https://github.com/mgerhold/backseat/issues/189), 2026-12-14). The column "Source" in the overview records where each answer came from; rules marked "proposed" were proposed by this record and accepted with it.

This record amends [decision 0009](0009-compile-time-expressions.md) (forms and the block grammar §3, compile-time contexts §5, transfer §8, diagnostics §10) and [decision 0005](0005-milestone-1-grammar.md) (keywords §4, the built-in scope §5, the grammar §8, the body without a tail expression §9, the structural stage §10).

Amended 2026-12-15 (by [decision 0016](0016-token-sequences-and-inject.md), [#199](https://github.com/mgerhold/backseat/issues/199), approved by the project owner 2026-12-15): the grammar of [§1](#grammar) gains the token-sequence literal as a `primary`, and `inject` cannot generate a compile-time block (`E0023`). The other rules of this record stay valid.

Amended 2026-12-20 (by [decision 0017](0017-first-output-slice.md), [#241](https://github.com/mgerhold/backseat/issues/241), approved by the project owner 2026-12-20): parameters are no longer a rejected form ([§5](#5-rejected-forms)). The other rules of this record stay valid.

Rules marked **provisional** apply to Milestone 3a only. They are expected to be replaced or extended by the decisions of the features that need them, and must not be read as long-term language semantics. The other rules are intended to remain valid when the language grows.

## Context

[Milestone 3a](../architecture/roadmap.md#51-milestone-3a--injection-transactions-and-the-capability-gate) lets a compile-time block among the declarations of a file inject declarations into the same file. Its reference programs ([#189](https://github.com/mgerhold/backseat/issues/189)) are, with the spellings of this record and the token-sequence delimiter still shown as the placeholder `⟨tokens⟩ … ⟨/tokens⟩` of [#199](https://github.com/mgerhold/backseat/issues/199):

```text
function main() ~> I32 {
    answer()
}

comptime {
    inject(⟨tokens⟩ function answer() ~> I32 { 42 } ⟨/tokens⟩);
}
```

```text
function emit() ~> Unit {
    inject(⟨tokens⟩ function answer() ~> I32 { 42 } ⟨/tokens⟩);
}

comptime {
    emit();
}

function main() ~> I32 { answer() }
```

The second program needs a function whose body is a call whose value is not used, so it needs **expression statements** and a type for a function that returns nothing useful.

The current grammar does not admit either program:

- [Decision 0005](0005-milestone-1-grammar.md) has only function declarations at the top level (§8). A body is an unresolved token group that the expression stage parses (§10). A body without a tail expression is an error in a function returning `I32`, and §9 leaves "what an empty block evaluates to" to "the decision that introduces statements or a unit type".
- [Decision 0009](0009-compile-time-expressions.md) adds `comptime <expression>` and the statement `comptime let`. It rejects compile-time blocks (`comptime { … }`), runtime `let` and expression statements with `E0023`, and every `;` outside a `comptime let` with the dedicated `E0023` message "`;` is not supported yet; the last expression of a body is its value" (§3, §10).

The [language design record](../language/language-design-decisions.md#14-compile-time-execution-and-runtime-boundary) decides that `comptime { ... }` is an expression as well as an execution context, that nested lexical `comptime` blocks are forbidden (§14), and that one `comptime` block is one AST-edit transaction (§15). The language is expression-oriented (§1), and type names are uppercase, values lowercase (§2.1).

The owner decided while planning ([#189](https://github.com/mgerhold/backseat/issues/189)) that Milestone 3a has `comptime { … }` among the declarations only, expression statements inside it and a minimal unit type, and no compile-time blocks in function bodies, no parameters and no runtime `let`.

**Out of scope** of this record: token sequences, `inject`, the order in which blocks run and what each block sees ([#199](https://github.com/mgerhold/backseat/issues/199)); what running a block means, its transaction and its execution as a scheduled action ([#200](https://github.com/mgerhold/backseat/issues/200)). This record decides only the syntax, the AST shape and the typing of blocks, statements and the unit type.

Guiding principle, as in decisions 0005 and 0009: **accept the smallest set of programs that runs the reference programs and the milestone's negative cases, and reject everything else.** A form rejected now can be given a meaning later without breaking any program that compiles today.

## Decision

### Overview

| # | Question | Rule | Source |
| --- | --- | --- | --- |
| 1 | Module-level block | `comptime { … }` is a declaration of the file, recognized by the structural stage; its contents are a token group that the expression stage parses as a compile-time context. In the AST it is an unnamed declaration with its own ID and provenance, named `comptime@L:C` in diagnostics and dumps | owner (planning: position; before drafting: AST, name), proposed (recovery, details) |
| 2 | Statements in a block | expression statements terminated by `;`, then an optional tail expression of any type whose value is discarded; no `let` or `comptime let`; empty blocks are valid; empty statements are not | owner (before drafting), proposed (empty statements) |
| 3 | Statements in function bodies | zero or more statements (`comptime let` or an expression statement), then an optional tail expression; a body without a tail expression has type `Unit`; an expression statement may have any type | owner (before drafting: form, `Unit`), proposed (typing of statements) |
| 4 | Unit | the built-in type `Unit` (provisional name) with the single value written `unit` (provisional keyword); unit-returning functions can be called at compile time and at runtime; `main` must return `I32`; `Unit` values cannot be transferred to runtime | owner (before drafting) |
| 5 | Rejected forms | compile-time blocks in function bodies (`E0023`), nested `comptime` in a block (`E0037`), bindings in a block (`E0023`), parameters and runtime `let` (unchanged) | owner (planning, before drafting), proposed (codes and messages) |
| 6 | Keywords | `unit` becomes a keyword (provisional); no program or fixture of the repository uses it as a name | owner (before drafting: spelling), proposed (consequences) |
| 7 | Diagnostics | no new code; new and changed messages of `E0003`, `E0008`, `E0012`, `E0013`, `E0021`, `E0023`, `E0037` and `E0039`; the `;` message of `E0023` is removed | proposed |
| 8 | Formatting | proposed rules; decided by [#204](https://github.com/mgerhold/backseat/issues/204) as an amendment of decision 0008, which adopts them as written | owner (before drafting: delegation; #204: adoption), proposed (rules) |

### 1. Module-level compile-time blocks

#### Grammar

The grammar of [decision 0005 §8](0005-milestone-1-grammar.md#8-grammar), as amended by [decision 0009 §3](0009-compile-time-expressions.md#3-forms-statements-and-the-block-grammar), becomes:

```ebnf
(* Structural grammar: stage 1 *)
source_file    = { declaration } ;
declaration    = function_decl | comptime_block ;
function_decl  = "function" , IDENT , "(" , ")" , "~>" , type_expr , block ;
comptime_block = "comptime" , block ;                       (* among the declarations only *)
type_expr      = IDENT ;                                    (* provisional *)
block          = "{" , token_group , "}" ;
token_group    = ? all tokens up to the "}" that matches the opening "{" ? ;

(* Expression grammar: stage 3, applied to each token_group *)
body_contents  = { statement } , [ expression ] ;           (* the token group of a function body *)
block_contents = { expr_stmt } , [ expression ] ;           (* the token group of a comptime_block *)
statement      = comptime_let | expr_stmt ;
comptime_let   = "comptime" , "let" , IDENT , "=" , expression , ";" ;
expr_stmt      = expression , ";" ;
expression     = comptime_expr | postfix_expr ;
comptime_expr  = "comptime" , expression ;
postfix_expr   = primary , { call_suffix } ;
primary        = INT | IDENT | "unit" ;
call_suffix    = "(" , [ arguments ] , ")" ;
arguments      = expression , { "," , expression } , [ "," ] ;
```

`"unit"` is the keyword token of [§6](#6-keywords), `";"` the `Semicolon` token and `"="` a `Punct` token with the text `=` (decision 0009 §2). The rule that decision 0009 calls `block_contents` (the contents of a function body) is renamed `body_contents`; `block_contents` now names the contents of a compile-time block. [#199](https://github.com/mgerhold/backseat/issues/199) adds the token-sequence expression that `inject` takes as its argument.

*Milestone 3a:* [decision 0016](0016-token-sequences-and-inject.md) §1 adds `` token_sequence = "`{" , token_group , "}`" `` as a further alternative of `primary`; the token group is matched by kind and stays unparsed.

The grammar admits forms that the parser rejects as constraints: a `comptime_expr` inside a compile-time context (decision 0009 §5, `E0037`), and `let` or `comptime let` inside a block ([§2](#2-statements-in-a-block)).

#### Rules

- **Position:** a compile-time block is a **declaration**: it stands among the function declarations of a file, before, between or after them, and a file may contain any number of blocks (owner, planning). Blocks inside function bodies are rejected ([§5](#5-rejected-forms)).
- **Structural stage:** at the top level, the keyword `comptime` starts a compile-time block. The structural parser expects a `{` after it and finds the matching `}` exactly as for a function body ([decision 0005 §10](0005-milestone-1-grammar.md#10-stage-split-and-core-operator-environment)): it counts only `{` and `}` tokens, and every token in between (including trivia) is the block's **unresolved token group**. An unclosed `{` is reported as for a body ("unclosed `{`", `E0022`), and the group extends to the end of the file. The structural stage does not look into the group.
- **Expression stage:** a token group that belongs to a compile-time block is parsed according to `block_contents`, a token group of a function body according to `body_contents`. The whole token group of a block is a **compile-time context** (amending [decision 0009 §5](0009-compile-time-expressions.md#5-nested-compile-time-code)), in addition to the operand of a `comptime` expression and the initializer of a `comptime let`. Recovery and diagnostics follow decision 0005 §10 as for a body: only the first problem of a block is reported, and expected-token messages name the token found.
- **Recovery** (proposed): the keyword `comptime` becomes a synchronization point of the structural parser wherever the keyword `function` is one, and ends a function that is still open in the same way:
  - Stray tokens at the top level extend up to the next `function` or `comptime` keyword and are reported once, as "expected `function` or `comptime`, found …" (`E0021`, the message changes, [§7](#7-diagnostics)).
  - In a function header and a parameter list, a `comptime` keyword ends the function early, like the next `function` keyword ([decision 0005 §10](0005-milestone-1-grammar.md#10-stage-split-and-core-operator-environment), *Amendment*).
  - A `comptime` at the top level that is not followed by `{` reports "expected `{`, found …" (`E0021`) on the token after it; the `comptime` and the tokens up to the next `function` or `comptime` keyword become one error node. This covers `comptime answer();` and `comptime let x = 1;` at the top level, which have no meaning among the declarations.
- **AST** (owner): a compile-time block is an **unnamed declaration** of the file. It has its own node kind and typed ID, as every node does ([architecture §7](../architecture/architecture.md#7-ast-storage-and-transactions)), its provenance (the span from `comptime` to `}`), and a body, which is a block node with statements and an optional tail expression like a function body. The file root lists the functions and the compile-time blocks of the file in source order. Node and ID names are chosen by [#203](https://github.com/mgerhold/backseat/issues/203).
- **Name** (owner): a block declares no name. It is not part of the file's namespace, cannot be referred to and never conflicts with another declaration. Diagnostics, dumps and internal errors name it `comptime@L:C`, the one-based line and column of its `comptime` keyword as diagnostics show them, like the evaluation units of [decision 0010 §5](0010-interpreter-and-host-interface.md#5-evaluation-unit-and-results). The name is derived from the provenance and is not stored. A block is not a function: it has no `FuncId`, and `fnN` in the BIR dump keeps meaning the `N`-th declared function.
- **Not decided here:** what running a block means, in which order blocks run and what they see ([#199](https://github.com/mgerhold/backseat/issues/199), [#200](https://github.com/mgerhold/backseat/issues/200)), and whether `inject` can generate a compile-time block (#199; a generated block has no source position, so its name would need another form). (Decided in decisions [0014](0014-transactions-and-compile-time-blocks.md) and [0016](0016-token-sequences-and-inject.md); `inject` cannot generate a block.)
- *Milestone 3a:* [decision 0016](0016-token-sequences-and-inject.md) §4: `inject` cannot generate a compile-time block; an injected `comptime { … }` is `E0023`.

### 2. Statements in a block

- **Statements** (owner): a block contains zero or more **expression statements**, each an expression followed by `;`, then an optional **tail expression**. `;` terminates a statement; it is not a separator.
- **Tail expression** (owner): it may have any type, and its value is **discarded**. A block at the top level is in declaration position, where no value is expected. The tail is allowed so that the contents of a block follow the same rule as a function body and as a later block in expression position, whose value will matter ([language design record §14](../language/language-design-decisions.md#14-compile-time-execution-and-runtime-boundary)).
- **No bindings** (owner): neither `let` nor `comptime let` is allowed in a block (`E0023`, [§5](#5-rejected-forms)). Values are computed in functions that the block calls.
- **Empty blocks** (owner) are valid: `comptime { }` and a block that contains only comments do nothing.
- **Empty statements** (proposed) are not allowed: a `;` where a statement or the tail expression would start (`comptime { ; }`, `f();;`) is an unexpected token (`E0021`) with the help "remove this `;`". An empty statement has no use, and allowing it later is not breaking.
- **Typing** (proposed): a statement's expression and the tail may have any type, as in a function body ([§3](#3-statements-in-function-bodies)). The whole block is a compile-time context, so a `comptime` expression inside it is nested (`E0037`), and no value of the block is ever transferred to runtime.

### 3. Statements in function bodies

- **Form** (owner): a function body contains zero or more statements, each either a `comptime let` ([decision 0009 §3](0009-compile-time-expressions.md#3-forms-statements-and-the-block-grammar)) or an expression statement, in any order, then an optional tail expression. The parser decides by the tokens after the start of a statement: `comptime` followed by `let` starts a `comptime let`; anything that starts an expression starts an expression, which is a statement if `;` follows it and the tail expression if `}` follows it.
- **Value of a body** (owner): the type of a body is the type of its tail expression, or `Unit` if it has none. The rule of [decision 0005 §9](0005-milestone-1-grammar.md#9-body-without-a-tail-expression) is therefore refined: a body without a tail expression is valid in a function returning `Unit`, and in a function returning any other type it is still the missing tail expression error `E0013`. `{ 42; }` is now syntactically valid: an expression statement and no tail expression.
- **Typing of expression statements** (proposed, provisional): the expression of a statement may have **any type**, and its value is discarded: `answer();` with `answer` returning `I32`, `emit();` returning `Unit`, and also `42;` and `answer;` (a function value) are valid. There is no warning for a statement without effects; a later lint may report one. The rule keeps one meaning for every discarded value (statements and the tail of a block), and a must-use rule can come with error handling ([language design record §20](../language/language-design-decisions.md#20-errors-optional-values-and-arithmetic)).
- **Execution:** at runtime, the statements of a body execute in source order, then the tail expression. A `comptime let` executes nothing at runtime (decision 0009 §9).
- **`comptime` in an expression statement** (proposed, provisional): `comptime f();` in a function body is a `comptime` expression in a runtime context, so it is a **transfer** by [decision 0009 §8](0009-compile-time-expressions.md#8-values-and-transfer-to-runtime) even though its value is discarded. It is evaluated once per compilation (decision 0009 §9), and only an `I32` value may be transferred: `comptime emit();` is `E0039`. This keeps effectful compile-time code out of function bodies in Milestone 3a, as the owner decided ("no compile-time blocks in function bodies"). Whether a function called by such a transfer may inject declarations is decided by [#199](https://github.com/mgerhold/backseat/issues/199) and [#200](https://github.com/mgerhold/backseat/issues/200) (decided in decisions 0014 and 0016: it may not, since `inject` works only while a block runs).

### 4. The unit type and the unit value

- **Type** (owner, provisional name): `Unit` is a **built-in type** like `I32`. It is an ordinary identifier in the provisional built-in scope of [decision 0005 §5](0005-milestone-1-grammar.md#5-i32), which now contains `I32` and `Unit`, and is looked up like `I32`: a function named `Unit` takes precedence, and `~> Unit` then reports that `Unit` is not a type (`E0007`). `()` is not a type.
- **Value** (owner, provisional spelling): `Unit` has exactly one value, written with the **literal** `unit`, a keyword ([§6](#6-keywords)) and an expression of type `Unit`. A function returning `Unit` may end with `unit` as its tail expression or have no tail expression; both mean the same. `unit` is expected to move to the standard library as `std::unit` once modules and a standard library exist, so that `unit` can be used as an ordinary name again; until then it is reserved.
- **Functions returning `Unit`** (owner) are ordinary functions: they can be called at compile time (in a compile-time block, in a `comptime let` initializer or inside a function called at compile time) and at runtime, and are lowered to LLVM like other functions. Their representation in BIR, in the interpreter's values ([decision 0010 §2](0010-interpreter-and-host-interface.md#2-values)) and in LLVM (for example a `void` return) is chosen by [#207](https://github.com/mgerhold/backseat/issues/207).
- **Return type required:** every function still declares its return type (decision 0005 §8, provisional); `function emit() { … }` without `~>` stays a syntax error. A function without a return type or with an inferred return type ([language design record §9](../language/language-design-decisions.md#9-functions-calls-and-closures)) can be added later without breaking programs.
- **`main`** (owner): decision 0006 is unchanged; `main` must return `I32`. `function main() ~> Unit { }` is the entry-point error `E0003` ([decision 0006 §2](0006-entry-point-and-linking.md#2-accepted-signatures-and-diagnostics)), which can now occur for the first time.
- **Transfer** (owner): a value of type `Unit` cannot be transferred to runtime by `comptime <expression>`; only `I32` values can be ([decision 0009 §8](0009-compile-time-expressions.md#8-values-and-transfer-to-runtime), `E0039`). A `comptime let` may bind a `Unit` value, since a binding may hold any value.
- **Other uses:** `Unit` in an expression is a type used as a value (`E0008`); `unit()` calls a value that is not a function (`E0011`); `unit` where a type is expected is an unexpected token (`E0021`); a mismatch between `Unit` and another type is `E0012`, for example `function f() ~> Unit { 42 }`.

### 5. Rejected forms

- **Compile-time blocks in function bodies** (owner): `comptime { … }` inside a body stays "not supported yet" (`E0023`), with a message and help that point to the declaration position ([§7](#7-diagnostics)). The language design defines the form; it needs blocks in expression position.
- **Nested compile-time code** (owner): a `comptime` keyword anywhere in a compile-time block is in a compile-time context and is reported as nested (`E0037`, decision 0009 §5), with the secondary label on the block's `comptime`. This includes `comptime { comptime f(); }` and `comptime { comptime { } }`; recovery is that of decision 0009 §5.
- **Bindings in a block** (owner): `let` and `comptime let` in a block are "not supported yet" (`E0023`, "bindings are not supported in compile-time blocks yet"), labeled on `let` or on `comptime let` (proposed). A `comptime let` in a block is not reported as nested `comptime`, because the form that is missing is the binding, and removing `comptime` would only lead to the next error.
- **Parameters** and **runtime `let`** stay rejected as before (decision 0005 §8, decision 0009 §3). *Milestone 3a.1:* [decision 0017 §2](0017-first-output-slice.md#2-function-parameters) allows parameters.
- **Diagnostics that change or disappear** ([§7](#7-diagnostics)): the `E0023` message "`;` is not supported yet; the last expression of a body is its value" is removed, because `;` now terminates expression statements; every other misplaced `;` is an unexpected token (`E0021`). A `comptime` among the declarations is no longer a stray token.

### 6. Keywords

- **`unit` becomes a keyword** (token `UnitKw`; owner, provisional, see [§4](#4-the-unit-type-and-the-unit-value)). As in decision 0005 §4, a token is the keyword only if its whole text is `unit`: `units` and `unit_` stay identifiers. `Unit` is not a keyword.
- No other word becomes reserved; `comptime`, `let` and `function` already are.
- **Effect on programs:** a function named `unit` no longer compiles ("expected a function name, found `unit`", `E0021`), and `unit` in an expression is the unit value rather than a name. No Backseat program of the repository (examples and fixtures under `tests/`, and the Backseat sources embedded in Rust tests) uses `unit` as a name; the fixture `tests/codegen/keyword-like-names` uses `mutable` and keeps passing, and its comment, which lists the keywords, is updated by [#202](https://github.com/mgerhold/backseat/issues/202).

### 7. Diagnostics

**No new diagnostic code** is needed. Every new error is of a kind that an existing code already covers, and codes are grouped by cause, one per kind of fix ([development §6.1](../architecture/development.md#61-diagnostic-codes), [#116](https://github.com/mgerhold/backseat/issues/116)). The record therefore reserves no code; if an implementing task finds an error kind that no existing code covers, it assigns the next free code (`E0045`) and lists it in development §6.1. As in decision 0009 §10, message texts are initial wordings that the implementation may refine; the code, the stage and the primary label position are what this record decides.

| Code | Stage | Problem | Message | Primary label | Secondary label, note, help | Example |
| --- | --- | --- | --- | --- | --- | --- |
| `E0021` | syntax ([#202](https://github.com/mgerhold/backseat/issues/202)) | top-level `comptime` without `{` | ``expected `{`, found `answer` `` | the token found: ``expected `{` `` | help: ``compile-time code among the declarations is a block: `comptime { … }` `` | `comptime answer();` at 1:1, label at 1:10 |
| `E0021` | syntax (#202) | stray tokens at the top level (message changed) | ``expected `function` or `comptime`, found `42` `` | the first stray token: ``expected `function` or `comptime` `` | | `42` at 1:1 |
| `E0021` | syntax (#202) | empty statement | ``expected an expression or `}`, found `;` `` | the `;`: ``expected an expression or `}` `` | help: ``remove this `;` `` | `comptime { f();; }`, label at 1:16 on the second `;` |
| `E0021` | syntax (#202) | second expression without `;` (help changed) | ``expected `;` or `}`, found `2` `` | the token found: ``expected `;` or `}` `` | help: ``end the statement before it with `;` `` (replaces "a body contains at most one expression") | `function main() ~> I32 { 1 2 }`, label at 1:28 |
| `E0021` | syntax (#202) | `unit` in type position | ``expected a type name, found `unit` `` | `unit`: "expected a type name" | help: ``the unit type is written `Unit` `` | `function f() ~> unit { }`, label at 1:17 |
| `E0023` | syntax (#202) | compile-time block in a function body (message changed) | `compile-time blocks in function bodies are not supported yet` | the `{` after `comptime`: "not supported yet" | help: ``use `comptime <expression>`, or move the block among the declarations`` | `function main() ~> I32 { comptime { 42 } }`, label at 1:35 |
| `E0023` | syntax (#202) | `let` or `comptime let` in a block | `bindings are not supported in compile-time blocks yet` | `let`, or `comptime let`: "not supported yet" | help: `compute the value in a function and call it from the block` | `comptime { comptime let x = answer(); }`, label at 1:12 on `comptime let` |
| `E0037` | syntax (#202) | `comptime` inside a block (newly applies) | ``nested `comptime` is not allowed`` | the inner `comptime`: "already in a compile-time context" | the block's `comptime`: "compile-time context starts here" | `comptime { comptime answer(); }`, primary at 1:12, secondary at 1:1 |
| `E0003` | semantic ([#207](https://github.com/mgerhold/backseat/issues/207)) | `main` returns `Unit` (now reachable) | `` `main` must return `I32` `` | the return type | | `function main() ~> Unit { }`, label at 1:20 |
| `E0008` | semantic (#207) | `Unit` used as a value (help added) | `` `Unit` is a type, not a value`` | the name: "expected a value, found a type" | help: ``the unit value is written `unit` `` | `function f() ~> Unit { Unit }`, label at 1:24 |
| `E0012` | semantic (#207) | `Unit` and another type mismatch | ``mismatched types: expected `Unit`, found `I32` `` | the tail expression | as today | `function f() ~> Unit { 42 }`, label at 1:24 |
| `E0013` | semantic (#207) | no tail expression, return type not `Unit` (help added) | ``missing tail expression: function `main` must return a value of type `I32` `` | the closing `}`: as today | as today; if the last statement is an expression statement of the return type, a secondary label on its `;`, "remove this `;` to return the value" | `function main() ~> I32 { 42; }`, primary at 1:30, secondary at 1:28 |
| `E0039` | semantic (#207) | transfer of a `Unit` value | ``cannot transfer a value of type `Unit` to runtime`` | the `comptime` expression: "evaluated at compile time" | note: ``only values of type `I32` can be transferred to runtime`` | `function main() ~> I32 { comptime emit(); 0 }`, label at 1:26 |

**Removed:** the `E0023` message "`;` is not supported yet; the last expression of a body is its value" ([decision 0005 §8](0005-milestone-1-grammar.md#8-grammar), *Amendment*, and decision 0009 §3). A `;` after an expression ends an expression statement; a `;` where an expression is expected is `E0021` (an empty statement as above, or "expected an expression or `)`, found `;`" in an argument list); a `;` after an argument is "expected `,` or `)`, found `;`".

**No longer reported:** `E0021` ("expected `function`, found `comptime`") for a compile-time block among the declarations, and `E0013` for a function returning `Unit` without a tail expression. The `E0023` message for runtime `let` and the other "not supported yet" forms are unchanged. The implementing tasks update the descriptions of `E0003`, `E0021` and `E0023` in development §6.1.

### 8. Formatting

The project owner delegated the formatting rules to [#204](https://github.com/mgerhold/backseat/issues/204), which decides them as an amendment of [decision 0008](0008-formatting-rules.md). Proposed rules, by analogy with function declarations and bodies:

- **A block** is written `comptime {`, with one space between `comptime` and `{`, at column 1. Its contents follow the rules for body contents ([decision 0008 §4](0008-formatting-rules.md#4-function-declarations-and-bodies)): one level deeper, one statement per line, the tail expression on its own line, and `}` alone at column 1. A block with statements, a tail expression or comments is always multi-line; a truly empty block is `comptime { }`.
- **Comments between `comptime` and `{`** are in continuation positions, like those in a function header ([decision 0008 §5](0008-formatting-rules.md#5-comments)).
- **Top level:** exactly one blank line between two declarations, whether functions or blocks, and comments between them follow the rules for comments between two functions ([decision 0008 §3](0008-formatting-rules.md#3-blank-lines)).
- **Expression statements** are written as their expression followed directly by `;`, in function bodies and blocks. Whatever follows the `;` starts a new line; blank lines after statements follow decision 0008 §3; `;` must follow a call on its line in the width check, as for `comptime let` ([decision 0008 §6](0008-formatting-rules.md#6-line-width-calls-and-trailing-commas)).
- **`Unit` and `unit`** need no rule: `Unit` is a type name and `unit` an atom like a name.

*Milestone 3a:* the owner adopted these rules as written ([#204](https://github.com/mgerhold/backseat/issues/204)); they are recorded in the amendment of 2026-12-15 of [decision 0008](0008-formatting-rules.md) ([§4](0008-formatting-rules.md#4-function-declarations-and-bodies)), which is authoritative and also decides the formatting of token-sequence literals.

### Examples

**Derivation of the reference programs.** In the first program, the source file is a `function_decl` (`main`, whose token group is the tail expression `answer()`) followed by a `comptime_block`. The block's token group is one `expr_stmt`: the call of `inject` with one argument, the token-sequence expression of [#199](https://github.com/mgerhold/backseat/issues/199), followed by `;`; it has no tail. In the second program, the body of `emit` (`~> Unit`) is the same `expr_stmt` with no tail expression, so the body has type `Unit` and matches the return type; the block contains the `expr_stmt` `emit();`; and `main` is derived as in decision 0005.

**A block with a discarded tail** is valid:

```text
function answer() ~> I32 {
    42
}

comptime {
    answer();
    answer()
}

function main() ~> I32 {
    answer()
}
```

The block is named `comptime@5:1` in dumps; both calls are type-checked, and the value of the tail is discarded. (Whether and when they run is decided by [#200](https://github.com/mgerhold/backseat/issues/200); decided in decision 0014.)

**Expression statements in a body:**

```text
function nothing() ~> Unit {
    unit
}

function main() ~> I32 {
    nothing();
    comptime let value = 42;
    nothing();
    comptime value
}
```

Valid; exits with 42.

**A body without a tail expression:**

```text
function main() ~> I32 {
    42;
}
```

Semantic error `E0013`, primary label at 3:1 on `}`, secondary label at 2:7 on the `;`.

**A compile-time block in a function body:**

```text
function main() ~> I32 {
    comptime { 42 }
}
```

Syntax error `E0023`, label at 2:14 on the `{`.

**A binding in a block:**

```text
comptime {
    comptime let x = answer();
}
```

Syntax error `E0023`, label at 2:5 on `comptime let`.

**Transfer of `Unit`:**

```text
function nothing() ~> Unit { }

function main() ~> I32 {
    comptime nothing();
    0
}
```

Semantic error `E0039`, label at 4:5 on `comptime nothing()`.

## Alternatives

- **Functions without `~>` and a return type** instead of a unit type. Shorter for `emit`, but the language design plans return type inference ([§9](../language/language-design-decisions.md#9-functions-calls-and-closures)), so an omitted return type would later have to mean "inferred" rather than "unit", and a body without a tail expression would still need a type. Rejected by the owner.
- **`Void` as the name of the type.** Familiar from C and C++, but there `void` is not a regular type with a value, while `Unit` is one in Backseat (it can be bound, returned and passed). Rejected by the owner.
- **`()` as the type and the value**, as in Rust. It would need `(` and `)` in type position and an empty-parentheses expression while parenthesized expressions and tuples are not supported, and would preempt a tuple syntax. Rejected by the owner, for the type and for a `()` literal.
- **`Unit` as both the type and the value** (as `Unit` in Kotlin). It would break the naming convention (values are lowercase, [§2.1](../language/language-design-decisions.md#21-core-spellings)) and make `Unit` resolve differently in type and value positions. Rejected by the owner.
- **No literal for the unit value**, with a body without a tail expression as the only way to produce it. Smaller, but `unit` lets a `Unit` function end with an explicit tail and lets compile-time code write the value. The owner chose a keyword literal.
- **A compile-time-only unit type** that cannot be used at runtime. It would make `emit` a compile-time-only function, a distinction that the language does not have (the same function runs at compile time and at runtime, roadmap Milestone 2). Rejected by the owner; `Unit` functions are lowered to LLVM.
- **`main` returning `Unit`** (exit status 0). Convenient, but decision 0006 fixes `main` to `I32` and its exit-status rule; the owner kept decision 0006 unchanged.
- **Transferring `Unit` values to runtime.** Harmless for the value itself, but it would allow effectful compile-time code in function bodies through `comptime emit();`, which the owner excluded for Milestone 3a. Rejected by the owner.
- **Bindings (`let` or `comptime let`) in a block.** Useful for longer compile-time code, but they need a decision on scoping across the statements of a block and on how a binding interacts with the block's transaction; helpers called by the block cover the reference programs. Rejected by the owner; adding them later is not breaking.
- **A block without a tail expression** (statements only). Smaller, but the contents of a block would follow a different rule than a body and than a later block in expression position. Rejected by the owner: a tail is allowed and discarded.
- **Requiring the tail of a block or an expression statement to have type `Unit`.** It would catch an ignored result, but would reject `answer();`, and `inject` or other intrinsics may return values that are often ignored. A must-use rule can come later with error handling.
- **A compile-time block as an expression node** (an `Expr::ComptimeBlock` inside a synthetic declaration). Closer to the language design, where `comptime { ... }` is an expression, but nothing in Milestone 3a uses its value, and a declaration node gives each block the identity and provenance that its transaction and its diagnostics need. The owner chose an unnamed declaration; an expression form can be added for blocks in bodies later.
- **Naming blocks by an ordinal** (`comptime#1`) instead of `comptime@L:C`. Stable when lines change elsewhere, but inconsistent with the evaluation units of decision 0010 §5 and less useful in diagnostics. The owner chose `comptime@L:C`.
- **`comptime let` in a block reported as nested `comptime` (`E0037`).** Accurate in the narrow sense, but after removing `comptime` the user meets the next error, a runtime `let`; reporting the missing feature directly is more helpful.
- **Empty statements allowed** (as in Rust, with a lint). They have no use and are easy to allow later; rejecting them keeps the formatter from having to decide what to do with them.
- **New diagnostic codes** for the errors of [§7](#7-diagnostics) (for example a code for bindings in a block). Every one of them has the same kind of fix as an existing code, and development §6.1 groups codes by cause.

## Consequences

- [#202](https://github.com/mgerhold/backseat/issues/202) adds the keyword `unit` to the lexer, the `comptime_block` declaration and its recovery to the structural parser, `block_contents`, expression statements and the `unit` literal to the expression stage, and the syntax diagnostics of [§7](#7-diagnostics).
- [#203](https://github.com/mgerhold/backseat/issues/203) adds the declaration node of a block with its ID and provenance, a file root of declarations in source order, expression statements and the unit literal, and the name `comptime@L:C` in the AST dump.
- [#207](https://github.com/mgerhold/backseat/issues/207) adds the built-in type `Unit` to name resolution, the typing rules of [§3](#3-statements-in-function-bodies) and [§4](#4-the-unit-type-and-the-unit-value), the unit type and value to BIR, the interpreter and LLVM lowering, and the semantic diagnostics of [§7](#7-diagnostics).
- [#204](https://github.com/mgerhold/backseat/issues/204) decides and implements the formatting rules of [§8](#8-formatting) as an amendment of decision 0008.
- [#199](https://github.com/mgerhold/backseat/issues/199) adds the token-sequence expression to the grammar of [§1](#grammar) and decides the order and visibility of blocks and whether `inject` can generate a block; [#200](https://github.com/mgerhold/backseat/issues/200) decides what running a block means.
- Decision 0009 is amended by this record for forms and the block grammar (§3), compile-time contexts (§5), transfer (§8) and diagnostics (§10); decision 0005 for keywords (§4), the built-in scope (§5), the grammar (§8), the body without a tail expression (§9) and the structural stage (§10). Their other rules stay valid. The language design record (§2.3, §14) links here.
- When `unit` moves to the standard library, blocks appear in expression position, bindings are allowed in blocks or functions may omit their return type, their decisions replace the provisional rules of this record; every such change only gives meaning to programs that are rejected today. Moving `unit` to the standard library is the exception: the unit value is then written `std::unit` or reached through the prelude, as the decision of that move specifies.
