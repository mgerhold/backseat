//! Type checking: the types of expressions and the diagnostics of function
//! bodies.
//!
//! Types are inferred bottom-up for every expression of one root
//! expression: a statement or the tail expression of a function body or of
//! the body of a compile-time block, or the expression of a type position
//! ([`infer`], memoized by the database per root). The diagnostics are then
//! collected in one walk per root ([`check_root`]), which also reports the
//! name resolution problems of the names in it, and gathered per body
//! ([`check_body`]) or type position ([`check_type_position`]).
//!
//! The initializer of a binding is a root of its own that precedes every
//! use of the binding, so the type of a binding (the type of its
//! initializer) is known before any use of it, and the value of a binding
//! on the left side of a path is evaluated before the root that uses it. The type of a body is the
//! type of its tail expression, or `Unit` if it has none (decision
//! 0013-compile-time-blocks, §3), and so is the type of an unsafe block
//! (decision 0017-first-output-slice, §5).

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};

use backseat_ast::{
    ArgumentList, Ast, Block, ClassId, ComptimeBlockId, DeclId, Expr, ExprId, ExternFunction,
    Function, FunctionId, IntValue, NodeId, Param, Provenance, Splice, Stmt, TypeExpr, TypeExprId,
};
use backseat_base::{Span, TextRange, TextSize};
use backseat_diagnostics::Diagnostic;
use backseat_ir::Intrinsic;
use backseat_syntax::Fixity;

use crate::database::{Database, Definition, type_name};
use crate::intrinsics::CANNOT_BE_SPLICED;
use crate::qualified::is_name;
use crate::resolve::{
    callable_name, callable_name_span, check_name_use, check_path_use, node_span, with_primary,
};
use crate::runtime::in_compile_time_only;
use crate::scope::{Context, Owner, member_type_positions, site_expr, type_position_expr};
use crate::ty::{Callable, Type};
use crate::walk::{ExprWalk, WalkEvent};
use crate::{memoize, path};

/// Code of the diagnostic for an integer literal outside the range of
/// `I32`.
const LITERAL_OUT_OF_RANGE: &str = "E0009";
/// Code of the diagnostic for a type position whose value is not a type.
const NOT_A_TYPE: &str = "E0007";
/// Code of the diagnostic for a call with the wrong number of arguments.
const WRONG_ARGUMENT_COUNT: &str = "E0010";
/// Code of the diagnostic for a call of a value that is not a function.
const NOT_CALLABLE: &str = "E0011";
/// Code of the diagnostic for a tail expression whose type is not the
/// declared return type, or an argument whose type is not its parameter's.
const MISMATCHED_TYPES: &str = "E0012";
/// Code of the diagnostic for a body without a tail expression.
const MISSING_TAIL_EXPRESSION: &str = "E0013";
/// Code of the diagnostic for a transfer of a value that is not `I32` to
/// runtime.
const INELIGIBLE_TRANSFER: &str = "E0039";
/// Code of the diagnostic for a call through a compile-time-only binding.
const CALL_THROUGH_BINDING: &str = "E0040";
/// Code of the diagnostic for a call of an extern function outside an
/// unsafe context.
const UNSAFE_CALL: &str = "E0051";

/// The largest value of an integer literal: 2³¹ − 1, the maximum of `I32`
/// (decision 0005-milestone-1-grammar, §6).
const MAX_LITERAL: u64 = 2_147_483_647;

/// The types of the expressions of one root expression, keyed by
/// expression.
pub(crate) type ExprTypes = HashMap<ExprId, Type>;

/// Infers the type of every expression of the root expression `root`: a
/// statement or the tail expression of a body, or the expression of a type
/// position.
///
/// The signatures of the functions that the root calls and the values of
/// the left sides of its paths are read as they are memoized: the caller
/// evaluates the sites they need first.
pub(crate) fn infer(db: &Database, root: ExprId) -> ExprTypes {
    let mut types = ExprTypes::new();
    infer_expr(db, root, &mut types);
    types
}

/// The root expressions of `owner` in source order: those of a body (see
/// [`body_roots`]), or the expression of a type position.
pub(crate) fn owner_roots(db: &Database, owner: Owner) -> Vec<ExprId> {
    let ast = db.program_now();
    let body = match owner {
        Owner::Function(function) => ast.function(function).map(Function::body),
        Owner::Block(block) => ast
            .comptime_block(block)
            .map(backseat_ast::ComptimeBlock::body),
        Owner::TypePosition(type_expr) => {
            return type_position_expr(ast, type_expr).into_iter().collect();
        }
    };
    body.and_then(|body| ast.block(body))
        .map_or_else(Vec::new, |block| body_roots(db, block))
}

/// The root expressions of a body in source order: the initializer of each
/// `comptime let` statement and the expression of each expression
/// statement, then its tail expression.
pub(crate) fn body_roots(db: &Database, block: &Block) -> Vec<ExprId> {
    block
        .statements()
        .iter()
        .filter_map(|&statement| db.program_now().stmt(statement).map(Stmt::expr))
        .chain(block.tail())
        .collect()
}

