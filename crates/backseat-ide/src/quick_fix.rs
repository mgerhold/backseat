//! Quick fixes (decision 0028-ide-semantic-services, §10): the suggestions of the diagnostics
//! at a range of a document, with their edits placed in files that are named by path or by
//! document, as the publications name them.

use std::sync::Arc;

use backseat_base::{FileId, TextRange};
use backseat_diagnostics::{Diagnostic, PrimaryLabel, Suggestion};

use crate::document::{DocumentId, DocumentVersion};
use crate::publish::{AnalyzedFile, FileDiagnostic, FileName, related};

/// The replacement of a range of a file's text by a new text; an insertion if the range is
/// empty.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct TextEdit {
    /// The replaced byte range.
    range: TextRange,
    /// The text that takes its place.
    new_text: String,
}

impl TextEdit {
    /// The replaced byte range of the file's text; empty for an insertion.
    #[must_use]
    pub const fn range(&self) -> TextRange {
        self.range
    }

    /// The text that takes the place of the range.
    #[must_use]
    pub fn new_text(&self) -> &str {
        &self.new_text
    }
}

/// The edits of a quick fix in one file, for the text and version that the analysis read.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct FileEdits {
    /// The file.
    file: FileName,
    /// The version of the open document that the edits are for; `None` for a file that is
    /// not open.
    version: Option<DocumentVersion>,
    /// The text of the file that the ranges refer to.
    text: Arc<str>,
    /// The edits, which do not overlap.
    edits: Vec<TextEdit>,
}

impl FileEdits {
    /// The file.
    #[must_use]
    pub const fn file(&self) -> &FileName {
        &self.file
    }

    /// The version of the open document that the edits are for, or `None` for a file that is
    /// not open; the client rejects the edits if the document has changed since.
    #[must_use]
    pub const fn version(&self) -> Option<DocumentVersion> {
        self.version
    }

    /// The text that the ranges of the edits refer to.
    #[must_use]
    pub fn text(&self) -> &str {
        &self.text
    }

    /// The edits.
    #[must_use]
    pub fn edits(&self) -> &[TextEdit] {
        &self.edits
    }
}

/// A quick fix: the suggestion of one or more diagnostics, with its title, its edits per file
/// and the diagnostics that it fixes.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct QuickFix {
    /// The title, the suggestion's message.
    title: String,
    /// The edits, by file in the order of their first edit.
    edits: Vec<FileEdits>,
    /// The diagnostics of the requested document that suggest the fix.
    diagnostics: Vec<FileDiagnostic>,
    /// The text of the requested document that the ranges of the diagnostics refer to.
    text: Arc<str>,
}

impl QuickFix {
    /// The title, e.g. ``import `Point` from `shapes` ``.
    #[must_use]
    pub fn title(&self) -> &str {
        &self.title
    }

    /// The edits by file.
    #[must_use]
    pub fn edits(&self) -> &[FileEdits] {
        &self.edits
    }

    /// The diagnostics of the requested document that the fix fixes.
    #[must_use]
    pub fn diagnostics(&self) -> &[FileDiagnostic] {
        &self.diagnostics
    }

    /// The text of the requested document that the ranges of the
    /// [`diagnostics`](Self::diagnostics) refer to.
    #[must_use]
    pub fn text(&self) -> &str {
        &self.text
    }
}

