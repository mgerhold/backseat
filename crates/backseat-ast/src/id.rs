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
    /// ID of a module root (decision 0025, §11): one per module of the
    /// program, with the module's path, the provenance of its file, its
    /// imports and its declarations.
    ModuleId,
    "module"
);

node_id!(
    /// ID of an [`Import`](crate::Import) of a module (decision 0025, §6).
    ImportId,
    "import"
);

node_id!(
    /// ID of the [`Init`](crate::Init), the initialization, of a module
    /// (decision 0026, §1). It is not a declaration ([`DeclId`]): an
    /// initialization declares no name, and the module root holds it apart
    /// from its declarations.
    InitId,
    "init"
);

node_id!(
    /// ID of an [`OperatorDecl`](crate::OperatorDecl) of a module (decision
    /// 0032, §5). It is no node of the tree ([`NodeId`]): the module root
    /// holds the declaration, which nothing else refers to.
    OperatorId,
    "op"
);

node_id!(
    /// ID of a [`PrecedenceDecl`](crate::PrecedenceDecl), a precedence
    /// group of a module (decision 0032, §6). Like [`OperatorId`], it is no
    /// node of the tree.
    PrecedenceId,
    "group"
);

node_id!(
    /// ID of a [`Function`](crate::Function) declaration.
    FunctionId,
    "fn"
);

node_id!(
    /// ID of an [`ExternFunction`](crate::ExternFunction) declaration.
    ExternFunctionId,
    "extern"
);

node_id!(
    /// ID of a [`ComptimeBlock`](crate::ComptimeBlock) declaration.
    ComptimeBlockId,
    "comptime"
);

node_id!(
    /// ID of a [`Class`](crate::Class): a class declaration or an anonymous
    /// class expression, which share one node kind and one ID space
    /// (decision 0020, §1; decision 0022, §2).
    ClassId,
    "class"
);

node_id!(
    /// ID of a [`Field`](crate::Field) of a class.
    FieldId,
    "field"
);

node_id!(
    /// ID of an [`Attribute`](crate::Attribute) of a declaration or member
    /// (decision 0036, §7). Like every ID, it is never reused.
    AttributeId,
    "attr"
);

node_id!(
    /// ID of a [`ParamList`](crate::ParamList) of a function declaration.
    ParamListId,
    "params"
);

node_id!(
    /// ID of a [`Param`](crate::Param) of a parameter list.
    ParamId,
    "param"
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

node_id!(
    /// ID of a [`Stmt`](crate::Stmt) of a block.
    StmtId,
    "stmt"
);

node_id!(
    /// ID of a [`Binding`](crate::Binding) that a statement introduces.
    BindingId,
    "binding"
);

/// A declaration of a module root (decision 0014, §1).
///
/// Declarations are the nodes that a module root lists and that
/// [`Ast::insert_decl`](crate::Ast::insert_decl) and the other declaration
/// edits operate on: function declarations, extern declarations (decision
/// 0017, §3), class declarations (decision 0020, §1) and compile-time blocks
/// (decision 0013, §1).
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub enum DeclId {
    /// A function declaration.
    Function(FunctionId),
    /// An extern declaration.
    ExternFunction(ExternFunctionId),
    /// A class declaration.
    Class(ClassId),
    /// A compile-time block.
    ComptimeBlock(ComptimeBlockId),
}

impl From<FunctionId> for DeclId {
    fn from(id: FunctionId) -> Self {
        Self::Function(id)
    }
}

impl From<ExternFunctionId> for DeclId {
    fn from(id: ExternFunctionId) -> Self {
        Self::ExternFunction(id)
    }
}

impl From<ClassId> for DeclId {
    fn from(id: ClassId) -> Self {
        Self::Class(id)
    }
}

impl From<ComptimeBlockId> for DeclId {
    fn from(id: ComptimeBlockId) -> Self {
        Self::ComptimeBlock(id)
    }
}

/// Formats the ID of the declaration, e.g. `fn0`, `extern2`, `class3` or
/// `comptime1`.
impl fmt::Display for DeclId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Function(id) => id.fmt(f),
            Self::ExternFunction(id) => id.fmt(f),
            Self::Class(id) => id.fmt(f),
            Self::ComptimeBlock(id) => id.fmt(f),
        }
    }
}

