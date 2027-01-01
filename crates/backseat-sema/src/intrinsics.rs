//! The host's side of the compiler intrinsics (decision 0015-capability-gate,
//! §2, §4, §10): the capability gate and the reads of `read_env`, and the
//! diagnostics of a refused intrinsic request (`E0045`–`E0047`, and those of
//! a rejected `inject` of decision 0016-token-sequences-and-inject, §10,
//! whose host side is the module `inject`).
//!
//! # `read_env`
//!
//! When the interpreter executes a call of `read_env`, the host
//!
//! 1. resolves the token-sequence handle to its literal and checks that it
//!    holds exactly one token that is not trivia, an identifier, the name of
//!    the variable; otherwise it records why and refuses with
//!    [`Refusal::Rejected`] (`E0047`);
//! 2. checks the gate: if the execution policy does not grant
//!    [`Capability::ReadEnv`] of the name, it refuses with
//!    [`Refusal::Denied`] (`E0045`) and reads nothing;
//! 3. takes the variable's value from the read log of the revision, or asks
//!    the [`Environment`](crate::Environment) provider and records its
//!    answer (decision 0015, §6);
//! 4. parses the value as an `I32`; for an unset variable or a value that is
//!    not an `I32`, it records which and refuses with
//!    [`Refusal::Rejected`] (`E0046`);
//! 5. returns the value.
//!
//! The argument is checked before the gate, so that a malformed request
//! reports its form, not a grant that can't exist. A denied or malformed
//! request records nothing in the read log.

use backseat_base::Span;
use backseat_diagnostics::Diagnostic;
use backseat_interpreter::{Capability, EvaluationError, Refusal, TokenSequenceHandle};
use backseat_ir::Intrinsic;
use backseat_syntax::SyntaxKind;

use crate::database::{Database, Frontend};
use crate::evaluation::with_frame_labels;
use crate::resolve::with_primary;

/// Code of the diagnostic for a request that needs a capability that the
/// execution policy does not grant.
pub(crate) const CAPABILITY_DENIED: &str = "E0045";
/// Code of the diagnostic for an environment variable that is unset or not
/// an `I32`.
const INVALID_VARIABLE: &str = "E0046";
/// Code of the diagnostic for an argument of an intrinsic of the wrong form.
const MALFORMED_ARGUMENT: &str = "E0047";
/// Code of the diagnostic for `inject` executed by a run that is not a
/// compile-time block's.
pub(crate) const INJECT_OUTSIDE_BLOCK: &str = "E0049";
/// The message of `E0049` (decision 0016-token-sequences-and-inject, §10;
/// naming hook runs since decision
/// 0026-initialization-hooks-and-edit-ownership, §16).
pub(crate) const INJECT_OUTSIDE_BLOCK_MESSAGE: &str =
    "`inject` can only be called while a compile-time block or a hook runs";
/// Code of the diagnostic for a value that cannot be spliced into a token
/// sequence.
pub(crate) const CANNOT_BE_SPLICED: &str = "E0057";
/// Code of the diagnostic for an arithmetic intrinsic whose result does not
/// fit in `I32` (decision 0033-core-library-and-prelude, §6).
pub(crate) const ARITHMETIC_OVERFLOW: &str = "E0082";

