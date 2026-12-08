// Einstellungsfenster von Zenium: selbst gezeichnet (Direct2D, Software), aufgebaut wie die
// Windows-11-Einstellungen: Navigation links (Glas, Media Player, Allgemein), rechts eine
// scrollbare Seite mit Einstellungskarten. Farben folgen Hell/Dunkel und Akzent von Windows.
//
// Die Seite liest nur Momentaufnahmen der Module (`zenium_glass::view()`,
// `zenium_media::view()`) und ruft deren öffentliche Funktionen auf.

use crate::draw::{rgba, Align, Canvas, R};
use crate::theme::{self, Theme};
use crate::i18n::t;
use crate::system;
use std::cell::RefCell;
use std::ffi::c_void;
use std::time::{Duration, Instant};
use windows::core::w;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

// ------------------------------------------------------------ Maße (DIP)

const W: f32 = 900.0;
const H: f32 = 620.0;
const NAV_W: f32 = 248.0;
const CX: f32 = 272.0; // linker Rand der Seite
const CW: f32 = W - CX - 28.0; // Breite der Karten
const TOP: f32 = 80.0; // Beginn des scrollbaren Bereichs
const ROW: f32 = 68.0; // Kartenhöhe mit Beschreibung
const ROW1: f32 = 52.0; // Kartenhöhe ohne Beschreibung
const GAP: f32 = 4.0; // Abstand zwischen Karten einer Gruppe
const T_NOTICE: usize = 1;

// ------------------------------------------------------------ Bedienelemente

const W_NAV_GLASS: u32 = 1;
const W_NAV_MEDIA: u32 = 2;
const W_NAV_GENERAL: u32 = 3;
const W_QUIT: u32 = 4;

const W_G_ENABLE: u32 = 10;
const W_G_ACRYLIC: u32 = 11;
const W_G_CLEAR: u32 = 12;
const W_G_GLASS: u32 = 13;
const W_G_TINT: u32 = 14;
const W_G_PICK: u32 = 15;
const W_G_LAUNCH: u32 = 16;
const W_G_SHORTCUTS: u32 = 17;
const W_G_PATH: u32 = 18;
const W_G_STATUS: u32 = 19;
const W_G_CLASSIC: u32 = 20;
const W_G_WINDHAWK: u32 = 21;
const W_G_WH_COPY: u32 = 22;
const W_G_WH_SITE: u32 = 23;
const W_G_MODE_INFO: u32 = 24;
const W_G_START_ONLY: u32 = 25;

const W_M_ENABLE: u32 = 30;
const W_M_HIDE: u32 = 31;
const W_M_SKIP: u32 = 32;
const W_M_COLOR: u32 = 33;
const W_M_WIDTH: u32 = 34;
const W_M_EDIT: u32 = 35;
const W_M_MULTI: u32 = 36;
const W_M_COMPACT: u32 = 37;
const W_M_FALLBACK: u32 = 38;
const W_M_SOURCE: u32 = 1000; // + Index in der Quellenliste

const W_A_AUTOSTART: u32 = 50;
const W_A_FOLDER: u32 = 51;
const W_A_RELOAD: u32 = 52;
const W_A_QUIT: u32 = 53;
const W_A_LANG_AUTO: u32 = 54;
const W_A_LANG_DE: u32 = 55;
const W_A_LANG_EN: u32 = 56;

const SLIDERS: [u32; 2] = [W_G_GLASS, W_G_TINT];

// Symbole (Codepunkte, die es in Segoe Fluent Icons und Segoe MDL2 Assets gibt)
const I_GLASS: char = '\u{E790}';
const I_MEDIA: char = '\u{E8D6}';
const I_SETTINGS: char = '\u{E713}';
const I_POWER: char = '\u{E7E8}';
const I_EFFECT: char = '\u{E771}';
const I_BRIGHT: char = '\u{E706}';
const I_PLAY: char = '\u{E768}';
const I_LINK: char = '\u{E71B}';
const I_FOLDER: char = '\u{E8B7}';
const I_KEYBOARD: char = '\u{E765}';
const I_REFRESH: char = '\u{E72C}';
const I_MOVE: char = '\u{E7C2}';
const I_WIDTH: char = '\u{E9A6}';
const I_TABS: char = '\u{E8A9}';
const I_CHECK: char = '\u{E73E}';
const I_EYE: char = '\u{E890}';
const I_COMPACT: char = '\u{E73F}';
const I_LANG: char = '\u{E774}';
const I_COPY: char = '\u{E8C8}';
const I_INFO: char = '\u{E946}';

#[derive(Clone, Copy, PartialEq)]
enum Page {
    Glass,
    Media,
    General,
}

impl Page {
    fn idx(self) -> usize {
        self as usize
    }
}

struct Ui {
    hwnd: HWND,
    canvas: Option<Canvas>,
    widgets: Vec<(u32, R)>,
    hover: u32,
    pressed: u32,
    drag: u32,
    tracking: bool,
    page: Page,
    scroll: [f32; 3],
    content_h: f32,
    notice: String,
    notice_until: Option<Instant>,
    theme: Option<Theme>,
    glass: Option<zenium_glass::View>,
    media: Option<zenium_media::View>,
    sources: Vec<String>,
}

thread_local! {
    // Erklärung zum Glas-Modus aufgeklappt?
    static MODE_INFO: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static UI: RefCell<Ui> = const { RefCell::new(Ui {
        hwnd: HWND(std::ptr::null_mut()), canvas: None, widgets: Vec::new(), hover: 0, pressed: 0, drag: 0,
        tracking: false, page: Page::Glass, scroll: [0.0; 3], content_h: 0.0, notice: String::new(),
        notice_until: None, theme: None, glass: None, media: None, sources: Vec::new(),
    }) };
}

fn hwnd() -> HWND {
    UI.with(|u| u.borrow().hwnd)
}

fn visible() -> bool {
    let h = hwnd();
    !h.0.is_null() && unsafe { IsWindowVisible(h).as_bool() }
}

pub fn init() {
    unsafe {
        let inst = GetModuleHandleW(None).unwrap_or_default();
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: CS_DBLCLKS,
            lpfnWndProc: Some(proc_),
            hInstance: inst.into(),
            lpszClassName: w!("ZeniumSettings"),
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            hIcon: crate::big_icon(),
            hIconSm: crate::small_icon(),
            ..Default::default()
        };
        RegisterClassExW(&wc);
    }
}

/// Titelleiste an Hell/Dunkel anpassen.
fn apply_frame(h: HWND, th: &Theme) {
    unsafe {
        let dark: BOOL = th.dark.into();
        let _ = DwmSetWindowAttribute(h, DWMWA_USE_IMMERSIVE_DARK_MODE, &dark as *const _ as *const c_void, 4);
        // Titelleiste in der Hintergrundfarbe (Windows 11), sonst Standard.
        let bg = th.bg;
        let c = COLORREF(((bg.b * 255.0) as u32) << 16 | ((bg.g * 255.0) as u32) << 8 | (bg.r * 255.0) as u32);
        let _ = DwmSetWindowAttribute(h, DWMWA_CAPTION_COLOR, &c as *const _ as *const c_void, 4);
    }
}

fn create() -> HWND {
    unsafe {
        let inst = GetModuleHandleW(None).unwrap_or_default();
        // Ohne Minimieren: das Fenster hat keinen Taskleisten-Knopf (gehört dem unsichtbaren Host).
        let style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU;
        let h = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            w!("ZeniumSettings"),
            w!("Zenium"),
            style,
            CW_USEDEFAULT, CW_USEDEFAULT, 400, 300,
            crate::host(), // Besitzer = unsichtbares Fenster: kein eigener Taskleisten-Knopf
            None,
            inst,
            None,
        )
        .unwrap_or_default();
        let th = theme::current();
        apply_frame(h, &th);
        let _ = SendMessageW(h, WM_SETICON, WPARAM(ICON_BIG as usize), LPARAM(crate::big_icon().0 as isize));
        let _ = SendMessageW(h, WM_SETICON, WPARAM(ICON_SMALL as usize), LPARAM(crate::small_icon().0 as isize));
        UI.with(|u| {
            let mut u = u.borrow_mut();
            u.hwnd = h;
            u.theme = Some(th);
        });
        h
    }
}

