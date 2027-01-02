//! Tests of splices `$(…)` in token-sequence literals at the level of the [`Database`]
//! (decision record 0021-reflection, §4–§8): the check of a splice's expression in the context
//! of its literal, the BIR of a literal with splices, the sequences that its evaluations
//! create, what may be spliced (`E0057`), and the origins of spliced tokens in the
//! diagnostics of injected code. Diagnostics whose labels matter are compared as rendered text
//! with reviewed `insta` snapshots in `tests/snapshots/`.
#![cfg(test)]

#[expect(dead_code, reason = "these tests use only some of the shared helpers")]
mod common;

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::ffi::OsString;
use std::rc::Rc;

use backseat_ast::{DeclId, StmtId};
use backseat_base::Span;
use backseat_diagnostics::Diagnostic;
use backseat_ir::TerminatorKind;
use backseat_sema::{
    BlockResult, Capability, Environment, EvaluationFailure, EvaluationSite, ExecutionPolicy,
    SequenceToken, TokenSequenceHandle, Value,
};
use backseat_syntax::SyntaxKind;
use common::Analyzed;

/// A provider that answers like a fixed map and records the names asked for.
#[derive(Default)]
struct Provider {
    /// The variables and their values.
    variables: BTreeMap<String, OsString>,
    /// The names asked for, in call order.
    calls: RefCell<Vec<String>>,
}

impl Environment for Provider {
    fn variable(&self, name: &str) -> Option<OsString> {
        self.calls.borrow_mut().push(name.to_owned());
        self.variables.get(name).cloned()
    }
}

/// A provider with the variables `variables`.
fn provider(variables: &[(&str, &str)]) -> Rc<Provider> {
    Rc::new(Provider {
        variables: variables
            .iter()
            .map(|&(name, value)| (name.to_owned(), OsString::from(value)))
            .collect(),
        ..Provider::default()
    })
}

/// A policy that grants reading the variables `names`.
fn granting(names: &[&str]) -> ExecutionPolicy {
    ExecutionPolicy {
        capabilities: names
            .iter()
            .map(|&name| Capability::ReadEnv(name.to_owned()))
            .collect(),
        ..ExecutionPolicy::default()
    }
}

/// Analyzes `text` with the policy `policy` and the environment `environment`.
fn with(text: &str, policy: ExecutionPolicy, environment: Rc<dyn Environment>) -> Analyzed {
    let mut analyzed = Analyzed::parse("splices.bs", text);
    analyzed.db.set_execution_policy(policy);
    analyzed.db.set_environment(environment);
    analyzed
}

/// Analyzes `text`.
fn analyze(text: &str) -> Analyzed {
    Analyzed::parse("splices.bs", text)
}

/// The statements of the body of the function `name`.
fn statements(analyzed: &Analyzed, name: &str) -> Vec<StmtId> {
    let program = analyzed.db.program().unwrap();
    let function = program.function(analyzed.function(name)).unwrap();
    program
        .block(function.body())
        .unwrap()
        .statements()
        .to_vec()
}

/// The value of the `comptime let` statement `statement`.
fn binding_value(analyzed: &Analyzed, statement: StmtId) -> Value {
    analyzed
        .db
        .comptime_value(EvaluationSite::Binding(statement))
        .unwrap()
        .unwrap()
        .unwrap()
}

/// The handle of the token sequence `value`.
fn handle(value: Value) -> TokenSequenceHandle {
    let Value::TokenSequence(handle) = value else {
        panic!("expected a token sequence, found {value:?}");
    };
    handle
}

/// The tokens of the sequence `handle`.
fn tokens(analyzed: &Analyzed, handle: TokenSequenceHandle) -> Vec<SequenceToken> {
    analyzed.db.token_sequence_tokens(handle).unwrap().unwrap()
}

/// The kinds and texts of the tokens of `tokens` that are not trivia.
fn significant(tokens: &[SequenceToken]) -> Vec<(SyntaxKind, &str)> {
    tokens
        .iter()
        .filter(|token| !token.kind().is_trivia())
        .map(|token| (token.kind(), token.text()))
        .collect()
}

/// The value of interpreting the function `name`.
fn interpreted(analyzed: &Analyzed, name: &str) -> Value {
    analyzed
        .db
        .interpret(analyzed.function(name))
        .unwrap()
        .unwrap()
}

