// Windows-Anbindung: Helium starten/neu starten, Verknüpfungen, Dateiauswahl.
// (Autostart gehört zu Zenium selbst, siehe app/src/system.rs.)

use crate::engine;
use std::path::{Path, PathBuf};
use windows::core::{w, Interface, HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Diagnostics::ToolHelp::*;
use windows::Win32::UI::Controls::Dialogs::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

pub const FLAG: &str = "--disable-direct-composition";

pub fn default_helium_path() -> String {
    let base = std::env::var("LOCALAPPDATA").unwrap_or_default();
    format!("{base}\\imput\\Helium\\Application\\chrome.exe")
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn exe_path() -> String {
    std::env::current_exe().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default()
}

// ------------------------------------------------------------ Helium

pub fn helium_running() -> bool {
    !helium_pids().is_empty()
}

fn helium_pids() -> Vec<u32> {
    let mut out = Vec::new();
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return out };
        let mut e = PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut ok = Process32FirstW(snap, &mut e).is_ok();
        while ok {
            let n = e.szExeFile.iter().position(|c| *c == 0).unwrap_or(e.szExeFile.len());
            let name = String::from_utf16_lossy(&e.szExeFile[..n]).to_lowercase();
            if name == "chrome.exe" || name == "helium.exe" {
                if engine::is_helium_path(&engine::process_path(e.th32ProcessID)) {
                    out.push(e.th32ProcessID);
                }
            }
            ok = Process32NextW(snap, &mut e).is_ok();
        }
        let _ = CloseHandle(snap);
    }
    out
}

pub fn launch_helium(path: &str) -> bool {
    if !Path::new(path).exists() {
        return false;
    }
    unsafe {
        let r = ShellExecuteW(None, w!("open"), &HSTRING::from(path), &HSTRING::from(FLAG), None, SW_SHOWNORMAL);
        r.0 as isize > 32
    }
}

/// Helium-Fenster höflich schließen (wie das X), damit Helium sauber beendet.
pub fn close_helium() {
    for h in engine::helium_windows() {
        unsafe {
            let _ = PostMessageW(h, WM_CLOSE, WPARAM(0), LPARAM(0));
        }
    }
}

// ------------------------------------------------------------ Verknüpfungen

fn known(id: &windows::core::GUID) -> Option<PathBuf> {
    unsafe {
        let p = SHGetKnownFolderPath(id, KNOWN_FOLDER_FLAG(0), None).ok()?;
        let s = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as *const _));
        s.map(PathBuf::from)
    }
}

fn lnk_files(dir: &Path, depth: u32, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            if depth > 0 {
                lnk_files(&p, depth - 1, out);
            }
        } else if p.extension().map(|x| x.eq_ignore_ascii_case("lnk")).unwrap_or(false) {
            out.push(p);
        }
    }
}

fn shortcut_candidates() -> Vec<PathBuf> {
    let mut v = Vec::new();
    if let Some(d) = known(&FOLDERID_Desktop) {
        lnk_files(&d, 0, &mut v);
    }
    if let Some(d) = known(&FOLDERID_Programs) {
        lnk_files(&d, 2, &mut v);
    }
    if let Some(d) = known(&FOLDERID_RoamingAppData) {
        lnk_files(&d.join("Microsoft\\Internet Explorer\\Quick Launch"), 3, &mut v);
    }
    v
}

fn buf_str(b: &[u16]) -> String {
    let n = b.iter().position(|c| *c == 0).unwrap_or(b.len());
    String::from_utf16_lossy(&b[..n])
}

