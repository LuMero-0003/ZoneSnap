//! Global hotkeys (RegisterHotKey) and the text form they are stored in, e.g. "Ctrl+Alt+E".
use crate::model::HotkeySettings;
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    RegisterHotKey, UnregisterHotKey, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, MOD_WIN,
};

pub const ID_EDITOR: i32 = 1;
pub const ID_PICKER: i32 = 2;
/// Zone n (1..=9) is ID_ZONE_BASE + n.
pub const ID_ZONE_BASE: i32 = 10;

#[derive(Default)]
pub struct Registered {
    ids: Vec<i32>,
}

fn modifier(token: &str) -> Option<u32> {
    match token.trim().to_ascii_lowercase().as_str() {
        "ctrl" | "control" => Some(MOD_CONTROL),
        "alt" => Some(MOD_ALT),
        "shift" => Some(MOD_SHIFT),
        "win" | "windows" => Some(MOD_WIN),
        _ => None,
    }
}

/// "Ctrl+Alt" → modifier flags. At least one modifier is required: a hotkey without one would swallow ordinary typing.
pub fn parse_modifiers(text: &str) -> Option<u32> {
    let mut flags = 0;
    for token in text.split('+').filter(|t| !t.trim().is_empty()) {
        flags |= modifier(token)?;
    }
    (flags != 0).then_some(flags)
}

fn key(token: &str) -> Option<u32> {
    let t = token.trim().to_ascii_uppercase();
    let mut chars = t.chars();
    match (chars.next(), chars.next()) {
        (Some(c), None) if c.is_ascii_alphanumeric() => Some(c as u32),
        _ => match t.as_str() {
            "SPACE" => Some(0x20),
            "TAB" => Some(0x09),
            "ENTER" | "RETURN" => Some(0x0D),
            "HOME" => Some(0x24),
            "END" => Some(0x23),
            "INSERT" => Some(0x2D),
            "DELETE" => Some(0x2E),
            "PAGEUP" => Some(0x21),
            "PAGEDOWN" => Some(0x22),
            "LEFT" => Some(0x25),
            "UP" => Some(0x26),
            "RIGHT" => Some(0x27),
            "DOWN" => Some(0x28),
            _ => t.strip_prefix('F').and_then(|n| n.parse::<u32>().ok()).filter(|n| (1..=24).contains(n)).map(|n| 0x6F + n),
        },
    }
}

/// "Ctrl+Alt+E" → (modifier flags, virtual key).
pub fn parse(text: &str) -> Option<(u32, u32)> {
    let (mods, last) = text.rsplit_once('+')?;
    Some((parse_modifiers(mods)?, key(last)?))
}

/// The text form of a key captured in the settings window; None for keys that cannot be a hotkey.
pub fn key_name(vk: u32) -> Option<String> {
    match vk {
        0x30..=0x39 | 0x41..=0x5A => Some((vk as u8 as char).to_string()),
        0x70..=0x87 => Some(format!("F{}", vk - 0x6F)),
        0x20 => Some("Space".into()),
        0x09 => Some("Tab".into()),
        0x0D => Some("Enter".into()),
        0x24 => Some("Home".into()),
        0x23 => Some("End".into()),
        0x2D => Some("Insert".into()),
        0x2E => Some("Delete".into()),
        0x21 => Some("PageUp".into()),
        0x22 => Some("PageDown".into()),
        0x25 => Some("Left".into()),
        0x26 => Some("Up".into()),
        0x27 => Some("Right".into()),
        0x28 => Some("Down".into()),
        _ => None,
    }
}

pub fn format_modifiers(flags: u32) -> String {
    let mut parts = Vec::new();
    for (flag, name) in [(MOD_CONTROL, "Ctrl"), (MOD_ALT, "Alt"), (MOD_SHIFT, "Shift"), (MOD_WIN, "Win")] {
        if flags & flag != 0 {
            parts.push(name);
        }
    }
    parts.join("+")
}

impl Registered {
    pub fn unregister_all(&mut self, hwnd: HWND) {
        for id in self.ids.drain(..) {
            unsafe { UnregisterHotKey(hwnd, id) };
        }
    }

    fn register(&mut self, hwnd: HWND, id: i32, mods: u32, vk: u32) -> bool {
        let ok = unsafe { RegisterHotKey(hwnd, id, mods | MOD_NOREPEAT, vk) } != 0;
        if ok {
            self.ids.push(id);
        }
        ok
    }

    /// Replaces every registration with those in `h`. Returns the names of the hotkeys that could not be registered.
    pub fn apply(&mut self, hwnd: HWND, h: &HotkeySettings) -> Vec<String> {
        self.unregister_all(hwnd);
        let mut failed = Vec::new();
        for (id, text, name) in [(ID_EDITOR, &h.editor, "구역 편집"), (ID_PICKER, &h.picker, "레이아웃 선택")] {
            if !parse(text).is_some_and(|(mods, vk)| self.register(hwnd, id, mods, vk)) {
                failed.push(name.to_string());
            }
        }
        match parse_modifiers(&h.zone_number_modifiers) {
            Some(mods) => {
                for n in 1..=9 {
                    if !self.register(hwnd, ID_ZONE_BASE + n, mods, '0' as u32 + n as u32) {
                        failed.push(format!("구역 {n}"));
                    }
                }
            }
            None => failed.push("구역 번호".into()),
        }
        failed
    }
}
