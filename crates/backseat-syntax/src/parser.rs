//! The handwritten structural parser, which builds the lossless CST, and the
//! entry points that run it alone or together with the expression stage.

use backseat_base::{FileId, Span, TextRange, TextSize};
use backseat_diagnostics::{Diagnostic, Diagnostics};
use rowan::{Checkpoint, GreenNode, GreenNodeBuilder, Language as _};

use crate::codes;
use crate::cst::{self, AstNode as _, BackseatLanguage, ClassBody, SourceFile, SyntaxNode};
use crate::delimiter::{Delimiter, GroupMatch, match_group};
use crate::expression::{MAX_EXPRESSION_DEPTH, parse_expressions};
use crate::lexer::{Lexed, TextTooLargeError, Token, is_run_character, lex};
use crate::origin::{Origins, SpanMap, TokenOrigin};
use crate::{OperatorEnvironment, SyntaxKind};

mod attribute;
mod grammar;

use grammar::Shape;

/// The result of parsing a source text: the lossless CST and the lexical and
/// syntax diagnostics.
///
/// [`parse`] and [`parse_with_environment`] return the full CST, in which the
/// expression stage has parsed the bodies; [`parse_structure`] returns the
/// structural CST, in which they are unresolved token groups.
/// [`parse_tokens`] and [`parse_members`] return the full CST of a run of
/// tokens from inside a file, whose text starts at an [offset](Parse::offset)
/// in the file.
#[derive(Clone, Debug)]
pub struct Parse {
    /// The parsed file and the mapping from the CST's ranges to spans in
    /// it: the offset at which the parsed text starts (`0` for a whole
    /// file, the start of the first token for [`parse_tokens`]), or the
    /// origins of the tokens for [`parse_with_origins`].
    map: SpanMap,
    /// The root of the CST, a [`SyntaxKind::SourceFile`] node.
    green: GreenNode,
    /// The lexical and syntax diagnostics, ordered by the start of their
    /// primary labels.
    diagnostics: Diagnostics,
}

impl Parse {
    /// The file that was parsed; the diagnostic spans refer to it.
    #[must_use]
    pub const fn file(&self) -> FileId {
        self.map.file()
    }

    /// The offset in the [file](Self::file) at which the parsed text
    /// starts: `0` for a parsed file, the start of the first token for
    /// [`parse_tokens`].
    ///
    /// The ranges of the CST's nodes and tokens are relative to this
    /// offset, as Rowan's ranges always start at `0`; adding it gives their
    /// range in the file. The spans of the [diagnostics](Self::diagnostics)
    /// are ranges in the file already. For [`parse_with_origins`], whose
    /// tokens need not be contiguous, the offset is `0` and
    /// [`span`](Self::span) maps a range to its span.
    #[must_use]
    pub const fn offset(&self) -> TextSize {
        self.map.offset()
    }

    /// The span in the [file](Self::file) of `range`, a range of the CST,
    /// or `None` if it has none (see [`SpanMap::span`]): the range moved by
    /// the [offset](Self::offset), or for [`parse_with_origins`] the span
    /// derived from the origins of its tokens (decision 0021, §8).
    #[must_use]
    pub fn span(&self, range: TextRange) -> Option<Span> {
        self.map.span(range)
    }

    /// The mapping from the CST's ranges to spans in the file, for a
    /// consumer that keeps it apart from the parse.
    #[must_use]
    pub fn span_map(&self) -> SpanMap {
        self.map.clone()
    }

    /// Combines `green`, a CST of `file` whose text starts at `offset` in
    /// the file, with `diagnostics`, which are sorted as described in
    /// [`Parse::diagnostics`].
    pub(crate) fn new(
        file: FileId,
        offset: TextSize,
        green: GreenNode,
        mut diagnostics: Vec<Diagnostic>,
    ) -> Self {
        // A stable sort keeps the order of diagnostics at equal offsets.
        diagnostics.sort_by_key(|diagnostic| {
            diagnostic
                .primary_label()
                .map(|label| label.span().range().start())
        });
        Self {
            map: SpanMap::contiguous(file, offset),
            green,
            diagnostics: diagnostics.into_iter().collect(),
        }
    }

    /// The parse with the CST's ranges mapped by `map` instead of the
    /// offset, and every label of its diagnostics mapped by it; a label
    /// without a span keeps the range in the CST (see
    /// [`parse_with_origins`]).
    fn with_map(self, map: SpanMap) -> Self {
        let mut diagnostics: Vec<Diagnostic> = self
            .diagnostics
            .iter()
            .map(|diagnostic| {
                diagnostic
                    .clone()
                    .map_spans(|span| map.span(span.range()).unwrap_or(span))
            })
            .collect();
        diagnostics.sort_by_key(|diagnostic| {
            diagnostic
                .primary_label()
                .map(|label| label.span().range().start())
        });
        Self {
            map,
            green: self.green,
            diagnostics: diagnostics.into_iter().collect(),
        }
    }

    /// The immutable green tree of the CST.
    #[must_use]
    pub const fn green(&self) -> &GreenNode {
        &self.green
    }

    /// The root node of the CST, a [`SyntaxKind::SourceFile`] node whose text
    /// is the whole source text.
    #[must_use]
    pub fn syntax(&self) -> SyntaxNode {
        SyntaxNode::new_root(self.green.clone())
    }

    /// The root node of the CST as a typed [`SourceFile`]. For the result
    /// of [`parse_members`], whose root is not a source file, use
    /// [`members`](Self::members).
    #[must_use]
    pub fn source_file(&self) -> SourceFile {
        SourceFile {
            syntax: self.syntax(),
        }
    }

    /// The root node of the CST as the [`ClassBody`] of injected members, or
    /// `None` if the root is not a class body: for every result except that
    /// of [`parse_members`].
    #[must_use]
    pub fn members(&self) -> Option<ClassBody> {
        ClassBody::cast(self.syntax())
    }

    /// The expression of a parse of [`Fragment::Expression`], the output
    /// of a transformer (decision 0034, §4), or `None` for any other parse
    /// or an output without an expression.
    #[must_use]
    pub fn expansion(&self) -> Option<cst::Expr> {
        let root = self.syntax();
        if root.kind() != SyntaxKind::Expansion {
            return None;
        }
        root.children()
            .find(|node| node.kind() == SyntaxKind::TokenGroup)?
            .children()
            .find_map(cst::Expr::cast)
    }

    /// The lexical and syntax diagnostics. All of them are errors with a
    /// primary label. They are ordered by the start offset of their primary
    /// labels; at equal offsets, lexical diagnostics come first, then those
    /// of the structural parser and then those of the expression stage, and
    /// otherwise the order in which they were reported is kept.
    #[must_use]
    pub const fn diagnostics(&self) -> &Diagnostics {
        &self.diagnostics
    }

    /// A deterministic, human-readable dump of the CST, for tests and the
    /// `backseat dump cst` command.
    ///
    /// Each node and token is one line, indented by two spaces per level of
    /// depth. A node line has the form `Kind@start..end`, e.g.
    /// `Function@0..35`; a token line has the form `Kind@start..end "text"`,
    /// e.g. `FunctionKw@0..8 "function"`, with the text escaped as in the
    /// [token dump](Lexed::dump). Offsets are byte offsets.
    #[must_use]
    pub fn dump(&self) -> String {
        cst::dump(&self.syntax())
    }
}

/// Lexes and parses `text`, the text of the file `file`, into the full,
/// lossless CST and reports lexical and syntax errors as diagnostics whose
/// spans refer to `file`.
///
/// The bodies are parsed with the empty operator environment, which has no
/// operators until the operator sets of a module are built (decision 0031,
/// §20).
///
/// This is the entry point for the later compiler stages and tools. It runs
/// the [structural parser](parse_structure) and then the
/// [expression stage](crate#expression-parser) on every body; see
/// [`parse_with_environment`] for another operator environment.
///
/// Parsing never fails on invalid input: the CST of every input contains
/// every token, so its text equals the input, and every error is reported
/// as an error diagnostic while parsing continues.
///
/// # Errors
///
/// Returns a [`TextTooLargeError`] if `text` is longer than `u32::MAX`
/// bytes, the maximum size of a source file.
pub fn parse(file: FileId, text: &str) -> Result<Parse, TextTooLargeError> {
    parse_with_environment(file, text, &OperatorEnvironment::new())
}

/// Like [`parse`], but parses the expressions in the bodies with the
/// operators of `environment` instead of the empty environment.
///
/// # Errors
///
/// Returns a [`TextTooLargeError`] if `text` is longer than `u32::MAX`
/// bytes, the maximum size of a source file.
pub fn parse_with_environment(
    file: FileId,
    text: &str,
    environment: &OperatorEnvironment,
) -> Result<Parse, TextTooLargeError> {
    Ok(parse_expressions(
        &parse_structure(file, text)?,
        environment,
        false,
        true,
    ))
}

/// Runs the [expression stage](crate#expression-parser) on `structure`, a
/// result of [`parse_structure`], with the operators of `environment`.
///
/// This is the third stage of decision 0033, §11, after the operator sets
/// of the program's modules are built from their structural parses.
///
/// The result is the same as that of [`parse_with_environment`] for the
/// text of `structure`.
#[must_use]
pub fn parse_expression_stage(structure: &Parse, environment: &OperatorEnvironment) -> Parse {
    parse_expressions(structure, environment, false, true)
}

/// Lexes `text`, the text of the file `file`, and runs only the structural
/// parser, the first parsing stage.
///
/// The result is the structural CST, in which the contents of every body
/// are an unresolved token group, and the lexical and structural syntax
/// diagnostics.
///
/// Parsing never fails on invalid input: the CST of every input contains
/// every token, so its text equals the input, and every error is reported
/// as an error diagnostic while parsing continues. The grammar, the trivia
/// attachment rule and the recovery strategy are described in the
/// [crate documentation](crate#structural-parser).
///
/// # Errors
///
/// Returns a [`TextTooLargeError`] if `text` is longer than `u32::MAX`
/// bytes, the maximum size of a source file.
pub fn parse_structure(file: FileId, text: &str) -> Result<Parse, TextTooLargeError> {
    let lexed = lex(file, text)?;
    Ok(structure(
        file,
        TextSize::new(0),
        &lexed,
        Level::Top,
        false,
        Tokens::Written,
    ))
}

/// Parses a run of tokens from inside the file `file` as a source file.
///
/// The tokens pass through the stages of decision 0016
/// (`docs/decisions/0016-token-sequences-and-inject.md`, §5): the [structural parser](parse_structure), then the
/// [expression stage](crate#expression-parser) with the
/// empty operator environment.
///
/// This is the entry point for the tokens of a token-sequence literal that
/// compile-time code injects. The tokens are given as they were lexed with
/// the file, each with its kind and text, trivia included, and are not
/// lexed again: their lexical errors were reported with the file, so the
/// result has only the syntax diagnostics of the two stages. The tokens must
/// be contiguous in the file, the first one starting at `start`, as the
/// contents of a literal are; each token's range in the file is derived from
/// `start` and the lengths of the texts before it.
///
/// The CST's ranges are relative to `start`, which is the result's
/// [offset](Parse::offset); the spans of its diagnostics are ranges in
/// `file`, so they point at the tokens where they were written. The rules
/// of the stages apply as for a file: what ends the text is "the end of
/// file" in their messages, a declaration is a function, an extern
/// declaration, a class or a compile-time block, and every other token at
/// the top level is a stray token. Imports, `export` and initializations are
/// not supported in injected tokens (decision 0025, §6, §8; decision 0026,
/// §1; `E0023`). [`parse_members`] parses class members instead.
///
/// # Errors
///
/// Returns a [`TextTooLargeError`] if the tokens would end after
/// `u32::MAX`, the maximum size of a source file.
pub fn parse_tokens<'text>(
    file: FileId,
    start: TextSize,
    tokens: impl IntoIterator<Item = (SyntaxKind, &'text str)>,
    environment: &OperatorEnvironment,
) -> Result<Parse, TextTooLargeError> {
    let (text, relative) = token_text(start, tokens)?;
    let lexed = Lexed::from_tokens(&text, relative);
    Ok(parse_expressions(
        &structure(file, start, &lexed, Level::Top, false, Tokens::Injected),
        environment,
        false,
        false,
    ))
}

/// Parses a run of tokens from inside the file `file` as one or more class
/// members (decision 0021, §11, "Parsing"): the injected members of a
/// class.
///
/// It works like [`parse_tokens`], with the member rules of decision 0020,
/// §2, instead of the declarations of a file: the root of the CST is a
/// [`SyntaxKind::ClassBody`] node without braces (see [`Parse::members`]),
/// the members are fields, static functions and compile-time blocks, and
/// every other token is reported as a member that is not supported yet
/// (access modifiers, nested classes, extern declarations, `E0023`) or as a
/// stray token (`E0021`, ``expected a member, found `42` ``, also for
/// `init`). Tokens without
/// a member (empty, or only trivia) give an empty root without diagnostics;
/// the caller reports them.
///
/// # Errors
///
/// Returns a [`TextTooLargeError`] if the tokens would end after
/// `u32::MAX`, the maximum size of a source file.
pub fn parse_members<'text>(
    file: FileId,
    start: TextSize,
    tokens: impl IntoIterator<Item = (SyntaxKind, &'text str)>,
    environment: &OperatorEnvironment,
) -> Result<Parse, TextTooLargeError> {
    let (text, relative) = token_text(start, tokens)?;
    let lexed = Lexed::from_tokens(&text, relative);
    Ok(parse_expressions(
        &structure(
            file,
            start,
            &lexed,
            Level::Class { anonymous: false },
            false,
            Tokens::Injected,
        ),
        environment,
        false,
        false,
    ))
}

/// Parses tokens that need not be contiguous in a file, each with its
/// origin (decision 0021, §8), as `fragment`: the tokens of a token sequence
/// that a splice created, which compile-time code injects.
///
/// It works like [`parse_tokens`] (for [`Fragment::Declarations`]) or
/// [`parse_members`] (for [`Fragment::Members`]): the tokens are given as
/// they were lexed, each with its kind and text, trivia included, and are
/// not lexed again, so tokens side by side stay separate tokens (decision
/// 0021, §5). Instead of an offset, the CST's ranges are mapped to spans by
/// the origins of the tokens ([`Parse::span`]): the [offset](Parse::offset)
/// is `0`, and the spans of the diagnostics are mapped the same way, so
/// they point at the tokens' origins. `end` is the span that stands for the
/// end of the tokens, for example the closer `` }` `` of the literal whose
/// evaluation created them: a diagnostic at the end of the tokens is
/// labeled at its start. A label none of whose tokens has a span, and a
/// label at the end without `end`, keeps its range in the CST.
///
/// # Errors
///
/// Returns a [`TextTooLargeError`] if the tokens are longer than
/// `u32::MAX` bytes, the maximum size of a source file.
pub fn parse_with_origins<'text>(
    file: FileId,
    tokens: impl IntoIterator<Item = (SyntaxKind, &'text str, TokenOrigin)>,
    end: Option<Span>,
    fragment: Fragment,
    environment: &OperatorEnvironment,
) -> Result<Parse, TextTooLargeError> {
    let mut origins = Vec::new();
    let (text, relative) = token_text(
        TextSize::new(0),
        tokens.into_iter().map(|(kind, text, origin)| {
            origins.push(origin);
            (kind, text)
        }),
    )?;
    let lexed = Lexed::from_tokens(&text, relative);
    let structured = match fragment {
        Fragment::Declarations => structure(
            file,
            TextSize::new(0),
            &lexed,
            Level::Top,
            false,
            Tokens::Injected,
        ),
        Fragment::Members => structure(
            file,
            TextSize::new(0),
            &lexed,
            Level::Class { anonymous: false },
            false,
            Tokens::Injected,
        ),
        Fragment::Expression => expansion_structure(file, &lexed),
    };
    let parse = parse_expressions(&structured, environment, false, false);
    let tokens = lexed
        .tokens()
        .iter()
        .zip(origins)
        .map(|(token, origin)| (token.range(), token.kind().is_trivia(), origin))
        .collect();
    Ok(parse.with_map(SpanMap::with_origins(file, Origins::new(tokens, end))))
}

/// The result of parsing a project file with [`parse_project_file`].
///
/// It holds the lossless CST of `project.bs` (decision 0025, §1), whose root
/// is a [`SyntaxKind::ProjectFile`] node, the lexical and syntax diagnostics
/// and the project's name.
#[derive(Clone, Debug)]
pub struct ProjectParse {
    /// The CST and the diagnostics.
    parse: Parse,
    /// The project's name, if the declaration is valid.
    name: Option<ProjectName>,
}

impl ProjectParse {
    /// The file that was parsed; the diagnostic spans refer to it.
    #[must_use]
    pub const fn file(&self) -> FileId {
        self.parse.file()
    }

    /// The immutable green tree of the CST.
    #[must_use]
    pub const fn green(&self) -> &GreenNode {
        self.parse.green()
    }

    /// The root node of the CST, a [`SyntaxKind::ProjectFile`] node whose
    /// text is the whole text of the file.
    #[must_use]
    pub fn syntax(&self) -> SyntaxNode {
        self.parse.syntax()
    }

