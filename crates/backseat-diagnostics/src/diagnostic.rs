//! A single diagnostic and its parts.

use backseat_base::Span;

use crate::Suggestion;

/// How serious a diagnostic is.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
#[non_exhaustive]
pub enum Severity {
    /// A problem that makes the compilation fail.
    Error,
    /// A likely problem that does not make the compilation fail.
    Warning,
    /// Informational message.
    Note,
}

impl Severity {
    /// Stable lowercase name of the severity (`"error"`, `"warning"` or
    /// `"note"`), e.g. for test expectations.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Error => "error",
            Self::Warning => "warning",
            Self::Note => "note",
        }
    }
}

/// Stable identifier of a kind of diagnostic.
///
/// The code is an opaque string; no catalog or numbering scheme exists yet,
/// and the content is not validated.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct DiagnosticCode(String);

impl DiagnosticCode {
    /// Creates a code from its textual form.
    pub fn new(code: impl Into<String>) -> Self {
        Self(code.into())
    }

    /// The textual form of the code.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl From<&str> for DiagnosticCode {
    fn from(code: &str) -> Self {
        Self::new(code)
    }
}

impl From<String> for DiagnosticCode {
    fn from(code: String) -> Self {
        Self::new(code)
    }
}

/// The main location of a diagnostic, with an optional message.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct PrimaryLabel {
    /// The labeled location.
    span: Span,
    /// Optional message shown at the location.
    message: Option<String>,
}

impl PrimaryLabel {
    /// Creates a primary label without a message.
    #[must_use]
    pub const fn new(span: Span) -> Self {
        Self {
            span,
            message: None,
        }
    }

    /// Creates a primary label with a message.
    pub fn with_message(span: Span, message: impl Into<String>) -> Self {
        Self {
            span,
            message: Some(message.into()),
        }
    }

    /// The labeled location.
    #[must_use]
    pub const fn span(&self) -> Span {
        self.span
    }

    /// The label's message, if any.
    #[must_use]
    pub fn message(&self) -> Option<&str> {
        self.message.as_deref()
    }
}

/// An additional location related to a diagnostic, with a message.
///
/// The span may refer to a different file than the primary label.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct SecondaryLabel {
    /// The labeled location.
    span: Span,
    /// Message shown at the location.
    message: String,
}

impl SecondaryLabel {
    /// Creates a secondary label.
    pub fn new(span: Span, message: impl Into<String>) -> Self {
        Self {
            span,
            message: message.into(),
        }
    }

    /// The labeled location.
    #[must_use]
    pub const fn span(&self) -> Span {
        self.span
    }

    /// The label's message.
    #[must_use]
    pub fn message(&self) -> &str {
        &self.message
    }
}

/// A structured, renderer-independent diagnostic.
///
/// Create one with [`Diagnostic::error`], [`Diagnostic::warning`],
/// [`Diagnostic::note`] or [`Diagnostic::new`] and add the optional parts
/// with the chained `with_*` methods. See the [crate documentation](crate)
/// for the model.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Diagnostic {
    /// How severe the diagnostic is.
    severity: Severity,
    /// The main message.
    message: String,
    /// Optional stable diagnostic code.
    code: Option<DiagnosticCode>,
    /// The main location, if the diagnostic has one.
    primary_label: Option<PrimaryLabel>,
    /// Additional related locations, in the order they were added.
    secondary_labels: Vec<SecondaryLabel>,
    /// Notes, in the order they were added.
    notes: Vec<String>,
    /// Help texts, in the order they were added.
    help: Vec<String>,
    /// Suggested fixes, in the order they were added.
    suggestions: Vec<Suggestion>,
}

impl Diagnostic {
    /// Creates a diagnostic with the given severity and message and no other
    /// parts.
    pub fn new(severity: Severity, message: impl Into<String>) -> Self {
        Self {
            severity,
            message: message.into(),
            code: None,
            primary_label: None,
            secondary_labels: Vec::new(),
            notes: Vec::new(),
            help: Vec::new(),
            suggestions: Vec::new(),
        }
    }

