//! Native linking with Clang as the linker driver and LLD as the linker
//! (decision 0006-entry-point-and-linking, §6 and §7).

use std::ffi::OsString;
use std::io;
use std::path::Path;
use std::process::Command;

use backseat_base::Target;

use crate::config::LinkerDriver;
use crate::error::DriverError;

/// The environment variable that the driver removes from the environment of the linker
/// process: the Nix `clang-wrapper` would otherwise add the `-rpath` of the dev shell from it,
/// so that executables get a `RUNPATH` naming the directory where the shell was started
/// (decision 0006, §7).
pub(crate) const REMOVED_LINKER_VARIABLE: &str = "NIX_LDFLAGS";

/// The command that links `object` into the executable `output` for `target`:
/// `<linker> --target=<triple> -fuse-ld=lld -pie -o <output> <object>`, with
/// [`REMOVED_LINKER_VARIABLE`] removed from the inherited environment.
pub(crate) fn link_command(
    linker: &LinkerDriver,
    target: Target,
    object: &Path,
    output: &Path,
) -> Command {
    let mut command = Command::new(linker.program());
    command
        .arg(format!("--target={}", target.triple()))
        .args(["-fuse-ld=lld", "-pie", "-o"])
        .arg(output)
        .arg(object)
        .env_remove(REMOVED_LINKER_VARIABLE);
    command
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

/// Links `object` into the executable `output` for `target` with `linker`.
///
/// The linker's standard output and standard error are captured; standard input is closed.
///
/// # Errors
///
/// - [`DriverError::LinkerNotFound`] if the linker driver does not exist.
/// - [`DriverError::LinkerSpawn`] if it cannot be started for another reason.
/// - [`DriverError::LinkerFailed`] with the command, the exit status and the standard error
///   output if it does not exit successfully.
pub(crate) fn link(
    linker: &LinkerDriver,
    target: Target,
    object: &Path,
    output: &Path,
) -> Result<(), DriverError> {
    let mut command = link_command(linker, target, object, output);
    let result = command.output().map_err(|source| {
        let program = OsString::from(linker.program());
        if source.kind() == io::ErrorKind::NotFound {
            DriverError::LinkerNotFound { program }
        } else {
            DriverError::LinkerSpawn { program, source }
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

    use super::*;

    /// The link command for the default linker driver and the given paths.
    fn command() -> Command {
        link_command(
            &LinkerDriver::default(),
            Target::x86_64_unknown_linux_gnu(),
            Path::new("/tmp/backseat-x/answer.o"),
            Path::new("answer"),
        )
    }

    #[test]
    fn command_follows_decision_0006() {
        let command = command();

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
    fn command_removes_only_nix_ldflags_from_environment() {
        let command = command();

        let changes: Vec<(&OsStr, Option<&OsStr>)> = command.get_envs().collect();
        assert_eq!(changes, [(OsStr::new("NIX_LDFLAGS"), None)]);
        assert_eq!(command.get_current_dir(), None);
    }
}
