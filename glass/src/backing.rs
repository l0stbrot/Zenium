// Unsichtbare Ebene direkt hinter jedem Helium-Fenster.
// Durch die per Farbschlüssel durchsichtigen Stellen gehen Mausklicks normalerweise
// "durch" Helium hindurch. Diese Ebene (Deckkraft 1/255, praktisch unsichtbar) fängt sie
// auf, fragt Helium per WM_NCHITTEST, was an dieser Stelle wäre (Titelleiste, Rand,
// Fensterknopf), und startet dann bei Helium das Verschieben bzw. Größe ändern.
//
// Ziehen und Ablegen (OLE-Drag&Drop: Lesezeichen in Ordner, Links, Dateien) läuft nicht über
// Mausnachrichten, die man weiterreichen könnte. Windows sucht das Ziel selbst mit
// WindowFromPoint, und an den durchsichtigen Stellen ist das diese Ebene statt Helium. Deshalb
// ist hier ein Drop-Ziel angemeldet, das nur eines tut: Sobald ein Ziehvorgang über die Ebene
// kommt, wird Helium bis zum Loslassen der Maustaste ganz deckend (Farbschlüssel aus). Ab der
// nächsten Mausbewegung bekommt Helium den Ziehvorgang selbst, überall.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::ffi::c_void;
use windows::core::w;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::core::implement;
use windows::Win32::System::Com::IDataObject;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Ole::*;
use windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS;
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

pub const WM_SYNC: u32 = WM_APP + 20;
/// Bitte die Helium-Fenster neu prüfen (neues Fenster im Vordergrund, Vollbild an/aus).
pub const WM_RESCAN: u32 = WM_APP + 21;

thread_local! {
    // Helium-Fenster -> (Klick-Ebene in voller Fenstergröße, Glas-Ebene in sichtbarer Größe)
    static MAP: RefCell<HashMap<isize, (isize, isize)>> = RefCell::new(HashMap::new());
    // Milchglas: 0 = klar (nur Tönung), 1 = Unschärfe, 2 = Acrylic
    static BLUR: Cell<u8> = const { Cell::new(2) };
    // Stärke der Glas-Ebene 1..255 (255 = voll). Darunter wird die Glas-Ebene als Ganzes
    // durchscheinend, sodass der scharfe Hintergrund durch das Acrylic hindurch sichtbar wird.
    static GLASS: Cell<u8> = const { Cell::new(255) };
    // Glas-Ebene -> zuletzt gesetzt "abgerundet"
    static ROUND: RefCell<HashMap<isize, bool>> = RefCell::new(HashMap::new());
    static NOTIFY: Cell<isize> = const { Cell::new(0) };
    static PENDING: Cell<bool> = const { Cell::new(false) };
    // Positions-Hook nur für den Helium-Prozess (sonst kommen alle Maus-/Cursor-Bewegungen des Systems an).
    static LOC_HOOK: Cell<(u32, isize)> = const { Cell::new((0, 0)) };
    // Tönung hinter den durchsichtigen Stellen: Farbe (COLORREF) und Deckkraft 1..255.
    static TINT: Cell<(u32, u8)> = const { Cell::new((0, 1)) };
    // Linke Taste wurde an Helium weitergereicht und ist noch gedrückt.
    static FWD: Cell<bool> = const { Cell::new(false) };
    static CLICKS: Cell<u32> = const { Cell::new(0) };
    static LAST: Cell<u32> = const { Cell::new(0) };
    static HOOKS: RefCell<Vec<HWINEVENTHOOK>> = const { RefCell::new(Vec::new()) };
    // Hooks nur für den Helium-Prozess (Position, Zeigen/Verbergen, Cloaked)
    static PID_HOOKS: RefCell<Vec<HWINEVENTHOOK>> = const { RefCell::new(Vec::new()) };
    // Alle Helium-Fenster, bei denen Glas gewünscht ist -> zuletzt Vollbild?
    static WATCH: RefCell<HashMap<isize, bool>> = RefCell::new(HashMap::new());
    static RESCAN_PENDING: Cell<bool> = const { Cell::new(false) };
    // „Nur Startseite“: Helium-Fenster -> Abdeckung hinter dem Seitenbereich.
    static COVERS: RefCell<HashMap<isize, Cover>> = RefCell::new(HashMap::new());
    // Während eines Ziehvorgangs deckend gemachte Helium-Fenster -> ihr Farbschlüssel.
    static DRAG_OPEN: RefCell<HashMap<isize, u32>> = RefCell::new(HashMap::new());
    // Fenster, an dem der Zeitgeber fürs Ende des Ziehvorgangs läuft (0 = keiner).
    static DRAG_TIMER_WND: Cell<isize> = const { Cell::new(0) };
}

/// Deckende Fläche in Leistenfarbe zwischen Helium und Glas, genau hinter den sichtbaren
/// Webseiten. Löcher im Seitenbereich zeigen dann wieder die Leistenfarbe (sieht aus wie ohne
/// Glas), Tableiste und Rand drumherum bleiben Glas. Form = Fensterregion, nur dort zeichnet
/// und klickt das Fenster.
struct Cover {
    w: isize,
    on: bool,
    /// Zuletzt gesetzte Region (Rechtecke relativ zur Abdeckung + Radius), um unnötiges
    /// Neusetzen zu sparen.
    last: Vec<(i32, i32, i32, i32)>,
    radius: i32,
}

/// Klasse der Kindfenster, die Chromium für jede sichtbare Webseite genau über deren Fläche
/// legt (LegacyRenderWidgetHostHWND, für Bedienungshilfen). Gibt es in jedem Layout.
const PAGE_CLASS: &str = "Chrome_RenderWidgetHostHWND";
/// Helium rundet die Seitenfläche mit 8 DIP (frame_corner_radius.cc: GetGenericFrameRadius).
const PAGE_RADIUS_DIP: i32 = 8;

fn hw(v: isize) -> HWND {
    HWND(v as *mut c_void)
}

