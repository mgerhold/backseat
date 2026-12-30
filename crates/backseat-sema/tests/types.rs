//! Tests of the type `Type`, type values and header sites at the level of the [`Database`]
//! (decision 0020-classes-and-type-values, §6, §7, §15; issue #332): type names as values of
//! type `Type` and their handles, `E0008` for intrinsics only, calling a type (`E0011`),
//! compile-time-only uses (`E0039`, `E0038`, `E0048`), header type positions with calls as
//! evaluation sites `type@L:C` (their values, `E0007`, `E0005`, failures, cycles, nesting and
//! kept diagnostics of blocks), `E0053` for `Type` in extern signatures, and the interim `E0023`
//! for anonymous classes. ASTs are built by parsing and lowering source text;
//! rendered diagnostics are compared with reviewed `insta` snapshots in `tests/snapshots/`.
#![cfg(test)]

#[expect(dead_code, reason = "these tests use only some of the shared helpers")]
mod common;

use backseat_ast::{Expr, ExprId, FunctionId, Stmt, StmtId, TypeExprId};
use backseat_sema::{
    BlockResult, CheckedBir, Definition, EvaluationFailure, EvaluationSite, ExecutionPolicy, Type,
    TypeHandle, Value,
};
use common::Analyzed;

/// The type positions of the header of the function `function`: its parameter types, then its
/// return type.
fn header(analyzed: &Analyzed, function: FunctionId) -> Vec<TypeExprId> {
    let ast = analyzed.db.program().unwrap();
    let node = ast.function(function).unwrap();
    let mut types: Vec<TypeExprId> = ast
        .params(node.params())
        .iter()
        .map(|&param| ast.param(param).unwrap().ty())
        .collect();
    types.push(node.return_type());
    types
}

/// The tail expression of the body of the function `function`.
fn tail(analyzed: &Analyzed, function: FunctionId) -> ExprId {
    let ast = analyzed.db.program().unwrap();
    let body = ast.function(function).unwrap().body();
    ast.block(body).unwrap().tail().unwrap()
}

/// The statements of the body of the function `function`.
fn statements(analyzed: &Analyzed, function: FunctionId) -> Vec<StmtId> {
    let ast = analyzed.db.program().unwrap();
    let body = ast.function(function).unwrap().body();
    ast.block(body).unwrap().statements().to_vec()
}

/// The names of the evaluation units of the file.
fn unit_names(analyzed: &Analyzed) -> Vec<String> {
    analyzed
        .db
        .evaluation_units()
        .unwrap()
        .iter()
        .map(|unit| unit.name().to_owned())
        .collect()
}

/// The handle of the type value `value`; fails if it is not a type value.
fn handle(value: Option<Result<Value, EvaluationFailure>>) -> TypeHandle {
    match value {
        Some(Ok(Value::Type(handle))) => handle,
        other => panic!("expected a type value, found {other:?}"),
    }
}

// --- Type values ---------------------------------------------------------------------------

#[test]
fn type_names_are_values_of_type_type() {
    let analyzed = Analyzed::parse(
        "types.bs",
        "function pick() ~> I32 {\n    comptime let T = I32;\n    comptime let U = Unit;\n    \
         comptime let S = TokenSequence;\n    comptime let Y = Type;\n    0\n}\n\
         function main() ~> I32 { pick() }\n",
    );
    analyzed.assert_builds();
    let db = &analyzed.db;
    let pick = analyzed.function("pick");
    let mut handles = Vec::new();
    for (statement, expected) in statements(&analyzed, pick).into_iter().zip([
        Type::I32,
        Type::Unit,
        Type::TokenSequence,
        Type::Type,
    ]) {
        let ast = db.program().unwrap();
        let Some(Stmt::ComptimeLet { initializer, .. }) = ast.stmt(statement) else {
            panic!("expected a binding");
        };
        // The name resolves to the type and is a value of type `Type`.
        assert_eq!(
            db.resolve_name(*initializer).unwrap(),
            Some(Definition::BuiltinType(expected.clone()))
        );
        assert_eq!(db.type_of(*initializer).unwrap(), Some(Type::Type));
        // Its value is the handle of the type, which sema resolves.
        let handle = handle(
            db.comptime_value(EvaluationSite::Binding(statement))
                .unwrap(),
        );
        assert_eq!(db.type_for_handle(handle), Some(expected.clone()));
        handles.push(handle);
    }
    // Two handles are the same type exactly when they are equal.
    for (index, first) in handles.iter().enumerate() {
        for (other, second) in handles.iter().enumerate() {
            assert_eq!(first == second, index == other);
        }
    }
    let names: Vec<String> = handles
        .iter()
        .map(|&handle| db.type_name(handle).unwrap())
        .collect();
    assert_eq!(names, ["I32", "Unit", "TokenSequence", "Type"]);
    assert_eq!(db.type_for_handle(TypeHandle::new(1000)), None);
    assert_eq!(db.type_name(TypeHandle::new(1000)), None);
}

