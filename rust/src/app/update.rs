//! Updates from the project's GitHub releases: look for a newer version, download it, check it, put it in place.
//!
//! The network work happens on a short-lived thread; the outcome is handed to the main window with WM_APP_UPDATE.
use super::log;
use super::win::wide;
use crate::model::update::{is_newer, parse_release, parse_version};
use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use windows_sys::Win32::Networking::WinHttp::{
    WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest, WinHttpQueryHeaders, WinHttpReadData,
    WinHttpReceiveResponse, WinHttpSendRequest, WinHttpSetTimeouts, WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_FLAG_SECURE,
    WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_QUERY_STATUS_CODE,
};
use windows_sys::Win32::Security::Cryptography::{BCryptHash, BCRYPT_SHA256_ALG_HANDLE};
use windows_sys::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};

/// Posted to the main window when a check has finished; collect the outcome with `take_result`.
pub const WM_APP_UPDATE: u32 = WM_APP + 4;
pub const UPDATE_TIMER: usize = 2;
pub const FIRST_CHECK_MS: u32 = 30_000;
pub const CHECK_INTERVAL_MS: u32 = 6 * 60 * 60 * 1000;
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

const REPOSITORY: &str = "LuMero-0003/ZoneSnap";
const ASSET: &str = "ZoneSnap.exe";
const MAX_INFO_BYTES: usize = 1024 * 1024;
const MAX_PROGRAM_BYTES: usize = 32 * 1024 * 1024;

pub enum Outcome {
    UpToDate,
    /// The new program file is in place; it runs from the next start. Carries its version tag.
    Installed(String),
    /// What went wrong, in words for the user.
    Failed(String),
}

static BUSY: AtomicBool = AtomicBool::new(false);
static RESTART_PENDING: AtomicBool = AtomicBool::new(false);
/// Whether the user asked for the check, and how it ended.
static RESULT: Mutex<Option<(bool, Outcome)>> = Mutex::new(None);

/// True once an update has been installed that the running program is not yet.
pub fn restart_pending() -> bool {
    RESTART_PENDING.load(Ordering::Relaxed)
}

pub fn take_result() -> Option<(bool, Outcome)> {
    RESULT.lock().ok()?.take()
}

/// Starts a check on its own thread. Returns false when one is already running.
pub fn start(main: isize, manual: bool) -> bool {
    if BUSY.swap(true, Ordering::AcqRel) {
        return false;
    }
    std::thread::spawn(move || {
        let outcome = match check_and_install() {
            Ok(outcome) => outcome,
            Err((user, detail)) => {
                log::write(&format!("update failed: {detail}"));
                Outcome::Failed(user.to_string())
            }
        };
        if matches!(outcome, Outcome::Installed(_)) {
            RESTART_PENDING.store(true, Ordering::Relaxed);
        }
        match RESULT.lock() {
            Ok(mut slot) => *slot = Some((manual, outcome)),
            Err(_) => log::write("update: the result could not be handed over"),
        }
        BUSY.store(false, Ordering::Release);
        unsafe { PostMessageW(main as _, WM_APP_UPDATE, 0, 0) };
    });
    true
}

/// (message for the user, detail for the log)
type Failure = (&'static str, String);

fn check_and_install() -> Result<Outcome, Failure> {
    let current = parse_version(VERSION).ok_or(("업데이트를 확인하지 못했습니다.", format!("own version {VERSION:?} is not a version")))?;
    let info = http_get("api.github.com", &format!("/repos/{REPOSITORY}/releases/latest"), MAX_INFO_BYTES)
        .map_err(|e| ("업데이트 서버에 연결하지 못했습니다.", e))?;
    let release = parse_release(&String::from_utf8_lossy(&info), ASSET).map_err(|e| ("업데이트 정보를 읽지 못했습니다.", e))?;
    if !is_newer(release.version, current) {
        return Ok(Outcome::UpToDate);
    }

    // The tag has been checked to be "v" and digits, so it is safe inside the address.
    let program = http_get("github.com", &format!("/{REPOSITORY}/releases/download/{}/{ASSET}", release.tag), MAX_PROGRAM_BYTES)
        .map_err(|e| ("새 버전을 내려받지 못했습니다.", e))?;
    let hash = sha256(&program).ok_or(("내려받은 파일을 검사하지 못했습니다.", "SHA-256 could not be computed".to_string()))?;
    if hash != release.sha256 || !program.starts_with(b"MZ") {
        return Err(("내려받은 파일이 릴리스와 달라 설치하지 않았습니다.", format!("{} bytes of {} do not match the published SHA-256", program.len(), release.tag)));
    }
    install(&program).map_err(|e| ("새 버전을 설치하지 못했습니다. 프로그램 폴더에 쓸 수 있는지 확인해 주세요.", e))?;
    log::write(&format!("update: installed {} over {VERSION}", release.tag));
    Ok(Outcome::Installed(release.tag))
}

fn beside(exe: &Path, suffix: &str) -> PathBuf {
    let mut name = exe.file_name().unwrap_or_default().to_os_string();
    name.push(suffix);
    exe.with_file_name(name)
}

/// Puts the new program where the running one is. Windows lets a running program file be renamed, so the old one
/// is moved aside (and removed at the next start) rather than overwritten.
fn install(program: &[u8]) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| format!("own path unknown: {e}"))?;
    let (new, old) = (beside(&exe, ".new"), beside(&exe, ".old"));
    std::fs::write(&new, program).map_err(|e| format!("writing {}: {e}", new.display()))?;
    let swap = (|| {
        match std::fs::remove_file(&old) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(format!("removing {}: {e}", old.display())),
            _ => {}
        }
        std::fs::rename(&exe, &old).map_err(|e| format!("moving the running program aside: {e}"))?;
        std::fs::rename(&new, &exe).map_err(|e| match std::fs::rename(&old, &exe) {
            Ok(()) => format!("moving the new program into place: {e}"),
            Err(back) => format!("moving the new program into place: {e}; and the old one could not be put back: {back}"),
        })
    })();
    if swap.is_err() {
        if let Err(e) = std::fs::remove_file(&new) {
            if e.kind() != std::io::ErrorKind::NotFound {
                log::write(&format!("update: {} was left behind: {e}", new.display()));
            }
        }
    }
    swap
}

