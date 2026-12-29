//! Tests of paths `Left::name(…)` at the level of the [`Database`] (decision
//! 0020-classes-and-type-values, §7 rule 3, §8, §11; issue #333): calls of static functions
//! through a name, `Self`, a binding or a site on the left, chains, nested left sides, the checks
//! of the call (`E0010`, `E0012`), the errors of the left side (`E0006`, `E0007`, `E0054`) and
//! of the name after `::` (`E0059`), paths that are not called (`E0023`) and paths that depend
//! on a parameter, which are looked up per call (decision 0029-parameter-dependent-paths). ASTs
//! are built by parsing and lowering source text; rendered diagnostics are compared with
//! reviewed `insta` snapshots in `tests/snapshots/`.
#![cfg(test)]

mod common;

use backseat_sema::{CheckedBir, Value};
use common::{Analyzed, Position};

impl Analyzed {
    /// Parses and lowers `text`, which must have no syntax errors, into a new database.
    fn new(text: &str) -> Self {
        Self::parse("paths.bs", text)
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

    /// The names of the program's evaluation units, in order.
    fn unit_names(&self) -> Vec<String> {
        self.db
            .evaluation_units()
            .unwrap()
            .iter()
            .map(|unit| unit.name().to_owned())
            .collect()
    }

    /// The result of interpreting `main`.
    fn main_result(&self) -> Value {
        let main = self.function("main");
        self.db.interpret(main).unwrap().unwrap()
    }
}

// --- Calls through paths -------------------------------------------------------------------

#[test]
fn self_and_the_class_name_both_resolve() {
    let analyzed = Analyzed::new(
        "class Point {\n    function a() ~> I32 { Self::helper() }\n    \
         function b() ~> I32 { Point::helper() }\n    \
         function helper() ~> I32 { 7 }\n}\n\
         function main() ~> I32 { Point::a(); Point::b() }\n",
    );
    analyzed.assert_builds();
    assert_eq!(analyzed.main_result(), Value::I32(7));
}

#[test]
fn a_path_call_is_checked_like_a_function_call() {
    let analyzed = Analyzed::new(
        "class P {\n    function f(x: I32) ~> I32 { x }\n}\n\
         function main() ~> I32 {\n    P::f(1, 2);\n    P::f(unit)\n}\n",
    );
    assert_eq!(
        analyzed.reported(),
        [
            (
                "E0010",
                "function `P::f` takes 1 argument but 2 arguments were supplied",
                (5, 9)
            ),
            (
                "E0012",
                "mismatched types: expected `I32`, found `Unit`",
                (6, 10)
            ),
        ]
    );
    insta::assert_snapshot!(analyzed.rendered());
}

#[test]
fn left_sides_may_be_bindings_sites_and_chains() {
    // A `comptime let` binding, a chain whose left side is a call that returns a type, a site
    // with an argument and a chain inside `comptime`. Left sides in runtime code are sites of
    // their own; the one inside `comptime` is nested in the transfer.
    let analyzed = Analyzed::new(
        "class Box {\n    function Make() ~> Type { Inner }\n}\n\
         class Inner {\n    function get() ~> I32 { 7 }\n}\n\
         function Pick(T: Type) ~> Type { T }\n\
         function main() ~> I32 {\n    comptime let T = Inner;\n    T::get();\n    \
         Box::Make()::get();\n    Pick(Inner)::get();\n    comptime Pick(Box::Make())::get()\n}\n",
    );
    analyzed.assert_builds();
    assert_eq!(analyzed.main_result(), Value::I32(7));
    assert_eq!(
        analyzed.unit_names(),
        ["comptime@9:5", "type@11:5", "type@12:5", "comptime@13:5"]
    );
}

#[test]
fn a_nested_left_side_has_no_unit_of_its_own() {
    // Owner preference 2 on #333: `Outer(I32)` in `Outer(I32)::Inner()::f()` is evaluated while
    // the outer unit is built, and only the call of the resolved static function is dumped.
    let analyzed = Analyzed::new(
        "class Box {\n    function Inner() ~> Type { Leaf }\n}\n\
         class Leaf {\n    function f() ~> I32 { 5 }\n}\n\
         function Outer(T: Type) ~> Type { Box }\n\
         class Q {\n    x: Outer(I32)::Inner();\n}\n\
         function main() ~> I32 {\n    comptime Outer(I32)::Inner()::f()\n}\n",
    );
    analyzed.assert_builds();
    assert_eq!(analyzed.main_result(), Value::I32(5));
    assert_eq!(analyzed.unit_names(), ["type@9:8", "comptime@12:5"]);
    let units: Vec<String> = analyzed
        .db
        .evaluation_units()
        .unwrap()
        .iter()
        .map(|unit| unit.dump())
        .collect();
    insta::assert_snapshot!(units.join("\n"));
}

#[test]
fn a_failing_nested_left_side_carries_the_outer_label() {
    let analyzed = Analyzed::new(
        "function Loop() ~> Type { Loop() }\n\
         class P {\n    function f() ~> I32 { 1 }\n}\n\
         class Q {\n    x: Loop()::f();\n}\n\
         function main() ~> I32 {\n    comptime Loop()::f();\n    Loop()::f()\n}\n",
    );
    assert_eq!(analyzed.codes(), ["E0043", "E0043", "E0043"]);
    // In a field type and inside `comptime`, the failure is labeled at the outer site; in
    // runtime code, the left side is a site of its own.
    let primary: Vec<(&str, &str)> = analyzed
        .db
        .diagnostics()
        .unwrap()
        .iter()
        .map(|diagnostic| {
            let label = diagnostic.primary_label().unwrap();
            (
                analyzed.text(label.span()),
                label.message().unwrap_or_default(),
            )
        })
        .collect();
    assert_eq!(
        primary,
        [
            ("Loop()::f()", "evaluated at compile time here"),
            ("comptime Loop()::f()", "evaluated at compile time here"),
            ("Loop()", "evaluated at compile time here"),
        ]
    );
    insta::assert_snapshot!(analyzed.rendered());
}

#[test]
fn a_path_in_a_type_position_is_a_site() {
    let analyzed = Analyzed::new(
        "class P {\n    function Make() ~> Type { I32 }\n}\n\
         function f(x: P::Make()) ~> P::Make() { x }\n\
         function main() ~> I32 { f(7) }\n",
    );
    analyzed.assert_builds();
    assert_eq!(analyzed.unit_names(), ["type@4:15", "type@4:29"]);
    assert_eq!(analyzed.main_result(), Value::I32(7));
}

// --- Errors of the left side ---------------------------------------------------------------

#[test]
fn a_left_side_that_is_not_a_type_is_reported() {
    let analyzed = Analyzed::new(
        "function answer() ~> I32 { 42 }\n\
         function main() ~> I32 {\n    Pont::f();\n    answer::f();\n    \
         comptime let n = 1;\n    n::f();\n    answer()::f()\n}\n",
    );
    assert_eq!(
        analyzed.reported(),
        [
            ("E0006", "unknown type `Pont`", (3, 5)),
            ("E0007", "expected a type, found function `answer`", (4, 5)),
            (
                "E0007",
                "expected a type, found a value of type `I32`",
                (6, 5)
            ),
            (
                "E0007",
                "expected a type, found a value of type `I32`",
                (7, 5)
            ),
        ]
    );
    insta::assert_snapshot!(analyzed.rendered());
}

#[test]
fn an_intrinsic_on_the_left_is_not_a_type() {
    let analyzed = Analyzed::new("function main() ~> I32 { read_env::f() }\n");
    assert_eq!(
        analyzed.reported(),
        [(
            "E0007",
            "expected a type, found intrinsic `read_env`",
            (1, 26)
        )]
    );
    assert_eq!(
        analyzed.labels(analyzed.single()).1,
        Vec::<(Position, String)>::new()
    );
}

#[test]
fn an_unknown_left_side_in_a_compile_time_only_function_is_only_e0006() {
    // Rule 39 does not report a name that denotes nothing; name resolution does.
    let analyzed = Analyzed::new(
        "function g(T: Type) ~> I32 { Missing::get() }\nfunction main() ~> I32 { 0 }\n",
    );
    assert_eq!(
        analyzed.reported(),
        [("E0006", "unknown type `Missing`", (1, 30))]
    );
}

#[test]
fn a_runtime_parameter_on_the_left_is_e0054() {
    let analyzed =
        Analyzed::new("function g(x: I32) ~> I32 { x::get() }\nfunction main() ~> I32 { g(1) }\n");
    assert_eq!(
        analyzed.reported(),
        [(
            "E0054",
            "parameter `x` cannot be used at compile time",
            (1, 29)
        )]
    );
    let (_, secondary) = analyzed.labels(analyzed.single());
    assert_eq!(
        secondary,
        [((1, 29), "compile-time context starts here".to_owned())]
    );
}

// --- Errors of the name after `::` ---------------------------------------------------------

#[test]
fn a_type_that_is_not_a_class_has_no_static_functions() {
    // The example of decision 0020, §8: `I32::x()` at 1:31.
    let analyzed = Analyzed::new("function main() ~> I32 { I32::x() }\n");
    assert_eq!(
        analyzed.reported(),
        [("E0059", "type `I32` has no static functions", (1, 31))]
    );
    assert_eq!(
        analyzed.single().notes(),
        ["only classes have static functions"]
    );
    insta::assert_snapshot!(analyzed.rendered());
}

#[test]
fn a_missing_static_function_is_e0059_with_a_note_for_a_field() {
    // The example of decision 0020, §8: `Point::x()` at 6:12.
    let analyzed = Analyzed::new(
        "class Point {\n    x: I32;\n}\n\nfunction main() ~> I32 {\n    Point::x()\n}\n",
    );
    assert_eq!(
        analyzed.reported(),
        [("E0059", "no static function `x` in class `Point`", (6, 12))]
    );
    assert_eq!(
        analyzed.single().notes(),
        ["`x` is a field of `Point`, not a static function"]
    );
    insta::assert_snapshot!(analyzed.rendered());
    let analyzed =
        Analyzed::new("class Point { }\nfunction main() ~> I32 { Self::f(); Point::seen() }\n");
    assert_eq!(
        analyzed.reported(),
        [
            ("E0006", "unknown type `Self`", (2, 26)),
            (
                "E0059",
                "no static function `seen` in class `Point`",
                (2, 44)
            ),
        ]
    );
}

#[test]
fn e0059_is_reported_once_the_value_of_a_site_is_known() {
    let analyzed = Analyzed::new(
        "class P {\n    function f() ~> I32 { 1 }\n}\n\
         function Id(T: Type) ~> Type { T }\n\
         function main() ~> I32 {\n    Id(I32)::f();\n    Id(P)::g();\n    Id(P)::f()\n}\n",
    );
    assert_eq!(
        analyzed.reported(),
        [
            ("E0059", "type `I32` has no static functions", (6, 14)),
            ("E0059", "no static function `g` in class `P`", (7, 12)),
        ]
    );
}

// --- Interim `E0023` -----------------------------------------------------------------------

#[test]
fn a_path_that_is_not_called_is_not_supported_yet() {
    let analyzed = Analyzed::new(
        "class P {\n    function Make() ~> Type { I32 }\n    function seen() ~> I32 { 1 }\n}\n\
         function f(x: P::Make) ~> I32 { 0 }\n\
         function main() ~> I32 { P::seen; 0 }\n",
    );
    assert_eq!(
        analyzed.reported(),
        [
            (
                "E0023",
                "paths that are not called are not supported yet",
                (5, 15)
            ),
            (
                "E0023",
                "paths that are not called are not supported yet",
                (6, 26)
            ),
        ]
    );
    insta::assert_snapshot!(analyzed.rendered());
}

#[test]
fn paths_that_depend_on_a_parameter_are_looked_up_per_call() {
    // Decision 0029-parameter-dependent-paths, §2 (replacing rule 39): in the body of a
    // compile-time-only function, a parameter, a `comptime let` binding or a call on the left of
    // a path makes it a dependent path, looked up each time the function runs. A built-in type, a
    // declared class and `Self` are statically known. `g` is never called before `main` calls it,
    // so nothing is reported, and the call runs each lookup.
    let analyzed = Analyzed::new(
        "class Inner {\n    function get() ~> I32 { 7 }\n    \
         function me(T: Type) ~> I32 { Self::get() }\n}\n\
         function Pick(T: Type) ~> Type { T }\n\
         function g(T: Type) ~> I32 {\n    comptime let U = Inner;\n    T::get();\n    \
         U::get();\n    Pick(Inner)::get();\n    Inner::get()\n}\n\
         function main() ~> I32 { comptime g(Inner) }\n",
    );
    assert_eq!(analyzed.reported(), []);
    analyzed.assert_builds();
    assert_eq!(analyzed.main_result(), Value::I32(7));
}

#[test]
fn a_path_that_depends_on_a_parameter_reports_nothing_until_it_is_called() {
    // The same paths in a function that is never called report nothing of their per-call phase
    // (decision 0029-parameter-dependent-paths, §3), also when no class has the static function.
    let analyzed = Analyzed::new(
        "function Pick(T: Type) ~> Type { T }\n\
         function g(T: Type) ~> I32 {\n    comptime let U = T;\n    T::nothing();\n    \
         U::nothing();\n    Pick(T)::nothing();\n    0\n}\n\
         function main() ~> I32 { 0 }\n",
    );
    assert_eq!(analyzed.reported(), []);
    analyzed.assert_builds();
}

#[test]
fn a_parameter_on_the_left_in_a_header_is_unknown() {
    // Parameters are not in scope in a header (decision 0020, §7 rule 2; compile-time-only
    // parameters are #337's), so `T` on the left of a path there is reported like `x: T`.
    let analyzed = Analyzed::new(
        "function g(T: Type, x: T, y: T::Make()) ~> I32 { 0 }\nfunction main() ~> I32 { 0 }\n",
    );
    assert_eq!(
        analyzed.reported(),
        [
            ("E0006", "unknown type `T`", (1, 24)),
            ("E0006", "unknown type `T`", (1, 30)),
        ]
    );
    assert!(matches!(analyzed.db.bir().unwrap(), CheckedBir::HasErrors));
}

#[test]
fn a_path_without_a_name_is_reported_only_by_the_parser() {
    let analyzed = Analyzed::parse_allowing_syntax_errors(
        "paths.bs",
        "class P {\n    function f() ~> I32 { 1 }\n}\n\
         function main() ~> I32 {\n    P::();\n    P::f()\n}\n",
    );
    assert_eq!(
        analyzed.reported(),
        [("E0021", "expected a name, found `(`", (5, 8))]
    );
}