/// Unten rechts auf dem Bildschirm mit der Maus (nahe dem Infobereich).
fn place(h: HWND) {
    unsafe {
        let mut p = POINT::default();
        let _ = GetCursorPos(&mut p);
        let mon = MonitorFromPoint(p, MONITOR_DEFAULTTOPRIMARY);
        let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(mon, &mut mi);
        let (mut dx, mut dy) = (0u32, 0u32);
        let _ = GetDpiForMonitor(mon, MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
        let dpi = dx.max(96);
        let s = dpi as f32 / 96.0;
        let wa = mi.rcWork;
        // Bei kleinen Bildschirmen (z. B. 150 % auf Full HD) niedriger, die Seite scrollt dann.
        let max_h = ((wa.bottom - wa.top) as f32 / s - 60.0).max(360.0);
        let hh_dip = H.min(max_h);
        let mut r = RECT { left: 0, top: 0, right: (W * s) as i32, bottom: (hh_dip * s) as i32 };
        let _ = AdjustWindowRectExForDpi(&mut r, WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU, false, WINDOW_EX_STYLE(0), dpi);
        let (w, hh) = (r.right - r.left, r.bottom - r.top);
        let m = (12.0 * s) as i32;
        let x = (wa.right - w - m).max(wa.left);
        let y = (wa.bottom - hh - m).max(wa.top);
        let _ = SetWindowPos(h, HWND_TOP, x, y, w, hh, SWP_NOACTIVATE);
    }
}

pub fn show() {
    let mut h = hwnd();
    let fresh = h.0.is_null();
    if fresh {
        h = create();
    }
    unsafe {
        if fresh || !IsWindowVisible(h).as_bool() {
            place(h);
        }
        let _ = ShowWindow(h, if IsIconic(h).as_bool() { SW_RESTORE } else { SW_SHOW });
        let _ = SetForegroundWindow(h);
        // Meldung von vorher (z. B. beim Start) läuft ab, sobald das Fenster da ist.
        if let Some(t) = UI.with(|u| u.borrow().notice_until) {
            let ms = t.saturating_duration_since(Instant::now()).as_millis().max(1500) as u32;
            UI.with(|u| u.borrow_mut().notice_until = Some(Instant::now() + Duration::from_millis(ms as u64)));
            SetTimer(h, T_NOTICE, ms, None);
        }
    }
    invalidate();
}

/// Ausblenden und Speicher freigeben: Fenster und Zeichenfläche werden zerstört und beim
/// nächsten Öffnen neu angelegt (geht schnell, spart im Hintergrund Arbeitsspeicher).
pub fn hide() {
    let h = hwnd();
    if !h.0.is_null() {
        unsafe {
            let _ = DestroyWindow(h);
        }
    }
}

/// Nur kurz ausblenden (Farbaufnahme), Zustand behalten.
pub fn hide_temp() {
    let h = hwnd();
    if !h.0.is_null() {
        unsafe {
            let _ = ShowWindow(h, SW_HIDE);
        }
    }
}

pub fn toggle() {
    if visible() && unsafe { GetForegroundWindow() } == hwnd() {
        hide()
    } else {
        show()
    }
}

pub fn invalidate() {
    let h = hwnd();
    if !h.0.is_null() {
        unsafe {
            let _ = InvalidateRect(h, None, false);
        }
    }
}

pub fn notice(text: &str) {
    UI.with(|u| {
        let mut u = u.borrow_mut();
        u.notice = text.to_string();
        u.notice_until = Some(Instant::now() + Duration::from_secs(7));
    });
    let h = hwnd();
    if !h.0.is_null() {
        unsafe {
            SetTimer(h, T_NOTICE, 7000, None);
        }
    }
    invalidate();
}

/// Hell/Dunkel oder Akzentfarbe von Windows geändert.
pub fn theme_changed() {
    let h = hwnd();
    if h.0.is_null() {
        return;
    }
    let th = theme::current();
    apply_frame(h, &th);
    UI.with(|u| u.borrow_mut().theme = Some(th));
    unsafe {
        let _ = RedrawWindow(h, None, None, RDW_INVALIDATE | RDW_FRAME);
    }
}

// ------------------------------------------------------------ Zeichnen

struct Painter<'a> {
    c: &'a Canvas,
    th: Theme,
    widgets: Vec<(u32, R)>,
    hover: u32,
    pressed: u32,
    /// Scrollversatz der Seite
    off: f32,
    /// sichtbare Höhe (Fensterhöhe in DIP)
    vh: f32,
    /// Klickflächen werden auf den Seitenbereich beschnitten
    in_page: bool,
    /// App-IDs der Quellen-Auswahl in Reihenfolge (für Klicks)
    sources: Vec<String>,
}

