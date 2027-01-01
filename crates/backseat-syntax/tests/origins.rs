//! The entry point for tokens with origins (decision 0021 §8): `parse_with_origins` parses
//! tokens that come from several places of a file, as a splice creates them, and maps the
//! ranges of the CST and the labels of its diagnostics to the tokens' origins.
#![cfg(test)]

use backseat_base::{FileId, SourceMap, Span, TextRange, TextSize};
use backseat_syntax::cst::{AstNode as _, Expr};
use backseat_syntax::{
    Fragment, Parse, SyntaxElement, SyntaxKind, TokenOrigin, lex, parse, parse_with_origins,
};

/// Three literals: the first with a splice, the second with a stray operator, the third with
/// an incomplete function.
const TEXT: &str = "`{ function f() ~> I32 { $(x) } }`\n`{ + }`\n`{ function g() ~> I32 }`\n";

/// A token of a literal: its kind, text and span.
type Written = (SyntaxKind, String, Span);

/// The file of [`TEXT`] and its literals: the span of each and its contents.
struct Fixture {
    /// The source map that holds the file.
    sources: SourceMap,
    /// The file.
    file: FileId,
    /// The span of each literal and its tokens between the delimiters.
    literals: Vec<(Span, Vec<Written>)>,
}

impl Fixture {
    /// Lexes [`TEXT`].
    fn new() -> Self {
        let mut sources = SourceMap::new();
        let file = sources.add("origins.bs", TEXT).unwrap();
        let lexed = lex(file, TEXT).unwrap();
        let mut literals = Vec::new();
        let mut current: Option<(TextSize, Vec<Written>)> = None;
        for &token in lexed.tokens() {
            let span = Span::new(file, token.range());
            let kind = token.kind();
            if kind == SyntaxKind::TokensOpen {
                current = Some((token.range().start(), Vec::new()));
            } else if kind == SyntaxKind::TokensClose {
                let (start, tokens) = current.take().unwrap();
                let span = Span::new(file, TextRange::new(start, token.range().end()));
                literals.push((span, tokens));
            } else if let Some((_, tokens)) = &mut current {
                tokens.push((kind, lexed.token_text(token).to_owned(), span));
            }
        }
        Self {
            sources,
            file,
            literals,
        }
    }

    /// The text of `span`.
    fn text(&self, span: Span) -> &str {
        self.sources.resolve(span).unwrap()
    }

    /// The tokens of the literal `index`, each written in it.
    fn written(&self, index: usize) -> Vec<(SyntaxKind, String, TokenOrigin)> {
        let (literal, tokens) = &self.literals[index];
        tokens
            .iter()
            .map(|(kind, text, span)| (*kind, text.clone(), TokenOrigin::written(*span, *literal)))
            .collect()
    }

    /// The span of the splice `$(x)` of the first literal.
    fn splice(&self) -> Span {
        let start = TEXT.find("$(x)").unwrap();
        Span::new(
            self.file,
            TextRange::new(
                TextSize::try_from(start).unwrap(),
                TextSize::try_from(start + 4).unwrap(),
            ),
        )
    }

    /// The tokens of the first literal with its splice replaced by `value`.
    fn spliced(
        &self,
        value: Vec<(SyntaxKind, String, TokenOrigin)>,
    ) -> Vec<(SyntaxKind, String, TokenOrigin)> {
        let tokens = self.written(0);
        let open = tokens
            .iter()
            .position(|(kind, ..)| *kind == SyntaxKind::SpliceOpen)
            .unwrap();
        let mut result = tokens[..open].to_vec();
        result.extend(value);
        result.extend_from_slice(&tokens[open + 3..]);
        result
    }

    /// The closer `` }` `` of the literal `index`.
    fn closer(&self, index: usize) -> Span {
        let range = self.literals[index].0.range();
        Span::new(
            self.file,
            TextRange::new(range.end() - TextSize::new(2), range.end()),
        )
    }

    /// Parses `tokens` as declarations, with the closer of the literal `end` as their end.
    fn parse(&self, tokens: &[(SyntaxKind, String, TokenOrigin)], end: usize) -> Parse {
        parse_with_origins(
            self.file,
            tokens
                .iter()
                .map(|(kind, text, origin)| (*kind, text.as_str(), *origin)),
            Some(self.closer(end)),
            Fragment::Declarations,
            &backseat_syntax::OperatorEnvironment::new(),
        )
        .unwrap()
    }

    /// The message, labeled text and label position of each diagnostic of `parse`.
    fn diagnostics(&self, parse: &Parse) -> Vec<(String, String, u32)> {
        parse
            .diagnostics()
            .iter()
            .map(|diagnostic| {
                let label = diagnostic.primary_label().unwrap().span();
                (
                    diagnostic.message().to_owned(),
                    self.text(label).to_owned(),
                    u32::from(label.range().start()),
                )
            })
            .collect()
    }
}

