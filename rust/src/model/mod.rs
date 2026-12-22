//! Pure logic: zone geometry, layout editing, settings. No Windows calls, fully unit tested.
pub mod app_memory;
pub mod geometry;
pub mod layout;
pub mod layout_ops;
pub mod settings;
pub mod store;
pub mod update;
pub mod zone_query;

pub use geometry::{Direction, Orientation, PixelRect, RectD};
pub use layout::Layout;
pub use settings::{HotkeySettings, MonitorInfo, Settings};
