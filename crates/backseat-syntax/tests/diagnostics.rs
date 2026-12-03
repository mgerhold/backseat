//! One test per lexical diagnostic of decision 0005: each checks the
//! message, the primary label span and, where relevant, the help texts and
//! notes, and that lexing continues after the error.
#![cfg(test)]

use backseat_base::{FileId, SourceMap, TextRange, TextSize};
use backseat_diagnostics::{Diagnostic, DiagnosticCode, Severity};
use backseat_syntax::{SyntaxKind, lex};

/// A lexical diagnostic, reduced to the parts the tests check.
#[derive(Debug, PartialEq, Eq)]
struct Reported {
    /// The message.
    message: String,
    /// The byte range of the primary label.
    range: (u32, u32),
    /// The text covered by the primary label.
    label_text: String,
}

/// Lexes `text` and returns its diagnostics, after checking that every
/// diagnostic is an error with a primary label in the lexed file.
fn diagnostics(text: &str) -> Vec<Diagnostic> {
    let mut sources = SourceMap::new();
    let file = sources.add("test.bs", text).unwrap();
    let lexed = lex(file, text).unwrap();
    let diagnostics = lexed.diagnostics().as_slice().to_vec();
    for diagnostic in &diagnostics {
        assert_eq!(diagnostic.severity(), Severity::Error);
        assert_eq!(diagnostic.primary_label().unwrap().span().file(), file);
    }
    diagnostics
}

/// Reduces a diagnostic of `text` to its checked parts.
fn reported(text: &str, diagnostic: &Diagnostic) -> Reported {
    let range = diagnostic.primary_label().unwrap().span().range();
    let start = u32::from(range.start());
    let end = u32::from(range.end());
    Reported {
        message: diagnostic.message().to_owned(),
        range: (start, end),
        label_text: text.get(start as usize..end as usize).unwrap().to_owned(),
    }
}

/// Lexes `text`, asserts that it produces exactly one diagnostic and returns
/// that diagnostic.
fn single(text: &str) -> Diagnostic {
    let diagnostics = diagnostics(text);
    let [diagnostic] = diagnostics.as_slice() else {
        panic!("expected exactly one diagnostic for {text:?}, got {diagnostics:#?}");
    };
    diagnostic.clone()
}

/// Asserts that `text` produces exactly one diagnostic with `message` whose
/// primary label covers `label_text` at byte offset `start`.
fn assert_single(text: &str, message: &str, start: u32, label_text: &str) -> Diagnostic {
    let diagnostic = single(text);
    let end = start + u32::try_from(label_text.len()).unwrap();
    assert_eq!(
        reported(text, &diagnostic),
        Reported {
            message: message.to_owned(),
            range: (start, end),
            label_text: label_text.to_owned(),
        },
        "{text:?}"
    );
    diagnostic
}

/// The non-trivia token kinds of `text`.
fn kinds(text: &str) -> Vec<SyntaxKind> {
    let mut sources = SourceMap::new();
    let file: FileId = sources.add("test.bs", text).unwrap();
    lex(file, text)
        .unwrap()
        .tokens()
        .iter()
        .map(|token| token.kind())
        .filter(|kind| !kind.is_trivia())
        .collect()
}

// Whitespace and unexpected characters (decision 0005, §2 and §7).

#[test]
fn byte_order_mark_at_the_start() {
    let diagnostic = assert_single(
        "\u{FEFF}function",
        "byte order mark is not allowed",
        0,
        "\u{FEFF}",
    );
    assert_eq!(
        diagnostic.help(),
        ["save the file as UTF-8 without a byte order mark"]
    );
    assert_eq!(
        kinds("\u{FEFF}function"),
        [SyntaxKind::Error, SyntaxKind::FunctionKw]
    );
    // The byte order mark is its own token even before other unexpected
    // characters.
    assert_eq!(kinds("\u{FEFF}€"), [SyntaxKind::Error, SyntaxKind::Error]);
}

#[test]
fn byte_order_mark_elsewhere_is_an_unexpected_character() {
    assert_single("a \u{FEFF}", "unexpected character U+FEFF", 2, "\u{FEFF}");
}

#[test]
fn byte_order_mark_in_a_comment_is_allowed() {
    assert_eq!(diagnostics("// \u{FEFF}\n/* \u{FEFF} */"), []);
}

