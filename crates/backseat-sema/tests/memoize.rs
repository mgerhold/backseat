//! Tests of the intrinsic `Memoize` at the level of the [`Database`] (decision
//! 0022-factories-and-identity, §7–§10; issue #338): shared types and singletons, calls through
//! bindings and in type positions, the argument checks (`E0060`), hits and misses, cached
//! failures, re-entry, nesting (`E0044`), the numbering of the types of memo entries, and the
//! diagnostics that memoized factories extend (`E0038`, `E0039`, `E0040`, `E0048`, `E0055`,
//! `E0057`).
#![cfg(test)]

#[expect(dead_code, reason = "these tests use only some of the shared helpers")]
mod common;

use backseat_ast::{Expr, Stmt};
use backseat_sema::{EvaluationFailure, EvaluationSite, ExecutionPolicy, Type, TypeHandle, Value};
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
        Self::parse("memoize.bs", text)
    }

    /// Parses and lowers `text` into a new database with the nesting limit `limit`.
    fn with_nesting(text: &str, limit: u32) -> Self {
        let mut analyzed = Self::new(text);
        analyzed.db.set_execution_policy(ExecutionPolicy {
            max_evaluation_nesting: limit,
            ..ExecutionPolicy::default()
        });
        analyzed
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

    /// The sites of the `comptime let` statements of the function `name`, in order.
    fn binding_sites(&self, name: &str) -> Vec<EvaluationSite> {
        let ast = self.db.ast();
        let block = ast
            .block(ast.function(self.function(name)).unwrap().body())
            .unwrap();
        block
            .statements()
            .iter()
            .filter(|&&statement| matches!(ast.stmt(statement), Some(Stmt::ComptimeLet { .. })))
            .map(|&statement| EvaluationSite::Binding(statement))
            .collect()
    }

    /// The site of the transfer that is the tail expression of the function `name`.
    fn tail_site(&self, name: &str) -> EvaluationSite {
        let ast = self.db.ast();
        let tail = ast
            .block(ast.function(self.function(name)).unwrap().body())
            .unwrap()
            .tail()
            .unwrap();
        assert!(matches!(ast.expr(tail), Some(Expr::Comptime { .. })));
        EvaluationSite::Transfer(tail)
    }

    /// The type that the site `site` evaluated to.
    fn type_at(&self, site: EvaluationSite) -> TypeHandle {
        match self.db.comptime_value(site).unwrap() {
            Some(Ok(Value::Type(handle))) => handle,
            other => panic!("expected a type, found {other:?}"),
        }
    }
}

#[test]
fn memoized_calls_with_equal_arguments_return_one_type() {
    // The `Memoize` fixture of decision 0019 §14; the direct calls create two types.
    let analyzed = Analyzed::new(&format!(
        "{BOX}function main() ~> I32 {{\n    \
         comptime same_type(Memoize(Box)(I32), Memoize(Box)(I32))\n}}\n"
    ));
    analyzed.assert_builds();
    assert_eq!(analyzed.main(), Value::I32(1));

    // Keys compare a `Type` by identity and an `I32` by value; a direct call bypasses the table.
    for (call, expected) in [
        ("same_type(Memoize(Box)(I32), Memoize(Box)(Unit))", 0),
        ("same_type(Memoize(Box)(I32), Box(I32))", 0),
        ("same_type(Memoize(Sized)(1), Memoize(Sized)(1))", 1),
        ("same_type(Memoize(Sized)(1), Memoize(Sized)(2))", 0),
    ] {
        let analyzed = Analyzed::new(&format!(
            "{BOX}function Sized(n: I32) ~> Type {{\n    class {{ }}\n}}\n\
             function main() ~> I32 {{\n    comptime {call}\n}}\n"
        ));
        analyzed.assert_builds();
        assert_eq!(analyzed.main(), Value::I32(expected), "{call}");
    }
}

