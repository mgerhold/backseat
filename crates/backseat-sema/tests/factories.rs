//! Tests of anonymous classes, compile-time-only functions and the creation of types at the level
//! of the [`Database`] (decision 0022-factories-and-identity, §1–§5, §9, §11; issue #337):
//! freshness, creation order and reflection during creation, the scope of the members, per-call
//! evaluation in compile-time-only functions, self-containing classes (`E0061`), and the
//! diagnostics that anonymous types extend (`E0005`, `E0048`, `E0055`, `E0057`, `E0058`).
#![cfg(test)]

#[expect(dead_code, reason = "these tests use only some of the shared helpers")]
mod common;

use backseat_sema::{CheckedBir, Value};
use common::Analyzed;

/// The factory of the examples of decision 0022.
const BOX: &str = "function Box(T: Type) ~> Type {
    class {
        value: T;
    }
}
";

impl Analyzed {
    /// Parses and lowers `text`, which must have no syntax errors, into a new database.
    fn new(text: &str) -> Self {
        Self::parse("factories.bs", text)
    }

    /// The result of interpreting `main`.
    fn main(&self) -> Value {
        self.db.interpret(self.function("main")).unwrap().unwrap()
    }

    /// The code, the message and the primary position of each diagnostic, in order.
    fn reported(&self) -> Vec<(String, String, (u32, u32))> {
        self.db
            .diagnostics()
            .unwrap()
            .iter()
            .map(|diagnostic| {
                (
                    diagnostic.code().unwrap().as_str().to_owned(),
                    diagnostic.message().to_owned(),
                    self.labels(diagnostic).0,
                )
            })
            .collect()
    }
}

#[test]
fn every_evaluation_of_a_class_expression_creates_a_new_type() {
    let analyzed = Analyzed::new(&format!(
        "{BOX}function main() ~> I32 {{\n    comptime same_type(Box(I32), Box(I32))\n}}\n"
    ));
    analyzed.assert_builds();
    assert_eq!(analyzed.main(), Value::I32(0));
}

#[test]
fn a_created_type_is_the_same_type_as_itself_and_has_its_fields() {
    let analyzed = Analyzed::new(&format!(
        "{BOX}function Id(T: Type) ~> Type {{\n    T\n}}\n\
         function main() ~> I32 {{\n    comptime let A = Box(I32);\n    \
         comptime same_type(Id(A), A)\n}}\n"
    ));
    analyzed.assert_builds();
    assert_eq!(analyzed.main(), Value::I32(1));
}

#[test]
fn members_are_created_in_member_order_and_self_sees_the_fields_so_far() {
    // `b: FieldType(Self, 0)` sees `a` (decision 0022, Examples, creation order).
    let pair = "function Pair(T: Type) ~> Type {
    class {
        a: T;
        b: FieldType(Self, 0);
    }
}
";
    let analyzed = Analyzed::new(&format!(
        "{pair}function main() ~> I32 {{\n    \
         comptime same_type(FieldType(Pair(TokenSequence), 1), TokenSequence)\n}}\n"
    ));
    analyzed.assert_builds();
    assert_eq!(analyzed.main(), Value::I32(1));

    // `FieldType(Self, 1)` in the second field is `E0056`: the type has 1 field so far.
    let analyzed = Analyzed::new(&format!(
        "{}function main() ~> I32 {{\n    comptime field_count(Pair(I32))\n}}\n",
        pair.replace("FieldType(Self, 0)", "FieldType(Self, 1)")
    ));
    let diagnostic = analyzed.single();
    assert_eq!(
        diagnostic.message(),
        "field index 1 is out of range for `class@2:5`, which has 1 field so far"
    );
    // The call-stack and site labels follow the label on the index; no block note.
    assert_eq!(
        analyzed.labels(diagnostic),
        (
            (4, 28),
            vec![
                ((8, 26), "in `Pair`, called here".to_owned()),
                ((8, 5), "evaluated at compile time here".to_owned()),
            ]
        )
    );
    assert_eq!(diagnostic.notes(), Vec::<String>::new());
    insta::assert_snapshot!(analyzed.rendered());
}

