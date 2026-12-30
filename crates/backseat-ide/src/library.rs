//! The embedded `core` library in the editor (decision 0033-core-library-and-prelude, §13): its
//! file is the read-only virtual document [`CORE_DOCUMENT_URI`], whose text the language server
//! serves on request ([`core_document_text`]). Locations, links and related information that
//! point into `core` carry its URI; no diagnostics are published for it, and the server does not
//! analyze it when the editor opens it ([`is_core_document`]).

use std::sync::Arc;

use backseat_base::FileId;

use crate::document::DocumentId;
use crate::publish::{AnalyzedFile, FileName};

/// The URI of the read-only virtual document that shows the file of `core`.
pub const CORE_DOCUMENT_URI: &str = "backseat-core:/core.bs";

/// The scheme of the virtual documents of `core`, with its colon.
const CORE_SCHEME: &str = "backseat-core:";

/// The text of the virtual document `uri`: the embedded source of `core` for
/// [`CORE_DOCUMENT_URI`], `None` for any other URI.
#[must_use]
pub fn core_document_text(uri: &str) -> Option<&'static str> {
    (uri == CORE_DOCUMENT_URI).then(backseat_library::core_text)
}

/// Whether `uri` names a virtual document of `core`, which the editor shows read-only and the
/// server neither analyzes nor publishes diagnostics for.
#[must_use]
pub fn is_core_document(uri: &str) -> bool {
    uri.starts_with(CORE_SCHEME)
}

/// The analyzed file of `core` with the ID `id` in the source map of an analysis: named by its
/// virtual document, shown as `<core>/core.bs`, and not the project's own, so that nothing is
/// published for it.
pub(crate) fn core_file(id: FileId) -> (FileId, AnalyzedFile) {
    (
        id,
        AnalyzedFile {
            name: FileName::new(None, Some(DocumentId::new(CORE_DOCUMENT_URI))),
            version: None,
            text: Arc::from(backseat_library::core_text()),
            display: backseat_library::CORE_SOURCE_NAME.to_owned(),
            own: false,
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_core_document_has_the_embedded_text() {
        assert_eq!(
            core_document_text(CORE_DOCUMENT_URI),
            Some(backseat_library::core_text())
        );
        assert_eq!(core_document_text("backseat-core:/other.bs"), None);
        assert_eq!(core_document_text("file:///core.bs"), None);
        assert!(is_core_document(CORE_DOCUMENT_URI));
        assert!(!is_core_document("file:///project/src/core.bs"));
    }

    #[test]
    fn the_core_file_is_not_published() {
        let (id, file) = core_file(FileId::FIRST);
        assert_eq!(id, FileId::FIRST);
        assert!(!file.own);
        assert_eq!(file.display, "<core>/core.bs");
        assert_eq!(
            file.name.document().map(DocumentId::as_str),
            Some(CORE_DOCUMENT_URI)
        );
    }
}
