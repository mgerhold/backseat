//! The provisional built-in scope.
//!
//! **Bootstrap mechanism** (architecture document §13, decision
//! 0005-milestone-1-grammar §5): Milestone 1 has no `core` library and no
//! prelude, so the types `I32`, `Unit` (decision 0013-compile-time-blocks,
//! §4) and `TokenSequence` (decision 0016-token-sequences-and-inject, §2)
//! are provided by this scope, which contains exactly these three entries.
//! It is consulted only after the functions of the file, so a function named
//! `I32`, `Unit` or `TokenSequence` shadows the type. The scope is not a language
//! rule: it is replaced by the `core` library and the prelude (language
//! design record §19.1) when these exist, and nothing outside this module
//! may know which names it contains.

use crate::ty::Type;

/// Looks up `name` in the built-in scope and returns the type it names, or
/// `None` if the scope has no entry with that name.
pub(crate) fn lookup(name: &str) -> Option<Type> {
    match name {
        "I32" => Some(Type::I32),
        "Unit" => Some(Type::Unit),
        "TokenSequence" => Some(Type::TokenSequence),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_scope_contains_exactly_i32_unit_and_token_sequence() {
        assert_eq!(lookup("I32"), Some(Type::I32));
        assert_eq!(lookup("Unit"), Some(Type::Unit));
        assert_eq!(lookup("TokenSequence"), Some(Type::TokenSequence));
        assert_eq!(lookup("Tokens"), None);
        assert_eq!(lookup("tokenSequence"), None);
        assert_eq!(lookup("unit"), None);
        assert_eq!(lookup("()"), None);
        assert_eq!(lookup("i32"), None);
        assert_eq!(lookup("I64"), None);
        assert_eq!(lookup(""), None);
    }
}
