//! Basic blocks and their instructions: places, operands, statements and
//! terminators.

use std::fmt;

use backseat_base::Span;

use crate::id::{BlockId, FuncId, LocalId};
use crate::intrinsic::Intrinsic;
use crate::program::{Function, LocalDecl};
use crate::ty::{CheckPoint, ClassLiteral, ClassStep, Constant, SpliceLiteral, Type};

/// A memory location that can be read or assigned.
///
/// In Milestone 1, a place is a whole local. Projections (fields, later
/// dereferences) will be added as a list of projection elements applied to
/// the local, so code that only needs the base local keeps using
/// [`Place::local`].
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Place {
    /// The local the place is based on.
    local: LocalId,
}

impl Place {
    /// Creates the place denoting the whole local `local`.
    #[must_use]
    pub const fn new(local: LocalId) -> Self {
        Self { local }
    }

    /// The local the place is based on.
    #[must_use]
    pub const fn local(self) -> LocalId {
        self.local
    }
}

impl From<LocalId> for Place {
    fn from(local: LocalId) -> Self {
        Self::new(local)
    }
}

/// Formats the place like its local, e.g. `%1`.
impl fmt::Display for Place {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.local.fmt(f)
    }
}

/// A value used by an instruction: an assigned value or a call argument.
///
/// An operand is a constant or the copy of a place. Every BIR type is
/// copyable so far (`I32`, `Unit`, token-sequence handles and function
/// references carry no ownership), so reading a place is a copy; a move
/// will be added as a separate operand kind once the ownership semantics
/// define it. In an error-free program, semantic analysis copies a place
/// only to pass the result of a call to an intrinsic (decision
/// 0015-capability-gate, §2), for example `read_env(make())`.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Operand {
    /// A constant value.
    Constant(Constant),
    /// The value of a place, which must be assigned, copied.
    Copy(Place),
}

impl Operand {
    /// Type of the operand's value in `function`: the type of a constant, or
    /// the type of the copied place's local; `None` if `function` does not
    /// declare that local.
    #[must_use]
    pub fn ty(self, function: &Function) -> Option<Type> {
        match self {
            Self::Constant(constant) => Some(constant.ty()),
            Self::Copy(place) => function.local(place.local()).map(LocalDecl::ty),
        }
    }
}

impl Operand {
    /// The operand with the function ID of its constant, if it has one,
    /// replaced by `map` of it (see [`Function::map_func_ids`]).
    pub(crate) fn map_func_id(self, map: impl Fn(FuncId) -> FuncId) -> Self {
        match self {
            Self::Constant(constant) => Self::Constant(constant.map_func_id(map)),
            Self::Copy(_) => self,
        }
    }
}

impl From<Constant> for Operand {
    fn from(constant: Constant) -> Self {
        Self::Constant(constant)
    }
}

/// Formats the operand, e.g. `const 42: I32` or `copy %1`.
impl fmt::Display for Operand {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Constant(constant) => constant.fmt(f),
            Self::Copy(place) => write!(f, "copy {place}"),
        }
    }
}

/// A non-branching instruction of a basic block, with an optional source
/// span for diagnostics.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Statement {
    /// What the statement does.
    pub kind: StatementKind,
    /// Source code the statement was built from, if any.
    pub span: Option<Span>,
}

impl Statement {
    /// Creates a statement without a source span.
    #[must_use]
    pub const fn new(kind: StatementKind) -> Self {
        Self { kind, span: None }
    }

    /// Creates the statement `place = value` without a source span.
    #[must_use]
    pub const fn assign(place: Place, value: Operand) -> Self {
        Self::new(StatementKind::Assign { place, value })
    }

    /// Creates the statement `place = check check value as expected`
    /// without a source span: the check point `check` of a value known per
    /// call (decision 0029-parameter-dependent-paths, §8).
    #[must_use]
    pub const fn check(check: CheckPoint, place: Place, value: Operand, expected: Type) -> Self {
        Self::new(StatementKind::Check {
            check,
            place,
            value,
            expected,
        })
    }

    /// Returns the statement with its source span set to `span`.
    #[must_use]
    pub const fn with_span(mut self, span: Span) -> Self {
        self.span = Some(span);
        self
    }
}

