//! Emission of object files from verified LLVM modules.
//!
//! The settings follow `docs/decisions/0006-entry-point-and-linking.md` (§5): the object is
//! emitted by the module's [`TargetMachine`](crate::TargetMachine) to a memory buffer, and
//! writing it to a file writes exactly these bytes.

use std::io;
use std::path::{Path, PathBuf};

use crate::LlvmModule;

/// Emitting or writing an object file failed.
#[derive(Debug, thiserror::Error)]
pub enum ObjectEmissionError {
    /// LLVM failed to emit the object code. This indicates a compiler bug, because the module
    /// has passed the LLVM verifier.
    #[error("LLVM failed to emit the object file: {message}")]
    Emission {
        /// The error message reported by LLVM.
        message: String,
    },
    /// The emitted object could not be written to a file.
    #[error("cannot write the object file {}: {source}", path.display())]
    Write {
        /// The path of the object file.
        path: PathBuf,
        /// The underlying I/O error.
        source: io::Error,
    },
}

impl LlvmModule<'_> {
    /// Emits the module as a relocatable object file for its target and returns the bytes.
    ///
    /// For `x86_64-unknown-linux-gnu`, the result is an x86-64 ELF relocatable object
    /// (`ET_REL`), generated for the generic `x86-64` CPU with position-independent code, the
    /// default code model and no optimization (decision 0006, §5). The bytes are deterministic
    /// for the same program, target and module name, and they do not depend on the host.
    ///
    /// # Errors
    ///
    /// Returns [`ObjectEmissionError::Emission`] if LLVM fails to emit the object.
    pub fn object_code(&self) -> Result<Vec<u8>, ObjectEmissionError> {
        self.machine.emit_object(&self.module)
    }

    /// Emits the module as a relocatable object file (see [`object_code`](Self::object_code))
    /// and writes it to `path`, replacing an existing file.
    ///
    /// The object is first emitted to memory, so a failed emission leaves `path` untouched.
    ///
    /// # Errors
    ///
    /// Returns [`ObjectEmissionError::Emission`] if LLVM fails to emit the object, or
    /// [`ObjectEmissionError::Write`] if the file cannot be written.
    pub fn write_object(&self, path: &Path) -> Result<(), ObjectEmissionError> {
        let bytes = self.object_code()?;
        std::fs::write(path, bytes).map_err(|source| ObjectEmissionError::Write {
            path: path.to_owned(),
            source,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn emission_error_includes_llvm_message() {
        let error = ObjectEmissionError::Emission {
            message: "TargetMachine can't emit a file of this type".to_owned(),
        };

        assert_eq!(
            error.to_string(),
            "LLVM failed to emit the object file: TargetMachine can't emit a file of this type"
        );
    }
}