/// Why the host rejected a request of an intrinsic with
/// [`Refusal::Rejected`]: the record from which the failed evaluation's
/// diagnostic is reported (decision 0014-transactions-and-compile-time-blocks,
/// §8, decision 0015-capability-gate, §4).
#[derive(Clone, PartialEq, Eq, Debug)]
pub(crate) enum Rejection {
    /// The argument of `intrinsic` does not have the form it requires
    /// (`E0047`): for `read_env`, a single identifier.
    ArgumentForm {
        /// The intrinsic.
        intrinsic: Intrinsic,
    },
    /// The environment variable `name` is not set (`E0046`).
    Unset {
        /// The name of the variable.
        name: String,
    },
    /// The value of the environment variable `name` is not valid Unicode
    /// (`E0046`).
    NotUnicode {
        /// The name of the variable.
        name: String,
    },
    /// The value of the environment variable `name` is not an `I32`
    /// (`E0046`).
    NotAnI32 {
        /// The name of the variable.
        name: String,
    },
    /// `inject` was executed by a run that is not a compile-time block's
    /// (`E0049`; decision 0016-token-sequences-and-inject, §3).
    OutsideBlock,
    /// The tokens of an `inject` call cannot be injected: syntax errors, an
    /// injected compile-time block, no declaration, or a duplicate
    /// (decision 0016-token-sequences-and-inject, §5, §6). Every problem of
    /// the first failing check, in source order.
    Injection(Vec<InjectionProblem>),
    /// The index `index` of `FieldType` or `field_name` is out of range for
    /// the type `type_name` (`E0056`; decision 0021-reflection, §2).
    FieldIndex {
        /// The index.
        index: i32,
        /// The name of the type.
        type_name: String,
        /// The number of fields of the type introduced so far.
        count: usize,
        /// Whether the type is a class.
        is_class: bool,
        /// Whether the class has a class-level block that has not
        /// finished, so that its fields are counted "so far".
        incomplete: bool,
        /// The name of the class's first unfinished block if written
        /// fields after it are not introduced yet.
        pending: Option<String>,
    },
    /// The value of the splice at `splice` is a negative `I32`, which
    /// cannot be spliced (`E0057`; decision 0021-reflection, §6).
    NegativeSplice {
        /// The value.
        value: i32,
        /// The span of the splice, from `$(` to `)`.
        splice: Span,
    },
    /// The value of the splice at `splice` is the anonymous type
    /// `type_name`, which has no name to splice (`E0057`; decision
    /// 0019-milestone-3b-plan, §15).
    AnonymousSplice {
        /// The printed name of the type, `class@L:C`.
        type_name: String,
        /// The span of the splice, from `$(` to `)`.
        splice: Span,
    },
    /// The creation of an anonymous type failed (decision
    /// 0022-factories-and-identity, §3): its diagnostic, `E0058` for a
    /// class in a header or `E0061` for a type that contains itself, with
    /// its primary label, to which the call-stack and site labels are
    /// added.
    Creation(Box<Diagnostic>),
    /// A memoized call re-entered the miss of its own key (`E0060`;
    /// decision 0022-factories-and-identity, §8); the misses in between
    /// continue it to the miss of that key.
    Reentry(Box<crate::memo::Reentry>),
    /// A module-level block registered a handler that its module has
    /// registered already (`E0004`; decision
    /// 0026-initialization-hooks-and-edit-ownership, §3), with its labels,
    /// to which the call-stack and site labels are added.
    Registration(Box<Diagnostic>),
    /// A lookup of a dependent path call found no static function
    /// (`E0059`), or a check or the arguments of a path call failed
    /// (`E0007`, `E0010`, `E0012`, `E0057`; decision
    /// 0029-parameter-dependent-paths, §9): the diagnostic with its primary
    /// label and the label naming what was found, to which the call-stack
    /// and site labels are added.
    PerCall(Box<crate::dependent::PerCallFailure>),
}

/// A problem of the tokens of an `inject` call: its diagnostic with the
/// primary label inside the literal (and, for a duplicate, the label on the
/// existing declaration), to which the injection labels are added.
#[derive(Clone, PartialEq, Eq, Debug)]
pub(crate) struct InjectionProblem {
    /// The diagnostic without the injection labels.
    pub(crate) diagnostic: Diagnostic,
    /// The text of the label on the `inject` call.
    pub(crate) call_label: &'static str,
}

/// Why the host did not serve a request of an intrinsic: the refusal, and
/// for [`Refusal::Rejected`] the reason.
pub(crate) type IntrinsicFailure = (Refusal, Option<Rejection>);

/// Serves a request of `read_env` with the token sequence `name` (see the
/// [module documentation](self)); a transformer run (`grant_nothing`) is
/// denied every capability (decision 0034, §5).
///
/// # Errors
///
/// Returns the refusal of a malformed, denied or failed request; a
/// [`Refusal::Rejected`] comes with its reason. A handle that refers to no
/// literal is an internal error.
pub(crate) fn read_env(
    db: &Database,
    name: TokenSequenceHandle,
    grant_nothing: bool,
) -> Result<i32, IntrinsicFailure> {
    let rejected = |rejection| (Refusal::Rejected, Some(rejection));
    let name = variable_name(db, name)?.ok_or_else(|| {
        rejected(Rejection::ArgumentForm {
            intrinsic: Intrinsic::ReadEnv,
        })
    })?;
    let capability = Capability::ReadEnv(name.clone());
    if grant_nothing || !db.execution_policy().capabilities.contains(&capability) {
        return Err((Refusal::Denied(capability), None));
    }
    let Some(value) = db.environment().read(&name) else {
        return Err(rejected(Rejection::Unset { name }));
    };
    let Some(value) = value.to_str() else {
        return Err(rejected(Rejection::NotUnicode { name }));
    };
    parse_i32(value).ok_or_else(|| rejected(Rejection::NotAnI32 { name }))
}

