//! Build configuration: the target, the linkers, the location of the musl C library, the output
//! path and the location of temporary files.

use std::ffi::{OsStr, OsString};
use std::path::PathBuf;

use backseat_base::Target;

/// The target of a build when none is given: `x86_64-unknown-linux-musl`.
///
/// Its executables are static and run on any x86-64 Linux system (decision
/// 0023-portable-executables, §1). It is a fixed value, never derived from the host.
pub const DEFAULT_TARGET: Target = Target::x86_64_unknown_linux_musl();

/// The program used as the linker driver unless [`LINKER_OVERRIDE_VARIABLE`] overrides it
/// (decision 0006-entry-point-and-linking, §7). It is looked up on `PATH`.
pub const DEFAULT_LINKER_DRIVER: &str = "clang";

/// The environment variable that overrides [`DEFAULT_LINKER_DRIVER`] with a program name or
/// path (decision 0006-entry-point-and-linking, §7). It is read only by
/// [`LinkerDriver::from_environment`].
pub const LINKER_OVERRIDE_VARIABLE: &str = "BACKSEAT_LINKER";

/// The program that links object files into an executable for a target with glibc
/// (`x86_64-unknown-linux-gnu`).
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

/// The LLD linker used unless [`LLD_OVERRIDE_VARIABLE`] overrides it (decision
/// 0023-portable-executables, §3). It is looked up on `PATH`.
pub const DEFAULT_LLD: &str = "ld.lld";

/// The environment variable that overrides [`DEFAULT_LLD`] with a program name or path (decision
/// 0023-portable-executables, §3). It is read only by [`Lld::from_environment`].
pub const LLD_OVERRIDE_VARIABLE: &str = "BACKSEAT_LLD";

/// The environment variable that names the directory with the musl C library.
///
/// The directory holds the C runtime objects and the static C library (`rcrt1.o`, `crti.o`,
/// `crtn.o`, `libc.a`; decision 0023-portable-executables, §3). It is read only by
/// [`musl_dir_from_environment`].
pub const MUSL_DIR_VARIABLE: &str = "BACKSEAT_MUSL_DIR";

/// The LLD linker (`ld.lld`), which links object files into a static executable for a target
/// with musl (`x86_64-unknown-linux-musl`) without a C compiler driver.
///
/// It is invoked as `<program> -static -pie --no-dynamic-linker -o <output> <musl>/rcrt1.o
/// <musl>/crti.o <object> <musl>/libc.a <musl>/crtn.o`, where `<musl>` is
/// [`BuildOptions::musl_dir`]. Like [`LinkerDriver`], it is an explicit configuration value:
/// a program name without a `/` is looked up on `PATH`, anything else is used as a path, and
/// applications obtain it with [`Lld::from_environment`].
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Lld {
    /// The program name or path.
    program: OsString,
}

impl Lld {
    /// The LLD linker `program` (a program name looked up on `PATH`, or a path).
    #[must_use]
    pub fn new(program: impl Into<OsString>) -> Self {
        Self {
            program: program.into(),
        }
    }

    /// The linker selected by decision 0023 (§3) for the given value of the override variable
    /// [`LLD_OVERRIDE_VARIABLE`]: the override if it is set and not empty, otherwise
    /// [`DEFAULT_LLD`].
    #[must_use]
    pub fn from_override(value: Option<OsString>) -> Self {
        value
            .filter(|value| !value.is_empty())
            .map_or_else(Self::default, Self::new)
    }

    /// The linker selected by the environment of this process: the value of
    /// [`LLD_OVERRIDE_VARIABLE`] (`BACKSEAT_LLD`) if it is set and not empty, otherwise
    /// [`DEFAULT_LLD`] (`ld.lld`). See [`from_override`](Self::from_override).
    #[must_use]
    pub fn from_environment() -> Self {
        Self::from_override(std::env::var_os(LLD_OVERRIDE_VARIABLE))
    }

    /// The program name or path.
    #[must_use]
    pub fn program(&self) -> &OsStr {
        &self.program
    }
}

/// The default LLD linker is [`DEFAULT_LLD`]; it ignores the environment.
impl Default for Lld {
    fn default() -> Self {
        Self::new(DEFAULT_LLD)
    }
}

/// The musl directory selected by decision 0023 (§3) for the given value of
/// [`MUSL_DIR_VARIABLE`]: the value if it is set and not empty, otherwise `None`.
#[must_use]
pub fn musl_dir_from_override(value: Option<OsString>) -> Option<PathBuf> {
    value.filter(|value| !value.is_empty()).map(PathBuf::from)
}

/// The musl directory selected by the environment of this process: the value of
/// [`MUSL_DIR_VARIABLE`] (`BACKSEAT_MUSL_DIR`) if it is set and not empty, otherwise `None`. See
/// [`musl_dir_from_override`].
#[must_use]
pub fn musl_dir_from_environment() -> Option<PathBuf> {
    musl_dir_from_override(std::env::var_os(MUSL_DIR_VARIABLE))
}

