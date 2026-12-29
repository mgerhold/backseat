# 0015 — Capability gate in the compiler host interface in Milestone 3a

## Status

*Accepted* (approved by the project owner, 2026-12-15, [#201](https://github.com/mgerhold/backseat/issues/201)). The project owner gave preferences before drafting ([#201](https://github.com/mgerhold/backseat/issues/201), comment "Owner preferences", 2026-12-14), some of them while planning Milestone 3a ([#189](https://github.com/mgerhold/backseat/issues/189), 2026-12-14). The column "Source" in the overview records where each answer came from; rules marked "proposed" were proposed by this record and accepted with it.

This record amends [decision 0010](0010-interpreter-and-host-interface.md) (execution state §3, host interface §4, evaluation units §5, errors §8) and [decision 0011](0011-execution-policy.md) (configuration §2, structural guarantee §4, determinism §5, roadmap §7), and settles the three review items of [#181](https://github.com/mgerhold/backseat/issues/181) as amendments of decision 0010.

**Numbering:** this record assumes that the parallel records of Milestone 3a take the numbers before it: [decision 0013](0013-compile-time-blocks.md) ([#198](https://github.com/mgerhold/backseat/issues/198), compile-time blocks and the unit type) and 0014 ([#200](https://github.com/mgerhold/backseat/issues/200), transactions and effectful blocks, PR [#223](https://github.com/mgerhold/backseat/pull/223)), both accepted by the project owner on 2026-12-15. Neither reserves a diagnostic code, so the codes of [§10](#10-diagnostics) start at `E0045`. They assume that the record of [#199](https://github.com/mgerhold/backseat/issues/199), not yet written, reserves none either; if it reserves codes first, this record's codes move behind them.

**Relation to decision 0014:** this record builds on its `HostError::Rejected` (a failed intrinsic, reported from the host's record), its `TokenSequenceHandle`, its internal revisions and its rule that a canceled block runs again. Since both records are accepted, `Rejected` becomes a variant of `Refusal` (§8.1).

Amended 2026-12-15 (by [decision 0016](0016-token-sequences-and-inject.md), [#199](https://github.com/mgerhold/backseat/issues/199), approved by the project owner 2026-12-15): the placeholders are spelled: `⟨Tokens⟩` is the type `TokenSequence` and `⟨tokens⟩ PORT ⟨/tokens⟩` is the literal `` `{ PORT }` ``; trivia is defined, a wrong argument type of an intrinsic is `E0012`, and `inject` is `Intrinsic::Inject` ([§2](#2-reading-an-environment-variable)); `E0048` also covers calls of functions whose signature involves `TokenSequence` and token-sequence literals, and code generation traps in every function whose BIR involves `TokenSequence` ([§5](#5-intrinsics-and-criterion-11)); `E0049` follows the codes of [§10](#10-diagnostics). The other rules of this record stay valid.

Amended 2026-12-27 (by [decision 0026](0026-initialization-hooks-and-edit-ownership.md), [#377](https://github.com/mgerhold/backseat/issues/377), *accepted* 2026-12-27): a capability intrinsic in an initialization is `E0045` statically, also when the policy grants the capability, with the note ``initializations are granted nothing`` and no help ([§10](#10-diagnostics); [decision 0026 §2](0026-initialization-hooks-and-edit-ownership.md#2-what-an-initialization-contains)). The other rules of this record stay valid.

Amended 2026-12-27 (by [decision 0028](0028-ide-semantic-services.md), [#395](https://github.com/mgerhold/backseat/issues/395), *accepted* 2026-12-27): the language server depends on sema through `backseat-ide`, so the statement of [§9](#9-driver-api) "the language server does not depend on sema" is superseded; the server still grants nothing: its policy has an empty grant set and its database sema's empty environment, so a compile-time `read_env` is `E0045` even when the variable is set in the server's process environment. In the language server, the note of `E0045` ([§10](#10-diagnostics)) is "the language server grants no capabilities", without a help; the CLI's note and help are unchanged ([decision 0028 §7](0028-ide-semantic-services.md#7-the-execution-policy-of-the-server), [§13](0028-ide-semantic-services.md#13-the-dependency-boundary)).

Rules marked **provisional** apply to Milestone 3a only; the general capability API and effect taxonomy remain open ([language design record §25.2](../language/language-design-decisions.md#252-syntax-or-library-api-details-that-can-be-refined-during-development)).

Amended 2026-12-29 (by [decision 0031](0031-milestone-4-plan.md), [#475](https://github.com/mgerhold/backseat/issues/475), *accepted* 2026-12-29): the arithmetic intrinsics of Milestone 4 are not compile-time-only: the interpreter and native code both implement them, so `E0048` (a compile-time-only operation reachable at runtime) does not apply to them and code generation lowers them to code, not to a trap ([§5](#5-intrinsics-and-criterion-11); [decision 0031 §12](0031-milestone-4-plan.md#12-the-example-convenience)). The other rules of this record stay valid.

Amended 2026-12-29 (by [decision 0033](0033-core-library-and-prelude.md), [#478](https://github.com/mgerhold/backseat/issues/478), *accepted* 2026-12-29): the intrinsics are declared in `core` with compiler-recognized intrinsic attributes (`[[intrinsic::read_env]] export function read_env(name: TokenSequence) ~> I32;`) and reach modules through the prelude instead of the built-in scope; compile-time-only is a property of each intrinsic, and the four arithmetic intrinsics are not; only `main` and the functions it reaches at runtime are lowered, so a function that is not reachable at runtime is no longer lowered with a trapping body ([§5](#5-intrinsics-and-criterion-11); [decision 0033 §3](0033-core-library-and-prelude.md#3-intrinsic-declarations), [decision 0033 §5](0033-core-library-and-prelude.md#5-the-arithmetic-intrinsics), [decision 0033 §14](0033-core-library-and-prelude.md#14-runtime-reachable-lowering)).

## Context

[Milestone 3a](../architecture/roadmap.md#51-milestone-3a--injection-transactions-and-the-capability-gate) has the deliverable "a capability gate in the compiler host interface: granted and denied capabilities, with diagnostics" and the acceptance criterion 11: "Unsupported compiler intrinsics or external capabilities are rejected rather than accessing host resources implicitly; a test shows that the interpreter has no path to host resources other than through the host interface."

Already decided:
- **Decision 0010 §4:** the capability gate is a check inside the host before it performs an external operation, plus a new error kind `HostError::Denied`. The interpreter itself never performs an external operation. Each later host operation is a trait method of its own.
- **Decision 0011 §4 and §7:** the proof of this structural guarantee (for example a scan of the interpreter's sources for `std::fs`, `std::net`, `std::process`, `std::env` and `std::time`) and the rejection of requested capabilities moved to Milestone 3, now 3a ([decision 0012](0012-milestone-3-slices.md)).
- **Decision 0011 §2:** the `ExecutionPolicy` is an input of the semantic database, set through the driver API (`Compilation::set_execution_policy`), with no CLI flag. `ExecutionPolicy` lives in `backseat-interpreter` and is re-exported by sema and the driver.
- **Dependency boundaries** ([development §2.2](../architecture/development.md#22-dependency-boundaries), decision 0010 §1): `backseat-interpreter` depends only on `backseat-ir`, `backseat-base` and `thiserror`, and only `backseat-sema` depends on it.
- **Language:** compile-time code may interact with the environment only when explicitly authorized, and permissions are restricted by default ([language design record §14](../language/language-design-decisions.md#14-compile-time-execution-and-runtime-boundary)); `inject(...)` is a compile-time-only intrinsic that can only be called within compile-time execution (§15); external side effects are not rolled back by an AST transaction (§15). The capability API, the effect taxonomy and permission profiles are open (§25.2).
- **Architecture §12** (proposed policy details): IDE analysis must not grant arbitrary access to the machine, and unavailable-capability diagnostics come with the interpreter.

Milestone 3a has no string type, no parameters of declared functions and no variables. A token sequence ([#199](https://github.com/mgerhold/backseat/issues/199)) is the only value that can carry a name.

[#181](https://github.com/mgerhold/backseat/issues/181) tracks three details of the Milestone 2 code that decision 0010 binds: unreachable `Canceled`/`Abandoned` match arms in sema and the driver, a deep clone of the entry function in `evaluate`, and a redundant name in the result of `Database::evaluation_units`. The owner decided on 2026-12-14 to settle them in this record; [#212](https://github.com/mgerhold/backseat/issues/212) implements them.

**Out of scope:** a general effect taxonomy and permission profiles, runtime I/O ([#110](https://github.com/mgerhold/backseat/issues/110), [#93](https://github.com/mgerhold/backseat/issues/93)), CLI flags, the token-sequence value and its delimiter ([#199](https://github.com/mgerhold/backseat/issues/199)), the transaction of a compile-time block and its rollback ([#200](https://github.com/mgerhold/backseat/issues/200)), and the implementation. Examples write a token sequence with the placeholder `⟨tokens⟩ … ⟨/tokens⟩` of #199, and its type as `⟨Tokens⟩`.

## Decision

### Overview

| # | Question | Rule | Source |
| --- | --- | --- | --- |
| 1 | Capabilities | `Capability::ReadEnv(String)`, one capability per environment variable; the grant set `capabilities: BTreeSet<Capability>` is a field of `ExecutionPolicy` in `backseat-interpreter`, empty by default, re-exported by sema and the driver | owner (before drafting), proposed (`BTreeSet`, field name) |
| 2 | Reading a variable | the compile-time-only intrinsic `read_env(⟨Tokens⟩) ~> I32`; the token sequence holds one identifier, the name; the value is parsed as a decimal `I32`; a new host method `Host::read_env`; a new BIR terminator for intrinsic calls | owner (intrinsic, token argument, `I32`), proposed (host method, BIR form, number format) |
| 3 | Provider | the trait `Environment` in `backseat-sema`; `Database` starts with an empty environment; the driver installs `ProcessEnvironment`; tests pass a fixed map; `Database::set_environment` and `Compilation::set_environment` start a new revision; the interpreter cannot name the provider | owner (provider, process environment by default, fixed map in tests, new revision), proposed (types and methods) |
| 4 | Check and failure | the host checks the argument, then the gate, then reads; `Refusal::Denied(Capability)`; a denied request fails the evaluation or the block, and a block rolls back its transaction | owner (before drafting), proposed (order of checks) |
| 5 | Intrinsics | a fixed set of built-in names in the built-in scope; an unknown name is `E0005`; an intrinsic used as a value is `E0008`; a call of a compile-time-only intrinsic reachable at runtime from `main` is a new diagnostic, statically | owner (fixed set, unresolved name, new diagnostic), proposed (reachability, `E0008`, lowering) |
| 6 | Recording reads | the first granted read of a name in a revision is recorded in a read log; later reads of the name in the revision use the record; the log is never rolled back; a new revision discards it | owner (once per run, new revision), proposed (log, not rolled back) |
| 7 | No other path | an integration test scans the sources of `backseat-interpreter` and of every crate linked into it for `std::fs`, `std::net`, `std::process`, `std::env` and `std::time`; an allowlist of the linked packages; `clippy.toml` and decision 0003 unchanged | owner (scan, no `clippy.toml` change), proposed (scan design, allowlist, further patterns) |
| 8 | #181 | (1) `HostError` is split into `HostError` and `Refusal`, and `evaluate` returns `Canceled` and `Abandoned` apart from `EvaluationError`; (2) `evaluate` takes `Rc<Function>`; (3) `evaluation_units` returns `Vec<Rc<Function>>` | owner (before drafting), proposed (spellings) |
| 9 | Driver API | grants through `Compilation::set_execution_policy` only; no new driver method for grants; no CLI flag; the CLI grants nothing | owner (before drafting) |
| 10 | Diagnostics | `E0045` (denied), `E0046` (variable unset or not an `I32`), `E0047` (argument of an intrinsic of the wrong form), `E0048` (compile-time-only intrinsic called at runtime); a new message of `E0008` | owner (new diagnostics), proposed (codes, texts) |
| 11 | Amendments | decision 0010 §3, §4, §5, §8; decision 0011 §2, §4, §5, §7; architecture §4.1 and §12 | owner (sections of #201), proposed (0011 §5) |

### 1. Capabilities and the grant set

- **Granularity** (owner): one capability per environment variable. Granting `PORT` grants nothing else.
- **Types** (owner: in the policy; proposed: spellings), in `backseat-interpreter` next to `ExecutionPolicy` (`policy.rs`):

  ```rust
  /// An external operation that compile-time code may be granted.
  #[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
  pub enum Capability {
      /// Reading the environment variable with this name (provisional).
      ReadEnv(String),
  }

  pub struct ExecutionPolicy {
      pub max_steps: u64,
      pub max_call_depth: u32,
      pub max_evaluation_nesting: u32,
      pub cancellation: CancellationFlag,
      /// The capabilities granted to compile-time code; empty by default.
      pub capabilities: BTreeSet<Capability>,
  }
  ```

  - `ExecutionPolicy::default()` has an empty set: **nothing is granted by default** (owner).
  - A `BTreeSet` (proposed) gives a deterministic order for `Debug` output and tests; a set rather than a list makes a repeated grant harmless.
  - The name is a `String`: any string can be granted, and a grant whose name is not a Backseat identifier never matches a request, because a request names an identifier (§2). A newtype for the name adds nothing while `ReadEnv` is the only capability.
- **Why in the interpreter crate** (owner): the policy is already there and is the parameter of `evaluate`; only `backseat-sema` depends on the interpreter, so the types reach the driver through sema's re-exports. `backseat-sema` re-exports `Capability` with `ExecutionPolicy`, and `backseat-driver` re-exports it from sema (decision 0011 §2, amended), so the driver's callers name it without a dependency on the interpreter or sema.
- **The interpreter ignores the grant set,** as it ignores `max_evaluation_nesting`. The set is data: holding it gives the interpreter no access to anything. The host (sema) checks it (§4).
- `Capability` has one variant in Milestone 3a. A later capability is a new variant, decided with the effect taxonomy (language design record §25.2).

### 2. Reading an environment variable

- **The intrinsic** (owner; spelling provisional): `read_env`, a built-in, compile-time-only intrinsic with the signature

  ```text
  read_env(name: ⟨Tokens⟩) ~> I32
  ```

  where `⟨Tokens⟩` is the token-sequence type of [#199](https://github.com/mgerhold/backseat/issues/199). The argument holds **one identifier**, the name of the variable (owner): `read_env(⟨tokens⟩ PORT ⟨/tokens⟩)`. A token sequence is used because Milestone 3a has no string type, and it needs no new value type of this record.
- **Argument form** (proposed): the sequence must consist of exactly one identifier token, ignoring trivia as #199 defines it. A keyword, a literal, an empty sequence or more than one token fails the evaluation with `E0047` (§10). The check is made when the host serves the request (§4), because a token sequence is a value that a function may return; a static check of literal arguments adds nothing in Milestone 3a.
- *Milestone 3a:* [decision 0016](0016-token-sequences-and-inject.md) §1–§3: `⟨Tokens⟩` is the type `TokenSequence`; the argument is written `` read_env(`{ PORT }`) ``; trivia are the whitespace and comment tokens of the sequence; a wrong argument type is `E0012`; `inject` is `Intrinsic::Inject` and uses the same terminator.
- **Value** (owner: parsed as `I32`; proposed: format): the value must be valid Unicode and consist of an optional `-` followed by one or more ASCII decimal digits, within the range of `I32`, with no whitespace, sign `+`, underscores or prefixes. Otherwise, or if the variable is not set, the evaluation fails with `E0046` (owner). An empty value is not an `I32`. The rule is the Backseat spelling of an `I32` literal with an optional minus, minus the literal's digit separators, so that the same text means the same number in source and environment.
- **Call arity** is checked by the type checker like a call of a declared function (`E0010`). A **wrong argument type** (for example `read_env(42)`) is the same error as for the argument of `inject`, whose code is decided by [#199](https://github.com/mgerhold/backseat/issues/199) (no code exists for argument types yet, since declared functions have no parameters); if #199 assigns none, the implementing task assigns the next free code. (Decided in decision 0016: `E0012`.)
- **Host method** (proposed; decision 0010 §4: one method per operation). The interpreter crate's `Host` trait gains:

  ```rust
  pub trait Host {
      fn function(&self, function: FuncId) -> Result<Rc<Function>, HostError>;
      /// Serves the intrinsic `read_env`: the value of the environment
      /// variable named by the token sequence `name`.
      fn read_env(&self, name: TokenSequenceHandle) -> Result<i32, HostError>;
  }
  ```

  `TokenSequenceHandle` is the opaque handle of a host-owned token sequence that `Host::inject` of decision 0014 §8 takes; #199 decides its type and its `Value` variant (decision 0010 §2: compile-time-only values refer to host-owned objects by ID; decided in decision 0016). The interpreter passes the handle through without looking into it, so it never sees the name, the environment or the provider. The interpreter's test host implements the method with a fixed answer.
- **BIR** (proposed for `read_env`; #199 decides the BIR form of `inject`, and both intrinsics should use the same form, so `read_env` follows #199 if it decides differently; decided in decision 0016, which uses this form): a call of an intrinsic is a terminator of its own, not a `Call` with a function operand, because an intrinsic is not a function and has no `FuncId`:

  ```rust
  pub enum Intrinsic { ReadEnv } // backseat-ir; #199 adds `Inject`

  TerminatorKind::Intrinsic {
      intrinsic: Intrinsic,
      args: Vec<Operand>,
      destination: Place,
      target: BlockId,
  }
  ```

  The BIR dump shows it as `%2 = intrinsic read_env(%1) on_return bb1` (illustrative). Executing it costs **one step**, like a call terminator. It pushes no frame, so it does not count against the call depth. The interpreter evaluates the arguments, calls the host method of the intrinsic, and stores the returned value in `destination`. The validator checks the argument count and types against the intrinsic's signature, as for a call.
- **Who reads** (owner): the provider of §3, called by sema's host after the gate allowed the request (§4). Neither the interpreter nor sema reads the process environment.

### 3. The environment provider

- **Trait** (proposed spelling), in `backseat-sema`:

  ```rust
  /// The environment variables that compile-time code may read through
  /// granted capabilities.
  pub trait Environment {
      /// The value of the variable `name`, or `None` if it is not set.
      fn variable(&self, name: &str) -> Option<OsString>;
  }

  impl Environment for BTreeMap<String, String> { … } // a fixed map
  ```

  - The trait lives in sema, the only crate that calls it, and not in the interpreter: the interpreter can't even name the provider, so it can't become a path to host resources (§7). It is not part of `ExecutionPolicy` for the same reason ([Alternatives](#alternatives)).
  - `OsString` keeps a value that is not valid Unicode distinguishable from an unset variable; both are reported by `E0046` with different messages.
- **Sema's default** (proposed): `Database::new` starts with an **empty environment** (every variable unset). Sema never reads the process environment itself, so its tests are deterministic without setting anything.
- **Setting it** (owner: changing it starts a new revision; proposed: method): `Database::set_environment(&mut self, environment: Rc<dyn Environment>)` replaces the provider, increments the revision and discards all derived results, like `set_execution_policy` (decision 0011 §2). `Rc`, because the database is `!Send` already (decision 0010 §4).
- **The driver** (owner: process environment by default, tests pass a fixed map):
  - `backseat-driver` defines `ProcessEnvironment`, which implements `Environment` with `std::env::var_os`. The driver already reads the process environment on its caller's behalf (`LinkerDriver::from_environment`).
  - `Compilation::load` installs `ProcessEnvironment`. Since nothing is granted by default, a compilation reads no variable unless its caller grants one.
  - `Compilation::set_environment(&mut self, Rc<dyn Environment>)` forwards to `Database::set_environment` (proposed; see [§9](#9-driver-api)). Rust tests of the driver pass a `BTreeMap<String, String>`.
  - The driver re-exports `Environment` and `Capability` from sema.

### 4. The check, the error and the failure

- **Order in the host** (proposed): when the interpreter executes a call of `read_env`, sema's host
  1. resolves the token-sequence handle and checks that it holds one identifier; otherwise it records why and refuses with `Refusal::Rejected` (`E0047`);
  2. checks the gate: if `Capability::ReadEnv(name)` is not in the policy's `capabilities`, it refuses with `Refusal::Denied(Capability::ReadEnv(name))` (`E0045`) and **does not call the provider** (owner);
  3. takes the value from the read log of the revision, or calls the provider and records the result (§6);
  4. parses the value; for an unset variable or a value that is not an `I32`, it records which and refuses with `Refusal::Rejected` (`E0046`);
  5. returns the `i32`.

  The argument is checked before the gate, so that a malformed request reports its form, not a grant that can't exist.
- **Error types** (owner: `Denied` is added to the right type, §8):

  ```rust
  pub enum Refusal {
      HasErrors,
      Cycle { chain: Vec<FuncId> },
      /// The request needs a capability that the policy does not grant.
      Denied(Capability),
      /// The host rejected the request, for example a failed intrinsic;
      /// it recorded why and reports it (decision 0014 §8).
      Rejected,
      Internal(String),
  }
  ```

  The interpreter turns a refusal into `EvaluationErrorKind::Host(refusal)` (§8). `Denied` carries the capability (proposed), unlike `Rejected`, whose reasons are the host's: the capability is the interpreter's own type, and a caller that formats an `EvaluationError` without sema's record, such as the driver's message of a failed `Database::interpret` run, can name what was denied. Decision 0014 §8 assumed that `Denied` follows the pattern of `Rejected`; the host may record the denial as well.
- **Failed reads use `Rejected`** (proposed): an unset variable, a value that is not an `I32` and an argument of the wrong form are failed intrinsics in the sense of decision 0014 §8. The host records the reason (the variable's name and which failure) for the diagnostic, as it does for a failed `inject`. A separate error type in the interpreter for the reasons of one host method would duplicate that record.
- **Stack** (proposed, amends decision 0010 §8): for a refused intrinsic request, the innermost entry of the error's stack is the intrinsic call, `FrameInfo { function: None, call_span: Some(span of the call) }`, followed by the active frames as for a refused function request. It mirrors "the failing call is the innermost entry". The entry frame stays the last entry; it is the only other entry with `function: None`, and it has no call span.
- **Failure** (owner): a denied request **fails the evaluation**. The interpreter stops at the request, like at any other refusal; nothing is retried.
  - In a `comptime` expression or a `comptime let`, the site fails (`EvaluationFailure::Failed`), the function containing it has no BIR, and the diagnostic is reported once at the innermost failing evaluation, like `E0042` (decision 0011 §6). Evaluations that need the failed one are not performed.
  - In a compile-time block, the block fails and **rolls back its transaction** (owner, [#200](https://github.com/mgerhold/backseat/issues/200)): every declaration it injected before the request is removed, also those injected by helpers it called. #200 decides the mechanism and what later blocks and declarations see (decided in decision 0014).
  - The program then has an error, so it is not built.
- `E0046` and `E0047` fail the evaluation or block in the same way.

### 5. Intrinsics and criterion 11

- **A fixed set of built-in names** (owner). Intrinsics are names of the provisional built-in scope of [decision 0005 §5](0005-milestone-1-grammar.md#5-i32) (which holds `I32` and, by decision 0013, `Unit`), and they are looked up like `I32`: a declared or injected function with the same name takes precedence (proposed). Milestone 3a has `read_env` and, by #199, `inject`. There is no mechanism to declare an intrinsic, no generic "call intrinsic by name", and no fallback to the host for unknown names.
- **Unknown names** (owner): a call of a name that is neither declared nor an intrinsic, such as `read_environment(…)`, is an ordinary unresolved name (`E0005`). It never reaches the interpreter or the host.
- **Not a value** (proposed): an intrinsic name may only be the callee of a call. Any other use, such as `comptime let r = read_env;`, is `E0008` with a new message (§10), because the name denotes no value. Therefore no BIR operand or `Value` ever holds an intrinsic.
- **Compile-time-only** (owner: calling it at runtime is a new diagnostic; proposed: rule). `read_env` and `inject` are compile-time-only. A call of one is allowed in any function body, so that a helper called by a compile-time block can call it ([language design record §15](../language/language-design-decisions.md#15-token-sequences-asts-and-generated-declarations): "it can only be called from within `comptime` execution"). It is an error only if the native program could execute it:
  - The **runtime call graph** starts at `main` and follows the calls in runtime contexts of each body: calls outside `comptime` expressions, `comptime let` initializers and compile-time blocks. A function is **reachable at runtime** if this graph reaches it.
  - A call of a compile-time-only intrinsic in a runtime context of a function that is reachable at runtime is `E0048` (§10), reported once per call, with the shortest chain of runtime calls from `main` (breadth-first, functions in declaration order, calls in source order).
  - The check is **static** and runs on the **complete program**: after all compile-time blocks have committed (#200), since an injected function can make a function reachable at runtime. Sema reports it with the semantic diagnostics, so the file has an error and `Database::bir` is `HasErrors`: nothing is lowered.
  - It is **not one of the function's own errors** (decision 0010 §6): the function's BIR is still built, and compile-time calls of it still work. Otherwise a block could not call a helper that a later injection makes reachable at runtime, and the check would depend on the order of the blocks.
  - Milestone 3a has no indirect calls at runtime: only `I32` values are transferred to runtime (decision 0009 §8), and calls through a binding are `E0040`. The graph is therefore exact. When function values reach runtime, the rule must treat every function whose reference escapes to runtime as reachable.
  - **Lowering:** a function that is not reachable at runtime is still part of the program (decision 0010 §5), so code generation lowers an intrinsic terminator as a trap (`llvm.trap` followed by `unreachable`). A program is only built without `E0048`, so no execution reaches it; reaching it would be a compiler bug.
  - *Milestone 4* (accepted 2026-12-29, [decision 0031 §12](0031-milestone-4-plan.md#12-the-example-convenience)): the arithmetic intrinsics behind `core`'s operators (owner Q2 on #475) are the first intrinsics that are not compile-time-only: native code implements them with overflow checks that trap, and the interpreter reports overflow as a program error. Record 0033 decides them.
    *Accepted 2026-12-29 by [decision 0033 §3](0033-core-library-and-prelude.md#3-intrinsic-declarations), [§5](0033-core-library-and-prelude.md#5-the-arithmetic-intrinsics), [§14](0033-core-library-and-prelude.md#14-runtime-reachable-lowering):* the intrinsics are declared in `core` with intrinsic attributes; `add_i32`, `sub_i32`, `mul_i32` and `neg_i32` are not compile-time-only; only `main` and the functions it reaches at runtime are lowered, so the trapping lowering of unreachable functions below no longer applies to programs the compiler builds.
  - *Milestone 3a:* [decision 0016](0016-token-sequences-and-inject.md) §2: calls of functions whose signature involves `TokenSequence` and token-sequence literals are compile-time-only operations as well and are reported as `E0048` in the same way, once per operation and not again inside the arguments of a reported one. Code generation lowers every function whose BIR involves `TokenSequence` with a trapping body, which covers the intrinsic terminator.
  - `Database::interpret` (decision 0010 §9) is a test tool that the differential test runs only for programs without errors; on a program with `E0048` it would serve the intrinsic through the gate like an evaluation.
- **At execution** (proposed): an intrinsic that the host does not support is a compiler bug, not a program error, because the set is fixed and sema implements every method. A host without support for a method (the interpreter's test host) refuses with `Refusal::Internal`.
- **Criterion 11** is therefore met by: unknown intrinsics rejected statically (`E0005`); compile-time-only intrinsics rejected at runtime statically (`E0048`); requested capabilities denied unless granted (`E0045`); and the proof that the interpreter has no other path (§7).

### 6. Recording reads and invalidation

- **Read log** (owner: each read recorded once per program-construction run; proposed: mechanism): sema's evaluation state holds a read log, a map from variable name to the provider's answer (`Option<OsString>`), for the current revision of the input (`Database::revision`). The program-construction run is the construction of the program from one input revision ([decision 0014](https://github.com/mgerhold/backseat/pull/223), #200). The **internal revisions** of decision 0014, which every edit, commit and rollback advances and which discard the derived results, do **not** discard the read log: it is not a derived result but the record of an input.
  - The **first granted read** of a name in the input revision calls the provider and records the answer, also when the variable is unset or its value is not an `I32`.
  - **Every later read** of the name in the revision, from any evaluation or block, takes the recorded answer and does not call the provider. Two reads of `PORT` in one compilation therefore always agree, even if the process environment changes in between.
  - The value is parsed at each read (§2), which is deterministic; only the provider's answer is recorded.
  - A **denied** or malformed request records nothing: its outcome depends only on the policy and the program, which are fixed within a revision.
- **Not repeated or replayed:**
  - An evaluation that sema abandons and runs again (the nesting deferral of decision 0011 §1, or a canceled analysis after `CancellationFlag::reset`) reads the recorded answer. The read log is **not part of the journal** that rolls back abandoned work, so it survives the rollback of the evaluation that read it.
  - A compile-time block that fails and rolls back its transaction keeps its reads recorded. A read is not an AST edit, and external effects are not rolled back by an AST transaction (language design record §15); keeping the record makes a later block see the same value.
  - A compile-time block is an action that is not re-run within a revision, except that a canceled block runs again from the start in the next analysis (decision 0014). The re-run takes the recorded answer, so cancellation does not change what the block sees. The log matters as well for memoized evaluations and for reads of the same name from several blocks.
- **Memoized results:** a `comptime` expression whose evaluation reads a variable is memoized per site and (internal) revision as before (decision 0010 §5, decision 0014). Within an input revision, the read log makes the read a pure function of the name, so the memo is valid, and recomputing it after an internal revision gives the same value. Reading is not an edit, so the rule of decision 0014 §8 that only a block's run may edit does not restrict `read_env`.
- **Invalidation** (owner): `set_execution_policy` (a changed grant set), `set_environment` (a changed provider) and `set_input` each start a new revision, which discards all derived results and the read log. The next analysis reads anew, as every block runs again with its external effects (decision 0014). A change of the process environment without a new revision is not observed; the CLI creates one compilation per command, and IDE analysis (Milestone 3c) must start a new revision when it wants a fresh environment.

### 7. No other path to host resources

The structural guarantee of decision 0011 §4: the interpreter performs no external operation, and its only way to one is a host method that the gate guards.

- **By construction** (owner, decision 0010 §1): the interpreter depends only on `backseat-ir`, `backseat-base` and `thiserror`; the provider trait is in sema (§3); the policy holds data only (§1).
- **Source scan** (owner): a new integration test `crates/backseat-interpreter/tests/host_resources.rs` (proposed name; next to `tests/dependencies.rs`, which stays) scans the sources of `backseat-interpreter` and of its dependencies.
  - **Which crates** (proposed): every package in the **normal** dependency tree of `backseat-interpreter` that is not a proc-macro, found with `cargo metadata --locked --offline` like `cargo tree` in `dependencies.rs`. Today these are `backseat-interpreter`, `backseat-ir`, `backseat-base`, `text-size` and `thiserror`; the workspace crates from the repository, the others from Cargo's registry sources, which a build has already fetched. Proc-macro crates (`thiserror-impl` and its dependencies) and build scripts run inside the Rust compiler and Cargo at build time, and their code is not linked into the interpreter; dev-dependencies are not linked either.
  - **Which paths** (proposed): every `.rs` file under the directory of the package's library target (`src/`), recursively, including `#[cfg(test)]` modules (no `cfg` evaluation; the stricter reading needs no exception today). Not scanned: `tests/`, `benches/`, `examples/` and `build.rs`, which are not linked into the library, and generated files included from `OUT_DIR` (`thiserror` includes one), which the allowlist below covers.
  - **What it rejects** (owner: the five modules; proposed: the rest):
    - a path whose root is `std` or an alias of it and whose next segment is `fs`, `net`, `process`, `env` or `time` (owner), or `io` or `os` (proposed: standard input and output and platform handles are host resources too);
    - the same modules inside a grouped import (`use std::{fs, …}`, nested groups included) and a glob import of the root (`use std::*`);
    - aliases: `extern crate std as x;` and `use std as x;` make `x` a further root for the whole package (`thiserror` declares `extern crate std as core;`, so `core::` paths are checked there);
    - the printing macros `print!`, `println!`, `eprint!`, `eprintln!` and `dbg!` (proposed; workspace lints forbid them outside tests, decision 0003, but not in other packages);
    - foreign blocks (`extern { … }`, `extern "C" { … }`), the only way to call a C function such as `getenv` without `std` (proposed).
  - **False positives** (proposed): the test tokenizes the source before matching. It drops comments (line, block, nested and doc comments, so doc examples such as `thiserror`'s `use std::io;` don't count) and string, byte-string, raw-string and character literals (distinguished from lifetimes). It compares whole identifier tokens, so `stdx::fs`, `my_std::env`, `std::fsx` and `std::fmt` don't match, and whitespace or comments between `std`, `::` and `fs` don't hide a match. `std::env!` and `env!` are the compile-time macros of `core` and don't match, since the scan looks for the module path, and `env!` has no `std::` root.
  - **Self-test:** the test file contains unit tests of the scanner with positive cases (each rejected form, an alias, a grouped and a nested import) and negative cases (the forms in comments and strings, `std::fmt`, `stdx::fs`, a lifetime), so that a scanner that matches nothing fails.
  - **Allowlist** (proposed): the same test asserts that the scanned packages are exactly `backseat-interpreter`, `backseat-ir`, `backseat-base`, `text-size` and `thiserror`, by name (not version, so dependency updates of [development §8.3](../architecture/development.md#83-dependency-updates) don't break it). A new package linked into the interpreter fails the test until a reviewer has checked it and added it. This covers what a scan of `std` paths can't see, such as a `-sys` crate or generated code.
  - **Report:** a failure names the package, the file, the line and the matched form.
- **No clippy configuration** (owner): `clippy.toml` stays unchanged (`disallowed-methods`/`disallowed-types` would apply to the whole workspace or need per-crate configuration, and they don't see dependencies), so [decision 0003](0003-workspace-lints.md) needs no amendment.
- **Parsing `cargo metadata`:** the test uses `serde_json` as a dev-dependency of `backseat-interpreter` (proposed). It is already in the lockfile through `backseat-lsp`, so the workspace gains no crate, and a dev-dependency is not part of the normal tree that the test scans. [#214](https://github.com/mgerhold/backseat/issues/214) records it in its pull request.

### 8. The review items of #181

All three items change (owner), as amendments of decision 0010.

#### 8.1 Error kinds that cannot occur

`Canceled` and `Abandoned` stop a run; they are not failures of the program, and the interpreter never reports them as host errors. Today they are variants of the same enums as the failures, so sema (`interpret_once`, `failure`) and the driver (`failure_message`) match them as unreachable cases. The types are split so that each `match` sees only what can occur (owner); `Denied` joins the failures (§4).

**Before** (decision 0010 §3, §4, §8, decision 0011 §1):

```rust
pub enum HostError {
    HasErrors,
    Cycle { chain: Vec<FuncId> },
    Internal(String),
    Canceled,
    Abandoned,
}

pub enum EvaluationErrorKind {
    Host(HostError),
    Internal(InternalError),
    StepBudgetExhausted { budget: u64 },
    CallDepthExceeded { limit: u32 },
    Canceled,
    Abandoned,
}

pub fn evaluate(host: &dyn Host, entry: &Function, policy: &ExecutionPolicy)
    -> Result<Value, EvaluationError>;
```

**After** (spellings proposed):

```rust
/// Why the host did not serve a request.
pub enum HostError {
    /// The host refused the request; the evaluation fails with
    /// `EvaluationErrorKind::Host(refusal)`.
    Refused(Refusal),
    /// The analysis was canceled while the host served the request.
    Canceled,
    /// The host abandoned the evaluation for a reason of its own.
    Abandoned,
}

/// A request the host refused (§4 of decision 0015).
pub enum Refusal {
    HasErrors,
    Cycle { chain: Vec<FuncId> },
    Denied(Capability),
    Rejected, // decision 0014 §8, moved here from `HostError`
    Internal(String),
}

/// Why an evaluation failed: an error of the program or of the compiler.
pub enum EvaluationErrorKind {
    Host(Refusal),
    Internal(InternalError),
    StepBudgetExhausted { budget: u64 },
    CallDepthExceeded { limit: u32 },
}

pub struct EvaluationError {
    pub kind: EvaluationErrorKind,
    pub stack: Vec<FrameInfo>,
}

/// Why `evaluate` returned no value.
pub enum Stopped {
    /// The evaluation failed.
    Failed(EvaluationError),
    /// The cancellation flag was set, or the host refused a request with
    /// `HostError::Canceled`.
    Canceled { stack: Vec<FrameInfo> },
    /// The host refused a request with `HostError::Abandoned`.
    Abandoned { stack: Vec<FrameInfo> },
}

pub fn evaluate(host: &dyn Host, entry: Rc<Function>, policy: &ExecutionPolicy)
    -> Result<Value, Stopped>;
```

- The stack conventions of `Canceled` and `Abandoned` stay those of the amendments of 2026-12-11 (decision 0010 §4): the failing call is the innermost entry.
- **Effect on sema:** a run first matches `Stopped`: `Canceled` and `Abandoned` become sema's `Stop` as today, without an internal error; `Failed` is converted as today. `interpret_once` and `failure` match only `EvaluationErrorKind`, without `Canceled` and `Abandoned` arms; the arms for `Refusal::Denied` and `Refusal::Rejected` report `E0045`–`E0047` (and the diagnostics of `inject`, #199) for an evaluation, and are `InterpretError::Failed` for `Database::interpret`.
- **Effect on the driver:** `failure_message` has no `Canceled` and `Abandoned` arms; a denied request or a failed intrinsic in a run of `main` is impossible (`E0048`), but it formats like other host errors.
- Sema re-exports `Stopped` and `Refusal` only if a caller needs them; `EvaluationError` and `EvaluationErrorKind` stay re-exported (decision 0010 §9).
- **Behavior:** unchanged; diagnostics and snapshots don't change (#181).

#### 8.2 The entry as `Rc<Function>`

`evaluate` takes `entry: Rc<Function>` (owner) and uses it for the entry frame without cloning the function. Sema already holds every entry in an `Rc`: a unit (`Rc<Function>`, decision 0010 §5) or a function's checked BIR (`CheckedFunctionBir::Built(Rc<Function>)`). Callers pass `Rc::clone(&entry)`.

#### 8.3 `evaluation_units` without the name

`Database::evaluation_units` returns `Result<Vec<Rc<Function>>, Canceled>` (owner). The name `comptime@L:C` is the unit's own `Function::name`, which the driver reads when it formats `dump bir --comptime`. The order, the contents and the dump don't change (decision 0010 §5).

### 9. Driver API

- **Grants** (owner): through `Compilation::set_execution_policy(ExecutionPolicy { capabilities, .. })` only, which starts a new revision (decision 0011 §2). There is **no new driver method for grants** and **no CLI flag**; `backseat check`, `build`, `dump` and `fmt` use the default policy and grant nothing, and the language server does not depend on sema.

  *Accepted 2026-12-27:* superseded for the language server by [decision 0028 §13](0028-ide-semantic-services.md#13-the-dependency-boundary): it depends on sema and grants nothing ([§7](0028-ide-semantic-services.md#7-the-execution-policy-of-the-server)).

  ```rust
  let mut compilation = Compilation::load("port.bs")?;
  compilation.set_execution_policy(ExecutionPolicy {
      capabilities: BTreeSet::from([Capability::ReadEnv("PORT".to_owned())]),
      ..ExecutionPolicy::default()
  });
  compilation.set_environment(Rc::new(BTreeMap::from([(
      "PORT".to_owned(),
      "8080".to_owned(),
  )])));
  ```

- **Provider** (owner: the driver passes it; proposed: method): `Compilation::set_environment` (§3) is the one new method. It sets what the reads see, not what is granted; tests need it to pass a fixed map, and `Compilation::load` installs the process environment. Changing the provider starts a new revision (owner).
- **Re-exports:** the driver re-exports `ExecutionPolicy`, `CancellationFlag` (as today), `Capability` and `Environment`, and defines `ProcessEnvironment`.
- **Tests** (owner; amends decision 0011 §2): Rust tests in sema and the driver grant capabilities and pass a fixed map through this API. Program fixtures run with the default policy, so they can show denial (`E0045`) and the runtime-call error (`E0048`), but not a granted read; the fixture format (decision 0002) doesn't change. The granted path of criterion 11 is validated by a driver test.

### 10. Diagnostics

**New codes** (proposed, after `E0044`; see [Status](#status) for the numbering assumption). Codes are grouped by cause, one per kind of fix ([development §6.1](../architecture/development.md#61-diagnostic-codes)). As in decisions 0009 §10 and 0013 §7, message texts are initial wordings that the implementation may refine; the code, the stage and the primary label position are what this record decides.

| Code | Stage | Cause | Message | Primary label | Further labels, note, help |
| --- | --- | --- | --- | --- | --- |
| `E0045` | semantic, evaluation ([#213](https://github.com/mgerhold/backseat/issues/213)) | a request needs a capability that the policy does not grant | ``reading the environment variable `PORT` at compile time is not permitted`` | the intrinsic call: ``needs the capability `ReadEnv(PORT)` `` | call-stack labels "in `f`, called here" (decision 0010 §8); the site: "evaluated at compile time here"; note: "capabilities are granted through the execution policy of the driver API; the command line grants none"; help: ``grant `Capability::ReadEnv("PORT")` to read `PORT` `` |
| `E0046` | semantic, evaluation (#213) | an environment variable read at compile time is unset or not an `I32` | ``environment variable `PORT` is not set``; ``the value of the environment variable `PORT` is not an `I32` ``; ``the value of the environment variable `PORT` is not valid Unicode`` | the intrinsic call: "read at compile time here" | call-stack labels; the site; help: ``set `PORT` to a decimal integer from -2147483648 to 2147483647`` |
| `E0047` | semantic, evaluation (#213) | the argument of an intrinsic does not have the form it requires | ``the argument of `read_env` is not a single identifier`` | the intrinsic call: "expected one identifier, the variable's name" | call-stack labels; the site; help: ``write the name as the only token: `read_env(⟨tokens⟩ PORT ⟨/tokens⟩)` `` |
| `E0048` | semantic, after all blocks have committed ([#213](https://github.com/mgerhold/backseat/issues/213)) | a compile-time-only intrinsic is called in code reachable at runtime | `` `read_env` can only be called at compile time `` | the intrinsic call: "called at runtime here" | one label per call of the runtime chain, on the call: "`port` is called at runtime here" (at most 8, as in decision 0010 §8); note: "runtime call chain: main → port"; help: ``call it from a compile-time block or a `comptime` expression, e.g. `comptime port()` `` |

- **Values are not quoted** (proposed): `E0046` does not print the value of the variable, because environment variables often hold secrets, and diagnostics end up in CI logs.
- **Site label** (proposed): the site is the evaluation's site as for `E0042` (the whole `comptime` expression, or the `comptime let` statement); for a compile-time block, it is the block's `comptime` keyword, since the block may span many lines. If the intrinsic call is in the unit itself (no frame in between), the primary and the site label are both shown.
- **Cascades:** as for `E0042`, evaluations that need a failed one are not performed and report nothing; what a failed block's rollback means for names it would have injected is decided by #200 (decided in decisions 0014 and 0016).
- **Changed message** (proposed): `E0008` gains the message ``intrinsic `read_env` is not a value``, label on the name: "intrinsics can only be called", help: ``call it: `read_env(…)` ``.
- **No other new code:** an unknown intrinsic is `E0005`, and a wrong argument count is `E0010`. The code for a wrong argument type is shared with `inject` (#199, §2).
- **Development §6.1** lists `E0045`–`E0048` when [#213](https://github.com/mgerhold/backseat/issues/213) implements them.
- *Milestone 3a:* [decision 0016](0016-token-sequences-and-inject.md) §10 spells the examples (`` read_env(`{ PORT }`) `` in the help of `E0047`), extends `E0048` to compile-time-only functions and literals, and adds `E0049` (`inject` outside a compile-time block's run) after these codes.

```text
error[E0045]: reading the environment variable `PORT` at compile time is not permitted
  ╭─[ port.bs:2:5 ]
2 │     read_env(⟨tokens⟩ PORT ⟨/tokens⟩)
  │     ────────────────┬────────────────
  │                     ╰── needs the capability `ReadEnv(PORT)`
  │
5 │ comptime {
  │ ────┬───
  │     ╰───── evaluated at compile time here
  │
7 │     port();
  │     ───┬──
  │        ╰──── in `port`, called here
  │ note: capabilities are granted through the execution policy of the driver API; the command line grants none
  │ help: grant `Capability::ReadEnv("PORT")` to read `PORT`
```

```text
error[E0048]: `read_env` can only be called at compile time
  ╭─[ runtime.bs:2:5 ]
2 │     read_env(⟨tokens⟩ PORT ⟨/tokens⟩)
  │     ────────────────┬────────────────
  │                     ╰── called at runtime here
  │
6 │     port()
  │     ───┬──
  │        ╰──── `port` is called at runtime here
  │ note: runtime call chain: main → port
  │ help: call it from a compile-time block or a `comptime` expression, e.g. `comptime port()`
```

### 11. Amendments

Each amended record gets a dated note in its Status and short notes in the amended sections, in the style of the earlier amendments; they take effect when this record is accepted.

- **[Decision 0010](0010-interpreter-and-host-interface.md):**
  - **§3:** `evaluate` takes `entry: Rc<Function>` and returns `Result<Value, Stopped>` (§8); executing an intrinsic terminator costs one step and calls the intrinsic's host method (§2).
  - **§4:** `HostError` is split into `HostError { Refused, Canceled, Abandoned }` and `Refusal`, with `Refusal::Denied(Capability)` as the error kind of the gate and decision 0014's `Rejected` moved into `Refusal` (§4, §8); `Host::read_env` is the first host method of an external operation; the gate is the check of §4 of this record.
  - **§5:** `Database::evaluation_units` returns `Result<Vec<Rc<Function>>, Canceled>` (§8.3).
  - **§8:** `EvaluationErrorKind` without `Canceled` and `Abandoned`; the stack of a refused intrinsic request; the program errors `E0045`–`E0047`.
- **[Decision 0011](0011-execution-policy.md):**
  - **§2:** `ExecutionPolicy` gains `capabilities`, empty by default; the driver re-exports `Capability`; `Compilation::set_environment` sets the provider; tests grant through the same API.
  - **§4:** the structural guarantee is proven by the source scan of §7, and requested capabilities are rejected by the gate.
  - **§5:** the environment, read through the provider and recorded once per revision, is an input like the source text; cancellation stays the only nondeterministic input.
  - **§7:** the criterion moved to Milestone 3a is met as described in §5 of this record.
- **[Architecture](../architecture/architecture.md):** §4.1 (the host interface: the split error types, `read_env`, the gate) and §12 (the grant set, the provider, the read log, the scan) note the decided details.

### Examples

The examples use this file (`port.bs`):

```text
function port() ~> I32 {
    read_env(⟨tokens⟩ PORT ⟨/tokens⟩)
}

comptime {
    inject(⟨tokens⟩ function answer() ~> I32 { 42 } ⟨/tokens⟩);
    port();
}

function main() ~> I32 {
    answer()
}
```

`port` is not reachable at runtime: `main` calls only `answer`, and the block's call of `port` is in a compile-time context. So `E0048` is not reported.

**Granted read** (a driver test): the policy grants `Capability::ReadEnv("PORT")`, and the environment is the fixed map `PORT = 8080`.

1. The block runs as a scheduled action inside its transaction (#200). The call of `inject` injects `answer` (#199).
2. The block calls `port`; the interpreter requests `port`'s BIR from the host (`Host::function`) and pushes a frame.
3. In `port`, the interpreter executes the intrinsic terminator `read_env` (one step) and calls `Host::read_env` with the handle of the token sequence.
4. Sema's host resolves the handle to the identifier `PORT`, finds `ReadEnv("PORT")` in the policy, finds no entry in the read log, calls the provider, records `Some("8080")`, parses it and returns `8080`.
5. `port` returns `8080`; the statement discards it; the block ends and commits its transaction.
6. `main` resolves `answer`; the program builds and exits with 42. A second read of `PORT` in the same compilation would take `8080` from the read log without calling the provider.

**Denied read** (the default policy, for example `backseat build port.bs`):

1. As steps 1–3 above: `answer` is injected in the block's transaction, and the interpreter calls `Host::read_env`.
2. The host resolves `PORT`, does not find `ReadEnv("PORT")` in the empty grant set, and refuses with `HostError::Refused(Refusal::Denied(Capability::ReadEnv("PORT")))` without calling the provider and without recording anything.
3. The interpreter stops with `Stopped::Failed(EvaluationError { kind: Host(Denied(…)), stack })`; the stack is the intrinsic call in `port`, the frame of `port` called at 7:5, and the entry frame of the block.
4. Sema reports `E0045` with the primary label on the `read_env` call, the call-stack label on `port();` and the site label on the block's `comptime` (see §10), and the block fails.
5. The block's transaction is rolled back (#200): `answer` is removed, and the original subtree is kept for tooling. The program has an error and is not built.

**Runtime call:** if `main` were `function main() ~> I32 { port() }`, `port` would be reachable at runtime. After the block has committed, the check of the complete program reports `E0048` (§10) at the `read_env` call, independent of the policy, and the program is not built. The block itself still calls `port` at compile time, which is allowed; with the default policy its read is denied as above.

## Alternatives

- **Capabilities:**
  - **One capability for any environment variable** (`ReadEnv` without a name). Simpler to grant, but it gives compile-time code all variables, including secrets, when only one is needed; rejected by the owner.
  - **Pattern grants** (`PORT_*`) or permission profiles. More convenient, but they are the effect taxonomy and permission profiles that remain open (language design record §25.2); one named variable is enough to show grant and deny.
  - **The grant set outside `ExecutionPolicy`** (a separate database input). It would need its own setter, and the policy is already the input that governs what compile-time code may do; rejected by the owner.
- **Requesting a read:**
  - **An intrinsic that returns a token sequence** with the value. It keeps the value unparsed and allows non-numeric values, but Milestone 3a has no operation on tokens except `inject`, so the value could not be used except by injecting it. `I32` can be used and transferred to runtime; rejected by the owner.
  - **An intrinsic with a fixed variable name**, such as `read_port()`. No argument is needed, but each variable needs an intrinsic, and the gate would show nothing about names; rejected by the owner.
  - **The name as an `I32` code** or another encoding that fits the supported types. Artificial, and nothing like the later API.
  - **A `Call` terminator with an intrinsic operand** (`Constant::Intrinsic`). Fewer BIR forms, but intrinsics would become values with a type, which contradicts "not a value" (§5) and needs a `Value` variant.
  - **A single host method `intrinsic(Intrinsic, args)`.** One entry point to gate, but decision 0010 §4 chose one method per operation for precise types, and the gate is per operation anyway.
- **Who reads:**
  - **The host reading `std::env` directly** in sema. No provider type is needed, but sema tests would depend on the process environment, which is shared and mutable across test threads, and sema would gain a dependency on host state that only the driver should own; rejected by the owner in favor of a provider.
  - **The provider as part of `ExecutionPolicy`.** No new setter, but the interpreter receives the policy in `evaluate`, so it would hold an object that reads the process environment: exactly the path to host resources that §7 must exclude. The trait would also have to live in the interpreter crate, which the scan covers.
  - **The provider passed to `Compilation::load`** or a builder. No setter, but every caller of `load` would have to choose one, and `load`'s signature changes for one test need.
- **Driver API:**
  - **A separate driver method for grants** (`Compilation::grant(Capability)`). Convenient, but a second way to change the policy, and it would have to decide how it interacts with `set_execution_policy`; rejected by the owner.
  - **A CLI flag** (`--allow-env PORT`). Out of scope (#189); the CLI grants nothing.
- **Recording reads:**
  - **No record, reading at each request.** Simpler, but two blocks or a re-run abandoned evaluation could see different values, and a memoized result could disagree with a later read.
  - **Rolling the record back with a failed block's transaction.** A later block would read the variable again and could see a different value; reads are not AST edits.
  - **Recording the parsed value.** Equivalent within a revision, but recording the provider's answer also covers unset variables and keeps parsing in one place.
- **Runtime calls of compile-time-only intrinsics:**
  - **Rejecting every call in a function body outside a compile-time context.** Simpler, but it rejects the helper of criterion 2 (`emit` calls `inject`), which the language allows (§15).
  - **Inferring compile-time-only functions transitively** and omitting them from the program. More precise, but it changes which functions the program contains and their `FuncId` numbering (decision 0010 §5), and the error would appear at `main` rather than at the call.
  - **Reporting at code generation.** The native backend would report a diagnostic, which belongs to sema (development §2.2), and only `build` would see it.
  - **Reusing `E0038`** (a compile-time-only binding used at runtime). Related, but the fix differs (call the function at compile time versus transfer a value), and the owner asked for a new diagnostic.
- **Proof of no other path:**
  - **Clippy `disallowed-methods`/`disallowed-types` with an amendment of decision 0003.** Precise for method calls, but `clippy.toml` applies to the whole workspace (the driver and the CLI must read the environment and files), it needs every forbidden item listed, and it does not see dependencies. Rejected by the owner.
  - **Scanning only the workspace crates.** Simpler, but it misses external crates linked into the interpreter. The allowlist makes adding one a reviewed step.
  - **Only the five modules of decision 0011 §4.** The owner's minimum; standard input and output, platform handles, printing macros and foreign blocks are further paths to the host, and rejecting them costs nothing today (no current match).
- **#181:**
  - **Keeping the three items unchanged.** No churn, but sema and the driver keep arms for cases that cannot occur, and `Denied` would add one more variant to the same enum that every caller must place; the entry is cloned per run, and a redundant name stays in the API. Rejected by the owner.
  - **Only `HostError` split, `EvaluationErrorKind` keeping `Canceled` and `Abandoned`.** Smaller, but the arms in `failure` and `failure_message` stay unreachable.
  - **Dropping the stacks of `Canceled` and `Abandoned`.** Simpler, but it removes what the amendments of 2026-12-11 guarantee and what the interpreter's tests check.

## Consequences

- **[#212](https://github.com/mgerhold/backseat/issues/212)** implements §8 (#181): the split error types and `Stopped`, `evaluate` with `Rc<Function>`, `evaluation_units` without names; it closes #181. Diagnostics and snapshots don't change.
- **[#213](https://github.com/mgerhold/backseat/issues/213)** implements §1–§6 and §10: `Capability` and the grant set, `Intrinsic` and the intrinsic terminator in `backseat-ir`, `Host::read_env`, `Refusal::Denied`, the use of `Refusal::Rejected` for failed reads, the `Environment` trait and the read log in sema, the runtime call graph and `E0048`, the trap in code generation, and `E0045`–`E0048` in development §6.1. It depends on the token-sequence value of [#208](https://github.com/mgerhold/backseat/issues/208). *Milestone 3a* (owner, [#208](https://github.com/mgerhold/backseat/issues/208), 2026-12-15): the order is reversed: #208 builds the runtime call graph, `E0048` (for compile-time-only functions and literals, decision 0016 §2), the trap lowering of functions that involve `TokenSequence`, and the `E0048` row of development §6.1; #213 adds the calls of `read_env` as further compile-time-only operations and lists `E0045`–`E0047`.
- **[#214](https://github.com/mgerhold/backseat/issues/214)** adds the source scan and the allowlist of §7, with `serde_json` as a dev-dependency of `backseat-interpreter`.
- **[#215](https://github.com/mgerhold/backseat/issues/215)** adds `ProcessEnvironment`, `Compilation::set_environment` and the re-exports (§9), and a driver test of a granted and a denied read.
- **[#216](https://github.com/mgerhold/backseat/issues/216)** adds program fixtures for `E0045` and `E0048` with the default policy.
- **[#199](https://github.com/mgerhold/backseat/issues/199)** decides the token value that `read_env` takes and the code of a wrong argument type; `inject` follows the rules of §5 for compile-time-only intrinsics. **[#200](https://github.com/mgerhold/backseat/issues/200)** decides the rollback of a failed block and the program-construction run of §6.
- Decision 0011 §5's statement that cancellation is the only nondeterministic input stays true: the environment is an explicit input, recorded once per revision.
- The capability API, the effect taxonomy and permission profiles remain open (language design record §25.2); `Capability` and `read_env` are provisional.