#[test]
fn a_factory_without_parameters_is_a_singleton() {
    let analyzed = Analyzed::new(
        "function Unique() ~> Type {\n    class { }\n}\n\
         function main() ~> I32 {\n    \
         comptime same_type(Memoize(Unique)(), Memoize(Unique)())\n}\n",
    );
    analyzed.assert_builds();
    assert_eq!(analyzed.main(), Value::I32(1));
    let analyzed = Analyzed::new(
        "function Unique() ~> Type {\n    class { }\n}\n\
         function main() ~> I32 {\n    comptime same_type(Unique(), Unique())\n}\n",
    );
    assert_eq!(analyzed.main(), Value::I32(0));
}

#[test]
fn a_memoized_factory_is_called_through_a_binding_and_in_type_positions() {
    let analyzed = Analyzed::new(&format!(
        "{BOX}class Holder {{\n    a: Memoize(Box)(I32);\n}}\n\
         function Shared() ~> Type {{\n    comptime let SharedBox = Memoize(Box);\n    \
         SharedBox(I32)\n}}\n\
         function main() ~> I32 {{\n    comptime let SharedBox = Memoize(Box);\n    \
         comptime let A = SharedBox(I32);\n    \
         comptime same_type(A, FieldType(Holder, 0))\n}}\n"
    ));
    analyzed.assert_builds();
    assert_eq!(analyzed.main(), Value::I32(1));
    // The binding has the type of the memoized factory, which names the factory, and a call of
    // it returns `Type`; no `E0040` is reported for the call through the binding, also not in a
    // compile-time-only function.
    let ast = analyzed.db.ast();
    let [binding, call] = analyzed.binding_sites("main")[..] else {
        panic!("`main` should have two bindings");
    };
    let initializer = |site| match site {
        EvaluationSite::Binding(statement) => match ast.stmt(statement) {
            Some(Stmt::ComptimeLet { initializer, .. }) => *initializer,
            _ => panic!("expected a binding"),
        },
        EvaluationSite::Transfer(_) | EvaluationSite::Type(_) => panic!("expected a binding site"),
    };
    assert_eq!(
        analyzed.db.type_of(initializer(binding)).unwrap(),
        Some(Type::Memoized(analyzed.function("Box")))
    );
    assert_eq!(
        analyzed.db.type_of(initializer(call)).unwrap(),
        Some(Type::Type)
    );
    assert_eq!(
        analyzed
            .db
            .comptime_value(analyzed.tail_site("main"))
            .unwrap(),
        Some(Ok(Value::I32(1)))
    );
}

#[test]
fn calls_of_a_memoized_factory_are_checked_against_the_factory() {
    let analyzed = Analyzed::new(&format!(
        "{BOX}function main() ~> I32 {{\n    \
         comptime let A = Memoize(Box)(I32, I32);\n    \
         comptime let B = Memoize(Box)(1);\n    0\n}}\n"
    ));
    assert_eq!(
        analyzed.reported(),
        [
            (
                "E0010".to_owned(),
                "`Memoize(Box)` takes 1 argument but 2 arguments were supplied".to_owned(),
                (7, 34)
            ),
            (
                "E0012".to_owned(),
                "mismatched types: expected `Type`, found `I32`".to_owned(),
                (8, 35)
            ),
        ]
    );
    // The labels point at the factory's declaration.
    let diagnostics = analyzed.db.diagnostics().unwrap();
    assert_eq!(
        analyzed.labels(&diagnostics[0]).1,
        [((1, 10), "function defined here".to_owned())]
    );
    assert_eq!(
        analyzed.labels(&diagnostics[1]).1,
        [((1, 17), "parameter declared here".to_owned())]
    );
}

