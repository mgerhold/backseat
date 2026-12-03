//! Tests of the lowering from the CST to the AST: AST dumps of the reference
//! program and of erroneous inputs (compared with reviewed `insta`
//! snapshots in `tests/snapshots/`), provenance, integer literal values,
//! robustness against every prefix of the reference program and deeply
//! nested expressions.
#![cfg(test)]

use std::fmt::Write as _;

use backseat_ast::{Ast, Expr, ExprId, IntValue, NodeId, TypeExpr, lower};
use backseat_base::SourceMap;
use backseat_syntax::{parse, parse_structure};

/// The Milestone 1 reference program `examples/answer.bs` (decision 0005).
const REFERENCE_PROGRAM: &str =
    "function answer() ~> I32 {\n    42\n}\n\nfunction main() ~> I32 {\n    answer()\n}\n";

/// A program that uses every kind of node and trivia in every position.
const RICH_PROGRAM: &str = "// leading comment\nfunction /* a */ answer /* b */ ( /* c */ ) /* d */ ~> /* e */ I32 /* f */ {\n    // tail\n    f /* g */ ( /* h */ 0x2A /* i */ , g()() , ) /* j */\n}\n// trailing comment\n";

/// Parses and lowers `text` and returns the source map and the AST.
fn lower_text(text: &str) -> (SourceMap, Ast) {
    let mut sources = SourceMap::new();
    let file = sources.add("test.bs", text).unwrap();
    let parse = parse(file, text).unwrap();
    let ast = lower(&parse).unwrap();
    (sources, ast)
}

/// Renders the source text, the AST dump and the syntax diagnostics of
/// `text`, for snapshots.
fn render(text: &str) -> String {
    let mut sources = SourceMap::new();
    let file = sources.add("test.bs", text).unwrap();
    let parse = parse(file, text).unwrap();
    let ast = lower(&parse).unwrap();
    let mut output = format!("--- source ---\n{text}\n--- ast ---\n{}", ast.dump());
    output.push_str("--- syntax diagnostics ---\n");
    for diagnostic in parse.diagnostics() {
        let span = diagnostic.primary_label().unwrap().span();
        writeln!(
            output,
            "{} @ {}..{}",
            diagnostic.message(),
            u32::from(span.range().start()),
            u32::from(span.range().end()),
        )
        .unwrap();
    }
    output
}

/// Renders each of `texts` (see [`render`]), separated by blank lines.
fn render_all(texts: &[&str]) -> String {
    texts
        .iter()
        .map(|text| render(text))
        .collect::<Vec<_>>()
        .join("\n")
}

/// Every node of `ast` (and every function name) in preorder, each with a
/// label and the text of its provenance span, resolved through `sources`.
fn provenance_texts(sources: &SourceMap, ast: &Ast) -> Vec<(String, String)> {
    let text = |node: NodeId| {
        let span = ast.provenance(node).unwrap().span().unwrap();
        sources.resolve(span).unwrap().to_owned()
    };
    let mut result = vec![("root".to_owned(), text(NodeId::Root))];
    for (id, function) in ast.functions() {
        result.push((id.to_string(), text(id.into())));
        if let Some(name) = function.name() {
            let span = name.provenance().span().unwrap();
            result.push((
                format!("{id} name"),
                sources.resolve(span).unwrap().to_owned(),
            ));
        }
        result.push((
            function.params().to_string(),
            text(function.params().into()),
        ));
        let return_type = function.return_type();
        result.push((return_type.to_string(), text(return_type.into())));
        let body = function.body();
        result.push((body.to_string(), text(body.into())));
        let mut stack: Vec<ExprId> = ast.block(body).unwrap().tail().into_iter().collect();
        while let Some(expr) = stack.pop() {
            result.push((expr.to_string(), text(expr.into())));
            if let Some(Expr::Call { callee, args }) = ast.expr(expr) {
                stack.extend(args.iter().rev());
                stack.push(*callee);
            }
        }
    }
    result
}

/// The expression of the tail of the only function of `text`.
fn tail_of(text: &str) -> Expr {
    let (_, ast) = lower_text(text);
    let (_, function) = ast.functions().next().unwrap();
    let tail = ast.block(function.body()).unwrap().tail().unwrap();
    ast.expr(tail).unwrap().clone()
}

