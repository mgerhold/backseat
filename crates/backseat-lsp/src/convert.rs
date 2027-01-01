//! Conversion of the results of the IDE services to LSP values.

use backseat_base::{TextRange, TextSize};
use backseat_diagnostics::Severity;
use backseat_ide::{
    Document, DocumentSymbol, FileDiagnostic, FileName, Hover, Location, Publication, QuickFix,
    SymbolKind,
};
use gen_lsp_types as lsp;

use crate::position::{PositionEncoding, PositionMapper};
use crate::uri;

/// The `source` of every published diagnostic.
const DIAGNOSTIC_SOURCE: &str = "backseat";

/// The URI of `file`: the identifier of the open document that shows it, as the editor sent
/// it, or the `file:` URI of its path.
pub(crate) fn file_uri(file: &FileName) -> lsp::Uri {
    file.document().map_or_else(
        || lsp::Uri::from(file.path().map(uri::file_uri).unwrap_or_default()),
        |document| lsp::Uri::from(document.as_str().to_owned()),
    )
}

/// The result of `textDocument/hover` for `hover` (decision 0028 §8): the Markdown text, whose
/// links target the URIs of their files, and the range of the hovered name, in `encoding`.
pub(crate) fn hover(hover: &Hover, encoding: PositionEncoding) -> lsp::Hover {
    let mapper = PositionMapper::new(hover.text(), encoding);
    lsp::Hover {
        contents: lsp::MarkupContent {
            kind: lsp::MarkupKind::Markdown,
            value: hover.markdown(&|file| file_uri(file).0),
        }
        .into(),
        range: Some(mapper.range(hover.range())),
    }
}

/// The result of `textDocument/definition` for `location` (decision 0028 §9), in `encoding`.
pub(crate) fn location(location: &Location, encoding: PositionEncoding) -> lsp::Location {
    let mapper = PositionMapper::new(location.text(), encoding);
    lsp::Location {
        uri: file_uri(location.file()),
        range: mapper.range(location.range()),
    }
}

/// The parameters of `textDocument/publishDiagnostics` for `publication`, with positions in
/// `encoding`.
pub(crate) fn publication(
    publication: &Publication,
    encoding: PositionEncoding,
) -> lsp::PublishDiagnosticsParams {
    let mapper = PositionMapper::new(publication.text(), encoding);
    lsp::PublishDiagnosticsParams {
        uri: file_uri(publication.file()),
        version: publication
            .version()
            .map(backseat_ide::DocumentVersion::get),
        diagnostics: publication
            .diagnostics()
            .iter()
            .map(|diagnostic| convert_diagnostic(diagnostic, &mapper, encoding))
            .collect(),
    }
}

/// Converts one diagnostic of the file whose text `mapper` maps:
///
/// - The **range** is the range of the primary label; a diagnostic without a location is
///   placed at the start of the file.
/// - The **message** is the main message, followed by one line each for the message of the
///   primary label (if any), every help text (prefixed with `help: `) and every note (prefixed
///   with `note: `), in the order of the terminal renderer. Help texts and notes have no
///   location, and related information needs one, so they are part of the message.
/// - Each **secondary label** becomes a `relatedInformation` entry with its location in its
///   own file (decision 0028 §6) and its message.
/// - The **severity** maps error to error, warning to warning and note to information; the
///   **code** is passed on as a string, and the **source** is `backseat`.
fn convert_diagnostic(
    diagnostic: &FileDiagnostic,
    mapper: &PositionMapper<'_>,
    encoding: PositionEncoding,
) -> lsp::Diagnostic {
    let range = diagnostic
        .range()
        .map_or_else(lsp::Range::default, |range| mapper.range(range));

    let mut message = diagnostic.message().to_owned();
    if let Some(label) = diagnostic.label() {
        message.push('\n');
        message.push_str(label);
    }
    for help in diagnostic.help() {
        message.push_str("\nhelp: ");
        message.push_str(help);
    }
    for note in diagnostic.notes() {
        message.push_str("\nnote: ");
        message.push_str(note);
    }

    let related_information: Vec<_> = diagnostic
        .related()
        .iter()
        .map(|related| lsp::DiagnosticRelatedInformation {
            location: lsp::Location {
                uri: file_uri(related.file()),
                range: PositionMapper::new(related.text(), encoding).range(related.range()),
            },
            message: related.message().to_owned(),
        })
        .collect();

    lsp::Diagnostic {
        range,
        severity: Some(severity(diagnostic.severity())),
        code: diagnostic
            .code()
            .map(|code| lsp::Code::String(code.as_str().to_owned())),
        source: Some(DIAGNOSTIC_SOURCE.to_owned()),
        message: lsp::Message::String(message),
        related_information: (!related_information.is_empty()).then_some(related_information),
        ..lsp::Diagnostic::default()
    }
}

