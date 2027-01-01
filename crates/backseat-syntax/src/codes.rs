//! The diagnostic codes of the lexical and syntax diagnostics, one per kind
//! of fix (development guide §6.1). The crate documentation lists the
//! messages under each code.
//!
//! [`not_supported_yet`] builds the diagnostic `E0023` for syntax that is
//! not supported yet; the semantic analysis uses it as well, for an
//! injected compile-time block.

use backseat_base::Span;
use backseat_diagnostics::Diagnostic;

/// A name declared twice; in the syntax, a second initialization in a module
/// (decision 0026, §1).
pub(crate) const DUPLICATE_DEFINITION: &str = "E0004";

/// Characters that cannot start a token.
pub(crate) const UNEXPECTED_CHARACTER: &str = "E0014";

/// A malformed integer literal.
pub(crate) const MALFORMED_INTEGER_LITERAL: &str = "E0015";

/// A block comment without its closing `*/`.
pub(crate) const UNTERMINATED_BLOCK_COMMENT: &str = "E0016";

/// A carriage return that is not followed by a line feed.
pub(crate) const LONE_CARRIAGE_RETURN: &str = "E0017";

/// A byte order mark at the start of the file.
pub(crate) const BYTE_ORDER_MARK: &str = "E0018";

/// A bidirectional formatting character in a comment.
pub(crate) const BIDIRECTIONAL_FORMATTING_CHARACTER: &str = "E0019";

/// An identifier that is not in Unicode Normalization Form C.
pub(crate) const IDENTIFIER_NOT_NFC: &str = "E0020";

/// A token other than the one the grammar expects ("expected X, found Y").
pub(crate) const UNEXPECTED_TOKEN: &str = "E0021";

/// An opening delimiter without its closing delimiter.
pub(crate) const UNCLOSED_DELIMITER: &str = "E0022";

/// Syntax of the language that is not supported yet.
pub(crate) const NOT_SUPPORTED_YET: &str = "E0023";

/// The primary label text of a diagnostic [`NOT_SUPPORTED_YET`].
pub(crate) const NOT_SUPPORTED_YET_LABEL: &str = "not supported yet";

/// A run that is no active operator in its position (decision 0032, §3).
pub(crate) const INACTIVE_OPERATOR: &str = "E0024";

/// An expression whose syntax tree exceeds the depth limit.
pub(crate) const EXPRESSION_TOO_DEEP: &str = "E0025";

/// A `comptime` inside a compile-time context (decision 0009, §5).
pub(crate) const NESTED_COMPTIME: &str = "E0037";

/// An extern declaration without `unsafe` (decision 0017, §3).
pub(crate) const EXTERN_WITHOUT_UNSAFE: &str = "E0052";

/// Code of the diagnostic for a project name that does not start with a
/// lowercase letter (decision 0025, §1), the code of the naming convention.
pub(crate) const NAMING_CONVENTION: &str = "E0055";

/// Code of the diagnostics for a malformed project file and a `project`
/// declaration outside it (decision 0025, §1, §21).
pub(crate) const PROJECT_FILE: &str = "E0063";

/// Operators that cannot be combined without parentheses (decision 0032,
/// §8, §9).
pub(crate) const OPERATORS_NEED_PARENTHESES: &str = "E0079";

/// Code of the diagnostic for an operator symbol that is not one allowed
/// run (decision 0032, §5).
pub(crate) const INVALID_OPERATOR_SYMBOL: &str = "E0076";

/// An internal compiler error: the tokens of an invisible operand group
/// that do not form one expression (decision 0034, §3).
pub(crate) const INTERNAL_ERROR: &str = "E0034";

/// A grammar declaration in generated code: an operator or precedence
/// declaration, a prelude directive or an operator import in injected
/// tokens (decision 0034, §9).
pub(crate) const GRAMMAR_IN_GENERATED_CODE: &str = "E0083";

/// The note of `E0083` (decision 0034, §9).
pub(crate) const GRAMMAR_FIXED_NOTE: &str =
    "a module's grammar is fixed before compile-time code runs";

/// The error `E0083` with the message `message` at `span`, the first word of
/// a grammar declaration in injected tokens (decision 0034, §9).
#[must_use]
pub(crate) fn grammar_in_generated_code(message: &str, span: Span) -> Diagnostic {
    Diagnostic::error(message)
        .with_code(GRAMMAR_IN_GENERATED_CODE)
        .with_primary_label_message(span, "in generated code")
        .with_note(GRAMMAR_FIXED_NOTE)
}

/// The error `E0023` with the message `message`, for syntax that is not
/// supported yet at `span`, labeled "not supported yet".
#[must_use]
pub fn not_supported_yet(message: impl Into<String>, span: Span) -> Diagnostic {
    Diagnostic::error(message)
        .with_code(NOT_SUPPORTED_YET)
        .with_primary_label_message(span, NOT_SUPPORTED_YET_LABEL)
}

#[cfg(test)]
mod tests {
    use backseat_base::{SourceMap, TextRange};
    use backseat_diagnostics::DiagnosticCode;

    use super::*;

    #[test]
    fn not_supported_yet_has_the_code_and_label_of_e0023() {
        let mut sources = SourceMap::new();
        let file = sources.add("unsupported.bs", "( 1 )").unwrap();
        let span = Span::new(file, TextRange::new(0.into(), 1.into()));
        let diagnostic = not_supported_yet("parenthesized expressions are not supported yet", span);
        assert_eq!(
            diagnostic.message(),
            "parenthesized expressions are not supported yet"
        );
        assert_eq!(diagnostic.code(), Some(&DiagnosticCode::new("E0023")));
        let label = diagnostic.primary_label().unwrap();
        assert_eq!(label.span(), span);
        assert_eq!(label.message(), Some("not supported yet"));
    }
}
