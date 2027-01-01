//! Dependency tracking within an input revision (decision
//! 0027-dependency-tracking-and-invalidation).
//!
//! While the program is constructed, one analysis holds every derived
//! result of the construction (see [`Database`](crate::Database)). Each
//! result carries a **dependency record** ([`Record`]): the **keys** that
//! it read, each with the **version** the key had then, and the evaluation
//! results that it read. A result is **valid** while every key of its record
//! still has that version; an **event** changes keys, advancing their
//! versions, and so discards exactly the results that read them.
//!
//! # Keys
//!
//! The state that changes within an input revision has one [`Key`] per
//! piece (§2 of the record): a name slot per (module, name), found or not,
//! so that "there is no `a`" is the same key as "`a` is this function"; a
//! member slot per (class, name), a member list and a completeness key per
//! class; a key per field record; a lifecycle key per module. The read log,
//! the memo tables of `Memoize`, the creation log, the type table and the
//! token sequences are no keys: each only grows and answers the same for
//! the same question.
//!
//! # Recording
//!
//! The tracker keeps a stack of **frames**, one per computation in
//! progress: a memoized result, the name resolution of a body, or a
//! **unit** of the construction (a block's check and run, a hook run, the
//! fixing of a field's type). Every lookup of the keyed state records its
//! key in the innermost frame ([`Tracker::read`]); reading a memoized result
//! merges the result's record into it ([`Tracker::merge`]), so that records
//! are transitive: discarding a result discards everything computed from
//! it, without early cutoff. A unit's frame is not memoized: it collects
//! the evaluation results that the unit read, from which its kept
//! diagnostics come (§9).
//!
//! Reading a key of a module that is Finalized records nothing (§8): a
//! Finalized module never changes again in the input revision.
//!
//! # Discarding
//!
//! Discarding is **lazy**: an event only advances the versions of its keys
//! ([`Tracker::change`]), and a memoized result is checked against the
//! current versions when it is read ([`Tracker::is_valid`]). A result that
//! is no longer valid is computed again, and its new value replaces it for
//! later reads; the discarded one stays allocated as long as an operation
//! in progress still holds it. Versions only grow, so a discarded result
//! never becomes valid again, whatever is rolled back later.
//!
//! **Context-dependent** results (§6), those that depend on the run's
//! context and not only on keys (an `E0044` at a nesting depth, a failure
//! caused by a module that is Processing), read the key of the innermost
//! open **scope** ([`Tracker::mark_context`]): the transaction of a unit,
//! or the walk step that fixes a field's type without one. Closing the
//! scope changes its key ([`Tracker::close_scope`]).
//!
//! # The conservative option
//!
//! With [`Tracker::set_conservative`], every frame also reads the key
//! [`Key::Everything`], which every event changes: every event discards
//! every derived result of the construction, as conservative invalidation
//! did before this record (§13). The option exists for the differential
//! test that compares both modes over every fixture and example.
//!
//! # Counters
//!
//! In test builds, the tracker counts the computations and discards of each
//! result and the changes of each key (`Counters`). They exist only for
//! the unit tests of this crate (§12); no program or dump can observe
//! reuse.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::hash::Hash;
use std::rc::Rc;

use backseat_ast::{ClassId, FieldId, FunctionId, ModuleId};
use backseat_diagnostics::Diagnostic;
use backseat_interpreter::TypeHandle;

use crate::evaluation::EvaluationSite;

