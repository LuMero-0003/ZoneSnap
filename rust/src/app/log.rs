//! Appends dated lines to %APPDATA%\ZoneSnap\zonesnap.log.
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use windows_sys::Win32::System::SystemInformation::GetLocalTime;

/// %APPDATA%\ZoneSnap, where the settings and the log live.
pub fn data_dir() -> PathBuf {
    let base = std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    base.join("ZoneSnap")
}

/// Local time as (yyyyMMddHHmmss, "yyyy-MM-dd HH:mm:ss.fff").
pub fn now() -> (String, String) {
    let mut t = unsafe { std::mem::zeroed() };
    unsafe { GetLocalTime(&mut t) };
    (
        format!("{:04}{:02}{:02}{:02}{:02}{:02}", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond),
        format!(
            "{:04}-{:02}-{:02} {:02}:{:02}:{:02}.{:03}",
            t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond, t.wMilliseconds
        ),
    )
}

/// Writes one line. A log that cannot be written is not worth failing over, so the error ends here:
/// there is nowhere else to report it.
pub fn write(message: &str) {
    let dir = data_dir();
    let line = format!("{} {}\r\n", now().1, message);
    let result = fs::create_dir_all(&dir)
        .and_then(|_| OpenOptions::new().create(true).append(true).open(dir.join("zonesnap.log")))
        .and_then(|mut f| f.write_all(line.as_bytes()));
    if result.is_err() {
        eprint!("{line}");
    }
}
