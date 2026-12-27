//! The `backseat` executable: the unified command-line interface of the Backseat toolchain.
//!
//! Commands:
//!
//! - `backseat check [PATH]` analyzes a source file or a project and reports its diagnostics.
//! - `backseat build [PATH] [-o|--output <PATH>] [--target <TRIPLE>]` compiles and links a
//!   source file or a project into a native executable (default output:
//!   `<project directory>/build/<name>` for a project, creating `build/`, and the file name
//!   without `.bs` next to the source file for a single file; `-o` is relative to the working
//!   directory). It prints nothing on success except warnings. The target decides how
//!   it links (decision 0023-portable-executables): the default `x86_64-unknown-linux-musl`
//!   links a static executable with `ld.lld` (or the value of `BACKSEAT_LLD`) and the musl C
//!   library in `BACKSEAT_MUSL_DIR`; `x86_64-unknown-linux-gnu` links a dynamic executable
//!   with the linker driver `clang`, or the value of `BACKSEAT_LINKER` (decision
//!   0006-entry-point-and-linking). Empty variables count as unset.
//! - `backseat run [PATH] [-o|--output <PATH>] [--target <TRIPLE>] [-- <ARGUMENTS>...]` builds
//!   exactly like `build`, with the same options and output paths, and then runs the executable
//!   with the arguments after `--`, in the working directory and the environment of `backseat`
//!   and with its standard streams (decision 0028-ide-semantic-services, §14). It prints nothing
//!   of its own on success and exits with the program's status. A failed build runs nothing.
//! - `backseat dump <tokens|cst|ast|bir|llvm-ir> [PATH] [--target <TRIPLE>]` (internal, for
//!   debugging) prints an intermediate representation of a source file or a project to stdout;
//!   the LLVM IR is lowered for the target (default `x86_64-unknown-linux-musl`). `backseat dump
//!   bir --comptime [PATH]` also prints the compile-time evaluation units after the BIR;
//!   `--comptime` with another stage is a usage error. For a project, `tokens` and `cst` print
//!   `project.bs` under `// project file (project.bs)` and then every module under
//!   `// module shapes (src/shapes.bs)`; `ast` prints the modules with their headings.
//! - `backseat lsp [--stdio]` runs the language server over stdin and stdout; `--stdio` is
//!   accepted and ignored (decision 0007-lsp-library). It exits with status 0 after the client's
//!   `shutdown` and `exit`, and with status 1 otherwise.
//! - `backseat fmt [PATH]... [--check]` formats source files and projects in place (decision
//!   0008-formatting-rules); a directory or a `project.bs` formats `project.bs` and every
//!   module of the project, and without a path the project in the current directory. With
//!   `--check`, it writes nothing and fails if a file would be reformatted. Files with syntax
//!   errors are partially formatted, and the errors are reported.
//!
//! `PATH` selects the mode by its kind (decision 0025-modules-imports-and-the-scheduler, §2): a
//! `.bs` file other than `project.bs` is a single file, a directory or a `project.bs` a project
//! (a directory with `project.bs` and its modules in `src/`), and without a path the current
//! directory must hold `project.bs`; parent directories are never searched.
//!
//! Without a command, the help text is printed. Diagnostics and error messages go to stderr,
//! colored according to the global option `--color auto|always|never` (default `auto`: only if
//! stderr is a terminal and `NO_COLOR` is unset or empty).
//!
//! Every build allocates with mimalloc ([`ALLOCATOR`]), which also replaces the C library's
//! `malloc` for LLVM (decision 0030-distributable-compiler, §2).
//!
//! Exit statuses:
//!
//! - [`EXIT_SUCCESS`] (0): success, also with warnings, or help or version was printed.
//! - [`EXIT_FAILURE`] (1): the program has errors, or the input could not be read, the output
//!   could not be produced, linking failed or an internal compiler error occurred; for `fmt`,
//!   also: a file has syntax errors, or (with `--check`) a file would be reformatted; for `run`,
//!   also: the built program cannot be started (`E0075`).
//! - [`EXIT_USAGE`] (2): the command line was invalid (unknown command, unknown option, missing
//!   or unexpected argument); an error message is printed to stderr.
//!
//! `run` exits with the status of the program once it ran, or with 128 plus the signal's number
//! if a signal ended it; before that, with the statuses above.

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

/// The memory allocator of the compiler: mimalloc, in every build (decision 0030 §2).
///
/// The static release build with musl's `malloc` was many times slower than the dev build on
/// the benchmark of decision 0030 (allocation-heavy compile-time evaluation). With the crate's
/// `override` feature, mimalloc also replaces `malloc`, `free` and the other functions of the C
/// library, so that LLVM's C and C++ code allocates with it too.
#[global_allocator]
static ALLOCATOR: mimalloc::MiMalloc = mimalloc::MiMalloc;

/// Exit status for a successful invocation, including printing help or version.
const EXIT_SUCCESS: u8 = 0;

/// Exit status for compile errors, I/O errors, linker failures, internal compiler errors and
/// built programs that `run` cannot start.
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
        Command::Run(args) => commands::run(&args, color, &mut stderr),
        Command::Dump(args) => {
            commands::dump(&args, color, &mut std::io::stdout().lock(), &mut stderr)
        }
        Command::Lsp(_) => lsp::lsp(color, &mut stderr),
        Command::Fmt(args) => formatter::fmt(&args, color, &mut stderr),
    };
    ExitCode::from(match outcome {
        Outcome::Success => EXIT_SUCCESS,
        Outcome::Failure => EXIT_FAILURE,
        Outcome::Program(status) => status,
    })
}

#[cfg(test)]
#[expect(
    unsafe_code,
    reason = "the tests call the C allocation functions and mimalloc's heap check directly"
)]
mod tests {
    use std::ffi::c_void;

    // The C allocation functions, which mimalloc's `override` feature defines, and mimalloc's
    // own test whether a pointer belongs to its heap.
    unsafe extern "C" {
        fn malloc(size: usize) -> *mut c_void;
        fn free(pointer: *mut c_void);
        fn mi_is_in_heap_region(pointer: *const c_void) -> bool;
    }

    #[test]
    fn rust_allocations_come_from_mimalloc() {
        let boxed = Box::new([0_u8; 64]);
        let pointer = std::ptr::from_ref(&*boxed).cast::<c_void>();
        // SAFETY: `mi_is_in_heap_region` only compares the address with mimalloc's regions.
        assert!(unsafe { mi_is_in_heap_region(pointer) });
    }

    /// LLVM allocates through the C library's `malloc` and C++'s `operator new`, which calls it;
    /// both must reach mimalloc (decision 0030 §2).
    #[test]
    fn c_allocations_come_from_mimalloc() {
        // SAFETY: `malloc` has no preconditions.
        let pointer = unsafe { malloc(64) };
        assert!(!pointer.is_null());
        // SAFETY: `mi_is_in_heap_region` only compares the address with mimalloc's regions.
        assert!(unsafe { mi_is_in_heap_region(pointer) });
        // SAFETY: `pointer` came from `malloc` and is freed once.
        unsafe { free(pointer) };
    }
}