/// Infers the types of the expression `root` and its subexpressions.
///
/// Each expression is inferred at its `Exit` event, so children are
/// inferred before their parents. The [`ExprWalk`] does not recurse, so
/// deeply nested calls cannot overflow the call stack.
fn infer_expr(db: &Database, root: ExprId, types: &mut ExprTypes) {
    for event in ExprWalk::new(db.program_now(), root) {
        let WalkEvent::Exit(id) = event else {
            continue;
        };
        let ty = match db.program_now().expr(id) {
            // A call of `Memoize` has the type of the memoized factory
            // (decision 0022-factories-and-identity, §8).
            Some(Expr::Call { callee, args }) => match intrinsic_callee(db, *callee) {
                Some(Intrinsic::Memoize) => {
                    memoize::memoized_factory(db, args).map_or(Type::Error, Type::Memoized)
                }
                Some(intrinsic) => intrinsic_type(intrinsic.return_type()),
                // A call of a dependent path is known per call (decision
                // 0029-parameter-dependent-paths, §4).
                None if path::dependent_callee(db, *callee).is_some() => Type::PerCall,
                None => call_type(db, types.get(callee)),
            },
            Some(Expr::Comptime { operand }) => {
                comptime_type(db, id, types.get(operand).cloned().unwrap_or(Type::Error))
            }
            Some(Expr::IntLiteral(value)) => {
                if in_range(value) {
                    Type::I32
                } else {
                    Type::Error
                }
            }
            Some(Expr::Name(_)) => name_type(db, id),
            // A module-qualified path that names a declaration is typed as
            // a plain name of it (decision
            // 0025-modules-imports-and-the-scheduler, §7).
            Some(Expr::Path { .. }) if is_name(db, id) => name_type(db, id),
            Some(Expr::Unit) => Type::Unit,
            Some(Expr::TokenSequence(_)) => Type::TokenSequence,
            // The value of an unsafe block is its tail, or `unit` without
            // one (decision 0017-first-output-slice, §5); the tail is a
            // child, so its type is already inferred.
            Some(Expr::Unsafe { body }) => {
                db.program_now().block(*body).map_or(Type::Error, |block| {
                    block.tail().map_or(Type::Unit, |tail| {
                        types.get(&tail).cloned().unwrap_or(Type::Error)
                    })
                })
            }
            // A called dependent path names a static function that is
            // known per call (decision 0029-parameter-dependent-paths, §4).
            Some(Expr::Path { .. }) if path::dependent_callee(db, id).is_some() => Type::PerCall,
            // A path is the static function that it names (decision
            // 0020-classes-and-type-values, §8); its problems are reported
            // by `check_expr`.
            Some(Expr::Path { .. }) => path::path_callable(db, id).map_or(Type::Error, Type::from),
            // An anonymous class expression creates a type (decision
            // 0022-factories-and-identity, §2).
            Some(Expr::Class(_)) => Type::Type,
            // A group has the type of its contents (decision
            // 0032-operator-syntax, §11).
            Some(Expr::Group { inner }) => types.get(inner).cloned().unwrap_or(Type::Error),
            // An expanded operator use has the type of its expansion; a
            // failed expansion is an error node (decision 0034, §4, §5).
            Some(Expr::Operator { .. }) => crate::expansion::expansion_root(db, id)
                .and_then(|root| types.get(&root).cloned())
                .unwrap_or(Type::Error),
            Some(Expr::Error) | None => Type::Error,
        };
        types.insert(id, ty);
    }
}

/// The type of the name expression or module-qualified path `id`, by what
/// it denotes.
fn name_type(db: &Database, id: ExprId) -> Type {
    match db.resolve_name_now(id) {
        Some(Definition::Function(function)) => Type::Function(function),
        // A name that denotes a type is a value of type `Type`
        // (decision 0020-classes-and-type-values, §6), in every
        // context; its use at runtime is reported by `E0048`.
        Some(Definition::BuiltinType(_) | Definition::Class(_) | Definition::AnonymousSelf(_)) => {
            Type::Type
        }
        Some(Definition::ExternFunction(function)) => Type::ExternFunction(function),
        // A binding used at runtime is reported by `check_body`. The
        // initializer of a binding is a root that precedes every use
        // of it, so its type is inferred first.
        Some(Definition::Binding(binding))
            if is_compile_time(db, id) || in_compile_time_only(db, id) =>
        {
            db.body_scopes()
                .initializer(binding)
                .and_then(|initializer| db.type_of_now(initializer))
                .unwrap_or(Type::Error)
        }
        // A parameter is a runtime value; one used at compile time is
        // reported by `check_body`. Its type is its declared type,
        // the error type if that is erroneous.
        Some(Definition::Param(param))
            if !is_compile_time(db, id) || in_compile_time_only(db, id) =>
        {
            db.program_now()
                .param(param)
                .map_or(Type::Error, |param| db.resolve_type_now(param.ty()))
        }
        // An intrinsic is no value; a call of it has the intrinsic's
        // return type.
        // A precedence group is no value (`E0008`, reported by name
        // resolution).
        Some(
            Definition::Binding(_)
            | Definition::Param(_)
            | Definition::Intrinsic(_)
            | Definition::Group(_),
        )
        | None => Type::Error,
    }
}

/// The expression whose value a call with the callee `callee` calls:
/// `callee` without the groups around it (decision 0032-operator-syntax,
/// §11) and without the unsafe blocks around it, whose value is that of
/// their tail (decision 0032-operator-syntax, Grammar; decision
/// 0017-first-output-slice, §5, amended by #510). An unsafe block without a
/// tail, whose value is `unit`, is the expression itself.
pub(crate) fn called_expr(ast: &Ast, callee: ExprId) -> ExprId {
    let mut expr = ast.ungrouped(callee);
    while let Some(Expr::Unsafe { body }) = ast.expr(expr)
        && let Some(tail) = ast.block(*body).and_then(Block::tail)
    {
        expr = ast.ungrouped(tail);
    }
    expr
}

/// The intrinsic that the callee `callee` of a call names, if it is a name
/// that denotes an intrinsic (decision 0015-capability-gate, §5).
pub(crate) fn intrinsic_callee(db: &Database, callee: ExprId) -> Option<Intrinsic> {
    if !is_name(db, callee) {
        return None;
    }
    match db.resolve_name_now(callee) {
        Some(Definition::Intrinsic(intrinsic)) => Some(intrinsic),
        Some(
            Definition::Function(_)
            | Definition::ExternFunction(_)
            | Definition::BuiltinType(_)
            | Definition::Class(_)
            | Definition::AnonymousSelf(_)
            | Definition::Binding(_)
            | Definition::Param(_)
            | Definition::Group(_),
        )
        | None => None,
    }
}

/// The semantic type of the BIR type `ty` of a parameter or the result of
/// an intrinsic.
const fn intrinsic_type(ty: backseat_ir::Type) -> Type {
    match ty {
        backseat_ir::Type::I32 => Type::I32,
        backseat_ir::Type::Unit => Type::Unit,
        backseat_ir::Type::TokenSequence => Type::TokenSequence,
        backseat_ir::Type::Type => Type::Type,
        // No intrinsic takes or returns a function or a memoized factory
        // with a fixed signature, or a value known per call.
        backseat_ir::Type::Function(_)
        | backseat_ir::Type::Memoized(_)
        | backseat_ir::Type::PerCall
        | backseat_ir::Type::Spliceable => Type::Error,
    }
}

/// The type of a call whose callee has the type `callee`: the return type
/// of the called function or extern function, `Type` for a memoized
/// factory, or the error type if the callee is not a function (reported by
/// [`check_body`]) or has the error type.
fn call_type(db: &Database, callee: Option<&Type>) -> Type {
    callee
        .and_then(Type::called)
        .and_then(|callable| db.callable_signature_now(callable))
        .map_or(Type::Error, |signature| signature.return_type().clone())
}