    /// Creates an error diagnostic.
    pub fn error(message: impl Into<String>) -> Self {
        Self::new(Severity::Error, message)
    }

    /// Creates a warning diagnostic.
    pub fn warning(message: impl Into<String>) -> Self {
        Self::new(Severity::Warning, message)
    }

    /// Creates a note diagnostic.
    pub fn note(message: impl Into<String>) -> Self {
        Self::new(Severity::Note, message)
    }

    /// Sets the diagnostic code, replacing any previous code.
    #[must_use]
    pub fn with_code(mut self, code: impl Into<DiagnosticCode>) -> Self {
        self.code = Some(code.into());
        self
    }

    /// Sets the primary label, replacing any previous primary label.
    #[must_use]
    pub fn with_primary_label(mut self, label: PrimaryLabel) -> Self {
        self.primary_label = Some(label);
        self
    }

    /// Sets a primary label without a message at `span`, replacing any
    /// previous primary label.
    #[must_use]
    pub fn with_primary_span(self, span: Span) -> Self {
        self.with_primary_label(PrimaryLabel::new(span))
    }

    /// Sets a primary label with a message at `span`, replacing any previous
    /// primary label.
    #[must_use]
    pub fn with_primary_label_message(self, span: Span, message: impl Into<String>) -> Self {
        self.with_primary_label(PrimaryLabel::with_message(span, message))
    }

    /// Appends a secondary label.
    #[must_use]
    pub fn with_secondary_label(mut self, span: Span, message: impl Into<String>) -> Self {
        self.secondary_labels
            .push(SecondaryLabel::new(span, message));
        self
    }

    /// Appends a note.
    #[must_use]
    pub fn with_note(mut self, note: impl Into<String>) -> Self {
        self.notes.push(note.into());
        self
    }

    /// Appends a help message.
    #[must_use]
    pub fn with_help(mut self, help: impl Into<String>) -> Self {
        self.help.push(help.into());
        self
    }

    /// Appends a suggested fix (decision 0028-ide-semantic-services, §10).
    /// The terminal renderer does not show suggestions.
    #[must_use]
    pub fn with_suggestion(mut self, suggestion: Suggestion) -> Self {
        self.suggestions.push(suggestion);
        self
    }

    /// The diagnostic with every span, of the primary label, the secondary
    /// labels and the edits of the suggestions, replaced by `map` of it. Used where a stage
    /// reports positions that a later step maps to the source, such as the
    /// tokens of a token sequence that come from several places.
    #[must_use]
    pub fn map_spans(mut self, mut map: impl FnMut(Span) -> Span) -> Self {
        if let Some(label) = &mut self.primary_label {
            label.span = map(label.span);
        }
        for label in &mut self.secondary_labels {
            label.span = map(label.span);
        }
        for suggestion in &mut self.suggestions {
            suggestion.map_spans(&mut map);
        }
        self
    }

    /// The diagnostic with every text, the message, the label messages, the
    /// notes, the help messages and the messages of the suggestions,
    /// replaced by `map` of it; the new texts of edits are code and stay. Used where a
    /// stage writes a name that only a later step can print, such as a name
    /// that depends on the state at the end of an analysis.
    #[must_use]
    pub fn map_text(mut self, mut map: impl FnMut(&str) -> String) -> Self {
        self.message = map(&self.message);
        if let Some(message) = self
            .primary_label
            .as_mut()
            .and_then(|label| label.message.as_mut())
        {
            *message = map(message);
        }
        for label in &mut self.secondary_labels {
            label.message = map(&label.message);
        }
        for text in self.notes.iter_mut().chain(&mut self.help) {
            *text = map(text);
        }
        for suggestion in &mut self.suggestions {
            suggestion.map_message(&mut map);
        }
        self
    }

    /// The severity.
    #[must_use]
    pub const fn severity(&self) -> Severity {
        self.severity
    }