/// The value of the literal `literal` as the tail of a function.
fn literal_value(literal: &str) -> Option<IntValue> {
    match tail_of(&format!("function main() ~> I32 {{ {literal} }}")) {
        Expr::IntLiteral(value) => Some(value),
        Expr::Error => None,
        other @ (Expr::Name(_) | Expr::Call { .. }) => panic!("unexpected expression {other:?}"),
    }
}

#[test]
fn reference_program() {
    insta::assert_snapshot!(render(REFERENCE_PROGRAM));
}

#[test]
fn trivia_everywhere() {
    insta::assert_snapshot!(render(RICH_PROGRAM));
}

#[test]
fn empty_and_trivia_only_files() {
    insta::assert_snapshot!(render_all(&["", "// only a comment\n"]));
}

#[test]
fn erroneous_headers() {
    insta::assert_snapshot!(render_all(&[
        "function () ~> I32 { 42 }",
        "function main ~> I32 { 42 }",
        "function main(x, y: I32) ~> I32 { 42 }",
        "function main() I32 { 42 }",
        "function main() ~> { 42 }",
        "function main() { 42 }",
        "function main() ~> I32 42 }",
        "function main(",
        "function",
        "42 function main() ~> I32 { 42 } +",
    ]));
}

#[test]
fn erroneous_bodies() {
    insta::assert_snapshot!(render_all(&[
        "function main() ~> I32 { 1 + 2 }",
        "function main() ~> I32 { 42; }",
        "function main() ~> I32 { 1 2 }",
        "function main() ~> I32 { + }",
        "function main() ~> I32 { € }",
        "function main() ~> I32 { (42) }",
        "function main() ~> I32 {",
        "function main() ~> I32 {\n    answer()\n",
        "function main() ~> I32 {}\n",
    ]));
}

#[test]
fn erroneous_arguments() {
    insta::assert_snapshot!(render_all(&[
        "function main() ~> I32 { f(1 + 2, 3) }",
        "function main() ~> I32 { f(a€b) }",
        "function main() ~> I32 { f(1 2) }",
        "function main() ~> I32 { f(,) }",
        "function main() ~> I32 { f(1,,2) }",
        "function main() ~> I32 { f(1,) }",
        "function main() ~> I32 { f(1 }",
        "function main() ~> I32 { f(g(1) }",
        "function main() ~> I32 { answer()() }",
    ]));
}

#[test]
fn malformed_literals() {
    insta::assert_snapshot!(render(
        "function main() ~> I32 { f(007, 0x, 1__0, 42u8, 0X1F, 0b102, 42) }"
    ));
}

#[test]
fn provenance_of_every_node_is_its_source_text() {
    let (sources, ast) = lower_text(REFERENCE_PROGRAM);
    let expected = [
        ("root", REFERENCE_PROGRAM),
        ("fn0", "function answer() ~> I32 {\n    42\n}"),
        ("fn0 name", "answer"),
        ("params0", "()"),
        ("type0", "I32"),
        ("block0", "{\n    42\n}"),
        ("expr0", "42"),
        ("fn1", "function main() ~> I32 {\n    answer()\n}"),
        ("fn1 name", "main"),
        ("params1", "()"),
        ("type1", "I32"),
        ("block1", "{\n    answer()\n}"),
        ("expr2", "answer()"),
        ("expr1", "answer"),
    ];
    let expected: Vec<_> = expected
        .iter()
        .map(|&(label, text)| (label.to_owned(), text.to_owned()))
        .collect();
    assert_eq!(provenance_texts(&sources, &ast), expected);
}

