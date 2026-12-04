//! Type checking: the types of expressions and the diagnostics of function
//! bodies.
//!
//! Types are inferred bottom-up for every expression of every body
//! ([`infer`], memoized by the database). The diagnostics are then
//! collected in one walk per body ([`check_body`]), which also reports the
//! name resolution problems of the names in the body.

use std::collections::HashMap;

use backseat_ast::{ArgumentList, Block, Expr, ExprId, Function, IntValue};
use backseat_base::{Span, TextRange, TextSize};
use backseat_diagnostics::Diagnostic;

use crate::database::{Database, Definition};
use crate::resolve::{check_name_use, function_name_span, node_span, with_primary};
use crate::ty::Type;

/// Code of the diagnostic for an integer literal outside the range of
/// `I32`.
const LITERAL_OUT_OF_RANGE: &str = "E0009";
/// Code of the diagnostic for a call with the wrong number of arguments.
const WRONG_ARGUMENT_COUNT: &str = "E0010";
/// Code of the diagnostic for a call of a value that is not a function.
const NOT_CALLABLE: &str = "E0011";
/// Code of the diagnostic for a tail expression whose type is not the
/// declared return type.
const MISMATCHED_TYPES: &str = "E0012";
/// Code of the diagnostic for a body without a tail expression.
const MISSING_TAIL_EXPRESSION: &str = "E0013";

/// The largest value of an integer literal: 2³¹ − 1, the maximum of `I32`
/// (decision 0005-milestone-1-grammar, §6).
const MAX_LITERAL: u64 = 2_147_483_647;

/// The types of all expressions in function bodies, keyed by expression.
pub(crate) type ExprTypes = HashMap<ExprId, Type>;

/// Infers the type of every expression in the bodies of the database's
/// input.
pub(crate) fn infer(db: &Database) -> ExprTypes {
    let mut types = ExprTypes::new();
    for (_, function) in db.ast().functions() {
        let tail = db
            .ast()
            .block(function.body())
            .filter(|block| !has_statements(block))
            .and_then(Block::tail);
        if let Some(tail) = tail {
            infer_expr(db, tail, &mut types);
        }
    }
    types
}

/// Infers the types of the expression `root` and its subexpressions.
///
/// Children are inferred before their parents. The walk uses an explicit
/// stack instead of recursion, so deeply nested calls cannot overflow the
/// call stack.
fn infer_expr(db: &Database, root: ExprId, types: &mut ExprTypes) {
    // Each entry is an expression and whether its children are inferred.
    let mut stack = vec![(root, false)];
    while let Some((id, children_inferred)) = stack.pop() {
        let ty = match db.ast().expr(id) {
            Some(Expr::Call { callee, args }) if !children_inferred => {
                stack.push((id, true));
                stack.extend(args.iter().rev().map(|&arg| (arg, false)));
                stack.push((*callee, false));
                continue;
            }
            Some(Expr::Call { callee, .. }) => call_type(db, types.get(callee)),
            Some(Expr::IntLiteral(value)) => {
                if in_range(value) {
                    Type::I32
                } else {
                    Type::Error
                }
            }
            Some(Expr::Name(_)) => match db.resolve_name(id) {
                Some(Definition::Function(function)) => Type::Function(function),
                Some(Definition::BuiltinType(_)) | None => Type::Error,
            },
            // Compile-time syntax is not analyzed yet (#133); like an error
            // node, a compile-time expression has the error type, and its
            // operand is not inferred.
            Some(Expr::Comptime { .. } | Expr::Error) | None => Type::Error,
        };
        types.insert(id, ty);
    }
}

/// The type of a call whose callee has the type `callee`: the return type
/// of the called function, or the error type if the callee is not a
/// function (reported by [`check_body`]) or has the error type.
fn call_type(db: &Database, callee: Option<&Type>) -> Type {
    match callee {
        Some(Type::Function(function)) => db
            .function_signature(*function)
            .map_or(Type::Error, |signature| signature.return_type().clone()),
        Some(Type::I32 | Type::Error) | None => Type::Error,
    }
}

/// Whether an integer literal with the value fits into `I32`.
fn in_range(value: &IntValue) -> bool {
    value.to_u64().is_some_and(|value| value <= MAX_LITERAL)
}

/// Reports the problems of the body of `function`: those of its tail
/// expression and its subexpressions, a tail expression whose type is not
/// the declared return type, and a missing tail expression.
///
/// Nothing is reported for an expression or a return type with the error
/// type, which stands for an error that has already been reported.
pub(crate) fn check_body(db: &Database, function: &Function, diagnostics: &mut Vec<Diagnostic>) {
    let Some(block) = db.ast().block(function.body()) else {
        return;
    };
    if has_statements(block) {
        // Not analyzed yet (#133); like a body with an error tail, nothing
        // is reported for it.
        return;
    }
    let return_type = db.resolve_type(function.return_type());
    let return_type_span = node_span(db, function.return_type().into());
    let Some(tail) = block.tail() else {
        if !return_type.is_error() {
            diagnostics.push(missing_tail_expression(
                db,
                function,
                &return_type,
                return_type_span,
            ));
        }
        return;
    };
    let tail_type = db.type_of(tail).unwrap_or(Type::Error);
    if !tail_type.is_error() && !return_type.is_error() && tail_type != return_type {
        diagnostics.push(mismatched_types(
            db,
            tail,
            &tail_type,
            &return_type,
            return_type_span,
        ));
    }
    check_expr(db, tail, diagnostics);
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
        node_span(db, tail.into()),
        &format!("expected {expected_text}, found {found_text}"),
    );
    if let Some(span) = return_type_span {
        diagnostic = diagnostic.with_secondary_label(span, "return type declared here");
    }
    // Calling the function would fix the mismatch if it returns the expected
    // type; Milestone 1 functions take no arguments.
    if let Type::Function(function) = found
        && db
            .function_signature(*function)
            .is_some_and(|signature| signature.return_type() == expected)
    {
        diagnostic = diagnostic.with_help(format!("call the function: `{}()`", quote(db, tail)));
    }
    diagnostic
}