#[test]
fn a_static_function_body_cannot_see_the_parameters_of_the_factory() {
    // Decision 0022, Examples: `E0005` at 6:34 with the note and, since `T` holds a type, the
    // help.
    let analyzed = Analyzed::new(
        "function Box(T: Type) ~> Type {
    class {
        value: T;

        function size() ~> I32 {
            comptime field_count(T)
        }
    }
}

function main() ~> I32 {
    0
}
",
    );
    let diagnostic = analyzed.single();
    assert_eq!(diagnostic.code().unwrap().as_str(), "E0005");
    assert_eq!(analyzed.labels(diagnostic).0, (6, 34));
    assert_eq!(
        diagnostic.notes(),
        [
            "`T` is a parameter of `Box`, which the bodies of its class's static functions cannot see"
        ]
    );
    assert_eq!(
        diagnostic.help(),
        ["reach the class through `Self`, for example `FieldType(Self, 0)`"]
    );
    insta::assert_snapshot!(analyzed.rendered());

    // A hidden binding that holds no type gets the note but no help (owner preference 2 on
    // #337).
    let analyzed = Analyzed::new(
        "function Make(T: Type) ~> Type {
    comptime let n = 1;
    class {
        function size() ~> I32 {
            n
        }
    }
}

function main() ~> I32 {
    0
}
",
    );
    let diagnostic = analyzed.single();
    assert_eq!(
        diagnostic.notes(),
        [
            "`n` is a compile-time binding of `Make`, which the bodies of its class's static \
             functions cannot see"
        ]
    );
    assert_eq!(diagnostic.help(), Vec::<String>::new());
}

#[test]
fn compile_time_only_functions_evaluate_their_comptime_code_per_call() {
    // Decision 0019, §14: `size` is valid since it is compile-time-only; `E0054` and `E0039` are
    // not reported there, and `comptime e` has the type of `e`.
    let analyzed = Analyzed::new(
        "function size(T: Type) ~> I32 {
    comptime field_count(T)
}

function Pick() ~> Type {
    comptime I32
}

function count(T: Type) ~> I32 {
    comptime let n = field_count(T);
    n
}

class P {
    x: I32;
    y: Pick();
}

function main() ~> I32 {
    comptime size(P)
}
",
    );
    analyzed.assert_builds();
    assert_eq!(analyzed.main(), Value::I32(2));
    // The `comptime` code of compile-time-only functions has no units.
    let units: Vec<String> = analyzed
        .db
        .evaluation_units()
        .unwrap()
        .iter()
        .map(|unit| unit.name().to_owned())
        .collect();
    assert_eq!(units, ["type@16:8", "comptime@20:5"]);
    // The same body in a function that is not compile-time-only is `E0054`.
    let analyzed = Analyzed::new(
        "function size(t: I32) ~> I32 {\n    comptime field_count(t)\n}\n\
         function main() ~> I32 {\n    0\n}\n",
    );
    assert_eq!(analyzed.codes(), ["E0054"]);
}

#[test]
fn a_class_created_at_runtime_is_e0048() {
    let analyzed = Analyzed::new("function main() ~> I32 {\n    class { };\n    0\n}\n");
    let diagnostic = analyzed.single();
    assert_eq!(
        diagnostic.message(),
        "a class can only be created at compile time"
    );
    assert_eq!(analyzed.labels(diagnostic).0, (2, 5));
    insta::assert_snapshot!(analyzed.rendered());
}

#[test]
fn a_class_expression_as_a_parameter_type_is_e0058() {
    let analyzed = Analyzed::new(
        "function g(x: class { }) ~> I32 {\n    0\n}\n\nfunction main() ~> I32 {\n    0\n}\n",
    );
    let diagnostic = analyzed.single();
    assert_eq!(diagnostic.code().unwrap().as_str(), "E0058");
    assert_eq!(
        diagnostic.notes(),
        ["`class@1:15` is a class, and classes have no values yet"]
    );
}

#[test]
fn a_class_type_in_a_header_of_a_created_static_function_is_e0058_at_creation() {
    let analyzed = Analyzed::new(
        "function Make() ~> Type {
    class {
        function f() ~> Self {
            0
        }
    }
}

function main() ~> I32 {
    comptime field_count(Make())
}
",
    );
    let diagnostic = analyzed.single();
    assert_eq!(diagnostic.code().unwrap().as_str(), "E0058");
    assert_eq!(
        analyzed.labels(diagnostic),
        (
            (3, 25),
            vec![
                ((10, 26), "in `Make`, called here".to_owned()),
                ((10, 5), "evaluated at compile time here".to_owned()),
            ]
        )
    );
}

