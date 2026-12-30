//! Before/after tests for the formatting of operators, parentheses and long operator chains:
//! decision 0032, §17 (`docs/decisions/0032-operator-syntax.md`), an amendment of decision 0008.
//!
//! The inputs are formatted with an operator environment built from entries; every case is also
//! checked against the guarantees of decision 0008, §9, for its input, its expected output and
//! every prefix of its input.
#![cfg(test)]

#[path = "support/guarantees.rs"]
#[expect(
    dead_code,
    reason = "these tests format with environments of their own"
)]
mod guarantees;

use backseat_fmt::OperatorEnvironment;
use backseat_syntax::Associativity;
use guarantees::{assert_guarantees_with, format_with};

/// The environment of the examples of decision 0032: the groups `Pipeline < Additive <
/// Multiplicative < Negation < Power` with `|>`, `+` and `-`, `*`, `**` (right) and the prefix
/// operators `-` and `~`, and an unrelated `%%`.
fn operators() -> OperatorEnvironment {
    let mut environment = OperatorEnvironment::new();
    let pipeline = environment.add_group("Pipeline");
    let additive = environment.add_group("Additive");
    let multiplicative = environment.add_group("Multiplicative");
    let negation = environment.add_group("Negation");
    let power = environment.add_group("Power");
    let mixing = environment.add_group("Mixing");
    for (higher, lower) in [
        (additive, pipeline),
        (multiplicative, additive),
        (negation, multiplicative),
        (power, negation),
    ] {
        environment.add_relation(higher, lower).unwrap();
    }
    environment.add_infix("|>", pipeline, Associativity::Left);
    environment.add_infix("+", additive, Associativity::Left);
    environment.add_infix("-", additive, Associativity::Left);
    environment.add_infix("*", multiplicative, Associativity::Left);
    environment.add_infix("**", power, Associativity::Right);
    environment.add_infix("%%", mixing, Associativity::Left);
    environment.add_prefix("-", negation);
    environment.add_prefix("~", negation);
    environment
}

/// Asserts that `input` is formatted to `expected` with [`operators`], and the guarantees for
/// the input, the output and every prefix of the input.
fn assert_formats(input: &str, expected: &str) {
    let environment = operators();
    let formatted = format_with(input, &environment);
    assert_eq!(
        formatted.text(),
        expected,
        "\n--- input ---\n{input}\n--- actual ---\n{}\n--- expected ---\n{expected}",
        formatted.text()
    );
    assert_guarantees_with(input, &environment);
    assert_guarantees_with(expected, &environment);
    for (end, _) in input.char_indices() {
        assert_guarantees_with(input.get(..end).unwrap(), &environment);
    }
}

#[test]
fn infix_operators_are_spaced_and_parentheses_are_tight() {
    // Decision 0032, Examples, "Formatting".
    assert_formats(
        "function main() ~> I32 { 1+2*( 3-4 ) }",
        "function main() ~> I32 {\n    1 + 2 * (3 - 4)\n}\n",
    );
    assert_formats(
        "function main() ~> I32 { x|>f( a ,-b )|>g }",
        "function main() ~> I32 {\n    x |> f(a, -b) |> g\n}\n",
    );
    assert_formats(
        "function main() ~> I32 { comptime let x=( 1 )**  -2 ;( x ) }",
        "function main() ~> I32 {\n    comptime let x = (1) ** -2;\n    (x)\n}\n",
    );
}

#[test]
fn prefix_operators_are_attached() {
    assert_formats(
        "function main() ~> I32 { - -x }",
        "function main() ~> I32 {\n    - -x\n}\n",
    );
    assert_formats(
        "function main() ~> I32 { -(a+b) }",
        "function main() ~> I32 {\n    -(a + b)\n}\n",
    );
    assert_formats(
        "function main() ~> I32 { - f( 1 ) * - ~ x }",
        "function main() ~> I32 {\n    -f(1) * - ~x\n}\n",
    );
    assert_formats(
        "function main() ~> I32 { comptime -x }",
        "function main() ~> I32 {\n    comptime -x\n}\n",
    );
}

#[test]
fn parentheses_are_kept() {
    assert_formats(
        "function main() ~> I32 { ((f))( x )+( comptime g )( ( 1 ) ) }",
        "function main() ~> I32 {\n    ((f))(x) + (comptime g)((1))\n}\n",
    );
}

