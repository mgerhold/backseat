//! The queries of the IDE services (decision 0028-ide-semantic-services, §8, §9, §11): from a
//! position of a file to the name there ([`Database::name_at`]), from a name to the
//! [`Symbol`] it denotes ([`Database::symbol_of`]), and from a symbol to its module, its
//! signature, its owner, its origin and its location. Hover and go-to-definition in
//! `backseat-ide` are built on them.
//!
//! Every query answers from the **constructed program**: it constructs the program first, so a
//! class has its injected members and a name in a body resolves as the analysis resolved it.
//!
//! - **Names at a position** are taken only from code written in the file: the names of
//!   declarations, members, parameters and bindings, name expressions, type names, the names
//!   after `::` of paths, the segments of imports and the segments of the handler paths of
//!   class attributes, which denote what the attribute run resolved. Nothing inside a token-sequence literal is
//!   a name there (owner D11, decision 0028 §8), its splices included, and neither is injected
//!   code, which has no text of its own.
//! - **Operators** (decision 0034, §12): the operator token of a use, the symbol of an operator
//!   import and the symbol of an operator declaration denote the operator declaration
//!   ([`Symbol::Operator`]); an import that brings both fixities denotes both. The last name of
//!   a declaration's transformer reference denotes the transformer. A use stands for
//!   its expansion: the names of its operands, whose expanded nodes keep their spans at the use,
//!   keep their answers, and nothing from a transformer's literal is a name at the use.
//! - **Locations** (§9): a written declaration is located at its name; an injected one at its
//!   name's tokens in the literal, at the splice that produced the name, or at the `inject`
//!   call when the name has no source text; a module at the start of its file. A built-in name
//!   is located at its declaration in the embedded `core` library (decision
//!   0033-core-library-and-prelude, §13).
//! - **Documentation** ([`Database::symbol_documentation`]): the `///` comments directly above a
//!   written declaration.

use backseat_ast::{
    AttributeId, BindingId, ClassId, DeclId, Expr, ExprId, ExternFunctionId, FieldId, FunctionId,
    Ident, ImportId, MemberId, ModuleId, NodeId, OperatorId, Origin, ParamId, ParamListId,
    PrecedenceId, Provenance, Stmt, TypeExpr, TypeExprId,
};
use backseat_base::{FileId, ModulePath, Span, TextRange, TextSize};
use backseat_ir::Intrinsic;

use crate::database::{Database, Definition, type_name};
use crate::evaluation::{self, Canceled};
use crate::hygiene::Target;
use crate::imports::{self, Step};
use crate::qualified::{self, Qualified};
use crate::scope::module_candidate;
use crate::ty::{Callable, Type};

/// A name written in a file, found by [`Database::name_at`].
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum NameNode {
    /// The name of a declaration: a function or a static function
    /// ([`NodeId::Function`]), an extern function, a class, a field, a parameter or a
    /// compile-time binding.
    Declaration(NodeId),
    /// A name expression of a body, a compile-time block or an initialization.
    Name(ExprId),
    /// A type position that is a single name, also the left side of a path, whose first
    /// segment may name a module.
    TypeName(TypeExprId),
    /// The name after `::` of a path.
    PathName(ExprId),
    /// The segment of an import with the index, counted from 0.
    ImportSegment(ImportId, usize),
    /// A name of a marked path `#a::b` in a token-sequence literal (decision
    /// 0035-hygiene-bound-names, §9): the literal, the index of the marked path in it and the
    /// index of the name in the path, each counted from 0.
    MarkedSegment(ExprId, usize, usize),
    /// A segment of the path of an attribute before a class (decision 0036-attributes, §17):
    /// the attribute and the index of the segment, counted from 0.
    AttributeSegment(AttributeId, usize),
    /// The operator token of an operator use (decision 0034, §12).
    OperatorUse(ExprId),
    /// The symbol of an operator import, `<>` in `import digits::operator <>;` (decision 0034,
    /// §12).
    OperatorImport(ImportId),
    /// The symbol of an operator declaration (decision 0034, §12).
    OperatorDeclaration(OperatorId),
    /// The last name of the transformer reference of an operator declaration, `join` in
    /// `= join;` (decision 0034, §12: a name that resolves to a function).
    TransformerReference(OperatorId),
}

/// A name at a position, with the span of its text.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct NameAt {
    /// The name.
    node: NameNode,
    /// The span of its text.
    span: Span,
}

impl NameAt {
    /// The name.
    #[must_use]
    pub const fn node(self) -> NameNode {
        self.node
    }

    /// The span of the name's text.
    #[must_use]
    pub const fn span(self) -> Span {
        self.span
    }
}

/// What a name denotes, for the IDE services (decision 0028-ide-semantic-services, §11).
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub enum Symbol {
    /// A function or a static function of a class.
    Function(FunctionId),
    /// An extern function.
    ExternFunction(ExternFunctionId),
    /// A class, declared or anonymous.
    Class(ClassId),
    /// A field of a class.
    Field(FieldId),
    /// A parameter of a function or an extern function.
    Param(ParamId),
    /// A compile-time binding of a `comptime let`.
    Binding(BindingId),
    /// A module, by its path.
    Module(ModulePath),
    /// A type of the prelude: `I32`, `Unit`, `TokenSequence` or `Type`.
    BuiltinType(Type),
    /// An intrinsic of the prelude, e.g. `inject`.
    Intrinsic(Intrinsic),
    /// A precedence group (decision 0032, §6).
    Group(PrecedenceId),
    /// An operator declaration (decision 0034, §12); an operator import that brings both
    /// fixities denotes the infix declaration with the prefix one as `other`.
    Operator {
        /// The declaration.
        declaration: OperatorId,
        /// The declaration of the other fixity that the same import brings, if any.
        other: Option<OperatorId>,
    },
}

impl Symbol {
    /// The symbol of what `definition` denotes; `Self` of an anonymous class is that class.
    const fn of(definition: Definition) -> Self {
        match definition {
            Definition::Function(function) => Self::Function(function),
            Definition::ExternFunction(function) => Self::ExternFunction(function),
            Definition::BuiltinType(ty) => Self::BuiltinType(ty),
            Definition::Class(class) | Definition::AnonymousSelf(class) => Self::Class(class),
            Definition::Binding(binding) => Self::Binding(binding),
            Definition::Param(param) => Self::Param(param),
            Definition::Intrinsic(intrinsic) => Self::Intrinsic(intrinsic),
            Definition::Group(group) => Self::Group(group),
        }
    }

