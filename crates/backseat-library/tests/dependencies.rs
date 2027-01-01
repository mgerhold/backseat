//! The library crate stays small (decision 0033, §12; development guide §2.2): its dependency
//! tree, as printed by `cargo tree`, contains no other crate of the workspace than
//! `backseat-base`, `backseat-diagnostics` and `backseat-syntax`, and neither `inkwell` nor
//! `llvm-sys`.
#![cfg(test)]

use std::path::Path;
use std::process::Command;

#[test]
fn dependency_tree_contains_only_base_diagnostics_and_syntax() {
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../Cargo.toml");
    let output = Command::new(env!("CARGO"))
        .args([
            "tree",
            "--locked",
            "--offline",
            "--prefix",
            "none",
            "--edges",
            "normal,build",
        ])
        .args(["--package", "backseat-library", "--manifest-path"])
        .arg(&manifest)
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "cargo tree failed: {stderr}");

    let tree = String::from_utf8(output.stdout).unwrap();
    let mut workspace: Vec<&str> = tree
        .lines()
        .filter_map(|line| line.split_whitespace().next())
        .filter(|package| package.starts_with("backseat-"))
        .collect();
    workspace.sort_unstable();
    workspace.dedup();
    assert_eq!(
        workspace,
        [
            "backseat-base",
            "backseat-diagnostics",
            "backseat-library",
            "backseat-syntax"
        ],
        "{tree}"
    );
    for forbidden in ["inkwell", "llvm-sys"] {
        assert!(!tree.contains(forbidden), "{forbidden} in:\n{tree}");
    }
}
