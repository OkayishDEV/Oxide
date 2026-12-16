pub mod buffer;
pub mod find;
pub mod folding;
pub mod symbols;
pub mod syntax;

pub use buffer::{CursorPos, Selection, TextBuffer};
pub use find::{FindOptions, FindReplaceState, SearchMatch};
pub use folding::{FoldManager, FoldRange};
pub use symbols::{DocumentSymbolEntry, SymbolKind, extract_document_symbols};
pub use syntax::{HighlightScope, HighlightSpan, SyntaxEngine};