#[test]
fn provenance_excludes_surrounding_trivia() {
    let (sources, ast) = lower_text(RICH_PROGRAM);
    let expected = [
        ("root", RICH_PROGRAM),
        (
            "fn0",
            "function /* a */ answer /* b */ ( /* c */ ) /* d */ ~> /* e */ I32 /* f */ {\n    // tail\n    f /* g */ ( /* h */ 0x2A /* i */ , g()() , ) /* j */\n}",
        ),
        ("fn0 name", "answer"),
        ("params0", "( /* c */ )"),
        ("type0", "I32"),
        (
            "block0",
            "{\n    // tail\n    f /* g */ ( /* h */ 0x2A /* i */ , g()() , ) /* j */\n}",
        ),
        ("expr5", "f /* g */ ( /* h */ 0x2A /* i */ , g()() , )"),
        ("expr0", "f"),
        ("expr1", "0x2A"),
        ("expr4", "g()()"),
        ("expr3", "g()"),
        ("expr2", "g"),
    ];
    let expected: Vec<_> = expected
        .iter()
        .map(|&(label, text)| (label.to_owned(), text.to_owned()))
        .collect();
    assert_eq!(provenance_texts(&sources, &ast), expected);
}

#[test]
fn provenance_of_error_nodes_covers_the_erroneous_source() {
    let (sources, ast) = lower_text("function main() ~> I32 { f( 1 + 2 , 3 ) € }");
    let texts: Vec<_> = provenance_texts(&sources, &ast)
        .into_iter()
        .map(|(_, text)| text)
        .collect();
    // The body contains an error node next to the call, so the tail is an
    // error expression over both.
    assert_eq!(texts[6], "f( 1 + 2 , 3 ) €");
    assert_eq!(texts.len(), 7);

    let (sources, ast) = lower_text("function main() ~> I32 { f( 1 + 2 , 3 ) }");
    let texts: Vec<_> = provenance_texts(&sources, &ast)
        .into_iter()
        .map(|(_, text)| text)
        .collect();
    assert_eq!(&texts[6..], ["f( 1 + 2 , 3 )", "f", "1 + 2", "3"]);
}

#[test]
fn every_prefix_of_the_reference_program_lowers() {
    for program in [REFERENCE_PROGRAM, RICH_PROGRAM] {
        for (end, _) in program.char_indices().chain([(program.len(), ' ')]) {
            let prefix = program.get(..end).unwrap();
            let (sources, ast) = lower_text(prefix);
            // Every span lies in the prefix and resolves.
            let texts = provenance_texts(&sources, &ast);
            assert_eq!(texts.first().unwrap().1, prefix);
        }
    }
}

#[test]
fn incomplete_functions_have_error_parts() {
    let (_, ast) = lower_text("function main() ~> I32 {");
    let (_, function) = ast.functions().next().unwrap();
    let tail = ast.block(function.body()).unwrap().tail().unwrap();
    assert_eq!(ast.expr(tail), Some(&Expr::Error));

    let (_, ast) = lower_text("function");
    let (_, function) = ast.functions().next().unwrap();
    assert_eq!(function.name(), None);
    assert_eq!(
        ast.type_expr(function.return_type()),
        Some(&TypeExpr::Error)
    );
    let tail = ast.block(function.body()).unwrap().tail().unwrap();
    assert_eq!(ast.expr(tail), Some(&Expr::Error));
}

#[test]
fn literal_values_of_all_bases() {
    for (literal, value) in [
        ("0", 0),
        ("42", 42),
        ("1_000_000", 1_000_000),
        ("2147483647", 2_147_483_647),
        ("0x2a", 42),
        ("0x2A", 42),
        ("0x00FF", 255),
        ("0x7FFF_FFFF", 2_147_483_647),
        ("0xFFFF_FFFF", 4_294_967_295),
        ("0o52", 42),
        ("0o0_7", 7),
        ("0b10_1010", 42),
        ("0b0001", 1),
    ] {
        assert_eq!(
            literal_value(literal),
            Some(IntValue::from(value)),
            "{literal}"
        );
    }
}

#[test]
fn literals_beyond_u64_keep_their_value() {
    let i32_max = IntValue::from(2_147_483_647);

    let value = literal_value("18446744073709551616").unwrap();
    assert_eq!(value.to_u64(), None);
    assert_eq!(value.to_string(), "18446744073709551616");
    assert!(value > i32_max);
    assert_eq!(
        literal_value("0x1_0000_0000_0000_0000").unwrap(),
        value,
        "u64::MAX + 1 in hexadecimal"
    );

    let fifty_digits = "12345678901234567890123456789012345678901234567890";
    let value = literal_value(fifty_digits).unwrap();
    assert_eq!(value.to_string(), fifty_digits);
    assert!(value > i32_max);
}