impl Painter<'_> {
    fn reg(&mut self, id: u32, r: R) {
        if self.in_page {
            let top = r.y.max(TOP);
            let bottom = (r.y + r.h).min(self.vh);
            if bottom <= top {
                return;
            }
            self.widgets.push((id, R::new(r.x, top, r.w, bottom - top)));
        } else {
            self.widgets.push((id, r));
        }
    }

    fn state(&self, id: u32, normal: D2D1_COLOR_F, hover: D2D1_COLOR_F, press: D2D1_COLOR_F) -> D2D1_COLOR_F {
        if self.pressed == id && self.hover == id {
            press
        } else if self.hover == id {
            hover
        } else {
            normal
        }
    }

    /// Y-Position auf dem Bildschirm aus Seiten-Y.
    fn sy(&self, y: f32) -> f32 {
        y - self.off
    }

    fn heading(&self, s: &str, y: f32) {
        self.c.text(s, R::new(CX + 2.0, self.sy(y), CW, 20.0), 14.0, 600, self.th.text, Align::Left);
    }

    /// Einstellungskarte mit Symbol, Titel und Beschreibung. Liefert das Rechteck (Bildschirm).
    fn card(&self, y: f32, h: f32, icon: Option<char>, title: &str, desc: &str, text_w: f32) -> R {
        let r = R::new(CX, self.sy(y), CW, h);
        self.c.fill_round(r, 6.0, self.th.card);
        self.c.stroke_round(r, 6.0, self.th.card_border, 1.0);
        let mut tx = r.x + 18.0;
        if let Some(i) = icon {
            self.c.icon(i, R::new(r.x + 18.0, r.y, 20.0, r.h), 16.0, self.th.text);
            tx = r.x + 56.0;
        }
        let tw = text_w.min(r.x + r.w - tx - 16.0);
        if desc.is_empty() {
            self.c.text(title, R::new(tx, r.y, tw, r.h), 14.0, 400, self.th.text, Align::Left);
        } else {
            let cy = r.y + r.h / 2.0;
            self.c.text(title, R::new(tx, cy - 19.0, tw, 20.0), 14.0, 400, self.th.text, Align::Left);
            self.c.text(desc, R::new(tx, cy + 1.0, tw, 18.0), 12.0, 400, self.th.text2, Align::Left);
        }
        r
    }

    fn button(&mut self, id: u32, r: R, text: &str, icon: Option<char>, accent: bool) {
        self.reg(id, r);
        let th = self.th;
        let (fill, fg) = if accent {
            (self.state(id, th.accent, th.accent_hover, th.accent_press), th.on_accent)
        } else {
            (self.state(id, th.ctrl, th.ctrl_hover, th.ctrl_press), th.text)
        };
        self.c.fill_round(r, 4.0, fill);
        if !accent {
            self.c.stroke_round(r, 4.0, th.ctrl_border, 1.0);
        }
        match icon {
            Some(i) => {
                let tw = self.c.text_width(text, 13.0, 400) + 24.0;
                let x0 = r.x + (r.w - tw).max(0.0) / 2.0;
                self.c.icon(i, R::new(x0, r.y, 16.0, r.h), 13.0, fg);
                self.c.text(text, R::new(x0 + 24.0, r.y, r.w - (x0 - r.x) - 24.0, r.h), 13.0, 400, fg, Align::Left);
            }
            None => self.c.text(text, r, 13.0, 400, fg, Align::Center),
        }
    }

    /// Knopf rechts in einer Karte, Breite nach Text.
    fn card_button(&mut self, id: u32, card: R, text: &str, icon: Option<char>, accent: bool) {
        let w = (self.c.text_width(text, 13.0, 400) + if icon.is_some() { 48.0 } else { 32.0 }).max(96.0);
        self.button(id, R::new(card.x + card.w - 16.0 - w, card.y + (card.h - 32.0) / 2.0, w, 32.0), text, icon, accent);
    }

    /// Schalter mit „Ein“/„Aus“ davor, rechts in einer Karte (wie in Windows 11).
    fn toggle(&mut self, id: u32, card: R, on: bool) {
        let th = self.th;
        let x = card.x + card.w - 16.0 - 40.0;
        let cy = card.y + card.h / 2.0;
        self.c.text(if on { t("Ein", "On") } else { t("Aus", "Off") }, R::new(x - 52.0, cy - 10.0, 40.0, 20.0), 14.0, 400, th.text, Align::Right);
        let r = R::new(x, cy - 10.0, 40.0, 20.0);
        self.reg(id, R::new(x - 56.0, card.y, 56.0 + 56.0, card.h));
        let hov = self.hover == id;
        let knob = if self.pressed == id && hov { 7.0 } else if hov { 6.5 } else { 5.5 };
        if on {
            self.c.fill_round(r, 10.0, if hov { th.accent_hover } else { th.accent });
            self.c.fill_circle(r.x + r.w - 10.0, cy, knob, th.on_accent);
        } else {
            self.c.fill_round(r, 10.0, rgba(if th.dark { 0xFFFFFF } else { 0x000000 }, if hov { 0.06 } else { 0.02 }));
            self.c.stroke_round(r, 10.0, th.toggle_off, 1.0);
            self.c.fill_circle(r.x + 10.0, cy, knob, th.toggle_off);
        }
    }

    /// Schieberegler rechts in einer Karte mit Prozentwert davor.
    fn slider(&mut self, id: u32, card: R, v: f32, label: &str) {
        let th = self.th;
        let x2 = card.x + card.w - 26.0;
        let x1 = x2 - 220.0;
        let cy = card.y + card.h / 2.0;
        self.c.text(label, R::new(x1 - 76.0, cy - 10.0, 56.0, 20.0), 14.0, 400, th.text2, Align::Right);
        self.reg(id, R::new(x1 - 10.0, cy - 16.0, x2 - x1 + 20.0, 32.0));
        let px = x1 + (x2 - x1) * v.clamp(0.0, 1.0);
        self.c.fill_round(R::new(x1, cy - 2.0, x2 - x1, 4.0), 2.0, th.track);
        self.c.fill_round(R::new(x1, cy - 2.0, (px - x1).max(4.0), 4.0), 2.0, th.accent);
        self.c.fill_circle(px, cy, 10.0, th.thumb);
        self.c.stroke_circle(px, cy, 10.0, th.ctrl_border, 1.0);
        let hov = self.hover == id;
        let inner = if self.pressed == id { 5.0 } else if hov { 7.0 } else { 6.0 };
        self.c.fill_circle(px, cy, inner, th.accent);
    }

    fn segmented(&mut self, r: R, items: &[(u32, &str, bool)]) {
        let th = self.th;
        self.c.fill_round(r, 5.0, th.ctrl);
        self.c.stroke_round(r, 5.0, th.ctrl_border, 1.0);
        let sw = r.w / items.len() as f32;
        for (i, (id, text, sel)) in items.iter().enumerate() {
            let s = R::new(r.x + sw * i as f32, r.y, sw, r.h);
            self.reg(*id, s);
            let inner = s.inset(3.0);
            if *sel {
                self.c.fill_round(inner, 4.0, th.nav_sel);
                self.c.fill_round(R::new(inner.x + inner.w / 2.0 - 8.0, inner.y + inner.h - 3.0, 16.0, 3.0), 1.5, th.accent);
            } else if self.hover == *id {
                self.c.fill_round(inner, 4.0, th.nav_hover);
            }
            self.c.text(text, s, 13.0, if *sel { 600 } else { 400 }, if *sel { th.text } else { th.text2 }, Align::Center);
        }
    }

    fn keycaps(&self, keys: &[&str], card: R) {
        let th = self.th;
        let mut x = card.x + card.w - 16.0;
        let cy = card.y + card.h / 2.0;
        for k in keys.iter().rev() {
            let w = 16.0 + self.c.text_width(k, 12.0, 600);
            x -= w;
            let r = R::new(x, cy - 13.0, w, 26.0);
            self.c.fill_round(r, 4.0, th.ctrl);
            self.c.stroke_round(r, 4.0, th.ctrl_border, 1.0);
            self.c.text(k, r, 12.0, 600, th.text2, Align::Center);
            x -= 6.0;
        }
    }

    /// Auswahlpunkt (Radio) für Listen.
    fn radio(&mut self, id: u32, y: f32, text: &str, sel: bool) -> f32 {
        let th = self.th;
        let r = R::new(CX, self.sy(y), CW, 44.0);
        self.reg(id, r);
        let hov = self.hover == id;
        self.c.fill_round(r, 6.0, if hov { th.card_hover } else { th.card });
        self.c.stroke_round(r, 6.0, th.card_border, 1.0);
        let cx = r.x + 66.0;
        let cy = r.y + 22.0;
        if sel {
            self.c.fill_circle(cx, cy, 10.0, th.accent);
            self.c.fill_circle(cx, cy, if hov { 5.0 } else { 4.0 }, th.on_accent);
        } else {
            self.c.stroke_circle(cx, cy, 9.5, th.toggle_off, 1.0);
        }
        self.c.text(text, R::new(r.x + 88.0, r.y, r.w - 104.0, r.h), 14.0, 400, th.text, Align::Left);
        44.0
    }

    /// Hinweisleiste (wie WinUI InfoBar). kind: 0 = Info, 1 = Erfolg, 2 = Warnung.
    fn infobar(&mut self, y: f32, kind: u8, title: &str, msg: &str, action: Option<(u32, &str, char)>) -> f32 {
        let th = self.th;
        let h = 60.0;
        let r = R::new(CX, self.sy(y), CW, h);
        let (bg, ic) = match kind {
            1 => (th.ok_bg, th.ok),
            2 => (th.warn_bg, th.warn),
            _ => (th.info_bg, th.accent),
        };
        self.c.fill_round(r, 6.0, bg);
        self.c.stroke_round(r, 6.0, th.card_border, 1.0);
        let cx = r.x + 28.0;
        let cy = r.y + h / 2.0;
        self.c.fill_circle(cx, cy, 9.0, ic);
        // Zeichen im Kreis: schwarz auf hellem Grün/Gelb (dunkler Modus), sonst weiß bzw. wie auf Akzent
        let black = crate::draw::rgb(0x000000);
        let white = crate::draw::rgb(0xFFFFFF);
        let on = match kind {
            2 => black,
            1 if th.dark => black,
            1 => white,
            _ => th.on_accent,
        };
        match kind {
            1 => self.c.icon(I_CHECK, R::new(cx - 9.0, cy - 9.0, 18.0, 18.0), 10.0, on),
            2 => self.c.text("!", R::new(cx - 9.0, cy - 10.0, 18.0, 20.0), 13.0, 700, on, Align::Center),
            _ => self.c.text("i", R::new(cx - 9.0, cy - 10.0, 18.0, 20.0), 13.0, 700, on, Align::Center),
        }
        let bw = if action.is_some() { 190.0 } else { 0.0 };
        self.c.text(title, R::new(r.x + 50.0, cy - 19.0, r.w - 66.0 - bw, 20.0), 14.0, 600, th.text, Align::Left);
        self.c.text(msg, R::new(r.x + 50.0, cy + 1.0, r.w - 66.0 - bw, 18.0), 12.5, 400, th.text2, Align::Left);
        if let Some((id, t, i)) = action {
            self.card_button(id, r, t, Some(i), true);
        }
        h
    }
}

