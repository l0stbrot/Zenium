// Liest über die Windows-Bedienungshilfe (UI Automation) aus, wo in Heliums oberen Leisten Tabs,
// Knöpfe und das Adressfeld liegen. Chromium meldet für jeden Tab sein ganzes Rechteck (auch den
// leeren Teil rechts vom Titel), das sieht man an den Farben allein nicht.
// Läuft in einem eigenen Thread, damit ein langsames oder hängendes Helium den Player nicht bremst.
// Der Seiteninhalt (Document) wird nie durchsucht: das wäre langsam und würde in Chromium die
// Bedienungshilfe für Webseiten einschalten.

use std::sync::Mutex;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::*;
use windows::Win32::UI::Accessibility::*;

use crate::win;

/// Ergebnis eines Durchlaufs. Rechtecke relativ zur sichtbaren Fensterecke (`frame`), in Pixeln.
#[derive(Clone)]
pub struct Found {
    pub hwnd: isize,
    pub frame: RECT,
    pub at: Instant,
    pub tabs: usize,
    pub rects: Vec<RECT>,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum State {
    /// Noch kein Ergebnis.
    Pending,
    /// Läuft und findet Tabs.
    Works,
    /// Geht hier nicht (kein UI Automation oder keine Tabs gefunden): Farb-Erkennung nehmen.
    Unavailable,
}

struct Shared {
    /// Fenster, das gerade durchsucht werden soll (0 = nichts tun), und Oberkante der Seite
    /// relativ zur Fensterecke.
    want: Option<(isize, i32)>,
    found: Option<Found>,
    state: State,
    started: bool,
}

static SHARED: Mutex<Shared> = Mutex::new(Shared { want: None, found: None, state: State::Pending, started: false });

/// Tabs von `hwnd` suchen lassen (oder mit None aufhören). Startet den Thread beim ersten Mal.
pub fn request(want: Option<(HWND, i32)>) {
    let mut s = SHARED.lock().unwrap();
    let w = want.map(|(h, top)| (h.0 as isize, top));
    if s.want.map(|x| x.0) != w.map(|x| x.0) && w.is_some() {
        // Anderes Fenster: alles neu.
        s.found = None;
        if s.state != State::Unavailable {
            s.state = State::Pending;
        }
    }
    s.want = w;
    if w.is_some() && !s.started {
        s.started = true;
        let _ = std::thread::Builder::new().name("zenium-tabs".into()).spawn(worker);
    }
}

pub fn state() -> State {
    SHARED.lock().unwrap().state
}

/// Letztes Ergebnis für dieses Fenster, nur wenn es zur aktuellen Fenstergröße und -lage passt und
/// frisch ist.
pub fn latest(hwnd: HWND, frame: RECT) -> Option<Found> {
    let s = SHARED.lock().unwrap();
    let f = s.found.as_ref()?;
    (f.hwnd == hwnd.0 as isize && f.frame == frame && f.at.elapsed() < Duration::from_millis(2500)).then(|| f.clone())
}

fn worker() {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let uia: IUIAutomation = match CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER) {
            Ok(u) => u,
            Err(e) => {
                crate::log(&format!("UI Automation nicht verfügbar: {e}"));
                SHARED.lock().unwrap().state = State::Unavailable;
                return;
            }
        };
        let Ok(walker) = Walker::new(&uia) else {
            crate::log("UI Automation: Abfrage ließ sich nicht anlegen");
            SHARED.lock().unwrap().state = State::Unavailable;
            return;
        };
        let mut misses = 0;
        loop {
            let want = SHARED.lock().unwrap().want;
            if let Some((h, content_top)) = want {
                let hwnd = HWND(h as *mut _);
                let frame = win::frame_bounds(hwnd);
                let t0 = Instant::now();
                let res = walker.run(&uia, hwnd, frame, content_top);
                let ms = t0.elapsed().as_millis();
                let mut s = SHARED.lock().unwrap();
                match res {
                    Some((tabs, rects)) if tabs > 0 => {
                        if s.state != State::Works {
                            crate::log(&format!("UI Automation: {tabs} Tabs, {} Elemente oben ({ms} ms)", rects.len()));
                        }
                        misses = 0;
                        s.state = State::Works;
                        s.found = Some(Found { hwnd: h, frame, at: Instant::now(), tabs, rects });
                    }
                    other => {
                        misses += 1;
                        crate::log(&format!("UI Automation: keine Tabs gefunden ({}, {ms} ms)", if other.is_some() { "leer" } else { "Fehler" }));
                        // Nie Tabs gefunden: dann geht es hier nicht. Hat es schon geklappt, nur
                        // abwarten (Helium baut die Leiste z. B. gerade um).
                        if misses >= 5 && s.state == State::Pending {
                            s.state = State::Unavailable;
                        }
                    }
                }
            }
            std::thread::sleep(Duration::from_millis(if want.is_some() { 300 } else { 500 }));
        }
    }
}

