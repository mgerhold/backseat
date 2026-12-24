//! The `backseat` executable: the unified command-line interface of the Backseat toolchain.
//!
//! Commands:
//!
//! - `backseat check <FILE>` analyzes a source file and reports its diagnostics.
//! - `backseat build <FILE> [-o|--output <PATH>] [--target <TRIPLE>]` compiles and links a
//!   source file into a native executable (default output: the file name without `.bs`, in the
//!   working directory). It prints nothing on success except warnings. The target decides how
//!   it links (decision 0023-portable-executables): the default `x86_64-unknown-linux-musl`
//!   links a static executable with `ld.lld` (or the value of `BACKSEAT_LLD`) and the musl C
//!   library in `BACKSEAT_MUSL_DIR`; `x86_64-unknown-linux-gnu` links a dynamic executable
//!   with the linker driver `clang`, or the value of `BACKSEAT_LINKER` (decision
//!   0006-entry-point-and-linking). Empty variables count as unset.
//! - `backseat dump <tokens|cst|ast|bir|llvm-ir> <FILE> [--target <TRIPLE>]` (internal, for
//!   debugging) prints an intermediate representation of a source file to stdout; the LLVM IR
//!   is lowered for the target (default `x86_64-unknown-linux-musl`). `backseat dump bir
//!   --comptime <FILE>` also prints the compile-time evaluation units after the BIR;
//!   `--comptime` with another stage is a usage error.
//! - `backseat lsp [--stdio]` runs the language server over stdin and stdout; `--stdio` is
//!   accepted and ignored (decision 0007-lsp-library). It exits with status 0 after the client's
//!   `shutdown` and `exit`, and with status 1 otherwise.
//! - `backseat fmt <FILE>... [--check]` formats source files in place (decision
//!   0008-formatting-rules); with `--check`, it writes nothing and fails if a file would be
//!   reformatted. Files with syntax errors are partially formatted, and the errors are reported.
//!
//! Without a command, the help text is printed. Diagnostics and error messages go to stderr,
//! colored according to the global option `--color auto|always|never` (default `auto`: only if
//! stderr is a terminal and `NO_COLOR` is unset or empty).
//!
//! Exit statuses:
//!
//! - [`EXIT_SUCCESS`] (0): success, also with warnings, or help or version was printed.
//! - [`EXIT_FAILURE`] (1): the program has errors, or the input could not be read, the output
//!   could not be produced, linking failed or an internal compiler error occurred; for `fmt`,
//!   also: a file has syntax errors, or (with `--check`) a file would be reformatted.
//! - [`EXIT_USAGE`] (2): the command line was invalid (unknown command, unknown option, missing
//!   or unexpected argument); an error message is printed to stderr.

mod args;
mod codes;
mod color;
mod commands;
mod formatter;
mod lsp;

use std::ffi::OsString;
use std::process::ExitCode;

use clap::CommandFactory;

use crate::args::{Cli, Command};
use crate::commands::Outcome;

/// Exit status for a successful invocation, including printing help or version.
const EXIT_SUCCESS: u8 = 0;

/// Exit status for compile errors, I/O errors, linker failures and internal compiler errors.
const EXIT_FAILURE: u8 = 1;

/// Exit status for an invalid command line (the conventional usage-error status).
const EXIT_USAGE: u8 = 2;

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
    let cli = match Cli::try_parse_args(args) {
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

    let Some(command) = cli.command else {
        // No command was given: print the help text to stdout and succeed. (clap's
        // `arg_required_else_help` would print to stderr with a usage-error status instead.)
        let _ = Cli::command().print_help();
        return ExitCode::from(EXIT_SUCCESS);
    };

    let color = color::color_mode(cli.color);
    let mut stderr = std::io::stderr().lock();
    let outcome = match command {
        Command::Check(args) => commands::check(&args, color, &mut stderr),
        Command::Build(args) => commands::build(&args, color, &mut stderr),
        Command::Dump(args) => {
            commands::dump(&args, color, &mut std::io::stdout().lock(), &mut stderr)
        }
        Command::Lsp(_) => lsp::lsp(color, &mut stderr),
        Command::Fmt(args) => formatter::fmt(&args, color, &mut stderr),
    };
    ExitCode::from(match outcome {
        Outcome::Success => EXIT_SUCCESS,
        Outcome::Failure => EXIT_FAILURE,
    })
}
