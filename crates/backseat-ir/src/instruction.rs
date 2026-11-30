//! Basic blocks and their instructions: places, operands, statements and
//! terminators.

use std::fmt;

use backseat_base::Span;

use crate::id::{BlockId, FuncId, LocalId};
use crate::ty::{Constant, Type};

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
/// Milestone 1 only uses constants. Reading a place will be added as
/// separate operand kinds (e.g. a copy and a move of a place) once the
/// ownership semantics define them; this enum is where they go.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Operand {
    /// A constant value.
    Constant(Constant),
}

impl Operand {
    /// Type of the operand's value.
    #[must_use]
    pub const fn ty(self) -> Type {
        match self {
            Self::Constant(constant) => constant.ty(),
        }
    }
}

impl From<Constant> for Operand {
    fn from(constant: Constant) -> Self {
        Self::Constant(constant)
    }
}

/// Formats the operand, e.g. `const 42: I32`.
impl fmt::Display for Operand {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Constant(constant) => constant.fmt(f),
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
        let operand = Operand::from(Constant::I32(5));
        assert_eq!(operand.ty(), Type::I32);
        assert_eq!(operand.to_string(), "const 5: I32");
    }
}
