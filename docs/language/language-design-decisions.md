# Backseat — Language Design Decisions

**Status:** Working design record  
**Last consolidated:** 2026-11-29  
**Scope:** Decisions made in the Backseat design discussions to date. This is a design baseline, not a finished language specification.

> **How to read this document**
>
> - **Decided** means we have agreed on the semantic direction or rule.
> - **Provisional** means the example spelling, API, or specific mechanism is illustrative and can change.
> - **Open** means we have not settled the issue, or the feature still needs a precise specification.
>
> Unless explicitly marked otherwise, statements in the numbered sections below are **decided design directions**. All code snippets are illustrative; several are deliberately not guaranteed to parse as written.

## 1. Goals and overall philosophy

- Backseat is a **compiled, statically typed, systems programming language** combining selected strengths of modern C++ and Rust.
- It also has an **interpreter for compile-time execution**; using a JIT is an implementation option, not a language requirement.
- The language is **expression-oriented**.
- **Value semantics**, explicit references, destructive moves, deterministic destruction, and borrow checking are fundamental.
- Compile-time reflection, token manipulation, AST transformations, and code generation are **first-class design goals from the beginning**, not optional afterthoughts.
- Object-oriented programming, implementation inheritance, and virtual dispatch are supported.
- There is **no separate built-in generic/type-parameter system** in the conventional C++/Rust sense. Compile-time parameters, type factories, and concepts serve the intended use cases.
- Keep the **compiler's irreducible language core small**. Put operators, patterns, type utilities, derives, and many abstractions in libraries when practical.
- Prefer explicit, understandable semantics over pervasive implicit conversions or hidden machinery.

## 2. Surface syntax and naming

### 2.1 Core spellings

| Purpose | Current spelling |
| --- | --- |
| Function declaration | `function` |
| Return type | `~>` |
| Binding | `let` |
| Mutable binding | `let mutable` |
| Mutable qualifier | `mutable` |
| Current object | `self` |
| Current enclosing class/type | `Self` |
| Immutable reference expression | `value@` |
| Mutable reference expression | `value@mutable` |
| Immutable reference type | `T@` |
| Mutable reference type | `T@mutable` |
| Safe reference dereference | `reference!` |
| Compile-time evaluation | `comptime { ... }` or `comptime expression` |
| Compile-time-only binding | `comptime let` |
| Class instance dispatch | `virtual` / `override` / `final` |
| Import from module | `import` |
| Expose module declaration | `export` |
| Class member access | `public`, `protected`, `private` |