/// Glas-Seite. Liefert die Höhe des Inhalts (Seiten-Y).
fn page_glass(p: &mut Painter, v: &zenium_glass::View) -> f32 {
    let cfg = &v.cfg;
    let st = &v.status;
    let mut y = TOP;

    // Status
    let (kind, title, msg, action): (u8, String, String, Option<(u32, &str, char)>) = if v.restarting {
        (0, t("Helium wird neu gestartet …", "Restarting Helium …").into(), t("Helium schließt und öffnet sich gleich mit Glas-Modus.", "Helium closes and reopens in glass mode in a moment.").into(), None)
    } else if !cfg.enabled {
        (0, t("Glas-Effekt ist aus", "Glass effect is off").into(), t("Hier oder mit Strg+Alt+T einschalten.", "Turn it on here or with Ctrl+Alt+T.").into(), None)
    } else if !v.running {
        (0, t("Helium läuft nicht", "Helium is not running").into(), t("Starte Helium hier, dann ist der Glas-Effekt sofort aktiv.", "Start Helium here and the glass effect is active right away.").into(), Some((W_G_STATUS, t("Helium starten", "Start Helium"), I_PLAY)))
    } else if cfg.windhawk && !st.mod_found && !st.wh_installed {
        (2, t("Windhawk nicht gefunden", "Windhawk not found").into(), t("Installieren oder zu Classic wechseln.", "Install it or switch back to Classic.").into(), Some((W_G_WH_SITE, "windhawk.net", I_LINK)))
    } else if cfg.windhawk && !st.mod_found {
        (2, t("Mod läuft nicht in Helium", "Mod is not running in Helium").into(), t("Code in Windhawk als neuen Mod einfügen.", "Paste the code into Windhawk as a new mod.").into(), Some((W_G_WH_COPY, t("Code kopieren", "Copy code"), I_COPY)))
    } else if st.windows > 0 && !st.flag_ok {
        (2, t("Helium läuft ohne Glas-Modus", "Helium is running without glass mode").into(), t("Für den Glas-Effekt muss Helium einmal neu starten.", "Helium needs to restart once for the glass effect.").into(), Some((W_G_STATUS, t("Neu starten", "Restart"), I_REFRESH)))
    } else if st.active {
        let via = if cfg.windhawk { " (Windhawk)" } else { "" };
        (1, t("Aktiv", "Active").into(), if crate::i18n::en() { format!("{} Helium window(s) with glass tab bar{via}", st.windows) } else { format!("{} Helium-Fenster mit Glas-Tableiste{via}", st.windows) }, None)
    } else {
        (0, t("Warte auf Helium-Fenster …", "Waiting for a Helium window …").into(), t("Helium läuft, aber es ist noch kein Fenster offen.", "Helium is running, but no window is open yet.").into(), None)
    };
    y += p.infobar(y, kind, &title, &msg, action) + 12.0;

    let r = p.card(y, ROW, Some(I_GLASS), t("Glas-Effekt", "Glass effect"), t("Macht die Tableiste von Helium durchsichtig", "Makes Helium's tab bar see-through"), CW - 200.0);
    p.toggle(W_G_ENABLE, r, cfg.enabled);
    y += ROW + GAP;
    let r = p.card(y, ROW, Some(I_EYE), t("Nur auf der Startseite", "Only on the start page"), t("Glas nur bei der Startseite der Tab-Manager-Erweiterung", "Glass only on the Tab Manager extension's start page"), CW - 200.0);
    p.toggle(W_G_START_ONLY, r, cfg.start_only);
    y += ROW + GAP;
    let r = p.card(y, ROW, Some(I_SETTINGS), t("Modus", "Mode"), t("Wie das Glas angelegt wird", "How the glass is applied"), CW - 320.0);
    p.segmented(R::new(r.x + r.w - 16.0 - 204.0, r.y + 16.0, 204.0, 36.0), &[(W_G_CLASSIC, "Classic", !cfg.windhawk), (W_G_WINDHAWK, "Windhawk", cfg.windhawk)]);
    // Info-Knopf links neben der Auswahl: klappt die Erklärung darunter auf/zu.
    let open = MODE_INFO.with(|m| m.get());
    let ib = R::new(r.x + r.w - 16.0 - 204.0 - 44.0, r.y + 18.0, 32.0, 32.0);
    p.reg(W_G_MODE_INFO, ib);
    let ibg = if open { p.th.nav_sel } else { p.state(W_G_MODE_INFO, p.th.card, p.th.nav_hover, p.th.nav_sel) };
    p.c.fill_round(ib, 4.0, ibg);
    p.c.icon(I_INFO, ib, 15.0, if open { p.th.accent } else { p.th.text2 });
    if open {
        let lines: &[&str] = if crate::i18n::en() {
            &[
                "Classic: Zenium places the glass behind Helium from outside. Nothing else needed.",
                "Windhawk: a mod applies the glass inside Helium (needs Windhawk installed).",
                "Windhawk advantages: the glass follows moves without delay, the start",
                "parameter is added automatically, and the glass works without Zenium running.",
                "Same in both: look, color fringes at edges and Helium's performance.",
            ]
        } else {
            &[
                "Classic: Zenium legt das Glas von außen hinter Helium. Sonst nichts nötig.",
                "Windhawk: Ein Mod legt das Glas direkt in Helium an (Windhawk nötig).",
                "Vorteile Windhawk: Das Glas zieht beim Verschieben ohne Verzögerung mit,",
                "der Startparameter wird automatisch gesetzt, und es läuft auch ohne Zenium.",
                "Gleich bleibt: Aussehen, Farbsäume an Kanten und Leistung von Helium.",
            ]
        };
        let lh = 20.0;
        let h = 24.0 + lh * lines.len() as f32;
        y += ROW + GAP;
        let r = p.card(y, h, None, "", "", 0.0);
        for (i, l) in lines.iter().enumerate() {
            let col = if i == lines.len() - 1 { p.th.text2 } else { p.th.text };
            p.c.text(l, R::new(r.x + 56.0, r.y + 12.0 + lh * i as f32, r.w - 72.0, lh), 12.5, 400, col, Align::Left);
        }
        y += h - ROW;
    }
    if cfg.windhawk {
        y += ROW + GAP;
        let r = p.card(y, ROW, Some(I_COPY), t("Windhawk-Mod", "Windhawk mod"), if st.mod_found { t("Läuft in Helium", "Running in Helium") } else { t("In Windhawk als neuen Mod einfügen", "Paste into Windhawk as a new mod") }, CW - 240.0);
        p.card_button(W_G_WH_COPY, r, t("Code kopieren", "Copy code"), Some(I_COPY), false);
    }
    y += ROW + 28.0;

    p.heading(t("Aussehen", "Appearance"), y);
    y += 30.0;
    let r = p.card(y, ROW, Some(I_EFFECT), t("Effekt", "Effect"), t("Acrylic = Milchglas wie bei Zen, Klar = nur getönt", "Acrylic = frosted glass like Zen, Clear = tint only"), CW - 240.0);
    p.segmented(R::new(r.x + r.w - 16.0 - 184.0, r.y + 16.0, 184.0, 36.0), &[(W_G_ACRYLIC, "Acrylic", cfg.acrylic), (W_G_CLEAR, t("Klar", "Clear"), !cfg.acrylic)]);
    y += ROW + GAP;
    let r = p.card(y, ROW, Some(I_BRIGHT), t("Glas-Stärke", "Glass strength"), t("Wie stark das Glas den Hintergrund verdeckt", "How much the glass hides the background"), CW - 340.0);
    p.slider(W_G_GLASS, r, (cfg.glass as f32 - 10.0) / 90.0, &format!("{} %", cfg.glass));
    y += ROW + GAP;
    let r = p.card(y, ROW, Some(I_GLASS), t("Tönung", "Tint"), t("Färbt das Glas in der Leistenfarbe ein", "Tints the glass in the tab bar color"), CW - 340.0);
    p.slider(W_G_TINT, r, cfg.tint as f32 / 100.0, &format!("{} %", cfg.tint));
    y += ROW + GAP;
    let (r_, g_, b_) = cfg.key;
    let r = p.card(y, ROW, None, "", "", 0.0);
    let sw = ((r_ as u32) << 16) | ((g_ as u32) << 8) | b_ as u32;
    p.c.fill_circle(r.x + 28.0, r.y + r.h / 2.0, 11.0, crate::draw::rgb(sw));
    p.c.stroke_circle(r.x + 28.0, r.y + r.h / 2.0, 11.0, p.th.ctrl_border, 1.0);
    let cy = r.y + r.h / 2.0;
    p.c.text(t("Leistenfarbe", "Tab bar color"), R::new(r.x + 56.0, cy - 19.0, CW - 260.0, 20.0), 14.0, 400, p.th.text, Align::Left);
    p.c.text(&format!("RGB({r_}, {g_}, {b_}) · {}", t("genau diese Farbe wird zu Glas", "exactly this color turns into glass")), R::new(r.x + 56.0, cy + 1.0, CW - 260.0, 18.0), 12.0, 400, p.th.text2, Align::Left);
    p.card_button(W_G_PICK, r, t("Aufnehmen", "Pick"), Some(I_GLASS), false);
    y + ROW
}

