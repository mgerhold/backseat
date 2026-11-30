//! Losslessness and robustness of the lexer over a corpus of valid, invalid
//! and generated inputs: the concatenated token texts equal the input, the
//! tokens are well-formed, every diagnostic span lies within the input, and
//! lexing does not panic (a panic fails the test).
//!
//! Generated inputs come from a fixed-seed pseudo-random generator, so the
//! corpus is deterministic and failures are reproducible.
#![cfg(test)]

use backseat_base::{FileId, SourceMap, TextSize};
use backseat_diagnostics::Severity;
use backseat_syntax::lex;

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
}
