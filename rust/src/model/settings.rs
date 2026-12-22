use super::app_memory::AppPlacement;
use super::geometry::PixelRect;
use super::layout::{builtin_layouts, Layout};
use serde::{Deserialize, Deserializer, Serialize};
use std::collections::BTreeMap;

/// `id` is the display device name, e.g. `\\.\DISPLAY1`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MonitorInfo {
    pub id: String,
    pub bounds: PixelRect,
    pub work_area: PixelRect,
}

/// Identifies a set of connected monitors with their resolution and position.
pub fn monitor_config_key(monitors: &[MonitorInfo]) -> String {
    let mut sorted: Vec<&MonitorInfo> = monitors.iter().collect();
    sorted.sort_by(|a, b| a.id.cmp(&b.id));
    sorted
        .iter()
        .map(|m| format!("{}:{}x{}@{},{}", m.id, m.bounds.w, m.bounds.h, m.bounds.x, m.bounds.y))
        .collect::<Vec<_>>()
        .join("|")
}

/// A JSON null is read as the type's default instead of being an error.
pub fn null_as_default<'de, D, T>(d: D) -> Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: Default + Deserialize<'de>,
{
    Ok(Option::<T>::deserialize(d)?.unwrap_or_default())
}

/// Null entries in the layout list are dropped.
fn layouts_without_nulls<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<Layout>, D::Error> {
    Ok(Option::<Vec<Option<Layout>>>::deserialize(d)?.unwrap_or_default().into_iter().flatten().collect())
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct HotkeySettings {
    pub editor: String,
    pub picker: String,
    pub zone_number_modifiers: String,
    pub override_win_arrows: bool,
    /// Held while dragging to snap into zones: Alt, Ctrl, Shift or Win. "None" snaps on every drag.
    pub snap_key: String,
}

impl Default for HotkeySettings {
    fn default() -> Self {
        Self {
            editor: "Ctrl+Alt+E".into(),
            picker: "Ctrl+Alt+L".into(),
            zone_number_modifiers: "Ctrl+Alt".into(),
            override_win_arrows: true,
            snap_key: "Alt".into(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct Settings {
    pub version: i32,
    #[serde(deserialize_with = "layouts_without_nulls")]
    pub layouts: Vec<Layout>,
    /// Monitor configuration key → monitor id → layout id.
    #[serde(deserialize_with = "null_as_default")]
    pub assignments: BTreeMap<String, BTreeMap<String, String>>,
    #[serde(deserialize_with = "null_as_default")]
    pub hotkeys: HotkeySettings,
    pub paused: bool,
    /// Set once the Start menu shortcut has been made, so deleting it by hand is respected.
    pub start_menu_shortcut_created: bool,
    /// Look for a newer release now and then, and install it.
    pub auto_update: bool,
    /// Put an app's window back into the zone it was last snapped into when it opens.
    pub restore_apps: bool,
    /// Monitor configuration key → app key → where it was.
    #[serde(deserialize_with = "null_as_default")]
    pub app_zones: BTreeMap<String, BTreeMap<String, AppPlacement>>,
}

impl Default for Settings {
    /// An empty shell for deserialisation; use `create_default` for a usable one.
    fn default() -> Self {
        Self {
            version: 1,
            layouts: Vec::new(),
            assignments: BTreeMap::new(),
            hotkeys: HotkeySettings::default(),
            paused: false,
            start_menu_shortcut_created: false,
            auto_update: true,
            restore_apps: true,
            app_zones: BTreeMap::new(),
        }
    }
}

impl Settings {
    pub fn create_default() -> Self {
        Self { layouts: builtin_layouts(), ..Self::default() }
    }

    /// The layout assigned to a monitor; the first layout when nothing is assigned or the assigned one no longer exists.
    pub fn layout_for(&self, config_key: &str, monitor_id: &str) -> &Layout {
        self.assignments
            .get(config_key)
            .and_then(|per_monitor| per_monitor.get(monitor_id))
            .and_then(|id| self.layouts.iter().find(|l| &l.id == id))
            .unwrap_or(&self.layouts[0])
    }

    pub fn app_placement(&self, config_key: &str, app: &str) -> Option<&AppPlacement> {
        self.app_zones.get(config_key)?.get(app)
    }

    /// Returns whether anything changed.
    pub fn remember_app(&mut self, config_key: &str, app: &str, placement: AppPlacement) -> bool {
        if self.app_placement(config_key, app) == Some(&placement) {
            return false;
        }
        self.app_zones.entry(config_key.into()).or_default().insert(app.into(), placement);
        true
    }

    /// Returns whether there was anything to forget.
    pub fn forget_app(&mut self, config_key: &str, app: &str) -> bool {
        self.app_zones.get_mut(config_key).is_some_and(|apps| apps.remove(app).is_some())
    }

    pub fn assign(&mut self, config_key: &str, monitor_id: &str, layout_id: &str) {
        self.assignments.entry(config_key.into()).or_default().insert(monitor_id.into(), layout_id.into());
    }
}
