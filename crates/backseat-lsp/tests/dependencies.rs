//! The language server builds without LLVM and without the interpreter
//! (development guide §2.2): the dependency tree of `backseat-lsp`, as
//! printed by `cargo tree`, contains neither `inkwell` nor `llvm-sys` nor
//! `backseat-interpreter`, also with the formatter (decision 0018, §4).
#![cfg(test)]

use std::path::Path;
use std::process::Command;

#[test]
fn dependency_tree_contains_no_llvm_bindings_and_no_interpreter() {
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
        .args(["--package", "backseat-lsp", "--manifest-path"])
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
    assert!(packages.contains(&"backseat-lsp"), "{tree}");
    assert!(packages.contains(&"backseat-ide"), "{tree}");
    assert!(packages.contains(&"backseat-fmt"), "{tree}");
    for forbidden in ["inkwell", "llvm-sys", "backseat-interpreter"] {
        assert!(!packages.contains(&forbidden), "{forbidden} in:\n{tree}");
    }
}
