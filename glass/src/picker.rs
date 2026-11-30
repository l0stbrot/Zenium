// Leistenfarbe aufnehmen: Fenster ausblenden, Vorschau an der Maus, Klick übernimmt die Farbe.

use crate::draw::{rgb, rgba, Align, Canvas, R};
use crate::{app, owner, HK_ESC, T_PICK, WM_PICK_DONE, WM_PICK_UNHOOK};
use std::cell::{Cell, RefCell};
use std::ffi::c_void;
use windows::core::w;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

thread_local! {
    static POPUP: Cell<isize> = const { Cell::new(0) };
    static CANVAS: RefCell<Option<Canvas>> = const { RefCell::new(None) };
    static HOOK: Cell<isize> = const { Cell::new(0) };
    static SWALLOW_UP: Cell<u32> = const { Cell::new(0) };
    static UNHOOK_AFTER_UP: Cell<bool> = const { Cell::new(false) };
    static COLOR: Cell<u32> = const { Cell::new(0) };
}

const PW: f32 = 270.0;
const PH: f32 = 60.0;

pub fn init() {
    unsafe {
        let inst = GetModuleHandleW(None).unwrap_or_default();
        let wc = WNDCLASSW { lpfnWndProc: Some(popup_proc), hInstance: inst.into(), lpszClassName: w!("ZeniumGlassPicker"), ..Default::default() };
        RegisterClassW(&wc);
    }
}

fn popup() -> HWND {
    let p = POPUP.with(|p| p.get());
    if p != 0 {
        return HWND(p as *mut c_void);
    }
    unsafe {
        let inst = GetModuleHandleW(None).unwrap_or_default();
        let h = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            w!("ZeniumGlassPicker"),
            w!(""),
            WS_POPUP,
            0, 0, 10, 10,
            owner(),
            None,
            inst,
            None,
        )
        .unwrap_or_default();
        let pref = DWMWCP_ROUND;
        let _ = DwmSetWindowAttribute(h, DWMWA_WINDOW_CORNER_PREFERENCE, &pref as *const _ as *const c_void, 4);
        POPUP.with(|p| p.set(h.0 as isize));
        h
    }
}

fn pixel(p: POINT) -> Option<u32> {
    unsafe {
        let dc = GetDC(None);
        let c = GetPixel(dc, p.x, p.y);
        ReleaseDC(None, dc);
        if c.0 == CLR_INVALID { None } else { Some(c.0) }
    }
}

pub fn start() {
    if app(|a| std::mem::replace(&mut a.picking, true)).unwrap_or(true) {
        return;
    }
    // Transparenz kurz aus, damit wir die echte Leistenfarbe sehen.
    crate::refresh();
    crate::hide_ui();
    unsafe {
        let o = owner();
        let inst = GetModuleHandleW(None).unwrap_or_default();
        if let Ok(hk) = SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_hook), inst, 0) {
            HOOK.with(|h| h.set(hk.0 as isize));
        }
        SWALLOW_UP.with(|s| s.set(0));
        UNHOOK_AFTER_UP.with(|s| s.set(false));
        let _ = RegisterHotKey(o, HK_ESC, MOD_NOREPEAT, VK_ESCAPE.0 as u32);
        SetTimer(o, T_PICK, 30, None);
    }
    track();
}

unsafe extern "system" fn mouse_hook(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if code >= 0 {
        let info = &*(lp.0 as *const MSLLHOOKSTRUCT);
        let m = wp.0 as u32;
        let picking = app(|a| a.picking).unwrap_or(false);
        match m {
            WM_LBUTTONDOWN | WM_RBUTTONDOWN if picking => {
                SWALLOW_UP.with(|s| s.set(if m == WM_LBUTTONDOWN { WM_LBUTTONUP } else { WM_RBUTTONUP }));
                let p = info.pt;
                let lp = ((p.y as u16 as u32) << 16) | (p.x as u16 as u32);
                let _ = PostMessageW(owner(), WM_PICK_DONE, WPARAM((m == WM_LBUTTONDOWN) as usize), LPARAM(lp as i32 as isize));
                return LRESULT(1);
            }
            WM_LBUTTONUP | WM_RBUTTONUP if SWALLOW_UP.with(|s| s.get()) == m => {
                SWALLOW_UP.with(|s| s.set(0));
                if UNHOOK_AFTER_UP.with(|s| s.get()) {
                    let _ = PostMessageW(owner(), WM_PICK_UNHOOK, WPARAM(0), LPARAM(0));
                }
                return LRESULT(1);
            }
            _ => {}
        }
    }
    CallNextHookEx(None, code, wp, lp)
}

pub fn unhook() {
    let h = HOOK.with(|h| h.replace(0));
    if h != 0 {
        unsafe {
            let _ = UnhookWindowsHookEx(HHOOK(h as *mut c_void));
        }
    }
}

