//! The naming convention (`E0055`; decision 0019-milestone-3b-plan, §12,
//! decision 0020-classes-and-type-values, §5, §10, §15; #334).
//!
//! A name that denotes a type starts with an uppercase letter: a class, a
//! function or static function whose return type is `Type`, a parameter of
//! type `Type` and a `comptime let` binding whose value is a `Type`, a
//! function that returns `Type` or a memoized factory `Memoize(F)`. Every other name starts with a lowercase
//! letter: other functions, static functions, parameters and bindings, and
//! every field, whatever its type.
//!
//! - **Case of a name:** the first character that is not `_` decides. It is
//!   uppercase if it has the Unicode property `Uppercase` or is titlecase,
//!   lowercase if it has the property `Lowercase`. A caseless deciding
//!   character, or none (`_1`), satisfies both rules.
//! - **Exceptions:** the names of extern functions (C symbols), the name of
//!   the module-level `main` (owner preference 3 on #334; `E0003` covers its
//!   signature) and names whose type has an error are not checked. A type
//!   that depends on a parameter is not known statically and is not checked
//!   either (owner preference 1 on #334).
//! - **Values known per call** (decision 0029-parameter-dependent-paths,
//!   §12): a binding whose value comes from a dependent path call, directly,
//!   through `comptime`, the tail of an `unsafe` block or another such
//!   binding, takes the case of the path's last segment: `comptime let X =
//!   T::Get();`, `comptime let n = T::count();`. A caseless segment checks
//!   nothing. The case is inferred once, statically.
//! - **`Self`:** declaring anything named `Self` is `E0055` with its own
//!   message, also an extern function.
//!
//! The diagnostics are independent of the other checks: they are not part
//! of the checks of the declarations, so a name that violates the
//! convention does not keep its function from being built or evaluated,
//! and causes no follow-up diagnostic.

use backseat_ast::{
    BindingId, Block, ClassId, DeclId, ExprId, ExternFunctionId, FieldId, FunctionId, Ident,
    MemberId, ParamListId, Stmt,
};
use backseat_diagnostics::Diagnostic;
use backseat_syntax::SyntaxKind;

use crate::database::{Database, FunctionSignature};
use crate::scope::{SELF, anonymous_class_of, class_of, outermost_decl};
use crate::ty::Type;
use crate::typeck::describe;

/// Code of the diagnostic for a name that violates the naming convention or
/// declares `Self`.
const NAMING_CONVENTION: &str = "E0055";

/// The help when the mechanical rename gives no valid name.
const CHOOSE_ANOTHER_NAME: &str = "choose another name";

/// The note, and the label on the splice, for a name that comes from a
/// splice (owner preference 2 on #334).
const FROM_SPLICE: &str = "the name comes from this splice";

/// The note on `Self`, which is reserved.
const SELF_RESERVED: &str = "the name `Self` is reserved for the enclosing class";

/// The case of a name, decided by its first character that is not `_`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Case {
    /// The deciding character is uppercase or titlecase.
    Upper,
    /// The deciding character is lowercase.
    Lower,
}

/// What the convention requires of a name.
enum Rule {
    /// The name denotes a type and starts with an uppercase letter; the note
    /// gives the reason if the name's type decides it (owner preference 5 on
    /// #334).
    Upper(Option<String>),
    /// The name starts with a lowercase letter; the note gives the reason
    /// if the name's type decides it (owner preference 5 on #334).
    Lower(Option<String>),
    /// The name's case is not checked; only `Self` is reported.
    Unchecked,
}

/// The diagnostics of the naming convention for the declaration `decl` of
/// the program: its name, the names of its parameters and of the bindings
/// of its body for a function or static function, the parameters for an
/// extern function, and the fields for a declared class. The static
/// functions of a class are separate declarations.
pub(crate) fn check_decl(db: &Database, decl: DeclId) -> Vec<Diagnostic> {
    let mut diagnostics = Vec::new();
    match decl {
        DeclId::Function(function) => check_function(db, function, &mut diagnostics),
        DeclId::ExternFunction(function) => check_extern(db, function, &mut diagnostics),
        DeclId::Class(class) => check_class(db, class, &mut diagnostics),
        // The body of a compile-time block has no bindings (`E0023`).
        DeclId::ComptimeBlock(_) => {}
    }
    check_anonymous_classes(db, decl, &mut diagnostics);
    diagnostics
}

