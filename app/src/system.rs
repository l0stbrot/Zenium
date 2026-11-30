// Zenium und Windows: Autostart, Sprache.

use std::path::PathBuf;
use windows::core::{w, PCWSTR};
use windows::Win32::System::Registry::*;

const RUN_KEY: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
const RUN_VALUE: PCWSTR = w!("Zenium");

pub fn dir() -> PathBuf {
    let base = std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("."));
    base.join("Zenium")
}

fn exe_path() -> String {
    std::env::current_exe().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default()
}

fn run_value(name: PCWSTR) -> Option<String> {
    let mut buf = [0u16; 1024];
    let mut size = (buf.len() * 2) as u32;
    unsafe {
        let r = RegGetValueW(HKEY_CURRENT_USER, RUN_KEY, name, RRF_RT_REG_SZ, None, Some(buf.as_mut_ptr() as *mut _), Some(&mut size));
        if r.is_err() {
            return None;
        }
    }
    let n = (size as usize / 2).saturating_sub(1);
    Some(String::from_utf16_lossy(&buf[..n]))
}

/// Autostart an, und zwar für genau diese exe.
pub fn autostart_enabled() -> bool {
    run_value(RUN_VALUE).map(|v| v.to_lowercase().contains(&exe_path().to_lowercase())).unwrap_or(false)
}

pub fn set_autostart(on: bool) {
    unsafe {
        if on {
            let cmd = format!("\"{}\" --tray", exe_path());
            let data: Vec<u16> = cmd.encode_utf16().chain(std::iter::once(0)).collect();
            let _ = RegSetKeyValueW(HKEY_CURRENT_USER, RUN_KEY, RUN_VALUE, REG_SZ.0, Some(data.as_ptr() as *const _), (data.len() * 2) as u32);
        } else {
            let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN_KEY, RUN_VALUE);
        }
    }
}

/// Zeigt ein vorhandener Autostart auf eine andere exe (umbenannt/verschoben), wird er auf
/// diese exe umgebogen.
pub fn repair_autostart() {
    if run_value(RUN_VALUE).is_some() && !autostart_enabled() {
        set_autostart(true);
    }
}

// ------------------------------------------------------------------ Sprache

#[derive(Clone, Copy, PartialEq)]
pub enum Lang {
    Auto,
    De,
    En,
}

fn lang_file() -> PathBuf {
    dir().join("app.ini")
}

pub fn load_lang() -> Lang {
    let t = std::fs::read_to_string(lang_file()).unwrap_or_default();
    for line in t.lines() {
        if let Some(v) = line.trim().strip_prefix("language=") {
            return match v.trim() {
                "de" => Lang::De,
                "en" => Lang::En,
                _ => Lang::Auto,
            };
        }
    }
    Lang::Auto
}

pub fn save_lang(l: Lang) {
    let v = match l {
        Lang::Auto => "auto",
        Lang::De => "de",
        Lang::En => "en",
    };
    let _ = std::fs::create_dir_all(dir());
    let _ = std::fs::write(lang_file(), format!("language={v}\n"));
}

/// Automatisch: Deutsch, wenn Windows auf Deutsch läuft, sonst Englisch.
pub fn is_english(l: Lang) -> bool {
    match l {
        Lang::De => false,
        Lang::En => true,
        Lang::Auto => {
            let id = unsafe { windows::Win32::Globalization::GetUserDefaultUILanguage() };
            (id & 0x3FF) != 0x07 // LANG_GERMAN
        }
    }
}

pub fn open_settings_folder() {
    let d = dir();
    let _ = std::fs::create_dir_all(&d);
    crate::win::open_path(&d.display().to_string());
}
