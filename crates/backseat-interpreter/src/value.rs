//! Values of the interpreter and their conversion from and to BIR constants.

use backseat_ir::{Constant, FuncId, TokenSequenceHandle, Type, TypeHandle};

/// A value held by a local of a frame or returned by an evaluation.
///
/// Values are self-contained: they never refer to host memory (decision
/// 0010 §2). A compile-time-only value that the host owns, a token
/// sequence or a type, is a handle that refers to it by ID (decision 0016
/// §2, decision 0020 §6). The
/// conversion from and to [`Constant`] is total in both directions.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Value {
    /// The value of an `I32` constant or place.
    I32(i32),
    /// The unit value, the value of the constant [`Constant::Unit`] of type
    /// [`Type::Unit`].
    Unit,
    /// A token sequence that the host owns, the value of the constant
    /// [`Constant::TokenSequence`] of type [`Type::TokenSequence`]. The
    /// interpreter copies the handle like any other value and never looks
    /// into it.
    TokenSequence(TokenSequenceHandle),
    /// A type that the host owns, the value of the constant
    /// [`Constant::Type`] of type [`Type::Type`] (decision 0020 §6). The
    /// interpreter copies the handle like any other value and never looks
    /// into it; two handles denote the same type exactly when they are
    /// equal.
    Type(TypeHandle),
    /// A reference to a function of the program, the value of the constant
    /// [`Constant::Function`] of type [`Type::Function`]. It carries no
    /// data beyond the ID.
    Function(FuncId),
    /// The memoized factory of a function, the value of the constant
    /// [`Constant::Memoized`] of type [`Type::Memoized`] (decision 0022 §8).
    /// It carries no data beyond the ID.
    Memoized(FuncId),
}

impl Value {
    /// Type of the value: the type of the corresponding [`Constant`].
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

impl From<Constant> for Value {
    fn from(constant: Constant) -> Self {
        match constant {
            Constant::I32(value) => Self::I32(value),
            Constant::Unit => Self::Unit,
            Constant::TokenSequence(handle) => Self::TokenSequence(handle),
            Constant::Type(handle) => Self::Type(handle),
            Constant::Function(function) => Self::Function(function),
            Constant::Memoized(function) => Self::Memoized(function),
        }
    }
}

impl From<Value> for Constant {
    fn from(value: Value) -> Self {
        match value {
            Value::I32(value) => Self::I32(value),
            Value::Unit => Self::Unit,
            Value::TokenSequence(handle) => Self::TokenSequence(handle),
            Value::Type(handle) => Self::Type(handle),
            Value::Function(function) => Self::Function(function),
            Value::Memoized(function) => Self::Memoized(function),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn constants_and_values_convert_in_both_directions() {
        for constant in [
            Constant::I32(42),
            Constant::I32(i32::MIN),
            Constant::Unit,
            Constant::TokenSequence(TokenSequenceHandle::new(5)),
            Constant::Type(TypeHandle::new(2)),
            Constant::Function(FuncId::new(3)),
            Constant::Memoized(FuncId::new(3)),
        ] {
            let value = Value::from(constant);
            assert_eq!(Constant::from(value), constant);
            assert_eq!(value.ty(), constant.ty());
        }
        assert_eq!(Value::from(Constant::I32(-1)), Value::I32(-1));
        assert_eq!(
            Value::from(Constant::Function(FuncId::new(0))),
            Value::Function(FuncId::new(0))
        );
        assert_eq!(
            Value::from(Constant::Type(TypeHandle::new(7))),
            Value::Type(TypeHandle::new(7))
        );
        assert_eq!(
            Constant::from(Value::Type(TypeHandle::new(7))),
            Constant::Type(TypeHandle::new(7))
        );
        assert_eq!(Value::Type(TypeHandle::new(7)).ty(), Type::Type);
    }
}
