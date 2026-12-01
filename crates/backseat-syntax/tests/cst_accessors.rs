//! Tests of the typed CST accessors: they find the parts of complete
//! declarations and expressions and return `None` for the parts that
//! erroneous input lacks.
#![cfg(test)]

use backseat_base::SourceMap;
use backseat_syntax::cst::{
    ArgumentList, AstNode as _, Block, Call, Expr, Function, Literal, NameRef, ParameterList,
    ReturnType, SourceFile, TokenGroup, TypeName,
};
use backseat_syntax::{BackseatLanguage, Parse, SyntaxKind, SyntaxToken, parse, parse_structure};
use rowan::Language as _;

/// The Milestone 1 reference program `examples/answer.bs` (decision 0005).
const REFERENCE_PROGRAM: &str =
    "function answer() ~> I32 {\n    42\n}\n\nfunction main() ~> I32 {\n    answer()\n}\n";

/// Parses `text`.
fn parsed(text: &str) -> Parse {
    let mut sources = SourceMap::new();
    let file = sources.add("test.bs", text).unwrap();
    parse(file, text).unwrap()
}

/// The functions of `text`.
fn functions(text: &str) -> Vec<Function> {
    parsed(text).source_file().functions().collect()
}

/// The text of `token`, if any.
fn text(token: Option<SyntaxToken>) -> Option<String> {
    Some(token?.text().to_owned())
}

/// The texts of the tokens of `group`.
fn group_texts(group: &TokenGroup) -> Vec<String> {
    group
        .tokens()
        .map(|token| token.text().to_owned())
        .collect()
}

#[test]
fn reference_program() {
    let parse = parsed(REFERENCE_PROGRAM);
    let root = parse.source_file();
    assert_eq!(root.syntax().kind(), SyntaxKind::SourceFile);
    assert_eq!(root.syntax().to_string(), REFERENCE_PROGRAM);
    assert_eq!(parse.syntax().green().to_owned(), parse.green().clone());

    let functions: Vec<_> = root.functions().collect();
    let [answer, main] = functions.as_slice() else {
        panic!("expected two functions, got {functions:?}");
    };

    assert_eq!(text(answer.function_kw()), Some("function".to_owned()));
    assert_eq!(text(answer.name()), Some("answer".to_owned()));
    assert_eq!(text(main.name()), Some("main".to_owned()));
    assert_eq!(
        answer.syntax().to_string(),
        "function answer() ~> I32 {\n    42\n}"
    );

    let parameters = answer.parameter_list().unwrap();
    assert_eq!(text(parameters.l_paren()), Some("(".to_owned()));
    assert_eq!(text(parameters.r_paren()), Some(")".to_owned()));

    let return_type = answer.return_type().unwrap();
    assert_eq!(text(return_type.arrow()), Some("~>".to_owned()));
    assert_eq!(
        text(return_type.type_name().unwrap().ident()),
        Some("I32".to_owned())
    );

    let body = answer.body().unwrap();
    assert_eq!(text(body.l_brace()), Some("{".to_owned()));
    assert_eq!(text(body.r_brace()), Some("}".to_owned()));
    assert_eq!(
        group_texts(&body.token_group().unwrap()),
        ["\n    ", "42", "\n"]
    );
    assert_eq!(
        group_texts(&main.body().unwrap().token_group().unwrap()),
        ["\n    ", "answer", "(", ")", "\n"]
    );
}

#[test]
fn empty_file_has_no_functions() {
    assert_eq!(functions(""), []);
    assert_eq!(functions("  // nothing\n"), []);
}

#[test]
fn stray_tokens_are_not_functions() {
    let functions = functions("+ function a() ~> I32 {} } x function b() ~> I32 {}");
    let names: Vec<_> = functions
        .iter()
        .map(|function| text(function.name()))
        .collect();
    assert_eq!(names, [Some("a".to_owned()), Some("b".to_owned())]);
}

