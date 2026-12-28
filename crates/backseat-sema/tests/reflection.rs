//! Tests of the reflection intrinsics at the level of the [`Database`] (decision
//! 0021-reflection, §1, §2, §9; issue #336): `field_count`, `FieldType`, `field_name` and
//! `same_type`, their errors (`E0056`, `E0008`, `E0010`, `E0012`, `E0048`), fixing field types
//! once (early requests, rollbacks, `E0041` cycles, `E0049`), and the evaluation units of field
//! sites. ASTs are built by parsing and lowering source text; rendered diagnostics are compared
//! with reviewed `insta` snapshots in `tests/snapshots/`.
#![cfg(test)]

#[expect(dead_code, reason = "these tests use only some of the shared helpers")]
mod common;

use std::collections::BTreeMap;
use std::rc::Rc;

use backseat_interpreter::{Capability, ExecutionPolicy};
use backseat_sema::{BlockResult, Value};
use common::Analyzed;

impl Analyzed {
    /// Parses and lowers `text`, which must have no syntax errors, into a new database.
    fn new(text: &str) -> Self {
        Self::parse("reflection.bs", text)
    }

    /// The result of interpreting `main`.
    fn main(&self) -> Value {
        self.db.interpret(self.function("main")).unwrap().unwrap()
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

#[test]
fn field_count_counts_the_fields_of_a_complete_class_after_construction() {
    let analyzed = Analyzed::new(
        "class Point {\n    x: I32;\n    y: I32;\n    function f() ~> Unit { }\n}\n\
         function main() ~> I32 { comptime field_count(Point) }\n",
    );
    analyzed.assert_builds();
    assert_eq!(analyzed.main(), Value::I32(2));
}

#[test]
fn types_that_are_not_classes_have_no_fields() {
    let analyzed = Analyzed::new("function main() ~> I32 { comptime field_count(I32) }\n");
    analyzed.assert_builds();
    assert_eq!(analyzed.main(), Value::I32(0));
}

#[test]
fn field_type_gives_the_fixed_type_in_member_order() {
    let analyzed = Analyzed::new(
        "class P {\n    a: Unit;\n    b: I32;\n}\n\
         function main() ~> FieldType(P, 1) { 4 }\n",
    );
    analyzed.assert_builds();
    assert_eq!(analyzed.main(), Value::I32(4));
}

#[test]
fn same_type_compares_type_handles() {
    let analyzed = Analyzed::new(
        "class P {\n    a: I32;\n}\n\
         function same() ~> I32 { comptime same_type(FieldType(P, 0), I32) }\n\
         function other() ~> I32 { comptime same_type(P, I32) }\n\
         function main() ~> I32 { 0 }\n",
    );
    analyzed.assert_builds();
    let run = |name| {
        analyzed
            .db
            .interpret(analyzed.function(name))
            .unwrap()
            .unwrap()
    };
    assert_eq!(run("same"), Value::I32(1));
    assert_eq!(run("other"), Value::I32(0));
}

#[test]
fn field_name_creates_a_sequence_that_read_env_accepts() {
    let mut analyzed = Analyzed::new(
        "class P {\n    port: I32;\n}\n\
         function main() ~> I32 { comptime read_env(field_name(P, 0)) }\n",
    );
    analyzed.db.set_execution_policy(ExecutionPolicy {
        capabilities: std::iter::once(Capability::ReadEnv("port".to_owned())).collect(),
        ..ExecutionPolicy::default()
    });
    analyzed.db.set_environment(Rc::new(BTreeMap::from([(
        "port".to_owned(),
        "8080".to_owned(),
    )])));
    analyzed.assert_builds();
    assert_eq!(analyzed.main(), Value::I32(8080));
}

#[test]
fn the_intrinsics_are_used_like_the_other_intrinsics() {
    let analyzed = Analyzed::new(
        "class P { x: I32; }\n\
         function value() ~> I32 { field_count; 0 }\n\
         function arity() ~> I32 { comptime field_count(P, P) }\n\
         function types() ~> I32 { comptime field_count(1) }\n\
         function runtime() ~> I32 { field_count(P) }\n\
         function main() ~> I32 { runtime() }\n",
    );
    assert_eq!(analyzed.codes(), ["E0008", "E0010", "E0012", "E0048"]);
}

#[test]
fn a_declared_function_takes_precedence_over_an_intrinsic() {
    let analyzed = Analyzed::new(
        "function field_count(x: I32) ~> I32 { x }\nfunction main() ~> I32 { field_count(3) }\n",
    );
    analyzed.assert_builds();
    assert_eq!(analyzed.main(), Value::I32(3));
}

// --- `E0056` ---------------------------------------------------------------------------------

#[test]
fn an_index_beyond_the_fields_introduced_so_far_is_e0056_on_the_index() {
    // Decision 0019, §14: the rejected program.
    let analyzed = Analyzed::new(
        "class P { x: I32; comptime { FieldType(Self, 1); } y: I32; }\n\
         function main() ~> I32 { 0 }\n",
    );
    let diagnostic = analyzed.single();
    assert_eq!(diagnostic.code().unwrap().as_str(), "E0056");
    assert_eq!(
        diagnostic.message(),
        "field index 1 is out of range for `P`, which has 1 field so far"
    );
    assert_eq!(
        analyzed.labels(diagnostic),
        (
            (1, 46),
            vec![((1, 19), "evaluated at compile time here".to_owned())]
        )
    );
    assert_eq!(
        diagnostic.notes(),
        [
            "a class is built in source order; fields written after `comptime@1:19` are not \
             introduced yet"
        ]
    );
    insta::assert_snapshot!(analyzed.rendered());
}

#[test]
fn an_index_into_a_type_that_is_not_a_class_is_e0056_with_a_note() {
    let analyzed =
        Analyzed::new("comptime {\n    field_name(I32, 0);\n}\nfunction main() ~> I32 { 0 }\n");
    let diagnostic = analyzed.single();
    assert_eq!(
        diagnostic.message(),
        "field index 0 is out of range for `I32`, which has no fields"
    );
    assert_eq!(diagnostic.notes(), ["only classes have fields"]);
    assert_eq!(analyzed.labels(diagnostic).0, (2, 21));
}

#[test]
fn an_index_into_a_complete_class_has_no_so_far() {
    let analyzed = Analyzed::new(
        "class P {\n    x: I32;\n    y: I32;\n}\n\
         function f() ~> FieldType(P, 2) { 0 }\nfunction main() ~> I32 { 0 }\n",
    );
    let diagnostic = analyzed.single();
    assert_eq!(
        diagnostic.message(),
        "field index 2 is out of range for `P`, which has 2 fields"
    );
    assert_eq!(diagnostic.notes(), Vec::<String>::new());
}

#[test]
fn a_negative_index_is_out_of_range() {
    let analyzed = Analyzed::new(
        "class E { }\n\
         function index() ~> I32 { comptime read_env(`{ INDEX }`) }\n\
         function f() ~> FieldType(E, index()) { 0 }\nfunction main() ~> I32 { 0 }\n",
    );
    let mut analyzed = analyzed;
    analyzed.db.set_execution_policy(ExecutionPolicy {
        capabilities: std::iter::once(Capability::ReadEnv("INDEX".to_owned())).collect(),
        ..ExecutionPolicy::default()
    });
    analyzed.db.set_environment(Rc::new(BTreeMap::from([(
        "INDEX".to_owned(),
        "-1".to_owned(),
    )])));
    let diagnostic = analyzed.single();
    assert_eq!(
        diagnostic.message(),
        "field index -1 is out of range for `E`, which has no fields"
    );
}

#[test]
fn field_type_on_an_erroneous_field_fails_without_a_diagnostic_of_its_own() {
    // Decision 0021-reflection, Examples: only the `E0006` of the field is reported.
    let analyzed = Analyzed::new(
        "class P {
    a: Nope;

    comptime {
        inject(`{ function size() ~> I32 { $(field_count(Self)) } }`);
        FieldType(Self, 0);
    }
}

function main() ~> I32 {
    0
}
",
    );
    assert_eq!(analyzed.codes(), ["E0006"]);
    assert_eq!(analyzed.labels(analyzed.single()).0, (2, 8));
    let [outcome] = analyzed.db.block_outcomes().unwrap() else {
        panic!("one block expected");
    };
    assert!(matches!(outcome.result(), BlockResult::RolledBack { .. }));
}

#[test]
fn a_spliced_field_name_resolves_at_the_injection_site() {
    // Decision 0021-reflection, Examples: `x` names nothing in the file.
    let analyzed = Analyzed::new(
        "class P {
    x: I32;

    comptime {
        inject(`{ function seen() ~> I32 { $(field_name(Self, 0)) } }`);
    }
}

function main() ~> I32 {
    0
}
",
    );
    let diagnostic = analyzed.single();
    assert_eq!(diagnostic.code().unwrap().as_str(), "E0005");
    assert_eq!(diagnostic.message(), "cannot find `x` in this file");
    assert_eq!(
        analyzed.labels(diagnostic),
        (
            (5, 44),
            vec![
                ((5, 9), "injected here".to_owned()),
                ((4, 5), "injected by this compile-time block".to_owned()),
            ]
        )
    );
    insta::assert_snapshot!(analyzed.rendered());
}