#[test]
fn type_is_a_built_in_type_and_a_value_of_itself() {
    let analyzed = Analyzed::parse(
        "types.bs",
        "function Kind() ~> Type { Type }\nfunction main() ~> I32 { 0 }\n",
    );
    analyzed.assert_builds();
    let db = &analyzed.db;
    assert_eq!(
        db.lookup("Type").unwrap(),
        Some(Definition::BuiltinType(Type::Type))
    );
    let kind = analyzed.function("Kind");
    let signature = db.function_signature(kind).unwrap().unwrap();
    assert_eq!(signature.return_type(), &Type::Type);
    assert_eq!(db.type_of(tail(&analyzed, kind)).unwrap(), Some(Type::Type));
    // The function is compile-time-only: interpreted, it returns the handle of `Type`.
    let value = db.interpret(kind).unwrap().unwrap();
    let Value::Type(handle) = value else {
        panic!("expected a type value, found {value:?}");
    };
    assert_eq!(db.type_for_handle(handle), Some(Type::Type));
}

#[test]
fn e0008_is_only_reported_for_uncalled_intrinsics() {
    let analyzed = Analyzed::parse(
        "types.bs",
        "function helper() ~> I32 {\n    comptime let T = I32;\n    read_env;\n    inject;\n    \
         0\n}\nfunction main() ~> I32 { 0 }\n",
    );
    assert_eq!(analyzed.codes(), ["E0008", "E0008"]);
    let messages: Vec<&str> = analyzed
        .db
        .diagnostics()
        .unwrap()
        .iter()
        .map(backseat_diagnostics::Diagnostic::message)
        .collect();
    assert_eq!(
        messages,
        [
            "intrinsic `read_env` is not a value",
            "intrinsic `inject` is not a value"
        ]
    );
}

#[test]
fn calling_a_type_is_not_callable() {
    // In a function that is not reachable at runtime, only `E0011`.
    let analyzed = Analyzed::parse(
        "types.bs",
        "function helper() ~> I32 {\n    comptime let x = I32();\n    0\n}\n\
         function main() ~> I32 { 0 }\n",
    );
    let diagnostic = analyzed.single();
    assert_eq!(diagnostic.code().unwrap().as_str(), "E0011");
    assert_eq!(diagnostic.message(), "`I32` of type `Type` is not callable");
    assert_eq!(analyzed.labels(diagnostic), ((2, 22), Vec::new()));
    assert_eq!(
        diagnostic.primary_label().unwrap().message(),
        Some("not a function")
    );
    // In `main`, the type is also used as a value at runtime.
    let analyzed = Analyzed::parse("types.bs", "function main() ~> I32 { I32(); 0 }\n");
    assert_eq!(analyzed.codes(), ["E0011", "E0048"]);
    insta::assert_snapshot!(analyzed.rendered());
}

// --- Compile-time-only ---------------------------------------------------------------------

#[test]
fn calls_of_unsafe_blocks_are_followed_at_runtime() {
    // Decision 0017, §5, amended by #510: a call of an unsafe block calls its value, so the call of
    // `helper` is an edge of the runtime call chain, and the call of `Make` is `E0048`.
    let analyzed = Analyzed::parse(
        "types.bs",
        "function Make() ~> Type { I32 }\n\
         function helper() ~> I32 {\n    unsafe { 0; (Make) }();\n    0\n}\n\
         function main() ~> I32 { unsafe { helper }() }\n",
    );
    let diagnostic = analyzed.single();
    assert_eq!(analyzed.codes(), ["E0048"]);
    assert_eq!(
        diagnostic.message(),
        "`Make` can only be called at compile time"
    );
    assert_eq!(
        analyzed.labels(diagnostic),
        (
            (3, 5),
            vec![((6, 26), "`helper` is called at runtime here".to_owned())]
        )
    );
    assert_eq!(diagnostic.notes()[0], "runtime call chain: main → helper");
}

