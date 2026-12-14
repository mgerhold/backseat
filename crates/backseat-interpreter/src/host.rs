//! The compiler host interface through which the interpreter obtains
//! checked BIR.

use std::rc::Rc;

use backseat_ir::{FuncId, Function};

/// The services the compiler provides to an evaluation (decision 0010 §4).
///
/// The semantic database implements this trait; the interpreter never sees
/// its types. Each operation is a method of its own.
pub trait Host {
    /// The checked BIR of `function`, for executing a call of it.
    ///
    /// The interpreter requests a callee when it executes the call, not up
    /// front, so a function that is never called during an evaluation is
    /// never requested.
    ///
    /// # Errors
    ///
    /// Returns a [`HostError`] if the host cannot provide checked BIR of the
    /// function; the evaluation then stops with this error.
    fn function(&self, function: FuncId) -> Result<Rc<Function>, HostError>;
}

/// The reason why the host refused a request.
#[derive(Clone, PartialEq, Eq, Debug, thiserror::Error)]
pub enum HostError {
    /// The function or a function it depends on has errors that are already
    /// reported; the evaluation stops without a further diagnostic.
    #[error("the function or a function it depends on has errors")]
    HasErrors,
    /// Obtaining the function requires the result of an evaluation that is
    /// still in progress.
    #[error("compile-time evaluation depends on its own result (cycle: {})", format_chain(.chain))]
    Cycle {
        /// The functions of the cycle, from the function whose build closes
        /// the cycle back to it.
        chain: Vec<FuncId>,
    },
    /// A violated compiler invariant, described for the internal error
    /// without the prefix `internal compiler error: `, which
    /// [`EvaluationErrorKind`](crate::EvaluationErrorKind) adds when it
    /// reports the error.
    #[error("{0}")]
    Internal(String),
    /// The analysis was canceled while the host served the request, for
    /// example while it built the function (decision 0011 §3). The
    /// evaluation stops with [`EvaluationErrorKind::Canceled`], as if it had
    /// seen the cancellation flag itself.
    ///
    /// [`EvaluationErrorKind::Canceled`]: crate::EvaluationErrorKind::Canceled
    #[error("the analysis was canceled")]
    Canceled,
    /// The host abandoned the evaluation for a reason of its own, for
    /// example because sema defers it or stops it with a diagnostic of its
    /// own. The evaluation stops with
    /// [`EvaluationErrorKind::Abandoned`]; the host records why.
    ///
    /// [`EvaluationErrorKind::Abandoned`]: crate::EvaluationErrorKind::Abandoned
    #[error("the host abandoned the evaluation")]
    Abandoned,
}

/// Formats a cycle as e.g. `fn0 → fn1 → fn0`.
fn format_chain(chain: &[FuncId]) -> String {
    chain
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join(" → ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn host_errors_display() {
        assert_eq!(
            HostError::HasErrors.to_string(),
            "the function or a function it depends on has errors"
        );
        let chain = vec![FuncId::new(0), FuncId::new(1), FuncId::new(0)];
        assert_eq!(
            HostError::Cycle { chain }.to_string(),
            "compile-time evaluation depends on its own result (cycle: fn0 → fn1 → fn0)"
        );
        assert_eq!(
            HostError::Internal("broken".to_owned()).to_string(),
            "broken"
        );
        assert_eq!(HostError::Canceled.to_string(), "the analysis was canceled");
        assert_eq!(
            HostError::Abandoned.to_string(),
            "the host abandoned the evaluation"
        );
    }
}