/// Media-Seite. Liefert die Höhe des Inhalts (Seiten-Y).
fn page_media(p: &mut Painter, v: &zenium_media::View) -> f32 {
    let s = &v.settings;
    let th = p.th;
    let mut y = TOP;

    // Was gerade läuft
    let h = 76.0;
    let r = p.card(y, h, None, "", "", 0.0);
    let tile = R::new(r.x + 16.0, r.y + 16.0, 44.0, 44.0);
    match &v.now {
        Some(n) => {
            p.c.fill_round(tile, 8.0, th.accent);
            p.c.icon(I_MEDIA, tile, 18.0, th.on_accent);
            let title = if n.title.is_empty() { t("Unbekannter Titel", "Unknown title") } else { &n.title };
            let mut sub = n.artist.clone();
            if !n.source.is_empty() {
                if !sub.is_empty() {
                    sub.push_str(" · ");
                }
                sub.push_str(&n.source);
            }
            let tw = r.w - 76.0 - 130.0;
            p.c.text(title, R::new(r.x + 76.0, r.y + 17.0, tw, 22.0), 15.0, 600, th.text, Align::Left);
            p.c.text(&sub, R::new(r.x + 76.0, r.y + 39.0, tw, 18.0), 12.5, 400, th.text2, Align::Left);
            let pill = if n.playing { t("Spielt", "Playing") } else { t("Pausiert", "Paused") };
            let pw = p.c.text_width(pill, 12.0, 600) + 24.0;
            let pr = R::new(r.x + r.w - 16.0 - pw, r.y + (h - 24.0) / 2.0, pw, 24.0);
            p.c.fill_round(pr, 12.0, if n.playing { th.ok_bg } else { th.nav_sel });
            p.c.text(pill, pr, 12.0, 600, if n.playing { th.ok } else { th.text2 }, Align::Center);
        }
        None => {
            p.c.fill_round(tile, 8.0, th.nav_sel);
            p.c.icon(I_MEDIA, tile, 18.0, th.text2);
            p.c.text(t("Gerade keine Wiedergabe", "Nothing playing right now"), R::new(r.x + 76.0, r.y + 17.0, r.w - 100.0, 22.0), 15.0, 600, th.text, Align::Left);
            p.c.text(t("Sobald etwas mit Ton läuft, erscheint der Player unten in der Tableiste.", "As soon as something plays audio, the player appears at the bottom of the tab bar."), R::new(r.x + 76.0, r.y + 39.0, r.w - 100.0, 18.0), 12.5, 400, th.text2, Align::Left);
        }
    }
    y += h + 12.0;

    let r = p.card(y, ROW, Some(I_MEDIA), t("Media Player", "Media player"), t("Player unten in der Tableiste von Helium", "Player at the bottom of Helium's tab bar"), CW - 200.0);
    p.toggle(W_M_ENABLE, r, s.enabled);
    y += ROW + 28.0;

    p.heading(t("Anzeige", "Display"), y);
    y += 30.0;
    let r = p.card(y, ROW, Some(I_EYE), t("Nur bei Wiedergabe anzeigen", "Only show while media is playing"), t("Ohne Medien bleibt die Tableiste frei", "Keeps the tab bar clear without media"), CW - 200.0);
    p.toggle(W_M_HIDE, r, s.hide_when_no_media);
    y += ROW + GAP;
    let r = p.card(y, ROW, Some(I_COMPACT), t("Kompakt, bei Maus aufklappen", "Compact, expand on hover"), t("Nur Tasten zeigen, Titel und Fortschritt beim Darüberfahren", "Buttons only, title and progress on hover"), CW - 200.0);
    p.toggle(W_M_COMPACT, r, s.compact);
    y += ROW + GAP;
    let r = p.card(y, ROW, Some(I_REFRESH), t("10 Sekunden vor und zurück", "10 seconds forward and back"), t("Zusätzliche Tasten, wenn der Player breit genug ist", "Extra buttons when the player is wide enough"), CW - 200.0);
    p.toggle(W_M_SKIP, r, s.show_skip_buttons);
    y += ROW + GAP;
    let r = p.card(y, ROW, Some(I_GLASS), t("Farbe der Tableiste übernehmen", "Match the tab bar color"), t("Sonst Standardfarbe passend zu Hell/Dunkel", "Otherwise a default color for light/dark"), CW - 200.0);
    p.toggle(W_M_COLOR, r, s.match_bar_color);
    y += ROW + GAP;
    let wdesc = if s.auto_width { format!("{}: {}", t("Erkannt", "Detected"), v.width_status) } else { format!("{}: {} px", t("Feste Breite", "Fixed width"), s.width.round()) };
    let r = p.card(y, ROW, Some(I_WIDTH), t("Lage und Breite automatisch", "Automatic position and width"), &wdesc, CW - 200.0);
    p.toggle(W_M_WIDTH, r, s.auto_width);
    y += ROW + GAP;
    let r = p.card(y, ROW, Some(I_MOVE), t("Ohne Platz oben unten links zeigen", "Bottom left when there's no room on top"), t("Bei Tabs oben und voller Leiste, sonst ausblenden", "With tabs on top and a full bar, otherwise hide"), CW - 200.0);
    p.toggle(W_M_FALLBACK, r, s.top_fallback);
    y += ROW + GAP;
    let r = p.card(y, ROW, Some(I_MOVE), t("Position und Breite", "Position and width"), t("Player in Helium ziehen, rechter Rand ändert die Breite", "Drag the player inside Helium, the right edge changes the width"), CW - 200.0);
    if v.editing {
        p.card_button(W_M_EDIT, r, t("Fertig", "Done"), Some(I_CHECK), true);
    } else {
        p.card_button(W_M_EDIT, r, t("Anpassen", "Adjust"), Some(I_MOVE), false);
    }
    y += ROW + 28.0;

    p.heading(t("Quellen", "Sources"), y);
    y += 30.0;
    let r = p.card(y, ROW, Some(I_TABS), t("Medien-Tabs bei mehreren Quellen", "Media tabs for multiple sources"), t("Helium, Spotify und andere gleichzeitig, umschalten per Tab", "Helium, Spotify and others at once, switch by tab"), CW - 200.0);
    p.toggle(W_M_MULTI, r, s.multi_source);
    y += ROW;
    if !s.multi_source {
        y += 16.0;
        p.c.text(t("Feste Quelle", "Fixed source"), R::new(CX + 2.0, p.sy(y), CW, 18.0), 12.5, 400, th.text2, Align::Left);
        y += 24.0;
        let has = |id: &str| s.media_source_contains.iter().any(|m| !m.is_empty() && id.to_lowercase().contains(&m.to_lowercase()));
        let mut list: Vec<(String, String, bool)> =
            v.sources.iter().map(|id| (id.clone(), zenium_media::source_name(id), has(id))).collect();
        let def = s.media_source_contains.len() == 1 && s.media_source_contains[0] == "helium";
        list.push(("helium".into(), t("Standard (Helium)", "Default (Helium)").into(), def && !list.iter().any(|x| x.2)));
        for (i, (_, name, sel)) in list.iter().enumerate() {
            y += p.radio(W_M_SOURCE + i as u32, y, name, *sel) + GAP;
        }
        p.sources = list.into_iter().map(|x| x.0).collect();
        if v.sources.is_empty() {
            p.c.text(t("Weitere Quellen erscheinen hier, sobald sie etwas abspielen.", "More sources appear here as soon as they play something."), R::new(CX + 2.0, p.sy(y + 2.0), CW, 18.0), 12.0, 400, th.text3, Align::Left);
            y += 22.0;
        }
    }
    y
}

