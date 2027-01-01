//! Node data of the AST.
//!
//! Nodes refer to their children by typed ID. The data types are plain
//! values: a node becomes part of an [`Ast`](crate::Ast) when it is
//! allocated there, and is changed afterwards only through methods of the
//! store.

use backseat_base::Span;
use backseat_syntax::{Fixity, SyntaxKind, TokenOrigin};

use crate::id::{
    AttributeId, BindingId, BlockId, ClassId, ExprId, ExternFunctionId, FunctionId, MemberId,
    ParamId, ParamListId, StmtId, TypeExprId,
};
use crate::int_value::IntValue;
use crate::provenance::Provenance;

/// An identifier that declares a name, with its own provenance; also the
/// symbol of an [operator application](Expr::Operator).
///
/// Declared names need their own location because diagnostics point at
/// them (for example a duplicate function definition), while the node that
/// declares them covers more text. Names that refer to declarations are
/// expressions or type expressions instead, whose provenance is the
/// location of the name.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct Ident {
    /// The text of the name.
    text: String,
    /// Where the name comes from.
    provenance: Provenance,
}

impl Ident {
    /// Creates an identifier with the given text and provenance.
    #[must_use]
    pub fn new(text: impl Into<String>, provenance: Provenance) -> Self {
        Self {
            text: text.into(),
            provenance,
        }
    }

    /// The text of the name.
    #[must_use]
    pub fn text(&self) -> &str {
        &self.text
    }

    /// Where the name comes from.
    #[must_use]
    pub const fn provenance(&self) -> &Provenance {
        &self.provenance
    }
}

/// An attribute before a declaration or member: `[[derive::add_fields]]`
/// (decision 0036, §1, §7).
///
/// It records its **path**, each segment an [`Ident`] with its own
/// provenance, whether the path's first segment is `intrinsic` (decision
/// 0036, §14), and the span of its **arguments**, from `(` to `)`, which
/// are not supported yet (decision 0036, §5). Its provenance spans the
/// attribute from its first `[` to its last `]`. The declaration that it
/// stands before holds it in an ordered list, in written order, and is its
/// parent. Only well-formed attributes are nodes: a malformed one is a
/// syntax error and is not lowered.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct Attribute {
    /// The names of the path, in written order.
    path: Vec<Ident>,
    /// The span of the arguments, from `(` to `)`, or `None`.
    arguments: Option<Span>,
}

impl Attribute {
    /// Creates an attribute with the names of its path, in written order,
    /// and the span of its arguments, if it has any.
    #[must_use]
    pub const fn new(path: Vec<Ident>, arguments: Option<Span>) -> Self {
        Self { path, arguments }
    }

    /// The names of the path, in written order.
    #[must_use]
    pub fn path(&self) -> &[Ident] {
        &self.path
    }

    /// The path as written, its names joined by `::`, e.g.
    /// `derive::add_fields`.
    #[must_use]
    pub fn path_text(&self) -> String {
        let names: Vec<&str> = self.path.iter().map(Ident::text).collect();
        names.join("::")
    }

    /// Whether the path's first segment is `intrinsic`: the attribute names
    /// the compiler's built-in namespace instead of a handler (decision
    /// 0036, §14).
    #[must_use]
    pub fn is_intrinsic(&self) -> bool {
        self.path
            .first()
            .is_some_and(|segment| segment.text() == "intrinsic")
    }

    /// The span of the arguments, from `(` to `)`, or `None` if the
    /// attribute has none.
    #[must_use]
    pub const fn arguments(&self) -> Option<Span> {
        self.arguments
    }
}

/// An import of a module: `import a::b::Name;` (decision 0025, §6).
///
/// Its segments are the names of the path, each an [`Ident`] with its own
/// provenance, from the first module to the imported declaration's name.
/// The import records whether it stands **after a declaration** of its
/// file, which the parser reported (`E0021`) and which name resolution
/// still resolves, and whether it is **erroneous**: an import with a syntax
/// error, such as a glob, an alias, a group, a re-export or a malformed
/// path, about which name resolution reports nothing more (decision 0025,
/// Examples, "Unsupported forms"). The segments of an erroneous import are
/// the names that its source has.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct Import {
    /// The names of the path, in source order.
    segments: Vec<Ident>,
    /// Whether the import stands after a declaration of its file.
    after_declaration: bool,
    /// Whether the import has a syntax error.
    erroneous: bool,
    /// The symbol of an operator import, `<>` in `import digits::operator
    /// <>;` (decision 0033, §10), whose segments are the module's path.
    operator: Option<String>,
    /// The span of the symbol of an operator import.
    operator_span: Option<Span>,
}

impl Import {
    /// Creates a valid import with the names of its path, in source order.
    #[must_use]
    pub const fn new(segments: Vec<Ident>) -> Self {
        Self {
            segments,
            after_declaration: false,
            erroneous: false,
            operator: None,
            operator_span: None,
        }
    }

    /// Creates an import with a syntax error, with the names its source
    /// has.
    #[must_use]
    pub const fn erroneous(segments: Vec<Ident>) -> Self {
        Self {
            segments,
            after_declaration: false,
            erroneous: true,
            operator: None,
            operator_span: None,
        }
    }

    /// The import as an operator import of `symbol` (decision 0033, §10):
    /// its segments are the path of the module.
    #[must_use]
    pub fn with_operator(self, symbol: impl Into<String>) -> Self {
        Self {
            operator: Some(symbol.into()),
            ..self
        }
    }

    /// The import, marked as standing after a declaration of its file.
    #[must_use]
    pub fn after_declaration(self) -> Self {
        Self {
            after_declaration: true,
            ..self
        }
    }

    /// The names of the path, in source order: the modules and the
    /// imported declaration's name.
    #[must_use]
    pub fn segments(&self) -> &[Ident] {
        &self.segments
    }

    /// Whether the import stands after a declaration of its file (`E0021`,
    /// reported by the parser).
    #[must_use]
    pub const fn is_after_declaration(&self) -> bool {
        self.after_declaration
    }

    /// Whether the import has a syntax error, so that name resolution
    /// reports nothing more about it.
    #[must_use]
    pub const fn is_erroneous(&self) -> bool {
        self.erroneous
    }

    /// The symbol of an operator import, or `None` for a name import. The
    /// operator-set builder of `backseat-library` resolves operator
    /// imports; name resolution skips them.
    #[must_use]
    pub fn operator(&self) -> Option<&str> {
        self.operator.as_deref()
    }

