//! Module names (decision 0025-modules-imports-and-the-scheduler, §4): every path component of
//! a module below `src/` is a lowercase identifier in NFC that is not a keyword, and `self`,
//! `this` and `super` are reserved. A component that breaks the rule is `E0064`, a diagnostic
//! without location.

use std::ffi::OsStr;

use backseat_base::SourceMap;
use backseat_diagnostics::Diagnostic;
use backseat_syntax::SyntaxKind;
use unicode_normalization::UnicodeNormalization as _;

/// The code of an invalid module name (development guide §6.1).
pub(crate) const INVALID_MODULE_NAME: &str = "E0064";

/// The names reserved for relative paths (decision 0025 §4, owner R8.5).
const RESERVED: [&str; 3] = ["self", "this", "super"];

/// The top-level module names reserved by the compiler, each with the note of its `E0064`
/// (decision 0033-core-library-and-prelude, §2, §3): the embedded `core` library and the
/// namespace of intrinsic attributes.
const RESERVED_TOP_LEVEL: [(&str, &str); 2] = [
    ("core", "reserved for the core library"),
    ("intrinsic", "reserved for intrinsic attributes"),
];

/// What a checked name belongs to: a file (its stem is the module's name) or a directory.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Entry {
    /// A file with the extension `.bs`.
    File,
    /// A directory below `src/`.
    Directory,
}

/// Why a name is not a valid module name.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Problem {
    /// The name is not an identifier.
    NotIdentifier,
    /// The name is a keyword.
    Keyword,
    /// The name is `self`, `this` or `super`.
    Reserved,
    /// The name is an identifier, but not in NFC.
    NotNfc,
    /// The name starts with an uppercase letter.
    Uppercase,
}

/// The problem of `name` as a module name, or `None` for a valid name.
pub(crate) fn check(name: &str) -> Option<Problem> {
    if RESERVED.contains(&name) {
        return Some(Problem::Reserved);
    }
    let nfc: String = name.nfc().collect();
    match single_token(&nfc) {
        Some(SyntaxKind::Ident) => {}
        Some(kind) if kind.name().ends_with("Kw") => return Some(Problem::Keyword),
        Some(_) | None => return Some(Problem::NotIdentifier),
    }
    if nfc != name {
        return Some(Problem::NotNfc);
    }
    if starts_uppercase(name) {
        return Some(Problem::Uppercase);
    }
    None
}

/// The `E0064` diagnostic of the file or directory `entry` whose name `name` is not a valid
/// module name, or `None` if it is valid. For a file, `name` is the whole file name, with the
/// extension `.bs`. Directly below `src/` (`top_level`), the names `core` and `intrinsic` are
/// reserved too.
pub(crate) fn diagnostic(entry: Entry, name: &OsStr, top_level: bool) -> Option<Diagnostic> {
    let shown = name.to_string_lossy();
    let Some(text) = name.to_str() else {
        return Some(invalid(
            entry,
            &shown,
            "the name is not valid UTF-8".to_owned(),
        ));
    };
    let stem = match entry {
        Entry::File => text.strip_suffix(".bs").unwrap_or(text),
        Entry::Directory => text,
    };
    if top_level
        && let Some((_, note)) = RESERVED_TOP_LEVEL
            .iter()
            .find(|(reserved, _)| *reserved == stem)
    {
        return Some(invalid(entry, text, (*note).to_owned()));
    }
    let problem = check(stem)?;
    let note = match problem {
        Problem::NotIdentifier => format!("`{stem}` is not an identifier"),
        Problem::Keyword => format!("`{stem}` is a keyword"),
        Problem::Reserved => format!("`{stem}` is reserved for relative paths"),
        Problem::NotNfc => "the name is not in Unicode Normalization Form C".to_owned(),
        Problem::Uppercase => format!("`{stem}` starts with an uppercase letter"),
    };
    let diagnostic = invalid(entry, text, note);
    Some(match suggestion(stem) {
        Some(renamed) => {
            let extension = match entry {
                Entry::File => ".bs",
                Entry::Directory => "",
            };
            diagnostic.with_help(format!("rename it to `{renamed}{extension}`"))
        }
        None => diagnostic,
    })
}

