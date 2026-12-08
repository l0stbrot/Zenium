// Verfolgt das Helium-Fenster, an das der Player geheftet wird: Position, Minimieren,
// Vollbild, virtuelle Desktops. Nutzt WinEvent-Hooks, damit der Player sofort mitläuft.
// Die Hooks kommen im Hauptthread an (Nachrichtenschleife). Sie merken sich nur das Ziel
// und schicken eine zusammengefasste "bitte aktualisieren"-Nachricht.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use windows::Win32::Foundation::*;
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::mainwin::{self, Verdict};
use crate::win;

pub const WM_TRACK_UPDATE: u32 = WM_APP + 10;
/// Hauptfenster-Prüfung für ein Helium-Fenster ist fertig.
pub const WM_TRACK_VERIFIED: u32 = WM_APP + 11;

static TARGET: AtomicIsize = AtomicIsize::new(0);
static NOTIFY: AtomicIsize = AtomicIsize::new(0);
static PENDING: AtomicBool = AtomicBool::new(false);
static FOREGROUND: AtomicBool = AtomicBool::new(false);
/// Helium-Fenster, das den Fokus bekam, dessen Prüfung aber noch läuft: wird Ziel, sobald es
/// als Hauptfenster bestätigt ist (und dann noch vorne ist).
static WAIT_FG: AtomicIsize = AtomicIsize::new(0);

/// Hat seit der letzten Abfrage ein anderes Fenster den Fokus bekommen?
pub fn take_foreground_changed() -> bool {
    FOREGROUND.swap(false, Ordering::Relaxed)
}

thread_local! {
    static PIDS: RefCell<HashMap<u32, bool>> = RefCell::new(HashMap::new());
    static CONTAINS: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    static HOOKS: RefCell<Vec<HWINEVENTHOOK>> = const { RefCell::new(Vec::new()) };
    // Positions-Hook nur für den Prozess des Ziel-Fensters: (pid, Hook). Systemweit käme jede
    // Maus- und Cursorbewegung jedes Programms an.
    static LOC_HOOK: std::cell::Cell<(u32, isize)> = const { std::cell::Cell::new((0, 0)) };
    // Für denselben Prozess: Elemente erscheinen/verschwinden/ordnen sich neu (Tab dazu/weg).
    static ELEM_HOOK: std::cell::Cell<isize> = const { std::cell::Cell::new(0) };
}

const CONTENT_CLASS: &str = "Chrome_RenderWidgetHostHWND";

pub fn target() -> HWND {
    win::hwnd(TARGET.load(Ordering::Relaxed))
}

fn set_target(h: HWND) {
    TARGET.store(h.0 as isize, Ordering::Relaxed);
    let mut pid = 0u32;
    if !h.is_invalid() {
        unsafe { GetWindowThreadProcessId(h, Some(&mut pid)) };
    }
    hook_location(pid);
}

fn hook_location(pid: u32) {
    let (cur, hook) = LOC_HOOK.with(|c| c.get());
    if cur == pid && (pid == 0 || hook != 0) {
        return;
    }
    if hook != 0 {
        unsafe {
            let _ = UnhookWinEvent(HWINEVENTHOOK(hook as *mut _));
        }
    }
    let eh = ELEM_HOOK.with(|c| c.replace(0));
    if eh != 0 {
        unsafe {
            let _ = UnhookWinEvent(HWINEVENTHOOK(eh as *mut _));
        }
    }
    if pid != 0 {
        let h = unsafe { SetWinEventHook(EVENT_OBJECT_CREATE, EVENT_OBJECT_REORDER, None, Some(on_elem), pid, 0, WINEVENT_OUTOFCONTEXT) };
        if !h.is_invalid() {
            ELEM_HOOK.with(|c| c.set(h.0 as isize));
        }
    }
    let mut new = 0isize;
    if pid != 0 {
        let h = unsafe {
            SetWinEventHook(EVENT_OBJECT_LOCATIONCHANGE, EVENT_OBJECT_LOCATIONCHANGE, None, Some(on_event), pid, 0, WINEVENT_OUTOFCONTEXT)
        };
        if !h.is_invalid() {
            new = h.0 as isize;
        }
    }
    LOC_HOOK.with(|c| c.set((pid, new)));
}

/// Wird vom Hauptfenster aufgerufen, bevor es die Aktualisierung ausführt.
pub fn clear_pending() {
    PENDING.store(false, Ordering::Relaxed);
}

fn changed() {
    if !PENDING.swap(true, Ordering::Relaxed) {
        unsafe {
            let _ = PostMessageW(win::hwnd(NOTIFY.load(Ordering::Relaxed)), WM_TRACK_UPDATE, WPARAM(0), LPARAM(0));
        }
    }
}

