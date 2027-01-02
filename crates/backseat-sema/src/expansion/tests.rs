//! Tests of expansion, also with `core`'s operators, whose transformers
//! reach `core`'s private arithmetic intrinsics through bound names
//! (decision 0035, §3): the negative splice (decision 0035, §12), the
//! labels of `core`'s expansions and `E0034` for a syntax error in the
//! output of a transformer of `core` (decision 0034, §11), with test
//! declarations added to `core` where the real one cannot fail.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::rc::Rc;

use backseat_base::{ModulePath, SourceMap, TextRange};
use backseat_diagnostics::{ColorMode, Renderer};

use super::*;
use crate::tracking::Computed;
use crate::{Capability, Environment, ExecutionPolicy, Project, Value};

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
        Self::with_core(text, format!("{}{extra}", backseat_library::core_text()))
    }

    /// Parses `text` with the text `core` as `core`.
    fn with_core(text: &str, core: String) -> Self {
        let core = core.leak();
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
    let analyzed = Analyzed::new(SPLICE, "").with_n("-3");
    assert_eq!(analyzed.interpreted("main"), Value::I32(-6));
    let analyzed = Analyzed::new(SPLICE, "").with_n("3");
    assert_eq!(analyzed.interpreted("main"), Value::I32(6));
}

#[test]
fn the_group_is_one_operand_also_below_a_tighter_group() {
    // A module whose `*` binds tighter than prefix `-` still gets `(-3) * 2`,
    // not `-(3 * 2)`; both give -6, so `*` here is a transformer that
    // keeps its right operand when its left one is a negative number in
    // parentheses: `$(n) * 2` is `(-3) * 2` = `sub(0 - 3, …)`.
    let core = backseat_library::core_text().replace(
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
    let analyzed = Analyzed::with_core(SPLICE, core).with_n("-3");
    assert_eq!(analyzed.interpreted("main"), Value::I32(-5));
}

#[test]
fn the_smallest_value_is_spliced_as_nested_groups() {
    // `-2147483648` is `((-2147483647) - 1)`; `* 1` keeps it (decision 0035,
    // §12).
    let text = SPLICE.replace("$(n) * 2", "$(n) * 1");
    let analyzed = Analyzed::new(&text, "").with_n("-2147483648");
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
    let analyzed = Analyzed::new(&text, "").with_n("-3");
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
        max_steps: 100_000,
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
            .any(|note| note == "all expansions of this use share one budget of 100000 steps"),
        "{rendered}"
    );
    insta::assert_snapshot!(rendered);
}

/// The written operator uses of the program, in the order of their IDs.
fn written_uses(db: &Database) -> Vec<ExprId> {
    let ast = db.program_now();
    ast.all_exprs()
        .filter(|&id| {
            matches!(ast.expr(id), Some(Expr::Operator { .. }))
                && matches!(ast.provenance(id), Some(Provenance::Source(_)))
        })
        .collect()
}

/// A transformer that keeps its right operand, with the groups it needs.
const KEEP_RIGHT: &str = "precedence Joining;

infix operator <> (Joining, left) = join;

function join(lhs: TokenSequence, rhs: TokenSequence) ~> TokenSequence {
    rhs
}
";

#[test]
fn an_expansion_is_reused_while_valid() {
    // Decision 0034, §8; decision 0027, §12: `value`'s use expands when the first block
    // builds it; the injection of the unrelated `other` does not discard it, so the second
    // block reuses it.
    let text = format!(
        "{KEEP_RIGHT}
function value() ~> I32 {{
    1 <> 2
}}

comptime {{
    value();
    inject(`{{ function other() ~> I32 {{ 3 }} }}`);
}}

comptime {{
    value();
}}

function main() ~> I32 {{
    value()
}}
"
    );
    let analyzed = Analyzed::new(&text, "");
    assert_eq!(analyzed.interpreted("main"), Value::I32(2));
    let [use_] = written_uses(&analyzed.db)[..] else {
        panic!("expected one use");
    };
    let counters = analyzed.db.tracker().counters();
    assert_eq!(counters.computations(Computed::Expansion(use_)), 1);
    assert_eq!(counters.discards(Computed::Expansion(use_)), 0);
}

