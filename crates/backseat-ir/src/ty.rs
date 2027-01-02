//! BIR types and constants.

use std::fmt;

use crate::id::FuncId;

/// An opaque reference to a token sequence that the host owns (decision
/// 0016-token-sequences-and-inject, §2; decision
/// 0014-transactions-and-compile-time-blocks, §8).
///
/// A token sequence exists only during compile-time execution. BIR and the
/// interpreter see it only through this handle: they copy it, never look
/// into it, and pass it back to the host, which resolves it. Semantic
/// analysis assigns one handle per token-sequence literal without splices,
/// and the host creates a new sequence, with a handle of its own, each time
/// a literal with splices is evaluated (decision 0021-reflection, §7).
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub struct TokenSequenceHandle(u32);

impl TokenSequenceHandle {
    /// Creates the handle with the number `index`, chosen by the host.
    #[must_use]
    pub const fn new(index: u32) -> Self {
        Self(index)
    }

    /// The number of the handle, as chosen by the host.
    #[must_use]
    pub const fn index(self) -> u32 {
        self.0
    }
}

/// Formats the handle as `tokens<n>`, e.g. `tokens0`.
impl fmt::Display for TokenSequenceHandle {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "tokens{}", self.0)
    }
}

/// An opaque reference to a token-sequence literal with splices (decision
/// 0021-reflection, §5), named by the terminator
/// [`TerminatorKind::Splice`](crate::TerminatorKind::Splice) that evaluates
/// it.
///
/// Like a [`TokenSequenceHandle`], BIR and the interpreter never look into
/// it: the interpreter passes it to the host with the values of the
/// literal's splices, and the host maps it to the literal. It is not a
/// value: no constant, local or operand has it, so source code cannot name
/// it. Semantic analysis keeps the table and chooses the numbers.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub struct SpliceLiteral(u32);

impl SpliceLiteral {
    /// Creates the reference with the number `index`, chosen by the host.
    #[must_use]
    pub const fn new(index: u32) -> Self {
        Self(index)
    }

    /// The number of the reference, as chosen by the host.
    #[must_use]
    pub const fn index(self) -> u32 {
        self.0
    }
}

/// Formats the reference as `literal<n>`, e.g. `literal0`.
impl fmt::Display for SpliceLiteral {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "literal{}", self.0)
    }
}

/// An opaque reference to an anonymous class expression (decision
/// 0022-factories-and-identity, §2, §3), named by the terminator
/// [`TerminatorKind::Class`](crate::TerminatorKind::Class) that creates a
/// type from it.
///
/// Like a [`SpliceLiteral`], BIR and the interpreter never look into it:
/// the interpreter passes it to the host, which maps it to the class
/// expression. It is not a value: no constant, local or operand has it.
/// Semantic analysis chooses the numbers.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub struct ClassLiteral(u32);

impl ClassLiteral {
    /// Creates the reference with the number `index`, chosen by the host.
    #[must_use]
    pub const fn new(index: u32) -> Self {
        Self(index)
    }

    /// The number of the reference, as chosen by the host.
    #[must_use]
    pub const fn index(self) -> u32 {
        self.0
    }
}

/// Formats the reference as `class<n>`, e.g. `class0`.
impl fmt::Display for ClassLiteral {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "class{}", self.0)
    }
}

/// A step of the creation of a type by an anonymous class expression
/// (decision 0022-factories-and-identity, §3), the operation of a
/// [`TerminatorKind::Class`](crate::TerminatorKind::Class).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum ClassStep {
    /// Step 1: the host allocates the type, in the state *being created*,
    /// and returns its handle, which `Self` denotes from now on. It takes
    /// no values.
    Begin,
    /// Step 2, once per member in member order: the host appends the member
    /// with the given index to the type being created. The values are the
    /// type being created, then the member's types: a field's type, or a
    /// static function's parameter types and return type. It returns the
    /// type being created.
    Member(u32),
    /// Step 3: the host checks the type and completes it. The value is the
    /// type being created; the result is the complete type, which may be a
    /// type that an earlier analysis created from the same inputs (decision
    /// 0022-factories-and-identity, §7).
    End,
}

/// Formats the step as `begin`, `member <n>` or `end`.
impl fmt::Display for ClassStep {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Begin => f.write_str("begin"),
            Self::Member(index) => write!(f, "member {index}"),
            Self::End => f.write_str("end"),
        }
    }
}

/// An opaque reference to a check point (decision
/// 0029-parameter-dependent-paths, §1, §8), named by the statement
/// [`StatementKind::Check`](crate::StatementKind::Check) that compares a
/// value known per call with the type expected there.
///
/// Like a [`SpliceLiteral`], BIR and the interpreter never look into it: the
/// interpreter reports it with a failed check, and the producer of the BIR
/// (semantic analysis), which chooses the numbers, maps it to the expected
/// type or form and the use site that the static check would label. It is
/// not a value: no constant, local or operand has it.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub struct CheckPoint(u32);

