//! The libraries embedded in the Backseat compiler (decision 0033-core-library-and-prelude,
//! §1, §12): the sources of the module `core`.
//!
//! `core` is written in Backseat in the repository's directory `library/core/` and mounted as
//! the module `core` of every program, in projects and in single-file mode (decision 0033, §2).
//! It declares the built-in types `I32`, `Unit`, `TokenSequence` and `Type` and the compiler
//! intrinsics with intrinsic attributes (`[[intrinsic::I32]]`, decision 0033, §3), and every
//! module reaches its exported declarations through the prelude (§4, §9).
//!
//! # Embedding
//!
//! The compiler embeds the sources with `include_str!` and an explicit list of files,
//! [`FILES`]; a test walks `library/core/` and checks that the list names exactly its `.bs`
//! files, so a file added to the directory but not to the list fails the tests. A second test
//! runs the formatter's check on every file, as `backseat fmt --check` does (decision 0033,
//! §1). In Milestone 4 `core` is one module from the single file `library/core/core.bs`
//! ([`CORE_FILE`]).
//!
//! # Locations
//!
//! `core`'s file has the reserved source name [`CORE_SOURCE_NAME`], `<core>/core.bs`, in the
//! source map of a compilation; it is added after the program's own files, so their file IDs
//! do not change (decision 0033, §2, §13). Nothing is read from or written to disk:
//! diagnostics render its lines from the embedded text. The language server shows it as a
//! read-only virtual document.
//!
//! # Dependencies
//!
//! The crate may depend only on `backseat-base`, `backseat-diagnostics` and `backseat-syntax`
//! (decision 0033, §12; development guide §2.2), never on LLVM, `backseat-sema` or
//! `backseat-interpreter`, so the formatter may use it; it needs only `backseat-base` and
//! `backseat-syntax` so far. A test checks this with `cargo tree`.
//!
//! ```
//! use backseat_base::SourceMap;
//!
//! let mut sources = SourceMap::new();
//! let file = backseat_library::add_core(&mut sources)?;
//! assert_eq!(sources.get(file).map(|file| file.name()), Some("<core>/core.bs"));
//! let parse = backseat_library::parse_core(file)?;
//! assert!(parse.diagnostics().is_empty());
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```

use backseat_base::{AddFileError, FileId, SourceMap};
use backseat_syntax::{Parse, TextTooLargeError};

/// The name of the module of the core library, a reserved top-level module name (decision
/// 0033-core-library-and-prelude, §2).
pub const CORE_MODULE: &str = "core";

/// The reserved source name of `core`'s file in the source map of a compilation (decision
/// 0033-core-library-and-prelude, §13).
pub const CORE_SOURCE_NAME: &str = "<core>/core.bs";

/// A source file of an embedded library: its path relative to the repository's directory
/// `library/` and its text.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct EmbeddedFile {
    /// The path relative to `library/`, with `/` as the separator.
    path: &'static str,
    /// The text of the file.
    text: &'static str,
}

impl EmbeddedFile {
    /// The path of the file relative to the repository's directory `library/`, with `/` as the
    /// separator: `core/core.bs`.
    #[must_use]
    pub const fn path(&self) -> &'static str {
        self.path
    }

    /// The text of the file.
    #[must_use]
    pub const fn text(&self) -> &'static str {
        self.text
    }
}

/// The file of the module `core`, `library/core/core.bs`.
pub const CORE_FILE: EmbeddedFile = EmbeddedFile {
    path: "core/core.bs",
    text: include_str!("../../../library/core/core.bs"),
};

/// Every embedded source file, the explicit list of decision 0033-core-library-and-prelude,
/// §1.
pub const FILES: &[EmbeddedFile] = &[CORE_FILE];

/// The text of `core`'s file.
#[must_use]
pub const fn core_text() -> &'static str {
    CORE_FILE.text
}

/// Adds `core`'s file to `sources` under its reserved name [`CORE_SOURCE_NAME`] and returns its
/// ID. Callers add it after the program's own files (decision 0033-core-library-and-prelude,
/// §2).
///
/// # Errors
///
/// Returns the error of [`SourceMap::add`] if the source map holds no further file.
pub fn add_core(sources: &mut SourceMap) -> Result<FileId, AddFileError> {
    sources.add(CORE_SOURCE_NAME, core_text())
}

/// Parses `core`'s file as the file `file`: its CST and its lexical and syntax diagnostics,
/// none for the embedded text.
///
/// # Errors
///
/// Never in practice: the embedded text is far smaller than the 4 GiB limit of
/// [`backseat_syntax::parse`].
pub fn parse_core(file: FileId) -> Result<Parse, TextTooLargeError> {
    backseat_syntax::parse(file, core_text())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_core_file_is_the_only_file() {
        assert_eq!(FILES, &[CORE_FILE]);
        assert_eq!(CORE_FILE.path(), "core/core.bs");
        assert_eq!(core_text(), CORE_FILE.text());
        assert!(core_text().contains("export class I32;"));
    }

    #[test]
    fn core_is_added_under_its_reserved_name_after_the_other_files() {
        let mut sources = SourceMap::new();
        let main = sources.add("main.bs", "").unwrap();
        let core = add_core(&mut sources).unwrap();
        assert!(main < core);
        let file = sources.get(core).unwrap();
        assert_eq!(file.name(), CORE_SOURCE_NAME);
        assert_eq!(file.text(), core_text());
    }
}
