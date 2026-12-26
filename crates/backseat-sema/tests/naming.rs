//! Tests of the naming convention (`E0055`; decision 0019-milestone-3b-plan, §12, decision
//! 0020-classes-and-type-values, §5, §10, §15; issue #334): the rule for each kind of
//! declaration in both halves, type-valued parameters and bindings, the case of a name
//! (underscores, caseless and titlecase letters), the exceptions (extern functions, the
//! module-level `main`, names whose type has an error), the help with the converted first letter
//! and its adaptations, the notes with the reason, declarations named `Self` without a cascade, `This` as an ordinary name (#379),
//! injected declarations, names that come from a splice, and the independence of the convention from the other checks. ASTs are
//! built by parsing and lowering source text; rendered diagnostics are compared with reviewed
//! `insta` snapshots in `tests/snapshots/`.
#![cfg(test)]

mod common;

use std::collections::BTreeMap;
use std::rc::Rc;

use backseat_diagnostics::Diagnostic;
use backseat_sema::{CheckedBir, CheckedFunctionBir, Value};
use common::{Analyzed, Position};

impl Analyzed {
    /// Parses and lowers `text`, which must have no syntax errors, into a new database.
    fn new(text: &str) -> Self {
        Self::parse("naming.bs", text)
    }

    /// The code, message and primary position of every diagnostic.
    fn reported(&self) -> Vec<(&str, &str, Position)> {
        self.db
            .diagnostics()
            .unwrap()
            .iter()
            .map(|diagnostic| {
                (
                    diagnostic.code().unwrap().as_str(),
                    diagnostic.message(),
                    self.position(diagnostic.primary_label().unwrap().span()),
                )
            })
            .collect()
    }

    /// The messages of the `E0055` diagnostics.
    fn naming_messages(&self) -> Vec<&str> {
        self.db
            .diagnostics()
            .unwrap()
            .iter()
            .filter(|diagnostic| diagnostic.code().unwrap().as_str() == "E0055")
            .map(Diagnostic::message)
            .collect()
    }

    /// The only diagnostic, which must be `E0055`, with its notes and helps.
    fn single_naming(&self) -> (&str, Vec<String>, Vec<String>) {
        let diagnostic = self.single();
        assert_eq!(diagnostic.code().unwrap().as_str(), "E0055");
        (
            diagnostic.message(),
            diagnostic.notes().to_vec(),
            diagnostic.help().to_vec(),
        )
    }

    /// The result of interpreting `main`.
    fn main_result(&self) -> Value {
        self.db.interpret(self.function("main")).unwrap().unwrap()
    }
}

/// The entry point that the programs of these tests share.
const MAIN: &str = "function main() ~> I32 { 0 }\n";

// --- Declaration kinds -----------------------------------------------------------------------

#[test]
fn every_kind_of_declaration_follows_the_convention() {
    let analyzed = Analyzed::new(&format!(
        "class Point {{\n    x: I32;\n    kind: Type;\n    \
         function make() ~> I32 {{ 1 }}\n    function Make() ~> Type {{ Self }}\n}}\n\
         function answer(x: I32, T: Type, unit_: Unit) ~> I32 {{\n    \
         comptime let value = 1;\n    comptime let A = I32;\n    comptime let tokens = `{{ x }}`;\n    \
         comptime let Choose = Pick;\n    comptime let id = answer;\n    0\n}}\n\
         function Pick() ~> Type {{ I32 }}\n\
         unsafe extern function putchar(c: I32) ~> I32;\n{MAIN}"
    ));
    assert_eq!(
        analyzed.codes(),
        Vec::<&str>::new(),
        "{}",
        analyzed.rendered()
    );
}

