//! Validation of integer literal tokens (decision 0005, §6).
//!
//! The lexer takes a maximal sequence that starts with an ASCII digit and
//! continues with `XID_Continue` characters as one token, and [`check`] then
//! finds the first problem from left to right, if any. [`digits`] gives the
//! base and the digits of a valid literal, from which later stages compute
//! its value.

use std::ops::Range;

/// The base of an integer literal.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Base {
    /// Base 2, prefix `0b`.
    Binary,
    /// Base 8, prefix `0o`.
    Octal,
    /// Base 10, no prefix.
    Decimal,
    /// Base 16, prefix `0x`.
    Hexadecimal,
}

impl Base {
    /// Whether `c` is a valid digit in this base.
    const fn is_digit(self, c: char) -> bool {
        match self {
            Self::Binary => matches!(c, '0' | '1'),
            Self::Octal => matches!(c, '0'..='7'),
            Self::Decimal => c.is_ascii_digit(),
            Self::Hexadecimal => c.is_ascii_hexdigit(),
        }
    }

    /// The radix of the base, e.g. `2` for binary.
    const fn radix(self) -> u32 {
        match self {
            Self::Binary => 2,
            Self::Octal => 8,
            Self::Decimal => 10,
            Self::Hexadecimal => 16,
        }
    }

    /// The name of the base as used in messages, e.g. `"binary"`.
    pub(crate) const fn name(self) -> &'static str {
        match self {
            Self::Binary => "binary",
            Self::Octal => "octal",
            Self::Decimal => "decimal",
            Self::Hexadecimal => "hexadecimal",
        }
    }
}

/// The first problem of a malformed integer literal. Ranges are byte ranges
/// relative to the start of the token.
#[derive(Clone, PartialEq, Eq, Debug)]
pub(crate) enum Malformed {
    /// An uppercase prefix `0X`, `0O` or `0B`; the range covers the prefix.
    UppercasePrefix {
        /// The prefix.
        range: Range<usize>,
    },
    /// A prefix without digits; the range covers the prefix.
    MissingDigits {
        /// The prefix.
        range: Range<usize>,
    },
    /// A digit separator that is not between two digits.
    Separator {
        /// The offending `_`.
        range: Range<usize>,
    },
    /// A decimal literal with leading zeros; the range covers the digits and
    /// separators of the literal.
    LeadingZeros {
        /// The literal without any suffix.
        range: Range<usize>,
        /// The digits of the literal without separators and leading zeros
        /// (`"0"` if all digits are zeros).
        digits: String,
    },
    /// A decimal digit that is not valid in the literal's base.
    InvalidDigit {
        /// The digit.
        range: Range<usize>,
        /// The digit character.
        digit: char,
        /// The literal's base.
        base: Base,
    },
    /// An unsupported suffix; the range extends to the end of the token.
    Suffix {
        /// The suffix.
        range: Range<usize>,
    },
}

/// The digits of a valid integer literal, without its base prefix and
/// digit separators, together with its radix (decision 0005, §6).
///
/// The value of the literal is the number that the digits denote in the
/// radix; it is unbounded. Obtain it from a CST literal with
/// [`Literal::digits`](crate::cst::Literal::digits).
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct IntLiteralDigits {
    /// The radix: 2, 8, 10 or 16.
    radix: u32,
    /// The digits, at least one, each valid in the radix.
    digits: String,
}

impl IntLiteralDigits {
    /// The radix of the literal: 2 (`0b`), 8 (`0o`), 10 (no prefix) or 16
    /// (`0x`).
    #[must_use]
    pub const fn radix(&self) -> u32 {
        self.radix
    }

    /// The digits of the literal without prefix and separators, e.g. `"FF"`
    /// for `0xF_F`. There is at least one digit, and every digit is valid in
    /// the [radix](Self::radix); hexadecimal digits keep their case, and
    /// leading zeros after a prefix are kept.
    #[must_use]
    pub fn digits(&self) -> &str {
        &self.digits
    }
}

