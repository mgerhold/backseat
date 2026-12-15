//! The interpreter has no path to host resources other than through the host interface
//! (decision 0011 §4, decision 0015 §7, roadmap criterion 11): the sources of
//! `backseat-interpreter` and of every package linked into it, as listed by
//! `cargo metadata`, name none of the standard library modules `fs`, `net`, `process`,
//! `env`, `time`, `io` and `os`, use no printing macro and declare no foreign block. The
//! linked packages are exactly those of an allowlist, so a new dependency fails this
//! test until a reviewer has checked it and added it.
//!
//! The scanner tokenizes each file first, dropping comments and literals, and then
//! matches whole tokens. Its own unit tests (`scanner_*`) show what it rejects and what
//! it accepts.
#![cfg(test)]

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::Value;

/// The packages linked into the interpreter, reviewed for host access. Adding a package
/// here requires a review of its sources and of what the scan cannot see (generated
/// code, foreign libraries).
const ALLOWED_PACKAGES: [&str; 5] = [
    "backseat-base",
    "backseat-interpreter",
    "backseat-ir",
    "text-size",
    "thiserror",
];

/// The modules of `std` that give access to host resources.
const FORBIDDEN_MODULES: [&str; 7] = ["fs", "net", "process", "env", "time", "io", "os"];

/// The macros that print to standard output or standard error.
const PRINTING_MACROS: [&str; 5] = ["print", "println", "eprint", "eprintln", "dbg"];

/// A token of Rust source after comments are dropped.
#[derive(Debug, Clone, PartialEq, Eq)]
enum TokenKind {
    /// An identifier or keyword (raw identifiers without their `r#`).
    Ident(String),
    /// A punctuation token: `::`, `!=` or a single character.
    Punct(String),
    /// A string, byte-string, raw-string, character or numeric literal, without its
    /// contents.
    Literal,
    /// A lifetime or label such as `'a`.
    Lifetime,
}

/// A token and the line it starts on.
#[derive(Debug, Clone)]
struct Token {
    /// What the token is.
    kind: TokenKind,
    /// The 1-based line of its first character.
    line: usize,
}

impl Token {
    /// Whether the token is the identifier `name`.
    fn is_ident(&self, name: &str) -> bool {
        matches!(&self.kind, TokenKind::Ident(ident) if ident == name)
    }

    /// Whether the token is the punctuation `punct`.
    fn is_punct(&self, punct: &str) -> bool {
        matches!(&self.kind, TokenKind::Punct(p) if p == punct)
    }

    /// The identifier, if the token is one.
    fn ident(&self) -> Option<&str> {
        match &self.kind {
            TokenKind::Ident(ident) => Some(ident),
            TokenKind::Punct(_) | TokenKind::Literal | TokenKind::Lifetime => None,
        }
    }
}

/// A forbidden form found by the scanner.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Finding {
    /// The 1-based line of the match.
    line: usize,
    /// The matched form, such as `std::fs` or `println!`.
    form: String,
}

/// Whether `c` can continue an identifier.
fn is_ident_continue(c: char) -> bool {
    c == '_' || c.is_alphanumeric()
}

/// Whether `c` can start an identifier.
fn is_ident_start(c: char) -> bool {
    c == '_' || c.is_alphabetic()
}