    /// The import with the span of its operator symbol (decision 0034,
    /// §12: hover and go-to-definition on the symbol of an operator
    /// import).
    #[must_use]
    pub fn with_operator_span(self, span: Option<Span>) -> Self {
        Self {
            operator_span: span,
            ..self
        }
    }

    /// The span of the symbol of an operator import, if it has one.
    #[must_use]
    pub const fn operator_span(&self) -> Option<Span> {
        self.operator_span
    }
}

/// An operator declaration, `export infix operator <> (Joining, left) =
/// join;` (decision 0032, §5), as written.
///
/// The operator-set builder of
/// `backseat-library` checks it and builds the operator sets from the
/// stage-1 parse; the AST keeps it for the dumps and for later tasks.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct OperatorDecl {
    /// Whether the declaration is written with `export`.
    exported: bool,
    /// The fixity.
    fixity: Fixity,
    /// The symbol.
    symbol: String,
    /// The group: a name or a path, empty if missing.
    group: Vec<Ident>,
    /// The associativity word, `left` or `right`, if written.
    associativity: Option<Ident>,
    /// The transformer: a name or a path, empty if missing.
    transformer: Vec<Ident>,
    /// The span of the symbol (decision 0034, §11: "operator declared
    /// here"), if it has one.
    symbol_span: Option<Span>,
}

impl OperatorDecl {
    /// The declaration of the operator `symbol` with `fixity` in the group
    /// `group`, with the associativity word `associativity` and the
    /// transformer `transformer`.
    #[must_use]
    pub const fn new(
        exported: bool,
        fixity: Fixity,
        symbol: String,
        group: Vec<Ident>,
        associativity: Option<Ident>,
        transformer: Vec<Ident>,
    ) -> Self {
        Self {
            exported,
            fixity,
            symbol,
            group,
            associativity,
            transformer,
            symbol_span: None,
        }
    }

    /// The declaration with the span of its symbol.
    #[must_use]
    pub fn with_symbol_span(self, span: Option<Span>) -> Self {
        Self {
            symbol_span: span,
            ..self
        }
    }

    /// The span of the symbol, if it has one: the label "operator declared
    /// here" and the target of go-to-definition on an operator use
    /// (decision 0034, §11, §12).
    #[must_use]
    pub const fn symbol_span(&self) -> Option<Span> {
        self.symbol_span
    }

    /// Whether the declaration is written with `export`.
    #[must_use]
    pub const fn is_exported(&self) -> bool {
        self.exported
    }

    /// The fixity.
    #[must_use]
    pub const fn fixity(&self) -> Fixity {
        self.fixity
    }

    /// The symbol.
    #[must_use]
    pub fn symbol(&self) -> &str {
        &self.symbol
    }

    /// The names of the group's name or path; empty if it is missing.
    #[must_use]
    pub fn group(&self) -> &[Ident] {
        &self.group
    }

    /// The associativity word, `left` or `right`, if written.
    #[must_use]
    pub const fn associativity(&self) -> Option<&Ident> {
        self.associativity.as_ref()
    }

    /// The names of the transformer's name or path; empty if it is
    /// missing.
    #[must_use]
    pub fn transformer(&self) -> &[Ident] {
        &self.transformer
    }
}

/// A precedence declaration, `export precedence Joining above Additive
/// below Multiplicative;` (decision 0032, §6): a group of its module.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct PrecedenceDecl {
    /// Whether the declaration is written with `export`.
    exported: bool,
    /// The group's name.
    name: Ident,
    /// The groups after `above`, each a name or a path.
    above: Vec<Vec<Ident>>,
    /// The groups after `below`, each a name or a path.
    below: Vec<Vec<Ident>>,
}

impl PrecedenceDecl {
    /// The declaration of the group `name` above the groups `above` and
    /// below the groups `below`.
    #[must_use]
    pub const fn new(
        exported: bool,
        name: Ident,
        above: Vec<Vec<Ident>>,
        below: Vec<Vec<Ident>>,
    ) -> Self {
        Self {
            exported,
            name,
            above,
            below,
        }
    }

    /// Whether the declaration is written with `export`.
    #[must_use]
    pub const fn is_exported(&self) -> bool {
        self.exported
    }

    /// The group's name.
    #[must_use]
    pub const fn name(&self) -> &Ident {
        &self.name
    }

    /// The groups after `above`, in written order.
    #[must_use]
    pub fn above(&self) -> &[Vec<Ident>] {
        &self.above
    }

    /// The groups after `below`, in written order.
    #[must_use]
    pub fn below(&self) -> &[Vec<Ident>] {
        &self.below
    }
}

/// The prelude directive of a file, `prelude = false;` (decision 0033, §8):
/// the first one, also if it is misplaced.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct PreludeDirective {
    /// Whether the file opts out of the prelude (`false`).
    opts_out: bool,
    /// Where the directive is written.
    provenance: Provenance,
}

impl PreludeDirective {
    /// The directive at `provenance`; `opts_out` for `prelude = false;`.
    #[must_use]
    pub const fn new(opts_out: bool, provenance: Provenance) -> Self {
        Self {
            opts_out,
            provenance,
        }
    }

    /// Whether the file opts out of the prelude (`prelude = false;`).
    #[must_use]
    pub const fn opts_out(&self) -> bool {
        self.opts_out
    }

    /// Where the directive is written.
    #[must_use]
    pub const fn provenance(&self) -> &Provenance {
        &self.provenance
    }
}

/// The initialization of a module: `init { … }` (decision 0026, §1).
///
/// Like a compile-time block, it is **unnamed**: it declares no name and is
/// not part of the module's namespace; diagnostics and dumps call it `init`,
/// in a project the module's `init` (`shapes::init`). Its body is a
/// [`Block`] with the statements and the optional tail expression of a
/// compile-time block's body; which of them are registrations is decided by
/// the semantic analysis. The node also holds the span of its `init`
/// keyword, and whether it is a **duplicate**: a second initialization of
/// its module, which the parser reported (`E0004`) and which registers
/// nothing, but whose statements are still checked. It also records the
/// other syntax errors of its position that the parser reported: an
/// `export` before it (`E0023`) and a place after a declaration (`E0021`).
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct Init {
    /// The span of the `init` keyword.
    keyword: Span,
    /// The body.
    body: BlockId,
    /// Whether it is a second initialization of its module.
    duplicate: bool,
    /// Whether `export` stands before it.
    exported: bool,
    /// Whether it stands after a declaration of its file.
    after_declaration: bool,
}

