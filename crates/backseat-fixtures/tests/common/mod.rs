//! Stub outcome function shared by the self-tests.
//!
//! Nothing compiles the self-test fixtures. Instead, the stub reads
//! directives from the fixture's `.bs` file that describe the observed
//! outcome. Lines that contain no directive are ignored.
//!
//! - `compile success` / `compile failure`: the compile outcome. Default:
//!   failure if an error diagnostic is emitted, success otherwise.
//! - `exit <status>`, `trap`, `timeout`, `abnormal <description>`: how the
//!   program terminates (`trap`: by the trap signal of its target). Default:
//!   exit status 0.
//! - `print <text>`: the program writes `<text>` and a newline to stdout.
//! - `run` / `norun`: run the program even without, or do not run it
//!   despite, a `[run]` table. By default the stub runs the program if and
//!   only if the fixture has a `[run]` table, like a real outcome function.
//! - `interpret <value>`, `interpret not-performed`, `interpret failed
//!   <message>` (a program error without a code), `interpret error <code>
//!   <message>` (a program error with a code), `interpret internal
//!   <message>`, `interpret not-applicable` (stopped at an extern call): how
//!   the interpretation of `main` ends. `nointerpret`: `main` is not
//!   interpreted. Default: if the fixture has a `[run]` table, `main` returns
//!   its expected exit status, or for `trap = true` fails with a program
//!   error with the code `program-error`; otherwise `main` is not
//!   interpreted.
//! - `crash <message>`: the outcome function fails with `<message>`.
//! - `^<severity>[<code>]: <message>` anywhere in a line (the code is
//!   optional): a diagnostic whose primary label starts at the `^`. Several
//!   diagnostics at the same position are separated by ` | `.
//!
//! A multi-file fixture is read from its directory: every `.bs` file in it,
//! recursively and in sorted order, is a file of the program under test,
//! named by its path relative to the directory, and the directives of all
//! files are interpreted in that order.
//!
//! This module is also compiled into the `harness = false` self-test
//! target, which is not built with `cfg(test)`, so it is written without
//! panicking constructs.

use std::fs;
use std::path::Path;

use backseat_base::{SourceMap, Span, TextRange, TextSize};
use backseat_diagnostics::{Diagnostic, Diagnostics, Severity};
use backseat_fixtures::{
    CompileOutcome, ExpectedEnd, Fixture, ObservedInterpretation, ObservedOutcome, ObservedRun,
    Termination,
};

/// The stub outcome function: interprets the directives of `fixture`.
pub(crate) fn outcome(fixture: &Fixture) -> Result<ObservedOutcome, String> {
    let mut files = Vec::new();
    if let Some(source) = fixture.source() {
        files.push((
            fixture.source_path().display().to_string(),
            source.to_owned(),
        ));
    } else {
        read_directory(fixture.source_path(), "", &mut files)?;
    }
    let mut sources = SourceMap::new();
    let mut ids = Vec::new();
    let mut state = State {
        compile: None,
        termination: Termination::Exited(0),
        stdout: String::new(),
        run: fixture.expectations().run().is_some(),
        interpretation: fixture.expectations().run().map(|run| match run.end() {
            ExpectedEnd::ExitStatus(status) => ObservedInterpretation::Returned(*status),
            ExpectedEnd::Trap { program_error } => ObservedInterpretation::Failed {
                message: String::from("a program error"),
                code: program_error.clone(),
            },
        }),
        diagnostics: Diagnostics::new(),
    };
    for (name, text) in &files {
        let file = sources
            .add(name.as_str(), text.as_str())
            .map_err(|error| error.to_string())?;
        ids.push((file, name.clone()));
        state.read(file, text)?;
    }
    let State {
        compile,
        termination,
        stdout,
        run,
        interpretation,
        diagnostics,
    } = state;
    let compile = compile.unwrap_or_else(|| {
        if diagnostics.has_errors() {
            CompileOutcome::Failure
        } else {
            CompileOutcome::Success
        }
    });
    let mut observed = match ids.as_slice() {
        [(file, _)] if !fixture.is_project() => {
            ObservedOutcome::new(compile, sources, *file, diagnostics)
        }
        _ => ObservedOutcome::for_project(compile, sources, ids, diagnostics),
    };
    if run {
        observed = observed.with_run(ObservedRun::new(termination, stdout));
    }
    Ok(match interpretation {
        Some(interpretation) => observed.with_interpretation(interpretation),
        None => observed,
    })
}

