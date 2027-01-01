//! Tests of the construction of classes at the level of the [`Database`] (decision
//! 0021-reflection, §9–§14; issue #336): class-level compile-time blocks run in the construction
//! walk, the state of a partially built class, injection into classes and injected classes,
//! duplicates in a class, and the hints for names that are not introduced yet. ASTs are built by
//! parsing and lowering source text; rendered diagnostics are compared with reviewed `insta`
//! snapshots in `tests/snapshots/`.
#![cfg(test)]

#[expect(dead_code, reason = "these tests use only some of the shared helpers")]
mod common;

use backseat_ast::{ClassId, FunctionId, MemberId};
use backseat_sema::{BlockResult, CheckedBir, Definition, Value};
use common::{Analyzed, Position};

impl Analyzed {
    /// Parses and lowers `text`, which must have no syntax errors, into a new database.
    fn new(text: &str) -> Self {
        Self::parse("class_blocks.bs", text)
    }

    /// The declared class named `name`; fails if the name denotes no class.
    fn class(&self, name: &str) -> ClassId {
        match self.db.lookup(name).unwrap() {
            Some(Definition::Class(id)) => id,
            other => panic!("`{name}` is not a class: {other:?}"),
        }
    }

    /// The names of the members of the class `class` in member order, a block as `comptime`.
    fn members(&self, class: &str) -> Vec<String> {
        let ast = self.db.program().unwrap();
        ast.class(self.class(class))
            .unwrap()
            .members()
            .iter()
            .map(|&member| match member {
                MemberId::Field(field) => {
                    ast.field(field).unwrap().name().unwrap().text().to_owned()
                }
                MemberId::Function(function) => ast
                    .function(function)
                    .unwrap()
                    .name()
                    .unwrap()
                    .text()
                    .to_owned(),
                MemberId::ComptimeBlock(_) => "comptime".to_owned(),
            })
            .collect()
    }

    /// The static function `class::name`, the first member with that name.
    fn static_function(&self, class: &str, name: &str) -> FunctionId {
        let ast = self.db.program().unwrap();
        ast.class(self.class(class))
            .unwrap()
            .members()
            .iter()
            .find_map(|&member| match member {
                MemberId::Function(function)
                    if ast.function(function).unwrap().name().unwrap().text() == name =>
                {
                    Some(function)
                }
                MemberId::Field(_) | MemberId::Function(_) | MemberId::ComptimeBlock(_) => None,
            })
            .unwrap()
    }