/// A piece of the state that changes within an input revision (see the
/// [module documentation](self#keys)). Each key has a version, which every
/// event that changes the key advances.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub(crate) enum Key {
    /// The slot of a name in the namespace of a module, read by every
    /// lookup of the name, positive or negative.
    Name(ModuleId, Rc<str>),
    /// The slot of a name among the members of a declared class, read by
    /// every member lookup of the name, positive or negative.
    Member(ClassId, Rc<str>),
    /// The members of a declared class as a whole, read by the results that
    /// depend on all of them (`field_count`, `field_name`, `FieldType`).
    Members(ClassId),
    /// Whether a declared class is complete, read by the "so far" wording
    /// of `E0056` and `E0059`.
    Complete(ClassId),
    /// The record of a field's fixed type.
    Field(FieldId),
    /// The lifecycle state of a module, read by a result that observed the
    /// module while it was not Finalized.
    Lifecycle(ModuleId),
    /// The scope of a unit of the construction, read by the
    /// context-dependent results computed in it (see
    /// [discarding](self#discarding)).
    Context(u64),
    /// Every derived result of the construction, read by every result in
    /// conservative mode (see [the conservative option](self#the-conservative-option)).
    Everything,
}

/// An evaluation result that a result or a unit read: the result of a site
/// or the BIR of a function, for a created type if it belongs to one, and
/// the serial number of the memoized result that was read.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(crate) enum Read {
    /// The result of evaluating a site.
    Site(EvaluationSite, Option<TypeHandle>, u64),
    /// The checked BIR of a function.
    Bir(FunctionId, Option<TypeHandle>, u64),
}

/// The version of a key that a record holds, with the module of the key,
/// if it belongs to one.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Seen {
    /// The version of the key when it was read.
    version: u64,
    /// The module of the key: a key of a module that is Finalized when a
    /// record is merged is left out (see [`Tracker::merge`]).
    module: Option<ModuleId>,
}

/// The dependency record of a derived result or a unit (see the
/// [module documentation](self#recording)): the keys it read with their
/// versions, and the evaluation results it read, both transitively.
#[derive(Clone, Default, Debug)]
pub(crate) struct Record {
    /// The keys read, each with the version it had when it was first read.
    keys: HashMap<Key, Seen>,
    /// The evaluation results read.
    reads: HashSet<Read>,
    /// Whether a key read was changed while the computation was in
    /// progress, so that the result was stale when it was completed.
    stale: bool,
}

impl Record {
    /// The evaluation results that the record holds.
    pub(crate) const fn reads(&self) -> &HashSet<Read> {
        &self.reads
    }

    /// Whether the record holds the key `key`.
    #[cfg(test)]
    pub(crate) fn has(&self, key: &Key) -> bool {
        self.keys.contains_key(key)
    }

    /// The keys that the record holds.
    #[cfg(test)]
    pub(crate) fn keys(&self) -> impl Iterator<Item = &Key> {
        self.keys.keys()
    }

    /// This record together with `other`.
    pub(crate) fn with(&self, other: &Self) -> Self {
        let mut record = self.clone();
        record.stale |= other.stale;
        for (key, seen) in &other.keys {
            record.add(key.clone(), seen.version, seen.module);
        }
        record.reads.extend(other.reads.iter().copied());
        record
    }

    /// Adds the key `key` at `version`, of the module `module`; a key that
    /// the record holds at another version makes it stale.
    fn add(&mut self, key: Key, version: u64, module: Option<ModuleId>) {
        match self.keys.get(&key) {
            Some(seen) if seen.version != version => self.stale = true,
            Some(_) => {}
            None => {
                self.keys.insert(key, Seen { version, module });
            }
        }
    }
}

/// A diagnostic of a failed evaluation with its sequence number: the
/// order in which the diagnostics were found, which the lists of
/// diagnostics keep.
#[derive(Clone, Debug)]
pub(crate) struct Reported {
    /// The position of the diagnostic in the order of finding.
    pub(crate) sequence: u64,
    /// The diagnostic.
    pub(crate) diagnostic: Diagnostic,
}

/// A computation in progress (see the [module documentation](self#recording)).
#[derive(Debug, Default)]
struct Frame {
    /// What the computation read so far.
    record: Record,
    /// The diagnostics of failed evaluations reported in the computation
    /// itself, outside of the results it read.
    diagnostics: Vec<Reported>,
}