/// The position, the text and the message of the primary label of `diagnostic`.
fn primary(analyzed: &Analyzed, diagnostic: &Diagnostic) -> ((u32, u32), String, String) {
    let label = diagnostic.primary_label().unwrap();
    (
        analyzed.position(label.span()),
        analyzed.text(label.span()).to_owned(),
        label.message().unwrap_or_default().to_owned(),
    )
}

// --- Splicing into injected code -----------------------------------------------------------

/// A block that injects functions with a spliced integer, a spliced sequence and spliced type
/// names (a built-in type and a declared class), called by `main` (decision 0021, §5, §6).
const INJECTED: &str = "\
class Point {
    function base() ~> I32 {
        40
    }
}

function body() ~> TokenSequence {
    `{ Point::base() }`
}

comptime {
    inject(`{
        function answer() ~> $(I32) {
            $(body())
        }

        function two() ~> I32 {
            $(Point)::base();
            $(2)
        }
    }`);
}

function main() ~> I32 {
    answer()
}
";

#[test]
fn a_block_injects_spliced_integers_sequences_and_type_names_that_main_calls() {
    let analyzed = analyze(INJECTED);
    analyzed.assert_builds();
    assert_eq!(interpreted(&analyzed, "main"), Value::I32(40));
    assert_eq!(interpreted(&analyzed, "answer"), Value::I32(40));
    assert_eq!(interpreted(&analyzed, "two"), Value::I32(2));
    // The block evaluates the splices into locals and creates the sequence with the splice
    // terminator, whose values are the operands in order.
    let units = analyzed.db.evaluation_units().unwrap();
    let block = units
        .iter()
        .find(|unit| unit.name().starts_with("comptime@"))
        .unwrap();
    let splices: Vec<String> = block
        .blocks()
        .filter_map(|(_, block)| match &block.terminator.as_ref()?.kind {
            TerminatorKind::Splice { args, .. } => Some(
                args.iter()
                    .map(ToString::to_string)
                    .collect::<Vec<_>>()
                    .join(", "),
            ),
            TerminatorKind::Return
            | TerminatorKind::Call { .. }
            | TerminatorKind::Intrinsic { .. }
            | TerminatorKind::Class { .. }
            | TerminatorKind::PathCall { .. } => None,
        })
        .collect();
    assert_eq!(
        splices,
        ["const type0: Type, copy %3, const type4: Type, const 2: I32"]
    );
}

#[test]
fn the_bir_dump_shows_the_splice_terminator() {
    let analyzed = analyze(INJECTED);
    let units = analyzed.db.evaluation_units().unwrap();
    let block = units
        .iter()
        .find(|unit| unit.name().starts_with("comptime@"))
        .unwrap();
    let dump = block.dump();
    assert!(
        dump.contains(
            // `core`'s five literals come first.
            "%2 = splice literal5(const type0: Type, copy %3, const type4: Type, const 2: I32) \
             on_return bb2"
        ),
        "{dump}"
    );
    // A literal with splices has no constant.
    assert!(!dump.contains("const tokens"), "{dump}");
}

#[test]
fn splices_are_evaluated_from_left_to_right_and_each_evaluation_creates_a_new_sequence() {
    let environment = provider(&[("A", "1"), ("B", "2")]);
    let analyzed = with(
        "function make() ~> TokenSequence {
    `{ $(read_env(`{ B }`)) + $(read_env(`{ A }`)) }`
}

function main() ~> I32 {
    comptime let first = make();
    comptime let second = make();
    0
}
",
        granting(&["A", "B"]),
        Rc::<Provider>::clone(&environment),
    );
    let [first, second] = statements(&analyzed, "main")[..] else {
        panic!("expected two statements");
    };
    let first = handle(binding_value(&analyzed, first));
    let second = handle(binding_value(&analyzed, second));
    // The splices are evaluated from left to right; the read log answers the second time.
    assert_eq!(*environment.calls.borrow(), ["B", "A"]);
    // Each evaluation creates a sequence of its own, which is no literal.
    assert_ne!(first, second);
    assert_eq!(analyzed.db.token_sequence(first).unwrap(), None);
    for handle in [first, second] {
        assert_eq!(
            significant(&tokens(&analyzed, handle)),
            [
                (SyntaxKind::IntLiteral, "2"),
                (SyntaxKind::Punct, "+"),
                (SyntaxKind::IntLiteral, "1"),
            ]
        );
    }
    // Interpreting the function creates yet another one.
    let third = handle(interpreted(&analyzed, "make"));
    assert!(![first, second].contains(&third));
}

