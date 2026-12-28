//! Compiler intrinsics: built-in operations that BIR calls with an
//! intrinsic terminator (decision 0015-capability-gate, §2).

use std::fmt;

use crate::ty::Type;

/// A compiler intrinsic: a built-in, compile-time-only operation that the
/// host serves (decision 0015-capability-gate, §2, §5).
///
/// An intrinsic is not a function: it has no [`FuncId`](crate::FuncId) and
/// is no value. BIR calls it with the terminator
/// [`TerminatorKind::Intrinsic`](crate::TerminatorKind::Intrinsic), which the
/// interpreter executes by calling the host method of the intrinsic, and
/// which native code generation lowers as a trap. The set of intrinsics is
/// fixed; each but [`Memoize`](Self::Memoize) has a fixed signature
/// ([`params`](Self::params), [`return_type`](Self::return_type)).
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub enum Intrinsic {
    /// `read_env(name: TokenSequence) ~> I32`: the value of the environment
    /// variable named by the token sequence, if the execution policy grants
    /// reading it (decision 0015-capability-gate, §2; provisional).
    ReadEnv,
    /// `inject(tokens: TokenSequence) ~> Unit`: inserts the function
    /// declarations that the token sequence spells after the compile-time
    /// block whose run calls it (decision 0016-token-sequences-and-inject,
    /// §3). Only a compile-time block's run may call it.
    Inject,
    /// `field_count(type: Type) ~> I32`: the number of fields of the type
    /// introduced so far; a type that is not a class has none (decision
    /// 0021-reflection, §1).
    FieldCount,
    /// `FieldType(type: Type, index: I32) ~> Type`: the fixed type of the
    /// field at `index` of the type (decision 0021-reflection, §1).
    FieldType,
    /// `field_name(type: Type, index: I32) ~> TokenSequence`: a new token
    /// sequence holding the name of the field at `index` of the type
    /// (decision 0021-reflection, §1).
    FieldName,
    /// `same_type(first: Type, second: Type) ~> I32`: `1` if both are the
    /// same type, `0` otherwise (decision 0021-reflection, §1). The
    /// interpreter compares the handles itself; the host serves nothing.
    SameType,
    /// `Memoize`: in source code, `Memoize(F)` names the memoized factory of
    /// the function `F`, a constant of type
    /// [`Type::Memoized`] that needs no intrinsic
    /// call; in BIR, this intrinsic is a call of a memoized factory
    /// (decision 0022-factories-and-identity, §8). Its first argument is the
    /// factory, a [`Constant::Function`](crate::Constant::Function), and
    /// the others are the arguments of the call, each of the type of the
    /// factory's parameter (a `Type` or an `I32`); it returns the `Type`
    /// that the memo table records for these arguments, calling the
    /// factory on a miss. Its signature depends on the factory, so
    /// [`params`](Self::params) is empty.
    Memoize,
    /// `on_class_complete(handler)`: registers the function `handler` as a
    /// hook of the event "class complete" of its module (decision
    /// 0026-initialization-hooks-and-edit-ownership, §3). Its argument names
    /// a function, so [`params`](Self::params) is empty, as for
    /// [`Memoize`](Self::Memoize). The registrations of an initialization
    /// are checked statically and never lowered to BIR; a registration in a
    /// module-level compile-time block is a call of this intrinsic with one
    /// argument, the handler as a
    /// [`Constant::Function`](crate::Constant::Function) of any signature,
    /// which the host records in the block's transaction.
    OnClassComplete,
}

impl Intrinsic {
    /// Every intrinsic, in declaration order.
    pub const ALL: [Self; 8] = [
        Self::ReadEnv,
        Self::Inject,
        Self::FieldCount,
        Self::FieldType,
        Self::FieldName,
        Self::SameType,
        Self::Memoize,
        Self::OnClassComplete,
    ];

