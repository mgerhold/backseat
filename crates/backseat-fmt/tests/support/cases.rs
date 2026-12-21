//! Before/after cases shared by the test targets of the formatting rules: the [`cases!`] macro
//! and [`assert_formats`].

use super::guarantees::format;

/// Declares before/after cases: one test per case, and `CASES` with all of them. The including
/// test target imports [`assert_formats`], which each test calls.
macro_rules! cases {
    ($($(#[doc = $doc:literal])* $name:ident: $input:expr => $expected:expr;)*) => {
        $(
            $(#[doc = $doc])*
            #[test]
            fn $name() {
                assert_formats($input, $expected);
            }
        )*

        /// The name, input and expected output of every case.
        const CASES: &[(&str, &str, &str)] = &[$((stringify!($name), $input, $expected)),*];
    };
}

pub(crate) use cases;

/// Asserts that `input` is formatted to `expected`.
pub(crate) fn assert_formats(input: &str, expected: &str) {
    let formatted = format(input);
    assert_eq!(
        formatted.text(),
        expected,
        "\n--- input ---\n{input}\n--- actual ---\n{}\n--- expected ---\n{expected}",
        formatted.text()
    );
}
