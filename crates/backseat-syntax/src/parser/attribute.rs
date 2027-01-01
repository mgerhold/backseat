//! Attribute lists in the structural parser (decision 0036, §1–§7): the
//! attributes before a declaration or a member, their positions, the
//! attributes after `export`, and their recovery.

use backseat_base::TextRange;
use backseat_diagnostics::{Diagnostic, Edit, Suggestion};
use rowan::Checkpoint;

use super::{Level, Parser, Shape, is_modifier, is_punct, raw};
use crate::SyntaxKind;
use crate::codes;
use crate::lexer::Token;

/// The help of the `E0021` for an attribute list that no declaration
/// follows (decision 0036, §4).
const NO_DECLARATION_HELP: &str = "attributes stand before a function, a class, an operator or \
                                   precedence declaration, a field or a static function";

/// The first segment of the path of an intrinsic attribute (decision 0036,
/// §14).
const INTRINSIC: &str = "intrinsic";

/// The attributes of one attribute list, in written order, as the parser
/// added them to the tree.
#[derive(Default, Debug)]
pub(super) struct AttributeList {
    /// The attributes, well-formed or malformed, in written order.
    attributes: Vec<WrittenAttribute>,
    /// Whether a problem of the list was reported: only the first problem
    /// of a list is reported (decision 0036, §6).
    reported: bool,
}

impl AttributeList {
    /// The range from the first `[` of the list to its last token, or
    /// `None` for an empty list.
    fn range(&self) -> Option<TextRange> {
        let first = self.attributes.first()?;
        let last = self.attributes.last()?;
        Some(TextRange::new(first.range.start(), last.range.end()))
    }
}

/// An attribute that the parser added to the tree.
#[derive(Debug)]
struct WrittenAttribute {
    /// The range from its first `[` to its last token.
    range: TextRange,
    /// The text of the attribute as written, from its first `[` to its last
    /// token.
    text: String,
    /// The range of its arguments, from `(` to `)`, if it has any.
    arguments: Option<TextRange>,
    /// Whether its path's first segment is `intrinsic` (decision 0036, §14).
    intrinsic: bool,
    /// Whether it is well-formed: a malformed attribute is an error node,
    /// which is not applied (decision 0036, §6).
    well_formed: bool,
}

