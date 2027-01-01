//! Tests of the typed CST accessors: they find the parts of complete
//! declarations and expressions and return `None` for the parts that
//! erroneous input lacks.
#![cfg(test)]

use backseat_base::SourceMap;
use backseat_syntax::cst::{
    ArgumentList, AstNode as _, Block, Call, ComptimeBlock, ComptimeExpr, ComptimeLet, Expr,
    ExprStmt, ExternDecl, Function, Literal, NameRef, Parameter, ParameterList, ReturnType,
    SourceFile, Stmt, TokenGroup, TokenSequence, TypeName, UnitLiteral, UnsafeBlock,
};
use backseat_syntax::{
    Associativity, BackseatLanguage, OperatorEnvironment, Parse, SyntaxKind, SyntaxToken, parse,
    parse_structure, parse_with_environment,
};
use rowan::Language as _;

/// The Milestone 1 reference program `examples/answer.bs` (decision 0005).
const REFERENCE_PROGRAM: &str = include_str!("../../../examples/answer.bs");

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
/// name, `callee(arguments)` for a call, `comptime operand`,
/// `unsafe { statement; tail }`, `left::name` for a path,
/// `class { n members }` for an anonymous class, `(inner)` for
/// parentheses, and `(lhs op rhs)` and `(op operand)` for operator
/// applications.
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
        Expr::Comptime(comptime) => {
            format!("comptime {}", describe(&comptime.operand().unwrap()))
        }
        Expr::Unsafe(block) => {
            let body = block.body().unwrap();
            let mut parts: Vec<String> = body
                .statements()
                .map(|statement| match statement {
                    Stmt::Expr(statement) => {
                        format!("{};", describe(&statement.expression().unwrap()))
                    }
                    Stmt::ComptimeLet(_) => panic!("a binding in an unsafe block"),
                })
                .collect();
            parts.extend(body.tail_expression().map(|tail| describe(&tail)));
            format!("unsafe {{ {} }}", parts.join(" "))
        }
        Expr::Unit(unit) => text(unit.unit_kw()).unwrap(),
        Expr::TokenSequence(tokens) => tokens.syntax().to_string(),
        Expr::Path(path) => format!(
            "{}::{}",
            describe(&path.left().unwrap()),
            text(path.name()).unwrap()
        ),
        Expr::Class(class) => {
            let members = class.body().unwrap().members().count();
            format!("class {{ {members} members }}")
        }
        Expr::Paren(paren) => format!("({})", describe(&paren.inner().unwrap())),
        Expr::Group(group) => format!("⟦{}⟧", describe(&group.inner().unwrap())),
        Expr::Infix(infix) => format!(
            "({} {} {})",
            describe(&infix.lhs().unwrap()),
            text(infix.operator()).unwrap(),
            describe(&infix.rhs().unwrap())
        ),
        Expr::Prefix(prefix) => format!(
            "({}{})",
            text(prefix.operator()).unwrap(),
            describe(&prefix.operand().unwrap())
        ),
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
    assert_eq!(tail_of(")"), None);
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

/// The second reference program of Milestone 2, `examples/comptime-let.bs`
/// (decision 0009).
const COMPTIME_LET_PROGRAM: &str = include_str!("../../../examples/comptime-let.bs");

/// The `comptime let` statements of the only function of `text`, after
/// checking that it has no other statements.
fn statements(text: &str) -> Vec<ComptimeLet> {
    let [function] = functions(text).try_into().unwrap();
    function
        .body()
        .unwrap()
        .statements()
        .map(|statement| match statement {
            Stmt::ComptimeLet(statement) => statement,
            Stmt::Expr(statement) => panic!("unexpected expression statement {statement:?}"),
        })
        .collect()
}

/// The statements of a function `main` with the body `contents`.
fn statements_of(contents: &str) -> Vec<ComptimeLet> {
    statements(&format!("function main() ~> I32 {{ {contents} }}"))
}

/// The compile-time expression `expression`, after checking that it is one.
fn comptime(expression: Option<Expr>) -> ComptimeExpr {
    match expression {
        Some(Expr::Comptime(comptime)) => comptime,
        other => panic!("expected a compile-time expression, got {other:?}"),
    }
}