- Type names start with **uppercase** letters; ordinary values and functions start with **lowercase** letters. Enforced as an error since Milestone 3b ([§2.3](#23-lexical-structure)).
- Compile-time functions or facilities that **produce a type** use uppercase names, e.g. `Array`, `TypeOf`, `ReturnTypeOf`.
- Enum variants use uppercase names.
- Boolean operators use **words**: `and`, `or`, `not`.
- No **function or method overloading**. Member names must resolve unambiguously.
- The assignment operator is a fixed core construct; other operators can generally be provided by libraries.

### 2.2 Receiver syntax

The enclosing class/type is spelled `Self`, matching the name of the current object `self`: `self` denotes the explicit instance receiver, `Self` the enclosing type (owner decision, 2026-12-26, [#379](https://github.com/mgerhold/backseat/issues/379)). Because the receiver can be borrowed or consumed, `self` expresses the instance itself without implying pointer or reference semantics; the capitalization separates the instance from its type.

> **History:** earlier versions of this record used `Self`; the owner decision of 2026-12-04 ([#156](https://github.com/mgerhold/backseat/issues/156)) renamed it to `This`, matching a current object `this`. The owner decision of 2026-12-26 ([#379](https://github.com/mgerhold/backseat/issues/379)) reverses #156: the spellings are `self` and `Self` again, everywhere in this record. Milestone 3b implemented `This` ([decision 0020 §5](../decisions/0020-classes-and-type-values.md#5-self)); since #379, `Self` has exactly its rules and `This` is an ordinary name.

Instance methods explicitly declare their receiver. A method without a receiver is static.

```rust
class Counter {
    function read(self@) ~> I32 { /* ... */ }
    function increment(self@mutable) { /* ... */ }
    function consume(self) { /* ... */ }

    function create() ~> Self { /* static method */ }
}
```

- `self` consumes the receiver by value.
- `self@` borrows it immutably.
- `self@mutable` borrows it mutably.
- Ordinary calls do **not** silently borrow or dereference values to fit a receiver or parameter.
- Some **library-defined operators**, including a callable-object invocation operator, may deliberately expand to code that performs borrowing.

### 2.3 Lexical structure

> **Decided** in [decision 0005](../decisions/0005-milestone-1-grammar.md). The record is authoritative for the details, the full grammar of the Milestone 1 subset and the rules marked provisional there (literal type, built-in `I32` scope, empty parameter lists, absence of statements and separators). [Decision 0009](../decisions/0009-compile-time-expressions.md) amends it for Milestone 2 with the keywords `comptime` and `let`, the `;` token and the `comptime let` statement. For Milestone 3a, [decision 0013](../decisions/0013-compile-time-blocks.md) adds compile-time blocks among the declarations, expression statements, the built-in type `Unit` and the keyword `unit` for its value (both spellings provisional), and [decision 0016](../decisions/0016-token-sequences-and-inject.md#tokens) adds the tokens `` `{ `` and `` }` ``, which open and close a token-sequence literal (provisional spelling).

- **Source text** is UTF-8. Whitespace is space, tab, `\n` and `\r\n`; a lone `\r`, other Unicode whitespace and a byte order mark are errors (the byte order mark provisionally).
- **Comments:** `//` line comments up to the end of the line, and `/* */` block comments, which **nest**. Doc comments are not specified yet; `///` and `/** */` are ordinary comments for now. *Amended 2026-12-29 by [decision 0033 §13](../decisions/0033-core-library-and-prelude.md#13-locations-inside-core) ([#478](https://github.com/mgerhold/backseat/issues/478), accepted 2026-12-29): a line comment starting with exactly `///` directly above a declaration is its **doc comment**, shown in hover; lexically it stays a line comment, so no program changes meaning. `//!`, `/**` and `/*!` stay ordinary comments.*
- **Identifiers** follow Unicode UAX #31 (XID_Start or `_`, then XID_Continue) and must be in Unicode Normalization Form C; names are compared by their exact text. A lone `_` is not an identifier. The uppercase/lowercase naming convention of [§2.1](#21-core-spellings) is not enforced by the lexer or parser. Since Milestone 3b it is enforced as an error by semantic analysis, for both halves (`E0055`; [decision 0019 §12](../decisions/0019-milestone-3b-plan.md#12-naming-convention)): types, type-producing functions and `Type`-valued parameters and bindings are uppercase; other functions, parameters, bindings and fields are lowercase; extern function names are exempt.
- **Keywords** are reserved only when the feature that uses them is introduced; currently `function`, `comptime` and `let` are reserved ([decision 0009](../decisions/0009-compile-time-expressions.md#1-keywords)), and `unit`, provisionally ([decision 0013](../decisions/0013-compile-time-blocks.md#6-keywords)). Since Milestone 3b, `class` and the access keywords `public`, `private` and `protected` are reserved as well, the latter before access control exists ([decision 0020 §2](../decisions/0020-classes-and-type-values.md#2-parsing-and-recovery)), and `::` is a token ([decision 0020 §8](../decisions/0020-classes-and-type-values.md#8-paths)). `I32` is an ordinary name, not a keyword. Since Milestone 4, `true` and `false` are reserved ([decision 0033 §8](../decisions/0033-core-library-and-prelude.md#8-the-prelude-directive)), while the words of operator, precedence and prelude declarations and of operator imports are contextual keywords ([decision 0032 §4](../decisions/0032-operator-syntax.md#4-keywords-and-how-declarations-are-recognized)).
- **Integer literals** are decimal, hexadecimal (`0x`), octal (`0o`) or binary (`0b`), with lowercase prefixes, `_` allowed only between two digits, and no leading zeros in decimal literals. Malformed literals are lexical errors. Whether a literal's value fits its type is checked by semantic analysis, not by the lexer.
- **Symbol characters** that are not core punctuation were lexed as single-character tokens until Milestone 4, except for the fixed multi-character tokens (`~>`, and `` `{ `` and `` }` `` of [decision 0016](../decisions/0016-token-sequences-and-inject.md#tokens)); how they combine into user-defined operators was left to operator declarations ([§19](#19-operators-patterns-and-the-prelude)).
  *Milestone 4* (accepted 2026-12-29; [decision 0031 §2](../decisions/0031-milestone-4-plan.md#2-tokenization)): every maximal run of adjacent symbol characters is one token; the fixed multi-character tokens (`::`, `~>`, `//`, `/*`, `$(`, `` }` ``) and the reserved hygiene marker are matched first; adjacent operators need a space (`x * -1`), and `x*-1` is the operator `*-`, diagnosed with the help "add a space"; tokenization never depends on the active operators. Implemented by #489.

## 3. Values, ownership, and moves

- Classes have **value semantics**. Values are not inherently heap-allocated or reference-like.
- Moving an owned value is **destructive**: the source is no longer a usable initialized value.
- Copying is **opt-in**, via a concept or generated capability (the precise standard-library name remains provisional).
- A type with a **custom destructor cannot be copyable**.
- A **whole-object move from an immutable binding** is allowed, subject to ownership rules.
- **Partial moves** of fields are allowed only from mutable objects and are forbidden for classes with custom destructors.
- A partially moved field may be reinitialized, restoring the enclosing object's complete state.
- Moving out an entire inherited base subobject is forbidden; implicit slicing is not allowed.
- Lifetime and initialization checks apply statically, including to partially moved or partially initialized objects.

## 4. References and borrowing

- Safe references are **non-null** and governed by a borrow checker.
- `T@` is an immutable reference. It is freely copyable, subject to the lifetime of the referent.
- `T@mutable` is an exclusive mutable reference. It is **move-only**, but can be **reborrowed**.
- Mutable references can be **implicitly reborrowed as immutable references** in all relevant contexts.
- The compiler does not implicitly borrow an ordinary value or implicitly dereference a reference for an **ordinary function or method call**.
- Explicit postfix operations are used to make those actions visible:

```rust
person@.greet();          // method with self@ receiver
person@mutable.update();  // method with self@mutable receiver
let name = person_ref!.name;
```

- The borrow checker follows Rust-like ownership/lifetime principles, including non-lexical borrow lifetimes as a design direction.
- Temporary values may be borrowed, with lifetime extension where proven safe.
- Temporaries may also be mutably borrowed when safe.
- Borrowed values must not outlive their referents.
- Lifetimes are part of types when needed to express references and relationships between borrows.
- Follow **Rust-style lifetime elision** for trivial function signatures: one input lifetime can determine the relevant output lifetime; otherwise require explicit annotations to express relationships. Exact lifetime annotation syntax is **open**.
- This lifetime-elision rule also applies to **opaque return types that capture borrowed data**.

### 4.1 Comparing references

- Equality using `==` applies to values only when the relevant equality concept is satisfied; it is **not an identity comparison for references**.
- References do **not** directly support `==`.
- The standard-library operation `std::refers_to_same(a, b)` compares whether two references designate the **same subobject**.
- Its arguments must have **identical reference types**; it does not implicitly upcast references to perform the comparison.

## 5. Initialization and destruction

- Objects may be **declared before full initialization**, including under immutable bindings.
- Fields can be initialized one by one in declaration order. Already initialized fields may be used safely before the whole object is complete.
- Instance methods require a **fully initialized receiver**.
- Constructors are **ordinary static functions** returning `Self`; object construction uses a `Self { field: value }`-style initializer.
- Inherited bases must be explicitly initialized before fields, in their required order.
- Initialization order is fixed by declarations and must be respected by the initializer.
- Destruction runs in the **reverse of initialization order**, including base subobjects.
- Compiler-generated cleanup also handles **partially initialized objects** correctly.
- A class can have **at most one destructor**.
- A destructor is written with dedicated `destructor` syntax. It has an implicitly mutable receiver; no separate virtual destructor mechanism.
- Destructors are **infallible**. Their effects are tracked/inferred like other functions.
- Destruction occurs regardless of whether the original binding was immutable.
- An owned value can be destroyed early through an ordinary consuming standard-library function, provisionally `std::destroy(value)`.

```rust
class Resource {
    destructor {
        // Cleanup; implicit mutable receiver
    }
}
```

## 6. Classes, members, and inheritance

> **Milestone 3c subset** planned 2026-12-24 in [decision 0024](../decisions/0024-milestone-3c-plan.md) (*accepted* 2026-12-25): no member access control until instances. Every member is usable wherever its class is visible, and `public`, `protected` and `private` stay "not supported yet". When access control comes with instances (Milestone 5), members are private by default as decided below, and programs such as `examples/reflect.bs` will need `public`; this is an accepted breaking change ([decision 0024 §5](../decisions/0024-milestone-3c-plan.md#5-visibility-and-member-access)).

> **Refined 2026-12-27** by [decision 0026](../decisions/0026-initialization-hooks-and-edit-ownership.md) ([#377](https://github.com/mgerhold/backseat/issues/377); *accepted* 2026-12-27): `init { … }` stands directly after the imports and contains only registration statements `on_class_complete(<handler>);`, checked statically, so nothing in an initialization runs and its order is unobservable; registrations are valid only directly in `init` or in a module-level block; the event "class complete" is raised when construction passes a class's last member, and for a class injected at the module level when its block commits; each hook run is a unit `<class>::hook@L:C` in its own transaction and may inject fields and static functions at the end of its class; a violation of module ownership is an internal error of the host, since no source form can reach it in 3c.

- **Class members are private by default**.
- The class access modifiers are `private`, `protected`, and `public`.
- Private access is **class-private**, not module-private, except for the special test privilege described later.
- Only **public inheritance** is supported.
- **Multiple implementation inheritance** is supported.
- There is no separate built-in `interface` construct.
- Inheritance and member lookup cannot silently hide an inherited declaration.
- Conflicting inherited member names from unrelated origins are diagnosed when the class is finalized, **even if a member is private**.
- A **diamond involving stateful shared base subobjects is rejected**.
- A diamond through a **stateless base** is allowed, represented once.
- A derived class cannot move out an inherited base subobject as a separate value.

### 6.1 Virtual methods

- Virtual methods are introduced with `virtual`.
- Overriding a virtual method requires an explicit `override`.
- `final` on a method denotes a final override; redundant `final override` is not necessary.
- Introducing a method as `virtual final` is not allowed.
- `final class` is supported.
- `abstract function` implies virtual and makes a class abstract if not implemented.
- `abstract override` is allowed.
- Overrides must use the **same receiver and parameter types**.
- Reference return types may be **covariant** when the subtype relationship permits it.
- If unrelated inheritance paths contribute competing overrides of the same original virtual method, the most-derived class must explicitly resolve the conflict.
- An explicitly qualified base-method call **bypasses dynamic dispatch**.
- Virtual methods may borrow their receivers (`self@`, `self@mutable`) but **cannot consume `self`**.

## 7. Thin references, virtual references, and runtime type checking

- Safe references to an exact static type may use a **thin representation**.
- Dynamic dispatch uses an explicit **fat virtual reference**, provisionally `Animal@virtual` or `Animal@virtual mutable`.
- Only classes with virtual methods may be used as virtual class references.
- When the full derived type is known, a reference can be **implicitly upcast to a virtual base reference**.
- A thin reference to an already-erased base, such as `Animal@`, **cannot subsequently be promoted** to a fat virtual reference: the required dynamic-type information is lost.
- Runtime-checked downcasts and cross-casts return an `Optional` reference of the appropriate mutability and lifetime. The result is a thin reference to the checked target type.
- Runtime type information is intended to be **lightweight**, supplying what checked conversion and dynamic dispatch need without assuming a heavyweight universal RTTI system.
- Runtime type matching integrates with `match` through a **standard-library-defined pattern**, not a new special-purpose `is` keyword.

```rust
match animal {
    Is(Dog, dog) => dog.bark(),
    Is(Cat, cat) => cat.meow(),
    _ => {}
}
```

*`Is` and the syntax above are provisional.*

### 7.1 Concept-constrained dynamic references

- References may carry additional concept guarantees, with provisional syntax such as:

```rust
Animal@virtual(std::Sendable, Serializable("to_json"))
```

- This is not limited to marker concepts. A concept may specify **callable operations** available through a dynamically dispatched reference.
- Such operations can be dynamically dispatched even if they are **not virtual methods declared on the base class**, provided the concept explicitly exposes them and the required metadata is available.
- Concept-provided callable names share the ordinary method namespace; ambiguities are errors.
- Concept constraints may also be applied to **non-polymorphic references**.

## 8. Enums, variants, and pattern matching

- Algebraic enums / tagged unions are **built-in**.
- Each variant has its **own nominal type** as well as being a member of its parent enum.
- Variants can be named and used as types, and implicitly converted to the enclosing enum. Conversion in the opposite direction must be checked.
- Pattern matching narrows an enum to the selected variant.
- Variants may define methods. Parent-enum methods are also available on variants.
- Variant methods may not hide/collide with inherited parent-enum method names, and there is no virtual override relationship between them.
- Enum variants can be extended by authorized compile-time hooks **until enum finalization**, but not afterwards.
- The compiler may optimize the enum representation; explicit representation/layout facilities are needed for interop.
- `match` must be **exhaustive** where exhaustiveness is statically checkable, even if its result is discarded; `_` is the fallback/wildcard.
- Matching an **owned value** follows move/copy semantics for payloads.
- Matching `value@` or `value@mutable` borrows payloads with matching mutability.
- There is **no implicit Rust-style binding-mode magic** as the initial design: the chosen scrutinee form determines ownership/borrowing.
- Destructuring is available for classes where member visibility permits it.
- `let` patterns must be **irrefutable**; conditional matching uses `if let` or `while let`.
- Guards and `or` alternatives are supported, with consistent bindings required across alternatives.
- **Library-defined patterns** are implemented through AST transformations.
- Custom patterns must be **pure** and do not count as exhaustive unless exhaustiveness can be established.

## 9. Functions, calls, and closures

- Functions use `function`; return types use `~>`.
- Return types may be inferred at the definition site in suitable cases, akin to a constrained C++ `auto` model, rather than a fully generalized inference system.
- Function and method **overloading is not supported**.
- Ordinary function/method arguments are not silently borrowed or dereferenced.
- Function pointers carry relevant **effect guarantees**.
- *Decided in [decision 0005](../decisions/0005-milestone-1-grammar.md#8-grammar):* a function's name used without a call is a valid expression that denotes the function as a value of a function type; it is never called implicitly. `function main() ~> I32 { answer }` is therefore a type mismatch, not a syntax error.
- *Milestone 3a.1 ([decision 0017](../decisions/0017-first-output-slice.md#2-function-parameters)):* parameters are written `name: Type`, comma-separated with an optional trailing comma; they are immutable runtime values and cannot be used in compile-time contexts.

### 9.1 Lambdas and captures

- Each lambda expression creates a **distinct anonymous nominal class/type**.
- Captures are **automatic by value** by default, using copies or moves as appropriate.
- Captured fields are immutable by default, even if the source binding is mutable.
- An explicit capture list can override capture expressions and mutability, including explicit borrows:

```rust
[counter = counter@mutable, snapshot = compute()] () => {
    /* ... */
}

[mutable counter = counter] () => {
    /* mutate captured counter */
}
```

- The compiler derives the closure's call receiver from its behavior, analogous to Rust's `Fn`, `FnMut`, and `FnOnce`: immutable borrow, mutable borrow, or consuming call.
- A **library-defined call operator** lets users write `callback()` and can expand into the correct explicit borrow/reborrow. A mutable binding is needed when invoking a closure that mutates its captures.
- Non-capturing lambdas can implicitly convert to compatible typed function pointers, respecting effect guarantees.

## 10. Type expressions, type factories, and inference

> **Milestone 3b subset** planned in [decision 0019](../decisions/0019-milestone-3b-plan.md): the built-in type `Type` (provisional spelling); type names are compile-time values of type `Type`; type positions accept names, compile-time calls, paths such as `P::Make()` and anonymous `class { … }` expressions ([decision 0020 §7](../decisions/0020-classes-and-type-values.md#7-type-positions)), each call or class expression its own invocation; factories are compile-time-only functions that return an anonymous `class { … }`; sharing uses the built-in intrinsic `Memoize(F)` (provisional, until `std` exists; spelled uppercase since [decision 0020](../decisions/0020-classes-and-type-values.md#10-naming-convention)) keyed by its arguments; the creation of a fresh type is logged per innermost unit and occurrence, so re-analysis keeps its identity, and a logged type is reused only if its inputs are equal; a class may not contain itself by value ([decision 0022](../decisions/0022-factories-and-identity.md), amended 2026-12-22).

> *Accepted 2026-12-27* ([decision 0029](../decisions/0029-parameter-dependent-paths.md), [#359](https://github.com/mgerhold/backseat/issues/359)): a factory may call the static functions of its type parameters, `function Wrap(T: Type) ~> Type { class { inner: T::Make(); } }` (factory composition). The body is still checked once; what depends on `T` is checked each time the factory runs, with the same diagnostics.

- **Types are first-class compile-time values**.
- A type name in compile-time code can denote a reflected type value (e.g. `TypeInfo`).
- Type positions are **implicitly compile-time contexts**:

```rust
let items: Array(I32, 10);
```

- Parameterized types are produced by **compile-time type factories**, rather than a dedicated generics feature.
- A user-defined type factory produces a **fresh nominal type on each invocation** unless sharing is explicitly arranged.
- Shared identity is possible using a **standard-library memoization facility**, provisionally `std::comptime::memoize(FreshArray)`, usable across modules.
- Memoization is explicit, keyed to the callable/factory; keys require well-defined equality/hash behavior, and memoized results must be suitable for caching/copying.
- Function specialization can use compile-time parameters. Library-provided deduction mechanisms may infer such parameters from runtime argument types where feasible.
- Integer literals initially have a **fixed default type** (provisionally `I32`), with context-sensitive conversion where the expected type is known.
- There is no generalized implicit conversion of arbitrary values merely to satisfy an argument type.
- Standard fixed-size arrays are intended to be constructed via facilities such as `Array(I32,10)::new()`, `::filled_with(...)`, and `::generated_by(...)`, subject to concept requirements.

## 11. Concepts, conformance, and generated behavior

- Concepts are **library-created, first-class compile-time constraint objects**, not a separate large generic language subsystem.
- Concepts can be **parameterized**.
- Concept predicates can apply to reflected types **or other reflected entities**, such as methods, expressions, and modules. This is not restricted to types.
- Concepts provide **constraints and guarantees**, not default method implementations by themselves.
- **Generated implementations/derives are separate transformations**.
- Concepts can support both **structural satisfaction** and **explicit opt-in conformance**; those distinctions are inspectable.
- For explicit conformance, use an **orphan rule**: the current module must own either the type or the concept.
- A derived class normally inherits explicit conformance but must still satisfy the concept's conditions.
- The compiler-recognized thread-safety concepts `std::Sendable` and `std::Shareable` are exceptions: **each derived class must opt in explicitly**.
- Concepts define which member visibilities are acceptable for satisfaction.
- Explicit conformance checks occur at an appropriate **finalization/checkpoint**, not while a declaration is legitimately incomplete.
- Without overloading, method-name conventions may support parameterized method requirements; there is no special per-concept method mapping mechanism.
- Some semantic promises that cannot be generally proven (e.g. cancellation safety) may need an **explicit unsafe opt-in**.
- Equality/hash concepts and derivation can use ordinary attributes and compile-time AST generation.

## 12. Opaque return types

- Functions can return an **opaque type constrained by concepts**, with provisional syntax:

```rust
export function make_predicate() ~> opaque(Callable(I32, Bool)) {
    let threshold = 10;
    (value: I32) => value > threshold
}
```

- Opaque types provide **static abstraction**, not automatic type erasure or dynamic dispatch.
- Each opaque return declaration introduces a **distinct nominal opaque identity**, even if another function has the same constraints and hidden concrete type.
- **Each compile-time specialization** of the declaration may have a different hidden concrete type. Repeated use of the same specialization yields the same opaque type identity.
- Each specialization must resolve to **exactly one concrete underlying type**. Multiple return branches cannot implicitly synthesize a union or polymorphic wrapper. A compile-time condition may eliminate branches through specialization.
- Consumers can use **only capabilities explicitly exposed** by the declared concepts, even if the hidden concrete type supports more.
- This restriction includes copyability, `Sendable`, `Shareable`, etc. **Moving** remains supported because all owned values are movable under the language's ownership rules.
- Lifetimes of captured references must be expressed in the API, using Rust-style elision in trivial cases and explicit annotations otherwise.
- An opaque return type can be **named and reused elsewhere using reflection**, rather than inventing a separate nominal opaque-type declaration feature.
- For example, a prelude type-producing helper can give the returned opaque identity:

```rust
export function create_token() ~> opaque(TokenConcept) { /* ... */ }

export comptime let Token = ReturnTypeOf(create_token);

export function consume_token(token: Token) { /* ... */ }
```

*The `opaque(...)` spelling, constraint syntax, and exact helper signatures remain provisional.*

## 13. Reflection and type inspection

> **Milestone 3b subset** planned in [decision 0019](../decisions/0019-milestone-3b-plan.md): four intrinsics over `Type` values, `field_count`, `FieldType`, `field_name` and `same_type` (`FieldType` uppercase since [decision 0020](../decisions/0020-classes-and-type-values.md#10-naming-convention), because it produces a type), instead of the reflection hierarchy below; they inspect and do not edit. Their details (BIR, host methods, `E0056`) are decided in [decision 0021](../decisions/0021-reflection.md#1-the-reflection-intrinsics).

- Reflection returns a general `std::MetaInfo` value or equivalent base reflection abstraction, with **specialized reflected information** such as `TypeInfo`, `ClassInfo`, `FunctionInfo`, `FieldInfo`, and `ModuleInfo`.
- The caller may need to **pattern-match** the general reflection result to establish that it is a particular kind of entity before accessing kind-specific properties.
- Reflection has both **read-only semantic inspection** and **authorized AST-editing** facilities.
- The expression `reflect(I32)` and the compile-time value of the type name itself can yield the same reflected type information; a lint may flag redundant use.
- The standard library/prelude should provide shortcuts such as:
  - `ReturnTypeOf(function)` — returns a function's declared return type;
  - `TypeOf(expression)` — returns the static type of an **unevaluated expression**.
- `TypeOf` is intended as a **library-defined AST transformation**, not a new intrinsic keyword like C++ `decltype`.
- **`TypeOf` never executes the expression it inspects.** It does not move, copy, or borrow runtime values merely to inspect the type.
- However, compile-time evaluation **necessary to determine the expression's type** is permitted under the ordinary compile-time permission and effect rules:

```rust
comptime let T = TypeOf(create_array(comptime calculate_size()));
```

- The outer `create_array(...)` call is not executed. The inner `calculate_size()` may execute at compile time if required to resolve the type.

## 14. Compile-time execution and runtime boundary

> **Milestone 2 subset** decided in [decision 0009](../decisions/0009-compile-time-expressions.md): `comptime <expression>` (lowest-precedence prefix, core syntax) and the statement `comptime let <name> = <expression>;` with Rust-style shadowing; a binding used at runtime is an error; only `I32` values are transferred to runtime (provisional); every compile-time evaluation runs once per compilation, in source order within a body. `comptime { ... }`, runtime `let` and type annotations on bindings are not supported yet. The rules marked provisional there are not long-term semantics.

> **Milestone 3a subset** decided in [decision 0013](../decisions/0013-compile-time-blocks.md): `comptime { … }` among the declarations only, as an unnamed declaration named `comptime@L:C` in diagnostics; inside it, expression statements and an optional tail expression whose value is discarded, without bindings; expression statements in function bodies; the built-in type `Unit` with the value `unit` (provisional spellings), not transferable to runtime. Compile-time blocks in function bodies stay unsupported.

- `comptime { ... }` is an **expression** as well as an execution context.
- A standalone `comptime` expression evaluates at compile time, including when written within an otherwise runtime function.
- `comptime let` declares a **compile-time-only binding**, available to subsequent compile-time code within lexical scope.
- Ordinary runtime code cannot directly access a compile-time-only binding; values must cross the boundary through an **explicit `comptime` expression/transfer**.
- Only values suitable for transferring between compile-time and runtime may cross that boundary (a concept/guarantee is envisaged).
- Nested **lexical `comptime` blocks are forbidden**, keeping the execution model and AST transactions understandable.
- Compile-time execution may call ordinary functions where their effects and permissions permit it.
- Compile-time code may, when explicitly authorized, interact with the environment or request **interactive input**.
- Permissions are restricted by default: filesystem, networking, allocation and other relevant capabilities are controlled by an explicit permission/effect policy.
- The compiler does **not** arbitrarily execute side-effecting functions just because an expression happens to be constant.
- Automatic constant evaluation is permitted for specifically marked/eligible functions, including appropriate standard-library primitives.
- A compile-time interpreter is required; optional JIT compilation is an implementation strategy.

## 15. Token sequences, ASTs, and generated declarations

> **Milestone 3a subset** decided in [decision 0016](../decisions/0016-token-sequences-and-inject.md): token-sequence literals `` `{ … }` `` whose contents stay unparsed tokens, of the compile-time-only built-in type `TokenSequence` (both spellings provisional), which functions may return and `comptime let` may bind but which can't be transferred to runtime; `inject(tokens: TokenSequence) ~> Unit` injects one or more function declarations at the originating compile-time block, and only while a block runs; duplicates fail the block; compile-time blocks run first, in source order, and a name injected only by a later block is an unresolved name with a note; ordinary `comptime` expressions are evaluated after all blocks; generated names resolve at the injection site, without hygiene. Rules fixed by decisions [0013](../decisions/0013-compile-time-blocks.md), [0014](../decisions/0014-transactions-and-compile-time-blocks.md) and [0015](../decisions/0015-capability-gate.md) are cited there.

> **Milestone 3b subset** planned in [decision 0019](../decisions/0019-milestone-3b-plan.md): `$(…)` inside a token-sequence literal splices a compile-time value (`I32`, `TokenSequence` or a named type; provisional spelling); `inject` in a class-level compile-time block inserts fields and static functions into the class. [Decision 0021](../decisions/0021-reflection.md#3-the-splice-token) fixes the token `$(`, what may be spliced (`E0057`) and the provenance of spliced tokens.

> **Milestone 4** planned 2026-12-29 in [decision 0031](../decisions/0031-milestone-4-plan.md) (accepted 2026-12-29; [decision 0031 §9](../decisions/0031-milestone-4-plan.md#9-transformers-and-expansion)–[decision 0031 §11](../decisions/0031-milestone-4-plan.md#11-hygiene)): an operator's meaning is a compile-time **transformer function** that receives the operands as token sequences, each spliced as one unit, and returns the replacement tokens; generated code is parsed with the operator set of the module where it is inserted, and operator, precedence and prelude declarations in generated code are rejected. **Explicitly bound identifiers** are marked inside the literal (illustrative spelling `` `{ #combine($(lhs), $(rhs)) }` ``): the marked name or path is resolved where the literal is written, when the literal is evaluated, and becomes one bound token that refers to that declaration (a function, type or class, also one that is not exported) wherever the code is inserted. Unmarked names keep resolving at the injection site, and `$(…)` keeps its meaning.

> **Hygiene** decided 2026-12-29 in [decision 0035](../decisions/0035-hygiene-bound-names.md) (*accepted* 2026-12-29): the marker is `#` (`` `{ #combine($(lhs), $(rhs)) }` ``); a marked name is resolved statically when the literal's enclosing body is checked, as the same name written there; functions, extern functions, static functions, classes and intrinsics can be bound, not parameters, bindings, modules or groups; the bound token is valid where a name refers to something and is not checked for `export` where the code is inserted. A negative `I32` is spliced as a prefix `-` inside an invisible group.

- Compile-time code can create, inspect, combine, transform, and reuse **token sequences**.
- `inject(...)` is presented as a compile-time-only **function/intrinsic**, not special statement syntax; it can only be called from within `comptime` execution.
- When a helper called by compile-time code injects declarations, insertion happens at the **originating compile-time call site**.
- Duplicate declarations injected into one class or module are errors.
- Identifier handling uses a mixed model:
  - Ordinary generated identifiers resolve at the **injection site**.
  - **Explicitly bound identifiers** preserve their generation-site referents (hygiene where requested).
- AST nodes and reflection handles can be manipulated through ordinary compile-time APIs. General AST handles can be inspected/pattern-matched to concrete AST node kinds.
- Full structural editing is intended, including changing function bodies and adding, removing, or replacing entire declarations/classes.
- An AST node maintains **stable identity across editing operations** such as rename or movement.
- Removing/replacing a node **detaches the original** into an independently owned AST value; its replacement gets a new identity.
- ASTs may temporarily be **semantically invalid** during a transformation. Semantic queries then return **recoverable errors** instead of forcing an immediate rollback.
- One `comptime` block is one **AST-edit transaction**.
- If compile-time execution fails with an **uncaught error**, its AST changes are rolled back; the compiler preserves the original subtree inside a diagnostic/error wrapper for tooling.
- **External side effects are not rolled back** by an AST transaction.
- No automatic rollback occurs merely because the AST is temporarily semantically invalid.
- The compiler validates declarations at well-defined **checkpoints/finalization phases**.

## 16. Classes, modules, and lifecycle hooks

> **Milestone 3b subset** planned in [decision 0019](../decisions/0019-milestone-3b-plan.md): classes with fields, class-level compile-time blocks and static functions (called `Point::seen()`), without instances; a class is built sequentially, so a block sees the members written before it and earlier injections, while a module-level block sees all written declarations and earlier injections. [Decision 0021](../decisions/0021-reflection.md#10-the-state-of-a-partially-built-class) fixes the state of a partially built class: its written members up to its first unfinished block plus its injections, with field types fixed once in source order. Hooks follow in Milestone 3c.

> **Milestone 3c subset** planned 2026-12-24 in [decision 0024](../decisions/0024-milestone-3c-plan.md) (*accepted* 2026-12-25): at most one `init { … }` per module (provisional spelling); all initializations run before any processing, in a fixed order chosen by the implementation, and may only register hooks: `inject` is rejected and no capabilities are granted. One event, "class complete", raised after a class's written members and blocks, before other code sees the class as complete; a handler is a function `(T: Type) ~> Unit` that may inject members into that class in its own transaction. Hooks are registered through a compile-time intrinsic (no reflected handles yet) in `init` and in module-level blocks, for the module's own classes; a block's registration applies to the classes after it. A compile-time request into another module first constructs it to Finalized; a block edits only its own module, a hook only the module that registered it, and Finalized modules reject edits ([decision 0024 §7–§10](../decisions/0024-milestone-3c-plan.md#7-cross-module-construction)).

- Compile-time hooks may observe and customize **class and module lifecycle events**.
- Hook registration is **explicit opt-in**, using compile-time library calls and reflected class/module handles rather than magic implicit behavior.
- Hooks execute in their **registration order** and apply only to **future events**, not retrospectively.
- A class is built **sequentially**: each compile-time block sees declarations already introduced, and `reflect(Self)` can inspect a **partially built** class.
- Module reflection tracks lifecycle state, conceptually **NotStarted → Processing → Finalized**.
- A module has a dedicated **early initialization phase**; exact preamble syntax is not yet fixed.
- All modules are discovered first. Each module initializes **exactly once**, in an **unspecified order**; **all module initialization completes before ordinary processing** starts.
- Initialization is intentionally narrow: it is intended for setup/hook registration, not arbitrary AST edits or filesystem/network/environment side effects.
- Initialization can register hooks **only for its own module**; cross-module hook registration is not allowed.
- Hook and AST mutation permissions must respect module ownership and capabilities.

## 17. Modules, imports, visibility, and tests

> **Amended 2026-12-24** by [decision 0024](../decisions/0024-milestone-3c-plan.md) ([#364](https://github.com/mgerhold/backseat/issues/364); *accepted* 2026-12-25; [decision 0024 §2–§5](../decisions/0024-milestone-3c-plan.md#2-modules-and-files)):
>
> - **Every file is a module.** Modules come from the file system, not from declarations in the parent: the sentence "Parent modules explicitly declare child modules and their visibility" below no longer holds.
> - A **project file** marks the root of a project; its format and the hierarchy below it are decided by a later record. Calling the compiler with a single file is still possible: the file is an implicit root, no other files are discovered, and it supports no imports (except later the standard library). This mode is for single-file projects.
> - **Every module may import every other module** for now; visibility is controlled only by `export` on declarations. Restricting module visibility later is an **accepted breaking change**, an exception to the principle that a form accepted now keeps its meaning.
> - **No member access control until instances:** every member is usable wherever its class is visible (see the note in [§6](#6-classes-members-and-inheritance)).
>
> **Refined 2026-12-25** by [decision 0025](../decisions/0025-modules-imports-and-the-scheduler.md) ([#371](https://github.com/mgerhold/backseat/issues/371); *accepted* 2026-12-27): the project file is `project.bs`, holding `project <name>;`; the modules are the `.bs` files below `src/` next to it, named by their paths (`src/geometry/shapes.bs` is `geometry::shapes`), and the entry point is `main` in `src/main.bs`.
>
> **Milestone 3c subset:** single-name imports and qualified paths, absolute from the root (`import shapes::Point;`, `shapes::Point::seen()`); `export` on functions, classes and extern functions; no globs, aliases, relative paths or re-exports. Module-level and exported `comptime let` come later. Editing another module is rejected by the host; there are no capability values yet.

- Modules are **file-based** and form a hierarchy. Parent modules explicitly declare child modules and their visibility. *(Amended by decision 0024, see the note above.)*
- Imports use **explicit module paths**; re-exports are supported.
- Circular module imports are allowed in principle, but circular **compile-time evaluation dependencies** are errors.
- Module-level declarations are **module-private by default**.
- The keyword **`export`**, not `public`, exposes a top-level declaration to other modules: it is the counterpart to `import`.
- `public`, `protected`, and `private` control **class member** visibility, not module export.
- Exporting a class automatically makes its **public members** usable wherever the class is accessible. Members do **not** additionally need `export`.
- An exported API **must not expose inaccessible types** anywhere in its public signature, including through nested parameter/return types. The compiler rejects such APIs.

```rust
export class Point {
    x: I32; // private by default

    public function get_x(self@) ~> I32 {
        self!.x
    }
}

class InternalHelper { /* only this module */ }
```

- Read-only reflection of private declarations is allowed where the reflection model permits inspection, but **editing another module's AST** requires an explicit, appropriate capability.
- AST-edit capabilities are **fine-grained, delegatable, narrowable, and non-copyable**. Finalized modules remain inspectable but cannot be edited; unauthorized edit attempts yield recoverable errors.
- Immutable exported `comptime let` declarations are evaluated **lazily and deterministically**, without dependence on module initialization order. Circular evaluation is diagnosed.
- `[[test]]` code receives special access to `private` and `protected` members **only within its own file-based module**. The privilege does not bypass the type system or borrow checker.

## 18. Attributes and source transformations

> **Milestone 4** planned 2026-12-29 in [decision 0031](../decisions/0031-milestone-4-plan.md) (accepted 2026-12-29; [decision 0031 §13](../decisions/0031-milestone-4-plan.md#13-attributes)): an attribute `[[path]]` (provisional syntax) before `class` names a function `(T: Type) ~> Unit` that runs as a "class complete" handler of that class, before the hooks that its module registered, with the event, transactions and edit ownership of Milestone 3c.2. Attributes are AST nodes with provenance. Attributes on other declarations, conditional compilation and effect attributes come later (Milestone 6).

> *Accepted 2026-12-29 by [decision 0036](../decisions/0036-attributes.md) ([#483](https://github.com/mgerhold/backseat/issues/483)):* an attribute is written `[[path]]` (two `[` and two `]` tokens around a name or a module path), one attribute per pair, before `export` and below the doc comments, each on its own line; the attributes of a class run in written order before the registered hooks. The parser accepts attribute lists before every declaration and every field and static function; other positions than classes (and `intrinsic::` in `core`) and attribute arguments are not supported yet. Programs cannot reflect on attributes in Milestone 4; reflection, with AST values and attribute arguments, comes in Milestone 6, so "hooks can inspect attributes" below is planned for then.

- Attributes are **first-class, reflectable AST nodes** rather than a fixed compiler-owned catalog.
- Compile-time libraries and hooks can inspect attributes and generate/transform code based on them.
- A data-class-style facility can be provided by the standard library, provisionally `[[std::dataclass]]`.
- Such a transformation may make fields public by default while **respecting members explicitly declared private**.
- Attributes/derives may also produce equality, hashing, constructors, or other repetitive implementations.
- The compiler still needs a defined phase for attributes and transformations to run, but their feature-specific behavior should normally live in libraries.

## 19. Operators, patterns, and the prelude

> **Milestone 4** planned 2026-12-29 in [decision 0031](../decisions/0031-milestone-4-plan.md) (accepted 2026-12-29; [decision 0031 §3](../decisions/0031-milestone-4-plan.md#3-built-in-expression-syntax)–[decision 0031 §5](../decisions/0031-milestone-4-plan.md#5-precedence-groups), [decision 0031 §9](../decisions/0031-milestone-4-plan.md#9-transformers-and-expansion), [decision 0031 §12](../decisions/0031-milestone-4-plan.md#12-the-example-convenience)): calls `f(…)`, paths `::` and grouping parentheses `( … )` are **built-in** syntax, and `comptime` stays the lowest prefix; library operators are **infix and prefix**, declared by a top-level declaration in any module (symbol, fixity, named precedence group, associativity, transformer), read without executing code, exported and imported like other declarations. Precedence groups are named and ordered relative to each other; operators of unrelated groups cannot be mixed without parentheses. `core` provides checked `I32` arithmetic (`+`, `-`, `*`, prefix `-`) and the pipeline `x |> f`. Postfix library operators are decided in Milestone 5 with the built-in postfix forms for references. Whether calls ever move into a library, as the second bullet below says, is left open ([decision 0031 §23](../decisions/0031-milestone-4-plan.md#23-open-points-for-the-owner), point 1).
>
> *Accepted 2026-12-29* by [decision 0034](../decisions/0034-transformers-and-expansion.md) ([#481](https://github.com/mgerhold/backseat/issues/481)): an operator's transformer is any function that its name or path resolves to in the declaring module, with the export rules of paths; each operand reaches it as an invisible group that acts like parentheses; uses are expanded outside-in when the surrounding expression is checked, and their output is parsed with the operators of the module where it is inserted; operator, precedence and prelude declarations and operator imports in generated code are rejected.

- A small set of syntactic/semantic operations remain **core**: assignment, member access, namespacing, reference formation, safe dereference, and other parsing essentials.
- Most arithmetic/comparison/logical/index/call operators are **standard-library-defined** using functions plus AST transformations, while preserving required evaluation behavior.
- Operator transformations can implement **lazy evaluation and control flow** (e.g. short-circuiting `and`/`or`).
- Operators can have user-defined symbols, precedence, associativity, and **explicit activation**. The compiler/parser needs enough information to parse them before expansion.
- Library-defined operators can deliberately insert explicit borrows or dereferences, even though ordinary calls do not do so implicitly.
- Checked indexing is standard-library policy: an immutable array indexes to something like `Optional(I32@)` and a mutable array to `Optional(I32@mutable)`.
- Indexing through a reference uses explicit dereference where appropriate (e.g. `reference![5]`).
- Library-defined `?`-style propagation for `Optional` and `Result` is intended via AST transformations.
- Custom match patterns are also standard-library transformations; downcast patterns use this approach.

### 19.1 Prelude rules

> **Milestone 4** planned 2026-12-29 in [decision 0031](../decisions/0031-milestone-4-plan.md) (accepted 2026-12-29; [decision 0031 §6](../decisions/0031-milestone-4-plan.md#6-the-core-library), [decision 0031 §7](../decisions/0031-milestone-4-plan.md#7-activation-and-the-prelude)): the default prelude of `core` is active in every module and activates `core`'s operators; every other operator is activated by an explicit import of the operator; a module may opt out of or replace the default prelude with a directive next to its imports (provisional spelling). Third-party prelude bundles come later. `core` is written in Backseat, embedded in the compiler and mounted as the module root `core`, also in single-file mode.

> *Accepted 2026-12-29 by [decision 0033](../decisions/0033-core-library-and-prelude.md) ([#478](https://github.com/mgerhold/backseat/issues/478)):* the default prelude is everything `core` exports (its types, intrinsics, precedence groups and operators); `prelude = false;`, the first item of a file, opts out of all of it; operators are imported with `import path::operator <symbol>;`; names reached through the prelude have the lowest priority and print plain in messages ([§8](../decisions/0033-core-library-and-prelude.md#8-the-prelude-directive)–[§11](../decisions/0033-core-library-and-prelude.md#11-operator-sets)).

- A **default standard prelude** is active automatically, eliminating routine `std::` qualification for common items, concepts, operators, and patterns.
- Modules can **disable, replace, or extend** that prelude explicitly.
- Additional third-party preludes must be **explicitly activated**; they are not implicitly imported by merely importing a library.
- Explicit imports take precedence over names provided by preludes.
- Conflicting **explicit imports** are errors unless explicitly resolved.
- Conflicting names from **multiple activated preludes** are also errors unless resolved explicitly.
- Fully qualified paths remain available regardless of prelude contents.
- Prelude configuration syntax is **provisional**; the concept is settled.

## 20. Errors, optional values, and arithmetic

- Recoverable outcomes use **`Result(T, E)`** and **`Optional(T)`**, with no general language-level exception mechanism.
- A value of type `T` can implicitly become the successful result of `Result(T, E)` **in a function return expression only**. This conversion is not generally applied to arguments or assignments.
- `?`-style propagation is a library-provided AST transformation rather than mandatory core syntax/semantics.
- For integers, **checked arithmetic** is favored for operations where failure is possible. Integer overflow and integer division can yield `Optional`-style results, with explicit wrapping/saturating alternatives.
  *Milestone 4* (accepted 2026-12-29; [decision 0031 §12](../decisions/0031-milestone-4-plan.md#12-the-example-convenience)): until an `Optional` type exists, an `I32` overflow of `core`'s operators is a program error at compile time and a trap at runtime (provisional).
- There is no automatic lifting of `Optional` through arbitrary arithmetic; propagation is explicit.
- Indexing is checked, returning an optional reference/value as appropriate.
- `Optional(T@)` may use the null-pointer representation niche internally even though safe references themselves are never null.
- Out-of-memory handling is allocator-specific: fallible `try_new`-style facilities return `Result` when appropriate, while an infallible allocation path may invoke a configurable failure handler (e.g. abort/retry).
- The exact status and semantics of **panics** are still open.

## 21. Memory management, low-level operations, and pinning

### 21.1 Allocators and ownership wrappers

- Heap ownership is a **library abstraction**, not a special owning pointer syntax in the language core.
- A generalized owner, provisionally `Owned(T, Allocator)`, supports different allocator strategies.
- `Heap(T)` can be an alias using the default allocator.
- An allocator may be owned or borrowed, subject to ordinary ownership and lifetime rules.
- Safe standard-library abstractions may encapsulate unsafe internals.
- Dereferencing an owning wrapper with `!` borrows the contained value; it does **not** silently move the value out.
- Moving the contained value out uses a deliberate consuming operation (provisionally `.move()`).

### 21.2 Unsafe pointers

- Raw pointers are distinct from safe references and may be null or dangling.
- Mutable/writable and immutable/read-only pointer capabilities are distinguished.
- Raw pointers **do not** use the safe reference `!` dereference operator.
- Low-level pointer actions use explicit methods, e.g. `.read()`, `.write()`, `.offset()`.
- Pointer arithmetic without memory access need not automatically be unsafe; dereferencing or forging a reference from a raw pointer is unsafe.
- Both **anchored and unanchored** raw-pointer-to-reference conversions are possible only through unsafe operations, with appropriate lifetime obligations.
- Calling an `unsafe function` requires an `unsafe` context, but an unsafe function's own body still requires **explicit unsafe blocks** for unsafe operations.
- `unsafe` permits specific otherwise-forbidden operations; it does **not** disable ordinary type checking or borrow checking.
- *Milestone 3a.1 ([decision 0017](../decisions/0017-first-output-slice.md#3-extern-declarations)):* C functions are declared `unsafe extern function name(parameters) ~> Type;` and are unsafe functions; a call of one needs an unsafe context, written as the expression `unsafe { … }`. User-defined unsafe functions are not supported yet.

### 21.3 Interior mutability, volatile, and pinning

- Interior mutability can be implemented with a **compiler-recognized** primitive, provisionally `InteriorMutable(T)`.
- The primitive can be safely constructed and expose safe mutable access through an exclusive reference; raw interior access may be provided but still requires unsafe usage.
- Higher-level `Cell`, mutex, and allocator abstractions can be built on these facilities.
- **Volatile access is distinct** from interior mutability.
- Pinning should be available as a **library abstraction with unsafe internals**: a pinned object cannot move, although its handle may move.
- Selectively pinned fields, generated safe projections, and safe self-referential construction APIs are desired; specialized unsafe code may be necessary inside the library.

## 22. Effects and purity

- The compiler tracks a **small fundamental set of effects**; libraries may add descriptive effect guarantees/concepts.
- Effects are generally **inferred**, while explicit contracts can constrain APIs, function pointers, virtual methods, and abstract methods.
- A function described as **pure** may allocate and mutate local owned state, provided it does not create observable side effects or mutate caller-owned references.
- Destructor effects contribute to the effects of the code that can cause destruction.
- A virtual override may have **fewer** effects than its base contract, but cannot introduce effects forbidden by that contract.
- Abstract methods need an explicit effect contract where none can be inferred from an implementation.
- Higher-order specialized functions can preserve caller-specific effect information (**effect polymorphism**).
- There is **no planned general algebraic effect-handler mechanism**.
- Automatic compile-time evaluation observes effect/permission limits.
- Explicit memoization of pure computations is possible only when identity and other observable semantics remain preserved.

## 23. Async and concurrency direction

- Async syntax and behavior can be largely provided through **library-driven AST transformations** that generate futures/state machines.
- The default standard-library future model is **lazy**: the future does not begin executing merely because it was created.
- Destroying an unfinished future **cancels it by destruction/cleanup**; cancellation does not roll back arbitrary side effects.
- A semantic `CancelSafe`-like concept can gate operations such as select/race when needed.
- Alternative libraries may implement **eager** futures or other models.
- Thread-safety contracts include explicit `std::Sendable` / `std::Shareable` conformance and must respect ownership/lifetime rules.

## 24. Compilation and intermediate representations: established constraints

These are requirements for an implementation, **not yet a fully chosen pipeline**:

- Parsing must support an extensible set of library-defined operators, including precedence and activation.
- Compile-time code must be able to inspect a **partially constructed class/module**.
- Injected or modified declarations can affect later name resolution and semantic analysis.
- Semantic queries against temporarily invalid or incomplete ASTs must report **recoverable errors**.
- Finalization/checkpoints must validate finished declarations and conformance.
- Module initialization occurs before ordinary module processing, but module processing and cross-module dependencies need a well-defined ordering model. *Milestone 3c ([decision 0024](../decisions/0024-milestone-3c-plan.md), accepted): a compile-time request into another module first constructs it to Finalized while the requester is suspended; a module that is already waiting on the requester is a cycle diagnostic; other modules are constructed in a fixed order.*
- Type factories, compile-time specialization, and reflection must preserve the identity rules documented above.
- Runtime lowering must accommodate value semantics, partial initialization, deterministic destruction, borrows, thin/fat references, inheritance, and virtual dispatch.

**Decided:** compilation uses a hybrid model — sequential declaration construction within modules plus demand-driven compile-time dependency evaluation/specialization. This has been accepted as an architectural decision; see [architecture, §5 (Decision 3)](../architecture/architecture.md#5-compilation-model).

## 25. Open questions and non-blocking details

The following are explicitly **not** settled simply by this document:

### 25.1 Architectural questions and their resolution status

> **Note:** The [architecture document](../architecture/architecture.md) has since recorded decisions addressing these questions and is authoritative for them. The annotations below name the relevant decisions and the details that remain open; see [architecture §14](../architecture/architecture.md#14-remaining-architecture-work) for the remaining architecture work.

1. **Compilation pipeline:** exact dependency graph and ordering of parsing, declaration construction, name resolution, type resolution, compile-time evaluation, semantic checkpoints, and code generation.
   *Status: direction decided, details open.* Decision 3 ([§5](../architecture/architecture.md#5-compilation-model)), with Decisions 6 ([§8](../architecture/architecture.md#8-extensible-parsing)) and 8 ([§10](../architecture/architecture.md#10-modules-and-dependency-scheduling)), adopts hybrid sequential orchestration with demand-driven semantic evaluation, staged parsing, and module discovery/initialization before ordinary processing. Open: the exact checkpoint/lifecycle model and cross-module visibility rules. *Milestone 3c ([decision 0024](../decisions/0024-milestone-3c-plan.md), accepted): finalize on demand, initialization before construction, and the event "class complete".*
2. **Compile-time interpreter representation:** whether to interpret AST directly, use a dedicated typed/partly typed IR, or a combination; how compile-time execution requests further semantic analysis.
   *Status: direction decided, details open.* Decision 2 ([§4, §4.1](../architecture/architecture.md#4-compile-time-interpreter)), with Decision 1 ([§3](../architecture/architecture.md#3-internal-representations)), interprets checked BIR directly through a virtual execution environment and a compiler host interface, with no separate bytecode or JIT initially. Open: interpreter value representation, the host-interface trait, reentrant evaluation, and permissions and budgets ([§12](../architecture/architecture.md#12-shared-tooling-diagnostics-and-execution-policy)). The Milestone 2 subset of the first three is decided in [decision 0010](../decisions/0010-interpreter-and-host-interface.md). Budgets and cancellation for Milestone 2 are decided in [decision 0011](../decisions/0011-execution-policy.md); permissions follow in Milestone 3.
3. **Borrow-checker internal model:** the exact control-flow/dataflow representation for moves, reborrows, non-lexical lifetimes, partial initialization, and destruction.
   *Status: largely open.* Decision 1 ([§3.3](../architecture/architecture.md#33-bir)) only fixes that analyses operate on typed, control-flow-based BIR (basic blocks, locals, places) retaining ownership, borrow, initialization and cleanup information, without requiring SSA. Open: dataflow algorithms, lifetime constraint representation, pass order, and cleanup elaboration.
4. **Parser/operator integration:** how prelude/module activation makes operator precedence and library patterns known before parsing and expansion.
   *Status: direction decided, details open.* Decision 6 ([§8](../architecture/architecture.md#8-extensible-parsing)) adopts staged parsing: structural parse, then an operator environment built from activated declarations without arbitrary execution, then configurable Pratt expression parsing, with the grammar fixed per module after the early phase. Open: the early grammar, operator declaration syntax, activation rules, and tokenization of user-defined symbols.
   *Milestone 4 ([decision 0031](../decisions/0031-milestone-4-plan.md), accepted 2026-12-29): maximal runs in the lexer; operator declarations in any module with named precedence groups; a default prelude, explicit operator imports and an opt-out directive; operator sets read syntactically from the imports.*
   *Accepted 2026-12-29 by [decision 0032](../decisions/0032-operator-syntax.md) (#477): the run characters `+ - * / % < > = & | ^ ~ :`; contextual keywords only; `infix operator <> (Joining, left) = join;` and `precedence Joining above Additive below Multiplicative;`; associativity per operator; prefix operators with precedence groups; `comptime` never an operator's operand.*
5. **IR and lowering boundaries:** the minimum representations needed to keep AST rewrites, semantic analysis, and machine-level lowering separable.
   *Status: direction decided, details open.* Decisions 1 ([§3](../architecture/architecture.md#3-internal-representations)), 5 ([§7](../architecture/architecture.md#7-ast-storage-and-transactions)) and 9 ([§11](../architecture/architecture.md#11-native-backend-and-target-model), [§3.4](../architecture/architecture.md#34-llvm-ir)) fix CST, AST, BIR and LLVM IR with no further representations without concrete need, a separate ID-based transformable AST, and LLVM confined to the backend. Open: the CST→AST lowering API, BIR instruction definitions, and the entry-point ABI beyond the subsets decided for Milestone 1 (architecture [§3.2](../architecture/architecture.md#32-ast), [§3.3](../architecture/architecture.md#33-bir), [decision 0006](../decisions/0006-entry-point-and-linking.md)).
6. **Cross-module type and concept resolution:** precise finalization and cycle/error behavior, including generated types and lazily evaluated exported compile-time constants.
   *Status: direction decided, details open.* Decisions 8 ([§10](../architecture/architecture.md#10-modules-and-dependency-scheduling)), 4 ([§6](../architecture/architecture.md#6-semantic-state-management)) and 7 ([§9](../architecture/architecture.md#9-incremental-computation)) track module relationships separately from declaration-level dependencies, use a deterministic single-threaded scheduler and a revision-aware semantic database, and diagnose cycles with their dependency chain. Open: precise finalization/checkpoint rules, visibility of not-yet-constructed declarations, and type/concept resolution cycle rules. *Milestone 3c ([decision 0024](../decisions/0024-milestone-3c-plan.md), accepted): another module is seen during construction only as Finalized ("finalize on demand"), and a circular request between modules is diagnosed with its chain.*

### 25.2 Syntax or library API details that can be refined during development

- Exact syntax for **lifetime annotations** and complex lifetime relationships.
- Exact spelling/order for qualified virtual references and concept-constrained references.
- Spelling of `opaque(...)`, its lifetime constraints, and generic concept lists.
- `TypeOf`, `ReturnTypeOf`, `Is`, and other prelude helper signatures.
- Exact module preamble, `prelude` directive, hook-registration APIs, and submodule declaration syntax. *Since [decision 0024](../decisions/0024-milestone-3c-plan.md) (accepted), every file is a module, so no submodule declaration syntax is needed; 3c registers hooks with a provisional intrinsic in a provisional `init { … }`.*
  *Milestone 4 ([decision 0031 §7](../decisions/0031-milestone-4-plan.md#7-activation-and-the-prelude), accepted 2026-12-29): the prelude directive stands next to the imports; its spelling is decided by a topic record.*
  *Accepted 2026-12-29 by [decision 0033 §8](../decisions/0033-core-library-and-prelude.md#8-the-prelude-directive): the directive is `prelude = false;` (or `prelude = true;`, the default), the first item of a file.*
- Final destructor body/receiver syntax and base-initializer spelling.
- AST/reflection concrete class hierarchy, capability API, and error wrapper representation.
- Spelling of token-sequence literals and the name of their type. *Milestone 3a:* [decision 0016](../decisions/0016-token-sequences-and-inject.md) spells them `` `{ … }` `` and `TokenSequence`, both provisional.
- Exact class/enum/class-pattern syntax, and source conventions for library-defined patterns.
- Names and complete contracts for `Copyable`, `Callable`, `Sendable`, `Shareable`, allocator wrappers, and array builders.
- Exact effect taxonomy, permission profiles, and optional constant-evaluation annotations.
- Panic behavior and detailed runtime failure/abort policies.
- ABI, object layout, dynamic dispatch metadata, linker/interop rules, and optimization strategy. *Milestone 3a.1 ([decision 0017](../decisions/0017-first-output-slice.md#6-symbol-names-namespace-and-linkage)):* extern C functions with `int` and `void` signatures, the C ABI and verbatim symbol names.

### 25.3 Features to implement incrementally rather than blocking the first compiler

- Full multiple-inheritance and virtual-dispatch machinery.
- Advanced dynamic concept dispatch and opaque return abstractions.
- Full derive/attribute ecosystem and sophisticated operator/pattern libraries.
- Custom allocators, unsafe pointers, pinning, and interior mutability.
- Async, actors, cancellation-safety abstractions, and concurrency primitives.
- Comprehensive effect/permission analysis and optimization.
- A large standard library and robust incremental compilation.

### 25.4 Language features under consideration

- **Universal function call syntax (UFCS).** *Open* ([#316](https://github.com/mgerhold/backseat/issues/316)). `x.f(a)` would mean `f(x, a)` when the type of `x` has no member `f`. No decided rule rules it out: without overloading ([§2.1](#21-core-spellings)) a call never chooses among several `f`s; explicit receivers and the absence of implicit borrowing ([§2.2](#22-receiver-syntax), [§4](#4-references-and-borrowing)) make `person@.greet()` mean `greet(person@)` with the borrow visible in both spellings; and with type values ([§10](#10-type-expressions-type-factories-and-inference), [§13](#13-reflection-and-type-inspection)) `Self.field_count()` would read as `field_count(Self)`. Open design points:
  1. **Lookup order:** when both a member and a free function `f` exist, "member wins" is robust; "ambiguity is an error" matches §2.1, but a new free function elsewhere could then break existing calls.
  2. **Metaprogramming:** an injection can add a member `f` after `x.f()` resolved to a free function, so the resolution depends on the *absence* of that member. Dependency tracking has to record "no member `f`" and diagnose a later change; ordinary name lookup with injections needs the same mechanism.
  3. **Dynamic dispatch:** concept-provided callable names share the method namespace ([§7.1](#71-concept-constrained-dynamic-references)); a UFCS call never dispatches dynamically.
  4. **Fields holding callables:** `x.f(a)` when `f` is a field holding a callable needs a rule.
  5. **Editor completion:** completion after `x.` would also list free functions whose first parameter accepts the type of `x`.

  UFCS is decided together with methods and receivers ([roadmap Milestone 5](../architecture/roadmap.md#7-milestone-5--ownership-and-borrowing-proof)). Until then, the lookup and dependency tracking of [Milestone 3c](../architecture/roadmap.md#53-milestone-3c--modules-imports-hooks-the-scheduler-and-ide-features) keep negative member lookups ("type `T` has no member `f`") trackable as dependencies, so that UFCS stays possible. *Milestone 3c ([decision 0024](../decisions/0024-milestone-3c-plan.md#11-dependency-tracking), accepted) tracks dependencies per declaration within an input revision, including negative lookups.*
- **Nested classes.** *Open* ([#343](https://github.com/mgerhold/backseat/issues/343)). `class Outer { class Inner { … } }` would declare a class among the members of a class. Milestone 3b reports it as "not supported yet" (`E0023`, [decision 0020 §1](../decisions/0020-classes-and-type-values.md#1-class-declarations)); a named class in a function body or block is a syntax error. 3b can approximate a nested type with a static function that returns an anonymous class, used as `Outer::Inner()` in a type position, so a nested class would mainly add the uncalled path `Outer::Inner`. Open design points:
  1. **Paths:** an uncalled path such as `Outer::Inner` is `E0023` in 3b; a nested class would make it a valid type position.
  2. **Reflection and the sequential rule:** whether `Inner` is a member that reflection, the member order and `inject` see; injecting a nested class is `E0023` in 3b ([decision 0021](../decisions/0021-reflection.md)).
  3. **`Self` and names:** inside `Inner`, `Self` is `Inner`; whether `Inner` names `Outer` and its static functions unqualified or only through `Outer::`.
  4. **Self-containment:** `E0061` ([decision 0022](../decisions/0022-factories-and-identity.md)) across nesting, e.g. `Outer` with a field of type `Inner` and `Inner` with a field of type `Outer`.
  5. **Visibility:** private nested types need the class access modifiers ([§6](#6-classes-members-and-inheritance)), and public signatures must not expose inaccessible types ([§17](#17-modules-imports-visibility-and-tests)).

  Nested classes are decided during the planning of [Milestone 3c](../architecture/roadmap.md#53-milestone-3c--modules-imports-hooks-the-scheduler-and-ide-features), together with modules and visibility. *Amended 2026-12-24 by [decision 0024](../decisions/0024-milestone-3c-plan.md) (accepted; [§13](../decisions/0024-milestone-3c-plan.md#13-deferred-items)): nested classes are not part of 3c; they stay `E0023` and are decided together with the class access modifiers.*
- **Compile-time I/O, effect annotations and conditional compilation.** *Open* ([#350](https://github.com/mgerhold/backseat/issues/350)). Compile-time code should eventually perform I/O, and a wrapper such as `print_char` should call C's `putchar` at runtime but write through the compiler, under a granted capability, at compile time. Decided so far: attributes are reflectable AST nodes that libraries interpret ([§18](#18-attributes-and-source-transformations)); effects are a small fundamental set, generally inferred, with explicit contracts ([§22](#22-effects-and-purity)); compile-time access to the environment needs explicit authorization ([§14](#14-compile-time-execution-and-runtime-boundary)); the capability gate exists with one capability, `ReadEnv` ([decision 0015](../decisions/0015-capability-gate.md)); an extern call at compile time is `E0050` ([decision 0017 §7](../decisions/0017-first-output-slice.md#7-extern-calls-at-compile-time)). A built-in dual intrinsic `print_char` was deferred ([decision 0017, Alternatives](../decisions/0017-first-output-slice.md#alternatives)). The effect taxonomy, permission profiles and the capability API are open ([§25.2](#252-syntax-or-library-api-details-that-can-be-refined-during-development)). Open design points:
  1. **Execution context and environment are different conditions.** A wrapper needs to know whether *this call* runs at compile time (it differs per call of the same function, like Zig's `@inComptime()` or C++'s `if consteval`); conditional compilation selects code by the *environment* (target, configuration), which is fixed for a compilation.
  2. **Conditional compilation:** a dedicated attribute (`cfg`-like), or a library on compile-time blocks, `inject` and a reflection query for the target, in the spirit of §18. Either way, the host and the target stay distinct ([architecture §11](../architecture/architecture.md#11-native-backend-and-target-model)).
  3. **Attributes:** their syntax (`[[…]]` is provisional), the positions where they may stand, and the phase in which they run relative to the block order, injection and classes.
  4. **Effects of extern functions:** inference cannot see into C code, so an extern declaration must declare its effects, through attributes or a syntax of its own.
  5. **Effects and capabilities:** which effect needs which grant at compile time, and how grants are given (the CLI grants nothing so far, decision 0015 §9).
  6. **Compile-time output:** a log per revision, so that blocks that run again and memoized evaluations print exactly once, and an output channel that does not collide with the language server, whose standard output is the protocol.

  Attributes are decided during the planning of [Milestone 4](../architecture/roadmap.md#6-milestone-4--library-defined-language-extensions), effects and permissions during that of [Milestone 6](../architecture/roadmap.md#8-milestone-6--language-expansion). *Milestone 3c ([decision 0024](../decisions/0024-milestone-3c-plan.md), accepted) takes only the rule that IDE analysis never grants a capability.*
  *Planned 2026-12-29 by [decision 0031](../decisions/0031-milestone-4-plan.md) (accepted 2026-12-29; [decision 0031 §13](../decisions/0031-milestone-4-plan.md#13-attributes)): item 3 is decided: an attribute `[[path]]` before `class` runs the named function as a "class complete" handler before the registered hooks; other positions are not supported yet. Items 2 and 4 (conditional compilation, effects of extern functions) and compile-time I/O go to Milestone 6.*
  *Accepted 2026-12-29 by [decision 0036](../decisions/0036-attributes.md) ([#483](https://github.com/mgerhold/backseat/issues/483)): the syntax of item 3 is final, `[[path]]` before `export`; attribute lists are parsed before every declaration and every field and static function, and other positions than classes are not supported yet.*

---

## 26. Suggested first implementation milestones (proposal, not a language decision)

1. **Compiler skeleton:** lexer, parser, AST, basic diagnostics, file-based modules, declaration lookup, ordinary functions and primitive values.
2. **Minimal metaprogramming proof:** compile-time execution, first-class types, reflection of simple declarations, token/AST injection, and deterministic finalization.
3. **Ownership proof:** move checking, references, reborrows, control-flow lifetime checking, and destructor insertion for simple classes.
4. **Library-extension proof:** one library-defined operator, one pattern or AST transformation, and prelude activation.
5. **Expand the type system:** concepts, richer classes, inheritance, polymorphic references, and more complete reflection.

This order is a **practical development proposal**, not an agreed design commitment. In particular, metaprogramming should be validated early because it strongly influences the compiler architecture.

---

## 27. Guiding design invariant

**Backseat should make ownership, type relationships, and effects explicit while keeping metaprogramming powerful enough that most higher-level language conveniences can live in libraries.** The compiler must therefore treat compile-time execution, reflection, and AST construction as core parts of semantic analysis—not merely as a macro preprocessor bolted onto an otherwise finished language.