#[test]
fn every_kind_of_declaration_is_reported_in_both_halves() {
    let analyzed = Analyzed::new(&format!(
        "class point {{\n    X: I32;\n    Kind: Type;\n    \
         function Make() ~> I32 {{ 1 }}\n    function make() ~> Type {{ Self }}\n}}\n\
         function Answer(X: I32, t: Type) ~> I32 {{\n    \
         comptime let Value = 1;\n    comptime let a = I32;\n    comptime let choose = Pick;\n    \
         0\n}}\n\
         function pick() ~> Type {{ I32 }}\n\
         function Pick() ~> Type {{ I32 }}\n\
         unsafe extern function putchar(C: I32) ~> I32;\n{MAIN}"
    ));
    assert_eq!(
        analyzed.reported(),
        [
            (
                "E0055",
                "class `point` must start with an uppercase letter",
                (1, 7)
            ),
            (
                "E0055",
                "field `X` must start with a lowercase letter",
                (2, 5)
            ),
            (
                "E0055",
                "field `Kind` must start with a lowercase letter",
                (3, 5)
            ),
            (
                "E0055",
                "static function `Make` must start with a lowercase letter",
                (4, 14)
            ),
            (
                "E0055",
                "static function `make` must start with an uppercase letter",
                (5, 14)
            ),
            (
                "E0055",
                "function `Answer` must start with a lowercase letter",
                (7, 10)
            ),
            (
                "E0055",
                "parameter `X` must start with a lowercase letter",
                (7, 17)
            ),
            (
                "E0055",
                "parameter `t` of type `Type` must start with an uppercase letter",
                (7, 25)
            ),
            (
                "E0055",
                "binding `Value` must start with a lowercase letter",
                (8, 18)
            ),
            (
                "E0055",
                "binding `a` must start with an uppercase letter",
                (9, 18)
            ),
            (
                "E0055",
                "binding `choose` must start with an uppercase letter",
                (10, 18)
            ),
            (
                "E0055",
                "function `pick` must start with an uppercase letter",
                (13, 10)
            ),
            (
                "E0055",
                "parameter `C` must start with a lowercase letter",
                (15, 32)
            ),
        ]
    );
    insta::assert_snapshot!(analyzed.rendered());
}

#[test]
fn a_binding_of_a_function_that_returns_type_is_uppercase() {
    // Owner (#315, review 3): `comptime let F = Pick;` names a type-producing function.
    let analyzed = Analyzed::new(&format!(
        "function Pick() ~> Type {{ I32 }}\n\
         function f() ~> I32 {{\n    comptime let F = Pick;\n    0\n}}\n{MAIN}"
    ));
    assert_eq!(analyzed.codes(), Vec::<&str>::new());
    let analyzed = Analyzed::new(&format!(
        "function Pick() ~> Type {{ I32 }}\n\
         function f() ~> I32 {{\n    comptime let pick = Pick;\n    0\n}}\n{MAIN}"
    ));
    assert_eq!(
        analyzed.single_naming(),
        (
            "binding `pick` must start with an uppercase letter",
            vec!["`pick` holds the function `Pick`, which returns `Type`".to_owned()],
            vec!["rename it to `Pick`".to_owned()],
        )
    );
    // A static function is named qualified (owner preference 1 on #333).
    let analyzed = Analyzed::new(&format!(
        "class P {{\n    function Make() ~> Type {{ I32 }}\n}}\n\
         function f() ~> I32 {{\n    comptime let make = P::Make;\n    0\n}}\n{MAIN}"
    ));
    assert!(
        analyzed
            .naming_messages()
            .contains(&"binding `make` must start with an uppercase letter"),
        "{}",
        analyzed.rendered()
    );
}

#[test]
fn a_binding_of_another_function_is_lowercase() {
    let analyzed = Analyzed::new(&format!(
        "function answer() ~> I32 {{ 42 }}\n\
         function f() ~> I32 {{\n    comptime let Answer = answer;\n    0\n}}\n{MAIN}"
    ));
    assert_eq!(
        analyzed.single_naming(),
        (
            "binding `Answer` must start with a lowercase letter",
            vec!["`Answer` holds the function `answer`, which does not return `Type`".to_owned()],
            vec!["rename it to `answer`".to_owned()],
        )
    );
}