#[test]
fn a_literal_without_splices_keeps_one_handle_per_literal() {
    // Regression test for decision 0016, §2: a literal without splices denotes the same
    // sequence on every evaluation, and the literals with splices leave no gaps in the
    // handles.
    let analyzed = analyze(
        "function spliced() ~> TokenSequence {
    `{ $(1) }`
}

function plain() ~> TokenSequence {
    `{ x }`
}

function main() ~> I32 {
    comptime let first = plain();
    comptime let second = plain();
    comptime let third = spliced();
    0
}
",
    );
    let [first, second, third] = statements(&analyzed, "main")[..] else {
        panic!("expected three statements");
    };
    let first = handle(binding_value(&analyzed, first));
    assert_eq!(handle(binding_value(&analyzed, second)), first);
    assert_eq!(first.index(), 0);
    let literal = analyzed.db.token_sequence(first).unwrap().unwrap();
    assert_eq!(
        analyzed.text(
            analyzed
                .db
                .ast()
                .provenance(literal)
                .unwrap()
                .span()
                .unwrap()
        ),
        "`{ x }`"
    );
    let third = handle(binding_value(&analyzed, third));
    assert_ne!(third, first);
    assert_eq!(analyzed.db.token_sequence(third).unwrap(), None);
}

#[test]
fn spliced_tokens_are_never_joined_and_keep_their_origins() {
    let analyzed = analyze(
        "function make() ~> TokenSequence {
    `{ x$(1) }`
}

function main() ~> I32 {
    comptime let tokens = make();
    0
}
",
    );
    let [statement] = statements(&analyzed, "main")[..] else {
        panic!("expected one statement");
    };
    let tokens = tokens(&analyzed, handle(binding_value(&analyzed, statement)));
    // `x` and `1` stay two tokens, and the splice adds no trivia of its own.
    assert_eq!(
        tokens
            .iter()
            .map(|token| (token.kind(), token.text()))
            .collect::<Vec<_>>(),
        [
            (SyntaxKind::Whitespace, " "),
            (SyntaxKind::Ident, "x"),
            (SyntaxKind::IntLiteral, "1"),
            (SyntaxKind::Whitespace, " "),
        ]
    );
    let text = |span: Option<Span>| analyzed.text(span.unwrap()).to_owned();
    let [_, x, one, _] = &tokens[..] else {
        panic!("expected four tokens");
    };
    // A written token has its span, a created one the splice's.
    assert_eq!(text(x.origin().span()), "x");
    assert_eq!(x.origin().splice(), None);
    assert_eq!(text(one.origin().span()), "$(1)");
    assert_eq!(text(one.origin().splice()), "$(1)");
    assert_eq!(text(x.origin().literal()), "`{ x$(1) }`");
    assert_eq!(one.origin().literal(), x.origin().literal());
}

#[test]
fn tokens_that_splices_place_next_to_each_other_are_no_run() {
    // Decision 0032, §1: a `-` from one splice next to a `-` from another stays two tokens,
    // while the written `--` is one run.
    let analyzed = analyze(
        "function make() ~> TokenSequence {
    `{ -- $(`{ - }`)$(`{ - }`) }`
}

function main() ~> I32 {
    comptime let tokens = make();
    0
}
",
    );
    let [statement] = statements(&analyzed, "main")[..] else {
        panic!("expected one statement");
    };
    let tokens = tokens(&analyzed, handle(binding_value(&analyzed, statement)));
    assert_eq!(
        significant(&tokens),
        [
            (SyntaxKind::Punct, "--"),
            (SyntaxKind::Punct, "-"),
            (SyntaxKind::Punct, "-"),
        ]
    );
}