/// The type of the compile-time expression `id` whose operand has the type
/// `operand` (decision 0009-compile-time-expressions, §5, §8).
///
/// A compile-time expression in a compile-time context is nested (reported
/// by the parser) and transparent: it has its operand's type. Otherwise it
/// is a transfer to runtime, which only `I32` values can cross; the transfer
/// of any other value, a `Unit` value, a token sequence or a type included
/// (reported by [`check_body`]), has the error type. In the body of a
/// compile-time-only function, whose `comptime` code is evaluated per call,
/// it has its operand's type (decision 0022-factories-and-identity, §1).
fn comptime_type(db: &Database, id: ExprId, operand: Type) -> Type {
    if is_compile_time(db, id) || in_compile_time_only(db, id) {
        return operand;
    }
    match operand {
        Type::I32 => Type::I32,
        Type::Unit
        | Type::TokenSequence
        | Type::Type
        | Type::Class(_)
        | Type::Anonymous(_)
        | Type::Function(_)
        | Type::ExternFunction(_)
        | Type::CreatedFunction(..)
        | Type::Memoized(_)
        | Type::PerCall
        | Type::Error => Type::Error,
    }
}

/// Whether the expression `expr` is in a compile-time context.
fn is_compile_time(db: &Database, expr: ExprId) -> bool {
    db.body_scopes().context(expr) == Some(Context::CompileTime)
}

/// Whether an integer literal with the value fits into `I32`.
fn in_range(value: &IntValue) -> bool {
    value.to_u64().is_some_and(|value| value <= MAX_LITERAL)
}

/// The help of `E0009` (an integer literal out of range) for the written operand of a prefix `-`
/// (decision 0032, §16): there are no negative literals, so `-2147483648` is the prefix `-`
/// applied to `2147483648`.
const SMALLEST_I32_HELP: &str = "the smallest `I32` is written `-2147483647 - 1`";

/// Whether the integer literal `literal` is the written operand of a prefix `-`: a node of the
/// expansion of a prefix `-` use whose operand, as written, is that literal itself (decision
/// 0032, §16; decision 0034, §10). A parenthesized operand, `-(2147483648)`, does not count.
fn is_operand_of_prefix_minus(db: &Database, literal: ExprId) -> bool {
    let ast = db.program_now();
    let Some((use_, _, _)) = ast.provenance(literal).and_then(Provenance::expansion) else {
        return false;
    };
    let Some(Expr::Operator {
        symbol,
        fixity: Fixity::Prefix,
        operands,
    }) = ast.expr(use_)
    else {
        return false;
    };
    let [operand] = operands.as_slice() else {
        return false;
    };
    symbol.text() == "-"
        && matches!(ast.expr(*operand), Some(Expr::IntLiteral(_)))
        && node_span(db, (*operand).into()) == node_span(db, literal.into())
}

/// Reports the problems of the body of `function` (with ID `id`): those of
/// its root expressions ([`Database::root_check_diagnostics`]), and a
/// missing tail expression in a function that does not return `Unit`.
///
/// Nothing is reported for a return type with the error type, which stands
/// for an error that has already been reported.
pub(crate) fn check_body(
    db: &Database,
    id: FunctionId,
    function: &Function,
    diagnostics: &mut Vec<Diagnostic>,
) {
    let Some(block) = db.program_now().block(function.body()) else {
        return;
    };
    for root in body_roots(db, block) {
        diagnostics.extend_from_slice(&db.root_check_diagnostics(root));
    }
    check_anonymous_names(db, DeclId::Function(id), diagnostics);
    if block.tail().is_some() {
        return;
    }
    // A body without a tail expression has type `Unit`.
    let return_type = return_type(db, id);
    if !return_type.is_error() && return_type != Type::Unit {
        diagnostics.push(missing_tail_expression(
            db,
            (id, function),
            block,
            &return_type,
            node_span(db, function.return_type().into()),
        ));
    }
}

/// Reports the names that denote nothing in the bodies of the static
/// functions of the anonymous classes in the code of the declaration `decl`
/// (`E0005`, see [`crate::scope::outermost_decl`]), once, when `decl` is
/// checked: they do not depend on values
/// (decision 0022-factories-and-identity, §2).
pub(crate) fn check_anonymous_names(
    db: &Database,
    decl: DeclId,
    diagnostics: &mut Vec<Diagnostic>,
) {
    let ast = db.program_now();
    let scopes = db.body_scopes();
    for owner in scopes.owners() {
        let Owner::Function(nested) = *owner else {
            continue;
        };
        if crate::scope::anonymous_class_of(ast, nested).is_none()
            || crate::scope::outermost_decl(ast, nested) != Some(decl)
        {
            continue;
        }
        let Some(block) = ast.function(nested).and_then(|node| ast.block(node.body())) else {
            continue;
        };
        for root in body_roots(db, block) {
            for event in ExprWalk::new(ast, root) {
                let WalkEvent::Enter(id) = event else {
                    continue;
                };
                match ast.expr(id) {
                    Some(Expr::Name(name)) if scopes.name(id).is_none() => {
                        diagnostics.extend(check_name_use(db, id, name, false));
                    }
                    // Marked paths do not depend on values either (decision
                    // 0035-hygiene-bound-names, §3).
                    Some(Expr::TokenSequence(_)) => crate::hygiene::check(db, id, diagnostics),
                    _ => {}
                }
            }
        }
    }
}

/// The return type of the function `id` in its signature: the error type
/// if it is erroneous or a class (`E0058`).
fn return_type(db: &Database, id: FunctionId) -> Type {
    db.function_signature_now(id)
        .map_or(Type::Error, |signature| signature.return_type().clone())
}

/// Reports the problems of the root expression `root` and its
/// subexpressions (see [`check_expr`]) and, if it is the tail expression of
/// a function body, a type other than the declared return type.
///
/// The expression of an expression statement may have any type; its value
/// is discarded (decision 0013-compile-time-blocks, §3). Nothing is
/// reported for an expression or a return type with the error type, which
/// stands for an error that has already been reported.
pub(crate) fn check_root(db: &Database, root: ExprId, diagnostics: &mut Vec<Diagnostic>) {
    check_expr(db, root, diagnostics);
    let Some(Owner::Function(id)) = db.body_scopes().owner(root) else {
        return;
    };
    let Some(function) = db.program_now().function(id) else {
        return;
    };
    let is_tail = db
        .program_now()
        .block(function.body())
        .is_some_and(|block| block.tail() == Some(root));
    if !is_tail {
        return;
    }
    let return_type = return_type(db, id);
    let tail_type = db.type_of_now(root).unwrap_or(Type::Error);
    // A tail known per call is a check point against the return type
    // (decision 0029-parameter-dependent-paths, §5).
    if !tail_type.is_error()
        && !tail_type.is_per_call()
        && !return_type.is_error()
        && tail_type != return_type
    {
        diagnostics.push(mismatched_types(
            db,
            root,
            &tail_type,
            &return_type,
            node_span(db, function.return_type().into()),
        ));
    }
}

