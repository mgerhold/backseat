//! LLVM backend of the Backseat compiler.
//!
//! This is the only crate that depends on LLVM bindings (Inkwell); LLVM-specific types must not
//! leak into the shared compiler interfaces. So far the crate provides:
//!
//! - the LLVM target machine for a compiler-owned target configuration
//!   ([`backseat_base::Target`]), modules configured with its target triple and data layout, and
//!   a consistency check between LLVM's data layout and the compiler's target facts (see
//!   [`TargetMachine`] and [`check_data_layout`]);
//! - running the LLVM verifier on a module ([`verify_module`]);
//! - reporting the linked LLVM version ([`linked_llvm_version`]).
//!
//! Lowering and object emission are not implemented yet.

mod target_machine;

use std::fmt;

use inkwell::module::Module;

pub use target_machine::{
    CPU, DataLayoutMismatchError, FEATURES, TargetMachine, TargetMachineError, check_data_layout,
};

/// The LLVM major version that this crate is built against, as decided in
/// `docs/decisions/0001-toolchain-versions.md` (Inkwell feature `llvm23-1-force-dynamic`).
pub const LLVM_MAJOR_VERSION: u32 = 23;

/// A version of LLVM, as reported by the linked LLVM library.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LlvmVersion {
    /// The major version.
    pub major: u32,
    /// The minor version.
    pub minor: u32,
    /// The patch version.
    pub patch: u32,
}

impl fmt::Display for LlvmVersion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)
    }
}

/// Returns the version of the LLVM library that is linked at runtime.
#[must_use]
pub fn linked_llvm_version() -> LlvmVersion {
    let (major, minor, patch) = inkwell::support::get_llvm_version();
    LlvmVersion {
        major,
        minor,
        patch,
    }
}

/// The LLVM verifier rejected a module.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("LLVM module verification failed: {message}")]
pub struct VerificationError {
    /// The diagnostic text produced by the LLVM verifier.
    message: String,
}

impl VerificationError {
    /// The diagnostic text produced by the LLVM verifier.
    #[must_use]
    pub fn message(&self) -> &str {
        &self.message
    }
}

/// Runs the LLVM verifier on `module`.
///
/// An invalid module is reported as an error value; the verifier does not abort the process.
///
/// # Errors
///
/// Returns a [`VerificationError`] with the verifier's diagnostic text if the module is invalid.
pub fn verify_module(module: &Module<'_>) -> Result<(), VerificationError> {
    module.verify().map_err(|message| VerificationError {
        message: message.to_string(),
    })
}