/// Splits Rust source into tokens, dropping whitespace and comments (line, block,
/// nested and doc comments) and replacing literals by [`TokenKind::Literal`].
fn tokenize(source: &str) -> Vec<Token> {
    let chars: Vec<char> = source.chars().collect();
    let at = |i: usize| chars.get(i).copied();
    let mut tokens = Vec::new();
    let mut line = 1;
    let mut i = 0;
    // Advances over `chars[from..to]`, counting the line breaks it contains.
    let count_lines = |from: usize, to: usize| {
        chars
            .get(from..to.min(chars.len()))
            .map_or(0, |s| s.iter().filter(|&&c| c == '\n').count())
    };
    while let Some(c) = at(i) {
        let start = i;
        let start_line = line;
        let mut kind = None;
        if c.is_whitespace() {
            i += 1;
        } else if c == '/' && at(i + 1) == Some('/') {
            while at(i).is_some_and(|c| c != '\n') {
                i += 1;
            }
        } else if c == '/' && at(i + 1) == Some('*') {
            let mut depth = 0;
            while let Some(c) = at(i) {
                if c == '/' && at(i + 1) == Some('*') {
                    depth += 1;
                    i += 2;
                } else if c == '*' && at(i + 1) == Some('/') {
                    depth -= 1;
                    i += 2;
                    if depth == 0 {
                        break;
                    }
                } else {
                    i += 1;
                }
            }
        } else if let Some(end) = raw_string_end(&chars, i) {
            i = end;
            kind = Some(TokenKind::Literal);
        } else if c == 'r' && at(i + 1) == Some('#') && at(i + 2).is_some_and(is_ident_start) {
            // A raw identifier: `r#std` is the identifier `std`.
            i += 2;
            let ident_start = i;
            while at(i).is_some_and(is_ident_continue) {
                i += 1;
            }
            kind = Some(TokenKind::Ident(chars[ident_start..i].iter().collect()));
        } else if c == '"' || (matches!(c, 'b' | 'c') && at(i + 1) == Some('"')) {
            // A string, byte-string or C-string literal with escapes.
            i += if c == '"' { 1 } else { 2 };
            while let Some(c) = at(i) {
                i += if c == '\\' { 2 } else { 1 };
                if c == '"' {
                    break;
                }
            }
            kind = Some(TokenKind::Literal);
        } else if c == '\'' || (c == 'b' && at(i + 1) == Some('\'')) {
            let quote = if c == '\'' { i } else { i + 1 };
            if at(quote + 1) == Some('\\') {
                // An escaped character literal such as `'\n'`, `'\''` or `'\u{7f}'`.
                i = quote + 3;
                while at(i).is_some_and(|c| c != '\'') {
                    i += 1;
                }
                i += 1;
                kind = Some(TokenKind::Literal);
            } else if at(quote + 2) == Some('\'') {
                // A character literal such as `'a'` or `'"'`.
                i = quote + 3;
                kind = Some(TokenKind::Literal);
            } else {
                // A lifetime or label such as `'a`.
                i = quote + 1;
                while at(i).is_some_and(is_ident_continue) {
                    i += 1;
                }
                kind = Some(TokenKind::Lifetime);
            }
        } else if is_ident_start(c) {
            while at(i).is_some_and(is_ident_continue) {
                i += 1;
            }
            kind = Some(TokenKind::Ident(chars[start..i].iter().collect()));
        } else if c.is_ascii_digit() {
            while at(i).is_some_and(is_ident_continue) {
                i += 1;
            }
            kind = Some(TokenKind::Literal);
        } else if (c == ':' && at(i + 1) == Some(':')) || (c == '!' && at(i + 1) == Some('=')) {
            i += 2;
            kind = Some(TokenKind::Punct(chars[start..i].iter().collect()));
        } else {
            i += 1;
            kind = Some(TokenKind::Punct(c.to_string()));
        }
        line += count_lines(start, i);
        if let Some(kind) = kind {
            tokens.push(Token {
                kind,
                line: start_line,
            });
        }
    }
    tokens
}

/// If a raw string literal (`r"…"`, `r#"…"#`, `br#"…"#`, `cr"…"`) starts at `start`,
/// returns the index after its end.
fn raw_string_end(chars: &[char], start: usize) -> Option<usize> {
    let at = |i: usize| chars.get(i).copied();
    let mut i = start;
    if matches!(at(i), Some('b' | 'c')) {
        i += 1;
    }
    if at(i) != Some('r') {
        return None;
    }
    i += 1;
    let hashes_start = i;
    while at(i) == Some('#') {
        i += 1;
    }
    let hashes = i - hashes_start;
    if at(i) != Some('"') {
        return None;
    }
    i += 1;
    while let Some(c) = at(i) {
        i += 1;
        if c == '"' && (i..i + hashes).all(|j| at(j) == Some('#')) {
            return Some(i + hashes);
        }
    }
    Some(i)
}