#[test]
fn type_values_and_calls_of_type_functions_reachable_at_runtime_are_e0048() {
    let analyzed = Analyzed::parse(
        "types.bs",
        "function Make() ~> Type { I32 }\n\
         function take(T: Type) ~> I32 { 0 }\n\
         function helper() ~> I32 {\n    I32;\n    Make();\n    take(Unit)\n}\n\
         function main() ~> I32 { helper() }\n",
    );
    // The type value, the call of `Make` and the call of `take`; the argument of the reported
    // call of `take` is not reported again.
    assert_eq!(analyzed.codes(), ["E0048", "E0048", "E0048"]);
    let diagnostics = analyzed.db.diagnostics().unwrap();
    let messages: Vec<&str> = diagnostics
        .iter()
        .map(backseat_diagnostics::Diagnostic::message)
        .collect();
    assert_eq!(
        messages,
        [
            "a type can only be used as a value at compile time",
            "`Make` can only be called at compile time",
            "`take` can only be called at compile time",
        ]
    );
    let [value, make, take] = diagnostics else {
        panic!("expected three diagnostics");
    };
    assert_eq!(
        value.primary_label().unwrap().message(),
        Some("used as a value at runtime here")
    );
    assert_eq!(
        analyzed.labels(value),
        (
            (4, 5),
            vec![((8, 26), "`helper` is called at runtime here".to_owned())]
        )
    );
    assert_eq!(value.notes(), ["runtime call chain: main → helper"]);
    // The helps point to type positions and compile-time code (owner review of #352).
    assert_eq!(
        value.help(),
        ["a type can be used in a type position or inside `comptime`"]
    );
    assert_eq!(
        make.help(),
        ["call it in a type position, e.g. `x: Make()`, or inside `comptime`"]
    );
    assert_eq!(take.help(), ["call it inside `comptime`"]);
    assert_eq!(
        make.notes(),
        [
            "runtime call chain: main → helper",
            "`Make` returns a `Type`, which exists only at compile time"
        ]
    );
    assert_eq!(
        take.notes(),
        [
            "runtime call chain: main → helper",
            "`take` has the parameter `T` of type `Type`, which exists only at compile time"
        ]
    );
    // The operations are no errors of their function: compile-time code may call `helper`.
    insta::assert_snapshot!(analyzed.rendered());
}

#[test]
fn a_type_cannot_be_transferred_to_runtime() {
    let analyzed = Analyzed::parse("types.bs", "function main() ~> I32 { comptime I32 }\n");
    let diagnostic = analyzed.single();
    assert_eq!(diagnostic.code().unwrap().as_str(), "E0039");
    assert_eq!(
        diagnostic.message(),
        "cannot transfer a value of type `Type` to runtime"
    );
    assert_eq!(analyzed.labels(diagnostic), ((1, 26), Vec::new()));
}

#[test]
fn a_binding_of_a_type_used_at_runtime_is_only_e0038() {
    let analyzed = Analyzed::parse(
        "types.bs",
        "function main() ~> I32 {\n    comptime let A = I32;\n    A;\n    0\n}\n",
    );
    let diagnostic = analyzed.single();
    assert_eq!(diagnostic.code().unwrap().as_str(), "E0038");
    assert_eq!(analyzed.labels(diagnostic).0, (3, 5));
    // In a compile-time context, the binding is a type value.
    let analyzed = Analyzed::parse(
        "types.bs",
        "function Same(T: Type) ~> Type { T }\n\
         function main() ~> I32 {\n    comptime let A = I32;\n    comptime let B = Same(A);\n    \
         0\n}\n",
    );
    analyzed.assert_builds();
    let main = analyzed.function("main");
    let statements = statements(&analyzed, main);
    let value = analyzed
        .db
        .comptime_value(EvaluationSite::Binding(statements[1]))
        .unwrap();
    assert_eq!(analyzed.db.type_for_handle(handle(value)), Some(Type::I32));
}

// --- Header sites --------------------------------------------------------------------------

/// A program whose header sites call `Pick` and `Wrap`, which return types.
const PICK: &str = "function Pick() ~> Type { I32 }\n\
                    function Wrap(T: Type) ~> Type { T }\n\
                    function f(x: Pick()) ~> I32 { x }\n\
                    function g(y: Wrap(Pick())) ~> Wrap(I32) { f(y) }\n\
                    function main() ~> I32 { f(1); g(41) }\n";

#[test]
fn a_header_site_is_evaluated_once_and_gives_its_type() {
    let analyzed = Analyzed::parse("types.bs", PICK);
    analyzed.assert_builds();
    let db = &analyzed.db;
    let f = analyzed.function("f");
    let [param, _] = header(&analyzed, f)[..] else {
        panic!("expected two type positions");
    };
    let signature = db.function_signature(f).unwrap().unwrap();
    assert_eq!(signature.params(), [Type::I32]);
    assert_eq!(db.resolve_type(param).unwrap(), Type::I32);
    let site = EvaluationSite::Type(param);
    let first = db.comptime_value(site).unwrap();
    assert_eq!(db.type_for_handle(handle(first.clone())), Some(Type::I32));
    // Memoized: the same handle every time, and one unit per site, whichever query asked.
    assert_eq!(db.comptime_value(site).unwrap(), first);
    assert_eq!(
        unit_names(&analyzed),
        ["type@3:15", "type@4:15", "type@4:32"]
    );
    // The interpreter agrees with the native program (tested by the fixture).
    assert_eq!(
        db.interpret(analyzed.function("main")).unwrap(),
        Ok(Value::I32(41))
    );
    // A name in a type position is resolved, not evaluated: it is no site.
    let main = analyzed.function("main");
    let [return_type] = header(&analyzed, main)[..] else {
        panic!("expected one type position");
    };
    assert_eq!(
        db.comptime_value(EvaluationSite::Type(return_type)),
        Ok(None)
    );
}