/// Allgemein-Seite. Liefert die Höhe des Inhalts (Seiten-Y).
fn page_general(p: &mut Painter, autostart: bool, glass: Option<&zenium_glass::View>) -> f32 {
    let th = p.th;
    let mut y = TOP;
    let r = p.card(y, ROW, Some(I_POWER), t("Mit Windows starten", "Start with Windows"), t("Zenium läuft unsichtbar im Infobereich", "Zenium runs quietly in the notification area"), CW - 200.0);
    p.toggle(W_A_AUTOSTART, r, autostart);
    y += ROW + GAP;
    let lang = crate::i18n::choice();
    let r = p.card(y, ROW, Some(I_LANG), t("Sprache", "Language"), t("Automatisch folgt der Sprache von Windows", "Automatic follows the Windows display language"), CW - 340.0);
    p.segmented(
        R::new(r.x + r.w - 16.0 - 288.0, r.y + 16.0, 288.0, 36.0),
        &[
            (W_A_LANG_AUTO, t("Automatisch", "Automatic"), lang == system::Lang::Auto),
            (W_A_LANG_DE, "Deutsch", lang == system::Lang::De),
            (W_A_LANG_EN, "English", lang == system::Lang::En),
        ],
    );
    y += ROW + 28.0;

    // Helium und Tastenkürzel (gehören technisch zum Glas-Modul, sind aber allgemeine Einstellungen)
    if let Some(v) = glass {
        let cfg = &v.cfg;
        p.heading("Helium", y);
        y += 30.0;
        let r = p.card(y, ROW, Some(I_PLAY), t("Helium mit Zenium öffnen", "Open Helium with Zenium"), t("Startet Helium im Glas-Modus, falls es noch nicht läuft", "Starts Helium in glass mode if it is not running yet"), CW - 200.0);
        p.toggle(W_G_LAUNCH, r, cfg.launch_helium);
        y += ROW + GAP;
        let r = p.card(y, ROW, Some(I_LINK), t("Verknüpfungen anpassen", "Adjust shortcuts"), t("Taskleiste, Startmenü und Desktop starten Helium im Glas-Modus", "Taskbar, Start menu and desktop start Helium in glass mode"), CW - 200.0);
        p.toggle(W_G_SHORTCUTS, r, cfg.shortcuts);
        y += ROW + GAP;
        let r = p.card(y, ROW, Some(I_FOLDER), t("Helium-Programm", "Helium program"), &cfg.helium_path, CW - 200.0);
        p.card_button(W_G_PATH, r, t("Ändern", "Change"), None, false);
        y += ROW + 28.0;

        p.heading(t("Tastenkürzel", "Keyboard shortcuts"), y);
        y += 30.0;
        let r = p.card(y, ROW1, Some(I_KEYBOARD), t("Glas-Effekt ein/aus", "Glass effect on/off"), "", CW - 220.0);
        p.keycaps(&[t("Strg", "Ctrl"), "Alt", "T"], r);
        y += ROW1 + GAP;
        let r = p.card(y, ROW1, Some(I_KEYBOARD), t("Farbe unter der Maus als Leistenfarbe", "Color under the mouse as tab bar color"), "", CW - 220.0);
        p.keycaps(&[t("Strg", "Ctrl"), "Alt", "K"], r);
        y += ROW1 + 28.0;
    }

    p.heading(t("Einstellungen", "Settings"), y);
    y += 30.0;
    let r = p.card(y, ROW, Some(I_FOLDER), t("Einstellungsordner öffnen", "Open settings folder"), t("%APPDATA%\\Zenium mit glass.ini und media.json", "%APPDATA%\\Zenium with glass.ini and media.json"), CW - 220.0);
    p.card_button(W_A_FOLDER, r, t("Öffnen", "Open"), None, false);
    y += ROW + GAP;
    let r = p.card(y, ROW, Some(I_REFRESH), t("Einstellungen neu laden", "Reload settings"), t("Nach Änderungen von Hand an den Dateien", "After editing the files by hand"), CW - 220.0);
    p.card_button(W_A_RELOAD, r, t("Neu laden", "Reload"), None, false);
    y += ROW + 28.0;

    p.heading("Info", y);
    y += 30.0;
    let h = 84.0;
    let r = p.card(y, h, None, "", "", 0.0);
    p.c.app_icon(R::new(r.x + 18.0, r.y + 20.0, 44.0, 44.0));
    p.c.text("Zenium", R::new(r.x + 78.0, r.y + 20.0, 300.0, 24.0), 16.0, 600, th.text, Align::Left);
    p.c.text(&format!("Version {} · {}", env!("CARGO_PKG_VERSION"), t("Glas-Tableiste und Media Player für Helium", "Glass tab bar and media player for Helium")), R::new(r.x + 78.0, r.y + 44.0, CW - 240.0, 18.0), 12.5, 400, th.text2, Align::Left);
    p.card_button(W_A_QUIT, r, t("Beenden", "Quit"), Some(I_POWER), false);
    y + h
}

