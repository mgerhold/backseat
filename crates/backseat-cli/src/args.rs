//! The command-line syntax of `backseat`: the top-level options and one variant of [`Command`]
//! per subcommand.
//!
//! A new subcommand (e.g. `fmt` or `lsp`) is added as a variant of [`Command`] with its
//! own argument struct and dispatched in `main.rs`.

use std::ffi::OsString;
use std::path::PathBuf;

use backseat_base::Target;
use backseat_driver::DEFAULT_TARGET;
use clap::error::ErrorKind;
use clap::{Args, CommandFactory, Parser, Subcommand, ValueEnum};

/// The help section that documents the exit statuses, shown by `--help` of the executable and of
/// every subcommand.
const EXIT_STATUS_HELP: &str = "\
Exit status:
  0  success (warnings allowed), including printing help or version
  1  compile errors, I/O errors (e.g. an unreadable input file), linker failures, internal
     compiler errors, and for `run` a built program that cannot be started
  2  invalid command line (usage error)
Once the built program ran, `run` exits with its status (128 plus the signal's number if a
signal ended it).";

/// The `backseat` command line.
#[derive(Debug, Parser)]
#[command(
    name = "backseat",
    version,
    about = "The Backseat toolchain",
    long_about = None,
    after_help = EXIT_STATUS_HELP
)]
pub(crate) struct Cli {
    /// When to color diagnostics and errors on stderr: `auto` (only if stderr is a terminal and
    /// `NO_COLOR` is unset or empty, see <https://no-color.org>), `always` or `never`
    #[arg(
        long,
        value_enum,
        value_name = "WHEN",
        default_value_t = ColorChoice::Auto,
        hide_possible_values = true,
        global = true
    )]
    pub(crate) color: ColorChoice,

    /// The subcommand to run; without one, the help text is printed.
    #[command(subcommand)]
    pub(crate) command: Option<Command>,
}

impl Cli {
    /// Parses `args` (including the program name as the first element) like
    /// [`Parser::try_parse_from`], and also rejects `dump --comptime` with a stage other than
    /// `bir`, which clap cannot express, as a usage error of `backseat dump`.
    ///
    /// # Errors
    ///
    /// The [`clap::Error`] of an invalid command line, or of a help or version request.
    pub(crate) fn try_parse_args<I, T>(args: I) -> Result<Self, clap::Error>
    where
        I: IntoIterator<Item = T>,
        T: Into<OsString> + Clone,
    {
        let cli = Self::try_parse_from(args)?;
        if let Some(Command::Dump(dump)) = &cli.command
            && dump.comptime
            && dump.stage != DumpStage::Bir
        {
            let stage = dump
                .stage
                .to_possible_value()
                .map_or_else(String::new, |value| value.get_name().to_owned());
            let message =
                format!("the argument '--comptime' cannot be used with the stage '{stage}'");
            let mut command = Self::command();
            command.build();
            return Err(match command.find_subcommand_mut("dump") {
                Some(subcommand) => subcommand.error(ErrorKind::ArgumentConflict, message),
                None => command.error(ErrorKind::ArgumentConflict, message),
            });
        }
        Ok(cli)
    }
}

/// The subcommands of `backseat`.
#[derive(Debug, Subcommand)]
pub(crate) enum Command {
    /// Analyze a source file or a project and report its diagnostics, without generating code.
    #[command(after_help = EXIT_STATUS_HELP)]
    Check(CheckArgs),
    /// Compile and link a source file or a project into a native executable.
    ///
    /// The executable goes to `<project directory>/build/<name>` for a project and next to the
    /// source file, without `.bs`, for a single file, unless `-o` names another path. Prints
    /// nothing on success except warnings.
    #[command(after_help = EXIT_STATUS_HELP)]
    Build(BuildArgs),
    /// Build a source file or a project like `build` and run the executable.
    ///
    /// The executable is built with the options and to the output path of `build`. It runs with
    /// the arguments after `--`, in the working directory and the environment of `backseat` and
    /// with its standard streams; `run` prints nothing of its own on success and exits with the
    /// program's status. A failed build runs nothing.
    #[command(after_help = EXIT_STATUS_HELP)]
    Run(RunArgs),
    /// (internal) Print an intermediate representation of a source file or a project for
    /// debugging.
    ///
    /// The dump goes to stdout; its format is not a stable interface. Only the diagnostics of the
    /// stage are shown on stderr and decide the exit status: lexical for tokens, lexical and
    /// syntax for CST and AST, all for BIR and LLVM IR. Tokens, CST and AST are printed also for
    /// a program with errors (exit status 1); BIR and LLVM IR need a program without errors. With
    /// `--comptime`, the BIR is followed by the compile-time evaluation units. For a project,
    /// tokens and CST start with `project.bs`, and every module follows under a heading.
    #[command(after_help = EXIT_STATUS_HELP)]
    Dump(DumpArgs),
    /// Start the language server, which speaks the Language Server Protocol over stdin and
    /// stdout.
    ///
    /// Writes nothing but protocol messages to stdout.
    #[command(after_help = LSP_EXIT_STATUS_HELP)]
    Lsp(LspArgs),
    /// Format source files and projects in place (rules: decision record 0008).
    ///
    /// A directory or a `project.bs` formats `project.bs` and every module of the project;
    /// without a path, the project in the current directory. A file is rewritten only if its
    /// text changes. In a file with syntax errors, only the functions without errors are
    /// formatted; the errors are reported and the exit status is 1.
    #[command(after_help = EXIT_STATUS_HELP)]
    Fmt(FmtArgs),
}

