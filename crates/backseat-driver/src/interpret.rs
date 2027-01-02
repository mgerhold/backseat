//! The result of interpreting a program's `main` function
//! ([`Compilation::interpret_main`](crate::Compilation::interpret_main)) and the message of a
//! failed run.

use backseat_ir::FuncId;
use backseat_sema::{Database, EvaluationError, EvaluationErrorKind, FrameInfo};

/// The most stack entries, after collapsing, that the message of a failed run names.
const MAX_STACK_ENTRIES: usize = 8;

/// The result of [`Compilation::interpret_main`](crate::Compilation::interpret_main): the
/// program's `main` function run by the compile-time interpreter (decision
/// 0010-interpreter-and-host-interface, §9).
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum InterpretOutcome {
    /// `main` returned this `I32` value. Its low 8 bits are the exit status that the native
    /// executable produces (decision 0006-entry-point-and-linking, §1).
    Returned(i32),
    /// `main` was not run: the file has no `main` function, or `main` or a function it calls
    /// has errors, which [`Compilation::diagnostics`](crate::Compilation::diagnostics) reports.
    NotPerformed,
    /// The run failed with a program error, such as an exhausted step budget, an exceeded
    /// call-depth limit or an arithmetic overflow (decision 0033-core-library-and-prelude, §6).
    Failed {
        /// The error and the call stack, innermost first, e.g. "interpreting `main` exceeded
        /// its budget of 10000000 steps (in `g`, called from `main`)".
        message: String,
        /// The code of the diagnostic that compile-time evaluation reports for the error, where
        /// it follows from the error alone (`backseat_sema::InterpretError::program_error_code`),
        /// e.g. `E0082` (arithmetic overflow).
        code: Option<&'static str>,
    },
    /// The run stopped at a call of the extern function with this name, which the interpreter
    /// cannot call (decision 0017-first-output-slice, §8). The differential comparison is not
    /// applicable to such a program; only its native result can be checked.
    ExternCall {
        /// The name of the called extern function, e.g. `putchar`.
        function: String,
    },
}

/// The name of the extern function with the BIR function ID `id` in the constructed program of
/// `db`, which includes injected declarations, or its ID if it has none.
pub(crate) fn extern_function_name(db: &Database, id: FuncId) -> String {
    // The run has constructed the program, so the queries are not canceled.
    db.declaration_of(id)
        .ok()
        .flatten()
        .and_then(|decl| db.program().ok()?.decl_name(decl))
        .map_or_else(|| id.to_string(), |name| name.text().to_owned())
}

/// The message of [`InterpretOutcome::Failed`] for the run of `main` that failed with `error`,
/// naming the functions of the stack with their names in the file of `db`.
///
/// The stack follows in parentheses, innermost first: "in `g`, called from `f`, called from
/// `main`". Consecutive entries with the same function collapse into one with a count ("in `f`
/// (1023 times)"); at most [`MAX_STACK_ENTRIES`] entries are named, followed by "… and N more
/// frames".
pub(crate) fn failure_message(db: &Database, error: &EvaluationError) -> String {
    let message = match &error.kind {
        EvaluationErrorKind::StepBudgetExhausted { budget } => {
            format!("interpreting `main` exceeded its budget of {budget} steps")
        }
        EvaluationErrorKind::CallDepthExceeded { limit } => {
            format!("interpreting `main` exceeded the call depth limit of {limit}")
        }
        kind @ (EvaluationErrorKind::Host(_)
        | EvaluationErrorKind::Internal(_)
        | EvaluationErrorKind::Mismatch { .. }
        | EvaluationErrorKind::PathCallArgumentCount { .. }
        | EvaluationErrorKind::PathCallArgumentType { .. }
        | EvaluationErrorKind::ArithmeticOverflow { .. }) => {
            format!("interpreting `main` failed: {kind}")
        }
    };
    let entries = collapse(&error.stack);
    let mut parts = Vec::new();
    let mut hidden = 0_usize;
    for (index, (function, count)) in entries.into_iter().enumerate() {
        if index >= MAX_STACK_ENTRIES {
            hidden = hidden.saturating_add(count);
            continue;
        }
        let name = function_name(db, function);
        let times = if count > 1 {
            format!(" ({count} times)")
        } else {
            String::new()
        };
        let prefix = if index == 0 { "in" } else { "called from" };
        parts.push(format!("{prefix} `{name}`{times}"));
    }
    if hidden > 0 {
        let frames = if hidden == 1 { "frame" } else { "frames" };
        parts.push(format!("… and {hidden} more {frames}"));
    }
    if parts.is_empty() {
        message
    } else {
        format!("{message} ({})", parts.join(", "))
    }
}

/// Collapses consecutive entries of `stack` with the same function into one entry with their
/// count. The entry frame (`None`, the last entry) is `main` itself. Any other entry without a
/// function is the call of an intrinsic that the host refused (decision 0015-capability-gate,
/// §4); it is no function of the program and is left out.
fn collapse(stack: &[FrameInfo]) -> Vec<(Option<FuncId>, usize)> {
    let mut entries: Vec<(Option<FuncId>, usize)> = Vec::new();
    let last = stack.len().saturating_sub(1);
    for (index, frame) in stack.iter().enumerate() {
        if frame.function.is_none() && index != last {
            continue;
        }
        match entries.last_mut() {
            Some((function, count)) if *function == frame.function => {
                *count = count.saturating_add(1);
            }
            _ => entries.push((frame.function, 1)),
        }
    }
    entries
}

