//! End-to-end tests of building executables through the driver API: source → parse → AST →
//! `Database::bir` → `backseat_codegen_llvm::lower_program` (with the LLVM verifier) → object →
//! link, followed by running the executable. Builds use the default target
//! `x86_64-unknown-linux-musl`, linked statically with `ld.lld` (decision
//! 0023-portable-executables), unless a test names `x86_64-unknown-linux-gnu`, which links with
//! `clang -fuse-ld=lld` (decision 0006-entry-point-and-linking).
//!
//! The tests need `clang` and `ld.lld` on `PATH` and the musl directory in `BACKSEAT_MUSL_DIR`,
//! as provided by the Nix dev shell; [`empty_root_runs_only_the_static_executable`] also needs
//! `unshare` and unprivileged user namespaces, like the fixture tests. Every build
//! writes into a fresh temporary directory and puts its own temporary files under a separate,
//! initially empty directory, so the tests can check that nothing is left behind. Executables are
//! run with a timeout. The linked executables are inspected with a minimal ELF64 reader in this
//! file (dynamic section only), so no tool such as `readelf` is needed.
#![cfg(test)]

use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Stdio};
use std::time::{Duration, Instant};

use backseat_base::Target;
use backseat_driver::{
    BuildOptions, BuildOutcome, Compilation, DriverError, DumpOutcome, DumpStage, InterpretOutcome,
    LinkerDriver, Lld, musl_dir_from_environment,
};
use tempfile::TempDir;

/// The Milestone 1 reference program `examples/answer.bs`.
const REFERENCE_PROGRAM: &str = include_str!("../../../examples/answer.bs");

/// Endless recursion at compile time, which exceeds the call-depth limit.
const RECURSION: &str =
    "function f() ~> I32 {\n    f()\n}\n\nfunction main() ~> I32 {\n    comptime f()\n}\n";

/// The longest time an executable built by a test may run.
const RUN_TIMEOUT: Duration = Duration::from_secs(30);

/// The directory with the musl C library, from `BACKSEAT_MUSL_DIR` (set by the Nix dev shell).
fn musl_dir() -> PathBuf {
    musl_dir_from_environment(None, backseat_driver::DEFAULT_TARGET)
        .expect("BACKSEAT_MUSL_DIR is not set; run the tests in the Nix dev shell (`nix develop`)")
}

/// The default build options (default target `x86_64-unknown-linux-musl`, default linkers) with
/// the musl directory of the environment.
fn default_options() -> BuildOptions {
    BuildOptions {
        musl_dir: Some(musl_dir()),
        ..BuildOptions::default()
    }
}

/// A source file and the directories of one build: the output directory, which holds the
/// source file, and the root of the driver's temporary directories.
struct Project {
    /// The directory that holds the source file and the executable.
    dir: TempDir,
    /// The directory passed as [`BuildOptions::temp_root`].
    temp_root: TempDir,
    /// The path of the source file.
    source: PathBuf,
}

impl Project {
    /// Writes `text` to the source file `name` in a fresh directory.
    fn new(name: &str, text: &str) -> Self {
        let dir = TempDir::new().unwrap();
        let temp_root = TempDir::new().unwrap();
        let source = dir.path().join(name);
        std::fs::write(&source, text).unwrap();
        Self {
            dir,
            temp_root,
            source,
        }
    }

    /// The path `name` in the project directory.
    fn path(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }

    /// The [default options](default_options) that write the executable to `output`.
    fn options(&self, output: impl Into<PathBuf>) -> BuildOptions {
        BuildOptions {
            output: Some(output.into()),
            temp_root: Some(self.temp_root.path().to_owned()),
            ..default_options()
        }
    }

    /// Loads and builds the source file with `options`.
    fn build(&self, options: &BuildOptions) -> Result<BuildOutcome, DriverError> {
        Compilation::load(&self.source).unwrap().build(options)
    }

    /// The names of the files in the project directory, sorted.
    fn files(&self) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(self.dir.path())
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }

    /// Asserts that no temporary directory is left behind.
    fn assert_temp_root_empty(&self) {
        let leftovers: Vec<_> = std::fs::read_dir(self.temp_root.path())
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .collect();
        assert!(
            leftovers.is_empty(),
            "temporary files left behind: {leftovers:?}"
        );
    }
}

/// Builds `text` for the default target and returns the project and the path of the executable
/// `program`.
fn build_executable(text: &str) -> (Project, PathBuf) {
    build_executable_for(text, backseat_driver::DEFAULT_TARGET)
}

/// Builds `text` for `target` and returns the project and the path of the executable `program`.
fn build_executable_for(text: &str, target: Target) -> (Project, PathBuf) {
    let project = Project::new("program.bs", text);
    let output = project.path("program");
    let options = BuildOptions {
        target,
        ..project.options(&output)
    };
    let outcome = project.build(&options).unwrap();
    assert_eq!(outcome, BuildOutcome::Executable(output.clone()));
    project.assert_temp_root_empty();
    (project, output)
}

/// Runs `executable` without arguments, with closed standard input, and returns its exit
/// status. Fails the test if it runs longer than [`RUN_TIMEOUT`].
fn run(executable: &Path) -> ExitStatus {
    run_with_stdout(executable, Stdio::null())
}

/// Runs `executable` without arguments, with closed standard input, and returns its exit
/// status and its standard output, which goes to a temporary file. Fails the test if it runs
/// longer than [`RUN_TIMEOUT`].
fn run_capturing_stdout(executable: &Path) -> (ExitStatus, String) {
    let file = tempfile::NamedTempFile::new().unwrap();
    let status = run_with_stdout(executable, Stdio::from(file.reopen().unwrap()));
    (status, std::fs::read_to_string(file.path()).unwrap())
}