#[test]
fn empty_body_has_an_empty_token_group() {
    let [function] = functions("function main() ~> I32 {}").try_into().unwrap();
    let group = function.body().unwrap().token_group().unwrap();
    assert_eq!(group.tokens().count(), 0);
    assert_eq!(group.syntax().text_range().len(), 0.into());
}

#[test]
fn missing_parts_are_none() {
    // Only the keyword.
    let [function] = functions("function").try_into().unwrap();
    assert!(function.function_kw().is_some());
    assert_eq!(function.name(), None);
    assert_eq!(function.parameter_list(), None);
    assert_eq!(function.return_type(), None);
    assert_eq!(function.body(), None);

    // Missing name.
    let [function] = functions("function () ~> I32 {}").try_into().unwrap();
    assert_eq!(function.name(), None);
    assert!(function.parameter_list().is_some());

    // Missing `(` and `)`: no parameter list.
    let [function] = functions("function main ~> I32 {}").try_into().unwrap();
    assert_eq!(function.parameter_list(), None);
    assert!(function.body().is_some());

    // Missing `(`: the parameter list has only `)`.
    let [function] = functions("function main) ~> I32 {}").try_into().unwrap();
    let parameters = function.parameter_list().unwrap();
    assert_eq!(parameters.l_paren(), None);
    assert!(parameters.r_paren().is_some());

    // Missing `)`.
    let [function] = functions("function main( ~> I32 {}").try_into().unwrap();
    assert_eq!(function.parameter_list().unwrap().r_paren(), None);

    // Missing `~>`: the return type has only the type name.
    let [function] = functions("function main() I32 {}").try_into().unwrap();
    let return_type = function.return_type().unwrap();
    assert_eq!(return_type.arrow(), None);
    assert_eq!(
        text(return_type.type_name().unwrap().ident()),
        Some("I32".to_owned())
    );

    // Missing type name.
    let [function] = functions("function main() ~> {}").try_into().unwrap();
    assert_eq!(function.return_type().unwrap().type_name(), None);

    // Missing `~>` and type name: no return type.
    let [function] = functions("function main() {}").try_into().unwrap();
    assert_eq!(function.return_type(), None);
    assert!(function.body().is_some());

    // Unclosed body: no `}`, the group extends to the end of the file.
    let [function] = functions("function main() ~> I32 { 42 // c\n")
        .try_into()
        .unwrap();
    let body = function.body().unwrap();
    assert_eq!(body.r_brace(), None);
    assert_eq!(
        group_texts(&body.token_group().unwrap()),
        [" ", "42", " ", "// c", "\n"]
    );
}

#[test]
fn casts_check_the_kind() {
    let parse = parsed(REFERENCE_PROGRAM);
    let root = parse.syntax();
    let function = root.first_child().unwrap();
    assert!(SourceFile::cast(root.clone()).is_some());
    assert!(SourceFile::cast(function.clone()).is_none());
    assert!(Function::cast(function.clone()).is_some());
    assert!(Function::cast(root).is_none());
    for kind in [
        SyntaxKind::ParameterList,
        SyntaxKind::ReturnType,
        SyntaxKind::TypeName,
        SyntaxKind::Block,
        SyntaxKind::TokenGroup,
    ] {
        let node = function
            .descendants()
            .find(|node| node.kind() == kind)
            .unwrap();
        assert_eq!(
            ParameterList::cast(node.clone()).is_some(),
            kind == SyntaxKind::ParameterList
        );
        assert_eq!(
            ReturnType::cast(node.clone()).is_some(),
            kind == SyntaxKind::ReturnType
        );
        assert_eq!(
            TypeName::cast(node.clone()).is_some(),
            kind == SyntaxKind::TypeName
        );
        assert_eq!(
            Block::cast(node.clone()).is_some(),
            kind == SyntaxKind::Block
        );
        assert_eq!(
            TokenGroup::cast(node.clone()).is_some(),
            kind == SyntaxKind::TokenGroup
        );
    }
}

