//! Hover and go-to-definition (decision 0028-ide-semantic-services, §8, §9), answered by a
//! worker from the database of its last completed analysis with `backseat-sema`'s IDE queries,
//! and converted to files named by path.

use std::sync::Arc;

use backseat_base::{FileId, LineIndex, Span, TextRange, TextSize};
use backseat_sema::{Canceled, Database, Injection, Symbol};

use crate::publish::{AnalyzedFile, FileName};

/// The files of an analysis by their IDs, to name the spans of its answers.
pub(crate) struct Files<'a> {
    /// The files.
    files: &'a [(FileId, AnalyzedFile)],
    /// Whether the analysis is a project, whose provenance lines name modules.
    project: bool,
}

impl<'a> Files<'a> {
    /// The files `files` of an analysis of a project or, if not `project`, of a single file.
    pub(crate) const fn new(files: &'a [(FileId, AnalyzedFile)], project: bool) -> Self {
        Self { files, project }
    }

    /// The file with the ID `id`.
    fn get(&self, id: FileId) -> Option<&'a AnalyzedFile> {
        self.files
            .iter()
            .find_map(|(known, file)| (*known == id).then_some(file))
    }

    /// The location of `span`.
    fn location(&self, span: Span) -> Option<Location> {
        let file = self.get(span.file())?;
        Some(Location {
            file: file.name.clone(),
            text: Arc::clone(&file.text),
            range: span.range(),
        })
    }

    /// A link to the start of `span`, labeled `src/derive.bs:6:5`.
    fn link(&self, span: Span) -> Option<Link> {
        let file = self.get(span.file())?;
        let at = LineIndex::new(&file.text)
            .ok()?
            .line_col(span.range().start())
            .ok()?;
        Some(Link {
            file: file.name.clone(),
            label: format!("{}:{at}", file.display),
            // `LineCol` counts from 0; the label and the fragment count from 1.
            position: Some((at.line().saturating_add(1), at.column().saturating_add(1))),
        })
    }

    /// A link to the whole file `id`, labeled with its name.
    fn file_link(&self, id: FileId) -> Option<Link> {
        let file = self.get(id)?;
        Some(Link {
            file: file.name.clone(),
            label: file.display.clone(),
            position: None,
        })
    }
}

/// A location in a file of an analysis: the answer of go-to-definition.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Location {
    /// The file.
    file: FileName,
    /// The text of the file as the analysis read it, to convert the range to positions.
    text: Arc<str>,
    /// The byte range in the text.
    range: TextRange,
}

impl Location {
    /// The file.
    #[must_use]
    pub const fn file(&self) -> &FileName {
        &self.file
    }

    /// The text of the file as the analysis read it.
    #[must_use]
    pub fn text(&self) -> &str {
        &self.text
    }

    /// The byte range of the location in [`text`](Self::text); empty at the start of a module's
    /// file.
    #[must_use]
    pub const fn range(&self) -> TextRange {
        self.range
    }
}

/// A link of a hover text to a position of a file, or to the whole file.
#[derive(Clone, PartialEq, Eq, Debug)]
struct Link {
    /// The file.
    file: FileName,
    /// The label: the file's name relative to the project directory and the one-based line
    /// and column, `src/derive.bs:6:5`, or the file's name alone.
    label: String,
    /// The one-based line and column, if the link has a position.
    position: Option<(u32, u32)>,
}

impl Link {
    /// The link in Markdown, `[src/derive.bs:6:5](<uri>#L6,5)`, with the file's URI from
    /// `uri`.
    fn markdown(&self, uri: &dyn Fn(&FileName) -> String) -> String {
        let target = uri(&self.file);
        match self.position {
            Some((line, column)) => format!("[{}]({target}#L{line},{column})", self.label),
            None => format!("[{}]({target})", self.label),
        }
    }
}

/// A piece of the provenance line of a hover text.
#[derive(Clone, PartialEq, Eq, Debug)]
enum Piece {
    /// Markdown text.
    Text(String),
    /// A link to a file.
    Link(Link),
}

/// The answer of hover (decision 0028 §8): the signature, one provenance line with links and,
/// on a class, its members with their origins.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Hover {
    /// The text of the requested document as the analysis read it.
    text: Arc<str>,
    /// The range of the hovered name in the text.
    range: TextRange,
    /// The signature as written.
    signature: String,
    /// The provenance line.
    line: Vec<Piece>,
    /// The documentation comments of the declaration, as Markdown.
    documentation: Option<String>,
    /// The lines of the member list, without their `- `.
    members: Vec<String>,
}