#[test]
fn tokens_taken_over_keep_their_origins_through_several_splices() {
    let analyzed = analyze(
        "function inner() ~> TokenSequence {
    `{ a $(1) }`
}

function middle() ~> TokenSequence {
    `{ $(inner()) }`
}

function outer() ~> TokenSequence {
    `{ [$(middle())] }`
}

function main() ~> I32 {
    comptime let tokens = outer();
    0
}
",
    );
    let [statement] = statements(&analyzed, "main")[..] else {
        panic!("expected one statement");
    };
    let tokens = tokens(&analyzed, handle(binding_value(&analyzed, statement)));
    assert_eq!(
        significant(&tokens),
        [
            (SyntaxKind::Punct, "["),
            (SyntaxKind::Ident, "a"),
            (SyntaxKind::IntLiteral, "1"),
            (SyntaxKind::Punct, "]"),
        ]
    );
    let text = |span: Option<Span>| analyzed.text(span.unwrap()).to_owned();
    let origins: Vec<(String, String)> = tokens
        .iter()
        .filter(|token| !token.kind().is_trivia())
        .map(|token| {
            (
                text(token.origin().span()),
                token
                    .origin()
                    .splice()
                    .map_or_else(String::new, |splice| text(Some(splice))),
            )
        })
        .collect();
    // The tokens of `inner` keep their spans there; their splice is the last one that took
    // them over.
    assert_eq!(
        origins,
        [
            ("[".to_owned(), String::new()),
            ("a".to_owned(), "$(middle())".to_owned()),
            ("$(1)".to_owned(), "$(middle())".to_owned()),
            ("]".to_owned(), String::new()),
        ]
    );
}

#[test]
fn a_splice_in_a_nested_literal_is_evaluated_with_the_nested_literal() {
    let analyzed = analyze(
        "comptime {
    inject(`{
        function make() ~> TokenSequence {
            `{ function seven() ~> I32 { $(7) } }`
        }
    }`);
}

comptime {
    inject(make());
}

function main() ~> I32 {
    seven()
}
",
    );
    analyzed.assert_builds();
    assert_eq!(interpreted(&analyzed, "main"), Value::I32(7));
}

#[test]
fn a_created_sequence_survives_the_internal_revisions_of_a_run() {
    // The argument is created before the first injection advances the internal revision, and
    // injected after it.
    let analyzed = analyze(
        "function go(tokens: TokenSequence) ~> Unit {
    inject(`{ function a() ~> I32 { 1 } }`);
    inject(tokens);
}

comptime {
    go(`{ function b() ~> I32 { $(2) } }`);
}

function main() ~> I32 {
    b()
}
",
    );
    analyzed.assert_builds();
    assert_eq!(interpreted(&analyzed, "main"), Value::I32(2));
    assert_eq!(interpreted(&analyzed, "a"), Value::I32(1));
}

#[test]
fn a_new_input_revision_starts_a_new_table() {
    let text = "function make() ~> TokenSequence {
    `{ $(1) }`
}

function main() ~> I32 {
    comptime let tokens = make();
    0
}
";
    let mut analyzed = analyze(text);
    let [statement] = statements(&analyzed, "main")[..] else {
        panic!("expected one statement");
    };
    let before = handle(binding_value(&analyzed, statement));
    // Within the revision, handles are never reused.
    let again = handle(interpreted(&analyzed, "make"));
    assert_ne!(again, before);
    analyzed.db.set_execution_policy(ExecutionPolicy::default());
    let after = handle(binding_value(&analyzed, statement));
    assert_eq!(after, before);
}

// --- Context of a splice ---------------------------------------------------------------------

#[test]
fn a_parameter_may_be_used_in_a_splice_at_runtime() {
    let analyzed = analyze(
        "function make(n: I32) ~> TokenSequence {
    `{ $(n) }`
}

comptime {
    inject(`{ function three() ~> I32 { $(make(3)) } }`);
}

function main() ~> I32 {
    three()
}
",
    );
    analyzed.assert_builds();
    assert_eq!(interpreted(&analyzed, "main"), Value::I32(3));
}

#[test]
fn a_binding_in_a_splice_at_runtime_is_e0038_and_a_parameter_at_compile_time_is_e0054() {
    let analyzed = analyze(
        "function bound() ~> Unit {
    comptime let b = 1;
    `{ $(b) }`;
}

function parameter(n: I32) ~> Unit {
    comptime let t = `{ $(n) }`;
}

function main() ~> I32 {
    0
}
",
    );
    // `bound` is not compile-time-only: in a compile-time-only function, both would be valid
    // (decision 0022-factories-and-identity, §11).
    assert_eq!(analyzed.codes(), ["E0038", "E0054"]);
    let [bound, parameter] = analyzed.db.diagnostics().unwrap() else {
        panic!("expected two diagnostics");
    };
    assert_eq!(
        primary(&analyzed, bound),
        ((3, 10), "b".to_owned(), "used at runtime here".to_owned())
    );
    assert_eq!(
        primary(&analyzed, parameter),
        ((7, 27), "n".to_owned(), "a runtime value".to_owned())
    );
}