/// The kinds of [`Statement`].
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum StatementKind {
    /// Stores `value` in `place`. Both must have the same type.
    Assign {
        /// The assigned place.
        place: Place,
        /// The stored value.
        value: Operand,
    },
    /// The check point `check` of a value known per call (decision
    /// 0029-parameter-dependent-paths, §5, §8): if the type of `value`, a
    /// [`Type::PerCall`] operand, matches `expected`, stores the value in
    /// `place`, whose type is `expected`; otherwise the evaluation fails
    /// with a program error that names `check` and the value's type.
    ///
    /// The value matches if `expected` [holds](Type::holds) its type: if it
    /// has the type `expected`, or, for the form "can be spliced" (decision
    /// 0021-reflection, §6), whose `expected` is [`Type::Spliceable`], if it
    /// is an `I32`, a `TokenSequence` or a `Type`. The interpreter compares
    /// the type itself, without the host; native code generation lowers it
    /// as a trap.
    Check {
        /// The check point, which the producer of the BIR maps to the use
        /// site and the static code it reports on a mismatch.
        check: CheckPoint,
        /// Receives the value if it matches; its type is `expected`.
        place: Place,
        /// The checked value, of type [`Type::PerCall`].
        value: Operand,
        /// The expected type, or [`Type::Spliceable`] for the form "can be
        /// spliced"; never [`Type::PerCall`].
        expected: Type,
    },
}

/// The instruction that ends a basic block and transfers control, with an
/// optional source span for diagnostics.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Terminator {
    /// What the terminator does.
    pub kind: TerminatorKind,
    /// Source code the terminator was built from, if any.
    pub span: Option<Span>,
}

impl Terminator {
    /// Creates a terminator without a source span.
    #[must_use]
    pub const fn new(kind: TerminatorKind) -> Self {
        Self { kind, span: None }
    }

    /// Creates a `return` terminator without a source span.
    #[must_use]
    pub const fn return_() -> Self {
        Self::new(TerminatorKind::Return)
    }

    /// Creates the terminator `destination = call callee(args) on_return target`
    /// for a direct call of the function `callee`, without a source span.
    #[must_use]
    pub const fn call(
        callee: FuncId,
        args: Vec<Operand>,
        destination: Place,
        target: BlockId,
    ) -> Self {
        Self::new(TerminatorKind::Call {
            callee: Operand::Constant(Constant::Function(callee)),
            args,
            destination,
            target,
        })
    }

    /// Creates the terminator
    /// `destination = intrinsic intrinsic(args) on_return target` for a call
    /// of the intrinsic `intrinsic`, without a source span.
    #[must_use]
    pub const fn intrinsic(
        intrinsic: Intrinsic,
        args: Vec<Operand>,
        destination: Place,
        target: BlockId,
    ) -> Self {
        Self::new(TerminatorKind::Intrinsic {
            intrinsic,
            args,
            destination,
            target,
        })
    }

    /// Creates the terminator
    /// `destination = splice literal(args) on_return target` for the
    /// evaluation of the token-sequence literal with splices `literal`,
    /// without a source span.
    #[must_use]
    pub const fn splice(
        literal: SpliceLiteral,
        args: Vec<Operand>,
        destination: Place,
        target: BlockId,
    ) -> Self {
        Self::new(TerminatorKind::Splice {
            literal,
            args,
            destination,
            target,
        })
    }

    /// Creates the terminator
    /// `destination = class step literal(args) on_return target` for the
    /// step `step` of the creation of a type by the anonymous class
    /// expression `literal`, without a source span.
    #[must_use]
    pub const fn class(
        literal: ClassLiteral,
        step: ClassStep,
        args: Vec<Operand>,
        destination: Place,
        target: BlockId,
    ) -> Self {
        Self::new(TerminatorKind::Class {
            literal,
            step,
            args,
            destination,
            target,
        })
    }

    /// Creates the terminator
    /// `destination = path_call left::name(args) on_return target` for a
    /// call of the static function `name` of the type value `left`, which
    /// is looked up when the terminator runs (decision
    /// 0029-parameter-dependent-paths, §8), without a source span and
    /// without a span of the name.
    #[must_use]
    pub fn path_call(
        left: Operand,
        name: impl Into<String>,
        args: Vec<Operand>,
        destination: Place,
        target: BlockId,
    ) -> Self {
        Self::new(TerminatorKind::PathCall {
            left,
            name: name.into(),
            name_span: None,
            args,
            destination,
            target,
        })
    }

    /// Returns the terminator with its source span set to `span`.
    #[must_use]
    pub const fn with_span(mut self, span: Span) -> Self {
        self.span = Some(span);
        self
    }
}

