//! The IDE services build without LLVM and without a direct dependency on the interpreter
//! (development guide §2.2, decision 0028-ide-semantic-services, §13): the dependency tree of `backseat-ide`, as printed by `cargo tree`, contains
//! neither `inkwell` nor `llvm-sys`, and its direct dependencies do not include
//! `backseat-interpreter`, which it reaches only through `backseat-sema`'s queries.
#![cfg(test)]

use std::path::Path;
use std::process::Command;

/// The package names of the dependency tree of `backseat-ide`, down to `depth` levels if given.
fn packages(depth: Option<u32>) -> Vec<String> {
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../Cargo.toml");
    let mut command = Command::new(env!("CARGO"));
    command.args([
        "tree",
        "--locked",
        "--offline",
        "--prefix",
        "none",
        "--edges",
        "all",
    ]);
    if let Some(depth) = depth {
        command.args(["--depth", &depth.to_string()]);
    }
    let output = command
        .args(["--package", "backseat-ide", "--manifest-path"])
        .arg(&manifest)
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "cargo tree failed: {stderr}");
    String::from_utf8(output.stdout)
        .unwrap()
        .lines()
        .filter_map(|line| line.split_whitespace().next())
        .map(str::to_owned)
        .collect()
}

#[test]
fn dependency_tree_contains_no_llvm_bindings() {
    let tree = packages(None);
    // The tree is not empty: it lists the crate and its dependencies.
    for expected in [
        "backseat-ide",
        "backseat-syntax",
        "backseat-fmt",
        "backseat-sema",
        "backseat-project",
    ] {
        assert!(
            tree.iter().any(|package| package == expected),
            "{expected} not in {tree:?}"
        );
    }
    for forbidden in ["inkwell", "llvm-sys"] {
        assert!(
            !tree.iter().any(|package| package == forbidden),
            "{forbidden} in {tree:?}"
        );
    }
}

#[test]
fn direct_dependencies_do_not_include_the_interpreter() {
    let direct = packages(Some(1));
    assert!(
        direct.iter().any(|package| package == "backseat-sema"),
        "{direct:?}"
    );
    assert!(
        !direct
            .iter()
            .any(|package| package == "backseat-interpreter"),
        "{direct:?}"
    );
    // The interpreter is in the tree, through `backseat-sema`.
    assert!(
        packages(None)
            .iter()
            .any(|package| package == "backseat-interpreter")
    );
}