impl Init {
    /// Creates the initialization of a module with the span of its `init`
    /// keyword and its body.
    #[must_use]
    pub const fn new(keyword: Span, body: BlockId) -> Self {
        Self {
            keyword,
            body,
            duplicate: false,
            exported: false,
            after_declaration: false,
        }
    }

    /// The initialization, marked as preceded by `export` (`E0023`,
    /// reported by the parser).
    #[must_use]
    pub const fn exported(self) -> Self {
        Self {
            exported: true,
            ..self
        }
    }

    /// The initialization, marked as standing after a declaration of its
    /// file (`E0021`, reported by the parser).
    #[must_use]
    pub const fn after_declaration(self) -> Self {
        Self {
            after_declaration: true,
            ..self
        }
    }

    /// Whether `export` stands before it (`E0023`, reported by the parser).
    #[must_use]
    pub const fn is_exported(&self) -> bool {
        self.exported
    }

    /// Whether it stands after a declaration of its file (`E0021`, reported
    /// by the parser).
    #[must_use]
    pub const fn is_after_declaration(&self) -> bool {
        self.after_declaration
    }

    /// Whether the parser reported a syntax error of its position: it is a
    /// duplicate, exported or after a declaration.
    #[must_use]
    pub const fn has_position_error(&self) -> bool {
        self.duplicate || self.exported || self.after_declaration
    }

    /// The initialization, marked as a second one of its module.
    #[must_use]
    pub const fn duplicate(self) -> Self {
        Self {
            duplicate: true,
            ..self
        }
    }

    /// The span of the `init` keyword.
    #[must_use]
    pub const fn keyword(&self) -> Span {
        self.keyword
    }

    /// The body.
    #[must_use]
    pub const fn body(&self) -> BlockId {
        self.body
    }

    /// Whether it is a second initialization of its module (`E0004`,
    /// reported by the parser), which registers nothing.
    #[must_use]
    pub const fn is_duplicate(&self) -> bool {
        self.duplicate
    }
}

/// A function declaration: `function name(parameters) ~> Type { body }`.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct Function {
    /// The declared name, or `None` if it is missing in erroneous source.
    name: Option<Ident>,
    /// The parameter list.
    params: ParamListId,
    /// The declared return type.
    return_type: TypeExprId,
    /// The function body.
    body: BlockId,
    /// The span of the `export` keyword of an exported module-level
    /// function (decision 0025, §8), or `None`.
    export: Option<Span>,
    /// The attributes, in written order (decision 0036, §7).
    attributes: Vec<AttributeId>,
    /// The `;` that ends a top-level function without a body (decision
    /// 0033-core-library-and-prelude, §3), or `None` for a function with a
    /// body.
    semicolon: Option<Provenance>,
    /// Whether the function is written with a signature: a parameter list,
    /// in erroneous source also without its return type. Only a function
    /// without a body can lack one (`function Memoize;`).
    signature: bool,
}

impl Function {
    /// Creates a function declaration from its parts.
    ///
    /// A missing name (`None`) keeps a declaration from erroneous source
    /// representable; semantic analysis does not declare such a function.
    #[must_use]
    pub const fn new(
        name: Option<Ident>,
        params: ParamListId,
        return_type: TypeExprId,
        body: BlockId,
    ) -> Self {
        Self {
            name,
            params,
            return_type,
            body,
            export: None,
            attributes: Vec::new(),
            semicolon: None,
            signature: true,
        }
    }

    /// The function without a body, ending in the `;` at `semicolon`, and
    /// written with a signature if `signature` (decision
    /// 0033-core-library-and-prelude, §3): `function f() ~> I32;` or
    /// `function Memoize;`. Its [`body`](Self::body) is then an empty block
    /// with an error tail, so that checking it reports nothing.
    #[must_use]
    pub fn without_body(self, semicolon: Provenance, signature: bool) -> Self {
        Self {
            semicolon: Some(semicolon),
            signature,
            ..self
        }
    }

    /// Whether the function has a body; a top-level function may end in
    /// `;` instead (decision 0033-core-library-and-prelude, §3).
    #[must_use]
    pub const fn has_body(&self) -> bool {
        self.semicolon.is_none()
    }

    /// The provenance of the `;` that ends a function without a body, or
    /// `None` for a function with a body.
    #[must_use]
    pub const fn semicolon(&self) -> Option<&Provenance> {
        self.semicolon.as_ref()
    }

    /// Whether the function is written with a signature; only a function
    /// without a body can lack one (`function Memoize;`, decision
    /// 0033-core-library-and-prelude, §3).
    #[must_use]
    pub const fn has_signature(&self) -> bool {
        self.signature
    }

    /// The function with the span of its `export` keyword, `None` for a
    /// function without `export` (decision 0025, §8).
    #[must_use]
    pub fn with_export(self, export: Option<Span>) -> Self {
        Self { export, ..self }
    }

    /// The function with its attributes, in written order (decision 0036,
    /// §7); they become its children when it is allocated.
    #[must_use]
    pub fn with_attributes(self, attributes: Vec<AttributeId>) -> Self {
        Self { attributes, ..self }
    }

    /// The attributes, in written order (decision 0036, §7).
    #[must_use]
    pub fn attributes(&self) -> &[AttributeId] {
        &self.attributes
    }

    /// The span of the `export` keyword, or `None` if the function is not
    /// exported. Only module-level functions are exported: `export` on a
    /// static function is a syntax error and is not represented.
    #[must_use]
    pub const fn export_span(&self) -> Option<Span> {
        self.export
    }

    /// Whether the function is exported (decision 0025, §8).
    #[must_use]
    pub const fn is_exported(&self) -> bool {
        self.export.is_some()
    }

    /// The declared name, or `None` if it is missing.
    #[must_use]
    pub const fn name(&self) -> Option<&Ident> {
        self.name.as_ref()
    }

    /// Replaces the name; used by [`Ast::rename_function`](crate::Ast::rename_function).
    pub(crate) fn set_name(&mut self, name: Option<Ident>) {
        self.name = name;
    }

    /// The parameter list.
    #[must_use]
    pub const fn params(&self) -> ParamListId {
        self.params
    }

    /// The declared return type.
    #[must_use]
    pub const fn return_type(&self) -> TypeExprId {
        self.return_type
    }

