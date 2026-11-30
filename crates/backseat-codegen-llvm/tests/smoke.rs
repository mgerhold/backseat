//! Smoke tests that check that the pinned LLVM is linked and usable through the public API.
//!
//! Tests that need Inkwell types (hand-built modules, data layouts) are unit tests inside the
//! crate, because the public API exposes no Inkwell types.
#![cfg(test)]

use backseat_base::Target;
use backseat_codegen_llvm::{LLVM_MAJOR_VERSION, TargetMachine, linked_llvm_version};

#[test]
fn linked_llvm_has_decided_major_version() {
    let version = linked_llvm_version();

    println!("linked LLVM version: {version}");
    assert_eq!(version.major, LLVM_MAJOR_VERSION);
}

#[test]
fn target_machine_keeps_compiler_target() {
    let target = Target::x86_64_unknown_linux_gnu();
    let machine =
        TargetMachine::new(target).expect("the x86-64 Linux target machine should be created");

    assert_eq!(machine.target(), target);
}