    /// The main message.
    #[must_use]
    pub fn message(&self) -> &str {
        &self.message
    }

    /// The diagnostic code, if any.
    #[must_use]
    pub const fn code(&self) -> Option<&DiagnosticCode> {
        self.code.as_ref()
    }

    /// The primary label, or `None` if the diagnostic has no source location.
    #[must_use]
    pub const fn primary_label(&self) -> Option<&PrimaryLabel> {
        self.primary_label.as_ref()
    }

    /// The secondary labels in the order they were added.
    #[must_use]
    pub fn secondary_labels(&self) -> &[SecondaryLabel] {
        &self.secondary_labels
    }

    /// The notes in the order they were added.
    #[must_use]
    pub fn notes(&self) -> &[String] {
        &self.notes
    }

    /// The help messages in the order they were added.
    #[must_use]
    pub fn help(&self) -> &[String] {
        &self.help
    }

    /// The suggested fixes in the order they were added.
    #[must_use]
    pub fn suggestions(&self) -> &[Suggestion] {
        &self.suggestions
    }
}

#[cfg(test)]
mod tests {
    use backseat_base::{SourceMap, TextRange, TextSize};

    use super::*;
    use crate::Edit;

    fn span(file: backseat_base::FileId, start: u32, end: u32) -> Span {
        Span::new(
            file,
            TextRange::new(TextSize::new(start), TextSize::new(end)),
        )
    }

    #[test]
    fn error_with_all_parts_exposes_each_field() {
        let mut sources = SourceMap::new();
        let main = sources
            .add("main.bs", "function main() ~> I32 {\n    answer()\n}\n")
            .unwrap();
        let lib = sources
            .add("lib.bs", "function answer() ~> Bool {\n    true\n}\n")
            .unwrap();
        let call = span(main, 29, 37);
        let return_type = span(lib, 21, 25);

        let diagnostic = Diagnostic::error("mismatched return type")
            .with_code("type-mismatch")
            .with_primary_label_message(call, "expected `I32`, found `Bool`")
            .with_secondary_label(return_type, "return type declared here")
            .with_note("`main` must return `I32`")
            .with_help("change the return type of `answer` to `I32`");

        assert_eq!(diagnostic.severity(), Severity::Error);
        assert_eq!(diagnostic.message(), "mismatched return type");
        assert_eq!(
            diagnostic.code(),
            Some(&DiagnosticCode::new("type-mismatch"))
        );
        assert_eq!(diagnostic.code().unwrap().as_str(), "type-mismatch");

        let primary = diagnostic.primary_label().unwrap();
        assert_eq!(primary.span(), call);
        assert_eq!(primary.message(), Some("expected `I32`, found `Bool`"));
        assert_eq!(sources.resolve(primary.span()).unwrap(), "answer()");

        let [secondary] = diagnostic.secondary_labels() else {
            panic!("expected exactly one secondary label");
        };
        assert_eq!(secondary.span(), return_type);
        assert_eq!(secondary.span().file(), lib);
        assert_ne!(secondary.span().file(), primary.span().file());
        assert_eq!(secondary.message(), "return type declared here");
        assert_eq!(sources.resolve(secondary.span()).unwrap(), "Bool");

        assert_eq!(diagnostic.notes(), ["`main` must return `I32`"]);
        assert_eq!(
            diagnostic.help(),
            ["change the return type of `answer` to `I32`"]
        );
    }

