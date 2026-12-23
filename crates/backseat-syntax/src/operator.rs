//! The operator environment, the input of the expression parser.
//!
//! Decision 6 (architecture §8) stages parsing into structural parsing,
//! operator environment construction and expression parsing. An
//! [`OperatorEnvironment`] is the data passed from the second stage to the
//! third: the expression parser knows no operator of its own and accepts
//! exactly the operators of its environment. In Milestone 1 there are no
//! operator declarations, so the environment is the fixed
//! [core environment](OperatorEnvironment::core) of decision 0005, §10.
//! Operator declarations and their activation are Milestone 4 work; the enums
//! below are `#[non_exhaustive]` because that work adds variants to them.

/// The syntactic form of an operator: which tokens it consists of and what
/// it applies to.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
#[non_exhaustive]
pub enum OperatorForm {
    /// The call `callee(arguments)`: a `(`, comma-separated argument
    /// expressions with an optional trailing comma, and a `)`, applied to the
    /// callee expression on its left (decision 0005, §8).
    Call,
    /// The path `left::name`: a `::` and a name, applied to the type
    /// expression on its left (decision 0020, §8).
    Path,
}

/// Where an operator stands relative to its operands.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
#[non_exhaustive]
pub enum Fixity {
    /// After its operand, like the call `f()`.
    Postfix,
}

/// How repeated applications of operators of equal precedence group.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
#[non_exhaustive]
pub enum Associativity {
    /// To the left: `f()()` is `(f())()`.
    Left,
}

/// The precedence of an operator: an operator of higher precedence binds
/// tighter.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub struct Precedence(u16);

impl Precedence {
    /// The highest precedence.
    pub const MAX: Self = Self(u16::MAX);

    /// The precedence with the level `level`; higher levels bind tighter.
    #[must_use]
    pub const fn new(level: u16) -> Self {
        Self(level)
    }

    /// The level of the precedence.
    #[must_use]
    pub const fn level(self) -> u16 {
        self.0
    }
}

/// An operator of an [`OperatorEnvironment`]: its form, fixity, precedence
/// and associativity.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Operator {
    /// The syntactic form.
    form: OperatorForm,
    /// Where the operator stands relative to its operands.
    fixity: Fixity,
    /// How tightly the operator binds.
    precedence: Precedence,
    /// How repeated applications group.
    associativity: Associativity,
}

impl Operator {
    /// The call operator of the core environment (decision 0005, §10): the
    /// postfix call form, left associative, with the highest precedence.
    pub const CALL: Self = Self::new(
        OperatorForm::Call,
        Fixity::Postfix,
        Precedence::MAX,
        Associativity::Left,
    );

    /// The path operator of the core environment (decision 0020, Grammar):
    /// the postfix `::` form with the precedence and the associativity of
    /// the call, so `Box(I32)::get()` is `((Box(I32))::get)()`.
    pub const PATH: Self = Self::new(
        OperatorForm::Path,
        Fixity::Postfix,
        Precedence::MAX,
        Associativity::Left,
    );

    /// An operator with the given properties.
    #[must_use]
    pub const fn new(
        form: OperatorForm,
        fixity: Fixity,
        precedence: Precedence,
        associativity: Associativity,
    ) -> Self {
        Self {
            form,
            fixity,
            precedence,
            associativity,
        }
    }

    /// The syntactic form.
    #[must_use]
    pub const fn form(self) -> OperatorForm {
        self.form
    }

    /// Where the operator stands relative to its operands.
    #[must_use]
    pub const fn fixity(self) -> Fixity {
        self.fixity
    }

    /// How tightly the operator binds.
    #[must_use]
    pub const fn precedence(self) -> Precedence {
        self.precedence
    }

    /// How repeated applications group.
    #[must_use]
    pub const fn associativity(self) -> Associativity {
        self.associativity
    }
}