/// Einmal direkt suchen (nur für `--diag`).
pub fn scan_once(hwnd: HWND, frame: RECT, content_top: i32) -> Result<(usize, Vec<RECT>), String> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let uia: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).map_err(|e| e.to_string())?;
        let w = Walker::new(&uia).map_err(|e| e.to_string())?;
        w.run(&uia, hwnd, frame, content_top).ok_or_else(|| "kein Element für das Fenster".to_string())
    }
}

struct Walker {
    cache: IUIAutomationCacheRequest,
    all: IUIAutomationCondition,
}

impl Walker {
    unsafe fn new(uia: &IUIAutomation) -> windows::core::Result<Walker> {
        let cache = uia.CreateCacheRequest()?;
        cache.AddProperty(UIA_ControlTypePropertyId)?;
        cache.AddProperty(UIA_BoundingRectanglePropertyId)?;
        cache.AddProperty(UIA_IsOffscreenPropertyId)?;
        let all = uia.CreateTrueCondition()?;
        Ok(Walker { cache, all })
    }

    /// Alle Tabs und Bedienelemente oberhalb der Seite. None bei Fehler.
    unsafe fn run(&self, uia: &IUIAutomation, hwnd: HWND, frame: RECT, content_top: i32) -> Option<(usize, Vec<RECT>)> {
        let root = uia.ElementFromHandle(hwnd).ok()?;
        let limit = frame.top + content_top;
        let mut out = Vec::new();
        let mut tabs = 0;
        let mut budget = 2500usize;
        self.walk(&root, frame, limit, 0, &mut out, &mut tabs, &mut budget);
        Some((tabs, out))
    }

    #[allow(clippy::too_many_arguments)]
    unsafe fn walk(&self, e: &IUIAutomationElement, frame: RECT, limit: i32, depth: u32, out: &mut Vec<RECT>, tabs: &mut usize, budget: &mut usize) {
        if depth > 24 || *budget == 0 {
            return;
        }
        let Ok(kids) = e.FindAllBuildCache(TreeScope_Children, &self.all, &self.cache) else { return };
        let n = kids.Length().unwrap_or(0);
        for i in 0..n {
            if *budget == 0 {
                return;
            }
            *budget -= 1;
            let Ok(k) = kids.GetElement(i) else { continue };
            let ct = k.CachedControlType().unwrap_or_default();
            if ct == UIA_DocumentControlTypeId {
                continue; // Webseite: nie hinein
            }
            let r = k.CachedBoundingRectangle().unwrap_or_default();
            let off = k.CachedIsOffscreen().map(|b| b.as_bool()).unwrap_or(false);
            let empty = r.right - r.left <= 1 || r.bottom - r.top <= 1;
            // Ganz unterhalb der Leisten (Seite, Seitenleisten) oder außerhalb: uninteressant.
            if empty || off || r.top >= limit || r.bottom <= frame.top || r.right <= frame.left || r.left >= frame.right {
                // Leere Behälter können trotzdem Kinder haben (Chromium meldet nicht immer Größen).
                if empty && !off && is_container(ct) {
                    self.walk(&k, frame, limit, depth + 1, out, tabs, budget);
                }
                continue;
            }
            if is_item(ct) {
                if ct == UIA_TabItemControlTypeId {
                    *tabs += 1;
                }
                out.push(RECT {
                    left: r.left - frame.left,
                    top: r.top - frame.top,
                    right: r.right - frame.left,
                    bottom: r.bottom.min(limit) - frame.top,
                });
            } else {
                self.walk(&k, frame, limit, depth + 1, out, tabs, budget);
            }
        }
    }
}

/// Elemente, deren ganzes Rechteck belegt ist (Tabs, Knöpfe, Adressfeld …).
fn is_item(ct: UIA_CONTROLTYPE_ID) -> bool {
    [
        UIA_TabItemControlTypeId,
        UIA_ButtonControlTypeId,
        UIA_SplitButtonControlTypeId,
        UIA_MenuItemControlTypeId,
        UIA_EditControlTypeId,
        UIA_ComboBoxControlTypeId,
        UIA_CheckBoxControlTypeId,
        UIA_HyperlinkControlTypeId,
        UIA_ImageControlTypeId,
        UIA_TextControlTypeId,
        UIA_ProgressBarControlTypeId,
        UIA_RadioButtonControlTypeId,
        UIA_ListItemControlTypeId,
    ]
    .contains(&ct)
}

fn is_container(ct: UIA_CONTROLTYPE_ID) -> bool {
    !is_item(ct)
}
