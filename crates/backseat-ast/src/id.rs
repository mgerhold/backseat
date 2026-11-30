//! Typed node IDs.
//!
//! Every node kind has its own ID type, so an expression ID cannot be used
//! where a block is expected. An ID is the position of its node in the arena
//! of its kind within one [`Ast`](crate::Ast); see the
//! [crate documentation](crate#id-scheme) for the guarantees.

use std::fmt;

/// Defines a typed node ID: a `u32` arena position with a display prefix.
macro_rules! node_id {
    ($(#[$doc:meta])* $name:ident, $prefix:literal) => {
        $(#[$doc])*
        #[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
        pub struct $name(u32);

        impl $name {
            /// Creates the ID of the node at position `index` of its arena.
            ///
            /// Only the [`Ast`](crate::Ast) allocates IDs, so every ID that
            /// a caller holds was returned by the store.
            pub(crate) const fn new(index: u32) -> Self {
                Self(index)
            }

            /// Position of the node in the arena of its kind.
            ///
            /// IDs are allocated densely from 0 in allocation order, so the
            /// index can key a side table such as a `Vec` of derived
            /// semantic information.
            #[must_use]
            pub const fn index(self) -> u32 {
                self.0
            }
        }

        #[doc = concat!("Formats the ID as `", $prefix, "<n>`, e.g. `", $prefix, "0`.")]
        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(f, concat!($prefix, "{}"), self.0)
            }
        }
    };
}

node_id!(
    /// ID of a [`Function`](crate::Function) declaration.
    FunctionId,
    "fn"
);

node_id!(
    /// ID of a [`ParamList`](crate::ParamList) of a function declaration.
    ParamListId,
    "params"
);

node_id!(
    /// ID of a [`TypeExpr`](crate::TypeExpr).
    TypeExprId,
    "type"
);

node_id!(
    /// ID of a [`Block`](crate::Block).
    BlockId,
    "block"
);

node_id!(
    /// ID of an [`Expr`](crate::Expr).
    ExprId,
    "expr"
);

/// ID of any node of an [`Ast`](crate::Ast), including the file root.
///
/// Used where an API accepts nodes of every kind, such as
/// [`Ast::provenance`](crate::Ast::provenance), and in errors.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub enum NodeId {
    /// The file root, which exists exactly once per AST.
    Root,
    /// A function declaration.
    Function(FunctionId),
    /// A parameter list.
    ParamList(ParamListId),
    /// A type expression.
    TypeExpr(TypeExprId),
    /// A block.
    Block(BlockId),
    /// An expression.
    Expr(ExprId),
}

/// Formats the ID with the prefix of its kind, e.g. `expr0`, or `root`.
impl fmt::Display for NodeId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Root => f.write_str("root"),
            Self::Function(id) => id.fmt(f),
            Self::ParamList(id) => id.fmt(f),
            Self::TypeExpr(id) => id.fmt(f),
            Self::Block(id) => id.fmt(f),
            Self::Expr(id) => id.fmt(f),
        }
    }
}

impl From<FunctionId> for NodeId {
    fn from(id: FunctionId) -> Self {
        Self::Function(id)
    }
}

impl From<ParamListId> for NodeId {
    fn from(id: ParamListId) -> Self {
        Self::ParamList(id)
    }
}

impl From<TypeExprId> for NodeId {
    fn from(id: TypeExprId) -> Self {
        Self::TypeExpr(id)
    }
}

impl From<BlockId> for NodeId {
    fn from(id: BlockId) -> Self {
        Self::Block(id)
    }
}

impl From<ExprId> for NodeId {
    fn from(id: ExprId) -> Self {
        Self::Expr(id)
    }
}

/// The kinds of nodes that are stored in an arena and have their own ID
/// type.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum NodeKind {
    /// Function declarations ([`FunctionId`]).
    Function,
    /// Parameter lists ([`ParamListId`]).
    ParamList,
    /// Type expressions ([`TypeExprId`]).
    TypeExpr,
    /// Blocks ([`BlockId`]).
    Block,
    /// Expressions ([`ExprId`]).
    Expr,
}

/// Formats the kind as a lowercase plural noun, e.g. `expressions`.
impl fmt::Display for NodeKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Function => "function declarations",
            Self::ParamList => "parameter lists",
            Self::TypeExpr => "type expressions",
            Self::Block => "blocks",
            Self::Expr => "expressions",
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_round_trip_their_index() {
        assert_eq!(FunctionId::new(1).index(), 1);
        assert_eq!(ParamListId::new(2).index(), 2);
        assert_eq!(TypeExprId::new(3).index(), 3);
        assert_eq!(BlockId::new(4).index(), 4);
        assert_eq!(ExprId::new(5).index(), 5);
    }

    #[test]
    fn node_ids_display_with_the_prefix_of_their_kind() {
        let ids: [NodeId; 6] = [
            NodeId::Root,
            FunctionId::new(0).into(),
            ParamListId::new(1).into(),
            TypeExprId::new(2).into(),
            BlockId::new(3).into(),
            ExprId::new(4).into(),
        ];
        let shown: Vec<String> = ids.iter().map(ToString::to_string).collect();
        assert_eq!(
            shown,
            ["root", "fn0", "params1", "type2", "block3", "expr4"]
        );
    }

    #[test]
    fn node_kinds_display_as_plural_nouns() {
        let kinds = [
            NodeKind::Function,
            NodeKind::ParamList,
            NodeKind::TypeExpr,
            NodeKind::Block,
            NodeKind::Expr,
        ];
        let shown: Vec<String> = kinds.iter().map(ToString::to_string).collect();
        assert_eq!(
            shown,
            [
                "function declarations",
                "parameter lists",
                "type expressions",
                "blocks",
                "expressions"
            ]
        );
    }
}
