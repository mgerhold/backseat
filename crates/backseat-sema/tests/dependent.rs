//! Two-phase checking of compile-time-only bodies (decision 0029-parameter-dependent-paths;
//! #431) at the level of the [`Database`](backseat_sema::Database): dependent paths are checked
//! once, statically, and looked up per call; each call that fails a lookup or a check point
//! reports one diagnostic with the static code, the label naming what was found and the
//! call-stack labels; memo misses report a failure once; static errors are reported once and
//! cascade into no call. Rendered diagnostics are compared with reviewed `insta` snapshots in
//! `tests/snapshots/`.
#![cfg(test)]

#[expect(dead_code, reason = "these tests use only some of the shared helpers")]
mod common;

use backseat_sema::Value;
use common::{Analyzed, Position};

impl Analyzed {
    /// Parses and lowers `text`, which must have no syntax errors, into a new database.
    fn new(text: &str) -> Self {
        Self::parse("dependent.bs", text)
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

    /// The labels of the only diagnostic: the primary position, then each secondary label.
    fn single_labels(&self) -> (Position, Vec<(Position, String)>) {
        self.labels(self.single())
    }
}

/// The first example of the decision with `Wrap(Plain)`.
const PLAIN: &str = "class Point {
    function Make() ~> Type { I32 }
}

class Plain {
    x: I32;
}

function Wrap(T: Type) ~> Type {
    class { inner: T::Make(); }
}

function main() ~> I32 {
    comptime field_count(Wrap(Plain))
}
";

#[test]
fn a_failing_lookup_is_e0059_with_the_left_side_and_the_call_stack() {
    let analyzed = Analyzed::new(PLAIN);
    insta::assert_snapshot!(analyzed.rendered());
    assert_eq!(
        analyzed.reported(),
        [(
            "E0059",
            "no static function `Make` in class `Plain`",
            (10, 23)
        )]
    );
    assert_eq!(
        analyzed.single_labels(),
        (
            (10, 23),
            vec![
                ((10, 20), "`T` is `Plain` here".to_owned()),
                ((14, 26), "in `Wrap`, called here".to_owned()),
                ((14, 5), "evaluated at compile time here".to_owned()),
            ]
        )
    );
}

#[test]
fn a_successful_lookup_creates_the_type() {
    let analyzed = Analyzed::new(&PLAIN.replace("Wrap(Plain)", "Wrap(Point)"));
    analyzed.assert_builds();
    assert_eq!(
        analyzed.db.interpret(analyzed.function("main")).unwrap(),
        Ok(Value::I32(1))
    );
}

#[test]
fn a_failing_check_point_names_what_the_call_returned() {
    // The example "Positions" of the decision with `Point::Make` returning `I32`: the call
    // fails at line 4 with `E0012` (mismatched types) and stops there.
    let analyzed = Analyzed::new(
        "class Point {
    function size() ~> I32 { 3 }
    function register() ~> Unit { }
    function make() ~> I32 { 3 }
}

function Make(T: Type) ~> Type {
    comptime let n = T::size();
    T::register();
    comptime let c = field_count(T::make());
    comptime let G = T::make()::Get();
    class { x: G; y: T::make(); }
}

function main() ~> I32 {
    comptime field_count(Make(Point))
}
",
    );
    insta::assert_snapshot!(analyzed.rendered());
    assert_eq!(
        analyzed.reported(),
        [(
            "E0012",
            "mismatched types: expected `Type`, found `I32`",
            (10, 34)
        )]
    );
    assert_eq!(
        analyzed.single_labels(),
        (
            (10, 34),
            vec![
                (
                    (10, 34),
                    "`T::make()` returns `I32` here (`T` is `Point`)".to_owned()
                ),
                ((16, 26), "in `Make`, called here".to_owned()),
                ((16, 5), "evaluated at compile time here".to_owned()),
            ]
        )
    );
}

#[test]
fn a_path_call_with_wrong_arguments_is_e0010_or_e0012_at_the_call() {
    let count = Analyzed::new(
        "class Point {
    function Make(n: I32) ~> Type { I32 }
}

function Wrap(T: Type) ~> Type {
    class { inner: T::Make(); }
}

function main() ~> I32 {
    comptime field_count(Wrap(Point))
}
",
    );
    insta::assert_snapshot!("wrong_argument_count", count.rendered());
    assert_eq!(
        count.single_labels(),
        (
            (6, 27),
            vec![
                ((2, 14), "function defined here".to_owned()),
                ((6, 20), "`T` is `Point` here".to_owned()),
                ((10, 26), "in `Wrap`, called here".to_owned()),
                ((10, 5), "evaluated at compile time here".to_owned()),
            ]
        )
    );
    let ty = Analyzed::new(
        "class Point {
    function Make(n: I32) ~> Type { I32 }
}

function Wrap(T: Type) ~> Type {
    class { inner: T::Make(I32); }
}

function main() ~> I32 {
    comptime field_count(Wrap(Point))
}
",
    );
    insta::assert_snapshot!("wrong_argument_type", ty.rendered());
    assert_eq!(
        ty.reported(),
        [(
            "E0012",
            "mismatched types: expected `I32`, found `Type`",
            (6, 28)
        )]
    );
}