    /// The node of a declared symbol, or `None` for a module or a built-in name.
    fn node(&self) -> Option<NodeId> {
        match self {
            Self::Function(function) => Some((*function).into()),
            Self::ExternFunction(function) => Some((*function).into()),
            Self::Class(class) => Some((*class).into()),
            Self::Field(field) => Some((*field).into()),
            Self::Param(param) => Some((*param).into()),
            Self::Binding(binding) => Some((*binding).into()),
            Self::Module(_)
            | Self::BuiltinType(_)
            | Self::Intrinsic(_)
            | Self::Group(_)
            | Self::Operator { .. } => None,
        }
    }
}

/// The provenance of an injected declaration or member (decision
/// 0026-initialization-hooks-and-edit-ownership, §10), as [`Database::symbol_origin`] gives it.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct Injection {
    /// The name of the unit that injected it, as the dumps name it.
    unit: String,
    /// The handler of the hook run, by its path; `None` for a block.
    handler: Option<String>,
    /// The span of the `inject` call.
    call: Span,
    /// The span of the name's tokens in the literal, if the name has source text.
    name: Option<Span>,
    /// The splice through which the name came, if it was spliced.
    splice: Option<Span>,
}

impl Injection {
    /// The name of the unit that injected the declaration: `shapes::comptime@5:1` for a
    /// block, `shapes::Point::hook@7:5` for a hook run (decision 0025 §10, decision 0026 §9).
    #[must_use]
    pub fn unit(&self) -> &str {
        &self.unit
    }

    /// The handler of the hook run by its path (`derive::add_fields`); `None` for a block.
    #[must_use]
    pub fn handler(&self) -> Option<&str> {
        self.handler.as_deref()
    }

    /// The span of the `inject` call, also when it lies in a helper of another module.
    #[must_use]
    pub const fn call(&self) -> Span {
        self.call
    }

    /// The span of the name's tokens in the literal, or of the splice that created them; `None`
    /// if the name has no source text.
    #[must_use]
    pub const fn name(&self) -> Option<Span> {
        self.name
    }

    /// The splice `$(…)` through which the name came into the injected tokens, if any.
    #[must_use]
    pub const fn splice(&self) -> Option<Span> {
        self.splice
    }
}

impl Database {
    /// The name written in `file` at the byte `offset` (decision 0028-ide-semantic-services,
    /// §11): the name of a declaration, a name in a body, a type position or a path, or a
    /// segment of an import. An offset at the end of a name finds it too.
    ///
    /// The inner result is `None` elsewhere (keywords, literals, punctuation), inside a
    /// token-sequence literal, its splices included (owner D11), in `project.bs` and in a file
    /// that is not a module of the input.
    ///
    /// # Errors
    ///
    /// Returns [`Canceled`] if constructing the [program](Self::program) is canceled.
    pub fn name_at(&self, file: FileId, offset: TextSize) -> Result<Option<NameAt>, Canceled> {
        self.construct()?;
        let Some(module) = self.module_of_file(file) else {
            return Ok(None);
        };
        let names = Names::collect(self, module, file);
        let found = names
            .iter()
            .find(|name| name.span.range().contains(offset))
            .or_else(|| {
                names
                    .iter()
                    .find(|name| name.span.range().contains_inclusive(offset))
            })
            .copied();
        Ok(found)
    }

    /// What the name `node` denotes in the constructed program (decision
    /// 0028-ide-semantic-services, §11): the declaration that it names or that a name, a type
    /// name or a path resolves to, through an import to the exporting module's declaration;
    /// the static function that a path names; the module that a segment of a module-qualified
    /// path or of an import names; or a built-in type or intrinsic.
    ///
    /// The inner result is `None` for an unresolved or erroneous name, for an import whose
    /// path names a class member, and for the name after `::` of a path whose left side is
    /// known only per call.
    ///
    /// # Errors
    ///
    /// Returns [`Canceled`] if constructing the [program](Self::program) is canceled.
    pub fn symbol_of(&self, node: NameNode) -> Result<Option<Symbol>, Canceled> {
        self.construct()?;
        Ok(match node {
            NameNode::Declaration(node) => declared(node),
            NameNode::Name(expr) => self.name_symbol(expr),
            NameNode::TypeName(type_expr) => self.type_name_symbol(type_expr),
            NameNode::PathName(path) => self.path_symbol(path),
            NameNode::ImportSegment(import, index) => self.import_symbol(import, index),
            NameNode::MarkedSegment(literal, marked, segment) => {
                self.marked_symbol(literal, marked, segment)
            }
            NameNode::AttributeSegment(attribute, segment) => {
                self.attribute_symbol(attribute, segment)
            }
            NameNode::OperatorUse(use_) => {
                crate::expansion::operator_of(self, use_).map(|declaration| Symbol::Operator {
                    declaration,
                    other: None,
                })
            }
            NameNode::OperatorImport(import) => {
                match crate::expansion::imported_operators(self, import).as_slice() {
                    [] => None,
                    [declaration, rest @ ..] => Some(Symbol::Operator {
                        declaration: *declaration,
                        other: rest.first().copied(),
                    }),
                }
            }
            NameNode::OperatorDeclaration(declaration) => Some(Symbol::Operator {
                declaration,
                other: None,
            }),
            NameNode::TransformerReference(declaration) => {
                crate::expansion::transformer_of(self, declaration).map(Symbol::Function)
            }
        })
    }

    /// The path of the module that declares `symbol`: for injected code, the module it was
    /// inserted into; `core` for a built-in name, also in a single file. `None` for a module and
    /// for the declarations of a single file, which has no modules.
    ///
    /// # Errors
    ///
    /// Returns [`Canceled`] if constructing the [program](Self::program) is canceled.
    pub fn symbol_module(&self, symbol: &Symbol) -> Result<Option<ModulePath>, Canceled> {
        self.construct()?;
        // A built-in name is declared in `core`, a module also in a single file (decision
        // 0033-core-library-and-prelude, §13).
        if let Some(Symbol::Class(_) | Symbol::Function(_)) = self.core_symbol(symbol) {
            return Ok(Some(crate::library::core_path()));
        }
        if let Symbol::Operator { declaration, .. } = symbol {
            let module = crate::expansion::module_of_operator(self, *declaration);
            if module.is_some() && module == self.core_module() {
                return Ok(Some(crate::library::core_path()));
            }
            if self.tree().is_single_file() {
                return Ok(None);
            }
            let ast = self.program_now();
            return Ok(module.and_then(|module| ast.module_path(module)).cloned());
        }
        if self.tree().is_single_file() {
            return Ok(None);
        }
        let ast = self.program_now();
        Ok(symbol
            .node()
            .and_then(|node| ast.module_of(node))
            .and_then(|module| ast.module_path(module))
            .cloned())
    }