    /// The root node of the CST as a typed [`cst::ProjectFile`].
    #[must_use]
    pub fn project_file(&self) -> cst::ProjectFile {
        cst::ProjectFile {
            syntax: self.syntax(),
        }
    }

    /// The lexical and syntax diagnostics, ordered as those of
    /// [`Parse::diagnostics`].
    #[must_use]
    pub const fn diagnostics(&self) -> &Diagnostics {
        self.parse.diagnostics()
    }

    /// The CST and the diagnostics as a [`Parse`], whose root is the
    /// [`SyntaxKind::ProjectFile`] node.
    #[must_use]
    pub const fn as_parse(&self) -> &Parse {
        &self.parse
    }

    /// The project's name and its span, or `None` if the file has no valid
    /// `project` declaration: none at all, or one with a missing or
    /// malformed name or `;` (`E0021`). A name that breaks the naming
    /// convention (`E0055`), and extra tokens after the declaration
    /// (`E0063`), do not make the declaration invalid.
    #[must_use]
    pub const fn name(&self) -> Option<&ProjectName> {
        self.name.as_ref()
    }

    /// A deterministic, human-readable dump of the CST, in the format of
    /// [`Parse::dump`].
    #[must_use]
    pub fn dump(&self) -> String {
        self.parse.dump()
    }
}

/// The name of a project, as its `project` declaration gives it (decision
/// 0025, §1).
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct ProjectName {
    /// The name.
    text: String,
    /// The span of the name in the project file.
    span: Span,
}

impl ProjectName {
    /// The name, e.g. `shapes_demo`.
    #[must_use]
    pub fn text(&self) -> &str {
        &self.text
    }

    /// The span of the name in the project file.
    #[must_use]
    pub const fn span(&self) -> Span {
        self.span
    }
}

/// Lexes and parses `text`, the text of the project file `file`
/// (`project.bs`), as `project_file = "project" , IDENT , ";" ;`, with
/// comments and whitespace around it (decision 0025, §1, Grammar).
///
/// `project` is read as a keyword here; it stays an [`SyntaxKind::Ident`]
/// token, the first of the [`SyntaxKind::ProjectDecl`] node. The diagnostics
/// are:
///
/// - a missing or malformed name or `;` (`project ;`, `project
///   shapes-demo;`): `E0021`, the declaration's first problem; the tokens up
///   to the next `;` belong to the declaration;
/// - no `project` declaration: `E0063`, ``the project file has no `project`
///   declaration``, labeled on the empty span at the end of the file, with
///   the help ``add `project shapes_demo;` `` if `suggested_name` (the name
///   of the project directory) is a valid project name, otherwise ``add
///   `project <name>;` ``;
/// - anything else in the file, before or after the declaration: `E0063`,
///   ``the project file contains only the `project` declaration``, once per
///   file, labeled on the first extra token; for a second declaration with
///   a secondary label on the first one's name, "the project is named
///   here";
/// - a name that does not start with a lowercase letter (decision 0020,
///   §10): `E0055`, ``project `ShapesDemo` must start with a lowercase
///   letter``, with the help ``rename it to `shapesDemo` ``.
///
/// # Errors
///
/// Returns a [`TextTooLargeError`] if `text` is longer than `u32::MAX`
/// bytes, the maximum size of a source file.
pub fn parse_project_file(
    file: FileId,
    text: &str,
    suggested_name: Option<&str>,
) -> Result<ProjectParse, TextTooLargeError> {
    let lexed = lex(file, text)?;
    let mut parser = Parser::new(
        file,
        TextSize::new(0),
        &lexed,
        Level::Top,
        false,
        Tokens::Written,
    );
    let name = parser.project_file(suggested_name);
    let green = parser.builder.finish();
    let mut diagnostics: Vec<Diagnostic> = lexed.diagnostics().iter().cloned().collect();
    diagnostics.extend(parser.diagnostics);
    Ok(ProjectParse {
        parse: Parse::new(file, TextSize::new(0), green, diagnostics),
        name,
    })
}

/// Whether `name` is a valid project name: a single identifier, not a
/// keyword, that does not start with an uppercase letter (decision 0025,
/// §1).
fn is_valid_project_name(name: &str) -> bool {
    single_token(name).is_some_and(|kind| kind == SyntaxKind::Ident) && !starts_uppercase(name)
}

/// Whether `text` is a keyword.
fn is_keyword(text: &str) -> bool {
    single_token(text).is_some_and(|kind| kind != SyntaxKind::Ident)
}

/// The kind of the only token of `text`, if it lexes as one token without
/// diagnostics.
fn single_token(text: &str) -> Option<SyntaxKind> {
    let file = backseat_base::SourceMap::new().add("name", text).ok()?;
    let lexed = lex(file, text).ok()?;
    match lexed.tokens() {
        [token] if lexed.diagnostics().is_empty() => Some(token.kind()),
        _ => None,
    }
}

/// Whether the case of `name` is uppercase by the case rule of decision
/// 0020, §10: its first character that is not `_` is uppercase or
/// titlecase.
fn starts_uppercase(name: &str) -> bool {
    name.chars().find(|&c| c != '_').is_some_and(|c| {
        c.is_uppercase() || (!c.is_lowercase() && c.to_lowercase().ne(std::iter::once(c)))
    })
}

/// `name` with its first character that is not `_` converted to lowercase.
fn to_lowercase_start(name: &str) -> String {
    let mut converted = String::with_capacity(name.len());
    let mut chars = name.chars();
    for c in chars.by_ref() {
        if c == '_' {
            converted.push(c);
        } else {
            converted.extend(c.to_lowercase());
            break;
        }
    }
    converted.extend(chars);
    converted
}

/// What [`parse_with_splices`] and [`parse_with_origins`] parse a text as.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Fragment {
    /// The declarations of a source file, as [`parse`] parses them.
    Declarations,
    /// One or more class members, as [`parse_members`] parses them: the
    /// root of the CST is a [`SyntaxKind::ClassBody`] node without braces.
    Members,
    /// One expression, the output of a transformer (decision 0034, §4),
    /// parsed as if it stood in parentheses: the root of the CST is a
    /// [`SyntaxKind::Expansion`] node whose [`SyntaxKind::TokenGroup`] holds
    /// the expression ([`Parse::expansion`]). `comptime` may begin it. An
    /// empty output is `E0021`, ``expected an expression, found the end of
    /// the expansion``, labeled at the end of the tokens, and tokens after
    /// the expression are `E0021`, ``expected the end of the expansion,
    /// found `x` ``. [`parse_with_splices`] parses it as declarations.
    Expression,
}

/// The structural CST of the output of a transformer (see
/// [`Fragment::Expression`]): an [`SyntaxKind::Expansion`] root with one
/// [`SyntaxKind::TokenGroup`] that holds every token, for the expression
/// stage.
fn expansion_structure(file: FileId, lexed: &Lexed<'_>) -> Parse {
    let mut builder = GreenNodeBuilder::new();
    builder.start_node(raw(SyntaxKind::Expansion));
    builder.start_node(raw(SyntaxKind::TokenGroup));
    for &token in lexed.tokens() {
        builder.token(raw(token.kind()), lexed.token_text(token));
    }
    builder.finish_node();
    builder.finish_node();
    Parse::new(
        file,
        TextSize::new(0),
        builder.finish(),
        lexed.diagnostics().iter().cloned().collect(),
    )
}

/// Lexes `text`, the text of the file `file`, and parses it as `fragment`,
/// with each splice `$(…)` accepted as one unit where an expression, a type
/// or a name may stand (decision 0021, §15).
///
/// The bodies are parsed with the operators of `environment`: the formatter
/// passes the operator set of the module in which the literal is written
/// (decision 0032, §17, "Literal contents").
///
/// This is the parse mode of the formatter for the contents of a
/// token-sequence literal (owner, #339): it decides whether they are
/// declarations or class members and gives their structure, without
/// evaluating the splices. The name positions are the names of fields,
/// functions (also static functions and extern declarations) and classes.
/// A splice in a name position is a [`SyntaxKind::Splice`] node in place of
/// the name's [`SyntaxKind::Ident`] token, so the typed views return no
/// name for it; a type position that starts with a splice is a
/// [`SyntaxKind::TypeExpr`], and in an expression a splice is an atom, on
/// which calls and paths may follow. The splices of a token-sequence
/// literal in the text belong to that literal and stay part of it, as in
/// [`parse`]. Everything else follows [`parse`] (or [`parse_members`]), so
/// a splice in any other position, such as a parameter name or the name
/// after `::`, is a syntax error (``unexpected `$(` ``, `E0021`).
///
/// # Errors
///
/// Returns a [`TextTooLargeError`] if `text` is longer than `u32::MAX`
/// bytes, the maximum size of a source file.
pub fn parse_with_splices(
    file: FileId,
    text: &str,
    fragment: Fragment,
    environment: &OperatorEnvironment,
) -> Result<Parse, TextTooLargeError> {
    let lexed = lex(file, text)?;
    let level = match fragment {
        Fragment::Declarations | Fragment::Expression => Level::Top,
        Fragment::Members => Level::Class { anonymous: false },
    };
    Ok(parse_expressions(
        &structure(file, TextSize::new(0), &lexed, level, true, Tokens::Written),
        environment,
        true,
        true,
    ))
}

/// The text of `tokens`, which start at `start` in their file, and the
/// tokens with their ranges in that text.
///
/// # Errors
///
/// Returns a [`TextTooLargeError`] if the tokens would end after
/// `u32::MAX`.
pub(crate) fn token_text<'text>(
    start: TextSize,
    tokens: impl IntoIterator<Item = (SyntaxKind, &'text str)>,
) -> Result<(String, Vec<Token>), TextTooLargeError> {
    let mut text = String::new();
    let mut relative = Vec::new();
    for (kind, token) in tokens {
        let token_start = text.len();
        text.push_str(token);
        let range = TextSize::try_from(token_start)
            .ok()
            .zip(TextSize::try_from(text.len()).ok())
            .map(|(token_start, end)| TextRange::new(token_start, end));
        let Some(range) = range else {
            return Err(TextTooLargeError::new(text.len()));
        };
        relative.push(Token::new(kind, range));
    }
    let length = TextSize::try_from(text.len()).ok();
    if length
        .and_then(|length| start.checked_add(length))
        .is_none()
    {
        return Err(TextTooLargeError::new(
            text.len().saturating_add(usize::from(start)),
        ));
    }
    Ok((text, relative))
}

/// Runs the structural parser on `lexed`, the tokens of a text of the file
/// `file` that starts at `offset` in it, and returns the structural CST
/// with the lexical and structural diagnostics. At [`Level::Top`], the text
/// is a source file; otherwise it is a run of class members, the root a
/// [`SyntaxKind::ClassBody`] node without braces. With `splices`, a splice
/// is a unit where a name or a type may stand (see [`parse_with_splices`]).
/// `tokens` tells whether the text is written in the file or injected,
/// where a compile-time block is not supported (decision 0016, §5), so the
/// helps do not suggest one; the same holds for the members of an anonymous
/// class (decision 0022, §2).
pub(crate) fn structure(
    file: FileId,
    offset: TextSize,
    lexed: &Lexed<'_>,
    level: Level,
    splices: bool,
    tokens: Tokens,
) -> Parse {
    let mut parser = Parser::new(file, offset, lexed, level, splices, tokens);
    if level == Level::Top {
        parser.source_file();
    } else {
        parser.members_root();
    }
    let green = parser.builder.finish();

    let mut diagnostics: Vec<Diagnostic> = lexed.diagnostics().iter().cloned().collect();
    diagnostics.extend(parser.diagnostics);
    Parse::new(file, offset, green, diagnostics)
}

/// The kind of declaration whose header the parser is parsing, which
/// determines the items of the header.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Header {
    /// A function declaration: `"function" IDENT parameters "~>" type_expr
    /// block`.
    Function,
    /// An extern declaration: `"unsafe" "extern" "function" IDENT
    /// parameters "~>" type_expr ";"` (decision 0017, §3).
    Extern,
    /// A class declaration: `"class" IDENT class_body` (decision 0020, §1).
    Class,
}

impl Header {
    /// The items of the header after its first keyword, in grammar order.
    const fn items(self) -> &'static [Item] {
        match self {
            Self::Function => &[
                Item::Name,
                Item::LParen,
                Item::RParen,
                Item::Arrow,
                Item::TypeName,
                Item::LBrace,
            ],
            Self::Extern => &[
                Item::Extern,
                Item::Function,
                Item::Name,
                Item::LParen,
                Item::RParen,
                Item::Arrow,
                Item::TypeName,
                Item::Semicolon,
            ],
            Self::Class => &[Item::ClassName, Item::LBrace],
        }
    }
}

/// An element of a declaration header, in the order of the grammar.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
enum Item {
    /// The `extern` keyword of an extern declaration.
    Extern,
    /// The `function` keyword of an extern declaration.
    Function,
    /// The function name.
    Name,
    /// The name of a class.
    ClassName,
    /// The `(` of the parameter list.
    LParen,
    /// The `)` of the parameter list.
    RParen,
    /// The `~>` before the return type.
    Arrow,
    /// The return type.
    TypeName,
    /// The `{` of the body of a function.
    LBrace,
    /// The `;` that ends an extern declaration.
    Semicolon,
}

impl Item {
    /// Whether a token of `kind` is this item. `type_start` says whether
    /// the token starts a type that is not a name (see
    /// [`Parser::other_type_start`]): a `class` followed by `{` (decision
    /// 0020, §7), a bound name or a marked path (decision 0035, §6, §8).
    fn accepts(self, kind: SyntaxKind, type_start: bool) -> bool {
        if self == Self::TypeName && type_start {
            return true;
        }
        let expected = match self {
            Self::Extern => SyntaxKind::ExternKw,
            Self::Function => SyntaxKind::FunctionKw,
            Self::Name | Self::ClassName | Self::TypeName => SyntaxKind::Ident,
            Self::LParen => SyntaxKind::LParen,
            Self::RParen => SyntaxKind::RParen,
            Self::Arrow => SyntaxKind::Arrow,
            Self::LBrace => SyntaxKind::LBrace,
            Self::Semicolon => SyntaxKind::Semicolon,
        };
        kind == expected
    }

    /// Whether a token of `kind` is one of the items of `header` after this
    /// one; `type_start` as for [`Item::accepts`].
    fn later_accepts(self, header: Header, kind: SyntaxKind, type_start: bool) -> bool {
        header
            .items()
            .iter()
            .any(|item| *item > self && item.accepts(kind, type_start))
    }

    /// The description of the item in "expected …" messages.
    const fn description(self) -> &'static str {
        match self {
            Self::Extern => "`extern`",
            Self::Function => "`function`",
            Self::Name => "a function name",
            Self::ClassName => "a class name",
            Self::LParen => "`(`",
            Self::RParen => "`)`",
            Self::Arrow => "`~>`",
            Self::TypeName => TYPE_NAME,
            Self::LBrace => "`{`",
            Self::Semicolon => "`;`",
        }
    }
}

/// What [`Parser::parameter_error`] reports as expected in a parameter
/// list.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum ParamItem {
    /// A `,` or the `)` after a parameter.
    Separator,
    /// A parameter or the `)` of the list.
    Parameter,
    /// The `:` after the name of a parameter.
    Colon,
    /// The type of a parameter.
    TypeName,
}

impl ParamItem {
    /// The description of the item in "expected …" messages.
    const fn description(self) -> &'static str {
        match self {
            Self::Separator => "`,` or `)`",
            Self::Parameter => "a parameter or `)`",
            Self::Colon => "`:`",
            Self::TypeName => TYPE_NAME,
        }
    }
}

/// The outcome of [`Parser::expect`].
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Expected {
    /// The next token is the expected item; it has not been consumed yet.
    Found,
    /// The item is missing: the next token is a later item of the header.
    Missing,
    /// The declaration ends before the item: the next token starts the next
    /// declaration, or it is a `}` or the end of the file. In an extern
    /// declaration, a `{` and the tokens up to its matching `}` have been
    /// skipped.
    Stop,
}

