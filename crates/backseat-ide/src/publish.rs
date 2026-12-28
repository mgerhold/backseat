//! What the workspace publishes (decision 0028-ide-semantic-services, §6): diagnostics placed in
//! files that are named by path or by document, never by `FileId`.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use backseat_base::{FileId, SourceMap, TextRange};
use backseat_diagnostics::{Diagnostic, DiagnosticCode, Severity};

use crate::document::{Document, DocumentId, DocumentVersion};

/// A file that a publication or a related location names: its path, the open document that
/// shows it, or both.
///
/// An open document is named by its identifier, so that the language server publishes for the
/// URI that the editor sent; a file that is not open by its path; a document without a path
/// (`untitled:`) by its identifier alone.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct FileName {
    /// The path of the file, if it has one.
    path: Option<PathBuf>,
    /// The open document that shows the file, if any.
    document: Option<DocumentId>,
}

/// What identifies a file across analyses: its path, or the document without a path.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub(crate) enum FileKey {
    /// A file with a path.
    Path(PathBuf),
    /// A document without a path.
    Document(DocumentId),
}

impl FileName {
    /// The file at `path`, shown by the open `document` if any.
    pub(crate) const fn new(path: Option<PathBuf>, document: Option<DocumentId>) -> Self {
        Self { path, document }
    }

    /// The path of the file; `None` for a document without a path.
    #[must_use]
    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    /// The open document that shows the file, if any.
    #[must_use]
    pub const fn document(&self) -> Option<&DocumentId> {
        self.document.as_ref()
    }

    /// What identifies the file across analyses.
    pub(crate) fn key(&self) -> Option<FileKey> {
        match (&self.path, &self.document) {
            (Some(path), _) => Some(FileKey::Path(path.clone())),
            (None, Some(document)) => Some(FileKey::Document(document.clone())),
            (None, None) => None,
        }
    }
}

/// A location in another place than the diagnostic's own: a secondary label, published as
/// related information in its own file (decision 0028 §6).
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Related {
    /// The file of the location.
    file: FileName,
    /// The text of the file, as the analysis read it, to convert the range to positions.
    text: Arc<str>,
    /// The byte range in the text.
    range: TextRange,
    /// The label's message.
    message: String,
}

impl Related {
    /// The file of the location.
    #[must_use]
    pub const fn file(&self) -> &FileName {
        &self.file
    }

    /// The text of the file as the analysis read it.
    #[must_use]
    pub fn text(&self) -> &str {
        &self.text
    }

    /// The byte range of the location in [`text`](Self::text).
    #[must_use]
    pub const fn range(&self) -> TextRange {
        self.range
    }

    /// The label's message.
    #[must_use]
    pub fn message(&self) -> &str {
        &self.message
    }
}

/// A diagnostic placed in the file of a [`Publication`]: its texts, the range of its primary
/// label in that file, and its secondary labels as related locations in their own files.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct FileDiagnostic {
    /// The severity.
    severity: Severity,
    /// The code, if any.
    code: Option<DiagnosticCode>,
    /// The main message.
    message: String,
    /// The message of the primary label, if any.
    label: Option<String>,
    /// The help texts.
    help: Vec<String>,
    /// The notes.
    notes: Vec<String>,
    /// The range of the primary label in the file; `None` for a diagnostic without location,
    /// which is placed at the start of the file.
    range: Option<TextRange>,
    /// The secondary labels, in their own files.
    related: Vec<Related>,
}

impl FileDiagnostic {
    /// The texts of `diagnostic` with the primary range `range` and the related locations
    /// `related`.
    pub(crate) fn new(
        diagnostic: &Diagnostic,
        range: Option<TextRange>,
        related: Vec<Related>,
    ) -> Self {
        Self {
            severity: diagnostic.severity(),
            code: diagnostic.code().cloned(),
            message: diagnostic.message().to_owned(),
            label: diagnostic
                .primary_label()
                .and_then(|label| label.message())
                .map(str::to_owned),
            help: diagnostic.help().to_vec(),
            notes: diagnostic.notes().to_vec(),
            range,
            related,
        }
    }

    /// The severity.
    #[must_use]
    pub const fn severity(&self) -> Severity {
        self.severity
    }

    /// The code, if any.
    #[must_use]
    pub const fn code(&self) -> Option<&DiagnosticCode> {
        self.code.as_ref()
    }

    /// The main message.
    #[must_use]
    pub fn message(&self) -> &str {
        &self.message
    }

    /// The message of the primary label, if any.
    #[must_use]
    pub fn label(&self) -> Option<&str> {
        self.label.as_deref()
    }

    /// The help texts.
    #[must_use]
    pub fn help(&self) -> &[String] {
        &self.help
    }

    /// The notes.
    #[must_use]
    pub fn notes(&self) -> &[String] {
        &self.notes
    }

    /// The byte range of the primary label in the file, or `None` for a diagnostic without
    /// location (placed at the start of the file).
    #[must_use]
    pub const fn range(&self) -> Option<TextRange> {
        self.range
    }

    /// The secondary labels as locations in their own files.
    #[must_use]
    pub fn related(&self) -> &[Related] {
        &self.related
    }
}

/// The complete list of diagnostics of one file, which replaces the file's earlier list.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Publication {
    /// The file.
    file: FileName,
    /// The version of the open document that the diagnostics are for; `None` for a file that
    /// is not open.
    version: Option<DocumentVersion>,
    /// The text of the file that the diagnostics are for.
    text: Arc<str>,
    /// The diagnostics, in the order of decision 0025 §12: without location first, then by
    /// position.
    diagnostics: Vec<FileDiagnostic>,
}