    /// The function body.
    #[must_use]
    pub const fn body(&self) -> BlockId {
        self.body
    }
}

/// An extern declaration of a C function:
/// `unsafe extern function name(parameters) ~> Type;` (decision 0017, §3).
///
/// It is a declaration of its own kind, not a [`Function`] without a body:
/// it has no body, and it records where its `unsafe` keyword is, at which
/// the diagnostic for a call outside an unsafe context points ("declared
/// unsafe here").
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct ExternFunction {
    /// The declared name, or `None` if it is missing in erroneous source.
    name: Option<Ident>,
    /// The parameter list.
    params: ParamListId,
    /// The declared return type.
    return_type: TypeExprId,
    /// The span of the `unsafe` keyword, or `None` if it is missing in
    /// erroneous source.
    unsafe_span: Option<Span>,
    /// The span of the `export` keyword of an exported extern declaration
    /// (decision 0025, §8), or `None`.
    export: Option<Span>,
    /// The attributes, in written order (decision 0036, §7).
    attributes: Vec<AttributeId>,
}

impl ExternFunction {
    /// Creates an extern declaration from its parts.
    ///
    /// A missing name (`None`) keeps a declaration from erroneous source
    /// representable, and so does a missing `unsafe` (`unsafe_span` is
    /// `None`), which the parser reports.
    #[must_use]
    pub const fn new(
        name: Option<Ident>,
        params: ParamListId,
        return_type: TypeExprId,
        unsafe_span: Option<Span>,
    ) -> Self {
        Self {
            name,
            params,
            return_type,
            unsafe_span,
            export: None,
            attributes: Vec::new(),
        }
    }

    /// The extern declaration with the span of its `export` keyword, `None`
    /// for one without `export` (decision 0025, §8).
    #[must_use]
    pub fn with_export(self, export: Option<Span>) -> Self {
        Self { export, ..self }
    }

    /// The extern declaration with its attributes, in written order
    /// (decision 0036, §7); they become its children when it is allocated.
    #[must_use]
    pub fn with_attributes(self, attributes: Vec<AttributeId>) -> Self {
        Self { attributes, ..self }
    }

    /// The attributes, in written order (decision 0036, §7).
    #[must_use]
    pub fn attributes(&self) -> &[AttributeId] {
        &self.attributes
    }

    /// The span of the `export` keyword, or `None` if the declaration is not
    /// exported.
    #[must_use]
    pub const fn export_span(&self) -> Option<Span> {
        self.export
    }

    /// Whether the extern declaration is exported (decision 0025, §8).
    #[must_use]
    pub const fn is_exported(&self) -> bool {
        self.export.is_some()
    }

    /// The declared name, or `None` if it is missing.
    #[must_use]
    pub const fn name(&self) -> Option<&Ident> {
        self.name.as_ref()
    }

    /// Replaces the name; used by
    /// [`Ast::rename_extern_function`](crate::Ast::rename_extern_function).
    pub(crate) fn set_name(&mut self, name: Option<Ident>) {
        self.name = name;
    }

    /// The parameter list.
    #[must_use]
    pub const fn params(&self) -> ParamListId {
        self.params
    }

    /// The declared return type.
    #[must_use]
    pub const fn return_type(&self) -> TypeExprId {
        self.return_type
    }

    /// The span of the `unsafe` keyword, or `None` if it is missing.
    #[must_use]
    pub const fn unsafe_span(&self) -> Option<Span> {
        self.unsafe_span
    }
}

/// A compile-time block among the declarations of a file:
/// `comptime { statements tail }` (decision 0013, §1).
///
/// A block is an **unnamed** declaration: it declares no name and is not
/// part of the file's namespace. Diagnostics and dumps name it
/// `comptime@L:C`, the one-based line and column of its `comptime` keyword,
/// which [`Ast::comptime_block_name`](crate::Ast::comptime_block_name)
/// derives from its provenance; the name is not stored. Its body is a
/// [`Block`] with expression statements and an optional tail expression,
/// like a function body.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct ComptimeBlock {
    /// The body.
    body: BlockId,
}

impl ComptimeBlock {
    /// Creates a compile-time block with the given body.
    #[must_use]
    pub const fn new(body: BlockId) -> Self {
        Self { body }
    }

    /// The body.
    #[must_use]
    pub const fn body(&self) -> BlockId {
        self.body
    }
}

/// A class: a class declaration `class Name { members }` (decision 0020,
/// §1) or an anonymous class expression `class { members }` (decision 0022,
/// §2).
///
/// Both share this node kind and the ID space of [`ClassId`]: an anonymous
/// class is a class without a name, referenced by the
/// [expression](Expr::Class) that contains it, also when that expression is
/// a type position. A class ID therefore does not imply a declared class;
/// anonymous types get their identity from the creation log (decision
/// 0022). The members are fields, static functions and compile-time blocks,
/// in member order, as they stand in the class.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct Class {
    /// The declared name, or `None` for an anonymous class and for a
    /// declaration whose name is missing in erroneous source.
    name: Option<Ident>,
    /// The members in member order.
    members: Vec<MemberId>,
    /// Whether the class is an anonymous class expression.
    anonymous: bool,
    /// The span of the `export` keyword of an exported class declaration
    /// (decision 0025, §8), or `None`.
    export: Option<Span>,
    /// The attributes of a class declaration, in written order (decision
    /// 0036, §7).
    attributes: Vec<AttributeId>,
    /// Whether the declaration is written `class Name;`, the shorthand of
    /// `class Name {}` (decision 0033-core-library-and-prelude, §3).
    shorthand: bool,
}

impl Class {
    /// Creates a class declaration with the given name and members, in
    /// member order.
    ///
    /// A missing name (`None`) keeps a declaration from erroneous source
    /// representable; semantic analysis does not declare such a class.
    #[must_use]
    pub const fn declared(name: Option<Ident>, members: Vec<MemberId>) -> Self {
        Self {
            name,
            members,
            anonymous: false,
            export: None,
            attributes: Vec::new(),
            shorthand: false,
        }
    }

    /// Creates an anonymous class `class { members }` with the given
    /// members, in member order.
    #[must_use]
    pub const fn anonymous(members: Vec<MemberId>) -> Self {
        Self {
            name: None,
            members,
            anonymous: true,
            export: None,
            attributes: Vec::new(),
            shorthand: false,
        }
    }