/// Removes the program file a previous update moved aside. Call at startup.
pub fn clean_up() {
    let Ok(exe) = std::env::current_exe() else { return };
    for leftover in [beside(&exe, ".old"), beside(&exe, ".new")] {
        match std::fs::remove_file(&leftover) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => log::write(&format!("update: could not remove {}: {e}", leftover.display())),
            _ => {}
        }
    }
}

/// Starts the program file now on disk; it waits for this process to exit. The caller then quits.
pub fn relaunch() -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    std::process::Command::new(exe).arg(AFTER_UPDATE_ARG).spawn().map(|_| ()).map_err(|e| e.to_string())
}

/// Given to the relaunched program: the previous one is still shutting down, so wait for it instead of giving up.
pub const AFTER_UPDATE_ARG: &str = "--after-update";

fn sha256(data: &[u8]) -> Option<[u8; 32]> {
    let mut out = [0u8; 32];
    let status = unsafe { BCryptHash(BCRYPT_SHA256_ALG_HANDLE, std::ptr::null(), 0, data.as_ptr(), data.len() as u32, out.as_mut_ptr(), 32) };
    (status >= 0).then_some(out)
}

struct Handle(*mut c_void);

impl Drop for Handle {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { WinHttpCloseHandle(self.0) };
        }
    }
}

fn opened(handle: *mut c_void, what: &str) -> Result<Handle, String> {
    if handle.is_null() {
        Err(format!("{what} failed (error {})", std::io::Error::last_os_error().raw_os_error().unwrap_or(0)))
    } else {
        Ok(Handle(handle))
    }
}

fn succeeded(result: i32, what: &str) -> Result<(), String> {
    if result == 0 {
        Err(format!("{what} failed (error {})", std::io::Error::last_os_error().raw_os_error().unwrap_or(0)))
    } else {
        Ok(())
    }
}

/// HTTPS GET with the system's proxy settings and certificate checks. Redirects to other HTTPS hosts are followed.
fn http_get(host: &str, path: &str, limit: usize) -> Result<Vec<u8>, String> {
    unsafe {
        let agent = wide(&format!("ZoneSnap/{VERSION}"));
        let session = opened(WinHttpOpen(agent.as_ptr(), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, std::ptr::null(), std::ptr::null(), 0), "WinHttpOpen")?;
        succeeded(WinHttpSetTimeouts(session.0, 10_000, 10_000, 15_000, 30_000), "WinHttpSetTimeouts")?;
        let connection = opened(WinHttpConnect(session.0, wide(host).as_ptr(), 443, 0), "WinHttpConnect")?;
        let request = opened(
            WinHttpOpenRequest(connection.0, wide("GET").as_ptr(), wide(path).as_ptr(), std::ptr::null(), std::ptr::null(), std::ptr::null(), WINHTTP_FLAG_SECURE),
            "WinHttpOpenRequest",
        )?;
        let headers = wide("Accept: application/vnd.github+json, application/octet-stream\r\n");
        succeeded(WinHttpSendRequest(request.0, headers.as_ptr(), u32::MAX, std::ptr::null(), 0, 0, 0), &format!("sending the request to {host}"))?;
        succeeded(WinHttpReceiveResponse(request.0, std::ptr::null_mut()), &format!("the answer from {host}"))?;

        let (mut status, mut size) = (0u32, 4u32);
        succeeded(
            WinHttpQueryHeaders(request.0, WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER, std::ptr::null(), &mut status as *mut u32 as *mut c_void, &mut size, std::ptr::null_mut()),
            "reading the status",
        )?;
        if status != 200 {
            return Err(format!("{host}{path} answered {status}"));
        }

        let mut body = Vec::new();
        let mut chunk = vec![0u8; 64 * 1024];
        loop {
            let mut read = 0u32;
            succeeded(WinHttpReadData(request.0, chunk.as_mut_ptr() as *mut c_void, chunk.len() as u32, &mut read), "reading the answer")?;
            if read == 0 {
                return Ok(body);
            }
            if body.len() + read as usize > limit {
                return Err(format!("{host}{path} sent more than {limit} bytes"));
            }
            body.extend_from_slice(&chunk[..read as usize]);
        }
    }
}