/// Checks the function or static function `id`: its name (not for the
/// module-level `main`), its parameters and the bindings of its body.
fn check_function(db: &Database, id: FunctionId, diagnostics: &mut Vec<Diagnostic>) {
    let ast = db.program_now();
    let Some(function) = ast.function(id) else {
        return;
    };
    let signature = db.function_signature_now(id);
    let is_static = class_of(ast, id).is_some() || anonymous_class_of(ast, id).is_some();
    if let Some(name) = function.name()
        && (is_static || name.text() != "main")
    {
        let kind = if is_static {
            "static function"
        } else {
            "function"
        };
        let rule = match signature.as_ref().map(FunctionSignature::return_type) {
            Some(Type::Type) => Rule::Upper(Some(format!(
                "`{}` returns `Type`, so it names a type",
                name.text()
            ))),
            Some(Type::Error) | None => Rule::Unchecked,
            Some(other) => Rule::Lower(Some(format!(
                "`{}` returns {}, not `Type`",
                name.text(),
                describe(db, other)
            ))),
        };
        diagnostics.extend(check_name(name, &format!("{kind} `{}`", name.text()), rule));
    }
    check_params(db, function.params(), signature.as_ref(), diagnostics);
    if let Some(body) = ast.block(function.body()) {
        check_bindings(db, body, diagnostics);
    }
}

/// Checks the extern function `id`: its name only for `Self`, since it is a
/// C symbol, written verbatim (decision 0017-first-output-slice, §6), and
/// its parameters.
fn check_extern(db: &Database, id: ExternFunctionId, diagnostics: &mut Vec<Diagnostic>) {
    let Some(function) = db.program_now().extern_function(id) else {
        return;
    };
    if let Some(name) = function.name() {
        diagnostics.extend(check_name(
            name,
            &format!("extern function `{}`", name.text()),
            Rule::Unchecked,
        ));
    }
    let signature = db.extern_signature_now(id);
    check_params(db, function.params(), signature.as_ref(), diagnostics);
}

/// Checks the names of the precedence groups of every module (decision
/// 0032, §6): a group's name starts with an uppercase letter
/// (``precedence group `additive` must start with an uppercase letter``).
pub(crate) fn check_groups(db: &Database) -> Vec<Diagnostic> {
    let ast = db.program_now();
    ast.modules()
        .flat_map(|module| ast.precedence_decls(module))
        .filter_map(|(_, group)| {
            let name = group.name();
            check_name(
                name,
                &format!("precedence group `{}`", name.text()),
                Rule::Upper(None),
            )
        })
        .collect()
}

/// Checks the declared class `class`: its name and the names of its fields.
/// An anonymous class has no name, and its members are not checked here.
fn check_class(db: &Database, class: ClassId, diagnostics: &mut Vec<Diagnostic>) {
    let ast = db.program_now();
    let Some(node) = ast.class(class).filter(|class| !class.is_anonymous()) else {
        return;
    };
    if let Some(name) = node.name() {
        diagnostics.extend(check_name(
            name,
            &format!("class `{}`", name.text()),
            Rule::Upper(None),
        ));
    }
    for &member in node.members() {
        if let MemberId::Field(field) = member {
            diagnostics.extend(check_field(db, field));
        }
    }
}

/// Checks the members of the anonymous classes in the code of the
/// declaration `decl` (see [`outermost_decl`]; decision 0022-factories-and-identity, §2): a field is lowercase, also if
/// its type depends on a value, and a static function is checked like one
/// of a declared class, by its return type if that is known before the
/// class is created.
fn check_anonymous_classes(db: &Database, decl: DeclId, diagnostics: &mut Vec<Diagnostic>) {
    let ast = db.program_now();
    for &class in db.body_scopes().anonymous_classes() {
        let Some(node) = ast.class(class) else {
            continue;
        };
        if outermost_decl(ast, class) != Some(decl) {
            continue;
        }
        for &member in node.members() {
            match member {
                MemberId::Field(field) => {
                    if let Some(name) = ast.field(field).and_then(backseat_ast::Field::name) {
                        diagnostics.extend(check_name(
                            name,
                            &format!("field `{}`", name.text()),
                            Rule::Lower(None),
                        ));
                    }
                }
                MemberId::Function(function) => check_function(db, function, diagnostics),
                MemberId::ComptimeBlock(_) => {}
            }
        }
    }
}