// --- Fixing field types (§9) ---------------------------------------------------------------

#[test]
fn a_field_type_that_depends_on_itself_is_e0041() {
    let analyzed =
        Analyzed::new("class P { a: FieldType(Self, 0); }\nfunction main() ~> I32 { 0 }\n");
    let diagnostic = analyzed.single();
    assert_eq!(diagnostic.code().unwrap().as_str(), "E0041");
    assert_eq!(analyzed.labels(diagnostic).0, (1, 14));
    assert_eq!(diagnostic.notes(), ["cycle: type@1:14 → type@1:14"]);
    insta::assert_snapshot!(analyzed.rendered());
}

#[test]
fn a_field_type_that_asks_for_a_later_field_is_e0041_in_strict_order() {
    // Owner preference 1 on #336: fixing `b` first fixes `a`, which is in progress.
    let analyzed = Analyzed::new(
        "class P {\n    a: FieldType(Self, 1);\n    b: I32;\n}\nfunction main() ~> I32 { 0 }\n",
    );
    let diagnostic = analyzed.single();
    assert_eq!(diagnostic.code().unwrap().as_str(), "E0041");
    assert_eq!(
        analyzed.labels(diagnostic),
        (
            (2, 8),
            vec![(
                (3, 8),
                "needs the type of field `a`, which is still being fixed".to_owned()
            )]
        )
    );
    assert_eq!(
        diagnostic.notes(),
        ["cycle: type@2:8 → type@3:8 → type@2:8"]
    );
    insta::assert_snapshot!(analyzed.rendered());
}

