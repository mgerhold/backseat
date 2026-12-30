//! The diagnostics of attributes (decision 0036, §18; decision 0033, §3; #497, #492): a handler
//! attribute on a declared class, written or injected, is the interim `E0023` (not supported
//! yet), once per attribute, labeled on the attribute; an `intrinsic::` attribute outside `core`
//! is `E0080` (an intrinsic declaration outside `core`) in every position that the parser
//! accepts, labeled on its path; an attribute after `export` also has its `E0021` (an unexpected
//! token); a handler attribute with arguments only has the `E0023` of its arguments.
#![cfg(test)]

#[expect(dead_code, reason = "these tests use only some of the shared helpers")]
mod common;

use backseat_diagnostics::DiagnosticCode;
use common::Analyzed;

/// The message of the interim `E0023` of a handler attribute.
const HANDLER: &str = "attribute handlers are not supported yet";

/// The message of `E0080` (an intrinsic declaration outside `core`).
const OUTSIDE_CORE: &str = "intrinsic declarations are only allowed in the `core` library";

/// A function `main`, added to inputs that only test other declarations.
const MAIN: &str = "function main() ~> I32 { 0 }\n";

/// Each diagnostic of `analyzed` in order: its code, message, the one-based line and column of
/// its primary label and the label's text.
fn reported(analyzed: &Analyzed) -> Vec<(String, String, (u32, u32), String)> {
    analyzed
        .db
        .diagnostics()
        .unwrap()
        .iter()
        .map(|diagnostic| {
            let span = diagnostic.primary_label().unwrap().span();
            (
                diagnostic
                    .code()
                    .map_or("", DiagnosticCode::as_str)
                    .to_owned(),
                diagnostic.message().to_owned(),
                analyzed.position(span),
                analyzed.text(span).to_owned(),
            )
        })
        .collect()
}

/// The expected entry of [`reported`] for an `E0080` at `at` on the attribute path `path`.
fn outside_core(at: (u32, u32), path: &str) -> (String, String, (u32, u32), String) {
    (
        "E0080".to_owned(),
        OUTSIDE_CORE.to_owned(),
        at,
        path.to_owned(),
    )
}

/// The expected entry of [`reported`] for an `E0023` with `message` at `at` on `text`.
fn not_supported(
    message: &str,
    at: (u32, u32),
    text: &str,
) -> (String, String, (u32, u32), String) {
    ("E0023".to_owned(), message.to_owned(), at, text.to_owned())
}

#[test]
fn handler_attributes_on_classes_are_not_supported_yet() {
    let text = format!("[[derive::add_fields]]\n[[derive::add_tag]] class P {{ }}\n{MAIN}");
    let analyzed = Analyzed::parse("attributes.bs", &text);
    assert_eq!(
        reported(&analyzed),
        [
            not_supported(HANDLER, (1, 1), "[[derive::add_fields]]"),
            not_supported(HANDLER, (2, 1), "[[derive::add_tag]]"),
        ]
    );
    // Asked again, nothing is reported twice.
    assert_eq!(analyzed.codes(), ["E0023", "E0023"]);
}

#[test]
fn intrinsic_attributes_outside_core_are_e0080_in_every_position() {
    let text = "[[intrinsic::I32]] class P {
    [[intrinsic::x]] x: I32;
    [[intrinsic::make]] function make() ~> I32 { 0 }
    inner: class { [[intrinsic::y]] y: I32; [[intrinsic::g]] function g() ~> I32 { 1 } };
}
[[intrinsic::f]] function main() ~> I32 { 0 }
[[intrinsic::putchar]] unsafe extern function putchar(c: I32) ~> I32;
";
    let analyzed = Analyzed::parse("attributes.bs", text);
    assert_eq!(
        reported(&analyzed),
        [
            outside_core((1, 3), "intrinsic::I32"),
            outside_core((2, 7), "intrinsic::x"),
            outside_core((3, 7), "intrinsic::make"),
            outside_core((4, 22), "intrinsic::y"),
            outside_core((4, 47), "intrinsic::g"),
            outside_core((6, 3), "intrinsic::f"),
            outside_core((7, 3), "intrinsic::putchar"),
        ],
        "{}",
        analyzed.rendered()
    );
}

