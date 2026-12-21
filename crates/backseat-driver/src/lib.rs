//! Compiler driver of the Backseat toolchain: build configuration, orchestration of the
//! compilation pipeline, native linking and artifact production.
//!
//! The driver runs the stages of the other crates in order: reading the source file, parsing
//! (`backseat-syntax`), lowering to the AST (`backseat-ast`), semantic analysis, compile-time
//! evaluation and BIR construction (`backseat-sema`), LLVM lowering and object emission
//! (`backseat-codegen-llvm`) and linking with an external linker driver. It does not render
//! diagnostics: they stay structured, and applications such as the CLI render them with the
//! [`SourceMap`] of the compilation (`backseat_diagnostics::Renderer`).
//!
//! [`SourceMap`]: backseat_base::SourceMap
//!
//! # API
//!
//! - **Check:** [`Compilation::load`] reads and analyzes one source file (its name must end in
//!   `.bs`, see [`DriverError::NotBackseatSource`]);
//!   [`Compilation::diagnostics`] returns its syntax and semantic diagnostics, and
//!   [`Compilation::sources`] and [`Compilation::file`] the source map and file they refer to.
//!   Checking does no LLVM work.
//! - **Build:** [`Compilation::build`] compiles the file to a native executable with
//!   [`BuildOptions`] and returns [`BuildOutcome::Executable`] with the path of the executable,
//!   or [`BuildOutcome::HasErrors`] if the file has errors. A file with errors is never lowered
//!   to LLVM IR and produces no file.
//! - **Dump:** [`Compilation::dump`] returns the dump text of one intermediate representation
//!   ([`DumpStage`]: tokens, CST, AST, BIR, BIR with the compile-time evaluation units, or LLVM
//!   IR) as [`DumpOutcome::Text`]. The AST is that of the constructed program, after the
//!   compile-time blocks have run: each block's line ends with its outcome (`committed`,
//!   `rolled back` or `not performed`), and an injected function appears where it was inserted,
//!   its line ending with its origin (`injected by comptime@1:1 at 1:12`, the block and the
//!   position of the `inject` call); the BIR marks the header of an injected function with the
//!   comment `// injected by comptime@1:1 at 1:12`. Tokens, CST and AST are dumped also for a
//!   file with errors;
//!   BIR and LLVM IR need a program without errors and are [`DumpOutcome::HasErrors`] otherwise.
//!   [`Compilation::dump_diagnostics`] selects the diagnostics of a stage: lexical for tokens,
//!   lexical and syntax for CST and AST, and all (including semantic) for BIR and LLVM IR.
//! - **Interpret:** [`Compilation::interpret_main`] runs the program's `main` function with
//!   the compile-time interpreter (`backseat_sema::Database::interpret`) and returns
//!   [`InterpretOutcome::Returned`] with its `I32` result, [`InterpretOutcome::NotPerformed`]
//!   if `main` is missing or it or a function it calls has errors, or
//!   [`InterpretOutcome::Failed`] with a message for an exhausted step budget or an exceeded
//!   call-depth limit, or [`InterpretOutcome::ExternCall`] with the function's name if the run
//!   reaches a call of an extern function, which the interpreter cannot call. The fixture tests
//!   compare the result with the native exit status (differential execution, decision
//!   0010-interpreter-and-host-interface, §9); for [`InterpretOutcome::ExternCall`] the
//!   comparison is not applicable (decision 0017-first-output-slice, §8).
//! - **Errors:** problems that are not errors in the program, such as an unreadable source file,
//!   a missing or failing linker or a compiler bug, are reported as [`DriverError`]. Each has
//!   a diagnostic code ([`DriverError::code`]), grouped by cause, under which applications
//!   report it. The semantic queries can be canceled through the flag of the execution policy
//!   (decision 0011-execution-policy, §3, see [Configuration](#configuration)); the driver
//!   itself never cancels them. A canceled analysis is an internal error
//!   ([`InternalError::Canceled`]) of [`Compilation::diagnostics`],
//!   [`Compilation::has_errors`], [`Compilation::build`], [`Compilation::dump`] and
//!   [`Compilation::interpret_main`].
//!
//! The intermediate representations are reachable through [`Compilation::parse`] (CST) and
//! [`Compilation::database`] (semantic queries and BIR).
//!
//! # Configuration
//!
//! [`BuildOptions`] holds the [target](backseat_base::Target) (always explicit; the default is
//! `x86_64-unknown-linux-gnu`, never the host), the [linker driver](LinkerDriver), the output
//! path and the directory for temporary files. The driver reads no environment variable on its
//! own, except `TMPDIR` through [`std::env::temp_dir`] for temporary files and the variables
//! that its caller grants compile-time code (see below). The linker override
//! `BACKSEAT_LINKER` of decision 0006 is read by [`LinkerDriver::from_environment`], which
//! applications call to fill [`BuildOptions::linker`]; tests pass the linker driver explicitly.
//!
//! The [`ExecutionPolicy`] of compile-time evaluations (decision 0011-execution-policy, §2) is
//! part of the compilation, not of [`BuildOptions`], because checking and dumping evaluate too:
//! [`Compilation::load`] starts with [`ExecutionPolicy::default`] (10 000 000 steps, a call
//! depth of 1024, 64 levels of nested evaluations and a fresh [`CancellationFlag`]), and
//! [`Compilation::set_execution_policy`] replaces it, which discards all results computed so
//! far. An evaluation that exceeds a budget or the nesting limit is a diagnostic of the program
//! (`E0042`, `E0043`, `E0044`); setting the flag through a clone cancels the analysis. The
//! driver re-exports both types, so its callers need not depend on `backseat-sema`. The CLI has
//! no options for the policy and always uses the default.
//!
//! **Capabilities** (decision 0015-capability-gate, §9): the policy's grant set
//! `ExecutionPolicy::capabilities`, empty by default, lists the [`Capability`] values that
//! compile-time code may use; there is no other way to grant one and no command-line flag, so
//! the CLI grants nothing. A request without a grant, such as `read_env` of a variable whose
//! `Capability::ReadEnv` is not granted, is the diagnostic `E0045` in `check`, `build` and
//! `dump`. Granted reads go to the [`Environment`] provider of the compilation:
//! [`Compilation::load`] installs the [`ProcessEnvironment`] (`std::env::var_os`), and
//! [`Compilation::set_environment`] replaces it, e.g. with a fixed map
//! (`BTreeMap<String, String>`) in tests. Each variable is read at most once per revision;
//! setting the policy or the environment starts a new revision and discards all results.
//!
//! ```no_run
//! use std::collections::{BTreeMap, BTreeSet};
//! use std::rc::Rc;
//!
//! use backseat_driver::{Capability, Compilation, ExecutionPolicy};
//!
//! let mut compilation = Compilation::load("port.bs")?;
//! compilation.set_execution_policy(ExecutionPolicy {
//!     capabilities: BTreeSet::from([Capability::ReadEnv("PORT".to_owned())]),
//!     ..ExecutionPolicy::default()
//! });
//! compilation.set_environment(Rc::new(BTreeMap::from([(
//!     "PORT".to_owned(),
//!     "8080".to_owned(),
//! )])));
//! assert!(!compilation.has_errors()?);
//! # Ok::<(), backseat_driver::DriverError>(())
//! ```
//!
//! # Linking and output
//!
//! Linking and output follow `docs/decisions/0006-entry-point-and-linking.md` (§6–§8):
//!
//! - The object file is linked with
//!   `<linker> --target=<triple> -fuse-ld=lld -pie -o <output> <object>`, where the triple comes
//!   from the target and the linker driver defaults to `clang` on `PATH`. The executable links
//!   dynamically against glibc, which also defines the extern functions that the program calls
//!   (decision 0017-first-output-slice, §6).
//! - The linker process inherits the environment without `NIX_LDFLAGS`, so that the Nix
//!   `clang-wrapper` adds no `RUNPATH` that names the dev shell's directory. All other variables
//!   are passed unchanged.
//! - The linker's standard output and standard error are captured. A missing linker driver is
//!   [`DriverError::LinkerNotFound`], naming the program and `BACKSEAT_LINKER`; a non-zero exit
//!   status is [`DriverError::LinkerFailed`] with the command, the exit status and the standard
//!   error output. This includes a called extern function that no linked library defines, which
//!   only the linker detects (`undefined symbol: …`).
//! - The default output path is the source file's name without `.bs` in the current
//!   working directory ([`default_output_path`]); [`BuildOptions::output`] overrides it. An
//!   output path that is the source file itself is rejected ([`DriverError::OutputIsInput`]).
//! - The object file is written to a fresh, uniquely named directory under the system temporary
//!   directory, which is removed after linking, whether linking succeeded or failed.
//!
//! # Example
//!
//! ```no_run
//! use backseat_driver::{BuildOptions, BuildOutcome, Compilation, LinkerDriver};
//!
//! let compilation = Compilation::load("examples/answer.bs")?;
//! let options = BuildOptions {
//!     linker: LinkerDriver::from_environment(),
//!     ..BuildOptions::default()
//! };
//! match compilation.build(&options)? {
//!     BuildOutcome::Executable(path) => println!("built {}", path.display()),
//!     BuildOutcome::HasErrors => {
//!         for diagnostic in compilation.diagnostics()? {
//!             eprintln!("error: {}", diagnostic.message());
//!         }
//!     }
//! }
//! # Ok::<(), backseat_driver::DriverError>(())
//! ```

mod compilation;
mod config;
mod environment;
mod error;
mod interpret;
mod link;

pub use compilation::{BuildOutcome, Compilation, DumpOutcome, DumpStage, default_output_path};
pub use config::{BuildOptions, DEFAULT_LINKER_DRIVER, LINKER_OVERRIDE_VARIABLE, LinkerDriver};
pub use environment::ProcessEnvironment;
pub use error::{DriverError, InternalError};
pub use interpret::InterpretOutcome;

// Re-exported so that callers configure the execution policy, its grants and the environment
// without depending on sema.
pub use backseat_sema::{CancellationFlag, Capability, Environment, ExecutionPolicy};