pub fn init(notify: HWND) {
    NOTIFY.with(|n| n.set(notify.0 as isize));
    unsafe {
        // Für RegisterDragDrop nötig (der Thread ist bereits STA, dann nur ein Zähler mehr).
        let _ = OleInitialize(None);
        let wc = WNDCLASSW {
            style: CS_DBLCLKS,
            lpfnWndProc: Some(backing_proc),
            hInstance: GetModuleHandleW(None).unwrap_or_default().into(),
            lpszClassName: w!("ZeniumGlassBacking"),
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            ..Default::default()
        };
        RegisterClassW(&wc);
        let wc2 = WNDCLASSW {
            style: CS_DBLCLKS,
            lpfnWndProc: Some(cover_proc),
            hInstance: GetModuleHandleW(None).unwrap_or_default().into(),
            lpszClassName: w!("ZeniumGlassCover"),
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            ..Default::default()
        };
        RegisterClassW(&wc2);
        // Systemweit nur seltene Ereignisse. Häufige (Zeigen/Verbergen, Position, Cloaked) kommen
        // nur vom Helium-Prozess (hook_pid), sonst weckt z. B. jeder blinkende Textcursor Zenium.
        for (a, b) in [
            (EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND),
            (EVENT_SYSTEM_MINIMIZESTART, EVENT_SYSTEM_MINIMIZEEND),
        ] {
            let h = SetWinEventHook(a, b, None, Some(on_event), 0, 0, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS);
            if !h.is_invalid() {
                HOOKS.with(|v| v.borrow_mut().push(h));
            }
        }
    }
}

pub fn shutdown() {
    drag_restore_all();
    set_targets(&[], &[], 0, false);
    HOOKS.with(|v| {
        for h in v.borrow_mut().drain(..) {
            unsafe {
                let _ = UnhookWinEvent(h);
            }
        }
    });
}

fn request() {
    if !PENDING.with(|p| p.replace(true)) {
        unsafe {
            let _ = PostMessageW(hw(NOTIFY.with(|n| n.get())), WM_SYNC, WPARAM(0), LPARAM(0));
        }
    }
}

unsafe extern "system" fn on_event(_: HWINEVENTHOOK, ev: u32, h: HWND, id_object: i32, id_child: i32, _: u32, _: u32) {
    if id_object != OBJID_WINDOW.0 || id_child != 0 || h.is_invalid() {
        return;
    }
    let ours = MAP.with(|m| m.borrow().contains_key(&(h.0 as isize)));
    // Fenstertitel geändert (Tabwechsel, Navigation): Startseite ja/nein sofort umschalten,
    // direkt hier statt über die Nachrichtenschlange, damit kein Bild verloren geht.
    if ev == EVENT_OBJECT_NAMECHANGE {
        if ours {
            crate::title_changed(h);
        }
        return;
    }
    // Seitenfläche verschoben, gezeigt oder versteckt (Tabwechsel, Layout, Seitenleiste,
    // Größe): Abdeckung sofort an die neue Fläche anpassen.
    if !ours && matches!(ev, EVENT_OBJECT_LOCATIONCHANGE | EVENT_OBJECT_SHOW | EVENT_OBJECT_HIDE | EVENT_OBJECT_DESTROY)
        && COVERS.with(|c| !c.borrow().is_empty())
        && !is_top_level(h)
        && class_of(h) == PAGE_CLASS
    {
        let root = GetAncestor(h, GA_ROOT);
        if COVERS.with(|c| c.borrow().contains_key(&(root.0 as isize))) {
            update_cover(root);
        }
        return;
    }
    // Vollbild an/aus (Video, F11): Glas für dieses Fenster aussetzen bzw. wieder einschalten.
    if ev == EVENT_OBJECT_LOCATIONCHANGE {
        let id = h.0 as isize;
        if let Some(was) = WATCH.with(|w| w.borrow().get(&id).copied()) {
            let fs = is_fullscreen(h);
            if fs != was {
                WATCH.with(|w| w.borrow_mut().insert(id, fs));
                rescan();
            }
        }
    }
    // Ein anderes Chromium-Fenster kommt nach vorn: vielleicht ein neues Helium-Fenster.
    if ev == EVENT_SYSTEM_FOREGROUND && !ours && class_is_chromium(h) {
        rescan();
    }
    // Helium zeigt ein neues Hauptfenster (kommt nur über den Helium-Hook).
    if ev == EVENT_OBJECT_SHOW && !ours && is_top_level(h) && class_is_chromium(h) {
        rescan();
    }
    if ours && (ev == EVENT_SYSTEM_FOREGROUND || ev == EVENT_SYSTEM_MINIMIZEEND) {
        // Helium kommt nach vorn (z. B. über die Taskleiste): Windows hebt nur Helium an, unsere
        // Ebenen bleiben hinter dem bisherigen Fenster liegen, bis wir sie nachziehen. Bis dahin
        // zeigen die Löcher das andere Programm ohne Glas. Deshalb sofort nachziehen statt erst
        // über die Nachrichtenschlange.
        sync();
    } else if ev == EVENT_SYSTEM_FOREGROUND || ours {
        request();
    }
}

/// Hooks für den Helium-Prozess setzen (oder bei pid 0 entfernen). `titles` = auch
/// Titeländerungen melden (nur für „Nur Startseite“; sonst unnötige Weckrufe).
fn hook_pid(pid: u32, titles: bool) {
    let want = (pid, titles as isize);
    if LOC_HOOK.with(|c| c.get()) == want {
        return;
    }
    PID_HOOKS.with(|v| {
        for h in v.borrow_mut().drain(..) {
            unsafe {
                let _ = UnhookWinEvent(h);
            }
        }
    });
    if pid != 0 {
        for (a, b) in [
            (EVENT_OBJECT_LOCATIONCHANGE, EVENT_OBJECT_LOCATIONCHANGE),
            (EVENT_OBJECT_DESTROY, EVENT_OBJECT_HIDE),
            (EVENT_OBJECT_CLOAKED, EVENT_OBJECT_UNCLOAKED),
        ] {
            let h = unsafe { SetWinEventHook(a, b, None, Some(on_event), pid, 0, WINEVENT_OUTOFCONTEXT) };
            if !h.is_invalid() {
                PID_HOOKS.with(|v| v.borrow_mut().push(h));
            }
        }
        if titles {
            let h = unsafe { SetWinEventHook(EVENT_OBJECT_NAMECHANGE, EVENT_OBJECT_NAMECHANGE, None, Some(on_event), pid, 0, WINEVENT_OUTOFCONTEXT) };
            if !h.is_invalid() {
                PID_HOOKS.with(|v| v.borrow_mut().push(h));
            }
        }
    }
    LOC_HOOK.with(|c| c.set(want));
}