impl CheckPoint {
    /// Creates the reference with the number `index`, chosen by the
    /// producer of the BIR.
    #[must_use]
    pub const fn new(index: u32) -> Self {
        Self(index)
    }

    /// The number of the reference, as chosen by the producer of the BIR.
    #[must_use]
    pub const fn index(self) -> u32 {
        self.0
    }
}

/// Formats the reference as `point<n>`, e.g. `point0`.
impl fmt::Display for CheckPoint {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "point{}", self.0)
    }
}

/// An opaque reference to a type that the host owns (decision
/// 0020-classes-and-type-values, §6).
///
/// A type value exists only during compile-time execution. BIR and the
/// interpreter see it only through this handle: they copy it, never look
/// into it, and pass it back to the host. Two handles denote the same type
/// exactly when they are equal. Semantic analysis keeps the table from
/// handles to types and chooses the numbers.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub struct TypeHandle(u32);

impl TypeHandle {
    /// Creates the handle with the number `index`, chosen by the host.
    #[must_use]
    pub const fn new(index: u32) -> Self {
        Self(index)
    }

    /// The number of the handle, as chosen by the host.
    #[must_use]
    pub const fn index(self) -> u32 {
        self.0
    }
}

/// Formats the handle as `type<n>`, e.g. `type0`; a dump with type names
/// shows the name of the type instead.
impl fmt::Display for TypeHandle {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "type{}", self.0)
    }
}

/// Type of a local, an operand or a function's parameter or return value.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Type {
    /// Signed 32-bit integer.
    I32,
    /// The unit type, whose only value is [`Constant::Unit`]. It is an
    /// ordinary type in BIR: a function without a useful result returns it,
    /// and locals, parameters and operands may have it. Native code
    /// generation erases it (it carries no data).
    Unit,
    /// The compile-time-only type of token sequences (decision
    /// 0016-token-sequences-and-inject, §2), whose values are
    /// [`Constant::TokenSequence`] handles. It has no runtime
    /// representation: native code generation lowers every function that
    /// involves it with a body that traps.
    TokenSequence,
    /// The compile-time-only type of types (decision
    /// 0020-classes-and-type-values, §6), whose values are
    /// [`Constant::Type`] handles. Like [`Type::TokenSequence`], it has no
    /// runtime representation: native code generation lowers every
    /// function that involves it with a body that traps.
    Type,
    /// The type of a reference to one specific function, the value of a
    /// [`Constant::Function`]. Each function has its own type, so the callee
    /// of a call with an operand of this type is known statically. Values of
    /// this type carry no data; it is not a function pointer type.
    Function(FuncId),
    /// The compile-time-only type `Memoize(F)` of a memoized factory
    /// (decision 0022-factories-and-identity, §8), the value of a
    /// [`Constant::Memoized`]: the factory `F` with its memo table. The type
    /// names the factory, so a call of a value of this type is known
    /// statically: it is the memo intrinsic
    /// [`Intrinsic::Memoize`](crate::Intrinsic::Memoize) with the factory as
    /// its first operand. Values of this type carry no data. Like
    /// [`Type::Type`], it has no runtime representation.
    Memoized(FuncId),
    /// The compile-time-only type of a value that is known per call
    /// (decision 0029-parameter-dependent-paths, §8): the result of a
    /// [`TerminatorKind::PathCall`](crate::TerminatorKind::PathCall), whose
    /// callee is looked up when the function runs. It has no values of its
    /// own: a value stored in a local of this type keeps its own type, and
    /// a [`StatementKind::Check`](crate::StatementKind::Check) compares that
    /// type with the expected one. The validator allows an operand of this
    /// type only as the operand of a check, as an argument of a path call,
    /// and in assignments between locals of this type; it is not allowed in
    /// signatures. Like [`Type::Type`], it has no runtime representation.
    PerCall,
    /// The compile-time-only type of a value known per call that a
    /// [`StatementKind::Check`](crate::StatementKind::Check) found to be
    /// spliceable (decision 0029-parameter-dependent-paths, §5; decision
    /// 0021-reflection, §6): its value is an `I32`, a `TokenSequence` or a
    /// `Type` and keeps that type. The validator allows it only as the
    /// destination of such a check, as a value of a
    /// [`TerminatorKind::Splice`](crate::TerminatorKind::Splice) and in
    /// assignments between locals of this type; it is not allowed in
    /// signatures. Like [`Type::Type`], it has no runtime representation.
    Spliceable,
}

