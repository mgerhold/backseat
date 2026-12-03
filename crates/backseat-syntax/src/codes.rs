//! The diagnostic codes of the lexical and syntax diagnostics, one per kind
//! of fix (development guide §6.1). The crate documentation lists the
//! messages under each code.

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

/// An operator that the operator environment does not contain.
pub(crate) const UNSUPPORTED_OPERATOR: &str = "E0024";

/// An expression whose syntax tree exceeds the depth limit.
pub(crate) const EXPRESSION_TOO_DEEP: &str = "E0025";

/// A `comptime` inside a compile-time context (decision 0009, §5).
pub(crate) const NESTED_COMPTIME: &str = "E0037";