    /// The class declaration written `class Name;`, the shorthand of `class
    /// Name {}` (decision 0033-core-library-and-prelude, §3); it has no
    /// members as written. An anonymous class keeps its braces.
    #[must_use]
    pub fn with_shorthand(self) -> Self {
        let shorthand = !self.anonymous;
        Self { shorthand, ..self }
    }

    /// Whether the declaration is written `class Name;` (decision
    /// 0033-core-library-and-prelude, §3).
    #[must_use]
    pub const fn is_shorthand(&self) -> bool {
        self.shorthand
    }

    /// The class with the span of its `export` keyword, `None` for a class
    /// without `export` (decision 0025, §8). Only a declared class can be
    /// exported; an anonymous class keeps `None`.
    #[must_use]
    pub fn with_export(self, export: Option<Span>) -> Self {
        let export = if self.anonymous { None } else { export };
        Self { export, ..self }
    }

    /// The class with its attributes, in written order (decision 0036, §7);
    /// they become its children when it is allocated. An anonymous class
    /// takes no attributes (decision 0036, §13) and keeps none.
    #[must_use]
    pub fn with_attributes(self, attributes: Vec<AttributeId>) -> Self {
        let attributes = if self.anonymous {
            Vec::new()
        } else {
            attributes
        };
        Self { attributes, ..self }
    }

    /// The attributes, in written order (decision 0036, §7); none for an
    /// anonymous class.
    #[must_use]
    pub fn attributes(&self) -> &[AttributeId] {
        &self.attributes
    }

    /// The span of the `export` keyword, or `None` if the class is not
    /// exported.
    #[must_use]
    pub const fn export_span(&self) -> Option<Span> {
        self.export
    }

    /// Whether the class is exported (decision 0025, §8).
    #[must_use]
    pub const fn is_exported(&self) -> bool {
        self.export.is_some()
    }

    /// The declared name, or `None` for an anonymous class or a missing
    /// name.
    #[must_use]
    pub const fn name(&self) -> Option<&Ident> {
        self.name.as_ref()
    }

    /// The members in member order.
    #[must_use]
    pub fn members(&self) -> &[MemberId] {
        &self.members
    }

    /// The members, for lowering, which fills an anonymous class's members
    /// after the class (`Ast::fill_class`).
    pub(crate) const fn members_mut(&mut self) -> &mut Vec<MemberId> {
        &mut self.members
    }

    /// Whether the class is an anonymous class expression rather than a
    /// declaration.
    #[must_use]
    pub const fn is_anonymous(&self) -> bool {
        self.anonymous
    }
}

/// A field of a class: `name: Type;` (decision 0020, §3).
///
/// Its provenance is the span of the whole field, from its first token (an
/// attribute or an access keyword, if any) to its `;`. It holds its
/// attributes in written order (decision 0036, §7).
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct Field {
    /// The field name, or `None` if it is missing in erroneous source.
    name: Option<Ident>,
    /// The type position.
    ty: TypeExprId,
    /// The attributes, in written order (decision 0036, §7).
    attributes: Vec<AttributeId>,
}

impl Field {
    /// Creates a field with the given name and type position.
    ///
    /// A missing name (`None`) keeps a field from erroneous source
    /// representable.
    #[must_use]
    pub const fn new(name: Option<Ident>, ty: TypeExprId) -> Self {
        Self {
            name,
            ty,
            attributes: Vec::new(),
        }
    }

    /// The field with its attributes, in written order (decision 0036,
    /// §7); they become its children when it is allocated.
    #[must_use]
    pub fn with_attributes(self, attributes: Vec<AttributeId>) -> Self {
        Self { attributes, ..self }
    }

    /// The attributes, in written order (decision 0036, §7).
    #[must_use]
    pub fn attributes(&self) -> &[AttributeId] {
        &self.attributes
    }

    /// The field name, or `None` if it is missing.
    #[must_use]
    pub const fn name(&self) -> Option<&Ident> {
        self.name.as_ref()
    }

    /// The type position.
    #[must_use]
    pub const fn ty(&self) -> TypeExprId {
        self.ty
    }
}

/// The parameter list of a function or an extern declaration: the
/// [`Param`]s in source order (decision 0017, §2).
///
/// It is a node of its own so that it has an identity and a provenance (the
/// parentheses).
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct ParamList {
    /// The parameters in source order.
    params: Vec<ParamId>,
    /// Whether the list ends with `)`; `false` if the `)` is missing in
    /// erroneous source.
    closed: bool,
}

impl ParamList {
    /// Creates an empty parameter list.
    #[must_use]
    pub const fn new() -> Self {
        Self::with_params(Vec::new())
    }

    /// Creates a parameter list with the given parameters, in source order,
    /// that ends with `)`.
    #[must_use]
    pub const fn with_params(params: Vec<ParamId>) -> Self {
        Self {
            params,
            closed: true,
        }
    }

    /// Creates a parameter list with the given parameters, in source order,
    /// whose `)` is missing in erroneous source.
    #[must_use]
    pub const fn unclosed(params: Vec<ParamId>) -> Self {
        Self {
            params,
            closed: false,
        }
    }

    /// The parameters in source order.
    #[must_use]
    pub fn params(&self) -> &[ParamId] {
        &self.params
    }

    /// Whether the list ends with `)`. A list whose `)` is missing in
    /// erroneous source is not closed.
    #[must_use]
    pub const fn is_closed(&self) -> bool {
        self.closed
    }
}

impl Default for ParamList {
    fn default() -> Self {
        Self::new()
    }
}

/// A parameter of a function or an extern declaration: `name: Type`
/// (decision 0017, §2).
///
/// Its provenance is the span from its name to its type.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct Param {
    /// The parameter name, or `None` if it is missing in erroneous source.
    name: Option<Ident>,
    /// The declared type.
    ty: TypeExprId,
}

impl Param {
    /// Creates a parameter with the given name and type.
    ///
    /// A missing name (`None`) keeps a parameter from erroneous source
    /// representable.
    #[must_use]
    pub const fn new(name: Option<Ident>, ty: TypeExprId) -> Self {
        Self { name, ty }
    }

    /// The parameter name, or `None` if it is missing.
    #[must_use]
    pub const fn name(&self) -> Option<&Ident> {
        self.name.as_ref()
    }

    /// The declared type.
    #[must_use]
    pub const fn ty(&self) -> TypeExprId {
        self.ty
    }
}