#[test]
fn language_converts_raw_kinds() {
    for raw in 0..=u16::from(SyntaxKind::ErrorNode) {
        let kind = BackseatLanguage::kind_from_raw(rowan::SyntaxKind(raw));
        assert_eq!(BackseatLanguage::kind_to_raw(kind), rowan::SyntaxKind(raw));
    }
    // Raw values without a kind do not occur in parsed trees; they map to
    // the error node kind instead of panicking.
    assert_eq!(
        BackseatLanguage::kind_from_raw(rowan::SyntaxKind(u16::MAX)),
        SyntaxKind::ErrorNode
    );
}

/// The tail expression of the only function of `text`.
fn tail(text: &str) -> Option<Expr> {
    let [function] = functions(text).try_into().unwrap();
    function.body().unwrap().tail_expression()
}

/// The tail expression of a function `main` with the body `contents`.
fn tail_of(contents: &str) -> Option<Expr> {
    tail(&format!("function main() ~> I32 {{ {contents} }}"))
}

/// The call `expression`, after checking that it is one.
fn call(expression: Option<Expr>) -> Call {
    match expression {
        Some(Expr::Call(call)) => call,
        other => panic!("expected a call, got {other:?}"),
    }
}

/// A short description of `expression` for comparisons: the literal or the
/// name, or `callee(arguments)` for a call.
fn describe(expression: &Expr) -> String {
    match expression {
        Expr::Literal(literal) => text(literal.int_literal()).unwrap(),
        Expr::NameRef(name) => text(name.ident()).unwrap(),
        Expr::Call(call) => {
            let arguments: Vec<_> = call
                .argument_list()
                .unwrap()
                .arguments()
                .map(|argument| describe(&argument))
                .collect();
            format!(
                "{}({})",
                describe(&call.callee().unwrap()),
                arguments.join(", ")
            )
        }
    }
}

#[test]
fn reference_program_expressions() {
    let functions = functions(REFERENCE_PROGRAM);
    let [answer, main] = functions.as_slice() else {
        panic!("expected two functions, got {functions:?}");
    };
    let Some(Expr::Literal(literal)) = answer.body().unwrap().tail_expression() else {
        panic!("expected a literal");
    };
    assert_eq!(text(literal.int_literal()), Some("42".to_owned()));
    assert_eq!(literal.syntax().to_string(), "42");

    let call = call(main.body().unwrap().tail_expression());
    let Some(Expr::NameRef(callee)) = call.callee() else {
        panic!("expected a name as callee");
    };
    assert_eq!(text(callee.ident()), Some("answer".to_owned()));
    let arguments = call.argument_list().unwrap();
    assert_eq!(text(arguments.l_paren()), Some("(".to_owned()));
    assert_eq!(text(arguments.r_paren()), Some(")".to_owned()));
    assert_eq!(arguments.arguments().count(), 0);
    assert_eq!(
        main.body().unwrap().token_group().unwrap().expression(),
        Some(Expr::Call(call))
    );
}

#[test]
fn expressions_have_the_expected_structure() {
    for (contents, expected) in [
        ("answer", "answer"),
        ("0x2A", "0x2A"),
        ("f()()", "f()()"),
        ("42()", "42()"),
        ("f(1, g(x), h()(2),)", "f(1, g(x), h()(2))"),
        ("f /* c */ ( // d\n a, )", "f(a)"),
    ] {
        let expression = tail_of(contents).unwrap();
        assert_eq!(describe(&expression), expected, "{contents:?}");
        assert_eq!(expression.syntax().to_string(), contents, "{contents:?}");
    }
}

#[test]
fn chained_calls_associate_to_the_left() {
    let outer = call(tail_of("f(1)(2)"));
    let inner = call(outer.callee());
    assert_eq!(inner.syntax().to_string(), "f(1)");
    let arguments: Vec<_> = outer
        .argument_list()
        .unwrap()
        .arguments()
        .map(|argument| describe(&argument))
        .collect();
    assert_eq!(arguments, ["2"]);
}

