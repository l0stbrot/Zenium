// Glas-Technik (aus GlassTest v12): Farbschlüssel auf Helium + Glas-/Klick-Ebene dahinter.

use crate::backing;
use crate::config::Config;
use std::collections::HashMap;
use windows::core::{w, PCWSTR, PWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone, Copy, PartialEq, Default)]
pub struct Status {
    pub windows: usize,
    pub flag_ok: bool,
    pub active: bool,
    /// Windhawk-Modus: der Mod „Zenium Glass“ läuft in Helium (Fenster-Eigenschaft gefunden).
    pub mod_found: bool,
    /// Windhawk ist installiert (Registry oder Programmordner), nur im Windhawk-Modus geprüft.
    pub wh_installed: bool,
}

#[derive(Default)]
pub struct Engine {
    orig_ex: HashMap<isize, isize>,
    applied: HashMap<isize, u32>,
}

pub fn apply_look(cfg: &Config) {
    backing::set_blur(if cfg.acrylic { 2 } else { 0 });
    backing::set_glass((cfg.glass as u32 * 255 / 100) as u8);
    backing::set_tint(COLORREF(cfg.key_ref()), (cfg.tint as u32 * 255 / 100) as u8);
}

impl Engine {
    /// Zustand auf alle Helium-Fenster anwenden. `on` = Transparenz gewünscht.
    pub fn update(&mut self, cfg: &Config, on: bool) -> Status {
        let wins = helium_windows();
        if cfg.windhawk {
            return self.update_windhawk(cfg, &wins);
        }
        // Ohne --disable-direct-composition zeichnet Helium an Windows vorbei: dann nichts tun.
        let flag_ok = !wins.iter().any(|h| no_redirection(*h));
        let active = on && cfg.enabled && flag_ok && !wins.is_empty();
        let key = cfg.key_ref();
        // Fenster im Vollbild (Video, F11) bekommen kein Glas: Farbschlüssel und Ebenen kosten dort
        // nur Leistung, und die Tableiste ist ohnehin ausgeblendet.
        let mut layers = Vec::with_capacity(wins.len());
        for h in &wins {
            if active && !backing::is_fullscreen(*h) {
                self.set_key(*h, key);
                layers.push(*h);
            } else {
                self.restore(*h);
            }
        }
        let alive: Vec<isize> = wins.iter().map(|h| h.0 as isize).collect();
        self.orig_ex.retain(|h, _| alive.contains(h));
        self.applied.retain(|h, _| alive.contains(h));
        let pid = wins.first().map(|h| {
            let mut p = 0u32;
            unsafe { GetWindowThreadProcessId(*h, Some(&mut p)) };
            p
        });
        let watch: &[HWND] = if active { &wins } else { &[] };
        backing::set_targets(&layers, watch, pid.unwrap_or(0));
        Status { windows: wins.len(), flag_ok, active, mod_found: false, wh_installed: false }
    }

    /// Windhawk-Modus: Zenium legt selbst nichts an (der Mod macht das in Helium),
    /// sondern räumt nur eigene Reste weg und liest den Zustand des Mods.
    fn update_windhawk(&mut self, cfg: &Config, wins: &[HWND]) -> Status {
        for h in wins {
            self.restore(*h);
        }
        self.orig_ex.clear();
        self.applied.clear();
        backing::set_targets(&[], &[], 0);
        let flag_ok = !wins.iter().any(|h| no_redirection(*h));
        let mod_found = wins.iter().any(|h| has_prop(*h, w!("ZeniumGlassMod")));
        let active = cfg.enabled && wins.iter().any(|h| has_prop(*h, w!("ZeniumGlassActive")));
        Status { windows: wins.len(), flag_ok, active, mod_found, wh_installed: mod_found || windhawk_installed() }
    }

    fn set_key(&mut self, h: HWND, key: u32) {
        let id = h.0 as isize;
        unsafe {
            let cur = GetWindowLongPtrW(h, GWL_EXSTYLE);
            self.orig_ex.entry(id).or_insert(cur);
            let layered = cur & WS_EX_LAYERED.0 as isize != 0;
            if layered && self.applied.get(&id) == Some(&key) {
                return;
            }
            if !layered {
                SetWindowLongPtrW(h, GWL_EXSTYLE, cur | WS_EX_LAYERED.0 as isize);
            }
            let _ = SetLayeredWindowAttributes(h, COLORREF(key), 255, LWA_COLORKEY);
            self.applied.insert(id, key);
        }
    }

    fn restore(&mut self, h: HWND) {
        let id = h.0 as isize;
        self.applied.remove(&id);
        let Some(orig) = self.orig_ex.remove(&id) else { return };
        unsafe {
            let cur = GetWindowLongPtrW(h, GWL_EXSTYLE);
            if cur != orig {
                SetWindowLongPtrW(h, GWL_EXSTYLE, orig);
                let _ = SetWindowPos(h, None, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED);
                let _ = windows::Win32::Graphics::Gdi::RedrawWindow(h, None, None,
                    windows::Win32::Graphics::Gdi::RDW_INVALIDATE | windows::Win32::Graphics::Gdi::RDW_ALLCHILDREN | windows::Win32::Graphics::Gdi::RDW_FRAME);
            }
        }
    }