/// The diagnostic of the naming convention for the field `field`, if its
/// name violates it: a field is lowercase, unless its type has an error.
pub(crate) fn check_field(db: &Database, field: FieldId) -> Vec<Diagnostic> {
    let Some(field) = db.program_now().field(field) else {
        return Vec::new();
    };
    let Some(name) = field.name() else {
        return Vec::new();
    };
    let rule = if db.resolve_type_now(field.ty()).is_error() {
        Rule::Unchecked
    } else {
        Rule::Lower(None)
    };
    check_name(name, &format!("field `{}`", name.text()), rule)
        .into_iter()
        .collect()
}

/// Checks the parameters of the parameter list `params`, whose types the
/// signature `signature` holds: a parameter of type `Type` is uppercase,
/// any other lowercase.
fn check_params(
    db: &Database,
    params: ParamListId,
    signature: Option<&FunctionSignature>,
    diagnostics: &mut Vec<Diagnostic>,
) {
    let ast = db.program_now();
    for (index, &param) in ast.params(params).iter().enumerate() {
        let Some(name) = ast.param(param).and_then(backseat_ast::Param::name) else {
            continue;
        };
        let text = name.text();
        let (subject, rule) = match signature.and_then(|signature| signature.params().get(index)) {
            Some(Type::Type) => (
                format!("parameter `{text}` of type `Type`"),
                Rule::Upper(Some(format!("`{text}` has type `Type`"))),
            ),
            Some(Type::Error) | None => (format!("parameter `{text}`"), Rule::Unchecked),
            Some(other) => (
                format!("parameter `{text}`"),
                Rule::Lower(Some(format!(
                    "`{text}` has type {}, not `Type`",
                    describe(db, other)
                ))),
            ),
        };
        diagnostics.extend(check_name(name, &subject, rule));
    }
}

/// Checks the bindings of the `comptime let` statements of the body `body`
/// once the types of their initializers are known: a binding whose value
/// is a `Type`, a function that returns `Type` or a memoized factory is
/// uppercase, any other
/// lowercase.
fn check_bindings(db: &Database, body: &Block, diagnostics: &mut Vec<Diagnostic>) {
    let ast = db.program_now();
    for &statement in body.statements() {
        let Some(&Stmt::ComptimeLet {
            binding,
            initializer,
        }) = ast.stmt(statement)
        else {
            continue;
        };
        diagnostics.extend(check_binding(db, binding, initializer));
    }
}

/// The diagnostic of the binding `binding` with the initializer
/// `initializer`, if its name violates the convention.
fn check_binding(db: &Database, binding: BindingId, initializer: ExprId) -> Option<Diagnostic> {
    let name = db.program_now().binding(binding)?.name()?;
    let text = name.text();
    let rule = match db.type_of_now(initializer) {
        Some(Type::Type) => Rule::Upper(Some(format!("`{text}` holds a `Type`"))),
        Some(Type::Function(function))
            if db
                .function_signature_now(function)
                .is_some_and(|signature| *signature.return_type() == Type::Type) =>
        {
            let function = db
                .function_name_now(function)
                .unwrap_or_else(|| "?".to_owned());
            Rule::Upper(Some(format!(
                "`{text}` holds the function `{function}`, which returns `Type`"
            )))
        }
        // A memoized factory returns `Type` (decision
        // 0022-factories-and-identity, §8).
        Some(ty @ Type::Memoized(_)) => Rule::Upper(Some(format!(
            "`{text}` holds {}, which returns `Type`",
            describe(db, &ty)
        ))),
        Some(Type::Error) | None => Rule::Unchecked,
        Some(Type::PerCall) => per_call_rule(db, text, initializer),
        Some(other @ (Type::Function(_) | Type::ExternFunction(_) | Type::CreatedFunction(..))) => {
            Rule::Lower(Some(format!(
                "`{text}` holds the {}, which does not return `Type`",
                describe(db, &other)
            )))
        }
        Some(other) => Rule::Lower(Some(format!(
            "`{text}` holds {}, not a `Type`",
            with_article(&describe(db, &other))
        ))),
    };
    check_name(name, &format!("binding `{text}`"), rule)
}