/// The names under which `std` is known in a package: `std` itself and every alias
/// declared with `extern crate std as x;`, `use std as x;` or `use std::{self as x}`,
/// also aliases of aliases.
fn std_roots(files: &[Vec<Token>]) -> BTreeSet<String> {
    let mut roots = BTreeSet::from(["std".to_owned()]);
    loop {
        let mut added = false;
        for tokens in files {
            for (i, token) in tokens.iter().enumerate() {
                let Some(name) = token.ident() else { continue };
                if !roots.contains(name) {
                    continue;
                }
                let mut aliases = Vec::new();
                // `R as x`, in `extern crate`, `use` or a group.
                if tokens.get(i + 1).is_some_and(|t| t.is_ident("as")) {
                    aliases.extend(tokens.get(i + 2));
                }
                // `R::{self as x}`, also within nested groups of the root's group.
                if tokens.get(i + 1).is_some_and(|t| t.is_punct("::"))
                    && tokens.get(i + 2).is_some_and(|t| t.is_punct("{"))
                {
                    for start in group_items(tokens, i + 3) {
                        if tokens.get(start).is_some_and(|t| t.is_ident("self"))
                            && tokens.get(start + 1).is_some_and(|t| t.is_ident("as"))
                        {
                            aliases.extend(tokens.get(start + 2));
                        }
                    }
                }
                for alias in aliases.into_iter().filter_map(Token::ident) {
                    if alias != "_" && roots.insert(alias.to_owned()) {
                        added = true;
                    }
                }
            }
        }
        if !added {
            return roots;
        }
    }
}

/// The token indices at which the items of the group starting at `start` (just after
/// its `{`) begin. Items of nested anonymous groups (`{ {fs, io} }`) count as items of
/// the group, since they share its prefix.
fn group_items(tokens: &[Token], start: usize) -> Vec<usize> {
    let mut items = Vec::new();
    // The open braces of nested anonymous groups and of groups inside an item.
    let mut anonymous = 0_usize;
    let mut depth = 0_usize;
    let mut item_start = true;
    for (i, token) in tokens.iter().enumerate().skip(start) {
        if token.is_punct("{") {
            if item_start && depth == 0 {
                anonymous += 1;
            } else {
                depth += 1;
            }
        } else if token.is_punct("}") {
            if depth > 0 {
                depth -= 1;
            } else if anonymous > 0 {
                anonymous -= 1;
            } else {
                break;
            }
            item_start = false;
        } else if token.is_punct(",") && depth == 0 {
            item_start = true;
        } else {
            if item_start {
                items.push(i);
            }
            item_start = false;
        }
    }
    items
}

/// Scans the tokens of one file of a package whose `std` roots are `roots`.
fn scan_tokens(tokens: &[Token], roots: &BTreeSet<String>) -> Vec<Finding> {
    let mut findings = Vec::new();
    let mut report = |line: usize, form: String| findings.push(Finding { line, form });
    for (i, token) in tokens.iter().enumerate() {
        let next = |offset: usize| tokens.get(i + offset);
        let Some(name) = token.ident() else { continue };
        if roots.contains(name) && next(1).is_some_and(|t| t.is_punct("::")) {
            let Some(segment) = next(2) else { continue };
            if let Some(module) = segment.ident() {
                // `std::env!` is the compile-time macro, not the module.
                if FORBIDDEN_MODULES.contains(&module) && !next(3).is_some_and(|t| t.is_punct("!"))
                {
                    report(token.line, format!("{name}::{module}"));
                }
            } else if segment.is_punct("*") {
                report(token.line, format!("{name}::*"));
            } else if segment.is_punct("{") {
                for start in group_items(tokens, i + 3) {
                    let Some(item) = tokens.get(start) else {
                        continue;
                    };
                    if let Some(module) = item.ident().filter(|m| FORBIDDEN_MODULES.contains(m)) {
                        report(item.line, format!("{name}::{{{module}}}"));
                    } else if item.is_punct("*") {
                        report(item.line, format!("{name}::{{*}}"));
                    }
                }
            }
        }
        if PRINTING_MACROS.contains(&name) && next(1).is_some_and(|t| t.is_punct("!")) {
            report(token.line, format!("{name}!"));
        }
        if name == "extern" {
            let abi = next(1).is_some_and(|t| t.kind == TokenKind::Literal);
            let brace = next(if abi { 2 } else { 1 });
            if brace.is_some_and(|t| t.is_punct("{")) {
                let form = if abi {
                    "extern \"…\" { … }"
                } else {
                    "extern { … }"
                };
                report(token.line, form.to_owned());
            }
        }
    }
    findings
}