/// The name of the variable that the token sequence `handle` holds: its only
/// token that is not trivia, if it is an identifier (decision
/// 0016-token-sequences-and-inject, §1); `None` for any other sequence. A
/// literal and a created sequence are read alike (decision 0021-reflection,
/// §7).
///
/// # Errors
///
/// Returns an internal error if the handle refers to no sequence.
fn variable_name(
    db: &Database,
    handle: TokenSequenceHandle,
) -> Result<Option<String>, IntrinsicFailure> {
    let internal = || {
        (
            Refusal::Internal(format!("the token sequence {handle} has no literal")),
            None,
        )
    };
    let sequence = db.sequence(handle).ok_or_else(internal)?;
    let mut tokens = sequence
        .tokens
        .iter()
        .filter(|token| !token.kind().is_trivia());
    Ok(match (tokens.next(), tokens.next()) {
        (Some(token), None) if token.kind() == SyntaxKind::Ident => Some(token.text().to_owned()),
        _ => None,
    })
}

/// The `I32` that `text` spells: an optional `-` followed by one or more
/// ASCII decimal digits, within the range of `I32`, without whitespace, a
/// `+`, digit separators or a prefix (decision 0015-capability-gate, §2).
fn parse_i32(text: &str) -> Option<i32> {
    let digits = text.strip_prefix('-').unwrap_or(text);
    if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    text.parse().ok()
}

/// The diagnostic `E0045` for the request that the gate denied because it
/// needs `capability`, which failed the evaluation or block run at `site`
/// with `error` (decision 0015-capability-gate, §10).
pub(crate) fn denied_diagnostic(
    db: &Database,
    site: Option<Span>,
    error: &EvaluationError,
    capability: &Capability,
) -> Diagnostic {
    let Capability::ReadEnv(name) = capability;
    let diagnostic = refused_diagnostic(
        db,
        site,
        error,
        Diagnostic::error(format!(
            "reading the environment variable `{name}` at compile time is not permitted"
        ))
        .with_code(CAPABILITY_DENIED),
        &format!("needs the capability `ReadEnv({name})`"),
    );
    match db.frontend() {
        // The language server grants nothing, so there is no API to name
        // (decision 0028-ide-semantic-services, §7).
        Frontend::LanguageServer => diagnostic.with_note(LANGUAGE_SERVER_NOTE),
        Frontend::Driver => diagnostic
            .with_note(
                "capabilities are granted through the execution policy of the driver API; \
                 the command line grants none",
            )
            .with_help(format!(
                "grant `Capability::ReadEnv(\"{name}\")` to read `{name}`"
            )),
    }
}

/// The note of `E0045` in the language server (decision
/// 0028-ide-semantic-services, §7).
const LANGUAGE_SERVER_NOTE: &str = "the language server grants no capabilities";

/// The diagnostic of the per-call failure `failure` of a dependent path
/// (decision 0029-parameter-dependent-paths, §9) of the evaluation that
/// failed with `error`: its labels, then the call-stack labels and the site
/// label. A callee whose arguments did not match was never entered, so its
/// entry of the stack gets no label.
fn per_call_diagnostic(
    db: &Database,
    site: Option<Span>,
    error: &EvaluationError,
    failure: crate::dependent::PerCallFailure,
) -> Diagnostic {
    let stack = if failure.skip_callee {
        error.stack.get(1..).unwrap_or_default()
    } else {
        &error.stack
    };
    let diagnostic = with_frame_labels(db, failure.diagnostic, stack);
    match site {
        Some(site) => diagnostic.with_secondary_label(site, "evaluated at compile time here"),
        None => diagnostic,
    }
}

