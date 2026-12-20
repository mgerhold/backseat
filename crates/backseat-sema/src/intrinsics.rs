//! The host's side of the compiler intrinsics (decision 0015-capability-gate,
//! §2, §4, §10): the capability gate and the reads of `read_env`, and the
//! diagnostics of a refused intrinsic request (`E0045`–`E0047`).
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

use backseat_ast::Expr;

use crate::database::Database;
use crate::evaluation::with_frame_labels;
use crate::resolve::with_primary;

/// Code of the diagnostic for a request that needs a capability that the
/// execution policy does not grant.
const CAPABILITY_DENIED: &str = "E0045";
/// Code of the diagnostic for an environment variable that is unset or not
/// an `I32`.
const INVALID_VARIABLE: &str = "E0046";
/// Code of the diagnostic for an argument of an intrinsic of the wrong form.
const MALFORMED_ARGUMENT: &str = "E0047";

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
}

/// Why the host did not serve a request of `read_env`: the refusal, and for
/// [`Refusal::Rejected`] the reason.
pub(crate) type ReadEnvFailure = (Refusal, Option<Rejection>);

/// Serves a request of `read_env` with the token sequence `name` (see the
/// [module documentation](self)).
///
/// # Errors
///
/// Returns the refusal of a malformed, denied or failed request; a
/// [`Refusal::Rejected`] comes with its reason. A handle that refers to no
/// literal is an internal error.
pub(crate) fn read_env(db: &Database, name: TokenSequenceHandle) -> Result<i32, ReadEnvFailure> {
    let rejected = |rejection| (Refusal::Rejected, Some(rejection));
    let name = variable_name(db, name)?.ok_or_else(|| {
        rejected(Rejection::ArgumentForm {
            intrinsic: Intrinsic::ReadEnv,
        })
    })?;
    let capability = Capability::ReadEnv(name.clone());
    if !db.execution_policy().capabilities.contains(&capability) {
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
/// 0016-token-sequences-and-inject, §1); `None` for any other sequence.
///
/// # Errors
///
/// Returns an internal error if the handle refers to no literal.
fn variable_name(
    db: &Database,
    handle: TokenSequenceHandle,
) -> Result<Option<String>, ReadEnvFailure> {
    let internal = || {
        (
            Refusal::Internal(format!("the token sequence {handle} has no literal")),
            None,
        )
    };
    let literal = db.token_sequence_literal(handle).ok_or_else(internal)?;
    let Some(Expr::TokenSequence(tokens)) = db.ast().expr(literal) else {
        return Err(internal());
    };
    let mut tokens = tokens
        .tokens()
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
    refused_diagnostic(
        db,
        site,
        error,
        Diagnostic::error(format!(
            "reading the environment variable `{name}` at compile time is not permitted"
        ))
        .with_code(CAPABILITY_DENIED),
        &format!("needs the capability `ReadEnv({name})`"),
    )
    .with_note(
        "capabilities are granted through the execution policy of the driver API; \
         the command line grants none",
    )
    .with_help(format!(
        "grant `Capability::ReadEnv(\"{name}\")` to read `{name}`"
    ))
}

/// The diagnostic `E0046` or `E0047` for the request that the host rejected
/// for `rejection`, which failed the evaluation or block run at `site` with
/// `error` (decision 0015-capability-gate, §10).
///
/// The value of a variable is never shown: environment variables often hold
/// secrets, and diagnostics end up in logs.
pub(crate) fn rejected_diagnostic(
    db: &Database,
    site: Option<Span>,
    error: &EvaluationError,
    rejection: &Rejection,
) -> Diagnostic {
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
    match rejection {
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
            invalid(name, format!("environment variable `{name}` is not set"))
        }
        Rejection::NotUnicode { name } => invalid(
            name,
            format!("the value of the environment variable `{name}` is not valid Unicode"),
        ),
        Rejection::NotAnI32 { name } => invalid(
            name,
            format!("the value of the environment variable `{name}` is not an `I32`"),
        ),
    }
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
    let call = error
        .stack
        .first()
        .filter(|frame| frame.function.is_none())
        .and_then(|frame| frame.call_span);
    let Some(call) = call else {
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
