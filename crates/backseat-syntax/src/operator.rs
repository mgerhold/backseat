//! The operator environment, the input of the expression parser.
//!
//! Decision 6 (architecture §8) stages parsing into structural parsing,
//! operator environment construction and expression parsing. An
//! [`OperatorEnvironment`] is the data passed from the second stage to the
//! third (decision 0032, §13): the **infix** and **prefix** operators that
//! are active in a module, keyed by symbol (the text of a run, decision
//! 0032, §1) and fixity, each with its **precedence group**, and for an
//! infix operator its [`Associativity`]; and the groups with the
//! precomputed **relation** of decision 0032, §7, so that the parser
//! compares two groups in constant time.
//!
//! Calls `f(x)`, paths `T::name` and grouping parentheses `(x)` are built
//! into the expression parser, with the highest precedence; they are not
//! entries of an environment (decision 0031, §3; decision 0032, §13).
//! Operators come from libraries: the operator set of a module (decision
//! 0033, §11) is built without executing code and turned into an
//! environment. The [empty environment](OperatorEnvironment::new) has no
//! operators; every run in an expression is then an unknown operator
//! (`E0024`).

use std::collections::{BTreeMap, BTreeSet};

/// A precedence group of an [`OperatorEnvironment`], identified by its
/// index in the environment.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub struct GroupId(u32);

impl GroupId {
    /// The index of the group in its environment.
    fn index(self) -> usize {
        usize::try_from(self.0).unwrap_or(usize::MAX)
    }
}

/// Where an operator stands relative to its operands.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub enum Fixity {
    /// Between its two operands: `a + b`.
    Infix,
    /// Before its operand: `-x`.
    Prefix,
}

impl Fixity {
    /// The word for the fixity in messages and dumps: `infix` or `prefix`.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Infix => "infix",
            Self::Prefix => "prefix",
        }
    }
}

/// How chained applications of infix operators of one group group
/// (decision 0032, §8).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Associativity {
    /// To the left: `a - b - c` is `(a - b) - c`.
    Left,
    /// To the right: `a ~~ b ~~ c` is `a ~~ (b ~~ c)`.
    Right,
    /// Not at all: the operator cannot be chained with an operator of its
    /// own group without parentheses.
    None,
}

/// How two precedence groups relate (decision 0032, §7).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum GroupOrder {
    /// The same group.
    Equal,
    /// The first group binds tighter than the second.
    Greater,
    /// The first group binds less tightly than the second.
    Less,
    /// No declared relation, or an error group is involved.
    Unrelated,
}

/// An active infix operator: its group and associativity.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct InfixOperator {
    /// The precedence group.
    group: GroupId,
    /// How chained applications group.
    associativity: Associativity,
}

impl InfixOperator {
    /// The precedence group.
    #[must_use]
    pub const fn group(self) -> GroupId {
        self.group
    }

    /// How chained applications group.
    #[must_use]
    pub const fn associativity(self) -> Associativity {
        self.associativity
    }
}

/// An active prefix operator: its group.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct PrefixOperator {
    /// The precedence group.
    group: GroupId,
}

impl PrefixOperator {
    /// The precedence group.
    #[must_use]
    pub const fn group(self) -> GroupId {
        self.group
    }
}

/// A precedence group of an environment.
#[derive(Clone, PartialEq, Eq, Debug)]
struct Group {
    /// The printable name, e.g. `core::Additive`.
    name: String,
    /// Whether the group stands for an unknown group (decision 0032, §7):
    /// it is unrelated to every group, and the parser stops silently where
    /// it would need its relation.
    error: bool,
}

/// The edge that [`OperatorEnvironment::add_relation`] rejected because it
/// would make the relation cyclic (decision 0032, §7, `E0078`).
#[derive(Clone, Copy, PartialEq, Eq, Debug, thiserror::Error)]
#[error("the relation between the groups would be cyclic")]
pub struct CycleError;

