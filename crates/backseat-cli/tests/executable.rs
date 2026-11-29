//! Tests that run the built `backseat` executable.
#![cfg(test)]

use std::process::{Command, Output};

/// Exit status for an invalid command line (documented in the help text).
const EXIT_USAGE: i32 = 2;

/// Runs the `backseat` executable with `args` and returns its captured output.
fn backseat(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_backseat"))
        .args(args)
        .output()
        .expect("the backseat executable should start")
}

fn stdout(output: &Output) -> String {
    String::from_utf8(output.stdout.clone()).expect("stdout should be valid UTF-8")
}

fn stderr(output: &Output) -> String {
    String::from_utf8(output.stderr.clone()).expect("stderr should be valid UTF-8")
}

/// Asserts that `output` is a successful help invocation and returns the help text.
fn assert_help(output: &Output) -> String {
    assert_eq!(output.status.code(), Some(0), "unexpected exit status");
    assert_eq!(stderr(output), "", "stderr should be empty");
    let help = stdout(output);
    assert!(
        help.contains("Usage: backseat"),
        "missing usage line:\n{help}"
    );
    assert!(help.contains("--help"), "missing --help option:\n{help}");
    assert!(
        help.contains("--version"),
        "missing --version option:\n{help}"
    );
    assert!(
        help.contains("Exit status:"),
        "missing exit statuses:\n{help}"
    );
    help
}

/// Asserts that `output` is a usage error that mentions `argument` on stderr.
fn assert_usage_error(output: &Output, argument: &str) {
    assert_eq!(
        output.status.code(),
        Some(EXIT_USAGE),
        "unexpected exit status"
    );
    assert_eq!(stdout(output), "", "stdout should be empty");
    let error = stderr(output);
    assert!(
        error.starts_with("error:"),
        "missing error message:\n{error}"
    );
    assert!(
        error.contains(argument),
        "error should name '{argument}':\n{error}"
    );
    assert!(!error.contains("panicked"), "unexpected panic:\n{error}");
}

#[test]
fn prints_help_without_arguments() {
    assert_help(&backseat(&[]));
}

#[test]
fn prints_help_with_long_help_option() {
    let help = assert_help(&backseat(&["--help"]));
    assert_eq!(help, stdout(&backseat(&[])));
}

#[test]
fn prints_help_with_short_help_option() {
    let help = assert_help(&backseat(&["-h"]));
    assert_eq!(help, stdout(&backseat(&[])));
}

#[test]
fn prints_version_with_long_version_option() {
    let output = backseat(&["--version"]);
    assert_eq!(output.status.code(), Some(0), "unexpected exit status");
    assert_eq!(stdout(&output), "backseat 0.1.0\n");
    assert_eq!(
        stdout(&output),
        concat!("backseat ", env!("CARGO_PKG_VERSION"), "\n")
    );
    assert_eq!(stderr(&output), "");
}

#[test]
fn prints_version_with_short_version_option() {
    let output = backseat(&["-V"]);
    assert_eq!(output.status.code(), Some(0), "unexpected exit status");
    assert_eq!(
        stdout(&output),
        concat!("backseat ", env!("CARGO_PKG_VERSION"), "\n")
    );
    assert_eq!(stderr(&output), "");
}

#[test]
fn rejects_unknown_command() {
    assert_usage_error(&backseat(&["no-such-command"]), "no-such-command");
}

#[test]
fn rejects_unknown_long_option() {
    assert_usage_error(&backseat(&["--no-such-flag"]), "--no-such-flag");
}

#[test]
fn rejects_unknown_short_option() {
    assert_usage_error(&backseat(&["-x"]), "-x");
}

#[test]
fn rejects_unexpected_argument_after_separator() {
    assert_usage_error(&backseat(&["--", "extra"]), "extra");
}