pub(crate) fn rescan() {
    if !RESCAN_PENDING.with(|p| p.replace(true)) {
        unsafe {
            let _ = PostMessageW(hw(NOTIFY.with(|n| n.get())), WM_RESCAN, WPARAM(0), LPARAM(0));
        }
    }
}

/// Vom Host vor dem Neu-Prüfen aufgerufen.
pub fn rescan_done() {
    RESCAN_PENDING.with(|p| p.set(false));
}

fn is_top_level(h: HWND) -> bool {
    unsafe {
        GetAncestor(h, GA_ROOT) == h && GetWindow(h, GW_OWNER).map(|o| o.is_invalid()).unwrap_or(true)
    }
}

fn class_of(h: HWND) -> String {
    let mut buf = [0u16; 64];
    let n = unsafe { GetClassNameW(h, &mut buf) };
    String::from_utf16_lossy(&buf[..n.max(0) as usize])
}

fn class_is_chromium(h: HWND) -> bool {
    let mut buf = [0u16; 32];
    let n = unsafe { GetClassNameW(h, &mut buf) };
    String::from_utf16_lossy(&buf[..n.max(0) as usize]) == "Chrome_WidgetWin_1"
}

/// Vollbild (Video, F11): Fenster deckt den ganzen Monitor ab und ist nicht bloß maximiert.
pub fn is_fullscreen(h: HWND) -> bool {
    unsafe {
        let mut r = RECT::default();
        if DwmGetWindowAttribute(h, DWMWA_EXTENDED_FRAME_BOUNDS, &mut r as *mut _ as *mut c_void, std::mem::size_of::<RECT>() as u32).is_err() {
            let _ = GetWindowRect(h, &mut r);
        }
        let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST), &mut mi);
        let m = mi.rcMonitor;
        let covers = r.left <= m.left && r.top <= m.top && r.right >= m.right && r.bottom >= m.bottom;
        if !covers {
            return false;
        }
        // Maximiert bei automatisch ausgeblendeter Taskleiste ist kein Vollbild.
        let style = GetWindowLongPtrW(h, GWL_STYLE);
        !IsZoomed(h).as_bool() || (style & WS_THICKFRAME.0 as isize) == 0
    }
}

/// Leiste nicht ganz durchsichtig: Die Ebene hinter Helium zeigt die Leistenfarbe mit dieser Deckkraft.
pub fn set_tint(color: COLORREF, alpha: u8) {
    TINT.with(|t| t.set((color.0, alpha)));
    refresh_glass();
}

/// Milchglas-Art: 0 = klar, 1 = Unschärfe, 2 = Acrylic.
pub fn set_blur(mode: u8) {
    BLUR.with(|b| b.set(mode.min(2)));
    refresh_glass();
}

pub fn set_glass(alpha: u8) {
    GLASS.with(|g| g.set(alpha.max(1)));
    refresh_glass();
}

fn refresh_glass() {
    let gs: Vec<isize> = MAP.with(|m| m.borrow().values().map(|v| v.1).collect());
    for g in gs {
        if g != 0 {
            apply_glass_alpha(hw(g));
            apply_accent(hw(g));
        }
    }
}

/// Unter 100 %: Glas-Ebene wird "layered" mit Gesamt-Deckkraft. Bei 100 % wieder normal
/// (so wie v11, wo Acrylic sicher funktioniert hat).
fn apply_glass_alpha(g: HWND) {
    let a = GLASS.with(|c| c.get());
    unsafe {
        let ex = GetWindowLongPtrW(g, GWL_EXSTYLE);
        let layered = WS_EX_LAYERED.0 as isize;
        if a < 255 {
            if ex & layered == 0 {
                SetWindowLongPtrW(g, GWL_EXSTYLE, ex | layered);
            }
            let _ = SetLayeredWindowAttributes(g, COLORREF(0), a, LWA_ALPHA);
        } else if ex & layered != 0 {
            SetWindowLongPtrW(g, GWL_EXSTYLE, ex & !layered);
            let _ = RedrawWindow(g, None, None, RDW_ERASE | RDW_INVALIDATE | RDW_FRAME | RDW_ALLCHILDREN);
        }
    }
}

#[repr(C)]
struct AccentPolicy {
    state: u32,
    flags: u32,
    color: u32,
    anim: u32,
}

#[repr(C)]
struct CompAttrData {
    attrib: u32,
    data: *mut c_void,
    size: usize,
}

type SetWca = unsafe extern "system" fn(HWND, *mut CompAttrData) -> BOOL;

/// Tönung + Unschärfe zeichnet Windows (DWM) selbst hinter die Glas-Ebene:
/// es zeigt alles, was hinter Helium liegt, live und auf der Grafikkarte.
fn apply_accent(g: HWND) {
    let (c, a) = TINT.with(|t| t.get());
    let mode = BLUR.with(|b| b.get());
    // ACCENT_ENABLE_TRANSPARENTGRADIENT = 2, BLURBEHIND = 3, ACRYLICBLURBEHIND = 4
    let state = match mode { 0 => 2, 1 => 3, _ => 4 };
    // Acrylic mit Deckkraft 0 zeigt auf manchen Windows-Versionen Fehler: mindestens 1.
    let a = if mode == 2 { a.max(1) } else { a };
    let mut pol = AccentPolicy { state, flags: 2, color: ((a as u32) << 24) | (c & 0x00FF_FFFF), anim: 0 };
    let mut data = CompAttrData { attrib: 19, data: &mut pol as *mut _ as *mut c_void, size: std::mem::size_of::<AccentPolicy>() };
    unsafe {
        let Ok(user) = GetModuleHandleW(w!("user32.dll")) else { return };
        let Some(f) = windows::Win32::System::LibraryLoader::GetProcAddress(user, windows::core::s!("SetWindowCompositionAttribute")) else { return };
        let f: SetWca = std::mem::transmute(f);
        let _ = f(g, &mut data);
    }
}