/// The name of the function of a stack entry: `main` for the entry frame, otherwise the name of
/// the function of `db` with the BIR function ID ([`Database::function_of`]), qualified for a
/// static function (`Point::seen`), or its ID if it has no name.
fn function_name(db: &Database, function: Option<FuncId>) -> String {
    let Some(id) = function else {
        return String::from("main");
    };
    // The run has constructed the program, so the queries are not canceled.
    db.function_of(id)
        .ok()
        .flatten()
        .and_then(|function| db.function_name(function).ok().flatten())
        .unwrap_or_else(|| id.to_string())
}

#[cfg(test)]
mod tests {
    use backseat_base::SourceMap;
    use backseat_sema::Refusal;

    use super::*;

    /// The database of `function f() …`, `function g() …` and `function main() …`, so `fn0` is
    /// `f`, `fn1` is `g` and `fn2` is `main`.
    fn database() -> Database {
        let text = "function f() ~> I32 { g() }\nfunction g() ~> I32 { 1 }\nfunction main() ~> I32 { f() }\n";
        let mut sources = SourceMap::new();
        let file = sources.add("main.bs", text).unwrap();
        let parse = backseat_syntax::parse(file, text).unwrap();
        let ast = backseat_ast::lower(&parse).unwrap();
        Database::new(text, ast, parse.diagnostics().clone())
    }

    /// The stack entry of the BIR function `fnN`, or the entry frame for `None`.
    fn frame(function: Option<u32>) -> FrameInfo {
        FrameInfo {
            function: function.map(FuncId::new),
            call_span: None,
        }
    }

    #[test]
    fn budget_message_names_the_stack_innermost_first() {
        let error = EvaluationError {
            kind: EvaluationErrorKind::StepBudgetExhausted { budget: 5 },
            stack: vec![frame(Some(1)), frame(Some(0)), frame(None)],
        };
        assert_eq!(
            failure_message(&database(), &error),
            "interpreting `main` exceeded its budget of 5 steps \
             (in `g`, called from `f`, called from `main`)"
        );
    }

    #[test]
    fn depth_message_collapses_repeated_frames_and_caps_the_entries() {
        let mut stack = vec![frame(Some(0)); 3];
        for index in 0..10 {
            stack.push(frame(Some(index % 2)));
        }
        stack.push(frame(None));
        let error = EvaluationError {
            kind: EvaluationErrorKind::CallDepthExceeded { limit: 14 },
            stack,
        };
        // `f` 4 times (3 and the first of the alternation), then `g`, `f`, …: 11 entries with
        // the entry frame. 8 are named; the other 3 (`f`, `g`, `main`) hold one frame each.
        assert_eq!(
            failure_message(&database(), &error),
            "interpreting `main` exceeded the call depth limit of 14 \
             (in `f` (4 times), called from `g`, called from `f`, called from `g`, \
             called from `f`, called from `g`, called from `f`, called from `g`, \
             … and 3 more frames)"
        );
    }

    #[test]
    fn other_kinds_and_unknown_functions_are_named_as_they_are() {
        let error = EvaluationError {
            kind: EvaluationErrorKind::Host(Refusal::HasErrors),
            stack: vec![frame(Some(70)), frame(Some(2))],
        };
        assert_eq!(
            failure_message(&database(), &error),
            "interpreting `main` failed: the function or a function it depends on has errors \
             (in `fn70`, called from `main`)"
        );
        let error = EvaluationError {
            kind: EvaluationErrorKind::Host(Refusal::Internal("broken".to_owned())),
            stack: Vec::new(),
        };
        assert_eq!(
            failure_message(&database(), &error),
            "interpreting `main` failed: internal compiler error: broken"
        );
    }

    #[test]
    fn a_refused_intrinsic_call_is_not_named_as_a_frame() {
        // `read_env` refused in `g`, called from `main`: the innermost entry is the intrinsic
        // call, which has no function, and the last entry is the entry frame.
        let error = EvaluationError {
            kind: EvaluationErrorKind::Host(Refusal::Rejected),
            stack: vec![frame(None), frame(Some(1)), frame(None)],
        };
        assert_eq!(
            failure_message(&database(), &error),
            "interpreting `main` failed: the host rejected the request \
             (in `g`, called from `main`)"
        );
        let error = EvaluationError {
            kind: EvaluationErrorKind::Host(Refusal::Rejected),
            stack: vec![frame(None), frame(None)],
        };
        assert_eq!(
            failure_message(&database(), &error),
            "interpreting `main` failed: the host rejected the request (in `main`)"
        );
    }

    #[test]
    fn an_overflow_names_the_operation_and_the_frames_that_contain_it() {
        // `mul_i32` overflowed in `g`, called from `f`, called from `main`.
        let error = EvaluationError {
            kind: EvaluationErrorKind::ArithmeticOverflow {
                intrinsic: backseat_ir::Intrinsic::MulI32,
                operands: Box::new([65536, 65536]),
            },
            stack: vec![frame(None), frame(Some(1)), frame(Some(0)), frame(None)],
        };
        assert_eq!(
            failure_message(&database(), &error),
            "interpreting `main` failed: arithmetic overflow: `65536 * 65536` does not fit in \
             `I32` (in `g`, called from `f`, called from `main`)"
        );
    }
}