/// Runs `executable` without arguments, with closed standard input and `stdout` as standard
/// output, and returns its exit status. Fails the test if it runs longer than [`RUN_TIMEOUT`].
fn run_with_stdout(executable: &Path, stdout: Stdio) -> ExitStatus {
    let mut child = Command::new(executable)
        .stdin(Stdio::null())
        .stdout(stdout)
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let start = Instant::now();
    loop {
        if let Some(status) = child.try_wait().unwrap() {
            return status;
        }
        if start.elapsed() > RUN_TIMEOUT {
            child.kill().unwrap();
            child.wait().unwrap();
            panic!(
                "{} did not exit within {RUN_TIMEOUT:?}",
                executable.display()
            );
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// Builds `text`, runs the executable and returns its exit code.
fn exit_code(text: &str) -> i32 {
    let (_project, executable) = build_executable(text);
    run(&executable).code().unwrap()
}

#[test]
fn reference_program_exits_with_42() {
    let project = Project::new("answer.bs", REFERENCE_PROGRAM);
    let output = project.path("answer");

    let outcome = project.build(&project.options(&output)).unwrap();

    assert_eq!(outcome, BuildOutcome::Executable(output.clone()));
    assert_eq!(run(&output).code(), Some(42));
    // Only the source file and the executable exist: nothing else is written next to them.
    assert_eq!(project.files(), ["answer", "answer.bs"]);
    project.assert_temp_root_empty();
}

/// The path of the example `name` in the repository's `examples/` directory. Tests read the
/// examples from their own paths (not copies), so that changes to them are tested.
fn example(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples")
        .join(name)
}

/// The path of the program-level fixture `name` (without extension) in the repository's
/// `tests/` directory, e.g. `codegen/answer`.
fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests")
        .join(format!("{name}.bs"))
}

/// Builds the example `name` into a fresh directory, runs the executable and returns the
/// compilation, the exit code and the standard output.
fn build_and_run_example(name: &str) -> (Compilation, Option<i32>, String) {
    build_and_run(&example(name))
}

/// Builds the source file `source` into a fresh directory, runs the executable and returns the
/// compilation, the exit code and the standard output.
fn build_and_run(source: &Path) -> (Compilation, Option<i32>, String) {
    build_and_run_for(source, backseat_driver::DEFAULT_TARGET)
}

/// Builds the source file `source` for `target` into a fresh directory, runs the executable and
/// returns the compilation, the exit code and the standard output.
fn build_and_run_for(source: &Path, target: Target) -> (Compilation, Option<i32>, String) {
    let dir = TempDir::new().unwrap();
    let output = dir.path().join("program");
    let options = BuildOptions {
        target,
        output: Some(output.clone()),
        temp_root: Some(dir.path().to_owned()),
        ..default_options()
    };
    let compilation = Compilation::load(source).unwrap();

    let outcome = compilation.build(&options).unwrap();

    assert_eq!(
        outcome,
        BuildOutcome::Executable(output.clone()),
        "{}",
        source.display()
    );
    let (status, stdout) = run_capturing_stdout(&output);
    (compilation, status.code(), stdout)
}

/// The BIR dump of `compilation` after the signature of `main`: the body of `main` and the
/// functions after it (none in the examples of Milestones 1 and 2, which end with `main`).
fn bir_of_main(compilation: &Compilation) -> String {
    let bir = bir(compilation);
    let (_, main) = bir.split_once(" main() ~> I32 {").unwrap();
    main.to_owned()
}

#[test]
fn examples_build_and_exit_with_42() {
    // The compile-time examples produce the same exit status as their runtime counterpart
    // `answer.bs`, and the runtime body of `main` contains the value computed at compile time
    // instead of a call of `answer` (`fn0`) at that site (roadmap §4).
    let (runtime, status, _) = build_and_run_example("answer.bs");
    assert_eq!(status, Some(42));
    let main = bir_of_main(&runtime);
    assert!(main.contains("%0 = call const fn0()"), "{main}");
    for name in ["comptime-answer.bs", "comptime-let.bs"] {
        let (compilation, status, _) = build_and_run_example(name);
        assert_eq!(status, Some(42), "{name}");
        let main = bir_of_main(&compilation);
        assert!(main.contains("%0 = const 42: I32"), "{name}: {main}");
        assert!(!main.contains("call"), "{name}: {main}");
        assert!(!main.contains("fn0"), "{name}: {main}");
    }
}

/// The whole BIR dump of `compilation`.
fn bir(compilation: &Compilation) -> String {
    let DumpOutcome::Text(bir) = compilation
        .dump(DumpStage::Bir, Target::x86_64_unknown_linux_gnu())
        .unwrap()
    else {
        panic!("the BIR was not dumped");
    };
    bir
}

#[test]
fn inject_examples_build_and_exit_with_42() {
    // The reference programs of Milestone 3a (#189, decision 0016): a compile-time block
    // injects `answer`, directly or through the helper `emit`, and `main` calls it at runtime
    // (roadmap §5.1, criteria 1 and 2). In both, the injected function follows the block that
    // injected it, and its origin is that block with the position of the `inject` call: in
    // `inject-helper.bs`, the call in `emit` at 2:5 injects at the originating block at 9:1.
    for (name, answer) in [
        (
            "inject-answer.bs",
            "function fn1 answer() ~> I32 { // injected by comptime@5:1 at 6:5\n",
        ),
        (
            "inject-helper.bs",
            "function fn1 answer() ~> I32 { // injected by comptime@9:1 at 2:5\n",
        ),
    ] {
        let (compilation, status, _) = build_and_run_example(name);
        assert_eq!(status, Some(42), "{name}");
        let bir = bir(&compilation);
        assert!(bir.contains(answer), "{name}: {bir}");
        let main = bir_of_main(&compilation);
        assert!(main.contains("%0 = call const fn1()"), "{name}: {main}");
    }
}

#[test]
fn reflect_example_builds_and_exits_with_1() {
    // The reference program of Milestone 3b (#336, decision 0021): the class-level block
    // injects `Point::seen`, whose splice counted the one field introduced so far. `seen` is
    // `fn0`, numbered in member order at its class's position, and `main` is `fn1` (§11).
    let (compilation, status, _) = build_and_run_example("reflect.bs");
    assert_eq!(status, Some(1));
    let bir = bir(&compilation);
    assert!(
        bir.contains("function fn0 Point::seen() ~> I32 { // injected by comptime@4:5 at 5:9\n"),
        "{bir}"
    );
    let main = bir_of_main(&compilation);
    assert!(main.contains("%0 = call const fn0()"), "{main}");
}

#[test]
fn factories_example_builds_and_exits_with_1() {
    // The example of Milestone 3b for factories (#341, decision 0022): two direct calls of `Box`
    // create two types, so `fresh` returns the constant 0; two calls of `Memoize(Box)` with equal
    // arguments share one type, so `shared` returns the constant 1, which `main` returns.
    let (compilation, status, _) = build_and_run_example("factories.bs");
    assert_eq!(status, Some(1));
    // `main` reaches only `shared` at runtime, so the checked BIR of `fresh` is asked for directly
    // (decision 0033-core-library-and-prelude, §14).
    let database = compilation.database();
    let Ok(Some(backseat_sema::Definition::Function(fresh))) = database.lookup("fresh") else {
        panic!("`fresh` is no function");
    };
    let Ok(backseat_sema::CheckedFunctionBir::Built(fresh)) = database.function_bir(fresh) else {
        panic!("`fresh` has no BIR");
    };
    let bir = format!("{}\n{}", bir(&compilation), fresh.dump());
    for (function, constant) in [("fresh", 0), ("shared", 1)] {
        let (_, body) = bir.split_once(&format!(" {function}() ~> I32 {{")).unwrap();
        let (body, _) = body.split_once("\n}\n").unwrap();
        assert!(
            body.contains(&format!("%0 = const {constant}: I32")),
            "{function}: {body}"
        );
        assert!(!body.contains("call"), "{function}: {body}");
    }
}

#[test]
fn modules_example_builds_and_exits_with_3() {
    // The example project of Milestone 3c.1 (#394, decision 0025): `main` imports `count` from
    // `census`, whose block names `geometry::shapes::Point` by a qualified path. Reflecting on it
    // constructs `geometry::shapes` on demand, so its block has injected `z` first and
    // `field_count` is 3. The interpreter gives the same result, and the functions are named
    // with their module paths.
    let compilation = Compilation::load_project(example("modules")).unwrap();
    assert!(!compilation.has_errors().unwrap());
    let dir = TempDir::new().unwrap();
    let output = dir.path().join("program");
    let options = BuildOptions {
        output: Some(output.clone()),
        temp_root: Some(dir.path().to_owned()),
        ..default_options()
    };
    assert_eq!(
        compilation.build(&options).unwrap(),
        BuildOutcome::Executable(output.clone())
    );
    assert_eq!(run(&output).code(), Some(3));
    assert_eq!(
        compilation.interpret_main().unwrap(),
        InterpretOutcome::Returned(3)
    );
    let bir = bir(&compilation);
    let (_, fields) = bir
        .split_once(
            "function fn0 census::fields() ~> I32 { // injected by census::comptime@1:1 at 2:5\n",
        )
        .unwrap();
    assert!(
        fields.starts_with(
            "    local %0: I32 // return place\n    bb0:\n        %0 = const 3: I32\n"
        ),
        "{bir}"
    );
    assert!(bir.contains("function fn7 main::main() ~> I32 {"), "{bir}");
}

/// Builds the project `directory` through the driver API into a fresh directory, runs the
/// executable and interprets `main`, and returns the compilation, the exit code and the result
/// of the interpretation.
fn build_and_run_project(directory: &Path) -> (Compilation, Option<i32>, InterpretOutcome) {
    let compilation = Compilation::load_project(directory).unwrap();
    assert!(
        !compilation.has_errors().unwrap(),
        "{:?}",
        compilation.diagnostics().unwrap()
    );
    let dir = TempDir::new().unwrap();
    let output = dir.path().join("program");
    let options = BuildOptions {
        output: Some(output.clone()),
        temp_root: Some(dir.path().to_owned()),
        ..default_options()
    };
    assert_eq!(
        compilation.build(&options).unwrap(),
        BuildOutcome::Executable(output.clone())
    );
    let status = run(&output).code();
    let interpreted = compilation.interpret_main().unwrap();
    (compilation, status, interpreted)
}

#[test]
fn shapes_demo_example_builds_and_exits_with_3() {
    // The reference program of Milestone 3c (#404; decision 0024 §14, decision 0026,
    // Examples): `shapes` registers `add_tag` and then `add_fields` of `derive`, which run when
    // `Point` is complete. `add_fields` sees three fields, so `fields` returns 3, natively and
    // interpreted. The injected static function is part of the program, named after its hook
    // run, whose registration lies in `src/shapes.bs`, and the `inject` call in `src/derive.bs`.
    let (compilation, status, interpreted) = build_and_run_project(&example("shapes_demo"));
    assert_eq!(status, Some(3));
    assert_eq!(interpreted, InterpretOutcome::Returned(3));
    let bir = bir(&compilation);
    let (_, fields) = bir
        .split_once(
            "function fn9 shapes::Point::fields() ~> I32 { // injected by \
             shapes::Point::hook@7:5 at src/derive.bs:6:5\n",
        )
        .unwrap();
    assert!(
        fields.starts_with(
            "    local %0: I32 // return place\n    bb0:\n        %0 = const 3: I32\n"
        ),
        "{bir}"
    );
    // Initializations have no BIR, and the hook units are compile-time units only.
    assert!(!bir.contains("init"), "{bir}");
    assert!(!bir.contains("hook@6:5"), "{bir}");

    // With the two registrations swapped, `add_fields` runs first and sees two fields.
    let (_, status, interpreted) =
        build_and_run_project(&fixture_directory("hooks/shapes-demo-swapped"));
    assert_eq!(status, Some(2));
    assert_eq!(interpreted, InterpretOutcome::Returned(2));
}

/// The path of the multi-file fixture `name` in the repository's `tests/` directory, e.g.
/// `hooks/shapes-demo`.
fn fixture_directory(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests")
        .join(name)
}

#[test]
fn the_shapes_demo_fixture_is_a_copy_of_the_example() {
    // The fixture that builds, runs and interprets the reference program of Milestone 3c must
    // not drift from the example; the swapped variant differs only in the order of the two
    // registrations.
    for file in [
        "project.bs",
        "src/main.bs",
        "src/shapes.bs",
        "src/census.bs",
        "src/derive.bs",
    ] {
        let example = std::fs::read_to_string(example("shapes_demo").join(file)).unwrap();
        assert_eq!(
            example,
            std::fs::read_to_string(fixture_directory("hooks/shapes-demo").join(file)).unwrap(),
            "{file}"
        );
        let swapped =
            std::fs::read_to_string(fixture_directory("hooks/shapes-demo-swapped").join(file))
                .unwrap();
        if file == "src/shapes.bs" {
            let registrations =
                "    on_class_complete(add_tag);\n    on_class_complete(add_fields);\n";
            assert!(example.contains(registrations));
            assert_eq!(
                swapped,
                example.replace(
                    registrations,
                    "    on_class_complete(add_fields);\n    on_class_complete(add_tag);\n"
                )
            );
        } else {
            assert_eq!(swapped, example, "{file}");
        }
    }
}

#[test]
fn operators_example_builds_and_exits_with_32() {
    // The reference program of Milestone 4 (#500; decision 0031, §15): `main` parses as
    // `((fields() <> (sum() * (1 + 1))) + (-10)) |> double`. Every operator use expands through
    // its transformer, so the checked BIR of `main` holds only calls and `core`'s arithmetic
    // intrinsics in evaluation order: `fields` (2), `sum` (3), `1 + 1`, the product (6),
    // `digits::combine` through the bound `#combine` (26), `-10`, the sum (16) and `double`
    // (32). `sum` is injected by the block of `Point`, `fields` by the attribute's handler.
    let (compilation, status, interpreted) = build_and_run_project(&example("operators"));
    assert_eq!(status, Some(32));
    assert_eq!(interpreted, InterpretOutcome::Returned(32));
    let bir = bir(&compilation);
    let (_, main) = bir
        .split_once("function fn9 main::main() ~> I32 {\n")
        .unwrap();
    let (main, _) = main.split_once("\n}\n").unwrap();
    let steps: Vec<&str> = main
        .lines()
        .filter_map(|line| line.trim().split_once(" = "))
        .map(|(_, step)| step)
        .collect();
    assert_eq!(
        steps,
        [
            "call const fn11() on_return bb1",
            "call const fn10() on_return bb2",
            "intrinsic add_i32(const 1: I32, const 1: I32) on_return bb3",
            "intrinsic mul_i32(copy %5, copy %6) on_return bb4",
            "call const fn7(copy %3, copy %4) on_return bb5",
            "intrinsic neg_i32(const 10: I32) on_return bb6",
            "intrinsic add_i32(copy %2, copy %7) on_return bb7",
            "call const fn8(copy %1) on_return bb8",
        ],
        "{bir}"
    );
    for header in [
        "function fn7 digits::combine(%1: I32, %2: I32) ~> I32 {\n",
        "function fn8 main::double(%1: I32) ~> I32 {\n",
        "function fn10 shapes::Point::sum() ~> I32 { // injected by shapes::comptime@6:5 at 7:9\n",
        "function fn11 shapes::Point::fields() ~> I32 { // injected by \
         shapes::Point::attribute@1:3 at src/derive.bs:2:5\n",
    ] {
        assert!(bir.contains(header), "{header}\n{bir}");
    }
}

#[test]
fn the_operators_fixture_is_a_copy_of_the_example() {
    // The fixture that builds, runs and interprets the reference program of Milestone 4 must not
    // drift from the example.
    let files = [
        "project.bs",
        "src/derive.bs",
        "src/digits.bs",
        "src/main.bs",
        "src/shapes.bs",
    ];
    for file in files {
        assert_eq!(
            std::fs::read_to_string(example("operators").join(file)).unwrap(),
            std::fs::read_to_string(fixture_directory("operators/reference").join(file)).unwrap(),
            "{file}"
        );
    }
    // Neither has a file that the other lacks.
    for directory in [
        example("operators"),
        fixture_directory("operators/reference"),
    ] {
        let mut found: Vec<String> = ["", "src"]
            .iter()
            .flat_map(|sub| std::fs::read_dir(directory.join(sub)).unwrap())
            .map(|entry| entry.unwrap().path())
            .filter(|path| path.is_file())
            .map(|path| {
                path.strip_prefix(&directory)
                    .unwrap()
                    .to_str()
                    .unwrap()
                    .to_owned()
            })
            .collect();
        found.sort();
        assert_eq!(found, files, "{}", directory.display());
    }
}

#[test]
fn example_fixtures_are_copies_of_the_examples() {
    // The fixtures that build, run and interpret the examples of Milestone 3b (decision 0002)
    // must not drift from the examples that the README describes.
    for (name, fixture_name) in [
        ("reflect.bs", "reflection/reflect"),
        ("factories.bs", "factories/factories"),
    ] {
        assert_eq!(
            std::fs::read_to_string(example(name)).unwrap(),
            std::fs::read_to_string(fixture(fixture_name)).unwrap(),
            "{name}"
        );
    }
}

#[test]
fn first_output_example_prints_hi_and_exits_with_0() {
    // The reference program of Milestone 3a.1 (roadmap §5.1.1, criterion 1; decision 0017,
    // Examples): `putchar` is linked against the C library, and its output is flushed when the
    // program exits.
    let (compilation, status, stdout) = build_and_run_example("hi.bs");
    assert!(!compilation.has_errors().unwrap());
    assert_eq!(status, Some(0));
    assert_eq!(stdout, "Hi\n");
    // The extern function is `fn0` in the program table, and `main` calls it.
    let bir = bir(&compilation);
    assert!(
        bir.starts_with("extern function fn0 putchar(%1: I32) ~> I32;\n"),
        "{bir}"
    );
    assert!(
        bir_of_main(&compilation).contains("call const fn0(const 72: I32)"),
        "{bir}"
    );
}

/// A program that calls the extern function `backseat_undefined_function`, which no library
/// defines.
const UNRESOLVED_EXTERN_CALL: &str = "unsafe extern function backseat_undefined_function() ~> Unit;

function main() ~> I32 {
    unsafe {
        backseat_undefined_function();
        0
    }
}
";

#[test]
fn unresolved_extern_function_is_a_linker_error() {
    // `check` does not know the libraries' symbols; the linker reports the missing symbol at
    // `build` as `E0033` (decision 0017 §6).
    let project = Project::new("missing.bs", UNRESOLVED_EXTERN_CALL);
    let output = project.path("missing");
    let compilation = Compilation::load(&project.source).unwrap();
    assert!(!compilation.has_errors().unwrap());
    assert_eq!(compilation.diagnostics().unwrap(), []);

    let error = compilation.build(&project.options(&output)).unwrap_err();

    let DriverError::LinkerFailed { stderr, .. } = &error else {
        panic!("unexpected error: {error:?}");
    };
    assert!(
        stderr.contains("undefined symbol: backseat_undefined_function"),
        "{stderr}"
    );
    assert_eq!(error.code().as_str(), "E0033");
    assert!(error.to_string().starts_with("linking failed ("), "{error}");
    assert_eq!(project.files(), ["missing.bs"]);
    project.assert_temp_root_empty();
}

#[test]
fn unused_extern_function_does_not_need_a_definition() {
    // An unused extern declaration is lowered as an LLVM declaration without a use, which
    // references no symbol, so the linker does not look for it (decision 0017 §6).
    let text = "unsafe extern function backseat_undefined_function() ~> Unit;\n\n\
                function main() ~> I32 {\n    7\n}\n";
    assert_eq!(exit_code(text), 7);
}

#[test]
fn an_extern_call_in_an_unreached_function_keeps_the_differential_check() {
    // The fixture `codegen/extern-call-in-unreached-function`: only `shout` calls `putchar`,
    // and `main` never calls `shout`. The interpretation of `main` therefore returns and is
    // compared with the native run; it is not skipped as for a program that reaches an extern
    // call (decision 0017 §8), for which the fixture harness would accept any result.
    let (compilation, status, stdout) =
        build_and_run(&fixture("codegen/extern-call-in-unreached-function"));
    assert_eq!(status, Some(42));
    assert_eq!(stdout, "");
    assert_eq!(
        compilation.interpret_main().unwrap(),
        InterpretOutcome::Returned(42)
    );
    // The reference program reaches `putchar`, so its comparison is not applicable.
    let (hi, _, _) = build_and_run_example("hi.bs");
    assert_eq!(
        hi.interpret_main().unwrap(),
        InterpretOutcome::ExternCall {
            function: "putchar".to_owned()
        }
    );
}

#[test]
fn call_chain_across_functions() {
    let text = "\
function main() ~> I32 { three() }
function three() ~> I32 { two() }
function two() ~> I32 { one() }
function one() ~> I32 { 0x2A }
";
    assert_eq!(exit_code(text), 42);
}

#[test]
fn literals_in_every_base() {
    let program = |literal: &str| format!("function main() ~> I32 {{ {literal} }}\n");
    for (literal, expected) in [
        ("7", 7),
        ("0x2a", 42),
        ("0o52", 42),
        ("0b10_1010", 42),
        ("0", 0),
        // The exit status is the value modulo 256 (decision 0006, §1).
        ("256", 0),
        ("2_147_483_647", 255),
        ("0x7FFF_FFFF", 255),
    ] {
        assert_eq!(exit_code(&program(literal)), expected, "{literal}");
    }
}

#[test]
fn main_may_be_called_from_backseat_code() {
    let text = "\
function main() ~> I32 { forward() }
function forward() ~> I32 { 3 }
";
    assert_eq!(exit_code(text), 3);
}

// Constants of the ELF specification (System V ABI, generic and x86-64 supplements).

/// `ET_DYN` (shared object, also used for position-independent executables).
const ET_DYN: u16 = 3;
/// `EM_X86_64`.
const EM_X86_64: u16 = 62;
/// `PT_DYNAMIC`.
const PT_DYNAMIC: u32 = 2;
/// `PT_INTERP`.
const PT_INTERP: u32 = 3;
/// `DT_NULL`.
const DT_NULL: u64 = 0;
/// `DT_NEEDED`.
const DT_NEEDED: u64 = 1;
/// `DT_STRTAB`.
const DT_STRTAB: u64 = 5;
/// `DT_RPATH`.
const DT_RPATH: u64 = 15;
/// `DT_RUNPATH`.
const DT_RUNPATH: u64 = 29;
/// `DT_FLAGS_1`.
const DT_FLAGS_1: u64 = 0x6fff_fffb;
/// `DF_1_PIE`.
const DF_1_PIE: u64 = 0x0800_0000;

/// Reads a little-endian `u16` at `offset`.
fn u16_at(bytes: &[u8], offset: usize) -> u16 {
    u16::from_le_bytes(bytes[offset..offset + 2].try_into().unwrap())
}

/// Reads a little-endian `u32` at `offset`.
fn u32_at(bytes: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap())
}

/// Reads a little-endian `u64` at `offset`.
fn u64_at(bytes: &[u8], offset: usize) -> u64 {
    u64::from_le_bytes(bytes[offset..offset + 8].try_into().unwrap())
}

/// Converts a file offset or size from the ELF file to `usize`.
fn to_usize(value: u64) -> usize {
    usize::try_from(value).unwrap()
}

/// A program header (segment) of an ELF64 file.
struct Segment {
    /// `p_type`.
    kind: u32,
    /// `p_offset`.
    offset: usize,
    /// `p_vaddr`.
    address: u64,
    /// `p_filesz`.
    size: usize,
}

/// The program headers of the little-endian ELF64 file `elf`.
fn segments(elf: &[u8]) -> Vec<Segment> {
    let table = to_usize(u64_at(elf, 0x20)); // e_phoff
    let entry_size = usize::from(u16_at(elf, 0x36)); // e_phentsize
    let count = usize::from(u16_at(elf, 0x38)); // e_phnum
    (0..count)
        .map(|index| {
            let header = table + index * entry_size;
            Segment {
                kind: u32_at(elf, header),
                offset: to_usize(u64_at(elf, header + 0x08)),
                address: u64_at(elf, header + 0x10),
                size: to_usize(u64_at(elf, header + 0x20)),
            }
        })
        .collect()
}

/// The file offset of the virtual address `address`, which lies in one of `segments`.
fn file_offset(segments: &[Segment], address: u64) -> usize {
    let segment = segments
        .iter()
        .filter(|segment| segment.kind == 1) // PT_LOAD
        .find(|segment| {
            segment.address <= address && address < segment.address + segment.size as u64
        })
        .unwrap_or_else(|| panic!("address {address:#x} is not in a loaded segment"));
    segment.offset + to_usize(address - segment.address)
}

/// Reads the NUL-terminated string at `offset`.
fn string_at(bytes: &[u8], offset: usize) -> String {
    let rest = &bytes[offset..];
    let end = rest.iter().position(|&byte| byte == 0).unwrap();
    String::from_utf8(rest[..end].to_vec()).unwrap()
}

/// The entries of the dynamic section of the ELF64 file `elf`, as `(d_tag, d_val)` pairs up to
/// (excluding) `DT_NULL`.
fn dynamic_entries(elf: &[u8], segments: &[Segment]) -> Vec<(u64, u64)> {
    let dynamic = segments
        .iter()
        .find(|segment| segment.kind == PT_DYNAMIC)
        .expect("a dynamically linked executable has a dynamic segment");
    elf[dynamic.offset..dynamic.offset + dynamic.size]
        .as_chunks::<16>() // size of an Elf64_Dyn
        .0
        .iter()
        .map(|entry| (u64_at(entry, 0), u64_at(entry, 8)))
        .take_while(|&(tag, _)| tag != DT_NULL)
        .collect()
}

#[test]
fn gnu_executable_is_pie_linked_against_libc_without_runpath() {
    let (_project, executable) =
        build_executable_for(REFERENCE_PROGRAM, Target::x86_64_unknown_linux_gnu());
    let elf = std::fs::read(&executable).unwrap();

    assert_eq!(&elf[..4], b"\x7fELF", "ELF magic");
    assert_eq!(u16_at(&elf, 0x10), ET_DYN, "e_type of a PIE");
    assert_eq!(u16_at(&elf, 0x12), EM_X86_64, "e_machine");
    let segments = segments(&elf);
    let interpreter = segments
        .iter()
        .find(|segment| segment.kind == PT_INTERP)
        .expect("a dynamically linked executable has a program interpreter");
    assert!(
        string_at(&elf, interpreter.offset).ends_with("/ld-linux-x86-64.so.2"),
        "{}",
        string_at(&elf, interpreter.offset)
    );

    let entries = dynamic_entries(&elf, &segments);
    // The driver removes `NIX_LDFLAGS` from the linker's environment, so the Nix
    // `clang-wrapper` adds no `-rpath` (decision 0006, §7), and LLD adds none of its own.
    assert!(
        !entries
            .iter()
            .any(|(tag, _)| *tag == DT_RUNPATH || *tag == DT_RPATH),
        "unexpected RUNPATH/RPATH entries"
    );
    let flags = entries
        .iter()
        .find(|(tag, _)| *tag == DT_FLAGS_1)
        .map_or(0, |&(_, value)| value);
    assert_ne!(flags & DF_1_PIE, 0, "DT_FLAGS_1 contains DF_1_PIE");
    let strtab = entries
        .iter()
        .find(|(tag, _)| *tag == DT_STRTAB)
        .map(|&(_, address)| file_offset(&segments, address))
        .unwrap();
    let needed: Vec<String> = entries
        .iter()
        .filter(|(tag, _)| *tag == DT_NEEDED)
        .map(|&(_, offset)| string_at(&elf, strtab + to_usize(offset)))
        .collect();
    assert_eq!(needed, ["libc.so.6"]);
}

#[test]
fn musl_executable_is_static_pie_without_interpreter_or_libraries() {
    // The default target links a static position-independent executable (decision 0023, §4):
    // no program interpreter, no shared library, no `RUNPATH`; only the dynamic section that
    // `rcrt1.o` needs to relocate the executable itself.
    let (_project, executable) = build_executable(REFERENCE_PROGRAM);
    let elf = std::fs::read(&executable).unwrap();

    assert_eq!(&elf[..4], b"\x7fELF", "ELF magic");
    assert_eq!(u16_at(&elf, 0x10), ET_DYN, "e_type of a PIE");
    assert_eq!(u16_at(&elf, 0x12), EM_X86_64, "e_machine");
    let segments = segments(&elf);
    assert!(
        segments.iter().all(|segment| segment.kind != PT_INTERP),
        "a static executable has no program interpreter"
    );
    let entries = dynamic_entries(&elf, &segments);
    assert!(
        entries
            .iter()
            .all(|(tag, _)| ![DT_NEEDED, DT_RUNPATH, DT_RPATH].contains(tag)),
        "unexpected DT_NEEDED/RUNPATH/RPATH entries"
    );
    let flags = entries
        .iter()
        .find(|(tag, _)| *tag == DT_FLAGS_1)
        .map_or(0, |&(_, value)| value);
    assert_ne!(flags & DF_1_PIE, 0, "DT_FLAGS_1 contains DF_1_PIE");
}

#[test]
fn musl_relinks_are_byte_identical() {
    let (_first, first_executable) = build_executable(REFERENCE_PROGRAM);
    let (_second, second_executable) = build_executable(REFERENCE_PROGRAM);
    assert_eq!(
        std::fs::read(&first_executable).unwrap(),
        std::fs::read(&second_executable).unwrap()
    );
}

#[test]
fn gnu_target_builds_the_reference_programs() {
    // Smoke test of the dynamic option (decision 0023, §1): `answer` and `hi` on
    // `x86_64-unknown-linux-gnu`, linked with `clang` as in decision 0006.
    let gnu = Target::x86_64_unknown_linux_gnu();
    let (_, status, _) = build_and_run_for(&example("answer.bs"), gnu);
    assert_eq!(status, Some(42));
    let (_, status, stdout) = build_and_run_for(&example("hi.bs"), gnu);
    assert_eq!(status, Some(0));
    assert_eq!(stdout, "Hi\n");
}

/// Runs the executable `program` with `unshare` as `/program` in a new root directory that
/// contains nothing else: no `/nix`, no `/lib`, no `/usr`. The new user and mount namespaces let
/// an unprivileged user change the root directory. Returns the exit status and the standard
/// output and standard error.
fn run_in_empty_root(program: &Path) -> (ExitStatus, String, String) {
    let root = TempDir::new().unwrap();
    std::fs::copy(program, root.path().join("program")).unwrap();
    let output = Command::new("unshare")
        .args(["--user", "--map-root-user", "--mount", "--root"])
        .arg(root.path())
        .arg("/program")
        .stdin(Stdio::null())
        .output()
        .unwrap();
    (
        output.status,
        String::from_utf8_lossy(&output.stdout).into_owned(),
        String::from_utf8_lossy(&output.stderr).into_owned(),
    )
}

#[test]
fn empty_root_runs_only_the_static_executable() {
    // The acceptance check of decision 0023: a musl executable runs where nothing but itself
    // exists, so it does not depend on the Nix store or any other file of the build machine.
    let (_project, executable) = build_executable(include_str!("../../../examples/hi.bs"));
    let (status, stdout, stderr) = run_in_empty_root(&executable);
    assert_eq!(status.code(), Some(0), "{stderr}");
    assert_eq!(stdout, "Hi\n");

    // Control: the dynamic executable of the gnu target cannot start there, because its
    // program interpreter in the Nix store is missing. This shows that the root is empty.
    let (_project, executable) = build_executable_for(
        include_str!("../../../examples/hi.bs"),
        Target::x86_64_unknown_linux_gnu(),
    );
    let (status, stdout, stderr) = run_in_empty_root(&executable);
    assert!(!status.success(), "{stdout}");
    assert_eq!(stdout, "");
    assert!(
        stderr.contains("No such file or directory"),
        "unshare reports the missing interpreter: {stderr}"
    );
}

#[test]
fn failing_program_returns_diagnostics_and_writes_nothing() {
    let project = Project::new(
        "mismatch.bs",
        "function answer() ~> I32 { 42 }\nfunction main() ~> I32 { answer }\n",
    );
    let output = project.path("mismatch");
    let compilation = Compilation::load(&project.source).unwrap();

    let outcome = compilation.build(&project.options(&output)).unwrap();

    assert_eq!(outcome, BuildOutcome::HasErrors);
    let codes: Vec<_> = compilation
        .diagnostics()
        .unwrap()
        .iter()
        .map(|diagnostic| diagnostic.code().map(|code| code.as_str().to_owned()))
        .collect();
    assert_eq!(codes, [Some("E0012".to_owned())]);
    assert!(!output.exists());
    assert_eq!(project.files(), ["mismatch.bs"]);
    project.assert_temp_root_empty();
}

#[test]
fn failed_compile_time_evaluation_returns_diagnostics_and_writes_nothing() {
    let project = Project::new("recursion.bs", RECURSION);
    let output = project.path("recursion");
    let compilation = Compilation::load(&project.source).unwrap();

    let outcome = compilation.build(&project.options(&output)).unwrap();

    assert_eq!(outcome, BuildOutcome::HasErrors);
    let codes: Vec<_> = compilation
        .diagnostics()
        .unwrap()
        .iter()
        .map(|diagnostic| diagnostic.code().map(|code| code.as_str().to_owned()))
        .collect();
    assert_eq!(codes, [Some("E0043".to_owned())]);
    assert!(!output.exists());
    assert_eq!(project.files(), ["recursion.bs"]);
    project.assert_temp_root_empty();
}

#[test]
fn syntax_error_stops_before_llvm_and_linking() {
    let project = Project::new("broken.bs", "function main() ~> I32 { 42\n");
    let compilation = Compilation::load(&project.source).unwrap();
    // Missing linkers and a missing musl directory would fail the build if the driver tried
    // to link.
    let options = BuildOptions {
        linker: LinkerDriver::new(project.path("no-such-linker")),
        lld: Lld::new(project.path("no-such-lld")),
        musl_dir: None,
        ..project.options(project.path("broken"))
    };

    assert_eq!(
        compilation.build(&options).unwrap(),
        BuildOutcome::HasErrors
    );
    assert!(compilation.has_errors().unwrap());
    assert_eq!(project.files(), ["broken.bs"]);
    project.assert_temp_root_empty();
}

#[test]
fn missing_linker_path_is_structured_error() {
    let project = Project::new("answer.bs", REFERENCE_PROGRAM);
    let linker = project.path("missing").join("clang");
    let output = project.path("answer");
    let options = BuildOptions {
        target: Target::x86_64_unknown_linux_gnu(),
        linker: LinkerDriver::new(&linker),
        ..project.options(&output)
    };

    let error = project.build(&options).unwrap_err();

    assert!(
        matches!(&error, DriverError::LinkerNotFound { program } if *program == linker),
        "{error:?}"
    );
    assert_eq!(
        error.to_string(),
        format!(
            "linker driver `{}` not found; install Clang and LLD or set BACKSEAT_LINKER",
            linker.display()
        )
    );
    assert!(!output.exists());
    project.assert_temp_root_empty();
}

#[test]
fn missing_linker_name_is_structured_error() {
    let project = Project::new("answer.bs", REFERENCE_PROGRAM);
    let options = BuildOptions {
        target: Target::x86_64_unknown_linux_gnu(),
        linker: LinkerDriver::new("backseat-test-no-such-linker-driver"),
        ..project.options(project.path("answer"))
    };

    let error = project.build(&options).unwrap_err();

    assert_eq!(
        error.to_string(),
        "linker driver `backseat-test-no-such-linker-driver` not found; install Clang and LLD or set BACKSEAT_LINKER"
    );
    project.assert_temp_root_empty();
}

#[test]
fn missing_lld_is_structured_error() {
    let project = Project::new("answer.bs", REFERENCE_PROGRAM);
    let output = project.path("answer");
    for lld in [
        project.path("missing").join("ld.lld"),
        PathBuf::from("backseat-test-no-such-lld"),
    ] {
        let options = BuildOptions {
            lld: Lld::new(&lld),
            ..project.options(&output)
        };

        let error = project.build(&options).unwrap_err();

        assert!(
            matches!(&error, DriverError::LldNotFound { program } if *program == lld),
            "{error:?}"
        );
        assert_eq!(
            error.to_string(),
            format!(
                "linker `{}` not found; install LLD or set BACKSEAT_LLD, or reinstall backseat",
                lld.display()
            )
        );
        assert_eq!(error.code().as_str(), "E0032");
        assert!(!output.exists());
        project.assert_temp_root_empty();
    }
}

#[test]
fn missing_musl_dir_is_structured_error() {
    let project = Project::new("answer.bs", REFERENCE_PROGRAM);
    let output = project.path("answer");
    let options = BuildOptions {
        musl_dir: None,
        ..project.options(&output)
    };

    let error = project.build(&options).unwrap_err();

    assert!(
        matches!(&error, DriverError::MuslDirNotSet { target } if *target == Target::x86_64_unknown_linux_musl()),
        "{error:?}"
    );
    assert_eq!(
        error.to_string(),
        "the target `x86_64-unknown-linux-musl` needs the musl C library; set BACKSEAT_MUSL_DIR \
         to the directory with its `rcrt1.o`, `crti.o`, `crtn.o` and `libc.a`, or reinstall \
         backseat"
    );
    assert_eq!(error.code().as_str(), "E0032");
    assert_eq!(project.files(), ["answer.bs"]);
    project.assert_temp_root_empty();

    // The glibc target does not need it.
    let options = BuildOptions {
        target: Target::x86_64_unknown_linux_gnu(),
        ..options
    };
    assert_eq!(
        project.build(&options).unwrap(),
        BuildOutcome::Executable(output.clone())
    );
    assert_eq!(run(&output).code(), Some(42));
}

#[test]
fn musl_dir_without_the_c_library_is_a_linker_error() {
    let project = Project::new("answer.bs", REFERENCE_PROGRAM);
    let output = project.path("answer");
    let empty = TempDir::new().unwrap();
    let options = BuildOptions {
        musl_dir: Some(empty.path().to_owned()),
        ..project.options(&output)
    };

    let error = project.build(&options).unwrap_err();

    let DriverError::LinkerFailed { stderr, .. } = &error else {
        panic!("unexpected error: {error:?}");
    };
    let start_object = empty.path().join("rcrt1.o");
    assert!(
        stderr.contains(&start_object.display().to_string()),
        "the linker names the missing file: {stderr}"
    );
    assert_eq!(error.code().as_str(), "E0033");
    assert!(!output.exists());
    project.assert_temp_root_empty();
}

#[test]
fn unexecutable_linker_is_spawn_error() {
    let project = Project::new("answer.bs", REFERENCE_PROGRAM);
    // A directory cannot be executed.
    let linker = project.path("linker-dir");
    std::fs::create_dir(&linker).unwrap();
    let prefix = format!("cannot run the linker `{}`: ", linker.display());

    // The glibc target's message is unchanged.
    let options = BuildOptions {
        target: Target::x86_64_unknown_linux_gnu(),
        linker: LinkerDriver::new(&linker),
        ..project.options(project.path("answer"))
    };
    let error = project.build(&options).unwrap_err();
    let DriverError::LinkerSpawn { program, source } = &error else {
        panic!("unexpected error: {error:?}");
    };
    assert_eq!(program, linker.as_os_str());
    assert_eq!(source.kind(), std::io::ErrorKind::PermissionDenied);
    assert_eq!(error.to_string(), format!("{prefix}{source}"));
    assert_eq!(error.code().as_str(), "E0032");
    project.assert_temp_root_empty();

    // The musl target's message ends with the reinstall hint (decision
    // 0030-distributable-compiler, §14).
    let options = BuildOptions {
        lld: Lld::new(&linker),
        ..project.options(project.path("answer"))
    };
    let error = project.build(&options).unwrap_err();
    let DriverError::LldSpawn { program, source } = &error else {
        panic!("unexpected error: {error:?}");
    };
    assert_eq!(program, linker.as_os_str());
    assert_eq!(source.kind(), std::io::ErrorKind::PermissionDenied);
    assert_eq!(
        error.to_string(),
        format!("{prefix}{source}; reinstall backseat")
    );
    assert_eq!(error.code().as_str(), "E0032");
    project.assert_temp_root_empty();
}

#[test]
fn linker_failure_reports_command_status_and_stderr() {
    let project = Project::new("answer.bs", REFERENCE_PROGRAM);
    // LLD cannot create the output in a directory that does not exist.
    let output = project.path("missing-directory").join("answer");
    for (target, prefix, suffix) in [
        (
            Target::x86_64_unknown_linux_musl(),
            "ld.lld -static -pie --no-dynamic-linker -o ".to_owned(),
            "crtn.o",
        ),
        (
            Target::x86_64_unknown_linux_gnu(),
            "clang --target=x86_64-unknown-linux-gnu -fuse-ld=lld -pie -o ".to_owned(),
            ".o",
        ),
    ] {
        let options = BuildOptions {
            target,
            ..project.options(&output)
        };
        let error = project.build(&options).unwrap_err();
        check_linker_failure(&project, &error, &output, &prefix, suffix);
    }
}

/// Checks that `error` is the linker failure of building `project` into `output`, whose command
/// starts with `prefix` and ends with `suffix`.
fn check_linker_failure(
    project: &Project,
    error: &DriverError,
    output: &Path,
    prefix: &str,
    suffix: &str,
) {
    let DriverError::LinkerFailed {
        command,
        status,
        stderr,
    } = error
    else {
        panic!("unexpected error: {error:?}");
    };
    assert!(!status.success());
    assert!(command.starts_with(prefix), "{command}");
    assert!(command.contains(&output.display().to_string()), "{command}");
    assert!(command.ends_with(suffix), "{command}");
    assert!(
        stderr.contains(&output.display().to_string()),
        "the linker's stderr names the output: {stderr}"
    );
    let message = error.to_string();
    assert!(message.starts_with("linking failed ("), "{message}");
    assert!(message.contains(stderr.as_str()), "{message}");
    assert!(!output.exists());
    assert_eq!(project.files(), ["answer.bs"]);
    project.assert_temp_root_empty();
}

#[test]
fn output_equal_to_input_is_rejected() {
    let project = Project::new("answer.bs", REFERENCE_PROGRAM);
    // The same file through a different spelling of its path.
    let output = project.dir.path().join(".").join("answer.bs");

    let error = project.build(&project.options(&output)).unwrap_err();

    assert!(
        matches!(&error, DriverError::OutputIsInput { path } if *path == output),
        "{error:?}"
    );
    assert_eq!(
        error.to_string(),
        format!(
            "the output path {} is the source file itself; specify a different output path",
            output.display()
        )
    );
    assert_eq!(
        std::fs::read_to_string(&project.source).unwrap(),
        REFERENCE_PROGRAM
    );
    project.assert_temp_root_empty();
}

#[test]
fn output_through_symbolic_link_to_input_is_rejected() {
    let project = Project::new("answer.bs", REFERENCE_PROGRAM);
    let link = project.path("answer");
    std::os::unix::fs::symlink(&project.source, &link).unwrap();

    let error = project.build(&project.options(&link)).unwrap_err();

    assert!(
        matches!(error, DriverError::OutputIsInput { .. }),
        "{error:?}"
    );
    assert_eq!(
        std::fs::read_to_string(&project.source).unwrap(),
        REFERENCE_PROGRAM
    );
}

#[test]
fn existing_output_is_replaced() {
    let project = Project::new("answer.bs", REFERENCE_PROGRAM);
    let output = project.path("answer");
    std::fs::write(&output, "stale").unwrap();

    project.build(&project.options(&output)).unwrap();

    assert_eq!(run(&output).code(), Some(42));
}

#[test]
fn default_output_is_next_to_the_source_file() {
    // Decision 0025 §2 (owner R8.6): the default output of a single file is its stem next to it,
    // not in the working directory.
    let project = Project::new("answer.bs", REFERENCE_PROGRAM);
    let options = BuildOptions {
        output: None,
        ..project.options(PathBuf::new())
    };

    let outcome = project.build(&options).unwrap();

    let output = project.path("answer");
    assert_eq!(outcome, BuildOutcome::Executable(output.clone()));
    assert_eq!(project.files(), ["answer", "answer.bs"]);
    assert_eq!(run(&output).code(), Some(42));
    project.assert_temp_root_empty();
}

#[test]
fn a_default_output_that_is_a_directory_is_rejected() {
    let project = Project::new("answer.bs", REFERENCE_PROGRAM);
    std::fs::create_dir(project.path("answer")).unwrap();
    let options = BuildOptions {
        output: None,
        ..project.options(PathBuf::new())
    };

    let error = project.build(&options).unwrap_err();

    assert!(
        matches!(&error, DriverError::OutputIsDirectory { path } if *path == project.path("answer")),
        "{error:?}"
    );
    assert_eq!(error.code().as_str(), "E0030");
    assert_eq!(
        error.to_string(),
        format!(
            "the output path {} is an existing directory",
            project.path("answer").display()
        )
    );
    assert_eq!(error.help(), Some("choose the output path with `-o`"));
    project.assert_temp_root_empty();
}

/// A project directory with `project.bs` (`project demo;`) and the modules `src/main.bs`, which
/// calls `helper::answer`, and `src/helper.bs`; and the root of the driver's temporary
/// directories.
struct ProjectTree {
    /// The project directory.
    dir: TempDir,
    /// The directory passed as [`BuildOptions::temp_root`].
    temp_root: TempDir,
}

impl ProjectTree {
    /// Creates the project.
    fn new() -> Self {
        let tree = Self {
            dir: TempDir::new().unwrap(),
            temp_root: TempDir::new().unwrap(),
        };
        tree.write("project.bs", "project demo;\n");
        tree.write(
            "src/main.bs",
            "import helper::answer;\n\nfunction main() ~> I32 {\n    answer()\n}\n",
        );
        tree.write(
            "src/helper.bs",
            "export function answer() ~> I32 {\n    42\n}\n",
        );
        tree
    }

    /// The path `relative` in the project directory.
    fn path(&self, relative: &str) -> PathBuf {
        self.dir.path().join(relative)
    }

    /// Writes the file `relative` with `text`, creating its directories.
    fn write(&self, relative: &str, text: &str) {
        let path = self.path(relative);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    /// The build options with the output `output` (`None` for the default).
    fn options(&self, output: Option<PathBuf>) -> BuildOptions {
        BuildOptions {
            output,
            temp_root: Some(self.temp_root.path().to_owned()),
            ..default_options()
        }
    }

    /// Loads the project and builds it with `options`.
    fn build(&self, options: &BuildOptions) -> Result<BuildOutcome, DriverError> {
        Compilation::load_project(self.dir.path())
            .unwrap()
            .build(options)
    }
}

#[test]
fn a_project_is_built_into_build_named_by_the_project() {
    let tree = ProjectTree::new();

    let outcome = tree.build(&tree.options(None)).unwrap();

    let output = tree.path("build/demo");
    assert_eq!(outcome, BuildOutcome::Executable(output.clone()));
    assert_eq!(run(&output).code(), Some(42));
    // An existing `build/` is used as it is.
    std::fs::remove_file(&output).unwrap();
    tree.build(&tree.options(None)).unwrap();
    assert_eq!(run(&output).code(), Some(42));
}

#[test]
fn a_project_with_an_output_option_writes_there_only() {
    let tree = ProjectTree::new();
    let output = tree.path("program");

    let outcome = tree.build(&tree.options(Some(output.clone()))).unwrap();

    assert_eq!(outcome, BuildOutcome::Executable(output.clone()));
    assert_eq!(run(&output).code(), Some(42));
    assert!(!tree.path("build").exists());
}

#[test]
fn a_project_names_its_llvm_module_after_the_project() {
    let tree = ProjectTree::new();
    let compilation = Compilation::load_project(tree.dir.path()).unwrap();
    let DumpOutcome::Text(llvm_ir) = compilation
        .dump(DumpStage::LlvmIr, Target::x86_64_unknown_linux_musl())
        .unwrap()
    else {
        panic!("no LLVM IR");
    };
    assert!(llvm_ir.starts_with("; ModuleID = 'demo'\n"), "{llvm_ir}");
}

#[test]
fn invalid_output_paths_of_a_project_are_rejected() {
    // `build` that is a file.
    let tree = ProjectTree::new();
    tree.write("build", "");
    let error = tree.build(&tree.options(None)).unwrap_err();
    assert!(
        matches!(&error, DriverError::BuildDirectoryIsFile { path } if *path == tree.path("build")),
        "{error:?}"
    );
    assert_eq!(error.code().as_str(), "E0030");
    assert_eq!(
        error.to_string(),
        format!(
            "the build directory {} is a file",
            tree.path("build").display()
        )
    );
    assert_eq!(error.help(), Some("choose the output path with `-o`"));

    // `build/demo` that is a directory.
    let tree = ProjectTree::new();
    std::fs::create_dir_all(tree.path("build/demo")).unwrap();
    let error = tree.build(&tree.options(None)).unwrap_err();
    assert!(
        matches!(&error, DriverError::OutputIsDirectory { path } if *path == tree.path("build/demo")),
        "{error:?}"
    );
    assert_eq!(error.help(), Some("choose the output path with `-o`"));

    // `project.bs` or a module as the output.
    let tree = ProjectTree::new();
    for relative in ["project.bs", "src/helper.bs"] {
        let output = tree.path(relative);
        let error = tree.build(&tree.options(Some(output.clone()))).unwrap_err();
        assert!(
            matches!(&error, DriverError::OutputIsProjectFile { path } if *path == output),
            "{error:?}"
        );
        assert_eq!(error.code().as_str(), "E0030");
        assert_eq!(
            error.to_string(),
            format!(
                "the output path {} is a source file of the project; specify a different output \
                 path",
                output.display()
            )
        );
        assert_eq!(error.help(), None);
    }
    assert_eq!(
        std::fs::read_to_string(tree.path("project.bs")).unwrap(),
        "project demo;\n"
    );
}

#[test]
fn a_build_directory_that_cannot_be_created_is_e0030() {
    use std::os::unix::fs::PermissionsExt as _;
    let tree = ProjectTree::new();
    let locked = tree.path("locked");
    std::fs::create_dir(&locked).unwrap();
    std::fs::write(locked.join("project.bs"), "project demo;\n").unwrap();
    std::fs::create_dir(locked.join("src")).unwrap();
    std::fs::write(
        locked.join("src/main.bs"),
        "function main() ~> I32 {\n    0\n}\n",
    )
    .unwrap();
    let compilation = Compilation::load_project(&locked).unwrap();
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o555)).unwrap();
    let probe = locked.join("probe");
    if std::fs::write(&probe, "").is_ok() {
        // The tests run with privileges that ignore permissions.
        std::fs::remove_file(probe).unwrap();
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o755)).unwrap();
        return;
    }
    let error = compilation.build(&tree.options(None)).unwrap_err();
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o755)).unwrap();
    assert!(
        matches!(&error, DriverError::CreateBuildDirectory { path, .. } if *path == locked.join("build")),
        "{error:?}"
    );
    assert_eq!(error.code().as_str(), "E0030");
    assert!(
        error.to_string().starts_with(&format!(
            "cannot create the build directory {}: ",
            locked.join("build").display()
        )),
        "{error}"
    );
}