#[test]
fn static_functions_returning_type_are_uppercase() {
    let analyzed = Analyzed::new(
        "class P {\n    function Make() ~> Type { I32 }\n    \
         function get() ~> I32 { 1 }\n}\n\
         function main() ~> I32 { P::get() }\n",
    );
    analyzed.assert_builds();
    let analyzed = Analyzed::new(&format!(
        "class P {{\n    function make() ~> Type {{ I32 }}\n}}\n{MAIN}"
    ));
    assert_eq!(
        analyzed.single_naming(),
        (
            "static function `make` must start with an uppercase letter",
            vec!["`make` returns `Type`, so it names a type".to_owned()],
            vec!["rename it to `Make`".to_owned()],
        )
    );
}

#[test]
fn a_static_main_is_checked_and_the_entry_point_is_not() {
    // Owner preference 3 on #334: the module-level `main` is never checked; `E0003` covers it.
    let analyzed = Analyzed::new("function main() ~> Type { I32 }\n");
    assert_eq!(analyzed.codes(), ["E0003", "E0048"]);
    let analyzed = Analyzed::new(&format!(
        "class P {{\n    function main() ~> Type {{ I32 }}\n}}\n{MAIN}"
    ));
    assert_eq!(
        analyzed.naming_messages(),
        ["static function `main` must start with an uppercase letter"]
    );
}

// --- Case of a name --------------------------------------------------------------------------

#[test]
fn leading_underscores_are_skipped_and_caseless_names_pass() {
    let analyzed = Analyzed::new(&format!(
        "class _Point {{\n    _x: I32;\n    名前: I32;\n}}\n\
         function _Make() ~> Type {{ I32 }}\n\
         function __answer(_1: I32, __: I32, _T: Type) ~> I32 {{\n    \
         comptime let _A = I32;\n    comptime let 値 = 1;\n    comptime let 型 = I32;\n    0\n}}\n\
         function 名() ~> Type {{ I32 }}\n\
         class 箱 {{ }}\n{MAIN}"
    ));
    assert_eq!(
        analyzed.codes(),
        Vec::<&str>::new(),
        "{}",
        analyzed.rendered()
    );
    // After the underscores, the first letter decides.
    let analyzed = Analyzed::new(&format!(
        "function _Answer() ~> I32 {{ 1 }}\nclass __point {{ }}\n{MAIN}"
    ));
    assert_eq!(
        analyzed.reported(),
        [
            (
                "E0055",
                "function `_Answer` must start with a lowercase letter",
                (1, 10)
            ),
            (
                "E0055",
                "class `__point` must start with an uppercase letter",
                (2, 7)
            ),
        ]
    );
    let helps: Vec<Vec<String>> = analyzed
        .db
        .diagnostics()
        .unwrap()
        .iter()
        .map(|diagnostic| diagnostic.help().to_vec())
        .collect();
    assert_eq!(
        helps,
        [
            vec!["rename it to `_answer`".to_owned()],
            vec!["rename it to `__Point`".to_owned()]
        ]
    );
}

#[test]
fn titlecase_counts_as_uppercase_and_unicode_letters_have_a_case() {
    let analyzed = Analyzed::new(&format!(
        "class ǅungla {{ }}\nclass Ärger {{ }}\nfunction ärger() ~> I32 {{ 1 }}\n{MAIN}"
    ));
    assert_eq!(
        analyzed.codes(),
        Vec::<&str>::new(),
        "{}",
        analyzed.rendered()
    );
    let analyzed = Analyzed::new(&format!(
        "function ǅungla() ~> I32 {{ 1 }}\nclass ärger {{ }}\n{MAIN}"
    ));
    let helps: Vec<Vec<String>> = analyzed
        .db
        .diagnostics()
        .unwrap()
        .iter()
        .map(|diagnostic| diagnostic.help().to_vec())
        .collect();
    assert_eq!(
        helps,
        [
            vec!["rename it to `ǆungla`".to_owned()],
            vec!["rename it to `Ärger`".to_owned()]
        ]
    );
}

// --- Exceptions ------------------------------------------------------------------------------