/// The operators that the expression parser accepts, with their groups and
/// the relation between the groups (decision 0032, §13).
///
/// Literals, names, calls, paths and parentheses are built into the
/// parser and are accepted with every environment. An environment holds at
/// most one infix and at most one prefix operator per symbol.
///
/// ```
/// use backseat_syntax::{Associativity, GroupOrder, OperatorEnvironment};
///
/// let mut environment = OperatorEnvironment::new();
/// let additive = environment.add_group("Additive");
/// let multiplicative = environment.add_group("Multiplicative");
/// environment.add_relation(multiplicative, additive)?;
/// environment.add_infix("+", additive, Associativity::Left);
/// environment.add_infix("*", multiplicative, Associativity::Left);
///
/// assert_eq!(environment.compare(multiplicative, additive), GroupOrder::Greater);
/// assert_eq!(environment.infix("+").map(|plus| plus.group()), Some(additive));
/// assert_eq!(environment.prefix("+"), None);
/// assert_eq!(environment.group_name(additive), Some("Additive"));
/// assert!(OperatorEnvironment::new().is_empty());
/// # Ok::<(), backseat_syntax::CycleError>(())
/// ```
#[derive(Clone, PartialEq, Eq, Default, Debug)]
pub struct OperatorEnvironment {
    /// The groups, indexed by [`GroupId`].
    groups: Vec<Group>,
    /// The transitive closure of the declared relation: `greater[a][b]` is
    /// set if group `a` binds tighter than group `b`.
    greater: Vec<Vec<bool>>,
    /// The infix operators by symbol.
    infix: BTreeMap<String, InfixOperator>,
    /// The prefix operators by symbol.
    prefix: BTreeMap<String, PrefixOperator>,
    /// The symbols that are known but unresolved (decision 0033, §11): an
    /// operator import of them failed, so a use stops the body silently.
    known: BTreeSet<String>,
    /// The modules of the program that export each symbol with each
    /// fixity, for the import help of an inactive operator (decision
    /// 0033, §11).
    exporters: BTreeMap<(String, Fixity), Vec<String>>,
}

