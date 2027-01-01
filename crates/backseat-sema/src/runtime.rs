//! The runtime call graph and the compile-time-only operations reachable at
//! runtime (`E0048`; decision 0015-capability-gate, §5, extended by decision
//! 0016-token-sequences-and-inject, §2).
//!
//! The **runtime call graph** starts at `main` and follows the calls in the
//! runtime contexts of each body: the expressions of expression statements
//! and the tail expression, outside every `comptime` expression; the
//! initializers of `comptime let` statements are compile-time contexts. A
//! function is reachable at runtime if the graph reaches it; a call through
//! a path `Point::seen()` reaches the static function, and static functions
//! are named by their path (decision 0020-classes-and-type-values, §13;
//! owner preference 1 on #333). Each reachable
//! function is reached by its shortest chain of runtime calls from `main`,
//! found breadth-first, with the functions of each level in declaration
//! order and the calls of each body in source order.
//!
//! The **compile-time-only operations** are, in Milestone 3a:
//!
//! - a call of a compile-time-only intrinsic (`read_env`, `inject`;
//!   decision 0015, §5), every intrinsic but the arithmetic ones, which
//!   native code implements (decision 0033-core-library-and-prelude, §5);
//! - a call of a compile-time-only function, whose signature involves
//!   `TokenSequence` or `Type`: its return type or the type of a parameter
//!   (decision 0017-first-output-slice, §2; decision
//!   0020-classes-and-type-values, §6), also a static function;
//! - a token-sequence literal;
//! - a type value expression: a name that denotes a type, also a class or
//!   `Self` (decision 0020-classes-and-type-values, §6), or a
//!   module-qualified path that names a class (decision
//!   0025-modules-imports-and-the-scheduler, §7). Type positions,
//!   including the left sides of paths, are compile-time contexts and no
//!   part of a body.
//!
//! Each compile-time-only operation in a runtime context of a reachable
//! function is reported once as `E0048`, unless it lies in the argument
//! list of another reported operation. The graph does not continue through
//! a reported call, so the body of the called function is not reported
//! again through it.
//!
//! The check is static and runs on the complete program. Its diagnostics
//! are not errors of the function that contains the operation (decision
//! 0015, §5): the function's BIR is still built, and compile-time code can
//! still call it.

use std::collections::{HashMap, HashSet};

use backseat_ast::{Expr, ExprId, FunctionId, Stmt};
use backseat_base::Span;
use backseat_diagnostics::Diagnostic;
use backseat_ir::Intrinsic;

use crate::chain::chain_note;
use crate::database::{Database, Definition, FunctionSignature};
use crate::path::path_callable;
use crate::qualified::is_name;
use crate::resolve::{node_span, with_primary};
use crate::scope::program_functions;
use crate::ty::{Callable, Type};
use crate::typeck::intrinsic_callee;
use crate::walk::{ExprWalk, WalkEvent};

/// Code of the diagnostic for a compile-time-only operation reachable at
/// runtime.
const COMPILE_TIME_ONLY_AT_RUNTIME: &str = "E0048";

/// The largest number of labels on the calls of the runtime chain of an
/// `E0048` diagnostic, as for the call-stack labels of decision record
/// 0010-interpreter-and-host-interface, §8.
const MAX_CHAIN_LABELS: usize = 8;

/// A compile-time-only operation in a runtime context.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Operation {
    /// The call `call` of the compile-time-only intrinsic `intrinsic`.
    Intrinsic {
        /// The call expression.
        call: ExprId,
        /// The called intrinsic.
        intrinsic: Intrinsic,
    },
    /// The call `call` of the compile-time-only function `callee`.
    Call {
        /// The call expression.
        call: ExprId,
        /// The called function, also a static function of a created type.
        callee: Callable,
    },
    /// The token-sequence literal `literal`.
    Literal(ExprId),
    /// The name `name`, which denotes a type, used as a value: a name
    /// expression or a module-qualified path that names a class.
    TypeValue(ExprId),
    /// The anonymous class expression `class` (decision
    /// 0022-factories-and-identity, §2).
    Class(ExprId),
}