#[test]
fn static_errors_of_a_factory_are_reported_once_and_cascade_into_no_call() {
    // A factory with an error of its own is reported once, whether it is called never, once
    // or twice; its calls fail silently (`HasErrors`), and the lookups never run.
    let never = Analyzed::new(
        "function Unused(T: Type) ~> Type {
    comptime let n = T::size();
    class { a: missing(); b: T::Make(); }
}

function main() ~> I32 {
    0
}
",
    );
    assert_eq!(
        never.reported(),
        [("E0005", "cannot find `missing` in this file", (3, 16))]
    );
    let twice = Analyzed::new(
        "class Plain { }

function Broken(T: Type) ~> Type {
    class { a: missing(); b: T::Make(); }
}

function main() ~> I32 {
    comptime let a = field_count(Broken(Plain));
    comptime let b = field_count(Broken(Plain));
    0
}
",
    );
    assert_eq!(
        twice.reported(),
        [("E0005", "cannot find `missing` in this file", (4, 16))]
    );
}

#[test]
fn each_call_reports_its_own_failure() {
    let analyzed = Analyzed::new(
        "class A {
    function make() ~> I32 { 1 }
}

class B { }

function Wrap(T: Type) ~> Type {
    class { inner: T::make(); }
}

function main() ~> I32 {
    comptime let a = field_count(Wrap(A));
    comptime let b = field_count(Wrap(B));
    0
}
",
    );
    insta::assert_snapshot!(analyzed.rendered());
    assert_eq!(
        analyzed.reported(),
        [
            (
                "E0007",
                "expected a type, found a value of type `I32`",
                (8, 20)
            ),
            ("E0059", "no static function `make` in class `B`", (8, 23)),
        ]
    );
}

/// The example "Memoize and \"so far\"" of the decision, with a second block that calls the
/// memoized factory again.
const SO_FAR: &str = "comptime {
    Memoize(Wrap)(P);
}

comptime {
    Memoize(Wrap)(P);
}

class P {
    comptime { }
    function Make() ~> Type { I32 }
}

function Wrap(T: Type) ~> Type {
    class { inner: T::Make(); }
}

function main() ~> I32 {
    0
}
";

#[test]
fn a_memo_miss_that_fails_a_lookup_so_far_is_reported_once_with_the_order_hint() {
    let analyzed = Analyzed::new(SO_FAR);
    insta::assert_snapshot!(analyzed.rendered());
    assert_eq!(
        analyzed.reported(),
        [(
            "E0059",
            "no static function `Make` in class `P` so far",
            (15, 23)
        )]
    );
    let diagnostic = analyzed.single();
    assert_eq!(
        diagnostic.notes(),
        [
            "a class is built in source order: `Make` is written after `comptime@10:5`, which had \
          not finished"
        ]
    );
    assert_eq!(diagnostic.help(), ["move it before the block"]);
    let (_, labels) = analyzed.single_labels();
    assert!(labels.contains(&((11, 14), "written after the block".to_owned())));
    assert!(labels.contains(&((15, 20), "`T` is `P` here".to_owned())));
}

#[test]
fn a_kept_lookup_failure_of_a_block_gets_the_order_hint() {
    // Without `Memoize`, the block's run fails with the per-call `E0059` (a static function
    // that does not exist), which it keeps; it is rendered with the hint of decision
    // 0021-reflection, §14 for the class that the lookup looked in.
    let analyzed = Analyzed::new(
        "class P {
    comptime { probe(); }
    function Make() ~> Type { I32 }
}

function Wrap(T: Type) ~> Type {
    class { inner: T::Make(); }
}

function probe() ~> I32 {
    comptime field_count(Wrap(P))
}

function main() ~> I32 {
    probe()
}
",
    );
    insta::assert_snapshot!(analyzed.rendered());
    let diagnostic = analyzed.single();
    assert_eq!(
        diagnostic.message(),
        "no static function `Make` in class `P` so far"
    );
    assert_eq!(diagnostic.help(), ["move it before the block"]);
}

#[test]
fn a_binding_initialized_by_a_dependent_path_takes_the_case_of_its_last_segment() {
    // The example "The naming convention" of the decision: `E0055` (a naming-convention
    // violation) at 3:18 only.
    let analyzed = Analyzed::new(
        "function f(T: Type) ~> I32 {
    comptime let X = T::Get();
    comptime let y = T::Get();
    comptime let n = T::count();
    comptime let m = n;
    0
}

function main() ~> I32 {
    0
}
",
    );
    assert_eq!(
        analyzed.reported(),
        [(
            "E0055",
            "binding `y` must start with an uppercase letter",
            (3, 18)
        )]
    );
    let diagnostic = analyzed.single();
    assert_eq!(
        diagnostic.notes(),
        ["`y` holds the result of `T::Get`, whose name starts with an uppercase letter"]
    );
    assert_eq!(diagnostic.help(), ["rename it to `Y`"]);
}