    /// The result of interpreting the function `function`.
    fn run(&self, function: FunctionId) -> Value {
        self.db.interpret(function).unwrap().unwrap()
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

    /// The results of the blocks, in the order of the construction walk.
    fn results(&self) -> Vec<BlockResult> {
        self.db
            .block_outcomes()
            .unwrap()
            .iter()
            .map(|outcome| outcome.result().clone())
            .collect()
    }

    /// Whether the block at `index` in the walk was rolled back.
    fn rolled_back(&self, index: usize) -> bool {
        matches!(self.results()[index], BlockResult::RolledBack { .. })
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
}

/// The reference program `examples/reflect.bs` (decision 0021-reflection, Examples).
const REFLECT: &str = include_str!("../../../examples/reflect.bs");

#[test]
fn the_reference_program_is_constructed_in_the_walk_of_decision_0021() {
    let analyzed = Analyzed::new(REFLECT);
    analyzed.assert_builds();
    // The block injected `seen` after itself and before `y`, and committed.
    assert_eq!(analyzed.members("Point"), ["x", "comptime", "seen", "y"]);
    assert_eq!(analyzed.results(), [BlockResult::Committed]);
    // `seen` returns the number of fields when the block ran: `x` only.
    let seen = analyzed.static_function("Point", "seen");
    assert_eq!(analyzed.run(seen), Value::I32(1));
    assert_eq!(analyzed.run(analyzed.function("main")), Value::I32(1));
    // `fn0` is `Point::seen` and `fn1` is `main` (§11).
    let CheckedBir::Built(program) = analyzed.db.bir().unwrap() else {
        panic!("the program builds");
    };
    let names: Vec<&str> = program
        .functions()
        .map(|(_, function)| function.name())
        .collect();
    assert_eq!(names, ["Point::seen", "main"]);
    // The block's unit is listed with the other units.
    assert_eq!(analyzed.unit_names(), ["comptime@4:5"]);
}

#[test]
fn a_class_level_block_follows_the_rules_of_module_level_blocks() {
    // Its body is checked when the block starts: `missing` is `E0005`, and the block is not
    // performed, so it injects nothing.
    let analyzed = Analyzed::new(
        "class Point {\n    comptime {\n        missing();\n        \
         inject(`{ function f() ~> I32 { 1 } }`);\n    }\n}\n\
         function main() ~> I32 { 0 }\n",
    );
    assert_eq!(
        analyzed.reported(),
        [("E0005", "cannot find `missing` in this file", (3, 9))]
    );
    assert_eq!(analyzed.results(), [BlockResult::NotPerformed]);
    assert_eq!(analyzed.members("Point"), ["comptime"]);
}

#[test]
fn blocks_of_the_file_and_of_classes_run_in_source_order() {
    // Each block injects a function whose value the next block splices.
    let analyzed = Analyzed::new(
        "comptime {\n    inject(`{ function a() ~> I32 { 7 } }`);\n}\n\
         class P {\n    comptime {\n        inject(`{ function b() ~> I32 { $(a()) } }`);\n    }\n}\n\
         comptime {\n    inject(`{ function c() ~> I32 { $(P::b()) } }`);\n}\n\
         function main() ~> I32 { c() }\n",
    );
    analyzed.assert_builds();
    assert_eq!(analyzed.run(analyzed.function("main")), Value::I32(7));
}

// --- The state of a partially built class (§10) ------------------------------------------

/// A static function written after the block (decision 0021-reflection, Examples).
const WRITTEN_AFTER: &str = "\
class Point {
    comptime {
        Self::later();
    }

    function later() ~> I32 {
        1
    }
}

function main() ~> I32 {
    0
}
";

#[test]
fn a_static_function_written_after_the_block_is_e0059_with_the_order_hint() {
    let analyzed = Analyzed::new(WRITTEN_AFTER);
    let diagnostic = analyzed.single();
    assert_eq!(diagnostic.code().unwrap().as_str(), "E0059");
    assert_eq!(
        analyzed.labels(diagnostic),
        (
            (3, 15),
            vec![((6, 14), "written after the block".to_owned())]
        )
    );
    assert_eq!(
        diagnostic.notes(),
        [
            "a class is built in source order: `later` is written after `comptime@2:5`, which \
             had not finished"
        ]
    );
    assert_eq!(diagnostic.help(), ["move it before the block"]);
    assert_eq!(analyzed.results(), [BlockResult::NotPerformed]);
    insta::assert_snapshot!(analyzed.rendered());
}

#[test]
fn a_field_type_that_needs_a_function_written_after_the_block_keeps_its_diagnostic() {
    // Owner preference 2 on #336: the check of `Pick`, which fixing `x` requested while `later`
    // was not introduced yet, is kept and reported after the last block, on the final analysis,
    // in which `Pick` has no error.
    let analyzed = Analyzed::new(
        "class Point {\n    x: Pick();\n    comptime { }\n    function later() ~> I32 { 1 }\n}\n\
         function Pick() ~> Type { Point::later(); I32 }\n\
         function main() ~> I32 { 0 }\n",
    );
    let diagnostic = analyzed.single();
    assert_eq!(diagnostic.code().unwrap().as_str(), "E0059");
    assert_eq!(
        analyzed.labels(diagnostic),
        (
            (6, 34),
            vec![
                ((4, 14), "written after the block".to_owned()),
                ((2, 8), "needed when this type is fixed".to_owned()),
            ]
        )
    );
    assert_eq!(diagnostic.help(), ["move it before the block"]);
    insta::assert_snapshot!(analyzed.rendered());
}

#[test]
fn a_field_type_diagnostic_that_a_block_kept_is_reported_once() {
    // Regression test for #375: the `E0005` of `y`'s type is reported once. The block does not
    // request `y`'s type, which its walk step fixed before the block runs, so the diagnostic is
    // the field's own, without the block's label (decision
    // 0027-dependency-tracking-and-invalidation, §9, amended on #408). The `E0005` in `f`'s
    // return type has the same code at another place and stays.
    let analyzed = Analyzed::new(
        "function Make(n: I32) ~> Type { I32 }\n\
         class C {\n    x: I32;\n    y: Make(x);\n    function helper() ~> I32 { 1 }\n    \
         function f() ~> Make(x) { 0 }\n    comptime { helper(); }\n}\n\
         function main() ~> I32 { 0 }\n",
    );
    let diagnostics = analyzed.db.diagnostics().unwrap();
    let places: Vec<_> = diagnostics
        .iter()
        .map(|diagnostic| {
            (
                diagnostic.code().unwrap().as_str(),
                analyzed.labels(diagnostic),
            )
        })
        .collect();
    assert_eq!(
        places,
        [
            ("E0005", ((4, 13), vec![])),
            ("E0005", ((6, 26), vec![])),
            ("E0005", ((7, 16), vec![])),
        ]
    );
    insta::assert_snapshot!(analyzed.rendered());
}

#[test]
fn a_path_through_the_class_name_sees_the_same_state() {
    let analyzed = Analyzed::new(&WRITTEN_AFTER.replace("Self::later", "Point::later"));
    let diagnostic = analyzed.single();
    assert_eq!(analyzed.labels(diagnostic).0, (3, 16));
    assert_eq!(diagnostic.help(), ["move it before the block"]);
}

#[test]
fn a_static_function_injected_by_a_later_block_is_e0059_with_the_later_block_hint() {
    let analyzed = Analyzed::new(
        "class Point {
    comptime {
        Self::seen();
    }

    comptime {
        inject(`{ function seen() ~> I32 { 1 } }`);
    }
}

function main() ~> I32 {
    0
}
",
    );
    let diagnostic = analyzed.single();
    assert_eq!(diagnostic.code().unwrap().as_str(), "E0059");
    assert_eq!(
        analyzed.labels(diagnostic),
        (
            (3, 15),
            vec![(
                (6, 5),
                "injected by this later compile-time block".to_owned()
            )]
        )
    );
    assert_eq!(
        diagnostic.notes(),
        ["injected only by a later compile-time block; blocks run in source order"]
    );
    assert_eq!(diagnostic.help(), ["move that block before this one"]);
    assert_eq!(
        analyzed.results(),
        [BlockResult::NotPerformed, BlockResult::Committed]
    );
    insta::assert_snapshot!(analyzed.rendered());
}