/// `layers`: Helium-Fenster, hinter die eine Glas-Ebene gehört. `watch`: alle Helium-Fenster,
/// bei denen Glas gewünscht ist (auch die gerade im Vollbild). `pid`: Helium-Prozess (0 = keiner).
pub fn set_targets(layers: &[HWND], watch: &[HWND], pid: u32, titles: bool) {
    hook_pid(pid, titles);
    // Abdeckungen nur mit „Nur Startseite“ und nur für Fenster mit Glas.
    COVERS.with(|c| {
        let mut c = c.borrow_mut();
        let want: Vec<isize> = if titles { layers.iter().map(|h| h.0 as isize).collect() } else { Vec::new() };
        c.retain(|h, cv| {
            let keep = want.contains(h);
            if !keep {
                if DRAG_TIMER_WND.with(|t| t.get()) == cv.w {
                    drag_restore_all();
                }
                unsafe {
                    let _ = RevokeDragDrop(hw(cv.w));
                    let _ = DestroyWindow(hw(cv.w));
                }
            }
            keep
        });
        for h in want {
            if !c.contains_key(&h) {
                if let Some(w) = create_cover(hw(h)) {
                    c.insert(h, Cover { w: w.0 as isize, on: false, last: Vec::new(), radius: -1 });
                }
            }
        }
    });
    WATCH.with(|w| {
        let mut w = w.borrow_mut();
        let ids: Vec<isize> = watch.iter().map(|h| h.0 as isize).collect();
        w.retain(|h, _| ids.contains(h));
        for h in watch {
            w.entry(h.0 as isize).or_insert_with(|| is_fullscreen(*h));
        }
    });
    let want: Vec<isize> = layers.iter().map(|h| h.0 as isize).collect();
    MAP.with(|m| {
        let mut m = m.borrow_mut();
        m.retain(|h, (b, g)| {
            let keep = want.contains(h);
            if !keep {
                destroy_pair(*b, *g);
            }
            keep
        });
        for h in &want {
            if !m.contains_key(h) {
                if let Some(pair) = create(hw(*h)) {
                    m.insert(*h, pair);
                }
            }
        }
    });
    sync();
}

fn create_cover(target: HWND) -> Option<HWND> {
    unsafe {
        let c = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            w!("ZeniumGlassCover"),
            w!(""),
            WS_POPUP,
            0, 0, 0, 0,
            None,
            None,
            GetModuleHandleW(None).unwrap_or_default(),
            None,
        )
        .ok()?;
        SetWindowLongPtrW(c, GWLP_USERDATA, target.0 as isize);
        register_drop(c);
        let none: u32 = 0xFFFF_FFFE;
        let _ = DwmSetWindowAttribute(c, DWMWA_BORDER_COLOR, &none as *const _ as *const c_void, 4);
        // Leere Region: unsichtbar, bis eine Seite abgedeckt werden soll.
        let _ = SetWindowRgn(c, CreateRectRgn(0, 0, 0, 0), false);
        Some(c)
    }
}

/// Abdeckung hinter der Seite an (Seitenbereich deckend) oder aus (Glas).
pub fn set_cover(target: HWND, on: bool) {
    let ch = COVERS.with(|c| {
        c.borrow_mut().get_mut(&(target.0 as isize)).map(|cv| std::mem::replace(&mut cv.on, on) != on).unwrap_or(false)
    });
    if ch {
        update_cover(target);
    }
}

fn cover_of(target: HWND) -> HWND {
    COVERS.with(|c| c.borrow().get(&(target.0 as isize)).map(|cv| hw(cv.w)).unwrap_or_default())
}

/// Region der Abdeckung = sichtbare Seitenflächen (abgerundet), relativ zum sichtbaren Rahmen.
fn update_cover(target: HWND) {
    let Some((w, on, last, radius)) = COVERS.with(|c| c.borrow().get(&(target.0 as isize)).map(|cv| (hw(cv.w), cv.on, cv.last.clone(), cv.radius))) else { return };
    let mut rects: Vec<(i32, i32, i32, i32)> = Vec::new();
    let mut rad = 0;
    if on {
        unsafe {
            let mut f = RECT::default();
            if DwmGetWindowAttribute(target, DWMWA_EXTENDED_FRAME_BOUNDS, &mut f as *mut _ as *mut c_void, std::mem::size_of::<RECT>() as u32).is_err() {
                let _ = GetWindowRect(target, &mut f);
            }
            let mut found: Vec<RECT> = Vec::new();
            unsafe extern "system" fn cb(h: HWND, l: LPARAM) -> BOOL {
                if IsWindowVisible(h).as_bool() && class_of(h) == PAGE_CLASS {
                    let mut r = RECT::default();
                    if GetWindowRect(h, &mut r).is_ok() && r.right > r.left && r.bottom > r.top {
                        (*(l.0 as *mut Vec<RECT>)).push(r);
                    }
                }
                TRUE
            }
            let _ = EnumChildWindows(target, Some(cb), LPARAM(&mut found as *mut _ as isize));
            for r in found {
                rects.push((r.left - f.left, r.top - f.top, r.right - f.left, r.bottom - f.top));
            }
            rects.sort();
            let dpi = windows::Win32::UI::HiDpi::GetDpiForWindow(target).max(96) as i32;
            rad = PAGE_RADIUS_DIP * dpi / 96;
        }
    }
    if rects == last && rad == radius {
        return;
    }
    COVERS.with(|c| {
        if let Some(cv) = c.borrow_mut().get_mut(&(target.0 as isize)) {
            cv.last = rects.clone();
            cv.radius = rad;
        }
    });
    unsafe {
        let rgn = CreateRectRgn(0, 0, 0, 0);
        for (l, t, r, b) in &rects {
            let part = CreateRoundRectRgn(*l, *t, *r + 1, *b + 1, rad * 2, rad * 2);
            let _ = CombineRgn(rgn, rgn, part, RGN_OR);
            let _ = DeleteObject(part);
        }
        // Region gehört danach Windows. Neu zeichnen, damit die Fläche sofort in Leistenfarbe steht.
        let _ = SetWindowRgn(w, rgn, true);
    }
}

fn destroy_pair(b: isize, g: isize) {
    ROUND.with(|r| r.borrow_mut().remove(&g));
    for w in [b, g] {
        if w != 0 && DRAG_TIMER_WND.with(|c| c.get()) == w {
            drag_restore_all();
        }
    }
    unsafe {
        let _ = RevokeDragDrop(hw(g));
        let _ = RevokeDragDrop(hw(b));
        let _ = DestroyWindow(hw(g));
        let _ = DestroyWindow(hw(b));
    }
}

