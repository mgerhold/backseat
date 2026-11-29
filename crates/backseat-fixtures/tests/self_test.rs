//! Runs the harness end to end on the passing self-test fixtures in
//! `tests/fixtures/passing/` with the stub outcome function of
//! [`common`], one trial per fixture.
//!
//! This target uses `harness = false`, so it is not compiled with
//! `cfg(test)` and cannot start with `#![cfg(test)]`. The fixtures that must
//! fail and the malformed ones are checked in `tests/checks.rs`.

use std::path::Path;
use std::process::ExitCode;

mod common;

fn main() -> ExitCode {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/passing");
    backseat_fixtures::run(&root, common::outcome)
}
