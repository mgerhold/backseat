//! Tests of the lowering from the CST to the AST: AST dumps of the reference
//! programs and of erroneous inputs (compared with reviewed `insta`
//! snapshots in `tests/snapshots/`), provenance, integer literal values,
//! robustness against every prefix of the reference programs and deeply
//! nested expressions; compile-time blocks, expression statements, the unit
//! literal and token-sequence literals (#203); parameters, extern
//! declarations and unsafe blocks (#251).
#![cfg(test)]

use std::fmt::Write as _;

use backseat_ast::{
    Ast, BindingId, DeclId, DeclPosition, Expr, ExprId, IntValue, NodeId, ParamList, ParamListId,
    Stmt, Token, TokenSequence, TypeExpr, lower,
};
use backseat_base::{LineIndex, SourceMap};
use backseat_syntax::{
    Associativity, Fixity, OperatorEnvironment, SyntaxKind, parse, parse_structure,
    parse_with_environment,
};

/// The Milestone 1 reference program `examples/answer.bs` (decision 0005).
const REFERENCE_PROGRAM: &str = include_str!("../../../examples/answer.bs");

/// The first compile-time reference program of Milestone 2
/// (`examples/comptime-answer.bs`, epic #118).
const COMPTIME_ANSWER_PROGRAM: &str = include_str!("../../../examples/comptime-answer.bs");

/// The second compile-time reference program of Milestone 2
/// (`examples/comptime-let.bs`, epic #118).
const COMPTIME_LET_PROGRAM: &str = include_str!("../../../examples/comptime-let.bs");

/// The first reference program of Milestone 3a, `examples/inject-answer.bs`
/// (decision 0016, Examples).
const INJECT_ANSWER_PROGRAM: &str = include_str!("../../../examples/inject-answer.bs");

/// The second reference program of Milestone 3a, `examples/inject-helper.bs`
/// (decision 0016, Examples).
const INJECT_HELPER_PROGRAM: &str = include_str!("../../../examples/inject-helper.bs");

/// The reference program of Milestone 3a.1 `examples/hi.bs` (decision 0017,
/// Examples; #244).
const HI_PROGRAM: &str = include_str!("../../../examples/hi.bs");

/// The example "Parameters at runtime and at compile time" of decision
/// 0017.
const PICK_PROGRAM: &str = "function pick(first: I32, second: I32) ~> I32 {
    second
}

function main() ~> I32 {
    comptime let chosen = pick(1, 42);
    pick(7, comptime chosen)
}
";

/// The example "A helper with a parameter" of decision 0017.
const PRINT_PROGRAM: &str = "unsafe extern function putchar(c: I32) ~> I32;

function print(c: I32) ~> Unit {
    unsafe {
        putchar(c);
    }
}

function main() ~> I32 {
    print(72);
    print(105);
    print(10);
    0
}
";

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
    render_with(text, &OperatorEnvironment::new())
}

/// An environment with the left-associative infix operators `+` and `*`
/// and the prefix operator `-`, in the groups `Additive < Multiplicative <
/// Negation`.
fn operators() -> OperatorEnvironment {
    let mut environment = OperatorEnvironment::new();
    let additive = environment.add_group("Additive");
    let multiplicative = environment.add_group("Multiplicative");
    let negation = environment.add_group("Negation");
    environment.add_relation(multiplicative, additive).unwrap();
    environment.add_relation(negation, multiplicative).unwrap();
    environment.add_infix("+", additive, Associativity::Left);
    environment.add_infix("*", multiplicative, Associativity::Left);
    environment.add_prefix("-", negation);
    environment
}

/// Parses and lowers `text` with `environment` and returns the source map
/// and the AST.
fn lower_with(text: &str, environment: &OperatorEnvironment) -> (SourceMap, Ast) {
    let mut sources = SourceMap::new();
    let file = sources.add("test.bs", text).unwrap();
    let parse = parse_with_environment(file, text, environment).unwrap();
    let ast = lower(&parse).unwrap();
    (sources, ast)
}