fn create(target: HWND) -> Option<(isize, isize)> {
    let b = create_click_layer(target)?;
    let g = create_glass(target);
    Some((b.0 as isize, g.map(|g| g.0 as isize).unwrap_or(0)))
}

/// Glas-Ebene: genau so groß wie der sichtbare Helium-Rahmen (ohne die unsichtbaren
/// Windows-Randzonen), damit außerhalb von Helium kein zusätzlicher dunkler Rand entsteht.
fn create_glass(target: HWND) -> Option<HWND> {
    unsafe {
        let g = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            w!("ZeniumGlassBacking"),
            w!(""),
            WS_POPUP,
            0, 0, 0, 0,
            None,
            None,
            GetModuleHandleW(None).unwrap_or_default(),
            None,
        )
        .ok()?;
        SetWindowLongPtrW(g, GWLP_USERDATA, target.0 as isize);
        register_drop(g);
        // Kein heller Windows-11-Rahmen um die Glas-Ebene.
        let none: u32 = 0xFFFF_FFFE;
        let _ = DwmSetWindowAttribute(g, DWMWA_BORDER_COLOR, &none as *const _ as *const c_void, 4);
        apply_glass_alpha(g);
        apply_accent(g);
        Some(g)
    }
}

/// Klick-Ebene: volle Fenstergröße inkl. unsichtbarer Randzonen (zum Größe ändern),
/// Deckkraft 1/255, also unsichtbar, bekommt aber Mausklicks.
fn create_click_layer(target: HWND) -> Option<HWND> {
    unsafe {
        let b = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            w!("ZeniumGlassBacking"),
            w!(""),
            WS_POPUP,
            0,
            0,
            0,
            0,
            None,
            None,
            GetModuleHandleW(None).unwrap_or_default(),
            None,
        )
        .ok()?;
        // Deckkraft 1 statt 0: bei 0 bekäme das Fenster keine Mausklicks.
        let _ = SetLayeredWindowAttributes(b, COLORREF(0), 1, LWA_ALPHA);
        SetWindowLongPtrW(b, GWLP_USERDATA, target.0 as isize);
        register_drop(b);
        Some(b)
    }
}

fn cloaked(h: HWND) -> bool {
    let mut c: u32 = 0;
    unsafe { DwmGetWindowAttribute(h, DWMWA_CLOAKED, &mut c as *mut _ as *mut c_void, 4).is_ok() && c != 0 }
}

/// Ebenen an Position, Größe und Z-Reihenfolge ihres Helium-Fensters anpassen.
pub fn sync() {
    PENDING.with(|p| p.set(false));
    let pairs: Vec<(isize, (isize, isize))> = MAP.with(|m| m.borrow().iter().map(|(a, b)| (*a, *b)).collect());
    for (h, (b, g)) in pairs {
        let (h, b, g) = (hw(h), hw(b), hw(g));
        unsafe {
            if !IsWindow(h).as_bool() {
                destroy_pair(b.0 as isize, g.0 as isize);
                MAP.with(|m| m.borrow_mut().remove(&(h.0 as isize)));
                continue;
            }
            let c = cover_of(h);
            if !IsWindowVisible(h).as_bool() || IsIconic(h).as_bool() || cloaked(h) {
                if !c.0.is_null() {
                    let _ = ShowWindow(c, SW_HIDE);
                }
                let _ = ShowWindow(g, SW_HIDE);
                let _ = ShowWindow(b, SW_HIDE);
                continue;
            }
            let mut r = RECT::default();
            let _ = GetWindowRect(h, &mut r);
            let mut f = r;
            if DwmGetWindowAttribute(h, DWMWA_EXTENDED_FRAME_BOUNDS, &mut f as *mut _ as *mut c_void, std::mem::size_of::<RECT>() as u32).is_err() {
                f = r;
            }
            // Liegt schon alles richtig (Position, Größe, direkt unter Helium, sichtbar)? Dann nichts
            // tun: spart Windows das Neuordnen bei jedem Vordergrundwechsel und jeder Prüfung.
            if !g.0.is_null() {
                // Ecken wie Helium: abgerundet, außer maximiert.
                let round = !IsZoomed(h).as_bool();
                if ROUND.with(|m| m.borrow().get(&(g.0 as isize)).copied()) != Some(round) {
                    let pref: i32 = if round { DWMWCP_ROUND.0 } else { DWMWCP_DONOTROUND.0 };
                    let _ = DwmSetWindowAttribute(g, DWMWA_WINDOW_CORNER_PREFERENCE, &pref as *const _ as *const c_void, 4);
                    ROUND.with(|m| m.borrow_mut().insert(g.0 as isize, round));
                }
            }
            if !c.0.is_null() {
                update_cover(h);
            }
            let top = if c.0.is_null() { h } else { c };
            let cover_ok = c.0.is_null() || (IsWindowVisible(c).as_bool() && rect_of(c) == f && GetWindow(h, GW_HWNDNEXT).unwrap_or_default() == c);
            if cover_ok && in_place(top, g, b, f, r) {
                continue;
            }
            // Alle Ebenen in einem Rutsch einsortieren (ein Schritt für Windows, kein Zwischenbild).
            let mut list: Vec<(HWND, HWND, RECT)> = Vec::with_capacity(3);
            let mut below = h;
            if !c.0.is_null() {
                // Abdeckung direkt unter Helium, Glas darunter.
                list.push((c, h, f));
                below = c;
            }
            if !g.0.is_null() {
                // hWndInsertAfter = Helium (bzw. Abdeckung): Glas direkt darunter.
                list.push((g, below, f));
                below = g;
            }
            // Klick-Ebene darunter, in voller Fenstergröße.
            list.push((b, below, r));
            place_all(&list, SWP_NOACTIVATE | SWP_SHOWWINDOW);
        }
    }
}

fn rect_of(w: HWND) -> RECT {
    let mut r = RECT::default();
    unsafe {
        let _ = GetWindowRect(w, &mut r);
    }
    r
}