#[test]
fn arguments_that_are_no_memoizable_factories_are_e0060() {
    // Decision 0019 §15 and 0022 §8, with the owner's wording on #338 (preference 3).
    let analyzed = Analyzed::new(&format!(
        "{BOX}function answer() ~> I32 {{\n    42\n}}\n\
         function Pick(flag: TokenSequence) ~> Type {{\n    I32\n}}\n\
         unsafe extern function putchar(c: I32) ~> I32;\n\
         function main() ~> I32 {{\n    \
         comptime let A = Memoize(answer);\n    \
         comptime let B = Memoize(Memoize(Box));\n    \
         comptime let C = Memoize(Pick);\n    \
         comptime let D = Memoize(FieldType);\n    \
         comptime let E = Memoize(putchar);\n    \
         comptime let SharedBox = Memoize(Box);\n    \
         comptime let F = Memoize(SharedBox);\n    \
         comptime let G = Box;\n    \
         comptime let H = Memoize(G);\n    \
         comptime let I = Memoize(I32);\n    \
         comptime let J = Memoize(answer, Box);\n    0\n}}\n"
    ));
    let e0060 = |message: &str, position| ("E0060".to_owned(), message.to_owned(), position);
    assert_eq!(
        analyzed.reported(),
        [
            e0060(
                "function `answer` cannot be memoized: it does not return `Type`",
                (14, 30)
            ),
            e0060("a memoized factory cannot be memoized again", (15, 30)),
            e0060(
                "function `Pick` cannot be memoized: its parameter `flag` has type \
                 `TokenSequence`",
                (16, 30)
            ),
            e0060("the intrinsic `FieldType` cannot be memoized", (17, 30)),
            e0060(
                "function `putchar` cannot be memoized: it does not return `Type`",
                (18, 30)
            ),
            e0060("a memoized factory cannot be memoized again", (20, 30)),
            e0060("the argument of `Memoize` must name a function", (22, 30)),
            e0060("the argument of `Memoize` must name a function", (23, 30)),
            (
                "E0010".to_owned(),
                "intrinsic `Memoize` takes 1 argument but 2 arguments were supplied".to_owned(),
                (24, 29)
            ),
        ]
    );
    // The help is given only where the argument holds a function that can be memoized.
    let helps: Vec<Vec<String>> = analyzed
        .db
        .diagnostics()
        .unwrap()
        .iter()
        .map(|diagnostic| diagnostic.help().to_vec())
        .collect();
    let memoize_box = vec!["memoize the function itself: `Memoize(Box)`".to_owned()];
    assert_eq!(
        helps,
        [
            vec![],
            memoize_box.clone(),
            vec![],
            vec![],
            vec![],
            memoize_box.clone(),
            memoize_box,
            vec![],
            vec![],
        ]
    );
    insta::assert_snapshot!(analyzed.rendered());
}

#[test]
fn a_path_as_the_argument_is_only_e0023() {
    // Owner preference 1 on #338: a path that is not called, no `E0060`.
    let analyzed = Analyzed::new(
        "class Point {\n    function Make() ~> Type {\n        I32\n    }\n}\n\
         function main() ~> I32 {\n    comptime let M = Memoize(Point::Make);\n    0\n}\n",
    );
    assert_eq!(
        analyzed.reported(),
        [(
            "E0023".to_owned(),
            "paths that are not called are not supported yet".to_owned(),
            (7, 30)
        )]
    );
}

#[test]
fn a_memoized_call_that_reenters_its_own_key_is_e0060_reported_once() {
    // The `Again` example of decision 0022.
    let analyzed = Analyzed::new(
        "function Again(T: Type) ~> Type {\n    Memoize(Again)(T)\n}\n\n\
         function main() ~> I32 {\n    comptime same_type(Memoize(Again)(I32), I32)\n}\n",
    );
    let diagnostic = analyzed.single();
    assert_eq!(diagnostic.code().unwrap().as_str(), "E0060");
    assert_eq!(
        diagnostic.message(),
        "the call of `Memoize(Again)` with `(I32)` depends on its own result"
    );
    assert_eq!(
        analyzed.labels(diagnostic),
        (
            (2, 5),
            vec![((6, 24), "first called with `(I32)` here".to_owned())]
        )
    );
    // The transfer fails without a diagnostic of its own.
    assert_eq!(
        analyzed
            .db
            .comptime_value(analyzed.tail_site("main"))
            .unwrap(),
        Some(Err(EvaluationFailure::NotPerformed))
    );
    insta::assert_snapshot!(analyzed.rendered());
}