/// What a frame recorded when it ended: its record and the diagnostics
/// reported in it.
#[derive(Debug, Default)]
pub(crate) struct Captured {
    /// The dependency record.
    pub(crate) record: Record,
    /// The diagnostics reported in the computation itself.
    pub(crate) diagnostics: Vec<Reported>,
}

/// A memoized result of a computation by kind and node, which the
/// counters of test builds count (`Counters`).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(crate) enum Computed {
    /// The types of a root expression.
    Types(backseat_ast::ExprId, Option<TypeHandle>),
    /// The check of a root expression.
    RootCheck(backseat_ast::ExprId, Option<TypeHandle>),
    /// The check of a declaration.
    Check(backseat_ast::DeclId, Option<TypeHandle>),
    /// The check of a type position that is not a single name.
    TypePosition(backseat_ast::TypeExprId),
    /// The entry-point diagnostics.
    EntryPoint,
    /// The result of an evaluation site.
    Site(EvaluationSite, Option<TypeHandle>),
    /// The checked BIR of a function.
    Bir(FunctionId, Option<TypeHandle>),
    /// The expansion of an outermost operator use with the expansions of
    /// the uses in its output (decision 0034, §8).
    Expansion(backseat_ast::ExprId),
}

/// The counters of the tracker in test builds (see the
/// [module documentation](self#counters)).
#[cfg(test)]
#[derive(Debug, Default)]
pub(crate) struct Counters {
    /// The number of computations of each result.
    computed: RefCell<HashMap<Computed, usize>>,
    /// The number of times each result was found discarded when it was
    /// read.
    discarded: RefCell<HashMap<Computed, usize>>,
    /// The number of changes of each key.
    changes: RefCell<HashMap<Key, usize>>,
}

#[cfg(test)]
impl Counters {
    /// How often the result `computed` was computed while the program was
    /// constructed.
    pub(crate) fn computations(&self, computed: Computed) -> usize {
        self.computed.borrow().get(&computed).copied().unwrap_or(0)
    }

    /// How often the result `computed` was found discarded when it was
    /// read while the program was constructed.
    pub(crate) fn discards(&self, computed: Computed) -> usize {
        self.discarded.borrow().get(&computed).copied().unwrap_or(0)
    }

    /// How often an event changed the key `key`, which invalidated every
    /// result that had read it.
    pub(crate) fn invalidations(&self, key: &Key) -> usize {
        self.changes.borrow().get(key).copied().unwrap_or(0)
    }

    /// The total number of changes of the keys that `matches` selects.
    pub(crate) fn invalidations_where(&self, matches: impl Fn(&Key) -> bool) -> usize {
        self.changes
            .borrow()
            .iter()
            .filter(|(key, _)| matches(key))
            .map(|(_, count)| count)
            .sum()
    }
}

/// The dependency tracker of one input revision (see the
/// [module documentation](self)).
#[derive(Debug, Default)]
pub(crate) struct Tracker {
    /// Whether keys are recorded: while the program is constructed. The
    /// analysis of the constructed program is computed once and records
    /// nothing (§10).
    active: Cell<bool>,
    /// Whether every event discards every derived result (see
    /// [the conservative option](self#the-conservative-option)).
    conservative: Cell<bool>,
    /// The current version of each key that an event has changed; a key
    /// without an entry has version `0`.
    versions: RefCell<HashMap<Key, u64>>,
    /// The modules that are Finalized, whose keys are not recorded.
    finalized: RefCell<HashSet<ModuleId>>,
    /// The computations in progress, innermost last.
    frames: RefCell<Vec<Frame>>,
    /// The open scopes of units, innermost last.
    scopes: RefCell<Vec<u64>>,
    /// The number of the next scope.
    next_scope: Cell<u64>,
    /// The number of events so far: the internal revision (decision
    /// 0014-transactions-and-compile-time-blocks, §5), which no longer
    /// discards anything by itself.
    events: Cell<u64>,
    /// The serial number of the next memoized evaluation result.
    next_serial: Cell<u64>,
    /// The sequence number of the next diagnostic of a failed evaluation.
    next_sequence: Cell<u64>,
    /// The counters, in test builds.
    #[cfg(test)]
    counters: Counters,
}