pub fn set_contains(v: Vec<String>) {
    CONTAINS.with(|c| *c.borrow_mut() = v.into_iter().map(|s| s.to_lowercase()).collect());
    PIDS.with(|p| p.borrow_mut().clear());
}

pub fn start(notify: HWND, contains: Vec<String>) {
    NOTIFY.store(notify.0 as isize, Ordering::Relaxed);
    mainwin::set_notify(notify, WM_TRACK_VERIFIED);
    set_contains(contains);
    for (a, b) in [
        (EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND),
        (EVENT_SYSTEM_MINIMIZESTART, EVENT_SYSTEM_MINIMIZEEND),
        (EVENT_OBJECT_DESTROY, EVENT_OBJECT_HIDE),
        (EVENT_OBJECT_CLOAKED, EVENT_OBJECT_UNCLOAKED),
    ] {
        let h = unsafe { SetWinEventHook(a, b, None, Some(on_event), 0, 0, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS) };
        if !h.is_invalid() {
            HOOKS.with(|v| v.borrow_mut().push(h));
        }
    }
    pick();
}

pub fn stop() {
    hook_location(0);
    HOOKS.with(|v| {
        for h in v.borrow_mut().drain(..) {
            unsafe {
                let _ = UnhookWinEvent(h);
            }
        }
    });
}

/// Ereignisse an Bedienelementen in Heliums Fenster (nicht in der Seite): Tab geöffnet, geschlossen,
/// verschoben, Tab-Animation. Weckt nur die Tab-Suche (die fasst Ereignisse selbst zusammen).
unsafe extern "system" fn on_elem(_: HWINEVENTHOOK, _ev: u32, h: HWND, id_object: i32, id_child: i32, _: u32, _: u32) {
    if id_object == OBJID_WINDOW.0 && id_child == 0 {
        return; // ganze Fenster: erledigt on_event
    }
    if !h.is_invalid() && h == target() {
        crate::tabs::poke();
    }
}

unsafe extern "system" fn on_event(_: HWINEVENTHOOK, ev: u32, h: HWND, id_object: i32, id_child: i32, _: u32, _: u32) {
    // Bewegt sich ein Bedienelement in Heliums Fenster (Tab-Animation), Tabs neu lesen.
    if ev == EVENT_OBJECT_LOCATIONCHANGE && id_object != OBJID_WINDOW.0 && id_object != OBJID_CARET.0 && id_object != OBJID_CURSOR.0 && !h.is_invalid() && h == target() {
        crate::tabs::poke();
        return;
    }
    // Nur Ereignisse, die ganze Fenster betreffen (nicht Cursor, Caret, Steuerelemente).
    if id_object != OBJID_WINDOW.0 || id_child != 0 || h.is_invalid() {
        return;
    }
    let t = target();
    match ev {
        EVENT_OBJECT_LOCATIONCHANGE => {
            if t.is_invalid() {
                return;
            }
            if h == t || is_content_child(h, t) {
                changed();
            }
        }
        EVENT_SYSTEM_FOREGROUND => {
            FOREGROUND.store(true, Ordering::Relaxed);
            // Wechselt der Nutzer in ein anderes Helium-Hauptfenster, wandert der Player mit. Popups
            // von Erweiterungen (Bitwarden …) und App-Fenster nicht: die haben keine Tableiste.
            WAIT_FG.store(0, Ordering::Relaxed);
            if h != t && is_main(h) {
                match mainwin::verdict(h) {
                    Verdict::Main => set_target(h),
                    Verdict::Unknown => WAIT_FG.store(h.0 as isize, Ordering::Relaxed),
                    Verdict::NotMain => {}
                }
            }
            changed(); // aktiv/inaktiv kann die Farbe der Tableiste ändern
        }
        EVENT_OBJECT_DESTROY | EVENT_OBJECT_HIDE => {
            if h == t {
                pick();
                changed();
            } else if ev == EVENT_OBJECT_HIDE && is_content_child(h, t) {
                changed();
            }
        }
        EVENT_OBJECT_SHOW => {
            if t.is_invalid() && is_main(h) {
                pick();
                changed();
            } else if is_content_child(h, t) {
                changed(); // Tabwechsel
            }
        }
        _ => {
            // Minimieren, Wiederherstellen, Desktop-Wechsel
            if h == t {
                changed();
            }
        }
    }
}

/// Inhaltsbereich (Seite) im aktuellen Helium-Fenster: ändert sich, wenn die Tableiste breiter/schmaler wird.
fn is_content_child(h: HWND, t: HWND) -> bool {
    !t.is_invalid() && h != t && unsafe { GetAncestor(h, GA_ROOT) } == t && win::class_name(h) == CONTENT_CLASS
}

