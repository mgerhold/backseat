# 0038 — Milestone 4.1: everyday programs

## Status

*Proposed* (drafted 2027-01-02 for [#540](https://github.com/mgerhold/backseat/issues/540)). The project owner answered the scope and detail questions before drafting; the answers Q1–Q18 are recorded on #540. Q19–Q22 settled the open points of the first draft, and Q23 and Q24 came from its review. In this record, "owner (Qn)" cites such an answer, "owner (K)" the general rule on contextual keywords of [decision 0032](0032-operator-syntax.md), and "proposed" marks a rule of this draft that the review accepts or changes.

This is both the plan of the milestone and its only topic record. The records and documents it amends are listed in [§19](#19-amendments); they get their dated notes when this record is accepted.

## Context

After Milestone 4 the language has functions, `I32`, library operators and metaprogramming, but no Boolean type, comparison, branch, loop, runtime `let` or mutation. Recursion cannot end, and compile-time code cannot iterate over the fields of a class. No milestone of the [roadmap](../architecture/roadmap.md) planned these features: Milestone 4 deferred `Bool` ([decision 0031 §14](0031-milestone-4-plan.md#14-deferred-items)) without a target, and Milestone 5 needs them, because its criteria cover control-flow joins.

The goal is a language in which small algorithms and library-like code can be written and tried out, before ownership is designed in detail.

**Already decided:** the spellings `let`, `let mutable`, `and`, `or`, `not`, and assignment as a core construct (design record [§2.1](../language/language-design-decisions.md#21-core-spellings)); logical operators as library transformations that may be lazy ([§19](../language/language-design-decisions.md#19-operators-patterns-and-the-prelude)); `true` and `false` as reserved keywords ([decision 0033 §8](0033-core-library-and-prelude.md#8-the-prelude-directive)); overflow as a program error at compile time and a trap at runtime ([decision 0031 §12](0031-milestone-4-plan.md#12-the-example-convenience)); shadowing of compile-time bindings ([decision 0009 §6](0009-compile-time-expressions.md#6-scoping-and-name-resolution)).

## Decision

### Overview

| # | Question | Rule | Source |
| --- | --- | --- | --- |
| 1 | Milestone | one slice between Milestones 4 and 5, one record, one validation, ends with a release | owner (Q8), proposed |
| 2 | `Bool` and comparisons | `Bool` in `core`; `==`, `!=`, `<`, `<=`, `>`, `>=` on `I32` | owner (scope), proposed (details) |
| 3 | Division | `/` and `%`, truncating; zero and overflow as for `+` | owner (scope), proposed (truncation) |
| 4 | Local variables | `let`, `let mutable`, optional type, always an initial value, shadowing | owner (Q7, scope) |
| 5 | Assignment | a statement `name = value;`; no compound assignment | owner (Q16), proposed (statement) |
| 6 | Blocks and `if` | `if` is an expression; plain blocks are expressions | owner (Q2), proposed (plain blocks) |
| 7 | Loops | `while` and `loop`; no `for` | owner (Q1, Q15) |
| 8 | Exits and `Never` | `return`, `break`, `continue` are expressions of the writable type `Never` | owner (Q11, Q14) |
| 9 | Semicolons | optional after a block-like statement of type `Unit` | owner (Q9, Q19) |
| 10 | Word operators | any word as an operator symbol, which is a name that can be shadowed; `and`, `or`, `not` in `core` | owner (Q10, Q23, Q24) |
| 11 | Omitted return type | means `Unit` | owner (Q17) |
| 12 | Text output | string literals only as arguments of `print`; `print_i32` | owner (Q3) |
| 13 | Compile time | everything works there, also directly in blocks; types in immutable `let` only | owner (Q5, Q18) |
| 14 | Compile-time output | one note per evaluation | owner (Q12, Q13) |
| 15 | Name tools | `print_tokens` and `join_names`, at compile time only | owner (Q22), proposed (details) |
| 16 | Keywords | `if`, `while`, `return`, `break`, `continue` reserved; the rest contextual | owner (K), proposed |

### 1. The milestone

Milestone 4.1 is one slice without sub-slices. Interim states between its tasks are "not supported yet" (`E0023`). It starts after the validation of Milestone 4 ([#502](https://github.com/mgerhold/backseat/issues/502)) and ends with a public release of the compiler and the VS Code extension, with example programs (owner Q8).

### 2. `Bool` and comparisons

- **The type** `Bool` is an intrinsic type of `core`, like `I32`, with the values `true` and `false`. There is no conversion from or to `I32`, and conditions must be `Bool`.
- **Comparisons** (proposed): `==`, `!=`, `<`, `<=`, `>` and `>=` are operators of `core` over `I32` intrinsics. They are in one non-associative group, so `a < b < c` is `E0079` (operators that need parentheses).
- **No `==` on `Bool` yet** (proposed): a transformer sees tokens, not types, and there is no overloading, so `==` can only mean the `I32` comparison. `a == b` on `Bool` is a type mismatch. This is resolved with concepts.
- A `Bool` can be transferred from compile time to runtime, and `$(…)` inserts it as `true` or `false` (proposed). `Bool` is not allowed in the signature of an extern function (proposed).
- `same_type` returns `Bool` instead of `I32` (owner Q21). Programs that use its number have to change.

### 3. Division

`/` and `%` join `*` in the group `Multiplicative`. Division truncates toward zero and the remainder has the sign of the left operand, as in C and Rust (proposed). A zero divisor, and `-2147483648` divided by `-1`, are a program error at compile time and a trap at runtime, until `Optional` exists.

### 4. Local variables

```text
let x = 3;
let limit: I32 = 100;
let mutable i = 0;
```

- A `let` always has an initial value. The type annotation is optional; without it, the variable has the type of its value.
- The name is visible from the next statement to the end of its block. A `let` may reuse any earlier name, in the same or an inner block (owner Q7). This is the rule of `comptime let`, and both kinds share one scope.
- A runtime variable may hold `I32`, `Bool` or `Unit` (proposed). A variable that holds a function is `E0023`.
- **In a compile-time context** of a runtime function, a runtime variable is `E0054`, like a parameter: it has no value there.
- Parameters stay immutable.

### 5. Assignment

- `name = value;` is a **statement**, not an expression (proposed), so `if a = b { … }` is a syntax error, with the help "use `==` to compare".
- The target is a variable declared with `let mutable`. Assigning to an immutable variable, a parameter or a compile-time binding is `E0088`. The value must have the variable's type.
- Compound assignment is not part of this milestone (owner Q16).

### 6. Blocks and `if`

- A plain block `{ … }` is an expression: statements, then an optional tail expression that gives its value, or `Unit` without one. Each block is a scope (proposed; `if` and loops need such blocks anyway).
- `if condition { … } else { … }` is an expression. `else` may be followed by another `if`. The braces are required.
- Both branches must have the same type; `Never` fits any type. Without `else` the value is `unit`, so the branch must have type `Unit` or `Never`.
- All branches are checked. A `comptime` expression in a branch is evaluated when the function is checked, even if the branch never runs, by the lexical rule of [decision 0009 §5](0009-compile-time-expressions.md#5-nested-compile-time-code).

### 7. Loops

- `while condition { … }` has type `Unit`, also for `while true` (owner Q15). `loop { … }` repeats until it is left; it has type `Unit` if a `break` leaves it and `Never` otherwise. The body of both must have type `Unit` or `Never`.
- `break` and `continue` refer to the innermost loop. There are no labels, and `break` takes no value (proposed).
- There is no `for`; it waits for library-defined iterators (owner Q1).
- At compile time, the step budget ends a runaway loop (`E0042`).

### 8. `return`, `break`, `continue` and `Never`

- All three are expressions of type `Never`. `return` takes an optional value, which extends as far to the right as possible and must have the function's return type; `return` alone means `return unit`. They may be the right operand of an operator: `a + return 1` is valid.
- `Never` is an intrinsic type of `core` without values. An expression of type `Never` is accepted where any type is expected.
- **Where `Never` may be written** (proposed): as a return type, including that of an extern function (`unsafe extern function exit(code: I32) ~> Never;`). Elsewhere it is `E0023`.
- A function returning `Never` must have a body of type `Never`; a body that can reach its end is a type mismatch.
- **In compile-time code** (proposed): `return` in a compile-time block ends the block. A `return`, `break` or `continue` cannot leave the operand of a `comptime` expression or the initializer of a `comptime let`. A `break` or `continue` without a loop it can refer to, and such a `return`, are `E0089`.
- Code after an expression of type `Never` is checked but not reported as unreachable (proposed).
- In transformer output, the three refer to the function and loop **at the insertion site** (proposed). A later library operator such as `?` depends on this.

### 9. Semicolons

- **Block-like expressions** are `if`, `while`, `loop`, `unsafe { … }` and plain blocks. One that begins a statement ends at its closing brace. If its type is `Unit` or `Never`, no `;` is needed (owner Q9); with any other type it must be the tail of its block or be followed by `;`.
- The statement ends there **regardless of what follows** (owner Q19), as in Rust. To continue the expression, put it in parentheses: `(if a { 1 } else { 2 }) + 3`.
- This amends the statement rule of [decision 0017 §5](0017-first-output-slice.md#5-unsafe-blocks) and #510: at the beginning of a statement, `unsafe { f }()` and `unsafe { g() } + 1` now need parentheses. Programs that relied on the old reading are rejected with that help; none changes its meaning silently.

### 10. Word operators

- An operator declaration accepts an identifier as its symbol, in every module (owner Q10): `export infix operator xor (Logic, left) = exclusive;`. It is imported like any operator: `import logic::operator xor;`. Keywords cannot be symbols.
- **A word operator is a name** (owner Q23, Q24), and ordinary lookup decides what the word means where it stands. If the innermost declaration of the name is an operator, the word is that operator, infix after a complete operand and prefix where an expression starts. If it is anything else, the word is an ordinary name and the operator is not available there, for infix and prefix operators alike.
- **Local variables and parameters** shadow a word operator (owner Q23), from the statement after the `let` to the end of its block:

  ```text
  let neg = 42;
  let a = neg 42;          // error: `neg` is the variable
  let and = true and true; // ok: the variable is not visible yet
  let b = true and true;   // error: `and` is the variable
  ```

  The error is `E0021` (an unexpected token), with a label on the declaration that shadows the operator and the help to rename it.
- **Module level** (owner Q24): word operators share the namespace of the module's declarations and imports, as precedence groups do ([decision 0032 §6](0032-operator-syntax.md#6-precedence-group-declarations)). A declaration or import shadows a word operator of the prelude silently. Two of them with one name in one module, such as an imported operator `xor` and a function `xor`, are `E0004` (defined more than once). An infix and a prefix operator may still share a word. Symbol operators keep their own rules.
- **The parser decides this without running code:** it sees written declarations, imports, parameters and `let`s. An injected function does not change how its module is parsed, because the grammar is fixed by then ([decision 0034 §9](0034-transformers-and-expansion.md#9-generated-code)). One that has the name of an active word operator can only be called by its path (proposed).
- **Generated code** follows the names at the insertion site, as for every plain name. Transformer output that uses `and` is therefore an error where a local variable `and` is visible. The transformers of `core` use no word operators, so they always work.
- **`#` does not bind a word operator yet** (agreed with the owner in the review): a marked name that resolves to an operator in the literal's module, such as `#and`, is `E0023` (not supported yet), ``binding an operator is not supported yet``, as `#+` is ([decision 0035 §2](0035-hygiene-bound-names.md#2-what-follows-the-marker)). The inserting module's parser would need the operator's precedence group, which it may not know. [#544](https://github.com/mgerhold/backseat/issues/544) designs this for symbol and word operators together, after this milestone. Until then, a library writes the operation without the operator:

  ```text
  `{ $(lhs) and $(rhs) }`                    // an error where a variable `and` is visible
  `{ if $(lhs) { $(rhs) } else { false } }`  // always works, and is lazy like `and`
  `{ #both($(lhs), $(rhs)) }`                // always works, but evaluates both operands
  ```

- `core` declares, with the new groups in relation to the existing ones (lowest first): `Pipeline`, `Disjunction` (`or`), `Conjunction` (`and`), `Inversion` (`not`), `Comparison`, `Additive`, `Multiplicative`, `Negation` (proposed). So `not a == b` is `not (a == b)`, and `a or b and c` is `a or (b and c)`.
- Their transformers expand to `if`, which makes `and` and `or` lazy:

```text
export infix operator and (Conjunction, left) = both;

function both(lhs: TokenSequence, rhs: TokenSequence) ~> TokenSequence {
    `{ if $(lhs) { $(rhs) } else { false } }`
}
```

- **No `let` in transformer output yet** (owner Q20): a variable declared there could capture a name in an operand without any message, because bound names ([decision 0035](0035-hygiene-bound-names.md)) cover references, not declarations. It is `E0023` until hygiene covers it. Injected function bodies are unaffected.

### 11. Omitted return type

`function greet(n: I32) { … }` means `~> Unit` (owner Q17), for every function with a body, static functions included, and for extern functions (proposed). The formatter keeps what was written. `main` must still return `I32`.

### 12. Text output

- **String literals** are written `"…"` on one line, in UTF-8, with the escapes `\n`, `\r`, `\t`, `\\`, `\"`, `\0` and `\u{…}` (proposed). A malformed literal is the lexical error `E0090`. Comment openers inside a literal have no meaning, and a literal is one token in token sequences.
- **`print("…")`** writes the bytes of its literal and adds no line break. `print` is an intrinsic whose argument must be written as a string literal. A string literal anywhere else, or another argument to `print`, is `E0091`.
- **`print_i32(value)`** is an ordinary function of `core`, written in Backseat over a non-exported intrinsic that writes one byte (proposed).
- Both are safe to call and return `Unit`.
- **Native code** writes through C's standard output (proposed), so output keeps its order relative to a program's own `putchar` calls. As in C, output still in the buffer is lost when a program traps.

### 13. Compile-time execution

- Everything in this record works in compile-time contexts: in functions called there, in hooks and attribute handlers, and directly in `comptime { … }` blocks, which so far accept no bindings. `inject` may be called in a loop; its effects follow each other in execution order.
- In compile-time-only code, a `let` may also hold a `TokenSequence` or a `Type`. A `let mutable` may hold a `TokenSequence` but not a `Type` (`E0023`; owner Q18).
- A variable that holds a `Type` follows the rules of `Type`-valued bindings: an uppercase name, and `T::make()` checked per call ([decision 0029](0029-parameter-dependent-paths.md)). Each pass of a loop binds it anew.
- A class expression in a loop creates a new type in each pass ([decision 0022 §2](0022-factories-and-identity.md#2-anonymous-class-expressions)). It may use immutable variables around it; using a mutable one is `E0023` (proposed).

```text
class Point {
    x: I32;
    y: I32;
}

class PointIndex {
    comptime {
        let mutable i = 0;
        while i < field_count(Point) {
            inject(`{
                function $(field_name(Point, i))() ~> I32 { $(i) }
            }`);
            i = i + 1;
        }
    }
}
```

This generates `PointIndex::x()`, which returns 0, and `PointIndex::y()`, which returns 1. The functions are in a class of their own because a field and a static function of one class cannot share a name (`E0004`).

### 14. Compile-time output

- `print` and `print_i32` called at compile time write to the output of the **current evaluation**: a compile-time block, a hook or attribute handler, a `comptime` expression or `comptime let`, or a transformer run (owner Q12, Q13).
- An evaluation with output yields **one note**, "compile-time output", labeled at the evaluation's site, with the text. It is given also if the evaluation fails and its edits are rolled back. Notes never make a compilation fail.
- Each evaluation reports once per analysis: a memoized result does not repeat its output, and the output of a run that is abandoned and repeated is discarded (proposed).
- Output is limited to 64 KiB per evaluation; the note says when it was cut (proposed).
- The language server shows it as an information diagnostic and never writes it to its own standard output.
- This needs no capability, because the text goes to the compiler's diagnostics and not to the environment (proposed). Other compile-time I/O stays in Milestone 6 ([#350](https://github.com/mgerhold/backseat/issues/350)).

### 15. Printing and joining names

Two compile-time-only intrinsics of `core` (owner Q22; details proposed):

- **`print_tokens(tokens: TokenSequence) ~> Unit`** writes the text of a token sequence to the compile-time output, in the form that messages and dumps use. It adds no line break.
- **`join_names(first: TokenSequence, second: TokenSequence) ~> TokenSequence`** returns one identifier that joins two: ``join_names(`{ get_ }`, field_name(Point, i))`` is `get_x` for the field `x`. Each argument must be exactly one identifier. Another argument, a bound name, or a result that is a keyword or no valid identifier is the program error `E0092`. The result is a plain name, resolved where it is inserted, and the naming convention is checked there as for any name.
- Calling either at runtime is `E0048` (a compile-time-only intrinsic called at runtime).

### 16. Keywords

- **Reserved** (proposed, by owner K): `if`, `while`, `return`, `break` and `continue`. A contextual reading is ambiguous: `if (a)` and `return (a)` read as calls, and `break` alone as a name.
- **Contextual:** `mutable` (after `let`, before a name), `else` (after the block of an `if`), `loop` (before `{`), and the word operators.

### 17. Representation

- BIR gains the types `Bool` and `Never`, Boolean constants, and the terminators `goto`, `branch` and `unreachable`. Variables are ordinary locals, and assignment is the existing assignment statement. Functions become real control-flow graphs, as architecture [§3.3](../architecture/architecture.md#33-bir) planned.
- The comparisons, `/`, `%` and byte output are intrinsics that the interpreter and native code both implement. The differential tests compare the two for every new operation.
- Every executed terminator costs one step of the budget, so each pass of a loop is counted.
- Values are copied. Moves, drops and storage markers come with Milestone 5; no rule here promises that a future class value is copied by `let` or assignment.

### 18. Diagnostics

Codes are assigned here; wordings are initial. `E0087` was reserved for decision 0036 and stays unused.

| Code | Meaning | Example |
| --- | --- | --- |
| `E0088` | an assignment to something that is not a mutable variable | `let x = 1; x = 2;` |
| `E0089` | an exit that has nothing to leave: `break` or `continue` outside a loop, or an exit out of a `comptime` operand | `function f() { break; }` |
| `E0090` | a malformed string literal | `"abc` |
| `E0091` | a string literal outside a call of `print`, or `print` without one | `let s = "a";` |
| `E0092` | names that cannot be joined | ``join_names(`{ 1 }`, name)`` |

The existing codes keep their meanings; `E0012` (mismatched types) covers conditions, branches and missing semicolons with a dedicated help.

### 19. Amendments

When this record is accepted, dated notes are added to: decisions 0005 (keywords, string literals, optional return type), 0008 (formatting of the new forms), 0009 (runtime `let`, scopes), 0010 (control flow in the interpreter), 0013 (bindings in blocks, statements), 0017 (§5), 0021 (splicing `Bool`, `same_type`), 0022 (class expressions and variables), 0031 (§14), 0032 (word symbols), 0033 (new items of `core`), 0034 (transformer output) and 0035 (§2 and §4: marked word operators); the design record (§2.1, §19, §20, §25.4) and the architecture document (§3.3). The roadmap is changed with this draft.

### 20. Reference program

`examples/everyday.bs`, which exits with status 0:

```text
function is_prime(n: I32) ~> Bool {
    if n < 2 {
        return false;
    }
    let mutable divisor = 2;
    while divisor * divisor <= n {
        if n % divisor == 0 {
            return false;
        }
        divisor = divisor + 1;
    }
    true
}

function count_primes(limit: I32) ~> I32 {
    let mutable count = 0;
    let mutable n = 0;
    loop {
        if n > limit {
            break;
        }
        if is_prime(n) {
            count = count + 1;
        }
        n = n + 1;
    }
    count
}

function report(label: I32, count: I32) {
    print("primes up to ");
    print_i32(label);
    print(": ");
    print_i32(count);
    print("\n");
}

function main() ~> I32 {
    report(100, comptime count_primes(100));
    report(1000, count_primes(1000));
    if is_prime(97) and not is_prime(99) { 0 } else { 1 }
}
```

It prints `primes up to 100: 25` and `primes up to 1000: 168`. The first count is computed at compile time and the second at runtime, by the same function. Companion fixtures cover each rule above, a class whose block injects one function per field in a loop, and compile-time output.

### 21. Acceptance criteria

- **C18:** The reference program prints the expected text and exits with status 0; the interpreter and native code agree on every new operation.
- **C19:** Branches, loops, exits and variables behave the same at compile time and at runtime, and a compile-time block generates declarations in a loop, with names built by `join_names`.
- **C20:** `and`, `or` and `not` are declared in `core`, evaluate lazily, and a user library can declare a word operator of its own. Local variables and module declarations shadow word operators.
- **C21:** Ill-typed conditions and branches, assignments to immutable variables, misplaced exits and misplaced string literals are diagnosed.
- **C22:** Compile-time output appears once per evaluation, as a note in the terminal and as an information diagnostic in the editor.
- **C23:** The formatter, the language server and the TextMate grammar support the new syntax; formatting stays idempotent.
- **C24:** The compiler and the VS Code extension are released.

### 22. Task plan

| # | Task | Needs |
| --- | --- | --- |
| 1 | BIR control flow (`Bool`, `Never`, branches), its interpreter and native code | — |
| 2 | Syntax: keywords, blocks, `if`, loops, exits, `let`, assignment, semicolons, omitted return type; formatter | — |
| 3 | Lexer: string literals; word symbols in operator declarations and expressions | — |
| 4 | Semantic analysis of variables, assignment, blocks and `if`; `Bool` in `core` | 1, 2 |
| 5 | Loops, exits and `Never` | 4 |
| 6 | Comparisons, `/`, `%`, and `and`, `or`, `not` in `core` | 3, 4 |
| 7 | Compile-time blocks with control flow; `Type` and `TokenSequence` variables | 5 |
| 8 | `print`, `print_i32`, compile-time output, `print_tokens` and `join_names` | 3, 5, 6 |
| 9 | Language server and TextMate grammar | 2, 3, 4 |
| 10 | Reference program, examples and companion fixtures | 5–8 |
| 11 | Validation, including the manual checks in VS Code | 9, 10 |
| 12 | Release of the compiler and the extension | 11 |

Tasks 1, 2 and 3 can start at once.

### 23. Out of scope

`for` and iterators; compound assignment; further integer types; a string type and operations on strings; class values, fields and methods; `match`; labeled loops and `break` with a value; binding operators with `#` ([#544](https://github.com/mgerhold/backseat/issues/544)); `==` on `Bool`; mutable parameters; panics and messages for traps; effects, permissions and other compile-time I/O.

## Alternatives

- **Start with Milestone 5** and add control flow on the way: mixes two large designs, and a borrow checker cannot be tested well without branches and loops.
- **Include simple class values** (owner Q4, rejected): needs copy rules before ownership is designed.
- **Word operators that cannot be shadowed** (first draft; owner Q23, rejected): a variable named like a prefix operator could be declared but never read.
- **Shadowing by local names only** (Q24, not chosen): a function named like an operator would be hidden by it without any message.
- **Built-in `and`, `or`, `not`** (owner Q10, rejected): simpler, but departs from library-defined operators.
- **Block-like statements that may continue after the brace** (owner Q19, rejected): the next line could change what a block means.
- **`let` in transformer output now** (owner Q20, rejected): a name clash would silently give a wrong result.
- **Exits as statements only** (Q11, not chosen): simpler, but a library-defined `?` needs them as expressions.
- **`while true` as an endless loop** (Q15, not chosen): needs no new form, but gives one literal condition a special type.
- **An error for `print` at compile time** (Q12, not chosen): less work, but metaprograms would have no output for debugging.

## Consequences

- Ordinary algorithms can be written, run at compile time and at runtime, and used to find bugs before Milestone 5.
- Five new reserved words break programs that use them as names.
- Milestone 5 finds branches, loops and mutable variables in BIR, and must extend, not replace, the rules for `let` and assignment.
- `Bool` shows the first practical limit of transformers without types: `==` works on one type only. Concepts or typed operators have to resolve this.
- More programs can run for a long time at compile time; the step budget limits them.
