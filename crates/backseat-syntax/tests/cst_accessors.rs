//! Tests of the typed CST accessors: they find the parts of complete
//! declarations and return `None` for the parts that erroneous input lacks.
#![cfg(test)]

use backseat_base::SourceMap;
use backseat_syntax::cst::{
    AstNode as _, Block, Function, ParameterList, ReturnType, SourceFile, TokenGroup, TypeName,
};
use backseat_syntax::{BackseatLanguage, Parse, SyntaxKind, SyntaxToken, parse};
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