    /// Alles zurück auf Original (beim Beenden).
    pub fn shutdown(&mut self) {
        let ids: Vec<isize> = self.orig_ex.keys().copied().collect();
        for id in ids {
            let h = HWND(id as *mut _);
            if unsafe { IsWindow(h).as_bool() } {
                self.restore(h);
            }
        }
        backing::shutdown();
    }
}

fn no_redirection(h: HWND) -> bool {
    let ex = unsafe { GetWindowLongPtrW(h, GWL_EXSTYLE) } as u32;
    ex & WS_EX_NOREDIRECTIONBITMAP.0 != 0
}

fn class_name(h: HWND) -> String {
    let mut buf = [0u16; 128];
    let n = unsafe { GetClassNameW(h, &mut buf) };
    String::from_utf16_lossy(&buf[..n.max(0) as usize])
}

pub fn process_path(pid: u32) -> String {
    unsafe {
        let Ok(hp) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { return String::new() };
        let mut buf = [0u16; 1024];
        let mut size = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(hp, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut size).is_ok();
        let _ = CloseHandle(hp);
        if ok { String::from_utf16_lossy(&buf[..size as usize]) } else { String::new() }
    }
}

pub fn is_helium_path(p: &str) -> bool {
    p.to_lowercase().contains("helium")
}

fn is_helium_main(h: HWND) -> bool {
    unsafe {
        if !IsWindowVisible(h).as_bool() {
            return false;
        }
        if GetWindow(h, GW_OWNER).map(|o| !o.is_invalid()).unwrap_or(false) {
            return false;
        }
        if class_name(h) != "Chrome_WidgetWin_1" {
            return false;
        }
        let ex = GetWindowLongPtrW(h, GWL_EXSTYLE);
        if ex & (WS_EX_TOOLWINDOW.0 | WS_EX_TOPMOST.0) as isize != 0 {
            return false;
        }
        if GetWindowTextLengthW(h) == 0 {
            return false;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(h, Some(&mut pid));
        is_helium_pid(pid)
    }
}

thread_local! {
    // Prozess-ID -> ist Helium? Spart bei jeder Prüfung das Öffnen jedes Chromium-Prozesses.
    static PID_CACHE: std::cell::RefCell<HashMap<u32, bool>> = std::cell::RefCell::new(HashMap::new());
}

fn is_helium_pid(pid: u32) -> bool {
    if let Some(v) = PID_CACHE.with(|c| c.borrow().get(&pid).copied()) {
        return v;
    }
    let path = process_path(pid);
    if path.is_empty() {
        // Prozess nicht lesbar (z. B. schon beendet): nicht merken.
        return false;
    }
    let v = is_helium_path(&path);
    PID_CACHE.with(|c| {
        let mut c = c.borrow_mut();
        if c.len() > 64 {
            c.clear();
        }
        c.insert(pid, v);
    });
    v
}

pub fn helium_windows() -> Vec<HWND> {
    let mut found: Vec<HWND> = Vec::new();
    unsafe extern "system" fn cb(h: HWND, l: LPARAM) -> BOOL {
        if is_helium_main(h) {
            (*(l.0 as *mut Vec<HWND>)).push(h);
        }
        TRUE
    }
    unsafe {
        let _ = EnumWindows(Some(cb), LPARAM(&mut found as *mut _ as isize));
    }
    found
}

fn has_prop(h: HWND, name: PCWSTR) -> bool {
    unsafe { !GetPropW(h, name).is_invalid() }
}

/// Windhawk installiert? (Standard-Installation: Registry-Schlüssel bzw. Programmordner.
/// Eine portable Installation erkennt man erst, wenn der Mod in Helium läuft.)
pub fn windhawk_installed() -> bool {
    use windows::Win32::System::Registry::*;
    unsafe {
        let mut k = HKEY::default();
        if RegOpenKeyExW(HKEY_LOCAL_MACHINE, w!("SOFTWARE\\Windhawk"), 0, KEY_READ, &mut k).is_ok() {
            let _ = RegCloseKey(k);
            return true;
        }
    }
    let pf = std::env::var_os("ProgramFiles").map(std::path::PathBuf::from);
    pf.map(|p| p.join("Windhawk").join("windhawk.exe").exists()).unwrap_or(false)
}

/// Befehl an den Mod in Helium: 0 = Einstellungen neu lesen, 1 = pausieren, 2 = fortsetzen.
/// Synchron (höchstens 500 ms), damit der Mod z. B. beim Wechsel zu Classic schon aufgeräumt
/// hat, bevor Zenium selbst den Farbschlüssel setzt. Ein Fenster reicht: der Mod wendet den
/// Befehl auf alle Helium-Fenster an.
pub fn notify_mod(cmd: usize) {
    let msg = unsafe { RegisterWindowMessageW(w!("ZeniumGlass.Command")) };
    if msg == 0 {
        return;
    }
    let wins = helium_windows();
    if let Some(h) = wins.iter().find(|h| has_prop(**h, w!("ZeniumGlassMod"))) {
        let mut res = 0usize;
        unsafe {
            let _ = SendMessageTimeoutW(*h, msg, WPARAM(cmd), LPARAM(0), SMTO_ABORTIFHUNG, 500, Some(&mut res));
        }
    }
}
