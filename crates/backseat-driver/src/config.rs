//! Build configuration: the target, the linkers, the location of the musl C library, the output
//! path and the location of temporary files.

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};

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

/// The LLD linker used unless [`LLD_OVERRIDE_VARIABLE`] overrides it or an
/// [installation](Installation) bundles one (decision 0030-distributable-compiler, §5). It is
/// looked up on `PATH`.
pub const DEFAULT_LLD: &str = "ld.lld";

/// The environment variable that overrides [`DEFAULT_LLD`] and the bundled `ld.lld`.
///
/// Its value is a program name or path (decision 0023-portable-executables, §3; decision 0030,
/// §5). It is read only by [`Lld::from_environment`].
pub const LLD_OVERRIDE_VARIABLE: &str = "BACKSEAT_LLD";

/// The environment variable that names the directory with the musl C library.
///
/// The directory holds the C runtime objects and the static C library (`rcrt1.o`, `crti.o`,
/// `crtn.o`, `libc.a`; decision 0023-portable-executables, §3). It overrides the directory of
/// an [installation](Installation) and is read only by [`musl_dir_from_environment`].
pub const MUSL_DIR_VARIABLE: &str = "BACKSEAT_MUSL_DIR";

/// The installation directory of the compiler: the directory above the one that holds the
/// `backseat` binary (decision 0030-distributable-compiler, §4).
///
/// An installation may bundle the toolchain parts that a musl build needs:
///
/// ```text
/// <installation>/
/// ├── bin/backseat
/// └── lib/backseat/
///     ├── bin/ld.lld                          Installation::lld
///     └── x86_64-unknown-linux-musl/          Installation::musl_dir
///         ├── crti.o, crtn.o, libc.a, rcrt1.o
/// ```
///
/// Applications determine it at their edge with [`Installation::from_current_exe`] and pass it
/// to [`BuildOptions::from_environment`]; the lookups of [`Lld::lookup`] and [`musl_dir_lookup`]
/// use a bundled part only if it exists. Tests pass a fake installation with
/// [`Installation::new`].
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Installation {
    /// The installation directory.
    root: PathBuf,
}

impl Installation {
    /// The installation in the directory `root`.
    #[must_use]
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    /// The installation of the binary at `executable`: the parent of the binary's directory
    /// (`/opt/backseat/bin/backseat` → `/opt/backseat`), or `None` if `executable` has no
    /// such ancestor.
    #[must_use]
    pub fn from_executable(executable: &Path) -> Option<Self> {
        executable.parent()?.parent().map(Self::new)
    }

    /// The installation of the running binary, determined from [`std::env::current_exe`] with
    /// [`from_executable`](Self::from_executable), or `None` if `current_exe` fails. On Linux
    /// `current_exe` reads `/proc/self/exe`, which resolves symbolic links, so a link to the
    /// installed binary, e.g. in `~/.local/bin`, finds its installation.
    #[must_use]
    pub fn from_current_exe() -> Option<Self> {
        Self::from_executable(&std::env::current_exe().ok()?)
    }

    /// The installation directory.
    #[must_use]
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// The path of the bundled LLD linker: `<installation>/lib/backseat/bin/ld.lld`.
    #[must_use]
    pub fn lld(&self) -> PathBuf {
        self.root.join("lib/backseat/bin").join(DEFAULT_LLD)
    }

