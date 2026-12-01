//! Losslessness and robustness of the lexer and the structural parser over
//! a corpus of valid, invalid and generated inputs: the concatenated token
//! texts and the CST text equal the input, the tokens and the CST are
//! well-formed and follow the trivia attachment rule, every diagnostic span
//! lies within the input, the CST structure does not depend on trivia, and
//! neither lexing nor parsing panics (a panic fails the test).
//!
//! Generated inputs come from a fixed-seed pseudo-random generator, so the
//! corpus is deterministic and failures are reproducible.
#![cfg(test)]

use backseat_base::{FileId, SourceMap, TextRange, TextSize};
use backseat_diagnostics::Severity;
use backseat_syntax::cst::{AstNode as _, Block};
use backseat_syntax::{Parse, SyntaxKind, SyntaxNode, lex, parse};

/// The Milestone 1 reference program `examples/answer.bs` (decision 0005).
const REFERENCE_PROGRAM: &str =
    "function answer() ~> I32 {\n    42\n}\n\nfunction main() ~> I32 {\n    answer()\n}\n";

/// Hand-written valid and invalid inputs.
const CORPUS: &[&str] = &[
    "",
    " ",
    "\n",
    "\r\n",
    "\r",
    "\r\r\n\n\r",
    "function",
    "_",
    "function main() ~> I32 {\r\n    answer()\r\n}\r\n",
    "function main() I32 { 42 }",
    "function main() ~> I32 { 1 + 2; }",
    "// comment",
    "// comment\r",
    "/* block */",
    "/* /* nested */ */",
    "/* /* unterminated */",
    "/*/",
    "/*",
    "*/",
    "~/* */>",
    "~>~>~~>>",
    "0x 0b102 0X1F 1__000 1_000_ 0x_FF 007 42u8 0x1g 42é 1.5",
    "0",
    "0_",
    "00",
    "0x_",
    "9999999999999999999999999999999999999999",
    "cafe\u{301} größe 数 _1 __",
    "\u{FEFF}",
    "\u{FEFF}\u{FEFF}",
    "a\u{FEFF}b",
    "€→🦀",
    "\u{0}\u{1}\u{7F}\u{85}\u{A0}\u{2028}\u{2029}\u{3000}",
    "// \u{202E} \u{2066}\n/* \u{202A}\r */",
    "٣ x٣ \u{301}",
    "!\"#$%&'()*+,-./:;<=>?@[\\]^_`{|}~",
    // Structural errors.
    "function answer() ~> I32 {\n    42\n\nfunction main() ~> I32 {\n    answer()\n}\n",
    "function main() ~> {\n    42\n}\n",
    "function main() {\n    42\n}\n",
    "function main(x, y: I32) ~> I32 { 42 }",
    "function main(x ~> I32 { 42 }",
    "function a() ~> I32 { 1 }\n+ 1 }\nfunction b() ~> I32 { 2 }\n",
    "function main() ~> I32 + 1 { 42 }",
    "function main() ~> I32 42 }\nfunction b() ~> I32 { 2 }",
    "function main(\nfunction b() ~> I32 { 2 }",
    "function function main() ~> I32 {}",
    "function main main() ~> I32 {}",
    "function ma€in() ~> I32 { 0x }",
    "function main) ~> }",
    "} } { { function",
    "// leading\nfunction/* a */answer/* b */(/* c */)/* d */~>/* e */I32/* f */{/* g */42/* h */}// i\n",
];

