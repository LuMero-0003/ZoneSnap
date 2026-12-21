mod common;
use common::*;
use std::fs;
use zonesnap::model::layout::builtin_layouts;
use zonesnap::model::settings::{monitor_config_key, MonitorInfo, Settings};
use zonesnap::model::store;
use zonesnap::model::{PixelRect, RectD};

const STAMP: &str = "20260101000000";

fn mon_a() -> MonitorInfo {
    MonitorInfo { id: r"\\.\DISPLAY1".into(), bounds: PixelRect::new(0, 0, 1920, 1080), work_area: PixelRect::new(0, 0, 1920, 1040) }
}
fn mon_b() -> MonitorInfo {
    MonitorInfo { id: r"\\.\DISPLAY2".into(), bounds: PixelRect::new(-1920, 0, 1920, 1080), work_area: PixelRect::new(-1920, 0, 1920, 1040) }
}

#[test]
fn load_missing_returns_defaults_without_warning() {
    let d = TempDir::new("load_missing");
    let r = store::load(&d.join("none.json"), STAMP);
    assert!(r.warning.is_none());
    assert_eq!(4, r.settings.layouts.len());
}

#[test]
fn save_then_load_roundtrips() {
    let d = TempDir::new("roundtrip");
    let p = d.join("settings.json");
    let mut s = Settings::create_default();
    s.assign("cfg", &mon_a().id, "builtin-2x2");
    s.hotkeys.editor = "Ctrl+Shift+Z".into();
    s.paused = true;
    store::save(&p, &s).unwrap();
    let r = store::load(&p, STAMP);
    assert!(r.warning.is_none(), "{:?}", r.warning);
    assert_eq!("builtin-2x2", r.settings.layout_for("cfg", &mon_a().id).id);
    assert_eq!("Ctrl+Shift+Z", r.settings.hotkeys.editor);
    assert!(r.settings.paused);
    assert_eq!(4, r.settings.layouts[3].zones.len());
    assert_rect(RectD::new(0.6, 0.5, 0.4, 0.5), r.settings.layouts[2].zones[2]);
}

#[test]
fn save_creates_missing_directory() {
    let d = TempDir::new("save_mkdir");
    let nested = d.path().join("a").join("b").join("settings.json");
    store::save(&nested, &Settings::create_default()).unwrap();
    assert!(nested.exists());
}

#[test]
fn load_corrupt_backs_up_and_warns() {
    let d = TempDir::new("corrupt");
    let p = d.join("settings.json");
    fs::write(&p, "{ not json").unwrap();
    let r = store::load(&p, STAMP);
    assert!(r.warning.is_some());
    assert_eq!(4, r.settings.layouts.len());
    let bad = fs::read_dir(d.path()).unwrap().filter(|e| e.as_ref().unwrap().file_name().to_string_lossy().contains(".bad-")).count();
    assert_eq!(1, bad);
    assert!(!p.exists());
}

#[test]
fn load_drops_invalid_zones_and_empty_layouts() {
    let d = TempDir::new("drops_invalid");
    let p = d.join("settings.json");
    fs::write(
        &p,
        r#"
        {"Version":1,"Layouts":[
          {"Id":"a","Name":"a","Zones":[{"X":0,"Y":0,"W":0.01,"H":1},{"X":0.5,"Y":0,"W":0.9,"H":1}]},
          {"Id":"b","Name":"b","Zones":[{"X":0,"Y":0,"W":0.5,"H":1},{"X":0.5,"Y":0,"W":0.5,"H":1}]}]}
        "#,
    )
    .unwrap();
    let r = store::load(&p, STAMP);
    assert!(r.warning.is_none(), "{:?}", r.warning);
    assert_eq!(1, r.settings.layouts.len());
    assert_eq!("b", r.settings.layouts[0].id);
    assert_eq!("Ctrl+Alt+E", r.settings.hotkeys.editor);
}

#[test]
fn load_with_no_usable_layouts_backs_up_and_warns() {
    let d = TempDir::new("no_usable");
    let p = d.join("settings.json");
    fs::write(&p, r#"{"Version":1,"Layouts":[]}"#).unwrap();
    let r = store::load(&p, STAMP);
    assert!(r.warning.is_some());
    assert_eq!(4, r.settings.layouts.len());
}

#[test]
fn load_null_sections_get_defaults() {
    let d = TempDir::new("null_sections");
    let p = d.join("settings.json");
    fs::write(&p, r#"{"Layouts":[{"Id":"b","Name":"b","Zones":[{"X":0,"Y":0,"W":1,"H":1}]}],"Hotkeys":null,"Assignments":null}"#).unwrap();
    let s = store::load(&p, STAMP).settings;
    // Hotkeys is not optional in Rust: null must yield the default hotkeys.
    assert_eq!("Ctrl+Alt+E", s.hotkeys.editor);
    assert_eq!("b", s.layout_for("x", "y").id);
}

#[test]
fn snapping_needs_alt_by_default_and_the_shortcut_is_not_yet_made() {
    let s = Settings::create_default();
    assert_eq!("Alt", s.hotkeys.snap_key);
    assert!(!s.start_menu_shortcut_created);
}

#[test]
fn a_file_from_before_the_snap_key_existed_loads_with_alt() {
    let d = TempDir::new("old_snapkey");
    let p = d.join("settings.json");
    fs::write(&p, r#"{"Layouts":[{"Id":"b","Name":"b","Zones":[{"X":0,"Y":0,"W":1,"H":1}]}],"Hotkeys":{"BypassKey":"Ctrl"}}"#).unwrap();
    assert_eq!("Alt", store::load(&p, STAMP).settings.hotkeys.snap_key);
}

#[test]
fn layout_for_unknown_falls_back_to_first() {
    assert_eq!("builtin-2col", Settings::create_default().layout_for("x", "y").id);
}

#[test]
fn layout_for_deleted_layout_falls_back_to_first() {
    let mut s = Settings::create_default();
    s.assign("cfg", &mon_a().id, "gone");
    assert_eq!("builtin-2col", s.layout_for("cfg", &mon_a().id).id);
}

#[test]
fn create_default_layouts_are_independent_copies() {
    let mut s = Settings::create_default();
    s.layouts[0].zones.clear();
    assert_eq!(2, Settings::create_default().layouts[0].zones.len());
    assert_eq!(2, builtin_layouts()[0].zones.len());
}

#[test]
fn monitor_config_key_is_order_independent() {
    assert_eq!(monitor_config_key(&[mon_a(), mon_b()]), monitor_config_key(&[mon_b(), mon_a()]));
}

#[test]
fn monitor_config_key_changes_with_resolution() {
    let mut a2 = mon_a();
    a2.bounds = PixelRect::new(0, 0, 2560, 1440);
    assert_ne!(monitor_config_key(&[mon_a()]), monitor_config_key(&[a2]));
}

#[test]
fn monitor_config_key_changes_with_monitor_count() {
    assert_ne!(monitor_config_key(&[mon_a()]), monitor_config_key(&[mon_a(), mon_b()]));
}