/// What a runtime context of one body contains: its runtime calls of other
/// functions and its compile-time-only operations, each in source order.
#[derive(Clone, Default, PartialEq, Eq, Debug)]
struct RuntimeBody {
    /// The calls of functions that are not compile-time-only, with the
    /// called function: a function of the program or a static function of
    /// a created type (decision 0022-factories-and-identity, §6).
    calls: Vec<(ExprId, Callable)>,
    /// The compile-time-only operations.
    operations: Vec<Operation>,
}

/// How the runtime call graph reaches a function other than `main`: the
/// call in its caller's body, and the caller.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Edge {
    /// The calling function.
    caller: Callable,
    /// The call expression.
    call: ExprId,
}

/// The `E0048` diagnostics of the database's input.
pub(crate) fn diagnostics(db: &Database) -> Vec<Diagnostic> {
    let Some(Definition::Function(main)) = db.entry_definition_now() else {
        return Vec::new();
    };
    let main = Callable::Function(main);
    let order: HashMap<FunctionId, usize> = program_functions(db.program_now())
        .into_iter()
        .enumerate()
        .map(|(index, id)| (id, index))
        .collect();
    let mut parents: HashMap<Callable, Edge> = HashMap::new();
    let mut reached: HashSet<Callable> = HashSet::from([main]);
    let mut level = vec![main];
    let mut diagnostics = Vec::new();
    while !level.is_empty() {
        // The static functions of created types come after the functions
        // of the program, by their types, then in member order.
        level.sort_by_cached_key(|&function| order_key(db, &order, function));
        let mut next = Vec::new();
        for &function in &level {
            let body = runtime_body(db, function);
            for &(call, callee) in &body.calls {
                if reached.insert(callee) {
                    parents.insert(
                        callee,
                        Edge {
                            caller: function,
                            call,
                        },
                    );
                    next.push(callee);
                }
            }
            let chain = chain(&parents, function);
            for &operation in &body.operations {
                diagnostics.push(diagnostic(db, main, function, operation, &chain));
            }
        }
        level = next;
    }
    diagnostics
}

/// Whether `function` is compile-time-only: its signature involves
/// `TokenSequence` or `Type`, as its return type (decision 0016, §2) or as
/// the type of a parameter (decision 0017, §2; decision 0020, §6).
pub(crate) fn is_compile_time_only(db: &Database, function: FunctionId) -> bool {
    db.function_signature_now(function)
        .is_some_and(|signature| involves_compile_time_only(&signature))
}

/// Whether `signature` involves `TokenSequence` or `Type` (see
/// [`is_compile_time_only`]).
fn involves_compile_time_only(signature: &FunctionSignature) -> bool {
    signature.return_type().is_compile_time_only()
        || signature.params().iter().any(Type::is_compile_time_only)
}

/// The signature of the function `function`, a function of the program or
/// a static function of a created type.
fn signature(db: &Database, function: Callable) -> Option<FunctionSignature> {
    db.callable_signature_now(function)
}

/// The key that orders the functions of a level of the runtime call graph:
/// the functions of the program in the order of the table, then the static
/// functions of created types by their types' creation order and member.
fn order_key(
    db: &Database,
    order: &HashMap<FunctionId, usize>,
    function: Callable,
) -> (usize, Vec<u64>, Option<usize>) {
    match function {
        Callable::Function(id) => (
            order.get(&id).copied().unwrap_or(usize::MAX),
            Vec::new(),
            None,
        ),
        Callable::Created(id, handle) => {
            let ast = db.program_now();
            let member = db.creations().class_of(handle).and_then(|class| {
                ast.class(class)?
                    .members()
                    .iter()
                    .position(|&member| member == backseat_ast::MemberId::Function(id))
            });
            (usize::MAX, vec![u64::from(handle.index())], member)
        }
        Callable::Extern(_) => (usize::MAX, Vec::new(), None),
    }
}