/// Lexes `text` in `file` and checks every invariant of the result.
fn check(file: FileId, text: &str) {
    let lexed = lex(file, text).unwrap();
    assert_eq!(lexed.text(), text);

    // Losslessness: the token texts concatenate to the input.
    let concatenated: String = lexed
        .tokens()
        .iter()
        .map(|&token| lexed.token_text(token))
        .collect();
    assert_eq!(concatenated, text, "not lossless");

    // The tokens are non-empty, contiguous and cover the input.
    let mut end = TextSize::new(0);
    for &token in lexed.tokens() {
        assert_eq!(token.range().start(), end, "gap or overlap in {text:?}");
        assert!(!token.range().is_empty(), "empty token in {text:?}");
        end = token.range().end();
    }
    assert_eq!(usize::from(end), text.len());

    // Every diagnostic is an error whose primary label lies within the input
    // on character boundaries.
    for diagnostic in lexed.diagnostics() {
        assert_eq!(diagnostic.severity(), Severity::Error);
        let span = diagnostic.primary_label().unwrap().span();
        assert_eq!(span.file(), file);
        let range = span.range();
        assert!(!range.is_empty(), "empty label in {text:?}");
        assert!(usize::from(range.end()) <= text.len());
        assert!(text.is_char_boundary(range.start().into()));
        assert!(text.is_char_boundary(range.end().into()));
    }

    // Lexing is deterministic.
    let again = lex(file, text).unwrap();
    assert_eq!(again.tokens(), lexed.tokens());
    assert_eq!(again.diagnostics(), lexed.diagnostics());

    check_cst(file, text);
}

/// Parses `text` in `file` and checks every invariant of the CST and the
/// diagnostics.
fn check_cst(file: FileId, text: &str) {
    let parse = parse(file, text).unwrap();
    let root = parse.syntax();
    assert_eq!(root.kind(), SyntaxKind::SourceFile);

    // Losslessness: the CST text is the input, and its tokens are the
    // lexer's tokens.
    assert_eq!(root.to_string(), text, "CST not lossless");
    let lexed = lex(file, text).unwrap();
    let cst_tokens: Vec<_> = root
        .descendants_with_tokens()
        .filter_map(rowan::NodeOrToken::into_token)
        .map(|token| (token.kind(), token.text_range()))
        .collect();
    let lexer_tokens: Vec<_> = lexed
        .tokens()
        .iter()
        .map(|token| (token.kind(), token.range()))
        .collect();
    assert_eq!(cst_tokens, lexer_tokens, "CST tokens differ in {text:?}");

    // Node and token kinds are used as intended, and the trivia attachment
    // rule holds.
    for element in root.descendants_with_tokens() {
        assert_eq!(element.kind().is_node(), element.as_node().is_some());
    }
    for node in root.descendants() {
        check_trivia_attachment(&node, text);
    }

    // The lexical diagnostics are included, and every diagnostic is an
    // error whose primary label lies within the input on character
    // boundaries, in order. Syntax diagnostics may have empty labels.
    let mut lexical = lexed.diagnostics().as_slice().to_vec();
    lexical.sort_by_key(|diagnostic| diagnostic.primary_label().unwrap().span().range().start());
    let mut lexical = lexical.iter().peekable();
    for diagnostic in parse.diagnostics() {
        if lexical.peek() == Some(&diagnostic) {
            lexical.next();
        }
    }
    assert_eq!(
        lexical.next(),
        None,
        "lexical diagnostic missing in {text:?}"
    );
    let mut previous_start = TextSize::new(0);
    for diagnostic in parse.diagnostics() {
        assert_eq!(diagnostic.severity(), Severity::Error);
        let span = diagnostic.primary_label().unwrap().span();
        assert_eq!(span.file(), file);
        let range = span.range();
        assert!(usize::from(range.end()) <= text.len());
        assert!(text.is_char_boundary(range.start().into()));
        assert!(text.is_char_boundary(range.end().into()));
        assert!(range.start() >= previous_start, "unordered in {text:?}");
        previous_start = range.start();
    }

    // Parsing is deterministic.
    let again = backseat_syntax::parse(file, text).unwrap();
    assert_eq!(again.green(), parse.green());
    assert_eq!(again.diagnostics(), parse.diagnostics());
}

