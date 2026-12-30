//! The formatting of attributes (decision 0036, §15; amends decision 0008): each attribute on
//! its own line above its declaration or member, at its indentation, written `[[path]]` without
//! spaces; no blank lines between the attributes or between them and the declaration; comments
//! keep their positions. A declaration whose attributes have a syntax diagnostic is kept byte for
//! byte.
//!
//! Every case is also checked against the guarantees of decision 0008, §9, for its input, its
//! expected output and every prefix of its input.
#![cfg(test)]

#[path = "support/guarantees.rs"]
mod guarantees;

#[path = "support/cases.rs"]
mod cases;

use cases::{assert_formats, cases};
use guarantees::assert_guarantees;

cases! {
    /// Each attribute on its own line above the class, written `[[path]]`.
    class_attributes:
        "[ [derive::add_fields] ] [[derive::add_tag]]   class Point{x:I32;}\n"
        => "[[derive::add_fields]]\n[[derive::add_tag]]\nclass Point {\n    x: I32;\n}\n";
    /// Attributes stand before `export`, which stays on the declaration's line.
    attributes_before_export:
        "[[a]]\nexport class P { }\n"
        => "[[a]]\nexport class P { }\n";
    /// Blank lines between the attributes and before the declaration are removed; the blank
    /// line before the first attribute separates the declarations.
    blank_lines:
        "function main() ~> I32 { 0 }\n\n\n[[a]]\n\n[[b]]\n\n\nclass P { }\n"
        => "function main() ~> I32 {\n    0\n}\n\n[[a]]\n[[b]]\nclass P { }\n";
    /// A blank line is added between a declaration and the attributes of the next one.
    blank_line_before_the_attributes:
        "class P { } [[a]] class Q { }\n"
        => "class P { }\n\n[[a]]\nclass Q { }\n";
    /// Comments: a doc comment above the attributes, a trailing comment after one and an
    /// own-line comment between them keep their positions.
    comments:
        "/// Doc.\n[[a]]   // trailing\n// own line\n[[b]]\nclass P { }\n"
        => "/// Doc.\n[[a]] // trailing\n// own line\n[[b]]\nclass P { }\n";
    /// A block comment between the brackets stays inline.
    block_comment_between_the_brackets:
        "[/* c */[c]] class P { }\n"
        => "[ /* c */ [c]]\nclass P { }\n";
    /// A line comment between the brackets puts the rest on a continuation line.
    line_comment_between_the_brackets:
        "[ // line\n[c]] class P { }\n"
        => "[ // line\n    [c]]\nclass P { }\n";
    /// Members: each attribute on its own line at the member's indentation.
    member_attributes:
        "class P {\n        [[intrinsic::x]]\n\n\n        x: I32;\n    [[intrinsic::f]] function make() ~> I32 { 0 }\n}\n"
        => "class P {\n    [[intrinsic::x]]\n    x: I32;\n\n    [[intrinsic::f]]\n    function make() ~> I32 {\n        0\n    }\n}\n";
    /// Functions and extern declarations.
    function_attributes:
        "[[intrinsic::g]] unsafe extern function g() ~> I32;\n[[intrinsic::h]] function h() ~> I32 { 0 }\n"
        => "[[intrinsic::g]]\nunsafe extern function g() ~> I32;\n\n[[intrinsic::h]]\nfunction h() ~> I32 {\n    0\n}\n";
    /// Attributes in a literal are formatted as in a file.
    attributes_in_a_literal:
        "function h() ~> I32 { `{ [[a]] class K { } }` }\n"
        => "function h() ~> I32 {\n    `{\n        [[a]]\n        class K { }\n    }`\n}\n";
    /// A bound attribute path in a literal is a unit like a marked path elsewhere (decision
    /// 0035, §6 and §8): no spaces after the marker or around `::`.
    bound_attribute_path_in_a_literal:
        "function h() ~> I32 { `{ [ [#derive :: add_fields] ] [[#tag]] class K { } }` }\n"
        => "function h() ~> I32 {\n    `{\n        [[#derive::add_fields]]\n        [[#tag]]\n        class K { }\n    }`\n}\n";
    /// A marker without a name as an attribute path is a syntax error of the file (decision
    /// 0035, §2), so the declaration is kept byte for byte.
    marker_without_a_name_in_an_attribute_is_kept:
        "function h() ~> I32 {   `{ [[#]] class K { } }`   }\n"
        => "function h() ~> I32 {   `{ [[#]] class K { } }`   }\n";
    /// A declaration whose attributes are not supported yet is kept byte for byte.
    unsupported_attributes_are_kept:
        "[[log::trace]]   function f() ~> I32 { 1 }\nclass P{ }\n"
        => "[[log::trace]]   function f() ~> I32 { 1 }\nclass P { }\n";
    /// Attributes after `export` are not moved: the declaration is kept byte for byte.
    attributes_after_export_are_kept:
        "export  [[a]] class P{ }\n"
        => "export  [[a]] class P{ }\n";
    /// A member whose attributes are not supported yet is kept byte for byte.
    unsupported_member_attributes_are_kept:
        "class P{\n[[serde::skip]]   x:I32;\n}\n"
        => "class P {\n[[serde::skip]]   x:I32;\n}\n";
    /// A malformed attribute keeps its declaration byte for byte.
    malformed_attributes_are_kept:
        "[[a, b]]  class P{ }\n"
        => "[[a, b]]  class P{ }\n";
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