/// Where an attribute list stands, which decides its position diagnostic
/// (decision 0036, §4).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Position {
    /// Before a declared class: supported.
    Class,
    /// Before a member that is itself not supported in a class (a nested
    /// class, an extern declaration): only the member's own diagnostic.
    UnsupportedMember,
    /// Before a declaration or member on which attributes are not supported
    /// yet (`E0023`), named by the plural in the message, e.g. `functions`.
    NotSupported(&'static str),
    /// Before an operator or precedence declaration, named by the plural:
    /// every attribute, also an intrinsic one, is not supported yet
    /// (`E0023`), since the AST keeps no attributes of these declarations.
    Grammar(&'static str),
}

impl Parser<'_, '_> {
    /// Whether `token` is a `[` directly followed by `[`, the start of an
    /// attribute (decision 0036, §1, §6); "directly" means the next
    /// non-trivia token.
    pub(super) fn starts_attribute(&self, token: Token) -> bool {
        is_punct(self.lexed, token, "[")
            && self
                .token_index(token)
                .and_then(|index| self.next_index_from(index + 1))
                .and_then(|next| self.lexed.tokens().get(next))
                .is_some_and(|next| is_punct(self.lexed, *next, "["))
    }

    /// Whether the next token starts an attribute.
    fn at_attribute(&self) -> bool {
        self.peek()
            .is_some_and(|token| self.starts_attribute(token))
    }

    /// Whether the next token is followed by the start of an attribute, as
    /// after an `export` that attributes follow (decision 0036, §3).
    pub(super) fn attribute_follows(&self) -> bool {
        self.peek_second()
            .is_some_and(|token| self.starts_attribute(token))
    }

    /// Whether the next member starts with an attribute list, possibly
    /// after modifiers (decision 0036, §3: an attribute list before or after
    /// access modifiers belongs to the member).
    pub(super) fn attributes_before_member(&self) -> bool {
        self.non_trivia()
            .find(|token| !is_modifier(token.kind()))
            .is_some_and(|token| self.starts_attribute(token))
    }

    /// The index of `token` among the tokens.
    pub(super) fn token_index(&self, token: Token) -> Option<usize> {
        self.lexed
            .tokens()
            .binary_search_by_key(&token.range().start(), |token| token.range().start())
            .ok()
    }

    /// The remaining non-trivia tokens after the attributes at the current
    /// position, as far as a lookahead tells them apart without parsing
    /// them: each attribute ends after a `]` directly followed by `]`, or
    /// before the next synchronization point.
    pub(super) fn non_trivia_after_attributes(&self) -> impl Iterator<Item = Token> + '_ {
        let tokens = self.lexed.tokens();
        let mut index = self.next_index();
        while let Some(start) = index
            && let Some(&token) = tokens.get(start)
            && self.starts_attribute(token)
        {
            index = self.attribute_end(start);
        }
        tokens
            .get(index.unwrap_or(tokens.len())..)
            .unwrap_or_default()
            .iter()
            .copied()
            .filter(|token| !token.kind().is_trivia())
    }

    /// The index of the first non-trivia token after the attribute whose
    /// first `[` has the index `start`, as [`Parser::non_trivia_after_attributes`]
    /// finds it, or `None` at the end of the text.
    fn attribute_end(&self, start: usize) -> Option<usize> {
        let tokens = self.lexed.tokens();
        // Skip both `[`.
        let mut index = self
            .next_index_from(start + 1)
            .and_then(|second| self.next_index_from(second + 1));
        while let Some(current) = index
            && let Some(&token) = tokens.get(current)
        {
            if self.is_sync(token) {
                return Some(current);
            }
            let next = self.next_index_from(current + 1);
            if is_punct(self.lexed, token, "]")
                && let Some(second) = next
                && tokens
                    .get(second)
                    .is_some_and(|token| is_punct(self.lexed, *token, "]"))
            {
                return self.next_index_from(second + 1);
            }
            index = next;
        }
        None
    }

    /// Parses the attribute lists, the `export` and the declaration of a
    /// file that starts with an attribute or with an `export` followed by
    /// one (decision 0036, §3, §4), with the attributes inside the
    /// declaration's node.
    ///
    /// Attributes after `export` are reported (`E0021`) and still belong to
    /// the declaration. Attributes before a compile-time block, `init`, an
    /// import or a `project` declaration, or at the end of the file, are
    /// reported (`E0021`) and skipped into an error node, and the item that
    /// follows is parsed as usual. Before a token that starts no
    /// declaration, they are part of the stray tokens.
    pub(super) fn attributed_declaration(&mut self) {
        self.add_trivia();
        let checkpoint = self.builder.checkpoint();
        let mut lists = vec![self.attribute_list()];
        let mut export = None;
        if self.peek_kind() == Some(SyntaxKind::ExportKw) && self.attribute_follows() {
            export = self.peek();
            self.bump();
            let after = self.attribute_list();
            if let Some(export) = export {
                self.report_after_export(export, &mut lists, &after);
            }
            lists.push(after);
        }
        let reported = lists.iter().any(|list| list.reported);
        let next = self.peek();
        let Some(next_kind) = next.map(Token::kind) else {
            self.wrap_error(checkpoint);
            if !reported {
                self.report_no_declaration(None);
            }
            return;
        };
        // The declaration's keyword, after an `export` that was not consumed.
        let (keyword, second) = if next_kind == SyntaxKind::ExportKw && export.is_none() {
            let mut following = self.non_trivia().skip(1);
            (following.next(), following.next())
        } else {
            (next, self.peek_second())
        };
        let keyword_kind = keyword.map(Token::kind);
        let position = match keyword_kind {
            Some(SyntaxKind::FunctionKw) => Some(Position::NotSupported("functions")),
            Some(SyntaxKind::UnsafeKw)
                if second.map(Token::kind) == Some(SyntaxKind::FunctionKw) =>
            {
                Some(Position::NotSupported("functions"))
            }
            Some(SyntaxKind::UnsafeKw | SyntaxKind::ExternKw) => {
                Some(Position::NotSupported("extern declarations"))
            }
            Some(SyntaxKind::ClassKw) => Some(Position::Class),
            Some(SyntaxKind::Ident) => keyword
                .and_then(|keyword| self.shape_of(keyword))
                .and_then(Shape::plural)
                .map(Position::Grammar),
            _ => None,
        };
        let no_declaration = matches!(
            keyword_kind,
            Some(SyntaxKind::ComptimeKw | SyntaxKind::InitKw | SyntaxKind::ImportKw)
        ) || (keyword == next
            && (self.at_project_decl() || self.at_prelude()));
        if no_declaration {
            // The item that follows is parsed as usual, without the attributes.
            self.wrap_error(checkpoint);
            if !reported {
                self.report_no_declaration(keyword);
            }
            return;
        }
        self.checkpoint = Some(checkpoint);
        match (position, export) {
            (Some(position), Some(export)) => {
                if let Some(message) = keyword_kind.and_then(|kind| self.export_message(kind)) {
                    self.diagnostics
                        .push(codes::not_supported_yet(message, self.span(export.range())));
                }
                if let Some(kind) = keyword_kind {
                    self.declaration(kind, second);
                }
                self.report_positions(&lists, position);
            }
            (Some(position), None) => {
                if next_kind == SyntaxKind::ExportKw {
                    if let Some(export) = next {
                        self.exported(export);
                    }
                } else {
                    self.declaration(next_kind, second);
                }
                self.report_positions(&lists, position);
            }
            (None, _) if next_kind == SyntaxKind::ExportKw => {
                // `export` before a token that starts no declaration.
                if let Some(export) = next {
                    self.exported(export);
                }
            }
            (None, _) => {
                if let Some(next) = next {
                    self.stray_tokens(next);
                }
            }
        }
        // A checkpoint that no node took is dropped: the attributes stay in
        // the error node of the stray tokens or of the `export`.
        self.checkpoint = None;
    }

    /// Parses a member that starts with an attribute list, possibly after
    /// modifiers, with the attributes and modifiers inside the member's
    /// node (decision 0036, §3, §4).
    ///
    /// Before a field or a static function, the attributes are not
    /// supported yet (`E0023`); before a nested class or an extern
    /// declaration, only the member's own `E0023` is reported. Before a
    /// compile-time block, the `}` that closes the class or the end of the
    /// text, they are reported (`E0021`) and skipped into an error node, and
    /// the item that follows is parsed as usual. Before `init` or an import,
    /// they are skipped into an error node as well, but only the item's own
    /// `E0021` (``expected a member``) is reported.
    pub(super) fn attributed_member(&mut self) {
        self.add_trivia();
        let checkpoint = self.builder.checkpoint();
        let mut list = AttributeList::default();
        let mut modifiers = Vec::new();
        loop {
            if self.at_attribute() {
                self.attribute(&mut list);
            } else if let Some(modifier) = self.peek().filter(|token| is_modifier(token.kind())) {
                modifiers.push(modifier);
                self.bump();
            } else {
                break;
            }
        }
        self.report_modifiers(&modifiers);
        let first = self.peek();
        let second = self.peek_second();
        let position = match first.map(Token::kind) {
            Some(SyntaxKind::FunctionKw) => Some(Position::NotSupported("static functions")),
            Some(SyntaxKind::UnsafeKw)
                if second.map(Token::kind) == Some(SyntaxKind::FunctionKw) =>
            {
                Some(Position::NotSupported("static functions"))
            }
            Some(SyntaxKind::UnsafeKw | SyntaxKind::ExternKw | SyntaxKind::ClassKw) => {
                Some(Position::UnsupportedMember)
            }
            // An operator or precedence declaration in a class is itself
            // reported (decision 0032, §5).
            Some(SyntaxKind::Ident)
                if first
                    .and_then(|token| self.shape_of(token))
                    .and_then(Shape::plural)
                    .is_some() =>
            {
                Some(Position::UnsupportedMember)
            }
            Some(SyntaxKind::Ident) => Some(Position::NotSupported("fields")),
            Some(SyntaxKind::SpliceOpen) if self.splices => Some(Position::NotSupported("fields")),
            _ => None,
        };
        let no_declaration = match first.map(Token::kind) {
            None | Some(SyntaxKind::RBrace | SyntaxKind::TokensClose) => true,
            Some(kind) => matches!(
                kind,
                SyntaxKind::ComptimeKw | SyntaxKind::InitKw | SyntaxKind::ImportKw
            ),
        };
        // `init` and an import are themselves no members, which the member
        // reports; as before an unsupported member, only that is reported.
        let member_reports = matches!(
            first.map(Token::kind),
            Some(SyntaxKind::InitKw | SyntaxKind::ImportKw)
        );
        if no_declaration {
            self.wrap_error(checkpoint);
            if !list.reported && !member_reports {
                self.report_no_declaration(first);
            }
            if first.is_some_and(|token| {
                !matches!(token.kind(), SyntaxKind::RBrace | SyntaxKind::TokensClose)
            }) {
                self.member_after_modifiers(first, second);
            }
            return;
        }
        self.checkpoint = Some(checkpoint);
        self.member_after_modifiers(first, second);
        self.checkpoint = None;
        if let Some(position) = position {
            self.report_positions(std::slice::from_ref(&list), position);
        }
    }

    /// Wraps the tree since `checkpoint` in an error node.
    fn wrap_error(&mut self, checkpoint: Checkpoint) {
        self.builder
            .start_node_at(checkpoint, raw(SyntaxKind::ErrorNode));
        self.builder.finish_node();
    }

    /// Parses the attributes at the current position, each pair of brackets
    /// one attribute, in written order (decision 0036, §2).
    fn attribute_list(&mut self) -> AttributeList {
        let mut list = AttributeList::default();
        while self.at_attribute() {
            self.attribute(&mut list);
        }
        list
    }

    /// Parses the attribute whose first `[` is the next token into an
    /// [`SyntaxKind::Attribute`] node of the open node and adds it to
    /// `list`, `attribute = "[" , "[" , qualified_name , [ attribute_args ]
    /// , "]" , "]" ;` (decision 0036, Grammar).
    ///
    /// A malformed attribute is reported (`E0021`) as the first problem of
    /// the list, and the tokens up to the next synchronization point, the
    /// `}` that closes a class, or up to and including a `]` directly
    /// followed by `]`, become an error node (decision 0036, §6).
    fn attribute(&mut self, list: &mut AttributeList) {
        self.add_trivia();
        let checkpoint = self.builder.checkpoint();
        let start_index = self.position;
        let start = self
            .peek()
            .map_or(self.previous_end, |token| token.range().start());
        // The two `[`.
        self.bump();
        self.bump();
        let parsed = self.attribute_rest(list);
        if parsed.is_err() {
            self.skip_attribute_rest();
        }
        let kind = if parsed.is_ok() {
            SyntaxKind::Attribute
        } else {
            SyntaxKind::ErrorNode
        };
        self.builder.start_node_at(checkpoint, raw(kind));
        self.builder.finish_node();
        let range = TextRange::new(start, self.previous_end.max(start));
        let text = self
            .lexed
            .tokens()
            .get(start_index..self.position)
            .unwrap_or_default()
            .iter()
            .map(|token| self.lexed.token_text(*token))
            .collect();
        let (intrinsic, arguments) = parsed.unwrap_or((false, None));
        list.attributes.push(WrittenAttribute {
            range,
            text,
            arguments,
            intrinsic,
            well_formed: parsed.is_ok(),
        });
    }

    /// Parses the rest of an attribute after its two `[`: the path, the
    /// arguments and the two `]`. Returns whether the path's first segment
    /// is `intrinsic` and the range of the arguments, or `Err` after
    /// reporting the first problem (see [`Parser::attribute_error`]).
    fn attribute_rest(
        &mut self,
        list: &mut AttributeList,
    ) -> Result<(bool, Option<TextRange>), ()> {
        let mut path = String::new();
        // A bound name of generated code is a whole path (decision 0035,
        // §6): what follows it is the rest of the attribute.
        let bound = self
            .peek()
            .filter(|token| token.kind() == SyntaxKind::BoundName);
        if let Some(bound) = bound {
            path.push_str(self.lexed.token_text(bound));
            self.bump();
        }
        // In the formatter's mode, a marked path `#a::b` stands where the
        // bound name will (decision 0035, §8).
        let marked = bound.is_none() && self.at_marked_path();
        if marked {
            self.start_node(SyntaxKind::MarkedPath);
            path.push('#');
            self.bump();
        }
        while bound.is_none() {
            let found = self.peek();
            let segment = found
                .filter(|token| token.kind() == SyntaxKind::Ident)
                .map(|token| self.lexed.token_text(token))
                .filter(|text| *text != "Self");
            let Some(segment) = segment else {
                if marked {
                    self.finish_node();
                }
                self.attribute_error(list, "an attribute path", found, None);
                return Err(());
            };
            path.push_str(segment);
            self.bump();
            if self.peek_kind() != Some(SyntaxKind::ColonColon) {
                break;
            }
            path.push_str("::");
            self.bump();
        }
        if marked {
            self.finish_node();
        }
        let intrinsic = path.split("::").next() == Some(INTRINSIC);
        let arguments = if self.peek_kind() == Some(SyntaxKind::LParen) {
            Some(self.attribute_arguments(list)?)
        } else {
            None
        };
        for _ in 0..2 {
            let found = self.peek();
            if found.is_some_and(|token| is_punct(self.lexed, token, "]")) {
                self.bump();
                continue;
            }
            let help = found
                .filter(|token| token.kind() == SyntaxKind::Comma)
                .map(|_| self.comma_help(&path));
            self.attribute_error(list, "`]`", found, help.as_deref());
            return Err(());
        }
        Ok((intrinsic, arguments))
    }

    /// The help for a comma after the attribute path `path`, the next token
    /// (decision 0036, §2): each attribute in its own brackets, naming the
    /// path after the comma if one follows.
    fn comma_help(&self, path: &str) -> String {
        let mut next = String::new();
        let mut expect_name = true;
        for token in self.non_trivia().skip(1) {
            let kind = token.kind();
            if expect_name && kind == SyntaxKind::Ident {
                next.push_str(self.lexed.token_text(token));
            } else if !expect_name && kind == SyntaxKind::ColonColon {
                next.push_str("::");
            } else {
                break;
            }
            expect_name = !expect_name;
        }
        let next = next.trim_end_matches("::");
        if next.is_empty() {
            "write each attribute in its own brackets".to_owned()
        } else {
            format!("write each attribute in its own brackets: `[[{path}]]` and `[[{next}]]`")
        }
    }

    /// Parses the arguments of an attribute, whose `(` is the next token,
    /// into an [`SyntaxKind::AttributeArgs`] node (decision 0036, §5): the
    /// tokens up to the matching `)` are not parsed further, but braces and
    /// token-sequence literals are matched as delimiters. Returns the range
    /// from `(` to `)`, or `Err` after reporting the missing `)` if a
    /// synchronization point, a closing delimiter or the end of the text
    /// comes first.
    fn attribute_arguments(&mut self, list: &mut AttributeList) -> Result<TextRange, ()> {
        let tokens = self.lexed.tokens();
        let Some(open) = self.next_index() else {
            return Err(());
        };
        let mut depth = 0_usize;
        let mut index = open + 1;
        let close = loop {
            let Some(&token) = tokens.get(index) else {
                break Err(None);
            };
            let kind = token.kind();
            if kind == SyntaxKind::TokensOpen {
                index = self.literal_end(index);
                continue;
            }
            if kind == SyntaxKind::LBrace {
                match self.brace_end(index) {
                    Some(close) => {
                        index = close + 1;
                        continue;
                    }
                    None => break Err(Some(index)),
                }
            }
            if matches!(kind, SyntaxKind::LParen | SyntaxKind::SpliceOpen) {
                depth += 1;
            } else if kind == SyntaxKind::RParen {
                if depth == 0 {
                    break Ok(index);
                }
                depth -= 1;
            } else if matches!(kind, SyntaxKind::RBrace | SyntaxKind::TokensClose)
                || self.is_sync(token)
            {
                break Err(Some(index));
            }
            index += 1;
        };
        self.start_node(SyntaxKind::AttributeArgs);
        let result = match close {
            Ok(close) => {
                self.bump_through(close);
                let start = tokens
                    .get(open)
                    .map_or(self.previous_end, |token| token.range().start());
                Ok(TextRange::new(start, self.previous_end.max(start)))
            }
            Err(stop) => {
                self.bump_before(stop);
                Err(stop)
            }
        };
        self.finish_node();
        result.map_err(|stop| {
            let found = stop.and_then(|stop| tokens.get(stop)).copied();
            self.attribute_error(list, "`)`", found, None);
        })
    }

    /// Reports the first problem of the attribute list `list` (`E0021`):
    /// `expected` was expected where `found` (`None` for the end of the
    /// text) was found, with the help `help`. Characters that the lexer
    /// reported are not reported again, but they count as the first problem.
    fn attribute_error(
        &mut self,
        list: &mut AttributeList,
        expected: &str,
        found: Option<Token>,
        help: Option<&str>,
    ) {
        if std::mem::replace(&mut list.reported, true)
            || found.is_some_and(|token| token.kind() == SyntaxKind::Error)
        {
            return;
        }
        let range = self.label_range(found);
        let mut diagnostic = self.unexpected(expected, found, range);
        if let Some(help) = help {
            diagnostic = diagnostic.with_help(help);
        }
        self.diagnostics.push(diagnostic);
    }

    /// Skips the rest of a malformed attribute: the tokens up to the next
    /// synchronization point or the `}` that closes a class, or up to and
    /// including a `]` directly followed by `]`; braces and literals are
    /// skipped as units.
    fn skip_attribute_rest(&mut self) {
        while let Some(token) = self.peek() {
            let closes_class = self.level != Level::Top
                && matches!(token.kind(), SyntaxKind::RBrace | SyntaxKind::TokensClose);
            if self.is_sync(token) || closes_class {
                return;
            }
            let ends = is_punct(self.lexed, token, "]")
                && self
                    .peek_second()
                    .is_some_and(|second| is_punct(self.lexed, second, "]"));
            if ends {
                self.bump();
                self.bump();
                return;
            }
            self.bump_member_unit();
        }
    }

    /// Reports the attributes after the `export` keyword `export` (`E0021`,
    /// decision 0036, §3), the list `after`, with a suggested edit that moves
    /// them before `export`; they are still applied. Nothing is reported if
    /// the list is malformed, whose first problem was reported. The
    /// diagnostic counts as the first problem of the lists `before`.
    fn report_after_export(
        &mut self,
        export: Token,
        before: &mut [AttributeList],
        after: &AttributeList,
    ) {
        let Some(range) = after.range() else {
            return;
        };
        if after.reported
            || after
                .attributes
                .iter()
                .any(|attribute| !attribute.well_formed)
        {
            return;
        }
        for list in before.iter_mut() {
            list.reported = true;
        }
        let written: Vec<&str> = after
            .attributes
            .iter()
            .map(|attribute| attribute.text.as_str())
            .collect();
        let written = written.join(" ");
        // The edit removes the attributes and the trivia up to the next
        // token, and inserts them before `export`.
        let removed_end = self
            .peek()
            .map_or_else(|| range.end(), |token| token.range().start());
        let message = format!("move `{written}` before `export`");
        let suggestion = Suggestion::new(
            message.clone(),
            Edit::new(
                self.span(TextRange::empty(export.range().start())),
                format!("{written} "),
            ),
        )
        .with_edit(Edit::new(
            self.span(TextRange::new(
                range.start(),
                removed_end.max(range.start()),
            )),
            "",
        ));
        self.diagnostics.push(
            Diagnostic::error("attributes must come before `export`")
                .with_code(codes::UNEXPECTED_TOKEN)
                .with_primary_label_message(self.span(range), "after `export`")
                .with_help(message)
                .with_suggestion(suggestion),
        );
    }

    /// Reports an attribute list that no declaration follows, but `found`
    /// (`None` for the end of the text): a compile-time block, `init`, an
    /// import, a `project` declaration, the `}` that closes a class or the
    /// end of the text (`E0021`, decision 0036, §4).
    fn report_no_declaration(&mut self, found: Option<Token>) {
        if found.is_some_and(|token| token.kind() == SyntaxKind::Error) {
            return;
        }
        let range = match found {
            Some(token)
                if !matches!(token.kind(), SyntaxKind::RBrace | SyntaxKind::TokensClose) =>
            {
                token.range()
            }
            Some(_) | None => TextRange::empty(self.previous_end),
        };
        let found = found.map_or_else(
            || "the end of the file".to_owned(),
            |token| self.describe(Some(token)),
        );
        self.diagnostics.push(
            Diagnostic::error(format!(
                "expected a declaration after attributes, found {found}"
            ))
            .with_code(codes::UNEXPECTED_TOKEN)
            .with_primary_label_message(self.span(range), "expected a declaration")
            .with_help(NO_DECLARATION_HELP),
        );
    }

    /// Reports the well-formed attributes of `lists` at `position`
    /// (decision 0036, §4, §5, §14): on a declaration or member where
    /// attributes are not supported yet, each attribute that is not
    /// intrinsic (`E0023`, on the attribute), and on an operator or
    /// precedence declaration every attribute; elsewhere the arguments of
    /// each attribute (`E0023`, on the parentheses). Before a member that is
    /// itself not supported, nothing is reported.
    fn report_positions(&mut self, lists: &[AttributeList], position: Position) {
        for attribute in lists
            .iter()
            .flat_map(|list| &list.attributes)
            .filter(|attribute| attribute.well_formed)
        {
            let diagnostic = match position {
                Position::UnsupportedMember => None,
                Position::Grammar(declarations) => Some(codes::not_supported_yet(
                    format!("attributes on {declarations} are not supported yet"),
                    self.span(attribute.range),
                )),
                Position::NotSupported(declarations) if !attribute.intrinsic => {
                    Some(codes::not_supported_yet(
                        format!("attributes on {declarations} are not supported yet"),
                        self.span(attribute.range),
                    ))
                }
                Position::NotSupported(_) | Position::Class => {
                    attribute.arguments.map(|arguments| {
                        codes::not_supported_yet(
                            "attribute arguments are not supported yet",
                            self.span(arguments),
                        )
                    })
                }
            };
            self.diagnostics.extend(diagnostic);
        }
    }
}