    /// The file of the module `path`, or `None` if the module has none (a directory only,
    /// decision 0025-modules-imports-and-the-scheduler, §3) or does not exist.
    #[must_use]
    pub fn module_file(&self, path: &ModulePath) -> Option<FileId> {
        self.tree().file(path)
    }

    /// The name of `symbol` in hover texts (decision 0025-modules-imports-and-the-scheduler,
    /// §10): a declaration of a project by its path (`shapes::Point`, `shapes::Point::fields`),
    /// of a single file by its plain name; a field, a parameter or a binding by its name; a
    /// module by its path; a built-in name as written. `None` for a symbol without a name.
    ///
    /// # Errors
    ///
    /// Returns [`Canceled`] if constructing the [program](Self::program) is canceled.
    pub fn symbol_name(&self, symbol: &Symbol) -> Result<Option<String>, Canceled> {
        self.construct()?;
        let ast = self.program_now();
        let ident = |ident: Option<&Ident>| ident.map(|name| name.text().to_owned());
        Ok(match symbol {
            Symbol::Function(function) => self
                .function_name_now(*function)
                .map(|name| crate::instance::render(self, &name)),
            Symbol::ExternFunction(function) => self.decl_path(DeclId::ExternFunction(*function)),
            Symbol::Class(class) => ast
                .class(*class)
                .filter(|class| !class.is_anonymous())
                .and_then(|_| self.decl_path(DeclId::Class(*class))),
            Symbol::Field(field) => ident(ast.field(*field).and_then(|field| field.name())),
            Symbol::Param(param) => ident(ast.param(*param).and_then(|param| param.name())),
            Symbol::Binding(binding) => {
                ident(ast.binding(*binding).and_then(|binding| binding.name()))
            }
            Symbol::Module(path) => Some(path.to_string()),
            Symbol::BuiltinType(ty) => {
                type_name(self, ty).map(|name| crate::instance::render(self, &name))
            }
            Symbol::Intrinsic(intrinsic) => Some(intrinsic.name().to_owned()),
            Symbol::Group(group) => ast
                .precedence(*group)
                .map(|group| group.name().text().to_owned()),
            Symbol::Operator { declaration, .. } => ast
                .operator(*declaration)
                .map(|declaration| declaration.symbol().to_owned()),
        })
    }

    /// The name of what `symbol` belongs to, as [`symbol_name`](Self::symbol_name) names it:
    /// the class of a field or a static function, the function of a parameter or a binding.
    /// `None` for other symbols and for an anonymous class.
    ///
    /// # Errors
    ///
    /// Returns [`Canceled`] if constructing the [program](Self::program) is canceled.
    pub fn symbol_owner(&self, symbol: &Symbol) -> Result<Option<String>, Canceled> {
        self.construct()?;
        let ast = self.program_now();
        let named = |owner: Symbol| self.symbol_name(&owner).ok().flatten();
        Ok(match symbol {
            Symbol::Field(field) => match ast.parent(*field) {
                Some(NodeId::Class(class)) => named(Symbol::Class(class)),
                _ => None,
            },
            Symbol::Function(function) => match ast.parent(*function) {
                Some(NodeId::Class(class)) => named(Symbol::Class(class)),
                _ => None,
            },
            Symbol::Param(param) => match ast.parent(*param).and_then(|list| ast.parent(list)) {
                Some(NodeId::Function(function)) => named(Symbol::Function(function)),
                Some(NodeId::ExternFunction(function)) => named(Symbol::ExternFunction(function)),
                _ => None,
            },
            Symbol::Binding(binding) => self.binding_owner(*binding),
            Symbol::ExternFunction(_)
            | Symbol::Class(_)
            | Symbol::Module(_)
            | Symbol::BuiltinType(_)
            | Symbol::Intrinsic(_)
            | Symbol::Group(_)
            | Symbol::Operator { .. } => None,
        })
    }

    /// Whether `symbol` is a static function of a class.
    ///
    /// # Errors
    ///
    /// Returns [`Canceled`] if constructing the [program](Self::program) is canceled.
    pub fn is_static_function(&self, symbol: &Symbol) -> Result<bool, Canceled> {
        self.construct()?;
        Ok(matches!(symbol, Symbol::Function(function)
            if matches!(self.program_now().parent(*function), Some(NodeId::Class(_)))))
    }

