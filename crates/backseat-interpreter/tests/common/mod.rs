//! Helpers shared by the test targets that evaluate hand-built BIR: distinct spans, the stack
//! entry of the entry frame, and the refusal of a host that does not support an intrinsic or
//! splicing.

use backseat_base::{SourceMap, Span, TextRange, TextSize};
use backseat_interpreter::{FrameInfo, Refusal};
use backseat_ir::Intrinsic;

/// The stack entry of the entry frame.
pub(crate) const ENTRY: FrameInfo = FrameInfo {
    function: None,
    call_span: None,
};

/// Distinct spans in one file: `span(n)` covers the bytes `n..n + 1`.
pub(crate) fn span(n: u32) -> Span {
    let mut sources = SourceMap::new();
    let file = sources.add("test.bs", "x".repeat(100)).unwrap();
    Span::new(file, TextRange::new(TextSize::new(n), TextSize::new(n + 1)))
}

/// The refusal of a host that does not support `intrinsic`: a compiler bug (decision 0015 §5).
pub(crate) fn unsupported(intrinsic: Intrinsic) -> Refusal {
    Refusal::Internal(format!(
        "{} is not supported by this host",
        intrinsic.name()
    ))
}

/// The refusal of a host that does not support splicing: a compiler bug.
pub(crate) fn unsupported_splice() -> Refusal {
    Refusal::Internal("splicing is not supported by this host".to_owned())
}
