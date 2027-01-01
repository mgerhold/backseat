//! Tests of expansion with a `core` library that declares operators of its
//! own, whose transformers reach `core`'s private arithmetic intrinsics
//! through bound names (decision 0035, §3): the negative splice (decision
//! 0035, §12) and the labels of `core`'s expansions (decision 0034, §11).
//! The operators of the real `core` come with #496.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::rc::Rc;

use backseat_base::{ModulePath, SourceMap};
use backseat_diagnostics::{ColorMode, Renderer};

use super::*;
use crate::{Capability, Environment, ExecutionPolicy, Project, Value};

/// The declarations that the tests add to `core`: the groups and the
/// prefix `-`, infix `-` and `*` with transformers that expand to calls of
/// the intrinsics.
const CORE_OPERATORS: &str = "
export precedence Additive;
export precedence Multiplicative above Additive;
export precedence Negation above Multiplicative;

export prefix operator - (Negation) = negate;
export infix operator - (Additive, left) = subtract;
export infix operator * (Multiplicative, left) = multiply;

function negate(operand: TokenSequence) ~> TokenSequence {
    `{ #neg_i32($(operand)) }`
}

function subtract(lhs: TokenSequence, rhs: TokenSequence) ~> TokenSequence {
    `{ #sub_i32($(lhs), $(rhs)) }`
}

function multiply(lhs: TokenSequence, rhs: TokenSequence) ~> TokenSequence {
    `{ #mul_i32($(lhs), $(rhs)) }`
}
";

/// An environment with fixed variables.
struct Fixed(BTreeMap<String, OsString>);

impl Environment for Fixed {
    fn variable(&self, name: &str) -> Option<OsString> {
        self.0.get(name).cloned()
    }
}

/// A single file with the text `text` whose `core` has `extra` appended,
/// parsed with the operator set that the builder gives it.
struct Analyzed {
    /// The source map with the file and `core`.
    sources: SourceMap,
    /// The database.
    db: Database,
}

impl Analyzed {
    /// Parses `text` with `core` extended by `extra`.
    fn new(text: &str, extra: &str) -> Self {
        let core = format!("{}{extra}", backseat_library::core_text()).leak();
        let mut sources = SourceMap::new();
        let file = sources.add("test.bs", text).unwrap();
        let core_file = sources
            .add(backseat_library::CORE_SOURCE_NAME, &*core)
            .unwrap();
        let structure = backseat_syntax::parse_structure(file, text).unwrap();
        let core_structure = backseat_syntax::parse_structure(core_file, core).unwrap();
        let program = backseat_library::Program::new(
            vec![
                backseat_library::ModuleSource::new(
                    ModulePath::empty(),
                    file,
                    text,
                    structure.source_file(),
                ),
                backseat_library::ModuleSource::new(
                    ModulePath::new([backseat_library::CORE_MODULE]),
                    core_file,
                    core,
                    core_structure.source_file(),
                ),
            ],
            backseat_library::Mode::SingleFile,
        )
        .with_core(1);
        let (environments, builder) = backseat_library::build(&program).into_parts();
        assert_eq!(builder, [], "{text}");
        let parse = backseat_syntax::parse_expression_stage(&structure, &environments[0]);
        let ast = backseat_ast::lower(&parse).unwrap();
        let project = Project::single_file(text, ast, parse.diagnostics().clone())
            .with_core_file(core_file)
            .with_core_text(core);
        Self {
            sources,
            db: Database::from_project(project),
        }
    }

    /// Grants reading `N` with the value `value`.
    fn with_n(mut self, value: &str) -> Self {
        self.db.set_execution_policy(ExecutionPolicy {
            capabilities: [Capability::ReadEnv("N".to_owned())].into(),
            ..ExecutionPolicy::default()
        });
        self.db.set_environment(Rc::new(Fixed(
            [("N".to_owned(), OsString::from(value))].into(),
        )));
        self
    }

    /// The diagnostics rendered without color.
    fn rendered(&self) -> String {
        let mut output = Vec::new();
        Renderer::new(&self.sources, ColorMode::Disabled)
            .render_all(self.db.diagnostics().unwrap(), &mut output)
            .unwrap();
        String::from_utf8(output).unwrap()
    }

    /// The value of interpreting the function `name`.
    fn interpreted(&self, name: &str) -> Value {
        assert_eq!(self.rendered(), "");
        let Some(Definition::Function(function)) = self.db.lookup(name).unwrap() else {
            panic!("`{name}` is not a function");
        };
        self.db.interpret(function).unwrap().unwrap()
    }
}

/// A file whose block injects `f`, which returns `$(n) * 2` for the value
/// `n` of the variable `N`.
const SPLICE: &str = "
function make(n: I32) ~> TokenSequence {
    `{ function f() ~> I32 { $(n) * 2 } }`
}