#[test]
fn an_event_that_changes_what_a_run_read_discards_the_expansion() {
    // Decision 0034, §8: the run of `count`'s use reads the fields of `Point` so far; the
    // injection of `y` changes them, so the second block expands the use again and sees two
    // fields, while the first saw one.
    let text = "precedence Joining;

infix operator <> (Joining, left) = fields;

function fields(lhs: TokenSequence, rhs: TokenSequence) ~> TokenSequence {
    `{ $(field_count(Point)) }`
}

class Point {
    x: I32;

    function count() ~> I32 {
        1 <> 2
    }

    comptime {
        inject(`{ function first() ~> I32 { $(Self::count()) } }`);
        inject(`{ y: I32; }`);
    }

    comptime {
        inject(`{ function second() ~> I32 { $(Self::count()) } }`);
    }
}

function main() ~> I32 {
    0
}
";
    let analyzed = Analyzed::new(text, "");
    assert_eq!(analyzed.rendered(), "");
    let static_value = |name: &str| {
        let Some(Definition::Class(point)) = analyzed.db.lookup("Point").unwrap() else {
            panic!("expected the class");
        };
        let function = analyzed
            .db
            .program()
            .unwrap()
            .class(point)
            .unwrap()
            .members()
            .iter()
            .find_map(|member| match member {
                backseat_ast::MemberId::Function(function)
                    if analyzed
                        .db
                        .program()
                        .unwrap()
                        .function(*function)
                        .and_then(|function| function.name())
                        .is_some_and(|ident| ident.text() == name) =>
                {
                    Some(*function)
                }
                backseat_ast::MemberId::Function(_)
                | backseat_ast::MemberId::Field(_)
                | backseat_ast::MemberId::ComptimeBlock(_) => None,
            })
            .unwrap();
        analyzed.db.interpret(function).unwrap().unwrap()
    };
    assert_eq!(static_value("first"), Value::I32(1));
    assert_eq!(static_value("second"), Value::I32(2));
    let [use_] = written_uses(&analyzed.db)[..] else {
        panic!("expected one use");
    };
    let counters = analyzed.db.tracker().counters();
    assert_eq!(counters.computations(Computed::Expansion(use_)), 2);
    assert_eq!(counters.discards(Computed::Expansion(use_)), 1);
}

#[test]
fn the_record_of_an_expansion_holds_the_keys_of_its_bound_names() {
    // Decision 0034, §8; decision 0035, §10: `join`'s output binds `#combine`, a lookup of
    // `join`'s body, so the expansion, computed while the module is constructed, depends on
    // the name `combine` of the module.
    let text = "precedence Joining;

infix operator <> (Joining, left) = join;

function join(lhs: TokenSequence, rhs: TokenSequence) ~> TokenSequence {
    `{ #combine($(lhs), $(rhs)) }`
}

function combine(lhs: I32, rhs: I32) ~> I32 {
    rhs
}

function value() ~> I32 {
    1 <> 2
}

comptime {
    value();
}

function main() ~> I32 {
    value()
}
";
    let analyzed = Analyzed::new(text, "");
    assert_eq!(analyzed.interpreted("main"), Value::I32(2));
    let [use_] = written_uses(&analyzed.db)[..] else {
        panic!("expected one use");
    };
    let db = &analyzed.db;
    let entry = db.expansions().memo.peek(db.tracker(), &use_).unwrap();
    let module = db.program_now().modules().next().unwrap();
    assert!(
        entry
            .record()
            .has(&crate::tracking::Key::Name(module, "combine".into())),
        "{:?}",
        entry.record().keys().collect::<Vec<_>>()
    );
}

#[test]
fn a_canceled_run_memoizes_nothing() {
    // Decision 0034, §5: a run canceled when the host serves `pick` stops the analysis and
    // memoizes no expansion; the next analysis expands the use again.
    let text = "precedence Joining;

infix operator <> (Joining, left) = join;

function pick(tokens: TokenSequence) ~> TokenSequence {
    tokens
}

function join(lhs: TokenSequence, rhs: TokenSequence) ~> TokenSequence {
    pick(rhs)
}

function main() ~> I32 {
    1 <> 2
}
";
    let analyzed = Analyzed::new(text, "");
    let db = &analyzed.db;
    let Some(Definition::Function(pick)) = db.lookup_now("pick") else {
        panic!("expected `pick`");
    };
    db.cancel_at(crate::evaluation::CancelPoint::Host(pick));
    assert_eq!(db.diagnostics().map(|_| ()), Err(crate::Canceled));
    assert_eq!(db.expansions().memo_len(), 0);
    db.execution_policy().cancellation.reset();
    assert_eq!(analyzed.interpreted("main"), Value::I32(2));
    assert_eq!(db.expansions().memo_len(), 1);
}

