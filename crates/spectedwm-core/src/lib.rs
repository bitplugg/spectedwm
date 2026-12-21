//! Ядро логики spectedwm: окна, workspace, тайлинг-дерево со сплитами.

pub mod layout;
pub mod window;
pub mod workspace;

pub use layout::{Dir, Split, SplitTree};
pub use window::{Rect, Window, WindowId};
pub use workspace::{Workspace, WmState};