/// A member of a class, in its member order (decision 0020, §1, §2): a
/// field, a static function or a class-level compile-time block.
///
/// A static function is a [`Function`](crate::Function) node and a
/// class-level block a [`ComptimeBlock`](crate::ComptimeBlock) node, like
/// their module-level forms, whose parent is the class.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub enum MemberId {
    /// A field.
    Field(FieldId),
    /// A static function.
    Function(FunctionId),
    /// A class-level compile-time block.
    ComptimeBlock(ComptimeBlockId),
}

impl From<FieldId> for MemberId {
    fn from(id: FieldId) -> Self {
        Self::Field(id)
    }
}

impl From<FunctionId> for MemberId {
    fn from(id: FunctionId) -> Self {
        Self::Function(id)
    }
}

impl From<ComptimeBlockId> for MemberId {
    fn from(id: ComptimeBlockId) -> Self {
        Self::ComptimeBlock(id)
    }
}

/// Formats the ID of the member, e.g. `field0`, `fn2` or `comptime1`.
impl fmt::Display for MemberId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Field(id) => id.fmt(f),
            Self::Function(id) => id.fmt(f),
            Self::ComptimeBlock(id) => id.fmt(f),
        }
    }
}

/// ID of any node of an [`Ast`](crate::Ast), including the module roots.
///
/// Used where an API accepts nodes of every kind, such as
/// [`Ast::provenance`](crate::Ast::provenance), and in errors.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub enum NodeId {
    /// A module root, the parent of the module's imports and declarations.
    Module(ModuleId),
    /// An import of a module.
    Import(ImportId),
    /// The initialization of a module.
    Init(InitId),
    /// A function declaration.
    Function(FunctionId),
    /// An extern declaration.
    ExternFunction(ExternFunctionId),
    /// A compile-time block.
    ComptimeBlock(ComptimeBlockId),
    /// A class.
    Class(ClassId),
    /// A field.
    Field(FieldId),
    /// An attribute.
    Attribute(AttributeId),
    /// A parameter list.
    ParamList(ParamListId),
    /// A parameter.
    Param(ParamId),
    /// A type expression.
    TypeExpr(TypeExprId),
    /// A block.
    Block(BlockId),
    /// An expression.
    Expr(ExprId),
    /// A statement.
    Stmt(StmtId),
    /// A binding.
    Binding(BindingId),
}

/// Formats the ID with the prefix of its kind, e.g. `expr0` or `module1`.
impl fmt::Display for NodeId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Module(id) => id.fmt(f),
            Self::Import(id) => id.fmt(f),
            Self::Init(id) => id.fmt(f),
            Self::Function(id) => id.fmt(f),
            Self::ExternFunction(id) => id.fmt(f),
            Self::ComptimeBlock(id) => id.fmt(f),
            Self::Class(id) => id.fmt(f),
            Self::Field(id) => id.fmt(f),
            Self::Attribute(id) => id.fmt(f),
            Self::ParamList(id) => id.fmt(f),
            Self::Param(id) => id.fmt(f),
            Self::TypeExpr(id) => id.fmt(f),
            Self::Block(id) => id.fmt(f),
            Self::Expr(id) => id.fmt(f),
            Self::Stmt(id) => id.fmt(f),
            Self::Binding(id) => id.fmt(f),
        }
    }
}

impl From<ModuleId> for NodeId {
    fn from(id: ModuleId) -> Self {
        Self::Module(id)
    }
}

impl From<ImportId> for NodeId {
    fn from(id: ImportId) -> Self {
        Self::Import(id)
    }
}

impl From<InitId> for NodeId {
    fn from(id: InitId) -> Self {
        Self::Init(id)
    }
}

impl From<FunctionId> for NodeId {
    fn from(id: FunctionId) -> Self {
        Self::Function(id)
    }
}

impl From<ExternFunctionId> for NodeId {
    fn from(id: ExternFunctionId) -> Self {
        Self::ExternFunction(id)
    }
}

impl From<ComptimeBlockId> for NodeId {
    fn from(id: ComptimeBlockId) -> Self {
        Self::ComptimeBlock(id)
    }
}

