//! The environment provider and the read log (decision 0015-capability-gate,
//! §3, §6): the environment variables that compile-time code may read
//! through granted capabilities, and the record of the reads of a revision.

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::ffi::OsString;
use std::fmt;
use std::rc::Rc;

/// The environment variables that compile-time code may read through
/// granted capabilities (decision 0015-capability-gate, §3).
///
/// The database asks its provider only for a variable whose
/// [`Capability::ReadEnv`](crate::Capability::ReadEnv) the execution policy
/// grants, and at most once per name and revision. Sema never reads the
/// process environment itself: a [`Database`](crate::Database) starts with
/// an empty environment, in which every variable is unset, and
/// [`Database::set_environment`](crate::Database::set_environment) installs
/// another provider. A fixed map ([`BTreeMap<String, String>`]) is a
/// provider, for tests.
pub trait Environment {
    /// The value of the variable `name`, or `None` if it is not set.
    ///
    /// An [`OsString`] keeps a value that is not valid Unicode apart from an
    /// unset variable.
    fn variable(&self, name: &str) -> Option<OsString>;
}

/// A fixed map of variables to their values.
impl Environment for BTreeMap<String, String> {
    fn variable(&self, name: &str) -> Option<OsString> {
        self.get(name).map(OsString::from)
    }
}

/// The environment in which every variable is unset, the default of a
/// database.
#[derive(Clone, Copy, Debug)]
struct Empty;

impl Environment for Empty {
    fn variable(&self, _name: &str) -> Option<OsString> {
        None
    }
}

/// The environment of a database: its provider, part of the input, and
/// the read log of the current revision.
pub(crate) struct EnvironmentInput {
    /// The provider of the variables.
    provider: Rc<dyn Environment>,
    /// The provider's answer for each variable read in the current revision
    /// of the input (decision 0015-capability-gate, §6).
    ///
    /// The log is the record of an input, not a derived result: it is
    /// neither part of the journal of the evaluations nor discarded with a
    /// rolled-back block, so a read is never repeated or replayed within a
    /// revision. A new revision discards it with the rest of the input's
    /// records.
    log: RefCell<HashMap<String, Option<OsString>>>,
}

impl EnvironmentInput {
    /// The environment with the provider `provider` and an empty read log.
    pub(crate) fn new(provider: Rc<dyn Environment>) -> Self {
        Self {
            provider,
            log: RefCell::new(HashMap::new()),
        }
    }

    /// Discards the read log, for a new revision of the input.
    pub(crate) fn clear_log(&mut self) {
        self.log.get_mut().clear();
    }

    /// The value of the variable `name`: the recorded answer if the
    /// variable was read in this revision, otherwise the provider's answer,
    /// which is recorded.
    pub(crate) fn read(&self, name: &str) -> Option<OsString> {
        if let Some(answer) = self.log.borrow().get(name) {
            return answer.clone();
        }
        let answer = self.provider.variable(name);
        self.log
            .borrow_mut()
            .insert(name.to_owned(), answer.clone());
        answer
    }
}

impl Default for EnvironmentInput {
    /// The empty environment: every variable is unset.
    fn default() -> Self {
        Self::new(Rc::new(Empty))
    }
}

/// Lists the recorded reads; the provider is opaque.
impl fmt::Debug for EnvironmentInput {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("EnvironmentInput")
            .field("log", &self.log.borrow())
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use super::*;

    /// A provider that counts its calls and answers like `map`.
    struct Counting {
        /// The answers.
        map: BTreeMap<String, String>,
        /// The number of calls.
        calls: Cell<usize>,
    }

    impl Environment for Counting {
        fn variable(&self, name: &str) -> Option<OsString> {
            self.calls.set(self.calls.get().saturating_add(1));
            self.map.variable(name)
        }
    }

    #[test]
    fn the_default_environment_is_empty() {
        let environment = EnvironmentInput::default();
        assert_eq!(environment.read("PATH"), None);
        assert_eq!(environment.read("HOME"), None);
    }

    #[test]
    fn each_variable_is_read_once_until_the_log_is_cleared() {
        let provider = Rc::new(Counting {
            map: BTreeMap::from([("PORT".to_owned(), "8080".to_owned())]),
            calls: Cell::new(0),
        });
        let shared: Rc<dyn Environment> = Rc::<Counting>::clone(&provider);
        let mut environment = EnvironmentInput::new(shared);
        assert_eq!(environment.read("PORT"), Some(OsString::from("8080")));
        assert_eq!(environment.read("PORT"), Some(OsString::from("8080")));
        // An unset variable is recorded as well.
        assert_eq!(environment.read("HOST"), None);
        assert_eq!(environment.read("HOST"), None);
        assert_eq!(provider.calls.get(), 2);
        assert!(format!("{environment:?}").contains("PORT"));
        environment.clear_log();
        assert_eq!(environment.read("PORT"), Some(OsString::from("8080")));
        assert_eq!(provider.calls.get(), 3);
    }
}
