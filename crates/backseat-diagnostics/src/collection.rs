//! Accumulation of diagnostics.

use crate::diagnostic::{Diagnostic, Severity};

/// Diagnostics in emission order.
///
/// Diagnostics are only appended, never reordered or removed, so iteration
/// yields them in the order they were pushed.
#[derive(Clone, Default, PartialEq, Eq, Debug)]
pub struct Diagnostics {
    /// The diagnostics in emission order.
    diagnostics: Vec<Diagnostic>,
}

impl Diagnostics {
    /// Creates an empty collection.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Appends a diagnostic.
    pub fn push(&mut self, diagnostic: Diagnostic) {
        self.diagnostics.push(diagnostic);
    }

    /// The diagnostics in emission order.
    #[must_use]
    pub fn as_slice(&self) -> &[Diagnostic] {
        &self.diagnostics
    }

    /// Iterates over the diagnostics in emission order.
    pub fn iter(&self) -> std::slice::Iter<'_, Diagnostic> {
        self.diagnostics.iter()
    }

    /// Consumes the collection and returns the diagnostics in emission order.
    #[must_use]
    pub fn into_vec(self) -> Vec<Diagnostic> {
        self.diagnostics
    }

    /// Total number of diagnostics.
    #[must_use]
    pub const fn len(&self) -> usize {
        self.diagnostics.len()
    }

    /// Returns `true` if no diagnostic has been emitted.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.diagnostics.is_empty()
    }

    /// Returns `true` if at least one diagnostic has [`Severity::Error`].
    #[must_use]
    pub fn has_errors(&self) -> bool {
        self.diagnostics
            .iter()
            .any(|diagnostic| diagnostic.severity() == Severity::Error)
    }

    /// Number of diagnostics with the given severity.
    #[must_use]
    pub fn count(&self, severity: Severity) -> usize {
        self.diagnostics
            .iter()
            .filter(|diagnostic| diagnostic.severity() == severity)
            .count()
    }
}

impl Extend<Diagnostic> for Diagnostics {
    fn extend<I: IntoIterator<Item = Diagnostic>>(&mut self, iter: I) {
        self.diagnostics.extend(iter);
    }
}

impl FromIterator<Diagnostic> for Diagnostics {
    fn from_iter<I: IntoIterator<Item = Diagnostic>>(iter: I) -> Self {
        Self {
            diagnostics: iter.into_iter().collect(),
        }
    }
}

impl IntoIterator for Diagnostics {
    type Item = Diagnostic;
    type IntoIter = std::vec::IntoIter<Diagnostic>;

    fn into_iter(self) -> Self::IntoIter {
        self.diagnostics.into_iter()
    }
}

impl<'a> IntoIterator for &'a Diagnostics {
    type Item = &'a Diagnostic;
    type IntoIter = std::slice::Iter<'a, Diagnostic>;

    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn messages(diagnostics: &Diagnostics) -> Vec<&str> {
        diagnostics.iter().map(Diagnostic::message).collect()
    }

    #[test]
    fn empty_collection() {
        let diagnostics = Diagnostics::new();

        assert!(diagnostics.is_empty());
        assert_eq!(diagnostics.len(), 0);
        assert!(!diagnostics.has_errors());
        assert_eq!(diagnostics.count(Severity::Error), 0);
        assert_eq!(diagnostics.count(Severity::Warning), 0);
        assert_eq!(diagnostics.count(Severity::Note), 0);
    }

    #[test]
    fn keeps_emission_order_and_counts_per_severity() {
        let mut diagnostics = Diagnostics::new();
        diagnostics.push(Diagnostic::warning("first"));
        diagnostics.push(Diagnostic::note("second"));
        assert!(!diagnostics.has_errors());

        diagnostics.push(Diagnostic::error("third"));
        diagnostics.push(Diagnostic::warning("fourth"));
        diagnostics.push(Diagnostic::error("fifth"));

        assert_eq!(
            messages(&diagnostics),
            ["first", "second", "third", "fourth", "fifth"]
        );
        assert!(diagnostics.has_errors());
        assert!(!diagnostics.is_empty());
        assert_eq!(diagnostics.len(), 5);
        assert_eq!(diagnostics.count(Severity::Error), 2);
        assert_eq!(diagnostics.count(Severity::Warning), 2);
        assert_eq!(diagnostics.count(Severity::Note), 1);

        let owned: Vec<_> = diagnostics
            .clone()
            .into_iter()
            .map(|diagnostic| diagnostic.message().to_owned())
            .collect();
        assert_eq!(owned, ["first", "second", "third", "fourth", "fifth"]);
        assert_eq!(diagnostics.as_slice(), diagnostics.clone().into_vec());
    }

    #[test]
    fn extend_and_collect_preserve_order() {
        let mut diagnostics: Diagnostics = [Diagnostic::note("a"), Diagnostic::error("b")]
            .into_iter()
            .collect();
        diagnostics.extend([Diagnostic::warning("c")]);

        assert_eq!(messages(&diagnostics), ["a", "b", "c"]);
        assert_eq!(
            (&diagnostics)
                .into_iter()
                .map(Diagnostic::severity)
                .collect::<Vec<_>>(),
            [Severity::Note, Severity::Error, Severity::Warning]
        );
    }
}
