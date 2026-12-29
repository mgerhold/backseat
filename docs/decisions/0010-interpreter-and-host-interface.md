# 0010 — Interpreter and compiler host interface in Milestone 2

## Status

*Accepted* (approved by the project owner, 2026-12-03). The owner gave preferences before drafting ([#128](https://github.com/mgerhold/backseat/issues/128), comments "Owner preferences", "Owner preferences, second round" and "Owner preferences, third round"):
- **While planning Milestone 2** ([#118](https://github.com/mgerhold/backseat/issues/118)): how results enter the program, reentrancy, differential tests.
- **Before drafting:** the remaining answers on values, the evaluation unit, error scope, cycles, the execution step, the host handle, extension of the trait, internal errors, the per-function query, names, the public value query and differential execution.
- **In review** (asked in the conversation, recorded on #128): the normalization of the cycle diagnostic, the error type of `Database::interpret`, which syntax errors belong to a function, and the heading of the `--comptime` dump.

The column "Source" in the overview records where each answer came from.

Amended 2026-12-03 (approved by the project owner): two points of the per-function BIR found while implementing it (#132, comment "Owner preferences, second round"): a call of a function whose signature has an error makes the caller's BIR unavailable, because sema keeps such a function in the scope; and the span rule for a function's own errors is inclusive, except for the diagnostic of a missing `main`; see [§6](#6-checked-bir-per-function).

Amended 2026-12-11 (approved by the project owner): `HostError::Canceled` lets the host refuse a request because the analysis was canceled while it served it, for example while it built the function; the interpreter then stops with `EvaluationErrorKind::Canceled` and the same frame stack as if it had seen the cancellation flag before the callee's first step, instead of a host error ([#159](https://github.com/mgerhold/backseat/issues/159)); see [§4](#4-host-interface).

Amended 2026-12-11 by [decision 0011 §1](0011-execution-policy.md#1-budgets) (approved by the project owner, [#162](https://github.com/mgerhold/backseat/issues/162), comments "Owner preferences", "Owner preferences, second round" and "Owner preferences, third round"): nested evaluations are capped by the execution policy's `max_evaluation_nesting` instead of being bounded only by the number of functions, with the diagnostic `E0044`; see [§7](#7-reentrancy-and-cycles). The new `HostError::Abandoned` lets the host stop a run for a reason of its own, which sema uses when it defers an evaluation or fails it with `E0044`; `Canceled` means only a real cancellation; see [§4](#4-host-interface).

Amended 2026-12-04 by [decision 0011 §6](0011-execution-policy.md#6-diagnostics) (approved by the project owner): consecutive stack entries with the same function and call site collapse into one call-stack label ([§8](#8-errors)).

Amended 2026-12-11 (approved by the project owner): details of `backseat dump bir --comptime` found while implementing it (#142, comment "Owner preferences"): the query `Database::evaluation_units`, the output for a file with errors or without compile-time code, and the usage error for other stages; see [§5](#5-evaluation-unit-and-results).

Amended 2026-12-13 (approved by the project owner, [#176](https://github.com/mgerhold/backseat/issues/176), comment "Owner preferences"): editorial corrections without a change of the decision: the error kind `EvaluationErrorKind::Abandoned` of the 2026-12-11 amendment is listed in [§8](#8-errors); the date of the amendment by decision 0011 §6 is given; [§1](#1-crate-and-dependencies) no longer says that the IDE crates use sema's queries, since they do not depend on sema; and [§9](#9-differential-execution) names how the fixtures use `Database::interpret`, through `Compilation::interpret_main` in the driver's fixtures target.

Amended 2026-12-13 (approved by the project owner, [#177](https://github.com/mgerhold/backseat/issues/177), comment "Owner preferences"): sema exposes its translation from `FuncId` to `FunctionId` as the public query `Database::function_of(FuncId) -> Option<FunctionId>`, which names the functions of a frame stack in sema's diagnostics and in the driver's message of a failed run; see [§4](#4-host-interface).

Amended 2026-12-14 (approved by the project owner, [#197](https://github.com/mgerhold/backseat/issues/197), comment "Owner preferences"): editorial update without a change of the decision: [decision 0012](0012-milestone-3-slices.md) splits Milestone 3 into three slices, and the references to Milestone 3 in [§4](#4-host-interface) and [§5](#5-evaluation-unit-and-results) name and link the slice where the referenced item now lives, Milestone 3a for the capability gate and effectful compile-time code.

Amended 2026-12-14 (by [decision 0014](0014-transactions-and-compile-time-blocks.md), [#200](https://github.com/mgerhold/backseat/issues/200), approved by the project owner 2026-12-15): AST transactions and effectful compile-time blocks of Milestone 3a. The host gains `inject` with an opaque token-sequence handle and `HostError::Rejected`, and only the run of a compile-time block may edit ([§4](#4-host-interface)). A compile-time block is a scheduled action with a unit `comptime@L:C` that is never memoized; `comptime_value` covers the effect-free evaluations, memoized per internal revision, and `evaluation_units` lists the units of blocks ([§5](#5-evaluation-unit-and-results)). While the program is constructed, `FuncId`s are arena indices, and semantic diagnostics count as a function's own errors by the declaration whose check produced them, not by span ([§6](#6-checked-bir-per-function)). A block's run is a root of the active stack, and no evaluation is deferred inside it ([§7](#7-reentrancy-and-cycles)). The other rules of this record stay valid.

Amended 2026-12-14 (by [decision 0015](0015-capability-gate.md), [#201](https://github.com/mgerhold/backseat/issues/201), approved by the project owner 2026-12-15): the capability gate and the review items of [#181](https://github.com/mgerhold/backseat/issues/181). `evaluate` takes the entry as `Rc<Function>` and returns `Canceled` and `Abandoned` apart from `EvaluationError` (`Stopped`), and executes intrinsic calls ([§3](#3-execution-state-and-steps)); `HostError` is split into `HostError { Refused, Canceled, Abandoned }` and `Refusal`, which holds the error kind of the gate, `Denied(Capability)`, and the host gains `read_env` ([§4](#4-host-interface)); `Database::evaluation_units` returns the units without their names ([§5](#5-evaluation-unit-and-results)); `EvaluationErrorKind` loses `Canceled` and `Abandoned`, and a refused intrinsic request has the intrinsic call as the innermost stack entry ([§8](#8-errors)). The other rules of this record stay valid.

Amended 2026-12-15 (by [decision 0016](0016-token-sequences-and-inject.md), [#199](https://github.com/mgerhold/backseat/issues/199), approved by the project owner 2026-12-15): token sequences. `Value` and `Constant` gain a variant holding a `TokenSequenceHandle`, one per token-sequence literal ([§2](#2-values)); the diagnostics of a rejected injection belong to the block's outcome and are not errors of the function that contains the literal ([§6](#6-checked-bir-per-function)); a rejected injection and `inject` outside a block's run (`E0049`) are program errors ([§8](#8-errors)). The other rules of this record stay valid.

Amended 2026-12-20 (by [decision 0017](0017-first-output-slice.md), [#241](https://github.com/mgerhold/backseat/issues/241), approved by the project owner 2026-12-20): parameters and extern C functions of Milestone 3a.1. A call fills the callee's parameter slots from its arguments ([§3](#3-execution-state-and-steps)); the host refuses a request for an extern function with `Refusal::Extern(FuncId)` ([§4](#4-host-interface)), which is the program error `E0050` ([§8](#8-errors)); `Compilation::interpret_main` reports such a stop as `InterpretOutcome::ExternCall`, for which the differential comparison is not applicable ([§9](#9-differential-execution)). The other rules of this record stay valid.

Amended 2026-12-22 (by [decision 0022](0022-factories-and-identity.md), [#321](https://github.com/mgerhold/backseat/issues/321), approved by the project owner 2026-12-22): compile-time-only functions have no evaluation units; colliding unit names in copies of injected code get `#n`, numbered in injection order; the units of sites in static functions of anonymous types are named with their type, `class@3:5#1::comptime@4:20` ([§5](#5-evaluation-unit-and-results); [decision 0022 §9](0022-factories-and-identity.md#9-printing-and-numbering), [§10](0022-factories-and-identity.md#10-dumps)). The other rules of this record stay valid.

Amended 2026-12-25 (by [decision 0025](0025-modules-imports-and-the-scheduler.md), [#371](https://github.com/mgerhold/backseat/issues/371), *accepted* 2026-12-27): in a project, unit names are qualified by the module path (`a::comptime@5:1`) ([§5](#5-evaluation-unit-and-results)); a compile-time request into a module that is still being constructed is a cycle across modules, reported once as `E0041` with labels on the requests and the note ``cycle: a::comptime@5:1 → module b → b::comptime@5:1 → module a`` ([§7](#7-reentrancy-and-cycles); [decision 0025 §10](0025-modules-imports-and-the-scheduler.md#10-names-of-units-and-created-types), [§14](0025-modules-imports-and-the-scheduler.md#14-the-scheduler)).

Amended 2026-12-27 (by [decision 0026](0026-initialization-hooks-and-edit-ownership.md), [#377](https://github.com/mgerhold/backseat/issues/377), *accepted* 2026-12-27): a hook run is an evaluation unit named `<class>::hook@L:C`, where `L:C` is the position of its registration, qualified by the module path in projects ([§5](#5-evaluation-unit-and-results); [decision 0026 §9](0026-initialization-hooks-and-edit-ownership.md#9-names-and-reports-of-hook-runs)). The other rules of this record stay valid.

Amended 2026-12-27 (by [decision 0029](0029-parameter-dependent-paths.md), [#359](https://github.com/mgerhold/backseat/issues/359), *accepted* 2026-12-27): the host gains a method that looks up a static function on a type value for the new terminator `PathCall` and returns its `FuncId` ([§4](#4-host-interface)); at `PathCall`, a wrong argument count or argument type against the looked-up callee, and at the new instruction `Check`, a value of the wrong type, are program errors with the static codes (`E0007`, `E0010`, `E0012`, `E0057`); every other violated assumption stays an internal error ([§8](#8-errors); [decision 0029 §8](0029-parameter-dependent-paths.md#8-bir-and-the-interpreter)). The other rules of this record stay valid.

Amended 2026-12-29 (by [decision 0033](0033-core-library-and-prelude.md), [#478](https://github.com/mgerhold/backseat/issues/478), *accepted* 2026-12-29): an overflow of the arithmetic intrinsics `add_i32`, `sub_i32`, `mul_i32` and `neg_i32`, which the interpreter computes itself, is the program error `E0082` (arithmetic overflow), with the frame labels of [§8](#8-errors); `interpret_main` returns it as `InterpretError::Failed` ([§9](#9-differential-execution); [decision 0033 §5](0033-core-library-and-prelude.md#5-the-arithmetic-intrinsics), [decision 0033 §6](0033-core-library-and-prelude.md#6-overflow)).

## Context

[Architecture Decision 2](../architecture/architecture.md#4-compile-time-interpreter) is agreed: checked BIR is interpreted directly through a virtual execution environment and a compiler host interface, with no bytecode IR and no JIT.
- The interpreter must not depend on the concrete semantic database ([§4.1](../architecture/architecture.md#41-compiler-host-interface), [development §2.2](../architecture/development.md#22-dependency-boundaries)).
- A host request can trigger further semantic analysis or BIR generation, and illegal dependency cycles must be diagnosed.
- Open until now: the value representation, the host trait and reentrant evaluation ([architecture §14](../architecture/architecture.md#14-remaining-architecture-work), [language design record §25.1](../language/language-design-decisions.md#251-architectural-questions-and-their-resolution-status) item 2).

[Decision 0009](0009-compile-time-expressions.md) decides the language side of Milestone 2:
- **Forms:** `comptime <expression>` and `comptime let <name> = <expression>;`.
- **Evaluation:** every evaluation (a transfer or the initializer of a binding) is performed exactly once per compilation, in source order within a body, also when unused (§9). No evaluation is performed if it or a function it calls has an already reported error. A failed evaluation is a program error at its site, and the program then has no BIR.
- **Values:** only `I32` values are transferred to runtime, and a binding may hold a function reference (§8).

It left to this record how results enter the program and how cycles are detected.

Current state:
- **BIR:** `backseat-ir` has constants, assignments, call terminators and `return`. Operands are constants only: an `I32` value or a function reference `Constant::Function(FuncId)`, whose type is `Type::Function(FuncId)` ([architecture §3.3](../architecture/architecture.md#milestone-1-bir-subset)).
- **BIR queries:** `Database::bir` builds the BIR of the whole file, and only if the file has no error. Its result is a `CheckedBir` (`Built`, `HasErrors`, `InternalError(BirBuildError)`) ([architecture §6](../architecture/architecture.md#6-semantic-state-management)). The function `fnN` is the `N`-th function of the file.

Budgets, cancellation, the structural guarantee and their diagnostics are decided in [#129](https://github.com/mgerhold/backseat/issues/129) (decision 0011); this record defines only what a step is.

## Decision

### Overview

| # | Question | Rule | Source |
| --- | --- | --- | --- |
| 1 | Crate and dependencies | `backseat-interpreter` depends on `backseat-ir`, `backseat-base` and `thiserror`; only `backseat-sema` depends on it | owner (before drafting: no direct use by driver or fixtures), proposed (details) |
| 2 | Values | `Value { I32(i32), Function(FuncId) }`; later growth to virtual memory with target layout, never host pointers | owner (before drafting) |
| 3 | Execution state | frames as data on an explicit stack; no Rust recursion per Backseat call; one step per statement and per terminator | owner (before drafting: step), proposed (frames) |
| 4 | Host interface | trait `Host` with one method per operation; `function(FuncId) -> Result<Rc<Function>, HostError>` | owner (before drafting) |
| 5 | Evaluation unit | a standalone synthesized function `comptime@L:C` per evaluation, outside the program; bindings enter as constants; public query `Database::comptime_value` | owner (planning: synthesized function, constant at the site; before drafting: standalone, name, public query, `dump bir --comptime`), proposed (details) |
| 6 | Checked BIR per function | `Database::function_bir`, memoized; per-function errors; `Database::bir` assembles the program from it | owner (before drafting) |
| 7 | Reentrancy and cycles | sema keeps a stack of active builds and evaluations; `E0041` at the cycle's first evaluation in source order, with the chain as labels | owner (planning: reentrancy; before drafting: detection, presentation, texts; in review: normalization), proposed (details) |
| 8 | Errors | `EvaluationError` with a kind and the frame stack; internal errors pass through query results; call stacks as up to 8 labels | owner (before drafting) |
| 9 | Differential execution | `Database::interpret(FunctionId)` with its own error type; exit status = low 8 bits of the `I32` result | owner (planning: every `[run]` fixture; before drafting: sema method; in review: error type) |

### 1. Crate and dependencies

- The new crate **`backseat-interpreter`** contains the values, the execution state, the evaluator and the host trait.
  - **Dependencies:** `backseat-ir` (the BIR it executes), `backseat-base` (spans in its error stack) and `thiserror`.
  - It has no dependency on `backseat-sema`, `backseat-ast`, `backseat-syntax`, `backseat-diagnostics` or LLVM. It doesn't depend on `backseat-diagnostics` because converting errors into diagnostics is the host's job.
- **`backseat-sema` depends on it** and implements its host trait. Sema builds the evaluation units, runs the interpreter, converts its errors into diagnostics and exposes the results through queries (§5, §9).
- **Nobody else depends on it directly** (owner): `backseat-driver`, `backseat-cli`, `backseat-fixtures` and the IDE crates don't depend on it; those that need compile-time results (the driver, and through it the CLI and the fixture tests) use sema's queries. The IDE crates don't depend on sema at all (amended 2026-12-13, editorial). The host implementation stays private to sema. Values cross the sema API as the interpreter's `Value` type, which sema re-exports, so callers name it without a dependency of their own.

### 2. Values

- **Milestone 2 values** (owner):

  ```rust
  pub enum Value {
      I32(i32),
      Function(FuncId),
  }
  ```

  - `Value::I32` is the value of an `I32` constant and of every `I32` place.
  - `Value::Function(f)` is the value of the constant `Constant::Function(f)` of type `Type::Function(f)`; it carries no data beyond the ID, like the BIR type.
  - A value is `Copy`.
  - The conversion between `Value` and `backseat_ir::Constant` is total in both directions; sema uses it to emit results as constants (§5).
- **Growth path** (fixed here, implemented when needed):
  - **Memory:** places that need an address (projections into aggregates, borrows, heap allocations) live in a **virtual memory**: a table of allocations, each a byte buffer laid out by the configured target (`backseat_base::Target`: size, alignment, endianness). The host's layout and endianness are never used ([architecture §4](../architecture/architecture.md#4-compile-time-interpreter)).
  - **Pointers and references** become a value of the form (allocation ID, offset), never a host pointer. Dereferencing checks bounds and liveness and reports a violation as an evaluation error.
  - **Compile-time-only values** such as types, reflection handles and token sequences become further variants that refer to host-owned objects by ID. Whether a value may be transferred to runtime remains a language rule (decision 0009 §8).
  - A local whose address is never taken keeps holding a `Value` directly. The interpreter's frames don't change shape when memory arrives.
- *Milestone 3a:* [decision 0013](0013-compile-time-blocks.md) §4 leaves the representation of the unit type to [#207](https://github.com/mgerhold/backseat/issues/207), where the owner chose `Value::Unit`, the value of the BIR constant `Constant::Unit` of type `Type::Unit`; the conversion stays total.
- *Milestone 3a:* [decision 0016](0016-token-sequences-and-inject.md) §2 adds `Value::TokenSequence(TokenSequenceHandle)` and `Constant::TokenSequence(TokenSequenceHandle)`: an opaque handle per token-sequence literal that sema resolves; the conversion stays total.

### 3. Execution state and steps

- **No Rust recursion per Backseat call.** The evaluator runs one loop over an explicit stack of frames. A Backseat call pushes a frame, and a `return` pops one. The depth of Backseat recursion therefore costs heap, not Rust stack, and is limited by the call-depth limit of #129.
- **A frame** holds:
  - `function: Rc<backseat_ir::Function>`: the function being executed (§4).
  - `locals: Vec<Option<Value>>`: one slot per local, indexed by `LocalId`, `None` until assigned. Milestone 2 functions have no parameters; parameters will be the slots `%1`–`%n`, filled by the caller when the frame is pushed.
  - `block: BlockId` and `statement: usize`: the position of the next instruction.
  - `call_span: Option<Span>`: the span of the call terminator in the caller that created the frame (none for the entry frame), for error stacks (§8).
- **Return destination:** a frame doesn't store one. A caller is suspended at its call terminator, which names the destination place and the target block. When the callee returns, the evaluator reads the callee's return place `%0`, pops the callee, stores the value in the caller's destination, and continues the caller at the start of the target block. Calls being terminators ([architecture §3.3](../architecture/architecture.md#milestone-1-bir-subset)) makes this the only suspension point.
- **Execution of instructions:**
  - **Assignment:** evaluates the operand (in Milestone 2 always a constant) and stores it in the place's slot.
  - **Call:** evaluates the callee operand to `Value::Function(f)`, obtains `f`'s body from the host (§4), and evaluates the arguments (none in Milestone 2). It then pushes a frame for `f` at `bb0`.
  - **Return:** reads `%0`. If the frame is the entry frame, `%0` is the result of the evaluation.
- **Steps** (owner): one step is **one executed BIR statement or one executed terminator**.
  - A call costs one step for the call terminator and one for the callee's `return`; the callee's own statements count as well.
  - The step count is checked before each step against the budget of #129. Exhausting it stops the evaluation with the stack of active frames (§8).
  - Steps don't depend on the host, the time or the order in which sema builds functions, so a budget gives the same result on every machine.
- **Entry point:**

  ```rust
  pub fn evaluate(
      host: &dyn Host,
      entry: &Function,
      policy: &ExecutionPolicy, // defined by decision 0011 (#129)
  ) -> Result<Value, EvaluationError>
  ```

  - `entry` is a zero-parameter function: the synthesized evaluation unit (§5) or, for differential execution, a declared function (§9). Its calls name `FuncId`s of the program, which the evaluator resolves through the host.
  - `&dyn Host` keeps one compiled evaluator regardless of the host type; the cost of the indirect call per Backseat call is irrelevant next to the host's work.
  - `evaluate` has no other inputs: no global state, no thread-local state, no host I/O.
  - *Milestone 3a:* [decision 0015](0015-capability-gate.md) §8 changes the signature to `evaluate(host: &dyn Host, entry: Rc<Function>, policy: &ExecutionPolicy) -> Result<Value, Stopped>`, where `Stopped` is `Failed(EvaluationError)`, `Canceled { stack }` or `Abandoned { stack }` ([#181](https://github.com/mgerhold/backseat/issues/181)); §2 adds an intrinsic terminator, which costs one step and calls the intrinsic's host method without pushing a frame.

- *Milestone 3a.1:* [decision 0017 §2](0017-first-output-slice.md#2-function-parameters): functions have parameters; the call terminator's arguments fill the slots `%1`–`%n` of the callee's frame.

### 4. Host interface

- **The trait** (owner: one method per operation, shared handle):

  ```rust
  pub trait Host {
      /// The checked BIR of `function`, for executing a call of it.
      fn function(&self, function: FuncId) -> Result<Rc<Function>, HostError>;
  }

  pub enum HostError {
      /// The function or a function it depends on has errors that are
      /// already reported; the evaluation stops without a further diagnostic.
      HasErrors,
      /// Obtaining the function requires the result of an evaluation that
      /// is still in progress (§7).
      Cycle { chain: Vec<FuncId> },
      /// A violated compiler invariant, described for the internal error.
      Internal(String),
      /// The analysis was canceled while the host served the request
      /// (decision 0011 §3; amended 2026-12-11, #159).
      Canceled,
      /// The host abandoned the evaluation for a reason of its own
      /// (amended 2026-12-11, #162).
      Abandoned,
  }
  ```

- **Canceled requests** (amended 2026-12-11, #159): the interpreter turns `HostError::Canceled` into `EvaluationErrorKind::Canceled`, not `Host(…)`. The failing call is the innermost entry of the stack, as for other refused requests, which is the same stack the cancellation flag gives when it is set during the request and checked before the callee's first step. Sema refuses a request with it when the build of the requested function is canceled.

- **Abandoned requests** (amended 2026-12-11, #162, owner preferences, third round): the interpreter turns `HostError::Abandoned` ("the host abandoned the evaluation") into `EvaluationErrorKind::Abandoned`, with the same stack convention as other refused requests. The host keeps its own record of why. Sema uses it to stop a run when a build it started defers an evaluation because the active stack is full, or when the requested function is too deep for the nesting limit (`E0044`, decision 0011 §1). It is not a cancellation.

- **Shared handle** (owner): sema memoizes each function's checked BIR behind an `Rc` and hands out clones. Frames hold their function independently of the database borrow, while nested evaluations keep adding entries to sema's memo tables. Building per-function BIR takes `&self`, and the memo tables must not keep a `RefCell` borrow across a host call. This makes `Database` `!Send`; if analysis becomes multithreaded, `Rc` becomes `Arc` (owner).
- **Lazy requests** (owner): the interpreter requests a callee's BIR when it executes the call, not up front. A function that is never called during an evaluation doesn't affect it. In Milestone 2 every call in a body is executed, because there are no branches.
- **Extension** (owner):
  - Each later operation becomes a method of its own, such as reflection queries, requests for semantic information, or AST edits within a transaction ([Milestone 3](../architecture/roadmap.md#5-milestone-3--metaprogramming-proof-of-concept)).
  - Sema is the only implementer, and the interpreter's tests use a small test host, so adding a method is a local change. A method that only some hosts support can get a default implementation that returns an "unsupported" error.
  - **The capability gate of [Milestone 3a](../architecture/roadmap.md#51-milestone-3a--injection-transactions-and-the-capability-gate)** is a check inside the host before it performs an external operation, plus a new error kind `HostError::Denied`. The interpreter itself never performs an external operation (#129 decides how this is guaranteed and tested).
  - *Milestone 3a:* [decision 0014](0014-transactions-and-compile-time-blocks.md) §8 adds `fn inject(&self, tokens: TokenSequenceHandle) -> Result<(), HostError>` and `HostError::Rejected` (the host rejected the request and reports why). The originating site is the compile-time block whose run the host serves; an edit from any other run, such as a memoized evaluation, is rejected.
  - *Milestone 3a:* [decision 0015](0015-capability-gate.md) §4 and §8 split `HostError` into `HostError { Refused(Refusal), Canceled, Abandoned }` and `Refusal { HasErrors, Cycle, Denied(Capability), Rejected, Internal }` (with `Rejected` of decision 0014), so the gate's error kind is `Refusal::Denied`; §2 adds the method `Host::read_env`, the first operation that reaches outside the compiler, which sema serves through an environment provider after the gate allowed the request.
  - *Amended 2026-12-27 (by [decision 0029 §8](0029-parameter-dependent-paths.md#8-bir-and-the-interpreter), #359, accepted 2026-12-27):* a method that looks up a static function on a type value, for the terminator `PathCall` of a dependent path call (`T::Make()` in a compile-time-only function). It serves the lookup rules of decision 0029 §6 and §7 and returns the callee's `FuncId`, or refuses with the diagnostic of `E0059` (carrying the class it looked in), a cycle across modules, a cancellation or an abandonment. The lookup costs one interpreter step and adds no nesting level.
- **The interpreter never sees sema types:** no `FunctionId`, no AST IDs, no diagnostics. `FuncId` and `fnN` are the same numbering ([§6](#6-checked-bir-per-function)), so sema translates between them by index. The query `Database::function_of(FuncId) -> Option<FunctionId>` exposes the translation, for example to name the functions of a frame stack (amended 2026-12-13, #177).

### 5. Evaluation unit and results

- **One synthesized function per evaluation** (owner, planning): the operand of a transfer or the initializer of a `comptime let` becomes the body of a zero-parameter BIR function. Its return type is the type of the expression, `I32` or `Type::Function(f)`.
  - **Construction:** the same BIR builder that builds runtime bodies lowers the expression into the return place. A call becomes a call terminator of a declared function. A name that denotes an earlier binding becomes the **constant of the binding's memoized value**, so bindings never exist as locals of a unit or of a runtime body. There is no AST rewrite and no new BIR instruction.
  - **Name** (owner): `comptime@L:C`, the one-based line and column of the site's start as diagnostics show them (`backseat_base::LineCol`). The site is the `comptime` keyword of a transfer, or the `comptime` of the statement for a binding. The name appears in internal errors, in test snapshots and in `backseat dump bir --comptime`.
- **Standalone** (owner): units are not part of the program table. They have no `FuncId`, are never lowered to LLVM, and `backseat dump bir` doesn't show them. `fnN` keeps meaning the `N`-th declared function.
  - Validation of a unit and of a function's BIR uses the signatures of the declared functions (callee return types and parameters) without needing their bodies. `backseat-ir` therefore gains validation of a single function against a signature table (#132). `Program::validate` stays as it is.
- **`backseat dump bir --comptime`** (owner) prints the runtime program as today, followed by an empty line, the heading comment `// compile-time evaluation units` and every unit of the file in source order, separated by empty lines.
  - A unit is printed in the function format of the BIR dump with its name in place of ID and name: `function comptime@6:12() ~> I32 {`.
  - Without the flag the output is unchanged. Implemented in [#142](https://github.com/mgerhold/backseat/issues/142).
  - Details (owner, #142): sema returns the units as built during analysis, in source order with their names (`Database::evaluation_units() -> Result<Vec<(String, Rc<Function>)>, Canceled>`; it runs the analysis, so it is cancelable like the queries of [decision 0011 §3](0011-execution-policy.md#3-cancellation), and a unit is memoized with its site's result, so an abandoned evaluation leaves none); the driver formats them with the BIR dump code and does not depend on `backseat-interpreter`. A file with errors behaves exactly as with `dump bir` (diagnostics only), a file without compile-time code ends with the heading, and `--comptime` with another stage is a usage error.
  - *Milestone 3a:* [decision 0015](0015-capability-gate.md) §8.3 changes the result to `Result<Vec<Rc<Function>>, Canceled>`; the driver takes each unit's name from `Function::name` ([#181](https://github.com/mgerhold/backseat/issues/181)).
- **Result query** (owner: public):

  ```rust
  pub enum EvaluationSite { Transfer(ExprId), Binding(StmtId) } // AST IDs of #126

  impl Database {
      pub fn comptime_value(&self, site: EvaluationSite)
          -> Option<Result<Value, EvaluationFailure>>;
  }

  pub enum EvaluationFailure {
      /// Not performed: the unit or a function it calls has errors that are
      /// already reported (including E0039 for a non-`I32` transfer).
      NotPerformed,
      /// Performed and failed; `Database::diagnostics` reports the failure
      /// (E0041, or a budget code of decision 0011).
      Failed,
      /// A violated compiler invariant (§8).
      Internal(EvaluationInternalError),
  }
  ```

  - `None` means the site is not an evaluation: a `comptime` expression inside a compile-time context, which decision 0009 §5 reports as nested, or an ID that isn't a `comptime` expression or statement.
  - **Memoization:** the result is memoized per site and revision, like the other derived results; a new input discards it ([architecture §6](../architecture/architecture.md#6-semantic-state-management)). A site is evaluated at most once per revision, whichever query asks first, which implements "exactly once per compilation" (decision 0009 §9).
  - Evaluating a site first evaluates the earlier sites of the same body (source order). Their values are inputs of the unit.
  - Milestone 2 evaluations have no effects, so memoizing them is correct. Effectful compile-time code ([Milestone 3a](../architecture/roadmap.md#51-milestone-3a--injection-transactions-and-the-capability-gate)) will be an action that is scheduled, not a memoized query ([architecture §6](../architecture/architecture.md#6-semantic-state-management)); this query then covers the effect-free subset only.
  - *Milestone 3a:* [decision 0014](0014-transactions-and-compile-time-blocks.md) §3 and §5: a compile-time block is run by the action "construct the program" and never memoized; its unit `comptime@L:C` is listed by `evaluation_units`. Results are memoized per *internal* revision, which every edit, commit and rollback of a transaction advances, so an effect-free evaluation may be computed again in a later transaction state; the reported result is that of the constructed program.
- **Results in the runtime program** (owner, planning): building a function's runtime BIR lowers a transfer as `place = const <value>` with the memoized value. A `comptime let` lowers to nothing. In the reference programs, `main` becomes `%0 = const 42: I32` and `return`, with no call of `answer`.

### 6. Checked BIR per function

- **New query** (owner): `Database::function_bir(FunctionId) -> CheckedFunctionBir`, memoized per revision. Its variants:
  - `Built(Rc<Function>)`: the function's checked BIR.
  - `HasErrors`: the function has an error. This covers its own syntax and semantic errors (a syntax diagnostic counts as the function's own if its primary label lies within the function's span, owner), a call of a function whose signature has an error (amended, see below) and a failed or skipped evaluation in its body.
    - **Span rule** (amended, owner): a diagnostic of severity error, syntax or semantic, is the function's own if the range of its primary label is contained in the function's span, both ends inclusive. A label without width at the end of the function, such as "expected `{`, found end of file", therefore belongs to it. Exception: the diagnostic for a missing `main` (`E0001`) never belongs to a function, even when its label at the end of the text coincides with the end of the last function.
  - `InternalError(BirBuildError)`.
- **What counts as the function's own errors:** errors in the bodies of the functions it calls are not its own. A call of a function with errors type-checks against that function's signature, and the interpreter discovers the error lazily through `HostError::HasErrors` when it executes the call (§4). A broken, unrelated function elsewhere in the file doesn't prevent an evaluation. A syntax error outside every function (a stray top-level token) belongs to no function: it makes the file erroneous, but it doesn't block evaluation.
  - **Signatures** (amended, owner): a function whose signature has an error, such as an unknown return type, stays in the scope with the error type, and a call of it causes no further diagnostic. Such a call makes the caller's BIR `HasErrors` without a new diagnostic: the call can't be checked against the signature, whose error is already reported. Errors in the callee's body still don't count.
- *Milestone 3a:* [decision 0014](0014-transactions-and-compile-time-blocks.md) §5 and §7: while the program is constructed, `fnN` is the function with arena index `N`, so that an injection doesn't renumber the functions of a running frame; the constructed program numbers them in declaration order as above. Injected nodes have spans inside other declarations, so a semantic diagnostic is a function's own error if the function's check produced it; the span rule stays for syntax diagnostics.
- *Milestone 3a:* [decision 0016](0016-token-sequences-and-inject.md) §5: the diagnostics of a rejected injection (syntax errors in the injected tokens, duplicates) belong to the block's outcome. The span rule applies only to the diagnostics of the file's parse, so they are not errors of the function that contains the literal.
- **Building a function's BIR evaluates all sites in its body** in source order (§5), including unused bindings (decision 0009 §9). Its BIR exists only if all of them succeeded.
- **Error predicate:** the per-function predicate doesn't use the whole-file diagnostics, because those include evaluation diagnostics and computing them would require the BIR being built. Sema computes the function's own non-evaluation errors per function (#132).
- **`Database::bir` keeps its contract** for code generation: `HasErrors` if the file has any error, including evaluation diagnostics. Otherwise it assembles the program from `function_bir` of every function in declaration order and validates it. There is one construction path; the whole-file query adds nothing but assembly and validation.
- **`Database::diagnostics`** includes the evaluation diagnostics. To produce them, it requests `function_bir` of every function in declaration order, so `check`, `build` and `dump` all evaluate every site, and the order across functions is deterministic (decision 0009 §9).

### 7. Reentrancy and cycles

- **Reentrancy** (owner, planning): a function called at compile time may contain its own `comptime` expressions. When the interpreter requests its BIR, `function_bir` builds it on demand, which evaluates its sites, which may request further functions. Each such nesting runs a new `evaluate` (§3) inside the host call.
  - This is Rust recursion per *nested evaluation*, not per Backseat call. Its depth is bounded by the number of functions in the file, because a function can't be under construction twice (cycle detection below).
  - *Amended 2026-12-11 by [decision 0011 §1](0011-execution-policy.md#1-budgets) (#162):* that bound is not enough: about 300 chained functions overflowed a 2 MiB thread in a debug build. The execution policy's `max_evaluation_nesting` (default 64) caps the nesting, and an evaluation nested more deeply fails with `E0044`. A cycle with more evaluations than the limit is reported as `E0044` instead of `E0041`.
  - *Milestone 3a:* [decision 0014](0014-transactions-and-compile-time-blocks.md) §3: the run of a compile-time block is a root of the active stack and counts as one level of nesting; an evaluation that would start on a full stack inside it fails with `E0044` instead of being deferred, and the block is never abandoned for the nesting limit.
- **Active stack** (owner: sema detects): the database keeps a stack of the operations in progress: *building the BIR of function f* and *evaluating site s*.
  - **When a request closes a cycle:**
    - A request of `function_bir(f)` while building `f` is already on the stack closes a cycle; `function` then returns `HostError::Cycle` with the chain of functions from that entry to the top.
    - An evaluation of a site that is already on the stack also closes a cycle. This happens when `comptime_value` is called directly and the unit leads back to the function that contains the site.
  - The interpreter only propagates the error (§8).
  - Sema pushes and pops entries around each operation and keeps no `RefCell` borrow across it, so every exit path pops.
- **Ordinary recursion** at compile time is not a cycle. In `comptime fact()` where `fact` calls itself at runtime, `fact`'s BIR is complete before it runs; its recursion is frames in one evaluation, bounded only by the step budget and the call-depth limit of #129.
- **Example of a self-cycle:** `function f() ~> I32 { comptime f() }`.
  - `diagnostics` requests `function_bir(f)` and pushes *build f*. That evaluates the site `comptime f()` and pushes *evaluate s*.
  - The unit calls `f`, so the interpreter requests `f`, and *build f* is on the stack: a cycle `f → f`.
- **Example of a two-function cycle:** `f` contains `comptime g()` and `g` contains `comptime f()`.
  - Building `f` evaluates `comptime g()`, which requests `g`. Building `g` evaluates `comptime f()`, which requests `f`: a cycle `f → g → f`.
  - The chain follows the calls executed at compile time, including runtime calls in a body the interpreter executes. If `g` calls `h` and `h` contains `comptime f()`, the chain is `f → g → h → f`.
- **Diagnostic `E0041`** (owner: presentation and texts):
  - The message is "compile-time evaluation depends on its own result".
  - The cycle is **reported once**, normalized so that it starts at the evaluation of the cycle that is first in source order, whichever function sema happened to build first (owner). The **primary label** is on that evaluation (the whole `comptime` expression or the `comptime let` statement).
  - **Step labels:** one secondary label per step of the chain, in order, on the call that requested the body: "needs the checked body of `g`". The step that closes the cycle reads "needs the checked body of `f`, which is still being checked".
  - A note names the chain: "cycle: f → g → f".
  - Every evaluation on the cycle fails (`EvaluationFailure::Failed`; the one diagnostic is in `Database::diagnostics`). Evaluations that merely call into a function on the cycle are not performed (`NotPerformed`, no cascade).

### 8. Errors

- **Structured error of the interpreter:**

  ```rust
  pub struct EvaluationError {
      pub kind: EvaluationErrorKind,
      /// The active frames, innermost first: the function and the span of
      /// the call that created the frame.
      pub stack: Vec<FrameInfo>,
  }

  pub enum EvaluationErrorKind {
      /// The host refused a request (§4).
      Host(HostError),
      /// The BIR cannot be executed: a compiler bug (see below).
      Internal(InternalError),
      // Budget, call depth and cancellation: added by decision 0011 (#129).
      /// The host abandoned the evaluation with `HostError::Abandoned` (§4;
      /// amended 2026-12-11, #162).
      Abandoned,
  }

  pub struct FrameInfo {
      /// `None` for the entry frame (the evaluation unit).
      pub function: Option<FuncId>,
      pub call_span: Option<Span>,
  }
  ```

- *Milestone 3a:* [decision 0015](0015-capability-gate.md) §8.1 removes `Canceled` and `Abandoned` from `EvaluationErrorKind` (they become variants of `Stopped`, §3) and changes `Host(HostError)` to `Host(Refusal)`; §4 puts the intrinsic call first in the stack of a refused intrinsic request, as `FrameInfo { function: None, call_span: Some(…) }`.
- **Program errors:**
  - A cycle (§7).
  - The budget and depth errors of #129, with the codes of decision 0011 after `E0041`.
  - `HostError::HasErrors` ends the evaluation without a diagnostic.
  - *Milestone 3a:* a denied capability, an unset or non-`I32` environment variable and an intrinsic argument of the wrong form ([decision 0015](0015-capability-gate.md) §10, `E0045`–`E0047`).
  - *Milestone 3a:* [decision 0016](0016-token-sequences-and-inject.md) §5 and §6: a rejected injection (syntax errors in the injected tokens, an injected compile-time block, an empty sequence, a duplicate), and `inject` executed outside a compile-time block's run (`E0049`, §3).
  - *Milestone 3a.1:* [decision 0017 §7](0017-first-output-slice.md#7-extern-calls-at-compile-time): a call of an extern C function, which the host refuses with `Refusal::Extern(FuncId)` (`E0050`).
- **Program error diagnostics** have the primary label on the evaluation's site, followed by **one secondary label per frame's call site, innermost first**, reading "in `g`, called here" (owner). At most **8** frames are shown, followed by the note "… and N more compile-time frames". Consecutive entries with the same function and call site collapse into one label, "in `f`, called here (1023 times)", and the cap counts labels after collapsing (amended by decision 0011 §6). The cycle diagnostic uses its step labels instead (§7).
- **Internal errors** (owner): the interpreter doesn't re-validate BIR, but it checks every assumption it relies on and returns `InternalError` instead of panicking. The assumptions are:
  - A local is assigned before it is read.
  - A stored value has the place's type.
  - The callee operand is a function value.
  - Blocks and locals exist.
  - The argument count matches.

  Sema passes it on like `BirBuildError`: `BirBuildError` gains the variant `Evaluation { site, error }`, which reaches callers as `CheckedBir::InternalError`, `CheckedFunctionBir::InternalError` or `EvaluationFailure::Internal`. The driver reports it as an internal compiler error. It never becomes a program diagnostic with a code.
  - `HostError::Internal` is converted the same way.
- *Amended 2026-12-27 (by [decision 0029 §8](0029-parameter-dependent-paths.md#8-bir-and-the-interpreter), #359, accepted 2026-12-27):* two exceptions to the internal errors above. At the terminator `PathCall`, the interpreter checks the argument count and the argument types against the looked-up callee's parameters, and a mismatch is a program error (`E0010`, `E0012`). At the instruction `Check`, a value known per call that does not have the expected type is a program error with the code of its check point (`E0007`, `E0012`, `E0057`). Both get the program-error labels of this section, plus a label naming what was found (decision 0029 §9). Every other violated assumption, also a wrong argument count or type at `Call`, stays an internal error.

### 9. Differential execution

- **API** (owner): `Database::interpret(FunctionId) -> Result<Value, InterpretError>` runs `evaluate` with the function's checked BIR as the entry and the database's execution policy (#129). It is built on the same machinery as `comptime`, including the host and cycle detection.
- **Its own error type** (owner): the run is not part of the program's analysis, so `interpret` adds nothing to `Database::diagnostics` and returns the failure itself:

  ```rust
  pub enum InterpretError {
      /// The function or a function it calls has errors; they are
      /// reported by `Database::diagnostics`.
      NotPerformed,
      /// The run failed with a program error (e.g. an exhausted budget),
      /// with the interpreter's structured error and its frame stack.
      Failed(EvaluationError),
      /// A violated compiler invariant (§8).
      Internal(EvaluationInternalError),
  }
  ```

  The caller (the differential test of #135) formats a `Failed` error itself; it is not converted into a diagnostic. Sema re-exports `EvaluationError` like `Value`.
- **Comparison** (for [#135](https://github.com/mgerhold/backseat/issues/135)): for every fixture with a `[run]` table, the test interprets `main` and compares `result & 0xFF` (two's complement, the low 8 bits of the `I32` result) with the expected exit status, the same value the native executable produces ([decision 0006 §1](0006-entry-point-and-linking.md#1-entry-point-and-exit-status)). A non-`I32` result or a failure fails the test. The fixtures use `Database::interpret` through `Compilation::interpret_main` of the driver, which the driver's `fixtures` test target calls (amended 2026-12-13, editorial); neither the driver nor `backseat-fixtures` depends on `backseat-interpreter`.
- *Milestone 3a.1:* [decision 0017 §8](0017-first-output-slice.md#8-testing-and-differential-execution): a run that stops at a call of an extern function is reported by `interpret_main` as `InterpretOutcome::ExternCall`; the comparison is then not applicable, and only the native result is checked.

### Examples

**First reference program** (`main` contains `comptime answer()`):

1. `diagnostics` requests `function_bir(answer)` (`fn0`): it has no sites, so its BIR is built and `Built`.
2. `diagnostics` requests `function_bir(main)` (`fn1`): it pushes *build main* and evaluates site `comptime@6:5` (pushing *evaluate s*).
3. Sema builds the unit `comptime@6:5() ~> I32`: `bb0: %0 = call const fn0() on_return bb1`, `bb1: return`. It then calls `evaluate`.
4. The evaluator executes the call terminator (step 1) and requests `fn0` from the host, which returns the memoized `Rc`. It pushes a frame (call span `answer()`), executes `%0 = const 42` (step 2) and `return` (step 3), and stores 42 in the unit's `%0`.
5. It continues at `bb1`, executes `return` (step 4), and returns `Value::I32(42)`.
6. Sema memoizes `Ok(I32(42))` for the site and pops *evaluate s*. `main`'s BIR is `%0 = const 42: I32`, `return`. It pops *build main*.
7. `Database::bir` assembles `fn0` and `fn1` and validates them; the native program exits with 42. `Database::interpret(main)` returns `I32(42)`, and `42 & 0xFF = 42` matches.

**Second reference program** (`comptime let value = answer(); comptime value`):
- Building `main` evaluates the binding's unit (`%0 = call const fn0()`, the same as above) to 42.
- It then evaluates the transfer's unit, whose operand `value` is lowered to `%0 = const 42: I32` (one statement and one `return`: two steps), which yields 42.
- `main`'s runtime BIR is the same as in the first program.

**Cycle** `function f() ~> I32 { comptime f() }`: see §7. The diagnostic:

```text
error[E0041]: compile-time evaluation depends on its own result
  ╭─[ cycle.bs:2:5 ]
2 │     comptime f()
  │     ──────┬─────
  │           ╰── needs the checked body of `f`, which is still being checked
  │ note: cycle: f → f
```

Here the evaluation and the closing step have the same site; the primary label carries the step text.

## Alternatives

- **Values as byte-level virtual memory from the start.** Every local would live in target-layout bytes, even an `I32`. This is more uniform once memory exists, but it is more code than Milestone 2 needs and speculative ([roadmap §1](../architecture/roadmap.md#1-strategy)). The chosen growth path keeps frames unchanged when memory arrives.
- **Evaluation units in the program table.** One kind of function, but lowering and `dump bir` would have to skip them, and function IDs would depend on how many evaluations a file has.
- **A borrowed `&Function` from the host.** No reference counting, but the memo tables would need stable addresses while they grow: an append-only arena crate or `unsafe`.
- **An owned copy per call.** The body would be copied on every compile-time call.
- **A single request/response enum instead of trait methods.** One entry point that is easy to log or gate, but every caller matches on the response, and the types lose precision.
- **Cycle detection in the interpreter.** The interpreter can't see BIR builds that sema starts on its own, so sema would need a check anyway.
- **Checking the transitive closure of callees up front.** Identical in Milestone 2, but stricter later: it blocks calls that would never run.
- **Blocking every evaluation on any syntax error in the file.** Simpler, but it hides compile-time errors while a file is being edited.
- **Two BIR construction paths** (whole file for codegen, per function for the interpreter). No change to existing code, but two lowerings of the same AST can drift apart.
- **`EvaluationFailure::Failed` carrying its diagnostic,** also for `interpret`, with the primary label on the entry function's name. One error type for both queries, but it duplicates the diagnostic that `diagnostics` already reports and turns a test-only failure into a diagnostic.
- **The primary label of `E0041` where the cycle was detected.** Simpler, but the site would depend on the order in which sema builds functions.
- **Running `main` through the interpreter crate directly** (sema exports its host). More flexible, but a wider public surface, and fixtures would depend on interpreter internals.
- **A step per call or per block.** Cheaper to count, but loops without calls (later) or long blocks would not consume budget proportionally.
- **Rust recursion per Backseat call.** Simpler code, but the depth of Backseat recursion would be bounded by the Rust stack instead of a deterministic limit, and an overflow aborts the process.

## Consequences

- **[#130](https://github.com/mgerhold/backseat/issues/130)** creates `backseat-interpreter` with `Value`, frames, `evaluate`, `Host`, `HostError` and `EvaluationError`, tested with a test host over hand-built BIR. [#131](https://github.com/mgerhold/backseat/issues/131) adds budgets and cancellation per decision 0011, counting steps as defined in §3.
- **[#132](https://github.com/mgerhold/backseat/issues/132)** adds `Database::function_bir` with `Rc` storage, the per-function error predicate and single-function validation in `backseat-ir`. It reimplements `Database::bir` as assembly.
- **[#134](https://github.com/mgerhold/backseat/issues/134)** implements the host, units, `comptime_value`, constant emission, the active stack, `E0041`, the call-stack labels and `Database::interpret`. [#142](https://github.com/mgerhold/backseat/issues/142) adds `dump bir --comptime`, and [#135](https://github.com/mgerhold/backseat/issues/135) uses `interpret` for differential execution.
  - Split (owner decision, 2026-12-05, #134 "Owner preferences"): `Database::interpret` moves to [#160](https://github.com/mgerhold/backseat/issues/160).
- **Input for [#129](https://github.com/mgerhold/backseat/issues/129):**
  - A nested evaluation (§7) runs while an outer evaluation is suspended in a host call.
  - Its memoized result must not depend on which evaluation triggered it, so decision 0011 has to say how budgets apply to nested evaluations.
  - `ExecutionPolicy` is the parameter of `evaluate` that 0011 defines.
- `Database` becomes `!Send` through `Rc`. Nothing moves it across threads today.
- The architecture document records the settled parts in §4, §4.1, §6 and §14, and the development guide records the dependency boundary (§2.2) and `E0041` (§6.1).
