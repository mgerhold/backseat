//! Semantic analysis of Backseat programs: the revision-aware semantic
//! database, its queries, name resolution, type checking, entry-point
//! validation and BIR construction.
//!
//! This crate implements the Milestone 1 skeleton of Decision 4
//! (architecture document §6) for a single source file.
//!
//! # Database
//!
//! A [`Database`] owns its **input**, the source text of one file, its
//! [`Ast`](backseat_ast::Ast) (produced from the text by
//! [`backseat_ast::lower`]) and the syntax diagnostics of parsing the text
//! (`backseat_syntax::Parse::diagnostics`: lexical, structural and
//! expression diagnostics), together with a [`Revision`]. The text is part
//! of the input so that diagnostic messages can quote source code exactly
//! as written (`` `0x2A()` of type `I32` is not callable``), via the spans
//! of the AST's provenance. The syntax diagnostics are part of it so that
//! the database knows whether the file is free of errors: it reports them
//! together with the semantic diagnostics, and it builds BIR only for a
//! file without any error. [`Database::new`] and [`Database::set_input`]
//! take the three parts of the input as separate arguments. Semantic information is never stored in the
//! AST (architecture document §3.2); the database derives it from the input
//! and keeps it separately, keyed by node IDs.
//!
//! - **Input changes:** [`Database::set_input`] replaces the input, increments
//!   the revision and discards *all* derived results. This is the
//!   conservative invalidation that the first implementation may use
//!   (architecture document §6, §9): there is no dependency tracking yet,
//!   and no result survives an input change.
//! - **Memoization:** within a revision, the scope of the file (its
//!   declared functions), the types of all expressions, the entry-point
//!   diagnostics, the semantic and all diagnostics, the BIR of each function
//!   and the BIR program are computed on first use and memoized; the other queries are cheap lookups on top of the scope and
//!   are recomputed on each call. Queries take `&self`; only input changes
//!   need `&mut self`, so the database is not `Send`: the BIR of each
//!   function is shared through an [`Rc`](std::rc::Rc) (decision record
//!   0010-interpreter-and-host-interface, §4). How results are stored is private to the database, so
//!   it can change (finer invalidation, Salsa, architecture document §9)
//!   without changing the query interface.
//! - **Queries vs. actions:** all queries are pure functions of the input.
//!   Replacing the input is the only state-changing operation; there are no
//!   compile-time actions in Milestone 1.
//!
//! # Queries
//!
//! - [`Database::declared_functions`]: the functions the file declares.
//! - [`Database::lookup`]: what a name denotes in the file's single
//!   namespace.
//! - [`Database::resolve_name`]: the value a name expression refers to.
//! - [`Database::resolve_type`]: the [`Type`] a type expression denotes.
//! - [`Database::function_signature`]: a function's [`FunctionSignature`].
//! - [`Database::type_of`]: the [`Type`] of an expression in a body.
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
//!
//! # Name resolution
//!
//! Milestone 1 has a single namespace (decision 0005-milestone-1-grammar,
//! §5). A name is looked up first among the functions of the file, then in
//! the built-in scope. The functions are collected before any name is
//! resolved, so a call may precede the callee's definition. There is no
//! overloading: the first declaration of a name declares it, later ones are
//! duplicates, and a name always resolves to the first declaration (whose
//! duplicates' return types and bodies are still resolved). A
//! function without a name (from erroneous source) declares nothing, but
//! its return type and body are still resolved.
//!
//! # Built-in scope
//!
//! The type `I32` comes from a **provisional built-in scope**, a bootstrap
//! mechanism (architecture document §13) isolated in a private module: it
//! contains only `I32` and will be replaced by the `core` library and the
//! prelude. Since the file's functions are looked up first, a function
//! named `I32` shadows the built-in type, and `~> I32` then reports that
//! `I32` is not a type.
//!
//! # Types
//!
//! [`Type`] is the semantic type representation: [`Type::I32`], the
//! function types [`Type::Function`] of bare function names (one per
//! declared function, displayed as "function `answer`" because there is no
//! syntax for function types yet), and the error type [`Type::Error`],
//! which stands for anything whose type could not be determined because of
//! an already reported error and suppresses follow-up diagnostics.
//!
//! # Type checking
//!
//! Every expression of every body has a type ([`Database::type_of`]),
//! inferred bottom-up (decision 0005-milestone-1-grammar, §6, §8, §9):
//!
//! - An integer literal has type `I32` if its value is at most
//!   2 147 483 647 (in any base); a larger value is reported at the literal
//!   and the literal has the error type. Values are unbounded, so
//!   arbitrarily long literals are handled without overflow.
//! - A name that denotes a function has the function's [`Type::Function`];
//!   it is not called implicitly. A name without a value (unresolved, or a
//!   type) has the error type.
//! - A call of a function has the function's declared return type, also
//!   when the argument count is wrong. A call of anything else (an `I32`
//!   value) is reported as not callable and has the error type, as does a
//!   call whose callee has the error type. Arguments are type-checked
//!   like any other expression. Milestone 1 functions have no parameters,
//!   so a call with arguments has the wrong argument count, unless its
//!   argument list is [malformed](backseat_ast::ArgumentList::is_malformed),
//!   in which case the number of arguments may be wrong and is not checked.
//! - An error node of the AST has the error type.
//! - **Compile-time syntax** (decision 0009-compile-time-expressions) is
//!   not analyzed yet (#133): a compile-time expression has the error type,
//!   like an error node, and its operand has no type
//!   ([`Database::type_of`] returns `None`). A body with statements is
//!   treated like a body whose tail is an error node: neither its
//!   statements nor its tail have types, and nothing is reported for it.
//!
//! The type of a body's tail expression must equal the declared return
//! type, and a body without a tail expression is an error, since every
//! Milestone 1 function returns `I32`.
//!
//! **No cascades:** nothing is reported for the error type. A callee with
//! the error type produces neither "not callable" nor an argument count
//! error, and an erroneous return type or tail expression produces neither
//! a mismatch nor a missing tail expression. An argument with the error
//! type does not suppress the argument count error of its call, because
//! the count is still known (`answer(missing)` reports the unresolved name
//! and the argument count); only a malformed argument list does.
//!
//! # Entry point
//!
//! Entry-point validation (decision 0006-entry-point-and-linking, §2) is a
//! separate query, [`Database::entry_point_diagnostics`]. Every Milestone 1
//! program is an executable, so `check` and `build` both run it, and
//! [`Database::diagnostics`] includes its diagnostics. A
//! file must declare a function `main` that returns `I32`; a duplicate
//! `main` is reported by the duplicate check, and an erroneous return type
//! is not reported again. A missing `main` is not reported if a function
//! of the file has no name (a syntax error), because that function may be
//! the intended `main`.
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
//! | `E0001` | No `main` function | ``no `main` function found`` (help: ``add `function main() ~> I32 { … }` ``) | empty, at the end of the file | |
//! | `E0003` | `main` does not return `I32` | `` `main` must return `I32` `` | the return type | |
//!
//! `E0002` (`main` has parameters) is not reported yet: the parser rejects
//! parameters (decision 0005-milestone-1-grammar, §8), so a Milestone 1 AST
//! has none. `E0003` cannot occur yet either, because `I32` is the only
//! type that a type expression can denote; the check is in place for when
//! further types exist.
//!
//! Name resolution reports:
//!
//! | Code | Problem | Message | Primary label | Secondary label |
//! | --- | --- | --- | --- | --- |
//! | `E0004` | Duplicate function | ``function `f` is defined more than once`` | the duplicate's name | the first definition's name |
//! | `E0005` | Unresolved name in an expression | ``cannot find `f` in this file`` | the name | |
//! | `E0006` | Unknown type name | ``unknown type `i32` `` | the type name | |
//! | `E0007` | Type name that denotes a function | `` `f` is not a type`` | the type name | the function's name |
//! | `E0008` | Name in an expression that denotes a type | `` `I32` is a type, not a value`` | the name | |
//!
//! Type checking reports:
//!
//! | Code | Problem | Message | Primary label | Secondary label |
//! | --- | --- | --- | --- | --- |
//! | `E0009` | Integer literal above 2 147 483 647 | ``integer literal `0x8000_0000` is out of range for `I32` `` (note: ``the maximum value is 2147483647``) | the literal | |
//! | `E0010` | Call with the wrong number of arguments | ``function `answer` takes 0 arguments but 1 argument was supplied`` | the argument list, from `(` to `)` | the called function's name |
//! | `E0011` | Call of a value that is not a function | `` `answer()` of type `I32` is not callable`` | the callee | |
//! | `E0012` | Tail expression of the wrong type | ``mismatched types: expected `I32`, found function `answer` `` (help: ``call the function: `answer()` `` if calling the function returns the expected type) | the tail expression | the return type |
//! | `E0013` | Body without a tail expression | ``missing tail expression: function `main` must return a value of type `I32` `` (``the function`` if it has no name) | the closing `}` | the return type |
//!
//! Messages quote literals and expressions with their source text, as
//! written; if a span does not lie within the source text (an AST that was
//! not lowered from it), `…` is quoted instead.
//!
//! The codes follow the format of decision 0006-entry-point-and-linking
//! and are assigned in order of introduction; development guide §6 lists
//! all assigned codes.
//!
//! Each problem is reported once, where it occurs: every use of an
//! unresolved name or of a type as a value is one diagnostic, and nothing
//! else is reported because of it ([`Database::resolve_name`] returns no
//! value for it, so type checking gives it the error type). Error nodes of
//! the AST and missing function names have been reported by the lexer or
//! parser and produce no semantic diagnostic; their syntax diagnostics are
//! part of [`Database::diagnostics`].
//!
//! # BIR construction
//!
//! BIR is built per function from the checked AST (decision record
//! 0010-interpreter-and-host-interface, §6).
//! [`Database::function_bir`] returns the BIR of one function, which the
//! interpreter requests when it executes a call. Its result is a
//! [`CheckedFunctionBir`]:
//!
//! - [`CheckedFunctionBir::Built`]: the function has no errors of its own,
//!   and this is its BIR ([`backseat_ir::Function`]), shared through an
//!   [`Rc`](std::rc::Rc).
//! - [`CheckedFunctionBir::HasErrors`]: the function has errors of its own,
//!   or it calls a function whose signature has errors.
//! - [`CheckedFunctionBir::InternalError`]: BIR construction found a
//!   violated invariant ([`BirBuildError`]), a compiler bug.
//!
//! **Own errors:** a diagnostic of severity error, syntax or semantic, is
//! a function's own if the range of its primary label lies within the
//! function's span, both ends inclusive: a label without width at the end
//! of the function, such as "expected `{`, found end of file", belongs to
//! it. The exception is the diagnostic for a missing `main` function
//! (`E0001`), which belongs to no function, even if its label at the end of
//! the text coincides with the end of the last function. A diagnostic
//! outside every function, such as a stray token between functions,
//! blocks no function. A duplicate declaration blocks the duplicate, and an
//! entry-point diagnostic on `main` blocks `main`. Errors in the bodies of
//! called functions don't count, nor do errors anywhere else in the file:
//! a call is checked against the callee's signature, and the interpreter
//! discovers a callee without BIR when it executes the call. A function
//! whose signature has errors, such as an unknown return type, is still
//! found by name, and a call of it produces no diagnostic of its own, but
//! the caller has no BIR either: the call cannot be checked against the
//! signature. Only the syntax and semantic diagnostics are considered, not
//! [`Database::diagnostics`] as a whole.
//!
//! [`Database::bir`] assembles the BIR program ([`backseat_ir::Program`])
//! of a file without errors from the BIR of its functions, the input for
//! LLVM lowering. Its result is a [`CheckedBir`]:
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
//! errors of its own (an error node, a function without a name, an
//! erroneous return type or a malformed argument list) means that the
//! syntax diagnostics do not belong to the AST; it is the internal error
//! [`BirBuildError::ErrorRecoveryArtifact`]. Until compile-time syntax is
//! supported (#133, #134), a statement or a compile-time expression is such
//! an artifact as well, so a program that uses compile-time syntax has no
//! BIR.
//!
//! The mapping:
//!
//! - **Functions:** one BIR function per function of the file, in
//!   declaration order and with the same name, so `FuncId` `fnN` is the
//!   `N`-th function of the file. The count includes functions without a
//!   name and duplicates, which have no BIR, so the ID of a function does
//!   not depend on errors elsewhere in the file. Since an error-free file has no duplicate
//!   names, the names are unique. Milestone 1 functions have no parameters,
//!   so each BIR function has only its return place `%0`.
//! - **Integer literals** become `I32` constants. Type checking has
//!   checked their range; a literal out of range is an internal error.
//! - **Calls** become call terminators (`%0 = call const fn1() on_return
//!   bb1`) whose callee is the constant of the called function; the code
//!   after the call continues in a fresh block. In an error-free file the
//!   callee is always a name that denotes a function and there are no
//!   arguments; anything else is an internal error.
//! - **Tail expressions** are evaluated into the return place, and the
//!   block where their evaluation ends is terminated with `return`.
//!
//! The only Milestone 1 expression that can contain another expression is a
//! call, whose callee is a name and whose argument list is empty in an
//! error-free file. Every tail expression is therefore a literal, assigned
//! to `%0`, or a call that stores its result in `%0` directly, and no
//! temporary locals are needed. Bare function names as values are rejected
//! by type checking and are an internal error here.
//!
//! **Spans:** every statement and terminator carries the source span of the
//! expression it is built from (the AST provenance): an assignment and a
//! call the span of the literal or call, the `return` the span of the tail
//! expression.
//!
//! **Validation:** each built function is checked on its own with
//! [`Function::validate`](backseat_ir::Function::validate) against the
//! signatures of all functions of the file, without their bodies, and the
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
//! # Example
//!
//! ```
//! use backseat_ast::lower;
//! use backseat_base::SourceMap;
//! use backseat_sema::{CheckedBir, CheckedFunctionBir, Database, Definition, Type};
//!
//! let text = "function main() ~> I32 { answer() }\nfunction answer() ~> I32 { missing }";
//! let mut sources = SourceMap::new();
//! let file = sources.add("main.bs", text)?;
//! let parse = backseat_syntax::parse(file, text)?;
//! let db = Database::new(text, lower(&parse)?, parse.diagnostics().clone());
//!
//! let [main, answer] = db.declared_functions() else { unreachable!() };
//! assert_eq!(db.lookup("answer"), Some(Definition::Function(*answer)));
//! assert_eq!(db.lookup("I32"), Some(Definition::BuiltinType(Type::I32)));
//! assert_eq!(db.function_signature(*main).unwrap().return_type(), &Type::I32);
//!
//! let [diagnostic] = db.diagnostics() else { unreachable!() };
//! assert_eq!(diagnostic.message(), "cannot find `missing` in this file");
//! assert_eq!(diagnostic.code().map(|code| code.as_str()), Some("E0005"));
//! assert_eq!(sources.resolve(diagnostic.primary_label().unwrap().span())?, "missing");
//!
//! // A file with errors has no BIR.
//! assert_eq!(db.bir(), CheckedBir::HasErrors);
//!
//! // But `main` has no errors of its own, so it has BIR; `answer` has none.
//! assert!(matches!(db.function_bir(*main), CheckedFunctionBir::Built(_)));
//! assert_eq!(db.function_bir(*answer), CheckedFunctionBir::HasErrors);
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```

mod bir;
mod builtins;
mod database;
mod entry_point;
mod resolve;
mod scope;
mod ty;
mod typeck;

pub use bir::{BirBuildError, CheckedBir, CheckedFunctionBir};
pub use database::{Database, Definition, FunctionSignature, Revision};
pub use ty::Type;