impl Tracker {
    /// Starts or stops recording keys: the program is constructed, or its
    /// construction has ended.
    pub(crate) fn set_active(&self, active: bool) {
        self.active.set(active);
    }

    /// Whether keys are recorded now.
    pub(crate) const fn is_active(&self) -> bool {
        self.active.get()
    }

    /// Restores conservative invalidation if `conservative` (see
    /// [the conservative option](self#the-conservative-option)).
    pub(crate) fn set_conservative(&self, conservative: bool) {
        self.conservative.set(conservative);
    }

    /// The current version of `key`.
    fn version(&self, key: &Key) -> u64 {
        self.versions.borrow().get(key).copied().unwrap_or(0)
    }

    /// Starts a frame for a computation and returns its position, for
    /// [`end`](Self::end). [`capture`](Self::capture) pairs them; the
    /// evaluation calls them directly where it recurses, so that a nested
    /// evaluation does not need the stack of two more calls.
    pub(crate) fn begin(&self) -> usize {
        let mut frame = Frame::default();
        if self.active.get() && self.conservative.get() {
            frame
                .record
                .add(Key::Everything, self.version(&Key::Everything), None);
        }
        let mut frames = self.frames.borrow_mut();
        frames.push(frame);
        frames.len().saturating_sub(1)
    }

    /// Ends the frame at position `position`, and every frame above it that
    /// an abandoned computation left, and returns what it recorded. The
    /// diagnostics of the frames above it are its own.
    pub(crate) fn end(&self, position: usize) -> Captured {
        let mut frames = self.frames.borrow_mut();
        let mut diagnostics = Vec::new();
        let mut record = Record::default();
        while frames.len() > position {
            if let Some(frame) = frames.pop() {
                let mut found = frame.diagnostics;
                found.append(&mut diagnostics);
                diagnostics = found;
                record = frame.record;
            }
        }
        Captured {
            record,
            diagnostics,
        }
    }

    /// Runs `compute` in a frame of its own and returns its result with
    /// what the frame recorded. Nothing is merged into the enclosing frame:
    /// the caller decides.
    pub(crate) fn capture<T>(&self, compute: impl FnOnce() -> T) -> (T, Captured) {
        let position = self.begin();
        let result = compute();
        (result, self.end(position))
    }

    /// Runs `compute` in a frame of its own whose record is dropped: a
    /// table of the analysis that is rebuilt per edit, whose parts record
    /// what they read themselves. Its diagnostics are those of the
    /// enclosing frame.
    pub(crate) fn isolated<T>(&self, compute: impl FnOnce() -> T) -> T {
        let (result, captured) = self.capture(compute);
        self.pass_up(captured.diagnostics);
        result
    }

    /// Passes what an abandoned computation recorded, `captured`, on to the
    /// innermost frame: the keys it read and the diagnostics reported in
    /// it.
    pub(crate) fn pass_on(&self, captured: Captured) {
        self.merge(&captured.record);
        self.pass_up(captured.diagnostics);
    }

    /// Adds `diagnostics` to the innermost frame, if there is one, and
    /// returns them otherwise.
    pub(crate) fn pass_up(&self, mut diagnostics: Vec<Reported>) -> Vec<Reported> {
        if let Some(frame) = self.frames.borrow_mut().last_mut() {
            frame.diagnostics.append(&mut diagnostics);
        }
        diagnostics
    }

    /// What the innermost frame has recorded so far.
    pub(crate) fn current_record(&self) -> Record {
        self.frames
            .borrow()
            .last()
            .map(|frame| frame.record.clone())
            .unwrap_or_default()
    }