/// The tail expression of the first function of `parse`.
fn tail(parse: &Parse) -> Expr {
    parse
        .source_file()
        .functions()
        .next()
        .unwrap()
        .body()
        .unwrap()
        .tail_expression()
        .unwrap()
}

#[test]
fn a_taken_over_token_keeps_its_span_and_records_its_splice() {
    let file = Fixture::new();
    let (other, tokens) = &file.literals[1];
    let (_, text, span) = tokens
        .iter()
        .find(|(kind, ..)| !kind.is_trivia())
        .unwrap()
        .clone();
    // `+` taken over from the second literal by the splice: the tail is a stray operator.
    let origin = TokenOrigin::written(span, *other).taken_over(file.splice(), file.literals[0].0);
    assert_eq!(origin.span(), Some(span));
    assert_eq!(origin.literal(), Some(*other));
    assert_eq!(origin.splice(), Some(file.splice()));
    let parse = file.parse(&file.spliced(vec![(SyntaxKind::Punct, text, origin)]), 0);
    assert_eq!(parse.offset(), TextSize::new(0));
    // The diagnostic points into the other literal.
    let [(message, labeled, _)] = &file.diagnostics(&parse)[..] else {
        panic!("expected one diagnostic: {:?}", parse.diagnostics());
    };
    assert_eq!(message, "unknown operator `+`");
    assert_eq!(labeled, "+");
    // The function runs from its first to its last token, which lie in the first literal.
    let function = parse.source_file().functions().next().unwrap();
    let span = parse.span(function.syntax().text_range()).unwrap();
    assert_eq!(file.text(span), "function f() ~> I32 { $(x) }");
    // The operator is the token in the other literal; its splice is recorded.
    let range = parse
        .syntax()
        .descendants_with_tokens()
        .filter_map(SyntaxElement::into_token)
        .find(|token| token.kind() == SyntaxKind::Punct)
        .unwrap()
        .text_range();
    assert_eq!(file.text(parse.span(range).unwrap()), "+");
    assert_eq!(parse.span_map().splice(range), Some(file.splice()));
    assert_eq!(
        parse.span_map().splice(function.syntax().text_range()),
        None
    );
}

#[test]
fn tokens_that_splices_place_next_to_each_other_stay_separate_tokens() {
    // Decision 0032, §1: a `-` from one splice next to a `-` from another is never the run
    // `--`; the tokens are not lexed again.
    let file = Fixture::new();
    let origin = TokenOrigin::created(file.splice(), file.literals[0].0);
    let minus = (SyntaxKind::Punct, "-".to_owned(), origin);
    let parse = file.parse(&file.spliced(vec![minus.clone(), minus]), 0);
    let operators: Vec<_> = parse
        .syntax()
        .descendants_with_tokens()
        .filter_map(SyntaxElement::into_token)
        .filter(|token| token.kind() == SyntaxKind::Punct)
        .map(|token| token.text().to_owned())
        .collect();
    assert_eq!(operators, ["-", "-"]);
    let [(message, labeled, _)] = &file.diagnostics(&parse)[..] else {
        panic!("expected one diagnostic: {:?}", parse.diagnostics());
    };
    assert_eq!(message, "unknown operator `-`");
    assert_eq!(labeled, "$(x)");
}

#[test]
fn a_created_token_has_the_span_of_its_splice() {
    let file = Fixture::new();
    let origin = TokenOrigin::created(file.splice(), file.literals[0].0);
    let parse = file.parse(
        &file.spliced(vec![(SyntaxKind::IntLiteral, "1".to_owned(), origin)]),
        0,
    );
    assert!(parse.diagnostics().is_empty());
    let range = tail(&parse).syntax().text_range();
    assert_eq!(file.text(parse.span(range).unwrap()), "$(x)");
    // An empty range inside a created token is the start of the splice.
    let start = parse.span(TextRange::empty(range.start())).unwrap();
    assert_eq!(
        start.range(),
        TextRange::empty(file.splice().range().start())
    );
}

#[test]
fn a_node_from_several_literals_has_its_first_tokens_span() {
    let file = Fixture::new();
    // `function g() ~> I32` from the third literal, then the body of the first.
    let mut tokens: Vec<_> = file.written(2).into_iter().skip(1).collect();
    tokens.pop();
    let body = file.written(0);
    let open = body
        .iter()
        .position(|(kind, ..)| *kind == SyntaxKind::LBrace)
        .unwrap();
    tokens.push((
        SyntaxKind::Whitespace,
        " ".to_owned(),
        TokenOrigin::without_span(),
    ));
    tokens.extend_from_slice(&body[open..=open]);
    tokens.push((
        SyntaxKind::IntLiteral,
        "2".to_owned(),
        TokenOrigin::created(file.splice(), file.literals[0].0),
    ));
    // After `{`: the whitespace and the splice `$(x)`.
    tokens.extend(body.into_iter().skip(open + 5));
    let parse = file.parse(&tokens, 0);
    assert!(parse.diagnostics().is_empty(), "{:?}", parse.diagnostics());
    let function = parse.source_file().functions().next().unwrap();
    let span = parse.span(function.syntax().text_range()).unwrap();
    assert_eq!(file.text(span), "function");
}