/// Sind Glas- (g, optional) und Klick-Ebene (b) schon da, wo sie hingehören? `h` = Fenster direkt
/// darüber (Helium oder die Abdeckung).
unsafe fn in_place(h: HWND, g: HWND, b: HWND, f: RECT, r: RECT) -> bool {
    let next = |w: HWND| GetWindow(w, GW_HWNDNEXT).unwrap_or_default();
    let ok_b = IsWindowVisible(b).as_bool() && rect_of(b) == r;
    if g.0.is_null() {
        return ok_b && next(h) == b;
    }
    ok_b && IsWindowVisible(g).as_bool() && rect_of(g) == f && next(h) == g && next(g) == b
}

/// Fenster in einem Schritt einsortieren (DeferWindowPos). Klappt das nicht, einzeln.
unsafe fn place_all(list: &[(HWND, HWND, RECT)], flags: SET_WINDOW_POS_FLAGS) {
    let mut ok = false;
    if let Ok(mut d) = BeginDeferWindowPos(list.len() as i32) {
        ok = true;
        for (w, after, r) in list {
            match DeferWindowPos(d, *w, *after, r.left, r.top, r.right - r.left, r.bottom - r.top, flags) {
                Ok(n) => d = n,
                Err(_) => {
                    ok = false; // Windows hat den Sammelauftrag verworfen
                    break;
                }
            }
        }
        if ok {
            ok = EndDeferWindowPos(d).is_ok();
        }
    }
    if !ok {
        for (w, after, r) in list {
            let _ = SetWindowPos(*w, *after, r.left, r.top, r.right - r.left, r.bottom - r.top, flags);
        }
    }
}

fn target_of(b: HWND) -> HWND {
    hw(unsafe { GetWindowLongPtrW(b, GWLP_USERDATA) })
}

fn point_lparam(p: POINT) -> LPARAM {
    LPARAM((((p.y as u16 as u32) << 16) | (p.x as u16 as u32)) as i32 as isize)
}

fn cursor() -> POINT {
    let mut p = POINT::default();
    unsafe {
        let _ = GetCursorPos(&mut p);
    }
    p
}

/// Was wäre an dieser Bildschirmstelle bei Helium? (HTCAPTION, HTLEFT, HTCLOSE, ...)
fn hit(t: HWND, p: POINT) -> u32 {
    let mut res: usize = 0;
    unsafe {
        let r = SendMessageTimeoutW(t, WM_NCHITTEST, WPARAM(0), point_lparam(p), SMTO_ABORTIFHUNG, 100, Some(&mut res));
        if r.0 == 0 {
            return HTCLIENT;
        }
    }
    res as u32
}

fn is_button(ht: u32) -> bool {
    ht == HTMINBUTTON || ht == HTMAXBUTTON || ht == HTCLOSE
}

/// Randzone zum Größe ändern: eigene Geometrie (8 px innen und außen am sichtbaren Rand),
/// weil Helium an den durchsichtigen Stellen nicht verlässlich Randcodes liefert.
fn edge_hit(t: HWND, p: POINT) -> Option<u32> {
    unsafe {
        if IsZoomed(t).as_bool() {
            return None;
        }
        let mut r = RECT::default();
        if DwmGetWindowAttribute(t, DWMWA_EXTENDED_FRAME_BOUNDS, &mut r as *mut _ as *mut c_void, std::mem::size_of::<RECT>() as u32).is_err() {
            let _ = GetWindowRect(t, &mut r);
        }
        let g = 8;
        let l = (p.x - r.left).abs() <= g;
        let rr = (p.x - r.right).abs() <= g;
        let tp = (p.y - r.top).abs() <= g;
        let b = (p.y - r.bottom).abs() <= g;
        Some(match (l, rr, tp, b) {
            (true, _, true, _) => HTTOPLEFT,
            (_, true, true, _) => HTTOPRIGHT,
            (true, _, _, true) => HTBOTTOMLEFT,
            (_, true, _, true) => HTBOTTOMRIGHT,
            (true, ..) => HTLEFT,
            (_, true, ..) => HTRIGHT,
            (_, _, true, _) => HTTOP,
            (_, _, _, true) => HTBOTTOM,
            _ => return None,
        })
    }
}

/// Was soll ein Klick an dieser Stelle bewirken?
fn action(t: HWND, p: POINT) -> u32 {
    if let Some(e) = edge_hit(t, p) {
        return e;
    }
    let ht = hit(t, p);
    if is_button(ht) || (HTLEFT..=HTBOTTOMRIGHT).contains(&ht) {
        return ht;
    }
    if ht == HTCAPTION {
        return HTCAPTION;
    }
    // Alles andere gehört zu Heliums Oberfläche (Knopf-Hintergrund, Tab-Fläche ...): weiterreichen.
    HTCLIENT
}

/// Mausnachricht an Helium weiterreichen, als wäre die Maus direkt über Helium.
fn forward(t: HWND, msg: u32, wp: WPARAM, p: POINT) {
    let mut c = p;
    unsafe {
        let _ = ScreenToClient(t, &mut c);
        let _ = PostMessageW(t, msg, wp, point_lparam(c));
    }
}

#[derive(Clone, Copy)]
struct Drag {
    mode: u32,
    start: POINT,
    rect: RECT,
    zoomed: bool,
    moved: bool,
}

thread_local! {
    static DRAG: Cell<Option<Drag>> = const { Cell::new(None) };
}

const MIN_W: i32 = 500;
const MIN_H: i32 = 300;

fn move_target(t: HWND, r: RECT) {
    unsafe {
        let _ = SetWindowPos(t, None, r.left, r.top, r.right - r.left, r.bottom - r.top,
            SWP_NOZORDER | SWP_NOACTIVATE);
    }
}

