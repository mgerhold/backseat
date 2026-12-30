//! Formatting: the text of a document as `backseat fmt` formats it.

use backseat_fmt::OperatorEnvironment;

use crate::document::{Document, DocumentError, DocumentKind};

/// The result of formatting a document ([`Document::format`]).
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub enum Formatting {
    /// The document is already formatted: formatting does not change its
    /// text.
    Unchanged,
    /// Formatting changes the text of the document; this is the whole new
    /// text.
    Changed(String),
}

impl Formatting {
    /// The whole new text if formatting changes the document, and `None`
    /// if the document is already formatted.
    #[must_use]
    pub fn new_text(&self) -> Option<&str> {
        match self {
            Self::Unchanged => None,
            Self::Changed(text) => Some(text),
        }
    }
}

/// Formats the text of `document` with [`backseat_fmt::format`], or with
/// [`backseat_fmt::format_project_file`] for a project file. Source files are formatted with the
/// empty operator environment until the operators in scope are known (decision 0031, §20).
pub(crate) fn format_document(document: &Document) -> Result<Formatting, DocumentError> {
    let formatted = match document.kind() {
        DocumentKind::SourceFile => backseat_fmt::format(
            document.file(),
            document.text(),
            &OperatorEnvironment::new(),
        ),
        DocumentKind::ProjectFile => {
            backseat_fmt::format_project_file(document.file(), document.text())
        }
    }
    .map_err(|source| DocumentError::Format {
        id: document.id().clone(),
        source,
    })?;
    Ok(if formatted.text() == document.text() {
        Formatting::Unchanged
    } else {
        Formatting::Changed(formatted.into_text())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_new_text_exists_only_for_a_change() {
        assert_eq!(Formatting::Unchanged.new_text(), None);
        assert_eq!(
            Formatting::Changed("x\n".to_owned()).new_text(),
            Some("x\n")
        );
    }
}