#[test]
fn an_attribute_after_export_is_applied_and_reported_twice() {
    // The owner accepted both diagnostics for one attribute until #498.
    let text = format!("[[a]] export [[b]] class P {{ }}\n{MAIN}");
    let analyzed = Analyzed::parse_allowing_syntax_errors("attributes.bs", &text);
    assert_eq!(
        reported(&analyzed),
        [
            not_supported(HANDLER, (1, 1), "[[a]]"),
            (
                "E0021".to_owned(),
                "attributes must come before `export`".to_owned(),
                (1, 14),
                "[[b]]".to_owned()
            ),
            not_supported(HANDLER, (1, 14), "[[b]]"),
        ]
    );
}

#[test]
fn attributes_with_arguments_and_unsupported_positions_have_only_their_own_diagnostics() {
    // An intrinsic attribute outside `core` is `E0080` also with arguments.
    let text = "[[derive::tag(1)]] [[intrinsic::I32(2)]] class P {
    [[serde::skip]] x: I32;
}
[[log::trace]] function main() ~> I32 { 0 }
";
    let analyzed = Analyzed::parse_allowing_syntax_errors("attributes.bs", text);
    assert_eq!(
        reported(&analyzed),
        [
            not_supported("attribute arguments are not supported yet", (1, 14), "(1)"),
            outside_core((1, 22), "intrinsic::I32"),
            not_supported("attribute arguments are not supported yet", (1, 36), "(2)"),
            not_supported(
                "attributes on fields are not supported yet",
                (2, 5),
                "[[serde::skip]]"
            ),
            not_supported(
                "attributes on functions are not supported yet",
                (4, 1),
                "[[log::trace]]"
            ),
        ]
    );
}

#[test]
fn attributes_of_injected_classes_and_members() {
    // Labeled on the attribute (the path of an intrinsic attribute) inside the literal; an
    // intrinsic attribute on a field has no position diagnostic.
    let text = "comptime {
    inject(`{ [[derive::add_tag]] class Gen { [[intrinsic::a]] a: I32; } }`);
}
class P {
    comptime { inject(`{ [[intrinsic::b]] b: I32; }`); }
}
function main() ~> I32 { 0 }
";
    let analyzed = Analyzed::parse("attributes.bs", text);
    assert_eq!(
        reported(&analyzed),
        [
            not_supported(HANDLER, (2, 15), "[[derive::add_tag]]"),
            outside_core((2, 49), "intrinsic::a"),
            outside_core((5, 28), "intrinsic::b"),
        ],
        "{}",
        analyzed.rendered()
    );
}

#[test]
fn the_rejected_and_unsupported_forms_of_decision_0036() {
    // Decision 0036, Examples, "Rejected and unsupported forms"; until #498, the `E0074` of
    // `[[main]]` (a handler that is not `(T: Type) ~> Unit`) is the interim `E0023`, and so are
    // the other handler attributes that the parser accepts.
    let text = "export [[derive::add_tag]] class A { }
[[derive::add_tag, derive::add_fields]]
class B { }
[[log::trace]]
function f() ~> I32 { 1 }
[[derive::tag(1)]]
class C { }
[[derive::add_tag]]
comptime { }
class D {
    [[serde::skip]]
    x: I32;
}
[[main]]
class E { }
function main() ~> I32 { 0 }
";
    let analyzed = Analyzed::parse_allowing_syntax_errors("attributes.bs", text);
    let found: Vec<(String, String, (u32, u32))> = reported(&analyzed)
        .into_iter()
        .map(|(code, message, at, _)| (code, message, at))
        .collect();
    let expected = [
        ("E0021", "attributes must come before `export`", (1, 8)),
        ("E0023", HANDLER, (1, 8)),
        ("E0021", "expected `]`, found `,`", (2, 18)),
        (
            "E0023",
            "attributes on functions are not supported yet",
            (4, 1),
        ),
        (
            "E0023",
            "attribute arguments are not supported yet",
            (6, 14),
        ),
        (
            "E0021",
            "expected a declaration after attributes, found `comptime`",
            (9, 1),
        ),
        (
            "E0023",
            "attributes on fields are not supported yet",
            (11, 5),
        ),
        ("E0023", HANDLER, (14, 1)),
    ]
    .map(|(code, message, at)| (code.to_owned(), message.to_owned(), at));
    assert_eq!(found, expected, "{}", analyzed.rendered());
}
