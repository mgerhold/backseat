//! `backseat-library` depends only on `backseat-base`, `backseat-diagnostics` and
//! `backseat-syntax` among the workspace's crates, and on neither LLVM nor the interpreter
//! (decision 0033-core-library-and-prelude, §12; development guide §2.2): its normal dependency
//! tree, as printed by `cargo tree`, contains no other `backseat-` crate and neither `inkwell`
//! nor `llvm-sys`.
#![cfg(test)]

use std::path::Path;
use std::process::Command;

#[test]
fn dependency_tree_contains_only_the_allowed_crates() {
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
    let packages: Vec<&str> = tree
        .lines()
        .filter_map(|line| line.split_whitespace().next())
        .collect();
    assert!(packages.contains(&"backseat-library"), "{tree}");
    assert!(packages.contains(&"backseat-syntax"), "{tree}");
    let allowed = [
        "backseat-library",
        "backseat-base",
        "backseat-diagnostics",
        "backseat-syntax",
    ];
    for package in &packages {
        if package.starts_with("backseat-") {
            assert!(allowed.contains(package), "{package} in:\n{tree}");
        }
    }
    for forbidden in ["inkwell", "llvm-sys"] {
        assert!(!packages.contains(&forbidden), "{forbidden} in:\n{tree}");
    }
}
