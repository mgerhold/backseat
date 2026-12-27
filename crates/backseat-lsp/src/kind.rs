//! The kind of a document: which open documents are project files
//! (decision 0025, §19; record 0028, Q3).
//!
//! A document whose URI is a `file:` URI of a file named `project.bs` is a
//! project file, unless it lies below the `src/` directory of a project: a
//! directory `src` among its ancestors whose parent holds a `project.bs`.
//! Such a file is the module `project` of that project (decision 0025, §3),
//! since a document belongs to the nearest ancestor directory that holds
//! `project.bs` and whose `src/` contains it (record 0028, Q3). Every other
//! document, also one with another scheme such as `untitled:`, is a source
//! file. The kind is decided when the document is opened.

use std::path::{Path, PathBuf};

use backseat_ide::DocumentKind;

/// The name of a project file (decision 0025, §1).
const PROJECT_FILE: &str = "project.bs";

/// The kind of the document `uri`, looking for project files on disk.
pub(crate) fn document_kind(uri: &str) -> DocumentKind {
    document_kind_with(uri, Path::is_file)
}

/// The kind of the document `uri`, where `is_file` says whether a path is
/// an existing file.
fn document_kind_with(uri: &str, is_file: impl Fn(&Path) -> bool) -> DocumentKind {
    let Some(path) = file_path(uri) else {
        return DocumentKind::SourceFile;
    };
    if path.file_name().is_none_or(|name| name != PROJECT_FILE) {
        return DocumentKind::SourceFile;
    }
    let in_sources = path.ancestors().skip(1).any(|ancestor| {
        ancestor.file_name().is_some_and(|name| name == "src")
            && ancestor
                .parent()
                .is_some_and(|project| is_file(&project.join(PROJECT_FILE)))
    });
    if in_sources {
        DocumentKind::SourceFile
    } else {
        DocumentKind::ProjectFile
    }
}

/// The local path of the `file:` URI `uri` with an empty or `localhost`
/// authority, percent-decoded; `None` for other URIs and for paths that are
/// not valid UTF-8.
fn file_path(uri: &str) -> Option<PathBuf> {
    let rest = uri.strip_prefix("file://")?;
    let path = if rest.starts_with('/') {
        rest
    } else {
        rest.strip_prefix("localhost")
            .filter(|path| path.starts_with('/'))?
    };
    let path = path.split(['?', '#']).next().unwrap_or_default();
    percent_decode(path).map(PathBuf::from)
}

/// `text` with each `%XX` replaced by the byte `XX`, or `None` if an escape
/// is malformed or the result is not valid UTF-8.
fn percent_decode(text: &str) -> Option<String> {
    let mut bytes = Vec::with_capacity(text.len());
    let mut rest = text.as_bytes();
    while let Some((&byte, tail)) = rest.split_first() {
        if byte == b'%' {
            let hex = tail.get(..2)?;
            let hex = std::str::from_utf8(hex).ok()?;
            bytes.push(u8::from_str_radix(hex, 16).ok()?);
            rest = tail.get(2..)?;
        } else {
            bytes.push(byte);
            rest = tail;
        }
    }
    String::from_utf8(bytes).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The kind of `uri` where exactly the paths `files` exist.
    fn kind(uri: &str, files: &[&str]) -> DocumentKind {
        document_kind_with(uri, |path| files.iter().any(|file| Path::new(file) == path))
    }

    #[test]
    fn a_project_file_outside_sources_is_a_project_file() {
        let files = ["/home/u/demo/project.bs"];
        assert_eq!(
            kind("file:///home/u/demo/project.bs", &files),
            DocumentKind::ProjectFile
        );
        // Also when it does not exist on disk yet, and below a directory
        // `src` that belongs to no project.
        assert_eq!(
            kind("file:///new/project.bs", &[]),
            DocumentKind::ProjectFile
        );
        assert_eq!(
            kind("file:///home/u/src/demo/project.bs", &[]),
            DocumentKind::ProjectFile
        );
        // A nested project's own file, outside the `src/` of its parent.
        assert_eq!(
            kind("file:///root/tests/project.bs", &["/root/project.bs"]),
            DocumentKind::ProjectFile
        );
    }

    #[test]
    fn a_project_file_below_the_sources_of_a_project_is_a_module() {
        let files = ["/root/project.bs", "/root/src/vendor/project.bs"];
        assert_eq!(
            kind("file:///root/src/project.bs", &files),
            DocumentKind::SourceFile
        );
        assert_eq!(
            kind("file:///root/src/vendor/project.bs", &files),
            DocumentKind::SourceFile
        );
    }

    #[test]
    fn other_documents_are_source_files() {
        for uri in [
            "file:///root/src/main.bs",
            "file:///root/project.bs.txt",
            "file:///root/Project.bs",
            "untitled:Untitled-1",
            "file://host/root/project.bs",
            "file:///root/%ZZ/project.bs",
            "file:///root/%FF/project.bs",
            "file:///root/%2/project.bs",
        ] {
            assert_eq!(kind(uri, &[]), DocumentKind::SourceFile, "{uri}");
        }
    }

    #[test]
    fn uris_are_decoded() {
        assert_eq!(
            file_path("file:///a%20b/c%C3%A9/project.bs"),
            Some(PathBuf::from("/a b/cé/project.bs"))
        );
        assert_eq!(
            file_path("file://localhost/a/project.bs?x#y"),
            Some(PathBuf::from("/a/project.bs"))
        );
        assert_eq!(file_path("file://localhostx/a"), None);
        assert_eq!(file_path("file:relative"), None);
        assert_eq!(
            kind("file:///a%20b/project.bs", &[]),
            DocumentKind::ProjectFile
        );
        assert_eq!(
            kind("file:///p/sr%63/project.bs", &["/p/project.bs"]),
            DocumentKind::SourceFile
        );
    }
}