#[test]
fn an_anonymous_type_cannot_be_spliced() {
    let analyzed = Analyzed::new(
        "comptime {\n    inject(`{ function f() ~> I32 { field_count($(class { })) } }`);\n}\n\n\
         function main() ~> I32 {\n    0\n}\n",
    );
    let diagnostic = analyzed.single();
    assert_eq!(diagnostic.code().unwrap().as_str(), "E0057");
    assert_eq!(
        diagnostic.message(),
        "the anonymous type `class@2:51` cannot be spliced: it has no name"
    );
    assert_eq!(analyzed.labels(diagnostic).0, (2, 49));
}

#[test]
fn the_outer_example_creates_the_type_of_a_field() {
    // Decision 0020, Examples: the field type is the site `type@2:12`.
    let analyzed = Analyzed::new(
        "class Outer {
    inner: class { x: I32; };
}

function main() ~> I32 {
    comptime field_count(FieldType(Outer, 0))
}
",
    );
    analyzed.assert_builds();
    assert_eq!(analyzed.main(), Value::I32(1));
    let units: Vec<String> = analyzed
        .db
        .evaluation_units()
        .unwrap()
        .iter()
        .map(|unit| unit.name().to_owned())
        .collect();
    assert_eq!(units, ["type@2:12", "comptime@6:5"]);
}

#[test]
fn declared_classes_that_contain_themselves_are_e0061() {
    // Decision 0022, Examples: one `E0061` per cycle, at the class that comes first.
    let analyzed = Analyzed::new(
        "class A {
    b: B;
}

class B {
    a: A;
}

class Node { next: Self; }

function main() ~> I32 {
    0
}
",
    );
    assert_eq!(
        analyzed.reported(),
        [
            (
                "E0061".to_owned(),
                "class `A` contains itself".to_owned(),
                (2, 8)
            ),
            (
                "E0061".to_owned(),
                "class `Node` contains itself".to_owned(),
                (9, 20)
            ),
        ]
    );
    let diagnostics = analyzed.db.diagnostics().unwrap();
    assert_eq!(
        analyzed.labels(&diagnostics[0]).1,
        [((6, 8), "`B` contains `A` here".to_owned())]
    );
    assert_eq!(diagnostics[0].notes(), ["cycle: A.b → B.a → A"]);
    insta::assert_snapshot!(analyzed.rendered());
}

#[test]
fn a_cycle_through_a_factory_is_e0061() {
    let analyzed = Analyzed::new(&format!(
        "{BOX}\nclass A {{\n    b: Box(Self);\n}}\n\nfunction main() ~> I32 {{\n    0\n}}\n"
    ));
    let diagnostic = analyzed.single();
    assert_eq!(diagnostic.message(), "class `A` contains itself");
    assert_eq!(diagnostic.notes(), ["cycle: A.b → class@2:5.value → A"]);
    assert_eq!(
        analyzed.labels(diagnostic),
        (
            (8, 8),
            vec![((3, 16), "`class@2:5` contains `A` here".to_owned())]
        )
    );
}

#[test]
fn a_created_type_that_contains_itself_fails_its_creation_with_e0061() {
    let analyzed = Analyzed::new(
        "function Make() ~> Type {
    class {
        next: Self;
    }
}

function main() ~> I32 {
    comptime field_count(Make())
}
",
    );
    let diagnostic = analyzed.single();
    assert_eq!(diagnostic.code().unwrap().as_str(), "E0061");
    assert_eq!(diagnostic.notes(), ["cycle: class@2:5.next → class@2:5"]);
    assert_eq!(
        analyzed.labels(diagnostic),
        (
            (3, 15),
            vec![
                ((8, 26), "in `Make`, called here".to_owned()),
                ((8, 5), "evaluated at compile time here".to_owned()),
            ]
        )
    );
    insta::assert_snapshot!(analyzed.rendered());
}

#[test]
fn members_of_anonymous_classes_follow_the_naming_convention() {
    let analyzed = Analyzed::new(
        "function Make(T: Type) ~> Type {
    class {
        Value: T;

        function Get() ~> I32 {
            1
        }

        function make() ~> Type {
            I32
        }

        function Later() ~> T {
            1
        }
    }
}

function main() ~> I32 {
    0
}
",
    );
    // A field whose type depends on a value is still checked; a static function only if its
    // return type is known before the class is created.
    assert_eq!(
        analyzed.reported(),
        [
            (
                "E0055".to_owned(),
                "field `Value` must start with a lowercase letter".to_owned(),
                (3, 9)
            ),
            (
                "E0055".to_owned(),
                "static function `Get` must start with a lowercase letter".to_owned(),
                (5, 18)
            ),
            (
                "E0055".to_owned(),
                "static function `make` must start with an uppercase letter".to_owned(),
                (9, 18)
            ),
        ]
    );
}