/// Scans the source files of one package, given as `(name, source)` pairs, and returns
/// the findings per file name.
fn scan_package(files: &[(String, String)]) -> Vec<(String, Finding)> {
    let tokens: Vec<Vec<Token>> = files.iter().map(|(_, source)| tokenize(source)).collect();
    let roots = std_roots(&tokens);
    files
        .iter()
        .zip(&tokens)
        .flat_map(|((name, _), tokens)| {
            scan_tokens(tokens, &roots)
                .into_iter()
                .map(|finding| (name.clone(), finding))
        })
        .collect()
}

/// Scans a single source text as a package of one file.
fn scan(source: &str) -> Vec<String> {
    scan_package(&[("fixture.rs".to_owned(), source.to_owned())])
        .into_iter()
        .map(|(_, finding)| finding.form)
        .collect()
}

/// Every `.rs` file under `dir`, recursively, in sorted order.
fn rust_files(dir: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    let mut entries: Vec<PathBuf> = fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect();
    entries.sort();
    for path in entries {
        if path.is_dir() {
            files.extend(rust_files(&path));
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            files.push(path);
        }
    }
    files
}

/// The target whose dependency graph is scanned: the project's explicit target
/// (architecture §11).
const TARGET: &str = "x86_64-unknown-linux-gnu";