/// The configuration of a build (see [`Compilation::build`](crate::Compilation::build)).
///
/// [`BuildOptions::default`] builds for [`DEFAULT_TARGET`] (`x86_64-unknown-linux-musl`) with
/// the default linkers `clang` and `ld.lld` and without a musl directory, writes the executable
/// to the default output path and puts temporary files under the system temporary directory. It
/// never reads the environment; [`BuildOptions::from_environment`] fills the linkers and the
/// musl directory from `BACKSEAT_LINKER`, `BACKSEAT_LLD` and `BACKSEAT_MUSL_DIR`.
///
/// Which of the linker settings a build uses depends on the target's C library
/// ([`backseat_base::Libc`]): a musl target needs [`lld`](Self::lld) and
/// [`musl_dir`](Self::musl_dir), a glibc target [`linker`](Self::linker).
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct BuildOptions {
    /// The compilation target. It is always explicit and never detected from the host.
    pub target: Target,
    /// The C compiler driver that links the object file into a dynamic executable for a glibc
    /// target.
    pub linker: LinkerDriver,
    /// The LLD linker that links the object file into a static executable for a musl target.
    pub lld: Lld,
    /// The directory with musl's `rcrt1.o`, `crti.o`, `crtn.o` and `libc.a`, needed for a musl
    /// target. `None` makes such a build fail with
    /// [`DriverError::MuslDirNotSet`](crate::DriverError::MuslDirNotSet).
    pub musl_dir: Option<PathBuf>,
    /// The path of the executable, relative to the current working directory. `None` selects
    /// the default: the source file's name without its extension, in the current working
    /// directory (`examples/answer.bs` → `answer`; decision 0006-entry-point-and-linking, §8).
    pub output: Option<PathBuf>,
    /// The directory in which the temporary directory for the object file is created. `None`
    /// selects the system temporary directory ([`std::env::temp_dir`], which honors `TMPDIR`),
    /// as decision 0006 (§8) requires; other values are meant for tests.
    pub temp_root: Option<PathBuf>,
}

impl BuildOptions {
    /// The [default options](Self::default) with the linkers and the musl directory selected by
    /// the environment of this process: [`LinkerDriver::from_environment`],
    /// [`Lld::from_environment`] and [`musl_dir_from_environment`].
    #[must_use]
    pub fn from_environment() -> Self {
        Self {
            linker: LinkerDriver::from_environment(),
            lld: Lld::from_environment(),
            musl_dir: musl_dir_from_environment(),
            ..Self::default()
        }
    }
}

impl Default for BuildOptions {
    fn default() -> Self {
        Self {
            target: DEFAULT_TARGET,
            linker: LinkerDriver::default(),
            lld: Lld::default(),
            musl_dir: None,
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
    fn default_lld_is_ld_lld() {
        assert_eq!(Lld::default().program(), "ld.lld");
    }

    #[test]
    fn override_replaces_default_lld() {
        assert_eq!(
            Lld::from_override(Some("/opt/llvm/bin/ld.lld".into())).program(),
            "/opt/llvm/bin/ld.lld"
        );
        assert_eq!(Lld::from_override(None), Lld::default());
        assert_eq!(Lld::from_override(Some(OsString::new())), Lld::default());
    }

    #[test]
    fn unset_or_empty_musl_dir_is_none() {
        assert_eq!(musl_dir_from_override(None), None);
        assert_eq!(musl_dir_from_override(Some(OsString::new())), None);
        assert_eq!(
            musl_dir_from_override(Some("/opt/musl/lib".into())),
            Some(PathBuf::from("/opt/musl/lib"))
        );
    }

    #[test]
    fn default_target_is_musl() {
        assert_eq!(DEFAULT_TARGET, Target::x86_64_unknown_linux_musl());
    }

    #[test]
    fn default_options_use_explicit_target_and_default_linkers() {
        let options = BuildOptions::default();
        assert_eq!(options.target, Target::x86_64_unknown_linux_musl());
        assert_eq!(options.linker, LinkerDriver::default());
        assert_eq!(options.lld, Lld::default());
        assert_eq!(options.musl_dir, None);
        assert_eq!(options.output, None);
        assert_eq!(options.temp_root, None);
    }

    #[test]
    fn options_from_environment_keep_the_other_defaults() {
        let options = BuildOptions::from_environment();
        assert_eq!(options.target, DEFAULT_TARGET);
        assert_eq!(options.linker, LinkerDriver::from_environment());
        assert_eq!(options.lld, Lld::from_environment());
        assert_eq!(options.musl_dir, musl_dir_from_environment());
        assert_eq!(options.output, None);
        assert_eq!(options.temp_root, None);
    }
}
