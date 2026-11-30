//! Unbounded non-negative integer values of integer literals.

use std::cmp::Ordering;
use std::fmt;

/// The value of an integer literal: a non-negative integer of unbounded
/// size.
///
/// The AST stores literal values without any range check; whether a value
/// fits its type is decided by type checking (decision
/// 0005-milestone-1-grammar, §6). Literals are never negative, because the
/// language has no negative literals (a later negation operator is an
/// operation, not part of the literal).
///
/// The value is stored as base-2³² digits ("limbs"), least significant
/// first, without most significant zero limbs, so every value has exactly
/// one representation and the derived equality is numeric equality. Only
/// the operations needed by the AST and its consumers are provided:
/// construction from digits, conversion to `u64`, comparison and decimal
/// display. Values are not used for arithmetic.
#[derive(Clone, Default, PartialEq, Eq, Hash, Debug)]
pub struct IntValue {
    /// Base-2³² digits, least significant first, with no zero limb at the
    /// end. Zero has no limbs.
    limbs: Vec<u32>,
}

impl IntValue {
    /// Parses `digits` as a number in base `radix`.
    ///
    /// `digits` consists only of digits: no sign, base prefix (`0x`) or
    /// separator (`_`). Removing these is the job of the caller, which knows
    /// the literal syntax. Digits above 9 are the letters `a` to `z` in
    /// either case, as in [`u32::from_str_radix`]. Leading zeros are allowed
    /// and do not change the value. The number of digits is not limited.
    ///
    /// # Errors
    ///
    /// Returns a [`ParseIntValueError`] if `radix` is not in `2..=36`, if
    /// `digits` is empty or if it contains a character that is not a digit
    /// in base `radix`.
    pub fn from_str_radix(digits: &str, radix: u32) -> Result<Self, ParseIntValueError> {
        if !(2..=36).contains(&radix) {
            return Err(ParseIntValueError::InvalidRadix { radix });
        }
        if digits.is_empty() {
            return Err(ParseIntValueError::Empty);
        }
        let mut value = Self::default();
        for (offset, character) in digits.char_indices() {
            let digit = character
                .to_digit(radix)
                .ok_or(ParseIntValueError::InvalidDigit {
                    digit: character,
                    offset,
                    radix,
                })?;
            value.mul_add(radix, digit);
        }
        Ok(value)
    }

    /// The value as `u64`, or `None` if it is larger than [`u64::MAX`].
    #[must_use]
    pub fn to_u64(&self) -> Option<u64> {
        match self.limbs.as_slice() {
            [] => Some(0),
            [low] => Some(u64::from(*low)),
            [low, high] => Some(u64::from(*high) << 32 | u64::from(*low)),
            _ => None,
        }
    }

    /// Replaces the value `v` by `v * factor + summand`.
    fn mul_add(&mut self, factor: u32, summand: u32) {
        let mut carry = summand;
        for limb in &mut self.limbs {
            let (high, low) = split(u64::from(*limb) * u64::from(factor) + u64::from(carry));
            *limb = low;
            carry = high;
        }
        if carry != 0 {
            self.limbs.push(carry);
        }
    }

    /// Replaces the value `v` by `v / divisor` and returns `v % divisor`.
    ///
    /// `divisor` must not be zero; it is a constant at every call site.
    fn div_rem(&mut self, divisor: u32) -> u32 {
        let divisor = u64::from(divisor);
        let mut remainder: u64 = 0;
        for limb in self.limbs.iter_mut().rev() {
            let current = remainder << 32 | u64::from(*limb);
            // `remainder < divisor`, so the quotient fits into 32 bits.
            let (_, quotient) = split(current / divisor);
            *limb = quotient;
            remainder = current % divisor;
        }
        while self.limbs.last() == Some(&0) {
            self.limbs.pop();
        }
        // The remainder is smaller than the 32-bit divisor.
        split(remainder).1
    }
}

impl From<u64> for IntValue {
    fn from(value: u64) -> Self {
        let (high, low) = split(value);
        let limbs = match (high, low) {
            (0, 0) => Vec::new(),
            (0, low) => vec![low],
            (high, low) => vec![low, high],
        };
        Self { limbs }
    }
}

/// Orders values numerically.
impl Ord for IntValue {
    fn cmp(&self, other: &Self) -> Ordering {
        // Without zero limbs at the end, a longer value is larger.
        self.limbs
            .len()
            .cmp(&other.limbs.len())
            .then_with(|| self.limbs.iter().rev().cmp(other.limbs.iter().rev()))
    }
}

impl PartialOrd for IntValue {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// Formats the value in decimal without separators, e.g. `42`.
impl fmt::Display for IntValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        /// The largest power of ten that fits into a limb.
        const CHUNK: u32 = 1_000_000_000;
        // Decimal chunks of nine digits each, least significant first.
        let mut chunks = Vec::new();
        let mut rest = self.clone();
        loop {
            chunks.push(rest.div_rem(CHUNK));
            if rest.limbs.is_empty() {
                break;
            }
        }
        let mut chunks = chunks.into_iter().rev();
        if let Some(first) = chunks.next() {
            write!(f, "{first}")?;
        }
        for chunk in chunks {
            write!(f, "{chunk:09}")?;
        }
        Ok(())
    }
}

/// Splits `value` into its high and low 32 bits.
#[expect(
    clippy::cast_possible_truncation,
    reason = "truncation to the low 32 bits is intended"
)]
const fn split(value: u64) -> (u32, u32) {
    ((value >> 32) as u32, value as u32)
}

/// Error returned by [`IntValue::from_str_radix`].
#[derive(Clone, Copy, PartialEq, Eq, Debug, thiserror::Error)]
pub enum ParseIntValueError {
    /// The radix is not in `2..=36`.
    #[error("radix {radix} is not in the range 2 to 36")]
    InvalidRadix {
        /// The rejected radix.
        radix: u32,
    },
    /// The digit sequence is empty.
    #[error("cannot parse an integer from an empty digit sequence")]
    Empty,
    /// A character is not a digit in the given radix.
    #[error("invalid digit {digit:?} at byte offset {offset} for radix {radix}")]
    InvalidDigit {
        /// The offending character.
        digit: char,
        /// Byte offset of the character in the digit sequence.
        offset: usize,
        /// The radix of the digit sequence.
        radix: u32,
    },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn small_values_display_in_decimal() {
        assert_eq!(IntValue::from(0).to_string(), "0");
        assert_eq!(IntValue::from(42).to_string(), "42");
        assert_eq!(IntValue::from(u64::MAX).to_string(), "18446744073709551615");
    }

    #[test]
    fn inner_decimal_chunks_keep_their_zeros() {
        let value = IntValue::from_str_radix("1000000000000000001", 10).unwrap();
        assert_eq!(value.to_string(), "1000000000000000001");
    }

    #[test]
    fn zero_has_a_single_representation() {
        let parsed = IntValue::from_str_radix("0000", 16).unwrap();
        assert_eq!(parsed, IntValue::from(0));
        assert_eq!(parsed, IntValue::default());
        assert_eq!(parsed.to_u64(), Some(0));
    }

    #[test]
    fn mul_add_and_div_rem_are_inverse() {
        let mut value = IntValue::from(u64::MAX);
        value.mul_add(10, 7);
        assert_eq!(value.to_u64(), None);
        assert_eq!(value.div_rem(10), 7);
        assert_eq!(value, IntValue::from(u64::MAX));
    }
}