/// The state of the parser while it parses one text.
///
/// The parser works on the non-trivia tokens. Trivia is added to the tree
/// lazily, right before the next non-trivia token or node, into the node
/// that is open at that time; this implements the trivia attachment rule
/// (see the crate documentation). There is no recursion: the structural
/// grammar has a fixed nesting depth, and nested braces and literals in
/// bodies are matched with an explicit stack.
struct Parser<'lexed, 'src> {
    /// The file of the text, used for diagnostic spans.
    file: FileId,
    /// The offset of the text in the file, added to the ranges of
    /// diagnostic spans.
    offset: TextSize,
    /// The tokens and the text.
    lexed: &'lexed Lexed<'src>,
    /// The index of the next token that has not been added to the tree.
    position: usize,
    /// The builder of the green tree.
    builder: GreenNodeBuilder<'static>,
    /// The syntax diagnostics reported so far.
    diagnostics: Vec<Diagnostic>,
    /// The end offset of the last non-trivia token added to the tree.
    previous_end: TextSize,
    /// The kind of the declaration whose header is being parsed.
    header: Header,
    /// The start of the first non-trivia token after the last type
    /// position, where a run is an operator in a type position (decision
    /// 0032, §15).
    after_type: Option<TextSize>,
    /// Whether a diagnostic has been reported for a missing or unexpected
    /// token in the header of the current declaration; further ones are
    /// suppressed to avoid cascades.
    header_reported: bool,
    /// Whether a diagnostic has been reported for the parameters of the
    /// current parameter list; further ones are suppressed. The parameters
    /// are reported separately from the rest of the header, because their
    /// recovery is exact (decision 0005, §10).
    parameters_reported: bool,
    /// Whether the parser parses the declarations of a file or the members
    /// of a class, which determines the synchronization points.
    level: Level,
    /// The number of unclosed anonymous classes whose members this parser
    /// scans to find their end (see [`Parser::class_end`]).
    depth: usize,
    /// Whether a splice `$(…)` is a unit where a name or a type may stand
    /// (see [`parse_with_splices`]).
    splices: bool,
    /// Whether the tokens are written in the file or injected (see
    /// [`structure`]).
    tokens: Tokens,
    /// Whether the parser is still among the imports of the file or has
    /// parsed a declaration, after which an import is reported (decision
    /// 0025, §6).
    section: Section,
    /// The `init` keyword of the first initialization of the file, after
    /// which another one is reported (decision 0026, §1).
    first_init: Option<Token>,
    /// The start of the attribute list (and the modifiers) that the parser
    /// has added to the tree before the declaration or member that they
    /// belong to: the next node that [`Parser::start_node`] starts begins
    /// there, so that it holds them (decision 0036, §7).
    checkpoint: Option<Checkpoint>,
    /// The first token of the first item of the file other than the
    /// prelude directive, after which the directive is reported (decision
    /// 0033, §8).
    first_item: Option<Token>,
    /// The `prelude` of the first prelude directive of the file, after
    /// which another one is reported (decision 0033, §8).
    first_prelude: Option<Token>,
}

/// Whether the tokens that the structural parser parses are written in the
/// file or injected by compile-time code, where a compile-time block is not
/// supported (decision 0016, §5).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Tokens {
    /// Tokens of the file, also those of a token-sequence literal that is
    /// formatted.
    Written,
    /// Tokens injected by compile-time code.
    Injected,
}

/// Where the structural parser is among the top-level items of a file
/// (decision 0025, §6).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Section {
    /// Before the first declaration, where imports and the initialization
    /// belong.
    Imports,
    /// After a declaration (a function, an extern function, a class or a
    /// compile-time block) or the initialization (decision 0026, §1).
    Declarations,
}

/// Where the structural parser is: among the declarations of a file or
/// among the members of a class (decision 0020, §2).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Level {
    /// Among the declarations of a file.
    Top,
    /// Among the members of a class.
    Class {
        /// Whether the class is an anonymous class, in which a compile-time
        /// block is not supported yet (decision 0022, §2).
        anonymous: bool,
    },
}

/// Why the search for the `)` of an argument group or a parameter list
/// failed (see [`Parser::scan_parens`]).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Unclosed {
    /// A token that ends the search, by index, or `None` for the end of
    /// the text.
    At(Option<usize>),
    /// An unclosed anonymous class (decision 0020, §2): the index of its
    /// `{` and the end of the class (see [`Parser::class_end`]).
    Class {
        /// The index of the class's `{`.
        open: usize,
        /// The index of the `class` keyword that ends the class, or `None`
        /// for the end of the text.
        end: Option<usize>,
    },
}

/// Which "first problem" of a declaration a diagnostic in a type position
/// counts as: a problem of the header (or of the field) or of the parameter
/// list (decision 0005, §10).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Flag {
    /// A problem of the header of a declaration or of a field.
    Header,
    /// A problem of the parameter list.
    Parameters,
}

impl<'lexed, 'src> Parser<'lexed, 'src> {
    /// A parser at the start of `lexed`, a text of `file` at `offset` (see
    /// [`structure`]).
    fn new(
        file: FileId,
        offset: TextSize,
        lexed: &'lexed Lexed<'src>,
        level: Level,
        splices: bool,
        tokens: Tokens,
    ) -> Self {
        Parser {
            file,
            offset,
            lexed,
            position: 0,
            builder: GreenNodeBuilder::new(),
            diagnostics: Vec::new(),
            previous_end: TextSize::new(0),
            after_type: None,
            header: Header::Function,
            header_reported: false,
            parameters_reported: false,
            level,
            depth: 0,
            splices,
            tokens,
            section: Section::Imports,
            first_init: None,
            checkpoint: None,
            first_item: None,
            first_prelude: None,
        }
    }

    /// Parses a project file (see [`parse_project_file`]) and returns the
    /// project's name if the declaration is valid.
    fn project_file(&mut self, suggested_name: Option<&str>) -> Option<ProjectName> {
        self.builder.start_node(raw(SyntaxKind::ProjectFile));
        let first = self.peek();
        let declaration = self.non_trivia().position(|token| self.is_project(token));
        let mut reported = false;
        let mut name = None;
        let mut first_name = None;
        if let Some(index) = declaration {
            if index > 0 {
                reported = self.report_extra(None);
                self.start_node(SyntaxKind::ErrorNode);
                for _ in 0..index {
                    self.bump();
                }
                self.finish_node();
            }
            (name, first_name) = self.project_decl();
        } else {
            if first.is_some() {
                self.start_node(SyntaxKind::ErrorNode);
                self.bump_before(None);
                self.finish_node();
            }
            let help = suggested_name
                .filter(|name| is_valid_project_name(name))
                .map_or_else(
                    || "add `project <name>;`".to_owned(),
                    |name| format!("add `project {name};`"),
                );
            let end = TextSize::try_from(self.lexed.text().len()).unwrap_or_default();
            self.diagnostics.push(
                Diagnostic::error("the project file has no `project` declaration")
                    .with_code(codes::PROJECT_FILE)
                    .with_primary_label_message(
                        self.span(TextRange::empty(end)),
                        "expected a `project` declaration",
                    )
                    .with_help(help),
            );
            reported = true;
        }
        if self.peek().is_some() {
            if !reported {
                self.report_extra(first_name);
            }
            self.start_node(SyntaxKind::ErrorNode);
            self.bump_before(None);
            self.finish_node();
        }
        self.add_trivia();
        self.builder.finish_node();
        name
    }

    /// Reports the first extra token of a project file at or after the
    /// current position that the lexer did not report (`E0063`), with a
    /// secondary label on `first_name`, the name of the first declaration,
    /// if the token starts a second one. Returns whether it reported one.
    fn report_extra(&mut self, first_name: Option<Token>) -> bool {
        let [extra, after] = {
            let mut tokens = self
                .non_trivia()
                .skip_while(|token| token.kind() == SyntaxKind::Error);
            [tokens.next(), tokens.next()]
        };
        let Some(extra) = extra else {
            return false;
        };
        let second =
            self.is_project(extra) && after.is_some_and(|token| token.kind() == SyntaxKind::Ident);
        let mut diagnostic =
            Diagnostic::error("the project file contains only the `project` declaration")
                .with_code(codes::PROJECT_FILE)
                .with_primary_label_message(
                    self.span(extra.range()),
                    "not part of the `project` declaration",
                );
        if let (true, Some(first_name)) = (second, first_name) {
            diagnostic = diagnostic
                .with_secondary_label(self.span(first_name.range()), "the project is named here");
        }
        self.diagnostics.push(diagnostic);
        true
    }

    /// Parses the `project` declaration of a project file; the next token
    /// is the identifier `project`. Returns the project's name if the
    /// declaration is valid, and the name token if there is one.
    ///
    /// A missing name or `;` is the declaration's first problem (`E0021`);
    /// after it, the tokens up to the next `;` (which is included) or
    /// declaration keyword are skipped into an error node.
    fn project_decl(&mut self) -> (Option<ProjectName>, Option<Token>) {
        self.start_node(SyntaxKind::ProjectDecl);
        self.bump();
        self.header_reported = false;
        let found = self.peek();
        let name = found.filter(|token| token.kind() == SyntaxKind::Ident);
        if let Some(token) = name {
            self.bump();
            let text = self.lexed.token_text(token);
            if starts_uppercase(text) {
                let diagnostic = Diagnostic::error(format!(
                    "project `{text}` must start with a lowercase letter"
                ))
                .with_code(codes::NAMING_CONVENTION)
                .with_primary_label_message(
                    self.span(token.range()),
                    "expected a lowercase first letter",
                );
                let renamed = to_lowercase_start(text);
                let diagnostic = if is_keyword(&renamed) {
                    diagnostic
                        .with_note(format!("`{renamed}` is a keyword"))
                        .with_help("choose another name")
                } else {
                    diagnostic.with_help(format!("rename it to `{renamed}`"))
                };
                self.diagnostics.push(diagnostic);
            }
            let found = self.peek();
            if found.map(Token::kind) == Some(SyntaxKind::Semicolon) {
                self.bump();
                self.finish_node();
                let project = ProjectName {
                    text: text.to_owned(),
                    span: self.span(token.range()),
                };
                return (Some(project), name);
            }
            self.report_expected(Flag::Header, "`;`", found, None);
        } else {
            self.report_expected(Flag::Header, "a project name", found, None);
        }
        self.skip_import_rest();
        self.finish_node();
        (None, name)
    }

    /// Parses the whole text: `source_file = { import_decl } , [ init_block
    /// ] , { declaration } ;` with `declaration = [ "export" ] , (
    /// function_decl | extern_decl | class_decl ) | comptime_block ;`
    /// (decision 0025, Grammar; decision 0026, Grammar). An import after a
    /// declaration is parsed as an import and reported, and so is `project
    /// IDENT ;` (decision 0025, §1); an initialization after a declaration
    /// and a second one are parsed as initializations and reported (decision
    /// 0026, §1).
    fn source_file(&mut self) {
        self.builder.start_node(raw(SyntaxKind::SourceFile));
        while let Some(token) = self.peek() {
            let kind = token.kind();
            if self.at_prelude() {
                self.prelude_directive();
                continue;
            }
            if self.starts_attribute(token)
                || (kind == SyntaxKind::ExportKw && self.attribute_follows())
            {
                self.attributed_declaration();
                // Attributes before the directive are reported as such
                // (decision 0036, §4); they do not make it misplaced.
                if self.at_prelude() {
                    continue;
                }
            } else if kind == SyntaxKind::ExportKw {
                self.exported(token);
                // A stray `export` before the directive is reported as
                // such; it does not make the directive misplaced.
                if self.at_prelude() {
                    continue;
                }
            } else if kind == SyntaxKind::ImportKw {
                self.import_decl();
            } else if self.at_project_decl() {
                self.project_decl_outside();
            } else if !self.declaration(kind, self.peek_second()) {
                self.stray_tokens(token);
            }
            if self.first_item.is_none() {
                self.first_item = Some(token);
            }
        }
        self.add_trivia();
        self.builder.finish_node();
    }

    /// Parses the declaration whose first keyword has the kind `kind` and is
    /// the next token, or the first token after an `export` before it;
    /// `second` is the token after that keyword. Returns `false` without
    /// consuming anything if `kind` starts no declaration.
    fn declaration(&mut self, kind: SyntaxKind, second: Option<Token>) -> bool {
        if kind == SyntaxKind::Ident
            && let Some(shape) = self.declaration_shape()
        {
            self.grammar_declaration(shape);
        } else if kind == SyntaxKind::FunctionKw
            || (kind == SyntaxKind::UnsafeKw
                && second.map(Token::kind) == Some(SyntaxKind::FunctionKw))
        {
            self.section = Section::Declarations;
            self.function();
        } else if kind == SyntaxKind::ComptimeKw {
            self.comptime_block();
        } else if kind == SyntaxKind::InitKw {
            self.init_block();
        } else if kind == SyntaxKind::UnsafeKw || kind == SyntaxKind::ExternKw {
            self.section = Section::Declarations;
            self.extern_decl();
        } else if kind == SyntaxKind::ClassKw {
            self.section = Section::Declarations;
            self.class_decl();
        } else {
            return false;
        }
        true
    }

    /// Parses the declaration after the `export` keyword `export`, the next
    /// token, with the `export` as its first token (decision 0025, §8).
    ///
    /// `export` before a compile-time block, before an import (a re-export),
    /// before an initialization and in injected tokens is not supported
    /// (`E0023`), and the
    /// declaration is parsed as if it were absent. If no declaration
    /// follows, the `export` is reported (``expected a declaration after
    /// `export`, found …``, `E0021`), once for a run of `export` keywords.
    fn exported(&mut self, export: Token) {
        let [next, after] = {
            let mut following = self.non_trivia().skip(1);
            [following.next(), following.next()]
        };
        let Some(kind) = next.map(Token::kind) else {
            self.stray_export(export, None);
            return;
        };
        let message = self.export_message(kind);
        let shape = self.declaration_shape().is_some()
            || next.is_some_and(|import| self.operator_import_at(import));
        let starts = shape
            || kind == SyntaxKind::ImportKw
            || matches!(
                kind,
                SyntaxKind::FunctionKw
                    | SyntaxKind::UnsafeKw
                    | SyntaxKind::ExternKw
                    | SyntaxKind::ClassKw
                    | SyntaxKind::ComptimeKw
                    | SyntaxKind::InitKw
            );
        if !starts {
            self.stray_export(export, next);
            return;
        }
        // In generated code, a declaration shape is reported as such
        // (decision 0034, §9), not its `export`.
        if let Some(message) = message.filter(|_| !(shape && self.tokens == Tokens::Injected)) {
            self.diagnostics
                .push(codes::not_supported_yet(message, self.span(export.range())));
        }
        if kind == SyntaxKind::ImportKw {
            self.import_decl();
        } else {
            self.declaration(kind, after);
        }
    }

    /// Whether the import whose `import` keyword is the next token is an
    /// operator import (see [`Parser::operator_import_at`]).
    fn operator_import_ahead(&self) -> bool {
        self.peek()
            .is_some_and(|import| self.operator_import_at(import))
    }

    /// Whether `import` is an `import` keyword that starts an operator
    /// import: its path ends with `::`, `operator` and a run (decision
    /// 0033, §10), before the next `;`.
    pub(super) fn operator_import_at(&self, import: Token) -> bool {
        if import.kind() != SyntaxKind::ImportKw {
            return false;
        }
        let mut previous: Option<Token> = None;
        let mut tokens = self
            .non_trivia()
            .skip_while(|token| token.range().start() <= import.range().start())
            .peekable();
        while let Some(token) = tokens.next() {
            if token.kind() == SyntaxKind::Semicolon {
                return false;
            }
            let after_separator =
                previous.is_some_and(|previous| previous.kind() == SyntaxKind::ColonColon);
            if after_separator
                && token.kind() == SyntaxKind::Ident
                && self.lexed.token_text(token) == "operator"
                && tokens.peek().is_some_and(|next| {
                    next.kind() == SyntaxKind::Punct
                        && self.lexed.token_text(*next).starts_with(is_run_character)
                })
            {
                return true;
            }
            previous = Some(token);
        }
        false
    }

