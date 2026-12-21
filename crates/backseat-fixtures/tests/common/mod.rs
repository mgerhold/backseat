//! Stub outcome function shared by the self-tests.
//!
//! Nothing compiles the self-test fixtures. Instead, the stub reads
//! directives from the fixture's `.bs` file that describe the observed
//! outcome. Lines that contain no directive are ignored.
//!
//! - `compile success` / `compile failure`: the compile outcome. Default:
//!   failure if an error diagnostic is emitted, success otherwise.
//! - `exit <status>`, `timeout`, `abnormal <description>`: how the program
//!   terminates. Default: exit status 0.
//! - `print <text>`: the program writes `<text>` and a newline to stdout.
//! - `run` / `norun`: run the program even without, or do not run it
//!   despite, a `[run]` table. By default the stub runs the program if and
//!   only if the fixture has a `[run]` table, like a real outcome function.
//! - `interpret <value>`, `interpret not-performed`, `interpret failed
//!   <message>`, `interpret not-applicable` (stopped at an extern call): how
//!   the interpretation of `main` ends. `nointerpret`: `main`
//!   is not interpreted. Default: if the fixture has a `[run]` table, `main`
//!   returns its expected exit status; otherwise `main` is not interpreted.
//! - `crash <message>`: the outcome function fails with `<message>`.
//! - `^<severity>[<code>]: <message>` anywhere in a line (the code is
//!   optional): a diagnostic whose primary label starts at the `^`. Several
//!   diagnostics at the same position are separated by ` | `.
//!
//! This module is also compiled into the `harness = false` self-test
//! target, which is not built with `cfg(test)`, so it is written without
//! panicking constructs.

use backseat_base::{SourceMap, Span, TextRange, TextSize};
use backseat_diagnostics::{Diagnostic, Diagnostics, Severity};
use backseat_fixtures::{
    CompileOutcome, Fixture, ObservedInterpretation, ObservedOutcome, ObservedRun, Termination,
};

/// The stub outcome function: interprets the directives of `fixture`.
pub(crate) fn outcome(fixture: &Fixture) -> Result<ObservedOutcome, String> {
    let mut sources = SourceMap::new();
    let file = sources
        .add(
            fixture.source_path().display().to_string(),
            fixture.source(),
        )
        .map_err(|error| error.to_string())?;
    let mut compile = None;
    let mut termination = Termination::Exited(0);
    let mut stdout = String::new();
    let mut run = fixture.expectations().run().is_some();
    let mut interpretation = fixture
        .expectations()
        .run()
        .map(|run| ObservedInterpretation::Returned(run.exit_status()));
    let mut diagnostics = Diagnostics::new();
    let mut line_start = 0;
    for line in fixture.source().split_inclusive('\n') {
        let directive = line.trim();
        match directive.split_once(' ').unwrap_or((directive, "")) {
            ("compile", "success") => compile = Some(CompileOutcome::Success),
            ("compile", "failure") => compile = Some(CompileOutcome::Failure),
            ("exit", status) => {
                termination = Termination::Exited(
                    status
                        .parse()
                        .map_err(|_| format!("invalid exit status `{status}`"))?,
                );
            }
            ("timeout", "") => termination = Termination::TimedOut,
            ("abnormal", description) => {
                termination = Termination::Abnormal(description.to_owned());
            }
            ("print", text) => {
                stdout.push_str(text);
                stdout.push('\n');
            }
            ("run", "") => run = true,
            ("norun", "") => run = false,
            ("interpret", "not-performed") => {
                interpretation = Some(ObservedInterpretation::NotPerformed);
            }
            ("interpret", "not-applicable") => {
                interpretation = Some(ObservedInterpretation::NotApplicable);
            }
            ("interpret", argument) => {
                interpretation = Some(match argument.strip_prefix("failed ") {
                    Some(message) => ObservedInterpretation::Failed(message.to_owned()),
                    None => ObservedInterpretation::Returned(
                        argument
                            .parse()
                            .map_err(|_| format!("invalid interpreted value `{argument}`"))?,
                    ),
                });
            }
            ("nointerpret", "") => interpretation = None,
            ("crash", message) => return Err(message.to_owned()),
            _ => {
                if let Some(column) = line.find('^') {
                    let offset = line_start + column;
                    let span = span(file, offset)?;
                    let text = line.get(column + 1..).unwrap_or_default().trim_end();
                    for part in text.split(" | ") {
                        diagnostics.push(diagnostic(part)?.with_primary_span(span));
                    }
                }
            }
        }
        line_start += line.len();
    }
    let compile = compile.unwrap_or_else(|| {
        if diagnostics.has_errors() {
            CompileOutcome::Failure
        } else {
            CompileOutcome::Success
        }
    });
    let mut observed = ObservedOutcome::new(compile, sources, file, diagnostics);
    if run {
        observed = observed.with_run(ObservedRun::new(termination, stdout));
    }
    Ok(match interpretation {
        Some(interpretation) => observed.with_interpretation(interpretation),
        None => observed,
    })
}

/// The one-byte span at `offset` in `file`.
fn span(file: backseat_base::FileId, offset: usize) -> Result<Span, String> {
    let start = u32::try_from(offset).map_err(|error| error.to_string())?;
    Ok(Span::new(
        file,
        TextRange::at(TextSize::new(start), TextSize::new(1)),
    ))
}

/// Parses `<severity>[<code>]: <message>` into a diagnostic.
fn diagnostic(text: &str) -> Result<Diagnostic, String> {
    let (head, message) = text
        .split_once(": ")
        .ok_or_else(|| format!("malformed diagnostic directive `{text}`"))?;
    let (severity, code) = match head.split_once('[') {
        Some((severity, code)) => (severity, code.strip_suffix(']')),
        None => (head, None),
    };
    let severity = [Severity::Error, Severity::Warning, Severity::Note]
        .into_iter()
        .find(|candidate| candidate.as_str() == severity)
        .ok_or_else(|| format!("unknown severity `{severity}`"))?;
    let diagnostic = Diagnostic::new(severity, message);
    Ok(match code {
        Some(code) => diagnostic.with_code(code),
        None => diagnostic,
    })
}