/// The packages in the normal dependency tree of `backseat-interpreter`, itself included,
/// that are not proc-macro crates: their names and the directories of their library
/// targets.
///
/// The dependency graph is resolved for [`TARGET`] only. Without the filter, `cargo metadata`
/// needs the sources of the dependencies of every platform, which `--offline` cannot provide
/// where only the packages for this target were downloaded (as in CI).
fn linked_packages() -> BTreeMap<String, PathBuf> {
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../Cargo.toml");
    let output = Command::new(env!("CARGO"))
        .args(["metadata", "--locked", "--offline", "--format-version", "1"])
        .args(["--filter-platform", TARGET])
        .arg("--manifest-path")
        .arg(&manifest)
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "cargo metadata failed: {stderr}");
    let metadata: Value = serde_json::from_slice(&output.stdout).unwrap();

    let packages: BTreeMap<&str, &Value> = metadata["packages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|package| (package["id"].as_str().unwrap(), package))
        .collect();
    let nodes: BTreeMap<&str, &Value> = metadata["resolve"]["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|node| (node["id"].as_str().unwrap(), node))
        .collect();
    let root = packages
        .values()
        .find(|package| package["name"] == "backseat-interpreter" && package["source"].is_null())
        .unwrap()["id"]
        .as_str()
        .unwrap();

    let mut linked = BTreeMap::new();
    let mut pending = vec![root];
    let mut visited = BTreeSet::new();
    while let Some(id) = pending.pop() {
        if !visited.insert(id) {
            continue;
        }
        let package = packages[id];
        let targets = package["targets"].as_array().unwrap();
        // Proc-macro crates run inside the compiler and are not linked.
        let is_proc_macro = targets.iter().any(|target| {
            target["kind"]
                .as_array()
                .unwrap()
                .iter()
                .any(|kind| kind == "proc-macro")
        });
        if is_proc_macro {
            continue;
        }
        let library = targets
            .iter()
            .find(|target| {
                target["kind"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|kind| matches!(kind.as_str(), Some("lib" | "rlib")))
            })
            .unwrap_or_else(|| panic!("{id} has no library target"));
        let src = Path::new(library["src_path"].as_str().unwrap())
            .parent()
            .unwrap()
            .to_path_buf();
        linked.insert(package["name"].as_str().unwrap().to_owned(), src);
        // Follow normal dependencies only: build and dev dependencies are not linked.
        for dep in nodes[id]["deps"].as_array().unwrap() {
            let normal = dep["dep_kinds"]
                .as_array()
                .unwrap()
                .iter()
                .any(|kind| kind["kind"].is_null());
            if normal {
                pending.push(dep["pkg"].as_str().unwrap());
            }
        }
    }
    linked
}

#[test]
fn linked_packages_are_exactly_the_reviewed_ones() {
    let linked: Vec<String> = linked_packages().into_keys().collect();
    assert_eq!(
        linked, ALLOWED_PACKAGES,
        "the packages linked into the interpreter changed; review the new ones for \
         access to host resources and update the allowlist"
    );
}

#[test]
fn linked_packages_name_no_host_resources() {
    let mut violations = Vec::new();
    for (package, src) in linked_packages() {
        let files: Vec<(String, String)> = rust_files(&src)
            .into_iter()
            .map(|path| {
                let source = fs::read_to_string(&path).unwrap();
                // The path relative to the package, such as `src/lib.rs`.
                let root = src.parent().unwrap_or(&src);
                let name = path
                    .strip_prefix(root)
                    .unwrap_or(&path)
                    .display()
                    .to_string();
                (name, source)
            })
            .collect();
        assert!(
            !files.is_empty(),
            "{package}: no sources in {}",
            src.display()
        );
        for (file, finding) in scan_package(&files) {
            violations.push(format!(
                "{package}: {file}:{}: {}",
                finding.line, finding.form
            ));
        }
    }
    assert!(
        violations.is_empty(),
        "forbidden uses of host resources:\n{}",
        violations.join("\n")
    );
}

#[test]
fn scanner_rejects_each_forbidden_module() {
    for module in FORBIDDEN_MODULES {
        assert_eq!(
            scan(&format!("use std::{module}::Thing;")),
            [format!("std::{module}")]
        );
    }
    assert_eq!(scan("let t = ::std::time::Instant::now();"), ["std::time"]);
    assert_eq!(
        scan("fn f() -> std::io::Result<()> { todo!() }"),
        ["std::io"]
    );
}

#[test]
fn scanner_rejects_grouped_and_nested_imports() {
    assert_eq!(scan("use std::{fs, io};"), ["std::{fs}", "std::{io}"]);
    assert_eq!(
        scan("use std::{collections::HashMap, net::{TcpStream, UdpSocket}};"),
        ["std::{net}"]
    );
    assert_eq!(
        scan("use std::{fmt, {process::Command, {env}}};"),
        ["std::{process}", "std::{env}"]
    );
    assert_eq!(scan("use {crate::X, std::os::unix};"), ["std::os"]);
    // The group ends at its closing brace: `io` belongs to the outer group.
    assert_eq!(scan("use {std::{fmt}, io};"), Vec::<String>::new());
}

#[test]
fn scanner_rejects_glob_imports_of_the_root() {
    assert_eq!(scan("use std::*;"), ["std::*"]);
    assert_eq!(scan("use std::{fmt, *};"), ["std::{*}"]);
}

#[test]
fn scanner_rejects_aliases_of_std() {
    assert_eq!(
        scan("use std as s;\nfn f() { s::fs::read(\"x\"); }"),
        ["s::fs"]
    );
    assert_eq!(
        scan("extern crate std as core;\nuse core::env::var;"),
        ["core::env"]
    );
    assert_eq!(scan("use std::{self as s};\nuse s::{net};"), ["s::{net}"]);
    // An alias of an alias, declared before or after its use.
    assert_eq!(
        scan("use b::time::Instant;\nuse std as a;\nuse a as b;"),
        ["b::time"]
    );
    // An alias declared in another file of the package applies to all files.
    let files = [
        (
            "lib.rs".to_owned(),
            "pub extern crate std as host;".to_owned(),
        ),
        ("io.rs".to_owned(), "use crate::host::io;".to_owned()),
    ];
    let findings = scan_package(&files);
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].0, "io.rs");
    assert_eq!(
        findings[0].1,
        Finding {
            line: 1,
            form: "host::io".to_owned()
        }
    );
}