    /// The path of the bundled musl directory of `target`: `<installation>/lib/backseat/<target
    /// triple>`, e.g. `lib/backseat/x86_64-unknown-linux-musl`.
    #[must_use]
    pub fn musl_dir(&self, target: Target) -> PathBuf {
        self.root.join("lib/backseat").join(target.triple())
    }
}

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

    /// The linker selected by decision 0030 (§5) for the given value of the override variable
    /// [`LLD_OVERRIDE_VARIABLE`] and the given installation; the first step that applies wins:
    ///
    /// 1. the variable's value if it is set and not empty;
    /// 2. the installation's bundled [`Installation::lld`] if it is a file;
    /// 3. [`DEFAULT_LLD`] on `PATH`.
    ///
    /// Without an installation, step 2 is skipped.
    #[must_use]
    pub fn lookup(value: Option<OsString>, installation: Option<&Installation>) -> Self {
        if let Some(value) = value.filter(|value| !value.is_empty()) {
            return Self::new(value);
        }
        installation
            .map(Installation::lld)
            .filter(|bundled| bundled.is_file())
            .map_or_else(Self::default, Self::new)
    }

    /// The linker selected by the environment of this process and `installation`: the
    /// [lookup](Self::lookup) with the value of [`LLD_OVERRIDE_VARIABLE`] (`BACKSEAT_LLD`).
    #[must_use]
    pub fn from_environment(installation: Option<&Installation>) -> Self {
        Self::lookup(std::env::var_os(LLD_OVERRIDE_VARIABLE), installation)
    }

    /// The program name or path.
    #[must_use]
    pub fn program(&self) -> &OsStr {
        &self.program
    }
}

/// The default LLD linker is [`DEFAULT_LLD`] on `PATH`; it ignores the environment and any
/// installation.
impl Default for Lld {
    fn default() -> Self {
        Self::new(DEFAULT_LLD)
    }
}

/// The musl directory of `target` selected by decision 0030 (§5) for the given value of
/// [`MUSL_DIR_VARIABLE`] and the given installation; the first step that applies wins:
///
/// 1. the variable's value if it is set and not empty;
/// 2. the installation's bundled [`Installation::musl_dir`] if it is a directory;
/// 3. `None`: there is no search path for C runtime files, so a musl build fails with
///    [`DriverError::MuslDirNotSet`](crate::DriverError::MuslDirNotSet).
///
/// Without an installation, step 2 is skipped. The directory's contents are not checked
/// (decision 0023-portable-executables, §3): a missing file fails the link.
#[must_use]
pub fn musl_dir_lookup(
    value: Option<OsString>,
    installation: Option<&Installation>,
    target: Target,
) -> Option<PathBuf> {
    if let Some(value) = value.filter(|value| !value.is_empty()) {
        return Some(PathBuf::from(value));
    }
    installation
        .map(|installation| installation.musl_dir(target))
        .filter(|bundled| bundled.is_dir())
}

/// The musl directory of `target` selected by the environment of this process and
/// `installation`.
///
/// It is the [lookup](musl_dir_lookup) with the value of [`MUSL_DIR_VARIABLE`]
/// (`BACKSEAT_MUSL_DIR`). The fixture tests pass no installation, so they take the directory
/// from the variable alone (decision 0023-portable-executables, §7).
#[must_use]
pub fn musl_dir_from_environment(
    installation: Option<&Installation>,
    target: Target,
) -> Option<PathBuf> {
    musl_dir_lookup(std::env::var_os(MUSL_DIR_VARIABLE), installation, target)
}

