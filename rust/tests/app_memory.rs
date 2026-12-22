use std::fs;
use zonesnap::model::app_memory::{app_key, resolve, AppPlacement};
use zonesnap::model::{store, RectD, Settings};

fn placement(zone: RectD) -> AppPlacement {
    AppPlacement { monitor: r"\\.\DISPLAY1".into(), zone, original_size: Some((900, 700)) }
}

fn thirds() -> Vec<RectD> {
    vec![RectD::new(0.0, 0.0, 0.25, 1.0), RectD::new(0.25, 0.0, 0.5, 1.0), RectD::new(0.75, 0.0, 0.25, 1.0)]
}

#[test]
fn an_app_keeps_its_key_when_its_version_folder_changes() {
    let a = app_key(r"C:\Users\x\AppData\Local\Discord\app-1.0.9001\Discord.exe");
    let b = app_key(r"C:\users\x\AppData\Local\Discord\app-1.0.9200\Discord.exe");
    assert_eq!(a, b);
    assert_eq!(
        app_key(r"C:\Program Files\WindowsApps\App_1.2.3.0_x64__abc\app.exe"),
        app_key(r"C:\Program Files\WindowsApps\App_1.10.0.0_x64__abc\app.exe")
    );
}

#[test]
fn different_apps_have_different_keys() {
    assert_ne!(app_key(r"C:\1. Proj\a\app.exe"), app_key(r"C:\2. Proj\a\app.exe"));
    assert_ne!(app_key(r"C:\Tools\v2\app.exe"), app_key(r"C:\Tools\v3\app.exe"));
}

#[test]
fn a_zone_that_still_exists_is_used_as_it_was() {
    assert_eq!(resolve(&thirds(), thirds()[1]), Some(thirds()[1]));
}

#[test]
fn a_span_of_zones_that_still_exist_is_kept() {
    let span = RectD::new(0.25, 0.0, 0.75, 1.0);
    let r = resolve(&thirds(), span).unwrap();
    assert!((r.x - 0.25).abs() < 1e-9 && (r.w - 0.75).abs() < 1e-9);
}

#[test]
fn after_the_layout_changed_the_nearest_zone_is_used() {
    let halves = [RectD::new(0.0, 0.0, 0.5, 1.0), RectD::new(0.5, 0.0, 0.5, 1.0)];
    assert_eq!(resolve(&halves, thirds()[2]), Some(halves[1]));
    assert_eq!(resolve(&[], thirds()[2]), None);
}

#[test]
fn placements_are_kept_per_monitor_arrangement() {
    let mut s = Settings::create_default();
    assert!(s.remember_app("home", "app", placement(thirds()[0])));
    assert!(!s.remember_app("home", "app", placement(thirds()[0])), "nothing changed, nothing to save");
    assert!(s.app_placement("home", "app").is_some());
    assert!(s.app_placement("office", "app").is_none());
    assert!(s.forget_app("home", "app"));
    assert!(!s.forget_app("home", "app"));
    assert!(s.app_placement("home", "app").is_none());
}

#[test]
fn placements_survive_saving_and_bad_ones_are_dropped_on_load() {
    let dir = std::env::temp_dir().join(format!("zonesnap-appmem-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("settings.json");
    let mut s = Settings::create_default();
    s.remember_app("home", "good", placement(thirds()[0]));
    s.remember_app("home", "bad", placement(RectD::new(0.5, 0.0, 5.0, 1.0)));
    store::save(&path, &s).unwrap();
    let loaded = store::load(&path, "x").settings;
    assert_eq!(loaded.app_placement("home", "good"), Some(&placement(thirds()[0])));
    assert!(loaded.app_placement("home", "bad").is_none());

    // A file from before this feature: on by default, nothing remembered.
    fs::write(&path, r#"{"Version":1,"Layouts":[{"Id":"a","Name":"a","Zones":[{"X":0,"Y":0,"W":1,"H":1}]}]}"#).unwrap();
    let old = store::load(&path, "x").settings;
    assert!(old.restore_apps && old.app_zones.is_empty());
    fs::remove_dir_all(&dir).unwrap();
}