#[test]
fn a_reentry_through_several_factories_is_reported_once_at_its_first_call() {
    // Owner preference 2 on #338: the primary label is on the cycle's call that comes first in
    // source order, whichever call the analysis made first.
    let analyzed = Analyzed::new(
        "function A(T: Type) ~> Type {\n    Memoize(B)(T)\n}\n\n\
         function B(T: Type) ~> Type {\n    Memoize(A)(T)\n}\n\n\
         function main() ~> I32 {\n    comptime same_type(Memoize(A)(I32), I32)\n}\n",
    );
    let diagnostic = analyzed.single();
    assert_eq!(
        diagnostic.message(),
        "the call of `Memoize(B)` with `(I32)` depends on its own result"
    );
    assert_eq!(
        analyzed.labels(diagnostic),
        (
            (2, 5),
            vec![((6, 5), "calls `Memoize(A)` with `(I32)`".to_owned())]
        )
    );
    assert_eq!(
        diagnostic.notes(),
        ["cycle: Memoize(B)(I32) → Memoize(A)(I32) → Memoize(B)(I32)"]
    );
}

#[test]
fn a_failed_miss_is_cached_and_reported_once() {
    // The failure of `(I32)` is reported once, at the first call of the key in the fixed order,
    // although three calls in two units use the key; each later call fails at once.
    let analyzed = Analyzed::new(
        "function Loop(T: Type) ~> Type {\n    Loop(T)\n}\n\n\
         function early() ~> I32 {\n    comptime same_type(Memoize(Loop)(I32), I32)\n}\n\n\
         function main() ~> I32 {\n    \
         comptime same_type(Memoize(Loop)(I32), Memoize(Loop)(I32))\n}\n",
    );
    let diagnostic = analyzed.single();
    assert_eq!(diagnostic.code().unwrap().as_str(), "E0043");
    assert_eq!(
        analyzed.labels(diagnostic),
        (
            (6, 24),
            vec![((2, 5), "in `Loop`, called here (1023 times)".to_owned())]
        )
    );
    assert_eq!(
        diagnostic.primary_label().unwrap().message(),
        Some("first called with `(I32)` here")
    );
    // Querying `main` first changes nothing: the first call is the first in the fixed order.
    let analyzed = Analyzed::new(
        "function Loop(T: Type) ~> Type {\n    Loop(T)\n}\n\n\
         function early() ~> I32 {\n    comptime same_type(Memoize(Loop)(I32), I32)\n}\n\n\
         function main() ~> I32 {\n    \
         comptime same_type(Memoize(Loop)(I32), Memoize(Loop)(I32))\n}\n",
    );
    analyzed
        .db
        .comptime_value(analyzed.tail_site("main"))
        .unwrap();
    assert_eq!(analyzed.labels(analyzed.single()).0, (6, 24));
    // A failure through errors in the factory is cached without a diagnostic of its own.
    let analyzed = Analyzed::new(
        "function Broken(T: Type) ~> Type {\n    missing\n}\n\n\
         function main() ~> I32 {\n    comptime same_type(Memoize(Broken)(I32), I32)\n}\n",
    );
    assert_eq!(analyzed.codes(), ["E0005"]);
}