/// The static functions of created types that the functions of the program
/// call at runtime, directly or through other such functions (decision
/// 0022-factories-and-identity, §6): the BIR program lowers them, so their
/// bodies are requested, and their errors reported, with the program's.
pub(crate) fn created_reachable(
    db: &Database,
) -> Vec<(FunctionId, backseat_interpreter::TypeHandle)> {
    let mut pending: Vec<Callable> = program_functions(db.program_now())
        .into_iter()
        .map(Callable::Function)
        .collect();
    let mut seen: HashSet<Callable> = pending.iter().copied().collect();
    let mut found = Vec::new();
    while let Some(function) = pending.pop() {
        for (_, callee) in runtime_body(db, function).calls {
            if seen.insert(callee) {
                if let Callable::Created(id, handle) = callee {
                    found.push((id, handle));
                }
                pending.push(callee);
            }
        }
    }
    found
}

/// Whether the expression `expr` is part of the body of a compile-time-only
/// function, whose `comptime` code is evaluated per call (decision
/// 0022-factories-and-identity, §1): there, a parameter can be used at
/// compile time (`E0054` is not reported), a binding at runtime (`E0038`)
/// and `comptime e` has the type of `e` (`E0039`).
pub(crate) fn in_compile_time_only(db: &Database, expr: ExprId) -> bool {
    let scopes = db.body_scopes();
    scopes
        .owner(expr)
        .and_then(|owner| scopes.body_function(owner))
        .is_some_and(|function| is_compile_time_only(db, function))
}

/// The name and the type of the first parameter of `function` whose type
/// is compile-time-only, if it has one with a name.
fn compile_time_only_param(db: &Database, function: Callable) -> Option<(String, Type)> {
    let ast = db.program_now();
    let signature = signature(db, function)?;
    let (Callable::Function(function) | Callable::Created(function, _)) = function else {
        return None;
    };
    let index = signature
        .params()
        .iter()
        .position(Type::is_compile_time_only)?;
    let ty = signature.params().get(index)?.clone();
    let list = ast.param_list(ast.function(function)?.params())?;
    let param = ast.param(*list.params().get(index)?)?;
    Some((param.name()?.text().to_owned(), ty))
}

/// The quoted name of the compile-time-only type `ty` for the notes of
/// `E0048`: `` `TokenSequence` `` or `` `Type` ``.
const fn compile_time_only_type(ty: &Type) -> &'static str {
    match ty {
        Type::Type => "`Type`",
        Type::TokenSequence
        | Type::I32
        | Type::Unit
        | Type::Class(_)
        | Type::Anonymous(_)
        | Type::Function(_)
        | Type::ExternFunction(_)
        | Type::CreatedFunction(..)
        // A memoized factory has no syntax as a parameter or return type.
        | Type::Memoized(_)
        // A value known per call is no parameter or return type either.
        | Type::PerCall
        | Type::Error => "`TokenSequence`",
    }
}

/// Whether `function` has parameters.
fn has_params(db: &Database, function: Callable) -> bool {
    signature(db, function).is_some_and(|signature| !signature.params().is_empty())
}

/// Whether the signature of `function` involves `Type` but not
/// `TokenSequence`, for the help of `E0048`: such a function is called where
/// a type is needed. A function that involves `TokenSequence` keeps the help
/// of token sequences.
fn involves_only_type(db: &Database, function: Callable) -> bool {
    signature(db, function).is_some_and(|signature| {
        let types = || signature.params().iter().chain([signature.return_type()]);
        types().any(|ty| *ty == Type::Type) && !types().any(|ty| *ty == Type::TokenSequence)
    })
}

/// The compile-time-only operation of the call `call` of `intrinsic`, or
/// `None` if the intrinsic is not compile-time-only: the arithmetic
/// intrinsics run natively (decision 0033-core-library-and-prelude, §5), so
/// `E0048` does not apply to them.
const fn intrinsic_operation(call: ExprId, intrinsic: Intrinsic) -> Option<Operation> {
    if intrinsic.is_compile_time_only() {
        Some(Operation::Intrinsic { call, intrinsic })
    } else {
        None
    }
}

/// The runtime calls and compile-time-only operations of the runtime
/// contexts of the body of `function`, a function of the program or a
/// static function of a created type, whose body is analyzed for the type.
fn runtime_body(db: &Database, function: Callable) -> RuntimeBody {
    match function {
        Callable::Function(id) => db.with_instance(None, || runtime_body_of(db, id)),
        Callable::Created(id, handle) => db.with_instance(Some(handle), || runtime_body_of(db, id)),
        Callable::Extern(_) => RuntimeBody::default(),
    }
}

