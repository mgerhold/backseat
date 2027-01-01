//! Tests of declared classes at the level of the [`Database`] (decision
//! 0020-classes-and-type-values, §1, §3–§6, §9, §13, §15; issue #333): classes and their members
//! in the namespace (`E0004`), class types and their handles, fields and their sites, static
//! functions (lookup, checking, results at runtime and at compile time, qualified names, `E0048`,
//! static `main`, the program table), `Self`, class values (`E0058`) and calling a class
//! (`E0011`); class-level compile-time blocks are tested in `class_blocks.rs`. ASTs are built by
//! parsing and lowering source text; rendered diagnostics are compared with reviewed `insta`
//! snapshots in `tests/snapshots/`.
#![cfg(test)]

mod common;

use backseat_ast::{ClassId, FieldId, FunctionId, MemberId, TypeExprId};
use backseat_diagnostics::Diagnostic;
use backseat_sema::{
    CheckedBir, Definition, EvaluationFailure, EvaluationSite, Type, TypeHandle, Value,
};
use common::{Analyzed, Position};

impl Analyzed {
    /// Parses and lowers `text`, which must have no syntax errors, into a new database.
    fn new(text: &str) -> Self {
        Self::parse("classes.bs", text)
    }

    /// The declared class named `name`; fails if the name denotes no class.
    fn class(&self, name: &str) -> ClassId {
        match self.db.lookup(name).unwrap() {
            Some(Definition::Class(id)) => id,
            other => panic!("`{name}` is not a class: {other:?}"),
        }
    }

    /// The member named `name` of the class `class`, the first in member order.
    fn member(&self, class: &str, name: &str) -> MemberId {
        let ast = self.db.program().unwrap();
        ast.class(self.class(class))
            .unwrap()
            .members()
            .iter()
            .copied()
            .find(|&member| match member {
                MemberId::Field(field) => ast.field(field).unwrap().name().unwrap().text() == name,
                MemberId::Function(function) => {
                    ast.function(function).unwrap().name().unwrap().text() == name
                }
                MemberId::ComptimeBlock(_) => false,
            })
            .unwrap()
    }

    /// The static function `class::name`.
    fn static_function(&self, class: &str, name: &str) -> FunctionId {
        match self.member(class, name) {
            MemberId::Function(function) => function,
            other @ (MemberId::Field(_) | MemberId::ComptimeBlock(_)) => {
                panic!("`{class}::{name}` is not a static function: {other:?}")
            }
        }
    }

    /// The type position of the field `class.name`.
    fn field_type(&self, class: &str, name: &str) -> TypeExprId {
        let MemberId::Field(field) = self.member(class, name) else {
            panic!("`{class}.{name}` is not a field");
        };
        self.field(field).ty()
    }

