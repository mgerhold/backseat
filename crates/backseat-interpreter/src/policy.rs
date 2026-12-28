//! The execution policy of an evaluation: its budgets, the nesting limit of
//! evaluations, its cancellation flag (decision 0011) and the capabilities
//! granted to compile-time code (decision 0015 §1).

use std::collections::BTreeSet;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// An external operation that compile-time code may be granted (decision
/// 0015 §1).
///
/// A capability is data: holding one gives the interpreter no access to
/// anything. The host checks each request of compile-time code against the
/// capabilities of the [`ExecutionPolicy`] and refuses it with
/// [`Refusal::Denied`](crate::Refusal::Denied) unless it is granted.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub enum Capability {
    /// Reading the environment variable with this name through the
    /// intrinsic `read_env` (provisional). Granting one name grants nothing
    /// else; a name that is not a Backseat identifier never matches a
    /// request, because a request names an identifier.
    ReadEnv(String),
}

/// The limits, the cancellation hook and the granted capabilities of one
/// evaluation (decision 0011 §1–§3, decision 0015 §1).
///
/// Every evaluation starts with the full budgets. Zero limits are allowed:
/// with `max_steps = 0` the evaluation fails before its first step, and with
/// `max_call_depth = 0` the entry frame already exceeds the limit.
///
/// The interpreter itself ignores
/// [`max_evaluation_nesting`](Self::max_evaluation_nesting): it limits how
/// deeply the compiler nests evaluations, each in a host call of another.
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
    /// The number of levels of nested compile-time evaluations, the
    /// outermost one included, that one evaluation may need (decision 0011
    /// §1). Sema checks it when it starts a nested evaluation, and an
    /// evaluation that would be nested more deeply fails with a diagnostic;
    /// with `0`, every evaluation fails without running. The interpreter
    /// ignores it.
    ///
    /// Each level holds the compiler's and the interpreter's frames on the
    /// Rust stack, about 20 KiB in a debug build. The compiler grows the
    /// stack on demand at each level, so that nesting up to the limit fits
    /// on any thread; `backseat-sema` documents the budget in its
    /// compile-time evaluation ("Stack").
    pub max_evaluation_nesting: u32,
    /// The flag checked before every step; once set, the evaluation stops
    /// with [`Stopped::Canceled`](crate::Stopped::Canceled).
    pub cancellation: CancellationFlag,
    /// The capabilities granted to compile-time code; empty by default, so
    /// nothing is granted. The host checks them; the interpreter ignores
    /// them.
    pub capabilities: BTreeSet<Capability>,
}

impl ExecutionPolicy {
    /// The default step budget: 10 000 000 steps.
    pub const DEFAULT_MAX_STEPS: u64 = 10_000_000;
    /// The default call-depth limit: 1024 frames, counting the entry frame.
    pub const DEFAULT_MAX_CALL_DEPTH: u32 = 1024;
    /// The default nesting limit of evaluations: 64 levels.
    pub const DEFAULT_MAX_EVALUATION_NESTING: u32 = 64;
}

impl Default for ExecutionPolicy {
    /// The default budgets and nesting limit, a fresh, unset cancellation
    /// flag and no granted capabilities.
    fn default() -> Self {
        Self {
            max_steps: Self::DEFAULT_MAX_STEPS,
            max_call_depth: Self::DEFAULT_MAX_CALL_DEPTH,
            max_evaluation_nesting: Self::DEFAULT_MAX_EVALUATION_NESTING,
            cancellation: CancellationFlag::default(),
            capabilities: BTreeSet::new(),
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
        assert_eq!(policy.max_evaluation_nesting, 64);
        assert!(!policy.cancellation.is_canceled());
        assert!(policy.capabilities.is_empty());
    }

    #[test]
    fn capabilities_are_ordered_and_granted_once() {
        let policy = ExecutionPolicy {
            capabilities: BTreeSet::from([
                Capability::ReadEnv("PORT".to_owned()),
                Capability::ReadEnv("HOST".to_owned()),
                Capability::ReadEnv("PORT".to_owned()),
            ]),
            ..ExecutionPolicy::default()
        };
        assert_eq!(
            policy.capabilities.iter().collect::<Vec<_>>(),
            [
                &Capability::ReadEnv("HOST".to_owned()),
                &Capability::ReadEnv("PORT".to_owned()),
            ]
        );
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