    /// The signature of `symbol` as written, without a body (decision
    /// 0028-ide-semantic-services, §8): `export function count() ~> I32`, `x: I32`,
    /// `unsafe extern function putchar(c: I32) ~> I32`, `export class Point`, `comptime let n:
    /// I32` (owner on #410), `module shapes`; a built-in type by its name (`I32`), an intrinsic
    /// as a function (`function inject(tokens: TokenSequence) ~> Unit`). A type position that
    /// compile-time evaluation fixes is printed by the name of its type.
    ///
    /// # Errors
    ///
    /// Returns [`Canceled`] if constructing the [program](Self::program) or evaluating a type
    /// position is canceled.
    pub fn symbol_signature(&self, symbol: &Symbol) -> Result<Option<String>, Canceled> {
        self.construct()?;
        let ast = self.program_now();
        let name = |ident: Option<&Ident>| ident.map_or("?", Ident::text).to_owned();
        if let Some(declared) = self.core_symbol(symbol) {
            return self.symbol_signature(&declared);
        }
        Ok(match symbol {
            Symbol::Function(id) => {
                let Some(function) = ast.function(*id) else {
                    return Ok(None);
                };
                let export = if function.is_exported() {
                    "export "
                } else {
                    ""
                };
                // An intrinsic declaration may have no signature (`function Memoize;`).
                let header = if function.has_signature() {
                    self.header(function.params(), function.return_type())?
                } else {
                    String::new()
                };
                Some(format!(
                    "{export}function {}{header}",
                    name(function.name()),
                ))
            }
            Symbol::ExternFunction(id) => self.extern_signature(*id)?,
            Symbol::Class(id) => ast.class(*id).map(|class| {
                let export = if class.is_exported() { "export " } else { "" };
                class.name().map_or_else(
                    || "class".to_owned(),
                    |name| format!("{export}class {}", name.text()),
                )
            }),
            Symbol::Field(id) => match ast.field(*id) {
                Some(field) => Some(format!(
                    "{}: {}",
                    name(field.name()),
                    self.type_text(field.ty())?
                )),
                None => None,
            },
            Symbol::Param(id) => match ast.param(*id) {
                Some(param) => Some(format!(
                    "{}: {}",
                    name(param.name()),
                    self.type_text(param.ty())?
                )),
                None => None,
            },
            Symbol::Binding(id) => {
                let Some(binding) = ast.binding(*id) else {
                    return Ok(None);
                };
                let ty = match self.initializer(*id) {
                    Some(initializer) => self
                        .type_of(initializer)?
                        .and_then(|ty| type_name(self, &ty))
                        .map(|ty| crate::instance::render(self, &ty)),
                    None => None,
                };
                let name = name(binding.name());
                Some(ty.map_or_else(
                    || format!("comptime let {name}"),
                    |ty| format!("comptime let {name}: {ty}"),
                ))
            }
            Symbol::Module(path) => Some(format!("module {path}")),
            // Without the declaration in `core`, which every analysis mounts.
            Symbol::BuiltinType(ty) => {
                type_name(self, ty).map(|name| crate::instance::render(self, &name))
            }
            Symbol::Intrinsic(intrinsic) => Some(format!("function {}", intrinsic.name())),
            Symbol::Group(group) => ast.precedence(*group).map(|group| {
                let export = if group.is_exported() { "export " } else { "" };
                format!("{export}precedence {}", group.name().text())
            }),
            Symbol::Operator { declaration, other } => {
                let lines: Vec<String> = std::iter::once(*declaration)
                    .chain(*other)
                    .filter_map(|id| ast.operator(id).map(operator_signature))
                    .collect();
                (!lines.is_empty()).then(|| lines.join("\n"))
            }
        })
    }

    /// The signature of the extern function `id` as written, if it exists.
    ///
    /// # Errors
    ///
    /// Returns [`Canceled`] if evaluating a type position is canceled.
    fn extern_signature(&self, id: ExternFunctionId) -> Result<Option<String>, Canceled> {
        let ast = self.program_now();
        let Some(function) = ast.extern_function(id) else {
            return Ok(None);
        };
        let export = if function.is_exported() {
            "export "
        } else {
            ""
        };
        let unsafe_keyword = if function.unsafe_span().is_some() {
            "unsafe "
        } else {
            ""
        };
        Ok(Some(format!(
            "{export}{unsafe_keyword}extern function {}{}",
            function.name().map_or("?", Ident::text),
            self.header(function.params(), function.return_type())?
        )))
    }

    /// The documentation of `symbol` (decision 0033-core-library-and-prelude, §13): the `///`
    /// comments directly above its written declaration, above its attributes, one per line
    /// without a blank line between them, joined as Markdown lines without their `///` and one
    /// space after it. A comment of four or more slashes is an ordinary comment. A built-in
    /// name has the documentation of its declaration in `core`. `None` for a symbol without
    /// such comments, injected code and a declaration that does not start its line.
    ///
    /// # Errors
    ///
    /// Returns [`Canceled`] if constructing the [program](Self::program) is canceled.
    pub fn symbol_documentation(&self, symbol: &Symbol) -> Result<Option<String>, Canceled> {
        self.construct()?;
        let symbol = self.core_symbol(symbol).unwrap_or_else(|| symbol.clone());
        let ast = self.program_now();
        let provenance = if let Symbol::Operator { declaration, .. } = &symbol {
            ast.operator_provenance(*declaration)
        } else {
            symbol.node().and_then(|node| ast.provenance(node))
        };
        let Some(span) = provenance
            .filter(|provenance| provenance.injection().is_none())
            .and_then(Provenance::span)
        else {
            return Ok(None);
        };
        let Some(module) = self
            .project()
            .modules()
            .iter()
            .find(|module| module.file() == span.file())
        else {
            return Ok(None);
        };
        Ok(documentation(module.text(), span.range().start()))
    }

    /// The provenance of an injected `symbol` (decision
    /// 0026-initialization-hooks-and-edit-ownership, §10): the unit that injected it, the
    /// handler of a hook run, the `inject` call, and its name's tokens and splice. `None` for a
    /// symbol written in source, a module and a built-in name.
    ///
    /// # Errors
    ///
    /// Returns [`Canceled`] if constructing the [program](Self::program) is canceled.
    pub fn symbol_origin(&self, symbol: &Symbol) -> Result<Option<Injection>, Canceled> {
        self.construct()?;
        let Some(node) = symbol.node() else {
            return Ok(None);
        };
        let ast = self.program_now();
        let Some((origin, call)) = ast.provenance(node).and_then(Provenance::injection) else {
            return Ok(None);
        };
        let name = self.symbol_ident(symbol).map(Ident::provenance);
        let (unit, handler) = match origin {
            Origin::Block(block) => (crate::construct::block_name(self, block), None),
            Origin::Hook {
                registration,
                class,
            } => {
                let handler = ast
                    .module_of(class)
                    .and_then(|module| {
                        self.construction()
                            .table(module)
                            .into_iter()
                            .find(|known| known.call() == registration)
                            .map(|known| known.handler())
                    })
                    .and_then(|handler| self.function_name_now(handler))
                    .map(|name| crate::instance::render(self, &name));
                (crate::hooks::hook_name(self, registration, class), handler)
            }
            // The handler that the attribute's path resolved to at the
            // class's event (decision 0036-attributes, §17).
            Origin::Attribute { attribute, class } => {
                let handler = self
                    .construction()
                    .hook_record
                    .outcomes()
                    .iter()
                    .find(|outcome| outcome.attribute() == Some(attribute))
                    .and_then(crate::HookOutcome::handler)
                    .and_then(|handler| self.function_name_now(handler))
                    .map(|name| crate::instance::render(self, &name));
                (
                    crate::attributes::unit_name(self, attribute, class),
                    handler,
                )
            }
        };
        Ok(Some(Injection {
            unit,
            handler,
            call,
            name: name.and_then(Provenance::span),
            splice: name.and_then(Provenance::splice),
        }))
    }