/// The rule for the binding `text` whose initializer `initializer` is known
/// per call (decision 0029-parameter-dependent-paths, §12): the case of the
/// last segment of the dependent path call that the value comes from,
/// through `comptime`, an `unsafe` tail and other bindings known per call;
/// a caseless name, or a value without such a call, is not checked.
fn per_call_rule(db: &Database, text: &str, initializer: ExprId) -> Rule {
    let ast = db.program_now();
    let Some(call) = crate::dependent::origin_call(db, initializer) else {
        return Rule::Unchecked;
    };
    let Some(backseat_ast::Expr::Call { callee, .. }) = ast.expr(call) else {
        return Rule::Unchecked;
    };
    let Some((left, name)) = crate::path::dependent_callee(db, *callee) else {
        return Rule::Unchecked;
    };
    let left = crate::resolve::node_span(db, left.into())
        .and_then(|span| db.source_text_of(span))
        .unwrap_or("…");
    let callee = format!("{left}::{}", name.text());
    match case_of(name.text()) {
        Some(Case::Upper) => Rule::Upper(Some(format!(
            "`{text}` holds the result of `{callee}`, whose name starts with an uppercase letter"
        ))),
        Some(Case::Lower) => Rule::Lower(Some(format!(
            "`{text}` holds the result of `{callee}`, whose name starts with a lowercase letter"
        ))),
        None => Rule::Unchecked,
    }
}

/// `described`, a type described as `` `I32` ``, with its indefinite
/// article: "an" before a name that starts with `A`, `E`, `I` or `O`
/// (`` an `I32` ``), otherwise "a" (`` a `Unit` ``, `` a `TokenSequence` ``).
fn with_article(described: &str) -> String {
    let first = described.chars().find(|c| c.is_alphanumeric());
    let article = if matches!(first, Some('A' | 'E' | 'I' | 'O' | 'a' | 'e' | 'i' | 'o')) {
        "an"
    } else {
        "a"
    };
    format!("{article} {described}")
}

/// The diagnostic `E0055` for the declared name `name`, described as
/// `subject` (``class `point` ``), if it is `Self` or violates `rule`.
fn check_name(name: &Ident, subject: &str, rule: Rule) -> Option<Diagnostic> {
    let text = name.text();
    let span = name.provenance().span();
    if text == SELF {
        let diagnostic = Diagnostic::error(SELF_RESERVED)
            .with_code(NAMING_CONVENTION)
            .with_help(CHOOSE_ANOTHER_NAME);
        let diagnostic = match span {
            Some(span) => diagnostic.with_primary_label_message(span, "reserved name"),
            None => diagnostic,
        };
        return Some(with_splice(name, diagnostic));
    }
    let (expected, note) = match rule {
        Rule::Upper(note) => (Case::Upper, note),
        Rule::Lower(note) => (Case::Lower, note),
        Rule::Unchecked => return None,
    };
    let found = case_of(text)?;
    if found == expected {
        return None;
    }
    let (letter, label) = match expected {
        Case::Upper => ("an uppercase letter", "expected an uppercase first letter"),
        Case::Lower => ("a lowercase letter", "expected a lowercase first letter"),
    };
    let mut diagnostic = Diagnostic::error(format!("{subject} must start with {letter}"))
        .with_code(NAMING_CONVENTION);
    if let Some(span) = span {
        diagnostic = diagnostic.with_primary_label_message(span, label);
    }
    if let Some(note) = note {
        diagnostic = diagnostic.with_note(note);
    }
    if name.provenance().splice().is_some() {
        // The name is not written where it is declared, so no rename can be
        // suggested (owner preference 2 on #334).
        return Some(with_splice(name, diagnostic));
    }
    let renamed = convert(text, expected);
    Some(match rename_problem(name, &renamed) {
        None => diagnostic.with_help(format!("rename it to `{renamed}`")),
        Some(problem) => diagnostic.with_note(problem).with_help(CHOOSE_ANOTHER_NAME),
    })
}

/// `diagnostic` with the note "the name comes from this splice" if `name`
/// came through a splice `$(…)` (owner preference 2 on #334), and the same
/// text as a label on the splice unless the primary label is already there:
/// a name that the splice created has the splice's span, a name taken over
/// from another literal keeps the span where it was written.
fn with_splice(name: &Ident, diagnostic: Diagnostic) -> Diagnostic {
    let Some(splice) = name.provenance().splice() else {
        return diagnostic;
    };
    let at_name = diagnostic
        .primary_label()
        .is_some_and(|label| label.span() == splice);
    let diagnostic = if at_name {
        diagnostic
    } else {
        diagnostic.with_secondary_label(splice, FROM_SPLICE)
    };
    diagnostic.with_note(FROM_SPLICE)
}

