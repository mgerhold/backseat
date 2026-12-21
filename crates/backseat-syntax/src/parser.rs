//! The handwritten structural parser, which builds the lossless CST, and the
//! entry points that run it alone or together with the expression stage.

use backseat_base::{FileId, Span, TextRange, TextSize};
use backseat_diagnostics::{Diagnostic, Diagnostics};
use rowan::{GreenNode, GreenNodeBuilder, Language as _};

use crate::codes;
use crate::cst::{self, BackseatLanguage, SourceFile, SyntaxNode};
use crate::delimiter::{Delimiter, match_group};
use crate::expression::parse_expressions;
use crate::lexer::{Lexed, TextTooLargeError, Token, lex};
use crate::{OperatorEnvironment, SyntaxKind};

/// The result of parsing a source text: the lossless CST and the lexical and
/// syntax diagnostics.
///
/// [`parse`] and [`parse_with_environment`] return the full CST, in which the
/// expression stage has parsed the bodies; [`parse_structure`] returns the
/// structural CST, in which they are unresolved token groups.
/// [`parse_tokens`] returns the full CST of a run of tokens from inside a
/// file, whose text starts at an [offset](Parse::offset) in the file.
#[derive(Clone, Debug)]
pub struct Parse {
    /// The parsed file, which the diagnostic spans refer to.
    file: FileId,
    /// The offset in the file at which the parsed text starts: `0` for a
    /// whole file, the start of the first token for [`parse_tokens`].
    offset: TextSize,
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
        self.file
    }

    /// The offset in the [file](Self::file) at which the parsed text
    /// starts: `0` for a parsed file, the start of the first token for
    /// [`parse_tokens`].
    ///
    /// The ranges of the CST's nodes and tokens are relative to this
    /// offset, as Rowan's ranges always start at `0`; adding it gives their
    /// range in the file. The spans of the [diagnostics](Self::diagnostics)
    /// are ranges in the file already.
    #[must_use]
    pub const fn offset(&self) -> TextSize {
        self.offset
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
            file,
            offset,
            green,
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

    /// The root node of the CST as a typed [`SourceFile`].
    #[must_use]
    pub fn source_file(&self) -> SourceFile {
        SourceFile {
            syntax: self.syntax(),
        }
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
/// lossless CST with the [core operator environment](OperatorEnvironment::core)
/// and reports lexical and syntax errors as diagnostics whose spans refer to
/// `file`.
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
    parse_with_environment(file, text, &OperatorEnvironment::core())
}

/// Like [`parse`], but parses the expressions in the bodies with the
/// operators of `environment` instead of the core environment.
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
    ))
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
    Ok(structure(file, TextSize::new(0), &lexed))
}

/// Parses a run of tokens from inside the file `file` as a source file.
///
/// The tokens pass through the stages of decision 0016
/// (`docs/decisions/0016-token-sequences-and-inject.md`, §5): the [structural parser](parse_structure), then the
/// [expression stage](crate#expression-parser) with the
/// [core operator environment](OperatorEnvironment::core).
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
/// declaration or a compile-time block, and every other token at the top
/// level is a stray token.
///
/// # Errors
///
/// Returns a [`TextTooLargeError`] if the tokens would end after
/// `u32::MAX`, the maximum size of a source file.
pub fn parse_tokens<'text>(
    file: FileId,
    start: TextSize,
    tokens: impl IntoIterator<Item = (SyntaxKind, &'text str)>,
) -> Result<Parse, TextTooLargeError> {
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
    let lexed = Lexed::from_tokens(&text, relative);
    Ok(parse_expressions(
        &structure(file, start, &lexed),
        &OperatorEnvironment::core(),
    ))
}