    /// Where go-to-definition leads for `symbol` (decision 0028-ide-semantic-services, §9): the
    /// name of a written declaration, member, parameter or binding; for an injected one its
    /// name's tokens in the literal, the splice that produced the name, or else the `inject`
    /// call; the start of a module's file; the name of a built-in name's declaration in `core`
    /// (decision 0033-core-library-and-prelude, §13). `None` for a module without a file and a
    /// declaration without a name.
    ///
    /// # Errors
    ///
    /// Returns [`Canceled`] if constructing the [program](Self::program) is canceled.
    pub fn symbol_location(&self, symbol: &Symbol) -> Result<Option<Span>, Canceled> {
        self.construct()?;
        if let Symbol::Module(path) = symbol {
            return Ok(self
                .module_file(path)
                .map(|file| Span::new(file, TextRange::empty(TextSize::new(0)))));
        }
        if let Symbol::Operator { declaration, .. } = symbol {
            return Ok(self
                .program_now()
                .operator(*declaration)
                .and_then(backseat_ast::OperatorDecl::symbol_span));
        }
        let Some(name) = self.symbol_ident(symbol) else {
            return Ok(None);
        };
        let provenance = name.provenance();
        Ok(match provenance.injection() {
            Some((_, call)) => Some(
                provenance
                    .splice()
                    .or_else(|| provenance.span())
                    .unwrap_or(call),
            ),
            None => provenance.span(),
        })
    }

    /// The members of the class `class` in member order (decision 0020-classes-and-type-values,
    /// §2), injected ones included: its fields and static functions, not its compile-time
    /// blocks.
    ///
    /// # Errors
    ///
    /// Returns [`Canceled`] if constructing the [program](Self::program) is canceled.
    pub fn class_members(&self, class: ClassId) -> Result<Vec<Symbol>, Canceled> {
        self.construct()?;
        Ok(self
            .program_now()
            .class(class)
            .map(|class| {
                class
                    .members()
                    .iter()
                    .filter_map(|member| match member {
                        MemberId::Field(field) => Some(Symbol::Field(*field)),
                        MemberId::Function(function) => Some(Symbol::Function(*function)),
                        MemberId::ComptimeBlock(_) => None,
                    })
                    .collect()
            })
            .unwrap_or_default())
    }

    /// The path of the declaration `decl` in hover texts, its plain name in a single file.
    fn decl_path(&self, decl: DeclId) -> Option<String> {
        self.decl_marker(decl)
            .map(|name| crate::instance::render(self, &name))
    }

    /// The declaration in `core` of the built-in type or intrinsic `symbol` (decision
    /// 0033-core-library-and-prelude, §1, §13), as a class or a function; `None` for other
    /// symbols.
    fn core_symbol(&self, symbol: &Symbol) -> Option<Symbol> {
        let definition = match symbol {
            Symbol::BuiltinType(ty) => Definition::BuiltinType(ty.clone()),
            Symbol::Intrinsic(intrinsic) => Definition::Intrinsic(*intrinsic),
            Symbol::Function(_)
            | Symbol::ExternFunction(_)
            | Symbol::Class(_)
            | Symbol::Field(_)
            | Symbol::Param(_)
            | Symbol::Binding(_)
            | Symbol::Module(_)
            | Symbol::Group(_)
            | Symbol::Operator { .. } => return None,
        };
        match crate::library::declaration_of(self.program_now(), &definition)? {
            DeclId::Class(class) => Some(Symbol::Class(class)),
            DeclId::Function(function) => Some(Symbol::Function(function)),
            DeclId::ExternFunction(_) | DeclId::ComptimeBlock(_) => None,
        }
    }

    /// The name of the declared `symbol`, if it has one; of a built-in name, that of its
    /// declaration in `core`.
    fn symbol_ident(&self, symbol: &Symbol) -> Option<&Ident> {
        if let Some(declared) = self.core_symbol(symbol) {
            return self.symbol_ident(&declared);
        }
        let ast = self.program_now();
        match symbol {
            Symbol::Function(function) => ast.function(*function)?.name(),
            Symbol::ExternFunction(function) => ast.extern_function(*function)?.name(),
            Symbol::Class(class) => ast.class(*class)?.name(),
            Symbol::Field(field) => ast.field(*field)?.name(),
            Symbol::Param(param) => ast.param(*param)?.name(),
            Symbol::Binding(binding) => ast.binding(*binding)?.name(),
            Symbol::Group(group) => Some(ast.precedence(*group)?.name()),
            Symbol::Module(_)
            | Symbol::BuiltinType(_)
            | Symbol::Intrinsic(_)
            | Symbol::Operator { .. } => None,
        }
    }

    /// The parameters and the return type of a header: `(c: I32) ~> I32`.
    fn header(&self, params: ParamListId, return_type: TypeExprId) -> Result<String, Canceled> {
        let ast = self.program_now();
        let mut written = Vec::new();
        for &param in ast.params(params) {
            if let Some(param) = ast.param(param) {
                written.push(format!(
                    "{}: {}",
                    param.name().map_or("?", Ident::text),
                    self.type_text(param.ty())?
                ));
            }
        }
        Ok(format!(
            "({}) ~> {}",
            written.join(", "),
            self.type_text(return_type)?
        ))
    }

    /// The type position `type_expr` as written; one with a call or an anonymous class
    /// expression by the name of the type that its evaluation produced, `?` if it has none.
    fn type_text(&self, type_expr: TypeExprId) -> Result<String, Canceled> {
        let ast = self.program_now();
        Ok(match ast.type_expr(type_expr) {
            Some(TypeExpr::Name(name)) => name.clone(),
            Some(TypeExpr::Expr(expr)) => {
                if let Some(text) = qualified::path_text(self, *expr) {
                    text
                } else {
                    evaluation::ensure_type_position(self, type_expr)?;
                    type_name(self, &self.resolve_type_now(type_expr)).map_or_else(
                        || "?".to_owned(),
                        |name| crate::instance::render(self, &name),
                    )
                }
            }
            Some(TypeExpr::Error) | None => "?".to_owned(),
        })
    }

    /// The initializer of the `comptime let` that introduces `binding`.
    fn initializer(&self, binding: BindingId) -> Option<ExprId> {
        let ast = self.program_now();
        let NodeId::Stmt(statement) = ast.parent(binding)? else {
            return None;
        };
        match ast.stmt(statement)? {
            Stmt::ComptimeLet { initializer, .. } => Some(*initializer),
            Stmt::Expr { .. } => None,
        }
    }

    /// The name of the function whose body introduces `binding` (the parser accepts `comptime
    /// let` only in function bodies).
    fn binding_owner(&self, binding: BindingId) -> Option<String> {
        let ast = self.program_now();
        let mut current = ast.parent(binding)?;
        loop {
            if let NodeId::Function(function) = current {
                return self.symbol_name(&Symbol::Function(function)).ok().flatten();
            }
            current = ast.parent(current)?;
        }
    }

