//! The compiler host interface through which the interpreter obtains
//! checked BIR and requests the operations of intrinsics.

use std::rc::Rc;

use backseat_base::Span;
use backseat_ir::{
    ClassLiteral, ClassStep, Constant, FuncId, Function, SpliceLiteral, TokenSequenceHandle,
    TypeHandle,
};

use crate::policy::Capability;
use crate::value::Value;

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
    /// Returns a [`HostError`] if the host does not provide checked BIR of
    /// the function: a [`Refusal`] fails the evaluation, a canceled or
    /// abandoned request stops it.
    fn function(&self, function: FuncId) -> Result<Rc<Function>, HostError>;

    /// Serves the intrinsic `read_env` (decision 0015 §2): the value of the
    /// environment variable named by the token sequence `name`.
    ///
    /// The interpreter passes the handle through without looking into it;
    /// the host resolves it, checks that the execution policy grants
    /// reading the variable (the capability gate, decision 0015 §4) and
    /// reads it.
    ///
    /// # Errors
    ///
    /// Returns a [`HostError`] if the host does not serve the request: a
    /// request that is not granted is refused with [`Refusal::Denied`], a
    /// malformed name or a value that is unset or not an `I32` with
    /// [`Refusal::Rejected`], and a host that does not support the
    /// intrinsic refuses with [`Refusal::Internal`].
    fn read_env(&self, name: TokenSequenceHandle) -> Result<i32, HostError>;

    /// Serves the intrinsic `inject` (decision 0016 §3, decision 0014 §8):
    /// inserts the declarations that the token sequence `tokens` spells at
    /// the originating site of the run that this host serves: for a
    /// compile-time block's run at the block (class members for a
    /// class-level block, decision 0021 §11), for a hook run at the end of
    /// the class it runs for (decision 0026 §7).
    ///
    /// `call` is the span of the intrinsic terminator, the `inject` call,
    /// which the host records in the provenance of the injected
    /// declarations; the originating site is not an argument, since a host
    /// serves one run. The interpreter passes the handle through without
    /// looking into it.
    ///
    /// # Errors
    ///
    /// Returns a [`HostError`] if the host does not serve the request: a run
    /// that is neither a compile-time block's nor a hook run, tokens that
    /// are not valid declarations for the site, and a duplicate are refused
    /// with [`Refusal::Rejected`], for which the host records why; a host
    /// that does not support the intrinsic refuses with
    /// [`Refusal::Internal`].
    fn inject(&self, tokens: TokenSequenceHandle, call: Option<Span>) -> Result<(), HostError>;

    /// Serves the evaluation of the token-sequence literal with splices
    /// `literal` (decision 0021 §5): a new token sequence with the literal's
    /// tokens and the values `values` of its splices, in order, in place of
    /// the splices.
    ///
    /// The interpreter calls it for the terminator
    /// [`TerminatorKind::Splice`](backseat_ir::TerminatorKind::Splice) with
    /// the reference to the literal that the host chose when it built the
    /// BIR, which it never looks into. Every call creates a new sequence
    /// with a handle of its own; creating it edits nothing.
    ///
    /// # Errors
    ///
    /// Returns a [`HostError`] if the host does not serve the request: a
    /// value that cannot be spliced, such as a negative `I32`, is refused
    /// with [`Refusal::Rejected`], for which the host records why; a host
    /// that does not support splicing refuses with [`Refusal::Internal`].
    fn splice(
        &self,
        literal: SpliceLiteral,
        values: &[Constant],
    ) -> Result<TokenSequenceHandle, HostError>;

    /// Serves the intrinsic `field_count` (decision 0021 §1): the number of
    /// fields of the type `ty` introduced so far, `0` for a type that is not
    /// a class.
    ///
    /// `call` is the span of the intrinsic terminator, as for
    /// [`inject`](Self::inject): a host that constructs the module of `ty`
    /// on demand labels the request with it (decision 0025 §14).
    ///
    /// # Errors
    ///
    /// Returns a [`HostError`] if the host does not serve the request. The
    /// default implementation is a host without reflection, which refuses
    /// with [`Refusal::Internal`] (decision 0015 §5).
    fn field_count(&self, ty: TypeHandle, call: Option<Span>) -> Result<i32, HostError> {
        let _ = (ty, call);
        Err(unsupported("field_count"))
    }

    /// Serves the intrinsic `FieldType` (decision 0021 §1): the fixed type
    /// of the field at `index` of the type `ty`; `call` is the span of the
    /// intrinsic terminator, as for [`field_count`](Self::field_count).
    ///
    /// # Errors
    ///
    /// Returns a [`HostError`] if the host does not serve the request: an
    /// index out of range is refused with [`Refusal::Rejected`], for which
    /// the host records why, and a field whose type has an error with
    /// [`Refusal::HasErrors`] (decision 0021 §2). The default implementation
    /// refuses with [`Refusal::Internal`].
    fn field_type(
        &self,
        ty: TypeHandle,
        index: i32,
        call: Option<Span>,
    ) -> Result<TypeHandle, HostError> {
        let _ = (ty, index, call);
        Err(unsupported("FieldType"))
    }

    /// Serves the intrinsic `field_name` (decision 0021 §1): a new token
    /// sequence that holds one identifier token, the name of the field at
    /// `index` of the type `ty`; `call` is the span of the intrinsic
    /// terminator, as for [`field_count`](Self::field_count).
    ///
    /// # Errors
    ///
    /// Returns a [`HostError`] if the host does not serve the request: an
    /// index out of range is refused with [`Refusal::Rejected`], for which
    /// the host records why. The default implementation refuses with
    /// [`Refusal::Internal`].
    fn field_name(
        &self,
        ty: TypeHandle,
        index: i32,
        call: Option<Span>,
    ) -> Result<TokenSequenceHandle, HostError> {
        let _ = (ty, index, call);
        Err(unsupported("field_name"))
    }

    /// Serves the step `step` of the creation of a type by the anonymous
    /// class expression `literal` (decision 0022 §3) with the type values
    /// `values` (see [`ClassStep`]), and returns the resulting type.
    ///
    /// The interpreter calls it for the terminator
    /// [`TerminatorKind::Class`](backseat_ir::TerminatorKind::Class) with the
    /// reference that the host chose when it built the BIR.
    ///
    /// # Errors
    ///
    /// Returns a [`HostError`] if the host does not serve the request: a
    /// creation that fails, such as a class that contains itself, is
    /// refused with [`Refusal::Rejected`], for which the host records why.
    /// The default implementation is a host without classes, which refuses
    /// with [`Refusal::Internal`].
    fn class(
        &self,
        literal: ClassLiteral,
        step: ClassStep,
        values: &[TypeHandle],
    ) -> Result<TypeHandle, HostError> {
        let _ = (literal, step, values);
        Err(Refusal::Internal("the host does not support class creation".to_owned()).into())
    }

    /// Serves a call of the memoized factory of `factory` with the
    /// arguments `args`, each a `Type` or an `I32`, by the memo intrinsic
    /// with the span `call` (decision 0022 §8): the type that the factory's
    /// memo table records for the arguments, which the host computes on a
    /// miss by evaluating the factory as a nested evaluation.
    ///
    /// # Errors
    ///
    /// Returns a [`HostError`] if the host does not serve the request: a
    /// failed miss, or a key whose failure is cached, is refused with
    /// [`Refusal::HasErrors`], and a call that re-enters a miss of the same
    /// key with [`Refusal::Rejected`], for which the host records why. The
    /// default implementation is a host without memoization, which refuses
    /// with [`Refusal::Internal`].
    fn memoize(
        &self,
        factory: FuncId,
        args: &[Value],
        call: Option<Span>,
    ) -> Result<TypeHandle, HostError> {
        let _ = (factory, args, call);
        Err(unsupported("Memoize"))
    }

    /// Looks up the static function `name` of the type `ty` for the
    /// terminator
    /// [`TerminatorKind::PathCall`](backseat_ir::TerminatorKind::PathCall),
    /// a dependent path call `T::name(…)` (decision 0029 §6–§8; decision
    /// 0010 §4, amended), and returns the callee's ID. `name_span` is the
    /// span of the name after `::` and `call` the span of the terminator,
    /// for the host's diagnostics and for labeling a request into another
    /// module (decision 0025 §14).
    ///
    /// The interpreter then requests the callee's BIR through
    /// [`function`](Self::function), as for a call, and checks the arguments
    /// against its parameters itself.
    ///
    /// # Errors
    ///
    /// Returns a [`HostError`] if the host does not serve the request: a
    /// type without a static function of that name is refused with
    /// [`Refusal::Rejected`], for which the host records the diagnostic
    /// (`E0059`, a static function that does not exist); a lookup that
    /// closes a cycle is refused with [`Refusal::Cycle`]; a canceled or
    /// abandoned request stops the evaluation as for other requests. The
    /// default implementation is a host without dependent paths, which
    /// refuses with [`Refusal::Internal`].
    fn static_function(
        &self,
        ty: TypeHandle,
        name: &str,
        name_span: Option<Span>,
        call: Option<Span>,
    ) -> Result<FuncId, HostError> {
        let _ = (ty, name, name_span, call);
        Err(Refusal::Internal(
            "the host does not support the lookup of static functions".to_owned(),
        )
        .into())
    }

    /// Serves the intrinsic `on_class_complete` (decision 0026 §3): records
    /// the function `handler` as a hook of the event "class complete" of the
    /// module of the compile-time block whose run this host serves, in the
    /// block's transaction. `call` is the span of the intrinsic terminator,
    /// the registration, which names the registration and its hook unit.
    ///
    /// # Errors
    ///
    /// Returns a [`HostError`] if the host does not serve the request: a
    /// handler that the module has registered already is refused with
    /// [`Refusal::Rejected`], for which the host records why. The default
    /// implementation is a host without hooks, which refuses with
    /// [`Refusal::Internal`].
    fn on_class_complete(&self, handler: FuncId, call: Option<Span>) -> Result<(), HostError> {
        let _ = (handler, call);
        Err(unsupported("on_class_complete"))
    }
}