#[test]
fn a_kept_e0059_from_a_function_gets_the_hint_and_the_needed_label() {
    // `helper` is checked when the block requests it, while `later` is not introduced yet; the
    // analysis of the constructed program finds `later`, so the kept diagnostic is reported with
    // the hint and the label on the block that needed it.
    let analyzed = Analyzed::new(
        "class Point {
    function helper() ~> I32 {
        Self::later()
    }

    comptime {
        Self::helper();
    }

    function later() ~> I32 {
        1
    }
}

function main() ~> I32 {
    0
}
",
    );
    let diagnostic = analyzed.single();
    assert_eq!(
        analyzed.labels(diagnostic),
        (
            (3, 15),
            vec![
                ((10, 14), "written after the block".to_owned()),
                (
                    (6, 5),
                    "needed when this compile-time block runs".to_owned()
                ),
            ]
        )
    );
    assert!(analyzed.rolled_back(0));
}

#[test]
fn a_kept_diagnostic_about_a_field_gets_the_note_of_the_constructed_program() {
    // `y` is a field written after the block: no order hint (it is no static function), but the
    // ordinary note of the constructed program (owner preference 4 on #336).
    let analyzed = Analyzed::new(
        "class P {\n    comptime {\n        Self::y();\n    }\n    y: I32;\n}\n\
         function main() ~> I32 { 0 }\n",
    );
    let diagnostic = analyzed.single();
    assert_eq!(diagnostic.code().unwrap().as_str(), "E0059");
    assert_eq!(
        diagnostic.notes(),
        ["`y` is a field of `P`, not a static function"]
    );
    assert_eq!(diagnostic.help(), Vec::<String>::new());
}