    /// The message of the `E0023` for an `export` before an item whose first
    /// token has the kind `kind`, or `None` if the item can be exported
    /// (decision 0025, §8; decision 0026, §1).
    fn export_message(&self, kind: SyntaxKind) -> Option<&'static str> {
        if self.tokens == Tokens::Injected {
            Some("injected declarations cannot be exported")
        } else if kind == SyntaxKind::ComptimeKw {
            Some("exporting compile-time blocks is not supported yet")
        } else if kind == SyntaxKind::InitKw {
            // Decision 0026, §1.
            Some("initializations cannot be exported")
        } else if kind == SyntaxKind::ImportKw {
            Some("re-exports are not supported yet")
        } else {
            None
        }
    }

    /// Reports an `export` keyword, the next token, that no declaration
    /// follows (`E0021`), but `found` (`None` for the end of the text), and
    /// skips it into an error node: a run of `export` keywords before
    /// another `export` that starts a declaration, or the `export` keywords
    /// and the stray tokens after them up to the next declaration. One
    /// diagnostic is reported for the run, labeled on `found`, or right
    /// after the first `export` if `found` starts a declaration.
    fn stray_export(&mut self, export: Token, found: Option<Token>) {
        self.start_node(SyntaxKind::ErrorNode);
        self.bump();
        while self.peek_kind() == Some(SyntaxKind::ExportKw) {
            let next = self.peek_second().map(Token::kind);
            let shape = self.declaration_shape().is_some();
            let declaration = shape
                || next.is_some_and(|kind| {
                    matches!(
                        kind,
                        SyntaxKind::FunctionKw
                            | SyntaxKind::UnsafeKw
                            | SyntaxKind::ExternKw
                            | SyntaxKind::ClassKw
                            | SyntaxKind::ComptimeKw
                            | SyntaxKind::InitKw
                            | SyntaxKind::ImportKw
                    )
                });
            if declaration {
                break;
            }
            self.bump();
        }
        if self.peek_kind() != Some(SyntaxKind::ExportKw) {
            self.skip_to_declaration();
        }
        self.finish_node();
        if found.is_some_and(|token| token.kind() == SyntaxKind::Error) {
            // The lexer reported these characters.
            return;
        }
        let range = match found {
            Some(token) if !self.ends_before(token) => token.range(),
            Some(_) | None => TextRange::empty(export.range().end()),
        };
        let diagnostic = self.misplaced(found, self.span(range)).unwrap_or_else(|| {
            Diagnostic::error(format!(
                "expected a declaration after `export`, found {}",
                self.describe(found)
            ))
            .with_code(codes::UNEXPECTED_TOKEN)
            .with_primary_label_message(self.span(range), "expected a declaration")
        });
        self.diagnostics.push(diagnostic);
    }

    /// Parses an import declaration (decision 0025, §6), `import_decl =
    /// "import" , IDENT , { "::" , IDENT } , ";" ;`; the next token is its
    /// `import` keyword, or an `export` before it, whose re-export the
    /// caller reported.
    ///
    /// An import after the first declaration of a file is reported
    /// (`E0021`), and an import in injected tokens is not supported
    /// (`E0023`); both are parsed as imports. A glob (`::*`), a group
    /// (`::{ … }`) and an alias (`as`) are not supported (`E0023`, on `*`,
    /// `{` and `as`); a malformed path reports its first problem (`E0021`).
    /// After a problem, the tokens up to the next `;`, which ends the
    /// import, or the next declaration are skipped into an error node.
    fn import_decl(&mut self) {
        self.start_node(SyntaxKind::ImportDecl);
        self.bump_modifiers();
        if let Some(keyword) = self.peek() {
            let span = self.span(keyword.range());
            if self.tokens == Tokens::Injected && self.operator_import_ahead() {
                // Decision 0034, §9: an operator import would change the
                // module's grammar.
                self.diagnostics.push(codes::grammar_in_generated_code(
                    "operator imports are not allowed in generated code",
                    span,
                ));
            } else if self.tokens == Tokens::Injected {
                self.diagnostics.push(codes::not_supported_yet(
                    "imports in injected code are not supported yet",
                    span,
                ));
            } else if self.section == Section::Declarations {
                // Decision 0025, §6: it is still parsed as an import.
                self.diagnostics.push(
                    Diagnostic::error("imports must come before the declarations of a file")
                        .with_code(codes::UNEXPECTED_TOKEN)
                        .with_primary_label_message(span, "import after a declaration")
                        .with_help("move the import before the first declaration"),
                );
            }
        }
        self.bump();
        self.header_reported = false;
        loop {
            let found = self.peek();
            if found.is_some_and(|token| token.kind() == SyntaxKind::Ident) {
                self.bump();
            } else {
                self.report_expected(Flag::Header, "a name", found, None);
                break;
            }
            let found = self.peek();
            match found.map(Token::kind) {
                Some(SyntaxKind::Semicolon) => {
                    self.bump();
                    self.finish_node();
                    return;
                }
                Some(SyntaxKind::ColonColon) => {
                    self.bump();
                    if self.at_import_operator() {
                        // Decision 0033, §10: an operator import.
                        if self.import_operator() {
                            let found = self.peek();
                            if found.map(Token::kind) == Some(SyntaxKind::Semicolon) {
                                self.bump();
                                self.finish_node();
                                return;
                            }
                            self.report_expected(Flag::Header, "`;`", found, None);
                        }
                        break;
                    }
                    if self.unsupported_import_part() {
                        break;
                    }
                }
                Some(SyntaxKind::Ident)
                    if found.is_some_and(|token| self.lexed.token_text(token) == "as") =>
                {
                    self.report_unsupported_import("import aliases are not supported yet");
                    break;
                }
                _ => {
                    self.report_expected(Flag::Header, "`::` or `;`", found, None);
                    break;
                }
            }
        }
        self.skip_import_rest();
        self.finish_node();
    }

    /// Reports the glob or group of an import if one starts at the next
    /// token, right after a `::`, and returns whether it does. A longer
    /// run that starts with `*` is reported as an unexpected token with
    /// the help to add a space (decision 0032, §2). A group is
    /// skipped into an error node up to the `}` that closes it, or up to
    /// the next declaration.
    fn unsupported_import_part(&mut self) -> bool {
        let Some(token) = self.peek() else {
            return false;
        };
        if is_punct(self.lexed, token, "*") {
            self.report_unsupported_import("glob imports are not supported yet");
            true
        } else if let Some(help) = self.split_help('*', Some(token)) {
            // Decision 0032, §2: the glob `*` is matched by its text, so a
            // longer run that starts with it is no glob.
            self.report_expected(Flag::Header, "a name or `*`", Some(token), Some(&help));
            true
        } else if token.kind() == SyntaxKind::LBrace {
            self.report_unsupported_import("import groups are not supported yet");
            self.start_node(SyntaxKind::ErrorNode);
            let mut depth = 0_usize;
            while let Some(kind) = self.peek_kind()
                && !self.at_sync()
            {
                if kind == SyntaxKind::LBrace {
                    depth += 1;
                } else if kind == SyntaxKind::RBrace {
                    depth = depth.saturating_sub(1);
                }
                self.bump_unit();
                if depth == 0 {
                    break;
                }
            }
            self.finish_node();
            true
        } else {
            false
        }
    }

    /// Reports the unsupported part of an import that starts at the next
    /// token (`E0023`) as the import's first problem.
    fn report_unsupported_import(&mut self, message: &str) {
        if let Some(token) = self.peek()
            && !std::mem::replace(&mut self.header_reported, true)
        {
            self.diagnostics
                .push(codes::not_supported_yet(message, self.span(token.range())));
        }
    }

    /// Skips the rest of an erroneous import: the tokens up to the next
    /// `;` or declaration go into an error node, each literal as one unit,
    /// and a `;` after them ends the import.
    fn skip_import_rest(&mut self) {
        let rest = |parser: &Self, token: Token| {
            token.kind() != SyntaxKind::Semicolon && !parser.is_sync(token)
        };
        if self.peek().is_some_and(|token| rest(self, token)) {
            self.start_node(SyntaxKind::ErrorNode);
            while self.peek().is_some_and(|token| rest(self, token)) {
                self.bump_unit();
            }
            self.finish_node();
        }
        if self.peek_kind() == Some(SyntaxKind::Semicolon) {
            self.bump();
        }
    }

    /// Whether the next tokens are the identifier `project`, an identifier
    /// and `;`: the shape of a `project` declaration (decision 0025, §1),
    /// which is recognized at the top level although `project` is no
    /// keyword there.
    fn at_project_decl(&self) -> bool {
        let mut tokens = self.non_trivia();
        let (Some(project), Some(name), Some(semicolon)) =
            (tokens.next(), tokens.next(), tokens.next())
        else {
            return false;
        };
        self.is_project(project)
            && name.kind() == SyntaxKind::Ident
            && semicolon.kind() == SyntaxKind::Semicolon
    }

    /// Whether `token` is the identifier `project`.
    fn is_project(&self, token: Token) -> bool {
        token.kind() == SyntaxKind::Ident && self.lexed.token_text(token) == "project"
    }

    /// Parses a `project` declaration outside `project.bs`, whose three
    /// tokens are next (see [`Parser::at_project_decl`]), and reports it
    /// (`E0063`).
    fn project_decl_outside(&mut self) {
        if let Some(keyword) = self.peek() {
            self.diagnostics.push(
                Diagnostic::error("a `project` declaration is only allowed in `project.bs`")
                    .with_code(codes::PROJECT_FILE)
                    .with_primary_label_message(
                        self.span(keyword.range()),
                        "only allowed in `project.bs`",
                    ),
            );
        }
        self.start_node(SyntaxKind::ProjectDecl);
        for _ in 0..3 {
            self.bump();
        }
        self.finish_node();
    }

    /// Parses a run of class members as the root of the tree, a
    /// [`SyntaxKind::ClassBody`] node without braces: the contents of an
    /// anonymous class, or injected members (decision 0021, §11). A `}` or
    /// `` }` `` among them is a stray token, and a `class` keyword starts a
    /// nested class.
    fn members_root(&mut self) {
        self.builder.start_node(raw(SyntaxKind::ClassBody));
        while let Some(token) = self.peek() {
            if matches!(token.kind(), SyntaxKind::RBrace | SyntaxKind::TokensClose) {
                self.stray_member(true);
            } else {
                self.member();
            }
        }
        self.add_trivia();
        self.builder.finish_node();
    }

    /// Wraps the tokens from `first` up to the start of the next
    /// declaration or the end of the file in an error node and reports one
    /// diagnostic for them. A token-sequence literal is skipped as one unit.
    fn stray_tokens(&mut self, first: Token) {
        self.start_node(SyntaxKind::ErrorNode);
        self.skip_to_declaration();
        self.finish_node();
        if first.kind() == SyntaxKind::Error {
            return;
        }
        let span = self.span(first.range());
        let diagnostic = self.misplaced(Some(first), span).unwrap_or_else(|| {
            let help = if is_access_keyword(first.kind()) {
                // Decision 0020, §2.
                "access modifiers apply to class members"
            } else if first.kind() == SyntaxKind::Ident
                && grammar::is_declaration_word(self.lexed.token_text(first))
            {
                // Decision 0032, §4.
                grammar::STRAY_WORD_HELP
            } else if self.blocks() {
                // Decision 0036, §6.
                "a declaration starts with `function`, `unsafe extern function`, `class`, \
                 `comptime` or an attribute `[[…]]`"
            } else {
                "a declaration starts with `function`, `unsafe extern function`, `class` or an \
                 attribute `[[…]]`"
            };
            Diagnostic::error(format!(
                "expected a declaration, found {}",
                self.describe(Some(first))
            ))
            .with_code(codes::UNEXPECTED_TOKEN)
            .with_primary_label_message(span, "expected a declaration")
            .with_help(help)
        });
        self.diagnostics.push(diagnostic);
    }

    /// Whether a compile-time block is supported among the declarations or
    /// members being parsed: not in injected tokens or an anonymous class
    /// (decision 0016, §5; decision 0022, §2). The helps suggest a block
    /// only where it is.
    fn blocks(&self) -> bool {
        self.tokens == Tokens::Written && self.level != Level::Class { anonymous: true }
    }

    /// Adds the tokens up to the start of the next declaration or the end of
    /// the file to the open node, each literal as one unit.
    fn skip_to_declaration(&mut self) {
        while self.peek().is_some_and(|token| !self.is_sync(token)) {
            self.bump_unit();
        }
    }

    /// Parses a compile-time block among the declarations or the members of
    /// a class, `comptime_block = "comptime" , block ;`; the next token is
    /// its `comptime` keyword, or an access keyword before it (decision
    /// 0013, §1; decision 0020, §2).
    ///
    /// If no `{` follows, the `comptime` and the tokens up to the start of
    /// the next declaration (in a class: up to the next `;`, which is
    /// included, member keyword or `}`) form one error node, and the token
    /// after `comptime` is reported. In an anonymous class, a block is not
    /// supported yet (decision 0022, §2).
    fn comptime_block(&mut self) {
        let [keyword, next] = self.after_modifiers();
        if next.is_some_and(|token| token.kind() == SyntaxKind::LBrace) {
            if self.level == Level::Top {
                self.section = Section::Declarations;
            }
            self.start_node(SyntaxKind::ComptimeBlock);
            self.bump_modifiers();
            if let (Level::Class { anonymous: true }, Some(keyword)) = (self.level, keyword) {
                self.diagnostics.push(codes::not_supported_yet(
                    "compile-time blocks in anonymous classes are not supported yet",
                    self.span(keyword.range()),
                ));
            }
            self.bump();
            self.block();
            self.finish_node();
            return;
        }
        let keyword_end = keyword.map_or(self.previous_end, |keyword| keyword.range().end());
        self.start_node(SyntaxKind::ErrorNode);
        self.bump_modifiers();
        self.bump();
        if self.level == Level::Top {
            self.skip_to_declaration();
        } else {
            self.skip_member_rest(false);
        }
        self.finish_node();
        if next.is_some_and(|token| token.kind() == SyntaxKind::Error) {
            // The lexer reported these characters.
            return;
        }
        let range = match next {
            Some(token) if !self.ends_before(token) => token.range(),
            // The label lies within the error node, right after `comptime`.
            Some(_) | None => TextRange::empty(keyword_end),
        };
        let help = if self.level == Level::Top {
            "compile-time code among the declarations is a block: `comptime { … }`"
        } else {
            "compile-time code among the members of a class is a block: `comptime { … }`"
        };
        let message = format!("expected `{{`, found {}", self.describe(next));
        let diagnostic = self.misplaced(next, self.span(range)).unwrap_or_else(|| {
            let diagnostic = Diagnostic::error(message)
                .with_code(codes::UNEXPECTED_TOKEN)
                .with_primary_label_message(self.span(range), "expected `{`");
            // Where a block is not supported, writing one does not help.
            if self.blocks() {
                diagnostic.with_help(help)
            } else {
                diagnostic
            }
        });
        self.diagnostics.push(diagnostic);
    }

    /// Parses the initialization of a module among the declarations,
    /// `init_block = "init" , "{" , block_contents , "}" ;` (decision 0026,
    /// §1, Grammar); the next token is its `init` keyword, or an `export`
    /// before it, whose `E0023` the caller reported.
    ///
    /// An initialization after a declaration is reported (`E0021`), a
    /// second one in the file (`E0004`, which takes the place of the
    /// position's `E0021`), and one in injected tokens is not supported
    /// (`E0023`); all are parsed as initializations. After it, an import is
    /// reported as after a declaration. If no `{` follows, the `init` and
    /// the tokens up to the start of the next declaration form one error
    /// node, which is not an initialization, and the token after `init` is
    /// reported (`E0021`).
    fn init_block(&mut self) {
        let [keyword, next] = self.after_modifiers();
        if next.is_none_or(|token| token.kind() != SyntaxKind::LBrace) {
            self.malformed_init(keyword, next);
            return;
        }
        if let Some(keyword) = keyword {
            self.report_init(keyword);
        }
        self.section = Section::Declarations;
        self.start_node(SyntaxKind::InitBlock);
        self.bump_modifiers();
        self.bump();
        self.block();
        self.finish_node();
    }

    /// Reports the `init` keyword `keyword` of a well-formed initialization
    /// if it is injected (`E0023`), the second one of the file (`E0004`) or
    /// after a declaration (`E0021`), and records the first one (decision
    /// 0026, §1).
    fn report_init(&mut self, keyword: Token) {
        let span = self.span(keyword.range());
        if self.tokens == Tokens::Injected {
            self.diagnostics.push(codes::not_supported_yet(
                "injecting initializations is not supported yet",
                span,
            ));
        } else if let Some(first) = self.first_init {
            self.diagnostics.push(
                Diagnostic::error("the module has more than one `init`")
                    .with_code(codes::DUPLICATE_DEFINITION)
                    .with_primary_label_message(span, "declared again here")
                    .with_secondary_label(self.span(first.range()), "first declared here"),
            );
        } else {
            self.first_init = Some(keyword);
            if self.section == Section::Declarations {
                self.diagnostics.push(
                    Diagnostic::error("an initialization must come directly after the imports")
                        .with_code(codes::UNEXPECTED_TOKEN)
                        .with_primary_label_message(span, "initialization after a declaration")
                        .with_help("move `init` before the first declaration"),
                );
            }
        }
    }

    /// Skips an `init` keyword `keyword` (with the `export` before it) that
    /// no `{` follows, but `next` (`None` for the end of the text), and the
    /// tokens up to the start of the next declaration into an error node,
    /// and reports `next` (`E0021`; owner answer 1 on #401).
    fn malformed_init(&mut self, keyword: Option<Token>, next: Option<Token>) {
        let keyword_end = keyword.map_or(self.previous_end, |keyword| keyword.range().end());
        self.start_node(SyntaxKind::ErrorNode);
        self.bump_modifiers();
        self.bump();
        self.skip_to_declaration();
        self.finish_node();
        if next.is_some_and(|token| token.kind() == SyntaxKind::Error) {
            // The lexer reported these characters.
            return;
        }
        let range = match next {
            Some(token) if !self.ends_before(token) => token.range(),
            // The label lies within the error node, right after `init`.
            Some(_) | None => TextRange::empty(keyword_end),
        };
        let diagnostic = self.misplaced(next, self.span(range)).unwrap_or_else(|| {
            let diagnostic =
                Diagnostic::error(format!("expected `{{`, found {}", self.describe(next)))
                    .with_code(codes::UNEXPECTED_TOKEN)
                    .with_primary_label_message(self.span(range), "expected `{`");
            // In injected tokens, an initialization is not supported either.
            if self.tokens == Tokens::Written {
                diagnostic.with_help("an initialization is a block: `init { … }`")
            } else {
                diagnostic
            }
        });
        self.diagnostics.push(diagnostic);
    }

    /// Parses a function declaration; the next token is its `function`
    /// keyword, or an `unsafe` followed by `function`, or in a class an
    /// access keyword before them.
    ///
    /// `unsafe function` is not supported yet (decision 0017, §4): the
    /// `unsafe` is reported on the `function` keyword and kept in the
    /// function node, and the declaration is parsed as if it were absent.
    fn function(&mut self) {
        self.start_node(SyntaxKind::Function);
        self.bump_modifiers();
        self.header = Header::Function;
        self.header_reported = false;
        if self.peek_kind() == Some(SyntaxKind::UnsafeKw) {
            self.bump();
            if let Some(keyword) = self.peek() {
                self.diagnostics.push(
                    codes::not_supported_yet(
                        "unsafe functions are not supported yet",
                        self.span(keyword.range()),
                    )
                    .with_help(if self.level == Level::Top {
                        "only extern functions can be unsafe: `unsafe extern function …;`"
                    } else {
                        "declare extern functions at the top level"
                    }),
                );
            }
        }
        self.bump();
        let complete = self.signature() && (self.bodyless_end() || self.body());
        self.finish_declaration(complete);
    }

    /// Whether the next token is the `;` that ends a top-level function
    /// without a body (decision 0033-core-library-and-prelude, §3): after its
    /// name, its parameter list or its return type; if so, it is added to the
    /// function. Semantic analysis reports every such function that is not an
    /// intrinsic declaration of `core` (`E0081`); in a class, a static
    /// function without a body stays a syntax error.
    fn bodyless_end(&mut self) -> bool {
        let at_end = self.at_bodyless_end();
        if at_end {
            self.bump();
        }
        at_end
    }

    /// Whether the next token is the `;` of a top-level function without a
    /// body (see [`Parser::bodyless_end`]), which ends its signature early.
    /// After an error in the header, a `;` is skipped as before, so that the
    /// body after it is still the function's.
    fn at_bodyless_end(&self) -> bool {
        self.header == Header::Function
            && self.level == Level::Top
            && !self.header_reported
            && self.peek_kind() == Some(SyntaxKind::Semicolon)
    }

    /// Parses an extern declaration (decision 0017, §3); the next token is
    /// its `unsafe` keyword, or its `extern` keyword if `unsafe` is
    /// missing, or in a class an access keyword before them.
    ///
    /// A missing `unsafe` is reported on `extern` (`E0052`), and the
    /// declaration is parsed as if it were present. An ABI name after
    /// `extern` is not supported yet: from its `"` up to the next `"` it is
    /// skipped into an error node. A `{` where an item of the header is
    /// expected is reported, and the braces and their contents are skipped
    /// as one unit; the declaration ends there.
    fn extern_decl(&mut self) {
        self.start_node(SyntaxKind::ExternDecl);
        self.bump_modifiers();
        self.header = Header::Extern;
        self.header_reported = false;
        if self.peek_kind() == Some(SyntaxKind::UnsafeKw) {
            self.bump();
            self.misplaced_export();
            match self.expect(Item::Extern) {
                Expected::Found => self.bump(),
                Expected::Missing => {}
                Expected::Stop => {
                    self.finish_declaration(false);
                    return;
                }
            }
        } else if let Some(keyword) = self.peek() {
            self.report_missing_unsafe(keyword);
            self.bump();
        }
        if self
            .peek()
            .is_some_and(|token| is_punct(self.lexed, token, "\""))
        {
            self.abi_name();
        }
        let complete = match self.expect(Item::Function) {
            Expected::Found => {
                self.bump();
                true
            }
            Expected::Missing => true,
            Expected::Stop => false,
        };
        let complete = complete
            && self.signature()
            && match self.expect(Item::Semicolon) {
                Expected::Found => {
                    self.bump();
                    true
                }
                // No item follows `;`, so it cannot be missing in favor of one.
                Expected::Missing => true,
                Expected::Stop => false,
            };
        self.finish_declaration(complete);
    }

    /// Reports an `export` keyword that is the next token, after `unsafe`
    /// (decision 0025, §8: `export` comes first), as the first problem of
    /// the header (``expected `extern`, found `export` ``, `E0021`) and adds
    /// it to the declaration, which is parsed as if it were written first.
    fn misplaced_export(&mut self) {
        let Some(export) = self
            .peek()
            .filter(|token| token.kind() == SyntaxKind::ExportKw)
        else {
            return;
        };
        if !std::mem::replace(&mut self.header_reported, true) {
            let range = export.range();
            self.diagnostics.push(
                self.unexpected(Item::Extern.description(), Some(export), range)
                    .with_help("write `export` first"),
            );
        }
        self.bump();
    }

    /// Reports `E0052` for the `extern` keyword `keyword`, which is not
    /// preceded by `unsafe`. The help names the function if its name follows
    /// `extern function`.
    fn report_missing_unsafe(&mut self, keyword: Token) {
        let following: Vec<Token> = self.non_trivia().skip(1).take(2).collect();
        let name = match (following.first().copied(), following.get(1).copied()) {
            (Some(function), Some(name))
                if function.kind() == SyntaxKind::FunctionKw
                    && name.kind() == SyntaxKind::Ident =>
            {
                self.lexed.token_text(name).to_owned()
            }
            _ => "…".to_owned(),
        };
        self.diagnostics.push(
            Diagnostic::error("extern functions must be declared `unsafe`")
                .with_code(codes::EXTERN_WITHOUT_UNSAFE)
                .with_primary_label_message(self.span(keyword.range()), "not marked `unsafe`")
                .with_help(format!("write `unsafe extern function {name}(…)`")),
        );
    }

    /// Reports the ABI name that starts with the `"` that is the next token
    /// (`E0023`, decision 0017, §3) and skips it into an error node: the
    /// `"` and the tokens up to and including the next `"`, but not beyond
    /// a `{`, `}`, `;` or the start of a declaration. Counts as the first
    /// problem of the header.
    fn abi_name(&mut self) {
        let Some(quote) = self.peek() else { return };
        if !std::mem::replace(&mut self.header_reported, true) {
            self.diagnostics.push(
                codes::not_supported_yet(
                    "ABI names are not supported yet",
                    self.span(quote.range()),
                )
                .with_help("extern functions use the C ABI"),
            );
        }
        self.start_node(SyntaxKind::ErrorNode);
        self.bump();
        while let Some(token) = self.peek() {
            let kind = token.kind();
            if self.is_sync(token)
                || matches!(
                    kind,
                    SyntaxKind::LBrace | SyntaxKind::RBrace | SyntaxKind::Semicolon
                )
            {
                break;
            }
            let closes = is_punct(self.lexed, token, "\"");
            self.bump_unit();
            if closes {
                break;
            }
        }
        self.finish_node();
    }

    /// Finishes a declaration. If it ended early (`complete` is `false`) at
    /// a `}` among the declarations of a file, the `}` becomes an error node
    /// of the declaration, so that the parser resynchronizes after it; in a
    /// class, the `}` closes the class.
    fn finish_declaration(&mut self, complete: bool) {
        if !complete && self.level == Level::Top && self.peek_kind() == Some(SyntaxKind::RBrace) {
            self.start_node(SyntaxKind::ErrorNode);
            self.bump();
            self.finish_node();
        }
        self.finish_node();
    }

    /// Parses a class declaration (decision 0020, §1), `class_decl =
    /// "class" , IDENT , class_body ;`; the next token is its `class`
    /// keyword.
    ///
    /// The header follows the recovery of a function header: a missing name
    /// before `{` is reported as ``expected a class name, found `{` ``, and
    /// the body is parsed as if the name were present.
    fn class_decl(&mut self) {
        self.start_node(SyntaxKind::Class);
        self.header = Header::Class;
        self.header_reported = false;
        self.bump_modifiers();
        self.bump();
        match self.expect(Item::ClassName) {
            Expected::Found => self.bump_name(),
            Expected::Missing => {}
            Expected::Stop => {
                self.finish_declaration(false);
                return;
            }
        }
        // `class Name;` is `class Name {}` (decision
        // 0033-core-library-and-prelude, §3).
        if self.peek_kind() == Some(SyntaxKind::Semicolon) {
            self.bump();
            self.finish_node();
            return;
        }
        match self.expect(Item::LBrace) {
            Expected::Found => self.class_body(),
            // No item follows `{`, so it cannot be missing in favor of one.
            Expected::Missing => {}
            Expected::Stop => {
                self.finish_declaration(false);
                return;
            }
        }
        self.finish_node();
    }

    /// Parses the body of a declared class; the next token is its `{`
    /// (decision 0020, §2).
    ///
    /// The body runs to the `}` that matches the `{`, with braces and
    /// token-sequence literals matched by kind (decision 0016, §1); between
    /// them, every member is parsed by [`Parser::member`]. If the `{` is not
    /// closed, it is reported, and the class ends before the next `class`
    /// keyword at its member level or at the end of the file.
    fn class_body(&mut self) {
        self.start_node(SyntaxKind::ClassBody);
        let open = self.peek();
        let closed = self
            .next_index()
            .is_some_and(|index| self.brace_end(index).is_some());
        self.bump();
        let outer = std::mem::replace(&mut self.level, Level::Class { anonymous: false });
        let mut closed_here = false;
        while let Some(token) = self.peek() {
            let kind = token.kind();
            if kind == SyntaxKind::RBrace {
                self.bump();
                closed_here = true;
                break;
            } else if kind == SyntaxKind::TokensClose {
                // A `` }` `` without an open literal closes a `{` like a `}`
                // (decision 0016, §1).
                self.diagnostics
                    .push(stray_closer(self.span(token.range())));
                self.bump();
                closed_here = true;
                break;
            } else if !closed && self.at_class_keyword() {
                break;
            }
            self.member();
        }
        self.level = outer;
        if let (false, Some(open)) = (closed_here, open) {
            self.diagnostics
                .push(unclosed_class(self.span(open.range())));
        }
        self.finish_node();
    }

    /// The end of the class whose `{` has the token index `open` (decision
    /// 0020, §2): `Ok` with the index after the delimiter that closes it,
    /// or, if it is not closed, `Err` with the index of the `class` keyword
    /// that starts a member at its member level, or `None` for the end of
    /// the text.
    ///
    /// The members of an unclosed class are parsed by a separate parser,
    /// whose tree and diagnostics are dropped, so that a `class` in a type
    /// position does not end the class. Beyond the depth limit of
    /// expressions, which the expression stage reports, an unclosed class
    /// extends to the end of the text.
    fn class_end(&self, open: usize) -> Result<usize, Option<usize>> {
        if let Some(close) = self.brace_end(open) {
            return Ok(close + 1);
        }
        if self.depth >= MAX_EXPRESSION_DEPTH {
            return Err(None);
        }
        let mut members = Parser {
            file: self.file,
            offset: self.offset,
            lexed: self.lexed,
            position: open + 1,
            builder: GreenNodeBuilder::new(),
            diagnostics: Vec::new(),
            previous_end: TextSize::new(0),
            after_type: None,
            header: Header::Function,
            header_reported: false,
            parameters_reported: false,
            level: Level::Class { anonymous: true },
            depth: self.depth + 1,
            splices: self.splices,
            tokens: self.tokens,
            section: Section::Imports,
            first_init: None,
            checkpoint: None,
            first_item: None,
            first_prelude: None,
        };
        members.start_node(SyntaxKind::ClassBody);
        Err(members.unclosed_members())
    }

    /// Parses the members of an unclosed class up to the next `class`
    /// keyword that starts a member, and returns its index, or `None` if
    /// the text ends first. A closing delimiter ends the members as well,
    /// although it cannot follow the members of an unclosed class.
    fn unclosed_members(&mut self) -> Option<usize> {
        while let Some(token) = self.peek() {
            if matches!(token.kind(), SyntaxKind::RBrace | SyntaxKind::TokensClose)
                || self.at_class_keyword()
            {
                return self.next_index();
            }
            self.member();
        }
        None
    }

    /// Whether the next token is a `class` keyword, or an `export` followed
    /// by one, which ends an unclosed class (decision 0020, §2; owner,
    /// #386).
    fn at_class_keyword(&self) -> bool {
        let mut tokens = self.non_trivia_after_attributes();
        match tokens.next().map(Token::kind) {
            Some(SyntaxKind::ClassKw) => true,
            Some(SyntaxKind::ExportKw) => {
                tokens.next().map(Token::kind) == Some(SyntaxKind::ClassKw)
            }
            _ => false,
        }
    }

    /// Adds the anonymous class whose `{` is the next token, with the index
    /// `index`, to the open node, up to its end (see
    /// [`Parser::class_end`]). An unclosed class is reported (`E0022`), and
    /// it is the first problem of the header and of the parameter list:
    /// the declaration ends where the class ends.
    fn bump_class_braces(&mut self, open: Token, index: usize) {
        match self.class_end(index) {
            Ok(end) => self.bump_before(Some(end)),
            Err(stop) => {
                self.bump_before(stop);
                self.report_unclosed_class(open);
            }
        }
    }

    /// Reports the unclosed `{` of an anonymous class (decision 0020, §2)
    /// and suppresses the further problems of the header and the parameter
    /// list.
    fn report_unclosed_class(&mut self, open: Token) {
        self.diagnostics
            .push(unclosed_class(self.span(open.range())));
        self.header_reported = true;
        self.parameters_reported = true;
    }

    /// Parses a member of a class (decision 0020, §2–§3): a field, a static
    /// function or a compile-time block, or reports a member that is not
    /// supported yet or a token that cannot start a member.
    ///
    /// Access keywords before a member are reported once, on the first one
    /// (`E0023`), and the member is parsed as if they were absent; they
    /// stay its first tokens. A member that starts with attributes, before
    /// or between its modifiers, is parsed by [`Parser::attributed_member`]
    /// (decision 0036, §3, §4).
    fn member(&mut self) {
        if self.attributes_before_member() {
            self.attributed_member();
            return;
        }
        let modifiers: Vec<Token> = self
            .non_trivia()
            .take_while(|token| is_modifier(token.kind()))
            .collect();
        if let [Some(first), _] = self.after_modifiers()
            && let Some(shape) = self.member_shape(first)
        {
            // Decision 0032, §5: only the position is reported.
            self.misplaced_declaration(shape);
            return;
        }
        self.report_modifiers(&modifiers);
        let [first, second] = self.after_modifiers();
        self.member_after_modifiers(first, second);
    }

    /// Reports the modifiers `modifiers` of a member: an `export`, which a
    /// member cannot have (`E0023`, decision 0025, §8), and the first access
    /// keyword (`E0023`, decision 0020, §2).
    fn report_modifiers(&mut self, modifiers: &[Token]) {
        if let Some(export) = modifiers
            .iter()
            .find(|token| token.kind() == SyntaxKind::ExportKw)
        {
            // Decision 0025, §8.
            self.diagnostics.push(codes::not_supported_yet(
                "class members cannot be exported",
                self.span(export.range()),
            ));
        }
        if let Some(&first) = modifiers
            .iter()
            .find(|token| is_access_keyword(token.kind()))
        {
            self.diagnostics.push(
                codes::not_supported_yet(
                    "access modifiers are not supported yet",
                    self.span(first.range()),
                )
                .with_help(format!(
                    "members are private by default once classes have instances; remove {}",
                    self.describe(Some(first))
                )),
            );
        }
    }

    /// Parses a member whose first token after the modifiers is `first`,
    /// followed by `second` (see [`Parser::member`]).
    fn member_after_modifiers(&mut self, first: Option<Token>, second: Option<Token>) {
        let second = second.map(Token::kind);
        match first.map(Token::kind) {
            Some(SyntaxKind::FunctionKw) => self.function(),
            Some(SyntaxKind::UnsafeKw) if second == Some(SyntaxKind::FunctionKw) => {
                self.function();
            }
            Some(SyntaxKind::UnsafeKw | SyntaxKind::ExternKw) => {
                if let Some(keyword) = first {
                    self.diagnostics.push(
                        codes::not_supported_yet(
                            "extern declarations in classes are not supported yet",
                            self.span(keyword.range()),
                        )
                        .with_help("declare it among the declarations of the file"),
                    );
                }
                self.extern_decl();
            }
            Some(SyntaxKind::ComptimeKw) => self.comptime_block(),
            Some(SyntaxKind::ClassKw) => self.nested_class(),
            Some(SyntaxKind::ImportKw | SyntaxKind::InitKw) => self.stray_member(true),
            Some(SyntaxKind::Ident)
                if let Some(shape) = first
                    .and_then(|token| self.shape_of(token))
                    .filter(|shape| shape.plural().is_some()) =>
            {
                self.misplaced_declaration(shape);
            }
            Some(SyntaxKind::Ident) => self.field(),
            Some(SyntaxKind::SpliceOpen) if self.splices => self.field(),
            _ => self.stray_member(false),
        }
    }

    /// Reports a nested class (`E0023`, decision 0020, §2) and skips it
    /// into an error node: the access keywords before it, `class`, its name
    /// and its body as one unit.
    fn nested_class(&mut self) {
        self.start_node(SyntaxKind::ErrorNode);
        self.bump_modifiers();
        if let Some(keyword) = self.peek() {
            self.diagnostics.push(codes::not_supported_yet(
                "nested classes are not supported yet",
                self.span(keyword.range()),
            ));
        }
        self.bump();
        if self.peek_kind() == Some(SyntaxKind::Ident) {
            self.bump();
        }
        match self.peek_kind() {
            Some(SyntaxKind::LBrace) => {
                self.bump_braces();
            }
            // `class Name;` (decision 0033-core-library-and-prelude, §3).
            Some(SyntaxKind::Semicolon) => self.bump(),
            _ => {}
        }
        self.finish_node();
    }

    /// Parses a field, `field = IDENT , ":" , type_expr , ";" ;`
    /// (decision 0020, §3); the next token is its name, or an access
    /// keyword before it.
    ///
    /// Only the first problem of a field is reported. After it, the tokens
    /// up to the next `;` (which ends the field), member keyword or `}` are
    /// skipped into an error node, except that a missing `;` before a name
    /// followed by `:` ends the field without skipping anything.
    fn field(&mut self) {
        self.start_node(SyntaxKind::Field);
        self.bump_modifiers();
        self.header_reported = false;
        self.bump_name();
        let colon = self.peek();
        if colon.is_some_and(|token| is_punct(self.lexed, token, ":")) {
            self.bump();
        } else {
            let help = self.split_help(':', colon);
            self.report_expected(Flag::Header, "`:`", colon, help.as_deref());
            if !self.at_type() {
                self.skip_member_rest(true);
                self.finish_node();
                return;
            }
        }
        if self.at_type() {
            self.type_position(Flag::Header);
        } else {
            let found = self.peek();
            let help = found
                .filter(|token| token.kind() == SyntaxKind::UnitKw)
                .map(|_| UNIT_TYPE_HELP);
            self.report_expected(Flag::Header, TYPE_NAME, found, help);
            self.skip_member_rest(true);
            self.finish_node();
            return;
        }
        let found = self.peek();
        match found.map(Token::kind) {
            Some(SyntaxKind::Semicolon) => self.bump(),
            Some(SyntaxKind::Ident | SyntaxKind::SpliceOpen) if self.starts_field(found) => {
                // The next field follows: only the `;` is missing. The label is empty and
                // directly after the field, so that it does not lie on the next field.
                self.report_expected_at(
                    Flag::Header,
                    "`;`",
                    found,
                    None,
                    TextRange::empty(self.previous_end),
                );
            }
            _ => {
                let help = found.filter(|token| is_punct(self.lexed, *token, "=")).map(
                    |_| "fields have no initializers; values are given when an object is built",
                );
                self.report_expected(Flag::Header, "`;`", found, help);
                self.skip_member_rest(true);
            }
        }
        self.finish_node();
    }

    /// Wraps a token that cannot start a member, and the tokens after it up
    /// to the next `;` (which is included), member keyword or `}`, in an
    /// error node, together with the access keywords before them, and
    /// reports it (decision 0020, §2). Braces and literals are skipped as
    /// units. With `force`, the first token is skipped even if it is a `}`.
    fn stray_member(&mut self, force: bool) {
        self.start_node(SyntaxKind::ErrorNode);
        self.bump_modifiers();
        let first = self.peek();
        if let Some(first) = first
            && (force || !self.ends_member(first))
        {
            let kind = first.kind();
            self.bump_member_unit();
            if kind == SyntaxKind::InitKw && self.peek_kind() == Some(SyntaxKind::LBrace) {
                // An initialization in a class ends with its block (decision 0026, §1).
                self.bump_braces();
            } else if kind != SyntaxKind::Semicolon {
                self.skip_member_rest(false);
            }
            if kind != SyntaxKind::Error {
                let span = self.span(first.range());
                let bound = (kind == SyntaxKind::BoundName).then(|| {
                    // A bound name where a field's name is declared
                    // (decision 0035, §6).
                    self.unexpected("a name", Some(first), first.range())
                });
                let diagnostic = bound
                    .or_else(|| self.misplaced(Some(first), span))
                    .unwrap_or_else(|| {
                        Diagnostic::error(format!(
                            "expected a member, found {}",
                            self.describe(Some(first))
                        ))
                        .with_code(codes::UNEXPECTED_TOKEN)
                        .with_primary_label_message(span, "expected a member")
                        .with_help(if self.blocks() {
                            "a member is a field `name: Type;`, a `function` or a `comptime { … }` \
                             block, optionally after attributes `[[…]]`"
                        } else {
                            "a member is a field `name: Type;` or a `function`, optionally after \
                             attributes `[[…]]`"
                        })
                    });
                self.diagnostics.push(diagnostic);
            }
        }
        self.finish_node();
    }

    /// Skips the rest of an erroneous member (decision 0020, §2): the tokens
    /// up to the next `;`, member keyword or `}` go into an error node, each
    /// brace pair and literal as one unit; a `;` is added after them as the
    /// end of the member. Without `node`, the tokens are added to the open
    /// node instead.
    fn skip_member_rest(&mut self, node: bool) {
        let skipped = self
            .peek()
            .is_some_and(|token| token.kind() != SyntaxKind::Semicolon && !self.ends_member(token));
        if skipped {
            if node {
                self.start_node(SyntaxKind::ErrorNode);
            }
            while self.peek().is_some_and(|token| {
                token.kind() != SyntaxKind::Semicolon && !self.ends_member(token)
            }) {
                self.bump_member_unit();
            }
            if node {
                self.finish_node();
            }
        }
        if self.peek_kind() == Some(SyntaxKind::Semicolon) {
            self.bump();
        }
    }

    /// Whether a token of `kind` ends the tokens of an erroneous member
    /// other than a `;`: a member keyword, a `}` or a `` }` `` (decision
    /// 0020, §2).
    fn ends_member(&self, token: Token) -> bool {
        self.is_sync(token) || matches!(token.kind(), SyntaxKind::RBrace | SyntaxKind::TokensClose)
    }

    /// Adds the next token to the open node, a `{` with the tokens up to the
    /// delimiter that closes it and a token-sequence literal as one unit.
    fn bump_member_unit(&mut self) {
        if self.peek_kind() == Some(SyntaxKind::LBrace) {
            self.bump_braces();
        } else {
            self.bump_unit();
        }
    }

    /// The first two non-trivia tokens after the modifiers (see
    /// [`is_modifier`]) at the current position.
    fn after_modifiers(&self) -> [Option<Token>; 2] {
        let mut tokens = self
            .non_trivia()
            .skip_while(|token| is_modifier(token.kind()));
        [tokens.next(), tokens.next()]
    }

    /// Adds the modifiers (see [`is_modifier`]) at the current position to
    /// the open node.
    fn bump_modifiers(&mut self) {
        while self.peek_kind().is_some_and(is_modifier) {
            self.bump();
        }
    }

    /// Parses the body of a function, the last item of its header. Returns
    /// `false` if the function ends early (see [`Expected::Stop`]).
    fn body(&mut self) -> bool {
        match self.expect(Item::LBrace) {
            Expected::Found => {
                self.block();
                true
            }
            // No item follows `{`, so it cannot be missing in favor of one.
            Expected::Missing => true,
            Expected::Stop => false,
        }
    }

    /// Parses the part of a declaration header from the name to the return
    /// type. Returns `false` if the declaration ends early (see
    /// [`Expected::Stop`]).
    fn signature(&mut self) -> bool {
        match self.expect(Item::Name) {
            Expected::Found => self.bump_name(),
            Expected::Missing => {}
            Expected::Stop => return false,
        }
        if self.at_bodyless_end() {
            return true;
        }

        match self.expect(Item::LParen) {
            Expected::Found => {
                self.start_node(SyntaxKind::ParameterList);
                self.bump();
                self.parameters();
                let outcome = self.expect(Item::RParen);
                if outcome == Expected::Found {
                    self.bump();
                }
                self.finish_node();
                if outcome == Expected::Stop {
                    return false;
                }
            }
            Expected::Missing => match self.expect(Item::RParen) {
                Expected::Found => {
                    self.start_node(SyntaxKind::ParameterList);
                    self.bump();
                    self.finish_node();
                }
                Expected::Missing => {}
                Expected::Stop => return false,
            },
            Expected::Stop => return false,
        }
        if self.at_bodyless_end() {
            return true;
        }

        match self.expect(Item::Arrow) {
            Expected::Found => {
                self.start_node(SyntaxKind::ReturnType);
                self.bump();
                let outcome = self.expect(Item::TypeName);
                if outcome == Expected::Found {
                    self.type_position(Flag::Header);
                }
                self.finish_node();
                outcome != Expected::Stop
            }
            Expected::Missing => match self.expect(Item::TypeName) {
                Expected::Found => {
                    self.start_node(SyntaxKind::ReturnType);
                    self.type_position(Flag::Header);
                    self.finish_node();
                    true
                }
                Expected::Missing => true,
                Expected::Stop => false,
            },
            Expected::Stop => false,
        }
    }

    /// Parses the parameters between `(` and `)` (decision 0017, §2):
    /// `[ parameter , { "," , parameter } , [ "," ] ]`.
    ///
    /// If no `)` follows the `(` before a token that ends the list early
    /// (see [`Parser::scan_parens`]), the tokens need not be parameters:
    /// they are skipped into an error node without a diagnostic, and the
    /// missing `)` is reported instead. Otherwise an erroneous parameter is
    /// reported and skipped up to the next `,` or `)` outside parentheses,
    /// as an erroneous argument is. A token-sequence literal is skipped as
    /// one unit.
    fn parameters(&mut self) {
        self.parameters_reported = false;
        let semicolon_ends = self.header == Header::Extern;
        let scan = self.next_index().map_or(Err(Unclosed::At(None)), |index| {
            self.scan_parens(index, semicolon_ends)
        });
        // An unclosed anonymous class in a parameter ends the list where the
        // class ends (decision 0020, §2).
        let limit = match scan {
            Ok(_) => None,
            Err(Unclosed::At(stop)) => {
                if self.next_index().is_some_and(|index| Some(index) != stop) {
                    self.start_node(SyntaxKind::ErrorNode);
                    self.bump_before(stop);
                    self.finish_node();
                }
                return;
            }
            Err(Unclosed::Class { end, .. }) => end,
        };
        let before_limit =
            |parser: &Self| limit.is_none_or(|limit| parser.next_index() < Some(limit));
        while let Some(token) = self.peek()
            && before_limit(self)
        {
            let kind = token.kind();
            if kind == SyntaxKind::RParen {
                return;
            }
            if kind == SyntaxKind::Ident {
                self.parameter();
                if !before_limit(self) {
                    return;
                }
                let next = self.peek();
                let next_kind = next.map(Token::kind);
                if next_kind == Some(SyntaxKind::RParen) {
                    return;
                }
                if next_kind != Some(SyntaxKind::Comma) {
                    self.parameter_error(ParamItem::Separator, next);
                    self.skip_parameter();
                }
            } else {
                self.parameter_error(ParamItem::Parameter, Some(token));
                self.skip_parameter();
            }
            if self.peek_kind() == Some(SyntaxKind::Comma) {
                self.bump();
            }
        }
    }

    /// Parses a parameter, `parameter = IDENT , ":" , type_expr ;`; the next
    /// token is its name. If the `:` is missing and a type follows, the type
    /// is parsed; any other problem ends the parameter before the
    /// unexpected token.
    fn parameter(&mut self) {
        self.start_node(SyntaxKind::Parameter);
        self.bump();
        let colon = self.peek();
        if colon.is_some_and(|token| is_punct(self.lexed, token, ":")) {
            self.bump();
        } else {
            self.parameter_error(ParamItem::Colon, colon);
            if !self.at_type() {
                self.finish_node();
                return;
            }
        }
        if self.at_type() {
            self.type_position(Flag::Parameters);
        } else {
            let found = self.peek();
            self.parameter_error(ParamItem::TypeName, found);
        }
        self.finish_node();
    }

    /// Reports that `item` was expected in a parameter list where `found`
    /// was found, unless a problem of the parameter list was already
    /// reported. Characters that the lexer reported are not reported again,
    /// but they suppress the list's further diagnostics.
    fn parameter_error(&mut self, item: ParamItem, found: Option<Token>) {
        let Some(token) = found else { return };
        if std::mem::replace(&mut self.parameters_reported, true)
            || token.kind() == SyntaxKind::Error
        {
            return;
        }
        // A bound name where a parameter is declared (decision 0035, §6).
        let expected = if item == ParamItem::Parameter && token.kind() == SyntaxKind::BoundName {
            "a name"
        } else {
            item.description()
        };
        let mut diagnostic = self.unexpected(expected, found, token.range());
        if item == ParamItem::TypeName && token.kind() == SyntaxKind::UnitKw {
            // Decision 0013, §7: the type of `unit` is `Unit`.
            diagnostic = diagnostic.with_help(UNIT_TYPE_HELP);
        } else if item == ParamItem::Colon
            && let Some(help) = self.split_help(':', found)
        {
            // Decision 0032, §2: the `:` is matched by its text.
            diagnostic = diagnostic.with_help(help);
        }
        self.diagnostics.push(diagnostic);
    }

    /// Skips the tokens of an erroneous parameter into an error node: the
    /// tokens up to the next `,` or `)` outside parentheses, each brace pair
    /// and literal as one unit. The parameter list is known to be closed
    /// (see [`Parser::scan_parens`]).
    fn skip_parameter(&mut self) {
        let ends = |kind: SyntaxKind| matches!(kind, SyntaxKind::Comma | SyntaxKind::RParen);
        if self.peek_kind().is_none_or(ends) {
            return;
        }
        self.start_node(SyntaxKind::ErrorNode);
        let mut parens = 0_usize;
        while let Some(kind) = self.peek_kind() {
            if parens == 0 && ends(kind) {
                break;
            }
            if matches!(kind, SyntaxKind::LParen | SyntaxKind::SpliceOpen) {
                parens += 1;
            } else if kind == SyntaxKind::RParen {
                parens = parens.saturating_sub(1);
            }
            self.bump_member_unit();
        }
        self.finish_node();
    }

    /// Whether the next tokens start a type (decision 0020, §7): a name, or
    /// `class` followed by `{`, or in the parse mode with splices a splice.
    fn at_type(&self) -> bool {
        self.peek_kind().map(|kind| self.item_kind(kind)) == Some(SyntaxKind::Ident)
            || self.other_type_start()
    }

    /// Whether the next tokens start a type that is not a name or a splice:
    /// an anonymous class, a bound name in injected tokens (decision 0035,
    /// §6) or, in the parse mode with splices, a marked path (§8).
    fn other_type_start(&self) -> bool {
        self.at_anonymous_class()
            || matches!(
                self.peek_kind(),
                Some(SyntaxKind::BoundName | SyntaxKind::GroupOpen)
            )
            || self.at_marked_path()
    }

    /// The index of the [`SyntaxKind::GroupClose`] that closes the invisible
    /// group whose [`SyntaxKind::GroupOpen`] has the index `open` (decision
    /// 0034, §3), or `None` if the tokens end first. Groups are created by
    /// the compiler, so they are balanced.
    fn group_end(&self, open: usize) -> Option<usize> {
        let tokens = self.lexed.tokens();
        let mut depth = 0_usize;
        let mut index = open;
        while let Some(token) = tokens.get(index) {
            if token.kind() == SyntaxKind::GroupOpen {
                depth += 1;
            } else if token.kind() == SyntaxKind::GroupClose {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return Some(index);
                }
            }
            index += 1;
        }
        None
    }

    /// Whether the next tokens are, in the parse mode with splices, a
    /// marked path: `#` directly followed by a name (decision 0035, §8).
    fn at_marked_path(&self) -> bool {
        self.splices
            && self
                .peek()
                .is_some_and(|token| is_punct(self.lexed, token, MARKER))
            && self
                .next_index()
                .and_then(|index| self.lexed.tokens().get(index + 1))
                .is_some_and(|token| token.kind() == SyntaxKind::Ident)
    }

    /// Whether the next tokens are `class` followed by `{`, which starts an
    /// anonymous class.
    fn at_anonymous_class(&self) -> bool {
        self.peek_kind() == Some(SyntaxKind::ClassKw)
            && self.peek_second().map(Token::kind) == Some(SyntaxKind::LBrace)
    }

    /// Parses a type position (decision 0020, Grammar, "Structural stage");
    /// the next tokens start a type (see [`Parser::at_type`]).
    ///
    /// A single name is a [`SyntaxKind::TypeName`]. Anything else is a
    /// [`SyntaxKind::TypeExpr`] with the unresolved tokens of the type
    /// position, which the expression stage parses: `class` and its braces
    /// as one unit, or a name followed by any number of argument lists up to
    /// the `)` that matches their `(` and `::` suffixes with a name. An
    /// argument list without its `)` before a `{`, `}`, `;` or a
    /// synchronization point (see [`Parser::scan_parens`]), and a `::`
    /// without a name, end the type position and are reported as a problem
    /// of `flag`.
    fn type_position(&mut self, flag: Flag) {
        if self.peek_kind() == Some(SyntaxKind::ClassKw) {
            self.start_node(SyntaxKind::TypeExpr);
            self.bump();
            if let Some((open, index)) = self.peek().zip(self.next_index()) {
                self.bump_class_braces(open, index);
            }
            self.finish_node();
            return;
        }
        if self.peek_kind() == Some(SyntaxKind::GroupOpen) {
            // An invisible group (decision 0034, §3): the expression stage
            // checks that it holds one name or one path.
            self.start_node(SyntaxKind::TypeExpr);
            match self.next_index().and_then(|index| self.group_end(index)) {
                Some(close) => self.bump_through(close),
                None => self.bump_before(None),
            }
            self.type_suffixes(flag);
            self.finish_node();
            self.after_type = self.peek().map(|token| token.range().start());
            return;
        }
        let splice = self.peek_kind() == Some(SyntaxKind::SpliceOpen);
        let marked = self.at_marked_path();
        let after = if marked {
            self.non_trivia().nth(2)
        } else {
            self.peek_second()
        };
        let suffix = matches!(
            after.map(Token::kind),
            Some(SyntaxKind::LParen | SyntaxKind::ColonColon)
        );
        self.start_node(if suffix || splice || marked {
            SyntaxKind::TypeExpr
        } else {
            SyntaxKind::TypeName
        });
        if splice {
            // In the parse mode with splices; the expression stage parses
            // the splice as an atom of the type position.
            self.bump_splice();
        } else if marked {
            // In the parse mode with splices; the expression stage parses
            // the `#` and the name as an atom of the type position.
            self.bump();
            self.bump();
        } else {
            self.bump();
        }
        // Without a suffix, the next token is neither `(` nor `::`.
        self.type_suffixes(flag);
        self.finish_node();
        self.after_type = self.peek().map(|token| token.range().start());
    }

    /// Parses the argument lists and `::` suffixes of a type position
    /// after its first part (see [`Parser::type_position`]).
    fn type_suffixes(&mut self, flag: Flag) {
        loop {
            let kind = self.peek_kind();
            if kind == Some(SyntaxKind::LParen) {
                let scan = self.next_index().map_or(Err(Unclosed::At(None)), |index| {
                    self.scan_parens(index + 1, true)
                });
                match scan {
                    Ok(close) => self.bump_through(close),
                    Err(Unclosed::At(stop)) => {
                        self.bump_before(stop);
                        let found = stop.and_then(|index| self.lexed.tokens().get(index));
                        self.report_expected(flag, "`)`", found.copied(), None);
                        break;
                    }
                    Err(Unclosed::Class { open, end }) => {
                        // The unclosed class is the first problem; the
                        // argument group ends where the class ends.
                        self.bump_before(end);
                        if let Some(open) = self.lexed.tokens().get(open) {
                            self.report_unclosed_class(*open);
                        }
                        break;
                    }
                }
            } else if kind == Some(SyntaxKind::ColonColon) {
                self.bump();
                if self.peek_kind() == Some(SyntaxKind::Ident) {
                    self.bump();
                } else {
                    let found = self.peek();
                    self.report_expected(flag, "a name", found, None);
                    break;
                }
            } else {
                break;
            }
        }
    }

    /// Searches the `)` that closes an open `(`, starting at the token index
    /// `from` after it. Returns its index, or the index of the token that
    /// ends the search first (`None` for the end of the text): a `{`, a `}`,
    /// a synchronization point or, with `semicolon_ends`, a `;`.
    ///
    /// `(` and `$(` open nested parentheses. A token-sequence literal is
    /// skipped as one unit, and so are the braces after `class` and
    /// `unsafe`, which belong to an anonymous class or an unsafe block in an
    /// argument; a `comptime` that is not followed by `{` belongs to an
    /// argument as well (decision 0020, §7).
    fn scan_parens(&self, from: usize, semicolon_ends: bool) -> Result<usize, Unclosed> {
        let tokens = self.lexed.tokens();
        let mut depth = 0_usize;
        let mut index = from;
        while let Some(token) = tokens.get(index) {
            let kind = token.kind();
            let next = self.next_index_from(index + 1);
            let next_kind = next
                .and_then(|next| tokens.get(next))
                .map(|token| token.kind());
            let brace_unit = matches!(kind, SyntaxKind::ClassKw | SyntaxKind::UnsafeKw)
                && next_kind == Some(SyntaxKind::LBrace);
            if kind == SyntaxKind::TokensOpen {
                index = self.literal_end(index);
                continue;
            } else if kind == SyntaxKind::GroupOpen {
                // An invisible group is one unit (decision 0034, §3).
                index = self
                    .group_end(index)
                    .map_or(tokens.len(), |close| close + 1);
                continue;
            } else if brace_unit && let Some(open) = next {
                match self.brace_end(open) {
                    Some(close) => {
                        index = close + 1;
                        continue;
                    }
                    None if kind == SyntaxKind::ClassKw => {
                        let end = self.class_end(open).err().flatten();
                        return Err(Unclosed::Class { open, end });
                    }
                    None => return Err(Unclosed::At(Some(index))),
                }
            } else if matches!(kind, SyntaxKind::LParen | SyntaxKind::SpliceOpen) {
                depth += 1;
            } else if kind == SyntaxKind::RParen {
                if depth == 0 {
                    return Ok(index);
                }
                depth -= 1;
            } else if kind == SyntaxKind::ComptimeKw && next_kind != Some(SyntaxKind::LBrace) {
                // A `comptime` operand continues the group.
            } else if matches!(kind, SyntaxKind::LBrace | SyntaxKind::RBrace)
                || (kind == SyntaxKind::Semicolon && semicolon_ends)
                || self.is_sync(*token)
            {
                return Err(Unclosed::At(Some(index)));
            }
            index += 1;
        }
        Err(Unclosed::At(None))
    }

    /// The index of the token after the token-sequence literal whose
    /// `` `{ `` has the index `open`, counted as [`Parser::bump_unit`]
    /// counts it, or the number of tokens if it is not closed.
    fn literal_end(&self, open: usize) -> usize {
        let tokens = self.lexed.tokens();
        let mut depth = 0_usize;
        let mut index = open;
        while let Some(token) = tokens.get(index) {
            if token.kind() == SyntaxKind::TokensOpen {
                depth += 1;
            } else if token.kind() == SyntaxKind::TokensClose {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return index + 1;
                }
            }
            index += 1;
        }
        tokens.len()
    }

    /// The index of the delimiter that closes the `{` with the token index
    /// `open`, with braces and literals matched by kind (decision 0016,
    /// §1), or `None` if the text ends first.
    fn brace_end(&self, open: usize) -> Option<usize> {
        let rest = self.lexed.tokens().get(open + 1..)?;
        match_group(rest.iter().map(|token| token.kind()))
            .end
            .map(|end| open + 1 + end)
    }

    /// Adds the `{` that is the next token and the tokens up to the
    /// delimiter that closes it to the open node, or up to the last
    /// non-trivia token of the text if it is not closed. Returns whether it
    /// is closed.
    fn bump_braces(&mut self) -> bool {
        let close = self.next_index().and_then(|open| self.brace_end(open));
        match close {
            Some(close) => self.bump_through(close),
            None => self.bump_before(None),
        }
        close.is_some()
    }

    /// The index of the next non-trivia token.
    fn next_index(&self) -> Option<usize> {
        self.next_index_from(self.position)
    }

    /// The index of the first non-trivia token at or after `from`.
    fn next_index_from(&self, from: usize) -> Option<usize> {
        self.lexed
            .tokens()
            .get(from..)?
            .iter()
            .position(|token| !token.kind().is_trivia())
            .map(|offset| from + offset)
    }

    /// Adds the tokens up to and including the one with the index `last`
    /// to the open node.
    fn bump_through(&mut self, last: usize) {
        while self.position <= last && self.peek().is_some() {
            self.bump();
        }
    }

    /// Adds the non-trivia tokens before the one with the index `stop`
    /// (with the trivia between them) to the open node, or all of them for
    /// `None`; the trivia after the last one stays pending.
    fn bump_before(&mut self, stop: Option<usize>) {
        while self
            .next_index()
            .is_some_and(|index| stop.is_none_or(|stop| index < stop))
        {
            self.bump();
        }
    }

    /// Reports that `expected` was expected where `found` (`None` for the
    /// end of the text) was found, with the help `help`, as the first
    /// problem of `flag`; nothing is reported if one was reported already.
    /// Characters that the lexer reported are not reported again, but they
    /// count as the first problem.
    ///
    /// As for a header item, the primary label is on `found`, or empty and
    /// directly after the last token (see [`Parser::label_range`]).
    fn report_expected(
        &mut self,
        flag: Flag,
        expected: &str,
        found: Option<Token>,
        help: Option<&str>,
    ) {
        let range = self.label_range(found);
        self.report_expected_at(flag, expected, found, help, range);
    }

    /// Like [`Parser::report_expected`], with the primary label at `range`.
    fn report_expected_at(
        &mut self,
        flag: Flag,
        expected: &str,
        found: Option<Token>,
        help: Option<&str>,
        range: TextRange,
    ) {
        let reported = match flag {
            Flag::Header => &mut self.header_reported,
            Flag::Parameters => &mut self.parameters_reported,
        };
        if std::mem::replace(reported, true)
            || found.is_some_and(|token| token.kind() == SyntaxKind::Error)
        {
            return;
        }
        let mut diagnostic = self.unexpected(expected, found, range);
        if let Some(help) = help {
            diagnostic = diagnostic.with_help(help);
        }
        self.diagnostics.push(diagnostic);
    }

    /// The range of the primary label of a missing part that was expected
    /// where `found` (`None` for the end of the text) was found: the range
    /// of `found` if it belongs to the current declaration or member, or an
    /// empty range directly after the last token if the declaration or
    /// member ends before it (see [`Parser::ends_before`]).
    fn label_range(&self, found: Option<Token>) -> TextRange {
        match found {
            Some(token) if !self.ends_before(token) => token.range(),
            Some(_) | None => TextRange::empty(self.previous_end),
        }
    }

    /// Whether the current declaration or member ends before a token of
    /// `kind` that is found where a part of it is missing: a
    /// synchronization point or, among the members of a class, the `}` or
    /// `` }` `` that closes the class (owner, #339). The label of the
    /// missing part is then empty and lies directly after the declaration
    /// or member, so that the formatter keeps only that member verbatim
    /// (decision 0020, §12).
    fn ends_before(&self, token: Token) -> bool {
        self.is_sync(token)
            || (self.level != Level::Top
                && matches!(token.kind(), SyntaxKind::RBrace | SyntaxKind::TokensClose))
    }

    /// Whether `token` is a synchronization point of the structural parser:
    /// the start of a declaration (see [`starts_declaration`]), a `[`
    /// directly followed by `[` (decision 0036, §6) and, among the members of
    /// a class, an access keyword (decision 0020, §2).
    fn is_sync(&self, token: Token) -> bool {
        let kind = token.kind();
        starts_declaration(kind)
            || (self.level != Level::Top && is_access_keyword(kind))
            || self.starts_attribute(token)
            || self.shape_of(token).is_some()
    }

    /// Whether the next token is a synchronization point (see
    /// [`Parser::is_sync`]).
    fn at_sync(&self) -> bool {
        self.peek().is_some_and(|token| self.is_sync(token))
    }
    /// Parses a body of a function or a compile-time block; the next token
    /// is its `{`. The token group extends to the `}` that closes the body
    /// or to the end of the file. Braces and token-sequence literals are
    /// matched by kind (decision 0016, §1), and the delimiters that this
    /// leaves unclosed and the `` }` `` tokens without an open literal are
    /// reported.
    fn block(&mut self) {
        self.start_node(SyntaxKind::Block);
        let open = self.peek();
        self.bump();
        let rest = self.lexed.tokens().get(self.position..).unwrap_or_default();
        let mut matched = match_group(rest.iter().map(|token| token.kind()));
        // If the body is not closed because an anonymous class in it is not
        // closed, the body ends where the class ends (decision 0020, §2).
        let class = if matched.end.is_none() {
            self.unclosed_class_in(rest, &matched)
        } else {
            None
        };
        let mut group_end = matched.end.unwrap_or(rest.len());
        if let Some((_, end)) = class {
            group_end = rest
                .get(..end)
                .unwrap_or_default()
                .iter()
                .rposition(|token| !token.kind().is_trivia())
                .map_or(0, |last| last + 1);
            matched = match_group(
                rest.get(..group_end)
                    .unwrap_or_default()
                    .iter()
                    .map(|token| token.kind()),
            );
        }
        let group = rest.get(..group_end).unwrap_or_default();
        for (delimiter, index) in &matched.unclosed {
            if let Some(token) = rest.get(*index) {
                self.diagnostics
                    .push(unclosed(*delimiter, self.span(token.range())));
            }
        }
        for index in &matched.stray_closers {
            if let Some(token) = rest.get(*index) {
                self.diagnostics
                    .push(stray_closer(self.span(token.range())));
            }
        }
        // The group starts right after `{` and owns all trivia inside the
        // braces, so do not add pending trivia before starting it.
        self.builder.start_node(raw(SyntaxKind::TokenGroup));
        for &token in group {
            self.add_token(token);
        }
        self.builder.finish_node();
        if matched.end.is_some() {
            // The `}`, or a `` }` `` without an open literal, closes the body.
            self.bump();
        } else if let Some((open, _)) = class {
            self.diagnostics
                .push(unclosed_class(self.span(open.range())));
        } else if let Some(open) = open {
            self.diagnostics.push(
                Diagnostic::error("unclosed `{`")
                    .with_code(codes::UNCLOSED_DELIMITER)
                    .with_primary_label_message(self.span(open.range()), "this `{` is never closed")
                    .with_help("add a `}` that closes the body"),
            );
        }
        self.finish_node();
    }

    /// The first anonymous class among `rest`, the tokens after the `{` of
    /// an unclosed body with the delimiters `matched`, whose `{` is still
    /// open at the end of the text, outside token-sequence literals: its
    /// `{` and the index in `rest` where it ends (see
    /// [`Parser::class_end`]).
    fn unclosed_class_in(&self, rest: &[Token], matched: &GroupMatch) -> Option<(Token, usize)> {
        let mut index = 0;
        let mut previous = None;
        while let Some(&token) = rest.get(index) {
            let kind = token.kind();
            if let Some(literal) = matched.literal(index) {
                index = literal.end.max(index + 1);
                previous = None;
                continue;
            }
            if kind == SyntaxKind::LBrace
                && previous == Some(SyntaxKind::ClassKw)
                && matched.brace(index).is_none()
            {
                let end = match self.class_end(self.position + index) {
                    Ok(end) | Err(Some(end)) => end.saturating_sub(self.position),
                    Err(None) => rest.len(),
                };
                return Some((token, end));
            }
            if !kind.is_trivia() {
                previous = Some(kind);
            }
            index += 1;
        }
        None
    }

    /// Checks whether the next token is `item` of the current declaration
    /// header and recovers if it is not.
    ///
    /// If the next token is a later item of the header, `item` is missing.
    /// If it starts the next declaration, or it is a `}` or the end of the
    /// file, the declaration ends. In an extern declaration, a `{` ends it
    /// too, after the braces and their contents have been skipped into an
    /// error node as one unit. `Error` tokens, which the lexer reported, are
    /// skipped into an error node. Any other token is unexpected: it and the
    /// following tokens up to `item`, a later item or one of the tokens that
    /// end the declaration are skipped into an error node, a token-sequence
    /// literal as one unit. After skipping, the check is repeated. Only the
    /// first problem in a header is reported, and none after an `Error`
    /// token.
    fn expect(&mut self, item: Item) -> Expected {
        loop {
            let Some(token) = self.peek() else {
                self.header_error(item, None);
                return Expected::Stop;
            };
            let kind = self.item_kind(token.kind());
            let anonymous_class = self.other_type_start();
            if item.accepts(kind, anonymous_class) {
                return Expected::Found;
            }
            if kind == SyntaxKind::Error {
                // The lexer reported these characters. Skip them without a
                // diagnostic, but suppress follow-up diagnostics, since the
                // characters may have split a name or other token.
                self.header_reported = true;
                self.start_node(SyntaxKind::ErrorNode);
                while self.peek_kind() == Some(SyntaxKind::Error) {
                    self.bump();
                }
                self.finish_node();
                continue;
            }
            // In an extern declaration, `extern` and `function` are items as
            // well as the starts of declarations.
            if item.later_accepts(self.header, kind, anonymous_class) {
                self.header_error(item, Some(token));
                return Expected::Missing;
            }
            if self.is_sync(token) {
                self.header_error(item, Some(token));
                return Expected::Stop;
            }
            if self.header == Header::Extern && kind == SyntaxKind::LBrace {
                self.header_error(item, Some(token));
                self.skip_braces();
                return Expected::Stop;
            }
            self.header_error(item, Some(token));
            if kind == SyntaxKind::RBrace {
                return Expected::Stop;
            }
            self.start_node(SyntaxKind::ErrorNode);
            while let Some(next) = self.peek_kind().map(|kind| self.item_kind(kind)) {
                let anonymous_class = self.other_type_start();
                if self.at_sync()
                    || next == SyntaxKind::RBrace
                    || (self.header == Header::Extern && next == SyntaxKind::LBrace)
                    || item.accepts(next, anonymous_class)
                    || item.later_accepts(self.header, next, anonymous_class)
                {
                    break;
                }
                self.bump_unit();
            }
            self.finish_node();
        }
    }

    /// The kind of a token of `kind` as an item of a header: a splice, in
    /// the parse mode with splices, is a unit like a name (see
    /// [`parse_with_splices`]).
    fn item_kind(&self, kind: SyntaxKind) -> SyntaxKind {
        if self.splices && kind == SyntaxKind::SpliceOpen {
            SyntaxKind::Ident
        } else {
            kind
        }
    }

    /// Adds the next token, a name, to the open node; in the parse mode
    /// with splices, a splice there is added as a [`SyntaxKind::Splice`]
    /// node (see [`Parser::bump_splice`]).
    fn bump_name(&mut self) {
        if self.splices && self.peek_kind() == Some(SyntaxKind::SpliceOpen) {
            self.start_node(SyntaxKind::Splice);
            self.bump_splice();
            self.finish_node();
        } else {
            self.bump();
        }
    }

    /// Adds the splice whose `$(` is the next token to the open node: the
    /// tokens up to the `)` that matches it (see [`Parser::scan_parens`]).
    /// If it is not closed before a `{`, a `}`, a `;` or a synchronization
    /// point, its tokens end before that token; the expression stage
    /// reports the unclosed splice.
    fn bump_splice(&mut self) {
        let Some(index) = self.next_index() else {
            return;
        };
        match self.scan_parens(index + 1, true) {
            Ok(close) => self.bump_through(close),
            Err(Unclosed::At(stop) | Unclosed::Class { end: stop, .. }) => {
                self.bump_before(stop);
            }
        }
    }

    /// Whether `found`, the next token, starts a field: a name followed by
    /// `:`, or in the parse mode with splices a splice followed by `:`.
    fn starts_field(&self, found: Option<Token>) -> bool {
        let Some((token, index)) = found.zip(self.next_index()) else {
            return false;
        };
        let after = if token.kind() == SyntaxKind::Ident {
            Some(index)
        } else if self.splices && token.kind() == SyntaxKind::SpliceOpen {
            self.scan_parens(index + 1, true).ok()
        } else {
            None
        };
        after
            .and_then(|last| self.next_index_from(last + 1))
            .and_then(|next| self.lexed.tokens().get(next))
            .is_some_and(|token| is_punct(self.lexed, *token, ":"))
    }

    /// Skips the `{` that is the next token and the tokens up to the
    /// delimiter that closes it into an error node, or up to the last
    /// non-trivia token of the file if it is not closed. Braces and
    /// token-sequence literals are matched by kind, as in a body (decision
    /// 0016, §1).
    fn skip_braces(&mut self) {
        self.start_node(SyntaxKind::ErrorNode);
        self.bump();
        let rest = self.lexed.tokens().get(self.position..).unwrap_or_default();
        let matched = match_group(rest.iter().map(|token| token.kind()));
        // Without a closing delimiter, the skipped tokens end with the last
        // non-trivia token, so that the trailing trivia is not part of the
        // declaration.
        let end = matched.end.map_or_else(
            || {
                rest.iter()
                    .rposition(|token| !token.kind().is_trivia())
                    .map_or(0, |last| last + 1)
            },
            |end| end + 1,
        );
        for &token in rest.get(..end).unwrap_or_default() {
            self.add_token(token);
        }
        self.finish_node();
    }

    /// Reports that `item` was expected but `found` was found (`None` for the
    /// end of the file), unless a problem in the current header was already
    /// reported.
    ///
    /// The primary label is on `found` if it belongs to the current
    /// declaration. If the declaration ends before `found` (at the start of
    /// the next declaration or the end of the file), the label is empty and
    /// placed right after the last token of the declaration, so that it lies
    /// within the declaration's range.
    fn header_error(&mut self, item: Item, found: Option<Token>) {
        if std::mem::replace(&mut self.header_reported, true) {
            return;
        }
        let range = self.label_range(found);
        // A bound name where a name is declared (decision 0035, §6).
        let expected = if matches!(item, Item::Name | Item::ClassName)
            && found.is_some_and(|token| token.kind() == SyntaxKind::BoundName)
        {
            "a name"
        } else {
            item.description()
        };
        let mut diagnostic = self.unexpected(expected, found, range);
        let found = found.map(Token::kind);
        if item == Item::TypeName && found == Some(SyntaxKind::UnitKw) {
            // Decision 0013, §7: the type of `unit` is `Unit`.
            diagnostic = diagnostic.with_help(UNIT_TYPE_HELP);
        } else if item == Item::Semicolon && found == Some(SyntaxKind::LBrace) {
            diagnostic = diagnostic.with_help("extern functions are declared without a body");
        }
        self.diagnostics.push(diagnostic);
    }

    /// The diagnostic `E0021` that `expected`, described as in "a type
    /// name", was expected where `found` (`None` for the end of the file)
    /// was found, with the primary label "expected …" at `range`.
    fn unexpected(&self, expected: &str, found: Option<Token>, range: TextRange) -> Diagnostic {
        if let Some(diagnostic) = self.misplaced(found, self.span(range)) {
            return diagnostic;
        }
        if let Some(diagnostic) = self.type_position_operator(expected, found, range) {
            return diagnostic;
        }
        Diagnostic::error(format!(
            "expected {expected}, found {}",
            self.describe(found)
        ))
        .with_code(codes::UNEXPECTED_TOKEN)
        .with_primary_label_message(self.span(range), format!("expected {expected}"))
    }

    /// The diagnostic `E0023` for `found` if it is an operator or a `(` at
    /// the top of a type position (decision 0032, §15), with the primary
    /// label at `range`: a run where a type is `expected` (`x: -I32`) or
    /// directly after a type (`~> I32 + 1`) is ``operators in type
    /// positions are not supported yet``, a `(` where a type is expected
    /// ``parenthesized types are not supported yet``. `None` otherwise.
    fn type_position_operator(
        &self,
        expected: &str,
        found: Option<Token>,
        range: TextRange,
    ) -> Option<Diagnostic> {
        let token = found?;
        let run =
            token.kind() == SyntaxKind::Punct && is_operator_run(self.lexed.token_text(token));
        let message = if expected == TYPE_NAME && token.kind() == SyntaxKind::LParen {
            "parenthesized types are not supported yet"
        } else if run && (expected == TYPE_NAME || Some(token.range().start()) == self.after_type) {
            "operators in type positions are not supported yet"
        } else {
            return None;
        };
        Some(codes::not_supported_yet(message, self.span(range)))
    }

    /// The diagnostic `E0021` for `found` if it is a token that is only
    /// allowed inside a token-sequence literal, with the primary label at
    /// `span`: ``unexpected `$(` `` for a splice opener (decision 0021,
    /// §3) and ``unexpected `#` `` for the hygiene marker (decision 0035,
    /// §1). `None` for any other token.
    fn misplaced(&self, found: Option<Token>, span: Span) -> Option<Diagnostic> {
        let token = found?;
        if token.kind() == SyntaxKind::SpliceOpen {
            Some(unexpected_splice(span))
        } else if is_punct(self.lexed, token, MARKER) {
            Some(
                unexpected_marker_unlabeled()
                    .with_primary_label_message(span, NOT_IN_LITERAL_LABEL),
            )
        } else {
            None
        }
    }

    /// The help for the run `found` where the one-character run `expected`
    /// is matched by its text (decision 0032, §2): ``add a space: `= -` ``,
    /// which splits the run after the expected character, if `found` is a
    /// longer run that starts with it, and `None` otherwise.
    fn split_help(&self, expected: char, found: Option<Token>) -> Option<String> {
        found.and_then(|token| split_help(expected, token.kind(), self.lexed.token_text(token)))
    }

    /// Describes `token` (`None` for the end of the file) in a message.
    fn describe(&self, token: Option<Token>) -> String {
        token.map_or_else(
            || "end of file".to_owned(),
            |token| describe_token(token.kind(), self.lexed.token_text(token)),
        )
    }

    /// The span of `range`, a range of the parsed text, in the parsed file.
    fn span(&self, range: TextRange) -> Span {
        file_span(self.file, self.offset, range)
    }

    /// The next non-trivia token, or `None` at the end of the file.
    fn peek(&self) -> Option<Token> {
        self.non_trivia().next()
    }

    /// The kind of the next non-trivia token.
    fn peek_kind(&self) -> Option<SyntaxKind> {
        self.peek().map(Token::kind)
    }

    /// The non-trivia token after the next one.
    fn peek_second(&self) -> Option<Token> {
        self.non_trivia().nth(1)
    }

    /// The remaining non-trivia tokens.
    fn non_trivia(&self) -> impl Iterator<Item = Token> + '_ {
        self.lexed
            .tokens()
            .get(self.position..)
            .unwrap_or_default()
            .iter()
            .copied()
            .filter(|token| !token.kind().is_trivia())
    }

    /// Adds the pending trivia and the next non-trivia token, if any, to the
    /// open node.
    fn bump(&mut self) {
        self.add_trivia();
        if let Some(&token) = self.lexed.tokens().get(self.position) {
            self.add_token(token);
        }
    }

    /// Like [`bump`](Self::bump), but adds a whole token-sequence literal
    /// if the next token opens one: the tokens up to the `` }` `` that
    /// closes it, or to the end of the file (decision 0016, §1).
    fn bump_unit(&mut self) {
        let mut depth = 0_usize;
        while let Some(kind) = self.peek_kind() {
            if kind == SyntaxKind::TokensOpen {
                depth += 1;
            } else if kind == SyntaxKind::TokensClose {
                depth = depth.saturating_sub(1);
            }
            self.bump();
            if depth == 0 {
                break;
            }
        }
    }

    /// Adds the pending trivia to the open node.
    fn add_trivia(&mut self) {
        while let Some(&token) = self.lexed.tokens().get(self.position) {
            if !token.kind().is_trivia() {
                break;
            }
            self.add_token(token);
        }
    }

    /// Adds `token`, the token at the current position, to the open node.
    fn add_token(&mut self, token: Token) {
        self.builder
            .token(raw(token.kind()), self.lexed.token_text(token));
        if !token.kind().is_trivia() {
            self.previous_end = token.range().end();
        }
        self.position += 1;
    }

    /// Adds the pending trivia to the open node and starts a child node of
    /// `kind`, so that the new node starts with its first non-trivia token.
    /// If an attribute list is pending (see [`Parser::checkpoint`]), the
    /// node starts at the list instead and holds it.
    fn start_node(&mut self, kind: SyntaxKind) {
        self.add_trivia();
        match self.checkpoint.take() {
            Some(checkpoint) => self.builder.start_node_at(checkpoint, raw(kind)),
            None => self.builder.start_node(raw(kind)),
        }
    }

    /// Finishes the open node. Pending trivia is not added, so it goes to
    /// the parent.
    fn finish_node(&mut self) {
        self.builder.finish_node();
    }
}

