//! Structured suggestions: edits of the source that fix a diagnostic
//! (decision 0028-ide-semantic-services, §10).

use backseat_base::Span;

/// A replacement of the text at a span by a new text: an insertion if the
/// span is empty.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct Edit {
    /// The replaced text; empty for an insertion.
    span: Span,
    /// The text that takes its place.
    new_text: String,
}

impl Edit {
    /// The edit that replaces the text at `span` by `new_text`.
    pub fn new(span: Span, new_text: impl Into<String>) -> Self {
        Self {
            span,
            new_text: new_text.into(),
        }
    }

    /// The replaced text's span; empty for an insertion.
    #[must_use]
    pub const fn span(&self) -> Span {
        self.span
    }

    /// The text that takes the place of the span's text.
    #[must_use]
    pub fn new_text(&self) -> &str {
        &self.new_text
    }
}

/// A fix that a diagnostic suggests: a message for the user and the edits
/// that carry it out, applied together.
///
/// The edits do not overlap; their spans refer to the files of the source
/// map of the diagnostic.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct Suggestion {
    /// The message, e.g. ``import `Point` from `shapes` ``.
    message: String,
    /// The edits, at least one.
    edits: Vec<Edit>,
}

impl Suggestion {
    /// The suggestion with `message` and the single edit `edit`.
    pub fn new(message: impl Into<String>, edit: Edit) -> Self {
        Self {
            message: message.into(),
            edits: vec![edit],
        }
    }

    /// The suggestion with `edit` appended to its edits.
    #[must_use]
    pub fn with_edit(mut self, edit: Edit) -> Self {
        self.edits.push(edit);
        self
    }

    /// The message.
    #[must_use]
    pub fn message(&self) -> &str {
        &self.message
    }

    /// The edits, in the order they were added; at least one.
    #[must_use]
    pub fn edits(&self) -> &[Edit] {
        &self.edits
    }

    /// Replaces the span of every edit by `map` of it.
    pub(crate) fn map_spans(&mut self, map: &mut impl FnMut(Span) -> Span) {
        for edit in &mut self.edits {
            edit.span = map(edit.span);
        }
    }

    /// Replaces the message by `map` of it.
    pub(crate) fn map_message(&mut self, map: &mut impl FnMut(&str) -> String) {
        self.message = map(&self.message);
    }
}

#[cfg(test)]
mod tests {
    use backseat_base::{SourceMap, TextRange, TextSize};

    use super::*;

    #[test]
    fn a_suggestion_has_a_message_and_its_edits_in_order() {
        let mut sources = SourceMap::new();
        let file = sources.add("main.bs", "function main() {}\n").unwrap();
        let name = Span::new(file, TextRange::new(TextSize::new(9), TextSize::new(13)));
        let start = Span::new(file, TextRange::empty(TextSize::new(0)));

        let suggestion = Suggestion::new("rename `main`", Edit::new(name, "start"))
            .with_edit(Edit::new(start, "// renamed\n"));

        assert_eq!(suggestion.message(), "rename `main`");
        let edits: Vec<_> = suggestion
            .edits()
            .iter()
            .map(|edit| (edit.span(), edit.new_text()))
            .collect();
        assert_eq!(edits, [(name, "start"), (start, "// renamed\n")]);
    }
}
