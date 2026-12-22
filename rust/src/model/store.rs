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
    /// False when an unusable file is still in place: saving now would destroy what is left of it.
    pub safe_to_save: bool,
}

/// Loads settings. A missing file gives defaults; an unreadable one is kept as "*.bad-<stamp>" and defaults are
/// returned with a warning. `stamp` is the current local time as yyyyMMddHHmmss.
pub fn load(path: &Path, stamp: &str) -> LoadResult {
    let text = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return LoadResult { settings: Settings::create_default(), warning: None, safe_to_save: true },
        Err(e) => {
            // Unreadable but present: do not move it, just run on defaults for this session.
            let warning = format!("설정 파일을 읽을 수 없습니다: {e}. 기본 설정으로 시작합니다.");
            return LoadResult { settings: Settings::create_default(), warning: Some(warning), safe_to_save: false };
        }
    };

    // A UTF-8 byte order mark is tolerated.
    let body = text.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(&text);
    let problem = match serde_json::from_slice::<Option<Settings>>(body) {
        Ok(Some(mut s)) => {
            normalize(&mut s);
            if !s.layouts.is_empty() {
                return LoadResult { settings: s, warning: None, safe_to_save: true };
            }
            "설정 파일에 사용할 수 있는 레이아웃이 없습니다".to_string()
        }
        Ok(None) => "설정 파일이 비어 있습니다".to_string(),
        Err(e) => format!("설정 파일을 읽을 수 없습니다: {e}"),
    };

    let mut backup = path.as_os_str().to_owned();
    backup.push(format!(".bad-{stamp}"));
    let backup = PathBuf::from(backup);
    let (kept, safe_to_save) = match fs::rename(path, &backup) {
        Ok(()) => (format!(" 이전 파일: {}", backup.file_name().unwrap_or_default().to_string_lossy()), true),
        Err(e) => (format!(" 이전 파일을 옮기지 못해 이번 실행에서는 설정을 저장하지 않습니다: {e}"), false),
    };
    LoadResult { settings: Settings::create_default(), warning: Some(format!("{problem}. 기본 설정으로 시작합니다.{kept}")), safe_to_save }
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
    for apps in s.app_zones.values_mut() {
        apps.retain(|_, p| is_valid(&p.zone) && p.original_size.map_or(true, |(w, h)| w > 0 && h > 0));
    }
    s.app_zones.retain(|_, apps| !apps.is_empty());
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