#[test]
fn extern_function_names_are_not_checked() {
    // Their names are C symbols (decision 0017 §6); their parameters are checked.
    let analyzed = Analyzed::new(&format!(
        "unsafe extern function PutChar(c: I32) ~> I32;\n\
         unsafe extern function SDL_Init(flags: I32) ~> I32;\n{MAIN}"
    ));
    assert_eq!(analyzed.codes(), Vec::<&str>::new());
}

#[test]
fn a_binding_whose_initializer_has_a_syntax_error_is_not_checked() {
    let analyzed = Analyzed::parse_allowing_syntax_errors(
        "naming.bs",
        &format!("function f() ~> I32 {{\n    comptime let B = 1 1;\n    0\n}}\n{MAIN}"),
    );
    assert_eq!(analyzed.codes(), ["E0021"]);
    assert_eq!(analyzed.naming_messages(), Vec::<&str>::new());
}

#[test]
fn names_whose_type_has_an_error_are_not_checked() {
    let analyzed = Analyzed::new(&format!(
        "class P {{\n    X: Missing;\n}}\n\
         function Make() ~> Missing {{ 1 }}\n\
         function f(T: Missing, U: P) ~> I32 {{\n    comptime let B = missing;\n    0\n}}\n\
         function Q() ~> P {{ 0 }}\n{MAIN}"
    ));
    assert_eq!(
        analyzed.codes(),
        ["E0006", "E0006", "E0006", "E0058", "E0005", "E0058"],
        "{}",
        analyzed.rendered()
    );
}

// --- Help and notes --------------------------------------------------------------------------

#[test]
fn the_help_converts_the_first_letter_with_the_full_case_mapping() {
    // Owner preference 2 on #334: `ß` becomes `SS`.
    let analyzed = Analyzed::new(&format!("function ßlock() ~> Type {{ I32 }}\n{MAIN}"));
    assert_eq!(
        analyzed.single_naming(),
        (
            "function `ßlock` must start with an uppercase letter",
            vec!["`ßlock` returns `Type`, so it names a type".to_owned()],
            vec!["rename it to `SSlock`".to_owned()],
        )
    );
}

#[test]
fn a_rename_to_a_keyword_or_self_asks_for_another_name() {
    // Owner preference 2 on #334: the help is `choose another name`, with the reason.
    let analyzed = Analyzed::new(&format!(
        "function Unit() ~> I32 {{ 0 }}\nfunction Class() ~> I32 {{ 0 }}\n{MAIN}"
    ));
    let notes: Vec<(Vec<String>, Vec<String>)> = analyzed
        .db
        .diagnostics()
        .unwrap()
        .iter()
        .map(|diagnostic| (diagnostic.notes().to_vec(), diagnostic.help().to_vec()))
        .collect();
    assert_eq!(
        notes,
        [
            (
                vec![
                    "`Unit` returns `I32`, not `Type`".to_owned(),
                    "`unit` is a keyword".to_owned()
                ],
                vec!["choose another name".to_owned()]
            ),
            (
                vec![
                    "`Class` returns `I32`, not `Type`".to_owned(),
                    "`class` is a keyword".to_owned()
                ],
                vec!["choose another name".to_owned()]
            ),
        ]
    );
    let analyzed = Analyzed::new(&format!("function f(self: Type) ~> I32 {{ 0 }}\n{MAIN}"));
    assert_eq!(
        analyzed.single_naming(),
        (
            "parameter `self` of type `Type` must start with an uppercase letter",
            vec![
                "`self` has type `Type`".to_owned(),
                "`Self` is reserved for the enclosing class".to_owned()
            ],
            vec!["choose another name".to_owned()],
        )
    );
    insta::assert_snapshot!(analyzed.rendered());
}

#[test]
fn a_letter_without_the_other_case_asks_for_another_name() {
    // `ĸ` (U+0138) is lowercase and has no uppercase form, so the rename would not change it.
    let analyzed = Analyzed::new(&format!("class ĸ {{ }}\n{MAIN}"));
    assert_eq!(
        analyzed.single_naming(),
        (
            "class `ĸ` must start with an uppercase letter",
            vec!["`ĸ` has no other case".to_owned()],
            vec!["choose another name".to_owned()],
        )
    );
}