    /// What the name expression `expr` denotes: in an initialization, in its module's
    /// namespace, as the checks of the initialization resolve it; elsewhere as the analysis of
    /// the body resolved it.
    fn name_symbol(&self, expr: ExprId) -> Option<Symbol> {
        if self.in_init(expr.into()) {
            let Some(Expr::Name(name)) = self.program_now().expr(expr) else {
                return None;
            };
            return self
                .lookup_in_now(self.module_of_node(expr)?, name)
                .map(Symbol::of);
        }
        self.resolve_name_now(expr).map(Symbol::of)
    }

    /// What the type name `type_expr` denotes: the module of the first segment of a
    /// module-qualified path, else the type or value that the name resolves to.
    fn type_name_symbol(&self, type_expr: TypeExprId) -> Option<Symbol> {
        let ast = self.program_now();
        if let Some(NodeId::Expr(path)) = ast.parent(type_expr)
            && let Some(qualified) = self.qualified_of(path)
        {
            // The first segment of a module-qualified path names a top-level module, also when
            // a later segment is erroneous; an ambiguous one (`E0068`) names nothing.
            let ambiguous = matches!(&qualified, Qualified::Error(diagnostic)
                if diagnostic.code().map(backseat_diagnostics::DiagnosticCode::as_str)
                    == Some(qualified::AMBIGUOUS));
            return match ast.type_expr(type_expr)? {
                TypeExpr::Name(name)
                    if !ambiguous && self.tree().has_child(&ModulePath::empty(), name) =>
                {
                    Some(Symbol::Module(ModulePath::new([name.as_str()])))
                }
                TypeExpr::Name(_) | TypeExpr::Expr(_) | TypeExpr::Error => None,
            };
        }
        let (_, definition) = self.resolve_type_name(type_expr)?;
        definition.map(Symbol::of)
    }

    /// What the name with the index `segment` of the marked path with the index `marked` of the
    /// literal `literal` names, as the check of its body resolved it (decision
    /// 0035-hygiene-bound-names, §9): also for a path that cannot be bound (`E0086`), what it
    /// names; nothing for a name that names nothing.
    fn marked_symbol(&self, literal: ExprId, marked: usize, segment: usize) -> Option<Symbol> {
        let resolution = self.body_scopes().marked(literal, marked)?;
        match resolution.targets.get(segment)?.as_ref()? {
            Target::Definition(definition) => Some(Symbol::of(definition.clone())),
            Target::Module(path) => Some(Symbol::Module(path.clone())),
        }
    }

    /// What the segment with the index `segment` of the path of the attribute `attribute`
    /// names, as it was resolved at its class's event (decision 0036-attributes, §17): a module,
    /// or the declaration that the path names; nothing for a path that did not resolve, and for
    /// an `intrinsic::` path or one with arguments, which is not resolved.
    fn attribute_symbol(&self, attribute: AttributeId, segment: usize) -> Option<Symbol> {
        let outcomes = self.construction().hook_record.outcomes();
        let outcome = outcomes
            .iter()
            .find(|outcome| outcome.attribute() == Some(attribute))?;
        match outcome.target(segment)? {
            Target::Definition(definition) => Some(Symbol::of(definition.clone())),
            Target::Module(path) => Some(Symbol::Module(path.clone())),
        }
    }

    /// What the name after `::` of the path `path` denotes: the module or declaration of a
    /// module-qualified path, else the static function of the class on the left.
    fn path_symbol(&self, path: ExprId) -> Option<Symbol> {
        if let Some(qualified) = self.qualified_of(path) {
            return match qualified {
                Qualified::Module(module) => Some(Symbol::Module(module)),
                Qualified::Decl(definition) => Some(Symbol::of(definition)),
                Qualified::Error(_) | Qualified::Poisoned => None,
            };
        }
        match crate::path::path_callable(self, path)? {
            Callable::Function(function) | Callable::Created(function, _) => {
                Some(Symbol::Function(function))
            }
            Callable::Extern(function) => Some(Symbol::ExternFunction(function)),
        }
    }

    /// What the module-qualified path `path` denotes, or `None` if it is not module-qualified.
    fn qualified_of(&self, path: ExprId) -> Option<Qualified> {
        if let Some(qualified) = self.body_scopes().qualified(path) {
            return Some(qualified.clone());
        }
        if !self.in_init(path.into()) {
            return None;
        }
        // The paths of an initialization are resolved by its checks, not by the analysis of
        // the bodies: resolve the chain from its outermost path.
        let ast = self.program_now();
        let module = self.module_of_node(path)?;
        let mut outer = path;
        while let Some(NodeId::TypeExpr(left)) = ast.parent(outer)
            && let Some(NodeId::Expr(parent)) = ast.parent(left)
            && matches!(ast.expr(parent), Some(Expr::Path { left: known, .. }) if *known == left)
        {
            outer = parent;
        }
        qualified::resolve(self, outer, Some(module), &|name, _| {
            module_candidate(self, Some(module), name)
        })?
        .into_iter()
        .find_map(|(known, qualified)| (known == path).then_some(qualified))
    }

    /// What the segment at `index` of the import `import` names: a module, or the
    /// declaration at its end.
    fn import_symbol(&self, import: ImportId, index: usize) -> Option<Symbol> {
        let tree = self.tree();
        let input = self.ast();
        let segments = input.import(import)?.segments();
        let mut at = ModulePath::empty();
        for (position, segment) in segments.iter().enumerate().take(index.saturating_add(1)) {
            match imports::segment(tree, input, &at, segment.text()) {
                Step::Module(path) => at = path,
                Step::Decl(decl) if position == index => {
                    return imports::definition(input, decl).map(Symbol::of);
                }
                Step::Decl(_) | Step::Missing => return None,
            }
        }
        Some(Symbol::Module(at))
    }

    /// Whether `node` lies in an initialization.
    fn in_init(&self, node: NodeId) -> bool {
        let ast = self.program_now();
        let mut current = node;
        loop {
            match ast.parent(current) {
                Some(NodeId::Init(_)) => return true,
                Some(NodeId::Module(_)) | None => return false,
                Some(parent) => current = parent,
            }
        }
    }
}