/// Glas-Startparameter in alle Helium-Verknüpfungen (Desktop, Startmenü, Taskleiste)
/// eintragen oder wieder entfernen. Rückgabe: Anzahl geänderter Verknüpfungen.
pub fn patch_shortcuts(helium: &str, add: bool) -> usize {
    let target = helium.to_lowercase();
    let mut changed = 0;
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        for lnk in shortcut_candidates() {
            let Ok(link) = CoCreateInstance::<_, IShellLinkW>(&ShellLink, None, CLSCTX_INPROC_SERVER) else { continue };
            let Ok(pf) = link.cast::<IPersistFile>() else { continue };
            let lp = HSTRING::from(lnk.as_os_str());
            if pf.Load(&lp, STGM_READWRITE).is_err() {
                continue;
            }
            let mut pbuf = [0u16; 1024];
            if link.GetPath(&mut pbuf, std::ptr::null_mut(), SLGP_RAWPATH.0 as u32).is_err() {
                continue;
            }
            let path = buf_str(&pbuf).to_lowercase();
            let exp = std::env::var("LOCALAPPDATA").map(|l| path.replace("%localappdata%", &l.to_lowercase())).unwrap_or(path.clone());
            if exp != target && !(engine::is_helium_path(&exp) && exp.ends_with("chrome.exe")) {
                continue;
            }
            let mut abuf = [0u16; 2048];
            let _ = link.GetArguments(&mut abuf);
            let args = buf_str(&abuf);
            let has = args.split_whitespace().any(|a| a == FLAG);
            let new_args = if add && !has {
                // Vorne einfügen: nach „--single-argument“ gilt alles als URL.
                if args.trim().is_empty() { FLAG.to_string() } else { format!("{} {}", FLAG, args.trim()) }
            } else if !add && has {
                args.split_whitespace().filter(|a| *a != FLAG).collect::<Vec<_>>().join(" ")
            } else {
                continue;
            };
            if link.SetArguments(&HSTRING::from(new_args)).is_ok() && pf.Save(PCWSTR::null(), TRUE).is_ok() {
                changed += 1;
            }
        }
    }
    changed
}

// ------------------------------------------------------------ Dateiauswahl

pub fn browse_exe(owner: HWND, current: &str) -> Option<String> {
    let mut buf = [0u16; 1024];
    for (i, c) in current.encode_utf16().take(1023).enumerate() {
        buf[i] = c;
    }
    let filter: Vec<u16> = crate::t("Programme (*.exe)\0*.exe\0\0", "Programs (*.exe)\0*.exe\0\0").encode_utf16().collect();
    let mut ofn = OPENFILENAMEW {
        lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: owner,
        lpstrFilter: PCWSTR(filter.as_ptr()),
        lpstrFile: PWSTR(buf.as_mut_ptr()),
        nMaxFile: buf.len() as u32,
        lpstrTitle: if crate::en() { w!("Select the Helium program (chrome.exe)") } else { w!("Helium-Programm auswählen (chrome.exe)") },
        Flags: OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR,
        ..Default::default()
    };
    unsafe {
        if GetOpenFileNameW(&mut ofn).as_bool() {
            Some(buf_str(&buf))
        } else {
            None
        }
    }
}

// ------------------------------------------------------------ Windhawk-Modus

/// Text (UTF-16) in die Zwischenablage legen.
pub fn copy_text(owner: HWND, text: &str) -> bool {
    use windows::Win32::System::DataExchange::*;
    use windows::Win32::System::Memory::*;
    use windows::Win32::System::Ole::CF_UNICODETEXT;
    let w = wide(text);
    unsafe {
        if OpenClipboard(owner).is_err() {
            return false;
        }
        let _ = EmptyClipboard();
        let mut ok = false;
        if let Ok(mem) = GlobalAlloc(GMEM_MOVEABLE, w.len() * 2) {
            let p = GlobalLock(mem) as *mut u16;
            if !p.is_null() {
                std::ptr::copy_nonoverlapping(w.as_ptr(), p, w.len());
                let _ = GlobalUnlock(mem);
                // Nach Erfolg gehört der Speicher Windows; sonst selbst freigeben.
                ok = SetClipboardData(CF_UNICODETEXT.0 as u32, HANDLE(mem.0)).is_ok();
            }
            if !ok {
                let _ = GlobalFree(mem);
            }
        }
        let _ = CloseClipboard();
        ok
    }
}

pub fn open_url(url: &str) {
    unsafe {
        let _ = ShellExecuteW(None, w!("open"), &HSTRING::from(url), None, None, SW_SHOWNORMAL);
    }
}