/// The quick fixes of the `diagnostics` of an analysis of `files` whose primary label lies in
/// the open `document` and intersects `range` (an empty range touching a label included), in
/// the order of the diagnostics and their suggestions: one per distinct title and edits, with
/// every diagnostic that suggests it (owner answer 2 on #411). A suggestion with an edit in a
/// file outside the analysis is left out.
pub(crate) fn quick_fixes(
    diagnostics: &[Diagnostic],
    files: &[(FileId, AnalyzedFile)],
    document: &DocumentId,
    range: TextRange,
) -> Vec<QuickFix> {
    let Some((id, file)) = files
        .iter()
        .find(|(_, file)| file.name.document() == Some(document))
    else {
        return Vec::new();
    };
    let mut offered: Vec<QuickFix> = Vec::new();
    for diagnostic in diagnostics {
        let Some(span) = diagnostic.primary_label().map(PrimaryLabel::span) else {
            continue;
        };
        if span.file() != *id
            || span.range().intersect(range).is_none()
            || diagnostic.suggestions().is_empty()
        {
            continue;
        }
        let placed =
            FileDiagnostic::new(diagnostic, Some(span.range()), related(files, diagnostic));
        for suggestion in diagnostic.suggestions() {
            let Some(edits) = file_edits(files, suggestion) else {
                continue;
            };
            let title = suggestion.message();
            match offered
                .iter_mut()
                .find(|fix| fix.title == title && fix.edits == edits)
            {
                Some(fix) => fix.diagnostics.push(placed.clone()),
                None => offered.push(QuickFix {
                    title: title.to_owned(),
                    edits,
                    diagnostics: vec![placed.clone()],
                    text: Arc::clone(&file.text),
                }),
            }
        }
    }
    offered
}