impl Type {
    /// Whether values of this type exist only during compile-time
    /// execution: `TokenSequence`, `Type`, memoized factories, and the
    /// types `PerCall` and `Spliceable` of values known per call. Native
    /// code generation lowers every function that involves such a type with
    /// a body that traps.
    #[must_use]
    pub const fn is_compile_time_only(self) -> bool {
        matches!(
            self,
            Self::TokenSequence | Self::Type | Self::Memoized(_) | Self::PerCall | Self::Spliceable
        )
    }

    /// Whether the type is one of the types of values known per call,
    /// `PerCall` or `Spliceable` (decision 0029-parameter-dependent-paths,
    /// §8), whose operands the validator allows only in a few places and
    /// which no signature may contain.
    #[must_use]
    pub const fn is_per_call(self) -> bool {
        matches!(self, Self::PerCall | Self::Spliceable)
    }

    /// Whether a value whose own type is `found` may be stored in a local of
    /// this type: a local of type `PerCall` takes a value of every type, a
    /// local of type `Spliceable` a value of type `I32`, `TokenSequence` or
    /// `Type`, and every other local a value of its own type. The value
    /// keeps its type.
    #[must_use]
    pub fn holds(self, found: Self) -> bool {
        match self {
            Self::PerCall => true,
            Self::Spliceable => matches!(found, Self::I32 | Self::TokenSequence | Self::Type),
            Self::I32
            | Self::Unit
            | Self::TokenSequence
            | Self::Type
            | Self::Function(_)
            | Self::Memoized(_) => self == found,
        }
    }
}

/// Formats the type, e.g. `I32`, `TokenSequence`, `Type`, `function fn0`,
/// `Memoize(fn0)`, `PerCall` or `Spliceable`.
impl Type {
    /// The type with its function ID, if it has one, replaced by `map` of
    /// it (see [`Function::map_func_ids`](crate::Function::map_func_ids)).
    pub(crate) fn map_func_id(self, map: impl Fn(FuncId) -> FuncId) -> Self {
        match self {
            Self::Function(function) => Self::Function(map(function)),
            Self::Memoized(function) => Self::Memoized(map(function)),
            Self::I32
            | Self::Unit
            | Self::TokenSequence
            | Self::Type
            | Self::PerCall
            | Self::Spliceable => self,
        }
    }
}

impl Constant {
    /// The constant with its function ID, if it has one, replaced by `map`
    /// of it (see [`Function::map_func_ids`](crate::Function::map_func_ids)).
    pub(crate) fn map_func_id(self, map: impl Fn(FuncId) -> FuncId) -> Self {
        match self {
            Self::Function(function) => Self::Function(map(function)),
            Self::Memoized(function) => Self::Memoized(map(function)),
            Self::I32(_) | Self::Unit | Self::TokenSequence(_) | Self::Type(_) => self,
        }
    }
}

impl fmt::Display for Type {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::I32 => f.write_str("I32"),
            Self::Unit => f.write_str("Unit"),
            Self::TokenSequence => f.write_str("TokenSequence"),
            Self::Type => f.write_str("Type"),
            Self::Function(function) => write!(f, "function {function}"),
            Self::Memoized(function) => write!(f, "Memoize({function})"),
            Self::PerCall => f.write_str("PerCall"),
            Self::Spliceable => f.write_str("Spliceable"),
        }
    }
}

/// A constant value.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Constant {
    /// An `I32` value.
    I32(i32),
    /// The unit value, the only value of [`Type::Unit`].
    Unit,
    /// A token sequence owned by the host, the value of a token-sequence
    /// literal without splices, of type [`Type::TokenSequence`].
    TokenSequence(TokenSequenceHandle),
    /// A type owned by the host, the value of a name that denotes a type,
    /// of type [`Type::Type`].
    Type(TypeHandle),
    /// A reference to a function of the program, e.g. the callee of a call.
    Function(FuncId),
    /// The memoized factory `Memoize(F)` of the function `F` (decision
    /// 0022-factories-and-identity, §8), of type [`Type::Memoized`].
    Memoized(FuncId),
}

impl Constant {
    /// Type of the constant.
    #[must_use]
    pub const fn ty(self) -> Type {
        match self {
            Self::I32(_) => Type::I32,
            Self::Unit => Type::Unit,
            Self::TokenSequence(_) => Type::TokenSequence,
            Self::Type(_) => Type::Type,
            Self::Function(function) => Type::Function(function),
            Self::Memoized(function) => Type::Memoized(function),
        }
    }
}