#[test]
fn a_failed_block_counts_as_finished() {
    // Decision 0021-reflection, Examples: the first block injects `y`, then fails with `E0056`
    // and rolls back; the second block sees `x` only.
    let analyzed = Analyzed::new(
        "class P {
    x: I32;

    comptime {
        inject(`{ y: I32; }`);
        FieldType(Self, 5);
    }

    comptime {
        inject(`{ function count() ~> I32 { $(field_count(Self)) } }`);
    }
}

function main() ~> I32 {
    P::count()
}
",
    );
    assert_eq!(
        analyzed.reported(),
        [(
            "E0056",
            "field index 5 is out of range for `P`, which has 2 fields so far",
            (6, 25)
        )]
    );
    assert!(analyzed.rolled_back(0));
    assert_eq!(analyzed.results()[1], BlockResult::Committed);
    assert_eq!(
        analyzed.members("P"),
        ["x", "comptime", "comptime", "count"]
    );
    let count = analyzed.static_function("P", "count");
    assert_eq!(analyzed.run(count), Value::I32(1));
}

#[test]
fn a_module_level_block_before_the_class_sees_its_partial_state() {
    // `P` has the written members up to its first block: `x`; the final analysis sees it
    // complete.
    let analyzed = Analyzed::new(
        "comptime {\n    inject(`{ function early() ~> I32 { $(field_count(P)) } }`);\n}\n\
         class P {\n    x: I32;\n    comptime {\n        inject(`{ y: I32; }`);\n    }\n    z: I32;\n}\n\
         function main() ~> I32 { early() }\n\
         function after() ~> I32 { comptime field_count(P) }\n",
    );
    analyzed.assert_builds();
    assert_eq!(analyzed.run(analyzed.function("main")), Value::I32(1));
    assert_eq!(analyzed.run(analyzed.function("after")), Value::I32(3));
    assert_eq!(analyzed.members("P"), ["x", "comptime", "y", "z"]);
}

// --- Injection into a class (§11) ----------------------------------------------------------

#[test]
fn a_helper_called_by_a_class_level_block_injects_into_its_class() {
    let analyzed = Analyzed::new(
        "function emit() ~> Unit {\n    inject(`{ function two() ~> I32 { 2 } t: I32; }`);\n}\n\
         class P {\n    comptime {\n        emit();\n    }\n    function one() ~> I32 { 1 }\n}\n\
         function main() ~> I32 { P::two() }\n",
    );
    analyzed.assert_builds();
    assert_eq!(analyzed.members("P"), ["comptime", "two", "t", "one"]);
    assert_eq!(analyzed.run(analyzed.function("main")), Value::I32(2));
    // The injected static function is numbered in member order, before `one`; the runtime
    // program holds what `main` reaches, with the IDs of the analysis (decision
    // 0033-core-library-and-prelude, §14).
    let CheckedBir::Built(program) = analyzed.db.bir().unwrap() else {
        panic!("the program builds");
    };
    let names: Vec<(String, &str)> = program
        .functions()
        .map(|(id, function)| (id.to_string(), function.name()))
        .collect();
    assert_eq!(
        names,
        [("fn1".to_owned(), "P::two"), ("fn3".to_owned(), "main")]
    );
}

#[test]
fn members_are_inserted_after_the_block_and_its_earlier_injections() {
    let analyzed = Analyzed::new(
        "class P {\n    a: I32;\n    comptime {\n        inject(`{ b: I32; }`);\n        \
         inject(`{ c: I32; }`);\n    }\n    d: I32;\n}\nfunction main() ~> I32 { 0 }\n",
    );
    analyzed.assert_builds();
    assert_eq!(analyzed.members("P"), ["a", "comptime", "b", "c", "d"]);
}

