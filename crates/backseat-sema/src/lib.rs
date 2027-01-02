//! Semantic analysis of Backseat programs: the revision-aware semantic
//! database, its queries, name resolution, type checking, entry-point
//! validation, BIR construction, compile-time evaluation and the
//! construction of the program by compile-time blocks.
//!
//! This crate implements the Milestone 1 skeleton of Decision 4
//! (architecture document §6) for a single source file, extended by the
//! compile-time evaluation of Milestone 2 and, for Milestone 3a, by
//! compile-time blocks, the unit type and expression statements (decision
//! 0013-compile-time-blocks), the construction of the program in AST
//! transactions (decision 0014-transactions-and-compile-time-blocks), the
//! capability gate (decision 0015-capability-gate) and token sequences
//! with `inject` (decision 0016-token-sequences-and-inject), and, for
//! Milestone 3a.1, by function parameters, extern declarations and unsafe
//! contexts (decision 0017-first-output-slice, §2–§7; see
//! [Extern functions](#extern-functions)).
//!
//! # Database
//!
//! A [`Database`] owns its **input**, the source text of one file, its
//! [`Ast`](backseat_ast::Ast) (produced from the text by
//! [`backseat_ast::lower`]) and the syntax diagnostics of parsing the text
//! (`backseat_syntax::Parse::diagnostics`: lexical, structural and expression
//! diagnostics), together with a [`Revision`]. The text is part of the input
//! so that diagnostic messages can quote source code exactly as written
//! (`` `0x2A()` of type `I32` is not callable``), via the spans of the AST's
//! provenance. The syntax diagnostics are part of it so that the database
//! knows whether the file is free of errors: it reports them together with
//! the semantic diagnostics, and it builds BIR only for a file without any
//! error. [`Database::new`] and [`Database::set_input`] take the three parts
//! of the input as separate arguments. Semantic information is never stored
//! in the AST (architecture document §3.2); the database derives it from the
//! input and keeps it separately, keyed by node IDs. The fourth part of the
//! input is the [`ExecutionPolicy`] of compile-time evaluations (decision
//! record 0011-execution-policy, §2): [`Database::new`] uses the default
//! policy, and [`Database::set_execution_policy`] replaces it. The fifth
//! part is the **environment** that the intrinsic `read_env` reads, an
//! [`Environment`] provider (decision 0015-capability-gate, §6):
//! [`Database::new`] uses an empty environment, and
//! [`Database::set_environment`] replaces it (see
//! [Capability gate](#capability-gate)).
//!
//! **Projects** (decision 0025-modules-imports-and-the-scheduler, §11):
//! the input is a whole [`Project`], its name, the span of its
//! `project <name>;` declaration and the diagnostics of `project.bs`, and
//! for each module ([`ProjectModule`]) its path, its file, its text and its
//! syntax diagnostics, together with one store that holds a root per module
//! (`backseat_ast::lower_project`). [`Database::from_project`] builds a
//! database from it, and [`Database::set_project`] replaces it as a whole.
//! A single file is a project of one module with the empty path
//! ([`Project::single_file`]), which [`Database::new`] and
//! [`Database::set_input`] build, so every name stays unqualified. The
//! syntax diagnostics are those of `project.bs` first, then those of the
//! modules in module-path order.
//!
//! - **Input changes:** [`Database::set_input`], [`Database::set_project`],
//!   [`Database::set_execution_policy`], [`Database::set_environment`] and
//!   [`Database::set_frontend`] (the tool that runs the analysis, which
//!   chooses the note of `E0045`, decision 0028-ide-semantic-services, §7)
//!   replace the input, increment the revision and discard *all* derived
//!   results, the read log of the environment included. No result survives
//!   an input change (architecture document §6, §9); dependency tracking
//!   applies within one input revision only (decision
//!   0027-dependency-tracking-and-invalidation, §11).
//! - **Memoization:** within a revision, the scope of the file (its declared
//!   functions), the types of all expressions, the entry-point diagnostics,
//!   the semantic and all diagnostics, the result of each compile-time
//!   evaluation, the BIR of each function and the BIR program are computed on
//!   first use and memoized; the other queries are cheap lookups on top of
//!   the scope and are recomputed on each call. While the compile-time
//!   blocks run, results are memoized in one analysis of the construction,
//!   each with the keys it read, and an event discards only the results
//!   that read a key it changes (see
//!   [Compile-time blocks](#compile-time-blocks)). Queries take `&self`; only
//!   input changes need `&mut self`, so the database is not `Send`: the BIR
//!   of each function is shared through an [`Rc`](std::rc::Rc) (decision
//!   record 0010-interpreter-and-host-interface, §4). How results are stored
//!   is private to the database, so it can change (finer invalidation, Salsa,
//!   architecture document §9) without changing the query interface.
//! - **Queries vs. actions:** queries are pure functions of the input, and
//!   compile-time evaluations are memoized queries too (decision record
//!   0010-interpreter-and-host-interface, §5). Running the compile-time
//!   blocks is the one **action**, "construct the program" (decision
//!   0014-transactions-and-compile-time-blocks, §3): it runs once per
//!   revision, before ordinary analysis, and is never memoized as a query
//!   or replayed (see [Compile-time blocks](#compile-time-blocks)).
//!
//! # Queries
//!
//! - [`Database::program`]: the program constructed by the compile-time
//!   blocks.
//! - [`Database::block_outcomes`]: the [`BlockOutcome`] of every
//!   compile-time block.
//! - [`Database::hook_table`]: the [`Registration`]s of a module, those of
//!   its initialization first, then those of its committed module-level
//!   blocks.
//! - [`Database::hook_outcomes`]: the [`HookOutcome`] of every hook run and
//!   every attribute run, in the order the runs finished.
//! - [`Database::declared_functions`]: the functions the file declares.
//! - [`Database::lookup`]: what a name denotes in the namespace of the
//!   entry module (`main`, or the single file).
//! - [`Database::lookup_in`]: what a name denotes in the namespace of a
//!   module, its imports included.
//! - [`Database::entry_function`]: the entry point, `function main` of
//!   `src/main.bs` (or of the single file).
//! - [`Database::project`]: the project of the input.
//! - [`Database::resolve_name`]: the value a name expression of a body
//!   refers to, a compile-time-only binding of the body included.
//! - [`Database::resolve_type`]: the [`Type`] a type expression denotes.
//! - [`Database::function_signature`]: a function's [`FunctionSignature`].
//! - [`Database::function_of`]: the function with a BIR function ID, for
//!   naming the frames of an [`EvaluationError`].
//! - [`Database::extern_function_of`]: the extern function with a BIR
//!   function ID.
//! - [`Database::declaration_of`]: the function or extern function with a
//!   BIR function ID, for naming either.
//! - [`Database::type_of`]: the [`Type`] of an expression in a body.
//! - [`Database::token_sequence`]: the token-sequence literal that a
//!   [`TokenSequenceHandle`] refers to.
//! - [`Database::entry_point_diagnostics`]: the diagnostics of entry-point
//!   validation.
//! - [`Database::semantic_diagnostics`]: the semantic diagnostics of the
//!   file.
//! - [`Database::diagnostics`]: all diagnostics of the file, syntax and
//!   semantic, merged in source order.
//! - [`Database::has_errors`]: whether the file has any error.
//! - [`Database::function_bir`]: the checked BIR of one function without
//!   errors of its own.
//! - [`Database::bir`]: the checked BIR program of an error-free file.
//! - [`Database::comptime_value`]: the value of a compile-time evaluation.
//! - [`Database::evaluation_units`]: the compile-time evaluation units of the
//!   file, for debugging.
//! - [`Database::interpret`]: the result of running a function with the
//!   interpreter, for differential tests.
//! - [`Database::execution_policy`]: the execution policy of compile-time
//!   evaluations, part of the input.
//! - The queries of the IDE services (see [IDE queries](#ide-queries)):
//!   [`Database::name_at`], [`Database::symbol_of`],
//!   [`Database::symbol_module`], [`Database::module_file`],
//!   [`Database::symbol_name`], [`Database::symbol_owner`],
//!   [`Database::is_static_function`], [`Database::symbol_signature`],
//!   [`Database::symbol_origin`], [`Database::symbol_location`] and
//!   [`Database::class_members`].
//!
//! Every query that reads the program can run the compile-time blocks first,
//! so all of them except [`Database::execution_policy`],
//! [`Database::module_file`] and the accessors of
//! the input ([`Database::ast`], [`Database::source_text`],
//! [`Database::syntax_diagnostics`], [`Database::revision`]) return
//! `Result<_, Canceled>` (decision 0014-transactions-and-compile-time-blocks,
//! §6); see [Cancellation](#cancellation).
//!
//! # IDE queries
//!
//! Hover and go-to-definition of the language server (decision
//! 0028-ide-semantic-services, §8, §9, §11) are answered from the
//! **constructed program**, so a class has its injected members:
//!
//! - **From a position to a name** ([`Database::name_at`], [`NameAt`],
//!   [`NameNode`]): the name written in a file at a byte offset, also at its
//!   end: the name of a declaration (function, static function, extern
//!   function, class, field, parameter, compile-time binding), a name in a
//!   body, a compile-time block or an initialization, a type name, the name
//!   after `::` of a path, or a segment of an import. Keywords, literals and
//!   punctuation are no names, and neither is anything inside a
//!   token-sequence literal, its splices included (owner D11), except the
//!   names of its marked paths, each segment on its own
//!   ([`NameNode::MarkedSegment`], decision 0035-hygiene-bound-names, §9),
//!   nor injected code, which has no text of its own.
//! - **Definitions** ([`Database::symbol_of`], [`Symbol`]): what a name
//!   denotes, as the analysis resolved it: a declaration (through an import,
//!   the exporting module's), a static function named by a path, the module
//!   that a segment of a module-qualified path or an import names, or a
//!   built-in type or intrinsic. Names in an initialization resolve as its
//!   checks resolve them. An unresolved or erroneous name, the import of a
//!   class member and the name after `::` of a path whose left side is known
//!   only per call denote nothing. A name of a marked path denotes what it
//!   names as the check of the literal's body resolved it, also a
//!   parameter, binding, module or precedence group that cannot be bound
//!   (`E0086`, a marker on something that cannot be bound); an unresolved
//!   one denotes nothing.
//! - **Modules** ([`Database::symbol_module`], [`Database::module_file`]):
//!   the module of a declaration (for injected code the module it was
//!   inserted into; none in a single file) and the file of a module (none for
//!   a directory only).
//! - **Names** ([`Database::symbol_name`], [`Database::symbol_owner`],
//!   [`Database::is_static_function`]): a declaration by its path in a
//!   project (`shapes::Point::fields`), by its plain name in a single file;
//!   the class of a field or static function, the function of a parameter or
//!   binding.
//! - **Signatures** ([`Database::symbol_signature`]): the declaration as
//!   written without its body, `export function count() ~> I32`, `x: I32`,
//!   `unsafe extern function putchar(c: I32) ~> I32`, `export class Point`,
//!   `comptime let n: I32` (the type of the initializer, left out if it has
//!   no name), `module shapes`, a built-in type by its name and an intrinsic
//!   as a function, `function inject(tokens: TokenSequence) ~> Unit`; a type
//!   position that compile-time evaluation fixes is printed by its type's
//!   name, a path as written.
//! - **Origins** ([`Database::symbol_origin`], [`Injection`]): for an
//!   injected declaration or member, the unit that injected it
//!   (`shapes::comptime@5:1`, `shapes::Point::hook@7:5`), the handler of a
//!   hook run by its path, the `inject` call, its name's tokens and the
//!   splice through which the name came.
//! - **Locations** ([`Database::symbol_location`]): the name of a written
//!   declaration; for an injected one the splice that produced the name, else
//!   the name's tokens in the literal, else the `inject` call; the start of a
//!   module's file; none for a built-in name.
//! - **Members** ([`Database::class_members`]): the fields and static
//!   functions of a class in member order, injected ones included.
//!
//! # Name resolution
//!
//! The file has a single namespace (decision 0005-milestone-1-grammar, §5). A
//! name is looked up first among the functions and extern functions of the
//! file (decision 0017-first-output-slice, §6) and its declared classes
//! (decision 0020-classes-and-type-values, §1), then in the prelude (see [The core library and the prelude](#the-core-library-and-the-prelude)). The functions are collected before any name is resolved,
//! so a call may precede the callee's definition. There is no overloading:
//! the first declaration of a name declares it, later ones are duplicates,
//! and a name always resolves to the first declaration, a function or an
//! extern function (whose duplicates' signatures and bodies are still
//! resolved). A function without a name (from erroneous source) declares
//! nothing, but its signature and body are still resolved.
//!
//! **Signatures** (decision 0017-first-output-slice, §2): the type of each
//! parameter and the return type are resolved in the file's namespace, so
//! an unknown name is `E0006` and a name that is not a type `E0007`.
//! Parameter names are not visible in types: in `function f(I32: Type) ~>
//! I32`, the return type is the built-in type. Two parameters of one function
//! with the same name are `E0004` at the later one; a parameter with the
//! name of its function is no duplicate. [`Database::function_signature`]
//! returns the parameter types and the return type, with [`Type::Error`]
//! for each erroneous one.
//!
//! **Body scopes** (decision 0009-compile-time-expressions, §6, extended by
//! decision 0017-first-output-slice, §2): the parameters of a function
//! ([`Definition::Param`]) are visible in its whole body, and a `comptime
//! let` statement introduces a compile-time-only binding
//! ([`Definition::Binding`]), visible from the statement after it to the
//! end of the body, that is, in the following statements and the tail
//! expression; its own initializer does not see it, and neither parameters
//! nor bindings are visible in other functions or in compile-time blocks. A
//! name in a body is looked up first among the bindings in scope, the most
//! recent first, then among the parameters, then among the functions of the
//! file, then in the prelude ([`Database::resolve_name`]). A
//! parameter may therefore shadow a function or a built-in name, and a
//! binding may shadow a parameter, a function, a built-in name and any
//! earlier binding, also one of the same name in the same body. Signatures
//! are outside every body, so parameters and bindings never affect them,
//! and the file's namespace ([`Database::lookup`]) contains neither. A
//! parameter or binding without a name (from erroneous source) introduces
//! nothing; of two parameters with the same name, the first is found.
//! Unused parameters and bindings are valid.
//!
//! **Compile-time contexts** (decision 0009, §5): the initializer of a
//! `comptime let`, the operand of a `comptime` expression and the body of a
//! compile-time block (decision 0013-compile-time-blocks, §1), with all their
//! subexpressions, are compile-time contexts; every other position of a
//! body, the expressions of expression statements included, is a runtime
//! context. A binding can be used in a compile-time context only; using it
//! at runtime is an error (`E0038`). A parameter is a runtime value, which
//! has a value only while its function runs: using it in a compile-time
//! context is an error (`E0054`, decision 0017-first-output-slice, §2),
//! with a secondary label on the `comptime` that starts the context.
//!
//! # Modules, imports and paths
//!
//! In a project (decision 0025-modules-imports-and-the-scheduler, §3–§8),
//! every module has its own namespace: its module-level declarations, the
//! names its imports add and, for a path's first segment, its child
//! modules. "The file" above means the module of the code.
//!
//! - **Lookup** ([`Database::lookup_in`]): a name is looked up among the
//!   module's imports, then its declarations, then in the prelude; a
//!   body looks up its bindings and parameters first, as above. An import
//!   always wins over a declaration of the same name, which is `E0004`
//!   ("first imported here"), and over a built-in name. A name whose import
//!   is erroneous or unresolved is unknown without a further `E0005` or
//!   `E0006` (owner R9); an import of the own module is not checked for
//!   `export` (owner R9.11).
//! - **Imports** (§6): `import a::b::Name;` names an exported module-level
//!   declaration of module `a::b`. A missing module (the first missing
//!   segment) or declaration is `E0066`, a declaration without `export`
//!   `E0067` (with the help to add it, or a note for an injected one), a
//!   class member or a module `E0023`, a first segment `self`, `this` or
//!   `super` `E0023` (relative imports); two imports of one name are
//!   `E0004`. The import forms that the parser rejects are dropped. In a
//!   single file every import is `E0065`.
//! - **Precedence groups and operators** (decision 0032, §6; decision
//!   0033, §10): a precedence declaration's name is a declaration of its
//!   module ([`Definition::Group`]) and can be imported and named by a path
//!   like a class (`E0067` for one without `export`, ``the precedence
//!   group `Joining` of module `digits` is not exported``); it clashes with
//!   other names of the file (`E0004`, reported by the operator sets of
//!   `backseat-library`), must start with an uppercase letter (`E0055`), and
//!   is neither a type (`E0007`) nor a value (`E0008`). Operator imports
//!   (`import digits::operator <>;`) and operator declarations add no names;
//!   the operator sets check them before the expressions are parsed. An
//!   operator use is expanded by its transformer (see
//!   [Transformers and expansion](#transformers-and-expansion)).
//! - **Qualified paths** (§7): in code and type positions, `a::b::Name`
//!   names a declaration of another module, `shapes::Point::seen` a static
//!   function of its class; the path is resolved segment by segment, child
//!   modules first. A first segment that is both a name of the file
//!   (declaration, import, built-in name, parameter or binding) and a
//!   top-level module is `E0068`; a path that ends at a module, or a module
//!   used as a value or type, `E0023`; a relative first segment without a
//!   declaration of that name `E0023`; a missing or private declaration
//!   `E0066` and `E0067` as for imports. A path to the own module is not
//!   checked for `export`. On the left of `::` in a compile-time-only
//!   function, a qualified name of a declared class is statically known,
//!   as an imported one is, and any other qualified name gets the
//!   diagnostic of the imported name, never `E0023`. In a single file,
//!   `::` keeps its meaning of
//!   decision 0020-classes-and-type-values.
//! - **Child modules** (§4): a module-level declaration named like a child
//!   module of its module is `E0004` (``the name `x` is also the name of the
//!   module `a::x` ``).
//! - **Help for unknown names**: an `E0005` or `E0006` whose name an
//!   exported declaration of exactly one other module has gets the help
//!   ``import it: `import m::x;` ``; of several modules a note naming them;
//!   a name that is a top-level module a note that modules are not values
//!   or types. With the help or the note comes one
//!   [`Suggestion`](backseat_diagnostics::Suggestion) per exporting module
//!   (decision 0028-ide-semantic-services, §10), ``import `x` from `m` ``,
//!   which inserts `import m::x;` into the file of the module that uses the
//!   name: before the first import whose path sorts after it (with the
//!   comments that move with that import), else after the last import's
//!   line; without imports before the first declaration or `init` and the
//!   comments that touch it, after the file header, followed by a blank
//!   line. Nothing else is reordered or formatted. A name in code injected
//!   from a literal of another module gets neither the help nor
//!   suggestions (decision 0026-initialization-hooks-and-edit-ownership,
//!   §11). [`Database::exporting_modules`] answers the modules that export
//!   a name.
//! - **Extern functions in several modules** (§9): extern declarations of
//!   one C name in several modules share one symbol. With the same
//!   signature they are merged into one extern entry of the BIR program;
//!   with different ones, each later declaration (module-path order, then
//!   position) whose signature differs from the first's is `E0070`. Within
//!   one module, a second declaration stays `E0004`.
//! - **Exposure** (§8): an exported class whose field's type is a declared
//!   class without `export` is `E0069`, also in a single file and for an
//!   injected field.
//! - **Splicing** (owner R8.1): a spliced declared class of another module
//!   than the injecting block's gives its path (see [Splices](#splices)).
//! - **Names in messages** (§10, owner R9.14): a diagnostic names a
//!   declaration of the module of its primary label by its plain name and
//!   one of another module by its path (`shapes::Point`,
//!   `census::count`); [`Database::type_name`] and
//!   [`Database::function_name`] give the path.
//! - **Order**: the modules are constructed in module-path order, a module
//!   that another one requests earlier, on demand (see
//!   [The scheduler](#the-scheduler)). Diagnostics are sorted by file in
//!   source-map order (`project.bs` first, then the modules in module-path
//!   order), then by position.
//!
//! # Initializations
//!
//! A module's initialization `init { … }` (decision
//! 0026-initialization-hooks-and-edit-ownership, §1–§5) only registers
//! hooks: its statements are `on_class_complete(<handler>);`, checked
//! statically and recorded in source order, and nothing in it is
//! interpreted. When the action "construct the program" starts, **before
//! any module is constructed**, every initialization is checked once, in
//! module-path order, each module's in source order; a canceled
//! construction does not check them again. Names in `init` resolve in the
//! program as written, among the module's declarations, its imports, the
//! built-in names and module-qualified paths, so a function that a block of
//! the module injects does not exist yet (`E0005`). The handler is a name
//! or path that names a declared function, written or imported; resolving
//! it needs only the written exported names of its module, so it is no
//! request and constructs nothing.
//!
//! Each statement registers at most one handler: one with an error
//! registers nothing, while the other registrations are recorded. The
//! valid registrations of the first `init` form the module's **hook table**
//! ([`Database::hook_table`]), each with its [`RegistrationId`]; a second
//! `init` is checked but registers nothing, and a misplaced one registers
//! like any other. A module-level block registers too (see
//! [Hooks](#hooks)). See [Diagnostics](#diagnostics) for what the checks
//! report.
//!
//! # Hooks
//!
//! A hook is a handler `(T: Type) ~> Unit` that runs once for each class of
//! its module that becomes complete after its registration (decision
//! 0026-initialization-hooks-and-edit-ownership, §3–§13):
//!
//! - **Registration:** `on_class_complete(handler)` is valid only directly
//!   as a statement or the tail of an `init` or a module-level compile-time
//!   block; anywhere else type checking reports `E0073` (a registration
//!   outside `init` and the module-level blocks). In a block, the argument
//!   gets the checks of an initialization's when the body is checked, and
//!   the block's run registers the handler through the host
//!   ([`Host::on_class_complete`](backseat_interpreter::Host::on_class_complete)),
//!   in the block's transaction: a block that fails or is canceled
//!   registers nothing, and one that runs again does not register twice. A
//!   handler that the module registered already is refused (`E0004`), and
//!   the block rolls back. A committed block's registrations join the hook
//!   table in statement order.
//! - **The event "class complete":** a declared class raises it when the
//!   walk has passed its last member, before the walk moves on; a class
//!   that a module-level block injects raises it when that block commits, in
//!   injection order; anonymous classes raise none. A class is incomplete
//!   until its event's hook runs have finished, so `E0056` (a field index out
//!   of range) says "so far" before the event, also without blocks and
//!   hooks.
//! - **Hook runs:** at the event, each registration of the module's hook
//!   table at that moment runs once for the class, in order, as the unit
//!   `<class>::hook@L:C` (`shapes::Point::hook@6:5` in a project), which
//!   calls the handler with the class's type value. The run first checks
//!   the handler's signature, a request into the handler's module; a handler
//!   whose signature is not `(T: Type) ~> Unit` or has errors is not
//!   performed ([`HookResult::NotPerformed`]) without a diagnostic of its
//!   own, and the analysis of the constructed program reports `E0074` (the
//!   argument of `on_class_complete` is not a hook handler) once per
//!   registration statement. Otherwise the run executes in its own
//!   transaction of the class's module, with fresh budgets, as one level of
//!   nesting like a block's, and commits ([`HookResult::Committed`]) or
//!   rolls back ([`HookResult::RolledBack`]); the later runs still run. A
//!   canceled run rolls back and records no outcome; the next analysis of
//!   the revision runs it again from the start. Hook runs are never
//!   memoized; the conservative invalidation of the
//!   [transactional view](#compile-time-blocks) applies to them.
//! - **What a hook sees and injects:** the class as the walk left it plus
//!   the injections of the earlier hooks of the same event. `inject` in the
//!   run parses class members and inserts them at the end of the class; a
//!   class, an extern declaration, a block or an `init` among the tokens is
//!   `E0023` (not supported yet), a name the class has already `E0004`, and
//!   `Self` in the injected code is the class. Names in it resolve in the
//!   module of the class, where it is inserted; a name not found in tokens
//!   of another module gets the note on the module of the tokens.
//! - **Reports:** a failed run reports one diagnostic per class with the
//!   hook labels: the primary label ``this class is complete here; the hook
//!   `derive::add_tag` runs for it`` on the class's name, "registered here"
//!   on the registration's argument, then the labels that the failure has
//!   in a block's run, as secondary labels. Its kept diagnostics are
//!   reported after construction with ``needed when this hook runs for
//!   `Point` `` (see [Kept diagnostics](#kept-diagnostics)). Code that a
//!   hook injected is labeled "injected here" and ``injected by this hook
//!   into `Point` ``, its provenance has the origin
//!   [`Origin::Hook`](backseat_ast::Origin::Hook), and its creations are
//!   logged under the owner `Hook(registration, class)`. An internal error
//!   of a run is the internal error [`BirBuildError::Hook`] of the program.
//! - **Late registrations:** an `E0059` (a path that names no static
//!   function) for a static function that a hook registered by a
//!   module-level block after the class's event injected into another class
//!   of the module gets the label ``registered after `Before` was
//!   complete``, a note and, if an `init` could name the handler, the help
//!   ``register it in `init` ``.
//! - **Edit ownership:** before every edit, the host checks that the target
//!   module is the run's own module and is not Finalized; a violation, which
//!   no source form reaches, is an internal error.
//!
//! # Attributes
//!
//! A class attribute `[[derive::add_fields]]` names a handler that runs as
//! a "class complete" handler of the class (decision 0036-attributes,
//! §9–§13):
//!
//! - **Attribute runs:** at the class's event, each attribute that is not
//!   `intrinsic::` and has no arguments runs once, in written order, before
//!   the registrations of the hook table; the same attribute written twice
//!   runs twice, and a handler that is also registered runs as both, without
//!   a diagnostic. An attribute run is a hook run with every rule above: its
//!   own transaction, fresh budgets, one level of nesting, a request into
//!   the handler's module, a rerun from the start when canceled. Its unit is
//!   `<class>::attribute@L:C` at the position of the attribute's path
//!   (`shapes::Point::attribute@5:3`), its outcome is a [`HookOutcome`] with
//!   [`HookOutcome::attribute`], its provenance has the origin
//!   [`Origin::Attribute`](backseat_ast::Origin::Attribute), and its
//!   creations are logged under the owner `Attribute(attribute, class)`,
//!   ordered before the class's hook units in written order.
//! - **Resolution:** at the event, in the module as it stands then: a
//!   single name by ordinary lookup (`E0005`, an undeclared name, with the
//!   import help and the order hint for a name a later block injects), a
//!   path like any path (`E0066`, `E0067`, `E0068`), a bound path by its
//!   referent. An injected class's attribute is resolved in the module where
//!   the class is inserted. A static function is `E0023` (``paths that are
//!   not called are not supported yet``); an intrinsic, an extern function
//!   or a class is `E0074` (``the intrinsic `inject` cannot be an attribute
//!   handler``). These are diagnostics of the run, which is not performed.
//! - **Signature:** the analysis of the constructed program reports `E0074`
//!   for a handler that is not `(T: Type) ~> Unit` once per attribute, with
//!   "declared here" on the function's name; the run is not performed.
//! - **Reports:** the attribute labels replace the hook labels: ``this
//!   class is complete here; the attribute `derive::add_fields` runs for
//!   it`` on the class's name and "written here" on the attribute; kept
//!   diagnostics get ``needed when this attribute runs for `Point` `` on the
//!   path, and injected code ``injected by this attribute into `Point` ``.
//!
//! # The scheduler
//!
//! In a project, the program is constructed module by module (decision
//! 0025-modules-imports-and-the-scheduler, §14). Each module is
//! **`NotStarted`**, **Processing** or **Finalized**; constructing it is the
//! walk below over its own declarations. The scheduler takes the modules in
//! module-path order and constructs each that is still `NotStarted`; every
//! module is constructed, whether any module imports it or not.
//!
//! - **Requests:** while a unit of a module's construction (a block's check
//!   or run, or the fixing of a field's type) works, needing more of another
//!   module than its exported names and the identity of its classes is a
//!   request into it: the signature of a function (checking a call), its
//!   checked BIR (running it), a class's members or field types, and
//!   reflection on a class. Resolving an import or a path, naming a class as
//!   a type, a `Type` value and `same_type` are no requests (§15).
//! - **Serving:** a request into a Finalized module is served as the module
//!   stands; one into a `NotStarted` module constructs it to Finalized first,
//!   **nested** inside the host call or the check of the requesting unit,
//!   which waits. Blocks never run twice. A failed or not performed block
//!   counts as finished.
//! - **Own transactions:** the requested module's blocks run in their own
//!   transactions (one open transaction per module, see
//!   [`backseat_ast::Ast::begin`]); a rollback of the requester does not undo
//!   them.
//! - **Nesting limit:** the active stack continues across modules: a waiting
//!   unit counts as the one level it already is, and the module adds none.
//!   The note of `E0044` (an evaluation nested too deeply) names the modules
//!   on the chain: `nesting: a::comptime@3:1 → module b → b::comptime@5:1 →
//!   f (3 levels)`.
//! - **No restart:** a nested construction invalidates nothing of the
//!   requester's work (decision 0027-dependency-tracking-and-invalidation,
//!   §8): its events change only keys of the requested module, which the
//!   requester read only while that module was not Finalized, through the
//!   module's lifecycle key. The check or run of the waiting block
//!   continues where its host call waited.
//! - **Cycles:** a request into a module that is Processing closes a cycle
//!   across modules, reported once as `E0041` (a circular compile-time
//!   dependency), ``circular compile-time dependency between modules `a`
//!   and `b` ``, with a label on every request of the cycle (the primary one
//!   on the request of its first unit in module-path order, then source
//!   order: ``needs module `b` finalized``) and the note ``cycle:
//!   a::comptime@5:1 → module b → b::comptime@5:1 → module a``. Every unit
//!   of the cycle fails without a diagnostic of its own: a block rolls back
//!   (a block whose check closed the cycle is not run), and a field's type
//!   is the error type. The modules of the cycle still become Finalized.
//! - **Cancellation:** a canceled analysis cancels and rolls back every
//!   running block, the waiting ones included; each interrupted walk resumes
//!   at its canceled block in the next analysis of the revision, and a
//!   request into such a module resumes its walk instead of closing a
//!   cycle, so the result is that of an uncanceled analysis.
//! - **Names** (§10): in a project, unit and created-type names are
//!   qualified by the module path (`a::comptime@5:1`, `a::type@3:8`,
//!   `b::class@2:5#1`), by the module of the file that holds the source
//!   position for copies of injected literals; the `#n` counters are per
//!   module and position. [`Database::evaluation_units`] lists the units in
//!   module-path order, then source order, whatever order the blocks ran in.
//!   A single file keeps its unqualified names.
//!
//! # Extern functions
//!
//! An extern declaration `unsafe extern function putchar(c: I32) ~> I32;`
//! (decision 0017-first-output-slice, §3–§7) declares a function without a
//! body, defined outside the program; its name is the C symbol it refers to.
//!
//! - **Namespace:** extern functions share the namespace with the other
//!   functions ([`Definition::ExternFunction`]): a declaration with the name
//!   of an earlier function or extern function is a duplicate (`E0004`), and
//!   parameters and bindings shadow them like functions. A name of one has
//!   the type [`Type::ExternFunction`].
//! - **Signatures** are resolved like those of functions, and duplicate
//!   parameter names are `E0004`. `I32` is allowed for parameters and the
//!   return type, `Unit` only as the return type (C `void`); a `Unit`
//!   parameter and `TokenSequence` anywhere have no C counterpart (`E0053`,
//!   at the type), and the type is then the error type, so a call of the
//!   function makes its caller's BIR unavailable without a further
//!   diagnostic. An extern function named `main` is `E0053` at the name,
//!   because the compiler generates the C symbol `main`.
//! - **Unsafe contexts** (§4): extern functions are unsafe, and a call of one
//!   outside an unsafe context is `E0051` (type checking), with a secondary
//!   label on the declaration's `unsafe`. The unsafe context is lexical: the
//!   contents of an `unsafe { … }` block, with everything nested in them
//!   (arguments, `comptime` expressions, nested unsafe blocks). A function
//!   that contains an unsafe block is not unsafe, and a compile-time block
//!   is no unsafe context. Only calls are unsafe: naming an extern function
//!   without calling it is valid. A call of a group or of an unsafe block
//!   calls the function that is its value (decision 0032-operator-syntax,
//!   §11 and Grammar; §5, amended by #510), so `(putchar)(72)` and
//!   `unsafe { putchar }(72)` are `E0051` outside an unsafe context: the
//!   call itself stands outside the block.
//! - **Unsafe blocks** (§5) are expressions: their statements and tail are
//!   resolved and type-checked like those of a body, in the context and with
//!   the names in scope of the block's position (the rules of compile-time
//!   contexts apply unchanged), and their type is the tail's type, or `Unit`
//!   without one. A `comptime let` in an unsafe block is rejected by the
//!   parser.
//! - **Injection:** `inject` may generate extern declarations, which are
//!   checked like declarations of the file (see [Injection](#injection)).
//! - **Compile time** (§7): an extern function has a BIR function ID like
//!   every function, but no BIR; when the interpreter requests it, the host
//!   refuses with [`Refusal::Extern`], and the interpreter stops as for
//!   every refusal. The call is detected when it is executed, not by a
//!   static analysis, so a function that calls an extern function can be
//!   called at compile time as long as that call is not executed. A refused
//!   call fails the evaluation with the program error `E0050`
//!   (`` `putchar` can't be called at compile time ``): the primary label on
//!   the extern call ("called at compile time here"), the call-stack labels
//!   "in `f`, called here" of the frames that contain it, and the site
//!   ("evaluated at compile time here"), with a note and a help. As for
//!   `E0045`, a failed `comptime` expression or `comptime let` leaves the
//!   function containing it without BIR, and a failed compile-time block is
//!   rolled back; calls of the same function from runtime code are
//!   unaffected. [`Database::interpret`] reports such a run as
//!   [`InterpretError::Failed`].
//!
//! # The core library and the prelude
//!
//! Every program mounts the core library `core` (decision
//! 0033-core-library-and-prelude, §2) as a module of its own, in projects and
//! in single-file mode: [`Database`] parses its embedded text
//! (`backseat_library`), lowers it into the program store after the
//! program's modules and checks it with them. Its file comes after the
//! program's files in the source map (`<core>/core.bs`). Every lexical,
//! syntax or semantic diagnostic of `core`'s sources is an internal compiler
//! error (`E0034`).
//!
//! `core` declares the built-in types `I32`, `Unit`, `TokenSequence` and
//! `Type` (`[[intrinsic::I32]] export class I32;`) and the intrinsics
//! (`[[intrinsic::read_env]] export function read_env(name: TokenSequence)
//! ~> I32;`; `Memoize` and `on_class_complete` without a signature), each
//! once (§3). A private table of the compiler lists each intrinsic with its
//! kind and, for a function with a signature, its parameter and return
//! types; each intrinsic declaration of `core` is checked against it, and
//! every failure is an internal compiler error (`E0034`). A valid
//! declaration denotes its built-in type ([`Definition::BuiltinType`]) or
//! intrinsic ([`Definition::Intrinsic`]); its identity is the built-in's, so
//! `same_type(I32, core::I32)` is 1. An `intrinsic::` attribute in any other
//! module is `E0080` (an intrinsic declaration outside `core`), and a
//! function without a body that is no intrinsic declaration of `core` is
//! `E0081` (a function without a body).
//!
//! **The prelude** (§4, §9): every module other than `core` sees `core`'s
//! exported declarations after its own declarations and imports, so a
//! declaration or an import shadows a prelude name silently; `core::I32` is
//! always available as a path, and `core` is a top-level module for the
//! first-segment rule in both modes (`E0068`, an ambiguous first segment),
//! where a prelude name counts as a built-in name. An import from `core` is
//! allowed in a single file. A built-in type prints plain where the
//! prelude's name is visible and as `core::I32` where it is shadowed or not
//! visible. `core` itself has no prelude: its own declarations are its
//! names. Neither has a module whose file begins with `prelude = false;`
//! (§8): it loses all prelude names, `I32` included, they are no names of
//! the file for the first-segment rule, `core`'s names print with their
//! paths there, and the import help of `E0005` and `E0006` (an undeclared
//! name or type name) offers ``import it: `import core::I32;` ``. A function named `I32`, `Unit` or `TokenSequence` (which returns
//! `Type`, by the [naming convention](#naming-convention)) shadows the
//! built-in type, and `~> I32` then reports that the name is not a type; a
//! function named `read_env`, `inject` or `on_class_complete` shadows the
//! intrinsic.
//!
//! A call of `on_class_complete` has type `Unit`; it registers a hook in an
//! initialization or a module-level block (see [Hooks](#hooks)), and
//! anywhere else it is `E0073`. There is no fallback that asks the host for
//! an intrinsic it does not know (decision 0015, §5). The four arithmetic
//! intrinsics `add_i32`, `sub_i32`, `mul_i32` and `neg_i32` are declared
//! without `export` (§4), so they are not in the prelude, and
//! `add_i32(1, 2)` is `E0005` unless the program declares such a name
//! itself.
//!
//! **Operators** (§4): `core` declares the groups `Pipeline` < `Additive` <
//! `Multiplicative` < `Negation` and the operators `+`, infix `-`, `*`,
//! prefix `-` and `|>`, all exported, whose transformers (not exported)
//! expand `a + b` to `#add_i32(a, b)` (likewise `#sub_i32`, `#mul_i32`,
//! `#neg_i32`) and `x |> f` to `f(x)`; the bound names reach the
//! non-exported intrinsics from every module (decision
//! 0035-hygiene-bound-names, §4, §5). The operators are in the prelude of
//! operators that the operator-set builder of `backseat_library` gives each
//! module, and the groups are prelude names here as well: `Additive` and
//! `core::Additive` denote the group, which is neither a type (`E0007`) nor
//! a value (`E0008`), and a path to a group of another module is checked for
//! `export` (`E0067`). `-2147483648` is the prefix `-` applied to an
//! out-of-range literal: `E0009` with the help ``the smallest `I32` is
//! written `-2147483647 - 1` `` (decision 0032-operator-syntax, §16).
//!
//! **Lowering** (§14): [`Database::bir`] holds the runtime program, `main`
//! and the functions it reaches; the functions that only compile-time code
//! calls are [`Database::functions_called_at_compile_time`]. The intrinsics
//! have no BIR.
//!
//! # Arithmetic overflow
//!
//! The arithmetic intrinsics are not compile-time-only (decision
//! 0033-core-library-and-prelude, §5): a call of one reachable at runtime is
//! no `E0048`, and the interpreter computes them itself. An overflow fails
//! the evaluation or block run with the program error `E0082` (arithmetic
//! overflow, decision 0033, §6): the interpreter's message, e.g.
//! ``arithmetic overflow: `2147483647 + 1` does not fit in `I32` `` or
//! ``arithmetic overflow: the negation of `-2147483648` does not fit in
//! `I32` ``, the primary label "overflows here" on the intrinsic call, the
//! call-stack labels "in `f`, called here" and the site ("evaluated at
//! compile time here"), like every program error (decision
//! 0010-interpreter-and-host-interface, §8). [`Database::interpret`] reports
//! such a run as [`InterpretError::Failed`]. Programs reach the intrinsics
//! through `core`'s operators, whose expansions call them (see [The core
//! library and the prelude](#the-core-library-and-the-prelude)), so the
//! intrinsic call lies in `core`'s literal and its label moves to the use as
//! written, `2147483647 + 1` (decision 0034-transformers-and-expansion,
//! §11).
//!
//! # Types
//!
//! [`Type`] is the semantic type representation: [`Type::I32`], the unit
//! type [`Type::Unit`] (its only value is written `unit`), the
//! compile-time-only type [`Type::TokenSequence`] of token-sequence literals,
//! the compile-time-only type [`Type::Type`] of type values (see
//! [Type values](#type-values)), the function
//! types [`Type::Function`] of bare function names (one per
//! declared function, displayed as "function `answer`" because there is no
//! syntax for function types yet) and [`Type::ExternFunction`] of bare
//! extern function names, the compile-time-only type [`Type::PerCall`] of
//! values known per call (see [Dependent paths](#dependent-paths)), and the
//! error type [`Type::Error`],
//! which stands for anything whose type could not be determined because of
//! an already reported error and suppresses follow-up diagnostics.
//!
//! # Type checking
//!
//! Every expression of every body has a type ([`Database::type_of`]),
//! inferred bottom-up (decision 0005-milestone-1-grammar, §6, §8, §9):
//!
//! - An integer literal has type `I32` if its value is at most 2 147 483 647
//!   (in any base); a larger value is reported at the literal and the literal
//!   has the error type. Values are unbounded, so arbitrarily long literals
//!   are handled without overflow.
//! - A name that denotes a function has the function's [`Type::Function`];
//!   it is not called implicitly. A name that denotes a binding has the
//!   binding's type, the type of its initializer, in a compile-time context,
//!   and the error type at runtime (reported). A name that denotes a
//!   parameter has the parameter's declared type at runtime and the error
//!   type in a compile-time context (reported); a parameter whose type is
//!   erroneous has the error type, so its uses cause no further diagnostic.
//!   A name that denotes a type is a type value of type `Type` (see
//!   [Type values](#type-values)). An unresolved name has the error type.
//! - A call of a function or an extern function has its declared return
//!   type, also when its arguments are wrong. A call of anything else (an `I32`
//!   value) is reported as not callable and has the error type, as does a
//!   call whose callee has the error type. Arguments are type-checked
//!   like any other expression, and then against the function's parameters
//!   (decision 0017-first-output-slice, §2): a call passes one argument per
//!   parameter, in order. A different number of arguments is reported at
//!   the argument list (`E0010`), and its arguments are not paired with
//!   parameters, so they get no `E0012`; otherwise each argument whose type
//!   differs from its parameter's type is reported at the argument
//!   (`E0012`), with a secondary label on the parameter's type. Nothing is
//!   checked for a [malformed](backseat_ast::ArgumentList::is_malformed)
//!   argument list, whose number of arguments may be wrong, and nothing for
//!   an argument or a parameter with the error type.
//! - A **call of an intrinsic** has the intrinsic's return type (`read_env`:
//!   `I32`), also when its arguments are wrong. The arguments are checked
//!   against the intrinsic's parameters (`read_env(TokenSequence)`): a wrong
//!   count is reported at the argument list (`E0010`), an argument of
//!   another type at the argument (`E0012`). The name of an intrinsic itself
//!   is no value; anywhere but as a callee it is reported (`E0008`) and has
//!   the error type.
//! - The unit literal `unit` has type `Unit`, and a token-sequence literal
//!   has type `TokenSequence` wherever it appears.
//! - An unsafe block has the type of its tail expression, or `Unit` without
//!   one (decision 0017-first-output-slice, §5); its statements may have any
//!   type.
//! - An error node of the AST has the error type.
//! - A **compile-time expression in a runtime context is a transfer**
//!   (decision 0009-compile-time-expressions, §8): it has the type of its
//!   operand if that is `I32`. Only `I32` values can be transferred; the
//!   transfer of a `Unit` value or of a function is reported and has the
//!   error type, as has the transfer of an operand with the error type.
//!   This includes the transfer of a token sequence, which exists only at
//!   compile time (decision 0016-token-sequences-and-inject, §2). A
//!   `comptime` expression in an expression statement (`comptime f();`) is
//!   a transfer as well, although its value is discarded (decision
//!   0013-compile-time-blocks, §3).
//! - A compile-time expression **in a compile-time context** is nested,
//!   which the parser reports (decision 0009, §5). It is transparent: it has
//!   its operand's type, is no transfer and adds no diagnostic.
//! - A **call through a binding** of a function type (`comptime let f =
//!   answer; comptime f()`, also through a group or an unsafe block around
//!   the binding, `comptime unsafe { f }()`) is not supported yet and is
//!   reported; the call
//!   has the function's return type, like a call with the wrong argument
//!   count. A call of a binding of type `I32` is not callable, and neither
//!   are the unit value (`unit()`) and a token sequence.
//!
//! The statements of a body are checked in source order before its tail
//! expression (decision 0013-compile-time-blocks, §3). The expression of an
//! expression statement may have any type, and its value is discarded:
//! `answer();`, `emit();`, `42;` and `answer;` are all valid. The type of a
//! body is the type of its tail expression, or `Unit` if it has none; it
//! must equal the declared return type. A body without a tail expression is
//! therefore valid in a function returning `Unit` and an error in any other
//! function; if its last statement is an expression statement of the return
//! type, the error points to its `;`.
//!
//! The body of a **compile-time block** is resolved and type-checked like a
//! body whose expressions are all in a compile-time context (decision
//! 0013-compile-time-blocks, §2): its statements and its tail expression may
//! have any type. Its diagnostics belong to the block's outcome (see
//! [Compile-time blocks](#compile-time-blocks)).
//!
//! # Compile-time blocks
//!
//! The database runs the action **construct the program** (decision
//! 0014-transactions-and-compile-time-blocks, §3, §4, §7) when the first
//! query of a revision needs the program, and every query that reads the
//! program runs it to its end first. The **program store** starts as a copy
//! of the input ([`Database::program`]); then the program is constructed in
//! source order (decision 0021-reflection, §9): every compile-time block,
//! module-level or of a class, runs in the walk order of its module's
//! blocks, each in its own AST transaction, and each field's type is fixed
//! when the construction reaches it (see
//! [Class construction](#class-construction)); in a project, the modules are
//! constructed by [the scheduler](#the-scheduler):
//!
//! 1. **Check:** the block's body is resolved and type-checked. If the block
//!    has syntax errors of its own or its check reports an error, it is not
//!    performed ([`BlockResult::NotPerformed`]), and the outcome reports the
//!    check's diagnostics. A block that calls a function whose signature has
//!    errors is not performed either.
//! 2. **Run:** the block's evaluation unit `comptime@L:C`, a zero-parameter
//!    function returning `Unit` that evaluates the statements and the tail
//!    expression and discards their values, runs in the interpreter with the
//!    full step budget and call-depth limit of the execution policy. The
//!    run, like the check, counts as one level of nesting; it is the root of
//!    the active stack unless it belongs to a nested construction, and it is
//!    never deferred: an evaluation that would start on a full stack stops
//!    it.
//! 3. **Finish:** a successful run commits ([`BlockResult::Committed`]), a
//!    failed one rolls back ([`BlockResult::RolledBack`]). Everything
//!    derived during the run is discarded (see the transactional view
//!    below), so the analysis of the constructed program evaluates its own
//!    sites as if no block had run.
//!
//! A failed run with an exhausted budget (`E0042`, `E0043`) or nesting limit
//! (`E0044`) is reported at the block's `comptime` keyword, "evaluated at
//! compile time here", with the call stack as for an evaluation. A run that
//! fails because a function it needs has errors or is on a compile-time
//! cycle reports nothing of its own: the cause is reported where it is, and
//! the outcome keeps the diagnostics of the functions whose BIR the run
//! requested and of the evaluations it needed
//! ([`BlockOutcome::kept_diagnostics`], decision
//! 0016-token-sequences-and-inject, §8, and decision 0021-reflection, §12;
//! see [Kept diagnostics](#kept-diagnostics)). An internal error of a run is the
//! internal error [`BirBuildError::Block`] of the program.
//!
//! The outcomes are a record, not derived results: within a revision each
//! block runs at most once to completion, and the analysis of the
//! constructed program does not check the bodies of the blocks again. Its
//! units are listed by [`Database::evaluation_units`] at the block's
//! position. A file whose block was rolled back or not performed has errors,
//! so its program is not built.
//!
//! **Transactional view** (decision 0014-transactions-and-compile-time-blocks,
//! §5): the check of a block's body and the analysis that its run requests
//! (names, types, the BIR of the functions it calls and their compile-time
//! evaluations) read the program store as it stands: with the declarations
//! that earlier blocks committed and the uncommitted ones that the running
//! block injected so far. A function that the run calls after an injection
//! sees the injected declarations; the block's body, checked before the
//! run, does not.
//!
//! - **Dependency tracking** (decision
//!   0027-dependency-tracking-and-invalidation): the derived results of the
//!   construction live in one analysis, each with a dependency record of
//!   the keys it read (name slots, member slots, member lists, class
//!   completeness, field records, module lifecycles). Every injection,
//!   commit and rollback, the end of a block and the end of the
//!   construction is an event that advances the internal revision; an
//!   event discards only the results that read a key it changes, lazily,
//!   when they are next read. An injection changes the slots it fills, a
//!   commit changes nothing, a rollback is the reverse edits. Results that
//!   depend on the context of a unit (an `E0044` at a nesting depth, a
//!   failure caused by a module that is Processing) are discarded when the
//!   unit's transaction ends. So no query returns a result computed in
//!   another transaction state, while a result that read nothing an event
//!   changed is reused. The active stack, its pending cycles and the
//!   construction record survive the events. Internal revisions are
//!   private; [`Database::revision`] stays the revision of the input. The
//!   analysis of the constructed program is computed once, from scratch.
//! - **Inconsistent states:** between two injections the program may be
//!   invalid, for example a function that calls a name injected only
//!   later. Queries answer such a state with their ordinary results (no
//!   definition, the error type, [`CheckedFunctionBir::HasErrors`]); only an
//!   uncaught execution failure of the run, such as calling such a
//!   function, rolls the block back.
//! - **Rolled-back injections:** when a run fails, the diagnostics about
//!   the functions that the block injected, which the rollback detaches,
//!   are reported by the block's outcome with the injection labels (see
//!   [Injection](#injection)).
//!
//! # Injection
//!
//! The intrinsic `inject(TokenSequence) ~> Unit` adds declarations
//! (functions, extern functions and classes) to the program, or, from a
//! block of a class, fields and static functions to that class (decision
//! 0016-token-sequences-and-inject, §5–§8, decision 0021-reflection, §9). It is
//! compile-time-only like `read_env` (`E0048` when reachable at runtime)
//! and can only be executed while a compile-time block or a hook runs, also
//! from a function that the block or hook calls; elsewhere, in a `comptime`
//! expression or a `comptime let` initializer, it is refused (`E0049`). A
//! hook run injects members at the end of its class (see [Hooks](#hooks)). The host
//! ([`Host::inject`](backseat_interpreter::Host::inject)) then:
//!
//! 1. parses the sequence's tokens as a source file
//!    ([`backseat_syntax::parse_with_origins`]), with the span of each token
//!    (see [Splices](#splices)), so that a syntax error keeps the code of
//!    its stage and is labeled where the token was written;
//! 2. refuses an empty sequence (`E0021` at its closing `` }` ``) and a
//!    compile-time block among the tokens, also inside an injected class
//!    (`E0023`);
//! 3. refuses a declaration whose name an attached declaration of the
//!    program or an earlier one of the same call already has, and a member
//!    whose name its class already has in its current state (`E0004`);
//!    built-in names are not duplicates, the injected declaration shadows
//!    them;
//! 4. lowers the declarations ([`backseat_ast::lower_injected`]) or members
//!    with [`Provenance::Injected`](backseat_ast::Provenance::Injected) and
//!    inserts them after the block, or after the block's latest injection;
//!    the fields of injected classes are fixed after the block commits.
//!
//! A refused call inserts nothing and fails the block's run, which rolls
//! back every injection of the block (all or nothing). An injected extern
//! declaration is checked like a declaration of the file (decision
//! 0017-first-output-slice, §3). An injected literal
//! gets a handle after those of the input. The diagnostics of the
//! constructed program that lie in injected code are labeled with the
//! injecting call ("injected here") and block ("injected by this
//! compile-time block") or hook (``injected by this hook into `Point` ``);
//! the same tokens injected several times, by one hook into several
//! classes, give one diagnostic per copy, each labeled with its class.
//!
//! # Kept diagnostics
//!
//! Every diagnostic of code that a block, a hook run or a field type
//! requested while the program was incomplete is kept (decision
//! 0021-reflection, §12, owner preference 2 on #336; decision
//! 0026-initialization-hooks-and-edit-ownership, §9): by the block's outcome
//! ([`BlockOutcome::kept_diagnostics`]), the hook's
//! ([`HookOutcome::kept_diagnostics`]) or the field's record. After the
//! last block, each one is reported once, labeled "needed when this
//! compile-time block runs" on the block's `comptime`, ``needed when this
//! hook runs for `Point` `` on the registration's argument or "needed when
//! this type is fixed" on the field type, unless the analysis of the constructed
//! program reports the same code at the same primary span; a diagnostic of
//! a block's outcome or a field's fixing with the same code and primary
//! span as a reported kept one is dropped for it (#375). A kept
//! diagnostic is rendered against the constructed program (owner preference
//! 4): an `E0005` or `E0006` whose name a later block injects gets the note
//! "injected only by a later compile-time block; blocks run in source
//! order", the later block labeled "injected by this later compile-time
//! block" and the help that moves the block before what needed the name
//! ("move that block before this one"; ``move that block before `P` `` in
//! a field type of `P`, a block of `P` or a hook run for `P`, ``move that
//! block before the field `y` `` for a block of the field's own class,
//! ``move `Q` before `P` `` for a block of another class `Q`); an `E0059` for a static function written
//! after an unfinished block of its class gets the note ``a class is built
//! in source order: `later` is written after `comptime@2:5`, which had not
//! finished``, the label "written after the block" and the help "move it
//! before the block"; any other one gets the notes of the final analysis
//! (``use `Self::helper()` ``, `` `y` is a field of `P`, not a static
//! function ``), each once.
//!
//! # Token sequences
//!
//! A token-sequence literal `` `{ … }` `` (decision
//! 0016-token-sequences-and-inject, §1, §2) is a compile-time-only value of
//! type `TokenSequence`. A function may return one and a `comptime let` may
//! bind one, but it cannot be transferred to runtime (`E0039`), and a
//! binding of one is compile-time-only like every binding (`E0038`).
//!
//! - **Handles:** every literal of a function body without splices has a
//!   [`TokenSequenceHandle`], numbered in source order (the functions in
//!   declaration order). BIR builds a literal as the constant of its handle
//!   (`%1 = const tokens0`), the interpreter's value of it is
//!   [`Value::TokenSequence`], and [`Database::token_sequence`] resolves a
//!   handle to its literal. Such a literal denotes the same sequence every
//!   time it is evaluated. A literal with splices creates a new sequence
//!   every time (see [Splices](#splices)).
//! - **Compile-time-only functions:** a function whose signature involves
//!   `TokenSequence`, as its return type or as the type of a parameter
//!   (decision 0017-first-output-slice, §2), is compile-time-only. Containing a literal does not make a function
//!   compile-time-only.
//! - **Runtime use** (`E0048`, decision 0015-capability-gate, §5): the
//!   runtime call graph starts at `main` and follows the calls in runtime
//!   contexts, outside `comptime` expressions and `comptime let`
//!   initializers, breadth-first, with the functions of each level in
//!   declaration order and the calls of each body in source order. A call
//!   of a compile-time-only function, a call of an intrinsic (see
//!   [Capability gate](#capability-gate)) and a literal in a runtime
//!   context of a function that the graph reaches are reported once each, with the
//!   shortest chain of runtime calls from `main`; nothing in the arguments of
//!   a reported call is reported, and the graph does not continue through
//!   it. The check is static, on the complete program, and its diagnostics
//!   are not errors of the function containing the operation: the
//!   function's BIR is still built, and compile-time code can still call it.
//!   The file has an error, so [`Database::bir`] is
//!   [`CheckedBir::HasErrors`].
//! - **Native code:** a function that involves `TokenSequence` stays part of
//!   the program; code generation gives it a body that traps.
//!
//! # Splices
//!
//! A splice `$(expr)` in a token-sequence literal (decision 0021-reflection,
//! §4–§8) is part of the literal's evaluation; it is not an intrinsic and
//! cannot be named from source.
//!
//! - **Type checking:** the expression is checked in the context of the
//!   literal, like an argument of a call: a compile-time-only binding in a
//!   runtime context is `E0038`, a parameter in a compile-time context
//!   `E0054`. A value of type `Unit`, a function or an
//!   extern function cannot be spliced (`E0057`); the splice is checked no
//!   further, and nothing else is reported for it.
//! - **BIR:** a literal with splices gets a
//!   [`SpliceLiteral`](backseat_ir::SpliceLiteral) instead of a handle. It
//!   is built as the [`TerminatorKind::Splice`](backseat_ir::TerminatorKind::Splice)
//!   terminator, whose arguments are the values of its splices, evaluated
//!   from left to right (`%2 = splice literal0(const 2: I32, copy %3)
//!   on_return bb1`). A splice in a nested literal belongs to the nested
//!   literal, which is a single token of the outer one.
//! - **Evaluation:** the interpreter passes the values to
//!   [`Host::splice`](backseat_interpreter::Host::splice) in one step. The
//!   host builds a new sequence from the literal's tokens: a non-negative
//!   `I32` becomes one decimal integer literal token, a type its name as an
//!   identifier, and a token sequence its tokens, which keep their origins.
//!   A negative `I32` becomes the prefix `-` and its digits inside one
//!   invisible operand group, `((-2147483647) - 1)` for the smallest value
//!   (decision 0035-hygiene-bound-names, §12), so `$(n) * 2` with `n = -3`
//!   means `(-3) * 2`; the `-` means what it means at the insertion site,
//!   and without an active prefix `-` the inserted code is `E0024` (an
//!   operator that is not active). A marked path of the literal is one bound
//!   token (see [Hygiene](#hygiene)). The created sequence gets a handle of
//!   its own, which never collides with that of a literal; the table of
//!   created sequences lives as long as the input revision, so a block's
//!   injections and the analysis that uses them resolve the same handles.
//! - **Origins:** every token of a sequence has a
//!   [`TokenOrigin`](backseat_syntax::TokenOrigin): the span where it was
//!   written (a created token has the span of its splice), the literal it
//!   was written in, and the splice that took it over or created it.
//!   [`Database::token_sequence_tokens`] returns the tokens of any handle
//!   with their origins. A diagnostic at a token is labeled where the token
//!   was written; a diagnostic at the end of a created sequence is labeled at
//!   the closing `` }` `` of the literal that created it, and a sequence
//!   spliced again keeps the closer of the outermost creating literal. A
//!   declaration injected from a sequence records its
//!   [`Provenance::splice`](backseat_ast::Provenance::splice) per node, so a
//!   later check can tell whether a name was spliced; a diagnostic at a
//!   taken-over token gets the injection labels of the `inject` call.
//!
//! # Hygiene
//!
//! A marked path `#helper`, `#shapes::Point` in a token-sequence literal
//! (decision 0035-hygiene-bound-names) binds a name where the literal is
//! written:
//!
//! - **Resolution** (§3, §4, §5): the marked paths of a literal are resolved
//!   when the body that holds the literal is checked, by the rules of the
//!   same name or path written at the literal's position: bindings and
//!   parameters, the module's declarations and imports, the prelude,
//!   `Self` in a named class, module-qualified paths and the static
//!   functions of a class. A name that is not found is `E0005` (an
//!   undeclared name), never `E0006`, also if the literal never runs; a path
//!   into another module is checked like a written one (`E0066`, `E0067`,
//!   `E0068`). Functions, extern functions, static functions, classes and
//!   built-in names can be bound; a parameter, a compile-time binding (also
//!   on the left of a dependent path), a module and a precedence group, also
//!   through a path, are `E0086` (a marker on something that cannot be
//!   bound), and `#Self` of an anonymous class is
//!   `E0023` (not supported yet). Resolving a marked path records the same
//!   dependency keys as the written name (§10).
//! - **Bound tokens** (§6): a sequence's token of a marked path is one
//!   bound token that carries its referent, with the text `#helper` and its
//!   origin, the marked path in the literal. A literal without splices stays
//!   a constant; a literal with splices, `inject` and a later splice of the
//!   sequence keep the bound token unchanged. A marked path in a nested
//!   literal belongs to the nested literal.
//! - **At the insertion site** (§5, §6): the injected code is parsed with
//!   the bound token as a [`SyntaxKind::BoundName`](backseat_syntax::SyntaxKind::BoundName),
//!   which lowering records with its referent; a name or type name that is
//!   a bound name denotes its referent without a lookup, so no declaration
//!   of the insertion site shadows it, and neither `export` nor imports are
//!   checked again. The other checks apply, labeled at the bound token's
//!   origin: `E0007`, `E0008`, `E0048`, `E0050`, `E0051` and the type
//!   errors; a text-reading intrinsic (`read_env`) sees no identifier
//!   (`E0047`). Semantic messages name the referent, by its path in a
//!   diagnostic about another module (§7).
//! - **Bound attribute paths** (§6): a marked path as the path of an
//!   attribute, `[[#add_fields]]` in an injected class, is resolved where
//!   the literal is written like any other marked path (`E0005`, `E0007`
//!   there) and recorded with its referent. The attribute runs its referent
//!   as the handler (see [Attributes](#attributes)), with the checks of a
//!   handler (`E0023`, `E0074`) but no lookup at the insertion site.
//! - **Unresolved names in injected code** (§11): a plain name of code
//!   injected from a literal of another module that is not found gets the
//!   help ``bind it where the literal is written: `#helper` `` whenever a
//!   marker at the literal's top level could bind it.
//!
//! # Transformers and expansion
//!
//! An operator use (decision 0034-transformers-and-expansion) is expanded
//! by the transformer that its declaration references:
//!
//! - **The reference** (§1, §2): the declaration's name or path resolves in
//!   the declaring module to a function with the signature
//!   `(TokenSequence, TokenSequence) ~> TokenSequence` (infix) or
//!   `(TokenSequence) ~> TokenSequence` (prefix); anything else is `E0084`
//!   (not a transformer), a name that is not found `E0005`, a path
//!   `E0066`–`E0068`. It is checked once per declaration after
//!   construction; the uses of a failed reference, or of a transformer with
//!   errors, are error nodes without diagnostics of their own.
//! - **Expansion** (§3–§5): when the root expression that holds a use is
//!   checked, each outermost use is expanded with the uses in its output,
//!   outside-in and level by level. A run receives the tokens of each
//!   operand in an invisible group; its output is parsed as one expression
//!   with the operator set of the insertion site (the module of the written
//!   use) and linked from the use as a detached subtree with
//!   [`Provenance::Expanded`](backseat_ast::Provenance::Expanded).
//!   `dump ast` stays unexpanded; the BIR is built from the expansions.
//! - **Runs** (§5–§7): a run is granted nothing (`E0045`, with the note
//!   ``transformers are granted nothing``), cannot inject (`E0049`) and
//!   cannot call extern functions (`E0050`); it counts as one level of
//!   nesting of evaluations (`E0044`). All runs of an outermost use share
//!   one step budget (`E0042`, with the note ``all expansions of this use
//!   share one budget of N steps``), to which each token of a run's output
//!   (not whitespace or comments) is charged as 100 steps, so an output that
//!   doubles at each level ends with `E0042` too; each has its own
//!   call-depth limit
//!   (`E0043`); more than 256 levels are `E0025`. During construction, a run
//!   is a request into the module of the transformer: a cycle is `E0041`,
//!   and so is an expansion whose transformer needs it. A canceled run
//!   memoizes nothing.
//! - **Caching** (§8): the expansion of an outermost use is a derived
//!   result with a dependency record, reused while valid.
//! - **Labels** (§11): see the table in [Diagnostics](#diagnostics).
//!
//! # Type values
//!
//! A type is a compile-time value of the compile-time-only type `Type`
//! (decision 0020-classes-and-type-values, §6): a type name in an expression
//! (`I32`, `Unit`, `TokenSequence`, `Type`) is a value of type `Type`, not
//! `E0008`, which is now only an intrinsic that is not called. A type value is
//! treated like a token sequence:
//!
//! - **Values:** BIR builds a type name as the constant of its
//!   [`TypeHandle`] (`%1 = const I32: Type`), the interpreter's value of it
//!   is an opaque [`Value::Type`], and [`Database::type_for_handle`] resolves a
//!   handle to its [`Type`]. The handles of the built-in types are fixed.
//! - **Uses:** a type is not callable (`` `I32` of type `Type` is not
//!   callable``, `E0011`) and cannot be transferred to runtime (`E0039`); a
//!   `comptime let` that binds one is compile-time-only like every binding
//!   (`E0038`). Where a `Unit` value is expected, the type `Unit` itself is
//!   `E0012` with the help ``the unit value is written `unit` ``.
//! - **Compile-time-only functions:** a function whose signature involves
//!   `Type` is compile-time-only. In the runtime call graph, a call of it is
//!   `E0048` (note: `` `Make` returns a `Type`, which exists only at compile
//!   time``; help: ``call it in a type position, e.g. `x: Make()`, or inside
//!   `comptime` ``, or ``call it inside `comptime` `` for a function that
//!   takes but does not return a type), as is a type name used as a value (`a type can only be
//!   used as a value at compile time`, label "used as a value at runtime
//!   here", help: ``a type can be used in a type position or inside
//!   `comptime` ``). A function whose signature also involves
//!   `TokenSequence` keeps the help of token sequences. Code generation gives such a function a body that traps.
//! - **Extern functions:** `Type` in the signature of an extern function,
//!   written or as the value of a type position, is `E0053` (note: `types
//!   exist only at compile time`).
//! - **Header sites** (decision 0020, §7): each parameter or return type of a
//!   function or extern declaration that contains a call, `function f(x:
//!   Pick()) ~> I32`, is an evaluation site ([`EvaluationSite::Type`]) whose
//!   unit `type@L:C` returns `Type`; the whole type position is one site,
//!   also with nested calls. Its expressions are checked in a compile-time
//!   context in which the function's parameters are not visible (`E0005`),
//!   and its value must have type `Type`, otherwise ``expected a type, found
//!   a value of type `I32` `` (`E0007`, label "evaluated at compile time
//!   here"). A site is evaluated when the function's signature is first
//!   needed, to check the function or a call of it, at most once per
//!   revision. A site that fails is reported there; the type position then
//!   has the error type, so nothing follows from it. The diagnostics of a
//!   header site that a compile-time block needed are kept with the block's
//!   other kept diagnostics, labeled "needed when this compile-time block
//!   runs".
//!
//! # Anonymous classes and factories
//!
//! Decision 0022-factories-and-identity, §1–§5, §9 (#337):
//!
//! - **Creation:** an anonymous class expression `class { … }` has type
//!   `Type`; each evaluation creates a new type ([`Type::Anonymous`]) in
//!   three steps of the class terminator: the type exists first and `Self`
//!   denotes it, the members are appended in member order with the evaluated
//!   types of their type positions (a field's type, a static function's
//!   parameter and return types), and the self-containment check completes
//!   it. Reflection on a type being created sees the fields appended so far.
//!   A creation that fails logs nothing, and its type is never returned.
//! - **Where:** in compile-time contexts, the bodies of compile-time-only
//!   functions and type positions (a type position with a class expression
//!   is a site `type@L:C`); reachable at runtime it is `E0048`.
//! - **Scope of the members:** the member type positions are resolved in the
//!   scope of the class expression, with the enclosing parameters and
//!   bindings and `Self`; the bodies of its static functions are resolved
//!   like module-level functions with `Self`, and a name that only an
//!   enclosing parameter or binding has is `E0005` with a note (and a help
//!   if it holds a type). A path whose left side is the anonymous `Self` in a
//!   member type position is `E0023`. Static errors are reported once, when
//!   the enclosing function is checked.
//! - **The creation log:** a creation belongs to the innermost unit that
//!   evaluates it (a site or a block's run) and is its `k`-th creation of the
//!   run. A later analysis that reaches the same occurrence with the same
//!   class expression re-creates the logged type and reuses it if the member
//!   types are the same handles; otherwise a new type replaces the entry. The
//!   log belongs to the input revision.
//! - **Names:** a created type is printed `class@L:C`, with `#n` when the
//!   class expressions at that source position created several logged types,
//!   in the fixed order of the owning units in source order, copies of
//!   injected code by their injection, and occurrences.
//! - **Compile-time-only functions:** their `comptime` code and `comptime
//!   let` bindings are evaluated per call, in their own BIR; they have no
//!   units, and `E0038`, `E0039` and `E0054` are not reported there. Their
//!   bodies are checked in two phases (see
//!   [Dependent paths](#dependent-paths)).
//! - **Self-containing classes:** a class that contains itself by value is
//!   `E0061`: for declared classes once per cycle after the last block, for a
//!   created type at the completion of its creation.
//! - **Static functions of created types:** a path whose left side is a
//!   complete created type, also `Self` in the bodies of the class's static
//!   functions, calls the function with the signature from the creation.
//!   Its body is checked and
//!   its `comptime` code evaluated once per created type, when it is first
//!   requested, in a separate analysis per type in which `Self` is that type;
//!   the units of its sites are named `class@L:C#n::comptime@L:C`. A body
//!   that is never requested is not checked. A diagnostic of such a body has
//!   the note ``in `get` of `class@2:5#1` ``, also in the expansion of an
//!   operator use in the body, whose code lies in the transformer's
//!   literal; identical diagnostics of
//!   several types are reported once, for the first type. The functions that
//!   the program calls at runtime are lowered after the declared functions,
//!   with internal linkage and the symbol `class@L:C#n::get`. Unresolved
//!   names in such bodies (`E0005`) and the naming convention of the members
//!   (`E0055`) are checked once, with the code around the class, also for a
//!   class in a compile-time block.
//! - **Printed names:** diagnostics, unit names and dumps print created types
//!   and units as they stand at the end of the analysis: a name is recorded
//!   as a marker when the diagnostic is created and rendered when the
//!   diagnostics are reported, so a later creation that adds `#n` is shown.
//! - **`Memoize`** (§8, #338): `Memoize(Box)` has the compile-time-only type
//!   `Memoize(Box)`, which names the factory; its argument must name a
//!   function that returns `Type` and whose parameters are `Type` or `I32`,
//!   otherwise it is `E0060`. A module-qualified path that names a
//!   declaration is a name of it (`Memoize(shapes::Box)`, decision
//!   0025-modules-imports-and-the-scheduler, §7, #443); any other path is
//!   `E0023` only. A call of a memoized
//!   factory, directly or through a `comptime let` binding (no `E0040`), is
//!   checked against the factory and returns `Type`; in BIR it is the
//!   intrinsic `Memoize` with the factory as its first operand. The memo
//!   table of the input revision maps each key (the arguments) to an entry:
//!   a hit returns the recorded type and creates nothing; a miss runs the
//!   factory as a nested evaluation that owns its creations and counts as one
//!   level of nesting. A failed miss is cached with its diagnostic, which is
//!   reported once with ``first called with `(I32)` here`` on the key's first
//!   call in the fixed order; a failure from the nesting limit, a
//!   cancellation or a cycle is not cached. A call that re-enters a running
//!   miss of its own key is `E0060`, reported once per cycle. The types of a
//!   memo entry are numbered at the first call of its key.
//!
//! # Classes and paths
//!
//! Declared classes (decision 0020-classes-and-type-values, §1, §3–§9, §13;
//! #333):
//!
//! - **Namespace:** classes share the file's namespace with functions and
//!   extern functions; a class and another declaration with its name is
//!   `E0004` (``class `P` is defined more than once`` for two classes, the
//!   neutral ``the name `P` is defined more than once`` across kinds). The
//!   fields and static functions of a class share one member namespace,
//!   whose later duplicate in member order is `E0004`. A declared class
//!   named `Type` takes precedence over the built-in `Type`.
//! - **Types:** a declared class is the type [`Type::Class`], keyed by its
//!   declaration's [`ClassId`](backseat_ast::ClassId); its name as an
//!   expression is a type value, printed by name. A class type as a
//!   parameter or return type is a class value (`E0058`), reported once the
//!   type position's value is known; the signature has the error type
//!   there. Calling a class is `E0011` with the note ``classes have no
//!   constructors yet``.
//! - **Fields:** any type may be a field's type. A field type with a call is
//!   an evaluation site `type@L:C`, evaluated once per revision when the
//!   construction fixes it (see [Class construction](#class-construction));
//!   the errors of every field type are reported. A field is never
//!   found by a plain name (`E0005` with a note inside its class).
//! - **Static functions** are functions of the program (see
//!   [`Database::function_name`] for their qualified name `Point::seen`),
//!   checked like module-level functions with `Self` in scope, callable at
//!   runtime and at compile time. A plain name inside a class does not find
//!   the class's members (`E0005`, with the help ``use `Self::helper()` ``
//!   for a static function that is called, ``use `Self::helper(…)` `` if the
//!   call has arguments). A static `main` is not the entry point. In the
//!   program table, a class's static functions are numbered at the class's
//!   position, in member order.
//! - **`Self`** denotes the enclosing class in field types, headers and
//!   bodies, looked up before bindings and parameters; outside every class
//!   it is `E0005` or `E0006` with the note `` `Self` is only available
//!   inside a class ``.
//! - **Paths** `Left::name(…)` call the static function `name` of the class
//!   that the left side denotes. A left side that is a name is resolved like
//!   a type name (`E0006`, `E0007`; a parameter is `E0054`); a left side that
//!   is a call is a site: in runtime code a unit `type@L:C` of its own, in a
//!   compile-time context (a type position, a `comptime` operand, a `comptime
//!   let` initializer, a block body) evaluated while the enclosing unit runs,
//!   whose failures carry the enclosing unit's label. Once the left side's
//!   value is known, a type that is not a class or a class without the static
//!   function is `E0059`. A path that is not called is `E0023`. In the body
//!   of a compile-time-only function, a parameter, binding, call or chain on
//!   the left is a dependent path, looked up per call (see
//!   [Dependent paths](#dependent-paths)).
//!
//! **No cascades:** nothing is reported for the error type. A callee with
//! the error type produces neither "not callable" nor an argument count
//! error, and an erroneous return type or tail expression produces neither
//! a mismatch nor a missing tail expression. An argument with the error
//! type does not suppress the argument count error of its call, because
//! the count is still known (`answer(missing)` reports the unresolved name
//! and the argument count); only a malformed argument list does. A
//! parameter whose type has an error is kept in the scope with the error
//! type: neither its uses nor the arguments passed to it are reported. A
//! call of a function whose signature has an error makes the caller's BIR
//! unavailable without a diagnostic of its own (decision
//! 0017-first-output-slice, §11).
//!
//! # Dependent paths
//!
//! Decision 0029-parameter-dependent-paths (#431): two-phase checking of
//! the bodies of compile-time-only functions.
//!
//! - **Dependent paths** (§2): in such a body, a path whose left side is a
//!   parameter, a `comptime let` binding, a call or a chain is dependent:
//!   its static function is looked up each time the function runs. The left
//!   side must have the static type `Type`, otherwise it is `E0007`
//!   ("expected a type"); the anonymous `Self` in field types and headers
//!   stays `E0023`.
//! - **Two phases** (§3): the static phase checks the body once, with the
//!   types that are known in advance, and builds one BIR; its errors are
//!   reported once, whether the function is called never or many times, and
//!   a call of a function with errors fails without a diagnostic of its own.
//!   The per-call phase is the evaluation of that BIR with the arguments of
//!   the call; nothing is checked again.
//! - **Known per call** (§3, §13): the call of a dependent path, and a
//!   binding or tail initialized by one, has the semantic type
//!   [`Type::PerCall`], printed `known per call` on hover. It
//!   is compile-time-only and not an error type: no static check compares
//!   it, and nothing cascades from it. Calling such a value is `E0011` (``a
//!   value that is known per call is not a function``, note `no function can
//!   return a function yet`), also through a binding, where `E0040` would
//!   apply otherwise.
//! - **Check points** (§4, §5): wherever a static check would compare a
//!   value known per call with an expected type or form, the BIR checks it
//!   per call instead, with a numbered check point that records the use
//!   site: an argument against the parameter's type (`E0012`), the tail
//!   against the return type (`E0012`), a type position and the left side of
//!   `::` against `Type` (`E0007`), and a splice against the spliceable
//!   values (`E0057`). A binding and a statement check nothing.
//! - **The lookup** (§6, §7): the host looks up the static function on the
//!   type value: a declared class as it stands (decision 0021-reflection,
//!   §10), worded ``no static function `Make` in class `P` so far`` while
//!   the class is incomplete; a created type only when it is complete,
//!   otherwise ``class `class@3:5` is still being created; its static
//!   functions can be called once it is complete``; a built-in type has no
//!   static functions. A class of another module needs no `export`; the
//!   lookup is a request into its module, which is constructed first if it
//!   has not started, read if it is Finalized, and closes a cycle `E0041` if
//!   it is still being constructed, with the lookup's step in the chain. The
//!   found function's arguments are checked against its parameters (`E0010`,
//!   `E0012`).
//! - **Per-call diagnostics** (§9): an evaluation stops at its first failing
//!   check or lookup and reports one diagnostic with the static code and
//!   message, the primary label at the use site, a secondary label naming
//!   what was found (``T::make()` returns `I32` here (`T` is `Point`)``, or
//!   `` `T` is `Plain` here `` on the left side for `E0059`), then the
//!   call-stack and site labels, the block's labels or the hook labels. A
//!   class of another module than the code of the lookup is named by its
//!   path. A per-call `E0059` in a block's or field type's evaluation, and
//!   in a memo miss, is kept and rendered with the hints of decision
//!   0021-reflection, §14 for the class that the lookup looked in.
//! - **Dependency records** (§10): the result of an evaluation that made a
//!   lookup in a declared class of a module that is not Finalized records
//!   the member slot (class, name), found or not, and the class's
//!   completeness key when the "so far" wording was used; lookups on
//!   created types and on classes of Finalized modules record nothing.
//!   Check points read nothing.
//! - **`Memoize` and creations** (§10): a failed check during a creation
//!   fails the creation, which logs nothing; a memo miss caches a per-call
//!   failure and reports it once.
//! - **Hook handlers** (§11): a handler `add_tag(T: Type)` may use dependent
//!   paths (`inject(T::tokens());`, `T::register();`); a failing run reports
//!   one diagnostic per class in the shape of decision
//!   0026-initialization-hooks-and-edit-ownership, §9, and rolls back.
//! - **Naming** (§12): a binding initialized by a dependent path call takes
//!   the case of the path's last segment (`E0055` with the note `` `x` holds
//!   the result of `T::Get`, whose name starts with an uppercase letter ``);
//!   a binding initialized from such a binding inherits its case.
//!
//! # Class construction
//!
//! A class is built in source order (decision 0021-reflection, §9–§11;
//! #336):
//!
//! - **Blocks of a class** run in the walk order of all blocks, with `Self`
//!   in scope; their injections are members of the class, inserted after
//!   the block. While a block runs, the class has the members written before
//!   its first unfinished block and every member injected so far; the
//!   members written after it are introduced when the block finishes.
//! - **Field types** are fixed in member order when the construction
//!   reaches them, or earlier by the first block or field type that asks
//!   for them, which fixes every earlier field first. A field type that
//!   asks for its own field or a later one of its class is a cycle
//!   (`E0041`, ``needs the type of field `b` ``, note `cycle: type@2:8 →
//!   type@3:8 → type@2:8`). A fixed type and its diagnostics are recorded
//!   and survive the construction's events; `inject` in a field
//!   type is `E0049`.
//! - **Reflection:** `field_count(T)`, `FieldType(T, i)` and
//!   `field_name(T, i)` answer from the class's current state, `0` fields
//!   for any other type; an index out of range is `E0056`. `same_type(A, B)`
//!   compares type values in the interpreter.
//!
//! # Naming convention
//!
//! The naming convention is enforced as an error for both halves (`E0055`;
//! decision 0019-milestone-3b-plan, §12, decision
//! 0020-classes-and-type-values, §5, §10; #334). A name that denotes a type
//! starts with an uppercase letter: a class, a function or static function
//! whose return type is `Type`, a parameter of type `Type` and a `comptime
//! let` binding whose initializer has type `Type` or is a function that
//! returns `Type` (`comptime let F = Pick;`). Every other name starts with a
//! lowercase letter: other functions, static functions, parameters and
//! bindings, and every field, whatever its type.
//!
//! - **Case of a name:** the first character that is not `_` decides; it is
//!   uppercase if it has the Unicode property `Uppercase` or is titlecase,
//!   lowercase if it has the property `Lowercase`. A caseless deciding
//!   character (`名前`), or none (`_1`), satisfies both rules.
//! - **Exceptions:** extern function names (C symbols), the name of the
//!   module-level `main` (whose signature `E0003` checks) and names whose
//!   type has an error (an erroneous return type, parameter type, field type
//!   or initializer, or a class as a parameter or return type, `E0058`) are
//!   not checked. Injected declarations are checked like written ones.
//! - **`Self`:** a declaration named `Self` (a class, a function, a static
//!   function, an extern function, a field, a parameter or a binding) is
//!   `E0055` with its own message. It is otherwise checked normally, and
//!   outside a class its uses resolve to it.
//! - **Help:** ``rename it to `Point` ``, with the deciding letter converted
//!   by the full Unicode case mapping (`ß` becomes `SS`); if that gives a
//!   keyword, `Self` or the same name (a letter without the other case),
//!   the help is `choose another name`, with a note that says why. A note
//!   gives the reason wherever the type decides the case: `` `box` returns
//!   `Type`, so it names a type ``, `` `Make` returns `I32`, not `Type` ``,
//!   `` `X` has type `I32`, not `Type` ``, `` `A` holds an `I32`, not a
//!   `Type` ``. Classes and fields have a fixed case and get no such note.
//! - **Names from a splice:** a name that came into an injected declaration
//!   through a splice `$(…)` ([`Provenance::splice`](backseat_ast::Provenance::splice);
//!   see [Splices](#splices)) is not written where it is declared, so it gets
//!   no rename help, only the note `the name comes from this splice` (owner
//!   preference 2 on #334). A name taken over from another literal is
//!   labeled where it was written, and the splice gets the label "the name
//!   comes from this splice"; a name the splice created (a type's name) is
//!   labeled at the splice itself.
//! - **Independence:** the convention is checked apart from the other checks
//!   of a declaration, so a violation is no error of the function's own
//!   ([`Database::function_bir`]): the function is still built and
//!   evaluated, and nothing else is reported because of it. Independent
//!   errors are all reported: `function P() ~> I32` beside `class P` is
//!   `E0004` and `E0055`.
//!
//! # Capability gate
//!
//! The intrinsic `read_env(TokenSequence) ~> I32` reads an environment
//! variable at compile time, through the capability gate of the
//! [`ExecutionPolicy`] (decision 0015-capability-gate, §1–§6). Its argument
//! names the variable: `` read_env(`{ PORT }`) `` reads `PORT`.
//!
//! - **Compile-time only:** a call of an intrinsic is a compile-time-only
//!   operation, like a call of a compile-time-only function: a call that the
//!   runtime call graph reaches is reported (`E0048`, see
//!   [Token sequences](#token-sequences)), and a function containing one
//!   gets a body that traps in native code. In BIR, the call is an intrinsic
//!   terminator (`%0 = intrinsic read_env(const tokens0) on_return bb1`).
//! - **Order of the checks:** the interpreter asks the host, which checks,
//!   in this order: the form of the argument, exactly one non-trivia token
//!   that is an identifier, the variable's name (otherwise `E0047`); the
//!   gate, the capability `Capability::ReadEnv(name)` in the policy's
//!   `capabilities` (otherwise `E0045`, and the environment is not read);
//!   the read; and the value, a decimal `I32` with an optional `-` and
//!   without whitespace (otherwise `E0046`, also for an unset variable or a
//!   value that is not valid Unicode). A refused read fails the evaluation,
//!   or rolls back the block, that executes it. Values never appear in a
//!   diagnostic.
//! - **Read log:** within a revision, each variable is read from the
//!   [`Environment`] at most once; the answer, also "not set", is recorded,
//!   and every later read of the variable uses it. The log is not rolled
//!   back with a block, survives cancellation and the repetition of an
//!   abandoned run, and is cleared with every input change, so a new
//!   revision reads again (decision 0015, §6). A run that is repeated
//!   therefore sees the same answers and never reads twice.
//! - **Provider:** the database never reads the process environment itself.
//!   [`Environment`] is implemented for a fixed
//!   [`BTreeMap<String, String>`](std::collections::BTreeMap), for tests.
//!
//! # Entry point
//!
//! Entry-point validation (decision 0006-entry-point-and-linking, §2) is a
//! separate query, [`Database::entry_point_diagnostics`]. Every Milestone 1
//! program is an executable, so `check` and `build` both run it, and
//! [`Database::diagnostics`] includes its diagnostics. A file must declare a
//! function `main` that returns `I32`; in a project, the entry point is
//! `function main` of `src/main.bs` (decision
//! 0025-modules-imports-and-the-scheduler, §5), a module-level `main` of
//! another module is an ordinary function, and an exported entry point is
//! `E0071`, in a single file too; a duplicate `main` is reported by the
//! duplicate check, and an erroneous return type is not reported again;
//! `function main() ~> Unit` is reported (decision 0013-compile-time-blocks,
//! §4). A
//! missing `main` is not reported if a function of the file has no name (a
//! syntax error), because that function may be the intended `main`, nor if
//! the `main` of the file is an extern function, which is `E0053` (decision
//! 0017-first-output-slice, §6).
//!
//! # Diagnostics
//!
//! [`Database::diagnostics`] returns all diagnostics of the file in one
//! list: the syntax diagnostics of the input and the semantic diagnostics.
//! It is memoized per revision and sorted by the start of the primary
//! label, which for a lowered file is source order. The sort is stable,
//! with the syntax diagnostics first: at the same position, syntax
//! diagnostics come before semantic ones, each keeping its own order, and
//! diagnostics without a primary label come last.
//! [`Database::semantic_diagnostics`] returns only the semantic ones,
//! sorted the same way (at the same position in the order in which they
//! are found).
//!
//! Entry-point validation reports:
//!
//! | Code | Problem | Message | Primary label | Secondary label |
//! | --- | --- | --- | --- | --- |
//! | `E0001` | No `main` function | ``no `main` function found`` (help: ``add `function main() ~> I32 { … }` ``; one note per static function named `main`, in source order: `` `P::main` is a static function of `P`, not the entry point ``) | empty, at the end of the file | |
//! | `E0002` | `main` has parameters, also erroneous ones (decision 0017-first-output-slice, §2); not if the parameter list has no `)`, which is only a syntax error (decision 0005, §10, #311) | `` `main` must not have parameters`` (help: ``remove the parameters: `function main() ~> I32 { … }` ``) | the parameter list, from `(` to `)`: "expected no parameters" | |
//! | `E0003` | `main` does not return `I32` (`Unit`, `TokenSequence`) | `` `main` must return `I32` `` | the return type | |
//! | `E0001` | Project without `src/main.bs` or without `main` in it (decision 0025-modules-imports-and-the-scheduler, §5) | ``no `main` function found`` (without `src/main.bs`: note ``the entry point is `function main` in `src/main.bs`, which does not exist``, help ``add `src/main.bs` with `function main() ~> I32 { … }` ``; one note per other module with a module-level `main`: ``function `main` of module `a` is not the entry point``) | the end of `src/main.bs`, or the project declaration: "this project has no entry point" | |
//! | `E0071` | Exported entry point (owner R9.12, R10) | `the entry point cannot be exported` (help: ``remove `export` ``) | `export`: "the entry point" | |
//!
//! A `main` with a `TokenSequence` parameter gets only `E0002`, no
//! `E0048`.
//!
//! Name resolution reports:
//!
//! | Code | Problem | Message | Primary label | Secondary label |
//! | --- | --- | --- | --- | --- |
//! | `E0004` | Duplicate function or extern function, in any combination (decision 0017-first-output-slice, §6) | ``function `f` is defined more than once`` (help: `functions cannot be overloaded; rename one of them`) | the duplicate's name: "declared again here" ("injected again here" if injected) | the first declaration's name: "first defined here" ("first injected here" if injected) |
//! | `E0004` | Duplicate parameter, also of an extern declaration (decision 0017-first-output-slice, §2) | ``parameter `a` is declared more than once`` | the duplicate's name: "declared again here" | the first parameter's name: "first declared here" |
//! | `E0004` | Duplicate class, or a class and a function or extern function (decision 0020-classes-and-type-values, §1) | ``class `P` is defined more than once``; across kinds ``the name `P` is defined more than once`` (help: `rename one of them`) | the duplicate's name: "declared again here" ("injected again here" if injected) | the first declaration's name: "first defined here" ("first injected here" if injected) |
//! | `E0004` | Duplicate member of a class | ``field `x` is declared more than once`` (labels "duplicate field", "first declared here"), ``static function `f` is defined more than once`` (help: `functions cannot be overloaded; rename one of them`), for a field and a static function ``the name `x` is defined more than once`` (help: `rename one of them`) | the duplicate's name | the first member's name |
//! | `E0005` | Unresolved name in an expression | ``cannot find `f` in this file`` (note for `Self` outside every class: `` `Self` is only available inside a class ``; help for a static function of the enclosing class that is called: ``use `Self::helper()` ``, ``use `Self::helper(…)` `` if the call has arguments, none if the name is not called; note for a field of it, naming the code that has no object: `` `x` is a field of `Counter`; a static function has no object whose fields it could read `` (`a compile-time block`, `a type position`)) | the name | |
//! | `E0006` | Unknown type name, of a parameter, the return type, a field or the left side of a path | ``unknown type `i32` `` (note for `Self` outside every class: `` `Self` is only available inside a class ``) | the type name | |
//! | `E0007` | Type name that denotes a function or an intrinsic | ``expected a type, found function `f` ``, ``expected a type, found intrinsic `read_env` `` | the type name (for an intrinsic: "expected a type, found an intrinsic") | the function's name |
//! | `E0007` | Type name that denotes a precedence group (decision 0032, §6) | ``expected a type, found precedence group `Additive` `` | the type name: "expected a type, found a precedence group" | |
//! | `E0008` | Precedence group in an expression, by name or path (decision 0032, §6; #526) | ``precedence group `Additive` is not a value``, for a path as written: ``precedence group `core::Additive` is not a value`` (note: `precedence groups are named only in operator and precedence declarations`) | the name or path: "a precedence group" | |
//! | `E0008` | Intrinsic in an expression that is not called, also named by a path (#526) | ``intrinsic `read_env` is not a value`` (help: ``call it: `read_env(…)` ``, with the path as written: ``call it: `core::read_env(…)` ``) | the name or path: "intrinsics can only be called" | |
//! | `E0038` | Compile-time-only binding used in a runtime context | `` `value` is a compile-time-only binding and cannot be used at runtime`` (help, only for a binding of type `I32`, the only type that can be transferred: ``transfer its value to runtime with `comptime value` ``) | the name: "used at runtime here" | the binding's name: "bound at compile time here" |
//! | `E0053` | Extern function named `main` (decision 0017-first-output-slice, §6, §11) | ``an extern function cannot be named `main` `` (note: ``the symbol `main` is generated by the compiler and calls the Backseat `main` ``) | the name: "reserved for the entry point" | |
//! | `E0053` | `Unit` parameter of an extern function (§3) | ``type `Unit` cannot be the type of a parameter of an extern function`` (help: `remove the parameter`) | the type: "no C parameter type" | |
//! | `E0053` | `TokenSequence` in the signature of an extern function (§3) | ``type `TokenSequence` cannot be used in an extern function`` (note: `token sequences exist only at compile time`) | the type: "no C type" | |
//! | `E0053` | `Type` in the signature of an extern function, also as the value of a type position (decision 0020-classes-and-type-values, §6) | ``type `Type` cannot be used in an extern function`` (note: `types exist only at compile time`) | the type: "no C type" | |
//! | `E0054` | Parameter used in a compile-time context (decision 0017-first-output-slice, §2, §11), also on the left of a path | ``parameter `x` cannot be used at compile time`` (note: `a parameter has a value only while its function runs`; help, not on the left of a path, where a type is expected: `pass the value as an argument of the function that is called at compile time`) | the name: "a runtime value" | the `comptime` of the `comptime` expression or `comptime let` that starts the context, or the path: "compile-time context starts here" |
//! | `E0055` | A name that violates the naming convention (see [Naming convention](#naming-convention)); for a binding, once its initializer's type is known | ``class `point` must start with an uppercase letter``, ``field `X` must start with a lowercase letter``, ``static function `Make` must start with a lowercase letter``, ``parameter `t` of type `Type` must start with an uppercase letter``, ``binding `a` must start with an uppercase letter`` (help: ``rename it to `Point` ``, or `choose another name` with a note such as `` `unit` is a keyword ``; note where the type decides: `` `box` returns `Type`, so it names a type ``, `` `t` has type `Type` ``, `` `a` holds a `Type` ``, `` `f` holds the function `Pick`, which returns `Type` ``, `` `Make` returns `I32`, not `Type` ``, `` `X` has type `I32`, not `Type` ``, `` `A` holds an `I32`, not a `Type` ``, `` `F` holds the function `answer`, which does not return `Type` ``; for a name from a splice no help and the note `the name comes from this splice`) | the name: "expected an uppercase first letter" or "expected a lowercase first letter" | the splice a name was taken over through: "the name comes from this splice" |
//! | `E0055` | A declaration named `Self` (decision 0020-classes-and-type-values, §5) | `` the name `Self` is reserved for the enclosing class `` (help: `choose another name`) | the name: "reserved name" | |
//! | `E0004` | Two imports of one name, or a declaration named like an import (decision 0025-modules-imports-and-the-scheduler, §6) | ``the name `x` is defined more than once`` | the later import: "imported again here"; the declaration: "declared again here" | the first import: "first imported here" |
//! | `E0004` | Module-level declaration named like a child module (§4) | ``the name `x` is also the name of the module `a::x` `` (note: `a module's declarations and its child modules share one namespace`; help: ``rename the function or the module``) | the name: "also a module" | |
//! | `E0005`, `E0006` | Unknown name that another module exports (§6) | as above (help: ``import it: `import m::x;` ``, or note: ``exported by `a` and `b` ``, with one suggestion per exporting module, decision 0028 §10; for a top-level module: note `` `x` is a module, which is not a value `` / ``a type``) | the name | |
//! | `E0023` | Unsupported import or path (§6, §7) | `importing class members is not supported yet`, `importing modules is not supported yet`, `relative imports are not supported yet`, `relative paths are not supported yet`, `modules are not values or types` | the segment or path | |
//! | `E0065` | Import in a single file (§6) | `imports are not available in a single file` (note: ``a single source file is compiled on its own; a project is a directory with `project.bs` and its modules in `src/` ``) | the import | |
//! | `E0066` | Missing module or declaration (§6, §7) | ``no module `shape` in this project``, ``no declaration `Pointt` in module `shapes` `` | the first missing segment | |
//! | `E0067` | Declaration without `export` (§8) | ``class `Point` of module `shapes` is not exported`` (help: ``add `export` to its declaration``, except for a declaration of `core`, which a program cannot change; for an injected declaration a note instead, as injected declarations cannot be exported) | the name | the declaration: "declared here without `export`" |
//! | `E0068` | Ambiguous first segment of a path (§7) | ``the name `x` is ambiguous`` (notes on what it can be; help to rename the declaration, remove the import or import what is needed) | the segment: "ambiguous" | the declaration: "a name of this file" |
//! | `E0069` | Exported class that exposes a class without `export` in a field type (§8, owner R8.3) | ``exported class `S` exposes the class `H`, which is not exported`` (help: ``export `H` `` unless `H` is injected) | the field type: "not exported" | the class: "declared here without `export`" |
//! | `E0070` | Extern declarations of one C name with different signatures in several modules (§9, owner Q16), at each later declaration (module-path order, then position) | ``extern function `putchar` is declared with different signatures`` (note: `all declarations of a C function share one symbol`) | the later declaration's name: ``declared as `(c: I32) ~> Unit` here`` | the first declaration's name: ``first declared as `(c: I32) ~> I32` here`` |
//! | `E0058` | A class type as a parameter or return type of a function, static function or extern function, once the type position's value is known (decision 0020-classes-and-type-values, §9) | `class values are not supported yet` (note: `` `Point` is a class, and classes have no values yet ``; help for a parameter: ``pass the class itself as a compile-time parameter `T: Type` ``, for a return type: ``return the class itself, with the return type `Type` ``, none for an extern function, where `Type` is `E0053`) | the type position: "a class type" | |
//!
//! Type checking reports:
//!
//! | Code | Problem | Message | Primary label | Secondary label |
//! | --- | --- | --- | --- | --- |
//! | `E0009` | Integer literal above 2 147 483 647 | ``integer literal `0x8000_0000` is out of range for `I32` `` (note: ``the maximum value is 2147483647``; help, when the literal is the written operand of a prefix `-`: ``the smallest `I32` is written `-2147483647 - 1` ``) | the literal | |
//! | `E0010` | Call with the wrong number of arguments | ``function `pick` takes 2 arguments but 1 argument was supplied``, ``function `answer` takes 0 arguments but 1 argument was supplied``, ``intrinsic `read_env` takes 1 argument but 0 arguments were supplied`` | the argument list, from `(` to `)`: "expected 2 arguments", "expected no arguments" | the called function's name: "function defined here", for an extern function "function declared here"; none for an intrinsic |
//! | `E0011` | Call of a value that is not a function | `` `answer()` of type `I32` is not callable``, `` `unit` of type `Unit` is not callable``, `` `t` of type `TokenSequence` is not callable``, `` `I32` of type `Type` is not callable`` (note for a class: `classes have no constructors yet`) | the callee | |
//! | `E0012` | Tail expression of the wrong type | ``mismatched types: expected `I32`, found function `answer` ``, ``expected `Unit`, found `I32` `` or ``expected `I32`, found `TokenSequence` `` (help: ``call the function: `answer()` `` if the function has no parameters and calling it returns the expected type; ``the unit value is written `unit` `` if the tail expression is the type `Unit` and `Unit` is expected) | the tail expression | the return type |
//! | `E0012` | Argument of a function of the wrong type (decision 0017-first-output-slice, §2) | ``mismatched types: expected `I32`, found `Unit` `` (help: ``the unit value is written `unit` `` if the argument is the type `Unit` and `Unit` is expected) | the argument: ``expected `I32` `` | the parameter's type: "parameter declared here" |
//! | `E0012` | Argument of an intrinsic of the wrong type | ``mismatched types: expected `TokenSequence`, found `I32` `` (note: ``the parameter of `read_env` has type `TokenSequence` ``; for an intrinsic that `core`'s transformer calls for an operator use, ``the operands of `+` have type `I32` `` or ``the operand of `-` has type `I32` ``) | the argument: ``expected `TokenSequence` `` | |
//! | `E0013` | Body without a tail expression in a function that does not return `Unit` | ``missing tail expression: function `main` must return a value of type `I32` `` (``the function`` if it has no name) | the closing `}` | the return type; the `;` of the last statement if it is an expression statement of the return type: "remove this `;` to return the value" |
//! | `E0039` | Transfer of a value that is not `I32` to runtime | ``cannot transfer a value of type function `answer` to runtime``, ``cannot transfer a value of type `Unit` to runtime``, ``cannot transfer a value of type `TokenSequence` to runtime``, ``cannot transfer a value of type `Type` to runtime`` (note: ``only values of type `I32` can be transferred to runtime``) | the `comptime` expression: "evaluated at compile time" | |
//! | `E0007` | Type position with a call whose value is not a type (see [Type values](#type-values)) | ``expected a type, found a value of type `I32` ``, ``expected a type, found function `f` `` | the type position: "evaluated at compile time here" | |
//! | `E0007` | Left side of a path that is not a type (see [Classes and paths](#classes-and-paths)) | ``expected a type, found function `answer` ``, ``expected a type, found a value of type `I32` `` | the left side | |
//! | `E0059` | Path whose left side has no such static function | ``type `I32` has no static functions`` (note: `only classes have static functions`), ``no static function `seen` in class `Point` `` (note if a field has the name: `` `x` is a field of `Point`, not a static function ``) | the name after `::`: ``not a static function of `Point` `` | |
//! | `E0023` | Path whose left side is the `Self` of an anonymous class in a member type position (decision 0022-factories-and-identity, §4) | `paths that depend on a parameter are not supported yet` (note: `this type is only known when the class is created`) | the left side: "not known before the class is created" | |
//! | `E0023` | Path that is not called | `paths that are not called are not supported yet` | the path: "not called" | |
//! | `E0073` | Call of `on_class_complete` anywhere but directly in an initialization or a module-level block (decision 0026-initialization-hooks-and-edit-ownership, §3) | ``hooks can only be registered in `init` or in a module-level compile-time block`` | the call: ``registered in a function body``, ``registered in a class-level block``, ``registered in a `comptime` expression`` or ``registered inside another expression`` | |
//! | `E0007` | Left side of a dependent path whose static type is not `Type` (decision 0029-parameter-dependent-paths, §2) | ``expected a type, found a value of type `I32` `` | the left side: "expected a type" | |
//! | `E0011` | Call of a value known per call (decision 0029-parameter-dependent-paths, §4) | `a value that is known per call is not a function` (note: `no function can return a function yet`) | the callee: "known per call" | |
//! | `E0057` | Splice of a value of type `Unit`, a function or an extern function (decision 0021-reflection, §6; see [Splices](#splices)) | ``a value of type `Unit` cannot be spliced into a token sequence``, ``the function `main` cannot be spliced into a token sequence`` (note: ``only `I32`, `TokenSequence` and named types can be spliced``) | the splice from `$(` to its `)`: "cannot be spliced" | |
//! | `E0060` | Argument of `Memoize` that is no memoizable factory (decision 0022-factories-and-identity, §8) | ``function `answer` cannot be memoized: it does not return `Type` ``, ``function `Pick` cannot be memoized: its parameter `flag` has type `TokenSequence` ``, ``the intrinsic `FieldType` cannot be memoized``, ``a memoized factory cannot be memoized again``, ``the argument of `Memoize` must name a function`` (help, where the argument holds a function or a memoized factory: ``memoize the function itself: `Memoize(Box)` ``) | the argument: ``returns `I32` ``, ``has a parameter of type `TokenSequence` ``, "an intrinsic", "already a memoized factory", ``a binding of function `Box` `` | the parameter: "parameter declared here" |
//! | `E0040` | Call of a function through a compile-time-only binding (not a binding of a memoized factory) | ``calling a function through the compile-time binding `f` is not supported yet`` | the callee: "a binding of function `answer`" | |
//! | `E0051` | Call of an extern function outside an unsafe context (decision 0017-first-output-slice, §4, §11) | ``call of the unsafe function `putchar` requires an `unsafe` block`` (note: `the compiler cannot check what a C function does`; help: ``wrap the call in `unsafe { … }` ``) | the call: "call of an unsafe function" | the `unsafe` of the extern declaration: "declared unsafe here" (none if it is missing, `E0052`) |
//!
//! The runtime call graph reports (see [Token sequences](#token-sequences)):
//!
//! | Code | Problem | Message | Primary label | Secondary labels |
//! | --- | --- | --- | --- | --- |
//! | `E0048` | A call of a compile-time-only function reachable at runtime | `` `make` can only be called at compile time`` (notes: ``runtime call chain: main → emit``, `` `make` returns a `TokenSequence`, which exists only at compile time`` and, for its first `TokenSequence` parameter, `` `make` has the parameter `t` of type `TokenSequence`, which exists only at compile time``; help: ``call it from a compile-time block or a `comptime let` initializer, e.g. `comptime let tokens = make();` ``, with `value` for a function that does not return a token sequence and `make(…)` for a function with parameters, and the call as written for a static function of a created type (`Box()::make()`); for a function whose signature involves `Type` but not `TokenSequence`: ``call it in a type position, e.g. `x: Make()`, or inside `comptime` `` if it returns `Type`, otherwise ``call it inside `comptime` ``) | the call: "called at runtime here" | each call of the runtime chain, innermost first, at most 8: "`emit` is called at runtime here" |
//! | `E0048` | A type used as a value reachable at runtime (see [Type values](#type-values)) | `a type can only be used as a value at compile time` (note: the runtime call chain; help: ``a type can be used in a type position or inside `comptime` ``) | the name: "used as a value at runtime here" | as above |
//! | `E0048` | A token-sequence literal reachable at runtime | `a token sequence can only be created at compile time` (note: the runtime call chain; help: `create it in a function that only compile-time code calls`) | the literal: "created at runtime here" | as above |
//! | `E0048` | A call of a compile-time-only intrinsic (every intrinsic but the arithmetic ones) reachable at runtime | `` `read_env` can only be called at compile time`` (note: the runtime call chain; help: ``call it from a compile-time block or a `comptime` expression, e.g. `comptime port()` ``, naming the containing function if it is a declared function other than `main`, has no parameters and returns `I32`, otherwise the call itself if the intrinsic returns `I32`; otherwise the help of a function call of its return type: ``call it in a type position, e.g. `x: FieldType(P, 0)`, or inside `comptime` ``, ``call it from a compile-time block or a `comptime let` initializer, e.g. `comptime let tokens = field_name(P, 0);` ``) | the call: "called at runtime here" | as above |
//! | `E0048` | A call of `Memoize` or of a memoized factory reachable at runtime, one operation for `Memoize(Box)(I32)` | `` `Memoize` can only be called at compile time`` (note: the runtime call chain; help: ``call it in a type position, e.g. `x: Memoize(Box)(I32)`, or inside `comptime` ``) | the call: "called at runtime here" | as above |
//! | `E0048` | A call of `inject` reachable at runtime | `` `inject` can only be called at compile time`` (note: the runtime call chain; help: ``call it from a `comptime { … }` block``) | the call: "called at runtime here" | as above |
//! | `E0048` | An anonymous class expression reachable at runtime (see [Anonymous classes and factories](#anonymous-classes-and-factories)) | `a class can only be created at compile time` (note: the runtime call chain; help: ``create it in a type position, inside `comptime`, or in a function that returns `Type` ``) | the `class` keyword: "created at runtime here" | the calls of the chain |
//!
//! The note names the whole chain from `main`, also `main` alone; a chain of
//! more than eight functions is shortened like the note of `E0044`.
//!
//! After the last block, the declared classes that contain themselves are
//! `E0061` (``class `A` contains itself``), once per strongly connected
//! component of the containment graph, at the class that comes first in
//! source order, on its first field on a cycle ("contains `B`"), with a label
//! on each further field of the shortest cycle ("`B` contains `A` here"), the
//! note ``cycle: A.b → B.a → A`` and the help of a created type's `E0061`.
//!
//! Compile-time evaluation reports (see
//! [Compile-time evaluation](#compile-time-evaluation)):
//!
//! | Code | Problem | Message | Primary label | Secondary labels |
//! | --- | --- | --- | --- | --- |
//! | `E0041` | An evaluation depends on its own result (cycle); in a project, a cycle of requests across modules (decision 0025-modules-imports-and-the-scheduler, §14) | `compile-time evaluation depends on its own result` (note: ``cycle: f → g → f``); across modules ``circular compile-time dependency between modules `a` and `b` `` (`` `a`, `b` and `c` ``; note: ``cycle: a::comptime@5:1 → module b → b::comptime@5:1 → module a``) | across modules: the request of the cycle's first unit in module-path order, then source order, ``needs module `b` finalized``; otherwise the cycle's first evaluation in source order: the text of the first step, ``needs the checked body of `g` `` | across modules: every other request of the cycle, ``needs module `a` finalized``; otherwise each further step on the call that requested the body, the last one ``needs the checked body of `f`, which is still being checked``; a step through a header site on the call that needs the signature: ``needs the signature of `f` `` (note: ``cycle: type@2:15 → Pick → type@2:15``); a step through a field type on that type: ``needs the type of field `b` `` |
//! | `E0042` | An evaluation or a block's run exhausted its step budget | `compile-time evaluation exceeded its budget of 10000000 steps` (help: `this may be endless recursion or a very long computation`; the language has no loops yet) | the evaluation, or the block's `comptime`: "evaluated at compile time here" | the call stack |
//! | `E0043` | An evaluation or a block's run exceeded the call-depth limit | `compile-time evaluation exceeded the call depth limit of 1024` (help: `this may be endless recursion`) | the evaluation, or the block's `comptime`: "evaluated at compile time here" | the call stack |
//! | `E0044` | An evaluation or a block's run is nested more deeply than the nesting limit | `compile-time evaluation is nested more than 64 levels deep` (note: `nesting: f6 → f7 → f8 → … → f70 (65 levels)`, from a block `nesting: comptime@7:1 → f0 → f1 (3 levels)`, across a nested construction `nesting: a::comptime@3:1 → module b → b::comptime@5:1 → f (3 levels)`; help: `a function evaluated at compile time evaluates further compile-time code`) | the evaluation, or the block's `comptime`: "evaluated at compile time here" | |
//! | `E0056` | `FieldType` or `field_name` with an index out of range (decision 0021-reflection, §1, §10) | ``field index 2 is out of range for `P`, which has 2 fields`` (`has no fields`, `has 1 field`; `so far` while the class is incomplete: until its event "class complete" (decision 0026-initialization-hooks-and-edit-ownership, §6), also without blocks, or while it is being created; a note naming the block if written fields follow an unfinished one; note `only classes have fields` for another type) | the index argument: "out of range" | the evaluation, or the block's `comptime`: "evaluated at compile time here"; the call stack |
//! | `E0061` | A created type contains itself (decision 0022-factories-and-identity, §5) | ``class `class@2:5` contains itself`` (note: ``cycle: class@2:5.next → class@2:5``; help: ``a field holds its value directly, so the class would have infinite size; remove the field``) | the type position of the first field of the cycle: "contains `class@2:5`" |
//! | `E0058` | A class type in a header of a static function of a created type (decision 0022-factories-and-identity, §3) | `class values are not supported yet` (help as for a declared function: for a parameter or the return type) | the type position: "a class type" |
//! | `E0057` | An evaluation or a block's run spliced an anonymous type (decision 0019-milestone-3b-plan, §15) | ``the anonymous type `class@3:5` cannot be spliced: it has no name`` | the splice: "cannot be spliced" |
//! | `E0060` | A memoized call re-enters the running miss of its own key (decision 0022-factories-and-identity, §8), reported once per cycle | ``the call of `Memoize(Again)` with `(I32)` depends on its own result`` (note for a cycle through several entries: ``cycle: Memoize(B)(I32) → Memoize(A)(I32) → Memoize(B)(I32)``) | the cycle's call first in source order: "called again with the same key" | the other calls of the cycle, ``calls `Memoize(A)` with `(I32)` ``; the call-stack labels; ``first called with `(I32)` here`` |
//! | `E0050` | An evaluation or a block's run called an extern function (see [Extern functions](#extern-functions)) | `` `putchar` can't be called at compile time `` (note: `extern functions run only in the native program; the compile-time interpreter cannot call C functions`; help: `call it only from code that runs at runtime`) | the extern call: "called at compile time here" | the call stack of the frames that contain the call; the evaluation, or the block's `comptime`: "evaluated at compile time here" |
//! | `E0082` | An evaluation or a block's run in which an arithmetic intrinsic overflowed (see [Arithmetic overflow](#arithmetic-overflow)) | ``arithmetic overflow: `2147483647 + 1` does not fit in `I32` ``; ``arithmetic overflow: the negation of `-2147483648` does not fit in `I32` `` | the intrinsic call, in an expansion of `core`'s operators the use as written: "overflows here" | the call stack of the frames that contain the call; the evaluation, or the block's `comptime`: "evaluated at compile time here" |
//!
//! The capability gate reports (see [Capability gate](#capability-gate)); the
//! primary label is the intrinsic call, the evaluation or the block's
//! `comptime` is labeled "evaluated at compile time here", and the frames of
//! the call stack are labeled like those of `E0042`:
//!
//! | Code | Problem | Message | Primary label |
//! | --- | --- | --- | --- |
//! | `E0045` | A read without the capability | ``reading the environment variable `PORT` at compile time is not permitted`` (note: ``capabilities are granted through the execution policy of the driver API; the command line grants none``; help: ``grant `Capability::ReadEnv("PORT")` to read `PORT` ``); with the input [`Frontend::LanguageServer`] (decision 0028-ide-semantic-services, §7) the note ``the language server grants no capabilities`` and no help | ``needs the capability `ReadEnv(PORT)` `` |
//! | `E0046` | A variable that is not set, or whose value is not valid Unicode or not an `I32` | ``environment variable `PORT` is not set``, ``the value of the environment variable `PORT` is not valid Unicode``, ``the value of the environment variable `PORT` is not an `I32` `` (help: ``set `PORT` to a decimal integer from -2147483648 to 2147483647``) | "read at compile time here" |
//! | `E0047` | An argument that is not a single identifier, also a bound name | ``the argument of `read_env` is not a single identifier`` (help: ``write the name as the only token: `read_env(`{ PORT }`)` ``) | "expected one identifier, the variable's name" |
//!
//! Injection reports (see [Injection](#injection)); every diagnostic of a
//! refused `inject` call has the injection labels: "these tokens are
//! injected here" on the call ("injected here" for `E0004`), the frames of
//! the call stack like those of `E0042`, and "evaluated at compile time
//! here" on the block's `comptime`:
//!
//! | Code | Problem | Message | Primary label |
//! | --- | --- | --- | --- |
//! | `E0021`–`E0025`, `E0037` | A syntax error in the injected tokens | the stage's message, e.g. ``expected `~>`, found `I32` `` | the offending token inside the literal, the stage's label |
//! | `E0021` | An empty token sequence | `expected a declaration, found the end of the token sequence` (help: `inject one or more declarations`); from a block of a class `expected a member, …` (help: `inject one or more fields or static functions`) | the closing `` }` ``: "expected a declaration", "expected a member" |
//! | `E0023` | An injected compile-time block | `injecting compile-time blocks is not supported yet` (help: `call the block's code from the injecting block instead`) | the injected `comptime`: "not supported yet" |
//! | `E0004` | An injected declaration or member whose name is already declared | ``function `answer` is defined more than once``, ``field `x` is declared more than once``; across kinds ``the name `Point` is defined more than once`` (help: `rename one of them`) (secondary label on the existing name: "first injected here" with "injected here" on its call if it was injected, else "first declared here" or "first defined here") | the injected name: "injected again here" |
//! | `E0049` | `inject` outside a block's run | `` `inject` can only be called while a compile-time block or a hook runs `` (note: ``only compile-time blocks among the declarations can inject declarations; `comptime` expressions and `comptime let` cannot``; help: ``call it from a `comptime { … }` block``) | the call: "called outside a compile-time block" |
//!
//! Initializations report, before any module is constructed (see
//! [Initializations](#initializations)); none has a note or help unless
//! given:
//!
//! | Code | Problem | Message | Primary label | Secondary label |
//! | --- | --- | --- | --- | --- |
//! | `E0072` | A statement of `init` that is not a registration, also a call of a function or of a declared `on_class_complete`, and a registration inside another expression | `an initialization can only register hooks` (note: ``each statement of `init` is `on_class_complete(<handler>);` ``) | the whole statement with its `;`: "not a registration" | |
//! | `E0049` | Each call of `inject` in a statement of `init` (no `E0072`) | `` `inject` can only be called while a compile-time block or a hook runs `` (note: `an initialization can only register hooks`; help: ``inject from a module-level `comptime { … }` block``) | the call: "called in an initialization" | |
//! | `E0045` | Each call of `read_env` in a statement of `init` (no `E0072`), also when the policy grants the capability | ``reading the environment variable `PORT` at compile time is not permitted`` for a literal that holds one identifier, otherwise `reading an environment variable at compile time is not permitted` (note: `initializations are granted nothing`) | the call: "called in an initialization" | |
//! | `E0010` | A registration with a number of arguments other than one | ``intrinsic `on_class_complete` takes 1 argument but 0 arguments were supplied`` | the argument list | |
//! | `E0074` | An argument of a registration that is no hook handler: an intrinsic, an extern function, a type, or no name or path | ``the intrinsic `inject` cannot be a hook handler``, ``the extern function `putchar` cannot be a hook handler``, ``the argument of `on_class_complete` must name a function`` | the argument: ``expected `(T: Type) ~> Unit` `` | |
//! | `E0023` | A path on a declaration as the argument, such as a static function | `paths that are not called are not supported yet` | the path: "not called" | |
//! | `E0004` | The same function registered twice in one `init`, also by its import and its path; the later registration is not recorded | ``the handler `add_tag` is registered more than once`` | the later argument: "registered again here" | the earlier argument: "first registered here" |
//!
//! A name or module-qualified path as the argument that names nothing
//! reports what ordinary resolution reports (`E0005`, `E0066`, `E0067`,
//! `E0068`, and `E0023` for a path that ends at a module).
//!
//! Hooks report (see [Hooks](#hooks)):
//!
//! | Code | Problem | Message | Primary label | Secondary label |
//! | --- | --- | --- | --- | --- |
//! | `E0004` | A module-level block registers a handler that its module registered already | ``the handler `add_tag` is registered more than once`` | the later argument: "registered again here" | the earlier argument: "first registered here"; the block: "evaluated at compile time here" |
//! | `E0074` | A handler whose signature is not `(T: Type) ~> Unit`, once per registration statement, after construction | ``function `main` cannot be a hook handler: its signature is `() ~> I32`, not `(T: Type) ~> Unit` `` | the argument: ``expected `(T: Type) ~> Unit` `` | the function's name: "declared here" |
//! | any | A hook run that fails (a budget, the nesting limit, a capability, a refused injection) | the failure's message | the class's name: ``this class is complete here; the hook `add_tag` runs for it`` | the argument: "registered here"; the failure's own labels; the call-stack labels |
//! | `E0059` | A static function that a hook registered too late would have injected | ``no static function `fields` in class `Before` `` | the name after `::` | the argument: ``registered after `Before` was complete``; note ``hooks apply only to classes completed after their registration: `Before` was complete before `add_fields` was registered``; help ``register it in `init` `` if an `init` could name the handler |
//! | `E0005`, `E0006` | A name not found in code that a hook injected from a literal of another module | as for any name | the name's tokens | "injected here", ``injected by this hook into `Point` ``; note ``these tokens come from module `derive`; injected code is resolved in module `shapes`, where it is inserted``; help ``bind it where the literal is written: `#helper` `` if a marker at the literal's top level could bind the name (a declaration of that module, exported or not, an import or a built-in name; decision 0035-hygiene-bound-names, §11) |
//!
//! Hygiene reports (see [Hygiene](#hygiene)), when the body that holds the
//! literal is checked, also if the literal never runs:
//!
//! | Code | Problem | Message | Primary label | Secondary labels, notes, help |
//! | --- | --- | --- | --- | --- |
//! | `E0086` | A marked parameter or compile-time binding, also on the left of a dependent path | ``the parameter `T` cannot be bound``, ``the compile-time binding `k` cannot be bound`` | the marked path: "cannot be bound" | "declared here" on its name; note ``a parameter has no meaning where the code is inserted``; help ``insert its value with `$(T)` `` |
//! | `E0086` | A marked module | ``the module `shapes` cannot be bound`` | the marked path: "a module" | note ``only functions, classes and intrinsics can be bound`` |
//! | `E0086` | A marked precedence group, also through a path | ``the precedence group `Additive` cannot be bound``, ``the precedence group `digits::Joining` cannot be bound`` | the marked path: "a precedence group" | note ``only functions, classes and intrinsics can be bound`` |
//! | `E0005` | A marked name that is not found | ``cannot find `helpr` in this file`` (with the import help and the notes of a written name) | the marked path: "not declared" | |
//! | `E0059` | A marked path to a field or to no static function | as for a written path | the name after `::` | |
//! | `E0007` | A marked path on a function or an intrinsic | as for a written path | the name on the left of `::` | |
//! | `E0066`, `E0067`, `E0068` | A marked path into another module | as for a written path | as for a written path | as for a written path |
//! | `E0023` | `#Self` in an anonymous class expression | ``binding `Self` of an anonymous class is not supported yet`` | the marked path: "not supported yet" | |
//!
//! Transformers and expansion report (see
//! [Transformers and expansion](#transformers-and-expansion)):
//!
//! | Code | Problem | Message | Primary label | Secondary labels, notes, help |
//! | --- | --- | --- | --- | --- |
//! | `E0084` | A transformer reference that names no function with the transformer signature: another signature, an extern function, an intrinsic, an injected function, a class | ``function `main` cannot be the transformer of `<>`: its signature is `() ~> I32`, not `(TokenSequence, TokenSequence) ~> TokenSequence` ``; ``the extern function `putchar` cannot be the transformer of `<>` ``; ``the intrinsic `read_env` …``; ``the function `f` was injected and cannot be …``; ``the transformer of `<>` must be a function, but `Point` is a class``; for a path that goes on after a declaration that is no class, ``the transformer reference `main::inner` names no function: `main` is a function, which has no members`` (label "names no function") | the reference: ``expected `(TokenSequence, TokenSequence) ~> TokenSequence` `` | "declared here" on the function's name; for an injected function "injected here" and the note ``it was injected by `comptime@3:1`; a transformer must be written in source`` |
//! | `E0005`, `E0066`, `E0067`, `E0068` | A transformer reference that does not resolve | as for a written name or path | the reference | as for a written name or path |
//! | any | A run that fails (a capability, `inject`, an extern call, a limit, a panic) | the failure's message | the use's operator token: ``while expanding this use of `<>` `` | the failure's labels; "operator declared here" |
//! | `E0042` | The runs of an outermost use, with the tokens of their outputs, exhausted their shared budget | ``compile-time evaluation exceeded its budget of N steps`` | the operator token of the use whose run exhausted it | note ``all expansions of this use share one budget of N steps``; for an output that exceeds the rest, the help ``each token of a transformer's output costs 100 steps; an output that grows with each level of expansion exhausts the budget`` |
//! | `E0025` | More than 256 levels of expansion | `operator expansions are nested more than 256 levels deep` | the use of the 257th level: "expanding this use exceeds the limit" | note with the chain of operators; help |
//! | `E0041` | A request of a run that closes a cycle of modules, or an expansion whose transformer needs it | `compile-time evaluation depends on its own result` | the operator token | note with the cycle |
//! | any | A diagnostic in expanded code (a syntax error of the output, a type error) | the diagnostic's message | the tokens in the transformer's literal | "expanded from this use of `<>`" per level, innermost first; "operator declared here" per declaration; in `core`'s output, the labels move to the use, and a syntax error is `E0034` |
//! | `E0034` | An operator use whose declaration is missing (a compiler bug) | ``internal compiler error: the operator `<>` of this use has no declaration`` | the operator token: "no declaration of this operator" | |
//! | `E0034` | A syntax error in the output of one of `core`'s transformers (a compiler bug) | ``internal compiler error in the `core` library: …`` with the original code in parentheses | the use as written: ``in the expansion of this use of `+` `` | "expanded from this use of `+`" on the operator token; "operator declared here" in `core` |
//!
//! Messages quote literals and expressions with their source text, as
//! written; if a span does not lie within the source text (an AST that was
//! not lowered from it), `…` is quoted instead.
//!
//! The codes follow the format of decision 0006-entry-point-and-linking
//! and are assigned in order of introduction; development guide §6 lists
//! all assigned codes.
//!
//! Each problem is reported once, where it occurs: every use of an unresolved
//! name or of a type as a value is one diagnostic, and nothing else is
//! reported because of it ([`Database::resolve_name`] returns no value for
//! it, so type checking gives it the error type). Likewise, a runtime use of
//! a binding has the error type, and so has a transfer of a value that is not
//! `I32`. Error nodes of the AST and missing function names have been
//! reported by the lexer or parser and produce no semantic diagnostic; their
//! syntax diagnostics are part of [`Database::diagnostics`].
//!
//! # BIR construction
//!
//! BIR is built per function from the checked AST (decision record
//! 0010-interpreter-and-host-interface, §6). [`Database::function_bir`]
//! returns the BIR of one function, which the interpreter requests when it
//! executes a call. Its result is a [`CheckedFunctionBir`]:
//!
//! - [`CheckedFunctionBir::Built`]: the function has no errors of its own,
//!   and this is its BIR ([`backseat_ir::Function`]), shared through an
//!   [`Rc`](std::rc::Rc).
//! - [`CheckedFunctionBir::HasErrors`]: the function has errors of its own,
//!   or it calls a function whose signature has errors.
//! - [`CheckedFunctionBir::InternalError`]: BIR construction found a
//!   violated invariant ([`BirBuildError`]), a compiler bug.
//!
//! **Own errors:** a syntax diagnostic of severity error is a function's
//! own if the range of its primary label lies within the function's span,
//! both ends inclusive: a label without width at the end of the function,
//! such as "expected `{`, found end of file", belongs to it. A diagnostic
//! outside every function, such as a stray token between functions,
//! blocks no function. A semantic diagnostic of severity error is the own
//! error of the declaration whose check produced it (decision
//! 0014-transactions-and-compile-time-blocks, §7), not of the function
//! whose span contains it: an injected function's nodes have spans inside
//! the literal of the function that injected it. A duplicate declaration
//! blocks the duplicate, and an entry-point diagnostic on `main` blocks
//! `main`; the diagnostic for a missing `main` function (`E0001`) belongs
//! to no function. Errors in the bodies of
//! called functions don't count, nor do errors anywhere else in the file:
//! a call is checked against the callee's signature, and the interpreter
//! discovers a callee without BIR when it executes the call. A function
//! whose signature has errors, such as an unknown return type, is still
//! found by name, and a call of it produces no diagnostic of its own, but
//! the caller has no BIR either: the call cannot be checked against the
//! signature. Only the syntax diagnostics and the semantic diagnostics of
//! name resolution, type checking and entry-point validation are
//! considered, not those of compile-time evaluation, which depend on the
//! BIR of the functions.
//!
//! [`Database::bir`] assembles the BIR program ([`backseat_ir::Program`])
//! of a file without errors from the BIR of its functions, the input for
//! LLVM lowering. Since decision 0033-core-library-and-prelude, §14, it is
//! the runtime program: `main` and the functions it reaches, each under its
//! ID; the intrinsics of `core` have no BIR. Its result is a [`CheckedBir`]:
//!
//! - [`CheckedBir::Built`]: the file has no errors, and this is its BIR.
//! - [`CheckedBir::HasErrors`]: the file has errors, syntax or semantic
//!   ([`Database::has_errors`]), so there is no BIR; the errors are in
//!   [`Database::diagnostics`].
//! - [`CheckedBir::InternalError`]: BIR construction found a violated
//!   invariant ([`BirBuildError`]), a compiler bug. A function whose BIR
//!   is [`CheckedFunctionBir::HasErrors`] in a file without errors is the
//!   internal error [`BirBuildError::UnexpectedFunctionErrors`].
//!
//! Since the syntax diagnostics are part of the input, a whole program is
//! only built for a file without any error, and every built program may be
//! lowered. An error-recovery artifact in the AST of a function without
//! errors of its own (an error node, a function or parameter without a
//! name, an erroneous return or parameter type or a malformed argument
//! list) means that the
//! syntax diagnostics do not belong to the AST; it is the internal error
//! [`BirBuildError::ErrorRecoveryArtifact`].
//!
//! **Compile-time code:** building a function's BIR first evaluates the
//! evaluation sites of its body (see
//! [Compile-time evaluation](#compile-time-evaluation)). A function with an
//! evaluation that failed or was not performed has no BIR
//! ([`CheckedFunctionBir::HasErrors`]), and an internal error of an
//! evaluation is the internal error [`BirBuildError::Evaluation`] of the
//! function.
//!
//! The mapping:
//!
//! - **Functions:** one BIR function per function of the file, in declaration
//!   order and with the same name, so `FuncId` `fnN` is the `N`-th function
//!   of the file, extern functions included. The count includes functions without a name and duplicates,
//!   which have no BIR, so the ID of a function does not depend on errors
//!   elsewhere in the file. While the program is constructed, the BIR that
//!   the runs of the compile-time blocks request numbers each function by
//!   its arena index instead, `fnN` for [`FunctionId::index`](backseat_ast::FunctionId::index)
//!   `N` (decision 0014-transactions-and-compile-time-blocks, §5): an
//!   injection inserts declarations before others without changing what a
//!   running frame's `const fnN` names. The units of the blocks, listed by
//!   [`Database::evaluation_units`], keep this numbering; an extern function
//!   is numbered from the top of the ID space then, `u32::MAX` minus its
//!   arena index, so that no injected function takes its ID. Since an error-free file has no duplicate names,
//!   the names are unique. In a project, every BIR name starts with the
//!   module path and `::`, for every module including `main`
//!   (`census::count`, `shapes::Point::seen`, `main::helper`,
//!   `geometry::shapes::area`; decision
//!   0025-modules-imports-and-the-scheduler, §9), and this name is the
//!   function's symbol; a single file keeps plain names. Each BIR function has its return place `%0`, one
//!   local per parameter (`%1` to `%n`, in order, with the parameter's name
//!   for the dump: `local %1: I32 // parameter c`; decision
//!   0017-first-output-slice, §2, §10) and one temporary local per
//!   expression statement and per argument that is a call. `Unit` is the BIR type `Unit` (decision
//!   0013-compile-time-blocks, §4; representation chosen by #207), and
//!   `TokenSequence` the BIR type `TokenSequence`.
//! - **Extern functions** become entries of the program table without a body
//!   ([`backseat_ir::ExternFunction`]), with their name and signature:
//!   `extern function fn0 putchar(%1: I32) ~> I32;` (decision
//!   0017-first-output-slice, §6, §7). [`Database::function_bir`] covers
//!   only functions with a body; [`Database::extern_function_of`] names the
//!   extern function of an ID. In a project, the declarations of one C name
//!   with the same signature in several modules (the same parameter types
//!   and return type; parameter names do not matter) share one ID and are
//!   one extern entry of the program, which every declaring module's calls
//!   use; the entry is the first declaration in module-path order, then by
//!   position (decision 0025-modules-imports-and-the-scheduler, §9).
//!   Different signatures are `E0070`.
//! - **The entry function:** the program records its entry function
//!   ([`backseat_ir::Program::entry`]), [`Database::entry_function`]:
//!   `main` of the module `main` in a project, the file's `main` in a single
//!   file. Code generation calls it from the C `main` wrapper; no function
//!   is found by its name (decision 0025-modules-imports-and-the-scheduler,
//!   §9). The BIR dump has no line for it.
//! - **Unsafe blocks** have no representation in BIR: their statements and
//!   tail are built in place, like those of a body, into the destination of
//!   the block, which is assigned `const unit` if the block has no tail
//!   (decision 0017-first-output-slice, §5). As an argument, an unsafe block
//!   is evaluated into a fresh local like a call. As a callee (§5, amended
//!   by #510), its statements are built in place and the call calls the
//!   function that its tail names, through any groups and nested unsafe
//!   blocks; the tail itself, a function, is not evaluated.
//! - **Integer literals** become `I32` constants. Type checking has
//!   checked their range; a literal out of range is an internal error.
//! - **The unit literal** becomes the constant `const unit`.
//! - **Token-sequence literals** become the constant of their handle,
//!   `const tokens0` (see [Token sequences](#token-sequences)), in a local
//!   of type `TokenSequence`.
//! - **Calls** become call terminators (`%0 = call const fn1(const 7: I32,
//!   copy %1) on_return bb1`) whose callee is the constant of the called
//!   function, with one operand per argument; the code after the call
//!   continues in a fresh block. In an error-free file the callee is always
//!   a name that denotes a function or an intrinsic; anything else is an
//!   internal error, and so is a call whose arguments do not match the
//!   callee's parameters, which the validator rejects.
//! - **Intrinsic calls** become intrinsic terminators (`%0 = intrinsic
//!   read_env(const tokens0) on_return bb1`).
//! - **Arguments** of both kinds of call are evaluated before the call,
//!   from left to right, each completely (decision 0017-first-output-slice,
//!   §2): an argument that is a call is evaluated into a fresh local, which
//!   the call then copies (`copy %1`); a parameter is the copy of its local;
//!   any other argument is a constant.
//! - **Transfers** (`comptime` expressions in a runtime context) become an
//!   assignment of the constant of their memoized value (`%0 = const 42:
//!   I32`), with the span of the `comptime` expression; the computation is
//!   not part of the runtime body.
//! - **Names** of functions and extern functions become the function's
//!   constant (`%1 = const fn0` for the statement `answer;`), names of
//!   parameters the copy of the parameter's local (`%0 = copy %2`).
//! - **`comptime let` statements** become nothing.
//! - **Expression statements** are evaluated, in source order, into a fresh
//!   temporary local of the type of their expression, which is never read
//!   (`%1 = call const fn0() on_return bb1` for `emit();`, with `local %1:
//!   Unit`).
//! - **Tail expressions** are evaluated into the return place, and the
//!   block where their evaluation ends is terminated with `return`. A body
//!   without a tail expression (in a function returning `Unit`) assigns
//!   `const unit` to the return place and returns.
//!
//! Besides a transfer and an unsafe block, the only expression that can
//! contain another expression is a call, whose callee is a name in an
//! error-free file. Every expression is therefore a literal, a name or a
//! transfer, assigned to its destination, a call that stores its result in
//! its destination directly, or an unsafe block built in place, and only an
//! argument that is a call or an unsafe block needs a further temporary
//! local. A function name as the tail expression of a function is
//! rejected by type checking, since no type expression denotes a function
//! type.
//!
//! **Spans:** every statement and terminator carries the source span of the
//! expression it is built from (the AST provenance): an assignment and a
//! call the span of the literal, name, transfer or call, the `return` the
//! span of the tail expression. The assignment of the unit value to the
//! return place of a body without a tail expression and its `return` carry
//! the span of the body.
//!
//! **Validation:** each built function is checked on its own with
//! [`Function::validate_with`](backseat_ir::Function::validate_with)
//! against the signatures of the program table, those of all functions and
//! extern functions of the file, without their bodies, and the
//! assembled program with
//! [`Program::validate`](backseat_ir::Program::validate); a violation is
//! the internal error [`BirBuildError::InvalidBir`]. The BIR of the
//! reference program is:
//!
//! ```text
//! function fn0 answer() ~> I32 {
//!     local %0: I32 // return place
//!     bb0:
//!         %0 = const 42: I32
//!         return
//! }
//!
//! function fn1 main() ~> I32 {
//!     local %0: I32 // return place
//!     bb0:
//!         %0 = call const fn0() on_return bb1
//!     bb1:
//!         return
//! }
//! ```
//!
//! # Compile-time evaluation
//!
//! Every **evaluation site** (decision record
//! 0010-interpreter-and-host-interface, §5), a transfer
//! ([`EvaluationSite::Transfer`], a `comptime` expression in a runtime
//! context) or the initializer of a `comptime let`
//! ([`EvaluationSite::Binding`]), or a type position with a call in a
//! function header ([`EvaluationSite::Type`], see
//! [Type values](#type-values)), is evaluated by the interpreter
//! (`backseat-interpreter`) during semantic analysis, exactly once per
//! revision (decision 0009-compile-time-expressions, §9).
//!
//! - **Unit:** the operand or initializer is lowered by the BIR builder into
//!   a standalone, zero-parameter BIR function named `comptime@L:C`, the
//!   one-based line and column of the site's `comptime`, computed with the
//!   [`LineIndex`](backseat_base::LineIndex) of the source text, which is
//!   memoized per revision. Units are not part
//!   of the program, and a name that denotes an earlier binding becomes the
//!   constant of the binding's value. The unit is validated like a function
//!   and then evaluated with the database's [`ExecutionPolicy`]; every
//!   evaluation, a nested one included, starts with the full budgets.
//!   [`Database::evaluation_units`] returns the units as built, for
//!   debugging (`backseat dump bir --comptime`).
//! - **Host:** the database serves the interpreter the
//!   [checked BIR](Database::function_bir) of every function it calls, built
//!   on demand. A function called at compile time may contain evaluations of
//!   its own, which are evaluated when its BIR is built (reentrancy); the
//!   host implementation is private to this crate.
//! - **Order:** building a function's BIR evaluates the sites of its body in
//!   source order: the bindings of its `comptime let` statements and the
//!   transfers of its expression statements, then the transfers of its tail
//!   expression. [`Database::semantic_diagnostics`] and therefore
//!   [`Database::diagnostics`] build the BIR of every function in declaration
//!   order, so every site of the file is evaluated, also in functions that
//!   are never called. [`Database::comptime_value`] evaluates a single site
//!   (and the earlier sites of its body) on demand. Both share the memoized
//!   results.
//! - **Results** ([`Database::comptime_value`]): a [`Value`], or an
//!   [`EvaluationFailure`]. An evaluation is **not performed**
//!   ([`EvaluationFailure::NotPerformed`], no diagnostic) if its site has the
//!   error type or a semantic error within its span (such as `E0039`), if it
//!   uses a binding without a value, if it calls a function without BIR, or
//!   if the function containing it has a syntax error of its own (the parser
//!   reports only the first problem of a body, so the site may contain
//!   unreported errors). A semantic error elsewhere in the function does not
//!   prevent the evaluation. An evaluation that is performed and fails
//!   ([`EvaluationFailure::Failed`]) is reported, and the function containing
//!   it has no BIR.
//! - **Cycles:** the database keeps a stack of the BIR builds and
//!   evaluations in progress. An evaluation that needs the BIR of a function
//!   that is being built, or a site that is being evaluated, depends on its
//!   own result: every evaluation on the cycle fails, and the cycle is
//!   reported once as `E0041`. The diagnostic starts at the evaluation of the
//!   cycle that comes first in source order, whichever evaluation was
//!   requested first; its chain follows the calls executed at compile time,
//!   runtime calls in an executed body included. Evaluations that merely call
//!   into a function on the cycle are not performed.
//! - **Nesting:** a nested evaluation runs inside a host call of another
//!   evaluation, which is Rust recursion. The execution policy's
//!   `max_evaluation_nesting` (64 by default) limits the number of
//!   evaluations on the longest chain of nested evaluations of a site, the
//!   site included. An evaluation that would be nested more deeply fails with
//!   `E0044`: exactly the lowest one on a chain that is too long, so the
//!   evaluations below it succeed and the ones above it are not performed.
//!   Its note names the function containing each evaluation of the chain, at
//!   most 8 of them (otherwise the first three, `…` and the last one), and
//!   counts the levels. The result is a property of the site and doesn't
//!   depend on the order of the queries; the database never holds more
//!   evaluations on the Rust stack than the limit, by performing deeper
//!   evaluations first when the stack is full (an abandoned run is repeated,
//!   but every result is computed and memoized once). A cycle with more
//!   evaluations than the limit is reported once as `E0044` on its member
//!   that comes first in source order, with the note
//!   `nesting: a → b → c → a → … (more than 2 levels)`, instead of `E0041`.
//!   A chain of `Memoize` misses with ever new keys that nests without end
//!   (`Memoize(Grow)(class { inner: T; })` in `Grow`) is reported once as
//!   `E0044` on the outermost evaluation, as for the run of a block, with
//!   the note `nesting: main → Memoize(Grow) → … → Memoize(Grow) (65 levels)`.
//! - **Budgets:** an evaluation that exhausts its step budget (`E0042`) or
//!   exceeds the call-depth limit (`E0043`) is reported at its site, with
//!   one secondary label per frame of the call stack, innermost first ("in
//!   `f`, called here"). Consecutive frames with the same function and call
//!   site collapse into one label ("in `f`, called here (1023 times)"); at
//!   most 8 labels are shown, and the note "… and N more compile-time
//!   frames" counts the frames of the others.
//! - **Internal errors:** a unit that cannot be built and an internal error
//!   of the interpreter or the host are a violated compiler invariant
//!   ([`EvaluationFailure::Internal`] with an [`EvaluationInternalError`],
//!   [`BirBuildError::Evaluation`] for the function), never a diagnostic.
//!
//! The reference program `comptime answer()` of Milestone 2 evaluates the
//! unit `comptime@6:5`, which calls `answer`, to 42, and `main` becomes:
//!
//! ```text
//! function fn1 main() ~> I32 {
//!     local %0: I32 // return place
//!     bb0:
//!         %0 = const 42: I32
//!         return
//! }
//! ```
//!
//! # Interpreting a function
//!
//! [`Database::interpret`] runs a function with the interpreter (decision
//! record 0010-interpreter-and-host-interface, §9), so that differential
//! tests can compare interpreted and native execution without depending on
//! `backseat-interpreter`. The entry is the function's
//! [checked BIR](Database::function_bir); the run uses the host and cycle
//! detection of compile-time evaluation and the database's
//! [`ExecutionPolicy`], with the full budgets. It returns the function's
//! [`Value`] or an [`InterpretError`]:
//!
//! - [`InterpretError::NotPerformed`]: the function has parameters, whose
//!   arguments a run would have to guess (decision 0017-first-output-slice,
//!   §2), or the function or a function it calls has no BIR because of
//!   reported errors, a failed evaluation or a compile-time cycle included.
//! - [`InterpretError::Failed`]: the run exhausted its step budget,
//!   exceeded the call-depth limit or executed a read that the capability
//!   gate refused ([`Refusal::Denied`], [`Refusal::Rejected`]; the innermost
//!   stack entry is then the intrinsic call, without a function), or called
//!   an extern function ([`Refusal::Extern`]; the innermost stack entry is
//!   then the extern function and its call, see
//!   [Extern functions](#extern-functions)), or an arithmetic intrinsic
//!   overflowed ([`EvaluationErrorKind::ArithmeticOverflow`]; the innermost
//!   stack entry is then the intrinsic call), with the
//!   interpreter's
//!   [`EvaluationError`] and its frame stack, innermost first; the entry
//!   frame is last. Sema re-exports the types of its fields
//!   ([`EvaluationErrorKind`], [`Refusal`], [`FrameInfo`]), so that a caller
//!   can format the failure itself without depending on
//!   `backseat-interpreter`.
//!   [`InterpretError::program_error_code`] names the code that
//!   compile-time evaluation reports for the failure where it follows from
//!   the error alone, such as `E0082` (arithmetic overflow).
//! - [`InterpretError::Internal`]: a violated invariant
//!   ([`EvaluationInternalError::FunctionBuild`] if the function's BIR is an
//!   internal error, [`EvaluationInternalError::FunctionInterpretation`] if
//!   the interpreter stops with one).
//!
//! A canceled run is [`Canceled`], the outer error.
//!
//! The run is not part of the program's analysis: it adds nothing to
//! [`Database::diagnostics`], and its result is not memoized. The BIR it
//! needs and the evaluations that building it performs are the memoized
//! results of the other queries, the same whichever query asks first.
//!
//! # Cancellation
//!
//! The [`CancellationFlag`] of the [`ExecutionPolicy`] cancels the analysis
//! (decision record 0011-execution-policy, §3). Clones share the flag, so its
//! owner, typically the IDE when a newer document version arrives, keeps a
//! clone and calls [`cancel`](CancellationFlag::cancel). Sema checks the flag
//! before it starts each compile-time block and each evaluation, nested ones
//! included, and the
//! interpreter checks it before every step. A query that needs an evaluation
//! that is not memoized yet then returns [`Canceled`] ("the analysis was
//! canceled"); cancellation is not a diagnostic.
//!
//! **Nothing canceled is memoized:** neither the canceled evaluation nor the
//! evaluations and BIR builds that were waiting for it, such as the BIR of
//! the function containing it, nor the diagnostics or the program. If the
//! canceled operations started a compile-time cycle that was not reported
//! yet, the results memoized since the cycle's start began may depend on it
//! and are discarded too. Everything memoized before stays valid and is
//! reused: after [`reset`](CancellationFlag::reset), the same query computes
//! only what is missing. A query that needs no further evaluation answers
//! also while the flag is set.
//!
//! **Canceled blocks:** a block whose run is canceled is rolled back and has
//! no outcome, and nothing of its run is memoized; the blocks before it stay
//! committed. The next query after the reset runs the canceled block and
//! every later block again from the start (decision
//! 0014-transactions-and-compile-time-blocks, §4).
//!
//! **Test-only hook:** the feature `test-hooks` adds
//! `Database::set_evaluation_hook`, a callback that the host calls each time
//! it has served a function to the interpreter during an evaluation, before
//! the interpreter's next step checks the flag. The worker of `backseat-ide`
//! pauses there in tests to cancel inside an evaluation (decision
//! 0028-ide-semantic-services, §16). Only tests enable the feature; normal
//! builds of the CLI and the language server do not have the hook.
//!
//! # Example
//!
//! ```
//! use backseat_ast::lower;
//! use backseat_base::SourceMap;
//! use backseat_sema::{
//!     CheckedBir, CheckedFunctionBir, Database, Definition, InterpretError, Type,
//! };
//!
//! let text = "function main() ~> I32 { answer() }\nfunction answer() ~> I32 { missing }";
//! let mut sources = SourceMap::new();
//! let file = sources.add("main.bs", text)?;
//! let parse = backseat_syntax::parse(file, text)?;
//! let db = Database::new(text, lower(&parse)?, parse.diagnostics().clone());
//!
//! let [main, answer] = db.declared_functions()? else { unreachable!() };
//! assert_eq!(db.lookup("answer")?, Some(Definition::Function(*answer)));
//! assert_eq!(db.lookup("I32")?, Some(Definition::BuiltinType(Type::I32)));
//! assert_eq!(db.function_signature(*main)?.unwrap().return_type(), &Type::I32);
//!
//! let [diagnostic] = db.diagnostics()? else { unreachable!() };
//! assert_eq!(diagnostic.message(), "cannot find `missing` in this file");
//! assert_eq!(diagnostic.code().map(|code| code.as_str()), Some("E0005"));
//! assert_eq!(sources.resolve(diagnostic.primary_label().unwrap().span())?, "missing");
//!
//! // A file with errors has no BIR.
//! assert_eq!(db.bir()?, CheckedBir::HasErrors);
//!
//! // But `main` has no errors of its own, so it has BIR; `answer` has none.
//! assert!(matches!(db.function_bir(*main)?, CheckedFunctionBir::Built(_)));
//! assert_eq!(db.function_bir(*answer)?, CheckedFunctionBir::HasErrors);
//!
//! // `main` can be run until it calls `answer`.
//! assert_eq!(db.interpret(*main)?, Err(InterpretError::NotPerformed));
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```

mod attributes;
mod bir;
mod chain;
mod class;
mod construct;
mod created;
mod database;
mod dependent;
mod entry_point;
mod environment;
mod evaluation;
mod expansion;
mod hooks;
mod hygiene;
mod ide;
mod import_fix;
mod imports;
mod initialization;
mod inject;
mod instance;
mod intrinsics;
mod kept;
mod library;
mod memo;
mod memoize;
mod module;
mod naming;
mod path;
mod project;
mod qualified;
mod resolve;
mod runtime;
mod scheduler;
mod scope;
mod splice;
mod tokens;
mod tracking;
mod ty;
mod typeck;
mod walk;

pub use backseat_interpreter::{
    CancellationFlag, Capability, EvaluationError, EvaluationErrorKind, ExecutionPolicy, FrameInfo,
    Refusal, TokenSequenceHandle, TypeHandle, Value,
};
pub use bir::{BirBuildError, CalledFunctions, CheckedBir, CheckedFunctionBir};
pub use construct::{BlockFailure, BlockOutcome, BlockResult};
pub use database::{Database, Definition, Frontend, FunctionSignature, Revision};
pub use environment::Environment;
pub use evaluation::{
    Canceled, EvaluationFailure, EvaluationInternalError, EvaluationSite, InterpretError,
};
pub use hooks::{HookOutcome, HookResult};
pub use ide::{Injection, NameAt, NameNode, Symbol};
pub use initialization::{Registration, RegistrationId};
pub use project::{Project, ProjectModule};
pub use tokens::SequenceToken;
pub use ty::Type;