/// The `E0064` diagnostic of the entry named `shown`, with the note `note`.
fn invalid(entry: Entry, shown: &str, note: String) -> Diagnostic {
    let kind = match entry {
        Entry::File => "file",
        Entry::Directory => "directory",
    };
    Diagnostic::error(format!(
        "the {kind} name `{shown}` is not a valid module name"
    ))
    .with_code(INVALID_MODULE_NAME)
    .with_note(note)
}

/// The valid module name that follows from `name` by replacing `-` with `_` and lowercasing
/// its first letter, if that changes the name and gives a valid one.
fn suggestion(name: &str) -> Option<String> {
    let renamed = to_lowercase_start(&name.replace('-', "_"));
    (renamed != name && check(&renamed).is_none()).then_some(renamed)
}

/// The kind of the only token of `text`, if it lexes as one token without diagnostics.
fn single_token(text: &str) -> Option<SyntaxKind> {
    let file = SourceMap::new().add("name", text).ok()?;
    let lexed = backseat_syntax::lex(file, text).ok()?;
    match lexed.tokens() {
        [token] if lexed.diagnostics().is_empty() => Some(token.kind()),
        _ => None,
    }
}

/// Whether the case of `name` is uppercase by the case rule of decision 0020 §10: its first
/// character that is not `_` is uppercase or titlecase.
fn starts_uppercase(name: &str) -> bool {
    name.chars().find(|&c| c != '_').is_some_and(|c| {
        c.is_uppercase() || (!c.is_lowercase() && c.to_lowercase().ne(std::iter::once(c)))
    })
}

/// `name` with its first character that is not `_` converted to lowercase.
fn to_lowercase_start(name: &str) -> String {
    let mut converted = String::with_capacity(name.len());
    let mut chars = name.chars();
    for c in chars.by_ref() {
        if c == '_' {
            converted.push(c);
        } else {
            converted.extend(c.to_lowercase());
            break;
        }
    }
    converted.extend(chars);
    converted
}

#[cfg(test)]
mod tests {
    use std::ffi::OsString;
    use std::os::unix::ffi::OsStringExt as _;

    use super::*;

    /// The message, notes and help of the diagnostic for `name` below a directory of `src/`, or
    /// `None` for a valid name.
    fn report(entry: Entry, name: &str) -> Option<(String, Vec<String>, Vec<String>)> {
        report_at(entry, name, false)
    }

    /// The message, notes and help of the diagnostic for `name`, directly below `src/` if
    /// `top_level`, or `None` for a valid name.
    fn report_at(
        entry: Entry,
        name: &str,
        top_level: bool,
    ) -> Option<(String, Vec<String>, Vec<String>)> {
        diagnostic(entry, OsStr::new(name), top_level).map(|diagnostic| {
            assert_eq!(
                diagnostic
                    .code()
                    .map(backseat_diagnostics::DiagnosticCode::as_str),
                Some("E0064")
            );
            assert!(diagnostic.primary_label().is_none());
            (
                diagnostic.message().to_owned(),
                diagnostic.notes().to_vec(),
                diagnostic.help().to_vec(),
            )
        })
    }

    #[test]
    fn lowercase_identifiers_are_valid() {
        for name in [
            "shapes",
            "my_shapes",
            "_private",
            "a1",
            "project",
            "größe",
            "_1",
        ] {
            assert_eq!(check(name), None, "{name}");
        }
        assert!(report(Entry::File, "shapes.bs").is_none());
        assert!(report(Entry::File, "project.bs").is_none());
        assert!(report(Entry::Directory, "geometry").is_none());
    }