/// The symbol that the declaration `node` declares.
const fn declared(node: NodeId) -> Option<Symbol> {
    match node {
        NodeId::Function(function) => Some(Symbol::Function(function)),
        NodeId::ExternFunction(function) => Some(Symbol::ExternFunction(function)),
        NodeId::Class(class) => Some(Symbol::Class(class)),
        NodeId::Field(field) => Some(Symbol::Field(field)),
        NodeId::Param(param) => Some(Symbol::Param(param)),
        NodeId::Binding(binding) => Some(Symbol::Binding(binding)),
        NodeId::Module(_)
        | NodeId::Import(_)
        | NodeId::Init(_)
        | NodeId::ComptimeBlock(_)
        | NodeId::Attribute(_)
        | NodeId::ParamList(_)
        | NodeId::TypeExpr(_)
        | NodeId::Block(_)
        | NodeId::Expr(_)
        | NodeId::Stmt(_) => None,
    }
}

/// A node to visit in the walk of [`Names::collect`].
#[derive(Clone, Copy, Debug)]
enum Visit {
    /// A function or static function: its name, header and body.
    Function(FunctionId),
    /// An extern function: its name and header.
    Extern(ExternFunctionId),
    /// A class: its name and members.
    Class(ClassId),
    /// A block: its statements and tail.
    Block(backseat_ast::BlockId),
    /// A type position.
    Type(TypeExprId),
    /// An expression.
    Expr(ExprId),
}

/// The names written in one file of a module, collected by a walk of its declarations.
struct Names<'db> {
    /// The database.
    db: &'db Database,
    /// The file.
    file: FileId,
    /// The names found, with their spans.
    found: Vec<NameAt>,
    /// The nodes still to visit.
    pending: Vec<Visit>,
}

impl<'db> Names<'db> {
    /// The names written in `file`, the file of `module`, in the constructed program.
    fn collect(db: &'db Database, module: ModuleId, file: FileId) -> Vec<NameAt> {
        let ast = db.program_now();
        let mut names = Self {
            db,
            file,
            found: Vec::new(),
            pending: Vec::new(),
        };
        for (import, node) in ast.imports(module) {
            for (index, segment) in node.segments().iter().enumerate() {
                names.ident(Some(segment), NameNode::ImportSegment(import, index));
            }
            names.span(node.operator_span(), NameNode::OperatorImport(import));
        }
        for (operator, node) in ast.operators(module) {
            names.span(node.symbol_span(), NameNode::OperatorDeclaration(operator));
            names.ident(
                node.transformer().last(),
                NameNode::TransformerReference(operator),
            );
        }
        for (_, init) in ast.inits(module) {
            names.pending.push(Visit::Block(init.body()));
        }
        for decl in ast.decls(module) {
            names.pending.push(match decl {
                DeclId::Function(function) => Visit::Function(function),
                DeclId::ExternFunction(function) => Visit::Extern(function),
                DeclId::Class(class) => Visit::Class(class),
                DeclId::ComptimeBlock(block) => match ast.comptime_block(block) {
                    Some(block) => Visit::Block(block.body()),
                    None => continue,
                },
            });
        }
        while let Some(visit) = names.pending.pop() {
            names.visit(visit);
        }
        names.found
    }

    /// Whether `node` was written in the file, or belongs to the expansion of an operator use
    /// written in the file (decision 0034, §12): injected code has no text of its own.
    fn written(&self, node: impl Into<NodeId>) -> bool {
        match self.db.program_now().provenance(node) {
            Some(Provenance::Source(span)) => span.file() == self.file,
            Some(provenance @ Provenance::Expanded { .. }) => {
                self.written_use(provenance).is_some()
            }
            _ => false,
        }
    }

    /// The span of the outermost operator use written in the file whose expansion the node of
    /// `provenance` belongs to, if any.
    fn written_use(&self, provenance: &Provenance) -> Option<Span> {
        let ast = self.db.program_now();
        let mut current = provenance;
        // Each step leaves an expansion for its use, one level out.
        for _ in 0..=crate::expansion::MAX_EXPANSION_DEPTH + 1 {
            match current {
                Provenance::Source(span) => {
                    return Some(*span).filter(|span| span.file() == self.file);
                }
                Provenance::Expanded { use_, .. } => current = ast.provenance(*use_)?,
                Provenance::Injected { .. } | _ => return None,
            }
        }
        None
    }

    /// The span of the text of the node of `provenance` if it is written in the file: in
    /// source, or in an expansion from the tokens of an operand of a use written in the file,
    /// whose spans lie inside the use; a token of a transformer's literal lies outside.
    fn text_span(&self, provenance: &Provenance) -> Option<Span> {
        match provenance {
            Provenance::Source(span) => Some(*span).filter(|span| span.file() == self.file),
            Provenance::Expanded {
                span: Some(span), ..
            } => {
                let used = self.written_use(provenance)?;
                (span.file() == used.file() && used.range().contains_range(span.range()))
                    .then_some(*span)
            }
            Provenance::Expanded { span: None, .. } | Provenance::Injected { .. } | _ => None,
        }
    }

    /// Records `ident` as the name `node`, if it is written in the file.
    fn ident(&mut self, ident: Option<&Ident>, node: NameNode) {
        if let Some(span) = ident.and_then(|ident| self.text_span(ident.provenance())) {
            self.found.push(NameAt { node, span });
        }
    }

    /// Records the text at `span` as the name `node`, if it lies in the file.
    fn span(&mut self, span: Option<Span>, node: NameNode) {
        if let Some(span) = span.filter(|span| span.file() == self.file) {
            self.found.push(NameAt { node, span });
        }
    }

    /// Records the node `node` as the name `name` at the span of its text.
    fn node(&mut self, node: impl Into<NodeId>, name: NameNode) {
        if let Some(span) = self
            .db
            .program_now()
            .provenance(node)
            .and_then(|provenance| self.text_span(provenance))
        {
            self.found.push(NameAt { node: name, span });
        }
    }