    /// The diagnostics reported in the innermost frame so far.
    pub(crate) fn current_diagnostics(&self) -> Vec<Reported> {
        self.frames
            .borrow()
            .last()
            .map(|frame| frame.diagnostics.clone())
            .unwrap_or_default()
    }

    /// Runs `unit`, a unit of the construction (a block's check and run, a
    /// hook run, the fixing of a field's type), in a frame and a scope of
    /// its own (see [discarding](self#discarding)): nothing it records is
    /// merged into the enclosing frame, and the context-dependent results
    /// computed in it are discarded when it ends.
    pub(crate) fn unit<T>(&self, unit: impl FnOnce() -> T) -> T {
        let scope = self.open_scope();
        let (result, _) = self.capture(unit);
        self.close_scope(scope);
        result
    }

    /// Records in the innermost frame that it read `key`, of the module
    /// `module` if it belongs to one; nothing if no key is recorded now or
    /// the module is Finalized.
    pub(crate) fn read(&self, key: Key, module: Option<ModuleId>) {
        if !self.active.get() || module.is_some_and(|module| self.is_finalized(module)) {
            return;
        }
        let version = self.version(&key);
        if let Some(frame) = self.frames.borrow_mut().last_mut() {
            frame.record.add(key, version, module);
        }
    }

    /// Merges the record `record` of a result that the innermost frame
    /// read into it, without the keys of the modules that are Finalized
    /// now.
    pub(crate) fn merge(&self, record: &Record) {
        if !self.active.get() {
            return;
        }
        let finalized = self.finalized.borrow();
        let mut frames = self.frames.borrow_mut();
        let Some(frame) = frames.last_mut() else {
            return;
        };
        frame.record.stale |= record.stale;
        for (key, seen) in &record.keys {
            if seen
                .module
                .is_none_or(|module| !finalized.contains(&module))
            {
                frame.record.add(key.clone(), seen.version, seen.module);
            }
        }
        frame.record.reads.extend(record.reads.iter().copied());
    }

    /// Records in the innermost frame that it read the evaluation result
    /// `read`.
    pub(crate) fn note(&self, read: Read) {
        if !self.active.get() {
            return;
        }
        if let Some(frame) = self.frames.borrow_mut().last_mut() {
            frame.record.reads.insert(read);
        }
    }

    /// Whether a result with the record `record` is valid: none of its keys
    /// has changed since it was read.
    pub(crate) fn is_valid(&self, record: &Record) -> bool {
        if record.stale {
            return false;
        }
        let versions = self.versions.borrow();
        record
            .keys
            .iter()
            .all(|(key, seen)| versions.get(key).copied().unwrap_or(0) == seen.version)
    }

    /// The change of `key`: advances its version, which discards every
    /// result that read it. A change is no event of the construction
    /// (see [`event`](Self::event)), so it does not discard every derived
    /// result in conservative mode either.
    pub(crate) fn change(&self, key: Key) {
        if !self.active.get() {
            return;
        }
        #[cfg(test)]
        {
            *self
                .counters
                .changes
                .borrow_mut()
                .entry(key.clone())
                .or_default() += 1;
        }
        self.bump(key);
    }

    /// Advances the version of `key`.
    fn bump(&self, key: Key) {
        let mut versions = self.versions.borrow_mut();
        let version = versions.entry(key).or_default();
        *version = version.saturating_add(1);
    }

    /// Counts an event of the construction that advances the internal
    /// revision: an edit, a commit, a rollback, the end of a block or of
    /// the construction. In conservative mode it discards every derived
    /// result.
    pub(crate) fn event(&self) {
        self.events.set(self.events.get().saturating_add(1));
        if self.active.get() && self.conservative.get() {
            self.bump(Key::Everything);
        }
    }

    /// The number of events so far (see [`event`](Self::event)).
    #[cfg(test)]
    pub(crate) const fn events(&self) -> u64 {
        self.events.get()
    }

