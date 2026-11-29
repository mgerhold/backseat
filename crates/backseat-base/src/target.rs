//! Compiler-owned description of the compilation target.
//!
//! The target is the platform the compiled program runs on. It is distinct
//! from the host, the platform the compiler itself runs on: no value in this
//! module is derived from the host, neither from the configuration the
//! compiler was built for nor from host queries at run time. A [`Target`] is
//! always constructed explicitly, either
//! with a named constructor such as [`Target::x86_64_unknown_linux_gnu`] or by
//! parsing a target triple ([`Target::from_triple`] or [`str::parse`]).
//!
//! The description is independent of LLVM, so that native lowering and the
//! compile-time interpreter can use the same target facts; the LLVM backend
//! maps it to its own target configuration.
//!
//! # Initial minimal model
//!
//! This is the initial, minimal target model. It supports exactly one target,
//! `x86_64-unknown-linux-gnu`, and describes only:
//!
//! - the canonical target triple,
//! - the pointer size and pointer alignment in bytes,
//! - the byte order ([`Endianness`]).
//!
//! The following facts are intentionally missing and will be added when a
//! task needs them: type layouts (sizes and alignments of other types,
//! aggregate layout rules), the ABI, calling conventions and any additional
//! targets.
//!
//! # Example
//!
//! ```
//! use backseat_base::{Endianness, Target};
//!
//! let target: Target = "x86_64-unknown-linux-gnu".parse()?;
//! assert_eq!(target, Target::x86_64_unknown_linux_gnu());
//! assert_eq!(target.pointer_size(), 8);
//! assert_eq!(target.endianness(), Endianness::Little);
//! assert_eq!(target.to_string(), "x86_64-unknown-linux-gnu");
//!
//! assert!("aarch64-unknown-linux-gnu".parse::<Target>().is_err());
//! # Ok::<(), backseat_base::UnsupportedTargetError>(())
//! ```

use std::fmt;
use std::str::FromStr;

/// Canonical triple of the x86-64 Linux (GNU) target.
const X86_64_UNKNOWN_LINUX_GNU: &str = "x86_64-unknown-linux-gnu";

/// Byte order of multi-byte values on a target.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Endianness {
    /// The least significant byte is stored at the lowest address.
    Little,
    /// The most significant byte is stored at the lowest address.
    Big,
}

/// Explicit, compiler-owned description of a compilation target.
///
/// See the [module documentation](self) for which facts are described and
/// which are intentionally missing.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Target {
    /// Canonical target triple, e.g. `x86_64-unknown-linux-gnu`.
    triple: &'static str,
    /// Size of a pointer in bytes.
    pointer_size: u64,
    /// ABI alignment of a pointer in bytes.
    pointer_alignment: u64,
    /// Byte order of the target.
    endianness: Endianness,
}

impl Target {
    /// Canonical triples of all supported targets.
    pub const SUPPORTED_TRIPLES: &'static [&'static str] = &[X86_64_UNKNOWN_LINUX_GNU];

    /// The `x86_64-unknown-linux-gnu` target: 8-byte pointers with 8-byte
    /// alignment, little endian.
    #[must_use]
    pub const fn x86_64_unknown_linux_gnu() -> Self {
        Self {
            triple: X86_64_UNKNOWN_LINUX_GNU,
            pointer_size: 8,
            pointer_alignment: 8,
            endianness: Endianness::Little,
        }
    }

    /// Returns the supported target with the given canonical triple.
    ///
    /// The triple must match exactly; aliases and normalization (for example
    /// `x86_64-linux-gnu`) are not supported.
    ///
    /// # Errors
    ///
    /// Returns an [`UnsupportedTargetError`] if `triple` is not one of the
    /// [`SUPPORTED_TRIPLES`](Self::SUPPORTED_TRIPLES).
    pub fn from_triple(triple: &str) -> Result<Self, UnsupportedTargetError> {
        match triple {
            X86_64_UNKNOWN_LINUX_GNU => Ok(Self::x86_64_unknown_linux_gnu()),
            _ => Err(UnsupportedTargetError {
                triple: triple.to_owned(),
            }),
        }
    }

    /// The canonical target triple, e.g. `x86_64-unknown-linux-gnu`.
    #[must_use]
    pub const fn triple(&self) -> &'static str {
        self.triple
    }

    /// The size of a pointer in bytes.
    #[must_use]
    pub const fn pointer_size(&self) -> u64 {
        self.pointer_size
    }

    /// The ABI alignment of a pointer in bytes.
    #[must_use]
    pub const fn pointer_alignment(&self) -> u64 {
        self.pointer_alignment
    }

    /// The byte order of multi-byte values.
    #[must_use]
    pub const fn endianness(&self) -> Endianness {
        self.endianness
    }
}