/// Runs the structural parser on `lexed`, the tokens of a text of the file
/// `file` that starts at `offset` in it, and returns the structural CST
/// with the lexical and structural diagnostics.
fn structure(file: FileId, offset: TextSize, lexed: &Lexed<'_>) -> Parse {
    let mut parser = Parser {
        file,
        offset,
        lexed,
        position: 0,
        builder: GreenNodeBuilder::new(),
        diagnostics: Vec::new(),
        previous_end: TextSize::new(0),
        header: Header::Function,
        header_reported: false,
        parameters_reported: false,
    };
    parser.source_file();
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
    /// Whether a token of `kind` is this item.
    fn accepts(self, kind: SyntaxKind) -> bool {
        let expected = match self {
            Self::Extern => SyntaxKind::ExternKw,
            Self::Function => SyntaxKind::FunctionKw,
            Self::Name | Self::TypeName => SyntaxKind::Ident,
            Self::LParen => SyntaxKind::LParen,
            Self::RParen => SyntaxKind::RParen,
            Self::Arrow => SyntaxKind::Arrow,
            Self::LBrace => SyntaxKind::LBrace,
            Self::Semicolon => SyntaxKind::Semicolon,
        };
        kind == expected
    }

    /// Whether a token of `kind` is one of the items of `header` after this
    /// one.
    fn later_accepts(self, header: Header, kind: SyntaxKind) -> bool {
        header
            .items()
            .iter()
            .any(|item| *item > self && item.accepts(kind))
    }

    /// The description of the item in "expected …" messages.
    const fn description(self) -> &'static str {
        match self {
            Self::Extern => "`extern`",
            Self::Function => "`function`",
            Self::Name => "a function name",
            Self::LParen => "`(`",
            Self::RParen => "`)`",
            Self::Arrow => "`~>`",
            Self::TypeName => "a type name",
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
            Self::TypeName => "a type name",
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
    /// Whether a diagnostic has been reported for a missing or unexpected
    /// token in the header of the current declaration; further ones are
    /// suppressed to avoid cascades.
    header_reported: bool,
    /// Whether a diagnostic has been reported for the parameters of the
    /// current parameter list; further ones are suppressed. The parameters
    /// are reported separately from the rest of the header, because their
    /// recovery is exact (decision 0005, §10).
    parameters_reported: bool,
}

impl Parser<'_, '_> {
    /// Parses the whole text: `source_file = { declaration } ;` with
    /// `declaration = function_decl | extern_decl | comptime_block ;`.
    fn source_file(&mut self) {
        self.builder.start_node(raw(SyntaxKind::SourceFile));
        while let Some(token) = self.peek() {
            let kind = token.kind();
            if kind == SyntaxKind::FunctionKw
                || (kind == SyntaxKind::UnsafeKw
                    && self.peek_second().map(Token::kind) == Some(SyntaxKind::FunctionKw))
            {
                self.function();
            } else if kind == SyntaxKind::ComptimeKw {
                self.comptime_block();
            } else if kind == SyntaxKind::UnsafeKw || kind == SyntaxKind::ExternKw {
                self.extern_decl();
            } else {
                self.stray_tokens(token);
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
        if first.kind() != SyntaxKind::Error {
            let message = format!(
                "expected a declaration, found {}",
                self.describe(Some(first))
            );
            self.diagnostics.push(
                Diagnostic::error(message)
                    .with_code(codes::UNEXPECTED_TOKEN)
                    .with_primary_label_message(self.span(first.range()), "expected a declaration")
                    .with_help(
                        "a declaration starts with `function`, `unsafe extern function` or \
                         `comptime`",
                    ),
            );
        }
    }

    /// Adds the tokens up to the start of the next declaration or the end of
    /// the file to the open node, each literal as one unit.
    fn skip_to_declaration(&mut self) {
        while self
            .peek_kind()
            .is_some_and(|kind| !starts_declaration(kind))
        {
            self.bump_unit();
        }
    }

    /// Parses a compile-time block among the declarations,
    /// `comptime_block = "comptime" , block ;`; the next token is its
    /// `comptime` keyword (decision 0013, §1).
    ///
    /// If no `{` follows, the `comptime` and the tokens up to the start of
    /// the next declaration form one error node, and the token after
    /// `comptime` is reported.
    fn comptime_block(&mut self) {
        let next = self.peek_second();
        if next.is_some_and(|token| token.kind() == SyntaxKind::LBrace) {
            self.start_node(SyntaxKind::ComptimeBlock);
            self.bump();
            self.block();
            self.finish_node();
            return;
        }
        let keyword_end = self
            .peek()
            .map_or(self.previous_end, |keyword| keyword.range().end());
        self.start_node(SyntaxKind::ErrorNode);
        self.bump();
        self.skip_to_declaration();
        self.finish_node();
        if next.is_some_and(|token| token.kind() == SyntaxKind::Error) {
            // The lexer reported these characters.
            return;
        }
        let range = match next {
            Some(token) if !starts_declaration(token.kind()) => token.range(),
            // The label lies within the error node, right after `comptime`.
            Some(_) | None => TextRange::empty(keyword_end),
        };
        let message = format!("expected `{{`, found {}", self.describe(next));
        self.diagnostics.push(
            Diagnostic::error(message)
                .with_code(codes::UNEXPECTED_TOKEN)
                .with_primary_label_message(self.span(range), "expected `{`")
                .with_help("compile-time code among the declarations is a block: `comptime { … }`"),
        );
    }

    /// Parses a function declaration; the next token is its `function`
    /// keyword, or an `unsafe` followed by `function`.
    ///
    /// `unsafe function` is not supported yet (decision 0017, §4): the
    /// `unsafe` is reported on the `function` keyword and kept in the
    /// function node, and the declaration is parsed as if it were absent.
    fn function(&mut self) {
        self.start_node(SyntaxKind::Function);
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
                    .with_help("only extern functions can be unsafe: `unsafe extern function …;`"),
                );
            }
        }
        self.bump();
        let complete = self.signature() && self.body();
        self.finish_declaration(complete);
    }

    /// Parses an extern declaration (decision 0017, §3); the next token is
    /// its `unsafe` keyword, or its `extern` keyword if `unsafe` is
    /// missing.
    ///
    /// A missing `unsafe` is reported on `extern` (`E0052`), and the
    /// declaration is parsed as if it were present. An ABI name after
    /// `extern` is not supported yet: from its `"` up to the next `"` it is
    /// skipped into an error node. A `{` where an item of the header is
    /// expected is reported, and the braces and their contents are skipped
    /// as one unit; the declaration ends there.
    fn extern_decl(&mut self) {
        self.start_node(SyntaxKind::ExternDecl);
        self.header = Header::Extern;
        self.header_reported = false;
        if self.peek_kind() == Some(SyntaxKind::UnsafeKw) {
            self.bump();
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
            if starts_declaration(kind)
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
    /// a `}`, the `}` becomes an error node of the declaration, so that the
    /// parser resynchronizes after it.
    fn finish_declaration(&mut self, complete: bool) {
        if !complete && self.peek_kind() == Some(SyntaxKind::RBrace) {
            self.start_node(SyntaxKind::ErrorNode);
            self.bump();
            self.finish_node();
        }
        self.finish_node();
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
            Expected::Found => self.bump(),
            Expected::Missing => {}
            Expected::Stop => return false,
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

        match self.expect(Item::Arrow) {
            Expected::Found => {
                self.start_node(SyntaxKind::ReturnType);
                self.bump();
                let outcome = self.expect(Item::TypeName);
                if outcome == Expected::Found {
                    self.type_name();
                }
                self.finish_node();
                outcome != Expected::Stop
            }
            Expected::Missing => match self.expect(Item::TypeName) {
                Expected::Found => {
                    self.start_node(SyntaxKind::ReturnType);
                    self.type_name();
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
    /// (see [`Parser::ends_parameters`]), the tokens need not be parameters:
    /// they are skipped into an error node without a diagnostic, and the
    /// missing `)` is reported instead. Otherwise an erroneous parameter is
    /// reported and skipped up to the next `,` or `)` outside parentheses,
    /// as an erroneous argument is. A token-sequence literal is skipped as
    /// one unit.
    fn parameters(&mut self) {
        self.parameters_reported = false;
        if !self.parameters_closed() {
            if self
                .peek_kind()
                .is_some_and(|kind| !self.ends_parameters(kind))
            {
                self.start_node(SyntaxKind::ErrorNode);
                while self
                    .peek_kind()
                    .is_some_and(|kind| !self.ends_parameters(kind))
                {
                    self.bump_unit();
                }
                self.finish_node();
            }
            return;
        }
        while let Some(token) = self.peek() {
            let kind = token.kind();
            if kind == SyntaxKind::RParen {
                return;
            }
            if kind == SyntaxKind::Ident {
                self.parameter();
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
    /// token is its name. If the `:` is missing and a type name follows, the
    /// type name is parsed; any other problem ends the parameter before the
    /// unexpected token.
    fn parameter(&mut self) {
        self.start_node(SyntaxKind::Parameter);
        self.bump();
        let colon = self.peek();
        if colon.is_some_and(|token| is_punct(self.lexed, token, ":")) {
            self.bump();
        } else {
            self.parameter_error(ParamItem::Colon, colon);
            if colon.is_none_or(|token| token.kind() != SyntaxKind::Ident) {
                self.finish_node();
                return;
            }
        }
        let type_name = self.peek();
        if type_name.is_some_and(|token| token.kind() == SyntaxKind::Ident) {
            self.type_name();
        } else {
            self.parameter_error(ParamItem::TypeName, type_name);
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
        let mut diagnostic = self.unexpected(item.description(), found, token.range());
        if item == ParamItem::TypeName && token.kind() == SyntaxKind::UnitKw {
            // Decision 0013, §7: the type of `unit` is `Unit`.
            diagnostic = diagnostic.with_help(UNIT_TYPE_HELP);
        }
        self.diagnostics.push(diagnostic);
    }

    /// Skips the tokens of an erroneous parameter into an error node: the
    /// tokens up to the next `,` or `)` outside parentheses. The parameter
    /// list is known to be closed (see [`Parser::parameters_closed`]).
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
            if kind == SyntaxKind::LParen {
                parens += 1;
            } else if kind == SyntaxKind::RParen {
                parens = parens.saturating_sub(1);
            }
            self.bump_unit();
        }
        self.finish_node();
    }

    /// Whether the `)` of the parameter list follows before a token that
    /// ends the list early (see [`Parser::ends_parameters`]): a `)` outside
    /// the parentheses opened in the list, with token-sequence literals
    /// skipped as units.
    fn parameters_closed(&self) -> bool {
        let mut parens = 0_usize;
        let mut literals = 0_usize;
        for token in self.non_trivia() {
            let kind = token.kind();
            if kind == SyntaxKind::TokensOpen {
                literals += 1;
            } else if kind == SyntaxKind::TokensClose && literals > 0 {
                literals = literals.saturating_sub(1);
            } else if literals > 0 {
                // Inside a literal.
            } else if self.ends_parameters(kind) {
                return false;
            } else if kind == SyntaxKind::LParen {
                parens += 1;
            } else if kind == SyntaxKind::RParen {
                if parens == 0 {
                    return true;
                }
                parens = parens.saturating_sub(1);
            }
        }
        false
    }

    /// Whether a token of `kind` ends a parameter list early, when no `)`
    /// follows: a `{`, a `}`, the start of a declaration and, in an extern
    /// declaration, a `;`.
    fn ends_parameters(&self, kind: SyntaxKind) -> bool {
        matches!(kind, SyntaxKind::LBrace | SyntaxKind::RBrace)
            || starts_declaration(kind)
            || (self.header == Header::Extern && kind == SyntaxKind::Semicolon)
    }

    /// Parses a type name; the next token is its identifier.
    fn type_name(&mut self) {
        self.start_node(SyntaxKind::TypeName);
        self.bump();
        self.finish_node();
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
        let matched = match_group(rest.iter().map(|token| token.kind()));
        let group = rest
            .get(..matched.end.unwrap_or(rest.len()))
            .unwrap_or_default();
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
            let kind = token.kind();
            if item.accepts(kind) {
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
            if item.later_accepts(self.header, kind) {
                self.header_error(item, Some(token));
                return Expected::Missing;
            }
            if starts_declaration(kind) {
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
            while let Some(next) = self.peek_kind() {
                if starts_declaration(next)
                    || next == SyntaxKind::RBrace
                    || (self.header == Header::Extern && next == SyntaxKind::LBrace)
                    || item.accepts(next)
                    || item.later_accepts(self.header, next)
                {
                    break;
                }
                self.bump_unit();
            }
            self.finish_node();
        }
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
        let range = match found {
            Some(token) if !starts_declaration(token.kind()) => token.range(),
            Some(_) | None => TextRange::empty(self.previous_end),
        };
        let mut diagnostic = self.unexpected(item.description(), found, range);
        let found = found.map(Token::kind);
        if item == Item::TypeName && found == Some(SyntaxKind::UnitKw) {
            // Decision 0013, §7: the type of `unit` is `Unit`.
            diagnostic = diagnostic.with_help(UNIT_TYPE_HELP);
        } else if item == Item::Semicolon && found == Some(SyntaxKind::LBrace) {
            diagnostic = diagnostic.with_help("extern functions are declared without a body");
        } else if item == Item::LBrace && found == Some(SyntaxKind::Semicolon) {
            diagnostic = diagnostic.with_help(
                "only extern functions are declared without a body: `unsafe extern function …;`",
            );
        }
        self.diagnostics.push(diagnostic);
    }

    /// The diagnostic `E0021` that `expected`, described as in "a type
    /// name", was expected where `found` (`None` for the end of the file)
    /// was found, with the primary label "expected …" at `range`.
    fn unexpected(&self, expected: &str, found: Option<Token>, range: TextRange) -> Diagnostic {
        Diagnostic::error(format!(
            "expected {expected}, found {}",
            self.describe(found)
        ))
        .with_code(codes::UNEXPECTED_TOKEN)
        .with_primary_label_message(self.span(range), format!("expected {expected}"))
    }

    /// Describes `token` (`None` for the end of the file) in a message.
    fn describe(&self, token: Option<Token>) -> String {
        token.map_or_else(
            || "end of file".to_owned(),
            |token| quote(self.lexed.token_text(token)),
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
    fn start_node(&mut self, kind: SyntaxKind) {
        self.add_trivia();
        self.builder.start_node(raw(kind));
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

/// The diagnostic for a `` }` `` at `span` without an open token-sequence
/// literal (decision 0016, §10).
fn stray_closer(span: Span) -> Diagnostic {
    Diagnostic::error("unexpected `` }` ``")
        .with_code(codes::UNEXPECTED_TOKEN)
        .with_primary_label_message(span, "no token sequence is open here")
        .with_help("to close a block, write `}` without a backtick")
}

/// Whether a token of `kind` starts a declaration at the top level, where
/// the structural parser synchronizes: the `function`, `comptime`, `unsafe`
/// or `extern` keyword (decision 0017, Grammar).
const fn starts_declaration(kind: SyntaxKind) -> bool {
    matches!(
        kind,
        SyntaxKind::FunctionKw
            | SyntaxKind::ComptimeKw
            | SyntaxKind::UnsafeKw
            | SyntaxKind::ExternKw
    )
}

/// Whether `token` of `lexed` is the [`SyntaxKind::Punct`] token `text`,
/// e.g. the `:` of a parameter.
fn is_punct(lexed: &Lexed<'_>, token: Token, text: &str) -> bool {
    token.kind() == SyntaxKind::Punct && lexed.token_text(token) == text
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