/// The function that a call with the callee `callee` calls, if it is one: a
/// function is called by its name or, for a static function, by a path; the
/// left side of a path is a compile-time context.
fn called_function(db: &Database, callee: ExprId) -> Option<Callable> {
    match db.program_now().expr(callee) {
        Some(Expr::Path { .. }) => path_callable(db, callee),
        _ => match db.resolve_name_now(callee) {
            Some(Definition::Function(function)) => Some(Callable::Function(function)),
            _ => None,
        },
    }
}

/// The runtime calls and compile-time-only operations of the body of
/// `function` (see [`runtime_body`]).
fn runtime_body_of(db: &Database, function: FunctionId) -> RuntimeBody {
    let ast = db.program_now();
    let mut body = RuntimeBody::default();
    let Some(block) = ast
        .function(function)
        .and_then(|function| ast.block(function.body()))
    else {
        return body;
    };
    // The initializers of `comptime let` statements are compile-time
    // contexts.
    let roots = block
        .statements()
        .iter()
        .filter_map(|&statement| match ast.stmt(statement) {
            Some(Stmt::Expr { expr }) => Some(*expr),
            Some(Stmt::ComptimeLet { .. }) | None => None,
        })
        .chain(block.tail());
    for root in roots {
        let mut walk = ExprWalk::new(ast, root);
        while let Some(event) = walk.next() {
            let WalkEvent::Enter(id) = event else {
                continue;
            };
            match ast.expr(id) {
                // The operand of a `comptime` expression is a compile-time
                // context.
                Some(Expr::Comptime { .. }) => walk.skip_children(),
                // The literal is reported; its splices are not reported
                // again (decision 0021-reflection, §4).
                Some(Expr::TokenSequence(_)) => {
                    body.operations.push(Operation::Literal(id));
                    walk.skip_children();
                }
                // A module-qualified path that names a declaration is a
                // name of it (decision 0025-modules-imports-and-the-scheduler,
                // §7).
                Some(Expr::Name(_) | Expr::Path { .. }) if is_name(db, id) => {
                    if let Some(
                        Definition::BuiltinType(_)
                        | Definition::Class(_)
                        | Definition::AnonymousSelf(_),
                    ) = db.resolve_name_now(id)
                    {
                        body.operations.push(Operation::TypeValue(id));
                    }
                }
                Some(Expr::Call { callee, .. }) => {
                    // A group calls its contents (decision
                    // 0032-operator-syntax, §11), an unsafe block its value.
                    let target = crate::typeck::called_expr(ast, *callee);
                    // A call of `Memoize(F)` is a call of the memo intrinsic
                    // (decision 0022-factories-and-identity, §8), reported
                    // as one operation with its arguments.
                    if is_memoize_call(db, target) {
                        body.operations.push(Operation::Intrinsic {
                            call: id,
                            intrinsic: Intrinsic::Memoize,
                        });
                        walk.skip_children();
                        continue;
                    }
                    if let Some(intrinsic) = intrinsic_callee(db, target) {
                        // A registration outside `init` is reported by type
                        // checking (`E0023`) wherever it stands, so it is no
                        // operation of its own.
                        if intrinsic == Intrinsic::OnClassComplete {
                            walk.skip_children();
                            continue;
                        }
                        // An intrinsic that native code implements is no
                        // operation, and its arguments are runtime
                        // contexts (decision 0033-core-library-and-prelude,
                        // §5).
                        let Some(operation) = intrinsic_operation(id, intrinsic) else {
                            continue;
                        };
                        // Its arguments belong to the reported operation.
                        body.operations.push(operation);
                        walk.skip_children();
                        continue;
                    }
                    let Some(called) = called_function(db, target) else {
                        continue;
                    };
                    if signature(db, called)
                        .is_some_and(|signature| involves_compile_time_only(&signature))
                    {
                        // Its arguments belong to the reported operation.
                        body.operations.push(Operation::Call {
                            call: id,
                            callee: called,
                        });
                        walk.skip_children();
                    } else {
                        body.calls.push((id, called));
                    }
                }
                // The type positions of its members belong to the reported
                // operation.
                Some(Expr::Class(_)) => {
                    body.operations.push(Operation::Class(id));
                    walk.skip_children();
                }
                Some(
                    Expr::Unsafe { .. }
                    | Expr::IntLiteral(_)
                    | Expr::Name(_)
                    | Expr::Unit
                    | Expr::Path { .. }
                    | Expr::Group { .. }
                    | Expr::Operator { .. }
                    | Expr::Error,
                )
                | None => {}
            }
        }
    }
    body
}