#[test]
fn a_miss_on_a_full_stack_in_a_block_is_e0044_and_not_cached() {
    // The block's run is one level and the miss of `Outer` the second, so the miss of `Box`
    // would be the third: the run fails with `E0044`. Neither miss is recorded, so the later
    // calls of `main` miss again and succeed.
    let analyzed = Analyzed::with_nesting(
        &format!(
            "{BOX}function Outer(T: Type) ~> Type {{\n    Memoize(Box)(T)\n}}\n\
             comptime {{\n    Memoize(Outer)(I32);\n}}\n\
             function main() ~> I32 {{\n    \
             comptime same_type(Memoize(Box)(I32), Memoize(Box)(I32))\n}}\n"
        ),
        2,
    );
    let diagnostic = analyzed.single();
    assert_eq!(diagnostic.code().unwrap().as_str(), "E0044");
    assert_eq!(analyzed.labels(diagnostic).0, (9, 1));
    assert_eq!(
        diagnostic.notes(),
        ["nesting: comptime@9:1 → Memoize(Outer) → Memoize(Box) (3 levels)"]
    );
    assert_eq!(
        analyzed
            .db
            .comptime_value(analyzed.tail_site("main"))
            .unwrap(),
        Some(Ok(Value::I32(1)))
    );
}

#[test]
fn a_miss_on_a_full_stack_outside_a_block_is_deferred() {
    // The miss of `Box` is deferred and performed from an empty stack; the chain of three
    // levels is then too deep for the transfer, which is `E0044`.
    let program = format!(
        "{BOX}function Outer(T: Type) ~> Type {{\n    Memoize(Box)(T)\n}}\n\
         function main() ~> I32 {{\n    comptime same_type(Memoize(Outer)(I32), I32)\n}}\n"
    );
    let analyzed = Analyzed::with_nesting(&program, 2);
    let diagnostic = analyzed.single();
    assert_eq!(diagnostic.code().unwrap().as_str(), "E0044");
    assert_eq!(analyzed.labels(diagnostic).0, (10, 5));
    assert_eq!(
        diagnostic.notes(),
        ["nesting: main → Memoize(Outer) → Memoize(Box) (3 levels)"]
    );
    // With three levels allowed, the chain fits.
    let analyzed = Analyzed::with_nesting(&program, 3);
    analyzed.assert_builds();
    // A factory that calls itself with ever new keys nests without end. Regression test for
    // #368: the chain is reported once at the transfer, the outermost evaluation, with one
    // level more than the limit allows, as for the run of a block.
    let grow = "function Grow(T: Type) ~> Type {\n    Memoize(Grow)(class { inner: T; })\n}\n\n\
                function main() ~> I32 {\n    comptime same_type(Memoize(Grow)(I32), I32)\n}\n";
    let analyzed = Analyzed::with_nesting(grow, 4);
    let diagnostic = analyzed.single();
    assert_eq!(diagnostic.code().unwrap().as_str(), "E0044");
    assert_eq!(
        diagnostic.message(),
        "compile-time evaluation is nested more than 4 levels deep"
    );
    let (primary, secondary) = analyzed.labels(diagnostic);
    assert_eq!(primary, (6, 5));
    assert_eq!(secondary, Vec::<((u32, u32), String)>::new());
    assert_eq!(
        diagnostic.primary_label().unwrap().message(),
        Some("evaluated at compile time here")
    );
    assert_eq!(
        diagnostic.notes(),
        [
            "nesting: main → Memoize(Grow) → Memoize(Grow) → Memoize(Grow) → Memoize(Grow) (5 levels)"
        ]
    );
    insta::assert_snapshot!(Analyzed::new(grow).rendered());
}

#[test]
fn a_hit_creates_nothing_and_shifts_no_occurrence() {
    // In the block's run, the call of `Memoize(Box)` in `probe`'s unit misses and its entry owns
    // the creation; the direct call is the unit's occurrence 0. The injection discards the
    // derived results, and the analysis of the constructed program hits, so the direct call
    // stays occurrence 0 and reuses its logged type (decision 0022, "Freshness and sharing").
    let analyzed = Analyzed::new(&format!(
        "{BOX}function Second(A: Type, B: Type) ~> Type {{\n    B\n}}\n\
         function probe() ~> I32 {{\n    \
         comptime let B = Second(Memoize(Box)(I32), Box(Unit));\n    0\n}}\n\
         comptime {{\n    probe();\n    inject(`{{ function marker() ~> I32 {{ 0 }} }}`);\n}}\n\
         function main() ~> I32 {{\n    probe()\n}}\n"
    ));
    analyzed.assert_builds();
    let [direct] = analyzed.binding_sites("probe")[..] else {
        panic!("`probe` should have one binding");
    };
    // The memo entry is ordered before the unit's occurrence 0 (numbering rule 3).
    assert_eq!(
        analyzed.db.type_name(analyzed.type_at(direct)).as_deref(),
        Some("class@2:5#2")
    );
    // Two types were created in all: the re-analysis created none.
    let names: Vec<String> = (0..64)
        .filter_map(|index| analyzed.db.type_name(TypeHandle::new(index)))
        .filter(|name| name.starts_with("class@"))
        .collect();
    assert_eq!(names, ["class@2:5#1", "class@2:5#2"]);
}