#[test]
fn member_type_positions_must_be_types() {
    let analyzed = Analyzed::new(
        "function answer() ~> I32 {
    42
}

function Make() ~> Type {
    class {
        a: answer;
        b: Unknown;
        c: answer();
    }
}

function main() ~> I32 {
    0
}
",
    );
    assert_eq!(analyzed.codes(), ["E0007", "E0006", "E0007"]);
}

#[test]
fn a_path_with_an_anonymous_self_in_a_field_type_is_e0023() {
    let analyzed = Analyzed::new(
        "function Make() ~> Type {
    class {
        a: Self::Same();

        function Same() ~> Type {
            I32
        }
    }
}

function main() ~> I32 {
    0
}
",
    );
    let diagnostic = analyzed.single();
    assert_eq!(diagnostic.code().unwrap().as_str(), "E0023");
    assert_eq!(analyzed.labels(diagnostic), ((3, 12), Vec::new()));
    assert_eq!(
        diagnostic.notes(),
        ["this type is only known when the class is created"]
    );
}

#[test]
fn paths_with_an_anonymous_self_in_static_function_bodies_are_valid() {
    // Decision 0022, Examples, amended by owner preference 1 on #337: the bodies are checked per
    // created type, so `Self` is known there, also in the compile-time-only `Me`.
    let counter = "function Counter() ~> Type {
    class {
        function one() ~> I32 {
            1
        }

        function again() ~> I32 {
            Self::one()
        }

        function Me() ~> Type {
            Self::Same()
        }

        function Same() ~> Type {
            Self
        }
    }
}
";
    for (main, value) in [
        (
            "    comptime let C = Counter();\n    comptime same_type(C::Me(), C)\n",
            1,
        ),
        ("    comptime let C = Counter();\n    C::again()\n", 1),
        ("    comptime Counter()::again()\n", 1),
    ] {
        let analyzed = Analyzed::new(&format!("{counter}\nfunction main() ~> I32 {{\n{main}}}\n"));
        analyzed.assert_builds();
        assert_eq!(analyzed.main(), Value::I32(value), "{main}");
    }
}

#[test]
fn a_static_function_of_a_created_type_can_be_called_at_runtime() {
    // A call on the left of `::` is a site in runtime code; `get` is lowered with the program.
    let analyzed = Analyzed::new(&format!(
        "{}\nfunction main() ~> I32 {{\n    Box(I32)::get()\n}}\n",
        BOX.replace(
            "        value: T;\n",
            "        value: T;\n\n        function get() ~> I32 {\n            7\n        }\n"
        )
    ));
    analyzed.assert_builds();
    assert_eq!(analyzed.main(), Value::I32(7));
}

#[test]
fn each_created_type_evaluates_the_sites_of_its_static_functions() {
    // `comptime field_count(Self)` is keyed by (type, site): each type that requests `count` has
    // its own unit, named with the type (decision 0022-factories-and-identity, §6, §10). `#2` is
    // the type of `inner`, created by the unit of `B` before `B`'s own type; its `count` is
    // never requested.
    let analyzed = Analyzed::new(
        "function Make(T: Type) ~> Type {
    class {
        value: T;

        function count() ~> I32 {
            comptime field_count(Self)
        }
    }
}

function Wide() ~> Type {
    class {
        a: I32;
        b: I32;
        inner: Make(I32);
    }
}

function main() ~> I32 {
    comptime let A = Make(I32);
    comptime let B = Make(Wide());
    A::count();
    comptime B::count()
}
",
    );
    analyzed.assert_builds();
    assert_eq!(analyzed.main(), Value::I32(1));
    let units: Vec<String> = analyzed
        .db
        .evaluation_units()
        .unwrap()
        .iter()
        .map(|unit| unit.name().to_owned())
        .filter(|name| name.contains("::"))
        .collect();
    assert_eq!(
        units,
        ["class@2:5#1::comptime@6:13", "class@2:5#3::comptime@6:13"]
    );
}

