//! The initialization `init { … }` of decision 0026 (§1, §15) in the formatter: since `init`
//! became a keyword (#401), the formatter treats an initialization as a declaration, so that it
//! is not left as an unknown node. This is a regression test: a valid `init` inside a
//! token-sequence literal, whose contents are formatted, was not formatted idempotently. The
//! formatting rules of `init` themselves (decision 0026 §15) are tested by #405.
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
    /// An initialization in a literal is formatted as a declaration of the literal's contents.
    init_in_a_literal:
        "comptime { inject(`{ init { } function f() ~> I32 { 1 } }`); }\n"
        => "comptime {\n    inject(`{\n        init { }\n\n        function f() ~> I32 {\n            1\n        }\n    }`);\n}\n";
    /// At the top level, an initialization is formatted where it stands, like a compile-time
    /// block, and not kept verbatim.
    init_at_the_top_level:
        "init{on_class_complete(f)}\nfunction main() ~> I32 { 0 }\n"
        => "init {\n    on_class_complete(f)\n}\n\nfunction main() ~> I32 {\n    0\n}\n";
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
