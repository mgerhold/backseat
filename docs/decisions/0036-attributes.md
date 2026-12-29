# 0036 — Attributes (Milestone 4)

## Status

*Accepted* (approved by the project owner as a whole on 2026-12-29 in the review of PR [#484](https://github.com/mgerhold/backseat/pull/484), with the resolutions of [§21](#21-open-points-for-the-owner) as proposed; drafted 2026-12-29 for [#483](https://github.com/mgerhold/backseat/issues/483)). This is the fifth topic record of [decision 0031](0031-milestone-4-plan.md) ([§19](0031-milestone-4-plan.md#19-topic-records), item 5); its rules are what tasks 9a and 9b of [decision 0031 §20](0031-milestone-4-plan.md#20-task-plan), as split by [decision 0033 §3](0033-core-library-and-prelude.md#3-intrinsic-declarations), implement, and what task 4 (`core`'s intrinsic declarations) writes. Decision 0031, the owner's answers on [#475](https://github.com/mgerhold/backseat/issues/475), [decision 0032](0032-operator-syntax.md) and [decision 0033](0033-core-library-and-prelude.md) (both accepted 2026-12-29) are binding and are not decided again here, except where the owner changed them on #483.

The project owner answered the questions of this record before drafting, in comments on #483 (2026-12-29): "Owner decisions, round 1" holds Q1–Q4, "round 2" Q5–Q7, the comment "Defaults the draft will take" the defaults D1–D17, and "Owner decision, defaults" confirms D1–D17 as a block. The column "Source" in the overview records where each rule comes from:

- "owner (Qn)" is answer Qn on #483; Q1–Q6 follow the recommendations, **Q7 goes against the recommendation**;
- "owner (Dn)" is default Dn as confirmed;
- "owner (K)" is the general rule on contextual keywords of [decision 0032](0032-operator-syntax.md) (#477, round 3): new syntax introduces contextual keywords wherever the grammar allows it, and a word is reserved only when a contextual reading is impossible or ambiguous;
- "0026 §n", "0031 §n", "0033 §n" are rules of those records, restated so that this record is complete;
- "proposed" marks a rule that this record adds where the answers are silent, accepted with the record unless the review changes it; the ones that touch an answer's reading are listed again in [§21](#21-open-points-for-the-owner).

**No new diagnostic code** (owner D-block): every problem of this record is `E0021` (an unexpected token), `E0023` (not supported yet) or an existing code with an extended meaning. Message wordings are initial wordings, as in earlier records; dump spellings are illustrative, as in decision 0026 §14. The spellings of this record are **final** for Milestone 4: they replace the provisional `[[path]]` of decision 0031 and the placeholder `attribute_list` of decision 0033's grammar.

This record amends [decision 0005](0005-milestone-1-grammar.md) (§10: `[[` as a synchronization point), [decision 0008](0008-formatting-rules.md) (attributes), [decision 0020](0020-classes-and-type-values.md) (§2: `[[` in class bodies, the stray-token help), [decision 0022](0022-factories-and-identity.md) (§7, §9: attribute runs in the creation log), [decision 0026](0026-initialization-hooks-and-edit-ownership.md) (§6, §9, §10, §14, §16), [decision 0028](0028-ide-semantic-services.md) (§8, §9: hover and go-to-definition on attributes and their injections), [decision 0031](0031-milestone-4-plan.md) (§13, §17, §20, Grammar), [decision 0033](0033-core-library-and-prelude.md) (§3, §15, Grammar, Examples: the layout of `core`'s attributes, task 9a's needs), the [language design record](../language/language-design-decisions.md) (§18, §25.4) and the [roadmap](../architecture/roadmap.md) (§6, the task note); see [§20](#20-amendments). Each amended document gets a dated note (2026-12-29, *accepted* 2026-12-29) that links this record.

## Context

Decision 0031 plans Milestone 4 and leaves to this record ([§19](0031-milestone-4-plan.md#19-topic-records), item 5):

- the syntax (`[[path]]` provisional) and its position relative to `export`, arguments (`E0023` proposed), several attributes;
- the AST node and its reflection, its provenance;
- the order with registered hooks (amending decision 0026 §6), handler checks, attributes on injected classes, transactions and edit ownership;
- formatting, dumps, document symbols and the TextMate grammar.

Decision 0033 §3 adds two requirements: the syntax must cover `function` as well as `class` declarations (`core` declares its intrinsics with `[[intrinsic::<name>]]`), and its acceptance is needed before task 4 starts.

**Already decided** (restated where needed): an attribute before `class` names a function `(T: Type) ~> Unit` that runs as a "class complete" handler of that class, before the module's registered hooks, reusing the event, transactions and edit ownership of Milestone 3c.2; this amends decision 0026 §6 and decides #350 item 3 (owner Q11 on #475; 0031 §13). Attributes are AST nodes with provenance (owner Q11; design record §18). Conditional compilation, effect attributes and compile-time I/O (#350 items 2 and 4) belong to Milestone 6 (owner Q11). `[` and `]` are one-character tokens that are never combined, and in an expression they are `E0021`; "the attribute brackets keep the rules of record 0036" (0032 §1, §3). `intrinsic::<name>` is a built-in namespace recognized by its first segment that runs no handler, valid only in `core` (`E0080`, an intrinsic declaration outside `core`); `intrinsic` is a reserved module name; failures in `core` are `E0034` (an internal compiler error) (0033 §3). Consecutive `///` lines directly above a declaration, **above its attributes**, are its documentation (0033 §13). `class Name;` is `class Name {}`, and class attributes apply to it (0033 §3). Between tasks 9a and 9b a handler attribute is `E0023`, ``attribute handlers are not supported yet`` (0033 §3).

**What the code has today:** every ASCII symbol character outside the fixed tokens is a one-character `Punct` (`backseat-syntax/src/lexer.rs`); the structural parser (`parser.rs`: `source_file`, `declaration`, `exported`, `class_decl`, the synchronization points of `starts_declaration`) reports `[[derive::tag]] export class Point { … }` as `E0021`, ``expected a declaration, found `[` ``, with the help ``a declaration starts with `function`, `unsafe extern function`, `class` or `comptime` ``. The AST's `Class` and `Function` (`backseat-ast/src/node.rs`) hold no attributes, and `Origin` (`provenance.rs`) knows `Block` and `Hook { registration, class }`. The hook machinery of decision 0026 lives in `backseat-sema/src/hooks.rs` (the event, `run_hook`, the handler-signature check, the hook labels, the unit names and the order of registrations) and `initialization.rs` (the argument checks of `E0074`).

Guiding principle, as in decisions 0005, 0031, 0032 and 0033: **accept the smallest set of programs that runs the reference program and the companion fixtures of Milestone 4, and reject everything else.** Every position that a later milestone may want is parsed now and reported as "not supported yet", so the later milestone only turns errors into valid programs.

## Decision

### Overview

| # | Question | Rule | Source |
| --- | --- | --- | --- |
| 1 | The brackets and the path | two `[` and two `]` tokens, recognized by the parser, trivia allowed between them; the content is a name or a module path; no new keyword | owner (Q1, D1, D4, K) |
| 2 | Several attributes | one attribute per bracket pair, several pairs in a row; the written order is the run order; a comma list is `E0021` | owner (Q2) |
| 3 | Position | before `export`, with doc comments above the attributes; after `export` it is `E0021` with a suggested edit and is still applied | owner (Q3, D14) |
| 4 | Where lists may stand | before every top-level declaration and every field and static function; supported: handler attributes on classes and `intrinsic::` attributes in `core`; other declarations `E0023`; elsewhere `E0021` | owner (Q5, D3, D12) |
| 5 | Arguments | parsed in balanced parentheses, `E0023`, no run | owner (D2) |
| 6 | Parsing and recovery | malformed lists are `E0021`; `[[` is a synchronization point at the top level and in class bodies | owner (D3, D4), proposed (details) |
| 7 | The AST and CST nodes | one node per attribute, an ordered list held by its declaration; the declaration's span starts at the first attribute | owner (D13), proposed (details) |
| 8 | Reflection | none in Milestone 4; with AST values and attribute arguments in Milestone 6 | owner (Q6) |
| 9 | The handler | resolved like the argument of `on_class_complete`, at the class's event; `E0074` extended | owner (D5) |
| 10 | Order and runs | at the class's event: the attributes in written order, then the hook table; each run is a hook run; duplicates run twice | owner (D6, Q7) |
| 11 | Unit names and reports | `<class>::attribute@L:C`; the attribute labels in place of the hook labels | owner (D7) |
| 12 | Provenance, creation log, edit ownership | `Origin::Attribute`; creation-log owner `Attribute(attribute, class)`; fixed order before the hooks; ownership unchanged | owner (D8, D9) |
| 13 | Injected classes and other events | attributes in injected tokens belong to the injected class and run at its event; no attributes on anonymous classes | owner (D10, D11) |
| 14 | Intrinsic attributes | recognized syntactically, no run, never `E0023`; `E0080` outside `core`; `E0034` for misuse inside `core` | owner (D12) |
| 15 | Formatting | each attribute on its own line above the declaration, at its indentation, written `[[path]]` | owner (Q4, D14), proposed (details) |
| 16 | Dumps | `attribute:` lines in `dump ast`; attribute units in `dump bir --comptime` | owner (D13) |
| 17 | Editor | TextMate scopes; hover and go-to-definition on the path as on a callee; no document symbols | owner (D15), proposed (details) |
| 18 | Tasks and interim states | task 9a needs only this record; interim states are `E0023` | owner (D16) |
| 19 | Deferred items | reflection, arguments, other positions, a lint for duplicate attributes | owner (Q6, Q7) |
| 20 | Amendments | decisions 0005, 0008, 0020, 0022, 0026, 0028, 0031, 0033; design record; roadmap | owner (D17) |
| 21 | Open points | cases that no answer names | proposed |
| 22 | Diagnostics | no new code; extended `E0021`, `E0023`, `E0074`, `E0080` and the run codes | owner (D-block) |

### 1. The brackets and the path

- **Two tokens each** (owner Q1): an attribute opens with **two `[` tokens** and closes with **two `]` tokens**, recognized by the **structural parser**. Whitespace and comments may stand between them (`[ [derive::add_fields] ]` and `[/* c */[a]]` are valid). The lexer does not change: decision 0032 §1 stays as it is, and `[` and `]` remain one-character `Punct` tokens that are never combined. A later nested index `a[b[i]]` therefore never meets a `]]` token. The formatter writes `[[path]]` without spaces ([§15](#15-formatting)).
- **The content** (owner D1): a **name** or a **module path**, `add_tag` or `derive::add_tag` (`qualified_name` of the [Grammar](#grammar)). `Self`, a splice `$(…)`, a literal, a keyword or anything else is `E0021`, ``expected an attribute path, found `Self` ``, labeled on that token.
- **In token-sequence literals** (owner D1): an attribute inside a literal (before an injected class, [§13](#13-injected-classes-and-other-events)) has the same form. Its path may carry the hygiene marker where **record 0035** allows a marker on a path (illustrative `[[#add_tag]]`); this record only accepts a bound path in the attribute's position and decides nothing about the marker.
- **No new keyword** (owner D4, K): the brackets are punctuation; `intrinsic` stays an ordinary identifier (reserved only as a module name, 0033 §3), so `function intrinsic() ~> I32 { 0 }` stays valid.

### 2. Several attributes

- **One per pair** (owner Q2): each pair of brackets holds **exactly one attribute**; several attributes are several pairs in a row, normally one per line ([§15](#15-formatting)):

  ```text
  [[derive::add_fields]]
  [[derive::add_tag]]
  export class Point {
      x: I32;
  }
  ```

- **The written order is the run order** (owner Q2; 0031 §13): the attributes of a declaration run top to bottom, left to right ([§10](#10-order-and-runs)).
- **A comma list** (owner Q2): `[[a, b]]` is `E0021`, ``expected `]`, found `,` ``, labeled on the `,`, with the help ``write each attribute in its own brackets: `[[a]]` and `[[b]]` `` (proposed wording). The comma stays free for later arguments; the attribute list is recovered as in [§6](#6-parsing-and-recovery), so neither `a` nor `b` runs.

### 3. Position

- **Before `export`** (owner Q3): the attributes are a prefix of the whole declaration; `export` stays directly before the declaration keyword, as decision 0025 §18 formats it:

  ```text
  /// A point in the plane.
  [[derive::add_fields]]
  export class Point {
      x: I32;
  }
  ```

- **Doc comments above them** (owner Q3, D14; 0033 §13): the consecutive `///` lines directly above the **first attribute** are the declaration's documentation. A `///` comment between two attributes, or between the last attribute and the declaration, is an ordinary comment (no diagnostic), which the formatter keeps on its own line ([§15](#15-formatting)).
- **After `export`** (owner Q3): `export [[derive::add_fields]] class Point { … }` is `E0021`, ``attributes must come before `export` ``, labeled on the attribute list after `export`, with the help ``move `[[derive::add_fields]]` before `export` `` and a structured suggested edit that moves it. For recovery **the attribute is still applied**: the class runs its handler as if it had been written before `export`, so the program has no cascade. With attributes on both sides (`[[a]] export [[b]] class P`), the order is still the written order, `a` before `b`; one diagnostic is reported for the attributes after `export`.
- **Access modifiers** (proposed reading; decision 0020 §2): `public`, `private` and `protected` are `E0023` and skipped, with the member parsed as if they were absent, so an attribute list before or after them belongs to the member; the member's position rule ([§4](#4-where-attribute-lists-may-stand)) applies. No ordering rule is needed while access modifiers are not supported.

### 4. Where attribute lists may stand

The parser accepts attribute lists in every position of the first table (owner Q5); "supported" means that the attribute has its meaning in Milestone 4.

| Position | Example | Result |
| --- | --- | --- |
| before a top-level `class` declaration, also `class Name;` | `[[derive::add_fields]] class Point { … }` | **supported**: the handler runs at the class's event ([§10](#10-order-and-runs)) |
| before a top-level function (`function`, also body-less in `core`) | `[[log::trace]] function f() ~> I32 { 1 }` | `E0023`, ``attributes on functions are not supported yet`` |
| before an extern declaration (`unsafe extern function`) | `[[c::pure]] unsafe extern function putchar(c: I32) ~> I32;` | `E0023`, ``attributes on extern declarations are not supported yet`` |
| before an operator declaration | `[[a]] infix operator <> (Joining, left) = join;` | `E0023`, ``attributes on operator declarations are not supported yet`` |
| before a precedence declaration | `[[a]] precedence Joining above Additive;` | `E0023`, ``attributes on precedence declarations are not supported yet`` |
| before a field | `[[serde::skip]] x: I32;` | `E0023`, ``attributes on fields are not supported yet`` |
| before a static function | `[[a]] function make() ~> I32 { 0 }` in a class | `E0023`, ``attributes on static functions are not supported yet`` |

- **`intrinsic::` attributes** (owner D12; 0033 §3): in `core`, an `intrinsic::` attribute is supported before the declarations that the intrinsic table allows (`class Name;` and functions at the top level); they get no `E0023` in any position ([§14](#14-intrinsic-attributes)).
- **The `E0023`** (owner Q5): labeled on the attribute (from its first `[` to its last `]`), one diagnostic per attribute; the declaration is **parsed as if the attributes were absent**, so it keeps its meaning and its other diagnostics. Effect attributes on extern functions (#350 item 4, Milestone 6) are the planned use of one of these positions.
- **`E0021` positions** (owner Q5, D3): an attribute list is never valid
  - before a **compile-time block** (top level or class body), **`init`**, an **import** or the **prelude directive**: ``expected a declaration after attributes, found `comptime` ``, labeled on that token, with the help ``attributes stand before a function, a class, an operator or precedence declaration, a field or a static function`` (proposed wording); the item that follows is parsed as usual;
  - when **no declaration follows**: at the end of the file or before the `}` that closes a class body, ``expected a declaration after attributes, found the end of the file`` (``… found `}` ``);
  - in **expressions, statements, function bodies, type positions and parameter lists**: `[` there is an unexpected token, as today (0032 §3), for example ``expected an expression, found `[` ``.
- **Other members** (proposed): before a member that is itself not supported in a class (a nested class or an extern declaration, `E0023` by decision 0020 §2), the attribute list is parsed as part of that member and only the member's own `E0023` is reported ([§21](#21-open-points-for-the-owner), point 1).
- **Anonymous class bodies** (proposed): the members of an anonymous class expression follow the member rules of decision 0020 §2, so an attribute list before one of its fields or static functions is the `E0023` of the table; an attribute before the `class` of the expression is in an expression and stays `E0021` ([§13](#13-injected-classes-and-other-events)).
- **In injected tokens** (proposed; decision 0016 §5): injected declarations and members are parsed by the same rules. An `E0023` or `E0021` of an attribute in injected tokens is a syntax error of the injection, which rejects the `inject` call (decision 0016 §5); the handler attribute before an injected **class** is supported ([§13](#13-injected-classes-and-other-events)).

### 5. Arguments

- **Parsed, not supported** (owner D2; 0031 §13): an attribute path may be followed by **parenthesized arguments** in balanced parentheses, `[[derive::tag(1)]]`. They are `E0023`, ``attribute arguments are not supported yet``, labeled on the parentheses. The attribute is otherwise ignored: it does **not run**, and its path is not resolved.
- **Contents** (proposed): the tokens between the parentheses are not parsed further; braces and token-sequence literals inside them are matched as delimiters (decision 0005 §10), so a `]` inside the parentheses does not end the attribute.
- **One diagnostic per attribute** (proposed): an attribute with arguments in a position that is itself `E0023` ([§4](#4-where-attribute-lists-may-stand)) gets only the position's `E0023`.

### 6. Parsing and recovery

- **Malformed lists** (owner D3), all `E0021` with the expected token:
  - `[[]]`: ``expected an attribute path, found `]` ``;
  - a missing `]]`, `[[a class P {}`: ``expected `]`, found `class` ``;
  - two paths, `[[a b]]`: ``expected `]`, found `b` ``;
  - a single `]` at the end, `[[a] class P {}`: ``expected `]`, found `class` ``;
  - a comma list ([§2](#2-several-attributes)).
- **Recovery** (owner D3): after a problem inside an attribute, the parser skips to the next **declaration keyword** or **`[[`** at the declaration level, and the declaration that follows is parsed. The malformed attribute becomes an error node inside that declaration's attribute list (proposed); it is not applied, while the well-formed attributes of the same list keep their meaning. Only the first problem of an attribute list is reported, as for function headers (decision 0005 §10).
- **A synchronization point** (owner D4): **`[` directly followed by `[`** ("directly" meaning the next non-trivia token, as for the shapes of decision 0032 §4) becomes a synchronization point of the structural parser **at the top level and in class bodies**: skipping stray top-level tokens, member recovery in classes (decision 0020 §2) and header recovery there stop before it, so an attribute list after an error is still parsed. A single `[` is no synchronization point and stays a stray token (``expected a declaration, found `[` ``). Like the shapes of decision 0032 §4, `[[` inside an erroneous function header ends the function early (proposed; [§21](#21-open-points-for-the-owner), point 2).
- **The stray-token help** (proposed): the help of a stray top-level token (decision 0020 §2) becomes ``a declaration starts with `function`, `unsafe extern function`, `class`, `comptime` or an attribute `[[…]]` `` (with decision 0032's operator and precedence words where they apply); the class-body help of decision 0020 §2 gains ``, optionally after attributes `[[…]]` `` at its end.
- **Two-token lookahead** suffices; the structural parser needs no backtracking.

### 7. The AST and CST nodes

- **One node per attribute** (owner D13; design record §18): an attribute is an AST node with its **path** (the segments and their spans), its **span** (from the first `[` to the last `]`) and its **provenance** (written, or injected with the origin of the code that injected it, [§12](#12-provenance-the-creation-log-and-edit-ownership)). The arguments of [§5](#5-arguments) are recorded only as their span, for the `E0023`.
- **Held by the declaration** (owner D13): the declaration holds its attributes as an **ordered list** in written order: `Class` and `Function` (task 9a), and the other declarations of [§4](#4-where-attribute-lists-may-stand) (extern declarations, operator and precedence declarations, fields, static functions) where the parser needs the node for their `E0023`, at the implementing task's choice (proposed). Attribute IDs are typed (`AttributeId`, proposed name) and never reused, like other AST IDs (decision 0014 §1).
- **CST** (owner D13): a node **`Attribute`** for each attribute (holding the four bracket tokens, the path and an `AttributeArgs` node if present), placed **inside the declaration's node** before `export`. The declaration's span therefore **starts at its first attribute**; hover's signature as written ([§17](#17-editor)) and the document symbol's range leave the attributes out.
- **Intrinsic attributes** (proposed): the node records whether its path's first segment is `intrinsic`, so later stages tell the built-in namespace from a handler without name resolution ([§14](#14-intrinsic-attributes)).

### 8. Reflection

- **None in Milestone 4** (owner Q6): programs cannot reflect on attributes. No intrinsic asks whether a class carries an attribute, and a hook handler does not see the attributes of `T`. A handler knows it runs because an attribute named it; the reference program needs nothing more (0031 §15). `core`'s intrinsic table (0033 §4) is unchanged.
- **Milestone 6** (owner Q6): reflection on attributes comes with **AST values** and **attribute arguments**, when an attribute's arguments can also be read. The design record's "hooks can inspect attributes" (§18) is planned for then.

### 9. The handler

These rules restate decision 0026 §4 for attributes (owner D5).

- **Resolution**: the attribute's path is resolved like the argument of `on_class_complete`, by **ordinary lookup**: a written or imported function, a module path, or a function that an earlier compile-time block injected. A failed lookup is `E0005` (an undeclared name), `E0066` (a path that names no module or declaration), `E0067` (a declaration that is not exported) or `E0068` (an ambiguous first segment), labeled on the attribute's path; the attribute does not run.
- **When**: at the **class's event**, in the module **as it stands** then, as a block's registration is resolved when the block runs. So a function that an earlier block injected can be named; a name that only a **later** module-level block injects gets the order hint of decision 0016 §8, with the help ``move that block before `Point` ``. The lookup is no request into the handler's module (0026 §4).
- **Rejected handlers**, reported when the attribute is resolved:
  - a **static function** (`[[Point::make]]`): `E0023`, ``paths that are not called are not supported yet`` (decision 0020 §8), as for registrations;
  - an **intrinsic**, an **extern function**, a **class or another type**: **`E0074`, extended** to attributes (a handler that is not `(T: Type) ~> Unit`; the fix is the same): ``the intrinsic `inject` cannot be an attribute handler``, ``the extern function `putchar` cannot be an attribute handler``, ``the attribute `Point` must name a function``, primary label on the attribute's path, ``expected `(T: Type) ~> Unit` ``.
- **Signature**: the handler must be `(T: Type) ~> Unit` (the parameter's name does not matter). It is checked **once, in the analysis of the constructed program**, with `E0074`: ``function `main` cannot be an attribute handler: its signature is `() ~> I32`, not `(T: Type) ~> Unit` ``, primary label on the attribute's path, ``expected `(T: Type) ~> Unit` ``, secondary label on the function's name, "declared here". A **mismatching handler never runs**: its run is *not performed* and reports nothing of its own (0026 §4).
- **Cascades** (0026 §16): an attribute whose path has an error does not run and adds no diagnostic of its own; an attribute with arguments is not resolved ([§5](#5-arguments)).

### 10. Order and runs

- **The event** (0031 §13; amends decision 0026 §6, "What runs"): when a class's event "class complete" is raised (0026 §6), the handlers run in this order:
  1. the class's **attributes, in written order** (top to bottom);
  2. then the registrations of the module's **hook table**, in its order (0026 §5).
- **Each attribute is one run** (owner D6): an **attribute run** is a hook run of decision 0026 §7 whose handler comes from an attribute instead of a registration, and **every rule of decision 0026 for hook runs applies to it** unless this record says otherwise: it calls the handler with the class as `T`; it has its **own transaction** and commits or rolls back **only its own injections**, while the later runs of the event still run; it starts with **fresh step and call-depth budgets** and counts as **one nesting level**; running a handler of another module is a **request** into it (nested construction), and a request that closes a cycle is `E0041` (a cycle), extended with the attribute's unit in the chain; a canceled run rolls back, records no outcome and **reruns from the start**; its capability requests follow the **execution policy** (`E0045`, a capability that is not granted). Its outcomes are those of a hook run (*committed*, *rolled back*, *not performed*), recorded with the class's other construction outcomes.
- **What it sees and may inject** (0026 §8): `T` as the walk left it plus the injections of the runs before it in the same event, attribute runs included; it may inject fields and static functions into `T` only, at the end of the class. A duplicate member is `E0004` (defined more than once), and the run rolls back.
- **Duplicates** (owner Q7, **against the recommendation**): **no diagnostic** in either case.
  - The **same attribute written twice** on one class runs **twice**, as two runs in written order.
  - An attribute whose handler is **also registered as a hook** of the module runs **as both**: as an attribute run first, then as a hook run.
  - Each run is its **own unit**, with its own name ([§11](#11-unit-names-and-reports)): the attribute's unit carries the position of its own path, so two attributes never share a name, and an attribute's unit never collides with a hook's.
  - The second run of a handler that injects a fixed member fails with the ordinary `E0004` of a duplicate member (0026 §8), as two registrations of different handlers that inject the same name would. A lint for duplicate attributes is a deferred item ([§19](#19-deferred-items)).
  - The rule of decision 0026 §3 that the **same handler registered twice** in one module is `E0004` is unchanged: attributes are no registrations.
- **Dependency tracking** (decision 0027): an attribute run is a hook run for dependency tracking; its injections are member edits of `T`, and its dependency record decides which diagnostics it keeps (0027 §4, §9). No amendment of decision 0027 is needed.

### 11. Unit names and reports

- **Unit name** (owner D7): **`<class>::attribute@L:C`**, where `L:C` is the line and column of the **attribute's path** (its first segment): `Point::attribute@1:3` in a single file, `shapes::Point::attribute@1:3` in a project (decision 0025 §10). The name is used in chains, `dump bir --comptime` and dump notes. It is unique: two attributes have different positions, and `attribute` differs from `hook`. For an attribute in injected tokens ([§13](#13-injected-classes-and-other-events)), the position is in the file that holds the literal (proposed), and dump notes name that file as they do for injected members (0026 §14).
- **A failed run** (owner D7; amends decision 0026 §9): one diagnostic per failed attribute run, with
  - the **primary label on the class's name**, ``this class is complete here; the attribute `derive::add_fields` runs for it``;
  - a **secondary label on the attribute**, "written here";
  - then the **call-stack labels** of decision 0010 §8.

  These are the "attribute labels", the hook labels of decision 0026 §9 with the attribute in place of the registration; the label that the same failure has in a block's run becomes a secondary label, as for hooks.
- **Kept diagnostics** (owner D7): a run that fails or is not performed keeps the diagnostics of the code it requested, with the secondary label ``needed when this attribute runs for `Point` `` on the attribute's path (0026 §9).
- **Labels of later diagnostics** (proposed, from D7): the budget and nesting codes (`E0042`, `E0043`, `E0044`) and a denied capability (`E0045`) in an attribute run get the attribute labels; the chain of `E0044` starts at the attribute's unit; the chain of `E0041` names it: ``cycle: derive::comptime@8:1 → module shapes → shapes::Point::attribute@1:3 → module derive``.

### 12. Provenance, the creation log and edit ownership

- **Origin** (owner D8; amends decision 0026 §10): `Provenance::Injected`'s origin gains a third kind, an **attribute run**, given by its **attribute and class**. Representation (the implementing task names the types):

  ```rust
  pub enum Origin {
      /// A compile-time block's run (decision 0014 §1).
      Block(ComptimeBlockId),
      /// A hook run: the registration and the class it ran for.
      Hook { registration: RegistrationId, class: ClassId },
      /// An attribute run: the attribute and the class it ran for.
      Attribute { attribute: AttributeId, class: ClassId },
  }
  ```

- **Labels** (owner D8): a diagnostic about code that an attribute run injected gets "injected here" on the `inject` call and **"injected by this attribute into `Point`"** on the attribute's path, in place of the block's or hook's label.
- **Creation-log owner** (owner D8; amends [decision 0022 §7](0022-factories-and-identity.md#7-the-creation-log)): an attribute run is a unit that owns creations, keyed by **(attribute, class)**: `Attribute(attribute, class)` beside `Block`, `Hook`, `Site`, `Instance` and `Memo`. Its creations follow decision 0022 §7.
- **Fixed order** (owner D8; amends [decision 0022 §9](0022-factories-and-identity.md#9-printing-and-numbering)): an attribute unit is ordered at the **class's closing `}`**, **before the hook units**, in **written order**. For an injected class, the units are ordered at the injecting block's closing `}`, after the block's own unit, then by injection order, then the attribute units in written order, then the hook units by registration order (0026 §10 for hooks).
- **Edit ownership** (owner D9; decision 0026 §12): the run's **own module is the class's module**, where the attribute stands (for an injected class, the module it was injected into). The host's invariant (the target module is the run's own module and not Finalized) is unchanged, and no source form violates it: `inject` in an attribute run inserts only into `T`.

### 13. Injected classes and other events

- **Injected classes** (owner D10; 0031 §13): an attribute in **injected tokens** directly before an injected class (``inject(`{ [[derive::add_tag]] class Gen { a: I32; } }`)`` in a module-level block) is part of that class. The class's event is raised when the injecting block commits (0026 §6), and the attribute runs then, before the hook table.
- **Resolution at the insertion site** (owner D10; decision 0016 §9): the attribute's path is resolved in the module where the class is inserted, like every name in injected code. A literal of another module therefore names the handler by a path that the inserting module can resolve, or by a bound name (record 0035); the note of decision 0026 §11 applies (``these tokens come from module `derive`; injected code is resolved in module `shapes`, where it is inserted``).
- **Generated code** (owner D10): attributes are **not** among the declarations that record 0034 rejects in generated code (operator, precedence-group and prelude declarations, 0031 §10). Record 0034 should state this.
- **No other event** (owner D11): anonymous class expressions take no attributes (`[` in an expression stays `E0021`, 0032 §3) and raise no event (0026 §6). Hooks and attribute runs cannot inject classes (they inject only members into `T`, and nested classes are `E0023`, #343), so no attribute ever runs for a class that a hook injected.

### 14. Intrinsic attributes

- **Recognized syntactically** (owner D12; 0033 §3): an attribute whose path's first segment is `intrinsic` is the built-in namespace in every module. It **runs no handler** and is **never `E0023`** in any position of [§4](#4-where-attribute-lists-may-stand); its path is not resolved as a name.
- **Outside `core`** (owner D12; 0033 §3): `E0080` (an intrinsic declaration outside `core`), ``intrinsic declarations are only allowed in the `core` library``, in **every position the parser accepts** (also before a field, an operator or a precedence declaration), labeled on the attribute's path. The declaration it is attached to declares nothing further (0033 §3).
- **In `core`** (owner D12; 0033 D4): an `intrinsic::` attribute **combined with a handler attribute** on one declaration, an `intrinsic::` attribute on a declaration that the intrinsic table does not allow (a field, an operator declaration, a class with a body), two `intrinsic::` attributes on one declaration, or an `intrinsic::` attribute with arguments is `E0034` (an internal compiler error), like every other failed check of `core`'s intrinsic declarations.

### 15. Formatting

These rules amend decision 0008 (owner Q4).

- **Own line each** (owner Q4): each attribute stands on **its own line** directly above the declaration, at the **declaration's indentation** (column 1 at the top level, one level deeper in a class body), as rustfmt lays out Rust attributes. The declaration's first line (with `export`) follows on the next line. `core`'s intrinsic declarations take **two lines** each:

  ```text
  [[intrinsic::I32]]
  export class I32;
  ```

- **The spelling** (owner Q1): the formatter writes `[[path]]` without spaces: `[ [derive::add_fields] ]` becomes `[[derive::add_fields]]`. Attribute lines are never split for the width (decision 0008 §6); they have no argument list to split.
- **Blank lines** (proposed): no blank line between two attributes or between the last attribute and the declaration (blank lines there are removed); the blank line of decision 0008 §3 between two declarations stands before the first doc comment or attribute of the second.
- **Comments** (owner D14; proposed details):
  - an **own-line comment** between attributes, or between the last attribute and the declaration (`///` included), stays on its own line at the declaration's indentation;
  - a **comment after `]]`** on the attribute's line stays there, after one space, as a trailing comment;
  - a **comment between the brackets** (`[/* c */[a]]`) is in a continuation position, as in a function header (decision 0008 §5): a block comment stays inline with one space on each side, `[ /* c */ [a]]`; a line comment puts the rest on a continuation line one level deeper.
- **Extent and errors** (proposed; decision 0008 §7): a declaration's extent starts at its first leading comment or its first attribute. A diagnostic on an attribute (`E0021`, `E0023`) overlaps the declaration, so the formatter keeps that declaration as written. Declarations with attributes on unsupported positions are therefore kept as written until a later milestone supports them; `core`'s intrinsic declarations and class attributes are formatted.
- **Literal contents** (decision 0008 §4): attributes inside formatted token-sequence contents follow the same rules.

### 16. Dumps

Spellings are illustrative; the implementing tasks choose them and the snapshots are reviewed (owner D13; amends decision 0026 §14).

- **`dump tokens`**: unchanged, `Punct@0..1 "["`.
- **`dump cst`**: the node `Attribute` (and `AttributeArgs`) inside the declaration's node.
- **`dump ast`**:
  - one **`attribute:` line per attribute**, after the declaration's own line and before its members, with the path and the span: `attribute: attr0 derive::add_fields @ 0..22`; an intrinsic attribute as `attribute: attr3 intrinsic::I32 @ …`;
  - **one `attribute:` line per run at the end of its class**, **before the `hook:` lines**, with the unit, the handler and the outcome: `attribute: shapes::Point::attribute@1:3 derive::add_fields committed`;
  - **notes on injected code** name the attribute run: `function: fn4 @ file #2 … injected by shapes::Point::attribute@1:3 at src/derive.bs:2:5`.
- **`dump bir --comptime`**: lists the attribute units with the hook units in the fixed order of [§12](#12-provenance-the-creation-log-and-edit-ownership): `function shapes::Point::attribute@1:3() ~> Unit {`. The handler appears in the section of functions called at compile time (0033 §14).
- **`dump bir`**: attribute-injected static functions are part of the program like other static functions, by the runtime-reachable rule of decision 0033 §14.

### 17. Editor

- **TextMate grammar** (owner D15; task 10): `[[` and `]]` as `punctuation.definition.attribute.backseat`, the path as `entity.name.function.attribute.backseat`, and `meta.attribute.backseat` around both. The grammar matches `[` `[` with optional whitespace between them on a line that starts an attribute (proposed: at the start of a line, after indentation); comments between the brackets are highlighted as comments.
- **Hover and go-to-definition** (owner D15; amends [decision 0028 §8](0028-ide-semantic-services.md#8-hover), [§9](0028-ide-semantic-services.md#9-go-to-definition)): on an attribute's path, **as on a callee**: hover shows the handler's signature, provenance and doc comments, each module segment answers for its module, and go-to-definition leads to the handler's name. A path that does not resolve has no hover. An `intrinsic::` path has no hover and no definition (proposed): it names the compiler's table, not a declaration.
- **Hover on a declaration** (owner D13): the signature as written leaves the attributes out (`class Point`, `export function f() ~> I32`).
- **Provenance in hover** (owner D8; amends decision 0028 §8): a member that an attribute run injected has the provenance line ``injected by `shapes::Point::attribute@1:3` (`derive::add_fields`) `` with a link to the `inject` call, and the class's member list names the same origin.
- **Document symbols** (owner D15): attributes are no document symbols; a declaration's symbol range leaves its attributes out and starts where it starts today (at `export`, or at the declaration's keyword) ([§21](#21-open-points-for-the-owner), point 3).
- **Manual checks** (owner, 2026-12-28): the VS Code checks of highlighting, hover and go-to-definition on attributes are done by the milestone's validation task (0031 §20, task 13).

### 18. Tasks and interim states

These rules amend decision 0031 §20 and decision 0033 §3 (owner D16).

- **Task 1 has no attribute work** (owner Q1, D16): attributes need no lexer change, so tokenization keeps `[` and `]` as they are. The words "`[[` as decided" of task 1 in decision 0031 §20 are struck.
- **Task 9a, attribute syntax: needs only this record** (owner D16; the dependency on task 1 is dropped, since attributes use no operator runs and no new token). It can start at once, and through it **task 4** (which still needs 9a, 0033 §3) can start once 9a has landed. Its scope: attribute lists in every position of [§4](#4-where-attribute-lists-may-stand) with their `E0021` and `E0023` diagnostics, arguments ([§5](#5-arguments)), recovery and the synchronization point ([§6](#6-parsing-and-recovery)), the AST and CST nodes ([§7](#7-the-ast-and-cst-nodes)), the `export` rule ([§3](#3-position)), formatting ([§15](#15-formatting)), the `attribute:` lines of `dump ast` for written attributes ([§16](#16-dumps)), and the document-symbol range ([§17](#17-editor)).
- **Positions of later declarations** (proposed; split only along real dependencies): attribute lists before operator and precedence declarations are added by **whichever of tasks 3 and 9a lands second**, and before `class Name;` and body-less functions by task 4, each with the rules of this record.
- **Task 9b, class handlers: needs 9a**: resolution and checks of the handler ([§9](#9-the-handler)), the runs and their order ([§10](#10-order-and-runs)), unit names and reports ([§11](#11-unit-names-and-reports)), provenance, the creation log ([§12](#12-provenance-the-creation-log-and-edit-ownership)), injected classes ([§13](#13-injected-classes-and-other-events)), the run lines of `dump ast` and `dump bir --comptime` ([§16](#16-dumps)), hover and go-to-definition ([§17](#17-editor)).
- **Task 4** (0033 §3): `intrinsic::` attributes in `core`, `E0080` in every accepted position and the `E0034` checks of [§14](#14-intrinsic-attributes).
- **Task 10** (0031 §20): the TextMate scopes of [§17](#17-editor).
- **Task 11** (the reference program) needs 9b.
- **Interim states** (owner D16; 0033 §3; owner rule on interim states): between 9a and 9b, a handler attribute on a class is `E0023`, ``attribute handlers are not supported yet``, labeled on the attribute; between 9a and 4, an `intrinsic::` attribute is `E0023`, ``intrinsic attributes are not supported yet`` (proposed message), since `E0080` is task 4's. Each is listed by the PR of the task that introduces it.

### 19. Deferred items

- **Reflection on attributes** (owner Q6): Milestone 6, with AST values.
- **Attribute arguments** (owner D2): `E0023` until Milestone 6, together with reflection.
- **Attributes on functions, extern declarations, operator and precedence declarations, fields and static functions** (owner Q5): `E0023` until a later milestone gives them a meaning (effect attributes on extern functions, #350 item 4, in Milestone 6).
- **Conditional compilation and effect attributes** (owner Q11 on #475): Milestone 6.
- **A lint for a duplicate attribute** (owner Q7; owner note: "maybe later a lint for the linter"): a warning for the same attribute written twice, or an attribute whose handler is also registered as a hook. No lint exists in Milestone 4.

### 20. Amendments

Each amended document gets a dated note (2026-12-29, by this record, *accepted* 2026-12-29) that links the section of this record:

- **[Decision 0005](0005-milestone-1-grammar.md)** §10: `[[` is a synchronization point of the structural parser at the top level and in class bodies; the stray-token help names attributes ([§6](#6-parsing-and-recovery)).
- **[Decision 0008](0008-formatting-rules.md):** each attribute on its own line above the declaration, written `[[path]]`; blank lines and comments; the extent starts at the first attribute ([§15](#15-formatting)).
- **[Decision 0020](0020-classes-and-type-values.md)** §2: attribute lists before fields and static functions (`E0023`), `[[` in member recovery, the class-body help ([§4](#4-where-attribute-lists-may-stand), [§6](#6-parsing-and-recovery)).
- **[Decision 0022](0022-factories-and-identity.md)** §7: an attribute run owns creations, keyed by (attribute, class); §9: attribute units are ordered at the class's closing `}` before the hook units ([§12](#12-provenance-the-creation-log-and-edit-ownership)).
- **[Decision 0026](0026-initialization-hooks-and-edit-ownership.md)** §6: what runs at the event; §9: unit names and labels of attribute runs; §10: `Origin::Attribute`, the creation-log owner and the fixed order; §14: the dumps; §16: `E0074` and the run codes extended ([§9](#9-the-handler)–[§12](#12-provenance-the-creation-log-and-edit-ownership), [§16](#16-dumps)).
- **[Decision 0028](0028-ide-semantic-services.md)** §8, §9: hover and go-to-definition on attribute paths; the provenance line of attribute-injected members ([§17](#17-editor)).
- **[Decision 0031](0031-milestone-4-plan.md)** §13: the attribute rules are decided, the spelling is final; §17: no new code, `E0074` extended; §20: task 1 has no attribute work, task 9a needs only this record, task 11 needs 9b; Grammar: replaced by this record's for attributes ([§1](#1-the-brackets-and-the-path)–[§18](#18-tasks-and-interim-states), [Grammar](#grammar)).
- **[Decision 0033](0033-core-library-and-prelude.md)** §3: task 9a no longer needs task 1; §15 and the examples: `core`'s attributes stand on their own lines (the examples' one-line form `[[intrinsic::I32]] export class I32;` is read as two lines); Grammar: `attribute_list` is `{ attribute }` of this record ([§15](#15-formatting), [§18](#18-tasks-and-interim-states), [Grammar](#grammar)).
- **[Language design record](../language/language-design-decisions.md)** §18: the attribute syntax and its Milestone 4 scope are decided; reflection on attributes comes in Milestone 6. §25.4 (#350 item 3): decided by this record.
- **[Roadmap](../architecture/roadmap.md)** §6, Tasks: attributes no longer need tokenization; their syntax part comes before mounting `core`.
- **Development §6.1** lists the extended meanings of `E0021`, `E0023`, `E0074` and `E0080` when the implementing tasks add them, as for decisions 0032 and 0033; no note now.

Decision 0032 needs no amendment: its §1 stays as it is (owner Q1), and its §3 already leaves the brackets to this record, which keeps `[` in expressions `E0021`.

### 21. Open points for the owner

The answers cover the questions; these points are cases that no answer names, or readings of an answer that the owner should confirm. The record proposes a resolution for each and is written with it. The owner accepted every resolution as proposed (2026-12-29, review of PR #484).

1. **Attributes before members that are not supported** (Q5 names fields and static functions). Proposed: before a nested class, an extern declaration in a class or an access-modified member, the attribute list is parsed as part of the member and only the member's own `E0023` is reported ([§4](#4-where-attribute-lists-may-stand)); before a class-level compile-time block it is `E0021`, as at the top level. Alternative: an additional `E0023` for the attribute.
2. **`[[` in an erroneous function header** (D4 names the top level and class bodies). Proposed: like decision 0032's declaration shapes, `[[` ends an erroneous header early, so the attribute list of the next declaration is parsed ([§6](#6-parsing-and-recovery)). Alternative: header recovery ignores `[[`, which keeps `[[` free in types for a later array syntax but swallows the next declaration's attributes after a header error.
3. **The document-symbol range** (D15: "starts at its keyword as today"). Today a symbol's range is the whole declaration node, which starts at `export` when present. Proposed: the range leaves the attributes out and otherwise stays as today, starting at `export` or the keyword ([§17](#17-editor)). Alternative: start at the declaration keyword even after `export`.
4. **Intrinsic attributes between tasks 9a and 4** (D16 names only handler attributes). Proposed: `E0023`, ``intrinsic attributes are not supported yet``, since no `core` exists before task 4 ([§18](#18-tasks-and-interim-states)).
5. **Attributes before operator and precedence declarations** (Q5 with D16's order). Proposed: added by whichever of tasks 3 and 9a lands second ([§18](#18-tasks-and-interim-states)), so 9a does not wait for task 3.

### 22. Diagnostics

**No new code** (owner D-block). The extended meanings below; the stage, the primary label and the meaning are what this record decides.

| Code | Stage | Problem | Message | Primary label | Secondary label, note, help | Example |
| --- | --- | --- | --- | --- | --- | --- |
| `E0021` | syntax | attributes after `export`; a comma list; a malformed attribute; a list with no declaration after it or before a compile-time block, `init`, an import or the directive (extended) | ``attributes must come before `export` ``; ``expected `]`, found `,` ``; ``expected an attribute path, found `]` ``; ``expected a declaration after attributes, found `comptime` `` | the attribute list; the token found | help ``move `[[a]]` before `export` `` with a suggested edit; help ``write each attribute in its own brackets: `[[a]]` and `[[b]]` ``; help ``attributes stand before a function, a class, an operator or precedence declaration, a field or a static function`` | `export [[a]] class P {}` |
| `E0021` | syntax | a stray top-level or member token (help extended) | as today | as today | help names ``an attribute `[[…]]` `` | `42` at the top level |
| `E0023` | syntax | attributes on functions, extern declarations, operator and precedence declarations, fields and static functions; attribute arguments (extended) | ``attributes on functions are not supported yet`` (and the other positions); ``attribute arguments are not supported yet`` | the attribute; the parentheses | — | `[[log::trace]] function f() ~> I32 { 1 }` |
| `E0023` | semantic | a static function as a handler (extended); interim: handler attributes before task 9b, intrinsic attributes before task 4 | ``paths that are not called are not supported yet``; ``attribute handlers are not supported yet``; ``intrinsic attributes are not supported yet`` | the path; the attribute | — | `[[Point::make]] class Q {}` |
| `E0074` | semantic: at the class's event (the handler's kind); analysis of the constructed program (the signature) | an attribute whose handler is not `(T: Type) ~> Unit` (extended) | ``function `main` cannot be an attribute handler: its signature is `() ~> I32`, not `(T: Type) ~> Unit` ``; ``the intrinsic `inject` cannot be an attribute handler``; ``the extern function `putchar` cannot be an attribute handler``; ``the attribute `Point` must name a function`` | the attribute's path: ``expected `(T: Type) ~> Unit` `` | the function's name: "declared here" | `[[main]] class P {}` |
| `E0005`, `E0066`, `E0067`, `E0068` | semantic, at the class's event | the attribute's path does not resolve (new position, meanings unchanged) | as today | the attribute's path | for a name a later block injects, help ``move that block before `Point` `` | `[[derive::nope]] class P {}` |
| `E0004`, `E0041`–`E0045` and every failure of a run | semantic, evaluation and injection | a failed attribute run (labels extended) | as today | the class's name: ``this class is complete here; the attribute `derive::add_fields` runs for it`` | the attribute: "written here"; the call-stack labels; ``needed when this attribute runs for `Point` `` on kept diagnostics; "injected by this attribute into `Point`" | a handler that injects a member `T` has |
| `E0080` | semantic, name resolution | an `intrinsic::` attribute outside `core`, now in every accepted position (extended) | as decision 0033 | the attribute's path | as decision 0033 | `[[intrinsic::I32]] x: I32;` in a class |
| `E0034` | semantic | in `core`: an `intrinsic::` attribute with a handler attribute, on a declaration the table does not allow, twice, or with arguments (extended) | internal compiler error | — | — | — |

- **Not diagnosed** (owner Q7): the same attribute twice on one class, and an attribute whose handler is also a registered hook.
- **Cascades** (proposed): an attribute with an error in its path or arguments does not run; an attribute after `export` is applied; a malformed attribute is not applied, while the rest of its list is; a declaration with an attribute in an unsupported position keeps its meaning.

### Grammar

Changes to the grammar of decisions 0020, 0025, 0026, 0031, 0032 and 0033; `{ attribute }` replaces decision 0033's `attribute_list`, and `attribute` replaces decision 0031's illustrative `"[[" , qualified_name , "]]"`:

```ebnf
(* Structural grammar: stage 1 *)
declaration     = { attribute } , [ "export" ] , ( function_decl | intrinsic_function
                                                 | extern_decl | class_decl
                                                 | operator_decl | precedence_decl )
                | comptime_block ;
member          = { attribute } , ( field | function_decl )
                | comptime_block ;
attribute       = "[" , "[" , qualified_name , [ attribute_args ] , "]" , "]" ;
                                     (* four one-character tokens; trivia allowed between them *)
attribute_args  = "(" , argument_group , ")" ;     (* balanced; E0023 *)
qualified_name  = IDENT , { "::" , IDENT } ;       (* in a literal, a marker as record 0035 allows *)
```

- **Keywords:** none new (owner D4, K); `intrinsic` is an identifier.
- **Synchronization:** `[` followed by `[` at the top level and in class bodies ([§6](#6-parsing-and-recovery)).
- **Constraints the grammar admits and later checks reject:** attributes on declarations other than classes and `core`'s intrinsic declarations (`E0023`), attribute arguments (`E0023`), handlers that are not functions `(T: Type) ~> Unit` (`E0074`, `E0023` for static functions), `intrinsic::` outside `core` (`E0080`) and its misuse in `core` (`E0034`). The grammar rejects attributes after `export`, comma lists and attributes before compile-time blocks, `init`, imports and the directive (`E0021`).

### Examples

#### The reference program's attribute

```text
// src/shapes.bs
[[derive::add_fields]]
export class Point {
    x: I32;
    y: I32;

    comptime {
        inject(`{ function sum() ~> I32 { $(field_count(Self)) + 1 } }`);
    }
}
```

When `Point` is complete (after its block), the attribute runs `derive::add_fields` as the unit `shapes::Point::attribute@1:3`, before any hook of `shapes`. `dump ast` shows, for `Point`:

```text
  class: class0 "Point" export @ 0..…
    attribute: attr0 derive::add_fields @ 0..22
    field: field0 "x" @ …
    field: field1 "y" @ …
    …
    function: fn4 @ file #2 … injected by shapes::Point::attribute@1:3 at src/derive.bs:2:5
    attribute: shapes::Point::attribute@1:3 derive::add_fields committed
```

#### Order with hooks and duplicates

```text
init {
    on_class_complete(add_tag);
}

[[add_fields]]
[[add_tag]]
class Point {
    x: I32;
}
```

With `add_fields` and `add_tag` declared in the same file as in `derive.bs`, at `Point`'s event the runs are `Point::attribute@5:3` (`add_fields`), `Point::attribute@6:3` (`add_tag`) and `Point::hook@2:5` (`add_tag`), in this order; no diagnostic is reported for `add_tag` running twice (owner Q7). If `add_tag` injects `tag: I32;`, the hook run fails with `E0004` (``field `tag` is declared more than once``), primary label on `Point` with ``this class is complete here; the hook `add_tag` runs for it``, and rolls back only its own injection.

#### `core`'s intrinsic declarations

As the formatter writes them (amending the one-line form of decision 0033's examples):

```text
/// A 32-bit signed integer in two's complement.
[[intrinsic::I32]]
export class I32;

[[intrinsic::read_env]]
export function read_env(name: TokenSequence) ~> I32;

[[intrinsic::Memoize]]
export function Memoize;
```

#### Rejected and unsupported forms

```text
export [[derive::add_tag]] class A { }      // E0021 at 1:8: attributes must come before `export`; still applied
[[derive::add_tag, derive::add_fields]]     // E0021 at 2:18: expected `]`, found `,`
class B { }
[[log::trace]]                              // E0023 at 4:1: attributes on functions are not supported yet
function f() ~> I32 { 1 }
[[derive::tag(1)]]                          // E0023 at 6:14: attribute arguments are not supported yet
class C { }
[[derive::add_tag]]                         // E0021 at 9:1: expected a declaration after attributes, found `comptime`
comptime { }
class D {
    [[serde::skip]]                         // E0023 at 11:5: attributes on fields are not supported yet
    x: I32;
}
[[main]]                                    // E0074 at 14:3: function `main` cannot be an attribute handler: …
class E { }
```

## Alternatives

The owner chose among options on #483; the alternatives below are those not chosen, followed by those of the proposed details.

- **`[[` as one token** (owner Q1): simplest for the parser, but amends decision 0032 §1, and a later nested index `a[b[i]]` would lex `]]` as one token, the problem of `>>` in C++ and Java generics. **Adjacent brackets only** (`[ [` an error): one more check and message for no gain while `[ [` has no other meaning.
- **Comma lists** (owner Q2): **both forms**, as in C++, give two spellings of one thing; **only a comma list** needs a line-breaking rule and nests later arguments inside the commas.
- **After `export`** (owner Q3): attributes would stick to the keyword, but every example written so far puts them first, and Rust's `#[…] pub fn` and the doc comment above both read as a prefix of the whole declaration. **Both positions**: two spellings in source.
- **On the declaration's line** (owner Q4): compact for `core`, but a width-dependent layout; **as written**: no canonical form, against decision 0008's aim of one layout.
- **Only before `class` and `function`** (owner Q5): a smaller task 9a, but members and extern functions would get a misleading ``expected a declaration`` until a later milestone. **Attributes on blocks and `init` as `E0023`**: no use case is known.
- **`has_attribute(T, handler)` or an attribute-index family** (owner Q6): marker attributes would still need a no-op handler, and arguments, the part worth reflecting, do not exist yet.
- **A duplicate attribute as `E0004`, or both cases as errors** (owner Q7; the recommendation was `E0004` for the same attribute twice and both runs for an attribute that is also a hook): the owner prefers no rule now, with a lint later; making the attribute-and-hook case an error would also couple a class's attributes to its module's `init`.
- **A new code for attribute handlers** (D5): the fix is the same as for a registration's handler, so `E0074` is extended, following the rule of one code per kind of fix (development §6.1).
- **Proposed details:**
  - **A malformed attribute that drops the whole list:** would turn one typo into the loss of every handler of the class; the well-formed attributes keep their meaning instead.
  - **Formatting declarations with unsupported attributes:** the formatter keeps every declaration with a syntax diagnostic as written (decision 0008 §7); an exception for `E0023` would be a new rule for no user.
  - **The unit name with the attribute's `[`:** the path's position is what the user reads as the attribute, and it matches the hook name's position of the registration's call.

## Consequences

- **Documents changed with this record:** this record, the book's summary, the dated notes of [§20](#20-amendments) in decisions 0005, 0008, 0020, 0022, 0026, 0028, 0031 and 0033, the language design record §18 and §25.4, and the roadmap §6. Development §6.1 follows with the implementing tasks.
- **Tasks** ([§18](#18-tasks-and-interim-states)): task 9a can start once this record is accepted, without waiting for task 1; task 4 starts after 9a; task 9b after 9a; task 11 needs 9b.
- **Behavior that changes for existing programs:** none compiles differently. `[[…]]` before a declaration, today `E0021` (``expected a declaration, found `[` ``), becomes valid before classes and `E0023` or `E0021` elsewhere; the stray-token help names attributes. Snapshots and fixtures with a stray `[` at the declaration level (none among the `.bs` files of the repository outside diagnostic comments, #483 research) are reviewed as behavior changes.
- **Left to other records:** the marker on an attribute's path (0035); the statement that attributes are allowed in generated code (0034); reflection, arguments, other positions and a duplicate-attribute lint (later milestones).