impl OperatorEnvironment {
    /// The empty environment: no groups and no operators.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            groups: Vec::new(),
            greater: Vec::new(),
            infix: BTreeMap::new(),
            prefix: BTreeMap::new(),
            known: BTreeSet::new(),
            exporters: BTreeMap::new(),
        }
    }

    /// Whether the environment has no operators.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.infix.is_empty() && self.prefix.is_empty()
    }

    /// Adds a precedence group with the printable name `name`, unrelated to
    /// every other group, and returns its ID.
    pub fn add_group(&mut self, name: impl Into<String>) -> GroupId {
        self.push_group(name.into(), false)
    }

    /// Adds an **error group** with the printable name `name`: the group of
    /// an operator whose declared group is unknown (decision 0032, §7). It
    /// is unrelated to every group, also to itself, and where the parser
    /// would need its relation to another operator, it stops parsing the
    /// body silently.
    pub fn add_error_group(&mut self, name: impl Into<String>) -> GroupId {
        self.push_group(name.into(), true)
    }

    /// Adds a group and returns its ID.
    fn push_group(&mut self, name: String, error: bool) -> GroupId {
        let id = GroupId(u32::try_from(self.groups.len()).unwrap_or(u32::MAX));
        self.groups.push(Group { name, error });
        for row in &mut self.greater {
            row.push(false);
        }
        self.greater.push(vec![false; self.groups.len()]);
        id
    }

    /// Declares that `higher` binds tighter than `lower`
    /// (`precedence higher above lower`) and updates the transitive
    /// closure.
    ///
    /// # Errors
    ///
    /// Returns a [`CycleError`] and leaves the relation unchanged if the
    /// edge would make the relation cyclic: if `lower` already binds at
    /// least as tightly as `higher` (also for `higher == lower`), or if
    /// either group is not a group of this environment.
    pub fn add_relation(&mut self, higher: GroupId, lower: GroupId) -> Result<(), CycleError> {
        let (h, l) = (higher.index(), lower.index());
        if h >= self.groups.len() || l >= self.groups.len() || h == l || self.is_greater(l, h) {
            return Err(CycleError);
        }
        // Every group at or above `higher` is now above every group at or
        // below `lower`.
        let count = self.groups.len();
        let above: Vec<usize> = (0..count)
            .filter(|&group| group == h || self.is_greater(group, h))
            .collect();
        let below: Vec<usize> = (0..count)
            .filter(|&group| group == l || self.is_greater(l, group))
            .collect();
        for &a in &above {
            if let Some(row) = self.greater.get_mut(a) {
                for &b in &below {
                    if let Some(cell) = row.get_mut(b) {
                        *cell = true;
                    }
                }
            }
        }
        Ok(())
    }

    /// Whether group `a` binds tighter than group `b`, by index.
    fn is_greater(&self, a: usize, b: usize) -> bool {
        self.greater
            .get(a)
            .and_then(|row| row.get(b))
            .copied()
            .unwrap_or(false)
    }

    /// Activates the infix operator `symbol` in `group` with
    /// `associativity`, replacing an infix operator of the same symbol.
    pub fn add_infix(
        &mut self,
        symbol: impl Into<String>,
        group: GroupId,
        associativity: Associativity,
    ) {
        self.infix.insert(
            symbol.into(),
            InfixOperator {
                group,
                associativity,
            },
        );
    }

    /// Activates the prefix operator `symbol` in `group`, replacing a
    /// prefix operator of the same symbol.
    pub fn add_prefix(&mut self, symbol: impl Into<String>, group: GroupId) {
        self.prefix.insert(symbol.into(), PrefixOperator { group });
    }

    /// The active infix operator `symbol`, if any.
    #[must_use]
    pub fn infix(&self, symbol: &str) -> Option<InfixOperator> {
        self.infix.get(symbol).copied()
    }

    /// The active prefix operator `symbol`, if any.
    #[must_use]
    pub fn prefix(&self, symbol: &str) -> Option<PrefixOperator> {
        self.prefix.get(symbol).copied()
    }

    /// Whether `symbol` is an active operator of `fixity`.
    #[must_use]
    pub fn is_active(&self, symbol: &str, fixity: Fixity) -> bool {
        match fixity {
            Fixity::Infix => self.infix.contains_key(symbol),
            Fixity::Prefix => self.prefix.contains_key(symbol),
        }
    }

    /// Makes `symbol` **known but unresolved** with every fixity (decision
    /// 0033, §11): an operator import of it failed (`E0065`–`E0067`), so a
    /// use of it that is no active operator gets no `E0024`; the parser
    /// stops parsing the body silently there, and the import's diagnostic
    /// counts as the body's first problem.
    pub fn add_known(&mut self, symbol: impl Into<String>) {
        self.known.insert(symbol.into());
    }

    /// Whether `symbol` is [known but unresolved](Self::add_known).
    #[must_use]
    pub fn is_known(&self, symbol: &str) -> bool {
        self.known.contains(symbol)
    }

    /// Records that the module `module` (its path, e.g. `digits`) exports
    /// the operator `symbol` with `fixity`, for the import help of an
    /// inactive operator (decision 0033, §11): ``import it: `import
    /// digits::operator <>;` ``. The modules of one symbol and fixity are
    /// kept in the order of the calls.
    pub fn add_exporter(
        &mut self,
        symbol: impl Into<String>,
        fixity: Fixity,
        module: impl Into<String>,
    ) {
        self.exporters
            .entry((symbol.into(), fixity))
            .or_default()
            .push(module.into());
    }

    /// The modules that export the operator `symbol` with `fixity` (see
    /// [`add_exporter`](Self::add_exporter)).
    #[must_use]
    pub fn exporters(&self, symbol: &str, fixity: Fixity) -> &[String] {
        self.exporters
            .get(&(symbol.to_owned(), fixity))
            .map_or(&[], Vec::as_slice)
    }

    /// Whether any module is recorded as an exporter (see
    /// [`add_exporter`](Self::add_exporter)).
    #[must_use]
    pub fn has_exporters(&self) -> bool {
        !self.exporters.is_empty()
    }

    /// The printable name of `group`, or `None` if it is not a group of
    /// this environment.
    #[must_use]
    pub fn group_name(&self, group: GroupId) -> Option<&str> {
        self.groups
            .get(group.index())
            .map(|group| group.name.as_str())
    }

    /// Whether `group` is an [error group](Self::add_error_group).
    #[must_use]
    pub fn is_error_group(&self, group: GroupId) -> bool {
        self.groups
            .get(group.index())
            .is_some_and(|group| group.error)
    }

    /// How `a` relates to `b`, in constant time. An error group is
    /// unrelated to every group, also to itself.
    #[must_use]
    pub fn compare(&self, a: GroupId, b: GroupId) -> GroupOrder {
        if self.is_error_group(a) || self.is_error_group(b) {
            GroupOrder::Unrelated
        } else if a == b {
            GroupOrder::Equal
        } else if self.is_greater(a.index(), b.index()) {
            GroupOrder::Greater
        } else if self.is_greater(b.index(), a.index()) {
            GroupOrder::Less
        } else {
            GroupOrder::Unrelated
        }
    }

    /// The first split of `run` from the left into an active operator of
    /// `fixity` followed by one or more active prefix operators (decision
    /// 0032, §3): the split whose first piece is shortest, then whose
    /// second piece is shortest, and so on. `None` if there is none.
    #[must_use]
    pub fn split(&self, run: &str, fixity: Fixity) -> Option<Vec<String>> {
        let mut pieces = Vec::new();
        self.split_from(run, fixity, &mut pieces).then_some(pieces)
    }

    /// Searches a split of `rest` into an operator of `fixity` and active
    /// prefix operators after the pieces found so far, shortest pieces
    /// first; appends the pieces and returns whether one was found.
    fn split_from(&self, rest: &str, fixity: Fixity, pieces: &mut Vec<String>) -> bool {
        // A run is split only into two or more pieces.
        let ends =
            rest.char_indices()
                .map(|(index, _)| index)
                .skip(1)
                .chain(if pieces.is_empty() {
                    None
                } else {
                    Some(rest.len())
                });
        for end in ends {
            let (piece, tail) = rest.split_at(end);
            if !self.is_active(piece, fixity) {
                continue;
            }
            pieces.push(piece.to_owned());
            if tail.is_empty() || self.split_from(tail, Fixity::Prefix, pieces) {
                return true;
            }
            pieces.pop();
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_empty_environment_has_no_operators() {
        let empty = OperatorEnvironment::new();
        assert!(empty.is_empty());
        assert_eq!(empty, OperatorEnvironment::default());
        assert_eq!(empty.infix("+"), None);
        assert_eq!(empty.prefix("-"), None);
        assert_eq!(empty.split("*-", Fixity::Infix), None);
    }

    #[test]
    fn the_relation_is_the_transitive_closure() {
        let mut environment = OperatorEnvironment::new();
        let pipeline = environment.add_group("Pipeline");
        let additive = environment.add_group("Additive");
        let multiplicative = environment.add_group("Multiplicative");
        let mixing = environment.add_group("Mixing");
        assert_eq!(environment.add_relation(additive, pipeline), Ok(()));
        assert_eq!(environment.add_relation(multiplicative, additive), Ok(()));
        assert_eq!(
            environment.compare(multiplicative, pipeline),
            GroupOrder::Greater
        );
        assert_eq!(
            environment.compare(pipeline, multiplicative),
            GroupOrder::Less
        );
        assert_eq!(environment.compare(additive, additive), GroupOrder::Equal);
        assert_eq!(environment.compare(mixing, additive), GroupOrder::Unrelated);
        // A redundant edge adds nothing; a cyclic one is rejected.
        assert_eq!(environment.add_relation(multiplicative, pipeline), Ok(()));
        assert_eq!(
            environment.add_relation(pipeline, multiplicative),
            Err(CycleError)
        );
        assert_eq!(environment.add_relation(mixing, mixing), Err(CycleError));
        assert_eq!(
            environment.add_relation(mixing, GroupId(99)),
            Err(CycleError)
        );
        assert_eq!(
            environment.compare(pipeline, multiplicative),
            GroupOrder::Less
        );
        assert_eq!(environment.group_name(mixing), Some("Mixing"));
        assert_eq!(environment.group_name(GroupId(99)), None);
    }

    #[test]
    fn an_error_group_is_unrelated_to_every_group() {
        let mut environment = OperatorEnvironment::new();
        let error = environment.add_error_group("Additiv");
        assert!(environment.is_error_group(error));
        assert_eq!(environment.compare(error, error), GroupOrder::Unrelated);
    }

    #[test]
    fn operators_are_keyed_by_symbol_and_fixity() {
        let mut environment = OperatorEnvironment::new();
        let additive = environment.add_group("Additive");
        let negation = environment.add_group("Negation");
        environment.add_infix("-", additive, Associativity::None);
        environment.add_infix("-", additive, Associativity::Left);
        environment.add_prefix("-", negation);
        assert_eq!(
            environment.infix("-").map(InfixOperator::associativity),
            Some(Associativity::Left)
        );
        assert_eq!(
            environment.prefix("-").map(PrefixOperator::group),
            Some(negation)
        );
        assert!(environment.is_active("-", Fixity::Prefix));
        assert!(!environment.is_active("+", Fixity::Infix));
        assert_eq!(Fixity::Infix.name(), "infix");
        assert_eq!(Fixity::Prefix.name(), "prefix");
    }

    #[test]
    fn the_first_split_from_the_left_has_the_shortest_pieces() {
        let mut environment = OperatorEnvironment::new();
        let group = environment.add_group("G");
        environment.add_infix("*", group, Associativity::Left);
        environment.add_prefix("-", group);
        environment.add_prefix("--", group);
        assert_eq!(
            environment.split("*--", Fixity::Infix),
            Some(vec!["*".to_owned(), "-".to_owned(), "-".to_owned()])
        );
        assert_eq!(
            environment.split("*-", Fixity::Infix),
            Some(vec!["*".to_owned(), "-".to_owned()])
        );
        assert_eq!(
            environment.split("---", Fixity::Prefix),
            Some(vec!["-".to_owned(), "-".to_owned(), "-".to_owned()])
        );
        // A run that is active itself is not split into one piece.
        assert_eq!(environment.split("*", Fixity::Infix), None);
        assert_eq!(environment.split("-*", Fixity::Prefix), None);
        assert_eq!(environment.split("*+", Fixity::Infix), None);
    }
}
