//! The program's windows: the zone editor, the layout picker and the settings.
//!
//! Each window is created when it is opened and destroyed when it is closed, and keeps its state in a
//! thread-local of its own. As with the program state, nothing that sends window messages may be called
//! while such a state is borrowed.
pub mod editor;
pub mod input;
pub mod picker;
pub mod settings;
pub mod theme;