#[test]
fn compile_time_reference_program() {
    let functions = functions(COMPTIME_LET_PROGRAM);
    let [answer, main] = functions.as_slice() else {
        panic!("expected two functions, got {functions:?}");
    };
    assert_eq!(answer.body().unwrap().statements().count(), 0);

    let body = main.body().unwrap();
    let statements: Vec<_> = body.statements().collect();
    let [Stmt::ComptimeLet(statement)] = statements.as_slice() else {
        panic!("expected one statement, got {statements:?}");
    };
    assert_eq!(
        statement.syntax().to_string(),
        "comptime let value = answer();"
    );
    assert_eq!(text(statement.comptime_kw()), Some("comptime".to_owned()));
    assert_eq!(text(statement.let_kw()), Some("let".to_owned()));
    assert_eq!(text(statement.name()), Some("value".to_owned()));
    assert_eq!(text(statement.eq()), Some("=".to_owned()));
    assert_eq!(describe(&statement.initializer().unwrap()), "answer()");
    assert_eq!(text(statement.semicolon()), Some(";".to_owned()));
    assert_eq!(
        Stmt::ComptimeLet(statement.clone()).syntax(),
        statement.syntax()
    );

    let tail = comptime(body.tail_expression());
    assert_eq!(tail.syntax().to_string(), "comptime value");
    assert_eq!(text(tail.comptime_kw()), Some("comptime".to_owned()));
    assert_eq!(describe(&tail.operand().unwrap()), "value");
    assert_eq!(
        body.token_group().unwrap().statements().count(),
        1,
        "the token group holds the statements"
    );
}

#[test]
fn comptime_has_the_lowest_precedence() {
    // Decision 0009, §4: the operand is the whole expression to the right.
    let tail = comptime(tail_of("comptime f()()"));
    assert_eq!(describe(&tail.operand().unwrap()), "f()()");
    assert_eq!(describe(&Expr::Comptime(tail)), "comptime f()()");
    let argument = call(tail_of("f(comptime g(), 1)"))
        .argument_list()
        .unwrap()
        .arguments()
        .next()
        .unwrap();
    assert_eq!(describe(&argument), "comptime g()");
    // Nested `comptime` is rejected, but parsed like any other.
    let outer = comptime(tail_of("comptime comptime x"));
    assert_eq!(describe(&outer.operand().unwrap()), "comptime x");
}

#[test]
fn statements_come_before_the_tail_expression() {
    let statements =
        statements_of("comptime let x = 1; comptime let y = comptime_value; comptime y");
    let names: Vec<_> = statements
        .iter()
        .map(|statement| text(statement.name()).unwrap())
        .collect();
    assert_eq!(names, ["x", "y"]);
    let initializers: Vec<_> = statements
        .iter()
        .map(|statement| describe(&statement.initializer().unwrap()))
        .collect();
    assert_eq!(initializers, ["1", "comptime_value"]);
    // A body of only statements has no tail expression.
    assert_eq!(statements_of("comptime let x = 1;").len(), 1);
    assert!(tail_of("comptime let x = 1;").is_none());
    // The structural CST has no statements.
    let mut sources = SourceMap::new();
    let text = COMPTIME_LET_PROGRAM;
    let file = sources.add("test.bs", text).unwrap();
    let structure = parse_structure(file, text).unwrap();
    let main = structure.source_file().functions().nth(1).unwrap();
    assert_eq!(main.body().unwrap().statements().count(), 0);
}

