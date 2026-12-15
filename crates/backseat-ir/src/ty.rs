//! BIR types and constants.

use std::fmt;

use crate::id::FuncId;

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
    /// The type of a reference to one specific function, the value of a
    /// [`Constant::Function`]. Each function has its own type, so the callee
    /// of a call with an operand of this type is known statically. Values of
    /// this type carry no data; it is not a function pointer type.
    Function(FuncId),
}

/// Formats the type, e.g. `I32` or `function fn0`.
impl fmt::Display for Type {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::I32 => f.write_str("I32"),
            Self::Unit => f.write_str("Unit"),
            Self::Function(function) => write!(f, "function {function}"),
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
    /// A reference to a function of the program, e.g. the callee of a call.
    Function(FuncId),
}

impl Constant {
    /// Type of the constant.
    #[must_use]
    pub const fn ty(self) -> Type {
        match self {
            Self::I32(_) => Type::I32,
            Self::Unit => Type::Unit,
            Self::Function(function) => Type::Function(function),
        }
    }
}

/// Formats the constant as `const <value>: I32` for integers, e.g.
/// `const 42: I32`, as `const unit` for the unit value, and as
/// `const <function>` for function references, e.g. `const fn0`.
impl fmt::Display for Constant {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::I32(value) => write!(f, "const {value}: {}", Type::I32),
            Self::Unit => f.write_str("const unit"),
            Self::Function(function) => write!(f, "const {function}"),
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
        assert_eq!(Type::Function(FuncId::new(2)).to_string(), "function fn2");
    }
}