    #[test]
    fn each_reason_has_its_note_and_help_where_a_rename_follows() {
        let cases = [
            (
                Entry::File,
                "my-shapes.bs",
                "the file name `my-shapes.bs` is not a valid module name",
                "`my-shapes` is not an identifier",
                Some("rename it to `my_shapes.bs`"),
            ),
            (
                Entry::File,
                "2d.bs",
                "the file name `2d.bs` is not a valid module name",
                "`2d` is not an identifier",
                None,
            ),
            (
                Entry::File,
                "import.bs",
                "the file name `import.bs` is not a valid module name",
                "`import` is a keyword",
                None,
            ),
            // `true` and `false` are keywords (decision 0033, §8).
            (
                Entry::File,
                "true.bs",
                "the file name `true.bs` is not a valid module name",
                "`true` is a keyword",
                None,
            ),
            (
                Entry::Directory,
                "false",
                "the directory name `false` is not a valid module name",
                "`false` is a keyword",
                None,
            ),
            (
                Entry::File,
                "self.bs",
                "the file name `self.bs` is not a valid module name",
                "`self` is reserved for relative paths",
                None,
            ),
            (
                Entry::Directory,
                "super",
                "the directory name `super` is not a valid module name",
                "`super` is reserved for relative paths",
                None,
            ),
            (
                Entry::File,
                "Shapes.bs",
                "the file name `Shapes.bs` is not a valid module name",
                "`Shapes` starts with an uppercase letter",
                Some("rename it to `shapes.bs`"),
            ),
            (
                Entry::Directory,
                "My-Shapes",
                "the directory name `My-Shapes` is not a valid module name",
                "`My-Shapes` is not an identifier",
                Some("rename it to `my_Shapes`"),
            ),
            (
                Entry::Directory,
                "My Shapes",
                "the directory name `My Shapes` is not a valid module name",
                "`My Shapes` is not an identifier",
                None,
            ),
            (
                Entry::File,
                // `e` followed by a combining acute accent; its NFC form is `é`.
                "caf\u{65}\u{301}.bs",
                "the file name `caf\u{65}\u{301}.bs` is not a valid module name",
                "the name is not in Unicode Normalization Form C",
                None,
            ),
            (
                Entry::File,
                "_.bs",
                "the file name `_.bs` is not a valid module name",
                "`_` is not an identifier",
                None,
            ),
        ];
        for (entry, name, message, note, help) in cases {
            let (actual_message, notes, helps) = report(entry, name).unwrap();
            assert_eq!(actual_message, message, "{name}");
            assert_eq!(notes, [note], "{name}");
            assert_eq!(helps, help.into_iter().collect::<Vec<_>>(), "{name}");
        }
    }

    #[test]
    fn core_and_intrinsic_are_reserved_at_the_top_level_only() {
        // Decision 0033-core-library-and-prelude, §2, §3.
        for (entry, name, message, note) in [
            (
                Entry::File,
                "core.bs",
                "the file name `core.bs` is not a valid module name",
                "reserved for the core library",
            ),
            (
                Entry::Directory,
                "core",
                "the directory name `core` is not a valid module name",
                "reserved for the core library",
            ),
            (
                Entry::File,
                "intrinsic.bs",
                "the file name `intrinsic.bs` is not a valid module name",
                "reserved for intrinsic attributes",
            ),
            (
                Entry::Directory,
                "intrinsic",
                "the directory name `intrinsic` is not a valid module name",
                "reserved for intrinsic attributes",
            ),
        ] {
            let (actual_message, notes, helps) = report_at(entry, name, true).unwrap();
            assert_eq!(actual_message, message, "{name}");
            assert_eq!(notes, [note], "{name}");
            assert_eq!(helps, Vec::<String>::new(), "{name}");
            // Below a directory, `geometry/core.bs` is the module `geometry::core`.
            assert!(report(entry, name).is_none(), "{name}");
        }
    }

    #[test]
    fn a_name_that_is_not_utf8_is_shown_with_replacements() {
        let name = OsString::from_vec(b"bad\xFF.bs".to_vec());
        let diagnostic = diagnostic(Entry::File, &name, true).unwrap();
        assert_eq!(
            diagnostic.message(),
            "the file name `bad\u{FFFD}.bs` is not a valid module name"
        );
        assert_eq!(diagnostic.notes(), ["the name is not valid UTF-8"]);
        assert_eq!(diagnostic.help().len(), 0);
    }
}