/// Formats the constant as `const <value>: I32` for integers, e.g.
/// `const 42: I32`, as `const unit` for the unit value, as
/// `const <handle>` for token sequences, e.g. `const tokens0`, as
/// `const <handle>: Type` for types, e.g. `const type0: Type` (a dump with
/// type names shows `const I32: Type`), as `const <function>` for
/// function references, e.g. `const fn0`, and as `const Memoize(<function>)`
/// for memoized factories, e.g. `const Memoize(fn0)` (a dump with function
/// names shows `const Memoize(Box)`).
impl fmt::Display for Constant {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::I32(value) => write!(f, "const {value}: {}", Type::I32),
            Self::Unit => f.write_str("const unit"),
            Self::TokenSequence(handle) => write!(f, "const {handle}"),
            Self::Type(handle) => write!(f, "const {handle}: {}", Type::Type),
            Self::Function(function) => write!(f, "const {function}"),
            Self::Memoized(function) => write!(f, "const Memoize({function})"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn constants_have_their_type() {
        assert_eq!(Constant::I32(-7).ty(), Type::I32);
        assert_eq!(Constant::Unit.ty(), Type::Unit);
        assert_eq!(
            Constant::TokenSequence(TokenSequenceHandle::new(1)).ty(),
            Type::TokenSequence
        );
        assert_eq!(Constant::Type(TypeHandle::new(4)).ty(), Type::Type);
        assert_eq!(
            Constant::Function(FuncId::new(2)).ty(),
            Type::Function(FuncId::new(2))
        );
    }

    #[test]
    fn constants_and_types_display() {
        assert_eq!(Constant::I32(-7).to_string(), "const -7: I32");
        assert_eq!(Constant::Function(FuncId::new(2)).to_string(), "const fn2");
        assert_eq!(Constant::Unit.to_string(), "const unit");
        assert_eq!(Type::Unit.to_string(), "Unit");
        assert_eq!(
            Constant::TokenSequence(TokenSequenceHandle::new(3)).to_string(),
            "const tokens3"
        );
        assert_eq!(Type::TokenSequence.to_string(), "TokenSequence");
        assert_eq!(Type::Function(FuncId::new(2)).to_string(), "function fn2");
        assert_eq!(
            Constant::Type(TypeHandle::new(4)).to_string(),
            "const type4: Type"
        );
        assert_eq!(Type::Type.to_string(), "Type");
        assert_eq!(
            Constant::Memoized(FuncId::new(1)).to_string(),
            "const Memoize(fn1)"
        );
        assert_eq!(Type::Memoized(FuncId::new(1)).to_string(), "Memoize(fn1)");
        assert_eq!(
            Constant::Memoized(FuncId::new(1)).ty(),
            Type::Memoized(FuncId::new(1))
        );
    }

    #[test]
    fn token_sequences_types_and_memoized_factories_are_compile_time_only() {
        assert!(Type::TokenSequence.is_compile_time_only());
        assert!(Type::Type.is_compile_time_only());
        assert!(Type::Memoized(FuncId::new(0)).is_compile_time_only());
        assert!(!Type::I32.is_compile_time_only());
        assert!(!Type::Unit.is_compile_time_only());
        assert!(!Type::Function(FuncId::new(0)).is_compile_time_only());
        assert!(Type::PerCall.is_compile_time_only());
        assert!(Type::Spliceable.is_compile_time_only());
    }

    #[test]
    fn per_call_types_display_and_hold_values_of_other_types() {
        assert_eq!(Type::PerCall.to_string(), "PerCall");
        assert_eq!(Type::Spliceable.to_string(), "Spliceable");
        assert!(Type::PerCall.is_per_call());
        assert!(Type::Spliceable.is_per_call());
        assert!(!Type::Type.is_per_call());
        let all = [
            Type::I32,
            Type::Unit,
            Type::TokenSequence,
            Type::Type,
            Type::Function(FuncId::new(0)),
            Type::Memoized(FuncId::new(0)),
        ];
        for found in all {
            assert!(Type::PerCall.holds(found));
            assert_eq!(
                Type::Spliceable.holds(found),
                matches!(found, Type::I32 | Type::TokenSequence | Type::Type),
                "{found}"
            );
            assert!(found.holds(found));
            assert!(!found.holds(Type::PerCall));
        }
        assert!(!Type::I32.holds(Type::Unit));
    }

    #[test]
    fn check_points_round_trip_their_index() {
        assert_eq!(CheckPoint::new(3).index(), 3);
        assert_eq!(CheckPoint::new(3).to_string(), "point3");
        assert!(CheckPoint::new(1) < CheckPoint::new(2));
    }

    #[test]
    fn type_handles_round_trip_their_index() {
        let handle = TypeHandle::new(3);
        assert_eq!(handle.index(), 3);
        assert_eq!(handle.to_string(), "type3");
        assert!(TypeHandle::new(1) < TypeHandle::new(2));
        assert_eq!(TypeHandle::new(5), TypeHandle::new(5));
    }

    #[test]
    fn token_sequence_handles_round_trip_their_index() {
        let handle = TokenSequenceHandle::new(7);
        assert_eq!(handle.index(), 7);
        assert_eq!(handle.to_string(), "tokens7");
        assert!(TokenSequenceHandle::new(1) < TokenSequenceHandle::new(2));
    }
}