/// A type position (decision 0020, §7): the type of a parameter or a field,
/// a return type, or the left side of `::` in a [path](Expr::Path).
///
/// A type position is a name or an expression: a call (`Box(I32)`, with
/// its argument expressions), a path (`P::Make`, also inside a call,
/// `P::Make()`) or an anonymous class expression (`class { … }`). Each type
/// position is a node with its own ID, which later stages use as the key of
/// its evaluation site `type@L:C`. What a name denotes and what an
/// expression evaluates to are derived semantic information and not stored
/// in the AST.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub enum TypeExpr {
    /// A type name such as `I32` or `Point`.
    Name(String),
    /// A type position that is not a single name: a call, a path or an
    /// anonymous class expression, whose expression tree is the child.
    Expr(ExprId),
    /// A type expression that could not be lowered from erroneous source,
    /// for example a missing return type. Semantic analysis reports no
    /// further diagnostics for it.
    Error,
}

impl TypeExpr {
    /// Mutable access to the expression of an expression type position;
    /// used by the expression edits of the [`Ast`](crate::Ast).
    pub(crate) const fn expr_mut(&mut self) -> Option<&mut ExprId> {
        match self {
            Self::Expr(expr) => Some(expr),
            Self::Name(_) | Self::Error => None,
        }
    }
}

/// A block: `{ statements tail }`.
///
/// A block holds its statements in source order and an optional tail
/// expression, which is the value of the block (decision 0009, §3). It is
/// the body of a function, of a compile-time block or of an unsafe block
/// ([`Expr::Unsafe`]).
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct Block {
    /// The statements in source order.
    statements: Vec<StmtId>,
    /// The tail expression, or `None` if the block has none.
    tail: Option<ExprId>,
}

impl Block {
    /// Creates a block without statements and with the given tail
    /// expression.
    #[must_use]
    pub const fn new(tail: Option<ExprId>) -> Self {
        Self::with_statements(Vec::new(), tail)
    }

    /// Creates a block with the given statements, in source order, and tail
    /// expression.
    #[must_use]
    pub const fn with_statements(statements: Vec<StmtId>, tail: Option<ExprId>) -> Self {
        Self { statements, tail }
    }

    /// The statements in source order.
    #[must_use]
    pub fn statements(&self) -> &[StmtId] {
        &self.statements
    }

    /// The tail expression, or `None` if the block has none (an empty
    /// block or a block of only statements).
    #[must_use]
    pub const fn tail(&self) -> Option<ExprId> {
        self.tail
    }

    /// Replaces the tail expression; used by the expression edits of the
    /// [`Ast`](crate::Ast).
    pub(crate) const fn set_tail(&mut self, tail: Option<ExprId>) {
        self.tail = tail;
    }
}

/// A statement of a block.
///
/// A statement is the compile-time-only binding `comptime let` (decision
/// 0009, §3, provisional) or an expression statement (decision 0013, §2
/// and §3).
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub enum Stmt {
    /// `comptime let name = initializer;`: introduces a compile-time-only
    /// binding whose value is the initializer, evaluated at compile time.
    ComptimeLet {
        /// The binding that the statement introduces.
        binding: BindingId,
        /// The initializer.
        initializer: ExprId,
    },
    /// `expression;`: an expression statement, whose value is discarded.
    Expr {
        /// The expression.
        expr: ExprId,
    },
}

impl Stmt {
    /// The expression of the statement: the initializer of a
    /// `comptime let` or the expression of an expression statement.
    #[must_use]
    pub const fn expr(&self) -> ExprId {
        match self {
            Self::ComptimeLet { initializer, .. } => *initializer,
            Self::Expr { expr } => *expr,
        }
    }

    /// Mutable access to the expression of the statement; used by the
    /// expression edits of the [`Ast`](crate::Ast).
    pub(crate) const fn expr_mut(&mut self) -> &mut ExprId {
        match self {
            Self::ComptimeLet { initializer, .. } => initializer,
            Self::Expr { expr } => expr,
        }
    }
}

/// A binding that a statement introduces, such as the `value` of
/// `comptime let value = answer();`.
///
/// A binding is a node of its own, so that semantic analysis can refer to
/// it by ID (for example to resolve a name to it). Its provenance is the
/// span of its name, or an empty span where the name should be if the name
/// is missing.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct Binding {
    /// The bound name, or `None` if it is missing in erroneous source.
    name: Option<Ident>,
}

impl Binding {
    /// Creates a binding with the given name.
    ///
    /// A missing name (`None`) keeps a statement from erroneous source
    /// representable.
    #[must_use]
    pub const fn new(name: Option<Ident>) -> Self {
        Self { name }
    }

    /// The bound name, or `None` if it is missing.
    #[must_use]
    pub const fn name(&self) -> Option<&Ident> {
        self.name.as_ref()
    }
}

/// An expression.
///
/// Names are stored as written; what they refer to is derived semantic
/// information and not stored in the AST.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub enum Expr {
    /// An integer literal with its value, which is not range-checked.
    IntLiteral(IntValue),
    /// A name that refers to a declaration, such as a bare function name.
    Name(String),
    /// A call `callee(arguments)`.
    Call {
        /// The called expression.
        callee: ExprId,
        /// The argument list with the arguments in source order.
        args: ArgumentList,
    },
    /// A compile-time expression `comptime operand`: the operand is
    /// evaluated at compile time (decision 0009, §4).
    Comptime {
        /// The expression evaluated at compile time.
        operand: ExprId,
    },
    /// An unsafe block `unsafe { statements tail }`, an expression whose
    /// contents are an unsafe context (decision 0017, §4, §5).
    Unsafe {
        /// The contents: statements and an optional tail expression.
        body: BlockId,
    },
    /// The unit literal `unit`, the single value of the type `Unit`
    /// (decision 0013, §4).
    Unit,
    /// A token-sequence literal `` `{ … }` ``, whose contents stay
    /// unparsed (decision 0016, §1), with the expressions of its splices
    /// (decision 0021, §4).
    TokenSequence(TokenSequence),
    /// A path `left :: name` (decision 0020, §8), whose left side is a
    /// type position, e.g. `Point::seen` in `Point::seen()`.
    Path {
        /// The left side, a type position: a name, a call or a path.
        left: TypeExprId,
        /// The name after `::`, or `None` if it is missing in erroneous
        /// source.
        name: Option<Ident>,
    },
    /// An anonymous class expression `class { members }` (decision 0022,
    /// §2): the expression refers to its [`Class`] node.
    Class(ClassId),
    /// A parenthesized expression `( inner )` (decision 0032, §11). It
    /// keeps the written structure; semantic analysis treats it as its
    /// contents.
    Group {
        /// The expression inside the parentheses.
        inner: ExprId,
    },
    /// An operator application (decision 0032, §12), unresolved: the
    /// symbol as written, its fixity and the operands in source order (two
    /// for an infix operator, one for a prefix operator). Which declaration
    /// it uses is decided later (decisions 0033, 0034).
    Operator {
        /// The operator's symbol, the text of its run (e.g. `+`), with the
        /// provenance of the operator token.
        symbol: Ident,
        /// Whether the operator is infix or prefix.
        fixity: Fixity,
        /// The operands in source order.
        operands: Vec<ExprId>,
    },
    /// An expression that could not be lowered from erroneous source, for
    /// example a malformed integer literal. It has no value, and semantic
    /// analysis reports no further diagnostics for it.
    Error,
}