/// The arguments of `backseat fmt`.
#[derive(Debug, Args)]
pub(crate) struct FmtArgs {
    /// The Backseat source files (extension `.bs`), project directories or `project.bs` files
    /// [default: the project in the current directory].
    #[arg(value_name = "PATH")]
    pub(crate) paths: Vec<PathBuf>,

    /// Write nothing; report every file that would be reformatted and exit with status 1 if
    /// there is one.
    #[arg(long)]
    pub(crate) check: bool,
}

/// The arguments of `backseat check`.
#[derive(Debug, Args)]
pub(crate) struct CheckArgs {
    /// A Backseat source file (extension `.bs`), a project directory or its `project.bs`
    /// [default: the project in the current directory]
    #[arg(value_name = "PATH")]
    pub(crate) path: Option<PathBuf>,
}

/// The arguments of `backseat build`.
#[derive(Debug, Args)]
pub(crate) struct BuildArgs {
    /// A Backseat source file (extension `.bs`), a project directory or its `project.bs`
    /// [default: the project in the current directory]
    #[arg(value_name = "PATH")]
    pub(crate) path: Option<PathBuf>,

    /// The path of the executable, relative to the working directory [default: the project's
    /// name in the directory `build` of the project, or the file name without `.bs` next to the
    /// source file].
    #[arg(short, long, value_name = "PATH")]
    pub(crate) output: Option<PathBuf>,

    /// The target triple: `x86_64-unknown-linux-musl` (a static executable that runs on any
    /// x86-64 Linux system; needs `ld.lld` and `BACKSEAT_MUSL_DIR`) or
    /// `x86_64-unknown-linux-gnu` (dynamically linked against the toolchain's glibc; needs
    /// `clang` and `ld.lld`)
    #[arg(long, value_name = "TRIPLE", default_value_t = DEFAULT_TARGET)]
    pub(crate) target: Target,
}

/// The arguments of `backseat run`: those of `backseat build` and the program's arguments.
#[derive(Debug, Args)]
pub(crate) struct RunArgs {
    /// The input, the output path and the target, as for `backseat build`.
    #[command(flatten)]
    pub(crate) build: BuildArgs,

    /// The arguments passed to the program.
    #[arg(last = true, value_name = "ARGUMENTS")]
    pub(crate) arguments: Vec<OsString>,
}

/// The arguments of `backseat dump`.
#[derive(Debug, Args)]
pub(crate) struct DumpArgs {
    /// The intermediate representation to print.
    #[arg(value_enum, value_name = "STAGE")]
    pub(crate) stage: DumpStage,

    /// A Backseat source file (extension `.bs`), a project directory or its `project.bs`
    /// [default: the project in the current directory]
    #[arg(value_name = "PATH")]
    pub(crate) path: Option<PathBuf>,

    /// Also print the compile-time evaluation units after the BIR, in source order (only with
    /// the stage `bir`).
    #[arg(long)]
    pub(crate) comptime: bool,

    /// The target triple for which the LLVM IR is lowered: `x86_64-unknown-linux-musl` or
    /// `x86_64-unknown-linux-gnu`
    #[arg(long, value_name = "TRIPLE", default_value_t = DEFAULT_TARGET)]
    pub(crate) target: Target,
}

