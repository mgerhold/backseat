# Backseat — Compiler and Toolchain Architecture

**Status:** Agreed architectural baseline, with explicitly marked implementation proposals and open details  
**Date:** 2026-11-29  
**Related documents:** [Roadmap](roadmap.md) · [Development](development.md)

## 1. Scope and design principles

This document records the implementation architecture agreed upon in the Backseat project discussions. The [language design record](../language/language-design-decisions.md) (consolidated 2026-11-29) remains the reference for language semantics. This document resolves the architectural direction of the questions in its sections 24–25.1, but does not settle every detail of those questions.

Backseat is a compiled, statically typed systems programming language with first-class compile-time execution, reflection, code generation, explicit ownership and borrowing, deterministic destruction, and library-defined language extensions. The implementation is written in Rust and targets LLVM. The compiler and its tools are developed together in a Cargo workspace.

The central architectural principle is that **Backseat is shared language infrastructure with a compiler as its primary consumer**. The language server, formatter and linter must reuse appropriate components rather than implementing independent parsers or semantic models.

Further principles:

- Treat compile-time execution and AST transformation as integral parts of semantic analysis, not a preliminary macro pass.
- Keep source-oriented representations separate from the evolving semantic program.
- Preserve language-level ownership and lifetime information until analysis and cleanup lowering have completed.
- Design for incremental computation and error recovery from the beginning, but prioritize correctness over optimization.
- Develop through small vertical slices, validating the complete pipeline early.
- Keep the irreducible language core small and implement library features in Backseat wherever practical.

## 2. System overview

```mermaid
flowchart TD
    CLI[Compiler CLI / driver] --> SEMA
    LSP[Language server] --> IDE[IDE services]
    IDE --> SEMA
    IDE --> SYN
    FMT[Formatter] --> SYN
    LINT[Linter] --> SYN
    LINT --> SEMA
    SYN[Source management, lexer, parser, CST] --> AST[Transformable AST]
    SEMA[Semantic engine / compilation orchestration] <--> AST
    SEMA --> BIR[Checked Backseat IR]
    SEMA <--> VM[BIR interpreter]
    BIR --> VM
    BIR --> LLVM[LLVM backend]
    LLVM --> NATIVE[Object files and native artifacts]
    CLI --> LLVM
```

The arrows show conceptual information flow and service use, not a literal Cargo dependency graph. In particular, the interpreter interacts with semantic services through a host interface, rather than depending directly on the semantic engine. Only the LLVM backend directly depends on LLVM.