/// The kinds of [`Terminator`].
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum TerminatorKind {
    /// Returns from the function. The return value is the value of the
    /// return place [`LocalId::RETURN_PLACE`].
    Return,
    /// Calls `callee` with `args`, stores its return value in `destination`
    /// and continues at `target`.
    ///
    /// A call is a terminator rather than a statement because it is a
    /// control-flow edge: control leaves the function and comes back. Later
    /// milestones attach further edges here (e.g. a cleanup path if the
    /// callee fails), and ownership analyses consider `destination`
    /// initialized only on the edge to `target`.
    ///
    /// The callee is an operand of a [`Type::Function`] type, in Milestone 1
    /// always a [`Constant::Function`], so the called function is known
    /// statically.
    Call {
        /// The called function.
        callee: Operand,
        /// The arguments, one per parameter of the callee.
        args: Vec<Operand>,
        /// Receives the callee's return value; its type is the callee's
        /// return type.
        destination: Place,
        /// The block executed after the call returns.
        target: BlockId,
    },
    /// Calls the compiler intrinsic `intrinsic` with `args`, stores its
    /// result in `destination` and continues at `target` (decision
    /// 0015-capability-gate, §2).
    ///
    /// An intrinsic is not a function, so this is not a [`Call`](Self::Call)
    /// with a function operand: the intrinsic has no [`FuncId`] and no
    /// body. The interpreter executes it in one step without pushing a
    /// frame, by calling the host method of the intrinsic or, for
    /// `same_type` and the arithmetic intrinsics, by computing it itself.
    /// Native code generation lowers a function that calls a
    /// compile-time-only intrinsic as a trap, because semantic analysis
    /// rejects every such call that the native program could execute, and
    /// implements the arithmetic intrinsics with an overflow check that traps
    /// (decision 0033-core-library-and-prelude, §5).
    Intrinsic {
        /// The called intrinsic.
        intrinsic: Intrinsic,
        /// The arguments, one per parameter of the intrinsic.
        args: Vec<Operand>,
        /// Receives the intrinsic's result; its type is the intrinsic's
        /// return type.
        destination: Place,
        /// The block executed after the intrinsic returns.
        target: BlockId,
    },
    /// Evaluates the token-sequence literal with splices `literal` (decision
    /// 0021-reflection, §5): the host creates a new token sequence from the
    /// literal's tokens with the values `args` of its splices, in order, in
    /// place of the splices, stores its handle in `destination` and
    /// continues at `target`.
    ///
    /// Like an [`Intrinsic`](Self::Intrinsic), it is executed by the
    /// interpreter in one step without a frame, through a host method, and
    /// native code generation lowers it as a trap. It is a terminator kind
    /// of its own rather than an intrinsic, so that no name in source code
    /// denotes it: the built-in scope lists the intrinsics, and a literal
    /// is the only way to splice.
    Splice {
        /// The literal whose splices `args` are the values of.
        literal: SpliceLiteral,
        /// The values of the splices, in source order, each an `I32`, a
        /// `TokenSequence` or a `Type`.
        args: Vec<Operand>,
        /// Receives the new token sequence; its type is `TokenSequence`.
        destination: Place,
        /// The block executed after the sequence is created.
        target: BlockId,
    },
    /// Performs the step `step` of the creation of a type by the anonymous
    /// class expression `literal` (decision 0022-factories-and-identity,
    /// §3) with the type values `args`, stores the resulting type in
    /// `destination` and continues at `target`.
    ///
    /// Like a [`Splice`](Self::Splice), it is executed by the interpreter in
    /// one step without a frame, through a host method, and native code
    /// generation lowers it as a trap: a type is created only at compile
    /// time. No name in source code denotes it; a class expression is the
    /// only way to create a type.
    Class {
        /// The class expression whose type is created.
        literal: ClassLiteral,
        /// The step of the creation.
        step: ClassStep,
        /// The values of the step, each a `Type`: none for
        /// [`ClassStep::Begin`], the type being created followed by the
        /// member's types for [`ClassStep::Member`], and the type being
        /// created for [`ClassStep::End`].
        args: Vec<Operand>,
        /// Receives the resulting type; its type is `Type`.
        destination: Place,
        /// The block executed after the step.
        target: BlockId,
    },
    /// Calls the static function `name` of the type that `left` holds, a
    /// dependent path call `T::name(args)` (decision
    /// 0029-parameter-dependent-paths, §8): the interpreter asks the host to
    /// look the function up when it executes the terminator, checks the
    /// arguments against the callee's parameters, calls it, stores its
    /// return value in `destination` and continues at `target`.
    ///
    /// The callee is known only per call, so the validator checks neither
    /// the arguments against parameters nor the return type: the
    /// destination has the type [`Type::PerCall`], and the arguments may
    /// have it. A wrong argument count or type is a program error of the
    /// evaluation, not an internal error. Native code generation lowers it
    /// as a trap: compile-time-only functions never run natively.
    PathCall {
        /// The type whose static function is called, of type `Type`.
        left: Operand,
        /// The name after `::`, the name of the static function.
        name: String,
        /// The source span of the name, if any, for the diagnostic of a
        /// lookup that finds no static function.
        name_span: Option<Span>,
        /// The arguments, in order.
        args: Vec<Operand>,
        /// Receives the callee's return value; its type is
        /// [`Type::PerCall`].
        destination: Place,
        /// The block executed after the call returns.
        target: BlockId,
    },
}

