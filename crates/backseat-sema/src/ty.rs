//! The semantic representation of types.

/// A type, as semantic analysis sees it.
///
/// Types are derived semantic information: a type expression of the AST
/// such as `I32` is only a name, and [`Database::resolve_type`](crate::Database::resolve_type)
/// determines the type it denotes.
///
/// Milestone 1 has a single real type, [`Type::I32`]. Function types for
/// bare function names used as values are added by type checking (#73).
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub enum Type {
    /// The 32-bit signed integer type `I32`, provided by the provisional
    /// built-in scope (see the [crate documentation](crate#built-in-scope)).
    I32,
    /// The type of something whose type could not be determined because of
    /// an error that has already been reported, such as an unknown type name
    /// or an error node of the AST.
    ///
    /// Later checks treat the error type as compatible with every type and
    /// report nothing for it, so one error does not cause follow-up
    /// diagnostics.
    Error,
}

impl Type {
    /// Whether this is the [error type](Type::Error).
    #[must_use]
    pub const fn is_error(&self) -> bool {
        matches!(self, Self::Error)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_error_type_is_an_error() {
        assert!(Type::Error.is_error());
        assert!(!Type::I32.is_error());
    }
}
