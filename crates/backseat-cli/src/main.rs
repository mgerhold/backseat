//! The `backseat` executable: the unified command-line interface of the Backseat toolchain.
//!
//! No commands exist yet. The executable prints its help text when invoked without arguments,
//! supports `--help` and `--version`, and rejects every other invocation as a usage error.
//!
//! Exit statuses:
//!
//! - [`EXIT_SUCCESS`] (0): help or version was printed.
//! - [`EXIT_USAGE`] (2): the command line was invalid (unknown command, unknown option or
//!   unexpected argument); an error message is printed to stderr.

use std::ffi::OsString;
use std::process::ExitCode;

use clap::{CommandFactory, Parser};

/// Exit status for a successful invocation, including printing help or version.
const EXIT_SUCCESS: u8 = 0;

/// Exit status for an invalid command line (the conventional usage-error status).
const EXIT_USAGE: u8 = 2;

/// The `backseat` command line.
///
/// Subcommands are added later as a `#[command(subcommand)] command: Option<Command>` field;
/// [`run`] then dispatches on it and keeps printing help when no command is given.
#[derive(Debug, Parser)]
#[command(
    name = "backseat",
    version,
    about = "The Backseat toolchain",
    long_about = None,
    after_help = "Exit status:\n  0  success, including printing help or version\n  2  invalid command line (usage error)"
)]
struct Cli {}

fn main() -> ExitCode {
    run(std::env::args_os())
}

/// Parses `args` (including the program name as the first element), performs the requested
/// action and returns the process exit status.
fn run<I, T>(args: I) -> ExitCode
where
    I: IntoIterator<Item = T>,
    T: Into<OsString> + Clone,
{
    let Cli {} = match Cli::try_parse_from(args) {
        Ok(cli) => cli,
        Err(error) => {
            // Help and version requests are reported as "errors" that print to stdout.
            let status = if error.use_stderr() {
                EXIT_USAGE
            } else {
                EXIT_SUCCESS
            };
            // A failure to write (e.g. a closed pipe) must not turn into a panic.
            let _ = error.print();
            return ExitCode::from(status);
        }
    };

    // No command was given: print the help text to stdout and succeed. (clap's
    // `arg_required_else_help` would print to stderr with a usage-error status instead.)
    let _ = Cli::command().print_help();
    ExitCode::from(EXIT_SUCCESS)
}

#[cfg(test)]
mod tests {
    use super::Cli;
    use clap::CommandFactory;

    #[test]
    fn command_definition_is_valid() {
        Cli::command().debug_assert();
    }
}
