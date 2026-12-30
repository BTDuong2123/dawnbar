//! Colours, palettes and rectangles: the vocabulary shared by the drawing code and the shell.
pub mod color;
pub mod geom;

pub use geom::{rect, Rect};

/// Whether to do without everything Windows does not document. The Store wants that of a program; each of these
/// places knows how to get along without.
pub const DOCUMENTED_ONLY: bool = true;
