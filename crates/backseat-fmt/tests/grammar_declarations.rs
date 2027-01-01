//! The formatting of the grammar declarations (decision 0032, §17, "Declarations"): an operator
//! or precedence declaration on one line, one space between the words, before `(` and around
//! `=`, none inside the parentheses, a comma followed by one space, an author's trailing comma
//! kept, never split for the width, comments inside as continuation positions, and exactly one
//! blank line between declarations. The prelude directive and operator imports (decision 0033,
//! §8, §10) are kept as written until their layout is decided (task 10, #499); operator imports
//! also keep their place, so the imports of a file with one are not sorted.
//!
//! Every case is also checked against the guarantees of decision 0008, §9, for its input, its
//! expected output and every prefix of its input.
#![cfg(test)]

#[path = "support/guarantees.rs"]
mod guarantees;

#[path = "support/cases.rs"]
mod cases;

use cases::{assert_formats, cases};
use guarantees::{assert_guarantees, format};

cases! {
    /// The declarations of decision 0032 (Examples, "Declarations"), written tightly, on one
    /// line each with a blank line between them.
    declarations_on_one_line:
        "export precedence   Joining above Additive,Multiplicative  below Low;\nexport   infix \
         operator <>(Joining,left)=join;\nprefix operator - ( core::Negation ) = digits :: \
         negate;\nprecedence Mixing;\n"
        => "export precedence Joining above Additive, Multiplicative below Low;\n\nexport infix \
            operator <> (Joining, left) = join;\n\nprefix operator - (core::Negation) = \
            digits::negate;\n\nprecedence Mixing;\n";
    /// An author's trailing comma is kept.
    trailing_commas_are_kept:
        "precedence Wide above A,B, below C,;\n"
        => "precedence Wide above A, B, below C,;\n";
    /// A long declaration is never split for the width.
    long_declarations_are_not_split:
        "precedence VeryLongGroupName above AnotherVeryLongGroupName, YetAnotherVeryLongGroupName, \
         TheLastLongGroupName;\n"
        => "precedence VeryLongGroupName above AnotherVeryLongGroupName, YetAnotherVeryLongGroupName, \
            TheLastLongGroupName;\n";
    /// Declarations between functions are separated by exactly one blank line.
    between_functions:
        "function f() ~> I32 { 0 }\n\n\n\ninfix operator ~~ (G, right) = f;\nfunction g() ~> I32 { 1 }\n"
        => "function f() ~> I32 {\n    0\n}\n\ninfix operator ~~ (G, right) = f;\n\nfunction g() \
            ~> I32 {\n    1\n}\n";
    /// A comment inside a declaration is a continuation position.
    comments_inside:
        "precedence A /* why */ above B;\n"
        => "precedence A /* why */ above B;\n";
    /// The prelude directive is kept as written; like every declaration, it is followed by one
    /// blank line.
    the_directive_is_kept:
        "// Header.\nprelude  =  false;\nfunction f() ~> I32 { 0 }\n"
        => "// Header.\nprelude  =  false;\n\nfunction f() ~> I32 {\n    0\n}\n";
    /// Operator imports are kept as written and in their place; the imports are not sorted.
    operator_imports_are_kept:
        "import digits::operator   <>;\nimport b::x;\nimport a::operator +;\n\nfunction f() ~> I32 { 0 }\n"
        => "import digits::operator   <>;\nimport b::x;\nimport a::operator +;\n\nfunction f() ~> \
            I32 {\n    0\n}\n";
    /// A declaration with a syntax error is kept byte for byte.
    erroneous_declarations_are_verbatim:
        "infix operator => (A,left) = f;\nprecedence B;\n"
        => "infix operator => (A,left) = f;\nprecedence B;\n";
}

#[test]
fn formatting_is_idempotent() {
    let text = "prelude = false;\n\nimport digits::operator <>;\n\nexport precedence Joining \
                above Additive;\n\nexport infix operator <> (Joining, left) = join;\n";
    let once = format(text);
    assert_eq!(once.text(), text);
    assert_eq!(format(once.text()).text(), text);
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
        for (end, _) in input.char_indices() {
            assert_guarantees(input.get(..end).unwrap());
        }
    }
}