/// The observed outcome as far as the directives read so far describe it.
struct State {
    /// The compile outcome of `compile`, if given.
    compile: Option<CompileOutcome>,
    /// How the program terminates.
    termination: Termination,
    /// What the program writes to standard output.
    stdout: String,
    /// Whether the program is run.
    run: bool,
    /// How the interpretation of `main` ends, if it is interpreted.
    interpretation: Option<ObservedInterpretation>,
    /// The diagnostics.
    diagnostics: Diagnostics,
}

impl State {
    /// Interprets the directives in `text`, the contents of `file`.
    fn read(&mut self, file: backseat_base::FileId, text: &str) -> Result<(), String> {
        let mut line_start = 0;
        for line in text.split_inclusive('\n') {
            let directive = line.trim();
            match directive.split_once(' ').unwrap_or((directive, "")) {
                ("compile", "success") => self.compile = Some(CompileOutcome::Success),
                ("compile", "failure") => self.compile = Some(CompileOutcome::Failure),
                ("exit", status) => {
                    self.termination = Termination::Exited(
                        status
                            .parse()
                            .map_err(|_| format!("invalid exit status `{status}`"))?,
                    );
                }
                ("trap", "") => self.termination = Termination::Trapped,
                ("timeout", "") => self.termination = Termination::TimedOut,
                ("abnormal", description) => {
                    self.termination = Termination::Abnormal(description.to_owned());
                }
                ("print", text) => {
                    self.stdout.push_str(text);
                    self.stdout.push('\n');
                }
                ("run", "") => self.run = true,
                ("norun", "") => self.run = false,
                ("interpret", "not-performed") => {
                    self.interpretation = Some(ObservedInterpretation::NotPerformed);
                }
                ("interpret", "not-applicable") => {
                    self.interpretation = Some(ObservedInterpretation::NotApplicable);
                }
                ("interpret", argument) => {
                    self.interpretation = Some(interpretation(argument)?);
                }
                ("nointerpret", "") => self.interpretation = None,
                ("crash", message) => return Err(message.to_owned()),
                _ => {
                    if let Some(column) = line.find('^') {
                        let offset = line_start + column;
                        let span = span(file, offset)?;
                        let text = line.get(column + 1..).unwrap_or_default().trim_end();
                        for part in text.split(" | ") {
                            self.diagnostics
                                .push(diagnostic(part)?.with_primary_span(span));
                        }
                    }
                }
            }
            line_start += line.len();
        }
        Ok(())
    }
}

/// The interpretation that the argument of an `interpret` directive other
/// than `not-performed` and `not-applicable` describes.
fn interpretation(argument: &str) -> Result<ObservedInterpretation, String> {
    if let Some(message) = argument.strip_prefix("failed ") {
        return Ok(ObservedInterpretation::Failed {
            message: message.to_owned(),
            code: None,
        });
    }
    if let Some(rest) = argument.strip_prefix("error ") {
        let (code, message) = rest.split_once(' ').unwrap_or((rest, ""));
        return Ok(ObservedInterpretation::Failed {
            message: message.to_owned(),
            code: Some(code.to_owned()),
        });
    }
    if let Some(message) = argument.strip_prefix("internal ") {
        return Ok(ObservedInterpretation::Internal(message.to_owned()));
    }
    argument
        .parse()
        .map(ObservedInterpretation::Returned)
        .map_err(|_| format!("invalid interpreted value `{argument}`"))
}

/// Adds every `.bs` file below `directory` to `files`, recursively and in
/// sorted order, named by its path relative to the fixture directory
/// (`prefix` is that of `directory`).
fn read_directory(
    directory: &Path,
    prefix: &str,
    files: &mut Vec<(String, String)>,
) -> Result<(), String> {
    let mut entries = fs::read_dir(directory)
        .and_then(|entries| {
            entries
                .map(|entry| entry.map(|entry| entry.path()))
                .collect::<Result<Vec<_>, _>>()
        })
        .map_err(|error| format!("cannot read `{}`: {error}", directory.display()))?;
    entries.sort();
    for path in entries {
        let name = path
            .file_name()
            .map(|name| format!("{prefix}{}", name.to_string_lossy()))
            .unwrap_or_default();
        if path.is_dir() {
            read_directory(&path, &format!("{name}/"), files)?;
        } else if path.extension().is_some_and(|extension| extension == "bs") {
            let text = fs::read_to_string(&path)
                .map_err(|error| format!("cannot read `{}`: {error}", path.display()))?;
            files.push((name, text));
        }
    }
    Ok(())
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