/// Reports the problems of the type position `type_expr` if it is not a
/// single name (decision 0020-classes-and-type-values, §7): those of its
/// expression and subexpressions, which are in a compile-time context, and,
/// for an evaluation site, a value that is not a type (`E0007`). In the
/// body of a compile-time-only function, a left side of a path is not
/// evaluated on its own: one whose static type is not `Type` is `E0007`,
/// labeled "expected a type" (decision 0029-parameter-dependent-paths, §2).
///
/// A site whose expression has the error type has a reported error
/// already; one known per call is a check point (decision
/// 0029-parameter-dependent-paths, §5).
pub(crate) fn check_type_position(
    db: &Database,
    type_expr: TypeExprId,
    diagnostics: &mut Vec<Diagnostic>,
) {
    let Some(root) = type_position_expr(db.program_now(), type_expr) else {
        return;
    };
    diagnostics.extend_from_slice(&db.root_check_diagnostics(root));
    if site_expr(db.program_now(), type_expr).is_none() {
        return;
    }
    let ty = db.type_of_now(root).unwrap_or(Type::Error);
    if matches!(ty, Type::Type | Type::PerCall | Type::Error) {
        return;
    }
    let label = if path::requires_static_left(db, type_expr) {
        "expected a type"
    } else {
        "evaluated at compile time here"
    };
    diagnostics.push(with_primary(
        Diagnostic::error(format!(
            "expected a type, found {}",
            path::found_value(db, &ty)
        ))
        .with_code(NOT_A_TYPE),
        node_span(db, type_expr.into()),
        label,
    ));
}

/// Reports the problems of the body of the compile-time block `block`
/// (decision 0013-compile-time-blocks, §2): those of the expressions of its
/// statements and of its tail expression with their subexpressions, all in a
/// compile-time context. The expressions may have any type, the tail
/// expression included, since its value is discarded.
///
/// The diagnostics are not part of the checks of the program: they belong
/// to the block's outcome (decision
/// 0014-transactions-and-compile-time-blocks, §3).
pub(crate) fn check_block(
    db: &Database,
    block: ComptimeBlockId,
    diagnostics: &mut Vec<Diagnostic>,
) {
    let Some(body) = db
        .program_now()
        .comptime_block(block)
        .and_then(|block| db.program_now().block(block.body()))
    else {
        return;
    };
    for root in body_roots(db, body) {
        diagnostics.extend_from_slice(&db.root_check_diagnostics(root));
    }
    check_anonymous_names(db, DeclId::ComptimeBlock(block), diagnostics);
}

/// The diagnostic for the tail expression `tail` of type `found` in a
/// function that returns `expected`, declared at `return_type_span`.
fn mismatched_types(
    db: &Database,
    tail: ExprId,
    found: &Type,
    expected: &Type,
    return_type_span: Option<Span>,
) -> Diagnostic {
    let expected_text = describe(db, expected);
    let found_text = describe(db, found);
    let mut diagnostic = with_primary(
        Diagnostic::error(format!(
            "mismatched types: expected {expected_text}, found {found_text}"
        ))
        .with_code(MISMATCHED_TYPES),
        node_span(db, crate::expansion::value_expr(db, tail).into()),
        &format!("expected {expected_text}, found {found_text}"),
    );
    if let Some(span) = return_type_span {
        diagnostic = diagnostic.with_secondary_label(span, "return type declared here");
    }
    // Calling the function would fix the mismatch if it returns the expected
    // type; the help shows the call only for a function without parameters,
    // whose arguments it would have to guess otherwise.
    if let Type::Function(function) = found
        && db
            .function_signature_now(*function)
            .is_some_and(|signature| {
                signature.return_type() == expected && signature.params().is_empty()
            })
    {
        diagnostic = diagnostic.with_help(format!("call the function: `{}()`", quote(db, tail)));
    }
    with_unit_value_help(db, diagnostic, tail, expected)
}

/// The help of the unit value for `E0012` (owner review of #352): if a
/// `Unit` value is expected and `expr` is exactly the type `Unit`, the value
/// was probably meant.
fn with_unit_value_help(
    db: &Database,
    diagnostic: Diagnostic,
    expr: ExprId,
    expected: &Type,
) -> Diagnostic {
    let names_unit = is_name(db, expr)
        && matches!(
            db.resolve_name_now(expr),
            Some(Definition::BuiltinType(Type::Unit))
        );
    if *expected == Type::Unit && names_unit {
        diagnostic.with_help("the unit value is written `unit`")
    } else {
        diagnostic
    }
}

/// The diagnostic for the body `block` of `function` without a tail
/// expression, which must return a value of `return_type` (decision
/// 0005-milestone-1-grammar, §9, and decision 0013-compile-time-blocks,
/// §7).
///
/// If the last statement is an expression statement whose expression has
/// the return type, removing its `;` makes it the tail expression, and a
/// secondary label on the `;` says so.
fn missing_tail_expression(
    db: &Database,
    (id, function): (FunctionId, &Function),
    block: &Block,
    return_type: &Type,
    return_type_span: Option<Span>,
) -> Diagnostic {
    let semicolon = removable_semicolon(db, block, return_type);
    let return_type = describe(db, return_type);
    let function_name = db.function_name_now(id).map_or_else(
        || "the function".to_owned(),
        |name| format!("function `{name}`"),
    );
    let mut diagnostic = with_primary(
        Diagnostic::error(format!(
            "missing tail expression: {function_name} must return a value of type {return_type}"
        ))
        .with_code(MISSING_TAIL_EXPRESSION),
        closing_brace_span(db, function),
        &format!("expected a value of type {return_type} before here"),
    );
    if let Some(span) = return_type_span {
        diagnostic = diagnostic.with_secondary_label(span, "return type declared here");
    }
    if let Some(span) = semicolon {
        diagnostic = diagnostic.with_secondary_label(span, "remove this `;` to return the value");
    }
    diagnostic
}

