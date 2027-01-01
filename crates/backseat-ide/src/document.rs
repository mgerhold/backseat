//! Open documents, their identifiers and versions, and the store that owns
//! them.

use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::fmt;

use backseat_base::{AddFileError, FileId, SourceFile, SourceMap};
use backseat_diagnostics::Diagnostics;
use backseat_fmt::single_file_operator_set;
use backseat_syntax::{
    OperatorEnvironment, Parse, ProjectParse, TextTooLargeError, parse_project_file,
    parse_with_environment,
};

use crate::format::{Formatting, format_document};
use crate::symbols::{DocumentSymbol, document_symbols};

/// Opaque, editor-independent identifier of a document, e.g. the URI of an
/// editor buffer.
///
/// Two identifiers are equal if their strings are equal; the string is
/// neither parsed nor normalized. It is also the display name of the
/// document's source file.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub struct DocumentId(String);

impl DocumentId {
    /// Creates an identifier from its string.
    #[must_use]
    pub fn new(id: impl Into<String>) -> Self {
        Self(id.into())
    }

    /// The string of the identifier.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl From<String> for DocumentId {
    fn from(id: String) -> Self {
        Self(id)
    }
}

impl From<&str> for DocumentId {
    fn from(id: &str) -> Self {
        Self::new(id)
    }
}

/// Formats the identifier as its string.
impl fmt::Display for DocumentId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Version of a document, chosen by the caller.
///
/// Versions are `i32` values, like LSP versions, so the language server
/// converts them without loss. Each change of a document must carry a
/// strictly greater version than the current one.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub struct DocumentVersion(i32);

impl DocumentVersion {
    /// Creates a version from its number.
    #[must_use]
    pub const fn new(version: i32) -> Self {
        Self(version)
    }

    /// The number of the version.
    #[must_use]
    pub const fn get(self) -> i32 {
        self.0
    }
}

/// Formats the version as its number.
impl fmt::Display for DocumentVersion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// What a document holds, which decides how it is parsed and formatted.
///
/// The store never derives the kind from the identifier: the caller (the
/// language server) decides it when it opens the document, and a change
/// keeps it.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
pub enum DocumentKind {
    /// A source file: a module of a project or a single file, parsed with
    /// [`backseat_syntax::parse`].
    #[default]
    SourceFile,
    /// A project file, `project.bs` (decision 0025, §1 and §19), parsed
    /// with [`backseat_syntax::parse_project_file`] and formatted with
    /// [`backseat_fmt::format_project_file`]. It has no document symbols.
    ProjectFile,
}

/// The CST and the syntax diagnostics of a document, by its kind.
#[derive(Clone, Debug)]
enum Syntax {
    /// The parse of a source file, with the operator set of its bodies.
    SourceFile(Parse, Operators),
    /// The parse of a project file.
    ProjectFile(ProjectParse),
}

/// The operator set with which a source file is parsed and formatted (decision 0033, §11).
#[derive(Clone, PartialEq, Eq, Debug)]
pub(crate) enum Operators {
    /// The set of the file on its own, single-file mode: the prelude, its own operators and its
    /// imports from `core`.
    Own(OperatorEnvironment),
    /// The set of its module, which the workspace built from the stage-1 parses of its
    /// project.
    Project(OperatorEnvironment),
}

impl Operators {
    /// The environment.
    const fn environment(&self) -> &OperatorEnvironment {
        match self {
            Self::Own(environment) | Self::Project(environment) => environment,
        }
    }
}

/// One version of an open document: its text and the result of its syntax
/// analysis.
///
/// A document is an immutable snapshot: a change replaces it with a new
/// document. It owns a [`SourceMap`] with exactly one file, the text of
/// this version; the spans of its diagnostics and symbols refer to that
/// file ([`Document::file`]).
#[derive(Clone, Debug)]
pub struct Document {
    /// Identifier of the document.
    id: DocumentId,
    /// Version of this text.
    version: DocumentVersion,
    /// Source map with the text as its only file.
    sources: SourceMap,
    /// The file of the text in `sources`.
    file: FileId,
    /// The full CST and the syntax diagnostics of the text.
    syntax: Syntax,
}

