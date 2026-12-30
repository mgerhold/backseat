//! The provisional built-in scope.
//!
//! **Bootstrap mechanism** (architecture document §13, decision
//! 0005-milestone-1-grammar §5): Milestone 1 has no `core` library and no
//! prelude, so the types `I32`, `Unit` (decision 0013-compile-time-blocks,
//! §4), `TokenSequence` (decision 0016-token-sequences-and-inject, §2) and
//! `Type` (decision 0020-classes-and-type-values, §6) and the compiler
//! intrinsics (every [`Intrinsic`] by its name: `read_env`, decision
//! 0015-capability-gate, §5; `inject`, decision
//! 0016-token-sequences-and-inject, §3; the reflection intrinsics of
//! decision 0021-reflection; `Memoize`, decision
//! 0022-factories-and-identity, §8; and `on_class_complete`, decision
//! 0026-initialization-hooks-and-edit-ownership, §3) are provided by this scope, which
//! contains exactly these entries. The arithmetic intrinsics (`add_i32`,
//! `sub_i32`, `mul_i32` and `neg_i32`) are not: `core` declares them without
//! `export`, so programs cannot name them (decision
//! 0033-core-library-and-prelude, §4). It is consulted only after the functions
//! of the file, so a function with the name of a built-in type or
//! intrinsic shadows the built-in entry. The scope is not a language rule: it is replaced by the
//! `core` library and the prelude (language design record §19.1) when these
//! exist, and nothing outside this module may know which names it contains.

use backseat_ir::Intrinsic;

use crate::ty::Type;

/// An entry of the built-in scope.
#[derive(Clone, PartialEq, Eq, Debug)]
pub(crate) enum Builtin {
    /// A built-in type.
    Type(Type),
    /// A compiler intrinsic, which can only be called.
    Intrinsic(Intrinsic),
}

/// Looks up `name` in the built-in scope and returns its entry, or `None`
/// if the scope has no entry with that name. The intrinsics are found by
/// their [`Intrinsic::name`], except the arithmetic ones, which are not
/// visible (see [`is_visible`]).
pub(crate) fn lookup(name: &str) -> Option<Builtin> {
    match name {
        "I32" => Some(Builtin::Type(Type::I32)),
        "Unit" => Some(Builtin::Type(Type::Unit)),
        "TokenSequence" => Some(Builtin::Type(Type::TokenSequence)),
        "Type" => Some(Builtin::Type(Type::Type)),
        _ => Intrinsic::from_name(name)
            .filter(|&intrinsic| is_visible(intrinsic))
            .map(Builtin::Intrinsic),
    }
}

/// Whether programs can name `intrinsic`: every intrinsic but the four
/// arithmetic ones, which `core` declares without `export` (decision
/// 0033-core-library-and-prelude, §4).
const fn is_visible(intrinsic: Intrinsic) -> bool {
    match intrinsic {
        Intrinsic::ReadEnv
        | Intrinsic::Inject
        | Intrinsic::FieldCount
        | Intrinsic::FieldType
        | Intrinsic::FieldName
        | Intrinsic::SameType
        | Intrinsic::Memoize
        | Intrinsic::OnClassComplete => true,
        Intrinsic::AddI32 | Intrinsic::SubI32 | Intrinsic::MulI32 | Intrinsic::NegI32 => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_scope_contains_the_four_types_and_the_intrinsics() {
        assert_eq!(lookup("I32"), Some(Builtin::Type(Type::I32)));
        assert_eq!(lookup("Unit"), Some(Builtin::Type(Type::Unit)));
        assert_eq!(
            lookup("TokenSequence"),
            Some(Builtin::Type(Type::TokenSequence))
        );
        assert_eq!(lookup("Type"), Some(Builtin::Type(Type::Type)));
        assert_eq!(lookup("type"), None);
        assert_eq!(
            lookup("read_env"),
            Some(Builtin::Intrinsic(Intrinsic::ReadEnv))
        );
        assert_eq!(lookup("Tokens"), None);
        assert_eq!(lookup("tokenSequence"), None);
        assert_eq!(lookup("unit"), None);
        assert_eq!(lookup("()"), None);
        assert_eq!(lookup("i32"), None);
        assert_eq!(lookup("I64"), None);
        assert_eq!(lookup("read_environment"), None);
        assert_eq!(lookup("readEnv"), None);
        assert_eq!(
            lookup("inject"),
            Some(Builtin::Intrinsic(Intrinsic::Inject))
        );
        assert_eq!(lookup("injekt"), None);
        assert_eq!(
            lookup("Memoize"),
            Some(Builtin::Intrinsic(Intrinsic::Memoize))
        );
        assert_eq!(lookup("memoize"), None);
        assert_eq!(
            lookup("on_class_complete"),
            Some(Builtin::Intrinsic(Intrinsic::OnClassComplete))
        );
        assert_eq!(lookup(""), None);
    }

    #[test]
    fn the_arithmetic_intrinsics_are_not_in_the_scope() {
        for name in ["add_i32", "sub_i32", "mul_i32", "neg_i32"] {
            assert!(Intrinsic::from_name(name).is_some(), "{name}");
            assert_eq!(lookup(name), None, "{name}");
        }
        for intrinsic in Intrinsic::ALL {
            let visible = lookup(intrinsic.name()) == Some(Builtin::Intrinsic(intrinsic));
            assert_eq!(visible, intrinsic.is_compile_time_only(), "{intrinsic}");
        }
    }
}