#[test]
fn the_types_of_a_memo_entry_are_numbered_at_the_first_call_of_its_key() {
    // Numbering rule 3 (decision 0022 §9) with "first" in the fixed order (owner preference 2
    // on #338): the memo entry is ordered at its call in `early`, which comes first in source
    // order, after the unit's earlier creations and before its later ones, even when `late`
    // is evaluated first.
    let program = format!(
        "{BOX}function Three(A: Type, B: Type, C: Type) ~> Type {{\n    \
         class {{\n        a: A;\n        b: B;\n        c: C;\n    }}\n}}\n\
         function early() ~> I32 {{\n    \
         comptime let T = Three(Box(I32), Memoize(Box)(I32), Box(I32));\n    0\n}}\n\
         function late() ~> I32 {{\n    \
         comptime let L = Box(Unit);\n    comptime let M = Memoize(Box)(I32);\n    0\n}}\n\
         function main() ~> I32 {{\n    0\n}}\n"
    );
    for late_first in [false, true] {
        let analyzed = Analyzed::new(&program);
        let [late, memoized] = analyzed.binding_sites("late")[..] else {
            panic!("`late` should have two bindings");
        };
        if late_first {
            analyzed.type_at(memoized);
        }
        analyzed.assert_builds();
        let name = |site| analyzed.db.type_name(analyzed.type_at(site)).unwrap();
        assert_eq!(name(memoized), "class@2:5#2", "late first: {late_first}");
        assert_eq!(name(late), "class@2:5#4", "late first: {late_first}");
        let mut names: Vec<String> = (0..64)
            .filter_map(|index| analyzed.db.type_name(TypeHandle::new(index)))
            .filter(|name| name.starts_with("class@2:5"))
            .collect();
        names.sort();
        assert_eq!(
            names,
            ["class@2:5#1", "class@2:5#2", "class@2:5#3", "class@2:5#4"]
        );
    }
}

#[test]
fn a_memoized_result_is_not_recomputed_after_a_reflected_class_grows() {
    // The class block calls `Memoize(Shape)(Point)` while `Point` has one field; the injection
    // adds a second. The entry keeps its type, whose field counts one field, while a direct
    // call creates a new type that counts two (decision 0022 §8, "Not re-run").
    let analyzed = Analyzed::new(
        "function Count(n: I32) ~> Type {\n    class { }\n}\n\n\
         function Shape(T: Type) ~> Type {\n    class {\n        \
         a: Memoize(Count)(field_count(T));\n    }\n}\n\n\
         class Point {\n    x: I32;\n\n    comptime {\n        Memoize(Shape)(Self);\n        \
         inject(`{ y: I32; }`);\n    }\n}\n\n\
         function memoized() ~> I32 {\n    \
         comptime same_type(FieldType(Memoize(Shape)(Point), 0), Memoize(Count)(1))\n}\n\n\
         function direct() ~> I32 {\n    \
         comptime same_type(FieldType(Shape(Point), 0), Memoize(Count)(2))\n}\n\n\
         function main() ~> I32 {\n    comptime field_count(Point)\n}\n",
    );
    analyzed.assert_builds();
    assert_eq!(analyzed.main(), Value::I32(2));
    for name in ["memoized", "direct"] {
        assert_eq!(
            analyzed
                .db
                .comptime_value(analyzed.tail_site(name))
                .unwrap(),
            Some(Ok(Value::I32(1))),
            "{name}"
        );
    }
}

