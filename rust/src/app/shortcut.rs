//! Puts ZoneSnap in the Start menu's app list, for the current user.
use super::win::wide;
use std::ffi::c_void;
use std::path::PathBuf;
use windows_sys::core::{GUID, HRESULT, PCWSTR};
use windows_sys::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED};
use windows_sys::Win32::UI::Shell::{FOLDERID_Programs, SHGetKnownFolderPath};

const CLSID_SHELL_LINK: GUID = GUID::from_u128(0x00021401_0000_0000_C000_000000000046);
const IID_SHELL_LINK_W: GUID = GUID::from_u128(0x000214F9_0000_0000_C000_000000000046);
const IID_PERSIST_FILE: GUID = GUID::from_u128(0x0000010b_0000_0000_C000_000000000046);

// Positions in the COM method tables (IUnknown takes 0..=2).
const RELEASE: usize = 2;
const QUERY_INTERFACE: usize = 0;
const SHELL_LINK_SET_DESCRIPTION: usize = 7;
const SHELL_LINK_SET_WORKING_DIRECTORY: usize = 9;
const SHELL_LINK_SET_PATH: usize = 20;
const PERSIST_FILE_SAVE: usize = 6;

/// The function at `index` of a COM object's method table.
unsafe fn method<F: Copy>(object: *mut c_void, index: usize) -> F {
    let table = *(object as *const *const *const c_void);
    std::mem::transmute_copy(&*table.add(index))
}

unsafe fn release(object: *mut c_void) {
    if !object.is_null() {
        method::<unsafe extern "system" fn(*mut c_void) -> u32>(object, RELEASE)(object);
    }
}

unsafe fn set_text(link: *mut c_void, index: usize, text: &str) -> HRESULT {
    method::<unsafe extern "system" fn(*mut c_void, PCWSTR) -> HRESULT>(link, index)(link, wide(text).as_ptr())
}

fn programs_folder() -> Option<PathBuf> {
    unsafe {
        let mut raw: *mut u16 = std::ptr::null_mut();
        let hr = SHGetKnownFolderPath(&FOLDERID_Programs, 0, std::ptr::null_mut(), &mut raw);
        let path = (hr >= 0 && !raw.is_null()).then(|| {
            let len = (0..).take_while(|&i| *raw.add(i) != 0).count();
            PathBuf::from(String::from_utf16_lossy(std::slice::from_raw_parts(raw, len)))
        });
        CoTaskMemFree(raw as *const c_void);
        path
    }
}

/// Creates "ZoneSnap.lnk" pointing at the running program. Err carries what failed, for the log.
pub fn create() -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| format!("the program's own path is unknown: {e}"))?;
    let folder = programs_folder().ok_or("the Start menu folder was not found")?;
    let link_path = folder.join("ZoneSnap.lnk");
    let working_dir = exe.parent().map(|p| p.display().to_string()).unwrap_or_default();

    unsafe {
        let init = CoInitializeEx(std::ptr::null(), COINIT_APARTMENTTHREADED as u32);
        let (mut link, mut file): (*mut c_void, *mut c_void) = (std::ptr::null_mut(), std::ptr::null_mut());
        let result = (|| {
            let hr = CoCreateInstance(&CLSID_SHELL_LINK, std::ptr::null_mut(), CLSCTX_INPROC_SERVER, &IID_SHELL_LINK_W, &mut link);
            if hr < 0 {
                return Err(format!("creating the shell link object failed (0x{hr:08X})"));
            }
            for (index, text) in [
                (SHELL_LINK_SET_PATH, exe.display().to_string()),
                (SHELL_LINK_SET_WORKING_DIRECTORY, working_dir.clone()),
                (SHELL_LINK_SET_DESCRIPTION, "화면을 구역으로 나눠 창을 맞춥니다".to_string()),
            ] {
                let hr = set_text(link, index, &text);
                if hr < 0 {
                    return Err(format!("filling in the shortcut failed (0x{hr:08X})"));
                }
            }
            let query: unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> HRESULT = method(link, QUERY_INTERFACE);
            let hr = query(link, &IID_PERSIST_FILE, &mut file);
            if hr < 0 {
                return Err(format!("the shell link cannot be saved (0x{hr:08X})"));
            }
            let save: unsafe extern "system" fn(*mut c_void, PCWSTR, i32) -> HRESULT = method(file, PERSIST_FILE_SAVE);
            let hr = save(file, wide(&link_path.display().to_string()).as_ptr(), 1);
            if hr < 0 {
                return Err(format!("writing {} failed (0x{hr:08X})", link_path.display()));
            }
            Ok(())
        })();
        release(file);
        release(link);
        if init >= 0 {
            CoUninitialize();
        }
        result
    }
}