impl Hover {
    /// The text of the requested document as the analysis read it.
    #[must_use]
    pub fn text(&self) -> &str {
        &self.text
    }

    /// The byte range of the hovered name in [`text`](Self::text).
    #[must_use]
    pub const fn range(&self) -> TextRange {
        self.range
    }

    /// The hover text in Markdown: the signature in a fenced code block of the language
    /// `backseat`, the provenance line, whose links target the URIs that `uri` gives for their
    /// files with the fragment `#Lline,column`, the documentation comments of the declaration
    /// after a blank line, and on a class the list of its members.
    #[must_use]
    pub fn markdown(&self, uri: &dyn Fn(&FileName) -> String) -> String {
        let line: String = self
            .line
            .iter()
            .map(|piece| match piece {
                Piece::Text(text) => text.clone(),
                Piece::Link(link) => link.markdown(uri),
            })
            .collect();
        let mut text = format!("```backseat\n{}\n```\n{line}\n", self.signature);
        if let Some(documentation) = &self.documentation {
            text.push('\n');
            text.push_str(documentation);
            text.push('\n');
        }
        if !self.members.is_empty() {
            text.push('\n');
            for member in &self.members {
                text.push_str("- ");
                text.push_str(member);
                text.push('\n');
            }
        }
        text
    }
}

/// The symbol named at `offset` of the file `file`, with the range of the name.
fn symbol_at(
    database: &Database,
    file: FileId,
    offset: TextSize,
) -> Result<Option<(Symbol, TextRange)>, Canceled> {
    let Some(name) = database.name_at(file, offset)? else {
        return Ok(None);
    };
    Ok(database
        .symbol_of(name.node())?
        .map(|symbol| (symbol, name.span().range())))
}

/// The answer of go-to-definition at `offset` of the file `file` (decision 0028 §9): the
/// location of the symbol named there, or `None`.
pub(crate) fn definition(
    database: &Database,
    files: &Files<'_>,
    file: FileId,
    offset: TextSize,
) -> Result<Option<Location>, Canceled> {
    let Some((symbol, _)) = symbol_at(database, file, offset)? else {
        return Ok(None);
    };
    Ok(database
        .symbol_location(&symbol)?
        .and_then(|span| files.location(span)))
}

/// The answer of hover at `offset` of the file `file` (decision 0028 §8), or `None`.
pub(crate) fn hover(
    database: &Database,
    files: &Files<'_>,
    file: FileId,
    offset: TextSize,
) -> Result<Option<Hover>, Canceled> {
    let Some((symbol, range)) = symbol_at(database, file, offset)? else {
        return Ok(None);
    };
    let Some(signature) = database.symbol_signature(&symbol)? else {
        return Ok(None);
    };
    let mut line = Vec::new();
    if let Some(kind) = kind_words(database, &symbol)? {
        line.push(Piece::Text(kind));
    }
    line.extend(provenance(database, files, &symbol)?);
    let members = match &symbol {
        Symbol::Class(class) => members(database, *class)?,
        Symbol::Function(_)
        | Symbol::ExternFunction(_)
        | Symbol::Field(_)
        | Symbol::Param(_)
        | Symbol::Binding(_)
        | Symbol::Module(_)
        | Symbol::BuiltinType(_)
        | Symbol::Intrinsic(_)
        | Symbol::Group(_)
        | Symbol::Operator { .. } => Vec::new(),
    };
    let text = files
        .get(file)
        .map_or_else(|| Arc::from(""), |file| Arc::clone(&file.text));
    Ok(Some(Hover {
        text,
        range,
        signature,
        line: separated(line),
        documentation: database.symbol_documentation(&symbol)?,
        members,
    }))
}

/// `pieces` with `, ` between the parts of the provenance line; a link follows its text
/// directly.
fn separated(pieces: Vec<Piece>) -> Vec<Piece> {
    let mut joined: Vec<Piece> = Vec::new();
    for piece in pieces {
        let follows_text = matches!(joined.last(), Some(Piece::Text(text)) if text.ends_with(' '));
        if !joined.is_empty() && !follows_text {
            joined.push(Piece::Text(", ".to_owned()));
        }
        joined.push(piece);
    }
    joined
}