#[test]
fn the_end_of_tokens_taken_over_is_the_closer_of_the_creating_literal() {
    let file = Fixture::new();
    // The tokens of the incomplete function of the third literal, taken over by a splice of
    // the first: the missing body is reported at the closer of the first.
    let tokens: Vec<_> = file
        .written(2)
        .into_iter()
        .map(|(kind, text, origin)| {
            (
                kind,
                text,
                origin.taken_over(file.splice(), file.literals[0].0),
            )
        })
        .collect();
    let parse = file.parse(&tokens, 0);
    let [(message, _, start)] = &file.diagnostics(&parse)[..] else {
        panic!("expected one diagnostic: {:?}", parse.diagnostics());
    };
    assert_eq!(message, "expected `{`, found end of file");
    assert_eq!(*start, u32::from(file.closer(0).range().start()));
    // Written in the literal of the end, it is reported after its last token, as for a
    // literal.
    let parse = file.parse(&file.written(2), 2);
    let [(_, labeled, start)] = &file.diagnostics(&parse)[..] else {
        panic!("expected one diagnostic: {:?}", parse.diagnostics());
    };
    assert_eq!(labeled, "");
    let after = TEXT.find("I32 }`\n").unwrap() + 3;
    assert_eq!(usize::try_from(*start).unwrap(), after);
}

#[test]
fn tokens_without_spans_have_none() {
    let file = Fixture::new();
    let tokens = [
        (
            SyntaxKind::FunctionKw,
            "function".to_owned(),
            TokenOrigin::without_span(),
        ),
        (
            SyntaxKind::Whitespace,
            " ".to_owned(),
            TokenOrigin::without_span(),
        ),
        (
            SyntaxKind::Ident,
            "h".to_owned(),
            TokenOrigin::without_span(),
        ),
    ];
    let parse = parse_with_origins(
        file.file,
        tokens.iter().map(|(k, t, o)| (*k, t.as_str(), *o)),
        None,
        Fragment::Declarations,
        &backseat_syntax::OperatorEnvironment::new(),
    )
    .unwrap();
    let function = parse.source_file().functions().next().unwrap();
    assert_eq!(parse.span(function.syntax().text_range()), None);
    assert_eq!(
        parse.span_map().splice(function.syntax().text_range()),
        None
    );
    // The diagnostic without a span keeps its range in the CST.
    let label = parse
        .diagnostics()
        .iter()
        .next()
        .unwrap()
        .primary_label()
        .unwrap()
        .span();
    assert_eq!(label.file(), file.file);
    assert_eq!(usize::from(label.range().start()), "function h".len());
}

#[test]
fn members_are_parsed_as_a_class_body() {
    let file = Fixture::new();
    let (literal, _) = file.literals[0];
    let span = Span::new(
        file.file,
        TextRange::new(TextSize::new(3), TextSize::new(4)),
    );
    let tokens = [
        (SyntaxKind::Ident, "x", TokenOrigin::written(span, literal)),
        (SyntaxKind::Punct, ":", TokenOrigin::written(span, literal)),
        (
            SyntaxKind::Ident,
            "I32",
            TokenOrigin::written(span, literal),
        ),
        (
            SyntaxKind::Semicolon,
            ";",
            TokenOrigin::written(span, literal),
        ),
    ];
    let parse = parse_with_origins(
        file.file,
        tokens,
        None,
        Fragment::Members,
        &backseat_syntax::OperatorEnvironment::new(),
    )
    .unwrap();
    assert!(parse.diagnostics().is_empty(), "{:?}", parse.diagnostics());
    assert_eq!(parse.members().unwrap().members().count(), 1);
}

#[test]
fn a_parsed_file_maps_ranges_by_its_offset() {
    let mut sources = SourceMap::new();
    let file = sources
        .add("plain.bs", "function main() ~> I32 { 0 }")
        .unwrap();
    let parse = parse(file, "function main() ~> I32 { 0 }").unwrap();
    let range = TextRange::new(TextSize::new(9), TextSize::new(13));
    assert_eq!(parse.span(range), Some(Span::new(file, range)));
    assert_eq!(parse.span_map().file(), file);
    assert_eq!(parse.span_map().offset(), TextSize::new(0));
    assert_eq!(parse.span_map().splice(range), None);
}