/// Checks the trivia attachment rule for `node`: a token group may start
/// and end with trivia; every other node except the root starts with a
/// non-trivia token and ends with one, unless it ends with an unclosed body,
/// which extends to the end of the file.
fn check_trivia_attachment(node: &SyntaxNode, text: &str) {
    if matches!(node.kind(), SyntaxKind::SourceFile | SyntaxKind::TokenGroup) {
        return;
    }
    let mut tokens = node
        .descendants_with_tokens()
        .filter_map(rowan::NodeOrToken::into_token);
    let Some(first) = tokens.next() else {
        panic!("empty {:?} node in {text:?}", node.kind());
    };
    let last = tokens.last().unwrap_or_else(|| first.clone());
    assert!(
        !first.kind().is_trivia(),
        "{node:?} starts with trivia in {text:?}"
    );
    let unclosed_body = node
        .descendants()
        .filter_map(Block::cast)
        .any(|block| block.r_brace().is_none());
    if unclosed_body {
        assert_eq!(usize::from(node.text_range().end()), text.len());
    } else {
        assert!(
            !last.kind().is_trivia(),
            "{node:?} ends with trivia in {text:?}"
        );
    }
}

/// The structure of a CST without trivia: the node kinds (entered and left)
/// and the non-trivia tokens with their texts, in preorder.
fn skeleton(parse: &Parse) -> Vec<String> {
    parse
        .syntax()
        .preorder_with_tokens()
        .filter_map(|event| match event {
            rowan::WalkEvent::Enter(rowan::NodeOrToken::Node(node)) => {
                Some(format!("{:?}", node.kind()))
            }
            rowan::WalkEvent::Leave(rowan::NodeOrToken::Node(_)) => Some("end".to_owned()),
            rowan::WalkEvent::Enter(rowan::NodeOrToken::Token(token))
                if !token.kind().is_trivia() =>
            {
                Some(format!("{:?} {:?}", token.kind(), token.text()))
            }
            rowan::WalkEvent::Enter(rowan::NodeOrToken::Token(_))
            | rowan::WalkEvent::Leave(rowan::NodeOrToken::Token(_)) => None,
        })
        .collect()
}

/// Checks that the CST structure and the messages of the diagnostics
/// outside trivia do not change when every trivia token of `text` is
/// replaced by a single space (decision 0008, §7: which functions exist
/// depends only on non-trivia tokens).
fn check_trivia_independence(file: FileId, text: &str) {
    let lexed = lex(file, text).unwrap();
    let trivia: Vec<TextRange> = lexed
        .tokens()
        .iter()
        .filter(|token| token.kind().is_trivia())
        .map(|token| token.range())
        .collect();
    let canonical: String = lexed
        .tokens()
        .iter()
        .map(|&token| {
            if token.kind().is_trivia() {
                " "
            } else {
                lexed.token_text(token)
            }
        })
        .collect();
    let messages = |text: &str, trivia: &[TextRange]| -> Vec<String> {
        parse(file, text)
            .unwrap()
            .diagnostics()
            .iter()
            .filter(|diagnostic| {
                let range = diagnostic.primary_label().unwrap().span().range();
                !trivia
                    .iter()
                    .any(|token| !range.is_empty() && token.contains_range(range))
            })
            .map(|diagnostic| diagnostic.message().to_owned())
            .collect()
    };
    assert_eq!(
        skeleton(&parse(file, text).unwrap()),
        skeleton(&parse(file, &canonical).unwrap()),
        "{text:?}"
    );
    assert_eq!(
        messages(text, &trivia),
        messages(&canonical, &[]),
        "{text:?}"
    );
}

/// A file ID for the tests. The lexer only uses it for diagnostic spans, so
/// it need not belong to a file with the lexed text.
fn file_id() -> FileId {
    SourceMap::new().add("test.bs", "").unwrap()
}

/// Checks every prefix of `text` that ends on a character boundary.
fn check_prefixes(file: FileId, text: &str) {
    for (end, _) in text.char_indices().chain([(text.len(), ' ')]) {
        check(file, text.get(..end).unwrap());
    }
}

#[test]
fn every_prefix_of_the_reference_program() {
    let file = file_id();
    check_prefixes(file, REFERENCE_PROGRAM);
    check_prefixes(file, &REFERENCE_PROGRAM.replace('\n', "\r\n"));
}

#[test]
fn corpus_and_all_its_prefixes() {
    let file = file_id();
    for text in CORPUS {
        check_prefixes(file, text);
    }
}

