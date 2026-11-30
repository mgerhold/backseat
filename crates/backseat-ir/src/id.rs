//! Typed IDs of functions, locals and basic blocks.
//!
//! Each ID is the position of its item in the table that owns it: a
//! [`FuncId`] indexes the function table of a
//! [`Program`](crate::Program), a [`LocalId`] or [`BlockId`] the locals or
//! basic blocks of one [`Function`](crate::Function). IDs carry no reference
//! to their table, so an ID can name an item that does not exist; the
//! [validator](crate::Program::validate) reports such IDs.

use std::fmt;

/// Reference to a function in the function table of a
/// [`Program`](crate::Program).
///
/// Functions are referenced by ID, not by name: names are for display and
/// later symbol generation and need not be unique.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub struct FuncId(u32);

impl FuncId {
    /// Creates the ID of the function at position `index` of the function
    /// table.
    #[must_use]
    pub const fn new(index: u32) -> Self {
        Self(index)
    }

    /// Position of the function in the function table.
    #[must_use]
    pub const fn index(self) -> u32 {
        self.0
    }
}

/// Formats the ID as `fn<n>`, e.g. `fn0`.
impl fmt::Display for FuncId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "fn{}", self.0)
    }
}

/// Reference to a local of a [`Function`](crate::Function).
///
/// Local `%0` is always the return place; the parameters follow as `%1` to
/// `%n` (see [`Function`](crate::Function)).
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub struct LocalId(u32);

impl LocalId {
    /// The return place `%0`, which holds the return value when the function
    /// returns.
    pub const RETURN_PLACE: Self = Self(0);

    /// Creates the ID of the local at position `index` of a function's
    /// locals.
    #[must_use]
    pub const fn new(index: u32) -> Self {
        Self(index)
    }

    /// Position of the local in the function's locals.
    #[must_use]
    pub const fn index(self) -> u32 {
        self.0
    }
}

/// Formats the ID as `%<n>`, e.g. `%0` for the return place.
impl fmt::Display for LocalId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "%{}", self.0)
    }
}

/// Reference to a basic block of a [`Function`](crate::Function).
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub struct BlockId(u32);

impl BlockId {
    /// The entry block `bb0`, where execution of a function starts.
    pub const ENTRY: Self = Self(0);

    /// Creates the ID of the block at position `index` of a function's
    /// basic blocks.
    #[must_use]
    pub const fn new(index: u32) -> Self {
        Self(index)
    }

    /// Position of the block in the function's basic blocks.
    #[must_use]
    pub const fn index(self) -> u32 {
        self.0
    }
}

/// Formats the ID as `bb<n>`, e.g. `bb0` for the entry block.
impl fmt::Display for BlockId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "bb{}", self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_round_trip_their_index() {
        assert_eq!(FuncId::new(3).index(), 3);
        assert_eq!(LocalId::new(4).index(), 4);
        assert_eq!(BlockId::new(5).index(), 5);
    }

    #[test]
    fn ids_display_with_their_prefix() {
        assert_eq!(FuncId::new(1).to_string(), "fn1");
        assert_eq!(LocalId::RETURN_PLACE.to_string(), "%0");
        assert_eq!(BlockId::ENTRY.to_string(), "bb0");
    }
}