/// The span of the `;` of the last statement of `block` if it is an
/// expression statement whose expression has the type `return_type`.
///
/// The span of an expression statement ends with its `;`.
fn removable_semicolon(db: &Database, block: &Block, return_type: &Type) -> Option<Span> {
    let &last = block.statements().last()?;
    let Some(Stmt::Expr { expr }) = db.program_now().stmt(last) else {
        return None;
    };
    if db.type_of_now(*expr).as_ref() != Some(return_type) {
        return None;
    }
    last_byte(node_span(db, last.into())?)
}

/// The span of the last byte of `span`, or `None` if `span` is empty.
fn last_byte(span: Span) -> Option<Span> {
    let range = span.range();
    let start = range.end().checked_sub(TextSize::new(1))?;
    (start >= range.start()).then(|| Span::new(span.file(), TextRange::new(start, range.end())))
}

/// The span of the closing `}` of the body of `function`: the last byte of
/// the body, or an empty span at its end if the body is empty.
fn closing_brace_span(db: &Database, function: &Function) -> Option<Span> {
    let span = node_span(db, function.body().into())?;
    let range = span.range();
    let start = range
        .end()
        .checked_sub(TextSize::new(1))
        .filter(|&start| start >= range.start())
        .unwrap_or_else(|| range.end());
    Some(Span::new(span.file(), TextRange::new(start, range.end())))
}

/// Reports the problems of the expression `root` and its subexpressions:
/// unresolved names, intrinsics used as values, parameters used at compile
/// time, out-of-range literals, calls of values that are not functions,
/// wrong argument counts, arguments of the wrong type, paths, and the
/// member type positions of anonymous class expressions.
///
/// The problems are reported in a pre-order walk, at the `Enter` event of
/// each expression. The [`ExprWalk`] does not recurse, so deeply nested
/// calls cannot overflow the call stack.
fn check_expr(db: &Database, root: ExprId, diagnostics: &mut Vec<Diagnostic>) {
    // The callees of the calls entered so far; a call is entered before its
    // callee.
    let mut callees = HashSet::new();
    let mut walk = ExprWalk::new(db.program_now(), root);
    while let Some(event) = walk.next() {
        let WalkEvent::Enter(id) = event else {
            continue;
        };
        match db.program_now().expr(id) {
            // In the body of a static function of an anonymous class, which
            // is checked per created type, an undeclared name is reported
            // once, with the code around the class (`check_anonymous_names`).
            Some(Expr::Name(_))
                if db.body_scopes().name(id).is_none()
                    && db
                        .expr_function(id)
                        .and_then(|function| db.instance_of(function))
                        .is_some() => {}
            Some(Expr::Name(name)) => {
                diagnostics.extend(check_name_use(db, id, name, callees.contains(&id)));
            }
            Some(Expr::IntLiteral(value)) => {
                if !in_range(value) {
                    let mut diagnostic = with_primary(
                        Diagnostic::error(format!(
                            "integer literal `{}` is out of range for `I32`",
                            quote(db, id)
                        ))
                        .with_code(LITERAL_OUT_OF_RANGE),
                        node_span(db, id.into()),
                        "does not fit into `I32`",
                    )
                    .with_note(format!("the maximum value is {MAX_LITERAL}"));
                    if is_operand_of_prefix_minus(db, id) {
                        diagnostic = diagnostic.with_help(SMALLEST_I32_HELP);
                    }
                    diagnostics.push(diagnostic);
                }
            }
            Some(Expr::Call { callee, args }) => {
                callees.insert(*callee);
                if intrinsic_callee(db, *callee) == Some(Intrinsic::Memoize) {
                    // An intrinsic as the argument is `E0060`, not `E0008`.
                    callees.extend(
                        args.iter()
                            .filter(|&&arg| intrinsic_callee(db, arg).is_some()),
                    );
                    memoize::check_arguments(db, args, diagnostics);
                    continue;
                }
                if intrinsic_callee(db, *callee) == Some(Intrinsic::OnClassComplete) {
                    // A registration (decision
                    // 0026-initialization-hooks-and-edit-ownership, §3) checks
                    // its argument as a handler, not as an expression.
                    walk.skip_children();
                    crate::hooks::check_call(db, id, args, diagnostics);
                    continue;
                }
                if let Some(intrinsic) = intrinsic_callee(db, *callee) {
                    check_intrinsic_arguments(db, id, intrinsic, args, diagnostics);
                    continue;
                }
                diagnostics.extend(check_callable(db, *callee));
                diagnostics.extend(check_call_through_binding(db, *callee));
                diagnostics.extend(check_unsafe_call(db, id, *callee));
                check_function_arguments(db, *callee, args, diagnostics);
            }
            Some(Expr::Comptime { operand }) => {
                diagnostics.extend(check_transfer(db, id, *operand));
            }
            // The walk does not enter the left side of a path, which is a
            // type position of its own; its problems are reported with the
            // path's.
            Some(Expr::Path { .. }) => {
                path::check(db, id, diagnostics);
                diagnostics.extend(check_path_use(db, id, callees.contains(&id)));
            }
            Some(Expr::Class(class)) => check_members(db, *class, diagnostics),
            Some(Expr::TokenSequence(tokens)) => {
                // The marked paths, resolved where the literal is written
                // (decision 0035-hygiene-bound-names, §3, §4); in the body
                // of a static function of an anonymous class, once, with the
                // code around the class (`check_anonymous_names`).
                if db
                    .expr_function(id)
                    .and_then(|function| db.instance_of(function))
                    .is_none()
                {
                    crate::hygiene::check(db, id, diagnostics);
                }
                diagnostics.extend(
                    tokens
                        .splices()
                        .iter()
                        .filter_map(|splice| check_splice(db, splice)),
                );
            }
            // The diagnostics of the expansion of an outermost use and of
            // the uses in its output (decision 0034, §11); the expansion
            // itself is checked as the use's child.
            Some(Expr::Operator { .. }) => {
                diagnostics.extend(crate::expansion::use_diagnostics(db, id));
            }
            Some(Expr::Unsafe { .. } | Expr::Unit | Expr::Group { .. } | Expr::Error) | None => {}
        }
    }
}