#[test]
fn unexpected_character() {
    let diagnostic = assert_single("a € b", "unexpected character `€` (U+20AC)", 2, "€");
    assert_eq!(diagnostic.help(), Vec::<String>::new());
    assert_eq!(
        kinds("a € b"),
        [SyntaxKind::Ident, SyntaxKind::Error, SyntaxKind::Ident]
    );
}

#[test]
fn run_of_unexpected_characters_is_one_error() {
    assert_single(
        "x€→🦀(",
        "unexpected characters `€` (U+20AC), `→` (U+2192), `🦀` (U+1F980)",
        1,
        "€→🦀",
    );
    assert_eq!(
        kinds("x€→🦀("),
        [SyntaxKind::Ident, SyntaxKind::Error, SyntaxKind::LParen]
    );
    assert_single(
        "€€€€€",
        "unexpected characters `€` (U+20AC), `€` (U+20AC), `€` (U+20AC), `€` (U+20AC), …",
        0,
        "€€€€€",
    );
}

/// The message of a lone `\r`, inside and outside comments.
const LONE_CARRIAGE_RETURN: &str = "lone carriage return; use `\\n` or `\\r\\n` line endings";

/// The help text of a lone `\r`.
const LONE_CARRIAGE_RETURN_HELP: &str =
    "a carriage return (U+000D) is only allowed directly before a line feed (U+000A)";

#[test]
fn lone_carriage_return() {
    let diagnostic = assert_single("a\rb", LONE_CARRIAGE_RETURN, 1, "\r");
    assert_eq!(diagnostic.help(), [LONE_CARRIAGE_RETURN_HELP]);
    assert_eq!(
        kinds("a\rb"),
        [SyntaxKind::Ident, SyntaxKind::Error, SyntaxKind::Ident]
    );
    assert_single("a\r", LONE_CARRIAGE_RETURN, 1, "\r");
    assert_single("a\r\r\n", LONE_CARRIAGE_RETURN, 1, "\r");
    assert_eq!(diagnostics("a\r\nb\r\n"), []);
}

#[test]
fn each_lone_carriage_return_is_its_own_error() {
    let text = "\r\r";
    let reported: Vec<_> = diagnostics(text)
        .iter()
        .map(|d| reported(text, d))
        .collect();
    let expected = |start| Reported {
        message: LONE_CARRIAGE_RETURN.to_owned(),
        range: (start, start + 1),
        label_text: "\r".to_owned(),
    };
    assert_eq!(reported, [expected(0), expected(1)]);
    assert_eq!(kinds(text), [SyntaxKind::Error, SyntaxKind::Error]);
}

#[test]
fn lone_carriage_return_ends_a_run_of_unexpected_characters() {
    let text = "€\r→";
    let messages: Vec<_> = diagnostics(text)
        .iter()
        .map(|d| d.message().to_owned())
        .collect();
    assert_eq!(
        messages,
        [
            "unexpected character `€` (U+20AC)",
            LONE_CARRIAGE_RETURN,
            "unexpected character `→` (U+2192)",
        ]
    );
    assert_eq!(
        kinds(text),
        [SyntaxKind::Error, SyntaxKind::Error, SyntaxKind::Error]
    );
}

#[test]
fn non_ascii_whitespace() {
    for (text, message) in [
        ("a\u{A0}b", "unexpected character U+00A0"),
        ("a\u{C}b", "unexpected character U+000C"),
        ("a\u{B}b", "unexpected character U+000B"),
        ("a\u{85}b", "unexpected character U+0085"),
        ("a\u{2028}b", "unexpected character U+2028"),
        ("a\u{2029}b", "unexpected character U+2029"),
        ("a\u{3000}b", "unexpected character U+3000"),
    ] {
        let label = text.trim_start_matches('a').trim_end_matches('b');
        let diagnostic = assert_single(text, message, 1, label);
        assert_eq!(
            diagnostic.help(),
            ["only space, tab, `\\n` and `\\r\\n` are whitespace in Backseat source"]
        );
    }
}

#[test]
fn ascii_control_characters() {
    assert_single("a\u{0}b", "unexpected character U+0000", 1, "\u{0}");
    assert_single("a\u{7F}b", "unexpected character U+007F", 1, "\u{7F}");
    assert_single("a\u{1B}b", "unexpected character U+001B", 1, "\u{1B}");
}

#[test]
fn non_ascii_digit_cannot_start_a_literal() {
    assert_single("٣", "unexpected character `٣` (U+0663)", 0, "٣");
    // As an identifier continuation it is fine.
    assert_eq!(diagnostics("x٣"), []);
}

// Comments (decision 0005, §1).