/// The diagnostic for the `delimiter` at `span` that a closing delimiter of
/// the other kind left unclosed (decision 0016, §10).
fn unclosed(delimiter: Delimiter, span: Span) -> Diagnostic {
    let diagnostic = match delimiter {
        Delimiter::Brace => Diagnostic::error("unclosed `{`")
            .with_primary_label_message(span, "this `{` is never closed")
            .with_help(
                "a `}` directly followed by a backtick closes the token sequence; add another \
                 `}` before it to close the block first",
            ),
        Delimiter::Tokens => Diagnostic::error("unclosed token sequence")
            .with_primary_label_message(span, "this `` `{ `` is never closed")
            .with_help("add `` }` `` to close the token sequence"),
    };
    diagnostic.with_code(codes::UNCLOSED_DELIMITER)
}

/// The diagnostic of the unclosed `{` at `span` of a class (decision 0020,
/// §2), declared or anonymous.
fn unclosed_class(span: Span) -> Diagnostic {
    Diagnostic::error("unclosed `{`")
        .with_code(codes::UNCLOSED_DELIMITER)
        .with_primary_label_message(span, "this `{` is never closed")
        .with_note("the class ends before the next `class` or at the end of the file")
        .with_help("add a `}` that closes the class")
}

/// The diagnostic for a `` }` `` at `span` without an open token-sequence
/// literal (decision 0016, §10).
fn stray_closer(span: Span) -> Diagnostic {
    Diagnostic::error("unexpected `` }` ``")
        .with_code(codes::UNEXPECTED_TOKEN)
        .with_primary_label_message(span, "no token sequence is open here")
        .with_help("to close a block, write `}` without a backtick")
}

