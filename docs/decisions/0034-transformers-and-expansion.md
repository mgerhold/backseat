# 0034 — Transformers, expansion and generated code (Milestone 4)

## Status

*Accepted* (approved by the project owner as a whole on 2026-12-29 in the review of PR [#486](https://github.com/mgerhold/backseat/pull/486), with the resolutions of the open points as proposed; drafted 2026-12-29 for [#481](https://github.com/mgerhold/backseat/issues/481)). This is the third topic record of [decision 0031](0031-milestone-4-plan.md) ([§19](0031-milestone-4-plan.md#19-topic-records), item 3); its rules are what tasks 7 and 8 of [decision 0031 §20](0031-milestone-4-plan.md#20-task-plan) (as amended by [decision 0033 §3](0033-core-library-and-prelude.md#3-intrinsic-declarations)) implement. Decision 0031, the owner's answers on [#475](https://github.com/mgerhold/backseat/issues/475) (Q3, Q9), [decision 0032](0032-operator-syntax.md) and [decision 0033](0033-core-library-and-prelude.md) (both accepted 2026-12-29) are binding and are not decided again here, except where the owner changed them on #481 (the transformer reference of decision 0031 §4, [§1](#1-the-transformer-reference)).

The project owner answered the questions of this record before drafting, in comments on #481 (2026-12-29): "Owner decisions, round 1" holds Q1–Q3, "round 2" Q4–Q6, the comment "Defaults the draft will take" the defaults D1–D25, and "Owner decision, defaults" confirms D1–D25 as a block. **Q1 was answered against the recommendation**: the transformer is any function that the declaration's name or path resolves to in the declaring module (option (b)), not only a function of that module named by its plain name. The column "Source" in the overview records where each rule comes from:

- "owner (Qn)" is answer Qn on #481;
- "owner (Dn)" is default Dn as confirmed in "Owner decision, defaults";
- "owner (K)" is the general rule on contextual keywords of decision 0032 (#477, round 3): new syntax introduces contextual keywords wherever the grammar allows it; this record introduces no syntax that a program can write;
- "0031 §n", "0032 §n" and "0033 §n" are rules of those records, restated so that this record is complete;
- "proposed" marks a rule that this record adds where the answers are silent, accepted with the record unless the review changes it; the ones that touch an answer's reading are listed again in [§15](#15-open-points-for-the-owner).

The code numbers **`E0083`** and **`E0084`** are fixed by this record (record 0033 ended at `E0082`). `E0085`, reserved for this record while records 0034–0036 were drafted in parallel, is not needed. Message wordings are initial wordings, as in earlier records.

This record amends [decision 0011](0011-execution-policy.md) (§1, §6: transformer runs, the expansion depth and the shared step budget), [decision 0016](0016-token-sequences-and-inject.md) (§5: the operator set of injected tokens and the frozen grammar), [decision 0027](0027-dependency-tracking-and-invalidation.md) (§2, §3: expansions as derived results), [decision 0028](0028-ide-semantic-services.md) (§8, §9: operator uses), [decision 0029](0029-parameter-dependent-paths.md) (§3: expansion in the static phase), [decision 0031](0031-milestone-4-plan.md) (§4, §9, §10, §17), [decision 0032](0032-operator-syntax.md) (§5, §18, §21 and task 3's interim state), [decision 0033](0033-core-library-and-prelude.md) (§6, §8, §17 point 6), the [language design record](../language/language-design-decisions.md) (§19) and the [architecture document](../architecture/architecture.md) (§3.2, §8); see [§14](#14-amendments). Each amended document gets a dated note (2026-12-29, *accepted* 2026-12-29) that links this record.

## Context

Decision 0031 plans Milestone 4 and leaves to this record ([§19](0031-milestone-4-plan.md#19-topic-records), item 3):

- the transformer's signature and checks, compile-time-only status, how it is named in the declaration and whether it must be exported;
- the operand sequences (invisible groups), expansion during checking, caching per use, requests into the declaring module, cycles, budgets, cancellation and capabilities;
- parsing transformer output and injected tokens with the insertion site's operator set (amending decision 0016 §5), and the rejection of declarations in generated code;
- the provenance kind of expansions, the trace labels, dumps, hover and go-to-definition on operator uses;
- dependency tracking (decision 0027) and two-phase checking (decision 0029) of expansions.

Decision 0032 §5 leaves how the transformer is found to this record (the parser accepts a name or a path), §18 hover and go-to-definition on operator uses, and §5 with §21 the code for declarations in generated code. Decision 0033 leaves the use-site labels of `core`'s expansions to this record ([§17](0033-core-library-and-prelude.md#17-open-points-for-the-owner), point 6), and names "record 0034's code" for a prelude directive in generated code (§8).

**Already decided** (restated where needed): each operator names a **compile-time transformer function**, called **per use** with the **operands as token sequences**, each spliced **as one unit**, under the usual **budgets**, with **no capabilities** and **no `inject`** (owner Q3 on #475; 0031 §9); injected tokens and transformer output are parsed with the **operator set of the insertion site**, and **operator, precedence-group and prelude declarations in generated code** are rejected with a new code (owner Q9 on #475; 0031 §10); an operator has exactly one transformer, qualified operator uses do not exist, and a qualified path still reaches the transformer function itself (0031 §22); the declaration's spelling, `[export] infix operator <symbol> (<group>[, left|right]) = <transformer>;`, and the unresolved node `Expr::Operator { symbol, fixity, operands }` (0032 §5, §12); `core`'s transformers `add`, `subtract`, `multiply`, `negate` and `pipe`, not exported, named by plain name and expanding to calls of `#add_i32` and the other arithmetic intrinsics, and `pipe` as `` `{ $(rhs)($(lhs)) }` `` (0033 §4); overflow `E0082` labeled at the operator's use site through this record's provenance (0033 §6); bound names `#name` resolved where the literal is written (owner Q10 on #475; record 0035).

**What the code has today:** injected tokens are parsed by `backseat_syntax::parse_with_origins` with the fixed `OperatorEnvironment::core()`, for `Fragment::Declarations` and `Fragment::Members` only; there is no expression fragment. `parse_tokens`, `parse_members` and `parse_with_splices` also use `OperatorEnvironment::core()`. `Provenance` has the variants `Source` and `Injected { origin, call, span, splice }`, with `Origin::{Block, Hook}`, and is `#[non_exhaustive]` (`backseat-ast/src/provenance.rs`). Every token of a created sequence carries a `TokenOrigin` (span, literal, splice; `backseat-syntax/src/origin.rs`). The expression parser's depth limit is `MAX_EXPRESSION_DEPTH = 256` (`E0025`, an expression nested too deeply). The execution policy has `max_steps`, `max_call_depth` and `max_evaluation_nesting` (defaults 10 000 000, 1024 and 64).

Guiding principle, as in decisions 0005, 0025 and 0031–0033: **accept the smallest set of programs that runs the reference program and the companion fixtures of Milestone 4, and reject everything else.**

## Decision

### Overview

| # | Question | Rule | Source |
| --- | --- | --- | --- |
| 1 | The transformer reference | any function the name or path resolves to in the declaring module, with the export rules of paths; no `export` needed; not an extern function, an intrinsic, an injected function or a class; resolved by sema like a name, against the written program | owner (Q1) |
| 2 | Signature and checks | `(TokenSequence, TokenSequence) ~> TokenSequence` or `(TokenSequence) ~> TokenSequence`; checked once per declaration after construction; `E0084`; compile-time-only by signature; an ordinary function otherwise; no diagnostics API | owner (D1–D4) |
| 3 | Operands and invisible groups | the operand's tokens as written, with their origins, in an invisible group; the group is a primary of its own; a name or type position takes its single name or path | owner (Q2, D6) |
| 4 | When and where uses expand | outside-in, operands unexpanded; when sema checks the expression; output parsed as one expression with the insertion site's operator set; static phase | owner (D5, D7, D13–D15) |
| 5 | Transformer runs | an evaluation per use; no capabilities whatever the policy grants; no `inject`; one nesting level inside another evaluation; cancellation; failure is an error node | owner (Q3, D8, D16–D18) |
| 6 | Limits | at most 256 levels of expansion (`E0025`); one step budget for all runs of an outermost use (`E0042`); call depth per run | owner (Q4) |
| 7 | Requests and cycles | each expansion is a request into the module that declares the transformer function; `E0041` for cycles and for an expansion that needs itself | owner (D9, D10) |
| 8 | Caching and representation | a derived result per use with a dependency record; a detached subtree linked from the use; nothing across analyses | owner (D11, D12) |
| 9 | Generated code | injected tokens parsed with the insertion site's operator set; operator, precedence, prelude declarations and operator imports in injected code are `E0083`; attributes are not rejected | owner (D19, D20), 0036 |
| 10 | Provenance | `Provenance::Expanded`: the use, the declaration, the transformer, the span of the node's tokens and the splice | owner (D21) |
| 11 | Labels and traces | primary label where the tokens come from; "expanded from this use of `<>`" per level; "operator declared here"; `core`'s literal labels move to the use; failed runs labeled on the operator | owner (D22, D23) |
| 12 | Editor | hover and go-to-definition on an operator use answer with the operator declaration; names in operands keep theirs; the syntax services never expand | owner (Q5, D24) |
| 13 | Dumps | no new dump; `dump ast` unexpanded, `dump bir` the checked expansions | owner (Q6) |
| 14 | Amendments | decisions 0011, 0016, 0027, 0028, 0029, 0031, 0032, 0033; design record §19; architecture §3.2, §8 | owner (D25) |
| 15 | Open points | points where the answers meet a case they do not name | proposed |

### 1. The transformer reference

- **What qualifies** (owner Q1): the transformer is **any function that the declaration's name or path resolves to in the declaring module**:
  - a function written in the declaring module, by its plain name (`= join`);
  - an **imported** function (`import helpers::join;` and then `= join`);
  - a **module path** (`= helpers::join`, `= core::…`), resolved from the root as in code (decision 0025 §7);
  - a **static function** of a class (`= Joins::join`, `= shapes::Joins::join`).
- **What does not qualify** (owner Q1, D1): an **extern function**, an **intrinsic**, a function that a **compile-time block or a hook injected** (also a static function injected into a written class), and anything that is no function (a class, another type, a precedence group). Each is `E0084` (not a transformer, [§2](#2-signature-and-checks)).
- **Export rules** (owner Q1; decision 0025 R9.11): those of paths. A function of the declaring module needs **no `export`**, whether it is named plainly or by a path (`digits::join` in `digits.bs`). A function of another module must be exported: an import or a path to a function without `export` is `E0067` (a declaration that is not exported), as for any import or path. A static function is reached through its class, which must be exported when it belongs to another module; static functions have no access control (decision 0025 §8).
- **Resolved by sema like a name** (owner Q1): the reference is resolved **in the declaring module**, never at the use: a module that uses the operator needs neither the transformer's name nor an import of it, and a private transformer stays private. The lookup is the ordinary one of decision 0025 §7: the module's declarations, its imports, the prelude, then paths; a path's first segment follows the first-segment rule (`E0068`, an ambiguous first segment). The names of the prelude are `core`'s types and intrinsics, so the prelude contributes no qualifying function; `core::add` is not exported (`E0067`).
- **Against the written program** (proposed, following "not a function that a block injected"): the reference is resolved among the **written** declarations, the imports, the prelude and paths to written exports, as the names of an initialization are (decision 0026 §2). It is therefore known before construction, and an operator works from the first block of the first module on. A name that only an injected function has is not found while modules are constructed; after construction, when the declaration is checked ([§2](#2-signature-and-checks)), it is `E0084` with the note naming the block or hook that injected the function, not `E0005` (an undeclared name).
- **Resolution is no request** (owner Q1; decision 0025 §14): resolving the reference needs only written exported names. Checking the function's signature and running it is a request into the **module that declares the function** at every expansion during construction ([§7](#7-requests-and-cycles)).
- **Changes to earlier rules** (owner Q1): decision 0031 §4 proposed "a function of the declaring module, found by name, which need not be exported"; that proposal is replaced by the rules above. `core`'s private transformers stay valid (owner Q1; 0033 §4): `= add` names a function of `core` by its plain name, without `export`.
- **One function, several operators** (owner D3): one function may be the transformer of several operators, also of operators of different modules (`= helpers::join` in two modules).

### 2. Signature and checks

- **Signature** (owner D1): the transformer of an **infix** operator has the signature **`(TokenSequence, TokenSequence) ~> TokenSequence`**, the transformer of a **prefix** operator **`(TokenSequence) ~> TokenSequence`**. Parameter names are free (they show in hover); `core::TokenSequence` written as a path is the same type; a class of the program named `TokenSequence` that shadows the prelude's type is not. Any other signature is `E0084`.
- **`E0084`, not a transformer** (owner D1, D2; the code is new): reported **on the transformer reference** with the message for the case at hand:
  - a function with another signature: ``function `main` cannot be the transformer of `<>`: its signature is `() ~> I32`, not `(TokenSequence, TokenSequence) ~> TokenSequence` ``, primary label ``expected `(TokenSequence, TokenSequence) ~> TokenSequence` `` (``expected `(TokenSequence) ~> TokenSequence` `` for a prefix operator), secondary label "declared here" on the function's name, as `E0074` (a function that is not a hook handler) does since #403;
  - an extern function: ``the extern function `putchar` cannot be the transformer of `<>` ``;
  - an intrinsic: ``the intrinsic `inject` cannot be the transformer of `<>` ``;
  - an injected function: ``the function `join` was injected and cannot be the transformer of `<>` ``, with the note ``it was injected by `digits::comptime@5:1`; a transformer must be written in source`` and "injected here" on the `inject` call;
  - no function: ``the transformer of `<>` must be a function, but `Point` is a class``.
  No help is given: changing a function's signature may break its other uses.
- **When it is checked** (owner D2): **once per operator declaration**, in sema **after construction**, also when the operator has no use and in single-file mode. A reference that does not resolve is `E0005` (an undeclared name), `E0066` (a path that names no module or declaration), `E0067` or `E0068`, extended to this position and labeled on the reference. In `core`, every failure of this check is `E0034` (an internal compiler error, 0033 §2).
- **The operator stays active** (owner D2; as 0032 §20 point 6 does for declarations with errors): a declaration whose transformer reference fails is still part of the operator sets, so parsing does not change; **its uses become error nodes without further diagnostics**. During construction, a use whose transformer cannot run (an unresolved reference, a mismatching signature) is an error node as well, and the diagnostic is reported once by the check after construction.
- **A transformer with errors** (owner D2): a transformer whose body has errors is **not run**; its uses are error nodes without diagnostics of their own, and the body's own diagnostics are reported, as for any function. This is the rule for a callee with errors (`HasErrors`, decision 0010 §7–§8, decision 0014 §7): the cause is reported where it is.
- **Compile-time-only** (owner D3): follows from the signature (decision 0016 §2): a transformer is compile-time-only, and a runtime-reachable call of it is `E0048` (a compile-time-only operation reachable at runtime), unchanged.
- **An ordinary function** (owner D3): a transformer may be **called directly**, for example by another transformer or a helper: `join(lhs, rhs)` inside a second transformer reuses it. A direct call passes the sequences as they are: only the operands of a use are grouped ([§3](#3-operands-and-invisible-groups)), so a caller that passes an ungrouped `` `{ a + b }` `` is responsible for its grouping. A qualified path reaches a transformer like any function (0031 §22).
- **No diagnostics API** (owner D4): a transformer cannot report its own error in Milestone 4; there is no intrinsic for it. An operand that the transformer cannot use shows as an error in the output (a type mismatch, an unexpected token).

### 3. Operands and invisible groups

- **The operand's tokens** (owner D6): each operand is passed as the **tokens of the operand as written**, from its first to its last token. Trivia between them is kept; leading and trailing trivia is dropped. Every token keeps its **origin** (decision 0021 §8): its span at the use site, or, for an operand in generated code, the origin it has there (a span in a literal, a splice).
- **An invisible group** (owner Q2): every operand, also one of a single token, is wrapped in an **invisible group**: a pair of delimiters without text (written ⟦…⟧ in this record; it is no syntax and can never be written). The group is part of the sequence's tokens, so `$(lhs)` splices the group with its contents, as `$(…)` splices every sequence (decision 0021 §6), and the grouping is a property of the value (0031 §9).
- **A primary of its own** (owner Q2): in an expression, an invisible group is a **primary**:
  - for precedence it acts **like parentheses**: `⟦a + b⟧ * 2` is `(a + b) * 2`;
  - unlike written parentheses (0032 §11), **calls and paths may follow it**: `⟦f⟧(x)` calls `f`, and `⟦Point⟧::make(…)` is `Point::make(…)`.
  Semantic analysis treats a group as its contents, as it does written parentheses (0032 §11): its type, value and checks are those of the contents, and a diagnostic about the value labels the contents.
- **Name and type positions** (owner Q2): where a **name or a type** is expected (after `::`, in a type position, as the left side of `::`), a group whose contents are **one name or one path** stands for those contents. Anything else there is `E0021` (an unexpected token), labeled on the group's first token, with the note ``these tokens come from an operand of `<>` ``. On the left of `::`, a group whose contents are a call that returns a type follows the rule of decision 0020 §8 for calls (proposed; [§15](#15-open-points-for-the-owner), point 1).
- **Never in text** (owner Q2): the group never appears in text: dumps, hover and messages print its contents, and labels point at the contents' tokens (``expected `I32`, found `Unit` `` on `unit`, not on a group). The formatter never sees a group, since it formats only written source (0031 §8).
- **The contents parse** (proposed): the contents of an operand group are the tokens of an operand that parsed at the use site with the same operator set ([§4](#4-when-and-where-uses-expand), insertion site), so they always form exactly one expression. A group whose contents do not is an internal compiler error (`E0034`).
- **Depth inside groups** (proposed; needed so that "every written chain that parses also expands", owner Q4): the parser counts the depth of an output against the limit of 256 for the output's **own** structure; an operand group counts as **one level**, and its contents start a fresh count, since they were parsed within the limit where they were written ([§15](#15-open-points-for-the-owner), point 2).
- **Other groups** (record 0035): record 0035 splices a negative `I32` as an invisible group holding a prefix `-` and the literal (owner Q4 on #482). It relies on the rule above: the group is a primary, so `$(n) * 2` with `n = -3` is `(-3) * 2`. Since such a splice can be injected, the group rules hold in **every fragment** of `parse_with_origins` ([§9](#9-generated-code)), not only in transformer output.

### 4. When and where uses expand

- **Outside-in** (owner D5): a use is expanded **before** the uses in its operands: the operands are passed **unexpanded** (`a + b * c` passes `⟦a⟧` and `⟦b * c⟧` to `add`), and the uses in the output, those of the operands included, are expanded when the output is checked.
- **When** (owner D7): a use is expanded **when semantic analysis checks the expression that holds it**: function bodies, `comptime` operands, `comptime let` initializers, call arguments in type positions (0032 §15), block bodies (checked before they run, decision 0014 §3), and injected code when it is checked. Never at parse time, in the formatter or in the syntax services (0031 §8).
- **The output** (owner D13): the returned sequence is parsed by a new **expression fragment** of `parse_with_origins` as **one expression**, as if it stood in parentheses: a context can never regroup it (`2 * x` where the output of `x` is `a + b` is `2 * (a + b)`). `comptime` may begin it, as inside parentheses (0032 §10); a nested `comptime` stays `E0037` (a `comptime` inside a compile-time context). An **empty output** is `E0021`, ``expected an expression, found the end of the expansion``; **tokens after the expression** are `E0021`, ``expected the end of the expansion, found `x` `` (proposed wording).
- **Checked in place** (0031 §9): the parsed output is checked where the use stands, with the use's expected type and context: in a runtime body as runtime code, in a `comptime` operand as compile-time code. The use has the type, value and BIR of its expansion.
- **The insertion site** (owner D14): the output is parsed with the operator set of, and its names resolve in, the **module of the use**; for a use in generated code, the insertion site of that code (the module the code was injected into). For **injected code**, the insertion site is the module of the file or class it is inserted into, also for a hook of another module (decision 0016 §9 for names). An `E0024` (an inactive operator) in generated code names imports for the insertion site: ``import it: `import digits::operator <>;` `` is the edit of the module the code is inserted into.
- **Two-phase checking** (owner D15; decision 0029 §3): expansion belongs to the **static phase**: it depends only on tokens and the program, never on a value known per call, so a factory's uses are expanded once, before any call. The output's own dependent paths (`T::size()` in an operand) are checked per call, as written code is.

### 5. Transformer runs

- **A run is an evaluation** (owner D8): each run calls the transformer with the operand sequences, as an evaluation of its own, with the budgets of [§6](#6-limits). Its unit name, used in chains and traces, is **`<module>::<symbol>@L:C`** of the use's operator token (`main::<>@5:5`; in single-file mode `<>@5:5`; for an operator token in generated code, the position of its origin; illustrative, owner D8).
- **One nesting level inside another evaluation** (owner D8): when a use is checked **during another evaluation** (an injected function called during a block's run, whose body is checked when the host serves it), the run counts as **one level** of the nesting limit (`E0044`, an evaluation nested too deeply), named in the chain like a unit: ``nesting: main::comptime@3:1 → main::helper → main::<>@5:5 (3 levels)``. Expansions that follow one another (the uses in an output) do not nest: each runs after the previous one has finished.
- **No capabilities** (owner Q3): a transformer run is granted **nothing, whatever the execution policy grants**. A `read_env` in a run is `E0045` (a capability not granted), with the note ``transformers are granted nothing`` and no help, also in the language server (its note "the language server grants no capabilities" is replaced here, as initializations keep their own note, decision 0028 §7). So the CLI, the language server and a driver embedding give the same expansions.
- **No `inject`** (owner D16): `inject` in a run is `E0049` (`inject` outside a block's or hook's run), as today, with the labels of [§11](#11-labels-and-traces): a run is no block run. `on_class_complete` in a transformer's body is already `E0073` (a registration outside `init` and module-level blocks), statically.
- **Extern calls** (proposed): an extern call reached in a run is `E0050` (an extern function called at compile time), as in every evaluation, with the labels of [§11](#11-labels-and-traces).
- **Cancellation** (owner D17): as for evaluations: a canceled run stops with `InternalError::Canceled`, records no outcome and memoizes nothing (decision 0011 §3); the next analysis expands again.
- **Failure** (owner D18): a failed expansion (a failed run, an output that does not parse, a limit) makes the use an **error node with the error type**; nothing that depends on its type is reported again (no cascade).

### 6. Limits

- **Expansion depth** (owner Q4): a use in written code, or in injected code, is an **outermost use** at level 1; a use in the output of an expansion of level n is at level n + 1, also when it came in through an operand group. **More than 256 levels** is **`E0025`** (an expression nested too deeply), **extended**: ``operator expansions are nested more than 256 levels deep`` (proposed wording), **labeled at the outermost use** (its operator token), ``expanding this use exceeds the limit``, with a **note listing the chain**, shortened as the chain of `E0044` is (decision 0011 §6): ``expansion: <> → <> → <> → … → <> (257 levels)``, and the help ``each operator in the output of a transformer adds a level; a transformer whose output contains its own operator again never ends``.
- **Every written chain expands** (owner Q4): a written chain of n operators nests at most n expansions, and the parser accepts at most about 255 operators in one expression (0032 §14), so every chain that parses also expands (with the group rule of [§3](#3-operands-and-invisible-groups)).
- **One step budget per outermost use** (owner Q4): **all runs of one outermost use** (its own and those of the uses in its output, transitively) draw from **one step budget** of `max_steps` (10 000 000 by default). An output that doubles at each level therefore ends with **`E0042`** (the step budget exceeded) instead of running 2²⁵⁶ times, labeled per [§11](#11-labels-and-traces) on the run that exhausted it, with the note ``all expansions of this use share one budget of 10000000 steps`` (proposed). The budget is separate from that of an evaluation during which the use is checked ([§5](#5-transformer-runs)), as a nested evaluation's budgets are (decision 0011 §1).
  *Amended 2027-01-01 (owner, #495):* each **token of a run's output** is also charged to this budget, **100 steps** per token of the returned sequence that is not whitespace or a comment, whether written in the transformer's literal or spliced in (an operand's tokens with the invisible group around them, a spliced value). With outside-in expansion, the doubling `twice` of the Examples has one run per level whose operands double, so its runs alone stay cheap while the output grows; charging the tokens makes it end with `E0042` as intended. The weight reflects memory: each output token lives on in several copies while its tree expands (about 1.5 KB in all), so at 100 steps per token the default budget allows at most 100 000 output tokens per outermost use, about 150 MB. An output whose tokens exceed what remains of the budget is `E0042`, labeled like a run that exhausted it, with the help ``each token of a transformer's output costs 100 steps; an output that grows with each level of expansion exhausts the budget``. No new code and no new limit.
- **Call depth per run** (owner Q4): each run has its own call-depth limit (`max_call_depth`, 1024; `E0043`, the call depth exceeded).
- **Determinism** (proposed): the budget is counted over the whole tree of an outermost use: when an event discards one of its expansions ([§8](#8-caching-and-representation)), the outermost use's tree is expanded again, so the steps counted never depend on what was reused.

### 7. Requests and cycles

- **Each expansion is a request** (owner D9, Q1): running a transformer during **construction** (a block body checked or run, a field type evaluated) is a **request** (decision 0025 §14) **into the module that declares the transformer function**: that module is constructed to Finalized first. Under owner Q1 this module may differ from the operator's module: `= helpers::join` in `digits` requests `helpers`, not `digits`. A transformer of the **own module** is no request (decision 0025 R9): it is checked when the run needs it, in the program as it stands (decision 0016 §8). After construction, every module is Finalized and no request arises.
- **A cycle** (owner D9): a request into a module that is still being constructed is **`E0041`** (a circular compile-time dependency between modules), **extended**: the label of the request is on the **operator token** of the use, ``needs module `digits` finalized``, and the chain names the run: ``cycle: main::comptime@4:1 → module digits → digits::comptime@2:1 → module main``.
- **An expansion that needs itself** (owner D10): if checking or building the transformer, or a function it calls, needs the expansion being computed (the transformer's body, outside literals, uses its own operator), it is **`E0041`** (an evaluation that depends on its own result), **extended**, labeled on the use inside the transformer, with the note ``cycle: expansion of `<>` → join → expansion of `<>` ``. Uses inside literals are tokens, not uses, so a transformer's output may contain its own operator ([§6](#6-limits)).

### 8. Caching and representation

- **A derived result per use** (owner D11; decision 0027 §1, §3): an expansion is a **derived result of its use**, with a **dependency record**, like a site value: the transformer's signature and BIR and those of every function the run called (decision 0027 §3), and what the run read: the lookups of bound names (record 0035), host lookups, and reflection on classes still under construction (member lists, completeness, field records, 0027 §2). The operand tokens are fixed for the input revision and are no key. The result is **reused while valid** and recomputed after an event discards it.
- **0031 §9 refined** (owner D11): "the expansion depends only on the operand tokens, so a use is expanded once per input revision" is refined: it depends on the operand tokens **and** on what its dependency record holds; within one input revision it is computed once unless an event discards it.
- **Transitive** (decision 0027 §3, "records are transitive"): the checked result of a use reads the expansions of the uses in its output, so discarding an inner expansion discards the outer use's checked result, and the tree is expanded again ([§6](#6-limits), Determinism).
- **Nothing across analyses** (owner D11; decision 0028 §3): the language server keeps nothing between analyses; each analysis expands every use again.
- **Representation** (owner D12): the parsed output is lowered into the program store as a **detached subtree linked from the use**. It is **not an edit**: no transaction is opened, and it belongs to the input revision. Node IDs are never reused: a recomputed expansion gets new nodes, and the old ones are no longer linked. `Expr::Operator` keeps its **written operands** (0032 §12); semantic analysis gives the use the type, value and BIR of its expansion.

### 9. Generated code

- **The insertion site's operators** (owner D20; owner Q9 on #475): injected tokens are parsed with the **operator set of the insertion site** ([§4](#4-when-and-where-uses-expand)) in `parse_with_origins`, `parse_tokens` and `parse_members`, for every fragment, instead of `OperatorEnvironment::core()`. This amends decision 0016 §5 and architecture §8; the note of decision 0016 §5 becomes "decided by record 0034".
- **The frozen grammar: `E0083`** (owner D19; the code is new): in **every injected fragment** (declarations and class members, from blocks and hook runs), the shapes of
  - an **operator declaration** (`infix operator …`, `prefix operator …`, also after `export`),
  - a **precedence declaration** (`precedence …`),
  - a **prelude directive** (`prelude = …;`),
  - an **operator import** (`import a::operator <>;`, which would change the grammar as well)

  are **`E0083`** (a grammar declaration in generated code): ``operator declarations are not allowed in generated code`` (``precedence declarations …``, ``the prelude directive is not allowed in generated code``, ``operator imports are not allowed in generated code``), primary label on the first word in the literal (`infix`, `prefix`, `precedence`, `prelude`, `import`; `export` is not the first word for this purpose), then the injection labels of decision 0016 §5 ("these tokens are injected here", the call-stack labels, the site), and the note ``a module's grammar is fixed before compile-time code runs``. The shapes are those of decision 0032 §4 and decision 0033 §8, §10.
- **Precedence over other codes** (owner D19): `E0083` takes precedence over `E0021` (an unexpected token; 0032 §5's "only allowed at the top level of a file" in class bodies) and over `E0023` (not supported yet; `export` in injected code, imports in injected code, decision 0025 §6, §8). A **name import** in injected tokens stays `E0023`, ``imports in injected code are not supported yet``.
- **All or nothing** (owner D19; decision 0016 §5): an `E0083` rejects the `inject` call (`Refusal::Rejected`): nothing of the sequence is inserted, and the block or hook run fails and rolls back.
- **Transformer output** (owner D19): the output is an expression ([§4](#4-when-and-where-uses-expand)), so the words are ordinary tokens there and give `E0021` (``expected the end of the expansion, found `operator` ``), not `E0083`.
- **Attributes are not rejected** (record 0036, owner D10 on #483): attributes in injected tokens (before an injected class) are no grammar declarations; they follow record 0036.
- **The interim state ends** (owner D19): the `E0023` that task 3 of decision 0032 uses for declarations in generated code until this code exists is replaced by `E0083` with task 7.

### 10. Provenance

- **A new kind** (owner D21): nodes of an expansion get **`Provenance::Expanded`** (name illustrative), holding
  - the **use** (the `Expr::Operator` node);
  - the **operator declaration**;
  - the **transformer** (the function the run called);
  - the **span of the node's tokens**, by the rule of decision 0021 §8 (from the first token's span to the last's when both lie in one literal and in order, otherwise the first token's span; `None` when no token has a span);
  - the **splice** through which the node's first token came, as `Injected` has (decision 0021 §8).
- **Chains** (owner D21): a use inside an expansion has `Expanded` provenance itself, so the chain from a node to its outermost use is followed through the provenance of each use. A use in injected code chains to `Injected` at its end.
- **Operand tokens** (owner D6, D21): nodes whose tokens come from an operand have spans **at the use site** (or wherever the operand's tokens came from), so their diagnostics, hover and go-to-definition point there ([§11](#11-labels-and-traces), [§12](#12-editor)).
- **Architecture §3.2** is amended accordingly ([§14](#14-amendments)).

### 11. Labels and traces

- **The primary label stays where the tokens come from** (owner D22; 0031 §16, C16): a diagnostic in expanded code keeps its **code and message**. Its primary label is where the offending tokens come from: **in the transformer's literal** for tokens written there (C16), **at the use site** for tokens of an operand. `unit + 1` gives `E0012` (mismatched types), ``mismatched types: expected `I32`, found `Unit` ``, labeled on `unit`.
- **The trace** (owner D22): then **"expanded from this use of `<>`"** on the operator token of each use, **one per expansion level, innermost first**, shortened like call-stack labels (at most 8; a longer chain shows the first three, "…" and the last, decision 0010 §8, 0011 §6), and **"operator declared here"** on the symbol of each distinct operator declaration of the chain.
- **`core`'s transformers** (owner D22; closes 0033 §17 point 6): a label that would point into `<core>/core.bs`'s literal **moves to the use**: it labels the use's span as written (`a + b`), never `core`. This includes the overflow label of `E0082` (arithmetic overflow), ``overflows here`` on `2147483647 + 1`. "Operator declared here" still points into `core` (`<core>/core.bs:L:C`, `backseat-core:/core.bs` in the editor, 0033 §13).
- **`core`'s own output** (owner D23): operands are grouped, so a **syntax error in the output** of one of `core`'s transformers can only come from `core`; it is `E0034` (an internal compiler error, 0033 §2). Every other diagnostic of a `core` expansion is the program's.
- **A failed run** (owner D22): a run that fails (a budget, a program error such as `E0082`, a capability, `inject`, an extern call) has its **primary label on the operator token**, ``while expanding this use of `<>` ``, then the **call-stack labels** into the transformer (decision 0010 §8), as hook runs do with their hook labels (decision 0026 §9); the label the failure has in a block's run (``needs the capability `ReadEnv(PORT)` `` on the intrinsic call) becomes a secondary label; then the expansion labels of the outer levels and "operator declared here".
- **Run of a use checked during an evaluation** (owner D8, D22): the labels of the enclosing evaluation (its site label, its call stack) follow the expansion labels.

### 12. Editor

- **Hover on an operator use** (owner Q5; amends decision 0028 §8): hover on the **operator token of a use** answers with the **operator declaration**: a fenced `backseat` block with the declaration **as written**, `export infix operator <> (Joining, left) = join`, the provenance line ``in module `digits` `` with its link (into `backseat-core:/core.bs` for `core`, the link alone in single-file mode), and the declaration's **`///` doc comments** (0033 §13).
- **Go-to-definition on an operator use** (owner Q5; amends decision 0028 §9): the **declaration's symbol**. The transformer is one more go-to-definition away, on the reference in the declaration (a name that resolves to a function, 0028 §8).
- **Operator imports and declarations** (owner Q5; the declaration's own symbol proposed): the same answers on the **symbol of an operator import** (`import digits::operator <>;`); on the symbol of an operator declaration, hover answers with that declaration, as on the name of any declaration (0028 §8). An import that brings two fixities shows both declarations; go-to-definition leads to the infix one (proposed).
- **No answer** (proposed): an operator that is inactive or known but unresolved (0033 §11), and an operator token inside a literal (0028 §8), have no hover and no definition.
- **Operands keep theirs** (owner D24): names in operands keep hover and go-to-definition: their expanded nodes carry use-site spans ([§10](#10-provenance)). Positions in a transformer's literal keep none (0028 §8).
- **The syntax services never expand** (owner D24; 0031 §8): syntax diagnostics, formatting and document symbols use operator sets only.
- **Diagnostics** (0028 §6): diagnostics in expanded code are published like every semantic diagnostic, with their labels as related information; a label into `core` uses the virtual document.

### 13. Dumps

- **No new dump** (owner Q6). `dump tokens`, `dump cst` and `dump ast` show the program as written: `dump ast` keeps the **unexpanded** `Expr::Operator` with its written operands (0032 §18).
- **`dump bir`** shows the **checked BIR of the expansions**: a function that uses `<>` holds the call of `digits::combine` that its expansion produced, and arithmetic shows `intrinsic add_i32(…)` (0033 §5).
- **`dump bir --comptime`** lists the transformers that ran in its section `// functions called at compile time` (0033 §14). Transformer runs themselves are **not listed as evaluation units** (proposed; [§15](#15-open-points-for-the-owner), point 3): their unit names appear in chains and traces only.
- **Traces come with diagnostics** ([§11](#11-labels-and-traces)).

### 14. Amendments

Each amended document gets a dated note (2026-12-29, by this record, *accepted* 2026-12-29) that links the section of this record:

- **[Decision 0011](0011-execution-policy.md)** §1: a transformer run is an evaluation with a call-depth limit of its own; all runs of one outermost use share one step budget; expansions nest at most 256 levels; a run during another evaluation counts as one nesting level. §6: `E0025` and the shared budget of `E0042` ([§5](#5-transformer-runs), [§6](#6-limits)).
- **[Decision 0016](0016-token-sequences-and-inject.md)** §5: injected tokens are parsed with the insertion site's operator set in every fragment; operator, precedence and prelude declarations and operator imports in injected tokens are `E0083`, which rejects the call ([§9](#9-generated-code)).
- **[Decision 0027](0027-dependency-tracking-and-invalidation.md)** §2, §3: an expansion is a derived result of its use with a dependency record; operand tokens are no key ([§8](#8-caching-and-representation)).
- **[Decision 0028](0028-ide-semantic-services.md)** §8, §9: hover and go-to-definition on operator uses, operator imports and operator declarations ([§12](#12-editor)).
- **[Decision 0029](0029-parameter-dependent-paths.md)** §3: expansion belongs to the static phase ([§4](#4-when-and-where-uses-expand)).
- **[Decision 0031](0031-milestone-4-plan.md)** §4: the transformer is any function the reference resolves to in the declaring module ([§1](#1-the-transformer-reference)). §9: the signature, the groups, the order, the insertion site, the refined caching, the provenance and the labels ([§2](#2-signature-and-checks)–[§11](#11-labels-and-traces)). §10: `E0083`, also for operator imports, in every injected fragment ([§9](#9-generated-code)). §17: the codes `E0083`, `E0084`; `E0025` for the expansion depth and one shared step budget instead of counting expansions as nesting levels ([§6](#6-limits)).
- **[Decision 0032](0032-operator-syntax.md)** §5: the transformer reference and the code for declarations in generated code are decided here; §18: hover and go-to-definition on operator uses; §21 and task 3: `E0083` replaces the interim `E0023` ([§1](#1-the-transformer-reference), [§9](#9-generated-code), [§12](#12-editor)).
- **[Decision 0033](0033-core-library-and-prelude.md)** §6: the use-site label of `E0082` is [§11](#11-labels-and-traces)'s; §8: a prelude directive in generated code is `E0083`; §17 point 6: closed by [§11](#11-labels-and-traces).
- **[Language design record](../language/language-design-decisions.md)** §19: the transformer is any function that its reference resolves to in the declaring module; operands are grouped; generated code is parsed with the insertion site's operators, and grammar declarations in it are rejected.
- **[Architecture](../architecture/architecture.md)** §3.2: the provenance kind of expansions; §8: the insertion site's operator set for injected tokens and transformer output, the expression fragment, and the frozen grammar.
- **Development §6.1** lists `E0083`, `E0084` and the extended meanings of [§16](#16-diagnostics) when task 7 adds them, as for decisions 0032 and 0033; no note now.

### 15. Open points for the owner

The answers cover the questions; these points are cases that no answer names, or readings of an answer that the owner should confirm. The record proposes a resolution for each and is written with it. The owner accepted every resolution as proposed (2026-12-29, review of PR #486).

1. **A group whose contents are a call, left of `::`** (Q2 names names and paths for name and type positions). Proposed: on the left of `::`, a group follows the rule of decision 0020 §8 for its contents, so `⟦Make()⟧::size()` is valid where `Make()::size()` is ([§3](#3-operands-and-invisible-groups)). Alternative: only a name or a path; a call is `E0021` with the operand note.
2. **The parser's depth inside operand groups** (Q4: "every written chain that parses also expands"). The output of the outermost use of a 255-term `+` chain contains the remaining chain of 254 operators inside a call and a group, which today's count would reject with `E0025` (an expression nested too deeply). Proposed: a group counts as one level, and its contents start a fresh count, since they were parsed within the limit where they were written ([§3](#3-operands-and-invisible-groups)). Semantic analysis grows its stack on demand for deep expansion trees, as evaluations do (decision 0011 §1, #470). Alternative: count through groups, and accept that a chain close to the parser's limit fails to expand.
3. **Transformer runs in `dump bir --comptime`** (Q6 "no new dump"). Proposed: transformer runs are not listed as evaluation units; only the transformers appear, in the section of functions called at compile time (0033 §14). Alternative: list each run as a unit `main::<>@5:5` with its call, which would grow the snapshot of every program that uses arithmetic.
4. **A transformer named only by an injected function** (Q1 excludes injected functions). Proposed: the reference is resolved against the written program, so such a name is unknown during construction and `E0084` with a note naming the injection after it ([§1](#1-the-transformer-reference)). Alternative: resolve against the constructed program and report the same `E0084` only then, which would leave the operator unusable during construction without a reason.
5. **`E0045` in the language server** (Q3). Proposed: in a transformer run, the note is ``transformers are granted nothing`` also in the language server, as initializations keep theirs ([§5](#5-transformer-runs)).

### 16. Diagnostics

**Codes fixed here:** the new codes **`E0083`** and **`E0084`** and the extended meanings below.

"Expansion labels" are those of [§11](#11-labels-and-traces): "expanded from this use of `<>`" on the operator token of each use, innermost first, and "operator declared here" on the declaration's symbol.

| Code | Stage | Problem | Message | Primary label | Secondary label, note, help | Example |
| --- | --- | --- | --- | --- | --- | --- |
| `E0083` | the `inject` host (syntax of injected tokens) | an operator, precedence or prelude declaration or an operator import in injected tokens (new) | ``operator declarations are not allowed in generated code``; ``precedence declarations are not allowed in generated code``; ``the prelude directive is not allowed in generated code``; ``operator imports are not allowed in generated code`` | the first word in the literal | injection labels of decision 0016 §5; note ``a module's grammar is fixed before compile-time code runs`` | ``inject(`{ infix operator <+> (Additive, left) = f; }`)`` |
| `E0084` | semantic, after construction | a transformer reference that names no fitting function: another signature, an extern function, an intrinsic, an injected function, a class (new) | ``function `main` cannot be the transformer of `<>`: its signature is `() ~> I32`, not `(TokenSequence, TokenSequence) ~> TokenSequence` ``; ``the intrinsic `inject` cannot be the transformer of `<>` ``; ``the transformer of `<>` must be a function, but `Point` is a class`` | the reference: ``expected `(TokenSequence, TokenSequence) ~> TokenSequence` `` | "declared here" on the function; for an injected function, the note naming its injection | `infix operator <> (Joining, left) = main;` |
| `E0005`, `E0066`, `E0067`, `E0068` | semantic, after construction | a transformer reference that does not resolve, is not exported or is ambiguous (new position) | as today | the reference | as today | `= jion` |
| `E0021` | syntax of transformer output; syntax of injected tokens | an empty output, tokens after the output's expression, a missing operand in the output; a group that is no name or path where one is expected (extended) | ``expected an expression, found the end of the expansion``; ``expected the end of the expansion, found `x` `` | the token in the literal (or the operator token for an empty output) | expansion labels; for a group, note ``these tokens come from an operand of `<>` `` | `` `{ $(lhs) + }` `` |
| `E0022`, `E0024`, `E0025`, `E0079` | syntax of transformer output and injected tokens | an unclosed delimiter, an inactive operator, a nesting too deep, operators that need parentheses, now under the insertion site's operator set (extended) | as today | the token in the literal | expansion or injection labels; the import help of `E0024` names the insertion site | an output using an operator not imported at the use's module |
| `E0023` | syntax of injected tokens | no longer for grammar declarations in generated code (narrowed); name imports in injected code unchanged | as today | as today | as today | — |
| `E0025` | semantic, expansion | more than 256 levels of expansion (extended) | ``operator expansions are nested more than 256 levels deep`` | the outermost use's operator token: ``expanding this use exceeds the limit`` | note ``expansion: <> → <> → … → <> (257 levels)``; help on transformers that contain their own operator | ``join`` returning `` `{ $(lhs) <> $(rhs) }` `` |
| `E0012`, `E0011` and the other checks of expanded code | semantic | errors in expanded code (labels) | as today | where the tokens come from; for `core`, at the use | expansion labels | `unit + 1` |
| `E0034` | semantic, expansion | a syntax error in the output of a `core` transformer; an operand group whose contents do not parse (extended) | internal compiler error | — | — | — |
| `E0041` | semantic, construction; evaluation | a request into a module still being constructed; an expansion that needs itself (extended) | as decision 0025 §14; as today | the operator token: ``needs module `digits` finalized``; the use in the transformer | the chain with the run's unit name; note ``cycle: expansion of `<>` → join → expansion of `<>` `` | a transformer that uses its own operator outside literals |
| `E0042` | semantic, expansion | the shared step budget of an outermost use is exhausted (extended) | as today | the operator token: ``while expanding this use of `<>` `` | call-stack labels; note ``all expansions of this use share one budget of 10000000 steps``; expansion labels | an output that doubles |
| `E0043` | semantic, expansion | a run exceeds its call depth (extended) | as today | as `E0042` | call-stack labels; expansion labels | endless recursion in a transformer |
| `E0044` | semantic, evaluation | a run during another evaluation exceeds the nesting limit (extended) | as today | as decision 0011 §6 | the chain names the run (`main::<>@5:5`) | — |
| `E0045` | semantic, expansion | `read_env` in a transformer run, whatever the policy grants (extended) | as decision 0015 §10 | the operator token: ``while expanding this use of `<>` `` | the intrinsic call: ``needs the capability `ReadEnv(PORT)` ``; note ``transformers are granted nothing``; no help | `` `{ $(read_env(`{ PORT }`)) }` `` |
| `E0049` | semantic, expansion | `inject` in a transformer run (extended) | `` `inject` can only be called while a compile-time block or a hook runs `` | the operator token | the call; call-stack and expansion labels | a transformer that injects |
| `E0050` | semantic, expansion | an extern call in a transformer run (extended) | as today | the operator token | the call; call-stack and expansion labels | — |
| `E0082` | evaluation (program error) | an overflow in `core`'s arithmetic (labels) | as decision 0033 §6 | the use as written: ``overflows here`` | frame labels of decision 0010 §8 | `comptime 2147483647 + 1` |

- **Unchanged:** `E0048` (transformers are compile-time-only by signature), `E0073` (`on_class_complete` in a transformer body).
- **Cascades** (owner D2, D18): a failed expansion is an error node with the error type; uses of an operator whose transformer fails its check, or whose transformer has errors, are error nodes without diagnostics of their own.

### Grammar

No written syntax changes. The invisible group is a primary that only generated tokens contain:

```ebnf
primary = (* the primaries of decision 0032 *)
        | GROUP_OPEN , expression , GROUP_CLOSE ;     (* invisible; never written, never printed *)
(* operator_decl of decision 0032 §5: its transformer is a path; which paths qualify is §1 *)
```

The **expression fragment** of `parse_with_origins` parses one expression followed by the end of the sequence ([§4](#4-when-and-where-uses-expand)).

### Examples

#### The reference program

With the reference program of decision 0031 §15 (`import digits::operator <>;`), `main`'s tail `Point::fields() <> Point::sum() * (1 + 1) + -10 |> double` parses as `((fields() <> (sum() * (1 + 1))) + (-10)) |> double`. Its expansion, outside-in:

| Level | Use | Transformer | Output |
| --- | --- | --- | --- |
| 1 | `\|>` | `core::pipe` | `⟦double⟧(⟦Point::fields() <> Point::sum() * (1 + 1) + -10⟧)` |
| 2 | `+` | `core::add` | `#add_i32(⟦Point::fields() <> Point::sum() * (1 + 1)⟧, ⟦-10⟧)` |
| 3 | `<>` | `digits::join` | `#combine(⟦Point::fields()⟧, ⟦Point::sum() * (1 + 1)⟧)` |
| 3 | prefix `-` | `core::negate` | `#neg_i32(⟦10⟧)` |
| 4 | `*` | `core::multiply` | `#mul_i32(⟦Point::sum()⟧, ⟦(1 + 1)⟧)` |
| 5 | `+` | `core::add` | `#add_i32(⟦1⟧, ⟦1⟧)` |

Six runs share the step budget of the outermost use `|>`; no expansion is a request, since `main`'s body is checked after construction. `dump ast` shows the written operators; `dump bir` shows `main` with `call double`, `call digits::combine` and the intrinsic calls; `dump bir --comptime` lists `core::pipe`, `core::add`, `digits::join`, `core::negate` and `core::multiply` among the functions called at compile time.

#### An invalid output (C16)

```text
// src/digits.bs
export infix operator <+> (Joining, left) = broken;

function broken(lhs: TokenSequence, rhs: TokenSequence) ~> TokenSequence {
    `{ $(lhs) + }`
}
```

`1 <+> 2` in `main.bs` gives `E0021` (an unexpected token), ``expected an expression, found the end of the expansion``, with the primary label on the `+` in `digits.bs`'s literal, "expanded from this use of `<+>`" on the `<+>` in `main.bs` and "operator declared here" on the `<+>` of the declaration. A transformer returning `` `{ unit } `` where `I32` is expected gives `E0012` (mismatched types) on `unit` in the literal, with the same trace.

#### An operand of the wrong type in `core`'s arithmetic

`function main() ~> I32 { unit + 1 }` gives `E0012`, ``mismatched types: expected `I32`, found `Unit` ``, labeled on `unit` in `main.bs` (an operand token), "expanded from this use of `+`" on the `+`, and "operator declared here" at `<core>/core.bs:L:C`. Nothing points into `core`'s literal.

#### A transformer by path

```text
// src/helpers.bs
export function join(lhs: TokenSequence, rhs: TokenSequence) ~> TokenSequence {
    `{ #combine($(lhs), $(rhs)) }`
}
// … combine

// src/digits.bs
export precedence Joining above Additive below Multiplicative;
export infix operator <> (Joining, left) = helpers::join;
export infix operator <+> (Joining, left) = Joins::join;

class Joins {
    function join(lhs: TokenSequence, rhs: TokenSequence) ~> TokenSequence { … }
}
```

Both references are valid. Without `export` on `helpers::join`, the reference is `E0067` (a declaration that is not exported). A use of `<>` in a block of `main` during construction requests `helpers`, not `digits`.

#### Endless and exploding expansions

`join` returning `` `{ $(lhs) <> $(rhs) }` `` expands forever: `E0025` (an expression nested too deeply) on the outermost `<>`, ``operator expansions are nested more than 256 levels deep``, note ``expansion: <> → <> → <> → … → <> (257 levels)``. A `twice` returning `` `{ ($(lhs) <> $(rhs)) <> ($(lhs) <> $(rhs)) }` `` doubles the runs at each level and ends with `E0042` (the step budget exceeded) on the run that exhausts the shared budget, long before level 256.

*Amended 2027-01-01 (owner, #495; a consequence of the token charge of [§6](#6-limits)):* `twice` doubles its operands, not its runs: its output tokens, at 100 steps each, exhaust the shared budget (`E0042`) long before level 256. The `join` above grows by four tokens per level and, under the default budget, also ends with `E0042` before level 256; an output of constant size, such as `` `{ 1 <> 2 }` ``, reaches `E0025`.

#### A grammar declaration in injected code (C14)

``comptime { inject(`{ infix operator <+> (Additive, left) = f; }`); }`` is `E0083` (a grammar declaration in generated code), ``operator declarations are not allowed in generated code``, labeled on `infix` in the literal, "these tokens are injected here" on the `inject` call and the site label on `comptime`; the block rolls back. `` `{ export precedence P; }` ``, `` `{ prelude = false; }` `` and `` `{ import core::operator +; }` `` are rejected alike; `` `{ import core::I32; }` `` stays `E0023` (imports in injected code are not supported yet).

#### Not a transformer

`export infix operator <> (Joining, left) = main;` gives `E0084` (not a transformer) on `main`, ``function `main` cannot be the transformer of `<>`: its signature is `() ~> I32`, not `(TokenSequence, TokenSequence) ~> TokenSequence` ``, with "declared here" on `function main`. Every use of `<>` is an error node without a further diagnostic; formatting is unchanged.

## Alternatives

The owner chose among options on #481; the alternatives below are those not chosen, followed by those of the proposed details.

- **The transformer reference** (owner Q1): **(a) a function of the declaring module by its plain name** (the recommendation) would make the operator work without any name resolution and keep go-to-definition local, but sharing a transformer would need a local wrapper; **(c) an exported transformer** would force `core` to export (and so put into the prelude) its transformers, against 0033 §4.
- **Operand groups** (owner Q2): **groups that behave exactly like written parentheses** would forbid `$(lhs)::make()` and an operand as a type; **real parentheses** would show in messages and token texts and change what `$(…)` of an operand means (0031 Alternatives).
- **Capabilities** (owner Q3): **the execution policy, as for blocks** would let a driver's grant change an operator's meaning with the build environment, and expansions could differ between the CLI and an embedding.
- **Limits** (owner Q4): **a new code and a run-count limit** would add a second mechanism next to the step budget; **expansions as levels of the evaluation nesting** (`E0044`, 64) would reject written `+` chains of more than about 63 terms and still allow about 2⁶⁴ runs.
- **Hover** (owner Q5): **the expansion in the hover** would need a token printer and make hover depend on a run the analysis may not have finished; **go-to-definition to the transformer** would skip the declaration that the use names.
- **Dumps** (owner Q6): **expansions in `dump ast`** would grow the snapshot of every program that uses arithmetic; **a new `dump expansions`** needs the token printer as well.
- **Proposed details:**
  - **Resolving the reference against the constructed program:** an operator would not be usable during construction until its module is Finalized, and an injected transformer would be found only to be rejected.
  - **Counting the parser's depth through operand groups:** a written chain close to the limit would parse but not expand, against Q4.
  - **Listing transformer runs as units:** one unit per arithmetic use in every `--comptime` snapshot.

## Consequences

- **Documents changed with this record:** this record, the book's summary, the dated notes of [§14](#14-amendments) in decisions 0011, 0016, 0027, 0028, 0029, 0031, 0032 and 0033, the language design record §19 and the architecture document §3.2 and §8. Development §6.1 follows with task 7.
- **Tasks** (decision 0031 §20):
  - **Task 7, transformers and expansion** (needs tasks 3 and 4): the reference and its checks with `E0084` ([§1](#1-the-transformer-reference), [§2](#2-signature-and-checks)), invisible groups in the token sequences and the parser ([§3](#3-operands-and-invisible-groups)), the expression fragment and expansion during checking ([§4](#4-when-and-where-uses-expand)), runs, limits and requests ([§5](#5-transformer-runs)–[§7](#7-requests-and-cycles)), caching and the detached subtrees ([§8](#8-caching-and-representation)), the insertion site's operator set for injected tokens and `E0083` ([§9](#9-generated-code)), `Provenance::Expanded` and the labels ([§10](#10-provenance), [§11](#11-labels-and-traces)), hover and go-to-definition ([§12](#12-editor)). It tests with transformers that use plain names; bound names come with task 6 (record 0035).
  - **Task 8, `core`'s operators:** the use-site labels of `core`'s expansions and `E0034` for `core`'s output ([§11](#11-labels-and-traces)) become observable with `core`'s transformers.
  - **Manual checks for the milestone validation** (task 13): hover and go-to-definition on an operator use and on an operator import; diagnostics in expanded code with their related information, also into `backseat-core:/core.bs`.
- **Behavior that changes for existing programs:** none that compiles today. Injected tokens are parsed with the insertion site's operator set instead of the core environment, which today has no operators beyond calls and paths, so no injected code that is accepted today changes its meaning.
- **Left to later records:** a diagnostics API for transformers, an expansion dump and qualified operator uses (later milestones); the marker of bound names and negative splices (0035); attributes (0036).