/// Vorschau an die Maus hängen und Farbe darunter lesen.
pub fn track() {
    let mut p = POINT::default();
    unsafe {
        let _ = GetCursorPos(&mut p);
    }
    if let Some(c) = pixel(p) {
        COLOR.with(|x| x.set(c));
    }
    let h = popup();
    unsafe {
        let dpi = GetDpiForWindow(h).max(96);
        let s = dpi as f32 / 96.0;
        let (w, hh) = ((PW * s) as i32, (PH * s) as i32);
        let mon = MonitorFromPoint(p, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(mon, &mut mi);
        let wa = mi.rcWork;
        let mut x = p.x + (20.0 * s) as i32;
        let mut y = p.y + (24.0 * s) as i32;
        if x + w > wa.right {
            x = p.x - w - (12.0 * s) as i32;
        }
        if y + hh > wa.bottom {
            y = p.y - hh - (12.0 * s) as i32;
        }
        let _ = SetWindowPos(h, HWND_TOPMOST, x, y, w, hh, SWP_NOACTIVATE | SWP_SHOWWINDOW);
        let _ = InvalidateRect(h, None, false);
    }
}

pub fn finish(accept: bool, p: POINT) {
    if !app(|a| a.picking).unwrap_or(false) {
        return;
    }
    let o = owner();
    unsafe {
        let _ = KillTimer(o, T_PICK);
        let _ = UnregisterHotKey(o, HK_ESC);
        let _ = ShowWindow(popup(), SW_HIDE);
    }
    // Haken erst nach dem Loslassen der Taste entfernen, sonst landet das "Loslassen" in Helium.
    if SWALLOW_UP.with(|s| s.get()) != 0 {
        UNHOOK_AFTER_UP.with(|s| s.set(true));
    } else {
        unhook();
    }
    let picked = if accept { pixel(p) } else { None };
    app(|a| {
        a.picking = false;
        if let Some(c) = picked {
            a.cfg.key = ((c & 0xFF) as u8, ((c >> 8) & 0xFF) as u8, ((c >> 16) & 0xFF) as u8);
        }
    });
    crate::config_changed(picked.is_some());
    if let Some(c) = picked {
        crate::notice(&format!("{}: RGB({}, {}, {})", crate::t("Leistenfarbe übernommen", "Tab bar color set"), c & 0xFF, (c >> 8) & 0xFF, (c >> 16) & 0xFF));
    }
    crate::show_ui();
}

/// Strg+Alt+K: Farbe direkt unter der Maus übernehmen, ohne Fenster.
pub fn quick_pick() {
    if app(|a| std::mem::replace(&mut a.picking, true)).unwrap_or(true) {
        return;
    }
    crate::refresh();
    std::thread::sleep(std::time::Duration::from_millis(150));
    let mut p = POINT::default();
    unsafe {
        let _ = GetCursorPos(&mut p);
    }
    let c = pixel(p);
    app(|a| {
        a.picking = false;
        if let Some(c) = c {
            a.cfg.key = ((c & 0xFF) as u8, ((c >> 8) & 0xFF) as u8, ((c >> 16) & 0xFF) as u8);
        }
    });
    crate::config_changed(c.is_some());
}

unsafe extern "system" fn popup_proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_ERASEBKGND => LRESULT(1),
        WM_SIZE => {
            CANVAS.with(|c| {
                if let Some(c) = c.borrow().as_ref() {
                    c.set_dpi(GetDpiForWindow(h).max(96));
                    c.resize((lp.0 & 0xFFFF) as u32, ((lp.0 >> 16) & 0xFFFF) as u32);
                }
            });
            LRESULT(0)
        }
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            BeginPaint(h, &mut ps);
            CANVAS.with(|cv| {
                let mut cv = cv.borrow_mut();
                if cv.is_none() {
                    *cv = Canvas::new(h, GetDpiForWindow(h).max(96));
                }
                let Some(c) = cv.as_ref() else { return };
                let col = COLOR.with(|x| x.get());
                let rgbv = ((col & 0xFF) << 16) | (col & 0xFF00) | ((col >> 16) & 0xFF);
                // Farben folgen Hell/Dunkel von Windows.
                let light = crate::draw::apps_light();
                let (bg, edge, fg, muted) = if light { (0xF9F9F9, 0x000000, 0x1A1A1A, 0x5F5F5F) } else { (0x2B2B2B, 0xFFFFFF, 0xFFFFFF, 0xA8A8A8) };
                c.begin(bg);
                c.stroke_round(R::new(0.0, 0.0, PW, PH), 8.0, rgba(edge, 0.12), 1.0);
                let sw = R::new(12.0, 12.0, 36.0, 36.0);
                c.fill_round(sw, 6.0, rgb(rgbv));
                c.stroke_round(sw, 6.0, rgba(edge, 0.35), 1.0);
                c.text(
                    &format!("RGB({}, {}, {})", col & 0xFF, (col >> 8) & 0xFF, (col >> 16) & 0xFF),
                    R::new(60.0, 10.0, PW - 70.0, 20.0), 14.0, 600, rgb(fg), Align::Left,
                );
                c.text(crate::t("Klicken übernimmt · Esc bricht ab", "Click to pick · Esc cancels"), R::new(60.0, 30.0, PW - 70.0, 20.0), 12.0, 400, rgb(muted), Align::Left);
                if !c.end() {
                    *cv = None;
                }
            });
            let _ = EndPaint(h, &ps);
            LRESULT(0)
        }
        _ => DefWindowProcW(h, msg, wp, lp),
    }
}