/// Whether a token of `kind` starts a declaration at the top level, where
/// the structural parser synchronizes: the `function`, `comptime`, `init`,
/// `unsafe`, `extern`, `class`, `import` or `export` keyword (decision 0017,
/// Grammar; decision 0020, §2; decision 0025, Grammar; decision 0026,
/// Grammar).
const fn starts_declaration(kind: SyntaxKind) -> bool {
    matches!(
        kind,
        SyntaxKind::FunctionKw
            | SyntaxKind::ComptimeKw
            | SyntaxKind::InitKw
            | SyntaxKind::UnsafeKw
            | SyntaxKind::ExternKw
            | SyntaxKind::ClassKw
            | SyntaxKind::ImportKw
            | SyntaxKind::ExportKw
    )
}

/// Whether a token of `kind` is a modifier that may stand before a
/// declaration or member: an access keyword or `export` (decision 0025,
/// §8). Among the declarations of a file, only `export` is one; the parser
/// reports the others as stray tokens before it gets here.
const fn is_modifier(kind: SyntaxKind) -> bool {
    is_access_keyword(kind) || matches!(kind, SyntaxKind::ExportKw)
}

/// Whether a token of `kind` is one of the reserved access keywords
/// `public`, `private` and `protected` (decision 0020, §2).
const fn is_access_keyword(kind: SyntaxKind) -> bool {
    matches!(
        kind,
        SyntaxKind::PublicKw | SyntaxKind::PrivateKw | SyntaxKind::ProtectedKw
    )
}