    /// Records that the module `module` became Finalized: its lifecycle key
    /// changes, and its keys are no longer recorded.
    pub(crate) fn finalize(&self, module: ModuleId) {
        self.change(Key::Lifecycle(module));
        self.finalized.borrow_mut().insert(module);
    }

    /// Whether the module `module` is Finalized.
    fn is_finalized(&self, module: ModuleId) -> bool {
        self.finalized.borrow().contains(&module)
    }

    /// Opens the scope of a unit (see [discarding](self#discarding)) and
    /// returns it, for [`close_scope`](Self::close_scope).
    pub(crate) fn open_scope(&self) -> u64 {
        let scope = self.next_scope.get();
        self.next_scope.set(scope.saturating_add(1));
        self.scopes.borrow_mut().push(scope);
        scope
    }

    /// Closes the scope `scope`: the context-dependent results computed in
    /// it are discarded.
    pub(crate) fn close_scope(&self, scope: u64) {
        self.scopes.borrow_mut().retain(|&open| open != scope);
        self.change(Key::Context(scope));
    }

    /// Marks the result of the innermost frame as context-dependent: it is
    /// discarded when the innermost open scope closes.
    pub(crate) fn mark_context(&self) {
        let scope = self.scopes.borrow().last().copied();
        if let Some(scope) = scope {
            self.read(Key::Context(scope), None);
        }
    }

    /// A new serial number for a memoized evaluation result.
    pub(crate) fn serial(&self) -> u64 {
        let serial = self.next_serial.get();
        self.next_serial.set(serial.saturating_add(1));
        serial
    }

    /// Reports `diagnostic` of a failed evaluation in the innermost frame,
    /// with its sequence number; returns it if there is no frame.
    pub(crate) fn report(&self, diagnostic: Diagnostic) -> Option<Reported> {
        let sequence = self.next_sequence.get();
        self.next_sequence.set(sequence.saturating_add(1));
        let reported = Reported {
            sequence,
            diagnostic,
        };
        match self.frames.borrow_mut().last_mut() {
            Some(frame) => {
                frame.diagnostics.push(reported);
                None
            }
            None => Some(reported),
        }
    }

    /// Counts a computation of `computed` while the program is constructed.
    #[cfg_attr(
        not(test),
        expect(
            clippy::unused_self,
            clippy::missing_const_for_fn,
            reason = "the counters exist in test builds only"
        )
    )]
    pub(crate) fn computed(&self, computed: Computed) {
        #[cfg(test)]
        if self.active.get() {
            *self
                .counters
                .computed
                .borrow_mut()
                .entry(computed)
                .or_default() += 1;
        }
        #[cfg(not(test))]
        let _ = computed;
    }

    /// Counts that `computed` was found discarded when it was read.
    #[cfg_attr(
        not(test),
        expect(
            clippy::unused_self,
            clippy::missing_const_for_fn,
            reason = "the counters exist in test builds only"
        )
    )]
    pub(crate) fn discarded(&self, computed: Computed) {
        #[cfg(test)]
        if self.active.get() {
            *self
                .counters
                .discarded
                .borrow_mut()
                .entry(computed)
                .or_default() += 1;
        }
        #[cfg(not(test))]
        let _ = computed;
    }

    /// The counters (see the [module documentation](self#counters)).
    #[cfg(test)]
    pub(crate) const fn counters(&self) -> &Counters {
        &self.counters
    }
}

/// A memoized result with its dependency record.
#[derive(Debug)]
pub(crate) struct Entry<V> {
    /// The result.
    pub(crate) value: V,
    /// The dependency record.
    record: Record,
}

#[cfg(test)]
impl<V> Entry<V> {
    /// The dependency record of the result.
    pub(crate) const fn record(&self) -> &Record {
        &self.record
    }
}

/// A table of memoized results of one kind, each with its dependency
/// record, validated when it is read (see the
/// [module documentation](self#discarding)).
#[derive(Debug)]
pub(crate) struct Memo<K, V> {
    /// The latest result of each key.
    entries: RefCell<HashMap<K, Rc<Entry<V>>>>,
}