impl Document {
    /// Creates the document `id` of `kind` with `text` at `version` and
    /// parses it, a source file with the operator set `project` of its module
    /// in a project, or without one with its own set (single-file mode).
    pub(crate) fn new(
        id: DocumentId,
        kind: DocumentKind,
        text: &str,
        version: DocumentVersion,
        project: Option<OperatorEnvironment>,
    ) -> Result<Self, DocumentError> {
        let mut sources = SourceMap::new();
        // The source map keeps its own copy of the text.
        let file = sources
            .add(id.as_str(), text)
            .map_err(|source| DocumentError::SourceFile {
                id: id.clone(),
                source,
            })?;
        let syntax = match kind {
            DocumentKind::SourceFile => {
                let operators = match project {
                    Some(environment) => Ok(Operators::Project(environment)),
                    None => single_file_operator_set(file, text).map(Operators::Own),
                };
                operators.and_then(|operators| {
                    parse_with_environment(file, text, operators.environment())
                        .map(|parse| Syntax::SourceFile(parse, operators))
                })
            }
            DocumentKind::ProjectFile => {
                parse_project_file(file, text, None).map(Syntax::ProjectFile)
            }
        }
        .map_err(|source| DocumentError::Parse {
            id: id.clone(),
            source,
        })?;
        Ok(Self {
            id,
            version,
            sources,
            file,
            syntax,
        })
    }

    /// The identifier of the document.
    #[must_use]
    pub const fn id(&self) -> &DocumentId {
        &self.id
    }

    /// The kind of the document, which decides how it is parsed and
    /// formatted.
    #[must_use]
    pub const fn kind(&self) -> DocumentKind {
        match self.syntax {
            Syntax::SourceFile(..) => DocumentKind::SourceFile,
            Syntax::ProjectFile(_) => DocumentKind::ProjectFile,
        }
    }

    /// The version of this text.
    #[must_use]
    pub const fn version(&self) -> DocumentVersion {
        self.version
    }

    /// The full text of the document.
    #[must_use]
    pub fn text(&self) -> &str {
        // The file was added in `Document::new`, so the lookup always
        // succeeds.
        self.sources.get(self.file).map_or("", SourceFile::text)
    }

    /// The source map of this version, which contains the text as its only
    /// file. It resolves the spans of the diagnostics and symbols and
    /// converts them to line/column positions.
    #[must_use]
    pub const fn source_map(&self) -> &SourceMap {
        &self.sources
    }

    /// The file of the text in [`Document::source_map`]; the spans of the
    /// diagnostics and symbols refer to it.
    #[must_use]
    pub const fn file(&self) -> FileId {
        self.file
    }

    /// The operator set with which the bodies of a source file are parsed and
    /// formatted (decision 0033, §11): its module's set in a project, or its
    /// own set, with the prelude, its own operators and its imports from
    /// `core`; `None` for a project file.
    #[must_use]
    pub const fn operators(&self) -> Option<&OperatorEnvironment> {
        match &self.syntax {
            Syntax::SourceFile(_, operators) => Some(operators.environment()),
            Syntax::ProjectFile(_) => None,
        }
    }

    /// The operators of a source file, with where they come from.
    pub(crate) const fn operator_source(&self) -> Option<&Operators> {
        match &self.syntax {
            Syntax::SourceFile(_, operators) => Some(operators),
            Syntax::ProjectFile(_) => None,
        }
    }

    /// The syntax diagnostics of all parsing stages (lexical, structural and
    /// expression diagnostics), ordered by the start of their primary
    /// labels; see [`Parse::diagnostics`]. The bodies are parsed with
    /// [`Document::operators`]. For a project file, they are
    /// those of [`backseat_syntax::parse_project_file`], as `backseat check`
    /// reports them.
    #[must_use]
    pub const fn diagnostics(&self) -> &Diagnostics {
        match &self.syntax {
            Syntax::SourceFile(parse, _) => parse.diagnostics(),
            Syntax::ProjectFile(parse) => parse.diagnostics(),
        }
    }

    /// The document symbols: one per function, extern declaration, class,
    /// operator declaration and precedence group with a name, in source
    /// order, with the fields and static functions of each class as its
    /// children; none for a project file. See the
    /// [crate documentation](crate#document-symbols) for their spans.
    #[must_use]
    pub fn symbols(&self) -> Vec<DocumentSymbol> {
        match &self.syntax {
            Syntax::SourceFile(parse, _) => document_symbols(parse),
            Syntax::ProjectFile(_) => Vec::new(),
        }
    }

