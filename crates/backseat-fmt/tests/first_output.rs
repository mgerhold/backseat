//! Before/after tests for the formatting rules of the Milestone 3a.1 syntax, decision 0017, §9
//! (`docs/decisions/0017-first-output-slice.md`), an amendment of decision 0008: parameter
//! lists, extern declarations and unsafe blocks.
//!
//! Every case is also checked against the guarantees of decision 0008, §9, for its input, its
//! expected output and every prefix of its input; so are the reference program of Milestone
//! 3a.1 (`hi.bs`), the examples of decision 0017 and generated inputs.
#![cfg(test)]

#[path = "support/guarantees.rs"]
mod guarantees;

use guarantees::{assert_guarantees, format};

/// Declares before/after cases: one test per case, and [`CASES`] with all of them.
macro_rules! cases {
    ($($(#[doc = $doc:literal])* $name:ident: $input:expr => $expected:expr;)*) => {
        $(
            $(#[doc = $doc])*
            #[test]
            fn $name() {
                assert_formats($input, $expected);
            }
        )*

        /// The name, input and expected output of every case.
        const CASES: &[(&str, &str, &str)] = &[$((stringify!($name), $input, $expected)),*];
    };
}

/// Asserts that `input` is formatted to `expected`.
fn assert_formats(input: &str, expected: &str) {
    let formatted = format(input);
    assert_eq!(
        formatted.text(),
        expected,
        "\n--- input ---\n{input}\n--- actual ---\n{}\n--- expected ---\n{expected}",
        formatted.text()
    );
}

cases! {
    // §3 Blank lines (decision 0017, §9: requirement 1).

    /// Exactly one blank line between any two declarations, also between two extern declarations.
    consecutive_extern_declarations_get_one_blank_line:
        "unsafe extern function a() ~> I32;\nunsafe extern function b() ~> I32;\n\n\n\nfunction main() ~> I32 { 0 }\nunsafe extern function c() ~> Unit;"
        => "unsafe extern function a() ~> I32;\n\nunsafe extern function b() ~> I32;\n\nfunction main() ~> I32 {\n    0\n}\n\nunsafe extern function c() ~> Unit;\n";

    /// Comments between extern declarations follow the rule for comments between two functions: a
    /// blank line is inserted after the first declaration, blank lines next to comments become one.
    comments_between_extern_declarations:
        "unsafe extern function a() ~> I32;\n// About b.\nunsafe extern function b() ~> I32; // b\n\n\n// Before main.\n\nfunction main() ~> I32 { 0 }"
        => "unsafe extern function a() ~> I32;\n\n// About b.\nunsafe extern function b() ~> I32; // b\n\n// Before main.\n\nfunction main() ~> I32 {\n    0\n}\n";

    // §4 Extern declarations (requirement 2).

    /// One space after `unsafe`, `extern` and `function`, the header as for a function, `;` directly
    /// after the return type.
    extern_declaration_spacing:
        "unsafe  extern\nfunction   putchar ( c :I32 )~>I32 ;"
        => "unsafe extern function putchar(c: I32) ~> I32;\n";

    /// Comments between the tokens of an extern declaration are in continuation positions.
    comments_in_extern_declaration:
        "/* a */ unsafe /* b */ extern // c\nfunction /* d */ f() ~> I32 /* e */ ;"
        => "/* a */ unsafe /* b */ extern // c\n    function /* d */ f() ~> I32 /* e */ ;\n";

    /// Leading comments belong to the extern declaration, as to a function.
    extern_declaration_with_leading_comment:
        "function main() ~> I32 { 0 }\n// Writes a character.\n  // Returns it.\nunsafe extern function putchar(c: I32) ~> I32;"
        => "function main() ~> I32 {\n    0\n}\n\n// Writes a character.\n// Returns it.\nunsafe extern function putchar(c: I32) ~> I32;\n";

    /// Extern declarations with syntax errors (`E0052` without `unsafe`, `E0021` for a body) are kept
    /// byte-for-byte; the declarations next to them are formatted.
    erroneous_extern_declarations_are_kept:
        "unsafe extern function a()~>I32;\nextern function b()  ~>  I32;\nunsafe extern function c()~>I32 { 1 }\nfunction main()~>I32{0}"
        => "unsafe extern function a() ~> I32;\nextern function b()  ~>  I32;\nunsafe extern function c()~>I32 { 1 }\nfunction main() ~> I32 {\n    0\n}\n";

    /// ... together with their leading comments.
    erroneous_extern_declaration_with_leading_comment:
        "// About b.\nunsafe extern function b(c I32)  ~>  I32;\n\nfunction main()~>I32{0}"
        => "// About b.\nunsafe extern function b(c I32)  ~>  I32;\n\nfunction main() ~> I32 {\n    0\n}\n";

    // §4 and §6 Parameter lists (requirement 3).

    /// `name: Type`, no space before `:`, one after it and after `,`, no trailing comma.
    flat_parameter_list:
        "function pick( first:I32 , second : I32 )~>I32{second}"
        => "function pick(first: I32, second: I32) ~> I32 {\n    second\n}\n";

    /// An author's trailing comma forces the split layout, `)` at the declaration's indentation.
    author_trailing_comma_splits_parameter_list:
        "function pick(first: I32, second: I32,) ~> I32 { second }\nunsafe extern function f(c: I32,) ~> I32;"
        => "function pick(\n    first: I32,\n    second: I32,\n) ~> I32 {\n    second\n}\n\nunsafe extern function f(\n    c: I32,\n) ~> I32;\n";

    /// A comment that forces a line break forces the split layout; the comma is added before the
    /// comment.
    line_comment_splits_parameter_list:
        "function pick(first: I32, // the first\nsecond: I32) ~> I32 { second }"
        => "function pick(\n    first: I32, // the first\n    second: I32,\n) ~> I32 {\n    second\n}\n";

    /// Inline block comments keep the list flat, with one space on each side.
    inline_comments_keep_parameter_list_flat:
        "function pick(first: I32 /* one */, /* two */ second: I32) ~> I32 { second }"
        => "function pick(first: I32 /* one */ , /* two */ second: I32) ~> I32 {\n    second\n}\n";

    /// A comment after `(` forces the split layout if the list has parameters, and moves to the
    /// first parameter line.
    comment_after_paren_splits_parameter_list:
        "function pick( /* both */ first: I32, second: I32) ~> I32 { second }"
        => "function pick(\n    /* both */ first: I32,\n    second: I32,\n) ~> I32 {\n    second\n}\n";

    /// ... also a line comment.
    line_comment_after_paren_in_parameter_list:
        "function pick( // both\n first: I32, second: I32) ~> I32 { second }"
        => "function pick(\n    // both\n    first: I32,\n    second: I32,\n) ~> I32 {\n    second\n}\n";

    /// Comments between a name, `:` and the type are in continuation positions, one level deeper
    /// than the parameter's line.
    comments_inside_parameter:
        "function pick(first /* a */ : /* b */ I32, second: // c\n I32) ~> I32 { second }"
        => "function pick(\n    first /* a */ : /* b */ I32,\n    second: // c\n        I32,\n) ~> I32 {\n    second\n}\n";

    /// Blank lines next to comments in a split list become one, except after `(` and before `)`.
    blank_lines_in_split_parameter_list:
        "function pick(\n\n  // one\n\n  first: I32,\n\n  // two\n\n  second: I32,\n\n) ~> I32 { second }"
        => "function pick(\n    // one\n\n    first: I32,\n\n    // two\n\n    second: I32,\n) ~> I32 {\n    second\n}\n";

    /// An empty list is never split, also when the header is too long.
    empty_parameter_list_is_never_split:
        "function aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa() ~> I32 { 0 }\nunsafe extern function bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb() ~> I32;"
        => "function aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa() ~> I32 {\n    0\n}\n\nunsafe extern function bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb() ~> I32;\n";

    /// Comments in an empty list stay in continuation positions, as in a header without parameters.
    comment_in_empty_parameter_list:
        "function f( /* none */ ) ~> I32 { 0 }\nfunction g( // none\n) ~> I32 { 0 }"
        => "function f( /* none */ ) ~> I32 {\n    0\n}\n\nfunction g( // none\n    ) ~> I32 {\n    0\n}\n";

    /// Only the parameter list of a header is split; ` ~> Type {` follows the `)`.
    header_is_split_only_in_its_parameter_list:
        "function aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa(a: I32, b: I32) ~> VeryLongReturnType { a }"
        => "function aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa(\n    a: I32,\n    b: I32,\n) ~> VeryLongReturnType {\n    a\n}\n";

    /// Extern declarations, parameters and unsafe blocks in literal contents are formatted.
    parameters_in_literal_contents:
        "comptime { inject(`{ unsafe extern function f(c: I32) ~> I32; function g(x:I32) ~> I32 { unsafe { f(x) } } }`); }"
        => "comptime {\n    inject(`{\n        unsafe extern function f(c: I32) ~> I32;\n\n        function g(x: I32) ~> I32 {\n            unsafe {\n                f(x)\n            }\n        }\n    }`);\n}\n";

    // §4 Unsafe blocks (requirement 4).

    /// `unsafe {`, one statement per line, the tail on its own line, `}` at the line's level; a blank
    /// line after a statement is kept as one.
    unsafe_block_is_multi_line:
        "function main() ~> I32 { unsafe { putchar(72);\n\n\n putchar(105); putchar(10); 0 } }"
        => "function main() ~> I32 {\n    unsafe {\n        putchar(72);\n\n        putchar(105);\n        putchar(10);\n        0\n    }\n}\n";

    /// A truly empty block is `unsafe { }`.
    empty_unsafe_block:
        "function main() ~> Unit { unsafe {}; unsafe {   }\n}"
        => "function main() ~> Unit {\n    unsafe { };\n    unsafe { }\n}\n";

    /// A block with comments is multi-line, one comment per line.
    comment_only_unsafe_block:
        "function main() ~> Unit { unsafe { /* a */ /* b */ } }"
        => "function main() ~> Unit {\n    unsafe {\n        /* a */\n        /* b */\n    }\n}\n";

    /// A block with a tail is multi-line.
    unsafe_block_with_tail_only:
        "function main() ~> I32 { unsafe { 0 } }"
        => "function main() ~> I32 {\n    unsafe {\n        0\n    }\n}\n";

    /// Comments between `unsafe` and `{` are in continuation positions.
    comment_between_unsafe_and_brace:
        "function main() ~> I32 { unsafe /* a */ { 0 } }"
        => "function main() ~> I32 {\n    unsafe /* a */ {\n        0\n    }\n}\n";

    /// A line comment there puts `{` on a continuation line; the contents stay one level deeper
    /// than the line of `unsafe`.
    line_comment_between_unsafe_and_brace:
        "function main() ~> I32 { unsafe // a\n { 0 } }"
        => "function main() ~> I32 {\n    unsafe // a\n        {\n        0\n    }\n}\n";

    /// A comment after `{` moves into the block.
    comment_after_unsafe_brace_moves_into_block:
        "function main() ~> I32 { unsafe { // first\n 0 } }"
        => "function main() ~> I32 {\n    unsafe {\n        // first\n        0\n    }\n}\n";

    /// A nested block is one level deeper than the line of its `unsafe`; as a statement it keeps
    /// its `;`.
    nested_unsafe_blocks:
        "function main() ~> I32 { unsafe { unsafe { f(); }; 0 } }"
        => "function main() ~> I32 {\n    unsafe {\n        unsafe {\n            f();\n        };\n        0\n    }\n}\n";

    /// An unsafe block used as a statement is followed directly by its `;`.
    unsafe_block_as_statement:
        "function main() ~> I32 { unsafe { f(); } ; 0 }"
        => "function main() ~> I32 {\n    unsafe {\n        f();\n    };\n    0\n}\n";

    /// Unsafe blocks in a compile-time block.
    unsafe_block_in_compile_time_block:
        "comptime { unsafe { f(); }; }"
        => "comptime {\n    unsafe {\n        f();\n    };\n}\n";

    // §6 Unsafe blocks in expressions (requirement 5).

    /// In an argument list, the block stays in place and what follows `}` follows directly.
    unsafe_block_stays_in_argument_list:
        "function main() ~> I32 { f(unsafe { g(); 1 }, 2) }"
        => "function main() ~> I32 {\n    f(unsafe {\n        g();\n        1\n    }, 2)\n}\n";

    /// After `comptime`, the block stays in place.
    unsafe_block_after_comptime:
        "function main() ~> I32 { comptime unsafe { 1 } }"
        => "function main() ~> I32 {\n    comptime unsafe {\n        1\n    }\n}\n";

    /// As the initializer of a `comptime let`, the block stays in place.
    unsafe_block_as_initializer:
        "function main() ~> I32 { comptime let x = unsafe { 1 }; x }"
        => "function main() ~> I32 {\n    comptime let x = unsafe {\n        1\n    };\n    x\n}\n";

    /// In a split list, the block is on its own line and gets the trailing comma after `}`.
    unsafe_block_in_split_argument_list:
        "function main() ~> I32 { f(unsafe { 1 }, 2,) }"
        => "function main() ~> I32 {\n    f(\n        unsafe {\n            1\n        },\n        2,\n    )\n}\n";

    /// A comment inside an unsafe block does not force the enclosing call to split.
    comment_in_unsafe_block_does_not_split_call:
        "function main() ~> I32 { f(unsafe { // c\n 1 }, 2) }"
        => "function main() ~> I32 {\n    f(unsafe {\n        // c\n        1\n    }, 2)\n}\n";

    /// A comment after the `(` before an unsafe block splits the call.
    comment_after_paren_before_unsafe_block:
        "function main() ~> I32 { f( // c\n unsafe { 1 }) }"
        => "function main() ~> I32 {\n    f(\n        // c\n        unsafe {\n            1\n        },\n    )\n}\n";
}

#[test]
fn every_case_satisfies_the_guarantees() {
    for (name, input, expected) in CASES {
        assert_eq!(&assert_guarantees(input), expected, "case {name}");
        assert_eq!(
            &assert_guarantees(expected),
            expected,
            "case {name} (expected output)"
        );
    }
}

#[test]
fn every_prefix_of_every_case_satisfies_the_guarantees() {
    for (_, input, _) in CASES {
        for end in (0..=input.len()).filter(|&end| input.is_char_boundary(end)) {
            assert_guarantees(input.get(..end).unwrap());
        }
    }
}

/// Asserts that `input` is formatted to `expected`, that the guarantees hold, and that the
/// first line of `expected` is `width` columns wide.
fn assert_formats_with_first_line(input: &str, expected: &str, width: usize) {
    assert_formats(input, expected);
    assert_eq!(assert_guarantees(input), expected);
    assert_eq!(expected.lines().next().unwrap().chars().count(), width);
}

#[test]
fn flat_function_header_is_measured_up_to_its_brace() {
    // `function <name>(a: I32, b: I32) ~> I32 {` is 34 columns plus the name.
    let header = |name: &str| format!("function {name}(a: I32, b: I32) ~> I32 {{");
    let fits = "f".repeat(66);
    assert_formats_with_first_line(
        &format!("{} a }}", header(&fits)),
        &format!("{}\n    a\n}}\n", header(&fits)),
        100,
    );
    let too_long = "f".repeat(67);
    assert_formats_with_first_line(
        &format!("{} a }}", header(&too_long)),
        &format!("function {too_long}(\n    a: I32,\n    b: I32,\n) ~> I32 {{\n    a\n}}\n"),
        77,
    );
}

#[test]
fn flat_extern_header_is_measured_up_to_its_semicolon() {
    // `unsafe extern function <name>(a: I32, b: I32) ~> I32;` is 47 columns plus the name.
    let header = |name: &str| format!("unsafe extern function {name}(a: I32, b: I32) ~> I32;");
    let fits = "f".repeat(53);
    assert_formats_with_first_line(&header(&fits), &format!("{}\n", header(&fits)), 100);
    let too_long = "f".repeat(54);
    assert_formats_with_first_line(
        &header(&too_long),
        &format!("unsafe extern function {too_long}(\n    a: I32,\n    b: I32,\n) ~> I32;\n"),
        78,
    );
}

#[test]
fn comments_after_the_parameter_list_are_measured_up_to_a_line_break() {
    // An inline comment after the `)` is part of the flat header line: 100 columns fit.
    let header = |name: &str| format!("function {name}(a: I32, b: I32) /* counted */ ~> I32 {{");
    let fits = "f".repeat(52);
    assert_formats_with_first_line(
        &format!("{} a }}", header(&fits)),
        &format!("{}\n    a\n}}\n", header(&fits)),
        100,
    );
    let too_long = "f".repeat(53);
    assert_formats_with_first_line(
        &format!("{} a }}", header(&too_long)),
        &format!(
            "function {too_long}(\n    a: I32,\n    b: I32,\n) /* counted */ ~> I32 {{\n    a\n}}\n"
        ),
        63,
    );
    // A comment that ends the line ends the measured text: the 100 columns before it fit, and
    // ` ~> I32 {` on the continuation line is not counted.
    let name = "f".repeat(75);
    let input = format!("function {name}(a: I32, b: I32) // not counted\n~> I32 {{ a }}");
    assert_formats_with_first_line(
        &input,
        &format!("function {name}(a: I32, b: I32) // not counted\n    ~> I32 {{\n    a\n}}\n"),
        115,
    );
}

/// A function whose body is a call of `combine_all_values` with a name of `length` columns and
/// `block` as its arguments, followed by `;`.
fn call_with_unsafe_block(length: usize, block: &str) -> String {
    let name = "a".repeat(length);
    format!("function main() ~> I32 {{\n    combine_all_values({name}, {block});\n}}\n")
}

#[test]
fn unsafe_block_in_a_call_is_measured_up_to_its_first_line_break() {
    // `    combine_all_values(<name>, unsafe {` is 33 columns plus the name; the call is not
    // forced into the split layout by the multi-line block.
    let fits = call_with_unsafe_block(67, "unsafe { 1 }");
    let expected = fits.replace("unsafe { 1 });", "unsafe {\n        1\n    });");
    assert_formats(&fits, &expected);
    assert_eq!(assert_guarantees(&fits), expected);
    assert_eq!(expected.lines().nth(1).unwrap().chars().count(), 100);

    let name = "a".repeat(68);
    let too_long = call_with_unsafe_block(68, "unsafe { 1 }");
    let expected = format!(
        "function main() ~> I32 {{\n    combine_all_values(\n        {name},\n        unsafe {{\n            1\n        }},\n    );\n}}\n"
    );
    assert_formats(&too_long, &expected);
    assert_eq!(assert_guarantees(&too_long), expected);
}

#[test]
fn empty_unsafe_block_in_a_call_is_ten_columns() {
    // `    combine_all_values(<name>, unsafe { });` is 37 columns plus the name.
    let fits = call_with_unsafe_block(63, "unsafe {}");
    let expected = fits.replace("unsafe {}", "unsafe { }");
    assert_formats(&fits, &expected);
    assert_eq!(assert_guarantees(&fits), expected);
    assert_eq!(expected.lines().nth(1).unwrap().chars().count(), 100);

    let name = "a".repeat(64);
    let too_long = call_with_unsafe_block(64, "unsafe {}");
    let expected = format!(
        "function main() ~> I32 {{\n    combine_all_values(\n        {name},\n        unsafe {{ }},\n    );\n}}\n"
    );
    assert_formats(&too_long, &expected);
    assert_eq!(assert_guarantees(&too_long), expected);
}

#[test]
fn valid_first_output_syntax_has_no_diagnostics_and_no_verbatim_regions() {
    let formatted = format(
        "unsafe extern function f(c: I32) ~> I32;\nfunction main() ~> I32 { unsafe { f(1) } }",
    );
    assert!(formatted.diagnostics().is_empty());
    assert_eq!(formatted.verbatim_regions(), []);
}

/// The reference program of Milestone 3a.1 (#244), `examples/hi.bs` as decision 0017 spells
/// it, which is formatted already.
const HI_PROGRAM: &str = "unsafe extern function putchar(c: I32) ~> I32;

function main() ~> I32 {
    unsafe {
        putchar(72);
        putchar(105);
        putchar(10);
        0
    }
}
";

/// The examples of decision 0017 (section Examples), as the decision spells them.
const DECISION_EXAMPLES: &[&str] = &[
    "function pick(first: I32, second: I32) ~> I32 {
    second
}

function main() ~> I32 {
    comptime let chosen = pick(1, 42);
    pick(7, comptime chosen)
}
",
    "unsafe extern function putchar(c: I32) ~> I32;

function print(c: I32) ~> Unit {
    unsafe {
        putchar(c);
    }
}

function main() ~> I32 {
    print(72);
    print(105);
    print(10);
    0
}
",
    "unsafe extern function putchar(c: I32) ~> I32;

function main() ~> I32 {
    putchar(72)
}
",
    "unsafe extern function putchar(c: I32) ~> I32;

function shout() ~> I32 {
    unsafe { putchar(33) }
}

function main() ~> I32 {
    comptime shout()
}
",
    "function twice(x: I32) ~> I32 {
    comptime x
}
",
    "extern function putchar(c: I32) ~> I32;
",
];

#[test]
fn reference_program_is_unchanged() {
    assert_formats(HI_PROGRAM, HI_PROGRAM);
    assert!(format(HI_PROGRAM).diagnostics().is_empty());
}

#[test]
fn decision_examples_are_formatted_idempotently() {
    for example in DECISION_EXAMPLES {
        let formatted = assert_guarantees(example);
        assert_eq!(assert_guarantees(&formatted), formatted);
    }
    // Only the single-line unsafe block of the example "a call at compile time" changes.
    let shout = DECISION_EXAMPLES[3];
    assert_formats(
        shout,
        &shout.replace(
            "unsafe { putchar(33) }",
            "unsafe {\n        putchar(33)\n    }",
        ),
    );
    for example in DECISION_EXAMPLES
        .iter()
        .filter(|example| **example != shout)
    {
        assert_formats(example, example);
    }
}

#[test]
fn every_prefix_of_the_reference_program_and_the_examples_satisfies_the_guarantees() {
    for program in std::iter::once(&HI_PROGRAM).chain(DECISION_EXAMPLES) {
        for end in 0..=program.len() {
            assert_guarantees(program.get(..end).unwrap());
        }
    }
}

/// Pieces of erroneous or unusual input inserted into generated inputs.
const PIECES: &[&str] = &[
    "unsafe", "extern", "function", ":", ",", "(", ")", "{", "}", ";", "~>", "`{", "}`", "\n",
    "// c\n", "/* c */",
];

/// Whitespace and comments without errors.
const TRIVIA: &[&str] = &[
    " ",
    "\n",
    "\n\n",
    "\t",
    "\r\n",
    "// c\n",
    "  // c \n\n",
    "/* c */",
    "/* a\n   b */",
    "\n/* own line */\n",
];

/// The non-trivia tokens of valid declarations with the syntax of decision 0017, between which
/// the generator inserts trivia.
const TEMPLATES: &[&[&str]] = &[
    &[
        "unsafe", " ", "extern", " ", "function", " ", "putchar", "(", "c", ":", "I32", ")", "~>",
        "I32", ";",
    ],
    &[
        "function", " ", "pick", "(", "first", ":", "I32", ",", "second", ":", "I32", ")", "~>",
        "I32", "{", "second", "}",
    ],
    &[
        "function", " ", "main", "(", ")", "~>", "I32", "{", "unsafe", "{", "putchar", "(", "72",
        ")", ";", "putchar", "(", "unsafe", "{", "}", ",", "unsafe", "{", "1", "}", ")", ";", "0",
        "}", "}",
    ],
    &[
        "function", " ", "f", "(", "a", ":", "I32", ",", ")", "~>", "Unit", "{", "comptime", " ",
        "let", " ", "x", "=", "unsafe", "{", "g", "(", ")", "}", ";", "unsafe", "{", "}", ";",
        "comptime", " ", "unsafe", "{", "h", "(", "x", ",", ")", ";", "}", "}",
    ],
    &[
        "comptime", "{", "inject", "(", "`{", "unsafe", " ", "extern", " ", "function", " ", "e",
        "(", ")", "~>", "Unit", ";", "function", " ", "u", "(", "p", ":", "I32", ")", "~>", "I32",
        "{", "unsafe", "{", "p", "}", "}", "}`", ")", ";", "unsafe", "{", "}", ";", "}",
    ],
];

/// A deterministic pseudo-random number generator (a 64-bit linear congruential generator).
struct Random(u64);

impl Random {
    /// The next number below `bound`.
    fn below(&mut self, bound: usize) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        usize::try_from(self.0 >> 33).unwrap() % bound
    }
}

#[test]
fn generated_inputs_satisfy_the_guarantees() {
    let mut random = Random(256);
    let mut valid_with_comments = 0;
    for _ in 0..2000 {
        let mut input = String::new();
        for _ in 0..random.below(4) {
            for token in TEMPLATES[random.below(TEMPLATES.len())] {
                input.push_str(token);
                if random.below(40) == 0 {
                    input.push_str(PIECES[random.below(PIECES.len())]);
                } else if random.below(3) == 0 {
                    input.push_str(TRIVIA[random.below(TRIVIA.len())]);
                } else if random.below(2) == 0 {
                    input.push(' ');
                }
            }
            input.push_str(["\n", "\n\n", " ", ""][random.below(4)]);
        }
        let output = assert_guarantees(&input);
        if format(&input).diagnostics().is_empty() && output.contains("/*") && output != input {
            valid_with_comments += 1;
        }
    }
    // Many generated inputs are valid, have comments and are reformatted.
    assert!(valid_with_comments > 300, "{valid_with_comments}");
}
