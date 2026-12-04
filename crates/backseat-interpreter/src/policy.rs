//! The execution policy of an evaluation: its budgets and its cancellation
//! flag (decision 0011).

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// The limits and the cancellation hook of one evaluation (decision 0011
/// §1–§3).
///
/// Every evaluation starts with the full budgets. Zero limits are allowed:
/// with `max_steps = 0` the evaluation fails before its first step, and with
/// `max_call_depth = 0` the entry frame already exceeds the limit.
#[derive(Clone, Debug)]
pub struct ExecutionPolicy {
    /// The number of steps (executed BIR statements and terminators) an
    /// evaluation may execute; the step after the last one fails with
    /// [`StepBudgetExhausted`](crate::EvaluationErrorKind::StepBudgetExhausted).
    pub max_steps: u64,
    /// The number of frames, counting the entry frame, an evaluation may
    /// have; a call that would push one more fails with
    /// [`CallDepthExceeded`](crate::EvaluationErrorKind::CallDepthExceeded).
    pub max_call_depth: u32,
    /// The flag checked before every step; once set, the evaluation stops
    /// with [`Canceled`](crate::EvaluationErrorKind::Canceled).
    pub cancellation: CancellationFlag,
}

impl ExecutionPolicy {
    /// The default step budget: 10 000 000 steps.
    pub const DEFAULT_MAX_STEPS: u64 = 10_000_000;
    /// The default call-depth limit: 1024 frames, counting the entry frame.
    pub const DEFAULT_MAX_CALL_DEPTH: u32 = 1024;
}

impl Default for ExecutionPolicy {
    /// The default budgets and a fresh, unset cancellation flag.
    fn default() -> Self {
        Self {
            max_steps: Self::DEFAULT_MAX_STEPS,
            max_call_depth: Self::DEFAULT_MAX_CALL_DEPTH,
            cancellation: CancellationFlag::default(),
        }
    }
}

/// A shared flag that cancels the evaluations that check it (decision 0011
/// §3).
///
/// Clones share the flag, so another thread can cancel a running evaluation
/// through its clone. The interpreter checks the flag before every step, so
/// cancellation takes effect within one step.
#[derive(Clone, Default, Debug)]
pub struct CancellationFlag(Arc<AtomicBool>);

impl CancellationFlag {
    /// Sets the flag: evaluations that check it stop before their next
    /// step.
    pub fn cancel(&self) {
        self.0.store(true, Ordering::Relaxed);
    }

    /// Whether the flag is set.
    #[must_use]
    pub fn is_canceled(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }

    /// Clears the flag, so that later evaluations run again.
    pub fn reset(&self) {
        self.0.store(false, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_default_policy_has_the_default_budgets_and_an_unset_flag() {
        let policy = ExecutionPolicy::default();
        assert_eq!(policy.max_steps, 10_000_000);
        assert_eq!(policy.max_call_depth, 1024);
        assert!(!policy.cancellation.is_canceled());
    }

    #[test]
    fn clones_share_the_flag() {
        let flag = CancellationFlag::default();
        let clone = flag.clone();
        clone.cancel();
        assert!(flag.is_canceled());
        flag.reset();
        assert!(!clone.is_canceled());
    }

    #[test]
    fn default_policies_have_independent_flags() {
        let first = ExecutionPolicy::default();
        let second = ExecutionPolicy::default();
        first.cancellation.cancel();
        assert!(!second.cancellation.is_canceled());
    }
}