#[test]
fn malformed_literals_lower_to_error_expressions() {
    for literal in [
        "007", "00", "0_1", "0x", "0xg", "0X1F", "1__000", "1_000_", "0x_FF", "0b102", "0o78",
        "42u8", "1_u8",
    ] {
        assert_eq!(literal_value(literal), None, "{literal}");
    }
}

#[test]
fn deeply_nested_calls_lower() {
    // 128 nested calls is the most the parser accepts, 255 chained calls
    // likewise; 129 nested calls are rejected by the parser.
    for (calls, nested, accepted) in [(128, true, true), (255, false, true), (129, true, false)] {
        let body = if nested {
            format!("{}{}", "f(".repeat(calls), ")".repeat(calls))
        } else {
            format!("f{}", "()".repeat(calls))
        };
        let text = format!("function main() ~> I32 {{ {body} }}");
        let mut sources = SourceMap::new();
        let file = sources.add("deep.bs", text.as_str()).unwrap();
        let parse = parse(file, &text).unwrap();
        assert_eq!(parse.diagnostics().is_empty(), accepted, "{calls}");
        let ast = lower(&parse).unwrap();
        let (_, function) = ast.functions().next().unwrap();
        let tail = ast.block(function.body()).unwrap().tail().unwrap();
        if accepted {
            // Follow the calls down to the innermost one.
            let mut depth = 0;
            let mut current = tail;
            while let Some(Expr::Call { callee, args }) = ast.expr(current) {
                depth += 1;
                current = if nested {
                    args.as_slice().first().copied().unwrap_or(*callee)
                } else {
                    *callee
                };
            }
            assert_eq!(depth, calls);
            assert_eq!(ast.expr(current), Some(&Expr::Name("f".into())));
        } else {
            assert_eq!(ast.expr(tail), Some(&Expr::Error));
        }
        // The dump traverses the AST without recursion as well.
        assert!(ast.dump().lines().count() > 2);
    }
}

#[test]
fn structural_cst_bodies_lower_to_error_expressions() {
    // Without the expression stage, a body is an unresolved token group;
    // its contents are not expressions.
    let text = "function main() ~> I32 { 42 }\nfunction empty() ~> I32 {}";
    let mut sources = SourceMap::new();
    let file = sources.add("test.bs", text).unwrap();
    let ast = lower(&parse_structure(file, text).unwrap()).unwrap();
    let tails: Vec<_> = ast
        .functions()
        .map(|(_, function)| {
            let tail = ast.block(function.body()).unwrap().tail();
            tail.map(|tail| ast.expr(tail).unwrap().clone())
        })
        .collect();
    assert_eq!(tails, [Some(Expr::Error), None]);
}

#[test]
fn compile_time_syntax_lowers_to_error_expressions_until_it_is_supported() {
    // Decision 0009 syntax is not lowered yet (#126): a `comptime`
    // expression is an error expression, and a body with statements has an
    // error tail that spans the statements and the tail expression.
    let (sources, ast) = lower_text(
        "function main() ~> I32 { comptime answer() }\nfunction f() ~> I32 { f(comptime g()) }",
    );
    let texts: Vec<_> = provenance_texts(&sources, &ast)
        .into_iter()
        .map(|(_, text)| text)
        .collect();
    assert_eq!(texts[6], "comptime answer()");
    assert_eq!(&texts[12..], ["f(comptime g())", "f", "comptime g()"]);
    assert_eq!(
        tail_of("function main() ~> I32 { comptime answer() }"),
        Expr::Error
    );

    let text =
        "function main() ~> I32 {\n    comptime let value = answer();\n    comptime value\n}";
    let (sources, ast) = lower_text(text);
    let texts: Vec<_> = provenance_texts(&sources, &ast)
        .into_iter()
        .map(|(_, text)| text)
        .collect();
    assert_eq!(
        texts[6],
        "comptime let value = answer();\n    comptime value"
    );
    assert_eq!(texts.len(), 7);
    assert_eq!(tail_of(text), Expr::Error);
}