/// The configuration of a build (see [`Compilation::build`](crate::Compilation::build)).
///
/// [`BuildOptions::default`] builds for [`DEFAULT_TARGET`] (`x86_64-unknown-linux-musl`) with
/// the default linkers `clang` and `ld.lld` and without a musl directory, writes the executable
/// to the default output path and puts temporary files under the system temporary directory. It
/// never reads the environment; [`BuildOptions::from_environment`] fills the linkers and the
/// musl directory from `BACKSEAT_LINKER`, `BACKSEAT_LLD` and `BACKSEAT_MUSL_DIR` and from the
/// compiler's [installation](Installation).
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
    /// The [default options](Self::default) for `target` with the linkers and the musl directory
    /// selected by the environment of this process and the compiler's `installation`
    /// (decision 0030-distributable-compiler, §5): [`LinkerDriver::from_environment`],
    /// [`Lld::from_environment`] and [`musl_dir_from_environment`]. Applications pass
    /// [`Installation::from_current_exe`].
    #[must_use]
    pub fn from_environment(target: Target, installation: Option<&Installation>) -> Self {
        Self {
            target,
            linker: LinkerDriver::from_environment(),
            lld: Lld::from_environment(installation),
            musl_dir: musl_dir_from_environment(installation, target),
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

    /// A fake installation in a temporary directory with `bin/`, the bundled
    /// `lib/backseat/bin/ld.lld` as a plain file and the musl directory
    /// `lib/backseat/x86_64-unknown-linux-musl/` (decision 0030-distributable-compiler, §10).
    fn fake_installation() -> (tempfile::TempDir, Installation) {
        let root = tempfile::tempdir().unwrap();
        std::fs::create_dir(root.path().join("bin")).unwrap();
        std::fs::create_dir_all(root.path().join("lib/backseat/bin")).unwrap();
        std::fs::write(root.path().join("lib/backseat/bin/ld.lld"), "").unwrap();
        std::fs::create_dir(root.path().join("lib/backseat/x86_64-unknown-linux-musl")).unwrap();
        let installation = Installation::new(root.path());
        (root, installation)
    }

    /// The musl target `x86_64-unknown-linux-musl`.
    const MUSL: Target = Target::x86_64_unknown_linux_musl();

    #[test]
    fn installation_has_the_layout_of_decision_0030() {
        let installation = Installation::new("/opt/backseat");
        assert_eq!(installation.root(), Path::new("/opt/backseat"));
        assert_eq!(
            installation.lld(),
            Path::new("/opt/backseat/lib/backseat/bin/ld.lld")
        );
        assert_eq!(
            installation.musl_dir(MUSL),
            Path::new("/opt/backseat/lib/backseat/x86_64-unknown-linux-musl")
        );
    }

    #[test]
    fn installation_is_the_parent_of_the_binary_directory() {
        assert_eq!(
            Installation::from_executable(Path::new("/opt/backseat/bin/backseat")),
            Some(Installation::new("/opt/backseat"))
        );
        assert_eq!(
            Installation::from_executable(Path::new("/bin/backseat")),
            Some(Installation::new("/"))
        );
        assert_eq!(Installation::from_executable(Path::new("/backseat")), None);
        assert_eq!(Installation::from_executable(Path::new("/")), None);
    }

    #[test]
    fn installation_of_the_running_binary_is_derived_from_current_exe() {
        let executable = std::env::current_exe().unwrap();
        assert_eq!(
            Installation::from_current_exe(),
            Installation::from_executable(&executable)
        );
    }

    #[test]
    fn lld_variable_wins_over_the_bundled_file() {
        let (_root, installation) = fake_installation();
        assert_eq!(
            Lld::lookup(Some("/usr/bin/ld.lld".into()), Some(&installation)),
            Lld::new("/usr/bin/ld.lld")
        );
        assert_eq!(
            Lld::lookup(Some("ld.lld-23".into()), Some(&installation)),
            Lld::new("ld.lld-23")
        );
    }

    #[test]
    fn empty_lld_variable_counts_as_unset() {
        let (_root, installation) = fake_installation();
        assert_eq!(
            Lld::lookup(Some(OsString::new()), Some(&installation)),
            Lld::lookup(None, Some(&installation))
        );
        assert_eq!(
            Lld::lookup(Some(OsString::new()), Some(&installation)),
            Lld::new(installation.lld())
        );
        assert_eq!(Lld::lookup(Some(OsString::new()), None), Lld::default());
    }

    #[test]
    fn bundled_lld_wins_over_path() {
        let (root, installation) = fake_installation();
        let lld = Lld::lookup(None, Some(&installation));
        assert_eq!(
            lld.program(),
            root.path().join("lib/backseat/bin/ld.lld").as_os_str()
        );
    }

    #[test]
    fn without_a_bundled_lld_the_one_on_path_is_used() {
        let (root, installation) = fake_installation();
        std::fs::remove_file(installation.lld()).unwrap();
        assert_eq!(Lld::lookup(None, Some(&installation)), Lld::default());
        // A directory in its place is not a file.
        std::fs::create_dir(installation.lld()).unwrap();
        assert_eq!(Lld::lookup(None, Some(&installation)), Lld::default());
        // An empty installation directory bundles nothing.
        let empty = Installation::new(root.path().join("bin"));
        assert_eq!(Lld::lookup(None, Some(&empty)), Lld::default());
    }

    #[test]
    fn without_an_installation_lld_skips_the_bundled_step() {
        assert_eq!(Lld::lookup(None, None), Lld::default());
        assert_eq!(Lld::lookup(None, None).program(), "ld.lld");
        assert_eq!(
            Lld::lookup(Some("/opt/llvm/bin/ld.lld".into()), None),
            Lld::new("/opt/llvm/bin/ld.lld")
        );
    }

    #[test]
    fn musl_variable_wins_over_the_bundled_directory() {
        let (_root, installation) = fake_installation();
        assert_eq!(
            musl_dir_lookup(Some("/opt/musl/lib".into()), Some(&installation), MUSL),
            Some(PathBuf::from("/opt/musl/lib"))
        );
    }

    #[test]
    fn empty_musl_variable_counts_as_unset() {
        let (_root, installation) = fake_installation();
        assert_eq!(
            musl_dir_lookup(Some(OsString::new()), Some(&installation), MUSL),
            Some(installation.musl_dir(MUSL))
        );
        assert_eq!(musl_dir_lookup(Some(OsString::new()), None, MUSL), None);
    }

    #[test]
    fn bundled_musl_directory_is_used_without_the_variable() {
        let (root, installation) = fake_installation();
        assert_eq!(
            musl_dir_lookup(None, Some(&installation), MUSL),
            Some(root.path().join("lib/backseat/x86_64-unknown-linux-musl"))
        );
    }

    #[test]
    fn without_a_bundled_musl_directory_there_is_none() {
        let (_root, installation) = fake_installation();
        std::fs::remove_dir(installation.musl_dir(MUSL)).unwrap();
        assert_eq!(musl_dir_lookup(None, Some(&installation), MUSL), None);
        // A file in its place is not a directory.
        std::fs::write(installation.musl_dir(MUSL), "").unwrap();
        assert_eq!(musl_dir_lookup(None, Some(&installation), MUSL), None);
        // The missing directory makes a musl build fail with `E0032` (a part of the toolchain
        // that linking needs is not configured) and the reinstall hint.
        let error = crate::DriverError::MuslDirNotSet { target: MUSL };
        assert_eq!(error.code().as_str(), "E0032");
        assert!(
            error.to_string().ends_with(", or reinstall backseat"),
            "{error}"
        );
    }

    #[test]
    fn without_an_installation_musl_skips_the_bundled_step() {
        assert_eq!(musl_dir_lookup(None, None, MUSL), None);
        assert_eq!(
            musl_dir_lookup(Some("/opt/musl/lib".into()), None, MUSL),
            Some(PathBuf::from("/opt/musl/lib"))
        );
    }

    #[test]
    fn bundled_musl_directory_is_named_by_the_target() {
        let (_root, installation) = fake_installation();
        let gnu = Target::x86_64_unknown_linux_gnu();
        assert_eq!(musl_dir_lookup(None, Some(&installation), gnu), None);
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
        let (_root, installation) = fake_installation();
        for target in [MUSL, Target::x86_64_unknown_linux_gnu()] {
            for installation in [None, Some(&installation)] {
                let options = BuildOptions::from_environment(target, installation);
                assert_eq!(options.target, target);
                assert_eq!(options.linker, LinkerDriver::from_environment());
                assert_eq!(options.lld, Lld::from_environment(installation));
                assert_eq!(
                    options.musl_dir,
                    musl_dir_from_environment(installation, target)
                );
                assert_eq!(options.output, None);
                assert_eq!(options.temp_root, None);
            }
        }
    }
}