impl From<ClassId> for NodeId {
    fn from(id: ClassId) -> Self {
        Self::Class(id)
    }
}

impl From<FieldId> for NodeId {
    fn from(id: FieldId) -> Self {
        Self::Field(id)
    }
}

impl From<AttributeId> for NodeId {
    fn from(id: AttributeId) -> Self {
        Self::Attribute(id)
    }
}

impl From<DeclId> for NodeId {
    fn from(id: DeclId) -> Self {
        match id {
            DeclId::Function(id) => Self::Function(id),
            DeclId::ExternFunction(id) => Self::ExternFunction(id),
            DeclId::Class(id) => Self::Class(id),
            DeclId::ComptimeBlock(id) => Self::ComptimeBlock(id),
        }
    }
}

impl From<MemberId> for NodeId {
    fn from(id: MemberId) -> Self {
        match id {
            MemberId::Field(id) => Self::Field(id),
            MemberId::Function(id) => Self::Function(id),
            MemberId::ComptimeBlock(id) => Self::ComptimeBlock(id),
        }
    }
}

impl From<ParamListId> for NodeId {
    fn from(id: ParamListId) -> Self {
        Self::ParamList(id)
    }
}

impl From<ParamId> for NodeId {
    fn from(id: ParamId) -> Self {
        Self::Param(id)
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

impl From<StmtId> for NodeId {
    fn from(id: StmtId) -> Self {
        Self::Stmt(id)
    }
}

impl From<BindingId> for NodeId {
    fn from(id: BindingId) -> Self {
        Self::Binding(id)
    }
}

/// The kinds of nodes that are stored in an arena and have their own ID
/// type.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum NodeKind {
    /// Module roots ([`ModuleId`]).
    Module,
    /// Imports ([`ImportId`]).
    Import,
    /// Initializations ([`InitId`]).
    Init,
    /// Function declarations ([`FunctionId`]).
    Function,
    /// Extern declarations ([`ExternFunctionId`]).
    ExternFunction,
    /// Compile-time blocks ([`ComptimeBlockId`]).
    ComptimeBlock,
    /// Classes ([`ClassId`]).
    Class,
    /// Fields ([`FieldId`]).
    Field,
    /// Attributes ([`AttributeId`]).
    Attribute,
    /// Parameter lists ([`ParamListId`]).
    ParamList,
    /// Parameters ([`ParamId`]).
    Param,
    /// Type expressions ([`TypeExprId`]).
    TypeExpr,
    /// Blocks ([`BlockId`]).
    Block,
    /// Expressions ([`ExprId`]).
    Expr,
    /// Statements ([`StmtId`]).
    Stmt,
    /// Bindings ([`BindingId`]).
    Binding,
}

/// Formats the kind as a lowercase plural noun, e.g. `expressions`.
impl fmt::Display for NodeKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Module => "modules",
            Self::Import => "imports",
            Self::Init => "initializations",
            Self::Function => "function declarations",
            Self::ExternFunction => "extern declarations",
            Self::ComptimeBlock => "compile-time blocks",
            Self::Class => "classes",
            Self::Field => "fields",
            Self::Attribute => "attributes",
            Self::ParamList => "parameter lists",
            Self::Param => "parameters",
            Self::TypeExpr => "type expressions",
            Self::Block => "blocks",
            Self::Expr => "expressions",
            Self::Stmt => "statements",
            Self::Binding => "bindings",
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
        assert_eq!(StmtId::new(6).index(), 6);
        assert_eq!(BindingId::new(7).index(), 7);
        assert_eq!(ComptimeBlockId::new(8).index(), 8);
        assert_eq!(ExternFunctionId::new(9).index(), 9);
        assert_eq!(ParamId::new(10).index(), 10);
        assert_eq!(ClassId::new(11).index(), 11);
        assert_eq!(FieldId::new(12).index(), 12);
        assert_eq!(ModuleId::new(13).index(), 13);
        assert_eq!(ImportId::new(14).index(), 14);
        assert_eq!(InitId::new(15).index(), 15);
        assert_eq!(AttributeId::new(16).index(), 16);
    }

    #[test]
    fn node_ids_display_with_the_prefix_of_their_kind() {
        let ids: [NodeId; 16] = [
            ModuleId::new(3).into(),
            ImportId::new(12).into(),
            InitId::new(13).into(),
            FunctionId::new(0).into(),
            ExternFunctionId::new(8).into(),
            ComptimeBlockId::new(7).into(),
            ClassId::new(10).into(),
            FieldId::new(11).into(),
            AttributeId::new(14).into(),
            ParamListId::new(1).into(),
            ParamId::new(9).into(),
            TypeExprId::new(2).into(),
            BlockId::new(3).into(),
            ExprId::new(4).into(),
            StmtId::new(5).into(),
            BindingId::new(6).into(),
        ];
        let shown: Vec<String> = ids.iter().map(ToString::to_string).collect();
        assert_eq!(
            shown,
            [
                "module3",
                "import12",
                "init13",
                "fn0",
                "extern8",
                "comptime7",
                "class10",
                "field11",
                "attr14",
                "params1",
                "param9",
                "type2",
                "block3",
                "expr4",
                "stmt5",
                "binding6"
            ]
        );
    }

    #[test]
    fn declaration_ids_convert_to_node_ids_and_display_as_them() {
        let decl = DeclId::from(FunctionId::new(3));
        assert_eq!(decl, DeclId::Function(FunctionId::new(3)));
        assert_eq!(NodeId::from(decl), NodeId::Function(FunctionId::new(3)));
        assert_eq!(decl.to_string(), "fn3");

        let decl = DeclId::from(ComptimeBlockId::new(2));
        assert_eq!(decl, DeclId::ComptimeBlock(ComptimeBlockId::new(2)));
        assert_eq!(
            NodeId::from(decl),
            NodeId::ComptimeBlock(ComptimeBlockId::new(2))
        );
        assert_eq!(decl.to_string(), "comptime2");

        let decl = DeclId::from(ExternFunctionId::new(4));
        assert_eq!(decl, DeclId::ExternFunction(ExternFunctionId::new(4)));
        assert_eq!(
            NodeId::from(decl),
            NodeId::ExternFunction(ExternFunctionId::new(4))
        );
        assert_eq!(decl.to_string(), "extern4");

        let decl = DeclId::from(ClassId::new(5));
        assert_eq!(decl, DeclId::Class(ClassId::new(5)));
        assert_eq!(NodeId::from(decl), NodeId::Class(ClassId::new(5)));
        assert_eq!(decl.to_string(), "class5");
    }

    #[test]
    fn member_ids_convert_to_node_ids_and_display_as_them() {
        let members = [
            MemberId::from(FieldId::new(1)),
            MemberId::from(FunctionId::new(2)),
            MemberId::from(ComptimeBlockId::new(3)),
        ];
        assert_eq!(
            members.map(NodeId::from),
            [
                NodeId::Field(FieldId::new(1)),
                NodeId::Function(FunctionId::new(2)),
                NodeId::ComptimeBlock(ComptimeBlockId::new(3)),
            ]
        );
        let shown: Vec<String> = members.iter().map(ToString::to_string).collect();
        assert_eq!(shown, ["field1", "fn2", "comptime3"]);
    }

    #[test]
    fn node_kinds_display_as_plural_nouns() {
        let kinds = [
            NodeKind::Module,
            NodeKind::Import,
            NodeKind::Init,
            NodeKind::Function,
            NodeKind::ExternFunction,
            NodeKind::ComptimeBlock,
            NodeKind::Class,
            NodeKind::Field,
            NodeKind::Attribute,
            NodeKind::ParamList,
            NodeKind::Param,
            NodeKind::TypeExpr,
            NodeKind::Block,
            NodeKind::Expr,
            NodeKind::Stmt,
            NodeKind::Binding,
        ];
        let shown: Vec<String> = kinds.iter().map(ToString::to_string).collect();
        assert_eq!(
            shown,
            [
                "modules",
                "imports",
                "initializations",
                "function declarations",
                "extern declarations",
                "compile-time blocks",
                "classes",
                "fields",
                "attributes",
                "parameter lists",
                "parameters",
                "type expressions",
                "blocks",
                "expressions",
                "statements",
                "bindings"
            ]
        );
    }
}
