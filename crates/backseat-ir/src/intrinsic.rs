//! Compiler intrinsics: built-in operations that BIR calls with an
//! intrinsic terminator (decision 0015-capability-gate, §2; the arithmetic
//! intrinsics of decision 0033-core-library-and-prelude, §5).

use std::fmt;

use crate::ty::Type;

/// A compiler intrinsic: a built-in operation of the compiler (decision
/// 0015-capability-gate, §2, §5; decision 0033-core-library-and-prelude, §5).
///
/// An intrinsic is not a function: it has no [`FuncId`](crate::FuncId) and
/// is no value. BIR calls it with the terminator
/// [`TerminatorKind::Intrinsic`](crate::TerminatorKind::Intrinsic). The set of
/// intrinsics is fixed; each but [`Memoize`](Self::Memoize) and
/// [`OnClassComplete`](Self::OnClassComplete) has a fixed signature
/// ([`params`](Self::params), [`return_type`](Self::return_type)).
///
/// Whether an intrinsic is **compile-time-only** is a property of each
/// intrinsic ([`is_compile_time_only`](Self::is_compile_time_only); decision
/// 0033, §5, amending decision 0015, §5):
///
/// - The eight compile-time-only intrinsics, from [`ReadEnv`](Self::ReadEnv)
///   to [`OnClassComplete`](Self::OnClassComplete), are executed only by the
///   interpreter, which serves all but [`SameType`](Self::SameType) through
///   the host; native code generation lowers a function that calls one as a
///   trap, and semantic analysis reports a call of one reachable at runtime
///   (`E0048`, a compile-time-only operation reachable at runtime).
/// - The four arithmetic intrinsics, from [`AddI32`](Self::AddI32) to
///   [`NegI32`](Self::NegI32), are checked two's-complement `I32` operations
///   that both the interpreter (without the host) and native code implement.
///   An overflow is a program error at compile time and a trap at runtime
///   (decision 0033, §6). `core` declares them without `export`, so programs
///   cannot name them (decision 0033, §4).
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
    /// `add_i32(lhs: I32, rhs: I32) ~> I32`: `lhs + rhs`, checked: an
    /// overflow is a program error at compile time and a trap at runtime
    /// (decision 0033-core-library-and-prelude, §5, §6).
    AddI32,
    /// `sub_i32(lhs: I32, rhs: I32) ~> I32`: `lhs - rhs`, checked like
    /// [`AddI32`](Self::AddI32).
    SubI32,
    /// `mul_i32(lhs: I32, rhs: I32) ~> I32`: `lhs * rhs`, checked like
    /// [`AddI32`](Self::AddI32).
    MulI32,
    /// `neg_i32(operand: I32) ~> I32`: `-operand`, checked like
    /// [`AddI32`](Self::AddI32); it overflows only for `-2147483647 - 1`.
    NegI32,
}

