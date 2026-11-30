// Kleine Helfer rund um die Win32-API für die Zenium-Oberfläche.

use std::ffi::c_void;
use windows::core::{HSTRING, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Registry::*;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::WindowsAndMessaging::*;

pub fn hwnd(v: isize) -> HWND {
    HWND(v as *mut c_void)
}

pub fn cursor() -> POINT {
    let mut p = POINT::default();
    unsafe {
        let _ = GetCursorPos(&mut p);
    }
    p
}

/// Arbeitsbereich (ohne Taskleiste) und Skalierung des Monitors unter einem Punkt.
pub fn work_area_at(p: POINT) -> (RECT, f64) {
    unsafe {
        let mon = MonitorFromPoint(p, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(mon, &mut mi);
        let (mut dx, mut dy) = (96u32, 96u32);
        let _ = GetDpiForMonitor(mon, MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
        (mi.rcWork, dx as f64 / 96.0)
    }
}

pub fn reg_dword(path: &str, name: &str) -> Option<u32> {
    let mut v: u32 = 0;
    let mut size = 4u32;
    let r = unsafe {
        RegGetValueW(HKEY_CURRENT_USER, &HSTRING::from(path), &HSTRING::from(name), RRF_RT_REG_DWORD, None,
            Some(&mut v as *mut _ as *mut c_void), Some(&mut size))
    };
    (r == ERROR_SUCCESS).then_some(v)
}

pub fn reg_binary(path: &str, name: &str) -> Option<Vec<u8>> {
    let mut buf = vec![0u8; 64];
    let mut size = buf.len() as u32;
    let r = unsafe {
        RegGetValueW(HKEY_CURRENT_USER, &HSTRING::from(path), &HSTRING::from(name), RRF_RT_REG_BINARY, None,
            Some(buf.as_mut_ptr() as *mut c_void), Some(&mut size))
    };
    if r != ERROR_SUCCESS {
        return None;
    }
    buf.truncate(size as usize);
    Some(buf)
}

const PERSONALIZE: &str = r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";

/// Taskleiste/Systemmodus hell? (Tray-Symbol und Tray-Menü folgen dem Systemmodus.)
pub fn system_light() -> bool {
    reg_dword(PERSONALIZE, "SystemUsesLightTheme") == Some(1)
}

/// Apps hell? (Das Einstellungsfenster folgt dem App-Modus.)
pub fn apps_light() -> bool {
    reg_dword(PERSONALIZE, "AppsUseLightTheme") == Some(1)
}

/// Akzentfarbe von Windows: im dunklen Modus eine hellere, im hellen eine dunklere Stufe (wie Windows selbst).
pub fn accent(light: bool) -> (u8, u8, u8) {
    if let Some(p) = reg_binary(r"Software\Microsoft\Windows\CurrentVersion\Explorer\Accent", "AccentPalette") {
        if p.len() >= 28 {
            let i = if light { 4 } else { 1 } * 4;
            return (p[i], p[i + 1], p[i + 2]);
        }
    }
    if let Some(abgr) = reg_dword(r"Software\Microsoft\Windows\DWM", "AccentColor") {
        return (abgr as u8, (abgr >> 8) as u8, (abgr >> 16) as u8);
    }
    (0x4C, 0xC2, 0xFF)
}

/// Datei oder Ordner mit dem Standardprogramm öffnen.
pub fn open_path(path: &str) {
    unsafe {
        windows::Win32::UI::Shell::ShellExecuteW(None, &HSTRING::from("open"), &HSTRING::from(path), PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL);
    }
}