#[test]
fn self_in_an_injected_member_denotes_the_class() {
    let analyzed = Analyzed::new(
        "class P {\n    comptime {\n        \
         inject(`{ function one() ~> I32 { 1 } function two() ~> I32 { Self::one() } }`);\n    \
         }\n}\nfunction main() ~> I32 { P::two() }\n",
    );
    analyzed.assert_builds();
    assert_eq!(analyzed.run(analyzed.function("main")), Value::I32(1));
}

#[test]
fn an_empty_injection_into_a_class_expects_a_member() {
    let analyzed = Analyzed::new(
        "class P {\n    comptime {\n        inject(`{ }`);\n    }\n}\nfunction main() ~> I32 { 0 }\n",
    );
    let diagnostic = analyzed.single();
    assert_eq!(diagnostic.code().unwrap().as_str(), "E0021");
    assert_eq!(
        diagnostic.message(),
        "expected a member, found the end of the token sequence"
    );
    assert_eq!(
        diagnostic.primary_label().unwrap().message(),
        Some("expected a member")
    );
    assert_eq!(
        analyzed.text(diagnostic.primary_label().unwrap().span()),
        "}`"
    );
    assert_eq!(
        diagnostic.help(),
        ["inject one or more fields or static functions"]
    );
    assert!(analyzed.rolled_back(0));
    insta::assert_snapshot!(analyzed.rendered());
}

#[test]
fn injected_blocks_classes_externs_and_access_modifiers_are_not_supported_in_a_class() {
    for (members, message) in [
        (
            "comptime { }",
            "injecting compile-time blocks is not supported yet",
        ),
        ("class Q { }", "nested classes are not supported yet"),
        (
            "extern function f() ~> I32;",
            "extern declarations in classes are not supported yet",
        ),
    ] {
        let analyzed = Analyzed::new(&format!(
            "class P {{\n    comptime {{\n        inject(`{{ {members} }}`);\n    }}\n}}\n\
             function main() ~> I32 {{ 0 }}\n"
        ));
        assert_eq!(analyzed.codes()[0], "E0023", "{members}");
        assert_eq!(
            analyzed.db.diagnostics().unwrap()[0].message(),
            message,
            "{members}"
        );
        assert!(analyzed.rolled_back(0));
        assert_eq!(analyzed.members("P"), ["comptime"]);
    }
}

#[test]
fn other_syntax_errors_in_injected_members_are_e0021() {
    let analyzed = Analyzed::new(
        "class P {\n    comptime {\n        inject(`{ x: I32 = 1; }`);\n    }\n}\n\
         function main() ~> I32 { 0 }\n",
    );
    assert_eq!(analyzed.codes(), ["E0021"]);
    assert!(analyzed.rolled_back(0));
}

#[test]
fn an_error_in_an_injected_field_type_does_not_reject_the_call() {
    let analyzed = Analyzed::new(
        "class P {\n    comptime {\n        inject(`{ x: Nope; }`);\n    }\n}\n\
         function main() ~> I32 { 0 }\n",
    );
    let diagnostic = analyzed.single();
    assert_eq!(diagnostic.code().unwrap().as_str(), "E0006");
    assert_eq!(analyzed.results(), [BlockResult::Committed]);
    assert_eq!(
        analyzed.labels(diagnostic).1,
        [
            ((3, 9), "injected here".to_owned()),
            ((2, 5), "injected by this compile-time block".to_owned()),
        ]
    );
}

// --- Duplicates in a class (§12) -------------------------------------------------------------

#[test]
fn a_written_member_after_the_block_that_repeats_an_injected_one_is_the_duplicate() {
    let analyzed = Analyzed::new(
        "class P {
    comptime {
        inject(`{ y: I32; }`);
    }

    y: I32;
}

function main() ~> I32 {
    comptime field_count(P)
}
",
    );
    let diagnostic = analyzed.single();
    assert_eq!(diagnostic.message(), "field `y` is declared more than once");
    assert_eq!(
        diagnostic.primary_label().unwrap().message(),
        Some("declared again here")
    );
    assert_eq!(
        analyzed.labels(diagnostic),
        (
            (6, 5),
            vec![
                ((3, 19), "first injected here".to_owned()),
                ((3, 9), "injected here".to_owned()),
            ]
        )
    );
    assert_eq!(analyzed.results(), [BlockResult::Committed]);
    insta::assert_snapshot!(analyzed.rendered());
}