impl Intrinsic {
    /// Every intrinsic, in declaration order.
    pub const ALL: [Self; 12] = [
        Self::ReadEnv,
        Self::Inject,
        Self::FieldCount,
        Self::FieldType,
        Self::FieldName,
        Self::SameType,
        Self::Memoize,
        Self::OnClassComplete,
        Self::AddI32,
        Self::SubI32,
        Self::MulI32,
        Self::NegI32,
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
            Self::AddI32 => "add_i32",
            Self::SubI32 => "sub_i32",
            Self::MulI32 => "mul_i32",
            Self::NegI32 => "neg_i32",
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
            Self::AddI32 | Self::SubI32 | Self::MulI32 => &[Type::I32, Type::I32],
            Self::NegI32 => &[Type::I32],
        }
    }

    /// The return type.
    #[must_use]
    pub const fn return_type(self) -> Type {
        match self {
            Self::ReadEnv
            | Self::FieldCount
            | Self::SameType
            | Self::AddI32
            | Self::SubI32
            | Self::MulI32
            | Self::NegI32 => Type::I32,
            Self::Inject | Self::OnClassComplete => Type::Unit,
            Self::FieldType | Self::Memoize => Type::Type,
            Self::FieldName => Type::TokenSequence,
        }
    }

    /// Whether the intrinsic is compile-time-only (decision
    /// 0033-core-library-and-prelude, §5): only the interpreter executes it,
    /// native code generation lowers a function that calls it as a trap, and
    /// a call of it reachable at runtime is `E0048` (a compile-time-only
    /// operation reachable at runtime). Every intrinsic is, except the four
    /// arithmetic ones, which native code implements.
    #[must_use]
    pub const fn is_compile_time_only(self) -> bool {
        match self {
            Self::ReadEnv
            | Self::Inject
            | Self::FieldCount
            | Self::FieldType
            | Self::FieldName
            | Self::SameType
            | Self::Memoize
            | Self::OnClassComplete => true,
            Self::AddI32 | Self::SubI32 | Self::MulI32 | Self::NegI32 => false,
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
    fn the_arithmetic_intrinsics_are_the_only_intrinsics_added_by_milestone_4() {
        // Decision 0031 §16 (C17): the eight intrinsics of Milestones 2 and 3, and the four
        // arithmetic intrinsics of decision 0033 §5; a new intrinsic must be documented in
        // development §6 and added here.
        let names: Vec<&str> = Intrinsic::ALL
            .iter()
            .map(|intrinsic| intrinsic.name())
            .collect();
        assert_eq!(
            names,
            [
                "read_env",
                "inject",
                "field_count",
                "FieldType",
                "field_name",
                "same_type",
                "Memoize",
                "on_class_complete",
                "add_i32",
                "sub_i32",
                "mul_i32",
                "neg_i32",
            ]
        );
    }

    #[test]
    fn the_arithmetic_intrinsics_have_the_signatures_of_decision_0033() {
        let binary = [
            (Intrinsic::AddI32, "add_i32"),
            (Intrinsic::SubI32, "sub_i32"),
            (Intrinsic::MulI32, "mul_i32"),
        ];
        for (intrinsic, name) in binary {
            assert_eq!(intrinsic.name(), name);
            assert_eq!(intrinsic.to_string(), name);
            assert_eq!(Intrinsic::from_name(name), Some(intrinsic));
            assert_eq!(intrinsic.params(), [Type::I32, Type::I32]);
            assert_eq!(intrinsic.return_type(), Type::I32);
        }
        assert_eq!(Intrinsic::NegI32.name(), "neg_i32");
        assert_eq!(Intrinsic::from_name("neg_i32"), Some(Intrinsic::NegI32));
        assert_eq!(Intrinsic::NegI32.params(), [Type::I32]);
        assert_eq!(Intrinsic::NegI32.return_type(), Type::I32);
        for name in ["add", "addI32", "add_I32", "AddI32", "div_i32", "neg"] {
            assert_eq!(Intrinsic::from_name(name), None, "{name}");
        }
    }

    #[test]
    fn only_the_arithmetic_intrinsics_are_not_compile_time_only() {
        let not_compile_time_only: Vec<Intrinsic> = Intrinsic::ALL
            .into_iter()
            .filter(|intrinsic| !intrinsic.is_compile_time_only())
            .collect();
        assert_eq!(
            not_compile_time_only,
            [
                Intrinsic::AddI32,
                Intrinsic::SubI32,
                Intrinsic::MulI32,
                Intrinsic::NegI32
            ]
        );
        for intrinsic in [
            Intrinsic::ReadEnv,
            Intrinsic::Inject,
            Intrinsic::FieldCount,
            Intrinsic::FieldType,
            Intrinsic::FieldName,
            Intrinsic::SameType,
            Intrinsic::Memoize,
            Intrinsic::OnClassComplete,
        ] {
            assert!(intrinsic.is_compile_time_only(), "{intrinsic}");
        }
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