#[test]
fn cst_structure_does_not_depend_on_trivia() {
    let file = file_id();
    for text in CORPUS.iter().copied().chain([REFERENCE_PROGRAM]) {
        for (end, _) in text.char_indices().chain([(text.len(), ' ')]) {
            check_trivia_independence(file, text.get(..end).unwrap());
        }
    }
}

/// A xorshift64 pseudo-random generator with a fixed seed.
struct Rng(u64);

impl Rng {
    /// The next pseudo-random number.
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    /// A pseudo-random index below `len`.
    fn below(&mut self, len: usize) -> usize {
        usize::try_from(self.next() % u64::try_from(len).unwrap()).unwrap()
    }
}

/// Fragments that exercise the lexer's decisions, combined at random.
const FRAGMENTS: &[&str] = &[
    "function", "main", "_", "a", "Z", "é", "e", "\u{301}", "数", "0", "1", "7", "9", "0x", "0o",
    "0b", "0X", "f", "u8", "__", "/", "*", "/*", "*/", "//", "~", ">", "~>", "(", ")", "{", "}",
    ",", ".", "+", ";", " ", "\t", "\n", "\r", "\r\n", "\u{FEFF}", "\u{202E}", "\u{A0}", "€", "🦀",
    "\u{0}", "٣",
];

#[test]
fn generated_fragment_sequences() {
    let file = file_id();
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    for _ in 0..5_000 {
        let len = rng.below(24);
        let text: String = (0..len)
            .map(|_| FRAGMENTS[rng.below(FRAGMENTS.len())])
            .collect();
        check(file, &text);
    }
}

/// Fragments of function declarations, combined at random to produce
/// inputs close to valid declarations.
const STRUCTURAL_FRAGMENTS: &[&str] = &[
    "function",
    " ",
    " ",
    "\n",
    "main",
    "I32",
    "(",
    ")",
    "~>",
    "{",
    "}",
    "42",
    "answer()",
    "+",
    ",",
    "_",
    "// c\n",
    "/* c */",
    "€",
    "function main() ~> I32 {",
    "function f() ~> I32 { 1 }",
];

#[test]
fn generated_structural_sequences() {
    let file = file_id();
    let mut rng = Rng(0xD1B5_4A32_D192_ED03);
    for _ in 0..5_000 {
        let len = rng.below(16);
        let text: String = (0..len)
            .map(|_| STRUCTURAL_FRAGMENTS[rng.below(STRUCTURAL_FRAGMENTS.len())])
            .collect();
        check(file, &text);
        check_trivia_independence(file, &text);
    }
}

#[test]
fn generated_arbitrary_characters() {
    let file = file_id();
    let mut rng = Rng(0x2545_F491_4F6C_DD1D);
    for _ in 0..5_000 {
        let len = rng.below(16);
        let text: String = (0..len)
            .map(|_| {
                // Mostly ASCII, sometimes any Unicode scalar value.
                let raw = if rng.below(4) == 0 {
                    u32::try_from(rng.next() % 0x11_0000).unwrap()
                } else {
                    u32::try_from(rng.next() % 0x80).unwrap()
                };
                char::from_u32(raw).unwrap_or('\u{FFFD}')
            })
            .collect();
        check(file, &text);
    }
}

#[test]
fn large_inputs_do_not_overflow_the_stack() {
    let file = file_id();
    check(file, &"/*".repeat(100_000));
    check(
        file,
        &format!("{}{}", "/*".repeat(100_000), "*/".repeat(100_000)),
    );
    check(file, &"9".repeat(100_000));
    check(file, &format!("0x{}", "_".repeat(100_000)));
    check(file, &"€".repeat(100_000));
    check(file, &"x".repeat(100_000));
    check(file, &"\r".repeat(100_000));
    check(
        file,
        &format!("function main() ~> I32 {}", "{".repeat(100_000)),
    );
    check(file, &"}".repeat(100_000));
    check(file, &"function ".repeat(100_000));
    check(file, &format!("function main({}", "(".repeat(100_000)));
    check(file, &"function main() ~> I32 {}\n".repeat(10_000));
}