#[test]
fn lone_carriage_return_in_a_line_comment() {
    let diagnostic = assert_single("// a\rb\nx", LONE_CARRIAGE_RETURN, 4, "\r");
    assert_eq!(diagnostic.help(), [LONE_CARRIAGE_RETURN_HELP]);
    // The comment continues across the `\r`.
    assert_eq!(kinds("// a\rb\nx"), [SyntaxKind::Ident]);
}

#[test]
fn lone_carriage_return_in_a_block_comment() {
    let diagnostic = assert_single("/* a\r */", LONE_CARRIAGE_RETURN, 4, "\r");
    assert_eq!(diagnostic.help(), [LONE_CARRIAGE_RETURN_HELP]);
    assert_eq!(diagnostics("/* a\r\n */"), []);
}

#[test]
fn bidirectional_formatting_characters_in_comments() {
    for c in ('\u{202A}'..='\u{202E}').chain('\u{2066}'..='\u{2069}') {
        let text = format!("// {c}\n");
        let diagnostic = assert_single(
            &text,
            &format!(
                "bidirectional formatting character U+{:04X} in a comment",
                u32::from(c)
            ),
            3,
            &c.to_string(),
        );
        assert_eq!(
            diagnostic.notes(),
            [
                "bidirectional formatting characters can make source text appear different \
                 from how the compiler reads it (CVE-2021-42574)"
            ]
        );
    }
}

#[test]
fn each_bidirectional_formatting_character_has_its_own_diagnostic() {
    let text = "/* \u{202E}x\u{2066} */ y";
    let diagnostics = diagnostics(text);
    let reported: Vec<_> = diagnostics.iter().map(|d| reported(text, d)).collect();
    assert_eq!(
        reported,
        [
            Reported {
                message: "bidirectional formatting character U+202E in a comment".to_owned(),
                range: (3, 6),
                label_text: "\u{202E}".to_owned(),
            },
            Reported {
                message: "bidirectional formatting character U+2066 in a comment".to_owned(),
                range: (7, 10),
                label_text: "\u{2066}".to_owned(),
            },
        ]
    );
    assert_eq!(kinds(text), [SyntaxKind::Ident]);
}

#[test]
fn bidirectional_formatting_character_outside_a_comment() {
    assert_single("a\u{202E}", "unexpected character U+202E", 1, "\u{202E}");
}

#[test]
fn unterminated_block_comment() {
    let diagnostic = assert_single("x /* abc", "unterminated block comment", 2, "/*");
    assert_eq!(diagnostic.help(), ["close the comment with `*/`"]);
    assert_eq!(kinds("x /* abc"), [SyntaxKind::Ident]);
}

#[test]
fn unterminated_nested_block_comment_is_labeled_at_the_outermost_opening() {
    assert_single("/* /* */", "unterminated block comment", 0, "/*");
    assert_single("a /* /* /* */ */", "unterminated block comment", 2, "/*");
    assert_single("/*/", "unterminated block comment", 0, "/*");
}

// Identifiers (decision 0005, §3).

#[test]
fn identifier_not_in_nfc() {
    let text = "cafe\u{301} x";
    let diagnostic = assert_single(
        text,
        "identifier `cafe\u{301}` is not in Unicode Normalization Form C",
        0,
        "cafe\u{301}",
    );
    assert_eq!(
        diagnostic.help(),
        ["write it in its NFC form `café` (U+0063 U+0061 U+0066 U+00E9)"]
    );
    assert_eq!(
        diagnostic.notes(),
        ["it is written as U+0063 U+0061 U+0066 U+0065 U+0301"]
    );
    assert_eq!(kinds(text), [SyntaxKind::Ident, SyntaxKind::Ident]);
    assert_eq!(diagnostics("café"), []);
}

// Integer literals (decision 0005, §6).

#[test]
fn uppercase_prefix() {
    assert_single("0X1F", "uppercase prefix `0X`; use `0x`", 0, "0X");
    assert_single("0O7", "uppercase prefix `0O`; use `0o`", 0, "0O");
    assert_single("x 0B1", "uppercase prefix `0B`; use `0b`", 2, "0B");
}

#[test]
fn missing_digits() {
    assert_single("0x", "missing digits after `0x`", 0, "0x");
    assert_single("0o", "missing digits after `0o`", 0, "0o");
    assert_single(" 0b)", "missing digits after `0b`", 1, "0b");
}

#[test]
fn misplaced_digit_separator() {
    let message = "`_` is only allowed between digits";
    assert_single("1__000", message, 1, "_");
    assert_single("1_000_", message, 5, "_");
    assert_single("0x_FF", message, 2, "_");
}