/// Regelmäßig aufgerufen, falls ein Ereignis verloren ging (z. B. Helium neu gestartet).
pub fn refresh() {
    let t = target();
    if t.is_invalid() || unsafe { !IsWindow(t).as_bool() || !IsWindowVisible(t).as_bool() } || mainwin::known(t) == Verdict::NotMain {
        pick();
    }
}

/// Eine Hauptfenster-Prüfung ist fertig (Meldung aus dem Prüf-Thread, im Hauptthread).
pub fn on_verified() {
    let t = target();
    // Fokus ging an ein Helium-Fenster, das jetzt als Hauptfenster bestätigt ist.
    let w = win::hwnd(WAIT_FG.load(Ordering::Relaxed));
    if !w.is_invalid() && mainwin::known(w) != Verdict::Unknown {
        WAIT_FG.store(0, Ordering::Relaxed);
        if w != t && mainwin::known(w) == Verdict::Main && unsafe { GetForegroundWindow() } == w && is_main(w) {
            set_target(w);
            changed();
            return;
        }
    }
    // Aktuelles Ziel ist doch kein Hauptfenster (z. B. beim Start war nur ein Popup oben): neu wählen.
    // Ebenso, wenn noch keins da ist oder ein ungeprüftes Ziel inzwischen ein bestätigtes Hauptfenster
    // vor sich hat.
    if t.is_invalid() || mainwin::known(t) != Verdict::Main {
        pick();
        if target() != t {
            changed();
        }
    }
}

fn pick() {
    // EnumWindows liefert in Z-Reihenfolge, oberstes zuerst: das zuletzt benutzte Helium-Fenster gewinnt.
    let mut found: Vec<HWND> = Vec::new();
    unsafe extern "system" fn cb(h: HWND, l: LPARAM) -> BOOL {
        if is_main(h) {
            (*(l.0 as *mut Vec<HWND>)).push(h);
        }
        TRUE
    }
    unsafe {
        let _ = EnumWindows(Some(cb), LPARAM(&mut found as *mut _ as isize));
    }
    // Fenster ohne Tableiste (Erweiterungs-Popups, App-Fenster) fallen raus. Bestätigte
    // Hauptfenster vor noch ungeprüften; sichtbare vor minimierten.
    let checked: Vec<(HWND, Verdict)> = found.iter().map(|&h| (h, mainwin::verdict(h))).filter(|x| x.1 != Verdict::NotMain).collect();
    let open = |v: Verdict| checked.iter().find(|x| x.1 == v && unsafe { !IsIconic(x.0).as_bool() }).map(|x| x.0);
    let t = open(Verdict::Main)
        .or_else(|| open(Verdict::Unknown))
        .or_else(|| checked.first().map(|x| x.0))
        .unwrap_or_default();
    set_target(t);
}

fn is_helium(h: HWND) -> bool {
    let mut pid = 0u32;
    unsafe { GetWindowThreadProcessId(h, Some(&mut pid)) };
    if pid == 0 {
        return false;
    }
    if let Some(k) = PIDS.with(|p| p.borrow().get(&pid).copied()) {
        return k;
    }
    let path = win::process_path(pid).unwrap_or_default().to_lowercase();
    let m = CONTAINS.with(|c| c.borrow().iter().any(|s| !s.is_empty() && path.contains(s.as_str())));
    PIDS.with(|p| {
        let mut p = p.borrow_mut();
        if p.len() > 500 {
            p.clear();
        }
        p.insert(pid, m);
    });
    m
}

/// Hauptfenster des Browsers, keine Menüs, Popups, Bild-im-Bild oder Tooltips.
fn is_main(h: HWND) -> bool {
    unsafe {
        if !IsWindowVisible(h).as_bool() {
            return false;
        }
        if GetWindow(h, GW_OWNER).map(|o| !o.is_invalid()).unwrap_or(false) {
            return false;
        }
    }
    if win::class_name(h) != "Chrome_WidgetWin_1" {
        return false;
    }
    let ex = win::ex_style(h);
    if ex & (WS_EX_TOOLWINDOW.0 | WS_EX_TOPMOST.0) as isize != 0 {
        return false;
    }
    if win::style(h) & WS_THICKFRAME.0 as isize == 0 && !win::is_fullscreen(h) {
        return false;
    }
    if unsafe { !IsIconic(h).as_bool() } {
        // In DIP, nicht in Pixeln: bei 150 % Skalierung ist ein 380 DIP schmales Erweiterungs-Popup
        // (Bitwarden) 570 Pixel breit und ging früher als Hauptfenster durch.
        let r = win::frame_bounds(h);
        let sc = win::dpi_scale(h);
        if ((r.right - r.left) as f64) < 450.0 * sc || ((r.bottom - r.top) as f64) < 300.0 * sc {
            return false;
        }
    }
    is_helium(h)
}