/// Reports the problems of the member type positions of the anonymous
/// class `class` that do not depend on values (decision
/// 0022-factories-and-identity, §2): a single name that denotes no type
/// (`E0006`, `E0007`) and an expression whose value is not a type
/// (`E0007`). The names were looked up in the scope of the class
/// expression (§4); the expressions are its children, checked with it.
fn check_members(db: &Database, class: ClassId, diagnostics: &mut Vec<Diagnostic>) {
    let ast = db.program_now();
    for (_, type_expr) in member_type_positions(ast, class) {
        let span = node_span(db, type_expr.into());
        let found = match ast.type_expr(type_expr) {
            Some(TypeExpr::Name(_)) => match db.resolve_type_name(type_expr) {
                Some((_, Some(Definition::Binding(binding)))) => db
                    .body_scopes()
                    .initializer(binding)
                    .and_then(|initializer| db.type_of_now(initializer)),
                Some((_, Some(Definition::Param(param)))) => ast
                    .param(param)
                    .map(|param| db.resolve_type_now(param.ty())),
                _ => {
                    crate::resolve::check_type(db, type_expr, diagnostics);
                    None
                }
            },
            Some(TypeExpr::Expr(expr)) => db.type_of_now(*expr),
            Some(TypeExpr::Error) | None => None,
        };
        // A type known per call is a check point (decision
        // 0029-parameter-dependent-paths, §5).
        let Some(found) =
            found.filter(|ty| !matches!(ty, Type::Type | Type::PerCall | Type::Error))
        else {
            continue;
        };
        let found = path::found_value(db, &found);
        diagnostics.push(with_primary(
            Diagnostic::error(format!("expected a type, found {found}")).with_code(NOT_A_TYPE),
            span,
            "expected a type",
        ));
    }
}

/// The diagnostic `E0057` for the splice `splice` if the type of its
/// expression alone rules its value out (decision 0021-reflection, §6):
/// `Unit`, a function, also an extern function, or a memoized factory
/// (decision 0022-factories-and-identity, §8). `I32`, `TokenSequence`
/// and `Type` can be spliced (a negative `I32` as a grouped prefix `-`,
/// decision 0035-hygiene-bound-names, §12), and an expression of the error type has a reported error.
fn check_splice(db: &Database, splice: &Splice) -> Option<Diagnostic> {
    let ty = db.type_of_now(splice.expr())?;
    let message = match &ty {
        // A value known per call is a check point (decision
        // 0029-parameter-dependent-paths, §5).
        Type::I32 | Type::TokenSequence | Type::Type | Type::PerCall | Type::Error => {
            return None;
        }
        Type::Function(_) | Type::ExternFunction(_) | Type::CreatedFunction(..) => {
            format!(
                "the {} cannot be spliced into a token sequence",
                describe(db, &ty)
            )
        }
        Type::Unit | Type::Class(_) | Type::Anonymous(_) | Type::Memoized(_) => format!(
            "a value of type {} cannot be spliced into a token sequence",
            describe(db, &ty)
        ),
    };
    let diagnostic = Diagnostic::error(message).with_code(CANNOT_BE_SPLICED);
    let diagnostic = match splice.provenance().span() {
        Some(span) => diagnostic.with_primary_label_message(span, "cannot be spliced"),
        None => diagnostic,
    };
    Some(diagnostic.with_note("only `I32`, `TokenSequence` and named types can be spliced"))
}

/// The diagnostic for the compile-time expression `id` with the operand
/// `operand` if it transfers a value that is not `I32` to runtime (decision
/// 0009-compile-time-expressions, §8).
///
/// A nested compile-time expression is in a compile-time context already and
/// transfers nothing.
fn check_transfer(db: &Database, id: ExprId, operand: ExprId) -> Option<Diagnostic> {
    if is_compile_time(db, id) || in_compile_time_only(db, id) {
        return None;
    }
    let ty = db.type_of_now(operand)?;
    match ty {
        Type::Unit
        | Type::TokenSequence
        | Type::Type
        | Type::Class(_)
        | Type::Anonymous(_)
        | Type::Function(_)
        | Type::ExternFunction(_)
        | Type::CreatedFunction(..)
        | Type::Memoized(_) => Some(
            with_primary(
                Diagnostic::error(format!(
                    "cannot transfer a value of type {} to runtime",
                    describe(db, &ty)
                ))
                .with_code(INELIGIBLE_TRANSFER),
                node_span(db, id.into()),
                "evaluated at compile time",
            )
            .with_note("only values of type `I32` can be transferred to runtime"),
        ),
        // A value known per call exists only in compile-time-only bodies,
        // where `comptime` transfers nothing.
        Type::I32 | Type::PerCall | Type::Error => None,
    }
}

/// The diagnostic for a call of `callee` if it calls a function through a
/// compile-time-only binding, which is not supported yet (decision
/// 0009-compile-time-expressions, §8), also through the groups and unsafe
/// blocks around the binding ([`called_expr`]).
///
/// A binding used at runtime has the error type and is reported as such; a
/// binding of type `I32` is not callable (see [`check_callable`]).
fn check_call_through_binding(db: &Database, callee: ExprId) -> Option<Diagnostic> {
    let callee = called_expr(db.program_now(), callee);
    let Some(Expr::Name(name)) = db.program_now().expr(callee) else {
        return None;
    };
    let Some(Definition::Binding(_)) = db.resolve_name_now(callee) else {
        return None;
    };
    let ty = db.type_of_now(callee)?;
    ty.callable()?;
    Some(with_primary(
        Diagnostic::error(format!(
            "calling a function through the compile-time binding `{name}` is not supported yet"
        ))
        .with_code(CALL_THROUGH_BINDING),
        node_span(db, callee.into()),
        &format!("a binding of {}", describe(db, &ty)),
    ))
}

/// The diagnostic for a call of `callee` if its value is not a function,
/// with a note for a class, which has no constructors yet (decision
/// 0020-classes-and-type-values, §6).
fn check_callable(db: &Database, callee: ExprId) -> Option<Diagnostic> {
    let ty = db.type_of_now(callee)?;
    match ty {
        Type::I32
        | Type::Unit
        | Type::TokenSequence
        | Type::Type
        | Type::Class(_)
        | Type::Anonymous(_) => {
            let diagnostic = with_primary(
                Diagnostic::error(format!(
                    "`{}` of type {} is not callable",
                    quote(db, callee),
                    describe(db, &ty)
                ))
                .with_code(NOT_CALLABLE),
                node_span(db, callee.into()),
                "not a function",
            );
            let is_class = is_name(db, callee)
                && matches!(db.resolve_name_now(callee), Some(Definition::Class(_)));
            Some(if is_class {
                diagnostic.with_note("classes have no constructors yet")
            } else {
                diagnostic
            })
        }
        // A dependent path is called per call; any other callee known per
        // call is not a function, since no function can return one yet
        // (decision 0029-parameter-dependent-paths, §5, owner review A).
        Type::PerCall if path::dependent_callee(db, callee).is_some() => None,
        Type::PerCall => Some(
            with_primary(
                Diagnostic::error("a value that is known per call is not a function")
                    .with_code(NOT_CALLABLE),
                node_span(db, callee.into()),
                "known per call",
            )
            .with_note("no function can return a function yet"),
        ),
        Type::Function(_)
        | Type::ExternFunction(_)
        | Type::CreatedFunction(..)
        | Type::Memoized(_)
        | Type::Error => None,
    }
}