#[test]
fn the_label_is_on_the_name_and_the_type_gives_the_reason() {
    // Owner preference 5 on #334: a note wherever the type decides.
    let analyzed = Analyzed::new(&format!(
        "function f(t: Type) ~> I32 {{\n    comptime let a = I32;\n    0\n}}\n{MAIN}"
    ));
    let diagnostics = analyzed.db.diagnostics().unwrap();
    let [parameter, binding] = diagnostics else {
        panic!("two diagnostics expected:\n{}", analyzed.rendered());
    };
    assert_eq!(parameter.notes(), ["`t` has type `Type`"]);
    assert_eq!(binding.notes(), ["`a` holds a `Type`"]);
    assert_eq!(
        analyzed.labels(parameter),
        ((1, 12), Vec::<(Position, String)>::new())
    );
    assert_eq!(
        parameter.primary_label().unwrap().message(),
        Some("expected an uppercase first letter")
    );
    insta::assert_snapshot!(analyzed.rendered());
}

#[test]
fn the_type_gives_the_reason_for_a_lowercase_name_too() {
    // Owner answer on #355: a note wherever the type decides, also for names that must be
    // lowercase because of their type; classes and fields have a fixed case and get none.
    let analyzed = Analyzed::new(&format!(
        "class P {{\n    X: Type;\n    function Make() ~> Unit {{ }}\n}}\n\
         unsafe extern function putchar(c: I32) ~> I32;\n\
         function Answer(X: I32, Tokens: TokenSequence) ~> I32 {{\n    \
         comptime let A = 1;\n    comptime let U = unit;\n    comptime let T = `{{ x }}`;\n    \
         comptime let F = putchar;\n    0\n}}\n{MAIN}"
    ));
    let notes: Vec<(&str, Vec<String>)> = analyzed
        .db
        .diagnostics()
        .unwrap()
        .iter()
        .map(|diagnostic| (diagnostic.message(), diagnostic.notes().to_vec()))
        .collect();
    let note = |text: &str| vec![text.to_owned()];
    assert_eq!(
        notes,
        [
            ("field `X` must start with a lowercase letter", vec![]),
            (
                "static function `Make` must start with a lowercase letter",
                note("`Make` returns `Unit`, not `Type`")
            ),
            (
                "function `Answer` must start with a lowercase letter",
                note("`Answer` returns `I32`, not `Type`")
            ),
            (
                "parameter `X` must start with a lowercase letter",
                note("`X` has type `I32`, not `Type`")
            ),
            (
                "parameter `Tokens` must start with a lowercase letter",
                note("`Tokens` has type `TokenSequence`, not `Type`")
            ),
            (
                "binding `A` must start with a lowercase letter",
                note("`A` holds an `I32`, not a `Type`")
            ),
            (
                "binding `U` must start with a lowercase letter",
                note("`U` holds a `Unit`, not a `Type`")
            ),
            (
                "binding `T` must start with a lowercase letter",
                note("`T` holds a `TokenSequence`, not a `Type`")
            ),
            (
                "binding `F` must start with a lowercase letter",
                note("`F` holds the function `putchar`, which does not return `Type`")
            ),
        ]
    );
}

// --- `Self` ----------------------------------------------------------------------------------