/// The `<STAGE>` argument of `backseat dump`.
#[derive(Clone, Copy, PartialEq, Eq, Debug, ValueEnum)]
pub(crate) enum DumpStage {
    /// The tokens of the lexer.
    Tokens,
    /// The concrete syntax tree.
    Cst,
    /// The abstract syntax tree.
    Ast,
    /// The Backseat intermediate representation (needs a file without errors).
    Bir,
    /// The LLVM IR (needs a file without errors).
    LlvmIr,
}

/// The help section that documents the exit statuses of `backseat lsp`.
const LSP_EXIT_STATUS_HELP: &str = "\
Exit status:
  0  the client sent `shutdown` and then `exit`; also when printing help
  1  the client sent `exit` without `shutdown`, or closed the connection without `exit`
  2  invalid command line (usage error)";

/// The arguments of `backseat lsp`.
#[derive(Debug, Args)]
pub(crate) struct LspArgs {
    /// Use stdin and stdout, the only transport (accepted for editor clients that pass it, and
    /// ignored).
    #[arg(long)]
    #[expect(
        dead_code,
        reason = "the flag is accepted and ignored (decision 0007, §4)"
    )]
    pub(crate) stdio: bool,
}

/// The value of `--color`.
#[derive(Clone, Copy, PartialEq, Eq, Debug, ValueEnum)]
pub(crate) enum ColorChoice {
    /// Color if stderr is a terminal and `NO_COLOR` is not set.
    Auto,
    /// Always color.
    Always,
    /// Never color.
    Never,
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::CommandFactory;

    #[test]
    fn command_definition_is_valid() {
        Cli::command().debug_assert();
    }

    #[test]
    fn color_option_is_accepted_before_and_after_the_subcommand() {
        let before =
            Cli::try_parse_from(["backseat", "--color", "never", "check", "a.bs"]).unwrap();
        let after = Cli::try_parse_from(["backseat", "check", "a.bs", "--color", "never"]).unwrap();
        assert_eq!(before.color, ColorChoice::Never);
        assert_eq!(after.color, ColorChoice::Never);
    }

    #[test]
    fn dump_accepts_every_stage() {
        for (name, stage) in [
            ("tokens", DumpStage::Tokens),
            ("cst", DumpStage::Cst),
            ("ast", DumpStage::Ast),
            ("bir", DumpStage::Bir),
            ("llvm-ir", DumpStage::LlvmIr),
        ] {
            let cli = Cli::try_parse_from(["backseat", "dump", name, "a.bs"]).unwrap();
            let Some(Command::Dump(args)) = cli.command else {
                panic!("not a dump command: {cli:?}");
            };
            assert_eq!(args.stage, stage);
            assert_eq!(args.path, Some(PathBuf::from("a.bs")));
        }
    }

    #[test]
    fn dump_accepts_comptime_only_for_bir() {
        for args in [
            &["backseat", "dump", "bir", "a.bs", "--comptime"][..],
            &["backseat", "dump", "--comptime", "bir", "a.bs"],
        ] {
            let cli = Cli::try_parse_args(args).unwrap();
            let Some(Command::Dump(dump)) = cli.command else {
                panic!("not a dump command: {cli:?}");
            };
            assert_eq!(dump.stage, DumpStage::Bir);
            assert!(dump.comptime);
        }
        let cli = Cli::try_parse_args(["backseat", "dump", "bir", "a.bs"]).unwrap();
        let Some(Command::Dump(dump)) = cli.command else {
            panic!("not a dump command: {cli:?}");
        };
        assert!(!dump.comptime);

        for stage in ["tokens", "cst", "ast", "llvm-ir"] {
            let error =
                Cli::try_parse_args(["backseat", "dump", stage, "a.bs", "--comptime"]).unwrap_err();
            assert_eq!(error.kind(), ErrorKind::ArgumentConflict, "{stage}");
            assert!(error.use_stderr(), "{stage}");
            let message = error.to_string();
            assert!(
                message.contains(&format!(
                    "the argument '--comptime' cannot be used with the stage '{stage}'"
                )),
                "{message}"
            );
            assert!(message.contains("Usage: backseat dump"), "{message}");
        }
    }

    #[test]
    fn lsp_accepts_and_ignores_the_stdio_flag() {
        for args in [&["backseat", "lsp"][..], &["backseat", "lsp", "--stdio"]] {
            let cli = Cli::try_parse_from(args).unwrap();
            assert!(matches!(cli.command, Some(Command::Lsp(_))), "{args:?}");
        }
        assert!(Cli::try_parse_from(["backseat", "lsp", "--socket"]).is_err());
    }

