//! Tests that run the built `backseat` executable.

use std::process::Command;

#[test]
fn exits_successfully_without_arguments() {
    let status = Command::new(env!("CARGO_BIN_EXE_backseat"))
        .status()
        .expect("the backseat executable should start");

    assert!(status.success(), "unexpected exit status: {status}");
}
