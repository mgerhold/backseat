//! The analysis harness shared by the test targets of compile-time blocks, the capability gate,
//! `inject`, the transactional view, evaluations and their nesting, extern declarations and
//! parameters: a parsed and lowered file with its database, its diagnostics as codes, as rendered
//! text and as label positions, and lookups of its functions.

use backseat_ast::FunctionId;
use backseat_base::{SourceMap, Span};
use backseat_diagnostics::{ColorMode, Diagnostic, DiagnosticCode, Renderer};
use backseat_sema::{CheckedBir, Database, Definition};

/// A one-based line and column.
pub(crate) type Position = (u32, u32);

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

    /// The source text of `span`.
    pub(crate) fn text(&self, span: Span) -> &str {
        self.sources.resolve(span).unwrap()
    }

    /// The one-based line and column at which `span` starts.
    pub(crate) fn position(&self, span: Span) -> Position {
        let line_col = self
            .sources
            .line_col(span.file(), span.range().start())
            .unwrap();
        (line_col.line() + 1, line_col.column() + 1)
    }

    /// The position of the primary label of `diagnostic` and the positions of its secondary
    /// labels with their messages.
    pub(crate) fn labels(&self, diagnostic: &Diagnostic) -> (Position, Vec<(Position, String)>) {
        let primary = self.position(diagnostic.primary_label().unwrap().span());
        let secondary = diagnostic
            .secondary_labels()
            .iter()
            .map(|label| (self.position(label.span()), label.message().to_owned()))
            .collect();
        (primary, secondary)
    }

    /// The only diagnostic of the file; fails if there is not exactly one.
    pub(crate) fn single(&self) -> &Diagnostic {
        let [diagnostic] = self.db.diagnostics().unwrap() else {
            panic!("expected one diagnostic:\n{}", self.rendered());
        };
        diagnostic
    }

    /// Asserts that the file has no diagnostics and that the program's BIR exists.
    pub(crate) fn assert_builds(&self) {
        assert_eq!(self.codes(), Vec::<&str>::new(), "{}", self.rendered());
        assert!(
            matches!(self.db.bir().unwrap(), CheckedBir::Built(_)),
            "{:?}",
            self.db.bir().unwrap()
        );
    }

    /// The function of the program named `name`; fails if the name denotes no function.
    pub(crate) fn function(&self, name: &str) -> FunctionId {
        match self.db.lookup(name).unwrap() {
            Some(Definition::Function(id)) => id,
            other => panic!("`{name}` is not a function: {other:?}"),
        }
    }
}