/// Formats the target as its canonical triple.
impl fmt::Display for Target {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.triple)
    }
}

impl FromStr for Target {
    type Err = UnsupportedTargetError;

    /// Equivalent to [`Target::from_triple`].
    fn from_str(triple: &str) -> Result<Self, Self::Err> {
        Self::from_triple(triple)
    }
}

/// Error returned when parsing a target triple that is not supported.
#[derive(Clone, PartialEq, Eq, Debug, thiserror::Error)]
#[error(
    "unsupported target triple {triple:?}; supported target triples: {supported}",
    supported = Target::SUPPORTED_TRIPLES.join(", ")
)]
pub struct UnsupportedTargetError {
    /// The rejected triple, as given.
    triple: String,
}

impl UnsupportedTargetError {
    /// The rejected triple, exactly as given.
    #[must_use]
    pub fn triple(&self) -> &str {
        &self.triple
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn x86_64_linux_facts() {
        let target = Target::x86_64_unknown_linux_gnu();
        assert_eq!(target.triple(), "x86_64-unknown-linux-gnu");
        assert_eq!(target.pointer_size(), 8);
        assert_eq!(target.pointer_alignment(), 8);
        assert_eq!(target.endianness(), Endianness::Little);
    }

    #[test]
    fn display_yields_canonical_triple() {
        assert_eq!(
            Target::x86_64_unknown_linux_gnu().to_string(),
            "x86_64-unknown-linux-gnu"
        );
    }

    #[test]
    fn supported_triples_lists_x86_64_linux() {
        assert_eq!(Target::SUPPORTED_TRIPLES, ["x86_64-unknown-linux-gnu"]);
    }

    #[test]
    fn every_supported_triple_parses_to_itself() {
        for &triple in Target::SUPPORTED_TRIPLES {
            let target = Target::from_triple(triple).expect("supported triple");
            assert_eq!(target.triple(), triple);
            assert_eq!(target.to_string(), triple);
        }
    }

    #[test]
    fn parsing_x86_64_linux_succeeds() {
        let expected = Target::x86_64_unknown_linux_gnu();
        assert_eq!(
            Target::from_triple("x86_64-unknown-linux-gnu"),
            Ok(expected)
        );
        assert_eq!("x86_64-unknown-linux-gnu".parse::<Target>(), Ok(expected));
    }

    #[test]
    fn parsing_other_triple_fails_naming_supported_triples() {
        let error = "aarch64-unknown-linux-gnu"
            .parse::<Target>()
            .expect_err("aarch64 is not supported");
        assert_eq!(error.triple(), "aarch64-unknown-linux-gnu");
        assert_eq!(
            error.to_string(),
            "unsupported target triple \"aarch64-unknown-linux-gnu\"; \
             supported target triples: x86_64-unknown-linux-gnu"
        );
    }

    #[test]
    fn parsing_empty_string_fails() {
        let error = Target::from_triple("").expect_err("empty triple");
        assert_eq!(error.triple(), "");
        assert_eq!(
            error.to_string(),
            "unsupported target triple \"\"; supported target triples: x86_64-unknown-linux-gnu"
        );
    }

    #[test]
    fn parsing_is_exact() {
        for triple in [
            "x86_64-linux-gnu",
            "X86_64-UNKNOWN-LINUX-GNU",
            " x86_64-unknown-linux-gnu",
            "x86_64-unknown-linux-gnu ",
            "x86_64-unknown-linux-musl",
        ] {
            assert!(Target::from_triple(triple).is_err(), "{triple:?}");
        }
    }
}
