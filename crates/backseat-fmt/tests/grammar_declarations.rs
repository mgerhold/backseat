//! The formatting of the grammar declarations (decision 0032, §17, "Declarations"): an operator
//! or precedence declaration on one line, one space between the words, before `(` and around
//! `=`, none inside the parentheses, a comma followed by one space, an author's trailing comma
//! kept, never split for the width, comments inside as continuation positions, and exactly one
//! blank line between declarations. The preamble (decision 0033, §15): the prelude directive
//! `prelude = false;` on the first line of the items, after a file header comment, then exactly
//! one blank line, then the sorted imports; operator imports `import digits::operator <>;` sort
//! with the other imports by their path text, `operator <>` compared as a last segment.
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
    /// The prelude directive with one space on each side of `=`; like every declaration, it is
    /// followed by one blank line.
    the_directive_is_spaced:
        "// Header.\nprelude  =  false ;\nfunction f() ~> I32 { 0 }\n"
        => "// Header.\nprelude = false;\n\nfunction f() ~> I32 {\n    0\n}\n";
    /// `prelude = true;` is laid out the same way.
    the_true_directive_is_spaced:
        "prelude=true;\n"
        => "prelude = true;\n";
    /// The directive, exactly one blank line, then the sorted imports, operator imports among
    /// them: `operator <>` is compared as the last segment, so `join` sorts before it.
    the_preamble:
        "prelude = false;\nimport digits::operator   <>;\nimport b::x;\nimport core::operator -;\n\n\n\
import digits::join;\nimport core::I32;\nfunction f() ~> I32 { 0 }\n"
        => "prelude = false;\n\nimport b::x;\nimport core::I32;\nimport core::operator -;\nimport \
            digits::join;\nimport digits::operator <>;\n\nfunction f() ~> I32 {\n    0\n}\n";
    /// Without a directive, operator imports are sorted with the others.
    operator_imports_are_sorted:
        "import digits :: operator <> ;\nimport b::x;\nimport a::operator +;\n\nfunction f() ~> I32 { 0 }\n"
        => "import a::operator +;\nimport b::x;\nimport digits::operator <>;\n\nfunction f() ~> \
            I32 {\n    0\n}\n";
    /// An import of a declaration named `operator` is a prefix of the operator import's last
    /// segment, so it comes first; symbols compare by Unicode scalar values.
    operator_symbols_sort_by_scalar_values:
        "import m::operator |>;\nimport m::operator <>;\nimport m::operator;\nimport m::operator -;\n"
        => "import m::operator;\nimport m::operator -;\nimport m::operator <>;\nimport m::operator |>;\n";
    /// A file header comment stays above the directive, separated as written by at most one
    /// blank line; a trailing comment stays on the directive's line, and a comment before the
    /// imports moves with the first import.
    comments_in_the_preamble:
        "// Header.\n\nprelude = false; // No prelude.\n// About b.\nimport b::x;\nimport a::operator +; // Plus.\n"
        => "// Header.\n\nprelude = false; // No prelude.\n\nimport a::operator +; // Plus.\n// About b.\nimport \
            b::x;\n";
    /// A comment that a blank line separates from the first import is a header of the import
    /// section, between the directive and the imports.
    a_comment_between_the_directive_and_the_imports:
        "prelude = false;\n\n// Imports.\n\nimport b::x;\nimport a::y;\n"
        => "prelude = false;\n\n// Imports.\n\nimport a::y;\nimport b::x;\n";
    /// Comments inside an operator import are continuation positions.
    comments_inside_operator_imports:
        "import digits::operator /* join */ <>;\n"
        => "import digits::operator /* join */ <>;\n";
    /// The directive before declarations without imports.
    the_directive_before_declarations:
        "prelude = false;\n\n\n\nprecedence A;\n"
        => "prelude = false;\n\nprecedence A;\n";
    /// An erroneous directive after an import is kept as written, with the whitespace around
    /// it.
    a_late_directive_is_verbatim:
        "import b::x;\nprelude  =  false;\n"
        => "import b::x;\nprelude  =  false;\n";
    /// A declaration with a syntax error is kept byte for byte.
    erroneous_declarations_are_verbatim:
        "infix operator => (A,left) = f;\nprecedence B;\n"
        => "infix operator => (A,left) = f;\nprecedence B;\n";
}

#[test]
fn formatting_is_idempotent() {
    let text = "prelude = false;\n\nimport core::operator -;\nimport digits::join;\nimport \
                digits::operator <>;\n\nexport precedence Joining above Additive;\n\nexport infix \
                operator <> (Joining, left) = join;\n";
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