/// Returns the radix and digits of the integer literal token `text`, or
/// `None` if the literal is malformed (then [`check`] reports its problem).
pub(crate) fn digits(text: &str) -> Option<IntLiteralDigits> {
    if check(text).is_some() {
        return None;
    }
    let (base, digits) = match text.get(..2) {
        Some("0x") => (Base::Hexadecimal, text.get(2..)?),
        Some("0o") => (Base::Octal, text.get(2..)?),
        Some("0b") => (Base::Binary, text.get(2..)?),
        _ => (Base::Decimal, text),
    };
    Some(IntLiteralDigits {
        radix: base.radix(),
        digits: digits.chars().filter(|&c| c != '_').collect(),
    })
}

/// Checks an integer literal token, which starts with an ASCII digit, and
/// returns its first problem from left to right, or `None` if it is valid.
pub(crate) fn check(text: &str) -> Option<Malformed> {
    let mut chars = text.chars();
    match (chars.next(), chars.next()) {
        (Some('0'), Some(prefix @ ('x' | 'o' | 'b'))) => {
            let base = match prefix {
                'x' => Base::Hexadecimal,
                'o' => Base::Octal,
                _ => Base::Binary,
            };
            check_digits(text, 2, base, false)
        }
        (Some('0'), Some('X' | 'O' | 'B')) => Some(Malformed::UppercasePrefix { range: 0..2 }),
        (Some('0'), _) => check_after_zero(text),
        _ => check_digits(text, 1, Base::Decimal, true),
    }
}

/// Checks a decimal literal that starts with `0`, which must consist of
/// that digit only.
fn check_after_zero(text: &str) -> Option<Malformed> {
    // `end` is the end of the run of ASCII digits and separators after the
    // `0`; all of them are one byte long.
    let mut end = 1;
    let mut digits = String::new();
    let mut first_separator = None;
    for c in text.get(1..).unwrap_or_default().chars() {
        match c {
            '0'..='9' => digits.push(c),
            '_' => {
                first_separator.get_or_insert(end);
            }
            _ => break,
        }
        end += 1;
    }
    if !digits.is_empty() {
        let significant = digits.trim_start_matches('0');
        let digits = if significant.is_empty() {
            String::from("0")
        } else {
            significant.to_owned()
        };
        return Some(Malformed::LeadingZeros {
            range: 0..end,
            digits,
        });
    }
    if let Some(start) = first_separator {
        return Some(Malformed::Separator {
            range: start..start + 1,
        });
    }
    suffix(text, end)
}

/// Checks the digits of a literal from byte offset `start` (after the prefix
/// or the first decimal digit). `seen_digit` tells whether a digit precedes
/// `start`.
fn check_digits(text: &str, start: usize, base: Base, seen_digit: bool) -> Option<Malformed> {
    let rest = text.get(start..).unwrap_or_default();
    let mut previous_is_digit = seen_digit;
    let mut seen_digit = seen_digit;
    let mut chars = rest.char_indices().peekable();
    while let Some((offset, c)) = chars.next() {
        let position = start + offset;
        if base.is_digit(c) {
            previous_is_digit = true;
            seen_digit = true;
        } else if c == '_' {
            let next_is_digit = chars
                .peek()
                .is_some_and(|&(_, next)| base.is_digit(next) || next.is_ascii_digit());
            if !previous_is_digit || !next_is_digit {
                return Some(Malformed::Separator {
                    range: position..position + 1,
                });
            }
            previous_is_digit = false;
        } else if c.is_ascii_digit() {
            return Some(Malformed::InvalidDigit {
                range: position..position + 1,
                digit: c,
                base,
            });
        } else if !seen_digit {
            break;
        } else {
            return suffix(text, position);
        }
    }
    if seen_digit {
        None
    } else {
        Some(Malformed::MissingDigits { range: 0..start })
    }
}

