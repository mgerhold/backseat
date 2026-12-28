//! The semantic representation of types.

use backseat_ast::{ClassId, DeclId, ExternFunctionId, FunctionId};
use backseat_interpreter::TypeHandle;

/// A type, as semantic analysis sees it.
///
/// Types are derived semantic information: a type expression of the AST
/// such as `I32` is only a name, and [`Database::resolve_type`](crate::Database::resolve_type)
/// determines the type it denotes.
///
/// A type expression can denote [`Type::I32`], [`Type::Unit`],
/// [`Type::TokenSequence`], [`Type::Type`] or a [declared class](Type::Class).
/// Bare
/// function names used as values have a [function type](Type::Function)
/// (decision 0005-milestone-1-grammar, §8).
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub enum Type {
    /// The 32-bit signed integer type `I32`, provided by the provisional
    /// built-in scope (see the [crate documentation](crate#built-in-scope)).
    I32,
    /// The unit type `Unit` (decision 0013-compile-time-blocks, §4),
    /// provided by the provisional built-in scope. Its only value is the
    /// literal `unit`; it is the type of a body without a tail expression.
    Unit,
    /// The compile-time-only type `TokenSequence` of token-sequence literals
    /// (decision 0016-token-sequences-and-inject, §2), provided by the
    /// provisional built-in scope. Its values exist only during
    /// compile-time execution: they can be returned and bound with
    /// `comptime let`, but not transferred to runtime, and a function whose
    /// signature involves the type is compile-time-only.
    TokenSequence,
    /// The compile-time-only type `Type` of type values (decision
    /// 0020-classes-and-type-values, §6), provided by the provisional
    /// built-in scope. A type name used as an expression, such as `I32`, is
    /// a value of this type. Like token sequences, its values exist only
    /// during compile-time execution, and a function whose signature
    /// involves the type is compile-time-only.
    Type,
    /// A class declared in the file (decision 0020-classes-and-type-values,
    /// §1, §6), identified by its declaration: two classes are the same type
    /// exactly when they are the same declaration. It is printed by its
    /// name.
    ///
    /// Classes have no values yet (decision 0020-classes-and-type-values,
    /// §9): a class type as a parameter type or return type is `E0058`, and
    /// the signature has the error type there. It may be the type of a
    /// field, and its name used as an expression is a type value.
    Class(ClassId),
    /// A type created by an evaluation of an anonymous class expression
    /// (decision 0022-factories-and-identity, §2, §3), identified by its
    /// handle: every evaluation creates a new type, unless the creation log
    /// reuses the type of an earlier analysis (§7). It is printed
    /// `class@L:C`, with `#n` if the expression created more than one type
    /// (§9).
    ///
    /// Like a declared class, it has no values yet: it may be the type of a
    /// field, and as a parameter type or return type it is `E0058`.
    Anonymous(TypeHandle),
    /// The type of a bare function name: the function itself as a value.
    ///
    /// Each declared function has its own function type, identified by the
    /// function, so that diagnostics can name it ("function `answer`"); a
    /// call of a value of this type has the function's declared return
    /// type. There is no syntax for function types yet, so no type
    /// expression denotes one. How function types are written, and whether
    /// they are compared structurally, is decided together with that
    /// syntax.
    Function(FunctionId),
    /// The type of a bare name of an extern function (decision
    /// 0017-first-output-slice, §3): the extern function itself as a value.
    ///
    /// Like [`Type::Function`], each extern function has its own type, and a
    /// call of a value of this type has the extern function's declared
    /// return type. Naming an extern function without calling it is safe
    /// (§4).
    ExternFunction(ExternFunctionId),
    /// The type of a path that names the static function `function` of the
    /// type `handle` that an anonymous class expression created (decision
    /// 0022-factories-and-identity, §6): the function for that type, whose
    /// signature is known since the type's creation and whose body is
    /// checked for that type. It is printed `class@L:C::name`.
    CreatedFunction(FunctionId, TypeHandle),
    /// The type of a memoized factory `Memoize(F)` (decision
    /// 0022-factories-and-identity, §8): the factory `F` with a memo table.
    /// A call of a value of this type is checked against `F`'s signature and
    /// returns `Type`. It is printed `Memoize(F)`.
    ///
    /// Like `Type`, its values exist only during compile-time execution.
    Memoized(FunctionId),
    /// The type of a value that is only known per call (decision
    /// 0029-parameter-dependent-paths, §4): the result of a dependent path
    /// call `T::Make()` in the body of a compile-time-only function, and of
    /// everything that value flows into without a check (a `comptime let`
    /// binding, a `comptime` operand, the tail of an `unsafe` block). It is
    /// printed `known per call`.
    ///
    /// It is not an error type: it reports nothing, and a function whose
    /// body contains it does not count as having errors. Wherever a static
    /// check would compare it with an expected type or form, type checking
    /// records a check point instead, which the function's BIR checks each
    /// time it runs.
    PerCall,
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

    /// Whether this type has a C counterpart in the signature of an extern
    /// function (decision 0017-first-output-slice, §3), as the type of a
    /// parameter if `is_param`, otherwise as the return type: every type
    /// but `TokenSequence` and `Type`, which exist only at compile time, and `Unit`
    /// as the type of a parameter. The error type counts as one, since it
    /// is reported elsewhere.
    pub(crate) const fn has_c_counterpart(&self, is_param: bool) -> bool {
        match self {
            Self::TokenSequence | Self::Type | Self::Memoized(_) | Self::PerCall => false,
            Self::Unit => !is_param,
            // A class is reported as a class value (`E0058`) instead.
            Self::I32
            | Self::Class(_)
            | Self::Anonymous(_)
            | Self::Function(_)
            | Self::ExternFunction(_)
            | Self::CreatedFunction(..)
            | Self::Error => true,
        }
    }

    /// The function that a value of this type is, if it is a function or an
    /// extern function.
    pub(crate) const fn callable(&self) -> Option<Callable> {
        match self {
            Self::Function(function) => Some(Callable::Function(*function)),
            Self::ExternFunction(function) => Some(Callable::Extern(*function)),
            Self::CreatedFunction(function, handle) => Some(Callable::Created(*function, *handle)),
            Self::I32
            | Self::Unit
            | Self::TokenSequence
            | Self::Type
            | Self::Class(_)
            | Self::Anonymous(_)
            | Self::Memoized(_)
            | Self::PerCall
            | Self::Error => None,
        }
    }

    /// The function that a call of a value of this type calls: the
    /// [function](Self::callable) itself, or the factory of a memoized
    /// factory, whose signature its calls are checked against (decision
    /// 0022-factories-and-identity, §8).
    pub(crate) const fn called(&self) -> Option<Callable> {
        match self {
            Self::Memoized(function) => Some(Callable::Function(*function)),
            Self::I32
            | Self::Unit
            | Self::TokenSequence
            | Self::Type
            | Self::Class(_)
            | Self::Anonymous(_)
            | Self::Function(_)
            | Self::ExternFunction(_)
            | Self::CreatedFunction(..)
            | Self::PerCall
            | Self::Error => self.callable(),
        }
    }

    /// Whether this is a class type, declared or anonymous: a type with
    /// fields and static functions, which has no values yet (decision
    /// 0020-classes-and-type-values, §9).
    pub(crate) const fn is_class(&self) -> bool {
        matches!(self, Self::Class(_) | Self::Anonymous(_))
    }

    /// Whether values of this type exist only during compile-time
    /// execution: `TokenSequence` (decision 0016-token-sequences-and-inject,
    /// §2), `Type` (decision 0020-classes-and-type-values, §6), memoized
    /// factories (decision 0022-factories-and-identity, §8) and values known
    /// per call (decision 0029-parameter-dependent-paths, §4). A function
    /// whose signature involves such a type is compile-time-only.
    pub(crate) const fn is_compile_time_only(&self) -> bool {
        matches!(
            self,
            Self::TokenSequence | Self::Type | Self::Memoized(_) | Self::PerCall
        )
    }

    /// Whether this is the [type known per call](Type::PerCall).
    #[must_use]
    pub const fn is_per_call(&self) -> bool {
        matches!(self, Self::PerCall)
    }
}