/// The runtime chain of `function`: the edges from `main` to it, outermost
/// first. The chain of `main` is empty.
fn chain(parents: &HashMap<Callable, Edge>, function: Callable) -> Vec<(Edge, Callable)> {
    let mut chain = Vec::new();
    let mut current = function;
    // Each function has at most one parent and the parents form a tree
    // rooted at `main`, so the walk ends; the bound only guards against an
    // inconsistent map.
    while let Some(&edge) = parents.get(&current)
        && chain.len() <= parents.len()
    {
        chain.push((edge, current));
        current = edge.caller;
    }
    chain.reverse();
    chain
}

/// The name of `function` for a diagnostic, qualified for a static
/// function (`P::Make`, `class@3:5::get`), or `?` if it has none.
fn function_name(db: &Database, function: Callable) -> String {
    match function {
        Callable::Function(function) => db.with_instance(None, || db.function_name_now(function)),
        Callable::Created(function, handle) => db.created_function_name(function, handle),
        Callable::Extern(function) => crate::resolve::callable_name(db, Callable::Extern(function))
            .map(|name| name.text().to_owned()),
    }
    .unwrap_or_else(|| "?".to_owned())
}

/// The message and the primary label of `E0048` for `operation`.
fn primary(db: &Database, operation: Operation) -> Diagnostic {
    match operation {
        Operation::Intrinsic { call, intrinsic } => with_primary(
            Diagnostic::error(format!("`{intrinsic}` can only be called at compile time")),
            node_span(db, call.into()),
            "called at runtime here",
        ),
        Operation::Call { call, callee } => {
            let name = function_name(db, callee);
            with_primary(
                Diagnostic::error(format!("`{name}` can only be called at compile time")),
                node_span(db, call.into()),
                "called at runtime here",
            )
        }
        Operation::Literal(literal) => with_primary(
            Diagnostic::error("a token sequence can only be created at compile time"),
            node_span(db, literal.into()),
            "created at runtime here",
        ),
        Operation::TypeValue(name) => with_primary(
            Diagnostic::error("a type can only be used as a value at compile time"),
            node_span(db, name.into()),
            "used as a value at runtime here",
        ),
        Operation::Class(class) => with_primary(
            Diagnostic::error("a class can only be created at compile time"),
            crate::typeck::keyword_span(db, class.into(), "class"),
            "created at runtime here",
        ),
    }
}