#[test]
fn nested_calls_are_one_site() {
    let analyzed = Analyzed::parse("types.bs", PICK);
    let db = &analyzed.db;
    let g = analyzed.function("g");
    let [param, return_type] = header(&analyzed, g)[..] else {
        panic!("expected two type positions");
    };
    // `Wrap(Pick())` is one site whose unit calls both functions.
    let value = db.comptime_value(EvaluationSite::Type(param)).unwrap();
    assert_eq!(db.type_for_handle(handle(value)), Some(Type::I32));
    let units = db.evaluation_units().unwrap();
    let unit = units
        .iter()
        .find(|unit| unit.name() == "type@4:15")
        .unwrap();
    insta::assert_snapshot!(unit.dump_with_type_names(|handle| db.type_name(handle)));
    // The argument of a call is an ordinary expression in a compile-time context.
    let ast = db.program().unwrap();
    let Some(backseat_ast::TypeExpr::Expr(call)) = ast.type_expr(return_type) else {
        panic!("expected a call");
    };
    let Some(Expr::Call { args, .. }) = ast.expr(*call) else {
        panic!("expected a call");
    };
    let argument = args.iter().next().copied().unwrap();
    assert_eq!(db.type_of(argument).unwrap(), Some(Type::Type));
    assert_eq!(
        db.function_signature(g).unwrap().unwrap().return_type(),
        &Type::I32
    );
}

#[test]
fn a_site_whose_value_is_not_a_type_is_e0007() {
    let analyzed = Analyzed::parse(
        "types.bs",
        "function num() ~> I32 { 1 }\n\
         function answer() ~> I32 { 42 }\n\
         function id(f: num()) ~> I32 { f }\n\
         function h() ~> id(answer) { 0 }\n\
         function main() ~> I32 { id(1) }\n",
    );
    // The site is not evaluated; the type positions have the error type, so the uses of `id`
    // and `f` cause nothing else.
    assert_eq!(analyzed.codes(), ["E0007", "E0007"]);
    let diagnostics = analyzed.db.diagnostics().unwrap();
    assert_eq!(
        diagnostics[0].message(),
        "expected a type, found a value of type `I32`"
    );
    assert_eq!(analyzed.labels(&diagnostics[0]), ((3, 16), Vec::new()));
    assert_eq!(
        diagnostics[0].primary_label().unwrap().message(),
        Some("evaluated at compile time here")
    );
    // A call of `id` with a function where a type is expected: the call's value is `I32`.
    assert_eq!(
        diagnostics[1].message(),
        "expected a type, found a value of type `I32`"
    );
    assert_eq!(unit_names(&analyzed), Vec::<String>::new());
    let id = analyzed.function("id");
    let [param, _] = header(&analyzed, id)[..] else {
        panic!("expected two type positions");
    };
    assert_eq!(
        analyzed.db.comptime_value(EvaluationSite::Type(param)),
        Ok(Some(Err(EvaluationFailure::NotPerformed)))
    );
    insta::assert_snapshot!(analyzed.rendered());
}

#[test]
fn a_function_argument_where_a_type_is_expected() {
    let analyzed = Analyzed::parse(
        "types.bs",
        "function fun() ~> I32 { 0 }\n\
         function choose(T: Type) ~> I32 { 0 }\n\
         function h(x: choose(fun)) ~> I32 { 0 }\n\
         function main() ~> I32 { 0 }\n",
    );
    // The argument is a function where a type is expected (`E0012`), and the site's value is
    // `I32` (`E0007`).
    assert_eq!(analyzed.codes(), ["E0007", "E0012"]);
}

#[test]
fn unknown_names_in_type_positions() {
    let analyzed = Analyzed::parse(
        "types.bs",
        "function f(x: Nope()) ~> I32 { x }\n\
         function g(x: Nope) ~> I32 { x }\n\
         function e(T: Type) ~> Pick(T) { 0 }\n\
         function Pick(T: Type) ~> Type { T }\n\
         function main() ~> I32 { f(1); g(2) }\n",
    );
    // An unknown callee is an unresolved name (`E0005`), a bare unknown name an unknown type
    // (`E0006`), and a parameter is not visible in its own header (`E0005`). Each type position
    // has the error type, so nothing else follows.
    assert_eq!(
        analyzed.codes(),
        ["E0005", "E0006", "E0005"],
        "{}",
        analyzed.rendered()
    );
    insta::assert_snapshot!(analyzed.rendered());
}

#[test]
fn a_failing_site_reports_at_the_site_without_cascade() {
    let analyzed = Analyzed::parse(
        "types.bs",
        "function Loop() ~> Type { Loop() }\n\
         function f(x: Loop()) ~> I32 { x }\n\
         function main() ~> I32 { f(1) }\n",
    );
    // The call depth is exceeded at the site; the parameter of `f` has the error type, and
    // neither `f` nor its caller report anything else.
    let diagnostic = analyzed.single();
    assert_eq!(diagnostic.code().unwrap().as_str(), "E0043");
    assert_eq!(analyzed.labels(diagnostic).0, (2, 15));
    assert_eq!(
        diagnostic.primary_label().unwrap().message(),
        Some("evaluated at compile time here")
    );
    let f = analyzed.function("f");
    assert_eq!(
        analyzed.db.function_signature(f).unwrap().unwrap().params(),
        [Type::Error]
    );
    assert_eq!(analyzed.db.bir().unwrap(), CheckedBir::HasErrors);
    insta::assert_snapshot!(analyzed.rendered());
}