#[test]
fn a_project_with_errors_writes_nothing() {
    let tree = ProjectTree::new();
    tree.write("src/Bad.bs", "");
    let outcome = tree.build(&tree.options(None)).unwrap();
    assert_eq!(outcome, BuildOutcome::HasErrors);
    assert!(!tree.path("build").exists());

    let tree = ProjectTree::new();
    tree.write("project.bs", "// no declaration\n");
    let compilation = Compilation::load_project(tree.dir.path()).unwrap();
    assert_eq!(compilation.project_name(), None);
    assert_eq!(
        compilation.build(&tree.options(None)).unwrap(),
        BuildOutcome::HasErrors
    );
    assert!(!tree.path("build").exists());
}

#[test]
fn unusable_temp_root_is_reported() {
    let project = Project::new("answer.bs", REFERENCE_PROGRAM);
    let root = project.path("missing-temp-root");
    let output = project.path("answer");
    let options = BuildOptions {
        temp_root: Some(root.clone()),
        ..project.options(&output)
    };

    let error = project.build(&options).unwrap_err();

    let DriverError::CreateTempDir {
        root: error_root,
        source,
    } = &error
    else {
        panic!("unexpected error: {error:?}");
    };
    assert_eq!(error_root, &root);
    assert_eq!(source.kind(), std::io::ErrorKind::NotFound);
    assert!(
        error.to_string().starts_with(&format!(
            "cannot create a temporary directory in {}: ",
            root.display()
        )),
        "{error}"
    );
    assert!(!output.exists());
}