impl Publication {
    /// The publication of `diagnostics` for `file` with `text` at `version`.
    pub(crate) const fn new(
        file: FileName,
        version: Option<DocumentVersion>,
        text: Arc<str>,
        diagnostics: Vec<FileDiagnostic>,
    ) -> Self {
        Self {
            file,
            version,
            text,
            diagnostics,
        }
    }

    /// The empty list for `file`, which clears its diagnostics.
    pub(crate) fn empty(file: FileName) -> Self {
        Self::new(file, None, Arc::from(""), Vec::new())
    }

    /// The syntax diagnostics of the open `document`, whose file is `path`.
    pub(crate) fn syntax(document: &Document, path: Option<&Path>) -> Self {
        let file = FileName::new(path.map(Path::to_owned), Some(document.id().clone()));
        let text: Arc<str> = Arc::from(document.text());
        let diagnostics = document
            .diagnostics()
            .iter()
            .map(|diagnostic| {
                let related = diagnostic
                    .secondary_labels()
                    .iter()
                    .map(|label| Related {
                        file: file.clone(),
                        text: Arc::clone(&text),
                        range: label.span().range(),
                        message: label.message().to_owned(),
                    })
                    .collect();
                let range = diagnostic.primary_label().map(|label| label.span().range());
                FileDiagnostic::new(diagnostic, range, related)
            })
            .collect();
        Self::new(file, Some(document.version()), text, diagnostics)
    }

    /// The file.
    #[must_use]
    pub const fn file(&self) -> &FileName {
        &self.file
    }

    /// The version of the open document that the diagnostics are for, or `None` for a file
    /// that is not open.
    #[must_use]
    pub const fn version(&self) -> Option<DocumentVersion> {
        self.version
    }

    /// The text that the ranges of the diagnostics refer to.
    #[must_use]
    pub fn text(&self) -> &str {
        &self.text
    }

    /// The diagnostics.
    #[must_use]
    pub fn diagnostics(&self) -> &[FileDiagnostic] {
        &self.diagnostics
    }
}

/// A file of an analysis: its name, version and text, and whether its diagnostics are
/// published by this analysis.
#[derive(Clone, Debug)]
pub(crate) struct AnalyzedFile {
    /// The file.
    pub(crate) name: FileName,
    /// The version of the open document, if the file was open.
    pub(crate) version: Option<DocumentVersion>,
    /// The text that the analysis read.
    pub(crate) text: Arc<str>,
    /// The name of the file in the source map of the analysis, relative to the project
    /// directory (`src/derive.bs`); the file name or the document's identifier for a single
    /// file.
    pub(crate) display: String,
    /// Whether the file belongs to the analyzed project, so that its diagnostics are published
    /// (decision 0028 §1, owner review R2): not for a file of a nested project.
    pub(crate) own: bool,
}

/// Places the `diagnostics` of an analysis in its `files` (decision 0028 §6): each in the file
/// of its primary label, with its secondary labels as related locations in their files; one
/// without location, or with a primary label in an unknown file, in `fallback`. Diagnostics in a
/// file that is not the project's own are dropped. Returns one publication for every own file,
/// also with an empty list, in the order of `files`.
pub(crate) fn place(
    files: &[(FileId, AnalyzedFile)],
    fallback: FileId,
    diagnostics: &[Diagnostic],
) -> Vec<Publication> {
    let find = |file: FileId| files.iter().find(|(id, _)| *id == file);
    let mut lists: Vec<Vec<FileDiagnostic>> = vec![Vec::new(); files.len()];
    for diagnostic in diagnostics {
        let primary = diagnostic
            .primary_label()
            .and_then(|label| find(label.span().file()).map(|_| label.span()));
        let (target, range) =
            primary.map_or((fallback, None), |span| (span.file(), Some(span.range())));
        let Some(index) = files.iter().position(|(id, _)| *id == target) else {
            continue;
        };
        let Some((_, file)) = files.get(index) else {
            continue;
        };
        if !file.own {
            continue;
        }
        if let Some(list) = lists.get_mut(index) {
            list.push(FileDiagnostic::new(
                diagnostic,
                range,
                related(files, diagnostic),
            ));
        }
    }
    files
        .iter()
        .zip(lists)
        .filter(|((_, file), _)| file.own)
        .map(|((_, file), mut list)| {
            // Without location first, then by position; the sort is stable (decision 0025 §12).
            list.sort_by_key(|diagnostic| diagnostic.range.map(TextRange::start));
            Publication::new(
                file.name.clone(),
                file.version,
                Arc::clone(&file.text),
                list,
            )
        })
        .collect()
}

/// The secondary labels of `diagnostic` as locations in their files among `files`; a label in
/// another file is left out.
pub(crate) fn related(files: &[(FileId, AnalyzedFile)], diagnostic: &Diagnostic) -> Vec<Related> {
    diagnostic
        .secondary_labels()
        .iter()
        .filter_map(|label| {
            let (_, other) = files.iter().find(|(id, _)| *id == label.span().file())?;
            Some(Related {
                file: other.name.clone(),
                text: Arc::clone(&other.text),
                range: label.span().range(),
                message: label.message().to_owned(),
            })
        })
        .collect()
}

/// The text of `file` in `sources`, shared; empty if the map does not hold it.
pub(crate) fn text_of(sources: &SourceMap, file: FileId) -> Arc<str> {
    Arc::from(
        sources
            .get(file)
            .map_or("", backseat_base::SourceFile::text),
    )
}