/// The diagnostic `E0048` for `operation`, in the body of `function`, the
/// function at the end of `chain`, which starts at `main` (the function is
/// `main` if the chain is empty).
///
/// The calls of the chain are secondary labels, innermost first, at most
/// [`MAX_CHAIN_LABELS`]; a note names the whole chain, shortened like the
/// chain of `E0044` if it has more than eight functions.
fn diagnostic(
    db: &Database,
    main: Callable,
    function: Callable,
    operation: Operation,
    chain: &[(Edge, Callable)],
) -> Diagnostic {
    let mut diagnostic = primary(db, operation).with_code(COMPILE_TIME_ONLY_AT_RUNTIME);
    for &(edge, callee) in chain.iter().rev().take(MAX_CHAIN_LABELS) {
        if let Some(span) = call_span(db, edge.call) {
            diagnostic = diagnostic.with_secondary_label(
                span,
                format!("`{}` is called at runtime here", function_name(db, callee)),
            );
        }
    }
    let names: Vec<String> = std::iter::once(main)
        .chain(chain.iter().map(|&(_, callee)| callee))
        .map(|function| function_name(db, function))
        .collect();
    diagnostic = diagnostic.with_note(format!("runtime call chain: {}", chain_note(&names, false)));
    match operation {
        // Only a compile-time block's run can inject (decision
        // 0016-token-sequences-and-inject, §3).
        Operation::Intrinsic {
            intrinsic: Intrinsic::Inject,
            ..
        } => diagnostic.with_help("call it from a `comptime { … }` block"),
        // A memoized factory returns a type, so it is called where a type
        // is expected (owner review of #352).
        Operation::Intrinsic {
            call,
            intrinsic: Intrinsic::Memoize,
        } => diagnostic.with_help(format!(
            "call it in a type position, e.g. `x: {}`, or inside `comptime`",
            memoized_call(db, call)
        )),
        Operation::Intrinsic { call, intrinsic } => {
            diagnostic.with_help(intrinsic_help(db, main, function, call, intrinsic))
        }
        Operation::Call { call, callee } => {
            let name = function_name(db, callee);
            let return_type = signature(db, callee)
                .map(|signature| signature.return_type().clone())
                .filter(Type::is_compile_time_only);
            if let Some(ty) = &return_type {
                diagnostic = diagnostic.with_note(format!(
                    "`{name}` returns a {}, which exists only at compile time",
                    compile_time_only_type(ty)
                ));
            }
            if let Some((param, ty)) = compile_time_only_param(db, callee) {
                diagnostic = diagnostic.with_note(format!(
                    "`{name}` has the parameter `{param}` of type {}, which exists only at \
                     compile time",
                    compile_time_only_type(&ty)
                ));
            }
            // A static function of a created type has no name that source
            // code can write (`class@2:5::make`), so the help shows the call
            // as written.
            let written = match callee {
                Callable::Created(..) => call_span(db, call)
                    .and_then(|span| db.source_text_of(span))
                    .unwrap_or("…")
                    .to_owned(),
                Callable::Function(_) | Callable::Extern(_) => {
                    let args = if has_params(db, callee) { "…" } else { "" };
                    format!("{name}({args})")
                }
            };
            if involves_only_type(db, callee) {
                // Owner review of #352: a function that returns a type is
                // called where a type is expected, or in compile-time code;
                // one that only takes types, in compile-time code.
                return diagnostic.with_help(if return_type == Some(Type::Type) {
                    type_position_help(&written)
                } else {
                    "call it inside `comptime`".to_owned()
                });
            }
            let binding = if return_type == Some(Type::TokenSequence) {
                "tokens"
            } else {
                "value"
            };
            diagnostic.with_help(binding_help(binding, &written))
        }
        Operation::Literal(_) => {
            diagnostic.with_help("create it in a function that only compile-time code calls")
        }
        // Owner review of #352.
        Operation::TypeValue(_) => {
            diagnostic.with_help("a type can be used in a type position or inside `comptime`")
        }
        Operation::Class(_) => diagnostic.with_help(
            "create it in a type position, inside `comptime`, or in a function that returns `Type`",
        ),
    }
}

/// The help of `E0048` for a function call `call` (as written in the help)
/// that returns a type: it is called where a type is expected.
fn type_position_help(call: &str) -> String {
    format!("call it in a type position, e.g. `x: {call}`, or inside `comptime`")
}

/// The help of `E0048` for a function call `call` (as written in the help)
/// whose value is bound to `binding` at compile time.
fn binding_help(binding: &str, call: &str) -> String {
    format!(
        "call it from a compile-time block or a `comptime let` initializer, \
         e.g. `comptime let {binding} = {call};`"
    )
}

