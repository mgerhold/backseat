//! Build configuration: the target, the linker driver, the output path and the location of
//! temporary files.

use std::ffi::{OsStr, OsString};
use std::path::PathBuf;

use backseat_base::Target;

/// The program used as the linker driver unless [`LINKER_OVERRIDE_VARIABLE`] overrides it
/// (decision 0006-entry-point-and-linking, §7). It is looked up on `PATH`.
pub const DEFAULT_LINKER_DRIVER: &str = "clang";

/// The environment variable that overrides [`DEFAULT_LINKER_DRIVER`] with a program name or
/// path (decision 0006-entry-point-and-linking, §7). It is read only by
/// [`LinkerDriver::from_environment`].
pub const LINKER_OVERRIDE_VARIABLE: &str = "BACKSEAT_LINKER";

/// The program that links object files into an executable.
///
/// It is a C compiler driver compatible with Clang's command line, which is invoked as
/// `<program> --target=<triple> -fuse-ld=lld -pie -o <output> <object>`.
///
/// A program name without a `/` is looked up on `PATH`; anything else is used as a path,
/// relative to the current working directory. The linker driver is an explicit configuration
/// value: the driver never reads the environment on its own, so tests can point it at a missing
/// program. Applications that follow decision 0006 (§7) obtain it with
/// [`LinkerDriver::from_environment`].
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct LinkerDriver {
    /// The program name or path.
    program: OsString,
}

impl LinkerDriver {
    /// A linker driver that runs `program` (a program name looked up on `PATH`, or a path).
    #[must_use]
    pub fn new(program: impl Into<OsString>) -> Self {
        Self {
            program: program.into(),
        }
    }

    /// The linker driver selected by decision 0006 (§7) for the given value of the override
    /// variable [`LINKER_OVERRIDE_VARIABLE`]: the override if it is set and not empty, otherwise
    /// [`DEFAULT_LINKER_DRIVER`].
    #[must_use]
    pub fn from_override(value: Option<OsString>) -> Self {
        value
            .filter(|value| !value.is_empty())
            .map_or_else(Self::default, Self::new)
    }

    /// The linker driver selected by the environment of this process: the value of
    /// [`LINKER_OVERRIDE_VARIABLE`] (`BACKSEAT_LINKER`) if it is set and not empty, otherwise
    /// [`DEFAULT_LINKER_DRIVER`] (`clang`). See [`from_override`](Self::from_override).
    #[must_use]
    pub fn from_environment() -> Self {
        Self::from_override(std::env::var_os(LINKER_OVERRIDE_VARIABLE))
    }

    /// The program name or path.
    #[must_use]
    pub fn program(&self) -> &OsStr {
        &self.program
    }
}

/// The default linker driver is [`DEFAULT_LINKER_DRIVER`]; it ignores the environment.
impl Default for LinkerDriver {
    fn default() -> Self {
        Self::new(DEFAULT_LINKER_DRIVER)
    }
}

/// The configuration of a build (see [`Compilation::build`](crate::Compilation::build)).
///
/// [`BuildOptions::default`] builds for `x86_64-unknown-linux-gnu` with the default linker
/// driver `clang`, writes the executable to the default output path and puts temporary files
/// under the system temporary directory. It never reads `BACKSEAT_LINKER`.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct BuildOptions {
    /// The compilation target. It is always explicit and never detected from the host.
    pub target: Target,
    /// The program that links the object file into an executable.
    pub linker: LinkerDriver,
    /// The path of the executable, relative to the current working directory. `None` selects
    /// the default: the source file's name without its extension, in the current working
    /// directory (`examples/answer.bs` → `answer`; decision 0006-entry-point-and-linking, §8).
    pub output: Option<PathBuf>,
    /// The directory in which the temporary directory for the object file is created. `None`
    /// selects the system temporary directory ([`std::env::temp_dir`], which honors `TMPDIR`),
    /// as decision 0006 (§8) requires; other values are meant for tests.
    pub temp_root: Option<PathBuf>,
}

impl Default for BuildOptions {
    fn default() -> Self {
        Self {
            target: Target::x86_64_unknown_linux_gnu(),
            linker: LinkerDriver::default(),
            output: None,
            temp_root: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_linker_driver_is_clang() {
        assert_eq!(LinkerDriver::default().program(), "clang");
    }

    #[test]
    fn override_replaces_default_linker_driver() {
        assert_eq!(
            LinkerDriver::from_override(Some("/opt/llvm/bin/clang".into())).program(),
            "/opt/llvm/bin/clang"
        );
        assert_eq!(
            LinkerDriver::from_override(Some("clang-23".into())).program(),
            "clang-23"
        );
    }

    #[test]
    fn unset_or_empty_override_selects_default_linker_driver() {
        assert_eq!(LinkerDriver::from_override(None), LinkerDriver::default());
        assert_eq!(
            LinkerDriver::from_override(Some(OsString::new())),
            LinkerDriver::default()
        );
    }

    #[test]
    fn default_options_use_explicit_target_and_default_linker_driver() {
        let options = BuildOptions::default();
        assert_eq!(options.target, Target::x86_64_unknown_linux_gnu());
        assert_eq!(options.linker, LinkerDriver::default());
        assert_eq!(options.output, None);
        assert_eq!(options.temp_root, None);
    }
}