/// The diagnostics for the request that the host rejected for `rejection`,
/// which failed the evaluation or block run at `site` with `error`:
/// `E0046` or `E0047` for `read_env` (decision 0015-capability-gate, §10),
/// `E0049` or the problems of the injected tokens for `inject` (decision
/// 0016-token-sequences-and-inject, §10), `E0057` for a negative value
/// spliced (decision 0021-reflection, §6), labeled on the splice and
/// followed by the call-stack labels and the site.
///
/// The value of a variable is never shown: environment variables often hold
/// secrets, and diagnostics end up in logs.
pub(crate) fn rejected_diagnostics(
    db: &Database,
    site: Option<Span>,
    error: &EvaluationError,
    rejection: Rejection,
) -> Vec<Diagnostic> {
    let invalid = |name: &str, message: String| {
        refused_diagnostic(
            db,
            site,
            error,
            Diagnostic::error(message).with_code(INVALID_VARIABLE),
            "read at compile time here",
        )
        .with_help(format!(
            "set `{name}` to a decimal integer from {} to {}",
            i32::MIN,
            i32::MAX
        ))
    };
    if let Some(diagnostic) = crate::evaluation::fields::out_of_range(&rejection) {
        return vec![out_of_range_diagnostic(db, site, error, diagnostic)];
    }
    let diagnostic = match rejection {
        Rejection::ArgumentForm { intrinsic } => refused_diagnostic(
            db,
            site,
            error,
            Diagnostic::error(format!(
                "the argument of `{intrinsic}` is not a single identifier"
            ))
            .with_code(MALFORMED_ARGUMENT),
            "expected one identifier, the variable's name",
        )
        .with_help(format!(
            "write the name as the only token: `{intrinsic}(`{{ PORT }}`)`"
        )),
        Rejection::Unset { name } => {
            invalid(&name, format!("environment variable `{name}` is not set"))
        }
        Rejection::NotUnicode { name } => invalid(
            &name,
            format!("the value of the environment variable `{name}` is not valid Unicode"),
        ),
        Rejection::NotAnI32 { name } => invalid(
            &name,
            format!("the value of the environment variable `{name}` is not an `I32`"),
        ),
        Rejection::OutsideBlock => refused_diagnostic(
            db,
            site,
            error,
            Diagnostic::error(INJECT_OUTSIDE_BLOCK_MESSAGE).with_code(INJECT_OUTSIDE_BLOCK),
            "called outside a compile-time block",
        )
        .with_note(
            "only compile-time blocks among the declarations can inject declarations; \
             `comptime` expressions and `comptime let` cannot",
        )
        .with_help("call it from a `comptime { … }` block"),
        Rejection::Injection(problems) => {
            return problems
                .into_iter()
                .map(|problem| injection_diagnostic(db, site, error, problem))
                .collect();
        }
        Rejection::NegativeSplice { value, splice } => with_stack_labels(
            db,
            site,
            error,
            Diagnostic::error(format!("a negative value cannot be spliced: `{value}`"))
                .with_code(CANNOT_BE_SPLICED)
                .with_primary_label_message(splice, "cannot be spliced"),
        )
        .with_help("splicing a negative value is not supported yet"),
        Rejection::AnonymousSplice { type_name, splice } => with_stack_labels(
            db,
            site,
            error,
            Diagnostic::error(format!(
                "the anonymous type `{type_name}` cannot be spliced: it has no name"
            ))
            .with_code(CANNOT_BE_SPLICED)
            .with_primary_label_message(splice, "cannot be spliced"),
        ),
        Rejection::Creation(diagnostic) | Rejection::Registration(diagnostic) => {
            with_stack_labels(db, site, error, *diagnostic)
        }
        Rejection::PerCall(failure) => per_call_diagnostic(db, site, error, *failure),
        // A re-entry outside a miss: the re-entered entry reports it.
        Rejection::Reentry(reentry) => {
            reentry.report(db, &error.stack);
            return Vec::new();
        }
        // Reported above.
        Rejection::FieldIndex { .. } => return Vec::new(),
    };
    vec![diagnostic]
}

/// The `E0056` `diagnostic` of a field index out of range with its labels:
/// "out of range" on the index argument, the call-stack labels, and the
/// site label if the argument has the primary label.
fn out_of_range_diagnostic(
    db: &Database,
    site: Option<Span>,
    error: &EvaluationError,
    diagnostic: Diagnostic,
) -> Diagnostic {
    let call = intrinsic_call(error);
    let argument = call
        .and_then(|call| crate::evaluation::fields::index_argument(db, call))
        .or(call);
    let diagnostic = with_frame_labels(
        db,
        with_primary(diagnostic, argument.or(site), "out of range"),
        &error.stack,
    );
    match (argument, site) {
        (Some(_), Some(site)) => {
            diagnostic.with_secondary_label(site, "evaluated at compile time here")
        }
        _ => diagnostic,
    }
}

