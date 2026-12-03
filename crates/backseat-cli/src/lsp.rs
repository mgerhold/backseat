//! The subcommand `lsp`: runs the language server of `backseat-lsp` over stdin and stdout.
//!
//! Stdout carries only protocol messages. If the server stops because of an error (e.g. the
//! client closed stdin without `exit`), the error is rendered to a writer (stderr in the
//! executable) in the same format as the errors of the other commands, with the code `E0036`.

use std::error::Error;
use std::io::Write;

use backseat_base::SourceMap;
use backseat_diagnostics::{ColorMode, Diagnostic, Renderer};
use backseat_lsp::ExitStatus;

use crate::codes;
use crate::commands::Outcome;

/// Runs `backseat lsp` until the client sends `exit`. Succeeds only after `shutdown` and `exit`.
pub(crate) fn lsp(color: ColorMode, out: &mut impl Write) -> Outcome {
    match backseat_lsp::run_stdio() {
        Ok(ExitStatus::Success) => Outcome::Success,
        Ok(ExitStatus::Failure) => Outcome::Failure,
        Err(error) => {
            let diagnostic = Diagnostic::error(error_message(&error))
                .with_code(codes::LANGUAGE_SERVER_CONNECTION);
            // A failure to write is not reported; the exit status still is.
            let _ = Renderer::new(&SourceMap::new(), color).render(&diagnostic, out);
            Outcome::Failure
        }
    }
}

/// The message of `error` followed by the messages of its sources, separated by `: `.
fn error_message(error: &dyn Error) -> String {
    let mut message = error.to_string();
    let mut source = error.source();
    while let Some(error) = source {
        message.push_str(": ");
        message.push_str(&error.to_string());
        source = error.source();
    }
    message
}

#[cfg(test)]
mod tests {
    use super::*;
    use backseat_lsp::ServerError;

    #[test]
    fn error_messages_include_their_sources() {
        let error = ServerError::Io(std::io::Error::other("broken pipe"));
        assert_eq!(
            error_message(&error),
            "the language server's stdio transport failed: broken pipe"
        );
        assert_eq!(
            error_message(&ServerError::Disconnected),
            "the connection to the client was closed without an `exit` notification"
        );
    }
}
