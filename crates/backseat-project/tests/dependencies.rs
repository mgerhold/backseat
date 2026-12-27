//! Project loading builds without LLVM (decision 0028-ide-semantic-services, §2; development
//! guide §2.2): the dependency tree of `backseat-project`, as printed by `cargo tree`, contains
//! neither `inkwell` nor `llvm-sys`, so the language server can load projects.
#![cfg(test)]

use std::path::Path;
use std::process::Command;

#[test]
fn dependency_tree_contains_no_llvm_bindings() {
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
        .args(["--package", "backseat-project", "--manifest-path"])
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
    assert!(packages.contains(&"backseat-project"), "{tree}");
    assert!(packages.contains(&"backseat-sema"), "{tree}");
    for forbidden in ["inkwell", "llvm-sys", "backseat-codegen-llvm"] {
        assert!(!packages.contains(&forbidden), "{forbidden} in:\n{tree}");
    }
}