    /// Formats the text with `backseat-fmt` and [`Document::operators`],
    /// exactly as `backseat fmt` formats the file in its project, or on its
    /// own outside one (decision 0008; decision 0033, §15), and returns the whole new text, or
    /// [`Formatting::Unchanged`] if the text is already formatted. Parts
    /// with syntax errors stay verbatim. See the
    /// [crate documentation](crate#formatting).
    ///
    /// # Errors
    ///
    /// Returns [`DocumentError::Format`] if the text is too large for the
    /// formatter (longer than `u32::MAX` bytes). The store rejects such
    /// texts when they are opened or changed, so a document of the store
    /// never returns it.
    pub fn format(&self) -> Result<Formatting, DocumentError> {
        format_document(self)
    }
}

/// The open documents, by identifier.
#[derive(Clone, Default, Debug)]
pub struct DocumentStore {
    /// The current version of each open document.
    documents: HashMap<DocumentId, Document>,
}

impl DocumentStore {
    /// Creates a store without open documents.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Opens the source file `id` with `text` at `version`, parses it and
    /// returns it; the same as [`DocumentStore::open_as`] with
    /// [`DocumentKind::SourceFile`].
    ///
    /// # Errors
    ///
    /// Returns [`DocumentError::AlreadyOpen`] if `id` is already open (the
    /// open document stays unchanged), and [`DocumentError::SourceFile`] or
    /// [`DocumentError::Parse`] if the text is longer than `u32::MAX` bytes.
    pub fn open(
        &mut self,
        id: DocumentId,
        text: &str,
        version: DocumentVersion,
    ) -> Result<&Document, DocumentError> {
        self.open_as(id, DocumentKind::SourceFile, text, version)
    }

    /// Opens the document `id` of `kind` with `text` at `version`, parses it
    /// and returns it. Its changes keep the kind.
    ///
    /// # Errors
    ///
    /// Returns [`DocumentError::AlreadyOpen`] if `id` is already open (the
    /// open document stays unchanged), and [`DocumentError::SourceFile`] or
    /// [`DocumentError::Parse`] if the text is longer than `u32::MAX` bytes.
    pub fn open_as(
        &mut self,
        id: DocumentId,
        kind: DocumentKind,
        text: &str,
        version: DocumentVersion,
    ) -> Result<&Document, DocumentError> {
        match self.documents.entry(id) {
            Entry::Occupied(entry) => Err(DocumentError::AlreadyOpen(entry.key().clone())),
            Entry::Vacant(entry) => {
                let document = Document::new(entry.key().clone(), kind, text, version, None)?;
                Ok(entry.insert(document))
            }
        }
    }

    /// Parses the open source file `id` again with the operator set
    /// `project` of its module, or with its own set if `None`, unless it was
    /// parsed with that set. Returns whether it was parsed again; a project
    /// file is never.
    ///
    /// # Errors
    ///
    /// Returns [`DocumentError::NotOpen`] if `id` is not open; the errors of
    /// parsing cannot occur for a text that the store holds.
    pub(crate) fn set_operators(
        &mut self,
        id: &DocumentId,
        project: Option<OperatorEnvironment>,
    ) -> Result<bool, DocumentError> {
        let document = self
            .documents
            .get_mut(id)
            .ok_or_else(|| DocumentError::NotOpen(id.clone()))?;
        let same = match (document.operator_source(), &project) {
            (None, _) | (Some(Operators::Own(_)), None) => true,
            (Some(Operators::Project(current)), Some(new)) => current == new,
            _ => false,
        };
        if same {
            return Ok(false);
        }
        let text = document.text().to_owned();
        *document = Document::new(
            id.clone(),
            document.kind(),
            &text,
            document.version,
            project,
        )?;
        Ok(true)
    }

    /// Replaces the full text of the open document `id` with `text` at
    /// `version`, parses it and returns the new version of the document.
    ///
    /// # Errors
    ///
    /// Returns [`DocumentError::NotOpen`] if `id` is not open,
    /// [`DocumentError::VersionNotIncreasing`] if `version` is not greater
    /// than the current version, and [`DocumentError::SourceFile`] or
    /// [`DocumentError::Parse`] if the text is longer than `u32::MAX` bytes.
    /// In each case, the document stays unchanged.
    pub fn change(
        &mut self,
        id: &DocumentId,
        text: &str,
        version: DocumentVersion,
    ) -> Result<&Document, DocumentError> {
        let document = self
            .documents
            .get_mut(id)
            .ok_or_else(|| DocumentError::NotOpen(id.clone()))?;
        if version <= document.version {
            return Err(DocumentError::VersionNotIncreasing {
                id: id.clone(),
                current: document.version,
                new: version,
            });
        }
        let project = match document.operator_source() {
            Some(Operators::Project(environment)) => Some(environment.clone()),
            _ => None,
        };
        *document = Document::new(id.clone(), document.kind(), text, version, project)?;
        Ok(document)
    }