fn paint(c: &Canvas, u: &Ui, autostart: bool, vh: f32) -> (Vec<(u32, R)>, f32, Vec<String>) {
    let th = u.theme.unwrap_or_else(theme::current);
    let mut p = Painter { c, th, widgets: Vec::new(), hover: u.hover, pressed: u.pressed, off: u.scroll[u.page.idx()], vh, in_page: true, sources: Vec::new() };
    c.begin(th.bg);

    // Seite (scrollbar, beschnitten)
    c.clip(R::new(NAV_W, TOP - 8.0, W - NAV_W, vh - TOP + 8.0));
    let bottom = match u.page {
        Page::Glass => u.glass.as_ref().map(|v| page_glass(&mut p, v)).unwrap_or(TOP),
        Page::Media => u.media.as_ref().map(|v| page_media(&mut p, v)).unwrap_or(TOP),
        Page::General => page_general(&mut p, autostart, u.glass.as_ref()),
    };
    c.unclip();
    let content_h = bottom + 28.0;

    // Seitentitel
    let title = match u.page {
        Page::Glass => t("Glas", "Glass"),
        Page::Media => t("Media Player", "Media player"),
        Page::General => t("Allgemein", "General"),
    };
    c.text(title, R::new(CX, 22.0, CW, 40.0), 28.0, 600, th.text, Align::Left);

    // Bildlaufleiste
    let view = vh - TOP;
    let total = content_h - TOP;
    if total > view + 1.0 {
        let off = p.off;
        let track = view - 8.0;
        let bar = (track * view / total).max(32.0);
        let y = TOP + 4.0 + (track - bar) * (off / (total - view)).clamp(0.0, 1.0);
        c.fill_round(R::new(W - 10.0, y, 4.0, bar), 2.0, rgba(if th.dark { 0xFFFFFF } else { 0x000000 }, 0.35));
    }

    // Navigation
    p.in_page = false;
    p.off = 0.0;
    c.app_icon(R::new(20.0, 20.0, 28.0, 28.0));
    c.text("Zenium", R::new(58.0, 20.0, 160.0, 28.0), 15.0, 600, th.text, Align::Left);
    let items = [(W_NAV_GLASS, Page::Glass, I_GLASS, t("Glas", "Glass")), (W_NAV_MEDIA, Page::Media, I_MEDIA, t("Media Player", "Media player")), (W_NAV_GENERAL, Page::General, I_SETTINGS, t("Allgemein", "General"))];
    let mut y = TOP - 4.0;
    for (id, page, icon, text) in items {
        let r = R::new(8.0, y, NAV_W - 16.0, 38.0);
        p.reg(id, r);
        let sel = u.page == page;
        if sel {
            c.fill_round(r, 5.0, th.nav_sel);
            c.fill_round(R::new(r.x, r.y + 11.0, 3.0, 16.0), 1.5, th.accent);
        } else if u.hover == id {
            c.fill_round(r, 5.0, th.nav_hover);
        }
        c.icon(icon, R::new(r.x + 14.0, r.y, 18.0, r.h), 16.0, th.text);
        c.text(text, R::new(r.x + 46.0, r.y, r.w - 60.0, r.h), 14.0, if sel { 600 } else { 400 }, th.text, Align::Left);
        // kleiner Statuspunkt: Funktion an/aus
        let on = match page {
            Page::Glass => u.glass.as_ref().map(|g| Some(g.cfg.enabled && g.status.active)),
            Page::Media => u.media.as_ref().map(|m| Some(m.settings.enabled)),
            Page::General => None,
        }
        .flatten();
        if let Some(on) = on {
            c.fill_circle(r.x + r.w - 16.0, r.y + r.h / 2.0, 3.5, if on { th.ok } else { th.text3 });
        }
        y += 42.0;
    }
    let r = R::new(8.0, vh - 54.0, NAV_W - 16.0, 38.0);
    p.reg(W_QUIT, r);
    if u.hover == W_QUIT {
        c.fill_round(r, 5.0, th.nav_hover);
    }
    c.icon(I_POWER, R::new(r.x + 14.0, r.y, 18.0, r.h), 16.0, th.text2);
    c.text(t("Zenium beenden", "Quit Zenium"), R::new(r.x + 46.0, r.y, r.w - 60.0, r.h), 14.0, 400, th.text2, Align::Left);

    // Meldung unten mittig über der Seite
    if !u.notice.is_empty() {
        let tw = (c.text_width(&u.notice, 13.0, 400) + 40.0).min(CW);
        let r = R::new(CX + (CW - tw) / 2.0, vh - 60.0, tw, 40.0);
        for i in (1..=4).rev() {
            let e = i as f32 * 1.5;
            c.fill_round(R::new(r.x - e, r.y - e + 2.0, r.w + 2.0 * e, r.h + 2.0 * e), 8.0 + e, rgba(0x000000, 0.04));
        }
        c.fill_round(r, 8.0, if th.dark { crate::draw::rgb(0x2C2C2C) } else { crate::draw::rgb(0xFFFFFF) });
        c.stroke_round(r, 8.0, th.card_border, 1.0);
        c.text(&u.notice, R::new(r.x + 20.0, r.y, r.w - 40.0, r.h), 13.0, 400, th.text, Align::Center);
    }

    (p.widgets, content_h, p.sources)
}

// ------------------------------------------------------------ Bedienung

fn scale(h: HWND) -> f32 {
    unsafe { GetDpiForWindow(h).max(96) as f32 / 96.0 }
}

fn view_height(h: HWND) -> f32 {
    let mut rc = RECT::default();
    unsafe {
        let _ = GetClientRect(h, &mut rc);
    }
    (rc.bottom - rc.top) as f32 / scale(h)
}

fn pos(h: HWND, lp: LPARAM) -> (f32, f32) {
    let s = scale(h);
    ((lp.0 & 0xFFFF) as i16 as f32 / s, ((lp.0 >> 16) & 0xFFFF) as i16 as f32 / s)
}

fn hit(x: f32, y: f32) -> u32 {
    UI.with(|u| u.borrow().widgets.iter().rev().find(|(_, r)| r.contains(x, y)).map(|(id, _)| *id).unwrap_or(0))
}

fn widget_rect(id: u32) -> Option<R> {
    UI.with(|u| u.borrow().widgets.iter().find(|(i, _)| *i == id).map(|(_, r)| *r))
}

fn slider_value(id: u32, x: f32, save: bool) {
    let Some(r) = widget_rect(id) else { return };
    let v = ((x - (r.x + 10.0)) / (r.w - 20.0)).clamp(0.0, 1.0);
    match id {
        W_G_GLASS => zenium_glass::set_glass((10.0 + v * 90.0).round() as u8, save),
        W_G_TINT => zenium_glass::set_tint((v * 100.0).round() as u8, save),
        _ => {}
    }
}

fn set_page(p: Page) {
    UI.with(|u| u.borrow_mut().page = p);
}

fn click(id: u32) {
    let g = UI.with(|u| u.borrow().glass.as_ref().map(|v| v.cfg.clone()));
    match id {
        W_NAV_GLASS => set_page(Page::Glass),
        W_NAV_MEDIA => set_page(Page::Media),
        W_NAV_GENERAL => set_page(Page::General),
        W_QUIT | W_A_QUIT => crate::quit(),

        W_G_ENABLE => zenium_glass::toggle_enabled(),
        W_G_START_ONLY => zenium_glass::set_start_only(!g.map(|c| c.start_only).unwrap_or(false)),
        W_G_ACRYLIC | W_G_CLEAR => zenium_glass::set_acrylic(id == W_G_ACRYLIC),
        W_G_PICK => zenium_glass::pick_color(),
        W_G_LAUNCH => zenium_glass::set_launch_helium(!g.map(|c| c.launch_helium).unwrap_or(false)),
        W_G_SHORTCUTS => zenium_glass::set_shortcuts(!g.map(|c| c.shortcuts).unwrap_or(false)),
        W_G_PATH => zenium_glass::browse_helium_path(hwnd()),
        W_G_STATUS => zenium_glass::status_action(),
        W_G_CLASSIC | W_G_WINDHAWK => zenium_glass::set_windhawk(id == W_G_WINDHAWK),
        W_G_WH_COPY => zenium_glass::copy_mod_code(hwnd()),
        W_G_WH_SITE => zenium_glass::open_windhawk_site(),
        W_G_MODE_INFO => {
            MODE_INFO.with(|m| m.set(!m.get()));
            invalidate();
        }

        W_M_ENABLE => zenium_media::update(|s| s.enabled = !s.enabled),
        W_M_HIDE => zenium_media::update(|s| s.hide_when_no_media = !s.hide_when_no_media),
        W_M_SKIP => zenium_media::update(|s| s.show_skip_buttons = !s.show_skip_buttons),
        W_M_COMPACT => zenium_media::update(|s| s.compact = !s.compact),
        W_M_COLOR => zenium_media::update(|s| s.match_bar_color = !s.match_bar_color),
        W_M_WIDTH => zenium_media::update(|s| s.auto_width = !s.auto_width),
        W_M_MULTI => zenium_media::update(|s| s.multi_source = !s.multi_source),
        W_M_FALLBACK => zenium_media::update(|s| s.top_fallback = !s.top_fallback),
        W_M_EDIT => {
            if zenium_media::toggle_edit() {
                notice(t("Player in Helium ziehen. Rechter Rand ändert die Breite, dann „Fertig“.", "Drag the player inside Helium. The right edge changes the width, then click “Done”."));
            }
        }
        id if id >= W_M_SOURCE => {
            let src = UI.with(|u| u.borrow().sources.get((id - W_M_SOURCE) as usize).cloned());
            if let Some(src) = src {
                zenium_media::update(|s| s.media_source_contains = vec![src]);
            }
        }

        W_A_AUTOSTART => {
            let on = !system::autostart_enabled();
            system::set_autostart(on);
            notice(if on { t("Zenium startet jetzt mit Windows.", "Zenium now starts with Windows.") } else { t("Zenium startet nicht mehr mit Windows.", "Zenium no longer starts with Windows.") });
        }
        W_A_FOLDER => system::open_settings_folder(),
        W_A_LANG_AUTO | W_A_LANG_DE | W_A_LANG_EN => {
            let l = match id {
                W_A_LANG_DE => system::Lang::De,
                W_A_LANG_EN => system::Lang::En,
                _ => system::Lang::Auto,
            };
            system::save_lang(l);
            crate::i18n::set(l);
            // Player und Tray in der neuen Sprache neu zeichnen
            zenium_media::update(|_| {});
            crate::module_changed();
        }
        W_A_RELOAD => {
            zenium_glass::reload();
            zenium_media::reload();
            notice(t("Einstellungen neu geladen.", "Settings reloaded."));
        }
        _ => {}
    }
    refresh_views();
    invalidate();
}