#[test]
fn unknown_members_of_created_types_are_e0059() {
    let analyzed = Analyzed::new(&format!(
        "{}\nfunction main() ~> I32 {{\n    comptime let A = Box(I32);\n    A::value();\n    \
         A::nothing()\n}}\n",
        BOX.replace(
            "        value: T;\n",
            "        value: T;\n\n        function get() ~> I32 {\n            1\n        }\n"
        )
    ));
    assert_eq!(
        analyzed.reported(),
        [
            (
                "E0059".to_owned(),
                "no static function `value` in class `class@2:5`".to_owned(),
                (13, 8)
            ),
            (
                "E0059".to_owned(),
                "no static function `nothing` in class `class@2:5`".to_owned(),
                (14, 8)
            ),
        ]
    );
}

#[test]
fn self_at_runtime_in_a_static_function_of_a_created_type_is_e0048() {
    let analyzed = Analyzed::new(
        "function Box(T: Type) ~> Type {
    class {
        function get() ~> I32 {
            Self;
            1
        }
    }
}

function main() ~> I32 {
    Box(I32)::get()
}
",
    );
    let diagnostic = analyzed.single();
    assert_eq!(diagnostic.code().unwrap().as_str(), "E0048");
    assert_eq!(analyzed.labels(diagnostic).0, (4, 13));
    insta::assert_snapshot!(analyzed.rendered());
}

#[test]
fn identical_diagnostics_of_several_created_types_are_reported_once() {
    // `get` is requested for both types and has the same error in each: it is reported once,
    // with the note naming the first type. `never` is never requested, so its error is not
    // reported (decision 0022-factories-and-identity, §6).
    let analyzed = Analyzed::new(
        "function Box(T: Type) ~> Type {
    class {
        function get() ~> I32 {
            unit
        }

        function never() ~> I32 {
            unit
        }
    }
}

function main() ~> I32 {
    comptime let A = Box(I32);
    comptime let B = Box(I32);
    A::get();
    B::get()
}
",
    );
    let diagnostic = analyzed.single();
    assert_eq!(diagnostic.code().unwrap().as_str(), "E0012");
    assert_eq!(analyzed.labels(diagnostic).0, (4, 13));
    assert_eq!(diagnostic.notes(), ["in `get` of `class@2:5#1`"]);
    insta::assert_snapshot!(analyzed.rendered());
}

#[test]
fn recursive_compile_time_code_in_a_compile_time_only_function_exceeds_the_call_depth() {
    // The `comptime` code of a compile-time-only function runs per call (decision
    // 0022-factories-and-identity, §1), so recursion through it is a deep call stack, bounded by
    // the call-depth limit (`E0043`), not a nesting of sites.
    for text in [
        "function Loop(T: Type) ~> Type {\n    comptime let U = Loop(T);\n    U\n}\n\n\
         function main() ~> I32 {\n    comptime field_count(Loop(I32))\n}\n",
        "function size(T: Type) ~> I32 {\n    comptime size(T)\n}\n\n\
         function main() ~> I32 {\n    comptime size(I32)\n}\n",
    ] {
        let analyzed = Analyzed::new(text);
        assert_eq!(analyzed.codes(), ["E0043"], "{}", analyzed.rendered());
    }
}

#[test]
fn anonymous_classes_in_compile_time_blocks_are_checked() {
    // Regression test: the members of an anonymous class in a module-level or class-level
    // compile-time block were neither name-checked (`E0005`) nor checked against the naming
    // convention (`E0055`).
    for text in [
        "comptime {
    class {
        Value: I32;

        function Get() ~> I32 {
            missing
        }
    };
}

function main() ~> I32 {
    0
}
",
        "class Holder {
    comptime {
        class {
            Value: I32;

            function Get() ~> I32 {
                missing
            }
        };
    }
}

function main() ~> I32 {
    0
}
",
    ] {
        let analyzed = Analyzed::new(text);
        let reported: Vec<(String, String)> = analyzed
            .reported()
            .into_iter()
            .map(|(code, message, _)| (code, message))
            .collect();
        assert_eq!(
            reported,
            [
                (
                    "E0055".to_owned(),
                    "field `Value` must start with a lowercase letter".to_owned()
                ),
                (
                    "E0055".to_owned(),
                    "static function `Get` must start with a lowercase letter".to_owned()
                ),
                (
                    "E0005".to_owned(),
                    "cannot find `missing` in this file".to_owned()
                ),
            ],
            "{text}"
        );
    }
}