#[test]
fn missing_statement_parts_are_none() {
    // Decision 0009, §3: a missing part is skipped if the next token is a
    // later part; otherwise the statement ends before the token.
    let [statement] = statements_of("comptime let = 1;").try_into().unwrap();
    assert_eq!(text(statement.name()), None);
    assert_eq!(text(statement.eq()), Some("=".to_owned()));
    assert_eq!(describe(&statement.initializer().unwrap()), "1");
    assert_eq!(text(statement.semicolon()), Some(";".to_owned()));

    let [statement] = statements_of("comptime let x 42;").try_into().unwrap();
    assert_eq!(text(statement.name()), Some("x".to_owned()));
    assert_eq!(statement.eq(), None);
    assert_eq!(describe(&statement.initializer().unwrap()), "42");

    let [statement] = statements_of("comptime let x = ;").try_into().unwrap();
    assert!(statement.initializer().is_none());
    assert_eq!(text(statement.semicolon()), Some(";".to_owned()));

    // A missing `;`: the statement ends, and the tail expression follows.
    let text_ = "function main() ~> I32 { comptime let x = 1 comptime x }";
    let [statement] = statements(text_).try_into().unwrap();
    assert_eq!(statement.syntax().to_string(), "comptime let x = 1");
    assert_eq!(statement.semicolon(), None);
    assert_eq!(describe(&tail(text_).unwrap()), "comptime x");

    // An unexpected token ends the statement; the rest of the body is an
    // error node.
    let text_ = "function main() ~> I32 { comptime let x: I32 = 1; }";
    let [statement] = statements(text_).try_into().unwrap();
    assert_eq!(statement.syntax().to_string(), "comptime let x");
    assert!(statement.initializer().is_none());
    assert!(tail(text_).is_none());

    let [statement] = statements_of("comptime let").try_into().unwrap();
    assert_eq!(statement.comptime_kw().unwrap().text(), "comptime");
    assert_eq!(statement.let_kw().unwrap().text(), "let");
    assert_eq!(statement.name(), None);

    // The operand of a `comptime` is missing.
    let operandless = comptime(tail_of("comptime"));
    assert!(operandless.operand().is_none());
    let operandless = comptime(tail_of("comptime )"));
    assert!(operandless.operand().is_none());
}

#[test]
fn compile_time_casts_check_the_kind() {
    let [statement] = statements_of("comptime let x = comptime 1; 2")
        .try_into()
        .unwrap();
    let initializer = statement.initializer().unwrap().syntax().clone();
    let nodes = [statement.syntax().clone(), initializer];
    for node in nodes {
        let kind = node.kind();
        assert_eq!(
            ComptimeLet::cast(node.clone()).is_some(),
            kind == SyntaxKind::ComptimeLet
        );
        assert_eq!(
            Stmt::cast(node.clone()).is_some(),
            kind == SyntaxKind::ComptimeLet
        );
        assert_eq!(
            ComptimeExpr::cast(node.clone()).is_some(),
            kind == SyntaxKind::ComptimeExpr
        );
        let expression = Expr::cast(node.clone());
        assert_eq!(expression.is_some(), kind == SyntaxKind::ComptimeExpr);
        if let Some(expression) = expression {
            assert_eq!(expression.syntax(), &node);
        }
    }
    assert!(Stmt::can_cast(SyntaxKind::ComptimeLet));
    assert!(!Stmt::can_cast(SyntaxKind::ComptimeExpr));
}

/// The token-sequence literal `expression`, after checking that it is one.
fn token_sequence(expression: Option<Expr>) -> TokenSequence {
    match expression {
        Some(Expr::TokenSequence(tokens)) => tokens,
        other => panic!("expected a token sequence, got {other:?}"),
    }
}

/// The texts of the contents of `literal`.
fn contents(literal: &TokenSequence) -> Vec<String> {
    literal
        .contents()
        .map(|token| token.text().to_owned())
        .collect()
}

#[test]
fn compile_time_blocks() {
    let source = "comptime { f(); }\nfunction main() ~> I32 { 0 }\ncomptime { }";
    let root = parsed(source).source_file();
    let blocks: Vec<ComptimeBlock> = root.comptime_blocks().collect();
    let [first, second] = blocks.as_slice() else {
        panic!("expected two blocks, got {blocks:?}");
    };
    assert_eq!(text(first.comptime_kw()), Some("comptime".to_owned()));
    assert_eq!(first.body().unwrap().syntax().to_string(), "{ f(); }");
    assert_eq!(second.body().unwrap().statements().count(), 0);
    assert_eq!(second.body().unwrap().tail_expression(), None);
    assert_eq!(root.functions().count(), 1);
    // An erroneous `comptime` without a block is no block.
    let root = parsed("comptime answer();").source_file();
    assert_eq!(root.comptime_blocks().count(), 0);
    assert_eq!(ComptimeBlock::cast(root.syntax().clone()), None);
}