#[test]
fn a_value_known_per_call_is_not_callable_also_through_a_binding() {
    // `E0011` (a value that is not a function) instead of `E0040` (a call through a
    // compile-time binding), statically and once (decision 0029-parameter-dependent-paths, §17).
    let analyzed = Analyzed::new(
        "function Direct(T: Type) ~> Type {
    T::Pick()(I32)
}

function Bound(T: Type) ~> Type {
    comptime let K = T::Pick();
    K(I32)
}

function main() ~> I32 {
    0
}
",
    );
    let message = "a value that is known per call is not a function";
    assert_eq!(
        analyzed.reported(),
        [("E0011", message, (2, 5)), ("E0011", message, (7, 5))]
    );
    for diagnostic in analyzed.db.diagnostics().unwrap() {
        assert_eq!(
            diagnostic.notes(),
            ["no function can return a function yet"]
        );
        assert_eq!(
            diagnostic.primary_label().unwrap().message(),
            Some("known per call")
        );
    }
}

#[test]
fn a_left_side_that_is_not_a_type_is_e0007_statically() {
    let analyzed = Analyzed::new(
        "function Wrap(n: I32) ~> Type {
    comptime let x = n::make();
    I32
}

function main() ~> I32 {
    0
}
",
    );
    assert_eq!(
        analyzed.reported(),
        [(
            "E0007",
            "expected a type, found a value of type `I32`",
            (2, 22)
        )]
    );
    assert_eq!(
        analyzed.single().primary_label().unwrap().message(),
        Some("expected a type")
    );
}

/// The factory of the first example of the decision, applied to `arg` in `main`, after the
/// declarations `declarations`.
fn wrap(declarations: &str, arg: &str) -> Analyzed {
    Analyzed::new(&format!(
        "{declarations}
function Wrap(T: Type) ~> Type {{
    class {{ inner: T::Make(); }}
}}

function main() ~> I32 {{
    comptime field_count(Wrap({arg}))
}}
"
    ))
}

#[test]
fn a_lookup_in_a_built_in_type_or_a_field_is_e0059_with_its_note() {
    // Decision 0029-parameter-dependent-paths, §6: a built-in type has no static functions; a
    // field of the name gets the field note, as statically.
    let built_in = wrap("", "I32");
    assert_eq!(
        built_in.single().message(),
        "type `I32` has no static functions"
    );
    assert_eq!(
        built_in.single().notes(),
        ["only classes have static functions"]
    );
    let field = wrap("class Plain {\n    Make: I32;\n}\n", "Plain");
    assert_eq!(field.codes(), ["E0055", "E0059"], "{}", field.rendered());
    let diagnostic = &field.db.diagnostics().unwrap()[1];
    assert_eq!(
        diagnostic.message(),
        "no static function `Make` in class `Plain`"
    );
    assert_eq!(
        diagnostic.notes(),
        ["`Make` is a field of `Plain`, not a static function"]
    );
}

#[test]
fn a_lookup_in_a_complete_created_type_finds_its_static_functions() {
    // A created type is looked up once it is complete (decision 0029-parameter-dependent-paths,
    // §6): `Made()`'s class has `Make`; `Fielded()`'s class has only a field of that name.
    let found = wrap(
        "function Made() ~> Type {\n    class { function Make() ~> Type { I32 } }\n}\n",
        "Made()",
    );
    found.assert_builds();
    assert_eq!(
        found.db.interpret(found.function("main")).unwrap(),
        Ok(Value::I32(1))
    );
    let field = wrap(
        "function Fielded() ~> Type {\n    class { Make: I32; }\n}\n",
        "Fielded()",
    );
    let diagnostic = field
        .db
        .diagnostics()
        .unwrap()
        .iter()
        .find(|diagnostic| {
            diagnostic
                .code()
                .map(backseat_diagnostics::DiagnosticCode::as_str)
                == Some("E0059")
        })
        .unwrap_or_else(|| panic!("{}", field.rendered()));
    assert_eq!(
        diagnostic.message(),
        "no static function `Make` in class `class@2:5`"
    );
    assert_eq!(
        diagnostic.notes(),
        ["`Make` is a field of `class@2:5`, not a static function"]
    );
}

#[test]
fn an_argument_known_per_call_is_checked_against_the_parameter_of_a_function() {
    // The argument of a declared function is a check point against its parameter's type, with
    // the label on the parameter (decision 0029-parameter-dependent-paths, §5).
    let analyzed = Analyzed::new(
        "class Point {
    function make() ~> I32 { 3 }
}

function count(T: Type) ~> I32 {
    comptime field_count(T)
}

function count_made(T: Type) ~> I32 {
    comptime count(T::make())
}

function main() ~> I32 {
    comptime count_made(Point)
}
",
    );
    assert_eq!(
        analyzed.reported(),
        [(
            "E0012",
            "mismatched types: expected `Type`, found `I32`",
            (10, 20)
        )]
    );
    let (_, labels) = analyzed.single_labels();
    assert_eq!(
        labels.first(),
        Some(&((5, 19), "parameter declared here".to_owned()))
    );
    assert!(labels.contains(&(
        (10, 20),
        "`T::make()` returns `I32` here (`T` is `Point`)".to_owned()
    )));
}