#[test]
fn every_kind_of_declaration_named_self_is_reported_without_a_cascade() {
    // Decision 0020 §5: a class, a function, a static function, an extern function, a field, a
    // parameter and a `comptime let`. Outside a class, their uses resolve to them.
    let cases = [
        "class Self { }\nfunction main() ~> I32 { comptime let T = Self; 0 }\n",
        "function Self() ~> I32 { 1 }\nfunction main() ~> I32 { Self() }\n",
        "class P {\n    function Self() ~> I32 { 1 }\n}\nfunction main() ~> I32 { P::Self() }\n",
        "unsafe extern function Self() ~> I32;\nfunction main() ~> I32 { unsafe { Self() } }\n",
        "class P {\n    Self: I32;\n}\nfunction main() ~> I32 { 0 }\n",
        "function f(Self: I32) ~> I32 { Self }\nfunction main() ~> I32 { f(1) }\n",
        "function main() ~> I32 {\n    comptime let Self = 1;\n    comptime Self\n}\n",
    ];
    for text in cases {
        let analyzed = Analyzed::new(text);
        let diagnostic = analyzed.single();
        assert_eq!(diagnostic.code().unwrap().as_str(), "E0055", "{text}");
        assert_eq!(
            diagnostic.message(),
            "the name `Self` is reserved for the enclosing class"
        );
        assert_eq!(diagnostic.help(), ["choose another name"]);
        assert_eq!(
            analyzed.text(diagnostic.primary_label().unwrap().span()),
            "Self"
        );
    }
    // The declaration is otherwise checked normally: the uses evaluate it.
    let analyzed = Analyzed::new(
        "function main() ~> I32 {\n    comptime let Self = 1;\n    comptime Self\n}\n",
    );
    assert_eq!(analyzed.main_result(), Value::I32(1));
    let analyzed =
        Analyzed::new("function Self() ~> I32 { 1 }\nfunction main() ~> I32 { comptime Self() }\n");
    assert_eq!(analyzed.main_result(), Value::I32(1));
    insta::assert_snapshot!(analyzed.rendered());
}

#[test]
fn this_is_an_ordinary_name() {
    // Regression test for #379: `This` is no longer reserved. A class named `This` is reached
    // through its name, also inside another class, where `This` used to denote the enclosing
    // class.
    let analyzed = Analyzed::new(
        "class This {\n    function make() ~> I32 { 7 }\n}\n\
         class P {\n    function get() ~> I32 { This::make() }\n}\n\
         function main() ~> I32 { P::get() }\n",
    );
    assert_eq!(analyzed.reported(), []);
    assert_eq!(analyzed.main_result(), Value::I32(7));
    // A parameter, also of a static function inside a class, and a binding named `This`.
    let analyzed = Analyzed::new(
        "class P {\n    function Pick(This: Type) ~> Type { This }\n}\n\
         function size(x: P::Pick(I32)) ~> I32 { x }\n\
         function main() ~> I32 {\n    comptime let This = P::Pick(I32);\n    size(comptime same_type(This, I32))\n}\n",
    );
    assert_eq!(analyzed.reported(), []);
    assert_eq!(analyzed.main_result(), Value::I32(1));
}

// --- Injected declarations and independence ------------------------------------------------

#[test]
fn injected_declarations_are_checked_like_written_ones() {
    let analyzed = Analyzed::new(
        "comptime {\n    inject(`{ function Make() ~> I32 { 1 } }`);\n}\n\
         function main() ~> I32 { Make() }\n",
    );
    assert_eq!(
        analyzed.reported(),
        [(
            "E0055",
            "function `Make` must start with a lowercase letter",
            (2, 24)
        )]
    );
    assert_eq!(
        analyzed.labels(analyzed.single()).1,
        [
            ((2, 5), "injected here".to_owned()),
            ((1, 1), "injected by this compile-time block".to_owned())
        ]
    );
    insta::assert_snapshot!(analyzed.rendered());
}