    /// Closes the document `id` and drops its text and analysis.
    ///
    /// # Errors
    ///
    /// Returns [`DocumentError::NotOpen`] if `id` is not open.
    pub fn close(&mut self, id: &DocumentId) -> Result<(), DocumentError> {
        self.documents
            .remove(id)
            .map(|_| ())
            .ok_or_else(|| DocumentError::NotOpen(id.clone()))
    }

    /// The current version of the open document `id`.
    ///
    /// # Errors
    ///
    /// Returns [`DocumentError::NotOpen`] if `id` is not open.
    pub fn document(&self, id: &DocumentId) -> Result<&Document, DocumentError> {
        self.documents
            .get(id)
            .ok_or_else(|| DocumentError::NotOpen(id.clone()))
    }
}

/// Error returned by the operations of a [`DocumentStore`].
#[derive(Clone, PartialEq, Eq, Debug, thiserror::Error)]
#[non_exhaustive]
pub enum DocumentError {
    /// The document is already open.
    #[error("document `{0}` is already open")]
    AlreadyOpen(DocumentId),
    /// The document is not open.
    #[error("document `{0}` is not open")]
    NotOpen(DocumentId),
    /// A change does not have a greater version than the current one.
    #[error("document `{id}` is at version {current}, so it cannot change to version {new}")]
    VersionNotIncreasing {
        /// The document.
        id: DocumentId,
        /// The current version of the document.
        current: DocumentVersion,
        /// The rejected version of the change.
        new: DocumentVersion,
    },
    /// The text cannot be stored as a source file, because it is longer
    /// than `u32::MAX` bytes.
    #[error("the text of document `{id}` cannot be stored as a source file")]
    SourceFile {
        /// The document.
        id: DocumentId,
        /// The reason.
        source: AddFileError,
    },
    /// The text cannot be parsed, because it is longer than `u32::MAX`
    /// bytes.
    #[error("the text of document `{id}` cannot be parsed")]
    Parse {
        /// The document.
        id: DocumentId,
        /// The reason.
        source: TextTooLargeError,
    },
    /// The text cannot be formatted, because it is longer than `u32::MAX`
    /// bytes.
    #[error("the text of document `{id}` cannot be formatted")]
    Format {
        /// The document.
        id: DocumentId,
        /// The reason.
        source: TextTooLargeError,
    },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identifiers_compare_their_strings() {
        let id = DocumentId::new("file:///a.bs");
        assert_eq!(id, DocumentId::from("file:///a.bs"));
        assert_eq!(id, DocumentId::from("file:///a.bs".to_owned()));
        assert_ne!(id, DocumentId::from("file:///A.bs"));
        assert_eq!(id.as_str(), "file:///a.bs");
        assert_eq!(id.to_string(), "file:///a.bs");
    }

    #[test]
    fn versions_are_ordered_numbers() {
        assert!(DocumentVersion::new(-1) < DocumentVersion::new(0));
        assert_eq!(DocumentVersion::new(7).get(), 7);
        assert_eq!(DocumentVersion::new(-3).to_string(), "-3");
    }

    #[test]
    fn error_messages() {
        let id = DocumentId::new("a.bs");
        assert_eq!(
            DocumentError::AlreadyOpen(id.clone()).to_string(),
            "document `a.bs` is already open"
        );
        assert_eq!(
            DocumentError::NotOpen(id.clone()).to_string(),
            "document `a.bs` is not open"
        );
        assert_eq!(
            DocumentError::VersionNotIncreasing {
                id: id.clone(),
                current: DocumentVersion::new(3),
                new: DocumentVersion::new(2),
            }
            .to_string(),
            "document `a.bs` is at version 3, so it cannot change to version 2"
        );
        let error = DocumentError::SourceFile {
            id,
            source: AddFileError::TooManyFiles,
        };
        assert_eq!(
            error.to_string(),
            "the text of document `a.bs` cannot be stored as a source file"
        );
        assert_eq!(
            std::error::Error::source(&error).map(ToString::to_string),
            Some("too many source files (all file IDs are in use)".to_owned())
        );
    }

    #[test]
    fn documents_can_be_shared_with_worker_threads() {
        /// Compiles only if `T` is `Send + Sync`.
        const fn assert_send_sync<T: Send + Sync>() {}
        assert_send_sync::<Document>();
        assert_send_sync::<DocumentStore>();
    }
}