/// Momentaufnahmen der Module holen (zum Zeichnen). Ist ein Modul gerade beschäftigt,
/// bleibt die letzte Aufnahme stehen.
pub fn refresh_views() {
    let g = zenium_glass::view();
    let m = zenium_media::view();
    UI.with(|u| {
        if let Ok(mut u) = u.try_borrow_mut() {
            if g.is_some() {
                u.glass = g;
            }
            if m.is_some() {
                u.media = m;
            }
        }
    });
}

fn scroll_by(h: HWND, d: f32) {
    let vh = view_height(h);
    let changed = UI.with(|u| {
        let mut u = u.borrow_mut();
        let i = u.page.idx();
        let max = (u.content_h - vh).max(0.0);
        let old = u.scroll[i];
        u.scroll[i] = (old + d).clamp(0.0, max);
        u.scroll[i] != old
    });
    if changed {
        invalidate();
    }
}

unsafe extern "system" fn proc_(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_ERASEBKGND => LRESULT(1),
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            BeginPaint(h, &mut ps);
            refresh_views();
            let autostart = system::autostart_enabled();
            let vh = view_height(h);
            UI.with(|u| {
                let Ok(mut u) = u.try_borrow_mut() else { return };
                if u.canvas.is_none() {
                    u.canvas = Canvas::new(h, GetDpiForWindow(h).max(96));
                }
                if let Some(c) = u.canvas.take() {
                    // Scrollposition begrenzen (Inhalt kann kürzer geworden sein)
                    let i = u.page.idx();
                    let max = (u.content_h - vh).max(0.0);
                    u.scroll[i] = u.scroll[i].min(max);
                    let (ws, ch, src) = paint(&c, &u, autostart, vh);
                    if c.end() {
                        u.canvas = Some(c);
                    }
                    u.widgets = ws;
                    u.content_h = ch;
                    u.sources = src;
                }
            });
            let _ = EndPaint(h, &ps);
            LRESULT(0)
        }
        WM_SIZE => {
            UI.with(|u| {
                if let Some(c) = u.borrow().canvas.as_ref() {
                    c.resize((lp.0 & 0xFFFF) as u32, ((lp.0 >> 16) & 0xFFFF) as u32);
                }
            });
            invalidate();
            LRESULT(0)
        }
        WM_DPICHANGED => {
            let r = &*(lp.0 as *const RECT);
            UI.with(|u| {
                if let Some(c) = u.borrow().canvas.as_ref() {
                    c.set_dpi((wp.0 & 0xFFFF) as u32);
                }
            });
            let _ = SetWindowPos(h, None, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE);
            LRESULT(0)
        }
        WM_TIMER if wp.0 == T_NOTICE => {
            let _ = KillTimer(h, T_NOTICE);
            UI.with(|u| {
                let mut u = u.borrow_mut();
                if u.notice_until.map(|t| Instant::now() + Duration::from_millis(50) >= t).unwrap_or(true) {
                    u.notice.clear();
                    u.notice_until = None;
                }
            });
            invalidate();
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let (x, y) = pos(h, lp);
            let drag = UI.with(|u| u.borrow().drag);
            if drag != 0 {
                slider_value(drag, x, false);
                return LRESULT(0);
            }
            let id = hit(x, y);
            let (changed, track) = UI.with(|u| {
                let mut u = u.borrow_mut();
                let ch = u.hover != id;
                u.hover = id;
                let tr = !u.tracking;
                u.tracking = true;
                (ch, tr)
            });
            if track {
                let mut t = TRACKMOUSEEVENT { cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: h, dwHoverTime: 0 };
                let _ = TrackMouseEvent(&mut t);
            }
            if changed {
                invalidate();
            }
            LRESULT(0)
        }
        0x02A3 => {
            // WM_MOUSELEAVE
            UI.with(|u| {
                let mut u = u.borrow_mut();
                u.tracking = false;
                u.hover = 0;
            });
            invalidate();
            LRESULT(0)
        }
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
            let (x, y) = pos(h, lp);
            let id = hit(x, y);
            let is_slider = SLIDERS.contains(&id);
            UI.with(|u| {
                let mut u = u.borrow_mut();
                u.pressed = id;
                u.hover = id;
                if is_slider {
                    u.drag = id;
                }
            });
            if id != 0 {
                SetCapture(h);
            }
            if is_slider {
                slider_value(id, x, false);
            }
            invalidate();
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let (x, y) = pos(h, lp);
            let (pressed, drag) = UI.with(|u| {
                let mut u = u.borrow_mut();
                let r = (u.pressed, u.drag);
                u.pressed = 0;
                u.drag = 0;
                r
            });
            let _ = ReleaseCapture();
            if drag != 0 {
                slider_value(drag, x, true);
            } else if pressed != 0 && hit(x, y) == pressed {
                click(pressed);
            }
            invalidate();
            LRESULT(0)
        }
        WM_CAPTURECHANGED => {
            let drag = UI.with(|u| {
                let mut u = u.borrow_mut();
                u.pressed = 0;
                std::mem::replace(&mut u.drag, 0)
            });
            if drag != 0 {
                // Regler losgelassen außerhalb des Fensters: aktuellen Wert speichern.
                if let Some(v) = zenium_glass::view() {
                    zenium_glass::set_glass(v.cfg.glass, true);
                }
            }
            invalidate();
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            // Über einem Schieberegler: in 5-%-Schritten, sonst Seite scrollen.
            let mut pt = POINT { x: (lp.0 & 0xFFFF) as i16 as i32, y: ((lp.0 >> 16) & 0xFFFF) as i16 as i32 };
            let _ = ScreenToClient(h, &mut pt);
            let s = scale(h);
            let id = hit(pt.x as f32 / s, pt.y as f32 / s);
            let delta = ((wp.0 >> 16) & 0xFFFF) as i16 as f32 / 120.0;
            if SLIDERS.contains(&id) {
                if let Some(v) = zenium_glass::view() {
                    let d = if delta > 0.0 { 5 } else { -5 };
                    if id == W_G_GLASS {
                        zenium_glass::set_glass((v.cfg.glass as i32 + d).clamp(10, 100) as u8, true);
                    } else {
                        zenium_glass::set_tint((v.cfg.tint as i32 + d).clamp(0, 100) as u8, true);
                    }
                }
            } else {
                scroll_by(h, -delta * 64.0);
            }
            LRESULT(0)
        }
        WM_KEYDOWN => {
            match VIRTUAL_KEY(wp.0 as u16) {
                VK_ESCAPE => hide(),
                VK_DOWN => scroll_by(h, 40.0),
                VK_UP => scroll_by(h, -40.0),
                VK_NEXT => scroll_by(h, 300.0),
                VK_PRIOR => scroll_by(h, -300.0),
                VK_HOME => scroll_by(h, -100000.0),
                VK_END => scroll_by(h, 100000.0),
                _ => {}
            }
            LRESULT(0)
        }
        WM_SETTINGCHANGE => {
            let p = windows::core::PCWSTR(lp.0 as *const u16);
            if !p.is_null() && p.to_string().unwrap_or_default() == "ImmersiveColorSet" {
                theme_changed();
            }
            DefWindowProcW(h, msg, wp, lp)
        }
        WM_DWMCOLORIZATIONCOLORCHANGED => {
            theme_changed();
            DefWindowProcW(h, msg, wp, lp)
        }
        WM_CLOSE => {
            // Schließen = Fenster weg, Zenium läuft im Infobereich weiter.
            hide();
            LRESULT(0)
        }
        WM_DESTROY => {
            UI.with(|u| {
                let mut u = u.borrow_mut();
                u.hwnd = HWND(std::ptr::null_mut());
                u.canvas = None;
                u.widgets.clear();
                u.hover = 0;
                u.pressed = 0;
                u.drag = 0;
                u.tracking = false;
            });
            LRESULT(0)
        }
        _ => DefWindowProcW(h, msg, wp, lp),
    }
}
