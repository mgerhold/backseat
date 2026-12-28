//! Test-only hooks of the worker (decision 0028-ide-semantic-services, §16).
//!
//! A test chooses a point at which an analysis pauses until the test resumes it, and a point at
//! which it panics. The hooks exist only in tests: in the crate's own unit tests and with the
//! feature `test-hooks`, which `backseat-lsp` enables for its tests. The point inside an
//! evaluation ([`PausePoint::InEvaluation`]) is sema's hook of the same feature, which the worker
//! sets on the database of each analysis.

use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::time::Duration;

/// A point of an analysis at which a test can pause or panic the worker.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum PausePoint {
    /// After the project is loaded, before the worker checks the cancellation flag between
    /// loading and analysis: a flag set during the pause is found by that check.
    AfterLoading,
    /// After that check, before the database is built and analyzed: a flag set during the
    /// pause is found by semantic analysis itself, before the first block run or evaluation.
    BeforeAnalysis,
    /// Inside a compile-time evaluation, each time the host has served a function to the
    /// interpreter ([`backseat_sema::Database::set_evaluation_hook`]): a flag set during the
    /// pause is found by the interpreter before its next step.
    InEvaluation,
}

/// The state shared between a test and the workers.
#[derive(Debug, Default)]
struct State {
    /// The point at which the next analysis that reaches it pauses, once.
    pause_at: Option<PausePoint>,
    /// The point at which the next analysis that reaches it panics, once.
    panic_at: Option<PausePoint>,
    /// Whether an analysis is paused.
    paused: bool,
}

/// The hooks of the workers of one workspace, shared with a test.
///
/// Clones share the hooks. A worker that reaches the point set by
/// [`pause_at`](Self::pause_at) pauses until [`resume`](Self::resume); one that reaches the
/// point set by [`panic_at`](Self::panic_at) panics. Each point is taken once.
#[derive(Clone, Debug, Default)]
pub struct Hooks {
    /// The state and the condition variable that signals its changes.
    shared: Arc<(Mutex<State>, Condvar)>,
}

impl Hooks {
    /// Hooks that do nothing until a point is set.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Pauses the next analysis that reaches `point`, once.
    pub fn pause_at(&self, point: PausePoint) {
        self.update(|state| state.pause_at = Some(point));
    }

    /// Panics the next analysis that reaches `point`, once.
    pub fn panic_at(&self, point: PausePoint) {
        self.update(|state| state.panic_at = Some(point));
    }

    /// Waits until an analysis is paused, at most `timeout`; returns whether one is.
    #[must_use]
    pub fn wait_until_paused(&self, timeout: Duration) -> bool {
        let (mutex, condvar) = &*self.shared;
        let (guard, _) = condvar
            .wait_timeout_while(
                mutex.lock().unwrap_or_else(PoisonError::into_inner),
                timeout,
                |state| !state.paused,
            )
            .unwrap_or_else(PoisonError::into_inner);
        let paused = guard.paused;
        drop(guard);
        paused
    }

    /// Resumes the paused analysis.
    pub fn resume(&self) {
        self.update(|state| state.paused = false);
    }

    /// Sets the hook inside evaluations of `database` (see [`PausePoint::InEvaluation`]).
    pub(crate) fn install(&self, database: &mut backseat_sema::Database) {
        let hooks = self.clone();
        database.set_evaluation_hook(move || hooks.reach(PausePoint::InEvaluation));
    }

    /// Called by a worker at `point`: pauses or panics if a test asked for it.
    #[expect(
        clippy::panic,
        reason = "a test asks the worker to panic, to check that the panic is caught"
    )]
    #[expect(
        clippy::significant_drop_tightening,
        reason = "the guard is handed to the condition variable while the worker pauses"
    )]
    pub(crate) fn reach(&self, point: PausePoint) {
        let (mutex, condvar) = &*self.shared;
        let mut state = mutex.lock().unwrap_or_else(PoisonError::into_inner);
        if state.panic_at == Some(point) {
            state.panic_at = None;
            drop(state);
            std::panic::panic_any(format!("a test panicked the analysis at {point:?}"));
        }
        if state.pause_at != Some(point) {
            drop(state);
            return;
        }
        state.pause_at = None;
        state.paused = true;
        condvar.notify_all();
        drop(
            condvar
                .wait_while(state, |state| state.paused)
                .unwrap_or_else(PoisonError::into_inner),
        );
    }

    /// Changes the state with `change` and wakes the waiting threads.
    fn update(&self, change: impl FnOnce(&mut State)) {
        let (mutex, condvar) = &*self.shared;
        let mut state = mutex.lock().unwrap_or_else(PoisonError::into_inner);
        change(&mut state);
        condvar.notify_all();
    }
}