#[test]
fn a_duplicate_written_member_is_not_part_of_the_class() {
    let analyzed = Analyzed::new(
        "class P {\n    comptime {\n        inject(`{ y: I32; }`);\n    }\n    y: I32;\n}\n\
         function count() ~> I32 { comptime field_count(P) }\nfunction main() ~> I32 { 0 }\n",
    );
    assert_eq!(analyzed.codes(), ["E0004"]);
    assert_eq!(analyzed.run(analyzed.function("count")), Value::I32(1));
}

#[test]
fn an_injection_that_repeats_a_member_introduced_so_far_rolls_back() {
    let analyzed = Analyzed::new(
        "class P {\n    x: I32;\n    comptime {\n        inject(`{ function x() ~> I32 { 1 } }`);\n    \
         }\n}\nfunction main() ~> I32 { 0 }\n",
    );
    let diagnostic = analyzed.single();
    assert_eq!(
        diagnostic.message(),
        "the name `x` is defined more than once"
    );
    assert_eq!(
        analyzed.labels(diagnostic),
        (
            (4, 28),
            vec![
                ((2, 5), "first declared here".to_owned()),
                ((4, 9), "injected here".to_owned()),
                ((3, 5), "evaluated at compile time here".to_owned()),
            ]
        )
    );
    assert_eq!(
        diagnostic.primary_label().unwrap().message(),
        Some("injected again here")
    );
    assert!(analyzed.rolled_back(0));
    assert_eq!(analyzed.members("P"), ["x", "comptime"]);
    insta::assert_snapshot!(analyzed.rendered());
}

#[test]
fn an_injection_that_repeats_an_earlier_injection_of_the_run_rolls_back() {
    let analyzed = Analyzed::new(
        "class P {\n    comptime {\n        inject(`{ y: I32; }`);\n        inject(`{ y: Unit; }`);\n    \
         }\n}\nfunction main() ~> I32 { 0 }\n",
    );
    let diagnostic = analyzed.single();
    assert_eq!(
        analyzed.labels(diagnostic).1[..2],
        [
            ((3, 19), "first injected here".to_owned()),
            ((3, 9), "injected here".to_owned()),
        ]
    );
    assert!(analyzed.rolled_back(0));
}

#[test]
fn a_member_written_after_a_rolled_back_injection_is_no_duplicate() {
    let analyzed = Analyzed::new(
        "class P {\n    comptime {\n        inject(`{ y: I32; }`);\n        FieldType(Self, 3);\n    }\n\
         \n    y: I32;\n}\nfunction count() ~> I32 { comptime field_count(P) }\n\
         function main() ~> I32 { 0 }\n",
    );
    assert_eq!(analyzed.codes(), ["E0056"]);
    assert!(analyzed.rolled_back(0));
    assert_eq!(analyzed.members("P"), ["comptime", "y"]);
    assert_eq!(analyzed.run(analyzed.function("count")), Value::I32(1));
}

// --- Injected classes (§13) ------------------------------------------------------------------

/// The module half of C3 (decision 0019, §14): the second block sees the injected class.
const MODULE_HALF: &str = "\
comptime {
    inject(`{ class Early { a: I32; b: I32; } }`);
}

comptime {
    inject(`{ function count() ~> I32 { $(field_count(Early)) } }`);
}

function main() ~> I32 {
    count()
}
";

#[test]
fn an_injected_class_is_complete_on_insertion() {
    let analyzed = Analyzed::new(MODULE_HALF);
    analyzed.assert_builds();
    assert_eq!(analyzed.run(analyzed.function("main")), Value::I32(2));
}

#[test]
fn a_name_of_an_injected_class_used_by_an_earlier_block_gets_the_later_block_hint() {
    // The swapped variant: the first block's body names `Early`, which only the second block
    // injects.
    let swapped = "\
comptime {
    inject(`{ function count() ~> I32 { $(field_count(Early)) } }`);
}