    /// The field node of `field`.
    fn field(&self, field: FieldId) -> &backseat_ast::Field {
        self.db.program().unwrap().field(field).unwrap()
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

    /// The diagnostic with the code `code`, the first if there are several.
    fn with_code(&self, code: &str) -> &Diagnostic {
        self.db
            .diagnostics()
            .unwrap()
            .iter()
            .find(|diagnostic| diagnostic.code().is_some_and(|c| c.as_str() == code))
            .unwrap()
    }

    /// The message of the primary label of `diagnostic`.
    fn primary_label_message(diagnostic: &Diagnostic) -> &str {
        diagnostic
            .primary_label()
            .unwrap()
            .message()
            .unwrap_or_default()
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

/// The type handle of a value that must be one.
fn handle(value: Option<Result<Value, EvaluationFailure>>) -> TypeHandle {
    match value {
        Some(Ok(Value::Type(handle))) => handle,
        other => panic!("expected a type value, found {other:?}"),
    }
}

// --- Namespace ---------------------------------------------------------------------------

#[test]
fn classes_share_the_namespace_with_functions_and_externs() {
    let analyzed = Analyzed::new(
        "class P { }\n\
         class P { }\n\
         function P() ~> I32 { 0 }\n\
         unsafe extern function P() ~> I32;\n\
         function main() ~> I32 { 0 }\n",
    );
    assert_eq!(
        analyzed.reported(),
        [
            ("E0004", "class `P` is defined more than once", (2, 7)),
            ("E0004", "the name `P` is defined more than once", (3, 10)),
            // Owner preference 4 on #334: the naming convention is reported independently.
            (
                "E0055",
                "function `P` must start with a lowercase letter",
                (3, 10)
            ),
            ("E0004", "the name `P` is defined more than once", (4, 24)),
        ]
    );
    // Across kinds the help is neutral (owner preference 3 on #333); two classes get none.
    let diagnostics = analyzed.db.diagnostics().unwrap();
    assert_eq!(diagnostics[0].help(), Vec::<String>::new());
    assert_eq!(diagnostics[1].help(), ["rename one of them"]);
    // The first declaration keeps the name.
    assert_eq!(
        analyzed.labels(&diagnostics[1]).1,
        [((1, 7), "first defined here".to_owned())]
    );
    insta::assert_snapshot!(analyzed.rendered());
}

#[test]
fn members_share_one_member_namespace() {
    let analyzed = Analyzed::new(
        "class P {\n    x: I32;\n    x: Unit;\n    function x() ~> I32 { 0 }\n    \
         function f() ~> I32 { 0 }\n    function f() ~> I32 { 1 }\n}\n\
         function main() ~> I32 { P::f() }\n",
    );
    assert_eq!(
        analyzed.reported(),
        [
            ("E0004", "field `x` is declared more than once", (3, 5)),
            ("E0004", "the name `x` is defined more than once", (4, 14)),
            (
                "E0004",
                "static function `f` is defined more than once",
                (6, 14)
            ),
        ]
    );
    // Each duplicate points at the first member of that name.
    let secondary: Vec<Position> = analyzed
        .db
        .diagnostics()
        .unwrap()
        .iter()
        .map(|diagnostic| analyzed.labels(diagnostic).1[0].0)
        .collect();
    assert_eq!(secondary, [(2, 5), (2, 5), (5, 14)]);
    insta::assert_snapshot!(analyzed.rendered());
}

#[test]
fn members_of_different_classes_and_top_level_names_do_not_collide() {
    let analyzed = Analyzed::new(
        "class P { x: I32; function f() ~> I32 { 1 } function main() ~> I32 { 2 } }\n\
         class Q { x: I32; function f() ~> I32 { 3 } }\n\
         function f() ~> I32 { 4 }\n\
         function main() ~> I32 { P::main() }\n",
    );
    analyzed.assert_builds();
    let main = analyzed.function("main");
    assert_eq!(analyzed.db.interpret(main).unwrap(), Ok(Value::I32(2)));
}

#[test]
fn a_declared_class_named_type_takes_precedence_over_the_built_in_type() {
    let analyzed = Analyzed::new(
        "class Type { function f() ~> I32 { 3 } }\n\
         function main() ~> I32 { Type::f() }\n",
    );
    analyzed.assert_builds();
    assert_eq!(
        analyzed.db.lookup("Type").unwrap(),
        Some(Definition::Class(analyzed.class("Type")))
    );
    let main = analyzed.function("main");
    assert_eq!(analyzed.db.interpret(main).unwrap(), Ok(Value::I32(3)));
}

// --- Class types and fields ----------------------------------------------------------------

#[test]
fn each_class_has_a_type_handle_keyed_by_its_declaration() {
    let analyzed = Analyzed::new(
        "function Id(T: Type) ~> Type { T }\n\
         class A { }\n\
         class B { a: Id(A); b: Id(B); c: A; }\n\
         function main() ~> I32 { 0 }\n",
    );
    // `b` makes `B` contain itself (decision 0022-factories-and-identity, §5), which does not
    // change its type.
    assert_eq!(analyzed.codes(), ["E0061"]);
    let (a, b) = (analyzed.class("A"), analyzed.class("B"));
    let value = |field: &str| {
        let site = EvaluationSite::Type(analyzed.field_type("B", field));
        handle(analyzed.db.comptime_value(site).unwrap())
    };
    // A class name used as an expression is a type value of that class.
    assert_eq!(
        analyzed.db.type_for_handle(value("a")),
        Some(Type::Class(a))
    );
    assert_eq!(
        analyzed.db.type_for_handle(value("b")),
        Some(Type::Class(b))
    );
    assert_eq!(analyzed.db.type_name(value("a")).as_deref(), Some("A"));
    assert_ne!(value("a"), value("b"));
    // A field type that is a name is resolved without a site.
    assert_eq!(
        analyzed
            .db
            .resolve_type(analyzed.field_type("B", "c"))
            .unwrap(),
        Type::Class(a)
    );
}

#[test]
fn a_field_may_have_any_type() {
    // `Self`, the class itself, another class, `Type` and built-in types (decision 0020 §3).
    // A class that contains itself is `E0061` once, at its first field on the cycle (decision
    // 0022-factories-and-identity, §5), which does not change the field types.
    let analyzed = Analyzed::new(
        "class Other { }\n\
         class Point { a: Self; b: Point; c: Other; d: Type; e: I32; f: TokenSequence; }\n\
         function main() ~> I32 { 0 }\n",
    );
    assert_eq!(analyzed.codes(), ["E0061"]);
    let point = analyzed.class("Point");
    let other = analyzed.class("Other");
    let types: Vec<Type> = ["a", "b", "c", "d", "e", "f"]
        .iter()
        .map(|name| {
            analyzed
                .db
                .resolve_type(analyzed.field_type("Point", name))
                .unwrap()
        })
        .collect();
    assert_eq!(
        types,
        [
            Type::Class(point),
            Type::Class(point),
            Type::Class(other),
            Type::Type,
            Type::I32,
            Type::TokenSequence,
        ]
    );
}

#[test]
fn a_field_type_with_a_call_is_a_site() {
    // The example of decision 0020, §7: `value: P::Make();` is the site `type@8:12`.
    let analyzed = Analyzed::new(
        "class P {\n    function Make() ~> Type {\n        I32\n    }\n}\n\n\
         class Q {\n    value: P::Make();\n}\n\n\
         function main() ~> I32 {\n    0\n}\n",
    );
    analyzed.assert_builds();
    assert_eq!(analyzed.unit_names(), ["type@8:12"]);
    let site = EvaluationSite::Type(analyzed.field_type("Q", "value"));
    let value = handle(analyzed.db.comptime_value(site).unwrap());
    assert_eq!(analyzed.db.type_for_handle(value), Some(Type::I32));
}

#[test]
fn field_type_errors_are_reported_for_every_field() {
    // Nothing reflects on `Q`, and every field's error is still reported.
    let analyzed = Analyzed::new(
        "function answer() ~> I32 { 42 }\n\
         function Loop() ~> Type { Loop() }\n\
         class Q {\n    a: answer();\n    b: answer;\n    c: Pont;\n    d: Loop();\n}\n\
         function main() ~> I32 { 0 }\n",
    );
    assert_eq!(
        analyzed.reported(),
        [
            (
                "E0007",
                "expected a type, found a value of type `I32`",
                (4, 8)
            ),
            ("E0007", "expected a type, found function `answer`", (5, 8)),
            ("E0006", "unknown type `Pont`", (6, 8)),
            (
                "E0043",
                "compile-time evaluation exceeded the call depth limit of 1024",
                (7, 8)
            ),
        ]
    );
    insta::assert_snapshot!(analyzed.rendered());
}

#[test]
fn a_field_site_with_a_syntax_error_is_not_performed() {
    // The parser reports the problem; the site causes nothing else, and the static function of
    // the same class is still checked and callable.
    let analyzed = Analyzed::parse_allowing_syntax_errors(
        "classes.bs",
        "class P {\n    x: Wrap(I32 I32);\n    function f() ~> I32 { 1 }\n}\n\
         function Wrap(T: Type) ~> Type { T }\n\
         function main() ~> I32 { P::f() }\n",
    );
    assert_eq!(analyzed.codes(), ["E0021"]);
    let label = analyzed.single().primary_label().unwrap().span();
    assert_eq!(
        (analyzed.position(label), analyzed.text(label)),
        ((2, 17), "I32")
    );
    let site = EvaluationSite::Type(analyzed.field_type("P", "x"));
    assert_eq!(
        analyzed.db.comptime_value(site),
        Ok(Some(Err(EvaluationFailure::NotPerformed)))
    );
    let f = analyzed.static_function("P", "f");
    assert_eq!(analyzed.db.interpret(f).unwrap(), Ok(Value::I32(1)));
}

#[test]
fn a_field_is_not_found_by_a_plain_name() {
    let analyzed = Analyzed::new(
        "class Counter {\n    x: I32;\n    function get() ~> I32 {\n        x\n    }\n}\n\
         function main() ~> I32 { x }\n",
    );
    assert_eq!(
        analyzed.reported(),
        [
            ("E0005", "cannot find `x` in this file", (4, 9)),
            ("E0005", "cannot find `x` in this file", (7, 26)),
        ]
    );
    let diagnostics = analyzed.db.diagnostics().unwrap();
    // Inside its class, the note says why a field cannot be read (owner preference D1).
    assert_eq!(
        diagnostics[0].notes(),
        ["`x` is a field of `Counter`; a static function has no object whose fields it could read"]
    );
    assert_eq!(diagnostics[1].notes(), Vec::<String>::new());
    insta::assert_snapshot!(analyzed.rendered());
}

// --- Static functions ----------------------------------------------------------------------

#[test]
fn a_plain_name_inside_a_class_does_not_find_its_members() {
    // "Lookup inside a class" of decision 0020, §4.
    let analyzed = Analyzed::new(
        "function helper() ~> I32 { 1 }\n\
         class Counter {\n    function helper() ~> I32 { 2 }\n    \
         function outer() ~> I32 { helper() }\n    \
         function inner() ~> I32 { Self::helper() }\n}\n\
         class Lonely {\n    function helper2() ~> I32 { 3 }\n    \
         function f() ~> I32 { helper2() }\n}\n\
         function main() ~> I32 { Counter::outer() }\n",
    );
    // `helper()` finds the module-level function; `helper2()` finds nothing.
    assert_eq!(
        analyzed.reported(),
        [("E0005", "cannot find `helper2` in this file", (9, 27))]
    );
    assert_eq!(analyzed.single().help(), ["use `Self::helper2()`"]);
    let outer = analyzed.static_function("Counter", "outer");
    let inner = analyzed.static_function("Counter", "inner");
    assert_eq!(analyzed.db.interpret(outer).unwrap(), Ok(Value::I32(1)));
    assert_eq!(analyzed.db.interpret(inner).unwrap(), Ok(Value::I32(2)));
    insta::assert_snapshot!(analyzed.rendered());
}

#[test]
fn a_static_function_is_checked_like_a_module_level_function() {
    let analyzed = Analyzed::new(
        "class P {\n    function f(x: I32) ~> Unit {\n        x\n    }\n    \
         function g() ~> I32 {\n        Self::f(unit);\n        1\n    }\n}\n\
         function main() ~> I32 { P::g() }\n",
    );
    assert_eq!(analyzed.codes(), ["E0012", "E0012"]);
    // The return type mismatch names the static function qualified.
    insta::assert_snapshot!(analyzed.rendered());
}

#[test]
fn static_functions_give_the_same_results_at_runtime_and_at_compile_time() {
    let analyzed = Analyzed::new(
        "class Point {\n    function seen() ~> I32 { Self::helper() }\n    \
         function helper() ~> I32 { 20 }\n}\n\
         function runtime() ~> I32 { Point::seen() }\n\
         function compile_time() ~> I32 { comptime Point::seen() }\n\
         function main() ~> I32 { runtime() }\n",
    );
    analyzed.assert_builds();
    for name in ["runtime", "compile_time"] {
        let function = analyzed.function(name);
        assert_eq!(analyzed.db.interpret(function).unwrap(), Ok(Value::I32(20)));
    }
}

#[test]
fn static_functions_are_named_qualified() {
    // Owner preference 1 on #333: `P::Make` wherever a function is named on its own.
    let analyzed = Analyzed::new(
        "class P {\n    function Make() ~> Type { I32 }\n}\n\
         function main() ~> I32 {\n    P::Make();\n    0\n}\n",
    );
    let make = analyzed.static_function("P", "Make");
    assert_eq!(
        analyzed.db.function_name(make).unwrap().as_deref(),
        Some("P::Make")
    );
    assert_eq!(analyzed.codes(), ["E0048"]);
    let diagnostic = analyzed.single();
    assert_eq!(
        diagnostic.message(),
        "`P::Make` can only be called at compile time"
    );
    assert_eq!(
        diagnostic.help(),
        ["call it in a type position, e.g. `x: P::Make()`, or inside `comptime`"]
    );
    insta::assert_snapshot!(analyzed.rendered());
}

#[test]
fn a_static_return_type_that_calls_its_own_function_is_a_cycle() {
    // Regression test for #354, with the static function named qualified (#333), through its
    // class and through `Self`.
    for text in ["P::Make()", "Self::Make()"] {
        let analyzed = Analyzed::new(&format!(
            "class P {{ function Make() ~> {text} {{ I32 }} }}\n\
             function main() ~> I32 {{ 0 }}\n"
        ));
        let diagnostic = analyzed.single();
        assert_eq!(diagnostic.code().unwrap().as_str(), "E0041", "{text}");
        assert_eq!(analyzed.labels(diagnostic), ((1, 30), Vec::new()));
        assert_eq!(
            diagnostic.primary_label().unwrap().message(),
            Some("needs the signature of `P::Make`")
        );
        assert_eq!(diagnostic.notes(), ["cycle: type@1:30 → type@1:30"]);
        assert_eq!(analyzed.db.bir().unwrap(), CheckedBir::HasErrors);
    }
}

#[test]
fn static_return_types_that_call_each_others_functions_are_one_cycle() {
    let analyzed = Analyzed::new(
        "class P {\n    function A() ~> P::B() { I32 }\n    function B() ~> P::A() { I32 }\n}\n\
         function main() ~> I32 { 0 }\n",
    );
    let diagnostic = analyzed.single();
    assert_eq!(diagnostic.code().unwrap().as_str(), "E0041");
    assert_eq!(
        analyzed.labels(diagnostic),
        (
            (2, 21),
            vec![((3, 21), "needs the signature of `P::A`".to_owned())]
        )
    );
    assert_eq!(
        diagnostic.primary_label().unwrap().message(),
        Some("needs the signature of `P::B`")
    );
    assert_eq!(
        diagnostic.notes(),
        ["cycle: type@2:21 → type@3:21 → type@2:21"]
    );
    insta::assert_snapshot!(analyzed.rendered());
}

#[test]
fn a_static_main_is_not_the_entry_point() {
    let analyzed = Analyzed::new(
        "class P { function main() ~> I32 { 0 } }\n\
         class Q { function main() ~> I32 { 0 } }\n",
    );
    assert_eq!(analyzed.codes(), ["E0001"]);
    // One note per static `main`, in source order (owner preference 7).
    assert_eq!(
        analyzed.single().notes(),
        [
            "`P::main` is a static function of `P`, not the entry point",
            "`Q::main` is a static function of `Q`, not the entry point",
        ]
    );
    insta::assert_snapshot!(analyzed.rendered());
}

#[test]
fn static_functions_are_numbered_at_their_class_position() {
    let analyzed = Analyzed::new(
        "function first() ~> I32 { 1 }\n\
         class Point { x: I32; function seen() ~> I32 { 2 } function main() ~> I32 { 3 } }\n\
         unsafe extern function putchar(c: I32) ~> I32;\n\
         function main() ~> I32 { Point::seen() }\n\
         class Empty { }\n",
    );
    analyzed.assert_builds();
    let CheckedBir::Built(program) = analyzed.db.bir().unwrap() else {
        panic!("the program should build");
    };
    let names: Vec<(String, &str)> = program
        .functions()
        .map(|(id, function)| (id.to_string(), function.name()))
        .collect();
    assert_eq!(
        names,
        [
            // `fn0` is `first`, `fn2` is `Point::main` and `fn3` the extern declaration
            // `putchar`: `main` does not reach them at runtime, so they are not lowered (decision
            // 0033-core-library-and-prelude, §14).
            ("fn1".to_owned(), "Point::seen"),
            ("fn4".to_owned(), "main"),
        ]
    );
    insta::assert_snapshot!(program.dump());
}

// --- `Self` --------------------------------------------------------------------------------

#[test]
fn self_denotes_the_enclosing_class_everywhere_inside_it() {
    // In a field type, a header, a body as a type value and on the left of `::`; `Self` is
    // looked up before a parameter named `Self`, whose declaration is `E0055` but otherwise
    // checked normally (decision 0020-classes-and-type-values, §5).
    let analyzed = Analyzed::new(
        "function Id(T: Type) ~> Type { T }\n\
         class Point {\n    me: Self;\n    other: Id(Self);\n    \
         function Me() ~> Type { Self }\n    \
         function seen(Self: I32) ~> I32 { Self::one() }\n    \
         function one() ~> I32 { 1 }\n}\n\
         function main() ~> I32 { Point::seen(5) }\n",
    );
    // `me` makes `Point` contain itself (decision 0022-factories-and-identity, §5).
    assert_eq!(
        analyzed.reported(),
        [
            ("E0061", "class `Point` contains itself", (3, 9)),
            (
                "E0055",
                "the name `Self` is reserved for the enclosing class",
                (6, 19)
            )
        ]
    );
    let point = analyzed.class("Point");
    assert_eq!(
        analyzed
            .db
            .resolve_type(analyzed.field_type("Point", "me"))
            .unwrap(),
        Type::Class(point)
    );
    let other = EvaluationSite::Type(analyzed.field_type("Point", "other"));
    let other = handle(analyzed.db.comptime_value(other).unwrap());
    assert_eq!(analyzed.db.type_for_handle(other), Some(Type::Class(point)));
    let main = analyzed.function("main");
    assert_eq!(analyzed.db.interpret(main).unwrap(), Ok(Value::I32(1)));
}

#[test]
fn self_outside_every_class_is_reported_with_a_note() {
    let analyzed = Analyzed::new(
        "function f(x: Self) ~> I32 { Self; 0 }\n\
         function main() ~> I32 { Self::g() }\n",
    );
    assert_eq!(
        analyzed.reported(),
        [
            ("E0006", "unknown type `Self`", (1, 15)),
            ("E0005", "cannot find `Self` in this file", (1, 30)),
            ("E0006", "unknown type `Self`", (2, 26)),
        ]
    );
    for diagnostic in analyzed.db.diagnostics().unwrap() {
        assert_eq!(
            diagnostic.notes(),
            ["`Self` is only available inside a class"]
        );
    }
    insta::assert_snapshot!(analyzed.rendered());
}

// --- Class values --------------------------------------------------------------------------

#[test]
fn a_class_type_in_a_signature_is_a_class_value() {
    // The examples of decision 0020, §9: `origin() ~> Self` at 2:26 and `f(p: Point)` at 1:15.
    let analyzed = Analyzed::new(
        "class Point {\n    function origin() ~> Self {\n        0\n    }\n}\n\
         function main() ~> I32 { 0 }\n",
    );
    assert_eq!(
        analyzed.reported(),
        [("E0058", "class values are not supported yet", (2, 26))]
    );
    let diagnostic = analyzed.single();
    assert_eq!(
        diagnostic.notes(),
        ["`Point` is a class, and classes have no values yet"]
    );
    // A return type is not a parameter: the help returns the class itself (#373).
    assert_eq!(
        diagnostic.help(),
        ["return the class itself, with the return type `Type`"]
    );
    insta::assert_snapshot!(analyzed.rendered());
    let analyzed = Analyzed::new(
        "class Point { }\nfunction f(p: Point) ~> I32 { 0 }\nfunction main() ~> I32 { 0 }\n",
    );
    assert_eq!(
        analyzed.reported(),
        [("E0058", "class values are not supported yet", (2, 15))]
    );
    assert_eq!(
        Analyzed::primary_label_message(analyzed.single()),
        "a class type"
    );
    assert_eq!(
        analyzed.single().help(),
        ["pass the class itself as a compile-time parameter `T: Type`"]
    );
}

#[test]
fn a_class_value_in_an_extern_declaration_has_no_help() {
    // `T: Type` and `~> Type` are `E0053` in an extern declaration, so no help applies (#373).
    let analyzed = Analyzed::new(
        "class Point { }\n\
         unsafe extern function g(p: Point) ~> Point;\n\
         function main() ~> I32 { 0 }\n",
    );
    assert_eq!(
        analyzed.reported(),
        [
            ("E0058", "class values are not supported yet", (2, 29)),
            ("E0058", "class values are not supported yet", (2, 39)),
        ]
    );
    for diagnostic in analyzed.db.diagnostics().unwrap() {
        assert_eq!(
            diagnostic.notes(),
            ["`Point` is a class, and classes have no values yet"]
        );
        assert_eq!(diagnostic.help(), Vec::<String>::new());
    }
    insta::assert_snapshot!(analyzed.rendered());
}

#[test]
fn class_values_are_reported_without_cascades() {
    // Extern declarations get `E0058` instead of `E0053`, compile-time-only functions as well,
    // a site whose value is a class once it is known, and the calls of such functions cause no
    // further errors because the signature has the error type there.
    let analyzed = Analyzed::new(
        "function Id(T: Type) ~> Type { T }\n\
         class Point { }\n\
         function f(p: Point) ~> I32 { 0 }\n\
         unsafe extern function g(p: Point) ~> I32;\n\
         function h(T: Type, p: Point) ~> I32 { 0 }\n\
         function k(p: Id(Point)) ~> I32 { 0 }\n\
         function main() ~> I32 { f(1); k(unit); comptime h(I32, 2) }\n",
    );
    assert_eq!(
        analyzed.reported(),
        [
            ("E0058", "class values are not supported yet", (3, 15)),
            ("E0058", "class values are not supported yet", (4, 29)),
            ("E0058", "class values are not supported yet", (5, 24)),
            ("E0058", "class values are not supported yet", (6, 15)),
        ]
    );
}

#[test]
fn built_in_types_are_not_classes() {
    let analyzed =
        Analyzed::new("function f(x: I32, u: Unit) ~> Unit { u }\nfunction main() ~> I32 { 0 }\n");
    analyzed.assert_builds();
}

#[test]
fn calling_a_class_is_e0011_with_a_note() {
    let analyzed = Analyzed::new(
        "class Point { }\nfunction main() ~> I32 {\n    comptime Point();\n    0\n}\n",
    );
    let diagnostic = analyzed.with_code("E0011");
    assert_eq!(diagnostic.notes(), ["classes have no constructors yet"]);
    insta::assert_snapshot!(analyzed.rendered());
}