#[test]
fn a_run_reads_no_variable_even_when_the_policy_grants_it() {
    // Decision 0034, §5: transformers are granted nothing, whatever the policy grants.
    let text = "precedence Joining;

infix operator <> (Joining, left) = join;

function join(lhs: TokenSequence, rhs: TokenSequence) ~> TokenSequence {
    read_env(`{ N }`);
    rhs
}

function main() ~> I32 {
    1 <> 2
}
";
    let analyzed = Analyzed::new(text, "").with_n("3");
    let diagnostics = analyzed.db.diagnostics().unwrap();
    let [diagnostic] = diagnostics else {
        panic!("expected one diagnostic:\n{}", analyzed.rendered());
    };
    assert_eq!(
        diagnostic
            .code()
            .map(backseat_diagnostics::DiagnosticCode::as_str),
        Some("E0045")
    );
    assert_eq!(diagnostic.notes(), ["transformers are granted nothing"]);
    assert_eq!(diagnostic.help(), Vec::<String>::new());
}

#[test]
fn a_run_during_another_evaluation_is_one_level_of_nesting() {
    // Decision 0034, §5: `value`'s body is checked when the block's run calls it, so the run
    // of its use nests one level below the block; with a limit of one level it is `E0044`
    // (an evaluation nested too deeply), the chain naming the run.
    let text = format!(
        "{KEEP_RIGHT}
function value() ~> I32 {{
    1 <> 2
}}

comptime {{
    value();
}}

function main() ~> I32 {{
    0
}}
"
    );
    let mut analyzed = Analyzed::new(&text, "");
    analyzed.db.set_execution_policy(ExecutionPolicy {
        max_evaluation_nesting: 1,
        ..ExecutionPolicy::default()
    });
    let rendered = analyzed.rendered();
    assert!(rendered.contains("[E0044]"), "{rendered}");
    insta::assert_snapshot!(rendered);
}

#[test]
fn a_chain_of_255_operators_parses_and_expands() {
    // Decision 0034, §3, §6: each level passes the rest of the chain as one invisible group,
    // which counts as one parser level and whose contents start a fresh count, so a written
    // chain of 255 uses expands in 255 levels, below the depth limit, and the output of each
    // level parses.
    let chain = (1..=256)
        .map(|value| value.to_string())
        .collect::<Vec<_>>()
        .join(" <> ");
    let text = format!(
        "precedence Joining;

infix operator <> (Joining, left) = keep_left;

function keep_left(lhs: TokenSequence, rhs: TokenSequence) ~> TokenSequence {{
    lhs
}}

function main() ~> I32 {{
    {chain}
}}
"
    );
    let analyzed = Analyzed::new(&text, "");
    assert_eq!(analyzed.interpreted("main"), Value::I32(1));
    assert_eq!(written_uses(&analyzed.db).len(), 255);
}

/// The decision's `twice` (decision 0034, §6): the output holds one use whose operands double
/// at each level, so the runs stay few while the output grows.
const TWICE: &str = "precedence Joining;

infix operator <> (Joining, left) = twice;

function twice(lhs: TokenSequence, rhs: TokenSequence) ~> TokenSequence {
    `{ ($(lhs) <> $(rhs)) <> ($(lhs) <> $(rhs)) }`
}

function main() ~> I32 {
    1 <> 2
}
";

