//! "Run at Windows startup", through the current user's Run key.
use super::win::{from_wide, wide};
use windows_sys::Win32::System::Registry::{RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW, HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_DWORD, RRF_RT_REG_SZ};

const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const VALUE: &str = "ZoneSnap";

fn command() -> Option<String> {
    Some(format!("\"{}\"", std::env::current_exe().ok()?.display()))
}

/// True when the Run entry exists and points at this very executable.
pub fn is_enabled() -> bool {
    let mut buf = [0u16; 1024];
    let mut size = std::mem::size_of_val(&buf) as u32;
    let status = unsafe {
        RegGetValueW(HKEY_CURRENT_USER, wide(RUN_KEY).as_ptr(), wide(VALUE).as_ptr(), RRF_RT_REG_SZ, std::ptr::null_mut(), buf.as_mut_ptr() as *mut _, &mut size)
    };
    status == 0 && command().is_some_and(|c| c.eq_ignore_ascii_case(&from_wide(&buf)))
}

/// Returns the Windows error code on failure.
pub fn set(enabled: bool) -> Result<(), u32> {
    let (key, value) = (wide(RUN_KEY), wide(VALUE));
    let status = if enabled {
        let text = wide(&command().ok_or(2u32)?);
        unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), value.as_ptr(), REG_SZ, text.as_ptr() as *const _, (text.len() * 2) as u32) }
    } else {
        match unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), value.as_ptr()) } {
            2 => 0, // not there to begin with
            other => other,
        }
    };
    if status == 0 { Ok(()) } else { Err(status) }
}

/// A DWORD under the current user's Personalize key; `fallback` when it is missing.
pub fn personalize_dword(name: &str, fallback: u32) -> u32 {
    let mut value = 0u32;
    let mut size = 4u32;
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            wide(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize").as_ptr(),
            wide(name).as_ptr(),
            RRF_RT_REG_DWORD,
            std::ptr::null_mut(),
            &mut value as *mut u32 as *mut _,
            &mut size,
        )
    };
    if status == 0 { value } else { fallback }
}