#[test]
fn missing_expression_parts_are_none() {
    // No tail expression.
    assert_eq!(tail("function main() ~> I32 {}"), None);
    assert_eq!(tail_of("/* only a comment */"), None);
    assert_eq!(tail_of("+ 1"), None);
    assert_eq!(tail_of("(42)"), None);
    // In the structural CST, bodies are unresolved.
    let mut sources = SourceMap::new();
    let file = sources.add("test.bs", REFERENCE_PROGRAM).unwrap();
    let structure = parse_structure(file, REFERENCE_PROGRAM).unwrap();
    for function in structure.source_file().functions() {
        assert_eq!(function.body().unwrap().tail_expression(), None);
    }
    // No `)`.
    let unclosed = call(tail_of("f(1"));
    let arguments = unclosed.argument_list().unwrap();
    assert_eq!(arguments.r_paren(), None);
    assert_eq!(arguments.arguments().count(), 1);
    // A missing argument is absent; error nodes are not arguments.
    let arguments: Vec<_> = call(tail_of("f(,1, 2 + 3, 4)"))
        .argument_list()
        .unwrap()
        .arguments()
        .map(|argument| describe(&argument))
        .collect();
    assert_eq!(arguments, ["1", "2", "4"]);
    // The expression stays when tokens follow it.
    assert_eq!(describe(&tail_of("1 + 2").unwrap()), "1");
}

#[test]
fn token_groups_contain_all_tokens_of_the_body() {
    let group = functions("function main() ~> I32 { f(1, x) + 2 }")[0]
        .body()
        .unwrap()
        .token_group()
        .unwrap();
    assert_eq!(
        group_texts(&group),
        [
            " ", "f", "(", "1", ",", " ", "x", ")", " ", "+", " ", "2", " "
        ]
    );
}

#[test]
fn expression_casts_check_the_kind() {
    let call = call(tail_of("f(1)"));
    let callee = call.callee().unwrap().syntax().clone();
    let argument_list = call.argument_list().unwrap().syntax().clone();
    let literal = argument_list.first_child().unwrap();
    let nodes = [call.syntax().clone(), callee, argument_list, literal];
    for node in nodes {
        let kind = node.kind();
        assert_eq!(Call::cast(node.clone()).is_some(), kind == SyntaxKind::Call);
        assert_eq!(
            NameRef::cast(node.clone()).is_some(),
            kind == SyntaxKind::NameRef
        );
        assert_eq!(
            Literal::cast(node.clone()).is_some(),
            kind == SyntaxKind::Literal
        );
        assert_eq!(
            ArgumentList::cast(node.clone()).is_some(),
            kind == SyntaxKind::ArgumentList
        );
        let expression = Expr::cast(node.clone());
        assert_eq!(expression.is_some(), kind != SyntaxKind::ArgumentList);
        if let Some(expression) = expression {
            assert_eq!(expression.syntax(), &node);
        }
    }
}

#[test]
fn literal_digits_strip_prefix_and_separators() {
    for (contents, radix, digits) in [
        ("4_2", 10, "42"),
        ("0x00_fF", 16, "00fF"),
        ("0o5_2", 8, "52"),
        ("0b10_1010", 2, "101010"),
    ] {
        let Some(Expr::Literal(literal)) = tail_of(contents) else {
            panic!("expected a literal: {contents}");
        };
        let literal_digits = literal.digits().unwrap();
        assert_eq!(
            (literal_digits.radix(), literal_digits.digits()),
            (radix, digits),
            "{contents}"
        );
    }
}

#[test]
fn malformed_literals_have_no_digits() {
    for contents in ["007", "0x", "1__0", "42u8", "0X1F", "0b102"] {
        let Some(Expr::Literal(literal)) = tail_of(contents) else {
            panic!("expected a literal: {contents}");
        };
        assert_eq!(literal.digits(), None, "{contents}");
    }
}
