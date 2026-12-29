# 0009 — Compile-time expressions and compile-time-only bindings in Milestone 2

## Status

*Accepted* (approved by the project owner, 2026-12-03). The owner gave preferences before drafting ([#124](https://github.com/mgerhold/backseat/issues/124), comment "Owner preferences"): some while planning Milestone 2 ([#118](https://github.com/mgerhold/backseat/issues/118)), the rest for this record, and accepted the remaining details as proposed. The column "Source" in the overview records where each answer came from.

Amended 2026-12-14 (by [decision 0013](0013-compile-time-blocks.md), [#198](https://github.com/mgerhold/backseat/issues/198), approved by the project owner 2026-12-15): compile-time blocks among the declarations, expression statements and the unit type of Milestone 3a. The block grammar of [§3](#3-forms-statements-and-the-block-grammar) gains expression statements and a separate grammar for the contents of a compile-time block, and the `;` message of `E0023` is removed; the token group of a compile-time block is a compile-time context ([§5](#5-nested-compile-time-code)); `Unit` values cannot be transferred to runtime ([§8](#8-values-and-transfer-to-runtime)); the diagnostics of [§10](#10-diagnostics) change as listed in [decision 0013 §7](0013-compile-time-blocks.md#7-diagnostics). The other rules of this record stay valid.

Amended 2026-12-15 (by [decision 0016](0016-token-sequences-and-inject.md), [#199](https://github.com/mgerhold/backseat/issues/199), approved by the project owner 2026-12-15): token sequences. The contents of a token-sequence literal belong to no context ([§5](#5-nested-compile-time-code)); a binding may hold a `TokenSequence`, which can't be transferred ([§8](#8-values-and-transfer-to-runtime)); and an evaluation in a function that a compile-time block's run calls is also performed during that run, while the program uses the results of the program constructed after all blocks ([§9](#9-evaluation)). The other rules of this record stay valid.

Rules marked **provisional** apply to Milestone 2 only. They are expected to be replaced or extended by the decisions of the features that need them, and must not be read as long-term language semantics. The other rules are intended to remain valid when the language grows.

Amended 2026-12-20 (by [decision 0017](0017-first-output-slice.md), [#241](https://github.com/mgerhold/backseat/issues/241), approved by the project owner 2026-12-20): parameters of Milestone 3a.1 are looked up after the bindings and before the functions, and a parameter used in a compile-time context is `E0054` ([§6](#6-scoping-and-name-resolution)). The other rules of this record stay valid.


Amended 2026-12-22 (by [decision 0019](0019-milestone-3b-plan.md), [#315](https://github.com/mgerhold/backseat/issues/315), approved by the project owner 2026-12-22): in a compile-time-only function (its signature involves `Type` or `TokenSequence`), `comptime` expressions and `comptime let` initializers are evaluated as part of each call ([§9](#9-evaluation)), and `E0038` is not reported ([§7](#7-runtime-use-of-a-compile-time-only-binding)), [decision 0019 §8](0019-milestone-3b-plan.md#8-factories); a call through a `comptime let` binding of a memoized factory is not `E0040` ([§8](#8-values-and-transfer-to-runtime), [decision 0019 §9](0019-milestone-3b-plan.md#9-sharing-memoize)). The other rules of this record stay valid.

Amended 2026-12-22 (by [decision 0022](0022-factories-and-identity.md), [#321](https://github.com/mgerhold/backseat/issues/321), approved by the project owner 2026-12-22): `E0039` is not reported in compile-time-only functions, where `comptime e` has the type of `e`, and `E0040` is not reported for a call through a binding whose type is a memoized factory `Memoize(F)`, which names the function ([§8](#8-values-and-transfer-to-runtime); [decision 0022 §1](0022-factories-and-identity.md#1-compile-time-only-functions), [§8](0022-factories-and-identity.md#8-memoize)); the `comptime` code of compile-time-only functions is evaluated per call and has no evaluation units ([§9](#9-evaluation)). The other rules of this record stay valid.

Amended 2026-12-29 (by [decision 0031](0031-milestone-4-plan.md), [#475](https://github.com/mgerhold/backseat/issues/475), *accepted* 2026-12-29): `=` is a run of symbol characters like any other, matched by its text where the grammar expects it; `comptime let x =-1;` lexes `=-` and is an error with the help "add a space", never silently an operator `=-`, which discharges the obligation in the [Consequences](#consequences) ([§2](#2-tokens--and-); [decision 0031 §2](0031-milestone-4-plan.md#2-tokenization)); grouping parentheses exist, and `comptime` stays the lowest-precedence prefix ([§4](#4-operand-of-comptime-and-core-syntax); [decision 0031 §3](0031-milestone-4-plan.md#3-built-in-expression-syntax)). The other rules of this record stay valid.

Amended 2026-12-29 (by [decision 0032](0032-operator-syntax.md), [#477](https://github.com/mgerhold/backseat/issues/477), *accepted* 2026-12-29): `=` is matched as a run of one character, and a longer run there (`=-`) is `E0021` (an unexpected token) with the help ``add a space: `= -` `` ([§2](#2-tokens--and-); [decision 0032 §2](0032-operator-syntax.md#2-runs-where-the-grammar-expects-text)); `comptime` may stand only at the start of an expression or an argument, or directly inside parentheses, and is never the operand of an operator: `x * comptime y` is `E0021` with the help to parenthesize it (owner Q6 on #477; [§4](#4-operand-of-comptime-and-core-syntax); [decision 0032 §10](0032-operator-syntax.md#10-comptime-and-operators)). The other rules of this record stay valid.

## Context

[Milestone 2](../architecture/roadmap.md#4-milestone-2--compile-time-execution) executes the same ordinary checked BIR function at compile time and at runtime. Its reference programs are:

```text
function answer() ~> I32 {
    42
}

function main() ~> I32 {
    comptime answer()
}
```

```text
function answer() ~> I32 {
    42
}

function main() ~> I32 {
    comptime let value = answer();
    comptime value
}
```

Both must produce the same exit status as `examples/answer.bs` (42), with the constant in the runtime body instead of a call of `answer`, and direct runtime access to a compile-time-only binding must be rejected.

The [language design record §14](../language/language-design-decisions.md#14-compile-time-execution-and-runtime-boundary) decides the direction:

- `comptime { ... }` is an expression as well as an execution context; a standalone `comptime` expression evaluates at compile time, also within a runtime function.
- `comptime let` declares a compile-time-only binding, available to subsequent compile-time code within lexical scope.
- Ordinary runtime code cannot directly access a compile-time-only binding; values cross the boundary through an explicit `comptime` expression, and only values suitable for transfer may cross.
- Nested lexical `comptime` blocks are forbidden.
- Compile-time execution may call ordinary functions where their effects and permissions permit it; the compiler does not execute functions merely because an expression happens to be constant.

§2.1 lists the spellings `comptime { ... }`, `comptime expression` and `comptime let`; all its snippets are illustrative.

[Decision 0005](0005-milestone-1-grammar.md) (the Milestone 1 subset) reserves only `function` (§4), lexes every other symbol character, including `;` and `=`, as a single-character `Punct` token (§7), allows at most one expression in a body, has no statements or separators and rejects `;` with a dedicated message (§8), and rejects nested blocks. The fixture `tests/codegen/keyword-like-names` declares and calls a function named `let`. The architecture plans each `comptime { … }` block as an AST transaction ([architecture §7](../architecture/architecture.md#7-ast-storage-and-transactions)), which arrives in Milestone 3. The mechanism of evaluation (the interpreter, the host interface, how results enter the BIR, cycle detection) is decided in [#128](https://github.com/mgerhold/backseat/issues/128); budgets and cancellation in [#129](https://github.com/mgerhold/backseat/issues/129).

Guiding principle, as in decision 0005: **accept the smallest set of programs that runs the reference programs and the roadmap's negative case, and reject everything else.** A form rejected now can be given a meaning later without breaking any program that compiles today.

## Decision

### Overview

| # | Question | Rule | Source |
| --- | --- | --- | --- |
| 1 | Keywords | `comptime` and `let` become keywords; nothing else | proposed |
| 2 | Tokens | `;` becomes the `Semicolon` token; `=` stays a `Punct` | owner (before drafting) |
| 3 | Forms | `comptime <expression>` and the statement `comptime let <name> = <expression>;` only; `comptime { … }`, runtime `let`, expression statements and type annotations are rejected | owner (planning: forms, `;`; before drafting: no annotation), proposed (details) |
| 4 | Operand of `comptime` | the whole expression to its right (lowest-precedence prefix); core syntax, not in the operator environment | owner (before drafting) |
| 5 | Nesting | `comptime` inside a compile-time context is an error; calling a function that contains `comptime` is not nesting | language design record (rule), owner (planning: callees), proposed (details) |
| 6 | Scoping | a binding is visible after its statement to the end of the body; Rust-style shadowing, also in the same body | owner (before drafting: shadowing), proposed (details) |
| 7 | Runtime use of a binding | an error, with a help suggesting `comptime <name>` | language design record (rule), proposed (diagnostic) |
| 8 | Values and transfer | a binding may hold any value; only `I32` is transferred to runtime; calling through a binding is not supported yet | owner (planning: `I32`; before drafting: any value) |
| 9 | Evaluation | every compile-time expression and initializer is evaluated once per compilation, in source order within a body, also when unused | owner (planning), proposed (details) |
| 10 | Diagnostics | `E0037`–`E0040` and two new `E0023` messages | proposed |
| 11 | Formatting | basic rules here; details and the amendment of decision 0008 in [#127](https://github.com/mgerhold/backseat/issues/127) | proposed |

### 1. Keywords

- `comptime` and `let` become **keywords** (tokens `ComptimeKw` and `LetKw`), in addition to `function`. As in [decision 0005 §4](0005-milestone-1-grammar.md#4-keywords), a token is a keyword only if its whole text is the keyword: `comptimes` and `let_` are identifiers.
- No other spelling of [language design record §2.1](../language/language-design-decisions.md#21-core-spellings) is reserved; `mutable` in particular stays an identifier until mutable bindings exist. Each keyword is still reserved together with the feature that uses it (decision 0005 §4).
- `let` is reserved although runtime `let` is not supported yet ([§3](#3-forms-statements-and-the-block-grammar)): the parser needs it after `comptime`, and a lone `let` gets a dedicated "not supported yet" diagnostic rather than resolving as a name.
- **Breaking change:** a function named `comptime` or `let` no longer compiles, as decision 0005 §4 anticipated. The fixture `tests/codegen/keyword-like-names` is changed to a name that is still not reserved (for example `mutable`), so that it keeps testing that reserved-looking words are ordinary names.

### 2. Tokens: `;` and `=`

- `;` becomes a dedicated token **`Semicolon`**, like `,`: it is fixed core punctuation that the parser needs, and it is never part of an operator. It is no longer a `Punct`.
- `=` **stays a single-character `Punct` token**. The parser accepts a `Punct` whose text is `=` at the one position where the grammar expects it (the `=` of a `comptime let`). Symbol characters that can form user-defined operators (`==`, `<=`, `=>`, `+=`) therefore stay uniform `Punct` tokens, as decision 0005 §7 intends for the operator tokenization of Milestone 4.
- No other token changes; `:` in particular stays a `Punct`.
- *Milestone 4* (accepted 2026-12-29, [decision 0031 §2](0031-milestone-4-plan.md#2-tokenization)): symbol characters form maximal runs (owner Q13 on #475), so `==`, `<=` and `+=` are one token each; `=` and `:` are runs of one character, still matched by their text. `comptime let x =-1;` lexes `=-` and is diagnosed with the help "add a space".

### 3. Forms, statements and the block grammar

The structural grammar (stage 1) is unchanged: a body is still an unresolved token group. The expression grammar (stage 3) of [decision 0005 §8](0005-milestone-1-grammar.md#syntax) becomes:

```ebnf
(* Expression grammar: stage 3, applied to each token_group *)
block_contents = { statement } , [ expression ] ;           (* statements, then the tail expression *)
statement      = comptime_let ;
comptime_let   = "comptime" , "let" , IDENT , "=" , expression , ";" ;
expression     = comptime_expr | postfix_expr ;
comptime_expr  = "comptime" , expression ;
postfix_expr   = primary , { call_suffix } ;
primary        = INT | IDENT ;
call_suffix    = "(" , [ arguments ] , ")" ;
arguments      = expression , { "," , expression } , [ "," ] ;
```

`"="` is a `Punct` token with the text `=`, `";"` the `Semicolon` token. The grammar admits nested `comptime` (`comptime comptime x`); [§5](#5-nested-compile-time-code) rejects it as a constraint checked by the parser.

- **Statements** stand before the tail expression of a function body; a body may consist of statements only (`{ comptime let x = 1; }`), which in a function returning `I32` is the missing tail expression error `E0013` ([decision 0005 §9](0005-milestone-1-grammar.md#9-body-without-a-tail-expression)). The only statement is `comptime let` (provisional). `comptime` followed by `let` starts a statement; `comptime` followed by anything else starts an expression.
- **`;` terminates** a `comptime let`; it is not a separator between arbitrary items. The last expression of a body is its value, as in Milestone 1. Every other `;` (after the tail expression, as in `{ 42; }`, after an expression followed by further items, alone, or inside an argument list) is reported exactly as in Milestone 1 (`E0023`, "`;` is not supported yet; the last expression of a body is its value"); expression statements are not part of the subset.
- **No type annotation:** the type of a binding is always inferred from its initializer. `comptime let x: I32 = 1;` reports "expected `=`, found `:`" (`E0021`). An optional annotation can be added later without breaking programs, together with the type-expression grammar of later milestones.
- **Not supported yet** (`E0023`, provisional): a **runtime `let`** (`let` not preceded by `comptime`, anywhere in a body) and a **compile-time block** (`comptime` followed by `{`). Both get dedicated messages ([§10](#10-diagnostics)). The language design defines both forms; they are introduced with runtime variables and with AST transactions (Milestone 3).
- **Recovery** follows [decision 0005 §10](0005-milestone-1-grammar.md#10-stage-split-and-core-operator-environment): only the first problem of a body is reported, and expected-token messages name the token found. A malformed `comptime let` reports the missing part: "expected a name, found `=`", "expected `=`, found `42`", "expected an expression, found `;`", "expected `;`, found `comptime`". At the end of a body, the token found is the closing `}`. The expression nesting depth limit counts a `comptime` expression as one level.

### 4. Operand of `comptime` and core syntax

- `comptime` is a **prefix with the lowest precedence**: its operand is the whole expression to its right, up to the next token that cannot continue an expression (`,`, `)`, `;`, `}`). `comptime answer()` evaluates the call `answer()` at compile time, and `comptime f()()` evaluates `f()()`. Once library-defined operators exist (Milestone 4), `comptime a + b` will evaluate `a + b`, as Zig's `comptime` does. There is no way to apply `comptime` to the callee of a call alone while parenthesized expressions are not supported.
  *Milestone 4* (accepted 2026-12-29, [decision 0031 §3](0031-milestone-4-plan.md#3-built-in-expression-syntax)): grouping parentheses are built-in syntax (owner Q12 on #475); `comptime` stays the lowest-precedence prefix, and a library operator still never takes a `comptime` expression apart.
- A `comptime` expression may appear wherever an expression may appear in a body: as the tail expression, and as a call argument (`f(comptime g())`, which parses and is rejected for the argument count while functions have no parameters). Inside a compile-time context it is rejected ([§5](#5-nested-compile-time-code)).
- `comptime` is **core syntax**, parsed by the expression stage as a keyword construct. It is **not an entry of the operator environment**: compile-time evaluation is an irreducible core construct ([language design record §2.1](../language/language-design-decisions.md#21-core-spellings)), the formatter must recognize it without any library, and the core environment of [decision 0005 §10](0005-milestone-1-grammar.md#10-stage-split-and-core-operator-environment) still contains only the call. Because `comptime` binds more loosely than any operator, a library operator can never take a `comptime` expression apart.

### 5. Nested compile-time code

- A **compile-time context** is the operand of a `comptime` expression or the initializer of a `comptime let`. Every other position in a body is a runtime context.
- The keyword `comptime` inside a compile-time context is an error (`E0037`, "nested `comptime` is not allowed"), reported by the parser. This covers `comptime comptime x`, `comptime f(comptime g())` and `comptime let x = comptime f();`. In a compile-time context, `comptime` is redundant: everything there is already evaluated at compile time. `comptime let` cannot occur inside an expression at all; there it is an unexpected token. Recovery parses the inner operand as if the inner `comptime` were absent.
- **Calling a function that contains `comptime` expressions is not nesting** (owner): the rule is lexical. A function's `comptime` expressions are part of that function's own analysis and are evaluated when that function is checked, independently of whether and where the function is called; their results are the same for every caller. How a compile-time call obtains the callee's checked BIR, and how a cycle such as `function f() ~> I32 { comptime f() }` is detected and reported, is decided in [#128](https://github.com/mgerhold/backseat/issues/128).
- *Milestone 3a:* [decision 0016](0016-token-sequences-and-inject.md) §1: the contents of a token-sequence literal are unparsed tokens and belong to no context; a `comptime` among them is not nested.

### 6. Scoping and name resolution

- A `comptime let` **introduces a binding** whose scope extends from the statement after it to the end of the body, that is, over the following statements and the tail expression. Its own initializer does not see it: in `comptime let x = x;` the initializer's `x` is an earlier binding or a function named `x`.
- **Lookup order** (extending [decision 0005 §5](0005-milestone-1-grammar.md#5-i32)): a name in a body is looked up first among the bindings in scope, the most recent first, then among the functions of the file, then in the built-in scope. Return types are outside every body, so bindings never affect them, and bodies contain no type positions in Milestone 2.
- *Milestone 3a.1:* [decision 0017 §2](0017-first-output-slice.md#2-function-parameters): parameters are looked up after the bindings in scope and before the functions of the file. A parameter used in a compile-time context is `E0054`, since it has no value at compile time.
- **Shadowing** (owner, Rust-style): a binding may shadow a function, a built-in name and any earlier binding, including one of the same name in the same body. `comptime let answer = answer();` is valid: the initializer calls the function, and after the statement `answer` denotes the binding. `comptime let x = 1; comptime let x = 2;` is valid, and `comptime x` then transfers 2.
- The naming convention is still not enforced ([decision 0005 §3](0005-milestone-1-grammar.md#3-identifiers)): `comptime let I32 = 1;` is valid and shadows the built-in name inside the body only.
- **Unused bindings** are valid and produce no warning (a later lint may report them). They are still evaluated ([§9](#9-evaluation)).

### 7. Runtime use of a compile-time-only binding

- A name in a **runtime context** that resolves to a binding is an error (`E0038`): "`value` is a compile-time-only binding and cannot be used at runtime", with the primary label on the name, a secondary label on the binding's name in its `comptime let`, and the help "transfer its value to runtime with `comptime value`". The name has the error type, so nothing else is reported for it.
- In a compile-time context, bindings and functions can both be used: `comptime let y = x;` reads an earlier binding, and `comptime f(x)` passes it (once functions have parameters).

### 8. Values and transfer to runtime

- A compile-time expression and a binding have the type of their operand or initializer: `I32`, the function type of a bare function name, or the error type after an already reported error. Since there is no type annotation, the binding's type is the initializer's type.
- **A binding may hold any value** (owner): `comptime let f = answer;` binds the function reference. Compile-time-only bindings are meant to hold values that cannot exist at runtime; Milestone 2 has no such type yet, but the rule does not need to change when types or reflection handles become values.
- A `comptime` expression **in a runtime context is a transfer**: its value is computed at compile time and used at runtime. **Only `I32` values can be transferred** (provisional; the eligibility contract of the language design is decided later). A transfer of any other type is an error (`E0039`): "cannot transfer a value of type function `answer` to runtime", with the primary label on the whole `comptime` expression and the note "only values of type `I32` can be transferred to runtime". The expression then has the error type, so a return type mismatch is not reported in addition, and it is not evaluated.
- **Calling a function through a binding** (`comptime let f = answer; comptime f()`) is **not supported yet** (`E0040`): "calling a function through the compile-time binding `f` is not supported yet", labeled on the callee. BIR has only direct calls of constant functions ([architecture §3.3](../architecture/architecture.md#milestone-1-bir-subset)); indirect calls come with function values. Calling a binding of type `I32` is the existing "not callable" error `E0011`.
- *Milestone 3a:* [decision 0016](0016-token-sequences-and-inject.md) §2: a binding may hold a value of the compile-time-only type `TokenSequence`; a transfer of one is `E0039`.

### 9. Evaluation

- An **evaluation** is either a transfer (a `comptime` expression in a runtime context) or the initializer of a `comptime let`. Every evaluation in every function of the file is performed **exactly once per compilation of the file**, by semantic analysis, so `check` evaluates as well as `build` and `dump`. It is performed also when the binding is unused and when the function containing it is never called; the compiler does not decide by reachability whether compile-time code runs.
- **Order:** within a body, evaluations happen in source order, and an initializer sees the values of the bindings before it. The order across functions is not specified by the language; the implementation chooses a deterministic order, which cannot be observed while compile-time code has no effects. Functions called at compile time run with the semantics of their checked BIR, the same that native code generation lowers.
- **Errors:** an evaluation is not performed if it, or a function it calls, has an error that is already reported (no cascade). A failed evaluation (for example an exhausted budget, [#129](https://github.com/mgerhold/backseat/issues/129)) is an error of the program, located at the evaluation's compile-time expression or initializer; the program then has no BIR and is not built.
- **Result:** the value of a transfer is the value computed at compile time; the runtime program contains that value, not the computation ([#128](https://github.com/mgerhold/backseat/issues/128) decides how). A `comptime let` leaves nothing in the runtime program. The exit status rule of [decision 0006 §1](0006-entry-point-and-linking.md#1-entry-point-and-exit-status) is unchanged.
- *Milestone 3a:* [decision 0016](0016-token-sequences-and-inject.md) §8: evaluations are performed in the program constructed after all compile-time blocks ([decision 0014](0014-transactions-and-compile-time-blocks.md) §3). An evaluation in a function that a block's run calls is also performed during that run, in the transaction's state, and its result is discarded at the end of the transaction. "Exactly once per compilation" holds for the constructed program, whose results the program uses.

### 10. Diagnostics

New codes continue the sequence of [development §6.1](../architecture/development.md#61-diagnostic-codes); they are assigned here so that the implementing tasks use them consistently. Every new diagnostic has a primary label text ([#115](https://github.com/mgerhold/backseat/issues/115)). Message texts are initial wordings that the implementation may refine; the code, the stage and the primary label position are what this record decides.

| Code | Stage | Problem | Message | Primary label | Secondary label, note, help |
| --- | --- | --- | --- | --- | --- |
| `E0037` | syntax ([#125](https://github.com/mgerhold/backseat/issues/125)) | `comptime` inside a compile-time context | ``nested `comptime` is not allowed`` | the inner `comptime`: "already in a compile-time context" | the outer `comptime`: "compile-time context starts here" |
| `E0038` | semantic ([#133](https://github.com/mgerhold/backseat/issues/133)) | binding used in a runtime context | `` `value` is a compile-time-only binding and cannot be used at runtime`` | the name: "used at runtime here" | the binding's name: "bound at compile time here"; help: ``transfer its value to runtime with `comptime value` `` |
| `E0039` | semantic ([#133](https://github.com/mgerhold/backseat/issues/133)) | transfer of a value that is not `I32` | ``cannot transfer a value of type function `answer` to runtime`` | the `comptime` expression: "evaluated at compile time" | note: ``only values of type `I32` can be transferred to runtime`` |
| `E0040` | semantic ([#133](https://github.com/mgerhold/backseat/issues/133)) | call through a binding | ``calling a function through the compile-time binding `f` is not supported yet`` | the callee: "a binding of function `answer`" | |
| `E0023` | syntax ([#125](https://github.com/mgerhold/backseat/issues/125)) | runtime `let` | ``runtime `let` bindings are not supported yet`` | `let`: "not supported yet" | help: ``use `comptime let` for a compile-time-only binding`` |
| `E0023` | syntax ([#125](https://github.com/mgerhold/backseat/issues/125)) | compile-time block | `compile-time blocks are not supported yet` | the `{` after `comptime`: "not supported yet" | help: ``use `comptime <expression>` `` |
| `E0021` | syntax ([#125](https://github.com/mgerhold/backseat/issues/125)) | malformed `comptime let` | "expected a name / `=` / an expression / `;`, found …" ([§3](#3-forms-statements-and-the-block-grammar)) | the token found | |

The `;` diagnostics of Milestone 1 keep their code `E0023` and message. Evaluation failures (budgets, cycles) get their codes from the decisions of [#128](https://github.com/mgerhold/backseat/issues/128) and [#129](https://github.com/mgerhold/backseat/issues/129), continuing after `E0040`.

### 11. Formatting

Basic rules, which [#127](https://github.com/mgerhold/backseat/issues/127) refines and records as an amendment of [decision 0008](0008-formatting-rules.md):

- `comptime` is followed by exactly one space and its operand: `comptime answer()`.
- A statement is written `comptime let name = initializer;`: one space after `comptime`, after `let`, and on both sides of `=`, and `;` directly after the initializer.
- Each statement stands on its own line at the body's indentation; the tail expression follows on its own line. A body with statements is always multi-line, like a body with a tail expression ([decision 0008 §4](0008-formatting-rules.md#4-function-declarations-and-bodies)).
- Blank lines between statements and between the last statement and the tail expression are kept as at most one, like blank lines next to comments in a body ([decision 0008 §3](0008-formatting-rules.md#3-blank-lines)); none directly after `{` or before `}`.

### Examples

The first reference program is derived as in decision 0005, except that the tail expression of `main` is a `comptime_expr` whose operand is the `postfix_expr` `answer()`. In the second, the token group of `main` is one `comptime_let` (name `value`, initializer `answer()`) followed by the tail expression `comptime value`, a transfer of the binding's `I32` value. Both evaluate `answer()` once at compile time, and both runtime bodies of `main` return the constant 42.

Shadowing a function with a binding of its result:

```text
function answer() ~> I32 {
    42
}

function main() ~> I32 {
    comptime let answer = answer();
    comptime answer
}
```

Valid; exits with 42.

**Runtime use of a binding** (the roadmap's negative case):

```text
function answer() ~> I32 {
    42
}

function main() ~> I32 {
    comptime let value = answer();
    value
}
```

Semantic error `E0038`, primary label at 7:5 on `value`, secondary label at 6:18 on the binding's name, help "transfer its value to runtime with `comptime value`".

**Nested `comptime`** (with `answer` as above):

```text
function main() ~> I32 {
    comptime let value = comptime answer();
    comptime value
}
```

Syntax error `E0037`, primary label at 2:26 on the inner `comptime`, secondary label at 2:5 on the `comptime` of the statement.

**Transfer of a function reference:**

```text
function answer() ~> I32 {
    42
}

function main() ~> I32 {
    comptime answer
}
```

Semantic error `E0039`, primary label at 6:5 on `comptime answer`; no return type mismatch is reported.

**Call through a binding:**

```text
function answer() ~> I32 {
    42
}

function main() ~> I32 {
    comptime let f = answer;
    comptime f()
}
```

Semantic error `E0040`, primary label at 7:14 on `f`.

**Runtime `let`** (`let value = 42;` at 2:5) reports `E0023` on `let`; **a compile-time block** (`comptime { answer() }` at 2:5) reports `E0023` on the `{` at 2:14; **a missing `;`** in

```text
function main() ~> I32 {
    comptime let value = answer()
    comptime value
}
```

reports `E0021` "expected `;`, found `comptime`" at 3:5.

## Alternatives

- **Support `comptime { … }` now.** The language design defines it, but it needs nested blocks and statements inside expressions, and each block is an AST transaction in the architecture (Milestone 3). Rejected by the owner for Milestone 2; rejecting it now keeps every later meaning possible.
- **Runtime `let` together with `comptime let`.** Symmetric, but runtime variables need locals in BIR, initialization rules and later ownership semantics, none of which Milestone 2 needs. Rejected by the owner.
- **Newline-separated statements** instead of `;`. Shorter, but it would make line terminators syntactically significant, which decision 0005 §2 avoided. The owner chose `;`.
- **`;` as a separator between all body items** (as in languages where `{ a; b }` sequences expressions). Expression statements have no use without effects, and `{ 42; }` would need a meaning (a unit value) that is not decided. Only the terminator of `comptime let` is defined.
- **`comptime` with unary-prefix precedence** (`comptime a + b` as `(comptime a) + b`). Familiar from unary minus, but then the extent of compile-time evaluation depends on the precedence of library operators, which are not known before Milestone 4. The lowest precedence makes `comptime` cover exactly what follows it, as in Zig. Rejected by the owner.
- **Leaving the interaction with binary operators open.** Possible, since Milestone 2 has only calls, but the formatter and the parser would then need to be revisited in Milestone 4. The owner decided now.
- **`comptime` as an entry of the operator environment.** It would let libraries redefine or remove compile-time evaluation and make the formatter depend on library configuration for a core construct.
- **No shadowing, or no redefinition in the same body.** More conservative, but forbidding shadowing of functions would make an imported name (later) break unrelated bodies, and rebinding the same name is a common, readable way to refine a compile-time value step by step. The owner chose Rust-style shadowing.
- **Only `I32` bindings.** Simpler, but it would make `comptime let` a mere constant declaration and need relaxing as soon as types or reflection handles become values. The owner chose to allow any value and restrict only the transfer.
- **Optional type annotations.** They would need `:` as a token, the type-expression grammar inside bodies and a mismatch diagnostic now. Rejected by the owner; adding them later is not breaking.
- **`=` as a dedicated token.** Simpler for the parser, but Milestone 4 would have to combine `Eq` with `Punct` tokens into operators such as `==` and `<=`. **Both `;` and `=` as `Punct` matched by text.** No lexer change, but `;` is fixed core punctuation like `,`. The owner chose a dedicated `Semicolon` and a `Punct` `=`.
- **Reserving `let` only after `comptime` (a contextual keyword).** It would keep `let` usable as a function name, but a lone `let` would then resolve as a name and produce confusing errors once runtime `let` is written; decision 0005 §4 reserves words with their features.
- **Evaluating only reachable or used compile-time code.** It would make `check` results depend on call graphs and hide errors in unused functions; the language design treats compile-time execution as part of semantic analysis of every declaration.
- **Reusing `E0023` ("not supported yet") for nested `comptime`.** Nesting is forbidden by the language design, not merely not implemented, so it gets its own code; the "not supported yet" forms keep `E0023`, grouped by cause as decided in [#116](https://github.com/mgerhold/backseat/issues/116).

## Consequences

- [#125](https://github.com/mgerhold/backseat/issues/125) adds the keywords and the `Semicolon` token to the lexer, the statement grammar, `comptime` expressions, `E0037` and the `E0023`/`E0021` messages of [§10](#10-diagnostics) to the parser, and changes the fixture `keyword-like-names`. The dedicated `;` message of decision 0005 §8 now applies to `Semicolon` tokens outside a `comptime let`.
- [#126](https://github.com/mgerhold/backseat/issues/126) adds AST nodes for the statement, the binding and the compile-time expression; a body holds statements and an optional tail expression.
- [#133](https://github.com/mgerhold/backseat/issues/133) implements the scopes, shadowing, compile-time contexts and `E0038`–`E0040`; [#134](https://github.com/mgerhold/backseat/issues/134) implements [§9](#9-evaluation) with the mechanism of [#128](https://github.com/mgerhold/backseat/issues/128).
- [#127](https://github.com/mgerhold/backseat/issues/127) implements and records the formatting rules of [§11](#11-formatting).
- Decision 0005 is amended by this record for keywords (§4), punctuation (§7) and the expression grammar (§8); its other rules stay valid. The language design record (§2.3, §14) links here.
- Milestone 4 must tokenize user-defined operators so that the `=` of a `comptime let` stays a lone `Punct` (for example, `comptime let x =- 1` must not silently become an operator `=-`); the operator tokenization decision of Milestone 4 has to address it.
  *Milestone 4* (accepted 2026-12-29, [decision 0031 §2](0031-milestone-4-plan.md#2-tokenization)): discharged: with maximal runs, `=-` is one token, and the parser reports it with the help "add a space" instead of reading it as `=` or as an operator `=-` (owner Q13 on #475).
- When `comptime { … }`, runtime `let`, type annotations, transferable types beyond `I32` or indirect calls are introduced, their decisions replace the provisional rules of [§3](#3-forms-statements-and-the-block-grammar) and [§8](#8-values-and-transfer-to-runtime); every such change only gives meaning to programs that are rejected today.