#[test]
fn self_in_a_splice_denotes_the_class() {
    let analyzed = analyze(
        "class Point {
    function name() ~> TokenSequence {
        `{ $(Self) }`
    }

    function five() ~> I32 {
        5
    }
}

comptime {
    inject(`{ function five() ~> I32 { $(Point::name())::five() } }`);
}

function main() ~> I32 {
    five()
}
",
    );
    analyzed.assert_builds();
    assert_eq!(interpreted(&analyzed, "main"), Value::I32(5));
}

#[test]
fn a_literal_with_splices_reachable_at_runtime_is_reported_once() {
    let analyzed = analyze(
        "function main() ~> I32 {
    `{ $(read_env(`{ PORT }`)) $(I32) }`;
    0
}
",
    );
    let diagnostic = analyzed.single();
    assert_eq!(diagnostic.code().unwrap().as_str(), "E0048");
    assert_eq!(
        primary(&analyzed, diagnostic),
        (
            (2, 5),
            "`{ $(read_env(`{ PORT }`)) $(I32) }`".to_owned(),
            "created at runtime here".to_owned()
        )
    );
}

// --- What may be spliced ---------------------------------------------------------------------

#[test]
fn splicing_unit_is_e0057_at_type_checking() {
    // Decision 0021, Examples, "Splicing a value that cannot be spliced".
    let analyzed = analyze(
        "function emit() ~> Unit {
    inject(`{ function f() ~> Unit { $(unit) } }`);
}

function main() ~> I32 {
    0
}
",
    );
    let diagnostic = analyzed.single();
    assert_eq!(diagnostic.code().unwrap().as_str(), "E0057");
    assert_eq!(
        diagnostic.message(),
        "a value of type `Unit` cannot be spliced into a token sequence"
    );
    assert_eq!(
        primary(&analyzed, diagnostic),
        (
            (2, 38),
            "$(unit)".to_owned(),
            "cannot be spliced".to_owned()
        )
    );
    assert_eq!(
        diagnostic.notes(),
        ["only `I32`, `TokenSequence` and named types can be spliced"]
    );
    insta::assert_snapshot!(analyzed.rendered());
}

#[test]
fn splicing_a_function_is_e0057_at_type_checking_without_a_cascade() {
    let analyzed = analyze(
        "unsafe extern function putchar(c: I32) ~> I32;

function make() ~> TokenSequence {
    `{ $(main) $(putchar) $(missing) }`
}

function main() ~> I32 {
    0
}
",
    );
    assert_eq!(analyzed.codes(), ["E0057", "E0057", "E0005"]);
    let messages: Vec<&str> = analyzed
        .db
        .diagnostics()
        .unwrap()
        .iter()
        .map(Diagnostic::message)
        .collect();
    assert_eq!(
        messages,
        [
            "the function `main` cannot be spliced into a token sequence",
            "the function `putchar` cannot be spliced into a token sequence",
            "cannot find `missing` in this file",
        ]
    );
}

/// A block that injects a function through a helper whose splice is negative.
const NEGATIVE: &str = "\
prelude = false;

import core::I32;
import core::TokenSequence;
import core::inject;
import core::read_env;

function make() ~> TokenSequence {
    `{ function f() ~> I32 { $(read_env(`{ N }`)) } }`
}

comptime {
    inject(`{ function g() ~> I32 { 1 } }`);
    inject(make());
}

function main() ~> I32 {
    0
}
";