    /// Visits one node: records its names and schedules its children.
    fn visit(&mut self, visit: Visit) {
        let ast = self.db.program_now();
        match visit {
            Visit::Function(id) => {
                let Some(function) = ast.function(id).filter(|_| self.written(id)) else {
                    return;
                };
                self.ident(function.name(), NameNode::Declaration(id.into()));
                self.header(function.params(), function.return_type());
                self.pending.push(Visit::Block(function.body()));
            }
            Visit::Extern(id) => {
                let Some(function) = ast.extern_function(id).filter(|_| self.written(id)) else {
                    return;
                };
                self.ident(function.name(), NameNode::Declaration(id.into()));
                self.header(function.params(), function.return_type());
            }
            Visit::Class(id) => {
                let Some(class) = ast.class(id).filter(|_| self.written(id)) else {
                    return;
                };
                self.ident(class.name(), NameNode::Declaration(id.into()));
                for &attribute in class.attributes() {
                    let segments = ast
                        .attribute(attribute)
                        .map_or(&[][..], backseat_ast::Attribute::path);
                    for (index, segment) in segments.iter().enumerate() {
                        self.ident(Some(segment), NameNode::AttributeSegment(attribute, index));
                    }
                }
                for member in class.members() {
                    match *member {
                        MemberId::Field(field) => {
                            if let Some(node) = ast.field(field).filter(|_| self.written(field)) {
                                self.ident(node.name(), NameNode::Declaration(field.into()));
                                self.pending.push(Visit::Type(node.ty()));
                            }
                        }
                        MemberId::Function(function) => {
                            self.pending.push(Visit::Function(function));
                        }
                        MemberId::ComptimeBlock(block) => {
                            if let Some(node) = ast.comptime_block(block) {
                                self.pending.push(Visit::Block(node.body()));
                            }
                        }
                    }
                }
            }
            Visit::Block(id) => {
                let Some(block) = ast.block(id).filter(|_| self.written(id)) else {
                    return;
                };
                for &statement in block.statements() {
                    match ast.stmt(statement) {
                        Some(Stmt::ComptimeLet {
                            binding,
                            initializer,
                        }) => {
                            let name = ast.binding(*binding).and_then(|known| known.name());
                            self.ident(name, NameNode::Declaration((*binding).into()));
                            self.pending.push(Visit::Expr(*initializer));
                        }
                        Some(Stmt::Expr { expr }) => self.pending.push(Visit::Expr(*expr)),
                        None => {}
                    }
                }
                self.pending.extend(block.tail().map(Visit::Expr));
            }
            Visit::Type(id) => match ast.type_expr(id) {
                Some(TypeExpr::Name(_)) => self.node(id, NameNode::TypeName(id)),
                Some(TypeExpr::Expr(expr)) => self.pending.push(Visit::Expr(*expr)),
                Some(TypeExpr::Error) | None => {}
            },
            Visit::Expr(id) => self.expr(id),
        }
    }

    /// Records the names of the header of a function and schedules its type positions.
    fn header(&mut self, params: ParamListId, return_type: TypeExprId) {
        let ast = self.db.program_now();
        for &param in ast.params(params) {
            if let Some(node) = ast.param(param) {
                self.ident(node.name(), NameNode::Declaration(param.into()));
                self.pending.push(Visit::Type(node.ty()));
            }
        }
        self.pending.push(Visit::Type(return_type));
    }

    /// Records the names of the expression `id` and schedules its children; of a token-sequence
    /// literal only the names of its marked paths (owner D11; decision
    /// 0035-hygiene-bound-names, §9).
    fn expr(&mut self, id: ExprId) {
        let ast = self.db.program_now();
        if !self.written(id) {
            return;
        }
        match ast.expr(id) {
            Some(Expr::Name(_)) => self.node(id, NameNode::Name(id)),
            Some(Expr::Call { callee, args }) => {
                self.pending.push(Visit::Expr(*callee));
                self.pending
                    .extend(args.iter().map(|&arg| Visit::Expr(arg)));
            }
            Some(Expr::Comptime { operand } | Expr::Group { inner: operand }) => {
                self.pending.push(Visit::Expr(*operand));
            }
            Some(Expr::Unsafe { body }) => self.pending.push(Visit::Block(*body)),
            Some(Expr::Path { left, name }) => {
                self.ident(name.as_ref(), NameNode::PathName(id));
                self.pending.push(Visit::Type(*left));
            }
            Some(Expr::Class(class)) => self.pending.push(Visit::Class(*class)),
            Some(Expr::TokenSequence(sequence)) => {
                for (marked, path) in sequence.marked_paths().iter().enumerate() {
                    for (segment, name) in path.segments().iter().enumerate() {
                        self.ident(Some(name), NameNode::MarkedSegment(id, marked, segment));
                    }
                }
            }
            // An operator use stands for its expansion, whose nodes from the
            // operands keep their spans at the use (decision 0034, §12).
            Some(Expr::Operator { symbol, .. }) => {
                self.ident(Some(symbol), NameNode::OperatorUse(id));
                if let Some(root) = ast.expansion(id) {
                    self.pending.push(Visit::Expr(root));
                }
            }
            Some(Expr::IntLiteral(_) | Expr::Unit | Expr::Error) | None => {}
        }
    }
}

/// The signature of the operator declaration `declaration` as written (decision 0034, §12):
/// `export infix operator <> (Joining, left) = join`.
fn operator_signature(declaration: &backseat_ast::OperatorDecl) -> String {
    let path = |names: &[Ident]| names.iter().map(Ident::text).collect::<Vec<_>>().join("::");
    let export = if declaration.is_exported() {
        "export "
    } else {
        ""
    };
    let fixity = match declaration.fixity() {
        backseat_syntax::Fixity::Infix => "infix",
        backseat_syntax::Fixity::Prefix => "prefix",
    };
    let associativity = declaration
        .associativity()
        .map_or_else(String::new, |word| format!(", {}", word.text()));
    format!(
        "{export}{fixity} operator {} ({}{associativity}) = {}",
        declaration.symbol(),
        path(declaration.group()),
        path(declaration.transformer()),
    )
}

/// The `///` documentation comments directly above the line of `text` that starts at or before
/// `start` (see [`Database::symbol_documentation`]), or `None` if there are none or something
/// other than whitespace stands before `start` on its line.
fn documentation(text: &str, start: TextSize) -> Option<String> {
    let before = text.get(..usize::try_from(u32::from(start)).ok()?)?;
    let line_start = before
        .rfind('\n')
        .map_or(0, |index| index.saturating_add(1));
    if !before.get(line_start..)?.trim().is_empty() {
        return None;
    }
    let above = before.get(..line_start)?;
    let mut lines: Vec<&str> = Vec::new();
    for line in above.lines().rev() {
        let trimmed = line.trim();
        match trimmed.strip_prefix("///") {
            Some(rest) if !rest.starts_with('/') => {
                lines.push(rest.strip_prefix(' ').unwrap_or(rest).trim_end());
            }
            _ => break,
        }
    }
    if lines.is_empty() {
        return None;
    }
    lines.reverse();
    Some(lines.join("\n"))
}
