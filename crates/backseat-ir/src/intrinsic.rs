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
/// fixed; each has a fixed signature ([`params`](Self::params),
/// [`return_type`](Self::return_type)).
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
}

impl Intrinsic {
    /// Every intrinsic, in declaration order.
    pub const ALL: [Self; 6] = [
        Self::ReadEnv,
        Self::Inject,
        Self::FieldCount,
        Self::FieldType,
        Self::FieldName,
        Self::SameType,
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
        }
    }

    /// The types of the parameters, in order.
    #[must_use]
    pub const fn params(self) -> &'static [Type] {
        match self {
            Self::ReadEnv | Self::Inject => &[Type::TokenSequence],
            Self::FieldCount => &[Type::Type],
            Self::FieldType | Self::FieldName => &[Type::Type, Type::I32],
            Self::SameType => &[Type::Type, Type::Type],
        }
    }

    /// The return type.
    #[must_use]
    pub const fn return_type(self) -> Type {
        match self {
            Self::ReadEnv | Self::FieldCount | Self::SameType => Type::I32,
            Self::Inject => Type::Unit,
            Self::FieldType => Type::Type,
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
