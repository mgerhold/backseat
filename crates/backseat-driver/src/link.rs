//! Native linking. The target's C library selects the command (decision
//! 0023-portable-executables, §2):
//!
//! - musl: a static position-independent executable, linked by `ld.lld` directly with musl's
//!   C runtime objects and `libc.a` (decision 0023, §4);
//! - glibc: a dynamic executable, linked by Clang as the linker driver with LLD as the linker
//!   (decision 0006-entry-point-and-linking, §6 and §7).

use std::io;
use std::path::Path;
use std::process::Command;

use backseat_base::Libc;

use crate::config::BuildOptions;
use crate::error::DriverError;

/// The C runtime object of musl that starts a static position-independent executable: it
/// applies the executable's own relocations and then calls `main` through
/// `__libc_start_main`.
const MUSL_START_OBJECT: &str = "rcrt1.o";

/// The C runtime object of musl that begins the `.init` and `.fini` sections.
const MUSL_INIT_BEGIN_OBJECT: &str = "crti.o";

/// The C runtime object of musl that ends the `.init` and `.fini` sections.
const MUSL_INIT_END_OBJECT: &str = "crtn.o";

/// The static musl C library.
const MUSL_LIBRARY: &str = "libc.a";

/// Which kind of linker a link command runs; it selects the error for a missing program.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum LinkerKind {
    /// A C compiler driver such as `clang` ([`crate::LinkerDriver`]).
    Driver,
    /// The LLD linker `ld.lld` ([`crate::Lld`]).
    Lld,
}

/// The environment variable that the driver removes from the environment of the linker
/// process: the Nix `clang-wrapper` would otherwise add the `-rpath` of the dev shell from it,
/// so that executables get a `RUNPATH` naming the directory where the shell was started
/// (decision 0006, §7). The `ld.lld` of the dev shell is not wrapped and ignores it; it is
/// removed for `ld.lld` too, so that a wrapped `ld.lld` (the Nix `ld-wrapper`) adds nothing
/// either.
pub(crate) const REMOVED_LINKER_VARIABLE: &str = "NIX_LDFLAGS";

/// The command that links `object` into the executable `output` with `options`, and the kind of
/// linker it runs.
///
/// - For a musl target: `<lld> -static -pie --no-dynamic-linker -o <output> <musl>/rcrt1.o
///   <musl>/crti.o <object> <musl>/libc.a <musl>/crtn.o`, where `<musl>` is
///   [`BuildOptions::musl_dir`].
/// - For a glibc target: `<linker> --target=<triple> -fuse-ld=lld -pie -o <output> <object>`.
///
/// Both remove [`REMOVED_LINKER_VARIABLE`] from the inherited environment.
///
/// # Errors
///
/// [`DriverError::MuslDirNotSet`] for a musl target without a musl directory.
fn link_command(
    options: &BuildOptions,
    object: &Path,
    output: &Path,
) -> Result<(Command, LinkerKind), DriverError> {
    let target = options.target;
    let (mut command, kind) = match target.libc() {
        Libc::Musl => {
            let musl = options
                .musl_dir
                .as_deref()
                .ok_or(DriverError::MuslDirNotSet { target })?;
            let mut command = Command::new(options.lld.program());
            command
                .args(["-static", "-pie", "--no-dynamic-linker", "-o"])
                .arg(output)
                .arg(musl.join(MUSL_START_OBJECT))
                .arg(musl.join(MUSL_INIT_BEGIN_OBJECT))
                .arg(object)
                .arg(musl.join(MUSL_LIBRARY))
                .arg(musl.join(MUSL_INIT_END_OBJECT));
            (command, LinkerKind::Lld)
        }
        Libc::Glibc => {
            let mut command = Command::new(options.linker.program());
            command
                .arg(format!("--target={}", target.triple()))
                .args(["-fuse-ld=lld", "-pie", "-o"])
                .arg(output)
                .arg(object);
            (command, LinkerKind::Driver)
        }
    };
    command.env_remove(REMOVED_LINKER_VARIABLE);
    Ok((command, kind))
}

/// The command line of `command` for display: the program and its arguments separated by
/// spaces, with non-UTF-8 characters replaced.
fn display_command(command: &Command) -> String {
    std::iter::once(command.get_program())
        .chain(command.get_args())
        .map(|part| part.to_string_lossy())
        .collect::<Vec<_>>()
        .join(" ")
}

/// Links `object` into the executable `output` with the target and the linker settings of
/// `options` (see [`link_command`]).
///
/// The linker's standard output and standard error are captured; standard input is closed.
///
/// # Errors
///
/// - [`DriverError::MuslDirNotSet`] for a musl target without a musl directory.
/// - [`DriverError::LinkerNotFound`] if the linker driver of a glibc target does not exist, and
///   [`DriverError::LldNotFound`] if the LLD linker of a musl target does not exist.
/// - [`DriverError::LinkerSpawn`] if the linker driver of a glibc target cannot be started for
///   another reason, and [`DriverError::LldSpawn`] if the LLD linker of a musl target cannot.
/// - [`DriverError::LinkerFailed`] with the command, the exit status and the standard error
///   output if it does not exit successfully, e.g. because a file of the musl directory is
///   missing.
pub(crate) fn link(
    options: &BuildOptions,
    object: &Path,
    output: &Path,
) -> Result<(), DriverError> {
    let (mut command, kind) = link_command(options, object, output)?;
    let result = command.output().map_err(|source| {
        let program = command.get_program().to_owned();
        match (source.kind(), kind) {
            (io::ErrorKind::NotFound, LinkerKind::Driver) => {
                DriverError::LinkerNotFound { program }
            }
            (io::ErrorKind::NotFound, LinkerKind::Lld) => DriverError::LldNotFound { program },
            (_, LinkerKind::Driver) => DriverError::LinkerSpawn { program, source },
            (_, LinkerKind::Lld) => DriverError::LldSpawn { program, source },
        }
    })?;
    if result.status.success() {
        Ok(())
    } else {
        Err(DriverError::LinkerFailed {
            command: display_command(&command),
            status: result.status,
            stderr: String::from_utf8_lossy(&result.stderr).into_owned(),
        })
    }
}