#[test]
fn comments_inside_operator_applications() {
    // Continuation positions (decision 0032, §17); a line comment at the top level of an
    // argument's chain breaks the chain.
    assert_formats(
        "function main() ~> I32 { a+/* c */b }",
        "function main() ~> I32 {\n    a + /* c */ b\n}\n",
    );
    assert_formats(
        "function main() ~> I32 { -/* c */x }",
        "function main() ~> I32 {\n    - /* c */ x\n}\n",
    );
    assert_formats(
        "function main() ~> I32 { ( /* c */ a ) }",
        "function main() ~> I32 {\n    ( /* c */ a)\n}\n",
    );
    assert_formats(
        "function main() ~> I32 { f(a * // c\nb) }",
        "function main() ~> I32 {\n    f(\n        a\n            * // c\n                b,\n    )\n}\n",
    );
    // Inside parentheses, a chain is never broken at its operators.
    assert_formats(
        "function main() ~> I32 { (a * // c\nb) }",
        "function main() ~> I32 {\n    (a * // c\n        b)\n}\n",
    );
}

#[test]
fn long_chains_break_before_their_loosest_operators() {
    // Decision 0032, Examples, "Formatting".
    let expected = "function total() ~> I32 {
    first_contribution_value * weight_of_the_first_contribution
        + second_contribution_value * weight_of_the_second_contribution
        - correction(third_contribution_value, fourth_contribution_value)
}
";
    assert_formats(&expected.replace("\n        ", " "), expected);
    assert_formats(expected, expected);
    // A statement initializer and an argument.
    let expected = "function main() ~> I32 {
    comptime let total = first_contribution_value * weight_of_the_first
        + second_contribution_value * weight_of_the_second
        + third_contribution_value;
    f(
        first_contribution_value_with_a_long_name * weight_of_the_first_contribution
            |> second_contribution_value_with_a_long_name,
    );
    total
}
";
    assert_formats(&expected.replace("\n        +", " +"), expected);
    // A right-associative chain breaks along its right spine; parentheses and tighter chains
    // inside an operand are not broken.
    let expected = "function main() ~> I32 {
    first_contribution_value_with_a_long_name
        ** (second_contribution_value_with_a_long_name + third_contribution_value)
        ** fourth_contribution_value
}
";
    assert_formats(&expected.replace("\n        **", " **"), expected);
}

#[test]
fn short_chains_stay_flat() {
    let text = "function main() ~> I32 {\n    a + b * c - d |> f\n}\n";
    assert_formats("function main() ~> I32 { a+b*c-d|>f }", text);
    // Inside a flat argument list, a chain is flat.
    assert_formats(
        "function main() ~> I32 { f(a+b, c) }",
        "function main() ~> I32 {\n    f(a + b, c)\n}\n",
    );
}

#[test]
fn comments_at_the_top_level_of_a_chain() {
    // A line comment forces the broken layout and stays after its operand.
    assert_formats(
        "function main() ~> I32 { base // the starting value\n+ offset }",
        "function main() ~> I32 {\n    base // the starting value\n        + offset\n}\n",
    );
    // An own-line comment before an operator stands at the operator lines' level.
    assert_formats(
        "function main() ~> I32 {\n    base\n    // why\n    + offset\n}\n",
        "function main() ~> I32 {\n    base\n        // why\n        + offset\n}\n",
    );
    // A line comment between an operator and its operand.
    assert_formats(
        "function main() ~> I32 { base + // why\noffset }",
        "function main() ~> I32 {\n    base\n        + // why\n            offset\n}\n",
    );
    // A block comment between operand and operator stays inline in the flat layout.
    assert_formats(
        "function main() ~> I32 { base /* c */ + offset }",
        "function main() ~> I32 {\n    base /* c */ + offset\n}\n",
    );
}