/// A function that a call can call: a function declared with a body or an
/// extern function (decision 0017-first-output-slice, §3). Both kinds share
/// the namespace of the file and are called the same way.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(crate) enum Callable {
    /// A function with a body.
    Function(FunctionId),
    /// An extern function.
    Extern(ExternFunctionId),
    /// The static function of an anonymous class for one type that the
    /// class created (decision 0022-factories-and-identity, §6).
    Created(FunctionId, TypeHandle),
}

impl From<Callable> for DeclId {
    fn from(callable: Callable) -> Self {
        match callable {
            Callable::Function(id) | Callable::Created(id, _) => Self::Function(id),
            Callable::Extern(id) => Self::ExternFunction(id),
        }
    }
}

impl From<Callable> for Type {
    /// The type of the function `callable` as a value.
    fn from(callable: Callable) -> Self {
        match callable {
            Callable::Function(id) => Self::Function(id),
            Callable::Extern(id) => Self::ExternFunction(id),
            Callable::Created(id, handle) => Self::CreatedFunction(id, handle),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_error_type_is_an_error() {
        assert!(Type::Error.is_error());
        assert!(!Type::I32.is_error());
        assert!(!Type::Unit.is_error());
        assert!(!Type::TokenSequence.is_error());
        assert!(!Type::Type.is_error());
        assert!(!Type::PerCall.is_error());
    }

    #[test]
    fn values_known_per_call_are_compile_time_only_and_not_callable() {
        assert!(Type::PerCall.is_per_call());
        assert!(!Type::Type.is_per_call());
        assert!(Type::PerCall.is_compile_time_only());
        assert!(!Type::PerCall.has_c_counterpart(false));
        assert_eq!(Type::PerCall.callable(), None);
        assert_eq!(Type::PerCall.called(), None);
        assert!(!Type::PerCall.is_class());
    }

    #[test]
    fn token_sequences_and_types_are_compile_time_only() {
        assert!(Type::TokenSequence.is_compile_time_only());
        assert!(Type::Type.is_compile_time_only());
        assert!(!Type::I32.is_compile_time_only());
        assert!(!Type::Unit.is_compile_time_only());
        assert!(!Type::Error.is_compile_time_only());
    }

    #[test]
    fn token_sequences_and_unit_parameters_have_no_c_counterpart() {
        for is_param in [true, false] {
            assert!(Type::I32.has_c_counterpart(is_param));
            assert!(Type::Error.has_c_counterpart(is_param));
            assert!(!Type::TokenSequence.has_c_counterpart(is_param));
            assert!(!Type::Type.has_c_counterpart(is_param));
        }
        assert!(!Type::Unit.has_c_counterpart(true));
        assert!(Type::Unit.has_c_counterpart(false));
    }
}