/// The diagnostic `E0051` for the call `call` of `callee` if `callee` names
/// an extern function and the call is not in an unsafe context (decision
/// 0017-first-output-slice, §4, §11).
///
/// Only a call is unsafe: naming an extern function without calling it is
/// not reported. A call through a binding is reported as such (`E0040`).
/// The groups and unsafe blocks around the callee are looked through
/// ([`called_expr`]).
fn check_unsafe_call(db: &Database, call: ExprId, callee: ExprId) -> Option<Diagnostic> {
    // The call itself must be in an unsafe context, not only the callee:
    // `unsafe { putchar }(72)` calls outside the block.
    let callee = called_expr(db.program_now(), callee);
    let Some(Definition::ExternFunction(function)) = db.resolve_name_now(callee) else {
        return None;
    };
    if db.body_scopes().is_unsafe(call) {
        return None;
    }
    let name = quote(db, callee);
    let mut diagnostic = with_primary(
        Diagnostic::error(format!(
            "call of the unsafe function `{name}` requires an `unsafe` block"
        ))
        .with_code(UNSAFE_CALL),
        node_span(db, call.into()),
        "call of an unsafe function",
    );
    if let Some(span) = db
        .program_now()
        .extern_function(function)
        .and_then(ExternFunction::unsafe_span)
    {
        diagnostic = diagnostic.with_secondary_label(span, "declared unsafe here");
    }
    Some(
        diagnostic
            .with_note("the compiler cannot check what a C function does")
            .with_help("wrap the call in `unsafe { … }`"),
    )
}

/// Reports the problems of the argument list `args` of a call of `callee`
/// if it calls a function or an extern function (decision
/// 0017-first-output-slice, §2, §3): a number
/// of arguments other than the function's number of parameters (`E0010`),
/// or else each argument whose type is not the type of its parameter
/// (`E0012`).
///
/// A call with the wrong number of arguments pairs no argument with a
/// parameter, so it gets no `E0012` (owner preference on #252). Nothing is
/// reported for a [malformed](ArgumentList::is_malformed) argument list,
/// whose number of arguments may be wrong, or for an argument or a
/// parameter with the error type.
fn check_function_arguments(
    db: &Database,
    callee: ExprId,
    args: &ArgumentList,
    diagnostics: &mut Vec<Diagnostic>,
) {
    let Some(callee_type) = db.type_of_now(callee) else {
        return;
    };
    let Some(function) = callee_type.called() else {
        return;
    };
    if args.is_malformed() {
        return;
    }
    let Some(signature) = db.callable_signature_now(function) else {
        return;
    };
    let params = signature.params();
    if args.len() != params.len() {
        let mut diagnostic = wrong_argument_count(&describe(db, &callee_type), params.len(), args);
        if let Some(span) = callable_name_span(db, function) {
            // An extern function is only declared (like `E0007` and `E0051`).
            let label = match function {
                Callable::Function(_) | Callable::Created(..) => "function defined here",
                Callable::Extern(_) => "function declared here",
            };
            diagnostic = diagnostic.with_secondary_label(span, label);
        }
        diagnostics.push(diagnostic);
        return;
    }
    let param_types = param_type_exprs(db, function);
    for (index, _, diagnostic) in mismatched_arguments(db, args, params.iter().cloned()) {
        diagnostics.push(
            match param_types
                .get(index)
                .and_then(|&ty| node_span(db, ty.into()))
            {
                Some(span) => diagnostic.with_secondary_label(span, "parameter declared here"),
                None => diagnostic,
            },
        );
    }
}

/// The type expressions of the parameters of `function`, in order.
pub(crate) fn param_type_exprs(db: &Database, function: Callable) -> Vec<TypeExprId> {
    let ast = db.program_now();
    let params = match function {
        Callable::Function(function) | Callable::Created(function, _) => {
            ast.function(function).map(Function::params)
        }
        Callable::Extern(function) => ast.extern_function(function).map(ExternFunction::params),
    };
    params
        .map_or(&[][..], |params| ast.params(params))
        .iter()
        .filter_map(|&param| ast.param(param).map(Param::ty))
        .collect()
}

/// Reports the problems of the argument list `args` of the call `call` of
/// `intrinsic` (decision 0015-capability-gate, §2, decision
/// 0016-token-sequences-and-inject, §3): a wrong number of arguments
/// (`E0010`), or else each argument whose type is not the type of its
/// parameter (`E0012`).
///
/// Nothing is reported for a [malformed](ArgumentList::is_malformed)
/// argument list, whose number of arguments may be wrong, or for an
/// argument with the error type.
fn check_intrinsic_arguments(
    db: &Database,
    call: ExprId,
    intrinsic: Intrinsic,
    args: &ArgumentList,
    diagnostics: &mut Vec<Diagnostic>,
) {
    if args.is_malformed() {
        return;
    }
    let params = intrinsic.params();
    if args.len() != params.len() {
        let mut diagnostic =
            wrong_argument_count(&format!("intrinsic `{intrinsic}`"), params.len(), args);
        // Its declaration in `core` (decision 0033-core-library-and-prelude, §13).
        if let Some(span) = crate::library::intrinsic_name_span(db, intrinsic) {
            diagnostic = diagnostic.with_secondary_label(span, "intrinsic declared here");
        }
        diagnostics.push(diagnostic);
        return;
    }
    let params = params.iter().map(|&param| intrinsic_type(param));
    for (_, expected, diagnostic) in mismatched_arguments(db, args, params) {
        diagnostics.push(diagnostic.with_note(intrinsic_parameter_note(
            db,
            call,
            intrinsic,
            &describe(db, &expected),
        )));
    }
}