#[test]
fn expression_statements() {
    let [function] = functions("function main() ~> I32 { f(); comptime let x = 1; 42; x }")
        .try_into()
        .unwrap();
    let body = function.body().unwrap();
    let statements: Vec<_> = body.statements().collect();
    let [
        Stmt::Expr(call),
        Stmt::ComptimeLet(binding),
        Stmt::Expr(literal),
    ] = statements.as_slice()
    else {
        panic!("unexpected statements {statements:?}");
    };
    assert_eq!(describe(&call.expression().unwrap()), "f()");
    assert_eq!(text(call.semicolon()), Some(";".to_owned()));
    assert_eq!(text(binding.name()), Some("x".to_owned()));
    assert_eq!(describe(&literal.expression().unwrap()), "42");
    assert_eq!(describe(&body.tail_expression().unwrap()), "x");
    assert!(Stmt::can_cast(SyntaxKind::ExprStmt));
    assert_eq!(
        Stmt::cast(call.syntax().clone()).map(|statement| statement.syntax().kind()),
        Some(SyntaxKind::ExprStmt)
    );
    assert_eq!(Stmt::cast(body.syntax().clone()), None);
    assert_eq!(ExprStmt::cast(body.syntax().clone()), None);
}

#[test]
fn unit_literal() {
    let Some(Expr::Unit(unit)) = tail_of("unit") else {
        panic!("expected the unit literal");
    };
    assert_eq!(text(unit.unit_kw()), Some("unit".to_owned()));
    assert_eq!(describe(&Expr::Unit(unit.clone())), "unit");
    assert_eq!(UnitLiteral::cast(unit.syntax().parent().unwrap()), None);
}

#[test]
fn token_sequence_literals() {
    let literal = token_sequence(tail_of("`{ function f() ~> I32 { `{ x }` } }`"));
    assert_eq!(text(literal.open()), Some("`{".to_owned()));
    assert_eq!(
        literal.close().map(|token| token.text_range().start()),
        literal
            .syntax()
            .last_token()
            .map(|token| token.text_range().start())
    );
    assert_eq!(
        contents(&literal).concat(),
        " function f() ~> I32 { `{ x }` } "
    );
    // Trivia is kept.
    let literal = token_sequence(tail_of("`{ /* c */ x // d\n }`"));
    assert_eq!(
        contents(&literal),
        [" ", "/* c */", " ", "x", " ", "// d", "\n "]
    );
    // An empty literal.
    let literal = token_sequence(tail_of("`{}`"));
    assert_eq!(contents(&literal), Vec::<String>::new());
    assert_eq!(text(literal.close()), Some("}`".to_owned()));
    // An unclosed literal has no closer; its contents end at its last token,
    // even if that is the closer of a nested literal.
    let text_of = "comptime { inject(`{ `{ x }` ); }";
    let root = parsed(text_of).source_file();
    let literal = root
        .syntax()
        .descendants()
        .find_map(TokenSequence::cast)
        .unwrap();
    assert_eq!(literal.close(), None);
    assert_eq!(contents(&literal).concat(), " `{ x }` );");
    assert_eq!(describe(&Expr::TokenSequence(literal)), "`{ `{ x }` );");
    assert_eq!(TokenSequence::cast(root.syntax().clone()), None);
}

/// The parameters of `list` as `name: Type`, with `?` for a missing part.
fn parameters(list: &ParameterList) -> Vec<String> {
    list.parameters()
        .map(|parameter| {
            let type_name = parameter
                .type_name()
                .and_then(|type_name| type_name.ident());
            format!(
                "{}{} {}",
                text(parameter.name()).unwrap_or_else(|| "?".to_owned()),
                text(parameter.colon()).unwrap_or_else(|| "?".to_owned()),
                text(type_name).unwrap_or_else(|| "?".to_owned()),
            )
        })
        .collect()
}

#[test]
fn parameter_lists() {
    let [function] = functions("function f(a: I32, b: Unit,) ~> I32 { a }")
        .try_into()
        .unwrap();
    let list = function.parameter_list().unwrap();
    assert_eq!(parameters(&list), ["a: I32", "b: Unit"]);
    assert_eq!(
        Parameter::cast(list.syntax().clone()).map(|parameter| parameter.syntax().kind()),
        None
    );
    // Missing parts are `None`; skipped parameters are error nodes.
    let [function] = functions("function f(x, y I32, z: 42, 7) ~> I32 { 0 }")
        .try_into()
        .unwrap();
    assert_eq!(
        parameters(&function.parameter_list().unwrap()),
        ["x? ?", "y? I32", "z: ?"]
    );
    let [function] = functions("function f() ~> I32 { 0 }").try_into().unwrap();
    assert_eq!(function.parameter_list().unwrap().parameters().count(), 0);
}