    #[test]
    fn mapping_spans_replaces_the_span_of_every_label_and_keeps_the_rest() {
        let mut sources = SourceMap::new();
        let file = sources.add("main.bs", "function main() {}\n").unwrap();
        let diagnostic = Diagnostic::error("mismatched types")
            .with_primary_label_message(span(file, 0, 8), "here")
            .with_secondary_label(span(file, 9, 13), "first")
            .with_secondary_label(span(file, 14, 15), "second")
            .with_note("a note");

        let shifted =
            diagnostic.map_spans(|span| Span::new(span.file(), span.range() + TextSize::new(100)));

        assert_eq!(shifted.message(), "mismatched types");
        let primary = shifted.primary_label().unwrap();
        assert_eq!(primary.span(), span(file, 100, 108));
        assert_eq!(primary.message(), Some("here"));
        let spans: Vec<_> = shifted
            .secondary_labels()
            .iter()
            .map(|label| (label.span(), label.message()))
            .collect();
        assert_eq!(
            spans,
            [
                (span(file, 109, 113), "first"),
                (span(file, 114, 115), "second")
            ]
        );
        assert_eq!(shifted.notes(), ["a note"]);
    }

    #[test]
    fn mapping_the_spans_of_a_diagnostic_without_labels_changes_nothing() {
        let diagnostic = Diagnostic::error("cannot find a linker");
        let mapped = diagnostic
            .clone()
            .map_spans(|_| panic!("a diagnostic without labels has no span to map"));
        assert_eq!(mapped, diagnostic);
    }

    #[test]
    fn mapping_the_texts_of_a_diagnostic_changes_every_text_but_the_spans() {
        let mut sources = SourceMap::new();
        let file = sources.add("main.bs", "let x = y;").unwrap();
        let diagnostic = Diagnostic::error("a x")
            .with_code("E0001")
            .with_primary_label_message(span(file, 0, 3), "b x")
            .with_secondary_label(span(file, 4, 5), "c x")
            .with_note("d x")
            .with_help("e x");

        let mapped = diagnostic.map_text(|text| text.replace('x', "y"));

        assert_eq!(mapped.message(), "a y");
        assert_eq!(mapped.code().map(DiagnosticCode::as_str), Some("E0001"));
        let primary = mapped.primary_label().unwrap();
        assert_eq!(
            (primary.span(), primary.message()),
            (span(file, 0, 3), Some("b y"))
        );
        let secondary = mapped.secondary_labels().first().unwrap();
        assert_eq!(
            (secondary.span(), secondary.message()),
            (span(file, 4, 5), "c y")
        );
        assert_eq!(mapped.notes(), ["d y"]);
        assert_eq!(mapped.help(), ["e y"]);
    }

    #[test]
    fn suggestions_are_kept_in_order_and_mapped_with_the_spans_and_texts() {
        let mut sources = SourceMap::new();
        let file = sources.add("main.bs", "let x = y;").unwrap();
        let first = Suggestion::new("import `y` from `a`", Edit::new(span(file, 0, 0), "a\n"));
        let second = Suggestion::new("import `y` from `b`", Edit::new(span(file, 0, 0), "b\n"))
            .with_edit(Edit::new(span(file, 8, 9), "z"));
        let diagnostic = Diagnostic::error("cannot find `y`")
            .with_primary_span(span(file, 8, 9))
            .with_help("import it")
            .with_suggestion(first.clone())
            .with_suggestion(second);

        let [one, two] = diagnostic.suggestions() else {
            panic!("expected two suggestions");
        };
        assert_eq!(one, &first);
        assert_eq!(two.message(), "import `y` from `b`");
        assert_eq!(two.edits().len(), 2);
        assert_eq!(diagnostic.help(), ["import it"]);

        let shifted = diagnostic
            .clone()
            .map_spans(|span| Span::new(span.file(), span.range() + TextSize::new(1)));
        let spans: Vec<_> = shifted
            .suggestions()
            .iter()
            .flat_map(Suggestion::edits)
            .map(|edit| (edit.span(), edit.new_text()))
            .collect();
        assert_eq!(
            spans,
            [
                (span(file, 1, 1), "a\n"),
                (span(file, 1, 1), "b\n"),
                (span(file, 9, 10), "z")
            ]
        );

        let renamed = diagnostic.map_text(|text| text.replace('y', "w"));
        let messages: Vec<_> = renamed
            .suggestions()
            .iter()
            .map(Suggestion::message)
            .collect();
        assert_eq!(messages, ["import `w` from `a`", "import `w` from `b`"]);
        // The new texts are code, not messages.
        assert_eq!(renamed.suggestions()[1].edits()[1].new_text(), "z");
    }