#[test]
fn leading_zeros() {
    let diagnostic = assert_single(
        "007",
        "leading zeros are not allowed in decimal literals; use `0o7` for an octal value",
        0,
        "007",
    );
    assert_eq!(diagnostic.help(), ["use `7` for a decimal value"]);

    let diagnostic = assert_single(
        "x 08",
        "leading zeros are not allowed in decimal literals",
        2,
        "08",
    );
    assert_eq!(diagnostic.help(), ["use `8` instead"]);

    let diagnostic = assert_single(
        "00",
        "leading zeros are not allowed in decimal literals",
        0,
        "00",
    );
    assert_eq!(diagnostic.help(), ["use `0` instead"]);

    assert_single(
        "0_1",
        "leading zeros are not allowed in decimal literals; use `0o1` for an octal value",
        0,
        "0_1",
    );
}

#[test]
fn invalid_digit_for_the_base() {
    assert_single("0b102", "invalid digit `2` in binary literal", 4, "2");
    assert_single("0o78", "invalid digit `8` in octal literal", 3, "8");
}

#[test]
fn unsupported_suffix() {
    let message = "integer literal suffixes are not supported";
    assert_single("42u8", message, 2, "u8");
    assert_single("12abc", message, 2, "abc");
    assert_single("0x1g", message, 3, "g");
    assert_single("42é", message, 2, "é");
}

#[test]
fn malformed_literal_is_one_token() {
    for text in ["0b102", "0x", "12abc", "42u8", "0X1F", "1__000", "007"] {
        assert_eq!(kinds(text), [SyntaxKind::IntLiteral], "{text}");
    }
    // A literal never contains `.`.
    assert_eq!(
        kinds("1.5"),
        [
            SyntaxKind::IntLiteral,
            SyntaxKind::Punct,
            SyntaxKind::IntLiteral
        ]
    );
}

#[test]
fn out_of_range_literals_are_not_lexical_errors() {
    assert_eq!(
        diagnostics("2147483648 0xFFFF_FFFF 123456789012345678901234567890"),
        []
    );
}

// Recovery.

#[test]
fn lexing_continues_after_errors() {
    let text = "€ 0x /* \u{202E} */ 42u8 cafe\u{301} /*";
    let diagnostics = diagnostics(text);
    let messages: Vec<_> = diagnostics.iter().map(Diagnostic::message).collect();
    assert_eq!(
        messages,
        [
            "unexpected character `€` (U+20AC)",
            "missing digits after `0x`",
            "bidirectional formatting character U+202E in a comment",
            "integer literal suffixes are not supported",
            "identifier `cafe\u{301}` is not in Unicode Normalization Form C",
            "unterminated block comment",
        ]
    );
}

#[test]
fn valid_reference_program_has_no_diagnostics() {
    let text =
        "function answer() ~> I32 {\n    42\n}\n\nfunction main() ~> I32 {\n    answer()\n}\n";
    assert_eq!(diagnostics(text), []);
}

#[test]
fn spans_refer_to_the_given_file() {
    let mut sources = SourceMap::new();
    sources.add("first.bs", "").unwrap();
    let second = sources.add("second.bs", "€").unwrap();
    let lexed = lex(second, "€").unwrap();
    let span = lexed.diagnostics().as_slice()[0]
        .primary_label()
        .unwrap()
        .span();
    assert_eq!(span.file(), second);
    assert_eq!(
        span.range(),
        TextRange::new(TextSize::new(0), TextSize::new(3))
    );
}

#[test]
fn diagnostics_have_the_code_of_their_cause() {
    let cases = [
        ("a € b", "E0014"),
        ("a €§ b", "E0014"),
        ("0X1F", "E0015"),
        ("0x", "E0015"),
        ("1__000", "E0015"),
        ("017", "E0015"),
        ("019", "E0015"),
        ("0b102", "E0015"),
        ("42u8", "E0023"),
        ("x /* abc", "E0016"),
        ("a\rb", "E0017"),
        ("// a\rb", "E0017"),
        ("\u{FEFF}a", "E0018"),
        ("// \u{202E}", "E0019"),
        ("e\u{301}", "E0020"),
    ];
    for (text, code) in cases {
        let diagnostic = single(text);
        assert_eq!(
            diagnostic.code().map(DiagnosticCode::as_str),
            Some(code),
            "{text:?}: {}",
            diagnostic.message()
        );
    }
}