#[test]
fn extern_declarations() {
    let source = "unsafe extern function putchar(c: I32) ~> I32;\n\
                  function main() ~> I32 { 0 }\n\
                  extern function exit(status: I32) ~> Unit";
    let root = parsed(source).source_file();
    let decls: Vec<ExternDecl> = root.extern_decls().collect();
    let [putchar, exit] = decls.as_slice() else {
        panic!("expected two extern declarations, got {decls:?}");
    };
    assert_eq!(text(putchar.unsafe_kw()), Some("unsafe".to_owned()));
    assert_eq!(text(putchar.extern_kw()), Some("extern".to_owned()));
    assert_eq!(text(putchar.function_kw()), Some("function".to_owned()));
    assert_eq!(text(putchar.name()), Some("putchar".to_owned()));
    assert_eq!(parameters(&putchar.parameter_list().unwrap()), ["c: I32"]);
    let return_type = putchar.return_type().unwrap().type_name().unwrap();
    assert_eq!(text(return_type.ident()), Some("I32".to_owned()));
    assert_eq!(text(putchar.semicolon()), Some(";".to_owned()));
    assert_eq!(
        putchar.syntax().to_string(),
        "unsafe extern function putchar(c: I32) ~> I32;"
    );
    // A declaration without `unsafe` and `;`.
    assert_eq!(exit.unsafe_kw(), None);
    assert_eq!(text(exit.name()), Some("exit".to_owned()));
    assert_eq!(exit.semicolon(), None);
    assert_eq!(root.functions().count(), 1);
    assert_eq!(ExternDecl::cast(root.syntax().clone()), None);
}

#[test]
fn unsafe_blocks_in_every_expression_position() {
    // Decision 0017, §5: a tail, a statement, an argument, the operand of
    // `comptime` and an initializer.
    assert_eq!(
        describe(&tail_of("unsafe { f(); g(1); 0 }").unwrap()),
        "unsafe { f(); g(1); 0 }"
    );
    assert_eq!(describe(&tail_of("unsafe { }").unwrap()), "unsafe {  }");
    assert_eq!(
        describe(&tail_of("f(unsafe { 1 }, comptime unsafe { g() })").unwrap()),
        "f(unsafe { 1 }, comptime unsafe { g() })"
    );
    let [function] =
        functions("function main() ~> I32 { unsafe { f(); }; comptime let x = unsafe { 1 }; x }")
            .try_into()
            .unwrap();
    let statements: Vec<_> = function.body().unwrap().statements().collect();
    let [Stmt::Expr(statement), Stmt::ComptimeLet(binding)] = statements.as_slice() else {
        panic!("unexpected statements {statements:?}");
    };
    assert_eq!(
        describe(&statement.expression().unwrap()),
        "unsafe { f(); }"
    );
    assert_eq!(describe(&binding.initializer().unwrap()), "unsafe { 1 }");
    // Inside a compile-time block.
    let root = parsed("comptime { unsafe { f(); } }").source_file();
    let block = root.comptime_blocks().next().unwrap();
    assert_eq!(
        describe(&block.body().unwrap().tail_expression().unwrap()),
        "unsafe { f(); }"
    );
}

#[test]
fn calls_of_unsafe_blocks() {
    // Decision 0032, Grammar (decision 0017, §5, amended by #510): the
    // callee of a call may be an unsafe block.
    let Some(Expr::Call(call)) = tail_of("unsafe { f }(1)") else {
        panic!("expected a call");
    };
    assert!(matches!(call.callee(), Some(Expr::Unsafe(_))));
    assert_eq!(describe(&Expr::Call(call)), "unsafe { f }(1)");
    // Without a `;`, an unsafe block statement followed by a parenthesized
    // expression on the next line is a call (decision 0017, §5, "As a
    // statement").
    let [function] = functions("function main() ~> I32 { unsafe { f(); }\n(x) }")
        .try_into()
        .unwrap();
    let body = function.body().unwrap();
    assert_eq!(body.statements().count(), 0);
    let Some(Expr::Call(call)) = body.tail_expression() else {
        panic!("expected a call");
    };
    assert!(matches!(call.callee(), Some(Expr::Unsafe(_))));
}