/// The kind of `symbol` in words, where its signature does not show it (decision 0028 §8,
/// initial wordings): ``field of `shapes::Point` ``, ``static function of `shapes::Point` ``,
/// ``parameter of `derive::add_tag` ``, ``compile-time binding in `main` `` (owner on #410),
/// `type` for a built-in type.
fn kind_words(database: &Database, symbol: &Symbol) -> Result<Option<String>, Canceled> {
    let owner = database.symbol_owner(symbol)?;
    let of = |kind: &str, relation: &str| {
        owner.as_ref().map_or_else(
            || kind.to_owned(),
            |owner| format!("{kind} {relation} `{owner}`"),
        )
    };
    Ok(match symbol {
        Symbol::Field(_) => Some(of("field", "of")),
        Symbol::Function(_) if database.is_static_function(symbol)? => {
            Some(of("static function", "of"))
        }
        Symbol::Param(_) => Some(of("parameter", "of")),
        Symbol::Binding(_) => Some(of("compile-time binding", "in")),
        Symbol::BuiltinType(_) => Some("type".to_owned()),
        Symbol::Group(_) => Some("precedence group".to_owned()),
        Symbol::Function(_)
        | Symbol::ExternFunction(_)
        | Symbol::Class(_)
        | Symbol::Module(_)
        | Symbol::Intrinsic(_)
        | Symbol::Operator { .. } => None,
    })
}

/// The provenance of `symbol` on the hover line (decision 0028 §8): ``in module `shapes` `` and
/// a link to the declaration (the link alone in a single file); ``injected by `unit` ``, the
/// handler of a hook in parentheses, and a link to the `inject` call; for a module a link to
/// its file; for a built-in name ``in module `core` `` and a link to its declaration in the
/// virtual document of `core` (decision 0033-core-library-and-prelude, §13).
fn provenance(
    database: &Database,
    files: &Files<'_>,
    symbol: &Symbol,
) -> Result<Vec<Piece>, Canceled> {
    let mut pieces = Vec::new();
    match symbol {
        Symbol::BuiltinType(_) | Symbol::Intrinsic(_) => {
            if let Some(module) = database.symbol_module(symbol)? {
                pieces.push(Piece::Text(format!("in module `{module}`")));
            }
            if let Some(span) = database.symbol_location(symbol)? {
                pieces.extend(files.link(span).map(Piece::Link));
            }
        }
        Symbol::Module(path) => match database.module_file(path) {
            Some(file) => pieces.extend(files.file_link(file).map(Piece::Link)),
            None => pieces.push(Piece::Text(format!(
                "a directory without a module file, `src/{}/`",
                path.segments().join("/")
            ))),
        },
        Symbol::Function(_)
        | Symbol::ExternFunction(_)
        | Symbol::Class(_)
        | Symbol::Field(_)
        | Symbol::Param(_)
        | Symbol::Binding(_)
        | Symbol::Group(_)
        | Symbol::Operator { .. } => {
            if let Some(origin) = database.symbol_origin(symbol)? {
                pieces.push(Piece::Text(format!(
                    "injected by `{}`{} at ",
                    origin.unit(),
                    handler(&origin)
                )));
                pieces.extend(files.link(origin.call()).map(Piece::Link));
            } else {
                if files.project
                    && let Some(module) = database.symbol_module(symbol)?
                {
                    pieces.push(Piece::Text(format!("in module `{module}`")));
                }
                if let Some(span) = database.symbol_location(symbol)? {
                    pieces.extend(files.link(span).map(Piece::Link));
                }
            }
        }
    }
    Ok(pieces)
}

/// The member list of the class `class` (decision 0028 §8): each member's signature and its
/// origin, ``written`` or ``injected by `…` `` with the hook's handler.
fn members(database: &Database, class: backseat_ast::ClassId) -> Result<Vec<String>, Canceled> {
    let mut lines = Vec::new();
    for member in database.class_members(class)? {
        let Some(signature) = database.symbol_signature(&member)? else {
            continue;
        };
        let origin = database.symbol_origin(&member)?.map_or_else(
            || "written".to_owned(),
            |origin| format!("injected by `{}`{}", origin.unit(), handler(&origin)),
        );
        lines.push(format!("`{signature}`, {origin}"));
    }
    Ok(lines)
}

/// The handler of a hook run in parentheses, `` (`derive::add_tag`)``, after the unit's name;
/// nothing for a block.
fn handler(origin: &Injection) -> String {
    origin
        .handler()
        .map_or_else(String::new, |handler| format!(" (`{handler}`)"))
}
