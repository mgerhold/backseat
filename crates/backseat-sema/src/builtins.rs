//! The provisional built-in scope.
//!
//! **Bootstrap mechanism** (architecture document §13, decision
//! 0005-milestone-1-grammar §5): Milestone 1 has no `core` library and no
//! prelude, so the type `I32` is provided by this scope, which contains
//! exactly that one entry. It is consulted only after the functions of the
//! file, so a function named `I32` shadows it. The scope is not a language
//! rule: it is replaced by the `core` library and the prelude (language
//! design record §19.1) when these exist, and nothing outside this module
//! may know which names it contains.

use crate::ty::Type;

/// Looks up `name` in the built-in scope and returns the type it names, or
/// `None` if the scope has no entry with that name.
pub(crate) fn lookup(name: &str) -> Option<Type> {
    match name {
        "I32" => Some(Type::I32),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_scope_contains_exactly_i32() {
        assert_eq!(lookup("I32"), Some(Type::I32));
        assert_eq!(lookup("i32"), None);
        assert_eq!(lookup("I64"), None);
        assert_eq!(lookup(""), None);
    }
}