/// Why the mechanical rename `renamed` of `name` is no valid name, if it is
/// not: it is `Self`, a keyword, or the name itself (a deciding character
/// without the other case).
fn rename_problem(name: &Ident, renamed: &str) -> Option<String> {
    if renamed == SELF {
        return Some(format!("`{SELF}` is reserved for the enclosing class"));
    }
    if is_keyword(name, renamed) {
        return Some(format!("`{renamed}` is a keyword"));
    }
    if renamed == name.text() {
        let letter = deciding_char(renamed).map_or_else(String::new, String::from);
        return Some(format!("`{letter}` has no other case"));
    }
    None
}

/// Whether `text` is a keyword, as the lexer of the file of `name` reads
/// it.
fn is_keyword(name: &Ident, text: &str) -> bool {
    let Some(span) = name.provenance().span() else {
        return false;
    };
    let Ok(lexed) = backseat_syntax::lex(span.file(), text) else {
        return false;
    };
    matches!(lexed.tokens(), [token] if token.kind() != SyntaxKind::Ident)
}

/// The first character of `name` that is not `_`, which decides its case.
fn deciding_char(name: &str) -> Option<char> {
    name.chars().find(|&c| c != '_')
}

/// The case of `name`, or `None` if its deciding character is caseless or
/// it has none.
fn case_of(name: &str) -> Option<Case> {
    let c = deciding_char(name)?;
    if c.is_uppercase() || is_titlecase(c) {
        Some(Case::Upper)
    } else if c.is_lowercase() {
        Some(Case::Lower)
    } else {
        None
    }
}

/// Whether `c` is a titlecase letter (general category `Lt`), which counts
/// as uppercase.
const fn is_titlecase(c: char) -> bool {
    matches!(
        c,
        '\u{01C5}'
            | '\u{01C8}'
            | '\u{01CB}'
            | '\u{01F2}'
            | '\u{1F88}'..='\u{1F8F}'
            | '\u{1F98}'..='\u{1F9F}'
            | '\u{1FA8}'..='\u{1FAF}'
            | '\u{1FBC}'
            | '\u{1FCC}'
            | '\u{1FFC}'
    )
}

/// `name` with its deciding character converted to the case `case` with the
/// full Unicode case mapping (`ß` becomes `SS`); the leading `_` stay.
fn convert(name: &str, case: Case) -> String {
    let mut converted = String::with_capacity(name.len());
    let mut chars = name.chars();
    for c in chars.by_ref() {
        if c == '_' {
            converted.push(c);
            continue;
        }
        match case {
            Case::Upper => converted.extend(c.to_uppercase()),
            Case::Lower => converted.extend(c.to_lowercase()),
        }
        break;
    }
    converted.extend(chars);
    converted
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_character_that_is_not_an_underscore_decides_the_case() {
        assert_eq!(case_of("Point"), Some(Case::Upper));
        assert_eq!(case_of("point"), Some(Case::Lower));
        assert_eq!(case_of("_Point"), Some(Case::Upper));
        assert_eq!(case_of("__point"), Some(Case::Lower));
        assert_eq!(case_of("_1"), None);
        assert_eq!(case_of("_"), None);
        assert_eq!(case_of("名前"), None);
        assert_eq!(case_of("Ärger"), Some(Case::Upper));
        assert_eq!(case_of("ärger"), Some(Case::Lower));
    }

    #[test]
    fn titlecase_letters_count_as_uppercase() {
        assert_eq!(case_of("ǅemal"), Some(Case::Upper));
        assert_eq!(case_of("ᾈ"), Some(Case::Upper));
        assert_eq!(case_of("ǆemal"), Some(Case::Lower));
        assert!(!is_titlecase('D'));
        assert!(!is_titlecase('ǆ'));
    }

    #[test]
    fn letters_with_the_lowercase_property_but_another_category_are_lowercase() {
        // U+00AA FEMININE ORDINAL INDICATOR is `Lo` but has the property
        // `Lowercase`.
        assert_eq!(case_of("ª"), Some(Case::Lower));
    }

    #[test]
    fn the_conversion_uses_the_full_case_mapping_and_keeps_leading_underscores() {
        assert_eq!(convert("point", Case::Upper), "Point");
        assert_eq!(convert("Point", Case::Lower), "point");
        assert_eq!(convert("_box", Case::Upper), "_Box");
        assert_eq!(convert("ßeta", Case::Upper), "SSeta");
        assert_eq!(convert("ǅemal", Case::Lower), "ǆemal");
        assert_eq!(convert("ĸ", Case::Upper), "ĸ");
    }
}