#[test]
fn memoized_factories_are_compile_time_only() {
    let analyzed = Analyzed::new(&format!(
        "{BOX}function helper() ~> I32 {{\n    Memoize(Box)(I32);\n    Memoize(Box);\n    0\n}}\n\
         function tokens() ~> TokenSequence {{\n    comptime let SharedBox = Memoize(Box);\n    \
         `{{ $(SharedBox) }}`\n}}\n\
         function main() ~> I32 {{\n    comptime let SharedBox = Memoize(Box);\n    \
         SharedBox;\n    comptime SharedBox;\n    helper()\n}}\n"
    ));
    assert_eq!(
        analyzed.reported(),
        [
            (
                "E0048".to_owned(),
                "`Memoize` can only be called at compile time".to_owned(),
                (7, 5)
            ),
            (
                "E0048".to_owned(),
                "`Memoize` can only be called at compile time".to_owned(),
                (8, 5)
            ),
            (
                "E0057".to_owned(),
                "a value of type `Memoize(Box)` cannot be spliced into a token sequence".to_owned(),
                (13, 8)
            ),
            (
                "E0038".to_owned(),
                "`SharedBox` is a compile-time-only binding and cannot be used at runtime"
                    .to_owned(),
                (17, 5)
            ),
            (
                "E0039".to_owned(),
                "cannot transfer a value of type `Memoize(Box)` to runtime".to_owned(),
                (18, 5)
            ),
        ]
    );
    let diagnostics = analyzed.db.diagnostics().unwrap();
    assert_eq!(
        diagnostics[0].help(),
        ["call it in a type position, e.g. `x: Memoize(Box)(I32)`, or inside `comptime`"]
    );
    assert_eq!(
        diagnostics[1].help(),
        ["call it in a type position, e.g. `x: Memoize(Box)(…)`, or inside `comptime`"]
    );
    // A memoized factory cannot be transferred, so `E0038` has no help to transfer it.
    assert_eq!(diagnostics[3].help(), Vec::<String>::new());
    insta::assert_snapshot!(analyzed.rendered());
}

#[test]
fn a_binding_of_a_memoized_factory_is_uppercase() {
    let analyzed = Analyzed::new(&format!(
        "{BOX}function main() ~> I32 {{\n    comptime let sharedBox = Memoize(Box);\n    0\n}}\n"
    ));
    let diagnostic = analyzed.single();
    assert_eq!(diagnostic.code().unwrap().as_str(), "E0055");
    assert_eq!(
        diagnostic.message(),
        "binding `sharedBox` must start with an uppercase letter"
    );
    assert_eq!(
        diagnostic.notes(),
        ["`sharedBox` holds `Memoize(Box)`, which returns `Type`"]
    );
}

#[test]
fn a_static_function_of_a_memoized_type_is_called_at_runtime() {
    // The call on the left of the path is evaluated before the check in runtime code; in the
    // body of a compile-time-only function, it makes the path a dependent path, looked up per
    // call (decision 0029-parameter-dependent-paths, §2).
    let factory = "function Box(T: Type) ~> Type {\n    class {\n        \
                   function get() ~> I32 {\n            7\n        }\n    }\n}\n";
    let analyzed = Analyzed::new(&format!(
        "{factory}function main() ~> I32 {{\n    Memoize(Box)(I32)::get()\n}}\n"
    ));
    analyzed.assert_builds();
    assert_eq!(analyzed.main(), Value::I32(7));
    let analyzed = Analyzed::new(&format!(
        "{factory}function get_seven(T: Type) ~> I32 {{\n    \
         comptime let x = Memoize(Box)(T)::get();\n    x\n}}\n\
         function main() ~> I32 {{\n    comptime get_seven(I32)\n}}\n"
    ));
    analyzed.assert_builds();
    assert_eq!(analyzed.main(), Value::I32(7));
}