#[test]
fn a_negative_value_without_an_active_minus_is_e0024_and_the_block_rolls_back() {
    // A negative value is spliced as the prefix `-` and its digits in an invisible group
    // (decision 0035-hygiene-bound-names, §12); the `-` means what it means at the insertion
    // site, where no operator `-` is active under `prelude = false;`: `E0024` (an operator that
    // is not active) at the splice, a syntax error of the injected tokens, with the help
    // ``import it: `import core::operator -;` ``.
    let analyzed = with(NEGATIVE, granting(&["N"]), provider(&[("N", "-3")]));
    let diagnostic = analyzed.single();
    assert_eq!(diagnostic.code().unwrap().as_str(), "E0024");
    assert_eq!(diagnostic.message(), "unknown operator `-`");
    assert_eq!(
        primary(&analyzed, diagnostic),
        (
            (9, 30),
            "$(read_env(`{ N }`))".to_owned(),
            "not an active operator here".to_owned()
        )
    );
    assert_eq!(diagnostic.help(), ["import it: `import core::operator -;`"]);
    insta::assert_snapshot!(analyzed.rendered());
    // The block rolled back its first injection.
    let [outcome] = analyzed.db.block_outcomes().unwrap() else {
        panic!("expected one block");
    };
    assert!(matches!(outcome.result(), BlockResult::RolledBack { .. }));
    assert!(analyzed.db.lookup("g").unwrap().is_none());
    // Zero is spliced.
    let analyzed = with(NEGATIVE, granting(&["N"]), provider(&[("N", "0")]));
    analyzed.assert_builds();
    assert_eq!(interpreted(&analyzed, "f"), Value::I32(0));
}

#[test]
fn a_negative_value_is_a_grouped_prefix_minus() {
    // Decision 0035-hygiene-bound-names, §12: `-7` is the tokens `-` and `7` in one invisible
    // group, and the smallest value is `((-2147483647) - 1)`; every token has the splice as its
    // origin.
    let text = "function make() ~> TokenSequence {
    `{ $(read_env(`{ N }`)) }`
}

function main() ~> I32 {
    comptime let tokens = make();
    0
}
";
    let spliced = |value: &str| {
        let analyzed = with(text, granting(&["N"]), provider(&[("N", value)]));
        let [statement] = statements(&analyzed, "main")[..] else {
            panic!("expected one statement");
        };
        let tokens = tokens(&analyzed, handle(binding_value(&analyzed, statement)));
        for token in &tokens {
            if !token.kind().is_trivia() {
                let span = token.origin().span().unwrap();
                assert_eq!(analyzed.text(span), "$(read_env(`{ N }`))");
            }
        }
        significant(&tokens)
            .into_iter()
            .map(|(kind, text)| (kind, text.to_owned()))
            .collect::<Vec<_>>()
    };
    let owned = |tokens: &[(SyntaxKind, &str)]| {
        tokens
            .iter()
            .map(|&(kind, text)| (kind, text.to_owned()))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        spliced("-7"),
        owned(&[
            (SyntaxKind::GroupOpen, ""),
            (SyntaxKind::Punct, "-"),
            (SyntaxKind::IntLiteral, "7"),
            (SyntaxKind::GroupClose, ""),
        ])
    );
    assert_eq!(
        spliced("-2147483648"),
        owned(&[
            (SyntaxKind::GroupOpen, ""),
            (SyntaxKind::GroupOpen, ""),
            (SyntaxKind::Punct, "-"),
            (SyntaxKind::IntLiteral, "2147483647"),
            (SyntaxKind::GroupClose, ""),
            (SyntaxKind::Punct, "-"),
            (SyntaxKind::IntLiteral, "1"),
            (SyntaxKind::GroupClose, ""),
        ])
    );
}

#[test]
fn creating_a_sequence_costs_one_step() {
    let text = "function main() ~> I32 {
    comptime let tokens = `{ $(1) $(2) }`;
    0
}
";
    let steps = |max_steps| {
        let mut analyzed = analyze(text);
        analyzed.db.set_execution_policy(ExecutionPolicy {
            max_steps,
            ..ExecutionPolicy::default()
        });
        let [statement] = statements(&analyzed, "main")[..] else {
            panic!("expected one statement");
        };
        analyzed
            .db
            .comptime_value(EvaluationSite::Binding(statement))
            .unwrap()
            .unwrap()
    };
    // The splice terminator and the `return`.
    assert!(matches!(steps(2), Ok(Value::TokenSequence(_))));
    assert_eq!(steps(1), Err(EvaluationFailure::Failed));
}

// --- Origins in injected code ----------------------------------------------------------------

#[test]
fn an_error_at_a_spliced_integer_is_labeled_at_the_splice() {
    let analyzed = analyze(
        "comptime {
    inject(`{ function f() ~> I32 { $(7)() } }`);
}

function main() ~> I32 {
    0
}
",
    );
    let diagnostic = analyzed.single();
    assert_eq!(diagnostic.code().unwrap().as_str(), "E0011");
    assert_eq!(
        primary(&analyzed, diagnostic),
        ((2, 37), "$(7)".to_owned(), "not a function".to_owned())
    );
    assert_eq!(
        analyzed.labels(diagnostic).1,
        [
            ((2, 5), "injected here".to_owned()),
            ((1, 1), "injected by this compile-time block".to_owned()),
        ]
    );
}

