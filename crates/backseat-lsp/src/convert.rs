//! Conversion of the results of the IDE services to LSP values.

use backseat_base::{TextRange, TextSize};
use backseat_diagnostics::Severity;
use backseat_ide::{Document, DocumentSymbol, SymbolKind};
use gen_lsp_types as lsp;

use crate::position::{PositionEncoding, PositionMapper};

/// The `source` of every published diagnostic.
const DIAGNOSTIC_SOURCE: &str = "backseat";

/// Converts the syntax diagnostics of `document`, whose URI is `uri`, to LSP
/// diagnostics with positions in `encoding`.
pub(crate) fn diagnostics(
    document: &Document,
    uri: &lsp::Uri,
    encoding: PositionEncoding,
) -> Vec<lsp::Diagnostic> {
    let mapper = PositionMapper::new(document.text(), encoding);
    document
        .diagnostics()
        .iter()
        .map(|diagnostic| convert_diagnostic(diagnostic, uri, &mapper))
        .collect()
}

/// Converts one diagnostic of the document `uri`:
///
/// - The **range** is the range of the primary label; a diagnostic without
///   a primary label is placed at the start of the document.
/// - The **message** is the main message, followed by one line each for
///   the message of the primary label (if any), every help text (prefixed
///   with `help: `) and every note (prefixed with `note: `), in the order
///   of the terminal renderer. Help texts and notes have no location, and
///   related information needs one, so they are part of the message.
/// - Each **secondary label** becomes a `relatedInformation` entry with its
///   location in the same document and its message.
/// - The **severity** maps error to error, warning to warning and note to
///   information; the **code** is passed on as a string, and the
///   **source** is `backseat`.
fn convert_diagnostic(
    diagnostic: &backseat_diagnostics::Diagnostic,
    uri: &lsp::Uri,
    mapper: &PositionMapper<'_>,
) -> lsp::Diagnostic {
    let range = diagnostic
        .primary_label()
        .map_or_else(lsp::Range::default, |label| {
            mapper.range(label.span().range())
        });

    let mut message = diagnostic.message().to_owned();
    if let Some(label) = diagnostic.primary_label().and_then(|label| label.message()) {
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
        .secondary_labels()
        .iter()
        .map(|label| lsp::DiagnosticRelatedInformation {
            location: lsp::Location {
                uri: uri.clone(),
                range: mapper.range(label.span().range()),
            },
            message: label.message().to_owned(),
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
        None,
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
        // `SymbolKind` is non-exhaustive; a kind added later is shown as a
        // function until it gets its own arm.
        SymbolKind::Function | _ => lsp::SymbolKind::Function,
    }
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
    use backseat_base::{AddFileError, FileId, SourceMap, Span};
    use backseat_ide::{DocumentError, DocumentId};

    /// A span of the single file of a fresh source map.
    fn span(start: u32, end: u32) -> Span {
        let mut sources = SourceMap::new();
        let file: FileId = sources.add("a.bs", "").unwrap();
        Span::new(
            file,
            TextRange::new(TextSize::new(start), TextSize::new(end)),
        )
    }

    #[test]
    fn symbol_kinds_map_to_lsp_symbol_kinds() {
        assert_eq!(symbol_kind(SymbolKind::Function), lsp::SymbolKind::Function);
        assert_eq!(symbol_kind(SymbolKind::Class), lsp::SymbolKind::Class);
        assert_eq!(symbol_kind(SymbolKind::Field), lsp::SymbolKind::Field);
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

    #[test]
    fn all_parts_of_a_diagnostic_are_converted() {
        let text = "aä\nbc";
        let mapper = PositionMapper::new(text, PositionEncoding::Utf16);
        let uri = lsp::Uri::from("file:///a.bs");
        let diagnostic = backseat_diagnostics::Diagnostic::warning("main message")
            .with_code("E0001")
            .with_primary_label_message(span(4, 6), "primary label")
            .with_secondary_label(span(1, 3), "secondary label")
            .with_note("first note")
            .with_note("second note")
            .with_help("some help");
        let converted = convert_diagnostic(&diagnostic, &uri, &mapper);

        let position = |line, character| lsp::Position { line, character };
        let expected = lsp::Diagnostic {
            range: lsp::Range {
                start: position(1, 0),
                end: position(1, 2),
            },
            severity: Some(lsp::DiagnosticSeverity::Warning),
            code: Some(lsp::Code::String("E0001".to_owned())),
            source: Some("backseat".to_owned()),
            message: lsp::Message::String(
                "main message\nprimary label\nhelp: some help\nnote: first note\nnote: second note"
                    .to_owned(),
            ),
            related_information: Some(vec![lsp::DiagnosticRelatedInformation {
                location: lsp::Location {
                    uri,
                    range: lsp::Range {
                        start: position(0, 1),
                        end: position(0, 2),
                    },
                },
                message: "secondary label".to_owned(),
            }]),
            ..lsp::Diagnostic::default()
        };
        assert_eq!(converted, expected);
    }

    #[test]
    fn a_diagnostic_without_location_is_placed_at_the_start() {
        let mapper = PositionMapper::new("x\ny", PositionEncoding::Utf8);
        let uri = lsp::Uri::from("file:///a.bs");
        let diagnostic = backseat_diagnostics::Diagnostic::note("only a message");
        let converted = convert_diagnostic(&diagnostic, &uri, &mapper);
        assert_eq!(converted.range, lsp::Range::default());
        assert_eq!(
            converted.severity,
            Some(lsp::DiagnosticSeverity::Information)
        );
        assert_eq!(converted.code, None);
        assert_eq!(
            converted.message,
            lsp::Message::String("only a message".to_owned())
        );
        assert_eq!(converted.related_information, None);
    }

    #[test]
    fn error_messages_name_their_sources() {
        let error = DocumentError::SourceFile {
            id: DocumentId::new("file:///a.bs"),
            source: AddFileError::TooManyFiles,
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
