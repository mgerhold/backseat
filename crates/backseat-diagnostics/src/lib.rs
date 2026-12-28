//! Structured diagnostic model shared by all Backseat compiler layers and
//! tools.
//!
//! # Independence from rendering
//!
//! A [`Diagnostic`] is plain data. It records *what* is reported and *where*,
//! not *how* it is presented: it contains no colors, layout, terminal escape
//! sequences, rendered source excerpts or line/column positions. Locations
//! are [`Span`](backseat_base::Span)s, i.e. UTF-8 byte ranges in files of a
//! [`SourceMap`](backseat_base::SourceMap). Every presentation (the terminal
//! renderer, and later the language server's conversion to LSP diagnostics)
//! reads the same data through the public accessors and converts spans to its
//! own conventions. Tests can therefore inspect every part of a diagnostic
//! without rendering it.
//!
//! # Model
//!
//! A [`Diagnostic`] consists of:
//!
//! - a [`Severity`] ([`Error`](Severity::Error), [`Warning`](Severity::Warning)
//!   or [`Note`](Severity::Note)),
//! - a message,
//! - an optional stable [`DiagnosticCode`], an opaque string without an
//!   assigned catalog or numbering scheme yet,
//! - an optional [`PrimaryLabel`]: the main location, with an optional
//!   message. It is optional so that problems without a source location
//!   (e.g. environment errors) are representable,
//! - zero or more [`SecondaryLabel`]s: additional related locations, each
//!   with a message, possibly in other files than the primary label,
//! - zero or more notes and help messages,
//! - zero or more [`Suggestion`]s (decision 0028-ide-semantic-services,
//!   §10): structured fixes, each a message and one or more [`Edit`]s. An
//!   edit is a span, empty for an insertion, and the text that replaces it,
//!   in the files of the diagnostic's source map. Sema creates them where it
//!   creates a help, such as the import help of `E0005` and `E0006` (an
//!   unknown name or type that another module exports); the language server
//!   offers them as quick fixes.
//!
//! Diagnostics are built with severity constructors and chained `with_*`
//! methods. A [`Diagnostics`] collection accumulates them in emission order
//! and reports whether an error was emitted and how many diagnostics of each
//! severity it holds.
//!
//! The model does not validate spans against a source map; a renderer must
//! handle unknown files and invalid ranges gracefully.
//!
//! # Terminal rendering
//!
//! A [`Renderer`] writes diagnostics as text with annotated source excerpts
//! (file name, line numbers, underlined ranges and label messages) to any
//! [`std::io::Write`]. Color is an explicit [`ColorMode`], never detected
//! from the environment. The renderer is implemented with
//! [Ariadne](https://crates.io/crates/ariadne), which is an implementation
//! detail: no Ariadne type is part of this crate's API, and the diagnostic
//! model does not depend on it. The renderer shows the help messages but
//! not the suggestions, so a suggestion never changes the terminal output.
//!
//! # Extensibility
//!
//! All structs keep their fields private and all enums are
//! `#[non_exhaustive]`, so later additions (e.g. provenance of generated
//! code or related information) can be added
//! without breaking existing construction and inspection code.
//!
//! # Example
//!
//! ```
//! use backseat_base::{SourceMap, Span, TextRange, TextSize};
//! use backseat_diagnostics::{Diagnostic, Diagnostics, Severity};
//!
//! let mut sources = SourceMap::new();
//! let file = sources.add("main.bs", "function main() ~> I32 {\n    missing()\n}\n")?;
//! let call = Span::new(file, TextRange::new(TextSize::new(29), TextSize::new(36)));
//!
//! let mut diagnostics = Diagnostics::new();
//! diagnostics.push(
//!     Diagnostic::error("cannot find function `missing`")
//!         .with_code("unresolved-name")
//!         .with_primary_label_message(call, "not found in this scope")
//!         .with_help("check the spelling of the function name"),
//! );
//!
//! assert!(diagnostics.has_errors());
//! assert_eq!(diagnostics.count(Severity::Error), 1);
//!
//! let diagnostic = &diagnostics.as_slice()[0];
//! assert_eq!(diagnostic.severity().as_str(), "error");
//! assert_eq!(diagnostic.code().map(|code| code.as_str()), Some("unresolved-name"));
//! assert_eq!(sources.resolve(diagnostic.primary_label().unwrap().span())?, "missing");
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```

mod collection;
mod diagnostic;
mod render;
mod suggestion;

pub use collection::Diagnostics;
pub use diagnostic::{Diagnostic, DiagnosticCode, PrimaryLabel, SecondaryLabel, Severity};
pub use render::{ColorMode, Renderer};
pub use suggestion::{Edit, Suggestion};