impl<K, V> Default for Memo<K, V> {
    fn default() -> Self {
        Self {
            entries: RefCell::new(HashMap::new()),
        }
    }
}

impl<K: Clone + Eq + Hash, V> Memo<K, V> {
    /// The result of `key`: the memoized one if it is valid, otherwise the
    /// one that `compute` computes now, in a frame of its own, which is
    /// memoized. Either way, its record is merged into the enclosing frame.
    pub(crate) fn get(
        &self,
        tracker: &Tracker,
        key: K,
        computed: Computed,
        compute: impl FnOnce() -> V,
    ) -> Rc<Entry<V>> {
        let known = self.entries.borrow().get(&key).cloned();
        if let Some(entry) = known {
            if tracker.is_valid(&entry.record) {
                tracker.merge(&entry.record);
                return entry;
            }
            tracker.discarded(computed);
        }
        let (value, captured) = tracker.capture(compute);
        tracker.pass_up(captured.diagnostics);
        tracker.computed(computed);
        let entry = Rc::new(Entry {
            value,
            record: captured.record,
        });
        tracker.merge(&entry.record);
        self.entries.borrow_mut().insert(key, Rc::clone(&entry));
        entry
    }

    /// The result of `key` like [`get`](Self::get), for a computation that
    /// can fail: a failed one is not memoized, and what it recorded is
    /// passed on to the enclosing frame.
    ///
    /// # Errors
    ///
    /// Returns the error of `compute`.
    pub(crate) fn try_get<E>(
        &self,
        tracker: &Tracker,
        key: K,
        computed: Computed,
        compute: impl FnOnce() -> Result<V, E>,
    ) -> Result<Rc<Entry<V>>, E> {
        let known = self.entries.borrow().get(&key).cloned();
        if let Some(entry) = known {
            if tracker.is_valid(&entry.record) {
                tracker.merge(&entry.record);
                return Ok(entry);
            }
            tracker.discarded(computed);
        }
        let (value, captured) = tracker.capture(compute);
        let value = match value {
            Ok(value) => value,
            Err(error) => {
                tracker.pass_on(captured);
                return Err(error);
            }
        };
        tracker.pass_up(captured.diagnostics);
        tracker.computed(computed);
        let entry = Rc::new(Entry {
            value,
            record: captured.record,
        });
        tracker.merge(&entry.record);
        self.entries.borrow_mut().insert(key, Rc::clone(&entry));
        Ok(entry)
    }

    /// The number of memoized results, valid or not.
    pub(crate) fn len(&self) -> usize {
        self.entries.borrow().len()
    }

    /// The memoized result of `key` if it is valid, with its record merged
    /// into the enclosing frame, without computing anything.
    pub(crate) fn read(&self, tracker: &Tracker, key: &K) -> Option<Rc<Entry<V>>> {
        let entry = self.peek(tracker, key)?;
        tracker.merge(&entry.record);
        Some(entry)
    }

    /// The latest memoized result of `key`, valid or not, without
    /// computing or recording anything: for results of the construction
    /// that are read after it ended, when no event can change them again.
    pub(crate) fn latest(&self, key: &K) -> Option<Rc<Entry<V>>> {
        self.entries.borrow().get(key).cloned()
    }

    /// The memoized result of `key` if it is valid, without computing or
    /// recording anything.
    pub(crate) fn peek(&self, tracker: &Tracker, key: &K) -> Option<Rc<Entry<V>>> {
        self.entries
            .borrow()
            .get(key)
            .filter(|entry| tracker.is_valid(&entry.record))
            .cloned()
    }
}

#[cfg(test)]
mod reuse;

#[cfg(test)]
mod tests {
    use super::*;

