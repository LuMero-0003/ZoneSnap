use super::geometry::RectD;
use super::layout_ops::MIN_SIZE;
use super::settings::Settings;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

pub struct LoadResult {
    pub settings: Settings,
    /// Set when the file could not be used and defaults were returned instead.
    pub warning: Option<String>,
}

/// Loads settings. A missing file gives defaults; an unreadable one is kept as "*.bad-<stamp>" and defaults are
/// returned with a warning. `stamp` is the current local time as yyyyMMddHHmmss.
pub fn load(path: &Path, stamp: &str) -> LoadResult {
    let text = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return LoadResult { settings: Settings::create_default(), warning: None },
        Err(e) => {
            // Unreadable but present: do not move it, just run on defaults for this session.
            let warning = format!("설정 파일을 읽을 수 없습니다: {e}. 기본 설정으로 시작합니다.");
            return LoadResult { settings: Settings::create_default(), warning: Some(warning) };
        }
    };

    // A UTF-8 byte order mark is tolerated.
    let body = text.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(&text);
    let problem = match serde_json::from_slice::<Option<Settings>>(body) {
        Ok(Some(mut s)) => {
            normalize(&mut s);
            if !s.layouts.is_empty() {
                return LoadResult { settings: s, warning: None };
            }
            "설정 파일에 사용할 수 있는 레이아웃이 없습니다".to_string()
        }
        Ok(None) => "설정 파일이 비어 있습니다".to_string(),
        Err(e) => format!("설정 파일을 읽을 수 없습니다: {e}"),
    };

    let mut backup = path.as_os_str().to_owned();
    backup.push(format!(".bad-{stamp}"));
    let backup = PathBuf::from(backup);
    let kept = match fs::rename(path, &backup) {
        Ok(()) => format!(" 이전 파일: {}", backup.file_name().unwrap_or_default().to_string_lossy()),
        Err(e) => format!(" 이전 파일을 보존하지 못했습니다: {e}"),
    };
    LoadResult { settings: Settings::create_default(), warning: Some(format!("{problem}. 기본 설정으로 시작합니다.{kept}")) }
}

/// Writes atomically: a temp file in the same folder, then a replace.
pub fn save(path: &Path, s: &Settings) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".tmp");
    let tmp = PathBuf::from(tmp);
    let json = serde_json::to_string_pretty(s).map_err(io::Error::other)?;
    fs::write(&tmp, json)?;
    fs::rename(&tmp, path)
}

fn normalize(s: &mut Settings) {
    for l in &mut s.layouts {
        l.zones.retain(is_valid);
    }
    s.layouts.retain(|l| !l.zones.is_empty() && !l.id.is_empty());
}

fn is_valid(z: &RectD) -> bool {
    const EPS: f64 = 1e-6;
    [z.x, z.y, z.w, z.h].iter().all(|v| v.is_finite())
        && z.w >= MIN_SIZE - EPS
        && z.h >= MIN_SIZE - EPS
        && z.x >= -EPS
        && z.y >= -EPS
        && z.right() <= 1.0 + EPS
        && z.bottom() <= 1.0 + EPS
}