/// The edits of `suggestion` by file, or `None` if one is in a file outside `files`.
fn file_edits(files: &[(FileId, AnalyzedFile)], suggestion: &Suggestion) -> Option<Vec<FileEdits>> {
    let mut grouped: Vec<(FileId, FileEdits)> = Vec::new();
    for edit in suggestion.edits() {
        let id = edit.span().file();
        let text_edit = TextEdit {
            range: edit.span().range(),
            new_text: edit.new_text().to_owned(),
        };
        if let Some((_, edits)) = grouped.iter_mut().find(|(file, _)| *file == id) {
            edits.edits.push(text_edit);
            continue;
        }
        let (_, file) = files.iter().find(|(file, _)| *file == id)?;
        grouped.push((
            id,
            FileEdits {
                file: file.name.clone(),
                version: file.version,
                text: Arc::clone(&file.text),
                edits: vec![text_edit],
            },
        ));
    }
    Some(grouped.into_iter().map(|(_, edits)| edits).collect())
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use backseat_base::{Span, TextSize};
    use backseat_diagnostics::Edit;

    use super::*;

    /// The byte range `start..end`.
    fn range(start: u32, end: u32) -> TextRange {
        TextRange::new(TextSize::new(start), TextSize::new(end))
    }

    /// The analyzed file `path`, open as `document` at version 3 if given.
    fn analyzed(path: &str, document: Option<&str>, text: &str) -> AnalyzedFile {
        AnalyzedFile {
            name: FileName::new(Some(PathBuf::from(path)), document.map(DocumentId::new)),
            version: document.map(|_| DocumentVersion::new(3)),
            text: Arc::from(text),
            display: path.to_owned(),
            own: true,
        }
    }

    /// Two files: the open `main.bs` (`FileId` 1) and `lib.bs` (`FileId` 2), which is not open.
    fn files() -> Vec<(FileId, AnalyzedFile)> {
        let mut sources = backseat_base::SourceMap::new();
        let main = sources.add("main.bs", "count()\n").unwrap();
        let lib = sources.add("lib.bs", "x\n").unwrap();
        vec![
            (
                main,
                analyzed("/p/src/main.bs", Some("file:///p/src/main.bs"), "count()\n"),
            ),
            (lib, analyzed("/p/src/lib.bs", None, "x\n")),
        ]
    }

    /// An `E0005` at `at` in `file` with one suggestion per (message, file, text).
    fn unknown(file: FileId, at: TextRange, suggestions: &[(&str, FileId, &str)]) -> Diagnostic {
        suggestions.iter().fold(
            Diagnostic::error("cannot find `count` in this file")
                .with_code("E0005")
                .with_primary_span(Span::new(file, at)),
            |diagnostic, &(message, target, text)| {
                diagnostic.with_suggestion(Suggestion::new(
                    message,
                    Edit::new(Span::new(target, range(0, 0)), text),
                ))
            },
        )
    }

    #[test]
    fn fixes_are_offered_for_the_diagnostics_at_the_range_and_merged_when_equal() {
        let files = files();
        let (main, lib) = (files[0].0, files[1].0);
        let document = DocumentId::new("file:///p/src/main.bs");
        let diagnostics = [
            unknown(
                main,
                range(0, 5),
                &[("import a", main, "import a;\n"), ("import b", main, "b")],
            ),
            // The same fix again, for a second diagnostic at the range.
            unknown(main, range(5, 7), &[("import a", main, "import a;\n")]),
            // Same title, other edits: a fix of its own.
            unknown(main, range(0, 7), &[("import a", main, "other")]),
            // Not at the range.
            unknown(main, range(7, 8), &[("import c", main, "c")]),
            // In another file.
            unknown(lib, range(0, 1), &[("import d", main, "d")]),
            // Without suggestions or without location.
            unknown(main, range(0, 5), &[]),
            Diagnostic::error("no location").with_suggestion(Suggestion::new(
                "x",
                Edit::new(Span::new(main, range(0, 0)), "x"),
            )),
        ];

        let offered = quick_fixes(&diagnostics, &files, &document, range(5, 5));

        let titles: Vec<(&str, usize)> = offered
            .iter()
            .map(|fix| (fix.title(), fix.diagnostics().len()))
            .collect();
        assert_eq!(titles, [("import a", 2), ("import b", 1), ("import a", 1)]);
        let first = &offered[0];
        assert_eq!(first.text(), "count()\n");
        let [edits] = first.edits() else {
            panic!("one file expected");
        };
        assert_eq!(edits.file().document(), Some(&document));
        assert_eq!(edits.version(), Some(DocumentVersion::new(3)));
        assert_eq!(edits.text(), "count()\n");
        let texts: Vec<(TextRange, &str)> = edits
            .edits()
            .iter()
            .map(|edit| (edit.range(), edit.new_text()))
            .collect();
        assert_eq!(texts, [(range(0, 0), "import a;\n")]);
        let ranges: Vec<_> = first
            .diagnostics()
            .iter()
            .map(FileDiagnostic::range)
            .collect();
        assert_eq!(ranges, [Some(range(0, 5)), Some(range(5, 7))]);
    }

    #[test]
    fn edits_are_grouped_by_file_and_a_fix_outside_the_analysis_is_left_out() {
        let files = files();
        let (main, lib) = (files[0].0, files[1].0);
        let mut sources = backseat_base::SourceMap::new();
        let _ = sources.add("a.bs", "").unwrap();
        let _ = sources.add("b.bs", "").unwrap();
        let unknown_file = sources.add("c.bs", "").unwrap();
        let document = DocumentId::new("file:///p/src/main.bs");
        let both = Suggestion::new("both", Edit::new(Span::new(main, range(0, 0)), "1"))
            .with_edit(Edit::new(Span::new(lib, range(0, 1)), "2"))
            .with_edit(Edit::new(Span::new(main, range(7, 7)), "3"));
        let outside = Suggestion::new(
            "outside",
            Edit::new(Span::new(unknown_file, range(0, 0)), "4"),
        );
        let diagnostic = Diagnostic::error("e")
            .with_primary_span(Span::new(main, range(0, 5)))
            .with_suggestion(both)
            .with_suggestion(outside);

        let offered = quick_fixes(&[diagnostic], &files, &document, range(0, 8));

        let [fix] = offered.as_slice() else {
            panic!("one fix expected");
        };
        let edits: Vec<(Option<&std::path::Path>, Option<DocumentVersion>, Vec<&str>)> = fix
            .edits()
            .iter()
            .map(|file| {
                (
                    file.file().path(),
                    file.version(),
                    file.edits().iter().map(TextEdit::new_text).collect(),
                )
            })
            .collect();
        assert_eq!(
            edits,
            [
                (
                    Some(std::path::Path::new("/p/src/main.bs")),
                    Some(DocumentVersion::new(3)),
                    vec!["1", "3"]
                ),
                (Some(std::path::Path::new("/p/src/lib.bs")), None, vec!["2"]),
            ]
        );
    }

    #[test]
    fn a_document_outside_the_analysis_has_no_fixes() {
        let files = files();
        let main = files[0].0;
        let diagnostic = unknown(main, range(0, 5), &[("import a", main, "a")]);
        assert_eq!(
            quick_fixes(
                &[diagnostic],
                &files,
                &DocumentId::new("untitled:Untitled-1"),
                range(0, 5)
            ),
            []
        );
    }
}