#[test]
fn a_name_that_a_splice_created_gets_the_splice_note_and_no_rename_help() {
    // Owner preference 2 on #334: the name is not written where it is declared, so no rename
    // is suggested. A created name has the span of its splice, which the primary label is on.
    let analyzed = Analyzed::new(
        "class Point {\n}\n\
         comptime {\n    inject(`{ function make($(Point): I32) ~> I32 { comptime let $(Point) = 1; 0 } }`);\n}\n\
         function main() ~> I32 { make(1) }\n",
    );
    assert_eq!(
        analyzed.reported(),
        [
            (
                "E0055",
                "parameter `Point` must start with a lowercase letter",
                (4, 29)
            ),
            (
                "E0055",
                "binding `Point` must start with a lowercase letter",
                (4, 66)
            ),
        ]
    );
    let [parameter, binding] = analyzed.db.diagnostics().unwrap() else {
        panic!("expected two diagnostics");
    };
    assert_eq!(
        parameter.notes(),
        [
            "`Point` has type `I32`, not `Type`",
            "the name comes from this splice"
        ]
    );
    assert_eq!(
        binding.notes(),
        [
            "`Point` holds an `I32`, not a `Type`",
            "the name comes from this splice"
        ]
    );
    for diagnostic in [parameter, binding] {
        assert_eq!(diagnostic.help(), Vec::<String>::new());
        // No second label on the splice: the primary label is already there.
        assert!(
            analyzed
                .labels(diagnostic)
                .1
                .iter()
                .all(|(_, message)| message != "the name comes from this splice")
        );
    }
}

#[test]
fn a_name_taken_over_from_another_literal_is_labeled_there_and_at_its_splice() {
    let analyzed = Analyzed::new(
        "function taken() ~> TokenSequence {\n    `{ Taken }`\n}\n\
         comptime {\n    inject(`{ function $(taken())() ~> I32 { 0 } }`);\n}\n\
         function main() ~> I32 { 0 }\n",
    );
    assert_eq!(
        analyzed.reported(),
        [(
            "E0055",
            "function `Taken` must start with a lowercase letter",
            (2, 8)
        )]
    );
    let (_, notes, help) = analyzed.single_naming();
    assert_eq!(
        notes,
        [
            "`Taken` returns `I32`, not `Type`",
            "the name comes from this splice"
        ]
    );
    assert_eq!(help, Vec::<String>::new());
    assert_eq!(
        analyzed.labels(analyzed.single()).1,
        [
            ((5, 24), "the name comes from this splice".to_owned()),
            ((5, 5), "injected here".to_owned()),
            ((4, 1), "injected by this compile-time block".to_owned())
        ]
    );
    insta::assert_snapshot!(analyzed.rendered());
}

#[test]
fn a_failed_block_reports_the_names_it_injected() {
    // The block injects `Make`, then fails; the rollback detaches `Make`, whose diagnostics the
    // block's outcome reports.
    let mut analyzed = Analyzed::new(
        "function main() ~> I32 { 0 }\n\
         comptime {\n    inject(`{ function Make() ~> I32 { 42 } }`);\n    read_env(`{ PORT }`);\n}\n",
    );
    analyzed
        .db
        .set_environment(Rc::new(BTreeMap::<String, String>::new()));
    assert_eq!(analyzed.codes(), ["E0055", "E0045"]);
    assert_eq!(
        analyzed.naming_messages(),
        ["function `Make` must start with a lowercase letter"]
    );
}

#[test]
fn a_violation_does_not_keep_a_function_from_being_built_or_evaluated() {
    // The convention is independent of the other checks (owner preference 4 on #334): `Make`
    // is still built and evaluated, and nothing follows from the violation.
    let analyzed = Analyzed::new(
        "function Make() ~> I32 { 7 }\n\
         function main() ~> I32 { comptime Make() }\n",
    );
    assert_eq!(analyzed.codes(), ["E0055"]);
    assert!(matches!(
        analyzed.db.function_bir(analyzed.function("Make")).unwrap(),
        CheckedFunctionBir::Built(_)
    ));
    assert_eq!(analyzed.main_result(), Value::I32(7));
    // The file has an error, so the program is not built.
    assert_eq!(analyzed.db.bir().unwrap(), CheckedBir::HasErrors);
    // A block that calls a function with a violation still runs and injects.
    let analyzed = Analyzed::new(
        "function Emit() ~> TokenSequence { `{ function answer() ~> I32 { 42 } }` }\n\
         comptime {\n    inject(Emit());\n}\n\
         function main() ~> I32 { answer() }\n",
    );
    assert_eq!(analyzed.codes(), ["E0055"], "{}", analyzed.rendered());
    assert_eq!(analyzed.main_result(), Value::I32(42));
}