/// Reports the rest of the token from byte offset `start` as a suffix, if it
/// is not empty.
const fn suffix(text: &str, start: usize) -> Option<Malformed> {
    if start < text.len() {
        Some(Malformed::Suffix {
            range: start..text.len(),
        })
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn valid_literals() {
        for text in [
            "0",
            "1",
            "42",
            "2147483648",
            "1_000",
            "1_0000",
            "123456789012345678901234567890",
            "0x0",
            "0xff",
            "0xFF",
            "0xFfAa",
            "0x00FF",
            "0xFFFF_FFFF",
            "0o7",
            "0o0_7",
            "0b0001",
            "0b1010_1010",
        ] {
            assert_eq!(check(text), None, "{text}");
        }
    }

    #[test]
    fn uppercase_prefixes() {
        for text in ["0X1F", "0O7", "0B1", "0X", "0Xg", "0X_"] {
            assert_eq!(
                check(text),
                Some(Malformed::UppercasePrefix { range: 0..2 }),
                "{text}"
            );
        }
    }

    #[test]
    fn missing_digits() {
        for text in ["0x", "0o", "0b", "0xg", "0bz"] {
            assert_eq!(
                check(text),
                Some(Malformed::MissingDigits { range: 0..2 }),
                "{text}"
            );
        }
    }

    #[test]
    fn misplaced_separators() {
        for (text, at) in [
            ("1__000", 1),
            ("1_000_", 5),
            ("0x_FF", 2),
            ("0b_", 2),
            ("1_", 1),
            ("1_u8", 1),
            ("0x1_g", 3),
            ("0_", 1),
            ("0__u8", 1),
        ] {
            assert_eq!(
                check(text),
                Some(Malformed::Separator { range: at..at + 1 }),
                "{text}"
            );
        }
    }

    #[test]
    fn leading_zeros() {
        for (text, end, digits) in [
            ("00", 2, "0"),
            ("007", 3, "7"),
            ("0_1", 3, "1"),
            ("08", 2, "8"),
            ("0_1_0", 5, "10"),
            ("007u8", 3, "7"),
            ("00__1_", 6, "1"),
        ] {
            assert_eq!(
                check(text),
                Some(Malformed::LeadingZeros {
                    range: 0..end,
                    digits: digits.to_owned()
                }),
                "{text}"
            );
        }
    }

    #[test]
    fn invalid_digits() {
        for (text, at, digit, base) in [
            ("0b102", 4, '2', Base::Binary),
            ("0b2", 2, '2', Base::Binary),
            ("0o78", 3, '8', Base::Octal),
            ("0b1_2", 4, '2', Base::Binary),
        ] {
            assert_eq!(
                check(text),
                Some(Malformed::InvalidDigit {
                    range: at..at + 1,
                    digit,
                    base
                }),
                "{text}"
            );
        }
    }

    #[test]
    fn suffixes() {
        for (text, at) in [
            ("42u8", 2),
            ("12abc", 2),
            ("0x1g", 3),
            ("42é", 2),
            ("0u8", 1),
            ("1x5", 1),
            ("0b1a", 3),
            ("0o7f", 3),
        ] {
            assert_eq!(
                check(text),
                Some(Malformed::Suffix {
                    range: at..text.len()
                }),
                "{text}"
            );
        }
    }

    #[test]
    fn digits_of_valid_literals() {
        for (text, radix, expected) in [
            ("0", 10, "0"),
            ("42", 10, "42"),
            ("1_000", 10, "1000"),
            ("0x00Ff", 16, "00Ff"),
            ("0xFFFF_FFFF", 16, "FFFFFFFF"),
            ("0o0_7", 8, "07"),
            ("0b1010_1010", 2, "10101010"),
        ] {
            let digits = digits(text).unwrap();
            assert_eq!(
                (digits.radix(), digits.digits()),
                (radix, expected),
                "{text}"
            );
        }
    }

    #[test]
    fn malformed_literals_have_no_digits() {
        for text in ["0x", "0X1F", "007", "1__000", "0b102", "42u8", "0_"] {
            assert_eq!(digits(text), None, "{text}");
        }
    }

    #[test]
    fn base_names() {
        assert_eq!(Base::Binary.name(), "binary");
        assert_eq!(Base::Octal.name(), "octal");
        assert_eq!(Base::Decimal.name(), "decimal");
        assert_eq!(Base::Hexadecimal.name(), "hexadecimal");
    }
}