#[test]
fn an_output_that_doubles_its_operands_exhausts_the_shared_budget_with_its_tokens() {
    // Decision 0034, §6 (amended): each token of a run's output is charged to the shared
    // budget, so an output that doubles in size ends with `E0042` (the step budget exceeded)
    // instead of growing until memory runs out.
    let mut analyzed = Analyzed::new(TWICE, "");
    analyzed.db.set_execution_policy(ExecutionPolicy {
        max_steps: 100_000,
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
    insta::assert_snapshot!(rendered);
}

#[test]
fn the_tokens_of_an_output_are_charged_without_whitespace() {
    // Decision 0034, §6 (amended): every token of the output but whitespace and comments costs
    // 100 steps; an output that costs more than what remains uses the rest up and fails.
    let output = Sequence {
        tokens: ["(", " ", "x", ")"]
            .iter()
            .map(|text| {
                let kind = if *text == " " {
                    SyntaxKind::Whitespace
                } else if *text == "x" {
                    SyntaxKind::Ident
                } else if *text == "(" {
                    SyntaxKind::LParen
                } else {
                    SyntaxKind::RParen
                };
                SequenceToken::new(kind, *text, TokenOrigin::without_span())
            })
            .collect::<Vec<_>>()
            .into(),
        end: None,
    };
    assert_eq!(output_cost(&output), 3 * STEPS_PER_OUTPUT_TOKEN);
    let mut tree = Tree {
        steps: 300,
        diagnostics: Vec::new(),
    };
    assert!(charge_output(&mut tree, &output));
    assert_eq!(tree.steps, 0);
    let mut tree = Tree {
        steps: 299,
        diagnostics: Vec::new(),
    };
    assert!(!charge_output(&mut tree, &output));
    assert_eq!(tree.steps, 0);
}

#[test]
fn a_syntax_error_in_the_output_of_a_core_transformer_is_an_internal_compiler_error() {
    // Decision 0034, §11 (owner D23): operands are grouped, so a syntax error in the output of
    // one of `core`'s transformers can only come from `core`: `E0034` (an internal compiler
    // error), not the `E0021` (an unexpected token) that another module's transformer gets.
    let broken = "
/// Broken.
export infix operator <+> (Additive, left) = broken;

/// Broken.
function broken(lhs: TokenSequence, rhs: TokenSequence) ~> TokenSequence {
    `{ $(lhs) + }`
}
";
    let analyzed = Analyzed::new("function main() ~> I32 {\n    1 <+> 2\n}\n", broken);
    let diagnostics = analyzed.db.diagnostics().unwrap();
    let codes: Vec<_> = diagnostics
        .iter()
        .map(|diagnostic| {
            diagnostic
                .code()
                .map(backseat_diagnostics::DiagnosticCode::as_str)
        })
        .collect();
    assert_eq!(codes, [Some("E0034")], "{}", analyzed.rendered());
    // Its labels move to the use as written, like every label in `core`'s literal (decision
    // 0034, §11): the primary label on the use, "expanded from this use" on the operator and
    // "operator declared here" in `core`; nothing points into `core`'s literal.
    let [diagnostic] = diagnostics else {
        panic!("expected one diagnostic:\n{}", analyzed.rendered());
    };
    let label = diagnostic.primary_label().unwrap();
    assert_eq!(analyzed.sources.resolve(label.span()).unwrap(), "1 <+> 2");
    assert_eq!(
        label.message(),
        Some("in the expansion of this use of `<+>`")
    );
    let secondary: Vec<(&str, &str)> = diagnostic
        .secondary_labels()
        .iter()
        .map(|label| {
            (
                analyzed.sources.resolve(label.span()).unwrap(),
                label.message(),
            )
        })
        .collect();
    assert_eq!(
        secondary,
        [
            ("<+>", "expanded from this use of `<+>`"),
            ("<+>", "operator declared here"),
        ]
    );
    insta::assert_snapshot!(analyzed.rendered());
}

#[test]
fn a_label_in_the_literal_of_a_core_transformer_moves_to_the_use() {
    // Decision 0034, §11 (owner D22): a label that would point into `core`'s literal labels
    // the use as written instead; "operator declared here" still points into `core`.
    let wrong = "
/// Wrong.
export infix operator <*> (Additive, left) = wrong;

/// Wrong.
function wrong(lhs: TokenSequence, rhs: TokenSequence) ~> TokenSequence {
    `{ unit }`
}
";
    let analyzed = Analyzed::new("function main() ~> I32 {\n    1 <*> 2\n}\n", wrong);
    let diagnostics = analyzed.db.diagnostics().unwrap();
    let [diagnostic] = diagnostics else {
        panic!("expected one diagnostic:\n{}", analyzed.rendered());
    };
    assert_eq!(
        diagnostic.message(),
        "mismatched types: expected `I32`, found `Unit`"
    );
    let primary = diagnostic.primary_label().unwrap().span();
    assert_eq!(analyzed.sources.resolve(primary).unwrap(), "1 <*> 2");
    insta::assert_snapshot!(analyzed.rendered());
}

#[test]
fn the_written_operand_of_a_prefix_minus_gets_the_help_for_the_smallest_value() {
    // Decision 0032, §16, §21: `-2147483648` is the prefix `-` applied to `2147483648`, `E0009`
    // (an integer literal out of range) on the literal, with the help; the literal alone, an
    // operand of an infix `-` and a parenthesized operand get no help.
    let help = |body: &str| {
        let analyzed = Analyzed::new(&format!("function main() ~> I32 {{\n    {body}\n}}\n"), "");
        let diagnostics = analyzed.db.diagnostics().unwrap();
        let [diagnostic] = diagnostics else {
            panic!("expected one diagnostic:\n{}", analyzed.rendered());
        };
        assert_eq!(
            diagnostic.message(),
            "integer literal `2147483648` is out of range for `I32`",
            "{body}"
        );
        let primary = diagnostic.primary_label().unwrap().span();
        assert_eq!(analyzed.sources.resolve(primary).unwrap(), "2147483648");
        diagnostic.help().to_vec()
    };
    let smallest = ["the smallest `I32` is written `-2147483647 - 1`".to_owned()];
    assert_eq!(help("-2147483648"), smallest);
    assert_eq!(help("1 + -2147483648 * 2"), smallest);
    assert_eq!(help("2147483648"), Vec::<String>::new());
    assert_eq!(help("1 - 2147483648"), Vec::<String>::new());
    assert_eq!(help("-(2147483648)"), Vec::<String>::new());
}

#[test]
fn a_wrong_operand_of_cores_arithmetic_names_the_operator_not_the_intrinsic() {
    // Decision 0034, §11: the note of `E0012` (mismatched types) on an argument of an intrinsic
    // that `core`'s literal calls names the operator of the use, since the user can neither see
    // nor call the intrinsic; a call of an intrinsic written in the program keeps its name.
    let notes = |body: &str| {
        let analyzed = Analyzed::new(&format!("function main() ~> I32 {{\n    {body}\n}}\n"), "");
        let diagnostics = analyzed.db.diagnostics().unwrap();
        let [diagnostic] = diagnostics else {
            panic!("expected one diagnostic:\n{}", analyzed.rendered());
        };
        assert_eq!(
            diagnostic.message(),
            "mismatched types: expected `I32`, found `Unit`",
            "{body}"
        );
        diagnostic.notes().to_vec()
    };
    assert_eq!(notes("unit + 1"), ["the operands of `+` have type `I32`"]);
    assert_eq!(notes("2 * unit"), ["the operands of `*` have type `I32`"]);
    assert_eq!(notes("1 - unit"), ["the operands of `-` have type `I32`"]);
    assert_eq!(notes("-unit"), ["the operand of `-` has type `I32`"]);
}

#[test]
fn a_label_is_traced_by_its_tag_and_a_span_without_one_to_the_first_written_use() {
    // Regression test for #534: both uses of `<->` expand to `unit` at the same span of the
    // literal. The tag of each label's span names its own use; a span without a tag (or with a
    // tag that names no use of the span) is traced to the use written first, whatever the order
    // of the expansions.
    let text = "precedence Joining;

infix operator <-> (Joining, left) = wrong;

function wrong(lhs: TokenSequence, rhs: TokenSequence) ~> TokenSequence {
    `{ unit }`
}

function main() ~> I32 {
    1 <-> 2
}

function other() ~> I32 {
    3 <-> 4
}
";
    let analyzed = Analyzed::new(text, "");
    let db = &analyzed.db;
    let diagnostics = db.diagnostics().unwrap();
    let spans = ExpandedSpans::new(db);
    let written = |use_: ExprId| {
        let span = db.program_now().provenance(use_).unwrap().span().unwrap();
        analyzed.sources.resolve(span).unwrap().to_owned()
    };
    let labels: Vec<Span> = diagnostics
        .iter()
        .map(|diagnostic| diagnostic.primary_label().unwrap().span())
        .collect();
    let mut traced: Vec<String> = labels
        .iter()
        .map(|&span| {
            assert!(span.tag().is_some(), "{span:?}");
            written(spans.use_at(db, span).unwrap())
        })
        .collect();
    traced.sort();
    assert_eq!(traced, ["1 <-> 2", "3 <-> 4"]);
    let untagged = Span::new(labels[1].file(), labels[1].range());
    assert_eq!(untagged, labels[1]);
    assert_eq!(written(spans.use_at(db, untagged).unwrap()), "1 <-> 2");
    assert_eq!(
        written(spans.use_at(db, untagged.with_tag(u32::MAX)).unwrap()),
        "1 <-> 2"
    );
    let main_body = Span::new(labels[1].file(), TextRange::empty(0.into()));
    assert_eq!(spans.use_at(db, main_body), None);
}