/// The note of `E0012` (mismatched types) on an argument of the call
/// `call` of `intrinsic` whose parameter has the type `expected`, as
/// described: ``the parameter of `read_env` has type `I32` ``. A call
/// written in the literal of one of `core`'s transformers names the
/// operator of the use instead of the intrinsic, which the user can neither
/// see nor call (decision 0034, §11): ``the operands of `+` have type
/// `I32` ``, ``the operand of `-` has type `I32` ``.
pub(crate) fn intrinsic_parameter_note(
    db: &Database,
    call: ExprId,
    intrinsic: Intrinsic,
    expected: &str,
) -> String {
    let ast = db.program_now();
    let operator_use = ast
        .provenance(call)
        .and_then(Provenance::expansion)
        .filter(|&(_, _, transformer)| {
            db.core_module().is_some() && ast.module_of(transformer) == db.core_module()
        })
        .and_then(|(use_, _, _)| match ast.expr(use_) {
            Some(Expr::Operator {
                symbol, operands, ..
            }) => Some((symbol.text(), operands.len())),
            _ => None,
        });
    match operator_use {
        Some((symbol, 1)) => format!("the operand of `{symbol}` has type {expected}"),
        Some((symbol, _)) => format!("the operands of `{symbol}` have type {expected}"),
        None => format!("the parameter of `{intrinsic}` has type {expected}"),
    }
}

/// The diagnostic `E0010` for the argument list `args` of a call of
/// `callee`, described as in ``function `pick` `` or ``intrinsic
/// `read_env` ``, which takes `param_count` arguments, a number other than
/// the number of `args`. The primary label is on the argument list; the
/// caller adds its own labels.
pub(crate) fn wrong_argument_count(
    callee: &str,
    param_count: usize,
    args: &ArgumentList,
) -> Diagnostic {
    let supplied = match args.len() {
        1 => "1 argument was supplied".to_owned(),
        count => format!("{count} arguments were supplied"),
    };
    let (takes, label) = match param_count {
        0 => ("0 arguments".to_owned(), "expected no arguments".to_owned()),
        1 => ("1 argument".to_owned(), "expected 1 argument".to_owned()),
        count => (
            format!("{count} arguments"),
            format!("expected {count} arguments"),
        ),
    };
    with_primary(
        Diagnostic::error(format!("{callee} takes {takes} but {supplied}"))
            .with_code(WRONG_ARGUMENT_COUNT),
        args.provenance().span(),
        &label,
    )
}

/// The diagnostics `E0012` for the arguments `args` of a call whose types
/// are not the types `params` of their parameters, each with the index of
/// the argument and the parameter's type. The primary label is on the
/// argument; the caller adds its own labels and notes. An argument or a
/// parameter with the error type is not reported.
fn mismatched_arguments(
    db: &Database,
    args: &ArgumentList,
    params: impl IntoIterator<Item = Type>,
) -> Vec<(usize, Type, Diagnostic)> {
    let mut mismatches = Vec::new();
    for (index, (&arg, expected)) in args.iter().zip(params).enumerate() {
        let Some(found) = db.type_of_now(arg) else {
            continue;
        };
        // An argument known per call is a check point (decision
        // 0029-parameter-dependent-paths, §5).
        if expected.is_error() || found.is_error() || found.is_per_call() || found == expected {
            continue;
        }
        let expected_text = describe(db, &expected);
        let diagnostic = with_primary(
            Diagnostic::error(format!(
                "mismatched types: expected {expected_text}, found {}",
                describe(db, &found)
            ))
            .with_code(MISMATCHED_TYPES),
            node_span(db, crate::expansion::value_expr(db, arg).into()),
            &format!("expected {expected_text}"),
        );
        let diagnostic = with_unit_value_help(db, diagnostic, arg, &expected);
        mismatches.push((index, expected, diagnostic));
    }
    mismatches
}

/// Describes a type for a diagnostic message: `` `I32` ``, `` `Unit` ``,
/// `` `TokenSequence` ``, `` `Type` ``, a class such as `` `Point` `` or
/// ``function `answer` ``, also for an extern function, qualified for a
/// static function (``function `Point::seen` ``), and a memoized factory
/// `` `Memoize(Box)` ``.
pub(crate) fn describe(db: &Database, ty: &Type) -> String {
    match ty {
        Type::I32
        | Type::Unit
        | Type::TokenSequence
        | Type::Type
        | Type::Class(_)
        | Type::Anonymous(_)
        | Type::Memoized(_) => {
            type_name(db, ty).map_or_else(|| "a class".to_owned(), |name| format!("`{name}`"))
        }
        Type::Function(function) => db.function_name_now(*function).map_or_else(
            || "a function".to_owned(),
            |name| format!("function `{name}`"),
        ),
        Type::CreatedFunction(function, handle) => {
            db.created_function_name(*function, *handle).map_or_else(
                || "a function".to_owned(),
                |name| format!("function `{name}`"),
            )
        }
        Type::ExternFunction(_) => ty
            .callable()
            .and_then(|function| callable_name(db, function))
            .map_or_else(
                || "a function".to_owned(),
                |name| format!("function `{}`", name.text()),
            ),
        Type::PerCall => "a value known per call".to_owned(),
        Type::Error => "an erroneous type".to_owned(),
    }
}

/// The span of the keyword `keyword` that starts the node `node`: the
/// start of its span if its source text starts with the keyword, otherwise
/// (for a node without source text) its whole span.
pub(crate) fn keyword_span(db: &Database, node: NodeId, keyword: &str) -> Option<Span> {
    let span = node_span(db, node)?;
    if !db
        .source_text_of(span)
        .is_some_and(|text| text.starts_with(keyword))
    {
        return Some(span);
    }
    let start = span.range().start();
    let end = TextSize::try_from(keyword.len())
        .ok()
        .and_then(|length| start.checked_add(length))?;
    // A keyword in expanded code keeps the tag of its node's span (decision
    // 0034, §11).
    Some(span.with_range(TextRange::new(start, end)))
}

/// The source text of the expression `expr` for quoting it in a diagnostic
/// message, or `…` if its span is unknown or not in the database's source
/// text.
fn quote(db: &Database, expr: ExprId) -> Cow<'_, str> {
    // A bound name prints its referent (decision 0035-hygiene-bound-names,
    // §7).
    if let Some(name) = crate::hygiene::bound_name(db, expr.into()) {
        return Cow::Owned(name);
    }
    Cow::Borrowed(
        node_span(db, expr.into())
            .and_then(|span| db.source_text_of(span))
            .unwrap_or("…"),
    )
}