/// The refusal of a host that does not support the intrinsic `name`
/// (decision 0015 §5).
fn unsupported(name: &str) -> HostError {
    Refusal::Internal(format!("the host does not support the intrinsic `{name}`")).into()
}

/// Why the host did not serve a request (decision 0010 §4, amended by
/// decision 0015 §8.1).
///
/// A refusal fails the evaluation with an error of the program or of the
/// compiler; a canceled or abandoned request stops it without a failure.
#[derive(Clone, PartialEq, Eq, Debug, thiserror::Error)]
pub enum HostError {
    /// The host refused the request; the evaluation fails with
    /// [`EvaluationErrorKind::Host`] and the refusal.
    ///
    /// [`EvaluationErrorKind::Host`]: crate::EvaluationErrorKind::Host
    #[error(transparent)]
    Refused(#[from] Refusal),
    /// The analysis was canceled while the host served the request, for
    /// example while it built the function (decision 0011 §3). The
    /// evaluation stops with [`Stopped::Canceled`], as if it had seen the
    /// cancellation flag itself.
    ///
    /// [`Stopped::Canceled`]: crate::Stopped::Canceled
    #[error("the analysis was canceled")]
    Canceled,
    /// The host abandoned the evaluation for a reason of its own, for
    /// example because sema defers it or stops it with a diagnostic of its
    /// own. The evaluation stops with [`Stopped::Abandoned`]; the host
    /// records why.
    ///
    /// [`Stopped::Abandoned`]: crate::Stopped::Abandoned
    #[error("the host abandoned the evaluation")]
    Abandoned,
}

/// A request the host refused: the evaluation fails with
/// [`EvaluationErrorKind::Host`] (decision 0015 §8.1).
///
/// [`EvaluationErrorKind::Host`]: crate::EvaluationErrorKind::Host
#[derive(Clone, PartialEq, Eq, Debug, thiserror::Error)]
pub enum Refusal {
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
    /// reports the error. A host that does not support an intrinsic refuses
    /// its request with this error (decision 0015 §5).
    #[error("{0}")]
    Internal(String),
    /// The request needs a capability that the execution policy does not
    /// grant (the capability gate, decision 0015 §4). The host performed
    /// nothing.
    #[error("the capability `{}` is not granted", format_capability(.0))]
    Denied(Capability),
    /// The host rejected the request, for example a failed intrinsic such
    /// as an injection it could not perform; it recorded why and reports it
    /// (decision 0014 §8, decision 0015 §4, decision 0016 §5, §6).
    #[error("the host rejected the request")]
    Rejected,
    /// The requested function is an extern function, which has no BIR and
    /// runs only in the native program (decision 0017-first-output-slice,
    /// §7). The interpreter treats it like every other refusal; only the
    /// host knows which functions are extern.
    #[error("the extern function {0} cannot be called at compile time")]
    Extern(FuncId),
}

/// Formats a capability as in diagnostics, e.g. `ReadEnv(PORT)`.
fn format_capability(capability: &Capability) -> String {
    match capability {
        Capability::ReadEnv(name) => format!("ReadEnv({name})"),
    }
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
            Refusal::HasErrors.to_string(),
            "the function or a function it depends on has errors"
        );
        let chain = vec![FuncId::new(0), FuncId::new(1), FuncId::new(0)];
        assert_eq!(
            Refusal::Cycle { chain }.to_string(),
            "compile-time evaluation depends on its own result (cycle: fn0 → fn1 → fn0)"
        );
        assert_eq!(Refusal::Internal("broken".to_owned()).to_string(), "broken");
        assert_eq!(
            Refusal::Denied(Capability::ReadEnv("PORT".to_owned())).to_string(),
            "the capability `ReadEnv(PORT)` is not granted"
        );
        assert_eq!(
            Refusal::Rejected.to_string(),
            "the host rejected the request"
        );
        assert_eq!(
            Refusal::Extern(FuncId::new(3)).to_string(),
            "the extern function fn3 cannot be called at compile time"
        );
        assert_eq!(
            HostError::from(Refusal::HasErrors),
            HostError::Refused(Refusal::HasErrors)
        );
        assert_eq!(
            HostError::Refused(Refusal::Internal("broken".to_owned())).to_string(),
            "broken"
        );
        assert_eq!(HostError::Canceled.to_string(), "the analysis was canceled");
        assert_eq!(
            HostError::Abandoned.to_string(),
            "the host abandoned the evaluation"
        );
    }
}