#[test]
fn a_cycle_through_a_header_site_is_e0041() {
    let analyzed = Analyzed::parse(
        "types.bs",
        "function Pick() ~> Type { f(1); I32 }\n\
         function f(x: Pick()) ~> I32 { 0 }\n\
         function main() ~> I32 { 0 }\n",
    );
    let diagnostic = analyzed.single();
    assert_eq!(diagnostic.code().unwrap().as_str(), "E0041");
    assert_eq!(
        analyzed.labels(diagnostic),
        (
            (2, 15),
            vec![((1, 27), "needs the signature of `f`".to_owned())]
        )
    );
    assert_eq!(
        diagnostic.primary_label().unwrap().message(),
        Some("needs the checked body of `Pick`")
    );
    assert_eq!(diagnostic.notes(), ["cycle: type@2:15 → Pick → type@2:15"]);
    insta::assert_snapshot!(analyzed.rendered());
}

#[test]
fn a_header_site_that_calls_its_own_function_is_a_cycle() {
    let analyzed = Analyzed::parse(
        "types.bs",
        "function Same(T: Type) ~> Type { T }\n\
         function Make(x: I32) ~> Type { I32 }\n\
         function f() ~> Make(f()) { 0 }\n\
         function main() ~> I32 { 0 }\n",
    );
    let diagnostic = analyzed.single();
    assert_eq!(diagnostic.code().unwrap().as_str(), "E0041");
    assert_eq!(diagnostic.notes(), ["cycle: type@3:17 → type@3:17"]);
    insta::assert_snapshot!(analyzed.rendered());
}

#[test]
fn a_return_type_that_calls_its_own_function_is_a_cycle() {
    // Regression test for #354: the call `Make()` has the error type while the return type of
    // `Make` is in progress, which was taken for an error of the site, so the cycle was not
    // reported and the build failed with `E0034`.
    let analyzed = Analyzed::parse(
        "types.bs",
        "function Make() ~> Make() { I32 }\n\
         function main() ~> I32 { 0 }\n",
    );
    let diagnostic = analyzed.single();
    assert_eq!(diagnostic.code().unwrap().as_str(), "E0041");
    assert_eq!(analyzed.labels(diagnostic), ((1, 20), Vec::new()));
    assert_eq!(
        diagnostic.primary_label().unwrap().message(),
        Some("needs the signature of `Make`")
    );
    assert_eq!(diagnostic.notes(), ["cycle: type@1:20 → type@1:20"]);
    let [site] = header(&analyzed, analyzed.function("Make"))[..] else {
        panic!("expected one type position");
    };
    assert_eq!(
        analyzed.db.comptime_value(EvaluationSite::Type(site)),
        Ok(Some(Err(EvaluationFailure::Failed)))
    );
    assert_eq!(analyzed.db.bir().unwrap(), CheckedBir::HasErrors);
    insta::assert_snapshot!(analyzed.rendered());
}

#[test]
fn a_parameter_type_that_calls_its_own_function_is_a_cycle() {
    // #354: the parameter's site needs the signature of its own function, whose other header
    // site has no call.
    let analyzed = Analyzed::parse(
        "types.bs",
        "function F(x: F(1)) ~> Type { I32 }\n\
         function G(x: I32) ~> G(0) { I32 }\n\
         function main() ~> I32 { 0 }\n",
    );
    assert_eq!(analyzed.codes(), ["E0041", "E0041"]);
    let notes: Vec<&[String]> = analyzed
        .db
        .diagnostics()
        .unwrap()
        .iter()
        .map(backseat_diagnostics::Diagnostic::notes)
        .collect();
    assert_eq!(
        notes,
        [
            ["cycle: type@1:15 → type@1:15".to_owned()],
            ["cycle: type@2:23 → type@2:23".to_owned()]
        ]
    );
    assert_eq!(analyzed.db.bir().unwrap(), CheckedBir::HasErrors);
}

#[test]
fn return_types_that_call_each_others_functions_are_one_cycle() {
    // #354: each site's call has the error type while the other site is in progress.
    let analyzed = Analyzed::parse(
        "types.bs",
        "function A() ~> B() { I32 }\n\
         function B() ~> A() { I32 }\n\
         function main() ~> I32 { 0 }\n",
    );
    let diagnostic = analyzed.single();
    assert_eq!(diagnostic.code().unwrap().as_str(), "E0041");
    assert_eq!(
        analyzed.labels(diagnostic),
        (
            (1, 17),
            vec![((2, 17), "needs the signature of `A`".to_owned())]
        )
    );
    assert_eq!(
        diagnostic.primary_label().unwrap().message(),
        Some("needs the signature of `B`")
    );
    assert_eq!(
        diagnostic.notes(),
        ["cycle: type@1:17 → type@2:17 → type@1:17"]
    );
    assert_eq!(analyzed.db.bir().unwrap(), CheckedBir::HasErrors);
    insta::assert_snapshot!(analyzed.rendered());
}