/// Renders the source text, the AST dump and the syntax diagnostics of
/// `text`, parsed with `environment`, for snapshots.
fn render_with(text: &str, environment: &OperatorEnvironment) -> String {
    let mut sources = SourceMap::new();
    let file = sources.add("test.bs", text).unwrap();
    let parse = parse_with_environment(file, text, environment).unwrap();
    let ast = lower(&parse).unwrap();
    let mut output = format!(
        "--- source ---\n{text}\n--- ast ---\n{}",
        ast.dump(&LineIndex::new(text).unwrap())
    );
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
/// The nodes of a parameter list are its parameters, each followed by its
/// name and its type. The nodes of a body are its statements (each
/// followed by the binding of a `comptime let` and the statement's
/// expressions), then the tail's expressions; the body of an unsafe block
/// follows the block. The tokens of a token-sequence literal follow it,
/// labeled with their kinds.
fn provenance_texts(sources: &SourceMap, ast: &Ast) -> Vec<(String, String)> {
    let text = |node: NodeId| {
        let span = ast.provenance(node).unwrap().span().unwrap();
        sources.resolve(span).unwrap().to_owned()
    };
    let mut result = vec![("root".to_owned(), text(file_module(ast).into()))];
    for decl in ast.decls(file_module(ast)) {
        let id = match decl {
            DeclId::Function(id) => id,
            DeclId::ExternFunction(id) => {
                let function = ast.extern_function(id).unwrap();
                result.push((id.to_string(), text(id.into())));
                if let Some(span) = function.unsafe_span() {
                    result.push((
                        format!("{id} unsafe"),
                        sources.resolve(span).unwrap().to_owned(),
                    ));
                }
                if let Some(name) = function.name() {
                    let span = name.provenance().span().unwrap();
                    result.push((
                        format!("{id} name"),
                        sources.resolve(span).unwrap().to_owned(),
                    ));
                }
                param_texts(sources, ast, function.params(), &mut result);
                let return_type = function.return_type();
                result.push((return_type.to_string(), text(return_type.into())));
                continue;
            }
            DeclId::ComptimeBlock(id) => {
                result.push((id.to_string(), text(id.into())));
                let body = ast.comptime_block(id).unwrap().body();
                body_texts(sources, ast, body, &mut result);
                continue;
            }
            // The classes of Milestone 3b have tests of their own
            // (`classes.rs`).
            DeclId::Class(id) => panic!("unexpected class {id}"),
        };
        let function = ast.function(id).unwrap();
        result.push((id.to_string(), text(id.into())));
        if let Some(name) = function.name() {
            let span = name.provenance().span().unwrap();
            result.push((
                format!("{id} name"),
                sources.resolve(span).unwrap().to_owned(),
            ));
        }
        param_texts(sources, ast, function.params(), &mut result);
        let return_type = function.return_type();
        result.push((return_type.to_string(), text(return_type.into())));
        body_texts(sources, ast, function.body(), &mut result);
    }
    result
}

/// Appends the labels and texts of the parameter list `params` and its
/// nodes to `result` (see [`provenance_texts`]).
fn param_texts(
    sources: &SourceMap,
    ast: &Ast,
    params: ParamListId,
    result: &mut Vec<(String, String)>,
) {
    let text = |node: NodeId| {
        let span = ast.provenance(node).unwrap().span().unwrap();
        sources.resolve(span).unwrap().to_owned()
    };
    result.push((params.to_string(), text(params.into())));
    for &id in ast.param_list(params).unwrap().params() {
        let param = ast.param(id).unwrap();
        result.push((id.to_string(), text(id.into())));
        if let Some(name) = param.name() {
            let span = name.provenance().span().unwrap();
            result.push((
                format!("{id} name"),
                sources.resolve(span).unwrap().to_owned(),
            ));
        }
        result.push((param.ty().to_string(), text(param.ty().into())));
    }
}

/// Appends the labels and texts of the body `body` and its nodes to
/// `result` (see [`provenance_texts`]).
fn body_texts(
    sources: &SourceMap,
    ast: &Ast,
    body: backseat_ast::BlockId,
    result: &mut Vec<(String, String)>,
) {
    let text = |node: NodeId| {
        let span = ast.provenance(node).unwrap().span().unwrap();
        sources.resolve(span).unwrap().to_owned()
    };
    result.push((body.to_string(), text(body.into())));
    let block = ast.block(body).unwrap();
    let mut roots: Vec<ExprId> = Vec::new();
    for &statement in block.statements() {
        result.push((statement.to_string(), text(statement.into())));
        let statement = ast.stmt(statement).unwrap();
        if let Stmt::ComptimeLet { binding, .. } = statement {
            result.push((binding.to_string(), text((*binding).into())));
        }
        roots.push(statement.expr());
    }
    roots.extend(block.tail());
    for root in roots {
        let mut stack = vec![root];
        while let Some(expr) = stack.pop() {
            result.push((expr.to_string(), text(expr.into())));
            match ast.expr(expr) {
                Some(Expr::Call { callee, args }) => {
                    stack.extend(args.iter().rev());
                    stack.push(*callee);
                }
                Some(Expr::Comptime { operand }) => stack.push(*operand),
                Some(Expr::Unsafe { body }) => body_texts(sources, ast, *body, result),
                Some(Expr::TokenSequence(tokens)) => {
                    for token in tokens.tokens() {
                        result.push((
                            format!("{:?}", token.kind()),
                            sources.resolve(token.span()).unwrap().to_owned(),
                        ));
                    }
                }
                _ => {}
            }
        }
    }
}

/// The `(label, text)` pairs of `expected` as owned strings.
fn owned(expected: &[(&str, &str)]) -> Vec<(String, String)> {
    expected
        .iter()
        .map(|&(label, text)| (label.to_owned(), text.to_owned()))
        .collect()
}

/// The byte range of the provenance span of `node`.
fn range_of(ast: &Ast, node: impl Into<NodeId>) -> (u32, u32) {
    let range = ast.provenance(node).unwrap().span().unwrap().range();
    (u32::from(range.start()), u32::from(range.end()))
}

/// The binding of the first statement of the `n`-th function of `ast`.
fn first_binding(ast: &Ast, n: usize) -> BindingId {
    let (_, function) = ast.functions(file_module(ast)).nth(n).unwrap();
    let statement = ast.block(function.body()).unwrap().statements()[0];
    let Some(Stmt::ComptimeLet { binding, .. }) = ast.stmt(statement) else {
        panic!("the first statement is not a `comptime let`")
    };
    *binding
}

/// The expression of the tail of the only function of `text`.
fn tail_of(text: &str) -> Expr {
    let (_, ast) = lower_text(text);
    let (_, function) = ast.functions(file_module(&ast)).next().unwrap();
    let tail = ast.block(function.body()).unwrap().tail().unwrap();
    ast.expr(tail).unwrap().clone()
}

/// The value of the literal `literal` as the tail of a function.
fn literal_value(literal: &str) -> Option<IntValue> {
    match tail_of(&format!("function main() ~> I32 {{ {literal} }}")) {
        Expr::IntLiteral(value) => Some(value),
        Expr::Error => None,
        other @ (Expr::Name(_)
        | Expr::Call { .. }
        | Expr::Comptime { .. }
        | Expr::Unsafe { .. }
        | Expr::Unit
        | Expr::TokenSequence(_)
        | Expr::Path { .. }
        | Expr::Class(_)
        | Expr::Group { .. }
        | Expr::Operator { .. }) => {
            panic!("unexpected expression {other:?}")
        }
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
    for program in [
        REFERENCE_PROGRAM,
        RICH_PROGRAM,
        COMPTIME_ANSWER_PROGRAM,
        COMPTIME_LET_PROGRAM,
    ] {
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
    let (_, function) = ast.functions(file_module(&ast)).next().unwrap();
    let tail = ast.block(function.body()).unwrap().tail().unwrap();
    assert_eq!(ast.expr(tail), Some(&Expr::Error));

    let (_, ast) = lower_text("function");
    let (_, function) = ast.functions(file_module(&ast)).next().unwrap();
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
        let (_, function) = ast.functions(file_module(&ast)).next().unwrap();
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
        assert!(ast.dump(&LineIndex::new(&text).unwrap()).lines().count() > 2);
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
        .functions(file_module(&ast))
        .map(|(_, function)| {
            let tail = ast.block(function.body()).unwrap().tail();
            tail.map(|tail| ast.expr(tail).unwrap().clone())
        })
        .collect();
    assert_eq!(tails, [Some(Expr::Error), None]);
}

#[test]
fn compile_time_reference_programs() {
    insta::assert_snapshot!(render_all(&[COMPTIME_ANSWER_PROGRAM, COMPTIME_LET_PROGRAM]));
}

#[test]
fn erroneous_statements() {
    insta::assert_snapshot!(render_all(&[
        // Missing name, initializer, `;` and `=`.
        "function main() ~> I32 {\n    comptime let = answer();\n    comptime value\n}",
        "function main() ~> I32 {\n    comptime let value = ;\n    comptime value\n}",
        "function main() ~> I32 {\n    comptime let value = answer()\n    comptime value\n}",
        "function main() ~> I32 {\n    comptime let value answer();\n    comptime value\n}",
        // Everything after `let` is missing.
        "function main() ~> I32 { comptime let }",
        // The statement ends before an unexpected token.
        "function main() ~> I32 { comptime let x = 1 + 2; comptime x }",
        // A stray `;` after a statement and after the tail expression.
        "function main() ~> I32 { comptime let x = 1;; comptime x }",
        "function main() ~> I32 { comptime let x = 1; comptime x; }",
        // A body of only statements, and an unclosed body.
        "function main() ~> I32 { comptime let x = 1; comptime let y = x; }",
        "function main() ~> I32 { comptime let x = 1;",
        // A runtime `let` is not a statement.
        "function main() ~> I32 {\n    let value = 42;\n    value\n}",
    ]));
}

#[test]
fn erroneous_compile_time_expressions() {
    insta::assert_snapshot!(render_all(&[
        // Missing operands.
        "function main() ~> I32 { comptime }",
        "function main() ~> I32 { f(comptime) }",
        "function main() ~> I32 { comptime ) }",
        // A compile-time block is not supported.
        "function main() ~> I32 { comptime { answer() } }",
        // Nested `comptime` is reported by the parser but lowered.
        "function main() ~> I32 { comptime comptime f(comptime g()) }",
        "function main() ~> I32 { comptime let x = comptime f(); comptime x }",
        // A compile-time argument, and an incomplete operand.
        "function main() ~> I32 { f(comptime g(), 1) }",
        "function main() ~> I32 { comptime f(",
    ]));
}

#[test]
fn provenance_of_compile_time_nodes_is_their_source_text() {
    let (sources, ast) = lower_text(COMPTIME_LET_PROGRAM);
    let expected = owned(&[
        ("root", COMPTIME_LET_PROGRAM),
        ("fn0", "function answer() ~> I32 {\n    42\n}"),
        ("fn0 name", "answer"),
        ("params0", "()"),
        ("type0", "I32"),
        ("block0", "{\n    42\n}"),
        ("expr0", "42"),
        (
            "fn1",
            "function main() ~> I32 {\n    comptime let value = answer();\n    comptime value\n}",
        ),
        ("fn1 name", "main"),
        ("params1", "()"),
        ("type1", "I32"),
        (
            "block1",
            "{\n    comptime let value = answer();\n    comptime value\n}",
        ),
        ("stmt0", "comptime let value = answer();"),
        ("binding0", "value"),
        ("expr2", "answer()"),
        ("expr1", "answer"),
        ("expr4", "comptime value"),
        ("expr3", "value"),
    ]);
    assert_eq!(provenance_texts(&sources, &ast), expected);

    // The name of a binding has the provenance of the binding.
    let binding = first_binding(&ast, 1);
    let name = ast.binding(binding).unwrap().name().unwrap();
    assert_eq!(name.text(), "value");
    assert_eq!(name.provenance(), ast.provenance(binding).unwrap());

    let (sources, ast) = lower_text(COMPTIME_ANSWER_PROGRAM);
    let texts = provenance_texts(&sources, &ast);
    assert_eq!(
        &texts[12..],
        owned(&[
            ("expr3", "comptime answer()"),
            ("expr2", "answer()"),
            ("expr1", "answer"),
        ])
    );
}

#[test]
fn missing_parts_of_compile_time_syntax_have_empty_spans() {
    // Each missing part is an empty span directly after the last
    // non-trivia element before it.
    let statement_parts = |text: &str| {
        let (_, ast) = lower_text(text);
        let (_, function) = ast.functions(file_module(&ast)).next().unwrap();
        let statement = ast.block(function.body()).unwrap().statements()[0];
        let Some(Stmt::ComptimeLet {
            binding,
            initializer,
        }) = ast.stmt(statement).cloned()
        else {
            panic!("the first statement is not a `comptime let`")
        };
        let name = ast
            .binding(binding)
            .unwrap()
            .name()
            .map(|name| name.text().to_owned());
        (
            name,
            range_of(&ast, binding),
            ast.expr(initializer).unwrap().clone(),
            range_of(&ast, initializer),
            range_of(&ast, statement),
        )
    };
    // `function main() ~> I32 { ` is 25 bytes long, `comptime let` ends at
    // 37.
    assert_eq!(
        statement_parts("function main() ~> I32 { comptime let = 1; 2 }"),
        (
            None,
            (37, 37),
            Expr::IntLiteral(IntValue::from(1)),
            (40, 41),
            (25, 42)
        )
    );
    assert_eq!(
        statement_parts("function main() ~> I32 { comptime let /* c */ 1; 2 }"),
        (
            None,
            (37, 37),
            Expr::IntLiteral(IntValue::from(1)),
            (46, 47),
            (25, 48)
        )
    );
    assert_eq!(
        statement_parts("function main() ~> I32 { comptime let x = /* c */ ; 2 }"),
        (
            Some("x".to_owned()),
            (38, 39),
            Expr::Error,
            (41, 41),
            (25, 51)
        )
    );
    assert_eq!(
        statement_parts("function main() ~> I32 { comptime let }"),
        (None, (37, 37), Expr::Error, (37, 37), (25, 37))
    );
    // Without `;`, the statement is incomplete, and its initializer is an
    // error over the initializer's source.
    assert_eq!(
        statement_parts("function main() ~> I32 { comptime let x = f() comptime x }"),
        (
            Some("x".to_owned()),
            (38, 39),
            Expr::Error,
            (42, 45),
            (25, 45)
        )
    );

    // A missing operand is an error directly after `comptime`.
    let (_, ast) = lower_text("function main() ~> I32 { comptime /* c */ }");
    let (_, function) = ast.functions(file_module(&ast)).next().unwrap();
    let tail = ast.block(function.body()).unwrap().tail().unwrap();
    let Some(&Expr::Comptime { operand }) = ast.expr(tail) else {
        panic!("expected a compile-time expression");
    };
    assert_eq!(ast.expr(operand), Some(&Expr::Error));
    assert_eq!(range_of(&ast, operand), (33, 33));
    assert_eq!(range_of(&ast, tail), (25, 33));
}

#[test]
fn deeply_nested_compile_time_expressions_lower() {
    // A compile-time expression adds one level to the tree's height, so
    // 255 of them around a name are within the parser's depth limit (and
    // reported as nested `comptime`).
    let text = format!("function main() ~> I32 {{ {}x }}", "comptime ".repeat(255));
    let (_, ast) = lower_text(&text);
    let (_, function) = ast.functions(file_module(&ast)).next().unwrap();
    let mut current = ast.block(function.body()).unwrap().tail().unwrap();
    let mut depth = 0;
    while let Some(Expr::Comptime { operand }) = ast.expr(current) {
        depth += 1;
        current = *operand;
    }
    assert_eq!(depth, 255);
    assert_eq!(ast.expr(current), Some(&Expr::Name("x".into())));
    // The dump traverses the AST without recursion as well.
    assert!(ast.dump(&LineIndex::new(&text).unwrap()).lines().count() > 255);
}

#[test]
fn milestone_3a_reference_programs() {
    insta::assert_snapshot!(render_all(&[INJECT_ANSWER_PROGRAM, INJECT_HELPER_PROGRAM]));
}

#[test]
fn compile_time_blocks_and_statements() {
    insta::assert_snapshot!(render_all(&[
        // Blocks before, between and after functions; an empty block, one
        // with only a comment and one with a tail expression.
        "comptime { }\nfunction f() ~> I32 { 1 }\ncomptime {\n    // nothing\n}\n\
         comptime { f(); g(f()); h() }\n",
        // Expression statements of every kind of expression in a body,
        // mixed with `comptime let`, with and without a tail.
        "function main() ~> I32 {\n    42;\n    comptime let x = f();\n    f;\n    g(x);\n    \
         comptime h();\n    unit;\n    `{ y }`;\n    0\n}",
        "function main() ~> I32 { f(); }",
        // The unit literal as a tail, an argument and an operand.
        "function f() ~> Unit { unit }\nfunction g() ~> I32 { h(unit, comptime unit) }",
    ]));
}

#[test]
fn token_sequence_literals() {
    insta::assert_snapshot!(render_all(&[
        // Empty, with trivia and comments, nested, with braces and with a
        // `comptime` that is not nested compile-time code.
        "function f() ~> I32 { `{}` }",
        "function f() ~> I32 { `{ a /* b */\n  // c\n}` }",
        "function f() ~> I32 { `{ `{ x }` { comptime y } ( }` }",
        // As an argument, a statement and in a block.
        "comptime { inject(`{ function g() ~> I32 { 1 } }`); `{ }`; }",
    ]));
}

#[test]
fn erroneous_milestone_3a_syntax() {
    insta::assert_snapshot!(render_all(&[
        // A `comptime` among the declarations without `{` is not a block.
        "comptime answer();\nfunction main() ~> I32 { 0 }",
        // An unclosed block, an unclosed block body and a statement
        // without `;` before `}`... and the first problem in a block.
        "function main() ~> I32 { 0 }\ncomptime {\n    f();",
        "comptime { f() g(); h(); }",
        // Bindings and nested `comptime` in a block.
        "comptime { comptime let x = 1; f(); }",
        "comptime { f(); comptime g(); }",
        // An empty statement, and a block in a body.
        "comptime { f();; }",
        "function main() ~> I32 { comptime { f(); } 0 }",
        // An unclosed token sequence, and one after a complete expression.
        "function main() ~> I32 { f(`{ x ) }",
        "function main() ~> I32 { f() `{ x }` }",
        "comptime { `{ x }",
        // `unit` where a name is expected.
        "function unit() ~> I32 { 0 }",
    ]));
}

#[test]
fn provenance_of_milestone_3a_nodes_is_their_source_text() {
    let (sources, ast) = lower_text(INJECT_HELPER_PROGRAM);
    let literal = "`{\n        function answer() ~> I32 {\n            42\n        }\n    }`";
    let call = format!("inject({literal})");
    let statement = format!("{call};");
    let block = format!("{{\n    {statement}\n}}");
    let function = format!("function emit() ~> Unit {block}");
    let expected = owned(&[
        ("root", INJECT_HELPER_PROGRAM),
        ("fn0", function.as_str()),
        ("fn0 name", "emit"),
        ("params0", "()"),
        ("type0", "Unit"),
        ("block0", block.as_str()),
        ("stmt0", statement.as_str()),
        ("expr2", call.as_str()),
        ("expr0", "inject"),
        ("expr1", literal),
        ("Whitespace", "\n        "),
        ("FunctionKw", "function"),
        ("Whitespace", " "),
        ("Ident", "answer"),
        ("LParen", "("),
        ("RParen", ")"),
        ("Whitespace", " "),
        ("Arrow", "~>"),
        ("Whitespace", " "),
        ("Ident", "I32"),
        ("Whitespace", " "),
        ("LBrace", "{"),
        ("Whitespace", "\n            "),
        ("IntLiteral", "42"),
        ("Whitespace", "\n        "),
        ("RBrace", "}"),
        ("Whitespace", "\n    "),
        ("comptime0", "comptime {\n    emit();\n}"),
        ("block1", "{\n    emit();\n}"),
        ("stmt1", "emit();"),
        ("expr4", "emit()"),
        ("expr3", "emit"),
        ("fn1", "function main() ~> I32 {\n    answer()\n}"),
        ("fn1 name", "main"),
        ("params1", "()"),
        ("type1", "I32"),
        ("block2", "{\n    answer()\n}"),
        ("expr6", "answer()"),
        ("expr5", "answer"),
    ]);
    assert_eq!(provenance_texts(&sources, &ast), expected);
}

#[test]
fn the_file_root_lists_functions_and_blocks_in_source_order() {
    let (_, ast) = lower_text(INJECT_ANSWER_PROGRAM);
    let decls: Vec<_> = ast.decls(file_module(&ast)).collect();
    let (main, _) = ast.functions(file_module(&ast)).next().unwrap();
    let (block, _) = ast.comptime_blocks(file_module(&ast)).next().unwrap();
    assert_eq!(decls, [DeclId::from(main), DeclId::from(block)]);
    assert_eq!(ast.parent(block), Some(NodeId::Module(file_module(&ast))));
}

#[test]
fn token_sequences_keep_kind_text_and_span_of_every_token() {
    let text = "function f() ~> I32 { `{ a\t`{ b }` { } }` }";
    let (sources, _) = lower_text(text);
    let tail = tail_of(text);
    let Expr::TokenSequence(tokens) = tail else {
        panic!("{tail:?}")
    };
    let shown: Vec<_> = tokens
        .tokens()
        .iter()
        .map(|token| {
            (
                token.kind(),
                token.text().to_owned(),
                sources.resolve(token.span()).unwrap().to_owned(),
            )
        })
        .collect();
    let expected: Vec<_> = [
        (SyntaxKind::Whitespace, " "),
        (SyntaxKind::Ident, "a"),
        (SyntaxKind::Whitespace, "\t"),
        (SyntaxKind::TokensOpen, "`{"),
        (SyntaxKind::Whitespace, " "),
        (SyntaxKind::Ident, "b"),
        (SyntaxKind::Whitespace, " "),
        (SyntaxKind::TokensClose, "}`"),
        (SyntaxKind::Whitespace, " "),
        (SyntaxKind::LBrace, "{"),
        (SyntaxKind::Whitespace, " "),
        (SyntaxKind::RBrace, "}"),
        (SyntaxKind::Whitespace, " "),
    ]
    .into_iter()
    .map(|(kind, text)| (kind, text.to_owned(), text.to_owned()))
    .collect();
    assert_eq!(shown, expected);
    // A token is plain data of its literal.
    let first = Token::new(SyntaxKind::Ident, "a", tokens.tokens()[1].span());
    assert_eq!(tokens.tokens()[1], first);
    assert_eq!(TokenSequence::default().tokens(), []);
}

#[test]
fn an_unclosed_token_sequence_is_an_error_expression() {
    // The literal extends to the end of the file and swallows the `}`.
    assert_eq!(tail_of("function f() ~> I32 { `{ x }"), Expr::Error);
}

#[test]
fn every_prefix_of_the_milestone_3a_reference_programs_lowers() {
    for program in [INJECT_ANSWER_PROGRAM, INJECT_HELPER_PROGRAM] {
        for end in 0..=program.len() {
            let text = program.get(..end).unwrap();
            let (_, ast) = lower_text(text);
            assert!(
                ast.dump(&LineIndex::new(text).unwrap())
                    .starts_with("file @ file #0 0.."),
                "{text:?}"
            );
        }
    }
}

/// The tokens of the literal in `comptime { inject(`{ … }`); }`, the first block of `ast`.
fn injected_tokens(ast: &Ast) -> TokenSequence {
    let (_, block) = ast.comptime_blocks(file_module(ast)).next().unwrap();
    let body = ast.block(block.body()).unwrap();
    let Some(Expr::Call { args, .. }) = ast.expr(ast.stmt(body.statements()[0]).unwrap().expr())
    else {
        panic!("a call expected");
    };
    let Some(Expr::TokenSequence(tokens)) = ast.expr(args.as_slice()[0]) else {
        panic!("a literal expected");
    };
    tokens.clone()
}

#[test]
fn injected_declarations_are_lowered_detached_with_injected_provenance() {
    let text = "function main() ~> I32 { answer() }
                comptime {
    inject(`{ function answer() ~> I32 { comptime 42 }
                function two() ~> Unit { unit } }`);
}
";
    let mut sources = SourceMap::new();
    let file = sources.add("test.bs", text).unwrap();
    let mut ast = lower(&parse(file, text).unwrap()).unwrap();
    let tokens = injected_tokens(&ast);
    let start = tokens.tokens()[0].span().range().start();
    let injected = backseat_syntax::parse_tokens(
        file,
        start,
        tokens
            .tokens()
            .iter()
            .map(|token| (token.kind(), token.text())),
        &OperatorEnvironment::new(),
    )
    .unwrap();
    assert!(injected.diagnostics().is_empty());
    let (block, _) = ast.comptime_blocks(file_module(&ast)).next().unwrap();
    let call = sources.add("other.bs", "x").unwrap();
    let call = backseat_base::Span::new(call, backseat_base::TextRange::default());
    let before = ast.decls(file_module(&ast)).count();
    let functions: Vec<_> = backseat_ast::lower_injected(
        &injected,
        &mut ast,
        backseat_ast::Origin::Block(block),
        call,
        &[],
    )
    .unwrap()
    .into_iter()
    .map(|decl| match decl {
        DeclId::Function(id) => id,
        other @ (DeclId::ExternFunction(_) | DeclId::Class(_) | DeclId::ComptimeBlock(_)) => {
            panic!("a function expected: {other}")
        }
    })
    .collect();
    assert_eq!(functions.len(), 2);
    // Detached: the file root is unchanged.
    assert_eq!(ast.decls(file_module(&ast)).count(), before);
    let names: Vec<&str> = functions
        .iter()
        .map(|&id| ast.function(id).unwrap().name().unwrap().text())
        .collect();
    assert_eq!(names, ["answer", "two"]);
    for &id in &functions {
        assert_eq!(ast.parent(id), None);
        let function = ast.function(id).unwrap();
        // Every node has injected provenance with the span of its tokens in the file.
        let nodes: [NodeId; 4] = [
            id.into(),
            function.params().into(),
            function.return_type().into(),
            function.body().into(),
        ];
        for node in nodes {
            let provenance = ast.provenance(node).unwrap();
            assert_eq!(
                provenance.injection(),
                Some((backseat_ast::Origin::Block(block), call))
            );
            assert!(provenance.span().is_some());
        }
        assert_eq!(
            function.name().unwrap().provenance().injection(),
            Some((backseat_ast::Origin::Block(block), call))
        );
    }
    let answer = ast.function(functions[0]).unwrap();
    let span = ast.provenance(functions[0]).unwrap().span().unwrap();
    assert_eq!(
        sources.resolve(span).unwrap(),
        "function answer() ~> I32 { comptime 42 }"
    );
    let name_span = answer.name().unwrap().provenance().span().unwrap();
    assert_eq!(sources.resolve(name_span).unwrap(), "answer");
    let tail = ast.block(answer.body()).unwrap().tail().unwrap();
    let Some(Expr::Comptime { operand }) = ast.expr(tail) else {
        panic!("a compile-time expression expected");
    };
    let operand_span = ast.provenance(*operand).unwrap().span().unwrap();
    assert_eq!(sources.resolve(operand_span).unwrap(), "42");
}

#[test]
fn injected_compile_time_blocks_are_not_lowered() {
    let text = "comptime { inject(`{ comptime { } function f() ~> Unit { } }`); }";
    let mut sources = SourceMap::new();
    let file = sources.add("test.bs", text).unwrap();
    let mut ast = lower(&parse(file, text).unwrap()).unwrap();
    let tokens = injected_tokens(&ast);
    let injected = backseat_syntax::parse_tokens(
        file,
        tokens.tokens()[0].span().range().start(),
        tokens
            .tokens()
            .iter()
            .map(|token| (token.kind(), token.text())),
        &OperatorEnvironment::new(),
    )
    .unwrap();
    let (block, _) = ast.comptime_blocks(file_module(&ast)).next().unwrap();
    let call = ast.provenance(block).unwrap().span().unwrap();
    let blocks = ast.comptime_blocks(file_module(&ast)).count();
    let functions = backseat_ast::lower_injected(
        &injected,
        &mut ast,
        backseat_ast::Origin::Block(block),
        call,
        &[],
    )
    .unwrap();
    assert_eq!(functions.len(), 1);
    assert_eq!(ast.comptime_blocks(file_module(&ast)).count(), blocks);
}

#[test]
fn the_dump_marks_injected_functions_with_their_origin_and_blocks_with_notes() {
    let text = "function main() ~> I32 { answer() }\n\ncomptime {\n    inject(`{ function answer() ~> I32 { 42 } }`);\n}\n";
    let mut sources = SourceMap::new();
    let file = sources.add("test.bs", text).unwrap();
    let mut ast = lower(&parse(file, text).unwrap()).unwrap();
    let tokens = injected_tokens(&ast);
    let injected = backseat_syntax::parse_tokens(
        file,
        tokens.tokens()[0].span().range().start(),
        tokens
            .tokens()
            .iter()
            .map(|token| (token.kind(), token.text())),
        &OperatorEnvironment::new(),
    )
    .unwrap();
    let (block, _) = ast.comptime_blocks(file_module(&ast)).next().unwrap();
    let start = u32::try_from(text.find("inject").unwrap()).unwrap();
    let end = u32::try_from(text.find(");").unwrap()).unwrap() + 1;
    let call = backseat_base::Span::new(
        file,
        backseat_base::TextRange::new(start.into(), end.into()),
    );
    let [DeclId::Function(answer)] = backseat_ast::lower_injected(
        &injected,
        &mut ast,
        backseat_ast::Origin::Block(block),
        call,
        &[],
    )
    .unwrap()[..] else {
        panic!("one function expected");
    };
    ast.begin(first_module(&ast)).unwrap();
    ast.insert_decl(answer.into(), DeclPosition::After(block.into()))
        .unwrap();
    ast.commit().unwrap();

    let lines = LineIndex::new(text).unwrap();
    let (main, _) = ast.functions(file_module(&ast)).next().unwrap();
    assert_eq!(ast.injection_origin(main, &lines), None);
    assert_eq!(
        ast.injection_origin(answer, &lines).as_deref(),
        Some("comptime@3:1 at 4:5")
    );
    // Positions outside the line index are unknown.
    assert_eq!(
        ast.injection_origin(answer, &LineIndex::new("").unwrap())
            .as_deref(),
        Some("comptime@?:? at ?:?")
    );
    // The dumps show the origin after `injected by`.
    assert_eq!(ast.injection_note(main, &lines), None);
    assert_eq!(
        ast.injection_note(answer, &lines).as_deref(),
        Some("injected by comptime@3:1 at 4:5")
    );

    let dump = ast.dump(&lines);
    let marked: Vec<&str> = dump
        .lines()
        .filter(|line| line.contains("injected by"))
        .collect();
    assert_eq!(
        marked,
        ["  function: fn1 @ 62..93 injected by comptime@3:1 at 4:5"]
    );
    assert!(
        dump.contains("  comptime block: comptime0 comptime@3:1 @ 37..100\n"),
        "{dump}"
    );
    // Only the lines of the blocks get notes; the rest of the dump is the same.
    let noted = ast.dump_with_notes(
        &lines,
        |id| (id == block.into()).then(|| "committed".to_owned()),
        |_| Vec::new(),
    );
    assert_eq!(
        noted,
        dump.replace(
            "comptime@3:1 @ 37..100\n",
            "comptime@3:1 @ 37..100 committed\n"
        )
    );
}

#[test]
fn milestone_3a1_reference_programs() {
    // The reference program of #244 and the examples `pick` and `print` of decision 0017.
    insta::assert_snapshot!(render_all(&[HI_PROGRAM, PICK_PROGRAM, PRINT_PROGRAM]));
}

#[test]
fn erroneous_milestone_3a1_syntax() {
    insta::assert_snapshot!(render_all(&[
        // An extern declaration without `unsafe` and an unsafe function (decision 0017, §3, §4).
        "extern function f() ~> I32;\nunsafe function g() ~> I32 { 0 }",
        // A parameter without a type, a parameter list that starts with `:`, and erroneous
        // segments next to valid parameters.
        "function h(x) ~> I32 { 0 }\nfunction k(: I32) ~> I32 { 0 }",
        "function m(a: , b: I32, 3, c d: I32,) ~> I32 { 0 }\nfunction n(a: I32,,) ~> I32 { 0 }",
        // Extern declarations with a body, with missing parts, or with a missing type name.
        "unsafe extern function p(x: I32) ~> I32 { 0 }\nunsafe extern function q",
        "unsafe extern function r() ~> ;\nunsafe extern function s ~> I32;",
        // Unsafe blocks without `{`, with a call suffix (a valid call since #510, which made unsafe
        // blocks primaries), nested and unclosed.
        "function main() ~> I32 { unsafe 0 }\nfunction t() ~> I32 { unsafe { f }() }",
        "function u() ~> I32 { unsafe { unsafe { 0 } } }\nfunction v() ~> I32 { unsafe { 1",
    ]));
}

#[test]
fn erroneous_milestone_3a1_syntax_keeps_its_structure() {
    // An extern declaration without `unsafe` (E0052) has no `unsafe` span.
    let (_, ast) = lower_text("extern function f() ~> I32;");
    let (_, function) = ast.extern_functions(file_module(&ast)).next().unwrap();
    assert_eq!(function.name().unwrap().text(), "f");
    assert_eq!(function.unsafe_span(), None);
    assert_eq!(
        ast.type_expr(function.return_type()),
        Some(&TypeExpr::Name("I32".into()))
    );

    // An unsafe function (E0023) is an ordinary function.
    let (_, ast) = lower_text("unsafe function g() ~> I32 { 0 }");
    assert_eq!(ast.extern_functions(file_module(&ast)).count(), 0);
    let (_, function) = ast.functions(file_module(&ast)).next().unwrap();
    assert_eq!(function.name().unwrap().text(), "g");

    // A parameter without a type has the error type, one without a name has the name `None`.
    let (_, ast) = lower_text("function h(x) ~> I32 { 0 }\nfunction k(: I32) ~> I32 { 0 }");
    let params: Vec<_> = ast
        .functions(file_module(&ast))
        .map(|(_, function)| {
            let [param] = ast.param_list(function.params()).unwrap().params()[..] else {
                panic!("one parameter expected");
            };
            let param = ast.param(param).unwrap();
            (
                param.name().map(|name| name.text().to_owned()),
                ast.type_expr(param.ty()).unwrap().clone(),
            )
        })
        .collect();
    assert_eq!(
        params,
        [
            (Some("x".to_owned()), TypeExpr::Error),
            (None, TypeExpr::Error)
        ]
    );

    // An unsafe block without `{` is an error expression.
    assert_eq!(tail_of("function main() ~> I32 { unsafe 0 }"), Expr::Error);
}

#[test]
fn milestone_3a1_nodes_have_the_spans_of_their_source() {
    let (sources, ast) = lower_text(
        "unsafe extern function putchar(c: I32) ~> I32;\n\
         function main(x: I32,) ~> I32 { unsafe { putchar(x); 0 } }",
    );
    assert_eq!(
        provenance_texts(&sources, &ast),
        owned(&[
            (
                "root",
                "unsafe extern function putchar(c: I32) ~> I32;\n\
                 function main(x: I32,) ~> I32 { unsafe { putchar(x); 0 } }"
            ),
            ("extern0", "unsafe extern function putchar(c: I32) ~> I32;"),
            ("extern0 unsafe", "unsafe"),
            ("extern0 name", "putchar"),
            ("params0", "(c: I32)"),
            ("param0", "c: I32"),
            ("param0 name", "c"),
            ("type0", "I32"),
            ("type1", "I32"),
            (
                "fn0",
                "function main(x: I32,) ~> I32 { unsafe { putchar(x); 0 } }"
            ),
            ("fn0 name", "main"),
            ("params1", "(x: I32,)"),
            ("param1", "x: I32"),
            ("param1 name", "x"),
            ("type2", "I32"),
            ("type3", "I32"),
            ("block1", "{ unsafe { putchar(x); 0 } }"),
            ("expr4", "unsafe { putchar(x); 0 }"),
            ("block0", "{ putchar(x); 0 }"),
            ("stmt0", "putchar(x);"),
            ("expr2", "putchar(x)"),
            ("expr0", "putchar"),
            ("expr1", "x"),
            ("expr3", "0"),
        ])
    );
}

#[test]
fn declarations_have_their_names_and_parameter_lists_their_parameters() {
    let (_, ast) = lower_text(
        "unsafe extern function putchar(c: I32) ~> I32;\n\
         function pick(first: I32, second: I32) ~> I32 { second }\n\
         comptime { }\n\
         function (x: I32) ~> I32 { x }",
    );
    let decls: Vec<DeclId> = ast.decls(file_module(&ast)).collect();
    let names: Vec<_> = decls
        .iter()
        .map(|&decl| ast.decl_name(decl).map(|name| name.text().to_owned()))
        .collect();
    assert_eq!(
        names,
        [
            Some("putchar".to_owned()),
            Some("pick".to_owned()),
            None,
            None
        ]
    );
    let param_names = |list: ParamListId| -> Vec<String> {
        ast.params(list)
            .iter()
            .map(|&param| ast.param(param).unwrap().name().unwrap().text().to_owned())
            .collect()
    };
    let (_, putchar) = ast.extern_functions(file_module(&ast)).next().unwrap();
    assert_eq!(param_names(putchar.params()), ["c"]);
    let (_, pick) = ast.functions(file_module(&ast)).next().unwrap();
    assert_eq!(param_names(pick.params()), ["first", "second"]);
    // A parameter list that does not exist has no parameters.
    let empty = single_file(ast.provenance(file_module(&ast)).unwrap().clone());
    assert_eq!(empty.params(pick.params()), []);
}

#[test]
fn a_parameter_list_without_closing_paren_is_unclosed() {
    let (_, ast) = lower_text(
        "function closed(x: I32) ~> I32 { x }\n\
         function empty() ~> I32 { 0 }\n\
         function missing ~> I32 { 0 }\n\
         function open(x: I32 ~> I32 { x }\n\
         function recovered( ~> I32 { 0 }",
    );
    let lists: Vec<_> = ast
        .functions(file_module(&ast))
        .map(|(_, function)| {
            let list = ast.param_list(function.params()).unwrap();
            (list.params().len(), list.is_closed())
        })
        .collect();
    // A missing parameter list is an empty, closed one. The recovery of the
    // last list turns `~> I32` into an erroneous parameter (#311).
    assert_eq!(
        lists,
        [(1, true), (0, true), (0, true), (1, false), (1, false)]
    );
    // A list created without source is closed.
    assert!(ParamList::default().is_closed());
    assert_eq!(ParamList::default(), ParamList::new());
}

#[test]
fn injected_extern_declarations_are_lowered_with_injected_provenance() {
    // Decision 0017 allows `inject` to generate extern declarations (§3); they are lowered like
    // those of the file, detached and with the provenance of injected declarations.
    let text = "comptime {\n    inject(`{ unsafe extern function putchar(c: I32) ~> I32;\n    function f() ~> Unit { } }`);\n}\n";
    let mut sources = SourceMap::new();
    let file = sources.add("test.bs", text).unwrap();
    let mut ast = lower(&parse(file, text).unwrap()).unwrap();
    let tokens = injected_tokens(&ast);
    let injected = backseat_syntax::parse_tokens(
        file,
        tokens.tokens()[0].span().range().start(),
        tokens
            .tokens()
            .iter()
            .map(|token| (token.kind(), token.text())),
        &OperatorEnvironment::new(),
    )
    .unwrap();
    assert!(injected.diagnostics().is_empty());
    let (block, _) = ast.comptime_blocks(file_module(&ast)).next().unwrap();
    let start = u32::try_from(text.find("inject").unwrap()).unwrap();
    let end = u32::try_from(text.find(");").unwrap()).unwrap() + 1;
    let call = backseat_base::Span::new(
        file,
        backseat_base::TextRange::new(start.into(), end.into()),
    );
    let before = ast.decls(file_module(&ast)).count();
    let decls = backseat_ast::lower_injected(
        &injected,
        &mut ast,
        backseat_ast::Origin::Block(block),
        call,
        &[],
    )
    .unwrap();
    // The declarations in source order, detached.
    let [DeclId::ExternFunction(putchar), DeclId::Function(f)] = decls[..] else {
        panic!("an extern declaration and a function expected: {decls:?}");
    };
    assert_eq!(ast.decls(file_module(&ast)).count(), before);
    assert_eq!(ast.parent(putchar), None);
    assert_eq!(ast.parent(f), None);

    // Every node of the extern declaration has injected provenance with the span of its tokens
    // in the file.
    let function = ast.extern_function(putchar).unwrap();
    let [param] = ast.param_list(function.params()).unwrap().params()[..] else {
        panic!("one parameter expected");
    };
    let nodes: [(NodeId, &str); 5] = [
        (
            putchar.into(),
            "unsafe extern function putchar(c: I32) ~> I32;",
        ),
        (function.params().into(), "(c: I32)"),
        (param.into(), "c: I32"),
        (ast.param(param).unwrap().ty().into(), "I32"),
        (function.return_type().into(), "I32"),
    ];
    for (node, expected) in nodes {
        let provenance = ast.provenance(node).unwrap();
        assert_eq!(
            provenance.injection(),
            Some((backseat_ast::Origin::Block(block), call)),
            "{node}"
        );
        assert_eq!(
            sources.resolve(provenance.span().unwrap()).unwrap(),
            expected
        );
    }
    let name = function.name().unwrap().provenance();
    assert_eq!(
        name.injection(),
        Some((backseat_ast::Origin::Block(block), call))
    );
    assert_eq!(sources.resolve(name.span().unwrap()).unwrap(), "putchar");
    assert_eq!(
        sources.resolve(function.unsafe_span().unwrap()).unwrap(),
        "unsafe"
    );

    // Attached, the dump marks it like an injected function.
    ast.begin(first_module(&ast)).unwrap();
    ast.insert_decl(putchar.into(), DeclPosition::After(block.into()))
        .unwrap();
    ast.commit().unwrap();
    let lines = LineIndex::new(text).unwrap();
    assert_eq!(
        ast.injection_note(putchar, &lines).as_deref(),
        Some("injected by comptime@1:1 at 2:5")
    );
    let dump = ast.dump(&lines);
    let marked: Vec<&str> = dump
        .lines()
        .filter(|line| line.contains("injected by"))
        .collect();
    assert_eq!(
        marked,
        ["  extern function: extern0 @ 25..71 injected by comptime@1:1 at 2:5"]
    );
    assert!(dump.contains("    unsafe @ 25..31\n"), "{dump}");
}

/// The one module of the AST of a single file.
fn file_module(ast: &Ast) -> backseat_ast::ModuleId {
    ast.modules().next().unwrap()
}

/// An AST with one module, with the empty path, whose root has
/// `provenance`: the store of a single file without declarations.
fn single_file(provenance: backseat_ast::Provenance) -> Ast {
    let mut ast = Ast::new();
    ast.add_module(backseat_base::ModulePath::empty(), provenance)
        .unwrap();
    ast
}

/// The first module of `ast` in module-path order, whose transaction a
/// test begins.
fn first_module(ast: &Ast) -> backseat_ast::ModuleId {
    ast.modules().next().unwrap()
}

#[test]
fn operators_and_parentheses() {
    // Decision 0032, §12 and §18: operator applications with symbol and
    // fixity, groups with their inner expression.
    insta::assert_snapshot!(
        [
            "function main() ~> I32 { -a * (b + c) + f((1))(2) }",
            "function main() ~> I32 { comptime let x = (1) + - -2; (comptime x) * ((x)) }",
        ]
        .map(|text| render_with(text, &operators()))
        .join("\n")
    );
}

#[test]
fn erroneous_operators_and_parentheses() {
    insta::assert_snapshot!(
        [
            "function main() ~> I32 { 1 + }",
            "function main() ~> I32 { f(1 +, -) }",
            "function main() ~> I32 { (1 }",
            "function main() ~> I32 { () }",
            "function main() ~> I32 { (1, 2) }",
            "function main() ~> I32 { 1 2 + 3 }",
        ]
        .map(|text| render_with(text, &operators()))
        .join("\n")
    );
}

#[test]
fn operator_and_group_spans() {
    // An operator application spans its operands, a group its parentheses.
    let text = "function main() ~> I32 { -a * (b + c) }";
    let (sources, ast) = lower_with(text, &operators());
    let file = file_module(&ast);
    let (_, function) = ast.functions(file).next().unwrap();
    let tail = ast.block(function.body()).unwrap().tail().unwrap();
    let span_text = |id: ExprId| {
        sources
            .resolve(ast.provenance(id).unwrap().span().unwrap())
            .unwrap()
            .to_owned()
    };
    assert_eq!(span_text(tail), "-a * (b + c)");
    let Some(Expr::Operator {
        symbol,
        fixity,
        operands,
    }) = ast.expr(tail)
    else {
        panic!("expected an operator application");
    };
    assert_eq!((symbol.text(), *fixity), ("*", Fixity::Infix));
    let [negation, group] = operands.as_slice() else {
        panic!("expected two operands");
    };
    assert_eq!(span_text(*negation), "-a");
    assert!(matches!(
        ast.expr(*negation),
        Some(Expr::Operator { fixity: Fixity::Prefix, operands, .. }) if operands.len() == 1
    ));
    assert_eq!(span_text(*group), "(b + c)");
    let Some(Expr::Group { inner }) = ast.expr(*group) else {
        panic!("expected a group");
    };
    assert_eq!(span_text(*inner), "b + c");
    assert_eq!(ast.ungrouped(*group), *inner);
    assert_eq!(ast.ungrouped(*inner), *inner);
}

#[test]
fn deeply_nested_operators_and_parentheses_lower() {
    // The deepest chains and nestings that the parser accepts.
    for body in [
        format!("x{}", " + x".repeat(255)),
        format!("{}x{}", "(".repeat(255), ")".repeat(255)),
        format!("{}x", "- ".repeat(255)),
    ] {
        let text = format!("function main() ~> I32 {{ {body} }}");
        let mut sources = SourceMap::new();
        let file = sources.add("deep.bs", text.as_str()).unwrap();
        let parse = parse_with_environment(file, &text, &operators()).unwrap();
        assert_eq!(parse.diagnostics().as_slice(), []);
        let ast = lower(&parse).unwrap();
        let (_, function) = ast.functions(file_module(&ast)).next().unwrap();
        let mut current = ast.block(function.body()).unwrap().tail().unwrap();
        let mut depth = 0;
        loop {
            current = match ast.expr(current) {
                Some(Expr::Group { inner }) => *inner,
                Some(Expr::Operator { operands, .. }) => operands[0],
                _ => break,
            };
            depth += 1;
        }
        assert_eq!(depth, 255);
        assert_eq!(ast.expr(current), Some(&Expr::Name("x".into())));
        assert!(ast.dump(&LineIndex::new(&text).unwrap()).lines().count() > 255);
    }
}