#[test]
fn names_in_diagnostics_are_printed_as_they_stand_after_the_analysis() {
    // Regression test: the block's diagnostic is found before `main` creates the second type of
    // the class expression, so a name formatted when the diagnostic was created lacked the `#1`
    // that the second type adds (decision 0020 §11, decision 0022-factories-and-identity, §9).
    let program = |main: &str| {
        format!(
            "{BOX}\ncomptime {{\n    FieldType(Box(I32), 5);\n}}\n\nfunction main() ~> I32 {{\n    \
             {main}\n}}\n"
        )
    };
    for (main, name) in [
        ("comptime field_count(Box(Unit))", "class@2:5#1"),
        ("0", "class@2:5"),
    ] {
        let analyzed = Analyzed::new(&program(main));
        let diagnostic = analyzed.single();
        assert_eq!(diagnostic.code().unwrap().as_str(), "E0056");
        assert_eq!(
            diagnostic.message(),
            format!("field index 5 is out of range for `{name}`, which has 1 field")
        );
    }
}

#[test]
fn bodies_of_created_static_functions_that_only_construction_calls_are_checked() {
    // Regression test for #529: a block, hook or attribute run or a field's fixing that called a
    // static function of a created type read its BIR for the type, but kept only the diagnostics
    // of what it read for no type. The body's `E0008` was lost, `check` passed and the BIR
    // builder reported an internal compiler error (`E0034`) for the failed run.
    const MAKE: &str = "function Make() ~> Type {
    class {
        function get() ~> Unit {
            read_env;
        }

        function outer() ~> Unit {
            Self::get();
        }

        function Pick() ~> Type {
            read_env;
            I32
        }
    }
}
";
    let needed_in_block = "needed when this compile-time block runs";
    let cases = [
        (
            "comptime {\n    Make()::get();\n}\n",
            needed_in_block,
            (18, 1),
        ),
        (
            "comptime {\n    Memoize(Make)()::get();\n}\n",
            needed_in_block,
            (18, 1),
        ),
        (
            "comptime {\n    Make()::outer();\n}\n",
            needed_in_block,
            (18, 1),
        ),
        (
            "class Point {\n    comptime {\n        Make()::get();\n    }\n}\n",
            needed_in_block,
            (19, 5),
        ),
        (
            "function on_done(T: Type) ~> Unit {\n    Make()::get();\n}\n\n\
             comptime {\n    on_class_complete(on_done);\n}\n\n\
             class Point {\n    x: I32;\n}\n",
            "needed when this hook runs for `Point`",
            (23, 23),
        ),
        (
            "function mark(T: Type) ~> Unit {\n    Make()::get();\n}\n\n\
             [[mark]]\nclass Point {\n    x: I32;\n}\n",
            "needed when this attribute runs for `Point`",
            (22, 3),
        ),
    ];
    for (code, needed, needed_at) in cases {
        let text = format!("{MAKE}\n{code}\nfunction main() ~> I32 {{\n    0\n}}\n");
        let analyzed = Analyzed::new(&text);
        let diagnostic = analyzed.single();
        assert_eq!(diagnostic.code().unwrap().as_str(), "E0008", "{text}");
        assert_eq!(
            analyzed.labels(diagnostic),
            ((4, 13), vec![(needed_at, needed.to_owned())]),
            "{text}"
        );
        assert_eq!(diagnostic.notes(), ["in `get` of `class@2:5`"], "{text}");
        assert!(
            matches!(analyzed.db.bir().unwrap(), CheckedBir::HasErrors),
            "{text}"
        );
    }
    // The fixing of a field type keeps the body's diagnostic too; before, the fixing failed
    // without one.
    let text = format!(
        "{MAKE}\nclass Point {{\n    x: Make()::Pick();\n}}\n\n\
         function main() ~> I32 {{\n    comptime field_count(Point)\n}}\n"
    );
    let analyzed = Analyzed::new(&text);
    let diagnostic = analyzed.single();
    assert_eq!(diagnostic.code().unwrap().as_str(), "E0008");
    assert_eq!(
        analyzed.labels(diagnostic),
        (
            (12, 13),
            vec![((19, 8), "needed when this type is fixed".to_owned())]
        )
    );
    assert_eq!(diagnostic.notes(), ["in `Pick` of `class@2:5`"]);
    assert!(matches!(analyzed.db.bir().unwrap(), CheckedBir::HasErrors));
}
