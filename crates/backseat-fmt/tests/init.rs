//! The formatting of the initialization `init { … }` (decision 0026, §15; amends decision 0008):
//! `init` is formatted like a compile-time block (decision 0013, §8), with exactly one blank line
//! after the last import (decision 0025, §18) and before the next declaration. A misplaced or
//! second `init` has a syntax error whose label overlaps it, so it is kept byte for byte, as a
//! misplaced import is; for a second `init`, the label "first declared here" also keeps the
//! first one byte for byte.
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
    /// An initialization in a literal is formatted as a declaration of the literal's contents.
    /// This is a regression test (#401): it was not formatted idempotently.
    init_in_a_literal:
        "comptime { inject(`{ init { } function f() ~> I32 { 1 } }`); }\n"
        => "comptime {\n    inject(`{\n        init { }\n\n        function f() ~> I32 {\n            1\n        }\n    }`);\n}\n";
    /// At the top level, an initialization is formatted where it stands, like a compile-time
    /// block, and not kept verbatim.
    init_at_the_top_level:
        "init{on_class_complete(f)}\nfunction main() ~> I32 { 0 }\n"
        => "init {\n    on_class_complete(f)\n}\n\nfunction main() ~> I32 {\n    0\n}\n";
    /// Registrations: one per line, one level deeper, `}` alone at column 1.
    registrations:
        "init { on_class_complete(add_tag); on_class_complete( derive::add_fields ) ; }\n"
        => "init {\n    on_class_complete(add_tag);\n    on_class_complete(derive::add_fields);\n}\n";
    /// Registrations already on their own lines, with blank lines between them kept as one.
    registrations_on_their_own_lines:
        "init {\n        on_class_complete(a);\n\n\n  on_class_complete(b);\n}\n"
        => "init {\n    on_class_complete(a);\n\n    on_class_complete(b);\n}\n";
    /// An empty initialization is `init { }`.
    empty:
        "init{}\n"
        => "init { }\n";
    /// An initialization with only white space in its body is truly empty.
    empty_over_several_lines:
        "init {\n\n\n}\n"
        => "init { }\n";
    /// Own-line comments directly above `init` stay above it.
    comments_before:
        "// Registers the hooks.\n  /* all of them */\ninit { on_class_complete(f); }\n"
        => "// Registers the hooks.\n/* all of them */\ninit {\n    on_class_complete(f);\n}\n";
    /// A block comment between `init` and `{` is a continuation position, as for `comptime`.
    block_comment_between_init_and_the_brace:
        "init/* a */{ on_class_complete(f); }\n"
        => "init /* a */ {\n    on_class_complete(f);\n}\n";
    /// A line comment between `init` and `{` forces a continuation line, as for `comptime`.
    line_comment_between_init_and_the_brace:
        "init // b\n{ on_class_complete(g); }\n"
        => "init // b\n    {\n    on_class_complete(g);\n}\n";
    /// Comments inside the body keep their positions.
    comments_inside:
        "init { // the hooks\n  on_class_complete(f); // first\n  /* second */ on_class_complete(g);\n  // done\n}\n"
        => "init {\n    // the hooks\n    on_class_complete(f); // first\n    /* second */ on_class_complete(g);\n    // done\n}\n";
    /// A comment-only body has each comment on its own line.
    comment_only_body:
        "init { /* nothing yet */ }\n"
        => "init {\n    /* nothing yet */\n}\n";
    /// Exactly one blank line between the last import and `init`, and between `init` and the
    /// next declaration, when there are none.
    blank_lines_added:
        "import shapes::Point;\ninit { on_class_complete(f); }\nfunction f(T: Type) ~> Unit { }\n"
        => "import shapes::Point;\n\ninit {\n    on_class_complete(f);\n}\n\nfunction f(T: Type) ~> Unit { }\n";
    /// Exactly one blank line between the last import and `init`, and between `init` and the
    /// next declaration, when there are several.
    blank_lines_reduced:
        "import b::y;\nimport a::x;\n\n\n\ninit { }\n\n\n\nclass Point { }\n"
        => "import a::x;\nimport b::y;\n\ninit { }\n\nclass Point { }\n";
    /// Comments between the imports and `init`: the trailing comment of the last import stays
    /// on its line, the own-line comment above `init` moves with it.
    comments_after_the_imports:
        "import a::x; // x\n// The hooks.\ninit { }\n"
        => "import a::x; // x\n\n// The hooks.\ninit { }\n";
    /// In a file without imports, `init` follows a file header comment as the first
    /// declaration would: separated by a blank line as written, or directly below it.
    file_without_imports:
        "// The shapes module.\n\n\ninit { on_class_complete(f); }\nfunction f(T: Type) ~> Unit { }\n"
        => "// The shapes module.\n\ninit {\n    on_class_complete(f);\n}\n\nfunction f(T: Type) ~> Unit { }\n";
    /// A file header directly above `init` is its leading comment.
    file_header_directly_above:
        "\n\n// The shapes module.\ninit { }\n"
        => "// The shapes module.\ninit { }\n";
    /// A registration as the tail expression of the body, without `;` (decision 0026, §2).
    tail_registration:
        "init { on_class_complete(a); on_class_complete(b) }\n"
        => "init {\n    on_class_complete(a);\n    on_class_complete(b)\n}\n";
    /// Statements that are not registrations are formatted like those of a compile-time block;
    /// the semantic analysis rejects them, the formatter does not.
    other_statements:
        "init { helper( ); inject(`{ function f() ~> I32 { 1 } }`); }\n"
        => "init {\n    helper();\n    inject(`{\n        function f() ~> I32 {\n            1\n        }\n    }`);\n}\n";
    /// An initialization in a literal is separated from the imports of the literal by one blank
    /// line.
    init_after_imports_in_a_literal:
        "comptime { inject(`{ import a::x; init { on_class_complete(f); } }`); }\n"
        => "comptime {\n    inject(`{\n        import a::x;\n\n        init {\n            on_class_complete(f);\n        }\n    }`);\n}\n";
    /// A misplaced `init` (after a declaration) is kept byte for byte; the rest is formatted.
    misplaced:
        "function main() ~> I32 { 0 }\ninit {on_class_complete(f)}\nfunction f(T: Type) ~> Unit {}\n"
        => "function main() ~> I32 {\n    0\n}\ninit {on_class_complete(f)}\nfunction f(T: Type) ~> Unit { }\n";
    /// A second `init` is kept byte for byte, and so is the first, which the secondary label
    /// "first declared here" of `E0004` (a name declared twice) overlaps; the rest is formatted.
    second:
        "init { on_class_complete(f); }\ninit {on_class_complete(g);}\nfunction f(T: Type) ~> Unit {}\n"
        => "init { on_class_complete(f); }\ninit {on_class_complete(g);}\nfunction f(T: Type) ~> Unit { }\n";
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

/// The texts of the verbatim regions of formatting `input`.
fn regions(input: &str) -> Vec<&str> {
    format(input)
        .verbatim_regions()
        .iter()
        .map(|region| {
            input
                .get(usize::from(region.start())..usize::from(region.end()))
                .unwrap()
        })
        .collect()
}

#[test]
fn a_misplaced_init_is_a_verbatim_region() {
    assert_eq!(
        regions("function main() ~> I32 { 0 }\n// misplaced\ninit {on_class_complete(f)}\n"),
        ["\n// misplaced\ninit {on_class_complete(f)}\n"]
    );
}

#[test]
fn a_second_init_is_a_verbatim_region() {
    assert_eq!(
        regions("init { }\n\ninit  { }\n\nfunction main() ~> I32 { 0 }\n"),
        ["init { }\n\ninit  { }\n\n"]
    );
}

#[test]
fn a_valid_init_has_no_verbatim_regions() {
    let formatted = format("import a::x;\ninit { on_class_complete(f); }\n");
    assert!(formatted.diagnostics().is_empty());
    assert_eq!(formatted.verbatim_regions(), []);
}