/// The diagnostic `E0021` for a `$(` at `span` outside a token-sequence
/// literal (decision 0021, §3).
fn unexpected_splice(span: Span) -> Diagnostic {
    unexpected_splice_unlabeled().with_primary_label_message(span, NOT_IN_LITERAL_LABEL)
}

/// The text of the hygiene marker, a reserved one-character
/// [`SyntaxKind::Punct`] token (decision 0035, §1).
pub(crate) const MARKER: &str = "#";

/// The diagnostic `E0021` for a `#` outside the contents of a
/// token-sequence literal (decision 0035, §1), without its primary label.
pub(crate) fn unexpected_marker_unlabeled() -> Diagnostic {
    Diagnostic::error("unexpected `#`")
        .with_code(codes::UNEXPECTED_TOKEN)
        .with_help("a bound name `#name` is only allowed inside a token-sequence literal")
}

/// The help for a token of `kind` with the text `text` where the
/// one-character run `expected` is matched by its text (decision 0032,
/// §2): ``add a space: `= -` ``, which splits the run after the expected
/// character, if the token is a longer run that starts with it, and `None`
/// otherwise.
pub(crate) fn split_help(expected: char, kind: SyntaxKind, text: &str) -> Option<String> {
    let rest = text.strip_prefix(expected)?;
    (kind == SyntaxKind::Punct && !rest.is_empty())
        .then(|| format!("add a space: `{expected} {rest}`"))
}

