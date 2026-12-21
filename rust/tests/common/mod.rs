#![allow(dead_code)]
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use zonesnap::model::layout::builtin_layouts;
use zonesnap::model::RectD;

pub fn wide_left() -> Vec<RectD> {
    builtin_layouts()[2].zones.clone()
}

pub fn grid_2x2() -> Vec<RectD> {
    builtin_layouts()[3].zones.clone()
}

pub fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6
}

pub fn assert_rect(expected: RectD, actual: RectD) {
    assert!(
        near(expected.x, actual.x) && near(expected.y, actual.y) && near(expected.w, actual.w) && near(expected.h, actual.h),
        "expected {expected:?} but got {actual:?}"
    );
}

pub fn assert_rects(expected: &[RectD], actual: &[RectD]) {
    assert_eq!(expected.len(), actual.len(), "expected {expected:?} but got {actual:?}");
    for (e, a) in expected.iter().zip(actual) {
        assert_rect(*e, *a);
    }
}

pub fn assert_close(expected: f64, actual: f64, tol: f64) {
    assert!((expected - actual).abs() < tol, "expected {expected} but got {actual}");
}

/// A unique temp folder, removed on drop.
pub struct TempDir(pub PathBuf);

static COUNTER: AtomicU32 = AtomicU32::new(0);

impl TempDir {
    pub fn new(name: &str) -> Self {
        let n = COUNTER.fetch_add(1, Ordering::SeqCst);
        let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let dir = std::env::temp_dir().join(format!("zonesnap-tests-{name}-{}-{n}-{nanos}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        TempDir(dir)
    }
    pub fn path(&self) -> &Path {
        &self.0
    }
    pub fn join(&self, p: &str) -> PathBuf {
        self.0.join(p)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
