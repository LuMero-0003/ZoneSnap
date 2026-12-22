//! "Run at Windows startup".
//!
//! The current user's Run entry decides whether ZoneSnap starts with Windows; it is also what Task Manager shows.
//! Windows works through those entries one after another and late, so a scheduled task starts ZoneSnap right at
//! logon, ahead of the other programs. The task's copy checks the Run entry and quits when it is off; when the
//! task cannot be used, the Run entry still starts ZoneSnap in its turn.
use super::log;
use super::win::{from_wide, wide};
use windows_sys::Win32::System::Registry::{RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW, HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_BINARY, RRF_RT_REG_DWORD, RRF_RT_REG_SZ};

const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const APPROVED_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";
const VALUE: &str = "ZoneSnap";

/// Given by the Run entry.
pub const STARTUP_ARG: &str = "--startup";
/// Given by the logon task.
pub const LOGON_ARG: &str = "--logon";

/// The Run entry up to 0.2, without an argument.
fn old_command() -> Option<String> {
    Some(format!("\"{}\"", std::env::current_exe().ok()?.display()))
}

fn command() -> Option<String> {
    Some(format!("{} {STARTUP_ARG}", old_command()?))
}

/// Whether the entry has been switched off in Task Manager or Windows' settings (an odd first byte).
fn switched_off() -> bool {
    let mut data = [0u8; 64];
    let mut size = data.len() as u32;
    let status = unsafe {
        RegGetValueW(HKEY_CURRENT_USER, wide(APPROVED_KEY).as_ptr(), wide(VALUE).as_ptr(), RRF_RT_REG_BINARY, std::ptr::null_mut(), data.as_mut_ptr() as *mut _, &mut size)
    };
    status == 0 && size > 0 && data[0] & 1 == 1
}

fn xml_escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

fn schtasks(args: &[&str]) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let system = std::env::var("SystemRoot").map_err(|e| e.to_string())?;
    let out = std::process::Command::new(format!(r"{system}\System32\schtasks.exe"))
        .args(args)
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| e.to_string())?;
    if out.status.success() { Ok(()) } else { Err(format!("schtasks {} answered {}", args[0], out.status)) }
}

/// Task names are shared by all users of the PC.
fn task_name() -> Result<String, String> {
    Ok(format!("ZoneSnap logon ({})", std::env::var("USERNAME").map_err(|e| e.to_string())?))
}

fn create_task() -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let user = format!(r"{}\{}", std::env::var("USERDOMAIN").map_err(|e| e.to_string())?, std::env::var("USERNAME").map_err(|e| e.to_string())?);
    let user = xml_escape(&user);
    // Priority 3 is "above normal" (a task's default, 7, is below normal). By default a task would also not
    // start on battery power and be stopped after three days.
    let xml = format!(
        r#"<?xml version="1.0" encoding="UTF-16"?>
<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
  <RegistrationInfo><Description>Starts ZoneSnap at logon, before other startup programs.</Description></RegistrationInfo>
  <Triggers><LogonTrigger><Enabled>true</Enabled><UserId>{user}</UserId></LogonTrigger></Triggers>
  <Principals><Principal id="Author"><UserId>{user}</UserId><LogonType>InteractiveToken</LogonType><RunLevel>LeastPrivilege</RunLevel></Principal></Principals>
  <Settings>
    <MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy>
    <DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>
    <StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>
    <ExecutionTimeLimit>PT0S</ExecutionTimeLimit>
    <Priority>3</Priority>
  </Settings>
  <Actions Context="Author"><Exec><Command>{}</Command><Arguments>{LOGON_ARG}</Arguments></Exec></Actions>
</Task>"#,
        xml_escape(&exe.display().to_string())
    );
    let file = std::env::temp_dir().join(format!("zonesnap-task-{}.xml", std::process::id()));
    let bytes: Vec<u8> = std::iter::once(0xFEFFu16).chain(xml.encode_utf16()).flat_map(u16::to_le_bytes).collect();
    std::fs::write(&file, bytes).map_err(|e| format!("writing {}: {e}", file.display()))?;
    let result = schtasks(&["/create", "/f", "/tn", &task_name()?, "/xml", &file.display().to_string()]);
    if let Err(e) = std::fs::remove_file(&file) {
        log::write(&format!("could not remove {}: {e}", file.display()));
    }
    result
}

/// When starting with Windows is on, brings an entry made by an older version up to date. Runs on its own thread.
pub fn bring_up_to_date() {
    if !is_enabled() {
        return;
    }
    std::thread::spawn(|| {
        if entry() != command() {
            if let Err(code) = write_entry() {
                log::write(&format!("updating the startup entry failed (error {code})"));
            }
        }
        let missing = task_name().and_then(|name| schtasks(&["/query", "/tn", &name])).is_err();
        if missing {
            if let Err(e) = create_task() {
                log::write(&format!("the logon task could not be created; ZoneSnap starts with the other programs: {e}"));
            }
        }
    });
}

fn entry() -> Option<String> {
    let mut buf = [0u16; 1024];
    let mut size = std::mem::size_of_val(&buf) as u32;
    let status = unsafe {
        RegGetValueW(HKEY_CURRENT_USER, wide(RUN_KEY).as_ptr(), wide(VALUE).as_ptr(), RRF_RT_REG_SZ, std::ptr::null_mut(), buf.as_mut_ptr() as *mut _, &mut size)
    };
    (status == 0).then(|| from_wide(&buf))
}

/// True when the Run entry exists, points at this very executable and has not been switched off.
pub fn is_enabled() -> bool {
    let Some(entry) = entry() else { return false };
    [command(), old_command()].into_iter().flatten().any(|c| c.eq_ignore_ascii_case(&entry)) && !switched_off()
}

fn write_entry() -> Result<(), u32> {
    let text = wide(&command().ok_or(2u32)?);
    let status = unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, wide(RUN_KEY).as_ptr(), wide(VALUE).as_ptr(), REG_SZ, text.as_ptr() as *const _, (text.len() * 2) as u32) };
    if status == 0 { Ok(()) } else { Err(status) }
}

fn delete_value(key: &str) -> Result<(), u32> {
    match unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, wide(key).as_ptr(), wide(VALUE).as_ptr()) } {
        0 | 2 => Ok(()), // 2: not there to begin with
        code => Err(code),
    }
}

/// Returns the Windows error code on failure.
pub fn set(enabled: bool) -> Result<(), u32> {
    if enabled == is_enabled() {
        return Ok(());
    }
    if enabled {
        write_entry()?;
        delete_value(APPROVED_KEY)?;
        if let Err(e) = create_task() {
            log::write(&format!("the logon task could not be created; ZoneSnap starts with the other programs: {e}"));
        }
    } else {
        delete_value(RUN_KEY)?;
        // A task that is left behind does no harm: its copy sees that the entry is off and quits.
        if let Err(e) = task_name().and_then(|name| schtasks(&["/delete", "/f", "/tn", &name])) {
            log::write(&format!("the logon task could not be removed: {e}"));
        }
    }
    Ok(())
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