/// The diagnostic for the body of `function` without a tail expression,
/// which must return a value of `return_type` (decision
/// 0005-milestone-1-grammar, §9).
fn missing_tail_expression(
    db: &Database,
    function: &Function,
    return_type: &Type,
    return_type_span: Option<Span>,
) -> Diagnostic {
    let return_type = describe(db, return_type);
    let function_name = function.name().map_or_else(
        || "the function".to_owned(),
        |name| format!("function `{}`", name.text()),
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
    diagnostic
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
/// unresolved names, types used as values, out-of-range literals, calls of
/// values that are not functions and wrong argument counts.
///
/// Uses an explicit stack instead of recursion, so deeply nested calls
/// cannot overflow the call stack.
fn check_expr(db: &Database, root: ExprId, diagnostics: &mut Vec<Diagnostic>) {
    let mut stack = vec![root];
    while let Some(id) = stack.pop() {
        match db.ast().expr(id) {
            Some(Expr::Name(name)) => diagnostics.extend(check_name_use(db, id, name)),
            Some(Expr::IntLiteral(value)) => {
                if !in_range(value) {
                    diagnostics.push(
                        with_primary(
                            Diagnostic::error(format!(
                                "integer literal `{}` is out of range for `I32`",
                                quote(db, id)
                            ))
                            .with_code(LITERAL_OUT_OF_RANGE),
                            node_span(db, id.into()),
                            "does not fit into `I32`",
                        )
                        .with_note(format!("the maximum value is {MAX_LITERAL}")),
                    );
                }
            }
            Some(Expr::Call { callee, args }) => {
                diagnostics.extend(check_callable(db, *callee));
                diagnostics.extend(check_argument_count(db, *callee, args));
                stack.extend(args.iter().rev());
                stack.push(*callee);
            }
            // Not analyzed yet (#133), like an error node.
            Some(Expr::Comptime { .. } | Expr::Error) | None => {}
        }
    }
}

/// Whether the block has statements. Statements are compile-time syntax,
/// which is not analyzed yet (#133): such a body is treated like a body
/// whose tail is an error node, so neither its statements nor its tail are
/// inferred or checked.
fn has_statements(block: &Block) -> bool {
    !block.statements().is_empty()
}

/// The diagnostic for a call of `callee` if its value is not a function.
fn check_callable(db: &Database, callee: ExprId) -> Option<Diagnostic> {
    let ty = db.type_of(callee)?;
    match ty {
        Type::I32 => Some(with_primary(
            Diagnostic::error(format!(
                "`{}` of type {} is not callable",
                quote(db, callee),
                describe(db, &ty)
            ))
            .with_code(NOT_CALLABLE),
            node_span(db, callee.into()),
            "not a function",
        )),
        Type::Function(_) | Type::Error => None,
    }
}

/// The diagnostic for a call of `callee` with the argument list `args` if
/// it calls a function with a different number of arguments than the
/// function has parameters.
///
/// Nothing is reported for a [malformed](ArgumentList::is_malformed)
/// argument list, whose number of arguments may be wrong.
fn check_argument_count(db: &Database, callee: ExprId, args: &ArgumentList) -> Option<Diagnostic> {
    let callee_type = db.type_of(callee)?;
    let Type::Function(function) = callee_type else {
        return None;
    };
    // Milestone 1 functions have no parameters (decision
    // 0005-milestone-1-grammar, §8), so every argument is one too many.
    if args.is_empty() || args.is_malformed() {
        return None;
    }
    let supplied = match args.len() {
        1 => "1 argument was supplied".to_owned(),
        count => format!("{count} arguments were supplied"),
    };
    let mut diagnostic = with_primary(
        Diagnostic::error(format!(
            "{} takes 0 arguments but {supplied}",
            describe(db, &callee_type)
        ))
        .with_code(WRONG_ARGUMENT_COUNT),
        args.provenance().span(),
        "expected no arguments",
    );
    if let Some(span) = function_name_span(db, function) {
        diagnostic = diagnostic.with_secondary_label(span, "function defined here");
    }
    Some(diagnostic)
}

/// Describes a type for a diagnostic message: `` `I32` `` or
/// ``function `answer` ``.
fn describe(db: &Database, ty: &Type) -> String {
    match ty {
        Type::I32 => "`I32`".to_owned(),
        Type::Function(function) => db
            .ast()
            .function(*function)
            .and_then(Function::name)
            .map_or_else(
                || "a function".to_owned(),
                |name| format!("function `{}`", name.text()),
            ),
        Type::Error => "an erroneous type".to_owned(),
    }
}

/// The source text of the expression `expr` for quoting it in a diagnostic
/// message, or `…` if its span is unknown or not in the database's source
/// text.
fn quote(db: &Database, expr: ExprId) -> &str {
    node_span(db, expr.into())
        .and_then(|span| db.source_text_of(span))
        .unwrap_or("…")
}