fn on_drag_move(b: HWND, d: &mut Drag) {
    let t = target_of(b);
    let p = cursor();
    let (dx, dy) = (p.x - d.start.x, p.y - d.start.y);
    if !d.moved && dx.abs() < 4 && dy.abs() < 4 {
        return;
    }
    d.moved = true;
    unsafe {
        if d.mode == HTCAPTION {
            if d.zoomed {
                // Aus maximiert herausziehen: wiederherstellen und Fenster unter die Maus legen.
                let full_w = (d.rect.right - d.rect.left).max(1);
                let frac = (d.start.x - d.rect.left) as f64 / full_w as f64;
                let _ = ShowWindow(t, SW_RESTORE);
                let mut r = RECT::default();
                let _ = GetWindowRect(t, &mut r);
                let (w, h) = (r.right - r.left, r.bottom - r.top);
                let left = p.x - (frac * w as f64) as i32;
                let top = p.y - (d.start.y - d.rect.top).min(20);
                d.rect = RECT { left, top, right: left + w, bottom: top + h };
                d.start = p;
                d.zoomed = false;
                move_target(t, d.rect);
                return;
            }
            let r = RECT { left: d.rect.left + dx, top: d.rect.top + dy, right: d.rect.right + dx, bottom: d.rect.bottom + dy };
            move_target(t, r);
            return;
        }
        let mut r = d.rect;
        if matches!(d.mode, HTLEFT | HTTOPLEFT | HTBOTTOMLEFT) {
            r.left = (r.left + dx).min(r.right - MIN_W);
        }
        if matches!(d.mode, HTRIGHT | HTTOPRIGHT | HTBOTTOMRIGHT) {
            r.right = (r.right + dx).max(r.left + MIN_W);
        }
        if matches!(d.mode, HTTOP | HTTOPLEFT | HTTOPRIGHT) {
            r.top = (r.top + dy).min(r.bottom - MIN_H);
        }
        if matches!(d.mode, HTBOTTOM | HTBOTTOMLEFT | HTBOTTOMRIGHT) {
            r.bottom = (r.bottom + dy).max(r.top + MIN_H);
        }
        move_target(t, r);
    }
}

/// Abdeckung: malt die Leistenfarbe, sonst wie die Klick-Ebene (Klicks gehen an Helium).
unsafe extern "system" fn cover_proc(w: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_ERASEBKGND => {
            let mut r = RECT::default();
            let _ = GetClientRect(w, &mut r);
            let (key, _) = TINT.with(|t| t.get());
            let br = CreateSolidBrush(COLORREF(key));
            FillRect(HDC(wp.0 as *mut c_void), &r, br);
            let _ = DeleteObject(br);
            LRESULT(1)
        }
        _ => backing_proc(w, msg, wp, lp),
    }
}

unsafe extern "system" fn backing_proc(b: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_TIMER if wp.0 == DRAG_TIMER => {
            drag_check_end();
            LRESULT(0)
        }
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            BeginPaint(b, &mut ps);
            let _ = EndPaint(b, &ps);
            LRESULT(0)
        }
        WM_ERASEBKGND => {
            // Schwarz = für Windows durchsichtig; Tönung und Unschärfe zeichnet DWM darunter.
            let mut r = RECT::default();
            let _ = GetClientRect(b, &mut r);
            FillRect(HDC(wp.0 as *mut c_void), &r, HBRUSH(GetStockObject(BLACK_BRUSH).0));
            LRESULT(1)
        }
        WM_SETCURSOR => {
            let ht = match DRAG.with(|d| d.get()) {
                Some(d) => d.mode,
                None => {
                    let t = target_of(b);
                    let p = cursor();
                    edge_hit(t, p).unwrap_or(HTCLIENT)
                }
            };
            let id = match ht {
                HTLEFT | HTRIGHT => IDC_SIZEWE,
                HTTOP | HTBOTTOM => IDC_SIZENS,
                HTTOPLEFT | HTBOTTOMRIGHT => IDC_SIZENWSE,
                HTTOPRIGHT | HTBOTTOMLEFT => IDC_SIZENESW,
                _ => IDC_ARROW,
            };
            SetCursor(LoadCursorW(None, id).unwrap_or_default());
            LRESULT(1)
        }
        WM_LBUTTONDOWN => {
            let t = target_of(b);
            let p = cursor();
            let mode = action(t, p);
            CLICKS.with(|c| c.set(c.get() + 1));
            LAST.with(|c| c.set(mode));
            let _ = SetForegroundWindow(t);
            if mode == HTCLIENT {
                forward(t, WM_LBUTTONDOWN, wp, p);
                FWD.with(|f| f.set(true));
                SetCapture(b);
                return LRESULT(0);
            }
            let mut r = RECT::default();
            let _ = GetWindowRect(t, &mut r);
            DRAG.with(|d| d.set(Some(Drag { mode, start: p, rect: r, zoomed: IsZoomed(t).as_bool(), moved: false })));
            SetCapture(b);
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            if let Some(mut d) = DRAG.with(|d| d.get()) {
                if !is_button(d.mode) {
                    on_drag_move(b, &mut d);
                    DRAG.with(|c| c.set(Some(d)));
                }
            } else {
                // Überfahren (Hover) oder Ziehen innerhalb von Helium: weiterreichen.
                forward(target_of(b), WM_MOUSEMOVE, wp, cursor());
            }
            LRESULT(0)
        }
        WM_LBUTTONUP | WM_CAPTURECHANGED if FWD.with(|f| f.get()) => {
            FWD.with(|f| f.set(false));
            if msg == WM_LBUTTONUP {
                let _ = ReleaseCapture();
                forward(target_of(b), WM_LBUTTONUP, wp, cursor());
            }
            LRESULT(0)
        }
        WM_RBUTTONDOWN | WM_RBUTTONUP | WM_RBUTTONDBLCLK | WM_MBUTTONDOWN | WM_MBUTTONUP | WM_XBUTTONDOWN | WM_XBUTTONUP => {
            let t = target_of(b);
            if msg == WM_RBUTTONDOWN || msg == WM_MBUTTONDOWN {
                let _ = SetForegroundWindow(t);
            }
            forward(t, msg, wp, cursor());
            LRESULT(0)
        }
        WM_MOUSEWHEEL | WM_MOUSEHWHEEL => {
            // Rad-Nachrichten tragen Bildschirmkoordinaten: unverändert weitergeben.
            let _ = PostMessageW(target_of(b), msg, wp, lp);
            LRESULT(0)
        }
        WM_LBUTTONUP | WM_CAPTURECHANGED => {
            let d = DRAG.with(|c| c.take());
            if msg == WM_LBUTTONUP {
                let _ = ReleaseCapture();
            }
            let Some(d) = d else { return LRESULT(0) };
            let t = target_of(b);
            let p = cursor();
            if msg == WM_LBUTTONUP && is_button(d.mode) && hit(t, p) == d.mode {
                let cmd = match d.mode {
                    HTMINBUTTON => SC_MINIMIZE,
                    HTMAXBUTTON => if IsZoomed(t).as_bool() { SC_RESTORE } else { SC_MAXIMIZE },
                    _ => SC_CLOSE,
                };
                let _ = PostMessageW(t, WM_SYSCOMMAND, WPARAM(cmd as usize), LPARAM(0));
            } else if msg == WM_LBUTTONUP && d.mode == HTCAPTION && d.moved {
                // Wie Windows: an den oberen Bildschirmrand gezogen = maximieren.
                let mon = MonitorFromPoint(p, MONITOR_DEFAULTTONEAREST);
                let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
                let _ = GetMonitorInfoW(mon, &mut mi);
                if p.y <= mi.rcMonitor.top + 2 {
                    let _ = PostMessageW(t, WM_SYSCOMMAND, WPARAM(SC_MAXIMIZE as usize), LPARAM(0));
                }
            }
            request();
            LRESULT(0)
        }
        WM_LBUTTONDBLCLK => {
            let t = target_of(b);
            let p = cursor();
            match action(t, p) {
                HTCAPTION => {
                    let cmd = if IsZoomed(t).as_bool() { SC_RESTORE } else { SC_MAXIMIZE };
                    let _ = PostMessageW(t, WM_SYSCOMMAND, WPARAM(cmd as usize), LPARAM(0));
                }
                HTCLIENT => {
                    forward(t, WM_LBUTTONDBLCLK, wp, p);
                    FWD.with(|f| f.set(true));
                    SetCapture(b);
                }
                _ => {}
            }
            LRESULT(0)
        }
        _ => DefWindowProcW(b, msg, wp, lp),
    }
}