/// A basic block: a sequence of statements ended by a terminator.
///
/// A block under construction has no terminator yet; the
/// [validator](crate::Program::validate) rejects blocks that still have
/// none.
#[derive(Clone, Default, PartialEq, Eq, Debug)]
pub struct BasicBlock {
    /// The statements, executed in order.
    pub statements: Vec<Statement>,
    /// The terminator, or `None` while the block is under construction.
    pub terminator: Option<Terminator>,
}

impl BasicBlock {
    /// Creates an empty block without terminator.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            statements: Vec::new(),
            terminator: None,
        }
    }

    /// Creates a block from its statements and terminator.
    #[must_use]
    pub const fn with_terminator(statements: Vec<Statement>, terminator: Terminator) -> Self {
        Self {
            statements,
            terminator: Some(terminator),
        }
    }
}

#[cfg(test)]
mod tests {
    use backseat_base::{SourceMap, TextRange, TextSize};

    use super::*;

    /// A span in a fresh source map, for checking that spans are kept.
    fn some_span() -> Span {
        let mut sources = SourceMap::new();
        let file = sources.add("test.bs", "42").unwrap();
        Span::new(file, TextRange::new(TextSize::new(0), TextSize::new(2)))
    }

    #[test]
    fn instructions_have_no_span_by_default() {
        let statement = Statement::assign(LocalId::RETURN_PLACE.into(), Constant::I32(1).into());
        assert_eq!(statement.span, None);
        assert_eq!(Terminator::return_().span, None);
    }

    #[test]
    fn instructions_keep_their_span() {
        let span = some_span();
        let statement = Statement::assign(LocalId::RETURN_PLACE.into(), Constant::I32(1).into())
            .with_span(span);
        assert_eq!(statement.span, Some(span));
        assert_eq!(Terminator::return_().with_span(span).span, Some(span));
    }

    #[test]
    fn place_is_based_on_its_local() {
        let place = Place::from(LocalId::new(2));
        assert_eq!(place.local(), LocalId::new(2));
        assert_eq!(place.to_string(), "%2");
    }

    #[test]
    fn operand_has_the_type_of_its_constant() {
        let function = Function::new("f", [], Type::Unit).unwrap();
        let operand = Operand::from(Constant::I32(5));
        assert_eq!(operand.ty(&function), Some(Type::I32));
        assert_eq!(operand.to_string(), "const 5: I32");
    }

    #[test]
    fn copies_have_the_type_of_their_local() {
        let mut function = Function::new("f", [], Type::Unit).unwrap();
        let local = function.add_local(Type::TokenSequence).unwrap();
        let copy = Operand::Copy(local.into());
        assert_eq!(copy.ty(&function), Some(Type::TokenSequence));
        assert_eq!(copy.to_string(), "copy %1");
        assert_eq!(Operand::Copy(LocalId::new(2).into()).ty(&function), None);
    }

    #[test]
    fn splice_terminators_name_their_literal() {
        let terminator = Terminator::splice(
            SpliceLiteral::new(2),
            vec![Constant::I32(1).into()],
            LocalId::RETURN_PLACE.into(),
            BlockId::new(1),
        );
        assert_eq!(terminator.span, None);
        assert!(matches!(
            terminator.kind,
            TerminatorKind::Splice { literal, .. } if literal == SpliceLiteral::new(2)
        ));
        assert_eq!(SpliceLiteral::new(2).index(), 2);
        assert_eq!(SpliceLiteral::new(2).to_string(), "literal2");
    }

    #[test]
    fn path_calls_and_checks_keep_their_parts() {
        let terminator = Terminator::path_call(
            Operand::Copy(LocalId::new(1).into()),
            "Make",
            vec![Constant::I32(1).into()],
            LocalId::new(2).into(),
            BlockId::new(1),
        );
        assert_eq!(terminator.span, None);
        assert!(matches!(
            terminator.kind,
            TerminatorKind::PathCall { ref name, name_span: None, ref args, .. }
                if name == "Make" && args.len() == 1
        ));
        let statement = Statement::check(
            CheckPoint::new(4),
            LocalId::new(3).into(),
            Operand::Copy(LocalId::new(2).into()),
            Type::Type,
        );
        assert_eq!(statement.span, None);
        assert!(matches!(
            statement.kind,
            StatementKind::Check { check, expected: Type::Type, .. } if check == CheckPoint::new(4)
        ));
    }

    #[test]
    fn intrinsic_terminators_have_no_span_by_default() {
        let terminator = Terminator::intrinsic(
            Intrinsic::ReadEnv,
            Vec::new(),
            LocalId::RETURN_PLACE.into(),
            BlockId::new(1),
        );
        assert_eq!(terminator.span, None);
        assert!(matches!(
            terminator.kind,
            TerminatorKind::Intrinsic {
                intrinsic: Intrinsic::ReadEnv,
                ..
            }
        ));
    }
}