#[test]
fn a_cycle_through_an_extern_header_site_names_the_extern_function() {
    let analyzed = Analyzed::parse(
        "types.bs",
        "unsafe extern function g(x: Make()) ~> I32;\n\
         function Make() ~> Type { unsafe { g(1) }; I32 }\n\
         function main() ~> I32 { 0 }\n",
    );
    let diagnostic = analyzed.single();
    assert_eq!(diagnostic.code().unwrap().as_str(), "E0041");
    assert_eq!(
        analyzed.labels(diagnostic),
        (
            (1, 29),
            vec![((2, 36), "needs the signature of `g`".to_owned())]
        )
    );
    assert_eq!(diagnostic.notes(), ["cycle: type@1:29 → Make → type@1:29"]);
}

#[test]
fn a_site_with_its_own_error_on_a_cycle_reports_only_that_error() {
    // #354: a reported error of the site itself takes precedence over the cycle, as for a site
    // whose unit is built.
    let analyzed = Analyzed::parse(
        "types.bs",
        "function Make() ~> Make(1) { I32 }\n\
         function main() ~> I32 { 0 }\n",
    );
    assert_eq!(analyzed.codes(), ["E0010"]);
}

#[test]
fn a_cycle_closed_twice_is_reported_once_as_detected() {
    // Building `A` needs the signatures of `f` and `k`. The first closes the cycle through the
    // site of `f`; the second closes it again through the site of `k` and `B`. Both sites fail
    // with the cycle, which is reported once, as it was detected first, without the labels of
    // the second path (#332).
    let analyzed = Analyzed::parse(
        "types.bs",
        "function A() ~> Type { f(1); k(1); I32 }\n\
         function f(x: A()) ~> I32 { 0 }\n\
         function k(y: B()) ~> I32 { 0 }\n\
         function B() ~> Type { f(1); I32 }\n\
         function main() ~> I32 { 0 }\n",
    );
    let diagnostic = analyzed.single();
    assert_eq!(diagnostic.code().unwrap().as_str(), "E0041");
    assert_eq!(diagnostic.notes(), ["cycle: type@2:15 → A → type@2:15"]);
    assert_eq!(
        analyzed.labels(diagnostic),
        (
            (2, 15),
            vec![((1, 24), "needs the signature of `f`".to_owned())]
        )
    );
    for function in ["f", "k"] {
        let [param, _] = header(&analyzed, analyzed.function(function))[..] else {
            panic!("expected two type positions");
        };
        assert_eq!(
            analyzed.db.comptime_value(EvaluationSite::Type(param)),
            Ok(Some(Err(EvaluationFailure::Failed))),
            "{function}"
        );
    }
}

#[test]
fn header_sites_nest_under_the_nesting_limit() {
    // The site of `f` calls `Pick`, whose body evaluates a site that calls `g`, whose header
    // site calls `Inner`: with `h`, which is not compile-time-only, its `comptime let` is a site
    // of its own, one more level, and the program is `E0044` with a nesting limit of 1.
    let nested = "function Inner() ~> Type { I32 }\n\
                  function g(x: Inner()) ~> I32 { x }\n\
                  function h() ~> I32 { comptime let y = g(1); comptime y }\n\
                  function Pick() ~> Type { h(); I32 }\n\
                  function f(x: Pick()) ~> I32 { x }\n\
                  function main() ~> I32 { f(1) }\n";
    // Before #337, the `comptime let` directly in `Pick` was such a site too. `Pick` is
    // compile-time-only, so its `comptime let` is now evaluated per call, as part of the site of
    // `f`, and is no level of its own (decision 0022-factories-and-identity, §1); the header site
    // of `g` is evaluated at the root, so the program is valid with the same limit.
    let per_call = "function Inner() ~> Type { I32 }\n\
                    function g(x: Inner()) ~> I32 { x }\n\
                    function Pick() ~> Type { comptime let y = g(1); I32 }\n\
                    function f(x: Pick()) ~> I32 { x }\n\
                    function main() ~> I32 { f(1) }\n";
    let limited = |text: &str| {
        let mut analyzed = Analyzed::parse("types.bs", text);
        analyzed.db.set_execution_policy(ExecutionPolicy {
            max_evaluation_nesting: 1,
            ..ExecutionPolicy::default()
        });
        analyzed
    };
    for text in [nested, per_call] {
        Analyzed::parse("types.bs", text).assert_builds();
    }
    let analyzed = limited(nested);
    assert_eq!(analyzed.codes(), ["E0044"], "{}", analyzed.rendered());
    insta::assert_snapshot!(analyzed.rendered());
    let analyzed = limited(per_call);
    assert_eq!(
        analyzed.codes(),
        Vec::<&str>::new(),
        "{}",
        analyzed.rendered()
    );
}