#[test]
fn scanner_sees_through_whitespace_comments_and_raw_identifiers() {
    assert_eq!(
        scan("std /* hidden */ ::\n  // also hidden\n fs::read"),
        ["std::fs"]
    );
    assert_eq!(scan("r#std::r#process::exit(1)"), ["std::process"]);
}

#[test]
fn scanner_rejects_printing_macros() {
    for name in PRINTING_MACROS {
        assert_eq!(scan(&format!("{name}!(\"x\");")), [format!("{name}!")]);
    }
    assert_eq!(scan("std::println!(\"x\");"), ["println!"]);
}

#[test]
fn scanner_rejects_foreign_blocks() {
    assert_eq!(
        scan("extern \"C\" { fn getenv(name: *const u8) -> *mut u8; }"),
        ["extern \"…\" { … }"]
    );
    assert_eq!(scan("unsafe extern \"C\" {}"), ["extern \"…\" { … }"]);
    assert_eq!(scan("extern {}"), ["extern { … }"]);
}

#[test]
fn scanner_reports_lines() {
    let findings = scan_package(&[(
        "f.rs".to_owned(),
        "// one\n/* two\n three */ \"four\n\"\nuse std::fs;".to_owned(),
    )]);
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].1.line, 5);
}

#[test]
fn scanner_ignores_comments_and_literals() {
    let source = r##"
        // use std::fs;
        /// use std::net;
        //! println!("x");
        /* use std::process; /* nested */ use std::env; */
        /** extern "C" {} */
        const A: &str = "std::fs::read";
        const B: &str = "escaped \" std::io";
        const C: &[u8] = b"std::os";
        const D: &str = r#"std::time " println!()"#;
        const E: &[u8] = br"std::net";
        const F: &std::ffi::CStr = c"std::env";
        const G: char = '"';
        const H: char = '\'';
        const I: u8 = b'"';
    "##;
    assert_eq!(scan(source), Vec::<String>::new());
}

#[test]
fn scanner_matches_after_character_literals_and_lifetimes() {
    assert_eq!(scan("let c = '\"'; std::fs::read(\"x\");"), ["std::fs"]);
    assert_eq!(
        scan("let c = '\\u{22}'; std::fs::read(\"x\");"),
        ["std::fs"]
    );
    assert_eq!(
        scan("fn f<'a>(x: &'a str) -> &'a str { std::env::var(x) }"),
        ["std::env"]
    );
}

#[test]
fn scanner_accepts_harmless_forms() {
    let source = r#"
        use std::fmt;
        use std::{collections::HashMap, fmt::Display};
        use stdx::fs;
        use my_std::env;
        use std::fsx;
        use core::time::Duration;
        const OUT: &str = env!("OUT_DIR");
        const DIR: &str = std::env!("CARGO_MANIFEST_DIR");
        fn f<'a>(x: &'a str) -> &'a str { x }
        fn println() {}
        fn g(print: bool) -> bool { print != true }
        extern crate alloc;
        extern "C" fn callback() {}
    "#;
    assert_eq!(scan(source), Vec::<String>::new());
}