#[test]
fn unsafe_block_accessors() {
    let Some(Expr::Unsafe(block)) = tail_of("unsafe { 1 }") else {
        panic!("expected an unsafe block");
    };
    assert_eq!(text(block.unsafe_kw()), Some("unsafe".to_owned()));
    let body = block.body().unwrap();
    assert_eq!(text(body.l_brace()), Some("{".to_owned()));
    assert_eq!(text(body.r_brace()), Some("}".to_owned()));
    assert_eq!(group_texts(&body.token_group().unwrap()).concat(), " 1 ");
    assert!(Expr::can_cast(SyntaxKind::UnsafeBlock));
    assert_eq!(
        Expr::cast(block.syntax().clone()).map(|expr| expr.syntax().kind()),
        Some(SyntaxKind::UnsafeBlock)
    );
    assert_eq!(UnsafeBlock::cast(body.syntax().clone()), None);
    // Without `{`, the block has no body.
    let block = parsed("function main() ~> I32 { unsafe }")
        .syntax()
        .descendants()
        .find_map(UnsafeBlock::cast)
        .unwrap();
    assert_eq!(block.body(), None);
    // An unclosed block lacks its `}`.
    let block = parsed("function main() ~> I32 { unsafe { 1")
        .syntax()
        .descendants()
        .find_map(UnsafeBlock::cast)
        .unwrap();
    assert_eq!(block.body().unwrap().r_brace(), None);
}

/// The tail expression of a function `main` with the body `contents`, parsed with an
/// environment with the left-associative infix operators `+` (below) and `*` and the prefix
/// operator `-` (above both).
fn operator_tail(contents: &str) -> Option<Expr> {
    let mut environment = OperatorEnvironment::new();
    let additive = environment.add_group("Additive");
    let multiplicative = environment.add_group("Multiplicative");
    let negation = environment.add_group("Negation");
    environment.add_relation(multiplicative, additive).unwrap();
    environment.add_relation(negation, multiplicative).unwrap();
    environment.add_infix("+", additive, Associativity::Left);
    environment.add_infix("*", multiplicative, Associativity::Left);
    environment.add_prefix("-", negation);
    let text = format!("function main() ~> I32 {{ {contents} }}");
    let mut sources = SourceMap::new();
    let file = sources.add("test.bs", &text).unwrap();
    let parse = parse_with_environment(file, &text, &environment).unwrap();
    assert_eq!(parse.diagnostics().as_slice(), [], "{contents:?}");
    let [function] = parse
        .source_file()
        .functions()
        .collect::<Vec<_>>()
        .try_into()
        .unwrap();
    function.body().unwrap().tail_expression()
}

#[test]
fn operator_applications_and_parentheses() {
    // Decision 0032, §12: the operands and the operator of each application.
    let expression = operator_tail("-a * (b + c) + d").unwrap();
    assert_eq!(describe(&expression), "(((-a) * ((b + c))) + d)");
    let Expr::Infix(sum) = expression else {
        panic!("expected an infix application");
    };
    assert_eq!(text(sum.operator()), Some("+".to_owned()));
    let Some(Expr::Infix(product)) = sum.lhs() else {
        panic!("expected a product");
    };
    let Some(Expr::Prefix(negation)) = product.lhs() else {
        panic!("expected a prefix application");
    };
    assert_eq!(text(negation.operator()), Some("-".to_owned()));
    assert_eq!(describe(&negation.operand().unwrap()), "a");
    let Some(Expr::Paren(paren)) = product.rhs() else {
        panic!("expected parentheses");
    };
    assert_eq!(text(paren.l_paren()), Some("(".to_owned()));
    assert_eq!(text(paren.r_paren()), Some(")".to_owned()));
    assert_eq!(describe(&paren.inner().unwrap()), "(b + c)");
}

#[test]
fn missing_operator_parts_are_none() {
    let mut sources = SourceMap::new();
    let text = "function main() ~> I32 { (1 }";
    let file = sources.add("test.bs", text).unwrap();
    let parse = parse(file, text).unwrap();
    let [function] = parse
        .source_file()
        .functions()
        .collect::<Vec<_>>()
        .try_into()
        .unwrap();
    let Some(Expr::Paren(paren)) = function.body().unwrap().tail_expression() else {
        panic!("expected parentheses");
    };
    assert_eq!(paren.r_paren(), None);
    assert_eq!(describe(&paren.inner().unwrap()), "1");
}