comptime {
    inject(make(read_env(`{ N }`)));
}

function main() ~> I32 {
    f()
}
";

#[test]
fn a_negative_value_is_spliced_as_a_grouped_prefix_minus() {
    // `$(n) * 2` with `n = -3` is `(-3) * 2` (decision 0035, §12).
    let analyzed = Analyzed::new(SPLICE, CORE_OPERATORS).with_n("-3");
    assert_eq!(analyzed.interpreted("main"), Value::I32(-6));
    let analyzed = Analyzed::new(SPLICE, CORE_OPERATORS).with_n("3");
    assert_eq!(analyzed.interpreted("main"), Value::I32(6));
}

#[test]
fn the_group_is_one_operand_also_below_a_tighter_group() {
    // A module whose `*` binds tighter than prefix `-` still gets `(-3) * 2`,
    // not `-(3 * 2)`; both give -6, so `*` here is a transformer that
    // keeps its right operand when its left one is a negative number in
    // parentheses: `$(n) * 2` is `(-3) * 2` = `sub(0 - 3, …)`.
    let core = CORE_OPERATORS.replace(
        "export precedence Negation above Multiplicative;",
        "export precedence Negation above Additive;\nexport precedence Tight above Negation;",
    );
    let core = core.replace(
        "export infix operator * (Multiplicative, left) = multiply;",
        "export infix operator * (Tight, left) = multiply;",
    );
    // `*` subtracts instead, so the two readings differ:
    // `(-3) - 2` is -5 and `-(3 - 2)` is -1.
    let core = core.replace("#mul_i32", "#sub_i32");
    let analyzed = Analyzed::new(SPLICE, &core).with_n("-3");
    assert_eq!(analyzed.interpreted("main"), Value::I32(-5));
}

#[test]
fn the_smallest_value_is_spliced_as_nested_groups() {
    // `-2147483648` is `((-2147483647) - 1)`; `* 1` keeps it (decision 0035,
    // §12).
    let text = SPLICE.replace("$(n) * 2", "$(n) * 1");
    let analyzed = Analyzed::new(&text, CORE_OPERATORS).with_n("-2147483648");
    assert_eq!(analyzed.interpreted("main"), Value::I32(i32::MIN));
}

#[test]
fn a_negative_value_without_an_active_minus_is_e0024() {
    // Under `prelude = false;` without `import core::operator -;`, the `-`
    // of the splice is not active at the insertion site (decision 0035,
    // §12).
    let text = format!(
        "prelude = false;\nimport core::operator *;\nimport core::I32;\nimport core::TokenSequence;\nimport core::read_env;\nimport core::inject;\n{SPLICE}"
    );
    let analyzed = Analyzed::new(&text, CORE_OPERATORS).with_n("-3");
    let rendered = analyzed.rendered();
    assert!(rendered.contains("[E0024]"), "{rendered}");
    assert!(
        rendered.contains("import it: `import core::operator -;`"),
        "{rendered}"
    );
    insta::assert_snapshot!(rendered);
}

#[test]
fn an_output_that_multiplies_its_uses_exhausts_the_shared_budget() {
    // Decision 0034, §6: all runs of one outermost use share one step budget, and uses expand
    // level by level, so an output with two uses of its own operator, which doubles the runs at
    // each level, ends with `E0042` (the step budget exceeded) long before the depth limit,
    // reported once with the shared-budget note.
    let text = "precedence Joining;

infix operator <> (Joining, left) = twice;

function twice(lhs: TokenSequence, rhs: TokenSequence) ~> TokenSequence {
    `{ pick($(lhs) <> $(rhs), $(lhs) <> $(rhs)) }`
}

function pick(lhs: I32, rhs: I32) ~> I32 {
    lhs
}

function main() ~> I32 {
    1 <> 2
}
";
    let mut analyzed = Analyzed::new(text, "");
    analyzed.db.set_execution_policy(ExecutionPolicy {
        max_steps: 1000,
        ..ExecutionPolicy::default()
    });
    let rendered = analyzed.rendered();
    let diagnostics = analyzed.db.diagnostics().unwrap();
    let [diagnostic] = diagnostics else {
        panic!("expected one diagnostic:\n{rendered}");
    };
    assert_eq!(
        diagnostic
            .code()
            .map(backseat_diagnostics::DiagnosticCode::as_str),
        Some("E0042")
    );
    assert!(
        diagnostic
            .notes()
            .iter()
            .any(|note| note == "all expansions of this use share one budget of 1000 steps"),
        "{rendered}"
    );
    insta::assert_snapshot!(rendered);
}