/// The help of `E0048` for the call `call` of `intrinsic` (neither `inject`
/// nor `Memoize`) in the body of `function`: a `comptime` expression around
/// a call of `function` if it is a declared function, returns `I32`, has no
/// parameters and is not `main`, so that its value can be transferred to
/// runtime (`comptime port()`); otherwise one around the intrinsic call
/// itself if the intrinsic returns an `I32`, the only type that can be
/// transferred; otherwise the help for a function call of its return type:
/// a type position for `FieldType`, a `comptime let` for `field_name`.
fn intrinsic_help(
    db: &Database,
    main: Callable,
    function: Callable,
    call: ExprId,
    intrinsic: Intrinsic,
) -> String {
    let returns_i32 =
        signature(db, function).is_some_and(|signature| *signature.return_type() == Type::I32);
    let declared = matches!(function, Callable::Function(_));
    let written = if declared && function != main && returns_i32 && !has_params(db, function) {
        format!("{}()", function_name(db, function))
    } else {
        let written = call_span(db, call)
            .and_then(|span| db.source_text_of(span))
            .unwrap_or("…")
            .to_owned();
        match intrinsic.return_type() {
            backseat_ir::Type::Type => return type_position_help(&written),
            backseat_ir::Type::TokenSequence => return binding_help("tokens", &written),
            // `read_env`, `field_count` and `same_type`; `inject` and
            // `Memoize` have helps of their own.
            backseat_ir::Type::I32
            | backseat_ir::Type::Unit
            | backseat_ir::Type::Function(_)
            | backseat_ir::Type::Memoized(_)
            | backseat_ir::Type::PerCall
            | backseat_ir::Type::Spliceable => written,
        }
    };
    format!(
        "call it from a compile-time block or a `comptime` expression, e.g. `comptime {written}`"
    )
}

/// Whether the expression `expr` is a call of `Memoize`, whose value is a
/// memoized factory.
fn is_memoize_call(db: &Database, expr: ExprId) -> bool {
    matches!(
        db.program_now().expr(expr),
        Some(Expr::Call { callee, .. }) if intrinsic_callee(db, *callee) == Some(Intrinsic::Memoize)
    )
}

/// The call of a memoized factory for the help of `E0048` on the `Memoize`
/// operation `call`: the call as written if it calls the factory
/// (`Memoize(Box)(I32)`), otherwise the call of `Memoize` with an argument
/// list appended (`Memoize(Box)(…)`, or `()` for a factory without
/// parameters).
fn memoized_call(db: &Database, call: ExprId) -> String {
    let text = call_span(db, call)
        .and_then(|span| db.source_text_of(span))
        .unwrap_or("…");
    let Some(Expr::Call { callee, args }) = db.program_now().expr(call) else {
        return text.to_owned();
    };
    if is_memoize_call(db, *callee) {
        return text.to_owned();
    }
    let has_params = crate::memoize::memoized_factory(db, args)
        .is_none_or(|factory| has_params(db, Callable::Function(factory)));
    format!("{text}({})", if has_params { "…" } else { "" })
}

/// The source span of the call `call`, if it has one.
fn call_span(db: &Database, call: ExprId) -> Option<Span> {
    node_span(db, call.into())
}

#[cfg(test)]
mod tests {
    use backseat_ast::lower;
    use backseat_base::SourceMap;

    use super::*;

    /// The tail expression of the only function of `text`.
    fn tail(text: &str) -> ExprId {
        let mut sources = SourceMap::new();
        let file = sources.add("test.bs", text).unwrap();
        let parse = backseat_syntax::parse(file, text).unwrap();
        let ast = lower(&parse).unwrap();
        let function = program_functions(&ast)[0];
        let body = ast.function(function).unwrap().body();
        ast.block(body).unwrap().tail().unwrap()
    }

    #[test]
    fn only_calls_of_compile_time_only_intrinsics_are_runtime_operations() {
        let call = tail("function main() ~> I32 { f(1, 2) }");
        for intrinsic in Intrinsic::ALL {
            let expected = intrinsic
                .is_compile_time_only()
                .then_some(Operation::Intrinsic { call, intrinsic });
            assert_eq!(
                intrinsic_operation(call, intrinsic),
                expected,
                "{intrinsic}"
            );
        }
        for intrinsic in [
            Intrinsic::AddI32,
            Intrinsic::SubI32,
            Intrinsic::MulI32,
            Intrinsic::NegI32,
        ] {
            assert_eq!(intrinsic_operation(call, intrinsic), None, "{intrinsic}");
        }
        assert_eq!(
            intrinsic_operation(call, Intrinsic::ReadEnv),
            Some(Operation::Intrinsic {
                call,
                intrinsic: Intrinsic::ReadEnv
            })
        );
    }
}
