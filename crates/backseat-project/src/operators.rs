//! The parsing stages of a program's modules around the operator sets
//! (decision 0033, §11): stage 1, the structural parse of every module;
//! stage 2, the operator sets that the builder of `backseat-library` builds
//! from them; stage 3, the expression stage of each module with its set.
//! The builder's diagnostics join the syntax diagnostics of the module
//! whose file they label.
//!
//! The embedded `core` library takes part in the builder as the mounted
//! module `core` (decision 0033, §2, §10, §11): its exported operators and
//! groups form the prelude, and operator imports from `core` resolve
//! against it, also in a single file. `core`'s own parse, checks and
//! diagnostics are the database's (`backseat_sema::Project`), which mounts
//! it again from the same embedded text; the builder's results for `core`
//! are not returned.

use backseat_base::{FileId, ModulePath};
use backseat_diagnostics::{Diagnostic, Diagnostics};
use backseat_library::{Mode, ModuleSource, Program, build};
use backseat_syntax::{OperatorEnvironment, Parse, TextTooLargeError};

/// A module of a program to parse: its path, its file and its text.
pub(crate) type Source<'text> = (ModulePath, FileId, &'text str);

/// Parses the modules `sources` of a program given in `mode` through the
/// three stages.
///
/// The embedded `core` library is mounted as the file `core`, which the
/// caller added to its source map after the program's files
/// (`backseat_library::add_core`). Returns, for each module in the order
/// given, its parse and its diagnostics: those of the parse and those of
/// the builder that label its file, ordered by position.
///
/// # Errors
///
/// Returns a [`TextTooLargeError`] if a text is longer than `u32::MAX`
/// bytes.
pub(crate) fn parse_program(
    sources: &[Source<'_>],
    mode: Mode,
    core: FileId,
) -> Result<Vec<(Parse, Diagnostics)>, TextTooLargeError> {
    let structures = sources
        .iter()
        .map(|(_, file, text)| backseat_syntax::parse_structure(*file, text))
        .collect::<Result<Vec<_>, _>>()?;
    let core_structure = backseat_syntax::parse_structure(core, backseat_library::core_text())?;
    let mut modules: Vec<ModuleSource<'_>> = sources
        .iter()
        .zip(&structures)
        .map(|((path, file, text), structure)| {
            ModuleSource::new(path.clone(), *file, text, structure.source_file())
        })
        .collect();
    let core_index = modules.len();
    modules.push(ModuleSource::new(
        ModulePath::new([backseat_library::CORE_MODULE]),
        core,
        backseat_library::core_text(),
        core_structure.source_file(),
    ));
    let program = Program::new(modules, mode).with_core(core_index);
    let (environments, builder) = build(&program).into_parts();
    let empty = OperatorEnvironment::new();
    Ok(structures
        .iter()
        .zip(sources)
        .enumerate()
        .map(|(index, (structure, (_, file, _)))| {
            let environment = environments.get(index).unwrap_or(&empty);
            let parse = backseat_syntax::parse_expression_stage(structure, environment);
            let own = builder.iter().filter(|diagnostic| {
                diagnostic
                    .primary_label()
                    .is_some_and(|label| label.span().file() == *file)
            });
            let diagnostics = merged(parse.diagnostics().iter(), own);
            (parse, diagnostics)
        })
        .collect())
}

/// Parses the single source file `file` with the text `text` through the
/// three stages (decision 0033, §11).
///
/// The embedded `core` library is mounted as the file `core`, which the
/// caller added to its source map after `file`
/// (`backseat_library::add_core`). The file's operator set comes from its own declarations and the prelude, and
/// its operator imports from `core` resolve against the mounted `core`
/// (no `E0065`, an import in a single file). Returns the parse and its
/// diagnostics, the builder's included.
///
/// # Errors
///
/// Returns a [`TextTooLargeError`] if `text` is longer than `u32::MAX`
/// bytes.
pub fn parse_single_file(
    file: FileId,
    text: &str,
    core: FileId,
) -> Result<(Parse, Diagnostics), TextTooLargeError> {
    let mut parsed = parse_program(&[(ModulePath::empty(), file, text)], Mode::SingleFile, core)?;
    if let Some(parsed) = parsed.pop() {
        return Ok(parsed);
    }
    // Not reached: one module in, one module out.
    let parse = backseat_syntax::parse(file, text)?;
    let diagnostics = parse.diagnostics().clone();
    Ok((parse, diagnostics))
}

/// The diagnostics `parse` and `builder`, merged by the start of their
/// primary labels; at equal starts the parse's come first.
fn merged<'a>(
    parse: impl Iterator<Item = &'a Diagnostic>,
    builder: impl Iterator<Item = &'a Diagnostic>,
) -> Diagnostics {
    let mut all: Vec<(usize, &Diagnostic)> = parse
        .map(|diagnostic| (0, diagnostic))
        .chain(builder.map(|diagnostic| (1, diagnostic)))
        .collect();
    all.sort_by_key(|(stage, diagnostic)| {
        (
            diagnostic
                .primary_label()
                .map(|label| label.span().range().start()),
            *stage,
        )
    });
    all.into_iter()
        .map(|(_, diagnostic)| diagnostic.clone())
        .collect()
}
