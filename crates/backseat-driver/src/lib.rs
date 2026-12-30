//! Compiler driver of the Backseat toolchain: build configuration, orchestration of the
//! compilation pipeline, native linking and artifact production.
//!
//! The driver runs the stages of the other crates in order: reading the source file or loading
//! the project (`backseat-project`), parsing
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
//!   `.bs`, see [`DriverError::NotBackseatSource`]); [`Compilation::load_project`] loads a
//!   project, a directory with `project.bs` and its modules in `src/` (decision
//!   0025-modules-imports-and-the-scheduler, §1–§4, §11), through `backseat-project`, and
//!   [`Compilation::load_project_in_memory`] the same from texts, for tests and the IDE;
//!   [`Compilation::open`] selects the mode by the kind of a command-line argument (a `.bs`
//!   file, a directory or `project.bs`, or none for the current directory).
//!   [`Compilation::diagnostics`] returns the syntax and semantic diagnostics, for a project
//!   after the invalid module names (`E0064`, without location) and in the order of decision
//!   0025 §12 (`project.bs`, then the modules in module-path order, each by position), and
//!   [`Compilation::sources`] the source map they refer to, with `project.bs` first and then
//!   the modules. [`Compilation::display_name`] names the program in the error summary: the
//!   source file's path, or the project's name (its directory without a valid `project`
//!   declaration). Checking does no LLVM work.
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
//!   comment `// injected by comptime@1:1 at 1:12`. An initialization's line ends with its
//!   registrations, each declared class ends with one line per hook run (`hook:
//!   shapes::Point::hook@6:5 derive::add_tag committed`), and a member that a hook run injected
//!   names the hook unit, and the file of the `inject` call if it lies in another module
//!   (`injected by shapes::Point::hook@6:5 at src/derive.bs:2:5`). For a project, tokens and CST start with
//!   `project.bs` under `// project file (project.bs)`, and tokens, CST and AST show every module
//!   under `// module shapes (src/shapes.bs)`; BIR and LLVM IR are one program, whose LLVM
//!   module is named after the project. Tokens, CST and AST are dumped also for a
//!   program with errors;
//!   BIR and LLVM IR need a program without errors and are [`DumpOutcome::HasErrors`] otherwise.
//!   [`Compilation::dump_diagnostics`] selects the diagnostics of a stage: lexical for tokens,
//!   lexical and syntax for CST and AST, and all (including semantic) for BIR and LLVM IR.
//! - **Interpret:** [`Compilation::interpret_main`] runs the program's `main` function with
//!   the compile-time interpreter (`backseat_sema::Database::interpret`) and returns
//!   [`InterpretOutcome::Returned`] with its `I32` result, [`InterpretOutcome::NotPerformed`]
//!   if `main` is missing or it or a function it calls has errors, or
//!   [`InterpretOutcome::Failed`] with a message and, where it follows from the error, the code
//!   of a program error such as an exhausted step budget (`E0042`), an exceeded call-depth
//!   limit (`E0043`) or an arithmetic overflow (`E0082`), or [`InterpretOutcome::ExternCall`] with the function's name if the run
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
//! [`DEFAULT_TARGET`], `x86_64-unknown-linux-musl`, never the host), the
//! [linker driver](LinkerDriver) for glibc targets, the [LLD linker](Lld) and the musl
//! directory for musl targets, the output path and the directory for temporary files. The
//! driver reads no environment variable on its own, except `TMPDIR` through
//! [`std::env::temp_dir`] for temporary files and the variables that its caller grants
//! compile-time code (see below). The variables of decisions 0006 and 0023 — `BACKSEAT_LINKER`,
//! `BACKSEAT_LLD` and `BACKSEAT_MUSL_DIR` — are read by [`BuildOptions::from_environment`]
//! (and [`LinkerDriver::from_environment`], [`Lld::from_environment`],
//! [`musl_dir_from_environment`]), which applications call; tests pass the values explicitly.
//!
//! # The installation directory
//!
//! A release of the compiler is an installation directory with the `backseat` binary in `bin/`
//! and the toolchain parts of the musl target bundled in `lib/backseat/`: the LLD linker
//! `lib/backseat/bin/ld.lld` and musl's `rcrt1.o`, `crti.o`, `crtn.o` and `libc.a` in
//! `lib/backseat/x86_64-unknown-linux-musl/`, a directory named by the target triple (decision
//! 0030-distributable-compiler, §4). [`Installation`] names it; applications determine it at
//! their edge with [`Installation::from_current_exe`] (the parent of the binary's directory;
//! `current_exe` resolves symbolic links on Linux) and pass it to
//! [`BuildOptions::from_environment`]. If `current_exe` fails, there is no installation.
//!
//! For the musl target, each part is looked up in this order, and the first step that applies
//! wins (decision 0030, §5; [`Lld::lookup`], [`musl_dir_lookup`]):
//!
//! | Part | 1. Variable (set and not empty) | 2. Bundled (exists) | 3. Fallback |
//! | --- | --- | --- | --- |
//! | LLD | `BACKSEAT_LLD` | `<installation>/lib/backseat/bin/ld.lld`, a file | `ld.lld` on `PATH` |
//! | musl directory | `BACKSEAT_MUSL_DIR` | `<installation>/lib/backseat/x86_64-unknown-linux-musl/`, a directory | none: [`DriverError::MuslDirNotSet`] |
//!
//! An empty variable counts as unset, and without an installation step 2 is skipped. The
//! variables come first, so the dev shell, which sets `BACKSEAT_MUSL_DIR` and has `ld.lld` on
//! `PATH`, works as before. The musl directory's contents are not checked: an incomplete
//! installation fails at the link with [`DriverError::LinkerFailed`], whose message names the
//! missing file. The glibc target bundles nothing.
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
//! Linking and output follow `docs/decisions/0006-entry-point-and-linking.md` (§6–§8) and
//! `docs/decisions/0023-portable-executables.md`. The target's C library alone decides how the
//! object file is linked:
//!
//! - **musl** (`x86_64-unknown-linux-musl`, the default): a static position-independent
//!   executable without a program interpreter, linked by `ld.lld` directly:
//!   `<lld> -static -pie --no-dynamic-linker -o <output> <musl>/rcrt1.o <musl>/crti.o <object>
//!   <musl>/libc.a <musl>/crtn.o`. The LLD linker defaults to `ld.lld` on `PATH`; `<musl>` is
//!   [`BuildOptions::musl_dir`], without which the build fails with
//!   [`DriverError::MuslDirNotSet`] naming `BACKSEAT_MUSL_DIR`. [`BuildOptions::from_environment`]
//!   selects both with the lookup above. The executable runs on any
//!   x86-64 Linux system; musl defines the extern functions that the program calls.
//! - **glibc** (`x86_64-unknown-linux-gnu`): a dynamic executable, linked with
//!   `<linker> --target=<triple> -fuse-ld=lld -pie -o <output> <object>`, where the linker
//!   driver defaults to `clang` on `PATH`. The executable links dynamically against the
//!   toolchain's glibc, which also defines the extern functions that the program calls
//!   (decision 0017-first-output-slice, §6), and uses the toolchain's program interpreter.
//! - The linker process inherits the environment without `NIX_LDFLAGS`, so that the Nix
//!   `clang-wrapper` adds no `RUNPATH` that names the dev shell's directory. All other variables
//!   are passed unchanged.
//! - The linker's standard output and standard error are captured. A missing linker driver is
//!   [`DriverError::LinkerNotFound`], naming the program and `BACKSEAT_LINKER`, and a missing
//!   LLD linker [`DriverError::LldNotFound`], naming the program and `BACKSEAT_LLD`; a linker
//!   that cannot be started for another reason is [`DriverError::LinkerSpawn`] for the glibc
//!   target and [`DriverError::LldSpawn`] for the musl target. The messages of the musl target's
//!   errors end with the hint to reinstall backseat (decision 0030, §14); a non-zero
//!   exit status is [`DriverError::LinkerFailed`] with the command, the exit status and the
//!   standard error output. This includes a called extern function that no linked library defines, which
//!   only the linker detects (`undefined symbol: …`).
//! - The default output path is the source file's name without `.bs` next to the source file
//!   ([`default_output_path`]: `examples/answer.bs` → `examples/answer`), and for a project
//!   `<project directory>/build/<name>`, creating `build/` when it is missing (decision
//!   0025-modules-imports-and-the-scheduler, §2, which amends decision 0006 §8);
//!   [`BuildOptions::output`] overrides it. A default path that is an existing directory
//!   ([`DriverError::OutputIsDirectory`]), a `build` that is a file or cannot be created
//!   ([`DriverError::BuildDirectoryIsFile`], [`DriverError::CreateBuildDirectory`]), and an
//!   output path that is the source file itself ([`DriverError::OutputIsInput`]) or
//!   `project.bs` or a module of the project ([`DriverError::OutputIsProjectFile`]) are
//!   rejected (`E0030`).
//! - The object file is written to a fresh, uniquely named directory under the system temporary
//!   directory, which is removed after linking, whether linking succeeded or failed.
//!
//! # Example
//!
//! ```no_run
//! use backseat_driver::{BuildOptions, BuildOutcome, Compilation, DEFAULT_TARGET, Installation};
//!
//! let compilation = Compilation::load("examples/answer.bs")?;
//! let installation = Installation::from_current_exe();
//! let options = BuildOptions::from_environment(DEFAULT_TARGET, installation.as_ref());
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
pub use config::{
    BuildOptions, DEFAULT_LINKER_DRIVER, DEFAULT_LLD, DEFAULT_TARGET, Installation,
    LINKER_OVERRIDE_VARIABLE, LLD_OVERRIDE_VARIABLE, LinkerDriver, Lld, MUSL_DIR_VARIABLE,
    musl_dir_from_environment, musl_dir_lookup,
};
pub use environment::ProcessEnvironment;
pub use error::{DriverError, InternalError};
pub use interpret::InterpretOutcome;

// Re-exported so that callers configure the execution policy, its grants and the environment
// without depending on sema.
pub use backseat_sema::{CancellationFlag, Capability, Environment, ExecutionPolicy};