The compiler driver orchestrates build configuration, source discovery, semantic processing, code generation and linking. Since Milestone 3c.1 ([#388](https://github.com/mgerhold/backseat/issues/388)), source discovery for projects — the project file `project.bs`, the walk of `src/`, the module names and the project input of the semantic database — lives in the crate `backseat-project`, which builds without LLVM so that the driver and the language server share it ([decision 0028 §2](../decisions/0028-ide-semantic-services.md#2-project-loading)). The language server uses shared semantic services without invoking the compiler executable or parsing its terminal output. The formatter uses the original source syntax and does not format the transformed program.

## 3. Internal representations

**Decision 1 — Agreed:** Use CST, AST, BIR and LLVM IR. Do not introduce additional representations without a concrete need.

| Representation | Responsibilities | Main consumers |
| --- | --- | --- |
| Concrete Syntax Tree (CST) | Lossless original source, including tokens, whitespace, comments and syntax errors | Parser, formatter, IDE |
| Abstract Syntax Tree (AST) | Transformable declarations, expressions, types, attributes, node identities and provenance | Semantic analysis, reflection and metaprogramming |
| Backseat Intermediate Representation (BIR) | Typed control flow, explicit ownership operations, places, storage and cleanup | Static analyses, interpreter, LLVM backend |
| LLVM IR | Machine-oriented operations, concrete layout and calling conventions | LLVM verifier, optimizer and native code generation |

### 3.1 CST

The CST is immutable, lossless and error-tolerant. It represents the actual source text, independently of compile-time transformations. Structural sharing is desirable; Rowan is the recommended initial implementation technology.

Incomplete or invalid source must remain representable. Lexical and syntax errors are reported through structured diagnostics. Source ranges support editor navigation and formatter operation. The parser must support unresolved token groups during the early structural parsing phase.

For Milestone 1, `backseat-syntax` builds the CST with Rowan (#68); its [crate documentation](../../crates/backseat-syntax/src/lib.rs) is the detailed reference for the node kinds, the error recovery and the **trivia attachment rule**: a function body's token group owns all tokens between its braces, and every other node starts and ends with a non-trivia token, so trivia between nodes belongs to the innermost enclosing node (comments above a function belong to the source file node, so a function node's range, e.g. the full range of a document symbol, excludes them; to be revisited with doc comments). The node structure therefore depends only on non-trivia tokens, as the formatter's partial formatting requires ([decision 0008 §7](../decisions/0008-formatting-rules.md#7-syntax-errors)). The expression stage (#69) parses each token group into expression nodes (literal, name reference, call with argument list, error nodes) inside the token group, following the same rule (trivia between a callee and `(` belongs to the call, trivia inside the parentheses to the argument list). For Milestone 2 (#125), the token group holds `comptime let` statement nodes before the tail expression, and a compile-time expression node wraps `comptime` and its operand ([decision 0009 §3–§5](../decisions/0009-compile-time-expressions.md#3-forms-statements-and-the-block-grammar)); both are core syntax of the expression stage, not entries of the operator environment, and the parser reports a nested `comptime` (`E0037`) as a constraint on the tree, which keeps the nested node. `parse` runs both stages and is the entry point for later stages and tools; the structural stage alone remains available as `parse_structure`. For Milestone 3a (#202, decisions [0013](../decisions/0013-compile-time-blocks.md#grammar) and [0016](../decisions/0016-token-sequences-and-inject.md#1-token-sequence-literals)), a compile-time block is a top-level node with the `comptime` keyword and a block like a function body, whose contents the structural stage keeps as an unresolved token group; the expression stage adds expression statements (an expression and its `;`), the unit literal `unit` and token-sequence literals, whose node holds the `` `{ ``, every token of the contents unparsed (trivia and nested literals included) and the `` }` ``. `parse_tokens` parses the tokens of a literal that compile-time code injects as a source file with the same grammar, recovery and diagnostics; the tokens are not lexed again, and its diagnostics point into the literal.

### 3.2 AST

The AST is a separate, transformable program representation. It supports generated declarations, reflection handles, partial construction, stable identities and transactional mutation. It is not simply a typed wrapper around the immutable CST.

Resolved names, types and other derived semantic information are kept separately in revision-aware semantic state. Every AST node needs provenance sufficient to associate diagnostics with original source, generated code or the transformation responsible for its creation.

*Agreed* (approved by the project owner in the pull request for #71, 2026-12-01): for Milestone 1, `backseat-ast` (which depends on `backseat-syntax`) lowers a file with `lower(&Parse) -> Result<Ast, AstError>` (#71): from the full CST of `backseat_syntax::parse` to a new, independent AST whose nodes carry the spans of their CST nodes as provenance. Lowering is error tolerant and reports no diagnostics of its own: every problem it meets was reported by the lexer or parser, so it lowers erroneous or incomplete source to error nodes (a malformed literal, an expression next to an error node, an incomplete call or body) or absent optional parts (a missing function name), which semantic analysis does not report again. Its [crate documentation](../../crates/backseat-ast/src/lib.rs) is the detailed reference for the lowering rules.

For Milestone 2 (#126, following the project owner's preferences on the issue), the compile-time syntax of [decision 0009](../decisions/0009-compile-time-expressions.md#3-forms-statements-and-the-block-grammar) is lowered to nodes of their own: a block holds its statements in source order and an optional tail expression; statements have their own arena (`StmtId`), and the only statement, `comptime let`, refers to a binding in a separate arena (`BindingId`, whose provenance is the span of its name), so that semantic analysis can refer to bindings by ID; a compile-time expression is an expression node with its operand. The Milestone 1 conventions carry over: a missing name is absent, a missing initializer or operand is an error expression with an empty span where it should be, and the initializer of a statement without `;` is an error expression like an incomplete call. Semantic analysis (#133) resolves and checks these nodes as decision 0009 §5–§8 specifies: body scopes with shadowing, where a name in a body is looked up among the bindings in scope (most recent first) before the file's functions and the built-in scope and resolves to `Definition::Binding` for a binding; compile-time contexts; transfers of `I32` values; and the diagnostics `E0038`–`E0040`. Compile-time evaluation (#134, [§6](#6-semantic-state-management)) evaluates these constructs and emits the results as constants; the [crate documentation of `backseat-sema`](../../crates/backseat-sema/src/lib.rs) is the detailed reference.

For Milestone 3a (#203, #205, #210, decisions [0013](../decisions/0013-compile-time-blocks.md), [0014](../decisions/0014-transactions-and-compile-time-blocks.md#1-edits-and-identity) and [0016](../decisions/0016-token-sequences-and-inject.md)), the file root holds a list of **declarations**, function declarations and compile-time blocks in source order, identified by `DeclId` (a `FunctionId` or a `ComptimeBlockId`); a compile-time block has no name and holds a block like a function body. Expression statements join `comptime let` in the statement arena, and the unit literal and token-sequence literals (with their unparsed tokens and spans) are expressions. `lower_injected` lowers the function declarations of injected tokens into an existing AST, detached and with `Provenance::Injected`, so that sema attaches them inside the transaction of the injecting block.

*Accepted 2026-12-29* for Milestone 4 by [decision 0034](../decisions/0034-transformers-and-expansion.md) ([#481](https://github.com/mgerhold/backseat/issues/481)): the nodes of an operator's expansion get a provenance kind of their own, `Provenance::Expanded` (name illustrative), holding the use, the operator declaration, the transformer, the span of the node's tokens and the splice, as `Injected` does; a use inside an expansion chains through its own provenance. The expansion is a detached subtree linked from the use, not an edit ([decision 0034 §8](../decisions/0034-transformers-and-expansion.md#8-caching-and-representation), [§10](../decisions/0034-transformers-and-expansion.md#10-provenance)). Every use of one operator expands to nodes with the same spans, so the span of an expanded node carries its use as a tag that is not part of the span's identity; a diagnostic is traced to its expansion by that tag, never by the span alone ([§11](../decisions/0034-transformers-and-expansion.md#11-labels-and-traces), [#534](https://github.com/mgerhold/backseat/issues/534)).

*Implemented* by #495 and validated with Milestone 4 by [#502](https://github.com/mgerhold/backseat/issues/502) (2027-01-02): the nodes of an expansion have `Provenance::Expanded`, and class attributes `[[path]]` are AST nodes with provenance (#497, [decision 0036 §7](../decisions/0036-attributes.md#7-the-ast-and-cst-nodes)).

### 3.3 BIR

BIR is typed and control-flow based. The initial proposed representation uses basic blocks, mutable local variables and places (including projections such as fields), rather than requiring SSA. It must retain the information necessary for:

- Ownership transfers, copies, shared and exclusive borrows, and reborrows.
- Initialization, partial initialization, partial moves and reinitialization.
- Control-flow-sensitive lifetime and ownership analyses.
- Storage lifetime, deterministic destruction and cleanup on applicable exit paths.
- Calls, branches and return values.

*Accepted 2026-12-29* by [decision 0033 §5](../decisions/0033-core-library-and-prelude.md#5-the-arithmetic-intrinsics): checked `I32` arithmetic is a call of an intrinsic (`intrinsic add_i32(copy %1, copy %2)`) with the existing intrinsic terminator; native code lowers it with LLVM's overflow-checking intrinsics and a branch to a trap.

Illustrative BIR (not a defined textual syntax):

```text
function example(%0: Resource) ~> I32 {
    local %1: Resource
    local %2: Resource@
    local %3: I32
    bb0:
        storage_live %1
        %1 = move %0
        %2 = borrow_shared %1
        %3 = call Resource::read(%2)
        drop %1
        storage_dead %1
        return %3
}
```

BIR construction, ownership checking and cleanup elaboration can operate on successive states of the same representation. Only appropriately checked, executable BIR may be interpreted or lowered to LLVM. The exact pass order, dataflow algorithms and lifetime representation remain open. LLVM handles machine-level optimization and can construct SSA for suitable local storage.

#### Milestone 1 BIR subset

*Agreed* (approved by the project owner in the pull request for #74, 2026-11-30). The `backseat-ir` crate defines the instruction set needed for constants, calls and returns; its crate documentation is the detailed reference.

- **Program and functions.** A program is a table of functions referenced by typed function IDs (`fn0`, `fn1`, …), not by name. A function has a name, typed locals and basic blocks. Local `%0` is the **return place**; locals `%1` to `%n` are the **parameters** (none in Milestone 1, but representable; *Milestone 3a.1* ([decision 0017 §2](../decisions/0017-first-output-slice.md#2-function-parameters), #252): the parameters of a function in order, each carrying the parameter's source name for the dump, `local %1: I32 // parameter c`); further locals follow. The signature is given by these locals. Execution starts at the entry block `bb0`. *Milestone 3a.1* ([decision 0017 §3, §6, §7](../decisions/0017-first-output-slice.md#3-extern-declarations), #253): the table also holds **extern functions**, which have a name and a signature but no body and are defined outside the program (`extern function fn0 putchar(%1: I32) ~> I32;`); they share the ID space with the other functions and are called through an ordinary call terminator. Unsafe blocks have no representation in BIR.
- **Types.** `I32`, and for each function the type of a reference to that function. The latter is the type of a function constant, e.g. a callee; it carries no data and is not a function pointer type. *Milestone 3a* ([decision 0013 §4](../decisions/0013-compile-time-blocks.md#4-the-unit-type-and-the-unit-value), representation chosen by the owner in #207): the unit type `Unit` with the constant `const unit` is an ordinary BIR type; an expression statement stores its value in a temporary local that is never read. LLVM lowering erases it: a function returning `Unit` returns `void`, and unit locals, parameters and arguments have no storage or LLVM value. *Milestone 3a* ([decision 0016 §2](../decisions/0016-token-sequences-and-inject.md#2-the-type-tokensequence), #208): the compile-time-only type `TokenSequence`, whose constant is an opaque handle of a token sequence that the host owns (`const tokens0`, one handle per literal); LLVM lowering gives every function that involves it a body that only traps (`llvm.trap`, then `unreachable`) and lowers a `TokenSequence` return type as `void`.
- **Places and operands.** A place is a whole local; projections (fields, later dereferences) will be added as a list of projection elements applied to the local. An operand is a constant (an `I32` value, the unit value, a token-sequence handle or a function reference) or a copy of a place (`copy %1`, added for the arguments of intrinsic calls by #213; it reads the local without changing it). Further operand kinds that read a place (e.g. move) will be added once the ownership semantics define them.
- **Statements.** `place = operand` (assignment).
- **Terminators.** `return` returns the value of the return place. `place = call callee(args) on_return target` calls the callee, stores its return value in the place and continues at the target block. *Milestone 3a* ([decision 0015 §2](../decisions/0015-capability-gate.md#2-reading-an-environment-variable), #213): `place = intrinsic read_env(args) on_return target` calls a compile-time-only intrinsic through the host, without a frame; the validator checks its arguments against the intrinsic's parameters, and LLVM lowering gives a function containing one a body that traps.
- **Calls are terminators**, as in Rust's MIR: a call is a control-flow edge out of the function and back. This leaves room for further edges (e.g. a cleanup path if the callee fails, once panic semantics are decided; the dump would show it next to `on_return`, for example as `on_unwind`), lets ownership analyses treat the destination as initialized only on the edge to the target block, and gives the interpreter a block boundary at which a frame is suspended. The cost is one extra block per call.
- **Source spans.** Statements and terminators carry an optional source span for diagnostics.
- **Validation.** A structural validator checks that every function has an entry block, every block has a terminator, all referenced locals, blocks and functions exist, stored values (including call results) have the type of their place, and calls pass one argument of the matching type per callee parameter. It does not check initialization or ownership.
- **Dump.** A deterministic text form for debugging and snapshot tests (`backseat dump bir`); it is not parsed back. The reference program reads:

```text
function fn0 answer() ~> I32 {
    local %0: I32 // return place
    bb0:
        %0 = const 42: I32
        return
}

function fn1 main() ~> I32 {
    local %0: I32 // return place
    bb0:
        %0 = call const fn0() on_return bb1
    bb1:
        return
}
```

The subset extends to ownership operations without restructuring. New operand kinds express copies and moves of places; new statement and value kinds express borrows (`borrow_shared`, `borrow_exclusive`, reborrows), storage markers (`storage_live`, `storage_dead`) and drops; place projections express fields and partial moves. Drops that can run user code may become terminators like calls. Cleanup paths become additional successor blocks of calls and drops.

### 3.4 LLVM IR

LLVM-specific operations and types remain confined to the backend. Language-level checking happens before LLVM lowering; LLVM is not responsible for enforcing Backseat ownership or borrow rules. Target-dependent layout and ABI decisions are represented explicitly through compiler-owned interfaces.

## 4. Compile-time interpreter

**Decision 2 — Agreed:** Interpret checked BIR directly using a virtual execution environment and a compiler host interface. Do not initially introduce a separate bytecode IR or JIT.

Ordinary functions that are valid in both execution contexts share BIR semantics. The interpreter and native backend may support different capabilities: compiler reflection operations, for instance, are compile-time-only. Differential tests compare behavior where both execution paths are applicable.

The interpreter manages its own frames, values, allocations and references. Backseat pointers must not be interpreted as arbitrary Rust host pointers. Operations whose semantics depend on the target must use the configured target, rather than accidentally using the host's layout or endianness.

Compile-time-only values include type information, reflection handles and token sequences. Only eligible values may be transferred to runtime; the exact eligibility contract remains a language-design detail.

*Agreed* (approved by the project owner in the pull request for #128, 2026-12-03) for Milestone 2 in [decision 0010](../decisions/0010-interpreter-and-host-interface.md) (#128):
- **Crate:** `backseat-interpreter` depends only on `backseat-ir`, `backseat-base` and `thiserror`.
- **Values:** `I32` values and function references; *Milestone 3a* adds the unit value `Unit` ([decision 0013](../decisions/0013-compile-time-blocks.md#4-the-unit-type-and-the-unit-value)) and `TokenSequence(TokenSequenceHandle)`, an opaque handle of a token sequence that the host owns ([decision 0016](../decisions/0016-token-sequences-and-inject.md#2-the-type-tokensequence)). Later, allocations become byte buffers in a virtual memory laid out by the configured target, and pointers become (allocation ID, offset) values.
- **Execution:** frames are data on an explicit stack, so there is no Rust recursion per Backseat call. A step is one executed BIR statement or terminator.
- **Evaluation unit:** each evaluation is a standalone synthesized zero-parameter function (`comptime@L:C`). It is not part of the program and never lowered to LLVM, and its result is emitted as a constant at the site.

### 4.1 Compiler host interface

The interpreter uses an interface provided by the semantic engine for compiler-related operations, such as requesting a checked function body, querying reflected information, evaluating semantic dependencies and making authorized AST changes. The interpreter must not depend on the concrete semantic database implementation.

The host enforces effect policies, permissions and AST-edit capabilities. A request can trigger further semantic analysis or checked BIR generation. Illegal dependency cycles must be diagnosed rather than recursing indefinitely. Reflection of incomplete or invalid declarations returns recoverable errors where specified by the language.

The exact Rust trait, value representation and reentrant evaluation mechanism are deferred to implementation. This interface is also the boundary for controlled access to external resources.

*Agreed* (approved by the project owner in the pull request for #128, 2026-12-03) for Milestone 2 in [decision 0010](../decisions/0010-interpreter-and-host-interface.md):
- **The trait** `Host` has one method per operation. The first, `function(FuncId)`, returns the callee's checked BIR as `Rc<Function>`, or `HasErrors`, `Cycle` or `Internal`; the amendments of 2026-12-11 add `Canceled` (the analysis was canceled while the host served the request, #159) and `Abandoned` (sema stops the run for a reason of its own, #162). The interpreter requests it lazily when it executes a call.
- **Cycles:** sema detects evaluation cycles with a stack of active builds and evaluations, and reports them as `E0041` with the chain. The depth of nested evaluation is capped by the execution policy's `max_evaluation_nesting` (default 64, amendment of decision 0011, #162); a deeper evaluation, or a cycle longer than the cap, is reported as `E0044`.
- **Capability gate:** the gate of [Milestone 3a](roadmap.md#51-milestone-3a--injection-transactions-and-the-capability-gate) is a check inside the host, with the error kind `Denied` (decided in [decision 0015](../decisions/0015-capability-gate.md), implemented by #213).
- **Edits** (decided by [decision 0014](../decisions/0014-transactions-and-compile-time-blocks.md), #200): `inject` is a host method that takes an opaque token-sequence handle; the originating site is the compile-time block whose run the host serves, and a request from any other run is refused with the new error kind `Rejected`.
- **Token sequences** (decided by [decision 0016](../decisions/0016-token-sequences-and-inject.md), #199): the interpreter's `Value::TokenSequence(TokenSequenceHandle)` holds an opaque handle per token-sequence literal, which sema resolves when it serves `inject` or `read_env`.

Decided in [decision 0015](../decisions/0015-capability-gate.md) (#201):
- **Error types:** `HostError` is split into `Refused(Refusal)`, `Canceled` and `Abandoned`; `Refusal` holds `HasErrors`, `Cycle`, `Denied(Capability)`, `Rejected` (decided by decision 0014) and `Internal`. `evaluate` takes the entry as `Rc<Function>` and returns `Canceled` and `Abandoned` apart from `EvaluationError`, whose kind no longer has them (#181). `Database::evaluation_units` returns `Vec<Rc<Function>>` without the redundant name.
  - *Implemented* (#212): `HostError { Refused(Refusal), Canceled, Abandoned }` and `Refusal { HasErrors, Cycle, Internal, Denied(Capability), Rejected }`; `evaluate(host, entry: Rc<Function>, policy)` returns `Result<Value, Stopped>` with `Stopped { Failed(EvaluationError), Canceled { stack }, Abandoned { stack } }`, and the entry frame executes the passed `Rc` without a copy. `Refusal::Denied` and `Refusal::Rejected` are added with the gate (#213); `Host::inject(tokens, call)` (#210) refuses with `Rejected` as well, and takes the span of the `inject` call for `Provenance::Injected`. Sema re-exports `Refusal` (for callers that format an `EvaluationErrorKind::Host`), but not `Stopped`, which only sema matches.
- **External operations:** the intrinsic `read_env` (compile-time-only) is the first host operation that reaches outside the compiler, as the method `Host::read_env`. Sema's host checks the request's form and the grant, and only then asks an environment provider that the driver supplies; the interpreter never sees the provider.
- **Intrinsics** are a fixed set of built-in names with a BIR terminator of their own; unknown names are unresolved, and calls reachable at runtime from `main` are rejected statically.

## 5. Compilation model

**Decision 3 — Agreed:** Use hybrid sequential orchestration and demand-driven semantic evaluation.

The compiler explicitly schedules operations whose order is semantically observable. Semantic information is computed on demand, subject to visibility, permissions, lifecycle restrictions and the required order of state-changing actions.

Conceptual orchestration:

1. Discover the file-based module hierarchy and early syntax configuration.
2. Establish module-specific operator environments and finish expression parsing as required.
3. Run all module initialization phases exactly once before ordinary declaration processing. The language does not specify their relative order; an implementation may choose a deterministic order.
4. Process declarations sequentially within each module or class, executing compile-time blocks and lifecycle hooks at their prescribed points. Semantic dependencies can suspend one module and advance another.
5. Validate declarations and conformance at their appropriate checkpoints and finalization boundaries.
6. Generate native code from the required checked BIR function instances and link artifacts.

These are orchestration stages, not globally isolated compiler passes. For example, a type expression may require executing a function whose name resolution, type checking and BIR generation must happen during declaration processing. The scheduler cannot bypass language-level construction or visibility rules to satisfy such a dependency.

## 6. Semantic state management

**Decision 4 — Agreed:** Use a central revision-aware semantic database with well-defined query interfaces, dependency tracking and explicitly coordinated state-changing actions.

| Semantic queries | State-changing actions |
| --- | --- |
| Resolve a name | Inject or modify a declaration |
| Determine an expression's type | Create a fresh nominal type |
| Determine type layout | Register a hook |
| Check conformance | Execute an effectful compile-time block |
| Obtain checked BIR | Perform permitted external effects |

A query result is reusable only for the semantic state and dependencies under which it is valid. Actions are scheduled and tracked; ordinary query invalidation must not silently replay observable effects or create a new nominal type where identity should have been preserved.

A query may require compile-time evaluation. The query/action separation therefore does not imply that every query can be implemented as a simple pure function. Evaluation identity, transaction context and observable action scheduling must be accounted for explicitly. Pure computations may also have identity-sensitive results, such as fresh nominal types; they must not be memoized solely because they lack external side effects.

The first implementation may conservatively invalidate semantic results. The concrete dependency graph, caching strategy and evaluation keys remain implementation details.

*Agreed* (approved by the project owner in the pull request for #72, 2026-12-01): for Milestone 1, `backseat-sema` (#72) implements the database for a single file. `Database` owns one input, the file's AST, with a revision; replacing the input increments the revision and discards all derived results, with no dependency tracking. Queries are `&self` methods (declared functions, name lookup in the single namespace of [decision 0005 §5](../decisions/0005-milestone-1-grammar.md#5-i32), name and type resolution, function signatures, the file's semantic diagnostics); the file scope and the diagnostics are memoized per revision on first use, the other queries are recomputed. How results are stored is private to the database, so finer invalidation or Salsa can replace it without changing the query interface. Diagnostics are returned by one query for the whole file, in AST order (source order for a lowered file). Its [crate documentation](../../crates/backseat-sema/src/lib.rs) is the detailed reference.

Type checking (#73, approved by the project owner in review) adds two queries to this database: the type of an expression, and entry-point validation ([decision 0006 §2](../decisions/0006-entry-point-and-linking.md#2-accepted-signatures-and-diagnostics)) as a separate query. Expression types and entry-point diagnostics are memoized per revision like the diagnostics; since every Milestone 1 program is an executable, the file's diagnostics include the entry-point diagnostics. The input now also holds the file's source text, so that diagnostic messages quote source code as written. The file's diagnostics are sorted by the start of their primary label (stable for ties), which is source order; this refines the AST order stated above.

*Agreed* (approved by the project owner in the pull request for #75, 2026-12-02): BIR construction (#75) adds the query "obtain checked BIR" for the whole file and extends the input. The input now also holds the file's syntax diagnostics (lexical, structural and expression diagnostics of the parse that the AST was lowered from), passed to `Database::new` and `Database::set_input` together with the text and the AST. `Database::diagnostics` returns one merged list of the syntax and semantic diagnostics, sorted by the start of the primary label; the sort is stable, syntax diagnostics come before semantic ones at the same position, and diagnostics without a primary label come last. `Database::semantic_diagnostics` returns the semantic diagnostics alone. `Database::bir` returns a `CheckedBir`, memoized per revision: `Built(&Program)` for a file without errors, `HasErrors` if the file has any syntax or semantic error (reported by `diagnostics`; diagnostics of a lower severity, such as future warnings, do not prevent BIR construction), and `InternalError(BirBuildError)` for a violated invariant, i.e. a compiler bug. "Checked BIR" therefore means the same for every caller: BIR is built only for an error-free file, and every built program may be lowered. The program has one function per function of the file, in declaration order and with the same names, and always passes the BIR validator; a violated invariant (including a validation failure, or an error-recovery artifact in the AST of a file whose input has no syntax errors) is a structured internal error, never a panic.

*Agreed* (approved by the project owner in the pull request for #128, 2026-12-03) in [decision 0010](../decisions/0010-interpreter-and-host-interface.md) §5–§9 (#128): compile-time execution adds the following to the database.
- **Per-function BIR:** `Database::function_bir(FunctionId)` is memoized per revision and exists if the function has no error of its own (diagnostics whose primary label lies within its span) and calls no function whose signature has an error; errors in the bodies of its callees are discovered when they are called. Building it evaluates every compile-time site of the body in source order. `Database::bir` keeps its contract and assembles the program from the per-function results.
- **Evaluation results:** the public query `Database::comptime_value(site)` memoizes each evaluation per revision.
- **Diagnostics:** `Database::diagnostics` includes evaluation diagnostics.
- **Differential tests:** they run `Database::interpret(FunctionId)`.

*Agreed* (approved by the project owner in the pull request for #132, 2026-12-03): `Database::function_bir` (#132) returns a `CheckedFunctionBir`: `Built(Rc<Function>)`, shared by all callers within a revision, `HasErrors` or `InternalError(BirBuildError)`. Each function is validated on its own against the signatures of the file's functions (`backseat_ir::Function::validate`), without their bodies. A function's own errors are the syntax and semantic diagnostics of severity error whose primary label lies within its span (inclusive), except the diagnostic for a missing `main`; whole-file diagnostics are not used. `Database::bir` assembles the program from these results in declaration order and validates it, so there is one construction path; its result is unchanged. The [crate documentation](../../crates/backseat-sema/src/lib.rs) is the detailed reference.

Compile-time evaluation (#134, following the project owner's preferences on the issue) implements decisions [0010](../decisions/0010-interpreter-and-host-interface.md) §4–§8 and [0011](../decisions/0011-execution-policy.md) §1, §2 and §6 in `backseat-sema`:
- **Input:** the `ExecutionPolicy` is part of the database's input; `Database::set_execution_policy` replaces it like `set_input`.
- **Evaluation:** each evaluation site (`EvaluationSite`: a transfer or a `comptime let`) is lowered into a unit `comptime@L:C` by the same BIR builder, validated, and evaluated with fresh budgets through a host that is private to sema and serves `function_bir` on demand. `Database::comptime_value` memoizes the result per site and revision. A transfer becomes `const <value>` in the runtime BIR, and a `comptime let` becomes nothing.
- **Diagnostics:** `semantic_diagnostics` and `diagnostics` request the BIR of every function in declaration order, so every site is evaluated, and they include `E0041`–`E0044`. The per-function error predicate keeps using the non-evaluation diagnostics only.
- **Errors:** a site with errors of its own, or in a function with syntax errors of its own, is not evaluated; an internal error of an evaluation is `BirBuildError::Evaluation`.
- **Split** (owner, 2026-12-05): cancelable query signatures and "nothing canceled is memoized" were implemented in #159, `Database::interpret` in #160; both are described below.

`Database::interpret` (#160) implements [decision 0010](../decisions/0010-interpreter-and-host-interface.md) §9: it runs a function's checked BIR with the interpreter through the same host and cycle detection, with the database's policy and full budgets, and returns `Result<Value, InterpretError>` (`NotPerformed`, `Failed(EvaluationError)`, `Internal(EvaluationInternalError)`) inside the cancellation result below. It adds nothing to the diagnostics and memoizes nothing of its own; the BIR it needs is the memoized `function_bir`.

Cancellation (#159) implements [decision 0011](../decisions/0011-execution-policy.md) §3 in `backseat-sema`:
- **Signatures:** the queries that can evaluate return `Result<_, Canceled>`: `diagnostics` and `semantic_diagnostics` (`Result<&[Diagnostic], Canceled>`), `has_errors`, `bir`, `function_bir`, `comptime_value`, `interpret` and `evaluation_units` (#142). `Canceled` is a unit error ("the analysis was canceled"), not a diagnostic.
- **Checks:** sema checks the policy's flag before it starts each evaluation, nested ones included; the interpreter checks it before every step. An interpreter `Canceled` stop (`Stopped::Canceled` since #212) cancels the evaluation instead of being an internal error; the host refuses a request whose build was canceled with `HostError::Canceled`, which the interpreter reports as `Canceled` as well ([decision 0010](../decisions/0010-interpreter-and-host-interface.md) §4, amended 2026-12-11).
- **Nothing canceled is memoized:** a canceled operation is abandoned: the evaluations and BIR builds on the active stack store no result, and the error unwinds to the query, whose memoized whole-file results (diagnostics, program) stay unset. Cycles started by an abandoned operation are dropped unreported; since results memoized while such a cycle was pending may depend on it, every memoization of an evaluation result, a function's BIR or an evaluation diagnostic is journaled, and the database rolls back to the point where the cycle's start began. Results memoized before stay valid, and after `CancellationFlag::reset` the same query computes the rest. The mechanism is private to sema and is meant to be reused for abandoning evaluations for other reasons.
- **Driver** (owner, 2026-12-05): nothing cancels in Milestone 2 (and still in Milestone 3a: neither the driver nor the CLI sets the flag), so `InternalError::Canceled` maps `Canceled` to an internal compiler error (`E0034`). `Compilation::diagnostics` and `has_errors` return `Result<_, DriverError>`, `build` and `dump` return the internal error, and the CLI and the fixture harness pass it on.

Decided by [decision 0014](../decisions/0014-transactions-and-compile-time-blocks.md) ([#200](https://github.com/mgerhold/backseat/issues/200)) for Milestone 3a: executing compile-time blocks is the database's action **construct the program**.
- **Action:** once per revision, before ordinary analysis, the database copies the input AST into a program store and runs every compile-time block of the input in source order, each in its own AST transaction. A block's run is never memoized and never replayed; its outcome (committed, rolled back with its record, or not performed) is kept for the revision. No orchestration is added to the driver or the IDE.
- **Transactional view:** queries triggered by a block's run read the store as it stands, with the transaction's uncommitted edits. Derived results belong to an internal revision that every edit, commit and rollback advances, which discards them, so no result survives into another transaction state (criterion 6). Since #408 an event discards only the results that read what it changed, and a commit discards nothing ([decision 0027](../decisions/0027-dependency-tracking-and-invalidation.md); below). `Database::revision` keeps meaning the revision of the input.
- **Input:** the lowered AST stays the input; the constructed program is derived from it. A new input or execution policy discards the program and reruns every block. The queries that read the program become cancelable.

The transactional view (#211) implements decision 0014 §5 and §7 in `backseat-sema`:
- **Internal revisions:** every injection, commit and rollback, and the end of the construction, advances the internal revision of the construction. Until #408 the database kept one analysis (all derived results: scopes, types, check diagnostics, evaluations, BIR) per internal revision, each starting empty, so a file was analyzed again after each event; since #408 one analysis of the construction with dependency records replaces them (below). The analysis of the constructed program is separate. The active stack and its pending cycles are shared across the advances, and the construction record survives them.
- **View of the store:** the analysis reads the program store as it stands, through a shared snapshot taken on first use after each edit. The store copies itself on an edit only while a snapshot shares it, so the journal of decision 0014 §2 remains the only transaction mechanism.
- **Numbering:** during the construction a function's `FuncId` is its arena index, so an injection before other declarations doesn't change what a running frame's `fnN` names; the constructed program numbers functions in declaration order. The units of blocks, field types, hooks and attributes keep the arena numbering; since #530, `evaluation_units` and thus `dump bir --comptime` show them with the IDs of the constructed program, which the section of the functions called at compile time uses too. Since #253, extern functions are numbered together with the functions in declaration order in the constructed program, and from the top of the ID space during the construction (`u32::MAX` minus their arena index), so that no injected function takes their ID either.
- **Own errors:** semantic diagnostics are attributed to the declaration whose check produced them, not by span; syntax diagnostics keep the span rule.
- **Failed runs:** before a rollback, the diagnostics about the functions that the block injected are moved into its outcome with the injection labels; its other `E0005` diagnostics are kept and, after the last block, reported with a note only if a later block injects the name.

*Decided 2026-12-27* for Milestone 3c.3 by [decision 0027](../decisions/0027-dependency-tracking-and-invalidation.md) ([#382](https://github.com/mgerhold/backseat/issues/382); *accepted* 2026-12-27): the chain of analyses per internal revision is replaced by one analysis of the construction whose per-declaration results record the keys they read (name slots, member slots, member lists, completeness, field records, module lifecycle); an event discards only the results that read a key it changes. The analysis reads the store through a snapshot taken after each edit instead of per internal revision; a valid result from an earlier snapshot stays valid, since sema's edits only insert. Evaluation diagnostics are stored per result, and the memo journal of #159 stays separate ([decision 0027 §7](../decisions/0027-dependency-tracking-and-invalidation.md#7-the-transactional-view-the-memo-journal-and-internal-revisions)).

Dependency tracking (#408) implements decision 0027 in `backseat-sema` (module `tracking`):
- **Keys and records:** a `Tracker` of the input revision versions the keys of decision 0027 §2: name slots, member slots, member lists, class completeness, field records, module lifecycles, and a key per transaction scope for context-dependent results. Each memoized result of the construction (scope lookups of the bodies, checks, header sites, evaluations, BIR) is computed in a frame that records the keys it read with their versions and the evaluation results it read, transitively. Reading a Finalized module records nothing.
- **Events:** an event advances the internal revision; it compares the namespaces and members of the store with those of the last event and changes the keys of the slots that differ, so an injection and a rollback change exactly the slots they edit and a commit changes none. A finished class, a fixed or discarded field record and a module becoming Finalized change only their keys. Discarding is lazy: a result is validated when it is read, and versions only grow.
- **Storage:** the tables that are rebuilt from the store in one pass (namespaces, the name resolution of the bodies, the sites, the program table) are per snapshot; the derived results live in one table of the construction, the memo journal of #159 names entries by serial number, and the token-sequence table only grows during the construction. Evaluation units are validated under a reserved function ID that does not depend on the number of functions.
- **Units:** the check and run of a block, a hook run and a field's fixing are units whose kept diagnostics come from the results their own record read that are still valid when they end ([decision 0027 §9](../decisions/0027-dependency-tracking-and-invalidation.md#9-kept-diagnostics)). A nested construction no longer restarts the requester.
- **Safety net:** `Database::set_conservative_invalidation` and `Compilation::set_conservative_invalidation` (both `#[doc(hidden)]`) make every event discard every derived result; the driver test `conservative.rs` compares both modes over every fixture and example. `#[cfg(test)]` counters of computations, discards and key changes are read by the unit tests in `tracking/reuse.rs`.

## 7. AST storage and transactions

**Decision 5 — Agreed:** Use specialized, ECS-inspired, ID-based AST storage with stable identities, transactional edits and separate semantic information. Do not adopt a general-purpose ECS framework.

AST nodes and semantic entities refer to each other primarily through typed IDs instead of interconnected Rust references. An arena or comparable ID-based store owns the node data. Relationships and edits are validated through dedicated APIs.

The following language guarantees must be preserved:

- Renaming or moving an AST node does not change its identity.
- Removal or replacement detaches the original as an independently owned AST value; a replacement has its own identity.
- Compile-time reflection can observe partially constructed declarations.
- Temporary semantic invalidity is allowed during edits; affected queries return recoverable errors.
- All modifications respect module ownership, lifecycle and edit capabilities.

Each `comptime` block defines an AST transaction. Changes are visible to queries inside the transaction. Successful execution commits the changes; an uncaught error rolls them back, preserving the original subtree in an error wrapper for diagnostics and tooling. Temporary semantic invalidity does not by itself cause rollback. External side effects are not rolled back.

Query results must not leak incorrectly between the transactional view and committed state. Commit and rollback must correctly update or discard affected derived information. The choice between a change journal, copy-on-write, snapshots or another mechanism is open. The language guarantee of stable identity across AST edits does not by itself require retaining every ID across arbitrary editor revisions or separate compiler processes.

The `backseat-ast` crate implements the Milestone 1 storage, extended in Milestone 2 by arenas for statements and bindings ([§3.2](#32-ast)): one arena per node kind with typed IDs and separate provenance and parent columns, children allocated before their parents, at most one parent per node, and edits only through methods of the store. Since [#205](https://github.com/mgerhold/backseat/issues/205) the store has the edits of decision 0014 §1 (insert, remove, replace, rename and move for function declarations; replace and move for expressions) with their identity rules, and since [#206](https://github.com/mgerhold/backseat/issues/206) the transactions of decision 0014 §2 (an undo journal with `begin`, `commit` and `roll_back`; every edit requires an active transaction); the declaration edits take a `DeclId`, so they apply to compile-time blocks as well (#203, #205), and since [#251](https://github.com/mgerhold/backseat/issues/251) to extern declarations, which are a declaration kind of their own with arenas for them and for parameters (decision 0017). Its crate documentation describes the ID scheme, the storage design, the edits and the transactions.

Decided by [decision 0014](../decisions/0014-transactions-and-compile-time-blocks.md) ([#200](https://github.com/mgerhold/backseat/issues/200)) for Milestone 3a; this settles the open choice of mechanism above:
- **Mechanism:** a change journal in the AST store (`begin`, `commit`, `roll_back`). Edits require an active transaction; beginning a second one, or editing without one, is an `AstError` that sema reports as an internal error. There are no nested transactions: a helper joins the transaction of the block that called it.
- **Edits:** insert, remove, replace, rename and move for declarations (functions and compile-time blocks); replace and move for expression subtrees. Rename and move keep the ID; a replacement has its own ID; removal and replacement detach the original, which stays in the store with its ID. A node has at most one parent, and IDs are never reused, also not after a rollback.
- **Rollback:** restores the tree as it was before the transaction. The declarations that the transaction had attached stay in the store, detached, in the block's rollback record: diagnostics can label them and dumps can show them, but analysis never sees them.
- **Failure:** only an uncaught execution failure of the block rolls back (budget, cycle, denied capability, failed intrinsic); errors in injected code are ordinary diagnostics. A canceled block rolls back and runs again from the start in the next analysis.
- **Provenance:** injected nodes have `Provenance::Injected`, which names the originating block, the `inject` call (decision 0016 §7) and the source span of their tokens, if any.

*Milestone 3b* (decisions [0019](../decisions/0019-milestone-3b-plan.md), [0020](../decisions/0020-classes-and-type-values.md), [0021](../decisions/0021-reflection.md) and [0022](../decisions/0022-factories-and-identity.md); implemented by #330–#340 and validated by [#341](https://github.com/mgerhold/backseat/issues/341)): classes are declarations of the store, with fields, static functions and class-level compile-time blocks as members. A class is constructed in source order ([decision 0021 §9](../decisions/0021-reflection.md#9-construction-order)): each class-level block runs in its own transaction, the reflection intrinsics `field_count`, `FieldType`, `field_name` and `same_type` observe only the members introduced so far, and the block's injections are inserted into the class after it. Types are compile-time values of the built-in type `Type`. An anonymous class expression creates a fresh nominal type; the creation is an action logged per innermost unit and occurrence, which the analysis after an injection reuses instead of creating a new type, and `Memoize(F)` shares one type per argument key ([decision 0022 §7–§8](../decisions/0022-factories-and-identity.md#7-the-creation-log)). No class value reaches native code: static functions are lowered as ordinary functions with internal linkage, named by their path.

## 8. Extensible parsing

**Decision 6 — Agreed:** Use staged parsing with a handwritten recursive-descent parser and a configurable Pratt expression parser. All operator grammar is fixed per module after the early parsing phase.

The stages are:

1. Structural parsing: discover module declarations, imports, prelude configuration and relevant token groups; preserve unresolved expression tokens where necessary.
2. Operator environment construction: resolve activated operator declarations, symbols, precedence, associativity and fixity. Syntax declarations must be discoverable without arbitrary Backseat execution.
3. Expression parsing: use the resolved module-specific operator registry to parse expressions.

Compile-time code may generate expressions using registered operators and implement their semantic transformations. It may not introduce new operator grammar halfway through ordinary module processing. Core syntax, library-defined operator parsing and operator semantic expansion are distinct concerns.

The formatter must use a suitable operator environment without executing arbitrary user code. The exact early grammar, operator declaration syntax, activation rules and tokenization of user-defined symbols need specification. For Milestone 1, [decision 0005](../decisions/0005-milestone-1-grammar.md) specifies the early grammar of the subset, the fixed core operator environment (postfix call) and the tokenization of symbol characters as single-character tokens, which leaves the tokenization of user-defined symbols to Milestone 4. In `backseat-syntax`, the boundary between stages 2 and 3 is the `OperatorEnvironment` type (operators described by form, fixity, precedence and associativity), which is passed as data to the non-recursive Pratt expression parser; literals and names are atoms, not operators. Milestones 1 to 3a always use the fixed core environment (`OperatorEnvironment::core`), also for injected tokens (`parse_tokens`), so no declaration or activation syntax exists yet (#69); the `comptime` prefix of Milestone 2 is core syntax of the expression stage, not an operator of the environment ([decision 0009 §4](../decisions/0009-compile-time-expressions.md#4-operand-of-comptime-and-core-syntax)), as are the expression statements, the unit literal and the token-sequence literals of Milestone 3a. Since [decision 0032 §13](../decisions/0032-operator-syntax.md#13-the-operator-environment) (#490), calls, paths and grouping parentheses are built into the expression stage, the environment holds infix and prefix operators with precedence groups and associativity, and every entry point used the empty environment until operator sets were built (decision 0031 §20, #491). The structural stage also keeps the contents of a top-level compile-time block as an unresolved token group, and it matches the delimiters of token-sequence literals by kind ([decision 0016 §1](../decisions/0016-token-sequences-and-inject.md#matching-the-delimiters)). An incomplete operator environment in an editor must be handled conservatively with error recovery rather than guessed semantic structure.

*Planned 2026-12-29* for Milestone 4 by [decision 0031](../decisions/0031-milestone-4-plan.md) ([#475](https://github.com/mgerhold/backseat/issues/475); *accepted* 2026-12-29): every maximal run of symbol characters is one token, independent of the active operators ([decision 0031 §2](../decisions/0031-milestone-4-plan.md#2-tokenization)); calls, paths and grouping parentheses are built in, and library operators are infix and prefix ([decision 0031 §3](../decisions/0031-milestone-4-plan.md#3-built-in-expression-syntax)), declared in any module with named precedence groups and activated by the default prelude of `core` or an explicit import ([decision 0031 §4](../decisions/0031-milestone-4-plan.md#4-operator-declarations)–[decision 0031 §7](../decisions/0031-milestone-4-plan.md#7-activation-and-the-prelude)). A module's operator set is built from its preamble, the prelude and a structural parse of the imported modules' declarations, without executing code and without semantic analysis, for the compiler, `backseat fmt` and the language server's syntax services ([decision 0031 §8](../decisions/0031-milestone-4-plan.md#8-operator-sets-without-executing-code)). Injected tokens and transformer output are parsed with the operator set of the insertion site, and operator, precedence and prelude declarations in generated code are rejected ([decision 0031 §10](../decisions/0031-milestone-4-plan.md#10-generated-code-and-the-frozen-grammar)).

*Accepted 2026-12-29* by [decision 0032](../decisions/0032-operator-syntax.md) ([#477](https://github.com/mgerhold/backseat/issues/477)): the `OperatorEnvironment` holds infix and prefix entries keyed by symbol and fixity, each with a precedence group (and, for infix entries, an associativity), and the groups with their precomputed relation, instead of operators described by form and numeric precedence; calls, paths and grouping parentheses are parsed as built-in forms; the Pratt parser compares groups and reports operators of unrelated groups ([decision 0032 §13](../decisions/0032-operator-syntax.md#13-the-operator-environment), [§14](../decisions/0032-operator-syntax.md#14-parsing-recovery-and-depth)).

*Accepted 2026-12-29* by [decision 0034](../decisions/0034-transformers-and-expansion.md) ([#481](https://github.com/mgerhold/backseat/issues/481)): injected tokens are parsed with the operator set of the insertion site in every fragment (`parse_with_origins`, `parse_tokens`, `parse_members`), and transformer output with a new expression fragment as one expression; operands reach transformers as invisible groups that the expression stage parses as primaries; an operator, precedence or prelude declaration or an operator import in injected tokens is `E0083` (a grammar declaration in generated code). Semantic analysis, never the parser, expands operator uses ([decision 0034 §3](../decisions/0034-transformers-and-expansion.md#3-operands-and-invisible-groups), [§4](../decisions/0034-transformers-and-expansion.md#4-when-and-where-uses-expand), [§9](../decisions/0034-transformers-and-expansion.md#9-generated-code)).

*Implemented* by #489–#491, #494–#496 and #499 and validated with Milestone 4 by [#502](https://github.com/mgerhold/backseat/issues/502) (2027-01-02): the lexer reads maximal runs and the hygiene marker `#`; `backseat-library` builds each module's operator set from its preamble, the prelude and the structural parse of the imported modules, without executing code, for the compiler, `backseat fmt` and the language server's syntax services; injected tokens and transformer output are parsed with the operator set of the insertion site, and `backseat-sema` expands each use through its transformer.

## 9. Incremental computation

**Decision 7 — Agreed:** Design for incremental analysis from the beginning; prioritize correctness, initially permit conservative invalidation, and defer the Salsa decision.

Incrementality has three distinct levels:

- **Syntactic:** reuse unaffected source and syntax information where practical.
- **Semantic:** cache query results with dependencies and revision context.
- **Native code generation:** later reuse code generation work for unaffected functions or compilation units.

Semantic queries, cache storage and invalidation are behind internal abstractions. Compile-time action scheduling is distinct from query recomputation. Editing source can require rebuilding a semantic state; any replay of externally observable actions must follow the execution policy and language semantics rather than being an incidental cache behavior.

Decided by [decision 0014](../decisions/0014-transactions-and-compile-time-blocks.md) ([#200](https://github.com/mgerhold/backseat/issues/200)) for Milestone 3a: invalidation stays conservative. A new input discards every derived result, the constructed program and every injected declaration, and reruns every compile-time block from the start, together with the external effects the policy grants (their results are recorded once per revision in a read log, [decision 0015 §6](../decisions/0015-capability-gate.md#6-recording-reads-and-invalidation)). Within a revision, every edit, commit and rollback of a transaction discards the derived results (until #408; since then only the dependent ones, below); blocks are never replayed by query recomputation.

Evaluate Salsa after representative examples exist for transactional AST changes, reflection, identity-sensitive type factories and cyclic semantic dependencies. Salsa is not an initial required dependency. Persistent compilation caches and incremental native code generation are deferred.

*Planned 2026-12-24* for Milestone 3c by [decision 0024](../decisions/0024-milestone-3c-plan.md) ([#364](https://github.com/mgerhold/backseat/issues/364); *accepted* 2026-12-25): derived results record their dependencies per declaration, including negative lookups ("there is no `a`"), within one input revision, so that an injection, commit or rollback discards only the results that depend on what changed. A new input still rebuilds the whole program and reruns every block; reuse across input revisions is not part of 3c ([decision 0024 §11](../decisions/0024-milestone-3c-plan.md#11-dependency-tracking)).

*Decided 2026-12-27* for Milestone 3c.3 by [decision 0027](../decisions/0027-dependency-tracking-and-invalidation.md) ([#382](https://github.com/mgerhold/backseat/issues/382); *accepted* 2026-12-27): the keys are (namespace, name) slots, found or not, (class, name) member slots, a member list and a completeness key per class, field records and module lifecycle states; a commit discards nothing and a rollback is the reverse edits; context-dependent results end with their transaction; reading a Finalized module records nothing; the analysis of the constructed program is computed from scratch; no early cutoff. Tests observe reuse only through `#[cfg(test)]` counters, and a hidden conservative-invalidation option runs every fixture and example both ways as a safety net ([decision 0027](../decisions/0027-dependency-tracking-and-invalidation.md)).

Implemented by #408 (see §6): dependency tracking within one input revision, with lazy discarding on read; a new input still rebuilds everything. The language server builds a fresh database for every analysis, so nothing is reused across edits ([decision 0028 §3](../decisions/0028-ide-semantic-services.md#3-the-worker)). Validated with Milestone 3c.3 ([#414](https://github.com/mgerhold/backseat/issues/414)) by the counter tests of `backseat-sema` and the differential test of `backseat-driver`.

*Accepted 2027-01-02* by [decision 0037](../decisions/0037-salsa-evaluation.md) ([#501](https://github.com/mgerhold/backseat/issues/501)): Salsa is evaluated against the examples of Milestones 3 and 4, with spikes against salsa 0.29.0, and is **not adopted**. Construction (block runs, transactions, the read and creation logs, the scheduler and cycle detection) cannot be expressed as Salsa queries without changing observable behavior or replaying actions; the final analysis fits Salsa's model but gains nothing until construction can be reused across input revisions, which needs a replay policy of Backseat's own. Decision 0027's mechanism stays and is extended when reuse across revisions, early cutoff, durability or eviction are planned; named triggers reopen the evaluation ([decision 0037 §13](../decisions/0037-salsa-evaluation.md#13-the-result), [§14](../decisions/0037-salsa-evaluation.md#14-re-evaluation)).

## 10. Modules and dependency scheduling

**Decision 8 — Agreed:** Track module relationships separately from declaration-level semantic dependencies, with an initially single-threaded deterministic scheduler.

Circular imports are permitted in principle. Circular compile-time evaluation dependencies are errors. An import does not automatically require a module to have finalized. Declaration availability, resolved semantic information and finalization are distinct states.

All modules are discovered and initialized before ordinary processing. Module lifecycle states follow the language design (`NotStarted`, `Processing`, `Finalized`). Sequential declaration processing may be suspended while another module advances to satisfy a dependency. The scheduler must preserve the relative order of declarations and hooks within each module and respect applicable mutation restrictions.

Track active evaluation dependencies and report the full relevant chain when a required dependency cannot be resolved due to a cycle. Do not confuse ordinary recursion or legal circular imports with an illegal semantic evaluation cycle. Exported immutable compile-time bindings remain lazy and deterministic as specified in the language design.

The exact cross-module visibility rules for declarations that have not yet been constructed, the precise checkpoint model and some type/concept resolution cycle rules remain open. Parallel module processing is deferred.

*Planned 2026-12-24* for Milestone 3c by [decision 0024](../decisions/0024-milestone-3c-plan.md) ([#364](https://github.com/mgerhold/backseat/issues/364); *accepted* 2026-12-25): every file is a module below a project file; all module initializations run first, in a fixed order, and only register hooks. A compile-time request into another module first constructs that module to Finalized while the requester is suspended ("finalize on demand"), so compile-time code sees other modules only finalized; a request into a module that is already waiting on the requester is a cycle diagnostic with the chain across modules. Imports resolve against written exported declarations and need no construction, so circular imports alone are no dependency. Modules without such dependencies are constructed in a fixed order ([decision 0024 §7](../decisions/0024-milestone-3c-plan.md#7-cross-module-construction)).

*Milestone 3c.1* ([decision 0025](../decisions/0025-modules-imports-and-the-scheduler.md); implemented by #386–#393 and validated by [#394](https://github.com/mgerhold/backseat/issues/394)): a project is a directory with the project file `project.bs` (`project <name>;`) and its modules, the `.bs` files below `src/`, each named by its path (`src/geometry/shapes.bs` is `geometry::shapes`); a single file is a program of one module with the empty path and without imports. `backseat-project` loads a project into one source map, and the AST is one store with one root per module. Name resolution gives every module a namespace of its declarations and imports; single-name imports and qualified paths are absolute from the root and resolve against the written exported declarations, so circular imports alone are no dependency. The scheduler constructs the modules in module-path order with the states NotStarted, Processing and Finalized ([decision 0025 §14](../decisions/0025-modules-imports-and-the-scheduler.md#14-the-scheduler)): a compile-time request into a module that has not started constructs it to Finalized inside the requester's host call, in transactions of its own, and a request into a module that is Processing is one `E0041` (a circular compile-time dependency) with the chain of blocks and modules. Code generation produces one LLVM module named after the project, with module-qualified internal symbols (`@"census::count"`), the entry function recorded by sema as `@backseat.main` and one declaration per extern C function. Dependency tracking and initialization are not part of 3c.1; every module is still analyzed with the conservative invalidation of Milestone 3a.

*Milestone 3c.2* ([decision 0026](../decisions/0026-initialization-hooks-and-edit-ownership.md); implemented by #401–#405 and validated by [#406](https://github.com/mgerhold/backseat/issues/406)): a module may have one initialization `init { … }` directly after its imports. Its statements are registrations `on_class_complete(<handler>);`, checked statically once per revision for every module in module-path order before any module is constructed, so nothing in an initialization runs and its order is not observable; the result is a hook table per module. A module-level compile-time block may register hooks too, in its transaction. The construction walk raises the event "class complete" when it passes the last member of a declared class (and when a module-level block that injected a class commits); each registration of the module's hook table at that moment runs once for the class as the unit `<class>::hook@L:C`, in registration order and in its own transaction with fresh budgets, and may inject fields and static functions at the end of the class. A class is incomplete until its event's hook runs have finished. A hook run is a request into its handler's module, so it finalizes that module on demand and appears in the cycle chain of `E0041`. The host checks edit ownership before every edit: a block edits only its own module and a hook only the module that registered it, and no Finalized module is edited; a violation is an internal error, since no source form reaches it. Dependency tracking remains for 3c.3.

## 11. Native backend and target model

**Decision 9 — Agreed:** Use Inkwell as the primary LLVM interface in the dedicated backend crate. Use `llvm-sys` directly where necessary. Run the LLVM verifier on generated IR. Pin compatible toolchain versions through Nix and Cargo.

**Decision 10 — Agreed:** Initially support native x86-64 Linux. Make host and target distinct concepts and keep the target configuration explicit.

The initial target triple was `x86_64-unknown-linux-gnu`. Since [decision 0023](../decisions/0023-portable-executables.md) there are two targets, which differ only in their C library: the default `x86_64-unknown-linux-musl` and `x86_64-unknown-linux-gnu`; `backseat build` and `backseat dump` select one with `--target`. The default is a constant of the driver, never the host. The target model supplies relevant pointer sizes and alignments, endianness, layouts, ABI and calling conventions. Both native lowering and target-dependent compile-time operations must use it. Windows, macOS, AArch64 and bare-metal targets are deferred. A general backend abstraction is not needed until there is a concrete second backend or another clear use case.

The compiler emits object code and links an executable in the initial vertical slice. ABI details, FFI beyond the extern C functions of Milestone 3a.1 (below), advanced object layout and runtime failure handling will be specified as needed. The program entry point is `main()` and Backseat source files use `.bs`; supported entry-point signatures beyond the initial example are not yet specified.

For the initial slice, [decision 0006](../decisions/0006-entry-point-and-linking.md) fixes the entry-point ABI (a generated C-ABI `main` wrapper around the Backseat `main`; exit status = low 8 bits of the `I32` result), internal linkage with plain symbol names, the object settings (generic `x86-64` CPU, PIC, default code model, no optimization) and native linking (`clang --target=… -fuse-ld=lld` as linker driver, dynamically against glibc, overridable with `BACKSEAT_LINKER`). [Decision 0023](../decisions/0023-portable-executables.md) keeps that link for `x86_64-unknown-linux-gnu` and links the default target `x86_64-unknown-linux-musl` statically: `ld.lld -static -pie --no-dynamic-linker` with musl's `rcrt1.o`, `crti.o`, `libc.a` and `crtn.o` from `BACKSEAT_MUSL_DIR` (set by the dev shell), with `ld.lld` overridable by `BACKSEAT_LLD`. [Decision 0030](../decisions/0030-distributable-compiler.md) (§4, §5) adds a step between each variable and its fallback: the `ld.lld` and the musl files bundled in the installation of the `backseat` binary (`lib/backseat/bin/ld.lld`, `lib/backseat/x86_64-unknown-linux-musl/`), which the CLI determines from `std::env::current_exe` and passes to the driver. The triple alone decides between static and dynamic linking (`Target::libc`). Static musl executables need no program interpreter and run on any x86-64 Linux system.

*Milestone 3a.1* ([decision 0017](../decisions/0017-first-output-slice.md#6-symbol-names-namespace-and-linkage)): extern C functions (`unsafe extern function putchar(c: I32) ~> I32;`) are the first external symbols: LLVM declarations with external linkage, the C calling convention and their verbatim names, resolved against libc by the linker (a symbol that no linked library defines is the linker's error `E0033` at `build`). The compile-time interpreter never calls them; the host refuses such a call (`E0050`). The reference program `examples/hi.bs` prints `Hi` through `putchar` (validated with Milestone 3a.1, #258).

## 12. Shared tooling, diagnostics and execution policy

Diagnostics have a renderer-independent structured representation. Ariadne renders terminal diagnostics from the beginning; the language server converts them to LSP diagnostics. Generated code diagnostics need source provenance and, when appropriate, related locations identifying the transformation.

The language server is a protocol adapter over reusable IDE services. The formatter operates on source syntax, and the linter can consume both syntax and semantic queries. Mandatory language rules are compiler errors, not configurable lint rules.

For Milestone 1, `backseat-ide` (#85) owns the open documents (identified by opaque strings, replaced in full by each change with a strictly increasing version) and parses each version eagerly; each document version owns a single-file source map, so repeated changes do not grow a shared map. It provides the syntax diagnostics and the document symbols (functions and, since Milestone 3a.1, extern declarations with their full and name spans) of a document; its [crate documentation](../../crates/backseat-ide/src/lib.rs) is the detailed reference. `backseat-lsp` (#86) adapts these services to the protocol ([decision 0007](../decisions/0007-lsp-library.md)): it publishes the converted diagnostics after each open and change, clears them on close, answers document-symbol requests and converts byte offsets to positions in the negotiated encoding; see its [crate documentation](../../crates/backseat-lsp/src/lib.rs). Since Milestone 3a.2, formatting is offered through the language server as well as through `backseat fmt`: `backseat-ide` formats an open document with `backseat-fmt`, and `backseat-lsp` answers `textDocument/formatting` with one edit that replaces the whole document, or none if it is already formatted ([decision 0018 §4](../decisions/0018-editor-integration.md#4-formatting)). The first editor integration, the VS Code extension in `editors/vscode/`, starts `backseat lsp` as its language server and adds a TextMate grammar and a command that builds and runs the current file (since #413 the document's project, through `backseat run`); it holds no analysis of its own ([decision 0018](../decisions/0018-editor-integration.md), validated with Milestone 3a.2, #294).

**Proposed policy details:** IDE analysis must not automatically grant arbitrary compile-time access to the machine. Pure computation, reflection and permitted AST transformations can run with bounded resources. External filesystem access is restricted; network access and interactive input are disabled for normal IDE analysis. Explicit trusted builds may grant capabilities according to a permission policy. Limits, cancellation and unavailable-capability diagnostics should be added with the interpreter rather than retrofitted later. An incomplete semantic result is preferable to a frozen editor or silently assuming a generated declaration exists.

The exact permission/effect taxonomy and enforcement implementation remain open.

*Planned 2026-12-24* for Milestone 3c by [decision 0024](../decisions/0024-milestone-3c-plan.md) ([#364](https://github.com/mgerhold/backseat/issues/364); *accepted* 2026-12-25): the language server becomes semantic. Analysis runs on a worker thread and is canceled by the next edit; semantic diagnostics are published; hover shows the kind, signature and provenance of a declaration, and go-to-definition works across files and into injected code; open documents override the files on disk. IDE analysis never grants a capability and reports a denied one. Completion and semantic tokens are not part of 3c ([decision 0024 §12](../decisions/0024-milestone-3c-plan.md#12-the-ide)).

*Accepted 2026-12-27* for Milestone 3c.3 by [decision 0028](../decisions/0028-ide-semantic-services.md) ([#395](https://github.com/mgerhold/backseat/issues/395)): `backseat-ide` depends on `backseat-sema` and loads projects through the LLVM-free crate `backseat-project`. A document belongs to the nearest ancestor directory with `project.bs` whose `src/` contains it; a document inside a project directory but outside `src/` gets syntax diagnostics only, and documents outside every project directory are single files. Each analyzed project has one worker thread, which builds a fresh database from a `Send` snapshot of the project's inputs (open documents over the files on disk), with its own source map, and answers the project's hover, go-to-definition and code-action requests in order; any change of the inputs cancels the analysis at once. Syntax services stay on the main loop. The server uses the CLI's budgets, grants nothing and gives sema an empty environment; its `E0045` note is "the language server grants no capabilities". Diagnostics are published once, in the file of their primary label, with secondary labels as related information in their own files and location-less ones on `project.bs`. **Structured suggested edits:** a diagnostic of `backseat-diagnostics` may carry suggestions, each a message and edits (a span and its new text); the terminal renderer shows only the help, and the language server offers them as quick fixes, first for the imports of `E0005` and `E0006` ([decision 0028 §10](../decisions/0028-ide-semantic-services.md#10-quick-fixes-that-add-imports)). Granting capabilities to the server later, for example through `project.bs` and only in a trusted workspace, is an outlook, not a decision ([decision 0028 §18](../decisions/0028-ide-semantic-services.md#18-outlook-granting-capabilities-to-the-language-server)).

Implemented for diagnostics in #409: the `Workspace` of `backseat-ide` keeps the open documents and the projects with their workers, which report through a channel that the main loop of `backseat-lsp` waits on together with the client connection; the workers know nothing about the protocol. The loader of `backseat-project` takes the open documents as an overlay and the cancellation flag, and names files relative to the project directory.

Implemented for hover and go-to-definition in #410: `backseat-sema` answers the IDE queries of decision 0028 §11 (the node at an offset, definitions of names, path segments and members, modules, origins and signatures) from the constructed program; the worker answers `Hover` and `Definition` queries from the database of its last completed analysis, and `backseat-lsp` converts them to Markdown hovers with file links and to one location.

Implemented for quick fixes in #411: `Diagnostic` carries `Suggestion`s of `Edit`s, which the terminal renderer ignores; sema attaches one to an `E0005` or `E0006` per module that exports the name, inserting the import where decision 0028 §10 puts it; the worker answers a `QuickFixes` query from the diagnostics of its last analysis, and `backseat-lsp` converts the answer to `quickfix` code actions with versioned workspace edits.

Validated with Milestone 3c.3 ([#414](https://github.com/mgerhold/backseat/issues/414)): besides the tests of `backseat-ide` and `backseat-lsp`, scripted sessions with the built `backseat lsp` (`crates/backseat-cli/tests/lsp_session.rs`) check the reference program's diagnostics in every file, an edit during a long analysis, a denied read of a variable set in the server's environment, hover and go-to-definition into hook-injected members, an import quick fix and the requests of Build and Run.

Validated with Milestone 4 ([#502](https://github.com/mgerhold/backseat/issues/502)): scripted sessions on `examples/operators/` check hover and go-to-definition on operators, bound names, transformer references and attribute paths, the document symbols of operator and precedence declarations, diagnostics of expanded code with related information into `backseat-core:/core.bs`, the quick fixes of Milestone 4 and formatting with the project's operator sets.

*Agreed* (approved by the project owner in the pull request for #129, 2026-12-04) for Milestone 2 in [decision 0011](../decisions/0011-execution-policy.md) (#129):
- **Budgets:** every compile-time evaluation runs with its own budgets, by default 10 000 000 steps (BIR statements and terminators) and a call depth of 1024. A nested evaluation gets fresh budgets, and there is no wall-clock limit.
- **Configuration:** the `ExecutionPolicy` is an input of the semantic database, set through the driver API (`Compilation::set_execution_policy`, #136); changing it starts a new revision.
- **Cancellation:** a shared flag is checked before every step. Sema queries that can evaluate return `Result<_, Canceled>`, and nothing canceled is memoized. Implemented in #159; see §6 for the query signatures and the driver's internal error.
- **Nesting:** at most 64 levels of nested evaluations by default (`max_evaluation_nesting`, amendment of 2026-12-11, #162). Sema memoizes the nesting height of every result, keeps at most that many evaluations on the Rust stack by performing deeper evaluations first, and fails exactly the lowest evaluation of a chain that is too long, independent of query order.
- **Diagnostics:** an exhausted budget is reported as `E0042` (steps) or `E0043` (call depth), an evaluation nested too deeply as `E0044`.
- **[Milestone 3a](roadmap.md#51-milestone-3a--injection-transactions-and-the-capability-gate):** the capability gate and the proof that the interpreter has no path to host resources.

Decided for Milestone 3a in [decision 0015](../decisions/0015-capability-gate.md) (#201):
- **Grants:** the `ExecutionPolicy` holds a set of granted capabilities, empty by default, set through `Compilation::set_execution_policy` only; there is no CLI flag, so the CLI grants nothing. The only capability is reading one named environment variable (`ReadEnv(name)`, provisional).
- **Environment:** the driver supplies an environment provider (by default the process environment; tests pass a fixed map); changing it starts a new revision. Each granted read is recorded once per revision and never repeated or rolled back. Since [#215](https://github.com/mgerhold/backseat/issues/215), `Compilation::load` installs `ProcessEnvironment` of `backseat-driver`, `Compilation::set_environment` replaces it, and the driver re-exports `Capability` and `Environment`.
- **Diagnostics:** a denied capability (`E0045`), an unusable variable (`E0046`), a malformed intrinsic argument (`E0047`) and a compile-time-only intrinsic called at runtime (`E0048`). A denied request fails its evaluation or block, and a block rolls back its transaction.
- **No other path:** a test scans the sources of the interpreter and of the crates linked into it for `std::fs`, `std::net`, `std::process`, `std::env`, `std::time` and further forms, and checks an allowlist of those crates.

## 13. Standard library and runtime boundary

The implementation separates irreducible compiler intrinsics, foundational Backseat library facilities (`core`) and higher-level standard library facilities (`std`). Operators, concepts, patterns and derives should use the intended library mechanisms wherever practical. Early provisional bootstrap mechanisms must be isolated and documented rather than silently becoming permanent language semantics.

*Planned 2026-12-29* for Milestone 4 by [decision 0031](../decisions/0031-milestone-4-plan.md) ([#475](https://github.com/mgerhold/backseat/issues/475); *accepted* 2026-12-29): `core` is written in Backseat in `library/core/`, embedded in the compiler binary and mounted as the module root `core`, identically in the CLI, the language server and tests; `core` is a reserved module name. Its arithmetic operators are backed by narrow intrinsics that the interpreter and native code both implement ([decision 0031 §6](../decisions/0031-milestone-4-plan.md#6-the-core-library), [decision 0031 §12](../decisions/0031-milestone-4-plan.md#12-the-example-convenience)).

*Accepted 2026-12-29* by [decision 0033](../decisions/0033-core-library-and-prelude.md) ([#478](https://github.com/mgerhold/backseat/issues/478)): `core` is one module from the file `library/core/core.bs`, embedded by the crate `backseat-library`; it declares the primitive types and the intrinsics with compiler-recognized intrinsic attributes (`[[intrinsic::I32]] export class I32;`), which replace the provisional built-in scope; its arithmetic intrinsics `add_i32`, `sub_i32`, `mul_i32` and `neg_i32` are private to it ([§1](../decisions/0033-core-library-and-prelude.md#1-layout-and-embedding)–[§5](../decisions/0033-core-library-and-prelude.md#5-the-arithmetic-intrinsics)). Implemented by #492: `backseat-sema` mounts `core` in every compilation and every analysis of the language server, checks its intrinsic declarations against the compiler's table of intrinsics and gives every module its exported declarations as the prelude; the provisional built-in scope is gone.

*Implemented* by #492, #493 and #496 and validated with Milestone 4 by [#502](https://github.com/mgerhold/backseat/issues/502) (2027-01-02): `core` also declares the precedence groups `Pipeline`, `Additive`, `Multiplicative` and `Negation` and the operators `+`, `-`, `*`, prefix `-` and `|>`, each expanded by a transformer of `core`; the interpreter and native code implement the arithmetic intrinsics (an overflow is `E0082`, arithmetic overflow, at compile time and a trap at runtime), which are the only intrinsics that Milestone 4 adds ([development §6](development.md#6-diagnostics)).

Introduce a native runtime only where needed for platform integration, allocation or failure handling. Do not require a separate Backseat runtime for programs that do not use such facilities. The precise library module hierarchy and runtime ABI remain open.

Until then, the C library is the runtime: it calls the generated C-ABI `main` wrapper and provides the extern C functions ([decision 0006](../decisions/0006-entry-point-and-linking.md), [decision 0017](../decisions/0017-first-output-slice.md)). Since [decision 0023](../decisions/0023-portable-executables.md#6-musl-at-run-time), executables of the default target are linked statically against musl, which runtime facilities must take into account: a static executable cannot load shared libraries (`dlopen`); threads created through `pthread_create` get 128 KiB of stack by default (glibc usually 8 MiB); extern C functions resolve against musl's `libc.a`, so glibc-only functions are undefined symbols, and there is no NSS and only UTF-8 and the C locale. Facilities that need these use the dynamic target `x86_64-unknown-linux-gnu`, or the default is revisited.

## 14. Remaining architecture work

The ten decisions above establish the overall architecture. The following still require concrete designs during the indicated roadmap slices:

| Open detail | Earliest relevant slice |
| --- | --- |
| CST/AST lowering API (Milestone 1 lowering agreed in §3.2), BIR instruction definitions (Milestone 1 subset agreed in §3.3; entry-point ABI and linking: [decision 0006](../decisions/0006-entry-point-and-linking.md)) | 1 |
| Interpreter values, target model, host interface (Milestone 2 subset: [decision 0010](../decisions/0010-interpreter-and-host-interface.md)), budgets and cancellation ([decision 0011](../decisions/0011-execution-policy.md)) | 2 |
| Permissions and the capability gate | 3a (decided in [decision 0015](../decisions/0015-capability-gate.md)) |
| AST transaction mechanism, evaluation identity, semantic invalidation, lifecycle/checkpoint and cross-module visibility rules | 3a–3c ([roadmap §5](roadmap.md#5-milestone-3--metaprogramming-proof-of-concept)): transactions and conservative invalidation in 3a (decided in [decision 0014](../decisions/0014-transactions-and-compile-time-blocks.md)), cross-module visibility and checkpoints in 3c |
| Declarative operator syntax, activation, tokenization and parsing bootstrap | Basic scaffolding in 1; full proof in 4 |
| Ownership dataflow, lifetime constraints, cleanup elaboration | BIR groundwork in 1; full proof in 5 |
| Salsa suitability | After representative metaprogramming and library-extension examples |

*Planned 2026-12-29* by [decision 0031](../decisions/0031-milestone-4-plan.md) (accepted 2026-12-29): the operator row is Milestone 4's ([decision 0031 §2](../decisions/0031-milestone-4-plan.md#2-tokenization)–[decision 0031 §8](../decisions/0031-milestone-4-plan.md#8-operator-sets-without-executing-code)); the Salsa evaluation is the closing task of Milestone 4, against the examples of Milestones 3 and 4, and its result is recorded before anything is adopted ([decision 0031 §14](../decisions/0031-milestone-4-plan.md#14-deferred-items)).

*Implemented* by #489–#500 and validated with Milestone 4 by [#502](https://github.com/mgerhold/backseat/issues/502) (2027-01-02): the operator row is done for infix and prefix library operators; postfix and word operators are deferred ([roadmap §6](roadmap.md#6-milestone-4--library-defined-language-extensions)).

*Accepted 2027-01-02* by [decision 0037](../decisions/0037-salsa-evaluation.md) ([#501](https://github.com/mgerhold/backseat/issues/501)): the row "Salsa suitability" is answered: Salsa is not adopted, and the evaluation is reopened by the triggers of [decision 0037 §14](../decisions/0037-salsa-evaluation.md#14-re-evaluation) (§9).

Implementation choices may be refined as evidence emerges. Changes to agreed architectural decisions should be recorded explicitly rather than treated as incidental implementation details.
