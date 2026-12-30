//! Snapshot tests of the token dump: each input is lexed, and its token dump
//! together with its diagnostics is compared with a reviewed `insta`
//! snapshot in `tests/snapshots/`.
#![cfg(test)]

use std::fmt::Write as _;

use backseat_base::SourceMap;
use backseat_syntax::lex;

/// The Milestone 1 reference program `examples/answer.bs` (decision 0005).
const REFERENCE_PROGRAM: &str = include_str!("../../../examples/answer.bs");

/// Lexes `text` and renders its token dump, followed by its diagnostics
/// (message, primary label range and text, label text, help texts and notes).
fn render(text: &str) -> String {
    let mut sources = SourceMap::new();
    let file = sources.add("test.bs", text).unwrap();
    let lexed = lex(file, text).unwrap();
    let mut output = lexed.dump();
    output.push_str("--- diagnostics ---\n");
    for diagnostic in lexed.diagnostics() {
        let span = diagnostic.primary_label().unwrap().span();
        writeln!(
            output,
            "{}: {} @ {}..{} {:?}",
            diagnostic.severity().as_str(),
            diagnostic.message(),
            u32::from(span.range().start()),
            u32::from(span.range().end()),
            sources.resolve(span).unwrap()
        )
        .unwrap();
        if let Some(label) = diagnostic.primary_label().unwrap().message() {
            writeln!(output, "  label: {label}").unwrap();
        }
        for help in diagnostic.help() {
            writeln!(output, "  help: {help}").unwrap();
        }
        for note in diagnostic.notes() {
            writeln!(output, "  note: {note}").unwrap();
        }
    }
    output
}

#[test]
fn reference_program() {
    insta::assert_snapshot!(render(REFERENCE_PROGRAM));
}

#[test]
fn reference_program_with_crlf_line_endings() {
    let text = REFERENCE_PROGRAM.replace('\n', "\r\n");
    insta::assert_snapshot!(render(&text));
}

#[test]
fn comments() {
    let text = "// line comment\r\n\
                /* block */ /* outer /* nested */ still outer */\n\
                /*/ opens one level */\n\
                /* multi\r\n   line */\n\
                /// doc-like line comment\n\
                //! inner doc-like comment\n\
                /** doc-like block */ /*! inner */\n\
                ~/* separates */>\n\
                a //* line comment, not a block comment\n\
                */\n\
                // a comment at the end of the file without a terminator";
    insta::assert_snapshot!(render(text));
}

#[test]
fn multi_byte_characters() {
    let text = "function größe() ~> 数 { _ä } // ä€🦀\n\
                /* Grüße ✓ */ ñ €→ 🦀 x\u{A0}y ٣";
    insta::assert_snapshot!(render(text));
}

#[test]
fn valid_integer_literals() {
    let text = "0 42 1_000 2147483648 0x7FFF_FFFF 0xff 0xFfAa 0x00FF 0o17 0o0_7 0b0001 0b1010_1010";
    insta::assert_snapshot!(render(text));
}

#[test]
fn malformed_integer_literals() {
    let text = "0x 0b102 0X1F 1__000 1_000_ 0x_FF 007 08 42u8 0x1g 42é 1.5";
    insta::assert_snapshot!(render(text));
}

/// The run characters form maximal runs, the other symbol characters are
/// one token each (decision 0032, §1).
#[test]
fn identifiers_keywords_and_punctuation() {
    let text = "function functions function_ Function _ _answer __x _1 I32 let\n\
                ( ) { } , ~> ~ > ~~> += !\"#$%&'*+-./:;<=>?@[\\]^`|~";
    insta::assert_snapshot!(render(text));
}

#[test]
fn compile_time_keywords_and_semicolon() {
    // Decision 0009, §1 and §2: `comptime` and `let` are keywords only as
    // whole tokens, `;` is a `Semicolon` and `=` stays a `Punct`; `==` is
    // one run (decision 0032, §1).
    let text = "comptime let comptimes let_ lets Let mutable ; ;; = == =;";
    insta::assert_snapshot!(render(text));
}

#[test]
fn unit_keyword_and_token_sequence_delimiters() {
    // Decision 0013, §6: `unit` is a keyword only as a whole token.
    // Decision 0016, §1: longest match, left to right, without trivia
    // between the two characters of a delimiter.
    let text = "unit units unit_ Unit `{ }` ` { } ` }`{ ``{ }}` /* `{ */ // }`\n`";
    insta::assert_snapshot!(render(text));
}

#[test]
fn errors_and_recovery() {
    let text = "\u{FEFF}function main() ~> I32 {\r 42\u{0} /* \u{202E} */ }\n/* /* unterminated */";
    insta::assert_snapshot!(render(text));
}

#[test]
fn empty_input() {
    insta::assert_snapshot!(render(""));
}

#[test]
fn first_output_keywords_and_colon() {
    // Decision 0017, Grammar: `unsafe` and `extern` are keywords, `:` stays
    // a `Punct`.
    insta::assert_snapshot!(render(
        "unsafe extern function putchar(c: I32) ~> I32;\nunsafes extern_ Unsafe"
    ));
}
