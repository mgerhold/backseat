//! The differential test of dependency tracking (decision 0027-dependency-tracking-and-invalidation,
//! §13): every fixture under the repository's `tests/` directory and every example under
//! `examples/` is compiled twice, once with dependency tracking and once with conservative
//! invalidation ([`Compilation::set_conservative_invalidation`]), in which every event of the
//! construction discards every derived result. Dependency tracking is not observable, so both
//! runs must give the same AST dump, BIR dump, BIR dump with the compile-time evaluation units,
//! diagnostics, error status and interpretation of `main`.
//!
//! The test does not build executables: the fixture harness (`fixtures.rs`) checks the native
//! results, and the back end only reads the BIR compared here.
#![cfg(test)]

use std::fmt::Debug;
use std::fs;
use std::path::{Path, PathBuf};

use backseat_driver::{Compilation, DEFAULT_TARGET, DriverError, DumpStage};

/// The repository root, as seen from this crate's manifest directory.
fn repository_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// An input of the comparison: a single source file or a project directory.
#[derive(Debug)]
struct Input {
    /// The path of the source file or of the project directory.
    path: PathBuf,
    /// Whether `path` is a project.
    is_project: bool,
}

impl Input {
    /// Loads the input into a new compilation.
    fn load(&self) -> Result<Compilation, DriverError> {
        if self.is_project {
            Compilation::load_project(&self.path)
        } else {
            Compilation::load(&self.path)
        }
    }
}

/// Every fixture and every example.
fn inputs() -> Vec<Input> {
    let root = repository_root();
    let mut inputs: Vec<Input> = backseat_fixtures::discover(&root.join("tests"))
        .expect("the fixtures can be discovered")
        .iter()
        .map(|discovered| {
            let fixture = discovered.load().expect("the fixture can be loaded");
            Input {
                path: fixture.source_path().to_owned(),
                is_project: fixture.is_project(),
            }
        })
        .collect();
    let mut examples: Vec<PathBuf> = fs::read_dir(root.join("examples"))
        .expect("the examples can be listed")
        .map(|entry| entry.expect("the example can be read").path())
        .collect();
    examples.sort();
    for path in examples {
        if path.is_dir() {
            inputs.push(Input {
                path,
                is_project: true,
            });
        } else if path.extension().is_some_and(|extension| extension == "bs") {
            inputs.push(Input {
                path,
                is_project: false,
            });
        }
    }
    inputs
}

/// Formats a result for the comparison.
fn text<T: Debug>(result: &Result<T, DriverError>) -> String {
    format!("{result:?}")
}

/// The observable results of `input` in one mode, each as its `Debug` text, labeled.
fn observe(input: &Input, conservative: bool) -> Vec<(&'static str, String)> {
    let mut compilation = input.load().expect("the input can be loaded");
    compilation.set_conservative_invalidation(conservative);
    vec![
        (
            "dump ast",
            text(&compilation.dump(DumpStage::Ast, DEFAULT_TARGET)),
        ),
        (
            "dump bir",
            text(&compilation.dump(DumpStage::Bir, DEFAULT_TARGET)),
        ),
        (
            "dump bir --comptime",
            text(&compilation.dump(DumpStage::BirWithComptime, DEFAULT_TARGET)),
        ),
        ("diagnostics", text(&compilation.diagnostics())),
        ("has errors", text(&compilation.has_errors())),
        ("interpret main", text(&compilation.interpret_main())),
    ]
}

#[test]
fn dependency_tracking_and_conservative_invalidation_give_the_same_results() {
    let inputs = inputs();
    assert!(
        inputs.len() > 10,
        "the fixtures and examples were found: {inputs:?}"
    );
    let mut differences = Vec::new();
    for input in &inputs {
        let tracked = observe(input, false);
        let conservative = observe(input, true);
        for ((label, tracked), (_, conservative)) in tracked.iter().zip(&conservative) {
            if tracked != conservative {
                differences.push(format!(
                    "{}: {label}\n  tracked:      {tracked}\n  conservative: {conservative}",
                    input.path.display()
                ));
            }
        }
    }
    assert!(differences.is_empty(), "{}", differences.join("\n"));
}

#[test]
fn conservative_invalidation_can_be_switched_off_again() {
    let input = Input {
        path: repository_root().join("examples/inject-answer.bs"),
        is_project: false,
    };
    let mut compilation = input.load().expect("the example can be loaded");
    compilation.set_conservative_invalidation(true);
    let conservative = text_of_bir(&compilation);
    compilation.set_conservative_invalidation(false);
    assert_eq!(text_of_bir(&compilation), conservative);
}

/// The BIR dump of `compilation` with its compile-time evaluation units.
fn text_of_bir(compilation: &Compilation) -> String {
    format!(
        "{:?}",
        compilation.dump(DumpStage::BirWithComptime, DEFAULT_TARGET)
    )
}