comptime {
    inject(`{ class Early { a: I32; b: I32; } }`);
}

function main() ~> I32 {
    count()
}
";
    let analyzed = Analyzed::new(swapped);
    let diagnostics = analyzed.db.diagnostics().unwrap();
    assert_eq!(analyzed.codes(), ["E0005", "E0005"]);
    assert_eq!(analyzed.labels(&diagnostics[0]).0, (2, 55));
    assert_eq!(
        diagnostics[0].notes(),
        ["injected only by a later compile-time block; blocks run in source order"]
    );
    // `count` was never injected: a plain `E0005`.
    assert_eq!(analyzed.labels(&diagnostics[1]).0, (10, 5));
    assert_eq!(diagnostics[1].notes(), Vec::<String>::new());
    insta::assert_snapshot!(analyzed.rendered());
}

#[test]
fn an_injected_class_name_is_checked_against_every_declaration() {
    let analyzed = Analyzed::new(
        "comptime {\n    inject(`{ class main { } }`);\n}\nfunction main() ~> I32 { 0 }\n",
    );
    let diagnostic = analyzed.single();
    assert_eq!(
        diagnostic.message(),
        "the name `main` is defined more than once"
    );
    assert_eq!(
        diagnostic.primary_label().unwrap().message(),
        Some("injected again here")
    );
    assert_eq!(diagnostic.help(), ["rename one of them"]);
}

#[test]
fn a_field_type_naming_a_class_injected_later_gets_the_help_to_move_the_block() {
    let analyzed = Analyzed::new(
        "class P {\n    x: Later;\n}\ncomptime {\n    inject(`{ class Later { } }`);\n}\n\
         function main() ~> I32 { 0 }\n",
    );
    let diagnostic = analyzed.single();
    assert_eq!(diagnostic.code().unwrap().as_str(), "E0006");
    assert_eq!(
        analyzed.labels(diagnostic),
        (
            (2, 8),
            vec![(
                (4, 1),
                "injected by this later compile-time block".to_owned()
            )]
        )
    );
    assert_eq!(diagnostic.help(), ["move that block before `P`"]);
}

// --- Naming of injected members (#334) -----------------------------------------------------

#[test]
fn injected_members_follow_the_naming_convention() {
    let analyzed = Analyzed::new(
        "function name() ~> TokenSequence {\n    `{ Seven }`\n}\n\
         class P {\n    comptime {\n        \
         inject(`{ $(name()): I32; function Bad() ~> I32 { 1 } }`);\n    }\n}\n\
         function main() ~> I32 { 0 }\n",
    );
    assert_eq!(analyzed.codes(), ["E0055", "E0055"]);
    let diagnostics = analyzed.db.diagnostics().unwrap();
    assert_eq!(
        diagnostics[0].message(),
        "field `Seven` must start with a lowercase letter"
    );
    assert_eq!(diagnostics[0].notes(), ["the name comes from this splice"]);
    assert_eq!(
        diagnostics[1].message(),
        "static function `Bad` must start with a lowercase letter"
    );
    insta::assert_snapshot!(analyzed.rendered());
}

#[test]
fn members_injected_by_a_rolled_back_block_are_still_reported() {
    // The block rolls back, so the analysis of the constructed program never sees `Wrong` and
    // `worse`; their diagnostics are taken into the block's outcome.
    let analyzed = Analyzed::new(
        "class Q {\n    comptime {\n        \
         inject(`{ wrong: Nope; function Worse() ~> I32 { gone() } }`);\n        \
         FieldType(Self, 7);\n    }\n}\nfunction main() ~> I32 { 0 }\n",
    );
    assert_eq!(analyzed.codes(), ["E0006", "E0055", "E0005", "E0056"]);
    assert!(analyzed.rolled_back(0));
    for diagnostic in &analyzed.db.diagnostics().unwrap()[..3] {
        assert!(
            diagnostic
                .secondary_labels()
                .iter()
                .any(|label| label.message() == "injected by this compile-time block"),
            "{diagnostic:?}"
        );
    }
}
