//! Checks that exactly one LLVM linking mode is selected (decision 0030 §2).
//!
//! The features `llvm-dynamic` (the default) and `llvm-static` map to Inkwell's
//! `llvm23-1-force-dynamic` and `llvm23-1-force-static`, which exclude each other. Without this
//! check, enabling both fails in the build script of `llvm-sys` with a message that names only
//! its own features, and enabling neither silently selects `llvm-sys`'s default linking mode.

fn main() {
    let dynamic = std::env::var_os("CARGO_FEATURE_LLVM_DYNAMIC").is_some();
    let static_ = std::env::var_os("CARGO_FEATURE_LLVM_STATIC").is_some();
    if dynamic == static_ {
        println!(
            "cargo::error=backseat-codegen-llvm needs exactly one of the features `llvm-dynamic` \
             (the default) and `llvm-static`; the static release build uses \
             `--no-default-features --features llvm-static`"
        );
    }
}
