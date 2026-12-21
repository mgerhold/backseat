//! The analysis harness shared by the test targets of compile-time blocks, the capability gate,
//! `inject`, the transactional view, evaluations and their nesting: a parsed and lowered file
//! with its database, and its diagnostics as codes and as rendered text.

use backseat_base::SourceMap;
use backseat_diagnostics::{ColorMode, DiagnosticCode, Renderer};
use backseat_sema::Database;

/// A parsed and lowered file with its database.
pub(crate) struct Analyzed {
    /// The source map that holds the file.
    pub(crate) sources: SourceMap,
    /// The database whose input is the file's AST.
    pub(crate) db: Database,
}

impl Analyzed {
    /// Parses and lowers `text` as the file `file_name` into a new database with the default
    /// policy. The test fails if `text` has syntax errors.
    pub(crate) fn parse(file_name: &str, text: &str) -> Self {
        Self::analyze(file_name, text, false)
    }

    /// Parses and lowers `text` as the file `file_name` into a new database with the default
    /// policy, also if `text` has syntax errors, which the database then reports.
    pub(crate) fn parse_allowing_syntax_errors(file_name: &str, text: &str) -> Self {
        Self::analyze(file_name, text, true)
    }

    /// Parses and lowers `text` as the file `file_name` into a new database. Unless
    /// `syntax_errors_allowed`, the test fails if `text` has syntax errors.
    fn analyze(file_name: &str, text: &str, syntax_errors_allowed: bool) -> Self {
        let mut sources = SourceMap::new();
        let file = sources.add(file_name, text).unwrap();
        let parse = backseat_syntax::parse(file, text).unwrap();
        if !syntax_errors_allowed {
            assert_eq!(parse.diagnostics().as_slice(), [], "{text}");
        }
        let db = Database::new(
            text,
            backseat_ast::lower(&parse).unwrap(),
            parse.diagnostics().clone(),
        );
        Self { sources, db }
    }

    /// The codes of all diagnostics of the file.
    pub(crate) fn codes(&self) -> Vec<&str> {
        self.db
            .diagnostics()
            .unwrap()
            .iter()
            .map(|diagnostic| diagnostic.code().map_or("", DiagnosticCode::as_str))
            .collect()
    }

    /// The diagnostics of the file, rendered without color.
    pub(crate) fn rendered(&self) -> String {
        let mut output = Vec::new();
        Renderer::new(&self.sources, ColorMode::Disabled)
            .render_all(self.db.diagnostics().unwrap(), &mut output)
            .unwrap();
        String::from_utf8(output).unwrap()
    }
}