/// The LSP severity of `severity`.
const fn severity(severity: Severity) -> lsp::DiagnosticSeverity {
    match severity {
        Severity::Error => lsp::DiagnosticSeverity::Error,
        Severity::Warning => lsp::DiagnosticSeverity::Warning,
        // `Severity` is non-exhaustive; a severity added later is shown as
        // information until it gets its own arm.
        Severity::Note | _ => lsp::DiagnosticSeverity::Information,
    }
}

/// Converts the document symbols of `document` to hierarchical LSP
/// document symbols with positions in `encoding`. The full span becomes the
/// `range`, the name span the `selectionRange`, and the members of a class
/// its `children`.
pub(crate) fn document_symbols(
    document: &Document,
    encoding: PositionEncoding,
) -> Vec<lsp::DocumentSymbol> {
    let mapper = PositionMapper::new(document.text(), encoding);
    document
        .symbols()
        .iter()
        .map(|symbol| convert_symbol(symbol, &mapper))
        .collect()
}

/// Converts one document symbol and its children. A symbol without
/// children, such as a function or a class without fields and static
/// functions, has no `children` property.
fn convert_symbol(symbol: &DocumentSymbol, mapper: &PositionMapper<'_>) -> lsp::DocumentSymbol {
    let children: Vec<_> = symbol
        .children()
        .iter()
        .map(|child| convert_symbol(child, mapper))
        .collect();
    lsp::DocumentSymbol::new(
        symbol.name().to_owned(),
        symbol.detail().map(str::to_owned),
        symbol_kind(symbol.kind()),
        None,
        None,
        mapper.range(symbol.full_span().range()),
        mapper.range(symbol.name_span().range()),
        (!children.is_empty()).then_some(children),
    )
}

/// The LSP symbol kind of `kind` (decision 0020, §14).
const fn symbol_kind(kind: SymbolKind) -> lsp::SymbolKind {
    match kind {
        SymbolKind::Class => lsp::SymbolKind::Class,
        SymbolKind::Field => lsp::SymbolKind::Field,
        SymbolKind::Operator => lsp::SymbolKind::Operator,
        // `SymbolKind` is non-exhaustive; a kind added later is shown as a
        // function until it gets its own arm.
        SymbolKind::Function | _ => lsp::SymbolKind::Function,
    }
}

/// The code actions of `fixes` (decision 0028 §10, §12), with positions in `encoding`: each
/// of kind `quickfix`, titled with the fix's title, not preferred, with the diagnostics that it
/// fixes and a workspace edit of versioned document changes, so that the client rejects the
/// edit if a document has changed since the analysis.
pub(crate) fn code_actions(fixes: &[QuickFix], encoding: PositionEncoding) -> Vec<lsp::CodeAction> {
    fixes
        .iter()
        .map(|fix| {
            let mapper = PositionMapper::new(fix.text(), encoding);
            let diagnostics = fix
                .diagnostics()
                .iter()
                .map(|diagnostic| convert_diagnostic(diagnostic, &mapper, encoding))
                .collect();
            let changes = fix
                .edits()
                .iter()
                .map(|file| {
                    let mapper = PositionMapper::new(file.text(), encoding);
                    let edits = file
                        .edits()
                        .iter()
                        .map(|edit| {
                            lsp::TextEdit {
                                range: mapper.range(edit.range()),
                                new_text: edit.new_text().to_owned(),
                            }
                            .into()
                        })
                        .collect();
                    lsp::TextDocumentEdit {
                        text_document: lsp::OptionalVersionedTextDocumentIdentifier {
                            version: file.version().map(backseat_ide::DocumentVersion::get),
                            text_document_identifier: lsp::TextDocumentIdentifier {
                                uri: file_uri(file.file()),
                            },
                        },
                        edits,
                    }
                    .into()
                })
                .collect();
            lsp::CodeAction {
                title: fix.title().to_owned(),
                kind: Some(lsp::CodeActionKind::QuickFix),
                diagnostics: Some(diagnostics),
                // None is preferred, also with a single exporting module (owner Q14).
                is_preferred: Some(false),
                edit: Some(lsp::WorkspaceEdit {
                    document_changes: Some(changes),
                    ..lsp::WorkspaceEdit::default()
                }),
                ..lsp::CodeAction::default()
            }
        })
        .collect()
}