/// The diagnostic `E0021` for a `$(` outside a token-sequence literal
/// (decision 0021, §3), without its primary label.
pub(crate) fn unexpected_splice_unlabeled() -> Diagnostic {
    Diagnostic::error("unexpected `$(`")
        .with_code(codes::UNEXPECTED_TOKEN)
        .with_help("a splice `$(…)` is only allowed inside a token-sequence literal")
}

/// The primary label text of the diagnostic for a `$(` or a `#` outside a
/// token-sequence literal.
pub(crate) const NOT_IN_LITERAL_LABEL: &str = "not inside a token sequence";

/// Whether `token` of `lexed` is the [`SyntaxKind::Punct`] token `text`,
/// e.g. the `:` of a parameter.
fn is_punct(lexed: &Lexed<'_>, token: Token, text: &str) -> bool {
    token.kind() == SyntaxKind::Punct && lexed.token_text(token) == text
}

/// What a type position expects, in "expected …" messages.
const TYPE_NAME: &str = "a type name";

/// Whether `text`, the text of a [`SyntaxKind::Punct`] token, is a run that
/// could be an operator (decision 0032, §1, §5): it starts with a run
/// character and is not one of the reserved runs `=`, `:` and `=>`.
pub(crate) fn is_operator_run(text: &str) -> bool {
    text.chars().next().is_some_and(is_run_character) && !matches!(text, "=" | ":" | "=>")
}

/// The help for `unit` where a type name is expected (decision 0013, §7:
/// the type of `unit` is `Unit`).
const UNIT_TYPE_HELP: &str = "the unit type is written `Unit`";

/// The token text `text` quoted in backticks for a message, e.g. `` `+` ``,
/// or in double backticks with spaces if it contains a backtick, e.g.
/// ``` `` `{ `` ```.
pub(crate) fn quote(text: &str) -> String {
    if text.contains('`') {
        format!("`` {text} ``")
    } else {
        format!("`{text}`")
    }
}

/// Describes a token of `kind` with the text `text` in a message: the
/// quoted text (see [`quote`]), and for a bound name (decision 0035, §7)
/// ``the bound name `#f` ``, as syntax messages print it as written.
pub(crate) fn describe_token(kind: SyntaxKind, text: &str) -> String {
    if kind == SyntaxKind::BoundName {
        format!("the bound name {}", quote(text))
    } else if kind == SyntaxKind::GroupOpen && !text.is_empty() {
        // An invisible group never appears in text (decision 0034, §3).
        format!("an operand of {}", quote(text))
    } else if kind == SyntaxKind::GroupOpen {
        "a spliced negative value".to_owned()
    } else if kind == SyntaxKind::GroupClose {
        "the end of an operand".to_owned()
    } else {
        quote(text)
    }
}

/// The span in `file` of `range`, a range of a text that starts at `offset`
/// in the file.
///
/// The entry points check that the text ends within the `u32` range, so the
/// sum cannot overflow; if it did, the range would be kept as it is.
pub(crate) fn file_span(file: FileId, offset: TextSize, range: TextRange) -> Span {
    Span::new(file, range.checked_add(offset).unwrap_or(range))
}

/// The raw Rowan kind of `kind`.
pub(crate) fn raw(kind: SyntaxKind) -> rowan::SyntaxKind {
    BackseatLanguage::kind_to_raw(kind)
}
