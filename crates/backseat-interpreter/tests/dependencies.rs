//! The interpreter depends on shared representations and the host interface only
//! (development guide §2.2, decision 0010 §1): the dependency tree of
//! `backseat-interpreter`, as printed by `cargo tree`, contains neither the semantic
//! database, the AST, the syntax crate nor LLVM bindings. Token sequences don't change this
//! (decision 0016 §2): the interpreter sees them only as handles of `backseat-ir`, never as
//! tokens of `backseat-syntax` or literals of `backseat-ast`.
#![cfg(test)]

use std::path::Path;
use std::process::Command;

#[test]
fn dependency_tree_contains_only_shared_representations() {
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../Cargo.toml");
    let output = Command::new(env!("CARGO"))
        .args([
            "tree",
            "--locked",
            "--offline",
            "--prefix",
            "none",
            "--edges",
            "all",
        ])
        .args(["--package", "backseat-interpreter", "--manifest-path"])
        .arg(&manifest)
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "cargo tree failed: {stderr}");

    let tree = String::from_utf8(output.stdout).unwrap();
    let packages: Vec<&str> = tree
        .lines()
        .filter_map(|line| line.split_whitespace().next())
        .collect();
    // The tree is not empty: it lists the crate and its dependencies.
    assert!(packages.contains(&"backseat-interpreter"), "{tree}");
    assert!(packages.contains(&"backseat-ir"), "{tree}");
    for forbidden in [
        "backseat-sema",
        "backseat-ast",
        "backseat-syntax",
        "inkwell",
        "llvm-sys",
    ] {
        assert!(!packages.contains(&forbidden), "{forbidden} in:\n{tree}");
    }
}