#[test]
fn inject_while_a_field_type_is_fixed_is_e0049() {
    let analyzed = Analyzed::new(
        "function Emit() ~> Type {\n    inject(`{ function f() ~> Unit { } }`);\n    I32\n}\n\
         class P { x: Emit(); }\nfunction main() ~> I32 { 0 }\n",
    );
    let diagnostic = analyzed.single();
    assert_eq!(diagnostic.code().unwrap().as_str(), "E0049");
    assert_eq!(
        analyzed.labels(diagnostic).1.last().unwrap(),
        &((5, 14), "evaluated at compile time here".to_owned())
    );
}

#[test]
fn an_early_request_fixes_the_earlier_fields_first() {
    // The module-level block before the class asks for `b`; `a` is fixed first. Both sites are
    // evaluated once, in member order, and listed as units in source order.
    let analyzed = Analyzed::new(
        "function Second() ~> Type {\n    FieldType(P, 1)\n}\n\
         comptime {\n    inject(`{ function f(v: $(Second())) ~> I32 { 7 } }`);\n}\n\
         class P {\n    a: Make(1);\n    b: Make(2);\n}\n\
         function Make(n: I32) ~> Type { Unit }\n\
         function main() ~> I32 { f(unit) }\n",
    );
    analyzed.assert_builds();
    assert_eq!(analyzed.main(), Value::I32(7));
    assert_eq!(
        analyzed.unit_names(),
        ["comptime@4:1", "type@8:8", "type@9:8"]
    );
}

#[test]
fn a_rollback_discards_the_records_of_its_transaction_and_the_field_is_fixed_again() {
    // The block injects `Later` and fixes `a` early, then fails: `a` is fixed again by the
    // construction, without `Later`.
    let analyzed = Analyzed::new(
        "comptime {
    inject(`{ function Later() ~> Type { I32 } }`);
    FieldType(P, 0);
    FieldType(P, 9);
}

class P {
    a: Later();
}

function main() ~> I32 {
    0
}
",
    );
    assert_eq!(analyzed.codes(), ["E0056", "E0005"]);
    let diagnostics = analyzed.db.diagnostics().unwrap();
    assert_eq!(analyzed.labels(&diagnostics[1]).0, (8, 8));
    // `P` has no blocks, but it is incomplete until its event (decision
    // 0026-initialization-hooks-and-edit-ownership, §6).
    assert_eq!(
        diagnostics[0].message(),
        "field index 9 is out of range for `P`, which has 1 field so far"
    );
}

#[test]
fn field_sites_and_class_level_blocks_are_units_in_source_order() {
    // `a` is fixed when the walk reaches it, before the block runs; `dump bir --comptime` lists
    // the units in source order (decision 0021-reflection, §9).
    let analyzed = Analyzed::new(
        "class P {\n    a: Pick(field_count(Self));\n    comptime {\n        \
         inject(`{ b: I32; }`);\n    }\n}\n\
         function Pick(n: I32) ~> Type { I32 }\n\
         function main() ~> I32 { comptime same_type(FieldType(P, 0), I32) }\n",
    );
    analyzed.assert_builds();
    assert_eq!(analyzed.main(), Value::I32(1));
    assert_eq!(
        analyzed.unit_names(),
        ["type@2:8", "comptime@3:5", "comptime@8:26"]
    );
}