/// The contents of a token-sequence literal `` `{ … }` ``: the unparsed
/// tokens between the delimiters, in source order (decision 0016, §1), and
/// the [`Splice`]s of the literal (decision 0021, §4).
///
/// The tokens include trivia (whitespace and comments), the tokens of the
/// splices and the delimiters of nested literals, so that the literal stays
/// lossless; trivia has no meaning for any consumer. The delimiters of the
/// literal itself are not part of its contents.
#[derive(Clone, Default, PartialEq, Eq, Hash, Debug)]
pub struct TokenSequence {
    /// The tokens in source order.
    tokens: Vec<Token>,
    /// The splices of the literal in source order, without those of nested
    /// literals.
    splices: Vec<Splice>,
    /// The marked paths of the literal in source order, without those of
    /// nested literals (decision 0035, §2).
    marked: Vec<MarkedPath>,
}

impl TokenSequence {
    /// Creates a token sequence with the given tokens, in source order, and
    /// without splices.
    #[must_use]
    pub const fn new(tokens: Vec<Token>) -> Self {
        Self::with_splices(tokens, Vec::new())
    }

    /// Creates a token sequence with the given tokens and splices, each in
    /// source order.
    #[must_use]
    pub const fn with_splices(tokens: Vec<Token>, splices: Vec<Splice>) -> Self {
        Self {
            tokens,
            splices,
            marked: Vec::new(),
        }
    }

    /// This token sequence with the marked paths `marked`, in source order
    /// (decision 0035, §2).
    #[must_use]
    pub fn with_marked_paths(mut self, marked: Vec<MarkedPath>) -> Self {
        self.marked = marked;
        self
    }

    /// The marked paths of the literal in source order (decision 0035, §2).
    /// A marked path inside a nested literal belongs to that literal, which
    /// stays tokens of this one, so it is not among them.
    #[must_use]
    pub fn marked_paths(&self) -> &[MarkedPath] {
        &self.marked
    }

    /// The tokens in source order, the tokens of the splices included.
    #[must_use]
    pub fn tokens(&self) -> &[Token] {
        &self.tokens
    }

    /// The splices of the literal in source order. A splice inside a nested
    /// literal belongs to that literal, which stays tokens of this one, so
    /// it is not among them.
    #[must_use]
    pub fn splices(&self) -> &[Splice] {
        &self.splices
    }

    /// Mutable access to the splices; used by the expression edits of the
    /// [`Ast`](crate::Ast).
    pub(crate) const fn splices_mut(&mut self) -> &mut Vec<Splice> {
        &mut self.splices
    }
}

/// A splice `$( expression )` of a token-sequence literal (decision 0021,
/// §4): its expression and the span of the whole splice.
///
/// Like an [`ArgumentList`], a splice is not a node of its own: it is data
/// of its literal, whose child is the splice's expression. Its provenance is
/// the splice from `$(` to `)`, where the spliced tokens point (decision
/// 0021, §8), while the expression keeps the span of its own text.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct Splice {
    /// The expression of the splice.
    expr: ExprId,
    /// Where the splice comes from.
    provenance: Provenance,
}

impl Splice {
    /// Creates a splice with the given expression and provenance.
    #[must_use]
    pub const fn new(expr: ExprId, provenance: Provenance) -> Self {
        Self { expr, provenance }
    }

    /// The expression of the splice.
    #[must_use]
    pub const fn expr(&self) -> ExprId {
        self.expr
    }

    /// Where the splice comes from: for a lowered literal, the text from
    /// `$(` to `)`.
    #[must_use]
    pub const fn provenance(&self) -> &Provenance {
        &self.provenance
    }

    /// Mutable access to the expression; used by the expression edits of
    /// the [`Ast`](crate::Ast).
    pub(crate) const fn expr_mut(&mut self) -> &mut ExprId {
        &mut self.expr
    }
}

/// A marked path `#name` or `#a::b` of a token-sequence literal (decision
/// 0035, §2): its names in order and the span from `#` to the end of the
/// last name.
///
/// Like a [`Splice`], it is data of its literal, not a node of its own: its
/// tokens stay tokens of the literal, and semantic analysis resolves it when
/// the body that contains the literal is checked (§3).
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct MarkedPath {
    /// The names of the path, at least one, in order.
    segments: Vec<Ident>,
    /// Where the marked path comes from: the text from `#` to the end of
    /// the last name.
    provenance: Provenance,
}

impl MarkedPath {
    /// Creates a marked path with the given names and provenance.
    #[must_use]
    pub const fn new(segments: Vec<Ident>, provenance: Provenance) -> Self {
        Self {
            segments,
            provenance,
        }
    }

    /// The names of the path in order, e.g. `shapes` and `Point` for
    /// `#shapes::Point`.
    #[must_use]
    pub fn segments(&self) -> &[Ident] {
        &self.segments
    }

    /// Where the marked path comes from: the text from `#` to the end of
    /// the last name.
    #[must_use]
    pub const fn provenance(&self) -> &Provenance {
        &self.provenance
    }

    /// The text of the bound token that the marked path becomes (decision
    /// 0035, §6): `#` and the names joined by `::`, without trivia, e.g.
    /// `#shapes::Point`.
    #[must_use]
    pub fn bound_text(&self) -> String {
        let names: Vec<&str> = self.segments.iter().map(Ident::text).collect();
        format!("#{}", names.join("::"))
    }
}