#[test]
fn erroneous_bodies_are_kept_as_written() {
    // `E0024`, `E0079` and a body with a silent stop (decision 0032, §7, §17).
    for body in [
        "function main() ~> I32 { 1  <>  2 }\n",
        "function main() ~> I32 { 1+2  %%  3 }\n",
        "function main() ~> I32 { x*-1 }\n",
    ] {
        let formatted = format_with(body, &operators());
        assert_eq!(formatted.text(), body);
        assert!(!formatted.diagnostics().is_empty(), "{body:?}");
        assert_guarantees_with(body, &operators());
    }
    let mut environment = operators();
    let unknown = environment.add_error_group("Unknown");
    environment.add_infix("<|", unknown, Associativity::Left);
    let body = "function main() ~> I32 { a+b  <|  c }\n";
    let formatted = format_with(body, &environment);
    assert_eq!(formatted.text(), body);
    assert!(formatted.diagnostics().is_empty());
    assert_guarantees_with(body, &environment);
    // With the empty environment, every operator is unknown.
    let body = "function main() ~> I32 { 1+2 }\n";
    let formatted = format_with(body, &OperatorEnvironment::new());
    assert_eq!(formatted.text(), body);
}

#[test]
fn layout_inside_and_around_chains() {
    // An inline comment between an operand and the next operator moves with the operator.
    assert_formats(
        "function main() ~> I32 { first_contribution_value_with_a_long_name /* c */ + second_contribution_value_with_a_long_name + x }",
        "function main() ~> I32 {
    first_contribution_value_with_a_long_name
        /* c */ + second_contribution_value_with_a_long_name
        + x
}
",
    );
    // Below a `comptime`, through prefix operators.
    assert_formats(
        "function main() ~> I32 { comptime -first_contribution_value_with_a_long_name * weight + second_contribution_value_with_a_long_name }",
        "function main() ~> I32 {
    comptime -first_contribution_value_with_a_long_name * weight
        + second_contribution_value_with_a_long_name
}
",
    );
    // The flat text is measured up to the first line break the output must contain.
    assert_formats(
        "function main() ~> I32 { a + f(b, c,) + unsafe { d } }",
        "function main() ~> I32 {
    a + f(
        b,
        c,
    ) + unsafe {
        d
    }
}
",
    );
    // A non-associative root has a single loosest operator.
    let mut environment = operators();
    let comparison = environment.add_group("Comparison");
    environment.add_infix("==", comparison, Associativity::None);
    let additive = environment.infix("+").unwrap().group();
    environment.add_relation(additive, comparison).unwrap();
    let input = "function main() ~> I32 { first_contribution_value_with_a_long_name + second_value == third_contribution_value_with_a_long_name }";
    let expected = "function main() ~> I32 {
    first_contribution_value_with_a_long_name + second_value
        == third_contribution_value_with_a_long_name
}
";
    assert_eq!(format_with(input, &environment).text(), expected);
    assert_guarantees_with(input, &environment);
    // Operators in the members of an anonymous class.
    assert_formats(
        "function main() ~> I32 { f(class { x: Array(I32,1+2); function g() ~> I32 { -a*b } }) }",
        "function main() ~> I32 {
    f(class {
        x: Array(I32, 1 + 2);

        function g() ~> I32 {
            -a * b
        }
    })
}
",
    );
    // Arguments of calls in type positions are expressions.
    assert_formats(
        "function f(x: Array(I32,1+2)) ~> Array(I32,(3)) { 0 }",
        "function f(x: Array(I32, 1 + 2)) ~> Array(I32, (3)) {\n    0\n}\n",
    );
}

#[test]
fn operators_next_to_bound_names_and_attributes() {
    // Bound names in a literal (decision 0035) next to operators outside it.
    assert_formats(
        "function main() ~> I32 { `{ function f() ~> I32 { #g( 1 ) } }`; -x*( 1+2 ) }",
        "function main() ~> I32 {
    `{
        function f() ~> I32 {
            #g(1)
        }
    }`;
    -x * (1 + 2)
}
",
    );
    // Attributes (decision 0036) are not supported yet on these declarations, so they are
    // kept as written, operators included.
    for input in [
        "[[a]] function main() ~> I32 { -x*( 1+2 ) }\n",
        "class C {\n    [[a]] x: Array(I32,2*-5);\n}\n",
    ] {
        let formatted = format_with(input, &operators());
        assert!(!formatted.diagnostics().is_empty(), "{input:?}");
        let attributed = input.lines().find(|line| line.contains("[[")).unwrap();
        assert!(
            formatted.text().contains(attributed.trim_start()),
            "{input:?}"
        );
        assert_guarantees_with(input, &operators());
    }
}