#[cfg(test)]
mod tests {
    use std::ffi::OsStr;
    use std::path::PathBuf;

    use backseat_base::Target;

    use super::*;
    use crate::config::{LinkerDriver, Lld};

    /// The link command for `options` and fixed paths.
    fn command(options: &BuildOptions) -> (Command, LinkerKind) {
        link_command(
            options,
            Path::new("/tmp/backseat-x/answer.o"),
            Path::new("answer"),
        )
        .unwrap()
    }

    /// Options for `x86_64-unknown-linux-gnu` with the default linker driver.
    fn gnu_options() -> BuildOptions {
        BuildOptions {
            target: Target::x86_64_unknown_linux_gnu(),
            ..BuildOptions::default()
        }
    }

    /// Options for the default target `x86_64-unknown-linux-musl` with the musl directory
    /// `/musl/lib`.
    fn musl_options() -> BuildOptions {
        BuildOptions {
            musl_dir: Some(PathBuf::from("/musl/lib")),
            ..BuildOptions::default()
        }
    }

    #[test]
    fn command_follows_decision_0006() {
        let (command, kind) = command(&gnu_options());

        assert_eq!(kind, LinkerKind::Driver);
        assert_eq!(command.get_program(), "clang");
        let args: Vec<&OsStr> = command.get_args().collect();
        assert_eq!(
            args,
            [
                "--target=x86_64-unknown-linux-gnu",
                "-fuse-ld=lld",
                "-pie",
                "-o",
                "answer",
                "/tmp/backseat-x/answer.o",
            ]
        );
        assert_eq!(
            display_command(&command),
            "clang --target=x86_64-unknown-linux-gnu -fuse-ld=lld -pie -o answer /tmp/backseat-x/answer.o"
        );
    }

    #[test]
    fn musl_command_follows_decision_0023() {
        let (command, kind) = command(&musl_options());

        assert_eq!(kind, LinkerKind::Lld);
        assert_eq!(command.get_program(), "ld.lld");
        assert_eq!(
            display_command(&command),
            "ld.lld -static -pie --no-dynamic-linker -o answer /musl/lib/rcrt1.o \
             /musl/lib/crti.o /tmp/backseat-x/answer.o /musl/lib/libc.a /musl/lib/crtn.o"
        );
    }

    #[test]
    fn musl_command_with_an_installation_changes_only_the_paths() {
        // Decision 0030-distributable-compiler, §3: the bundled parts change only the program
        // path and the musl directory of the command line of decision 0023, §4.
        let installation = crate::Installation::new("/opt/backseat");
        let options = BuildOptions {
            lld: Lld::new(installation.lld()),
            musl_dir: Some(installation.musl_dir(Target::x86_64_unknown_linux_musl())),
            ..BuildOptions::default()
        };
        let (command, kind) = command(&options);

        assert_eq!(kind, LinkerKind::Lld);
        let musl = "/opt/backseat/lib/backseat/x86_64-unknown-linux-musl";
        assert_eq!(
            display_command(&command),
            format!(
                "/opt/backseat/lib/backseat/bin/ld.lld -static -pie --no-dynamic-linker -o answer \
                 {musl}/rcrt1.o {musl}/crti.o /tmp/backseat-x/answer.o {musl}/libc.a \
                 {musl}/crtn.o"
            )
        );
    }

    #[test]
    fn each_target_uses_only_its_own_linker() {
        let options = BuildOptions {
            linker: LinkerDriver::new("my-clang"),
            lld: Lld::new("my-ld.lld"),
            ..musl_options()
        };
        assert_eq!(command(&options).0.get_program(), "my-ld.lld");
        let options = BuildOptions {
            target: Target::x86_64_unknown_linux_gnu(),
            ..options
        };
        assert_eq!(command(&options).0.get_program(), "my-clang");
        // A glibc target needs no musl directory.
        let options = BuildOptions {
            musl_dir: None,
            ..options
        };
        assert_eq!(command(&options).0.get_program(), "my-clang");
    }

    #[test]
    fn musl_command_without_musl_dir_is_an_error() {
        let error = link_command(
            &BuildOptions::default(),
            Path::new("answer.o"),
            Path::new("answer"),
        )
        .unwrap_err();

        assert!(
            matches!(error, DriverError::MuslDirNotSet { target } if target == Target::x86_64_unknown_linux_musl()),
            "{error:?}"
        );
        assert_eq!(
            error.to_string(),
            "the target `x86_64-unknown-linux-musl` needs the musl C library; set \
             BACKSEAT_MUSL_DIR to the directory with its `rcrt1.o`, `crti.o`, `crtn.o` and \
             `libc.a`, or reinstall backseat"
        );
    }

    #[test]
    fn command_removes_only_nix_ldflags_from_environment() {
        for options in [gnu_options(), musl_options()] {
            let (command, _) = command(&options);

            let changes: Vec<(&OsStr, Option<&OsStr>)> = command.get_envs().collect();
            assert_eq!(changes, [(OsStr::new("NIX_LDFLAGS"), None)]);
            assert_eq!(command.get_current_dir(), None);
        }
    }
}