    /// A module ID for the tests.
    fn module() -> ModuleId {
        let mut ast = backseat_ast::Ast::default();
        let mut sources = backseat_base::SourceMap::new();
        let file = sources.add("a.bs", "").unwrap();
        let span = backseat_base::Span::new(
            file,
            backseat_base::TextRange::new(
                backseat_base::TextSize::new(0),
                backseat_base::TextSize::new(0),
            ),
        );
        ast.add_module(
            backseat_base::ModulePath::new(Vec::<String>::new()),
            backseat_ast::Provenance::Source(span),
        )
        .unwrap()
    }

    #[test]
    fn a_result_is_valid_until_a_key_it_read_changes() {
        let tracker = Tracker::default();
        tracker.set_active(true);
        let slot = Key::Name(module(), "a".into());
        let ((), captured) = tracker.capture(|| tracker.read(slot.clone(), None));
        assert!(captured.record.has(&slot));
        assert!(tracker.is_valid(&captured.record));
        tracker.change(Key::Name(module(), "b".into()));
        assert!(tracker.is_valid(&captured.record));
        tracker.change(slot.clone());
        assert!(!tracker.is_valid(&captured.record));
        assert_eq!(tracker.counters().invalidations(&slot), 1);
    }

    #[test]
    fn records_are_transitive_and_a_key_changed_during_a_computation_makes_it_stale() {
        let tracker = Tracker::default();
        tracker.set_active(true);
        let slot = Key::Name(module(), "a".into());
        let ((), inner) = tracker.capture(|| tracker.read(slot.clone(), None));
        let ((), outer) = tracker.capture(|| tracker.merge(&inner.record));
        assert!(outer.record.has(&slot));
        let ((), stale) = tracker.capture(|| {
            tracker.read(slot.clone(), None);
            tracker.change(slot.clone());
            tracker.read(slot.clone(), None);
        });
        assert!(!tracker.is_valid(&stale.record));
    }

    #[test]
    fn keys_of_finalized_modules_and_inactive_tracking_record_nothing() {
        let tracker = Tracker::default();
        let module = module();
        let slot = Key::Name(module, "a".into());
        let ((), inactive) = tracker.capture(|| tracker.read(slot.clone(), Some(module)));
        assert!(!inactive.record.has(&slot));
        tracker.set_active(true);
        let ((), processing) = tracker.capture(|| tracker.read(slot.clone(), Some(module)));
        tracker.finalize(module);
        let ((), merged) = tracker.capture(|| tracker.merge(&processing.record));
        assert!(!merged.record.has(&slot));
        let ((), finalized) = tracker.capture(|| tracker.read(slot.clone(), Some(module)));
        assert!(!finalized.record.has(&slot));
        assert_eq!(tracker.counters().invalidations(&Key::Lifecycle(module)), 1);
    }

    #[test]
    fn context_dependent_results_end_with_their_scope_and_conservative_mode_discards_all() {
        let tracker = Tracker::default();
        tracker.set_active(true);
        let scope = tracker.open_scope();
        let ((), marked) = tracker.capture(|| tracker.mark_context());
        let ((), plain) = tracker.capture(|| ());
        tracker.close_scope(scope);
        assert!(!tracker.is_valid(&marked.record));
        assert!(tracker.is_valid(&plain.record));

        tracker.set_conservative(true);
        let ((), conservative) = tracker.capture(|| ());
        tracker.event();
        assert!(!tracker.is_valid(&conservative.record));
    }

    #[test]
    fn diagnostics_reported_without_a_frame_are_returned_and_abandoned_frames_pass_theirs_on() {
        let tracker = Tracker::default();
        assert!(tracker.report(Diagnostic::error("loose")).is_some());
        let ((), captured) = tracker.capture(|| {
            // An abandoned inner frame, which the outer one ends.
            tracker.begin();
            assert!(tracker.report(Diagnostic::error("inner")).is_none());
        });
        let sequences: Vec<u64> = captured
            .diagnostics
            .iter()
            .map(|reported| reported.sequence)
            .collect();
        assert_eq!(sequences, [1]);
    }
}