    /// The intrinsic whose [name](Self::name) is `name`, or `None` if no
    /// intrinsic has that name.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|intrinsic| intrinsic.name() == name)
    }

    /// The name of the intrinsic in source code and in the BIR dump, e.g.
    /// `read_env`.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::ReadEnv => "read_env",
            Self::Inject => "inject",
            Self::FieldCount => "field_count",
            Self::FieldType => "FieldType",
            Self::FieldName => "field_name",
            Self::SameType => "same_type",
            Self::Memoize => "Memoize",
            Self::OnClassComplete => "on_class_complete",
        }
    }

    /// The types of the parameters, in order; none for
    /// [`Memoize`](Self::Memoize), whose arguments depend on the memoized
    /// factory, and for [`OnClassComplete`](Self::OnClassComplete), whose
    /// argument names a function.
    #[must_use]
    pub const fn params(self) -> &'static [Type] {
        match self {
            Self::ReadEnv | Self::Inject => &[Type::TokenSequence],
            Self::FieldCount => &[Type::Type],
            Self::FieldType | Self::FieldName => &[Type::Type, Type::I32],
            Self::SameType => &[Type::Type, Type::Type],
            Self::Memoize | Self::OnClassComplete => &[],
        }
    }

    /// The return type.
    #[must_use]
    pub const fn return_type(self) -> Type {
        match self {
            Self::ReadEnv | Self::FieldCount | Self::SameType => Type::I32,
            Self::Inject | Self::OnClassComplete => Type::Unit,
            Self::FieldType | Self::Memoize => Type::Type,
            Self::FieldName => Type::TokenSequence,
        }
    }
}

/// Formats the intrinsic as its [name](Intrinsic::name), e.g. `read_env`.
impl fmt::Display for Intrinsic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn read_env_takes_a_token_sequence_and_returns_an_i32() {
        assert_eq!(Intrinsic::ReadEnv.name(), "read_env");
        assert_eq!(Intrinsic::ReadEnv.to_string(), "read_env");
        assert_eq!(Intrinsic::ReadEnv.params(), [Type::TokenSequence]);
        assert_eq!(Intrinsic::ReadEnv.return_type(), Type::I32);
    }

    #[test]
    fn inject_takes_a_token_sequence_and_returns_unit() {
        assert_eq!(Intrinsic::Inject.name(), "inject");
        assert_eq!(Intrinsic::Inject.to_string(), "inject");
        assert_eq!(Intrinsic::Inject.params(), [Type::TokenSequence]);
        assert_eq!(Intrinsic::Inject.return_type(), Type::Unit);
    }

    #[test]
    fn the_reflection_intrinsics_have_the_signatures_of_decision_0021() {
        assert_eq!(Intrinsic::FieldCount.name(), "field_count");
        assert_eq!(Intrinsic::FieldCount.params(), [Type::Type]);
        assert_eq!(Intrinsic::FieldCount.return_type(), Type::I32);
        assert_eq!(Intrinsic::FieldType.name(), "FieldType");
        assert_eq!(Intrinsic::FieldType.params(), [Type::Type, Type::I32]);
        assert_eq!(Intrinsic::FieldType.return_type(), Type::Type);
        assert_eq!(Intrinsic::FieldName.name(), "field_name");
        assert_eq!(Intrinsic::FieldName.params(), [Type::Type, Type::I32]);
        assert_eq!(Intrinsic::FieldName.return_type(), Type::TokenSequence);
        assert_eq!(Intrinsic::SameType.name(), "same_type");
        assert_eq!(Intrinsic::SameType.params(), [Type::Type, Type::Type]);
        assert_eq!(Intrinsic::SameType.return_type(), Type::I32);
        assert_eq!(Intrinsic::from_name("field_type"), None);
    }

    #[test]
    fn the_memo_intrinsic_returns_a_type_and_has_no_fixed_parameters() {
        assert_eq!(Intrinsic::Memoize.name(), "Memoize");
        assert_eq!(Intrinsic::Memoize.params(), []);
        assert_eq!(Intrinsic::Memoize.return_type(), Type::Type);
        assert_eq!(Intrinsic::from_name("memoize"), None);
    }

    #[test]
    fn the_hook_intrinsic_returns_unit_and_has_no_fixed_parameters() {
        assert_eq!(Intrinsic::OnClassComplete.name(), "on_class_complete");
        assert_eq!(Intrinsic::OnClassComplete.params(), []);
        assert_eq!(Intrinsic::OnClassComplete.return_type(), Type::Unit);
        assert_eq!(Intrinsic::from_name("onClassComplete"), None);
    }

    #[test]
    fn intrinsics_are_found_by_their_exact_name() {
        for intrinsic in Intrinsic::ALL {
            assert_eq!(Intrinsic::from_name(intrinsic.name()), Some(intrinsic));
        }
        assert_eq!(Intrinsic::from_name("read_env"), Some(Intrinsic::ReadEnv));
        assert_eq!(Intrinsic::from_name("inject"), Some(Intrinsic::Inject));
        assert_eq!(Intrinsic::from_name("readEnv"), None);
        assert_eq!(Intrinsic::from_name("Inject"), None);
        assert_eq!(Intrinsic::from_name(""), None);
    }
}