/// The declaration that a bound name refers to (decision 0035, §6): a
/// function (also a static function), an extern function, a class, or a
/// name of the built-in scope (a type or an intrinsic) by its name.
///
/// A name or type name of injected code that is a bound name carries its
/// referent ([`Ast::referent`](crate::Ast::referent)): semantic analysis
/// resolves it to the referent without a lookup at the insertion site.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub enum Referent {
    /// A function or a static function of a class.
    Function(FunctionId),
    /// An extern function.
    ExternFunction(ExternFunctionId),
    /// A class.
    Class(ClassId),
    /// A type or an intrinsic of the built-in scope, by its name, e.g. `I32`
    /// or `inject`.
    Builtin(String),
}

/// One token of an operand of an operator use, as the transformer receives
/// it (decision 0034, §3): its kind, its text, its origin and, for a bound
/// name of injected code, its referent (decision 0035, §13).
///
/// Lowering records the tokens of each operand of an
/// [`Expr::Operator`](crate::Expr::Operator) from its first to its last
/// token, inner trivia included ([`Ast::operand_tokens`](crate::Ast::operand_tokens)).
/// A token written in a file has the origin `written(span, use)`, where
/// `use` is the span of the whole use, so that the span of a node built
/// from several tokens of the operands runs from the first to the last
/// (decision 0021, §8); a token of generated code keeps the origin it has
/// there.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct OperandToken {
    /// The kind of the token.
    kind: SyntaxKind,
    /// The text of the token.
    text: String,
    /// Where the token comes from.
    origin: TokenOrigin,
    /// The referent of a bound name; `None` for every other token.
    referent: Option<Referent>,
}

impl OperandToken {
    /// A token with the kind `kind`, the text `text`, the origin `origin`
    /// and, for a bound name, the referent `referent`.
    #[must_use]
    pub fn new(
        kind: SyntaxKind,
        text: impl Into<String>,
        origin: TokenOrigin,
        referent: Option<Referent>,
    ) -> Self {
        Self {
            kind,
            text: text.into(),
            origin,
            referent,
        }
    }

    /// The kind of the token.
    #[must_use]
    pub const fn kind(&self) -> SyntaxKind {
        self.kind
    }

    /// The text of the token.
    #[must_use]
    pub fn text(&self) -> &str {
        &self.text
    }

    /// Where the token comes from.
    #[must_use]
    pub const fn origin(&self) -> TokenOrigin {
        self.origin
    }

    /// The referent of a bound name.
    #[must_use]
    pub const fn referent(&self) -> Option<&Referent> {
        self.referent.as_ref()
    }
}

/// One unparsed token of a [`TokenSequence`]: its kind, its text and its
/// span in the source file (decision 0016, §1).
///
/// A token is data of its literal, not a node of its own: it has no ID and
/// no provenance.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct Token {
    /// The kind of the token, as the lexer produced it.
    kind: SyntaxKind,
    /// The text of the token.
    text: String,
    /// Where the token is in the source file.
    span: Span,
}

impl Token {
    /// Creates a token with the given kind, text and span.
    #[must_use]
    pub fn new(kind: SyntaxKind, text: impl Into<String>, span: Span) -> Self {
        Self {
            kind,
            text: text.into(),
            span,
        }
    }

    /// The kind of the token.
    #[must_use]
    pub const fn kind(&self) -> SyntaxKind {
        self.kind
    }

    /// The text of the token.
    #[must_use]
    pub fn text(&self) -> &str {
        &self.text
    }

    /// Where the token is in the source file.
    #[must_use]
    pub const fn span(&self) -> Span {
        self.span
    }
}

/// The argument list of a call: `(arguments)`.
///
/// It holds the arguments in source order and its own provenance (from `(`
/// to `)`), because diagnostics point at the argument list as a whole (for
/// example a wrong argument count), while the call covers more text. Like
/// the name of a function ([`Ident`]), it is not a node of its own.
///
/// An argument list is **malformed** if its comma-separated structure is
/// erroneous, so that the number of arguments may differ from the number
/// the user intended: an argument that is not exactly one expression
/// (`f(1 2)`, `f(1 + 2, 3)`) or an empty argument (`f(,)`, `f(1,,2)`). A
/// trailing comma (`f(1,)`) is valid. Semantic analysis does not check the
/// argument count of a malformed argument list.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct ArgumentList {
    /// The arguments in source order.
    args: Vec<ExprId>,
    /// Where the argument list comes from.
    provenance: Provenance,
    /// Whether the comma-separated structure is erroneous.
    malformed: bool,
}

impl ArgumentList {
    /// Creates a well-formed argument list with the given arguments and
    /// provenance.
    #[must_use]
    pub const fn new(args: Vec<ExprId>, provenance: Provenance) -> Self {
        Self {
            args,
            provenance,
            malformed: false,
        }
    }

    /// Creates a [malformed](ArgumentList#malformed) argument list with the
    /// arguments that could be lowered and the provenance.
    #[must_use]
    pub const fn malformed(args: Vec<ExprId>, provenance: Provenance) -> Self {
        Self {
            args,
            provenance,
            malformed: true,
        }
    }

    /// The arguments in source order.
    #[must_use]
    pub fn as_slice(&self) -> &[ExprId] {
        &self.args
    }

    /// An iterator over the arguments in source order.
    pub fn iter(&self) -> std::slice::Iter<'_, ExprId> {
        self.args.iter()
    }

    /// The number of arguments.
    #[must_use]
    pub const fn len(&self) -> usize {
        self.args.len()
    }

    /// Whether the argument list has no arguments.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.args.is_empty()
    }

    /// Where the argument list comes from: for a lowered call, the text
    /// from `(` to `)`.
    #[must_use]
    pub const fn provenance(&self) -> &Provenance {
        &self.provenance
    }

    /// Whether the argument list is [malformed](ArgumentList#malformed).
    #[must_use]
    pub const fn is_malformed(&self) -> bool {
        self.malformed
    }

    /// Mutable access to the arguments; used by the expression edits of the
    /// [`Ast`](crate::Ast).
    pub(crate) const fn args_mut(&mut self) -> &mut Vec<ExprId> {
        &mut self.args
    }
}

impl<'a> IntoIterator for &'a ArgumentList {
    type Item = &'a ExprId;
    type IntoIter = std::slice::Iter<'a, ExprId>;

    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}
