# 0017 — First output: function parameters and extern C functions (Milestone 3a.1)

## Status

*Accepted* (approved by the project owner, 2026-12-20, [#241](https://github.com/mgerhold/backseat/issues/241)). The project owner decided to add the slice on 2026-12-20 and answered the questions of this record before drafting ([#241](https://github.com/mgerhold/backseat/issues/241), comments "Owner preferences (planning, rounds 1–2, 2026-12-20)" and "Owner preferences (planning, round 3, 2026-12-20)"; the answers are numbered 1–11 there). In the review of PR [#242](https://github.com/mgerhold/backseat/pull/242) (#241, comment "Owner preferences (review of PR #242, 2026-12-20)"), the owner kept the roadmap section §5.1.1 (A), allowed injected extern declarations (B), required a `;` after an unsafe block used as a statement, provisionally (C), and accepted all other proposed details. The column "Source" in the overview records where each answer came from: "owner (n)" is answer n on #241, "owner (review)" a decision of the review; rules marked "proposed" were proposed by this record and accepted by the owner with it.

This record amends the roadmap (§1 and §5, a new section [§5.1.1](../architecture/roadmap.md#511-milestone-3a1--first-output)), [decision 0002](0002-test-fixture-conventions.md) (the differential check §4), [decision 0005](0005-milestone-1-grammar.md) (keywords §4, punctuation §7, the grammar §8, the structural stage §10), [decision 0006](0006-entry-point-and-linking.md) (signatures §2, symbols and linkage §3, calling convention §4), [decision 0008](0008-formatting-rules.md) (blank lines §3, declarations §4, calls and width §6), [decision 0009](0009-compile-time-expressions.md) (lookup §6), [decision 0010](0010-interpreter-and-host-interface.md) (execution §3, host refusals §4, program errors §8, differential execution §9) and [decision 0013](0013-compile-time-blocks.md) (rejected forms §5); see [§12](#12-amendments).

Amended 2026-12-22 (by [decision 0019](0019-milestone-3b-plan.md), [#315](https://github.com/mgerhold/backseat/issues/315), approved by the project owner 2026-12-22): `E0054` is not reported for parameters of compile-time-only functions, whose signature involves `Type` or `TokenSequence` ([§2](#2-function-parameters), [§11](#11-diagnostics), [decision 0019 §8](0019-milestone-3b-plan.md#8-factories)). The other rules of this record stay valid.

Rules marked **provisional** apply until the feature that replaces them is decided (a C type system, user-defined unsafe functions, block scopes, a standard library). They must not be read as long-term language semantics.

Amended 2026-12-22 (by [decision 0022](0022-factories-and-identity.md), [#321](https://github.com/mgerhold/backseat/issues/321), approved by the project owner 2026-12-22): the parameters of a compile-time-only function are also visible in the field types and headers of anonymous classes in its body, and invisible in the bodies of their static functions (`E0005`) ([§2](#2-function-parameters); [decision 0022 §4](0022-factories-and-identity.md#4-what-the-members-of-an-anonymous-class-see)). The other rules of this record stay valid.

Amended 2026-12-29 (by [decision 0032](0032-operator-syntax.md), [#477](https://github.com/mgerhold/backseat/issues/477), *accepted* 2026-12-29): the `:` of a parameter is a run of one character, matched by its text; a longer run there (`x:-I32`) is `E0021` (an unexpected token) with the help ``add a space: `: -` `` ([§2](#2-function-parameters); [decision 0032 §2](0032-operator-syntax.md#2-runs-where-the-grammar-expects-text)). The other rules of this record stay valid.

Amended 2026-12-30 (owner, [#510](https://github.com/mgerhold/backseat/issues/510)): an unsafe block is a primary ([decision 0032](0032-operator-syntax.md), Grammar) and takes call and path suffixes; a call of it calls the block's value, and the call itself needs an unsafe context to call an extern function ([§5](#5-unsafe-blocks)). The other rules of this record stay valid.

## Context

Today a Backseat program can only report a result through its exit status (`main ~> I32`). Executables are already linked against glibc: decision 0006 links through `clang` with the C runtime and `-lc`. But the language has no way to call a C function, and runtime I/O appears in the roadmap only in Milestone 6 ("runtime integration", "broader standard library"). The language design record lists ABI, linker and interop rules as open ([§25.2](../language/language-design-decisions.md#252-syntax-or-library-api-details-that-can-be-refined-during-development)).

The owner decided (2026-12-20, #241) to add a small slice right after Milestone 3a that makes the first visible program possible: a native executable that prints text through a C library function. It needs two features that the language does not have yet:

- **Function parameters.** Decision 0005 §8 rejects every token between `(` and `)` of a declaration ("parameters are not supported yet", `E0023`). The rest of the pipeline is prepared: call arguments are parsed and checked for arity (`E0010`), BIR locals `%1`–`%n` are the parameters ([architecture §3.3](../architecture/architecture.md#milestone-1-bir-subset)), the interpreter's frames have their slots (decision 0010 §3), LLVM lowering already erases `Unit` parameters, and decision 0016 §2 defines a function as compile-time-only "once functions have parameters" if a parameter has type `TokenSequence`.
- **Declarations of C functions** with `I32` and `Unit` signatures, so that `putchar` can be called. Calling foreign code is unsafe in the language design: "calling an `unsafe function` requires an `unsafe` context" ([language design record §21.2](../language/language-design-decisions.md#212-unsafe-pointers)).

The compile-time interpreter has no path to host resources other than the host interface (roadmap criterion 11, [decision 0015 §7](0015-capability-gate.md#7-no-other-path-to-host-resources)), so a C function can never be called at compile time. Every fixture that runs natively is also interpreted (differential execution, decision 0010 §9), which a program that prints cannot pass.

**Out of scope** (owner, #241): strings, pointers, C types other than `int` and `void`, variadic functions (`printf`), character literals (owner 11), a standard library or prelude, C header import, user-defined `unsafe function` (owner 5), output at compile time ([Alternatives](#alternatives)), and the implementation.

Guiding principle, as in decisions 0005, 0009 and 0013: **accept the smallest set of programs that runs the reference program and the slice's negative cases, and reject everything else.** A form rejected now can be given a meaning later without breaking any program that compiles today.

## Decision

### Overview

| # | Question | Rule | Source |
| --- | --- | --- | --- |
| 1 | Roadmap | a new slice "Milestone 3a.1 — First output" after 3a, as roadmap §5.1.1; 3b and 3c keep their names and section numbers | owner (1; review: section number), proposed (deliverables, criteria) |
| 2 | Parameters | `name: Type`, comma-separated, trailing comma allowed; every built-in type; a `TokenSequence` parameter makes the function compile-time-only; parameters are immutable runtime values, and using one in a compile-time context is an error | owner (2), proposed (lookup, duplicates, codes) |
| 3 | Extern declarations | `unsafe extern function name(params) ~> Type;` without a body, only among the declarations; the C ABI is implied; `extern` without `unsafe` is an error | owner (3, 5, 7; review: injection), proposed (signature types, recovery) |
| 4 | Unsafe calls | extern functions are unsafe; a call of one needs an unsafe context; user-defined unsafe functions are not part of the slice | owner (4, 5), proposed (what counts as the context) |
| 5 | `unsafe` blocks | `unsafe { … }` is an expression with statements and an optional tail, like a body; its value is the tail, or `unit`; allowed wherever an expression is | owner (6; review: `;` after it as a statement), proposed (no bindings) |
| 6 | Symbols and linkage | the extern name is the C symbol verbatim; one namespace with the other functions; `extern function main` is rejected; Backseat functions keep internal linkage | owner (7), proposed (code of the `main` error) |
| 7 | Compile time | an extern call at compile time is detected during evaluation: the host refuses it, and `E0050` carries the call chain | owner (8), proposed (refusal type, labels) |
| 8 | Testing | fixtures check `stdout` with the existing key; a differential run that stops at an extern call is not applicable, and only the native result is checked | owner (9), proposed (harness types) |
| 9 | Formatting | one blank line between any two declarations, also consecutive extern declarations; parameter lists like call arguments; `unsafe { … }` like a body; recorded as an amendment of decision 0008 | owner (10, assumed rules), proposed (details) |
| 10 | Tooling | dumps of every stage show the new syntax; extern declarations are document symbols; no hover in this slice | proposed |
| 11 | Diagnostics | new codes `E0050` (owner), `E0051`–`E0054` (proposed); new messages of `E0002`, `E0004`, `E0010`, `E0012`, `E0021`, `E0023`, `E0048` | owner (8: `E0050`), proposed (rest) |
| 12 | Amendments | the roadmap and decisions 0002, 0005, 0006, 0008, 0009, 0010 and 0013 | proposed |

### 1. Roadmap placement

- **Name and position** (owner 1): "Milestone 3a.1 — First output", inserted after Milestone 3a. Milestones 3b and 3c keep their names.
- **Section** (owner, review A): the slice becomes roadmap **§5.1.1**, directly after the content of §5.1 (3a) and before §5.2 (3b). The number mirrors the name (3a → §5.1, 3a.1 → §5.1.1), and §5.2 and §5.3 keep their numbers, so every existing link and reference to 3b and 3c stays valid (owner 1: "References to 3b/3c stay unchanged"). The slice is not metaprogramming; the note at the start of §5 says so and names this record.
- **§1** gets a row "3a.1 | First output | Calls into C and the runtime/compile-time boundary for external code" between 3a and 3b.
- **Deliverables, reference program, acceptance criteria and exclusions** are in the new roadmap section. The criteria (proposed):
  1. The reference program builds, prints `Hi` and a line feed, and exits with status 0 on x86-64 Linux; a fixture checks its standard output.
  2. Functions with parameters are called at runtime and at compile time with the same results (differential tests); wrong argument counts and types, duplicate parameters and a parameter used in a compile-time context produce diagnostics.
  3. An extern declaration without `unsafe` and a call of an extern function outside an unsafe context are rejected.
  4. A call of an extern function at compile time is rejected with a diagnostic that shows the call chain; the interpreter still has no path to host resources other than the host interface.
  5. Differential execution treats a program whose interpretation stops at an extern call as not applicable and checks its native result.
  6. The formatter, the dumps and the language server's document symbols support the new syntax; formatting stays idempotent.
- **Start:** the tasks of the slice start after Milestone 3a is complete ([#217](https://github.com/mgerhold/backseat/issues/217)); planning does not wait for it (#241).

### 2. Function parameters

- **Syntax** (owner 2): a parameter is `name: Type`; parameters are separated by `,`; a trailing comma after the last parameter is allowed, and an empty list contains no comma (the trailing comma rule of [decision 0005 §8](0005-milestone-1-grammar.md#8-grammar), which already names parameter lists). `function f(,)` and `function f(a: I32,,)` are syntax errors.
- **`:`** (proposed) stays a `Punct` token, like `=` (decision 0009 §2); the structural parser accepts `Punct(:)` between a parameter's name and its type. No new token kind is needed, and a later `::` is not preempted.
- **Types** (owner 2): every built-in type is allowed: `I32`, `Unit` and `TokenSequence`. A parameter's type is a `type_expr` resolved like a return type: an unknown name is `E0006`, a name that is not a type is `E0007`.
  - A **`TokenSequence` parameter** makes the function compile-time-only (owner 2): its calls in code reachable at runtime are `E0048`, by the rule of [decision 0016 §2](0016-token-sequences-and-inject.md#2-the-type-tokensequence), and code generation gives it a trapping body because it involves `TokenSequence`. The note of `E0048` names the parameter ([§11](#11-diagnostics)).
  - A **`Unit` parameter** is an ordinary parameter; LLVM lowering already erases it (architecture §3.3).
- **Immutable** (owner 2): a parameter is a value that the function cannot change. The language has no assignment yet, so the rule needs no check in this slice; it is stated so that a later assignment operator rejects it.
- **Scope and lookup** (proposed, extends [decision 0009 §6](0009-compile-time-expressions.md#6-scoping-and-name-resolution)): a parameter is visible in the whole body of its function. A name in a body is looked up first among the `comptime let` bindings in scope (most recent first), then among the **parameters**, then among the functions of the file, then in the built-in scope. A parameter may therefore shadow a function, an extern function or a built-in name (`I32`, `read_env`), and a `comptime let` may shadow a parameter, Rust-style as in decision 0009. Parameter names are not visible in types, so `function f(I32: I32) ~> I32` is valid and both types resolve to the built-in type.
- **Duplicates** (proposed): two parameters of one function with the same name are `E0004` ("parameter `a` is declared more than once"), with the secondary label on the first. A parameter with the name of its function is not a duplicate.
- **Runtime values** (owner 2): a parameter holds the argument of one call at runtime, so it has no value at compile time. A parameter used in a **compile-time context** (the operand of `comptime`, the initializer of a `comptime let`; decision 0009 §5) is the new error **`E0054`** (proposed code, [§11](#11-diagnostics)), reported by name resolution: `function f(x: I32) ~> I32 { comptime x }`. It is not a nested-`comptime` problem and not `E0038`, whose direction is the opposite (a compile-time-only binding used at runtime).
- **Calls** (proposed): a call passes one argument per parameter, in order. The count is checked as today (`E0010`, now with nonzero expected counts); each argument's type must equal its parameter's type (`E0012`, extended to the arguments of declared functions as decision 0016 did for intrinsics). Arguments are evaluated from left to right, each completely, before the call; in BIR, every argument is an operand of the call terminator, as for intrinsics today.
- **Compile-time calls** (proposed): a function with parameters can be called at compile time like any other function: `comptime pick(1, 42)`. The interpreter fills the callee's parameter slots `%1`–`%n` from the call's arguments when it pushes the frame (decision 0010 §3 already describes this). Evaluation units stay zero-parameter functions (decision 0010 §5); their arguments are constants or the values of earlier bindings. A site is still evaluated once per revision.
- **`main`** (decision 0006 §2): `main` with parameters is `E0002`, which becomes reachable for the first time.
- **`Database::interpret`** (proposed): the differential run interprets `main`, which has no parameters in a program without errors. A function with parameters is not a valid entry of a run; `interpret` returns `InterpretError::NotPerformed` for one instead of guessing arguments.

### 3. Extern declarations

- **Syntax** (owner 3, 5): `unsafe extern function name(parameters) ~> Type;`. The declaration has **no body** and ends with `;`. The parameter list follows [§2](#2-function-parameters); a return type is required, as for every function (decision 0005 §8, provisional).
- **ABI** (owner 3): the C calling convention of the target is implied (System V AMD64 on `x86_64-unknown-linux-gnu`). A later ABI can be spelled `extern "…"`; in this slice, a `"` after `extern` is "ABI names are not supported yet" (`E0023`, proposed), and any other token there except `function` is `E0021`.
- **`unsafe` is required** (owner 5): the keyword `unsafe` directly before `extern` marks the function as unsafe. `extern function …` without it is the new error **`E0052`** (proposed code), reported by the structural parser at `extern`; recovery parses the declaration as if `unsafe` were present, so no further error follows.
- **Position** (owner 7): extern declarations stand only at the top level of a file, among the functions and compile-time blocks, in any order. In a body, an unsafe block or a compile-time block, `unsafe extern` is a syntax error (`E0021`, "expected `{`, found `extern`", with a help that extern functions are declared among the declarations).
- **Types in an extern signature** (proposed, provisional): `I32` is C `int` (32-bit two's complement on the target) and is allowed for parameters and the return type; `Unit` is allowed only as the return type, where it is C `void`. A `Unit` parameter and `TokenSequence` anywhere in the signature have no C counterpart and are the new error **`E0053`** (proposed code), at the type. C's `void f(void)` is written `unsafe extern function f() ~> Unit;`.
- **Parameter names** of an extern declaration are required by the grammar and have no meaning beyond documentation and diagnostics; duplicates are still `E0004`.
- **Not supported:** variadic functions (`printf`), pointers and other C types, `noreturn` (C's `exit` is declared `~> Unit`), and attributes. Each is a syntax or type error today.
- **Injection** (owner, review B): an extern declaration is a declaration like a function, so `inject` may generate one; it is then checked like a declaration of the file. Nothing in this slice needs it, and rejecting it would need a reason of its own (an injected compile-time block is rejected because a block has no source position for its name, decision 0016 §4; an extern declaration has no such problem).

### 4. Unsafe functions and unsafe contexts

- **Extern functions are unsafe** (owner 4): the compiler cannot check what a C function does. A **call** of an extern function needs an **unsafe context**; a call outside one is the new error **`E0051`** (proposed code), reported by type checking at the call.
- **Unsafe context** (proposed): the contents of an `unsafe { … }` block ([§5](#5-unsafe-blocks)), including everything nested in them: arguments of calls, `comptime` expressions and nested `unsafe` blocks. The rule is lexical: a function that contains an unsafe block is not itself unsafe, and calling it needs no unsafe context. Nothing else is an unsafe context; in particular a compile-time block is not.
- **Only calls are unsafe** (proposed): naming an extern function without calling it (`putchar;` as an expression statement, `comptime let p = putchar;`) is safe. It cannot lead to an unchecked call: function values are not transferred to runtime (decision 0009 §8), and a call through a binding is `E0040`.
- **Nested unsafe blocks** are allowed and redundant (proposed); there is no warning, since there are no lints yet.
- **User-defined unsafe functions** (owner 5) are not part of this slice: `unsafe function f() ~> I32 { … }` is `E0023` ("unsafe functions are not supported yet", proposed). When they come, the rule of language design record §21.2 that an unsafe function's own body still needs explicit unsafe blocks applies.
- **No other unsafe operation** exists in this slice. `unsafe` permits calls of unsafe functions and changes nothing else: type checking is unchanged (language design record §21.2).

### 5. Unsafe blocks

- **Form** (owner 6): `unsafe { … }` is an **expression**. Its contents are statements followed by an optional tail expression, like a body; its value is the value of the tail, or `unit` without one, and its type is the tail's type, or `Unit`. It is allowed wherever an expression is: as a tail, in an expression statement, as an argument, as the operand of `comptime`, inside a compile-time block.
- **Statements** (proposed, provisional): expression statements only, as in a compile-time block ([decision 0013 §2](0013-compile-time-blocks.md#2-statements-in-a-block)). A `comptime let` in an unsafe block is "bindings are not supported in unsafe blocks yet" (`E0023`): a binding inside a nested block needs a decision on block scopes, which this slice does not need. Allowing it later is not breaking.
- **As a statement** (owner, review C; provisional): an unsafe block followed by more of the body needs a `;` like every expression statement: `unsafe { putchar(72); };`. There is no exception for block-like expressions as in Rust, because the grammar has none yet; a later rule that drops the `;` only makes rejected programs valid. The rule is the starting point for later block-like expressions such as `if` and `while`, which decide the question again. The reference program avoids it by making the block the tail ([Examples](#examples)).
- **Not a primary** (proposed): an unsafe block is an expression of its own (like a `comptime` expression), not a primary, so it takes no call suffix: in `unsafe { f }()`, the `(` is an unexpected token. *Amended 2026-12-30 (owner, [#510](https://github.com/mgerhold/backseat/issues/510)): an unsafe block is a primary ([decision 0032](0032-operator-syntax.md), Grammar) and takes call and path suffixes.* `unsafe { f }()` evaluates the block and calls its value, `f`; the call stands outside the block, so `unsafe { putchar }(72)` is `E0051` (a call of an extern function outside an unsafe context). A path after an unsafe block stays ``unexpected `::` `` (`E0021`, [decision 0020 §8](0020-classes-and-type-values.md#8-paths)). Under the rule "As a statement" above, `unsafe { … }` followed by `(x)` without a `;` is a call.
- **Parsing** (proposed): the expression stage parses the contents of an unsafe block recursively, with the rules of decision 0005 §10 (only the first problem of a body is reported). `unsafe` followed by anything but `{` is `E0021` ("expected `{`, found …", help: "an unsafe block is written `unsafe { … }`"). A `{` without `unsafe` stays "nested blocks are not supported yet" (`E0023`).
- **BIR** (proposed): an unsafe block has no representation in BIR; its statements and tail are lowered in place like those of a body. Unsafety is checked before BIR is built.
- **Runtime and compile time:** an unsafe block is a runtime context unless it stands in a compile-time context; the rules of compile-time contexts (decision 0009 §5) apply to its contents unchanged.

### 6. Symbol names, namespace and linkage

- **Verbatim names** (owner 7): the name of an extern function is the C symbol it refers to, without mangling or a prefix. `unsafe extern function putchar(c: I32) ~> I32;` refers to `putchar` in libc.
- **One namespace** (owner 7): extern functions and other functions share the namespace of the file (decision 0005 §5). An extern function with the name of a function or of another extern function is the existing duplicate error `E0004`. Lookup and shadowing follow [§2](#2-function-parameters).
- **`main`** (owner 7): `unsafe extern function main(…) ~> …;` is rejected, because the generated C `main` wrapper (decision 0006 §1) takes that symbol. Proposed: it is `E0053` at the name, like the other properties of an extern declaration that have no C counterpart. It is not a definition of the entry point, but a file whose only `main` is extern does not additionally report `E0001`. If the file also defines `function main`, the duplicate is reported by `E0004` as for any other name.
- **Linkage** (owner 7): Backseat functions keep internal linkage and plain names (decision 0006 §3). An extern function becomes an LLVM **declaration** with external linkage, default visibility and the C calling convention, under its verbatim name (`declare i32 @putchar(i32)`); a `Unit` return type is `void` (proposed). The C `main` wrapper stays the only externally visible symbol that the object **defines**; extern functions are undefined symbols that the linker resolves against libc (decision 0006 §6).
- **Unresolved symbols** (proposed): an extern function that no linked library defines is reported by the linker at `build` (`E0033`, "linking failed", with the linker's message). `check` does not detect it; a diagnostic with a source location would need the compiler to know the libraries' symbols, which is out of scope.
- **Unused extern declarations** (proposed) are lowered too, as LLVM declarations without a use; they do not affect the executable.

### 7. Extern calls at compile time

- **Detected during evaluation** (owner 8): a call of an extern function is refused when the interpreter executes it, not by a static analysis. A function that calls an extern function can be called at compile time as long as that call is not executed. In this slice every call in a body is executed (there is no control flow), so a compile-time call of such a function always fails; the rule is the one that stays correct once conditionals exist.
- **Mechanism** (proposed): an extern function has a `FuncId` like every function, so a call of it is an ordinary call terminator. When the interpreter requests its body (`Host::function`), sema's host refuses with the new variant **`Refusal::Extern(FuncId)`** (the `Refusal` of decision 0015 §4), and the interpreter stops as for every refusal. The interpreter gains no knowledge of extern functions, and it still has no path to host resources (criterion 11): there is no host method that calls C, and the source scan of decision 0015 §7 is unchanged. Extern functions have no checked BIR; how `function_bir` represents them (no `FunctionId`, or a variant of its own) is the implementing task's choice.
- **Diagnostic** (owner 8: code and message; proposed: labels): the new program error **`E0050`**, "`putchar` can't be called at compile time", with the primary label on the extern call and the call-stack labels and the site label of [decision 0010 §8](0010-interpreter-and-host-interface.md#8-errors), as for `E0045`. The innermost stack entry is the frame that contains the refused call, as for every refused function request.
- **Failure:** as for `E0045` (decision 0015 §4): in a `comptime` expression or a `comptime let`, the site fails and the function containing it has no BIR; in a compile-time block, the block fails and rolls back its transaction. The program has an error and is not built. Calls of the same function from runtime code are unaffected.

### 8. Testing and differential execution

- **Standard output** (decision 0002 §3, unchanged): the `[run]` table's optional key `stdout` compares the program's standard output exactly. The fixture harness already captures it. The reference program's fixture expects `stdout = "Hi\n"` and `exit-status = 0`.
- **Differential execution** (owner 9): skipped automatically. If interpreting `main` stops at an extern call (`Refusal::Extern`, the condition of `E0050`), the comparison is **not applicable**: only the native result (exit status, `stdout`) is checked. Fixtures need no new key.
- **Harness types** (proposed): `Compilation::interpret_main` returns a new outcome `InterpretOutcome::ExternCall { function: String }` (the extern function's name) instead of `Failed`, and the fixtures target maps it to a new `ObservedInterpretation::NotApplicable`. The harness's differential check passes for `NotApplicable`; every other check of the fixture is unchanged. A self-test of `backseat-fixtures` covers it.
- **What is still compared:** a fixture whose `main` reaches no extern call is compared as before. A program that calls an extern function only in a function that `main` never reaches is interpreted completely.
- **Limit** (proposed): a program that reaches an extern call is not compared with the interpreter at all, also for the part before the call. In this slice an extern call cannot influence a computation that the interpreter could check afterwards, so a partial comparison would add nothing.

### 9. Formatting

The owner decided that these rules amend [decision 0008](0008-formatting-rules.md) (owner 10); the amendment's Status note and short notes in §3, §4 and §6 of decision 0008 point here.

- **Blank lines** (owner 10): exactly one blank line between any two declarations, also between two consecutive extern declarations. Comments between declarations follow decision 0008 §3 as between two functions.
- **Extern declarations** (proposed spacing): `unsafe extern function name(c: I32) ~> I32;`, one space after `unsafe`, `extern` and `function`, the header as for a function, and `;` directly after the return type. An extern declaration is a declaration like a function for leading comments and syntax errors (decision 0008 §5, §7). Comments between its tokens are in continuation positions, like those in a function header.
- **Parameter lists** (assumed by the owner: like call arguments; proposed details): a parameter is written `name: Type`, with no space before `:` and one after it.
  - **Flat:** `function f(a: I32, b: Unit) ~> I32 {`, no trailing comma.
  - **Split:** `function f(` ends the line; each parameter follows on its own line one level deeper, each followed by a comma, including the last; `)` stands at the indentation of the declaration, followed by ` ~> Type {` (or ` ~> Type;`). The body stays one level deeper than the declaration.
  - **Choice:** the rules of decision 0008 §6 for calls, applied to the header: a list is flat unless the author wrote a trailing comma, a comment in it forces a line break, or the flat header line, up to and including its `{` (or `;`), ends after column 100. An empty list is never split.
  - Comments in a parameter list follow the rules for comments in an argument list; comments between a name, `:` and the type are in continuation positions.
- **Unsafe blocks** (assumed by the owner: like a body; proposed details): `unsafe {`, with one space, then the contents one level deeper than the line on which `unsafe` stands, one statement per line, the tail on its own line, and `}` at the indentation of that line. A truly empty block is `unsafe { }`; a block with statements, a tail or comments is always multi-line. Comments between `unsafe` and `{` are in continuation positions.
  - **In an argument list or after `comptime`:** the block stays where it is (`f(unsafe {`, `comptime unsafe {`), and whatever follows its `}` (`)`, `,`, `;`) follows directly: `})`. For the width check of decision 0008 §6, an unsafe block is measured up to its first line break, like a token-sequence literal with formatted contents: `unsafe {` is 8 columns, `unsafe { }` 10. A call that contains a multi-line unsafe block is not forced into the split layout.
- **Headers** are never split anywhere but in their parameter list; this also applies to extern declarations.

### 10. Tooling

- **Dumps** (proposed): `backseat dump tokens` and `dump cst` show the new tokens and nodes; `dump ast` shows parameters (name and type), extern declarations and unsafe blocks; `dump bir` shows parameter locals (for example `local %1: I32 // parameter c`) and the extern declarations in the program table (for example `extern function fn0 putchar(%1: I32) ~> I32;`), with `fnN` numbering all functions, extern ones included, in declaration order; `dump llvm` shows the `declare`. The exact spellings are the implementing tasks' choice and are reviewed in their snapshots.
- **Language server** (proposed): extern declarations are document symbols of kind `Function`, like functions, with the range of the whole declaration; parameters are not listed as child symbols. Hover and navigation come with Milestone 3c (roadmap §5.3); this slice adds neither.
- **Lossless syntax:** the CST keeps every token, including the new keywords and `Punct(:)`; the lossless corpus and the prefix tests of `backseat-syntax` include the reference program.

### 11. Diagnostics

**New codes:** `E0050` (owner 8) and, proposed, `E0051`–`E0054`, after `E0049` (decision 0016). Codes are grouped by cause, one per kind of fix ([development §6.1](../architecture/development.md#61-diagnostic-codes)): a call that must be wrapped (`E0051`), a declaration that must be marked (`E0052`), an extern signature or name that must change (`E0053`) and a runtime value that must not be used at compile time (`E0054`) are four different fixes, and none matches an existing code. As in decisions 0009, 0013, 0015 and 0016, message texts are initial wordings that the implementation may refine; the code, the stage and the primary label position are what this record decides. Development §6.1 lists the codes and the changed descriptions when the implementing tasks add them. "Task n" refers to the proposed tasks in [Consequences](#consequences).

| Code | Stage | Problem | Message | Primary label | Secondary label, note, help | Example |
| --- | --- | --- | --- | --- | --- | --- |
| `E0050` | semantic, evaluation (task 5) | an extern function called at compile time (new) | `` `putchar` can't be called at compile time `` | the extern call: "called at compile time here" | call-stack labels "in `shout`, called here" (decision 0010 §8); the site: "evaluated at compile time here"; note: `extern functions run only in the native program; the compile-time interpreter cannot call C functions`; help: `call it only from code that runs at runtime` | [Examples](#a-call-at-compile-time) |
| `E0051` | semantic, type checking (task 4) | call of an extern function outside an unsafe context (new) | ``call of the unsafe function `putchar` requires an `unsafe` block`` | the call: "call of an unsafe function" | the extern declaration's `unsafe`: "declared unsafe here"; note: `the compiler cannot check what a C function does`; help: ``wrap the call in `unsafe { … }` `` | [Examples](#a-call-outside-an-unsafe-block) |
| `E0052` | syntax (task 1) | `extern` without `unsafe` (new) | `` extern functions must be declared `unsafe` `` | `extern`: ``not marked `unsafe` `` | help: ``write `unsafe extern function putchar(…)` `` | `extern function putchar(c: I32) ~> I32;`, label at 1:1 |
| `E0053` | semantic, name resolution (task 4) | extern declaration without a C counterpart: named `main`, a `Unit` parameter, `TokenSequence` in the signature (new) | ``an extern function cannot be named `main` ``; ``type `Unit` cannot be the type of a parameter of an extern function``; ``type `TokenSequence` cannot be used in an extern function`` | the name, or the type | for `main`: note ``the symbol `main` is generated by the compiler and calls the Backseat `main` ``; for `Unit`: help `remove the parameter`; for `TokenSequence`: note `token sequences exist only at compile time` | `unsafe extern function main() ~> I32;`, label at 1:24; `unsafe extern function f(u: Unit) ~> I32;`, label at 1:29 |
| `E0054` | semantic, name resolution (task 3) | parameter used in a compile-time context (new) | ``parameter `x` cannot be used at compile time`` | the name: "a runtime value" | the `comptime` of the context: "compile-time context starts here"; note: `a parameter has a value only while its function runs`; help: `pass the value as an argument of the function that is called at compile time` | `function f(x: I32) ~> I32 { comptime x }`, primary at 1:38, secondary at 1:29 |
| `E0002` | semantic, entry point (task 3) | `main` has parameters (now reachable) | `` `main` must not have parameters`` | the parameter list | as decision 0006 §2 | `function main(x: I32) ~> I32 { x }`, label at 1:14 |
| `E0004` | semantic, name resolution (tasks 3, 4) | duplicate parameter; extern function and function with the same name (meaning extended) | ``parameter `a` is declared more than once``; ``function `putchar` is defined more than once`` (as today, also for extern declarations) | the duplicate's name | the first declaration's name | `function f(a: I32, a: I32) ~> Unit { }`, label at 1:20 |
| `E0010` | semantic, type checking (task 3) | wrong number of arguments (nonzero expected counts now reachable) | ``function `pick` takes 2 arguments but 1 argument was supplied`` | the argument list | the called function's name, as today | `pick(1)` |
| `E0012` | semantic, type checking (task 3) | argument of the wrong type (meaning extended to declared functions) | ``mismatched types: expected `I32`, found `Unit` `` | the argument: ``expected `I32` `` | the parameter's type: "parameter declared here" | `pick(unit, 1)` |
| `E0021` | syntax (task 1) | parameter list errors, a body after an extern header, a missing body, `unsafe` without `{` or `extern`, extern in a body; stray top-level tokens (message changed) | ``expected `:`, found `)` ``; ``expected a parameter or `)`, found `,` ``; ``expected `;`, found `{` `` (help: `extern functions are declared without a body`); ``expected `{`, found `;` `` (help: ``only extern functions are declared without a body: `unsafe extern function …;` ``); ``expected `{`, found `putchar` `` (help: ``an unsafe block is written `unsafe { … }` ``); ``expected `{`, found `extern` `` in a body (help: `extern functions are declared among the declarations of the file`); ``expected a declaration, found `42` `` (help: ``a declaration starts with `function`, `unsafe extern function` or `comptime` ``) | the token found | as listed | `function f(x) ~> I32 { 0 }`, label at 1:13 |
| `E0023` | syntax (task 1) | unsafe functions, ABI names, bindings in unsafe blocks (new messages); parameters (message removed) | `unsafe functions are not supported yet`; `ABI names are not supported yet`; `bindings are not supported in unsafe blocks yet` | `function` after `unsafe`; the `"` after `extern`; `comptime let` | help: ``only extern functions can be unsafe: `unsafe extern function …;` ``; help: `extern functions use the C ABI`; help: `compute the value in a function and call it` | `unsafe function f() ~> I32 { 0 }`, label at 1:8 |
| `E0048` | semantic, after all blocks (task 3) | call of a function with a `TokenSequence` parameter reachable at runtime (note added) | `` `make` can only be called at compile time `` (as today) | as today | note: `` `make` has a parameter of type `TokenSequence`, which exists only at compile time `` | `function make(t: TokenSequence) ~> I32 { 0 }`, called from `main` |

- **Removed:** the `E0023` message "parameters are not supported yet" (decision 0005 §8). Malformed parameter lists are `E0021`.
- **Cascades** (proposed): a parameter whose type has an error (`E0006`, `E0007`, `E0053`) is kept in the scope with the error type, like a function whose signature has an error (decision 0010 §6), and its uses cause no further diagnostic; a call of a function whose signature has an error makes the caller's BIR unavailable without a new diagnostic, as today.
- **`E0001`** is not reported when the only `main` of a file is an extern declaration, which already has `E0053` ([§6](#6-symbol-names-namespace-and-linkage)).

Rendering of `E0050` for the example [below](#a-call-at-compile-time) (illustrative):

```text
error[E0050]: `putchar` can't be called at compile time
  ╭─[ shout.bs:4:14 ]
4 │     unsafe { putchar(33) }
  │              ─────┬─────
  │                   ╰─────── called at compile time here
  │
8 │     comptime shout()
  │     ────────┬───────
  │             ╰────────── evaluated at compile time here
  │
8 │     comptime shout()
  │              ───┬───
  │                 ╰───── in `shout`, called here
  │ note: extern functions run only in the native program; the compile-time interpreter cannot call C functions
  │ help: call it only from code that runs at runtime
```

### 12. Amendments

Each amended record gets a dated note in its Status and short notes in the amended sections, in the style of the earlier amendments.

- **[Roadmap](../architecture/roadmap.md):** §1 gets the row of Milestone 3a.1; §5 gets a note naming this record and the new section §5.1.1; §5.2 and §5.3 keep their numbers.
- **[Decision 0002](0002-test-fixture-conventions.md) §4:** a differential run that stops at an extern call is not applicable ([§8](#8-testing-and-differential-execution)).
- **[Decision 0005](0005-milestone-1-grammar.md):** §4 (`unsafe` and `extern` become keywords), §7 (`Punct(:)` in parameters), §8 (the grammar of [Grammar](#grammar); parameters are allowed), §10 (the structural parser's synchronization points and recovery).
- **[Decision 0006](0006-entry-point-and-linking.md):** §2 (`E0002` is reachable), §3 (extern declarations with verbatim names and external linkage), §4 (extern functions use the C calling convention).
- **[Decision 0008](0008-formatting-rules.md):** §3, §4 and §6 (the rules of [§9](#9-formatting)).
- **[Decision 0009](0009-compile-time-expressions.md) §6:** parameters in the lookup order; a parameter in a compile-time context is `E0054`.
- **[Decision 0010](0010-interpreter-and-host-interface.md):** §3 (arguments fill the parameter slots), §4 (`Refusal::Extern`), §8 (`E0050`), §9 (`InterpretOutcome::ExternCall` and the not-applicable comparison).
- **[Decision 0013](0013-compile-time-blocks.md) §5:** parameters are no longer a rejected form.
- **[Language design record](../language/language-design-decisions.md):** §9 (parameters), §21.2 (unsafe extern functions and unsafe blocks) and §25.2 (the first interop rule) link here.
- **[Architecture](../architecture/architecture.md) §11:** extern declarations are the first external symbols.

### Grammar

The grammar of [decision 0013 §1](0013-compile-time-blocks.md#grammar), with the token-sequence literal of decision 0016 §1, becomes:

```ebnf
(* Structural grammar: stage 1 *)
source_file     = { declaration } ;
declaration     = function_decl | extern_decl | comptime_block ;
function_decl   = "function" , IDENT , parameters , "~>" , type_expr , block ;
extern_decl     = "unsafe" , "extern" , "function" , IDENT , parameters , "~>" , type_expr , ";" ;
parameters      = "(" , [ parameter , { "," , parameter } , [ "," ] ] , ")" ;
parameter       = IDENT , ":" , type_expr ;
comptime_block  = "comptime" , block ;
type_expr       = IDENT ;                                    (* provisional *)
block           = "{" , token_group , "}" ;
token_group     = ? all tokens up to the "}" that matches the opening "{" ? ;

(* Expression grammar: stage 3, applied to each token_group *)
body_contents   = { statement } , [ expression ] ;           (* a function body *)
block_contents  = { expr_stmt } , [ expression ] ;           (* a comptime_block *)
unsafe_contents = { expr_stmt } , [ expression ] ;           (* an unsafe_block; provisional *)
statement       = comptime_let | expr_stmt ;
comptime_let    = "comptime" , "let" , IDENT , "=" , expression , ";" ;
expr_stmt       = expression , ";" ;
expression      = comptime_expr | unsafe_block | postfix_expr ;
comptime_expr   = "comptime" , expression ;
unsafe_block    = "unsafe" , "{" , unsafe_contents , "}" ;
postfix_expr    = primary , { call_suffix } ;
primary         = INT | IDENT | "unit" | token_sequence ;
token_sequence  = "`{" , token_group , "}`" ;
call_suffix     = "(" , [ arguments ] , ")" ;
arguments       = expression , { "," , expression } , [ "," ] ;
```

- **Keywords** (proposed): `unsafe` and `extern` become keywords (token names chosen by the syntax task). No Backseat program of the repository (examples, fixtures and the Backseat sources embedded in Rust tests) uses either as a name. `":"` is the `Punct` token `:`, `";"` the `Semicolon` token.
- **Structural stage** (proposed): at the top level, `unsafe` and `extern` start a declaration, like `function` and `comptime`, and all four are synchronization points of the structural parser. `unsafe` must be followed by `extern` (or by `function`, which is `E0023`); `extern` must be followed by `function`. An extern declaration's header follows the header recovery of decision 0005 §10, with `;` in place of the body; a `{` after its return type is `E0021`, and the braces and their contents are skipped as one unit. In a parameter list, an erroneous parameter is skipped up to the next `,` or `)`, as an erroneous argument is.
- **Expression stage** (proposed): the contents of an unsafe block are not a separate token group of the structural stage; the expression stage parses them recursively. The nesting depth limit of decision 0005 §10 counts an unsafe block as one level.
- The grammar admits forms that later checks reject: a parameter in a compile-time context (`E0054`), `comptime let` in an unsafe block (`E0023`, by the parser) and extern signatures without a C counterpart (`E0053`).

### Examples

**The reference program** (`examples/hi.bs`, proposed name):

```text
unsafe extern function putchar(c: I32) ~> I32;

function main() ~> I32 {
    unsafe {
        putchar(72);
        putchar(105);
        putchar(10);
        0
    }
}
```

- **Derivation:** the file is an `extern_decl` followed by a `function_decl`. `main`'s body is a single tail expression, an `unsafe_block` whose contents are three `expr_stmt`s and the tail `0`. The block's type is `I32` (its tail), which matches the return type.
- **Checking:** `putchar` resolves to the extern function; each call passes one `I32` argument to one `I32` parameter; each call is inside the unsafe block, so `E0051` is not reported; the discarded results are allowed (decision 0013 §3).
- **Native code:** the module declares `declare i32 @putchar(i32)` and defines `backseat.main` (internal) and the wrapper `main`; the calls are ordinary C calls. The linker resolves `putchar` against `libc.so.6`. `putchar` writes into the C library's buffer for standard output, which `exit` flushes after the wrapper returns 0.
- **Run:** the program prints `Hi` followed by a line feed and exits with status 0. The fixture `tests/codegen/hi.toml` (proposed name) expects `exit-status = 0` and `stdout = "Hi\n"`.
- **Differential run:** the interpreter executes the first call terminator and requests `putchar` from the host, which refuses with `Refusal::Extern`. `interpret_main` reports `ExternCall { function: "putchar" }`, and the harness checks only the native result.

**Parameters at runtime and at compile time** (a differential fixture):

```text
function pick(first: I32, second: I32) ~> I32 {
    second
}

function main() ~> I32 {
    comptime let chosen = pick(1, 42);
    pick(7, comptime chosen)
}
```

The binding is evaluated at compile time by calling `pick` with the arguments 1 and 42 (the interpreter fills `%1` and `%2`); the runtime call passes 7 and the transferred 42 and returns 42. The native program and the interpreted `main` both give 42. Writing `pick(chosen, 1)` instead is `E0038`: `chosen` is a compile-time-only binding used at runtime.

**A helper with a parameter:**

```text
unsafe extern function putchar(c: I32) ~> I32;

function print(c: I32) ~> Unit {
    unsafe {
        putchar(c);
    }
}

function main() ~> I32 {
    print(72);
    print(105);
    print(10);
    0
}
```

`print`'s body is the unsafe block, whose type is `Unit` (no tail), matching the return type. `main` needs no unsafe block, because `print` is not unsafe. The program prints `Hi` and a line feed and exits with 0.

#### A call outside an unsafe block

```text
unsafe extern function putchar(c: I32) ~> I32;

function main() ~> I32 {
    putchar(72)
}
```

Semantic error `E0051` at 4:5 on `putchar(72)`, with the secondary label on the `unsafe` at 1:1.

#### A call at compile time

```text
unsafe extern function putchar(c: I32) ~> I32;

function shout() ~> I32 {
    unsafe { putchar(33) }
}

function main() ~> I32 {
    comptime shout()
}
```

`shout` type-checks: the call is in an unsafe block. Building `main` evaluates the site at 8:5; the unit calls `shout`, whose body calls `putchar`, and the host refuses the request. `E0050` with the primary label at 4:14, "in `shout`, called here" at 8:14 and the site at 8:5 (rendered in [§11](#11-diagnostics)). `main` has no BIR, and the program is not built. In a compile-time block, `comptime { shout(); }`, the same call fails the block, which rolls back its transaction.

#### A parameter at compile time

```text
function twice(x: I32) ~> I32 {
    comptime x
}
```

Semantic error `E0054` at 2:14 on `x`, with the secondary label at 2:5 on `comptime`.

#### An extern declaration without `unsafe`

```text
extern function putchar(c: I32) ~> I32;
```

Syntax error `E0052` at 1:1 on `extern`. The declaration is parsed as if `unsafe` were present, so a later call of `putchar` outside an unsafe block still reports `E0051`.

## Alternatives

The owner chose among options with their consequences on #241; the alternatives below are the options that were not chosen, followed by the alternatives of the proposed details.

- **Roadmap placement** (owner 1):
  - **A renumbering**, giving the slice the name 3b and moving 3b and 3c to 3c and 3d. It would break every reference to 3b and 3c in the documents and the issues. Rejected by the owner in favor of the name 3a.1.
  - **A later place** (after 3c, or within Milestone 6, where runtime integration is planned). Output would wait for the whole metaprogramming milestone, although it needs none of it; trying out the language would stay limited to exit statuses.
- **Parameters** (owner 2): `Type name` (C style) contradicts the `~> Type` return types, which put the type after the name. Allowing only `I32` would have been smaller, but `Unit` and `TokenSequence` parameters need no new mechanism, so the owner allowed every built-in type.
- **Extern syntax** (owner 3):
  - **`extern "C" function …`** names the ABI explicitly, as in Rust, but needs a string token, which the language does not have; the owner left `extern "…"` free for another ABI later.
  - **An attribute** (`@extern function …`) would need attribute syntax (language design record §18), which is not designed yet.
  - **An `extern { … }` block** of declarations groups them as in Rust, but adds a nesting construct that single declarations don't need.
- **Unsafe calls** (owner 4): **safe extern calls in this slice**, with `unsafe` added later. Smaller, but every program written now would break when calls start to require `unsafe`; the owner introduced the rule now.
- **Marking extern functions unsafe** (owner 5):
  - **Implicitly unsafe** (every extern function is unsafe without a keyword, as items of an `extern` block in Rust before 2024). Shorter, but the declaration doesn't show the obligation that every call carries. Rejected by the owner; `extern` without `unsafe` is an error.
  - **`unsafe` optional** (both spellings valid). Two spellings for one thing, and the formatter would have to pick one.
  - **User-defined `unsafe function`** in the same slice. Not needed for output, and it brings the rule that the body of an unsafe function still needs unsafe blocks; out of scope (owner).
- **The unsafe block** (owner 6):
  - **A statement only** (no value). Simpler, but a value-producing call (`putchar` returns `I32`) could not be used as a value, and the language is expression-oriented (language design record §1).
  - **An `unsafe` prefix of a single expression** (`unsafe putchar(72)`). Short for one call, but it doesn't scale to several calls and differs from the `unsafe` blocks of the design.
- **Symbols** (owner 7):
  - **A link-name attribute** to call a C symbol under another Backseat name. Useful for C names that collide with Backseat keywords, but needs attributes; verbatim names suffice for libc.
  - **A separate namespace** for extern functions. It would allow a Backseat function and an extern function with the same name, but a call could then not be resolved by its name alone; rejected by the owner.
  - **Allowing `extern function main`.** The generated wrapper defines the C symbol `main` (decision 0006 §1); rejected by the owner.
- **Compile-time detection** (owner 8):
  - **A static "compile-time reachability" check**, the mirror image of `E0048`: every function reachable from a compile-time context that contains an extern call is an error. It would report calls that are never executed once control flow exists, and needs a second call graph. Rejected by the owner in favor of detection during evaluation.
  - **Reusing `E0045`** (denied capability) or **`E0048`**. Related, but an extern call can never be granted, and `E0048` concerns runtime, not compile time. The owner chose a new code, `E0050`.
  - **A capability that grants extern calls at compile time.** It would let the compiler process run arbitrary C code, which contradicts criterion 11.
- **Output at compile time** (owner, 2026-12-20, #241): a built-in dual intrinsic such as `print_char(c: I32) ~> Unit`, which calls C's `putchar` at runtime and, at compile time, writes to the compiler's output if a capability is granted. It would make printing possible in compile-time code too, but it needs more than this slice: a log of the output per revision (compile-time blocks run again in every revision, and memoized evaluations must not print twice or not at all), an output channel that does not collide with the language server, whose stdout is the protocol, a CLI flag to grant the capability (the CLI grants nothing so far, decision 0015 §9), and the first intrinsic that is allowed at runtime. Deferred by the owner to a later slice, possibly together with control flow or a user-level `if comptime`.
- **Differential execution** (owner 9):
  - **A fixture key** (`interpret = false`) to opt out. Explicit, but every printing fixture would need it, and a forgotten key fails without saying why. Rejected by the owner in favor of skipping automatically.
  - **Failing the comparison** (as today). Every program that prints would fail.
  - **Simulating `putchar` in the interpreter.** It would give the interpreter a model of C functions, against "the interpreter has no path to host resources", and would not scale beyond the slice.
- **Blank lines** (owner 10): **consecutive extern declarations without blank lines**, as a group like C prototypes. Compact, but a second rule for declarations, and the formatter would have to decide when a group ends. The owner chose one blank line between every two declarations.
- **Character literals** (owner 11): `'H'` as an `I32` literal would make the reference program readable, but needs a decision on the character type and escapes; the reference program uses character codes.
- **Proposed details:**
  - **Roadmap section numbers** (owner, review A): a new §5.2 with 3b and 3c moved to §5.3 and §5.4 reads more naturally but breaks the anchors of §5.2 and §5.3; a top-level section would move Milestones 4–6, which decision 0012 §5 avoided for the same reason.
  - **`:` as a token of its own** (`Colon`). Clearer in the token dump, but `=` set the precedent of staying a `Punct`, and a later `::` needs its own decision either way.
  - **Bindings in unsafe blocks.** They would need block scopes; rejecting them now is not breaking.
  - **No `;` after an unsafe block in statement position** (Rust's rule for block-like expressions). Friendlier, but an exception that the grammar does not have yet, and it would decide the rule for every later block-like expression (`if`, `while`) before those are designed; adding it later only makes rejected programs valid. Rejected by the owner in the review (C) in favor of a provisional `;`.
  - **One code for every missing `unsafe`** (`E0051` and `E0052` together). Both say "add `unsafe`", but at different places (around a call, before a declaration) and in different stages (type checking, syntax).
  - **`E0001` for an extern `main`** instead of `E0053`. It would point at the end of the file, not at the declaration that causes the problem.
  - **`E0038` for a parameter at compile time.** The opposite direction; its message and help ("transfer its value to runtime") would be wrong.
  - **`Refusal::Rejected` with a recorded reason** for an extern call, as for failed intrinsics. The driver's `interpret_main` could then not tell why the run stopped, which the differential check needs; a variant of its own names the function.
  - **Allowing `Unit` parameters in extern signatures** and erasing them, as for Backseat functions. A C function has no such parameter; rejecting it is clearer and can be relaxed.
  - **Rejecting injected extern declarations** (`E0023`, like injected compile-time blocks). A rule without a reason; an injected extern declaration has a provenance and a name like an injected function. Rejected by the owner in the review (B).

## Consequences

- **Documents changed with this record** ([§12](#12-amendments)): the roadmap (§1, §5, new §5.1.1), decisions 0002, 0005, 0006, 0008, 0009, 0010 and 0013 (Status notes and short notes in the amended sections), the language design record (§9, §21.2, §25.2), the architecture document (§11), the README and the book's summary. Development §6.1 and §7 are updated by the implementing tasks, as for earlier codes.
- **Proposed split into tasks** (the epic, stories and tasks are created after this record is merged, #241). Every task adds its diagnostics, tests and documentation; the order follows the pipeline:
  1. **Syntax:** the keywords `unsafe` and `extern`; parameter lists, extern declarations, their recovery and the new synchronization points in the structural parser; unsafe blocks in the expression stage; `E0021`, `E0023` and `E0052`; the lossless corpus and prefix tests over the reference program.
  2. **AST:** parameters, the extern declaration node and the unsafe block node, with IDs and provenance; lowering from the CST; the AST dump. Depends on 1.
  3. **Parameters in sema, BIR and the interpreter:** scopes and lookup, parameter types, duplicates (`E0004`), `E0054`, `E0002`, arity and argument types (`E0010`, `E0012`), `E0048` for `TokenSequence` parameters; parameter locals and call arguments in BIR and its dump; arguments filling the interpreter's frames; LLVM lowering of parameters. Depends on 2.
  4. **Extern functions and unsafe in sema and BIR:** extern declarations in the namespace and the program table, `E0053`, unsafe contexts and `E0051`, the BIR dump of extern declarations. Depends on 3.
  5. **Compile-time refusal and differential skip:** `Refusal::Extern`, `E0050` with the call chain, `InterpretOutcome::ExternCall`, `ObservedInterpretation::NotApplicable` in `backseat-fixtures` and the fixtures target, development §7.1. Depends on 4.
  6. **Native code and the reference program:** LLVM declarations of extern functions and calls of them, `examples/hi.bs`, a driver test that builds and runs it and checks its output, the fixture `tests/codegen/hi`, the LLVM dump snapshot. Depends on 4; its fixture needs 5.
  7. **Formatter:** the rules of [§9](#9-formatting), with before/after cases and the guarantees of decision 0008 §9 over the new examples. Depends on 1.
  8. **Language server:** extern declarations as document symbols. Depends on 1.
  9. **Validation:** fixtures for every acceptance criterion and diagnostic of this record, and the evidence on the epic. Depends on 1–8.
- **Not decided by this slice:**
  - The libcall naming rule deferred by decision 0006 §3 is still not triggered: parameters and extern calls make LLVM generate no libcall at `-O0`.
  - A mangling scheme for exported Backseat symbols, other ABIs, other C types, strings and pointers, variadic functions, output at compile time and a standard library remain open (language design record §25.2, roadmap §8).
  - Portable executables ([#93](https://github.com/mgerhold/backseat/issues/93)) and restricting the network of fixture runs ([#110](https://github.com/mgerhold/backseat/issues/110)) become more relevant once programs perform runtime I/O; they stay unscheduled.
