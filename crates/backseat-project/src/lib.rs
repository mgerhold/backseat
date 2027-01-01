//! Project loading of the Backseat toolchain, without LLVM (decision
//! 0025-modules-imports-and-the-scheduler, §1–§4, §11, as amended by decision
//! 0028-ide-semantic-services, §2): selecting the mode by the kind of the argument, the project
//! file `project.bs`, the walk of `src/`, the module names, and the project input of the semantic
//! database. The driver (`backseat-driver`) and the language server (through `backseat-ide`)
//! use it; it depends on neither `inkwell` nor `llvm-sys`, which its dependency test checks.
//!
//! # Projects
//!
//! A project is a directory with the project file `project.bs`, which holds exactly
//! `project <name>;`, and its modules in `src/`. Files elsewhere in the directory are not part of
//! the program.
//!
//! - **Selecting the mode** ([`Input::select`]): no argument is the project in the current
//!   directory (parent directories are never searched); a directory, or a file named exactly
//!   `project.bs`, is a project; another path with the extension `.bs` is a single file; any
//!   other path is `E0026`. A module file passed directly is compiled as a single file. So
//!   `backseat fmt src/vendor/project.bs` treats `src/vendor/` as a project, although
//!   `src/vendor/project.bs` is also the module `vendor::project` of the enclosing project
//!   (owner, #388).
//! - **Finding the files** ([`discover()`]): a directory without `project.bs` is `E0062`. The
//!   modules are the files with the exact extension `.bs` below `src/`, walked recursively in
//!   sorted order; names starting with `.` and symbolic links are skipped with everything below
//!   them; a missing `src/` gives no modules. A module's path is its file's path relative to
//!   `src/` without the extension, `/` replaced by `::`; a file and a directory of one name are
//!   both allowed, and a directory without a file of its name is an empty module. A directory
//!   that contains no `.bs` file is not part of the tree, and its name is not checked.
//! - **Module names**: every directory name and file stem on the way to a module must be an
//!   identifier in NFC that starts with a lowercase letter or `_` and is not a keyword; `self`,
//!   `this` and `super` are reserved, and so are the top-level names `core` (the core library)
//!   and `intrinsic` (intrinsic attributes; decision 0033-core-library-and-prelude, §2, §3).
//!   Otherwise the entry is reported with `E0064`, a diagnostic
//!   without location, and left out with everything below it; the other modules are loaded.
//! - **Loading** ([`load()`], [`load_in_memory`]): `project.bs` and every module are read, added
//!   to one source map (`project.bs` first, then the modules in module-path order, each named by
//!   its path as reached from the argument: `src/main.bs` for the current directory,
//!   `./src/main.bs` for `.`, `demo/src/main.bs` for `demo`), parsed, and lowered into one
//!   program store. The embedded file of the core library follows as `<core>/core.bs`
//!   (`backseat_library::add_core`); the database mounts it as the module `core` (decision
//!   0033-core-library-and-prelude, §2, §13). The result ([`LoadedProject`]) is the project input of the database
//!   (`backseat_sema::Project`, which the caller passes to `Database::from_project`) and the
//!   files ([`ProjectFiles`]): the source map, the parses, the project's name and the load
//!   diagnostics. A malformed `project.bs` does not fail the load; without a valid declaration
//!   the project has no name.
//! - **Parsing in three stages** (decision 0033, §11): every module is first parsed by its
//!   structure (`backseat_syntax::parse_structure`); the operator sets of `backseat-library`
//!   are built from all of them, which reports the diagnostics of the declarations and
//!   operator imports (such as `E0066`, an operator import that names nothing, or `E0078`, a
//!   cycle among precedence groups); then the expressions of each module are parsed with the
//!   operator environment of that module (`backseat_syntax::parse_expression_stage`). The
//!   builder's diagnostics are joined into the syntax diagnostics of the module they are
//!   about. The embedded `core` library takes part in the builder as the mounted module `core`,
//!   so its exported operators form the prelude and an operator import from `core` resolves
//!   against it, also in a single file (no `E0065`, an import in a single file). A single file
//!   goes through the same stages on its own ([`parse_single_file`]).
//! - **Loading for the language server** ([`load_with`], [`discover_with`]; decision 0028 §2,
//!   §4): the caller passes an [`Overlay`], the texts of open documents by absolute path, which
//!   take the place of the files on disk; an overlay file below `src/` that does not exist on
//!   disk is a module as if it did, and an overlay `project.bs` makes its directory a project.
//!   The caller also passes a cancellation flag, which is checked before each file is read and
//!   parsed; a set flag ends the load with [`Canceled`](backseat_sema::Canceled). A directory
//!   made with [`ProjectDirectory::located`] names its files relative to itself (`project.bs`,
//!   `src/b.bs`) and reads them from its absolute location (owner on #409).
//!
//! # Errors
//!
//! A load fails with a [`LoadError`], whose code ([`LoadError::code`]) is that of its cause, as
//! the driver reports it (development guide §6.1):
//!
//! | Code | Error | Message |
//! | --- | --- | --- |
//! | `E0026` | [`LoadError::NotBackseatSource`] | ``expected a Backseat source file with the extension `.bs` or a project directory, found `prog.txt` `` |
//! | `E0062` | [`LoadError::NoProjectFile`] | ``no `project.bs` found in `shapes_demo` ``, ``… in the current directory``; note ``a project is a directory with `project.bs` and its modules in `src/` ``; without an argument, help ``pass a source file, for example `backseat check main.bs` `` |
//! | `E0027` | [`LoadError::ReadInput`], [`LoadError::ReadDirectory`] | `cannot read the source file demo/src/a.bs: …`, `cannot read the directory demo/src/a: …` |
//! | `E0028` | [`LoadError::InvalidUtf8`] | `the source file demo/src/a.bs is not valid UTF-8: …` |
//! | `E0029` | [`LoadError::Source`] | a file larger than 4 GiB, or more files than the source map holds |
//!
//! Invalid module names are not errors of the load but diagnostics
//! ([`ProjectFiles::diagnostics`]):
//!
//! | Code | Message | Note | Help |
//! | --- | --- | --- | --- |
//! | `E0064` | ``the file name `my-shapes.bs` is not a valid module name``, ``the directory name `My Shapes` is not a valid module name`` | `` `my-shapes` is not an identifier ``, `` `import` is a keyword ``, `` `self` is reserved for relative paths ``, `` reserved for the core library `` (`core`), `` reserved for intrinsic attributes `` (`intrinsic`), `` `Shapes` starts with an uppercase letter ``, `the name is not in Unicode Normalization Form C`, `the name is not valid UTF-8` | ``rename it to `my_shapes.bs` ``, where replacing `-` with `_` and lowercasing the first letter gives a valid name |
//!
//! ```
//! use backseat_base::ModulePath;
//!
//! let loaded = backseat_project::load_in_memory(
//!     "demo",
//!     "project demo;\n",
//!     [(
//!         ModulePath::new(["main"]),
//!         "function main() ~> I32 { 0 }\n".to_owned(),
//!     )],
//! )?;
//! let files = loaded.files();
//! assert_eq!(files.name(), Some("demo"));
//! let names: Vec<&str> = files.sources().iter().map(|(_, file)| file.name()).collect();
//! assert_eq!(names, ["demo/project.bs", "demo/src/main.bs", "<core>/core.bs"]);
//! let database = backseat_sema::Database::from_project(loaded.into_parts().0);
//! assert!(!database.has_errors()?);
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```

mod discover;
mod error;
mod input;
mod load;
mod names;
mod operators;
mod overlay;

pub use discover::{DiscoveredModule, Discovery, discover, discover_with};
pub use error::LoadError;
pub use input::{
    Input, PROJECT_FILE_NAME, ProjectDirectory, SOURCE_DIRECTORY_NAME, SOURCE_EXTENSION,
    has_source_extension,
};
pub use load::{LoadedModule, LoadedProject, ProjectFiles, load, load_in_memory, load_with};
pub use operators::parse_single_file;
pub use overlay::Overlay;