#[test]
fn type_in_an_extern_signature_is_e0053() {
    let analyzed = Analyzed::parse(
        "types.bs",
        "unsafe extern function e(T: Type) ~> I32;\n\
         function Kind() ~> Type { Type }\n\
         function Num() ~> Type { I32 }\n\
         unsafe extern function k() ~> Kind();\n\
         unsafe extern function n(x: Num()) ~> Num();\n\
         function main() ~> I32 { 0 }\n",
    );
    assert_eq!(analyzed.codes(), ["E0053", "E0053"]);
    for diagnostic in analyzed.db.diagnostics().unwrap() {
        assert_eq!(
            diagnostic.message(),
            "type `Type` cannot be used in an extern function"
        );
        assert_eq!(diagnostic.notes(), ["types exist only at compile time"]);
    }
    // A site whose value is `I32` has a C counterpart.
    let n = analyzed.db.lookup("n").unwrap();
    let Some(Definition::ExternFunction(_)) = n else {
        panic!("expected an extern function");
    };
    // The header sites of extern declarations are units like those of functions.
    assert_eq!(
        unit_names(&analyzed),
        ["type@4:31", "type@5:29", "type@5:39"]
    );
    insta::assert_snapshot!(analyzed.rendered());
}

#[test]
fn anonymous_classes_create_types() {
    // Before #332, `check` accepted such functions and `build` failed with the internal error
    // `E0034` (regression test). Until #337, anonymous classes were the interim `E0023`; now a
    // class expression as a parameter type creates a class, a class value (`E0058`), one in a
    // function that is not called creates nothing, and one as a field type creates the field's
    // type.
    let analyzed = Analyzed::parse(
        "types.bs",
        "function g(x: class { }) ~> I32 { 0 }\n\
         function h() ~> I32 { class { }; 0 }\n\
         class Outer { inner: class { x: I32; }; }\n\
         function main() ~> I32 { g(2) }\n",
    );
    assert_eq!(analyzed.codes(), ["E0058"], "{}", analyzed.rendered());
    assert_eq!(analyzed.db.bir().unwrap(), CheckedBir::HasErrors);
}

#[test]
fn a_site_with_a_syntax_error_is_not_performed() {
    // The parser reports only the first problem of a type position, so a site with a syntax
    // error is not evaluated and causes nothing else; a site without one in the same file is.
    let analyzed = Analyzed::parse_allowing_syntax_errors(
        "types.bs",
        "function Wrap(T: Type) ~> Type { T }
         function f(x: Wrap(I32)) ~> I32 { x }
         function g(x: Wrap(I32 I32)) ~> I32 { x }
         function main() ~> I32 { f(1) }
",
    );
    assert_eq!(analyzed.codes(), ["E0021"]);
    let [f_param, _] = header(&analyzed, analyzed.function("f"))[..] else {
        panic!("expected two type positions");
    };
    let [g_param, _] = header(&analyzed, analyzed.function("g"))[..] else {
        panic!("expected two type positions");
    };
    let i32 = handle(
        analyzed
            .db
            .comptime_value(EvaluationSite::Type(f_param))
            .unwrap(),
    );
    assert_eq!(analyzed.db.type_for_handle(i32), Some(Type::I32));
    assert_eq!(
        analyzed.db.comptime_value(EvaluationSite::Type(g_param)),
        Ok(Some(Err(EvaluationFailure::NotPerformed)))
    );
}

#[test]
fn header_site_e0005_kept_by_a_block_that_a_later_block_fixes() {
    // The first block needs the signature of `f`, whose site calls `Later`, which only the second
    // block injects: the first block is not performed, and its kept `E0005` is reported.
    let analyzed = Analyzed::parse(
        "types.bs",
        "function f(x: Later()) ~> I32 { x }\n\
         comptime { f(1); }\n\
         comptime { inject(`{ function Later() ~> Type { I32 } }`); }\n\
         function main() ~> I32 { 0 }\n",
    );
    let outcomes = analyzed.db.block_outcomes().unwrap();
    assert_eq!(outcomes[0].result(), &BlockResult::NotPerformed);
    assert_eq!(outcomes[1].result(), &BlockResult::Committed);
    let diagnostic = analyzed.single();
    assert_eq!(diagnostic.code().unwrap().as_str(), "E0005");
    assert_eq!(
        analyzed.labels(diagnostic),
        (
            (1, 15),
            vec![
                (
                    (3, 1),
                    "injected by this later compile-time block".to_owned()
                ),
                (
                    (2, 1),
                    "needed when this compile-time block runs".to_owned()
                ),
            ]
        )
    );
    insta::assert_snapshot!(analyzed.rendered());
}