#[test]
fn an_error_at_a_token_taken_over_from_another_literal_is_labeled_in_that_literal() {
    let analyzed = analyze(
        "function body() ~> TokenSequence {
    `{ unknown }`
}

comptime {
    inject(`{ function f() ~> I32 { $(body()) } }`);
}

function main() ~> I32 {
    0
}
",
    );
    let diagnostic = analyzed.single();
    assert_eq!(diagnostic.code().unwrap().as_str(), "E0005");
    assert_eq!(
        primary(&analyzed, diagnostic),
        ((2, 8), "unknown".to_owned(), "not declared".to_owned())
    );
    assert_eq!(
        analyzed.labels(diagnostic).1,
        [
            ((6, 5), "injected here".to_owned()),
            ((5, 1), "injected by this compile-time block".to_owned()),
        ]
    );
    insta::assert_snapshot!(analyzed.rendered());
}

#[test]
fn a_syntax_error_in_tokens_taken_over_is_labeled_in_their_literal() {
    let analyzed = analyze(
        "function head() ~> TokenSequence {
    `{ function f() I32 }`
}

comptime {
    inject(`{ $(head()) { 1 } }`);
}

function main() ~> I32 {
    0
}
",
    );
    let diagnostic = analyzed.single();
    assert_eq!(diagnostic.code().unwrap().as_str(), "E0021");
    assert_eq!(diagnostic.message(), "expected `~>`, found `I32`");
    assert_eq!(primary(&analyzed, diagnostic).0, (2, 21));
}

#[test]
fn the_end_of_a_created_sequence_is_the_closer_of_its_literal() {
    // Owner preference 1 on #335.
    let analyzed = analyze(
        "function head() ~> TokenSequence {
    `{ function f() ~> I32 }`
}

comptime {
    inject(`{ $(head()) }`);
}

function main() ~> I32 {
    0
}
",
    );
    let diagnostic = analyzed.single();
    assert_eq!(diagnostic.code().unwrap().as_str(), "E0021");
    assert_eq!(diagnostic.message(), "expected `{`, found end of file");
    let label = diagnostic.primary_label().unwrap().span();
    assert_eq!(analyzed.position(label), (6, 25));
    assert!(label.range().is_empty());
    // An empty created sequence is labeled at the closer of its literal too.
    let analyzed = analyze(
        "function nothing() ~> TokenSequence {
    `{ }`
}

comptime {
    inject(`{$(nothing())}`);
}

function main() ~> I32 {
    0
}
",
    );
    let diagnostic = analyzed.single();
    assert_eq!(
        diagnostic.message(),
        "expected a declaration, found the end of the token sequence"
    );
    assert_eq!(
        primary(&analyzed, diagnostic),
        (
            (6, 26),
            "}`".to_owned(),
            "expected a declaration".to_owned()
        )
    );
}

#[test]
fn the_provenance_of_an_injected_name_records_the_splice_it_came_through() {
    // The API for the naming convention (#334): the splice through which a name came into the
    // injected code.
    let analyzed = analyze(
        "function name() ~> TokenSequence {
    `{ seven }`
}

comptime {
    inject(`{ function $(name())() ~> I32 { 7 } }`);
}

function main() ~> I32 {
    seven()
}
",
    );
    analyzed.assert_builds();
    let program = analyzed.db.program().unwrap();
    let seven = analyzed.function("seven");
    let name = program.decl_name(DeclId::Function(seven)).unwrap();
    let provenance = name.provenance();
    assert_eq!(analyzed.text(provenance.span().unwrap()), "seven");
    assert_eq!(analyzed.text(provenance.splice().unwrap()), "$(name())");
    assert_eq!(analyzed.position(provenance.splice().unwrap()), (6, 24));
    // A name written in the injected literal came through no splice.
    let main = program
        .decl_name(DeclId::Function(analyzed.function("main")))
        .unwrap();
    assert_eq!(main.provenance().splice(), None);
    let body = program
        .function(seven)
        .and_then(|function| program.block(function.body()))
        .unwrap();
    let tail = body.tail().unwrap();
    assert_eq!(program.provenance(tail).unwrap().splice(), None);
}