// ================================================================ Ziehen und Ablegen

const DRAG_TIMER: usize = 0x5A44;
/// Wie oft geprüft wird, ob die Maustaste wieder los ist.
const DRAG_POLL_MS: u32 = 50;

/// Drop-Ziel der Glas-, Klick- und Abdeck-Ebene. Nimmt selbst nie etwas an.
#[implement(IDropTarget)]
struct DragOpener {
    layer: isize,
}

impl DragOpener {
    fn open(&self, effect: *mut DROPEFFECT) {
        if !effect.is_null() {
            unsafe { *effect = DROPEFFECT_NONE };
        }
        let l = hw(self.layer);
        drag_open(target_of(l), l);
    }
}

#[allow(non_snake_case)]
impl IDropTarget_Impl for DragOpener_Impl {
    fn DragEnter(&self, _: Option<&IDataObject>, _: MODIFIERKEYS_FLAGS, _: &POINTL, effect: *mut DROPEFFECT) -> windows::core::Result<()> {
        self.open(effect);
        Ok(())
    }
    fn DragOver(&self, _: MODIFIERKEYS_FLAGS, _: &POINTL, effect: *mut DROPEFFECT) -> windows::core::Result<()> {
        self.open(effect);
        Ok(())
    }
    fn DragLeave(&self) -> windows::core::Result<()> {
        Ok(())
    }
    fn Drop(&self, _: Option<&IDataObject>, _: MODIFIERKEYS_FLAGS, _: &POINTL, effect: *mut DROPEFFECT) -> windows::core::Result<()> {
        // Losgelassen, bevor Helium übernehmen konnte: nichts tun (der Zeitgeber stellt zurück).
        if !effect.is_null() {
            unsafe { *effect = DROPEFFECT_NONE };
        }
        Ok(())
    }
}

fn register_drop(w: HWND) {
    let t: IDropTarget = DragOpener { layer: w.0 as isize }.into();
    unsafe {
        let _ = RegisterDragDrop(w, &t);
    }
}

/// Helium für die Dauer des Ziehvorgangs deckend machen (Farbschlüssel aus).
fn drag_open(t: HWND, layer: HWND) {
    if t.0.is_null() || DRAG_OPEN.with(|d| d.borrow().contains_key(&(t.0 as isize))) {
        return;
    }
    unsafe {
        if !IsWindow(t).as_bool() {
            return;
        }
        let mut key = COLORREF(0);
        let mut flags = LAYERED_WINDOW_ATTRIBUTES_FLAGS(0);
        if GetLayeredWindowAttributes(t, Some(&mut key), None, Some(&mut flags)).is_err() || flags.0 & LWA_COLORKEY.0 == 0 {
            return;
        }
        if SetLayeredWindowAttributes(t, COLORREF(0), 255, LWA_ALPHA).is_err() {
            return;
        }
        DRAG_OPEN.with(|d| d.borrow_mut().insert(t.0 as isize, key.0));
        if DRAG_TIMER_WND.with(|c| c.get()) == 0 && SetTimer(layer, DRAG_TIMER, DRAG_POLL_MS, None) != 0 {
            DRAG_TIMER_WND.with(|c| c.set(layer.0 as isize));
        }
    }
}

fn button_down(vk: VIRTUAL_KEY) -> bool {
    unsafe { (GetAsyncKeyState(vk.0 as i32) as u16) & 0x8000 != 0 }
}

/// Ziehvorgang vorbei (alle Maustasten los)? Dann Farbschlüssel zurück.
fn drag_check_end() {
    // Physische Tasten: bei vertauschten Maustasten zählt auch die rechte.
    if button_down(VK_LBUTTON) || button_down(VK_RBUTTON) || button_down(VK_MBUTTON) {
        return;
    }
    drag_restore_all();
}

fn drag_restore_all() {
    let w = DRAG_TIMER_WND.with(|c| c.replace(0));
    if w != 0 {
        unsafe {
            let _ = KillTimer(hw(w), DRAG_TIMER);
        }
    }
    let list: Vec<(isize, u32)> = DRAG_OPEN.with(|d| d.borrow_mut().drain().collect());
    for (t, key) in list {
        let t = hw(t);
        unsafe {
            if IsWindow(t).as_bool() && GetWindowLongPtrW(t, GWL_EXSTYLE) & WS_EX_LAYERED.0 as isize != 0 {
                let _ = SetLayeredWindowAttributes(t, COLORREF(key), 255, LWA_COLORKEY);
            }
        }
    }
}