#[test]
fn header_sites_needed_by_a_signature_are_not_nested() {
    // Building `P1` needs the signature of `F2`, whose site runs `P2`, whose build needs the
    // signature of `F3`. These sites are needed to check a body, not evaluated inside the unit
    // that calls `P1`, so each is one level deep whatever order the queries take (#332).
    let text = "function main() ~> I32 { f1(7) }\n\
                function f1(x: P1()) ~> I32 { x }\n\
                function P1() ~> Type { F2(1) }\n\
                function F2(x: P2()) ~> Type { I32 }\n\
                function P2() ~> Type { F3(1) }\n\
                function F3(x: P3()) ~> Type { I32 }\n\
                function P3() ~> Type { I32 }\n";
    let mut analyzed = Analyzed::parse("types.bs", text);
    analyzed.db.set_execution_policy(ExecutionPolicy {
        max_evaluation_nesting: 1,
        ..ExecutionPolicy::default()
    });
    analyzed.assert_builds();
    assert_eq!(
        unit_names(&analyzed),
        ["type@2:16", "type@4:16", "type@6:16"]
    );
    assert_eq!(
        analyzed.db.interpret(analyzed.function("main")).unwrap(),
        Ok(Value::I32(7))
    );
    // Without any nesting, no site can be evaluated.
    analyzed.db.set_execution_policy(ExecutionPolicy {
        max_evaluation_nesting: 0,
        ..ExecutionPolicy::default()
    });
    assert_eq!(analyzed.codes(), ["E0044", "E0044", "E0044"]);
    let notes: Vec<String> = analyzed
        .db
        .diagnostics()
        .unwrap()
        .iter()
        .map(|diagnostic| diagnostic.notes().join(" "))
        .collect();
    assert_eq!(
        notes,
        [
            "nesting: type@2:16 (1 level)",
            "nesting: type@4:16 (1 level)",
            "nesting: type@6:16 (1 level)",
        ]
    );
}

#[test]
fn a_function_involving_type_and_token_sequence_keeps_the_token_sequence_help() {
    let analyzed = Analyzed::parse(
        "types.bs",
        "function make(T: Type) ~> TokenSequence { `{ }` }\n\
         function main() ~> I32 { make(I32); 0 }\n",
    );
    let diagnostic = analyzed.single();
    assert_eq!(diagnostic.code().unwrap().as_str(), "E0048");
    assert_eq!(
        diagnostic.help(),
        [
            "call it from a compile-time block or a `comptime let` initializer, \
          e.g. `comptime let tokens = make(…);`"
        ]
    );
}

#[test]
fn the_type_unit_where_a_unit_value_is_expected_has_a_help() {
    // Owner review of #352: the help that `E0008` used to give for `Unit` as a value.
    let analyzed = Analyzed::parse(
        "types.bs",
        "function f(u: Unit) ~> Unit { u }\n\
         function g() ~> Unit { Unit }\n\
         comptime { f(Unit); f(I32); }\n\
         function main() ~> I32 { 0 }\n",
    );
    let helps: Vec<(&str, Vec<String>)> = analyzed
        .db
        .diagnostics()
        .unwrap()
        .iter()
        .map(|diagnostic| {
            (
                diagnostic.code().unwrap().as_str(),
                diagnostic.help().to_vec(),
            )
        })
        .collect();
    let unit_help = || vec!["the unit value is written `unit`".to_owned()];
    // The tail of `g` and the argument `Unit`; the argument `I32` is another type.
    assert_eq!(
        helps,
        [
            ("E0012", unit_help()),
            ("E0012", unit_help()),
            ("E0012", Vec::new()),
        ]
    );
    insta::assert_snapshot!(analyzed.rendered());
}

#[test]
fn an_anonymous_class_with_a_syntax_error_is_reported_by_it() {
    // Regression test: no diagnostic about the class came on top of its syntax error (owner
    // review of #352).
    let analyzed = Analyzed::parse_allowing_syntax_errors(
        "types.bs",
        "function main() ~> I32 { comptime let A = class { comptime { } }; 0 }\n\
         function f(x: class { a: I32;\n",
    );
    let diagnostics = analyzed.db.diagnostics().unwrap();
    let reported: Vec<(&str, &str)> = diagnostics
        .iter()
        .map(|diagnostic| (diagnostic.code().unwrap().as_str(), diagnostic.message()))
        .collect();
    assert_eq!(
        reported,
        [
            (
                "E0023",
                "compile-time blocks in anonymous classes are not supported yet"
            ),
            ("E0022", "unclosed `{`"),
        ],
        "{}",
        analyzed.rendered()
    );
}

#[test]
fn the_type_position_help_is_only_for_functions_that_return_a_type() {
    // Owner clarification on #352: a function that only takes types is called inside
    // `comptime`; one that returns a type also in a type position.
    let analyzed = Analyzed::parse(
        "types.bs",
        "function Wrap(T: Type) ~> Type { T }\n\
         function size(T: Type) ~> I32 { 4 }\n\
         function main() ~> I32 { Wrap(I32); size(I32) }\n",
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
            vec!["call it in a type position, e.g. `x: Wrap(…)`, or inside `comptime`".to_owned()],
            vec!["call it inside `comptime`".to_owned()],
        ]
    );
}