    #[test]
    fn build_and_dump_target_defaults_to_musl() {
        let cli = Cli::try_parse_from(["backseat", "build", "a.bs"]).unwrap();
        let Some(Command::Build(build)) = cli.command else {
            panic!("not a build command: {cli:?}");
        };
        assert_eq!(build.target, Target::x86_64_unknown_linux_musl());
        let cli = Cli::try_parse_from(["backseat", "dump", "llvm-ir", "a.bs"]).unwrap();
        let Some(Command::Dump(dump)) = cli.command else {
            panic!("not a dump command: {cli:?}");
        };
        assert_eq!(dump.target, Target::x86_64_unknown_linux_musl());
    }

    #[test]
    fn build_and_dump_accept_every_supported_target() {
        for &triple in Target::SUPPORTED_TRIPLES {
            let cli =
                Cli::try_parse_from(["backseat", "build", "a.bs", "--target", triple]).unwrap();
            let Some(Command::Build(build)) = cli.command else {
                panic!("not a build command: {cli:?}");
            };
            assert_eq!(build.target.triple(), triple);
            let cli =
                Cli::try_parse_from(["backseat", "dump", "llvm-ir", "a.bs", "--target", triple])
                    .unwrap();
            let Some(Command::Dump(dump)) = cli.command else {
                panic!("not a dump command: {cli:?}");
            };
            assert_eq!(dump.target.triple(), triple);
        }
    }

    #[test]
    fn unsupported_target_is_a_usage_error_naming_the_supported_targets() {
        for command in [&["build", "a.bs"][..], &["dump", "llvm-ir", "a.bs"]] {
            let args = std::iter::once(&"backseat")
                .chain(command)
                .chain(&["--target", "aarch64-unknown-linux-gnu"]);
            let error = Cli::try_parse_from(args).unwrap_err();
            assert_eq!(error.kind(), ErrorKind::ValueValidation, "{command:?}");
            let message = error.to_string();
            assert!(
                message.contains(
                    "supported target triples: x86_64-unknown-linux-musl, x86_64-unknown-linux-gnu"
                ),
                "{message}"
            );
        }
        // `check` has no target: it generates no code.
        assert!(Cli::try_parse_from(["backseat", "check", "a.bs", "--target", "x"]).is_err());
    }

    #[test]
    fn run_takes_the_options_of_build_and_the_arguments_after_the_separator() {
        let cli = Cli::try_parse_from([
            "backseat",
            "run",
            "demo",
            "-o",
            "out/demo",
            "--target",
            "x86_64-unknown-linux-gnu",
            "--",
            "first",
            "--second",
            "-o",
        ])
        .unwrap();
        let Some(Command::Run(run)) = cli.command else {
            panic!("not a run command: {cli:?}");
        };
        assert_eq!(run.build.path, Some(PathBuf::from("demo")));
        assert_eq!(run.build.output, Some(PathBuf::from("out/demo")));
        assert_eq!(run.build.target.triple(), "x86_64-unknown-linux-gnu");
        assert_eq!(run.arguments, ["first", "--second", "-o"]);

        let cli = Cli::try_parse_from(["backseat", "run"]).unwrap();
        let Some(Command::Run(run)) = cli.command else {
            panic!("not a run command: {cli:?}");
        };
        assert_eq!(run.build.path, None);
        assert_eq!(run.build.output, None);
        assert_eq!(run.build.target, Target::x86_64_unknown_linux_musl());
        assert_eq!(run.arguments, Vec::<OsString>::new());

        let cli = Cli::try_parse_from(["backseat", "run", "--", "only"]).unwrap();
        let Some(Command::Run(run)) = cli.command else {
            panic!("not a run command: {cli:?}");
        };
        assert_eq!(run.build.path, None);
        assert_eq!(run.arguments, ["only"]);
    }

    #[test]
    fn run_accepts_program_arguments_only_after_the_separator() {
        let error = Cli::try_parse_from(["backseat", "run", "a.bs", "extra"]).unwrap_err();
        assert_eq!(error.kind(), ErrorKind::UnknownArgument);
        let error = Cli::try_parse_from(["backseat", "run", "a.bs", "--target", "x"]).unwrap_err();
        assert_eq!(error.kind(), ErrorKind::ValueValidation);
    }

    #[test]
    fn color_defaults_to_auto() {
        let cli = Cli::try_parse_from(["backseat", "check", "a.bs"]).unwrap();
        assert_eq!(cli.color, ColorChoice::Auto);
    }
}