/// The operators that the expression parser accepts.
///
/// Literals and names are atoms of the parser, not operators, so they are
/// accepted with every environment. An environment contains at most one
/// operator per form and fixity.
///
/// With only postfix operators, precedence and associativity do not change
/// the parse: a postfix operator applies to the whole expression on its left,
/// so repeated applications group to the left. They are part of the
/// environment for the operators that Milestone 4 adds.
///
/// ```
/// use backseat_syntax::{Operator, OperatorEnvironment};
///
/// assert_eq!(
///     OperatorEnvironment::core().operators(),
///     [Operator::CALL, Operator::PATH]
/// );
/// assert_eq!(OperatorEnvironment::new().operators(), []);
/// assert_eq!(
///     OperatorEnvironment::new()
///         .with_operator(Operator::CALL)
///         .with_operator(Operator::PATH),
///     OperatorEnvironment::core()
/// );
/// ```
#[derive(Clone, PartialEq, Eq, Default, Debug)]
pub struct OperatorEnvironment {
    /// The operators, in the order in which they were added.
    operators: Vec<Operator>,
}

impl OperatorEnvironment {
    /// An environment without operators. Expressions are then only literals
    /// and names.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            operators: Vec::new(),
        }
    }

    /// The fixed core environment (decision 0005, §10): the postfix
    /// [call](Operator::CALL) and, since Milestone 3b, the postfix
    /// [path](Operator::PATH) (decision 0020, Grammar). It is provisional;
    /// in Milestone 4 the call operator is expected to come from a library.
    #[must_use]
    pub fn core() -> Self {
        Self::new()
            .with_operator(Operator::CALL)
            .with_operator(Operator::PATH)
    }

    /// This environment with `operator` added. An operator of the same form
    /// and fixity is replaced.
    #[must_use]
    pub fn with_operator(mut self, operator: Operator) -> Self {
        self.operators.retain(|existing| {
            (existing.form, existing.fixity) != (operator.form, operator.fixity)
        });
        self.operators.push(operator);
        self
    }

    /// The operators.
    #[must_use]
    pub fn operators(&self) -> &[Operator] {
        &self.operators
    }

    /// Whether the environment contains a postfix operator of `form`.
    pub(crate) fn has_postfix(&self, form: OperatorForm) -> bool {
        self.operators
            .iter()
            .any(|operator| operator.form == form && operator.fixity == Fixity::Postfix)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_core_environment_contains_the_postfix_call_and_path() {
        let core = OperatorEnvironment::core();
        let [call, path] = core.operators() else {
            panic!("expected two operators, got {:?}", core.operators());
        };
        assert_eq!(call.form(), OperatorForm::Call);
        assert_eq!(call.fixity(), Fixity::Postfix);
        assert_eq!(call.associativity(), Associativity::Left);
        assert_eq!(call.precedence(), Precedence::MAX);
        assert!(core.has_postfix(OperatorForm::Call));
        // Decision 0020, Grammar: `::` has the precedence and the
        // associativity of the call.
        assert_eq!(path.form(), OperatorForm::Path);
        assert_eq!(path.fixity(), Fixity::Postfix);
        assert_eq!(path.associativity(), call.associativity());
        assert_eq!(path.precedence(), call.precedence());
        assert!(core.has_postfix(OperatorForm::Path));
    }

    #[test]
    fn an_empty_environment_has_no_call() {
        assert!(!OperatorEnvironment::new().has_postfix(OperatorForm::Call));
        assert!(!OperatorEnvironment::new().has_postfix(OperatorForm::Path));
        assert_eq!(OperatorEnvironment::default(), OperatorEnvironment::new());
    }

    #[test]
    fn adding_an_operator_replaces_one_of_the_same_form_and_fixity() {
        let low = Operator::new(
            OperatorForm::Call,
            Fixity::Postfix,
            Precedence::new(1),
            Associativity::Left,
        );
        let environment = OperatorEnvironment::core().with_operator(low);
        assert_eq!(environment.operators(), [Operator::PATH, low]);
        assert_eq!(environment.operators()[1].precedence().level(), 1);
    }

    #[test]
    fn precedences_are_ordered_by_level() {
        assert!(Precedence::new(1) < Precedence::new(2));
        assert_eq!(Precedence::MAX.level(), u16::MAX);
    }
}