    #[test]
    fn diagnostic_without_primary_label() {
        let diagnostic = Diagnostic::error("cannot find a linker")
            .with_note("searched the directories in `PATH`");

        assert_eq!(diagnostic.severity(), Severity::Error);
        assert_eq!(diagnostic.message(), "cannot find a linker");
        assert_eq!(diagnostic.code(), None);
        assert_eq!(diagnostic.primary_label(), None);
        assert_eq!(diagnostic.secondary_labels(), []);
        assert_eq!(diagnostic.notes(), ["searched the directories in `PATH`"]);
        assert_eq!(diagnostic.help(), Vec::<String>::new());
    }

    #[test]
    fn primary_label_message_is_optional() {
        let mut sources = SourceMap::new();
        let file = sources.add("main.bs", "x").unwrap();

        let diagnostic = Diagnostic::warning("unused value").with_primary_span(span(file, 0, 1));

        let primary = diagnostic.primary_label().unwrap();
        assert_eq!(primary.span(), span(file, 0, 1));
        assert_eq!(primary.message(), None);
    }

    #[test]
    fn repeated_parts_are_kept_in_order_and_singular_parts_are_replaced() {
        let mut sources = SourceMap::new();
        let file = sources.add("main.bs", "abc").unwrap();

        let diagnostic = Diagnostic::note("info")
            .with_code("first")
            .with_code(String::from("second"))
            .with_primary_span(span(file, 0, 1))
            .with_primary_label(PrimaryLabel::with_message(span(file, 1, 2), "here"))
            .with_secondary_label(span(file, 0, 1), "one")
            .with_secondary_label(span(file, 2, 3), "two")
            .with_note("note one")
            .with_note("note two")
            .with_help("help one")
            .with_help("help two");

        assert_eq!(diagnostic.code().unwrap().as_str(), "second");
        assert_eq!(
            diagnostic.primary_label(),
            Some(&PrimaryLabel::with_message(span(file, 1, 2), "here"))
        );
        assert_eq!(
            diagnostic.secondary_labels(),
            [
                SecondaryLabel::new(span(file, 0, 1), "one"),
                SecondaryLabel::new(span(file, 2, 3), "two"),
            ]
        );
        assert_eq!(diagnostic.notes(), ["note one", "note two"]);
        assert_eq!(diagnostic.help(), ["help one", "help two"]);
    }

    #[test]
    fn constructors_set_severity() {
        assert_eq!(Diagnostic::error("e").severity(), Severity::Error);
        assert_eq!(Diagnostic::warning("w").severity(), Severity::Warning);
        assert_eq!(Diagnostic::note("n").severity(), Severity::Note);
        assert_eq!(
            Diagnostic::new(Severity::Warning, "w"),
            Diagnostic::warning("w")
        );
    }

    #[test]
    fn severity_names_are_stable() {
        assert_eq!(Severity::Error.as_str(), "error");
        assert_eq!(Severity::Warning.as_str(), "warning");
        assert_eq!(Severity::Note.as_str(), "note");
    }

    #[test]
    fn diagnostic_clones_compare_equal() {
        let diagnostic = Diagnostic::error("e").with_help("h");
        assert_eq!(diagnostic.clone(), diagnostic);
        assert_ne!(diagnostic, Diagnostic::error("e"));
    }

    #[test]
    fn types_are_send_and_sync() {
        fn assert_send_sync<T: Send + Sync>() {}
        assert_send_sync::<Severity>();
        assert_send_sync::<DiagnosticCode>();
        assert_send_sync::<PrimaryLabel>();
        assert_send_sync::<SecondaryLabel>();
        assert_send_sync::<Diagnostic>();
        assert_send_sync::<Suggestion>();
        assert_send_sync::<Edit>();
        assert_send_sync::<crate::Diagnostics>();
    }
}