/// The edit that replaces the whole text of `document` by `new_text`, with
/// its range in `encoding`: from the start of the document to its end.
pub(crate) fn whole_document_edit(
    document: &Document,
    new_text: String,
    encoding: PositionEncoding,
) -> lsp::TextEdit {
    let text = document.text();
    let mapper = PositionMapper::new(text, encoding);
    let end = TextSize::new(u32::try_from(text.len()).unwrap_or(u32::MAX));
    lsp::TextEdit {
        range: mapper.range(TextRange::new(TextSize::new(0), end)),
        new_text,
    }
}

/// The message of `error` followed by the messages of its sources, each
/// after `: `, so that a protocol error names the reason.
pub(crate) fn error_message(error: &dyn std::error::Error) -> String {
    let mut message = error.to_string();
    let mut source = error.source();
    while let Some(cause) = source {
        message.push_str(": ");
        message.push_str(&cause.to_string());
        source = cause.source();
    }
    message
}

#[cfg(test)]
mod tests {
    use super::*;
    use backseat_ide::{DocumentError, DocumentId, DocumentVersion, Output, Workspace};

    #[test]
    fn symbol_kinds_map_to_lsp_symbol_kinds() {
        assert_eq!(symbol_kind(SymbolKind::Function), lsp::SymbolKind::Function);
        assert_eq!(symbol_kind(SymbolKind::Class), lsp::SymbolKind::Class);
        assert_eq!(symbol_kind(SymbolKind::Field), lsp::SymbolKind::Field);
        assert_eq!(symbol_kind(SymbolKind::Operator), lsp::SymbolKind::Operator);
    }

    #[test]
    fn severities_map_to_lsp_severities() {
        assert_eq!(severity(Severity::Error), lsp::DiagnosticSeverity::Error);
        assert_eq!(
            severity(Severity::Warning),
            lsp::DiagnosticSeverity::Warning
        );
        assert_eq!(
            severity(Severity::Note),
            lsp::DiagnosticSeverity::Information
        );
    }

    /// The syntax diagnostics of `text` as published when it is opened as the untitled
    /// document `id`.
    fn published(
        id: &str,
        text: &str,
        encoding: PositionEncoding,
    ) -> lsp::PublishDiagnosticsParams {
        let mut workspace = Workspace::new();
        let outputs = workspace
            .open(&DocumentId::new(id), None, text, DocumentVersion::new(7))
            .unwrap();
        let Some(Output::Publish(syntax)) = outputs.first() else {
            panic!("{outputs:?}");
        };
        publication(syntax, encoding)
    }

    #[test]
    fn a_syntax_diagnostic_is_published_for_the_documents_uri_and_version() {
        // The parts of a diagnostic and related information in other files are checked over
        // the protocol, in `tests/server.rs` and `tests/projects.rs`.
        let params = published(
            "untitled:a",
            "function f() ~> I32 {\n    1 +\n}\n",
            PositionEncoding::Utf16,
        );
        assert_eq!(params.uri, lsp::Uri::from("untitled:a".to_owned()));
        assert_eq!(params.version, Some(7));
        let diagnostic = &params.diagnostics[0];
        assert_eq!(diagnostic.severity, Some(lsp::DiagnosticSeverity::Error));
        assert_eq!(diagnostic.source.as_deref(), Some("backseat"));
        assert!(matches!(diagnostic.code, Some(lsp::Code::String(_))));
    }

    #[test]
    fn error_messages_name_their_sources() {
        let error = DocumentError::SourceFile {
            id: DocumentId::new("file:///a.bs"),
            source: backseat_base::AddFileError::TooManyFiles,
        };
        assert_eq!(
            error_message(&error),
            "the text of document `file:///a.bs` cannot be stored as a source file: \
             too many source files (all file IDs are in use)"
        );
        let error = DocumentError::NotOpen(DocumentId::new("file:///a.bs"));
        assert_eq!(error_message(&error), "document `file:///a.bs` is not open");
    }
}
