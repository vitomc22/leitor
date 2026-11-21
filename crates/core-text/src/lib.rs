//! Análise de texto de páginas: palavras, colunas, parágrafos, frases e hit-test.

pub mod blob;
pub mod classify;
pub mod geom;
pub mod hittest;
pub mod layout;
pub mod normalize;
pub mod sentences;
pub mod words;

pub use classify::{text_is_valid, Kind};
pub use geom::Rect;
pub use layout::{layout_page, LayoutOpts, Segment, Span};
pub use words::{build_words, RawChar, Word};