/// The diagnostic of the problem `problem` of injected tokens with the
/// injection labels (decision 0016-token-sequences-and-inject, §10): a
/// label on the `inject` call, the innermost entry of the error's stack;
/// the call-stack labels "in `f`, called here"; and the site, "evaluated at
/// compile time here".
fn injection_diagnostic(
    db: &Database,
    site: Option<Span>,
    error: &EvaluationError,
    problem: InjectionProblem,
) -> Diagnostic {
    let mut diagnostic = problem.diagnostic;
    if let Some(call) = intrinsic_call(error) {
        diagnostic = diagnostic.with_secondary_label(call, problem.call_label);
    }
    diagnostic = with_frame_labels(db, diagnostic, &error.stack);
    if let Some(site) = site {
        diagnostic = diagnostic.with_secondary_label(site, "evaluated at compile time here");
    }
    diagnostic
}

/// `diagnostic`, which has its primary label, with the call-stack labels of
/// `error` and the label on the evaluation's `site`.
fn with_stack_labels(
    db: &Database,
    site: Option<Span>,
    error: &EvaluationError,
    diagnostic: Diagnostic,
) -> Diagnostic {
    let diagnostic = with_frame_labels(db, diagnostic, &error.stack);
    match site {
        Some(site) => diagnostic.with_secondary_label(site, "evaluated at compile time here"),
        None => diagnostic,
    }
}

/// The diagnostic `E0082` (arithmetic overflow) of the evaluation or block
/// run at `site` that failed with `error`, an
/// [`ArithmeticOverflow`](backseat_interpreter::EvaluationErrorKind::ArithmeticOverflow)
/// of an arithmetic intrinsic (decision 0033-core-library-and-prelude, §6), a
/// program error (decision 0010-interpreter-and-host-interface, §8): the
/// interpreter's message, which names the operation with its operands; the
/// primary label "overflows here" on the intrinsic call, the innermost entry
/// of the error's stack; the call-stack labels "in `f`, called here"; and
/// the site, "evaluated at compile time here". If the call has no span, the
/// site is the primary label.
pub(crate) fn overflow_diagnostic(
    db: &Database,
    site: Option<Span>,
    error: &EvaluationError,
) -> Diagnostic {
    refused_diagnostic(
        db,
        site,
        error,
        Diagnostic::error(error.kind.to_string()).with_code(ARITHMETIC_OVERFLOW),
        "overflows here",
    )
}

/// The span of the intrinsic call that failed with `error`: the innermost
/// entry of its stack, which has no function.
fn intrinsic_call(error: &EvaluationError) -> Option<Span> {
    error
        .stack
        .first()
        .filter(|frame| frame.function.is_none())
        .and_then(|frame| frame.call_span)
}

/// `diagnostic` for a refused intrinsic request that failed the evaluation
/// or block run at `site` with `error`, with its labels (decision
/// 0015-capability-gate, §10): the primary label `primary` on the intrinsic
/// call, the innermost entry of the error's stack; the call-stack labels
/// "in `f`, called here"; and the site, "evaluated at compile time here".
///
/// If the call has no span, the site is the primary label.
fn refused_diagnostic(
    db: &Database,
    site: Option<Span>,
    error: &EvaluationError,
    diagnostic: Diagnostic,
    primary: &str,
) -> Diagnostic {
    let Some(call) = intrinsic_call(error) else {
        let diagnostic = with_primary(diagnostic, site, "evaluated at compile time here");
        return with_frame_labels(db, diagnostic, &error.stack);
    };
    let mut diagnostic = with_frame_labels(
        db,
        diagnostic.with_primary_label_message(call, primary),
        &error.stack,
    );
    if let Some(site) = site {
        diagnostic = diagnostic.with_secondary_label(site, "evaluated at compile time here");
    }
    diagnostic
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_are_parsed_like_i32_literals_with_an_optional_minus() {
        assert_eq!(parse_i32("8080"), Some(8080));
        assert_eq!(parse_i32("-1"), Some(-1));
        assert_eq!(parse_i32("0"), Some(0));
        assert_eq!(parse_i32("007"), Some(7));
        assert_eq!(parse_i32("-0"), Some(0));
        assert_eq!(parse_i32("2147483647"), Some(i32::MAX));
        assert_eq!(parse_i32("-2147483648"), Some(i32::MIN));
        for invalid in [
            "",
            "-",
            "+1",
            " 1",
            "1 ",
            "1_000",
            "0x10",
            "1.0",
            "2147483648",
            "-2147483649",
            "--1",
            "١",
        ] {
            assert_eq!(parse_i32(invalid), None, "{invalid:?}");
        }
    }
}
