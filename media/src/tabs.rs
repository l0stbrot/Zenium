// Liest über die Windows-Bedienungshilfe (UI Automation) aus, wo in Heliums oberen Leisten Tabs,
// Knöpfe und das Adressfeld liegen. Chromium meldet für jeden Tab sein ganzes Rechteck (auch den
// leeren Teil rechts vom Titel), das sieht man an den Farben allein nicht.
// Läuft in einem eigenen Thread, damit ein langsames oder hängendes Helium den Player nicht bremst.
// Der Seiteninhalt (Document) wird nie durchsucht: das wäre langsam und würde in Chromium die
// Bedienungshilfe für Webseiten einschalten.
//
// Gesucht wird nur bei Anlass: Fenstergröße oder Layout geändert (meldet der Player über
// `request`), Tab dazu oder weg (Ereignis „Struktur geändert“ an der Tableiste). Danach noch ein
// paar Mal kurz hintereinander, bis sich nichts mehr bewegt (Chromium animiert Tabs). Als
// Absicherung, falls ein Ereignis ausbleibt, zusätzlich alle paar Sekunden.

use std::sync::{Condvar, Mutex};
use std::time::{Duration, Instant};
use windows::core::implement;
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::*;
use windows::Win32::UI::Accessibility::*;

use crate::win;

/// Woran ein Rechteck hängt, wenn sich die Fensterbreite ändert (bis die nächste Suche da ist).
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Anchor {
    /// Bleibt links stehen (Tabs, Zurück/Vor …).
    Left,
    /// Läuft mit dem rechten Rand mit (Erweiterungen, Menü, Fenstertasten).
    Right,
    /// Linke Kante fest, rechte läuft mit (Adressfeld).
    Stretch,
    /// Ein Tab. Bleibt stehen; nur wenn die Tableiste voll war, werden die Tabs beim
    /// Größerziehen breiter (rechte Kante läuft mit).
    Tab,
    /// Direkt hinter dem letzten Tab („+“): wandert bei voller Tableiste beim Größerziehen mit.
    TabEnd,
}

/// Ergebnis eines Durchlaufs. Rechtecke relativ zur sichtbaren Fensterecke (`frame`), in Pixeln.
#[derive(Clone, PartialEq)]
pub struct Found {
    pub hwnd: isize,
    pub frame: RECT,
    pub content_top: i32,
    pub tabs: usize,
    pub rects: Vec<(RECT, Anchor)>,
    /// Tableiste reichte bis an die Knöpfe rechts (Tabs gestaucht).
    pub full: bool,
}

impl Found {
    /// Rechtecke für eine andere Fensterbreite umrechnen (während das Fenster gezogen wird).
    pub fn rects_for(&self, width: i32) -> Vec<RECT> {
        let dw = width - (self.frame.right - self.frame.left);
        // Gestauchte Tabs werden beim Größerziehen breiter, „+“ wandert nach rechts. Wie weit genau,
        // weiß erst die nächste Suche; bis dahin vorsichtig annehmen, dass sie mitwachsen.
        let grow = if self.full && dw > 0 { dw } else { 0 };
        self.rects
            .iter()
            .map(|&(r, a)| match a {
                Anchor::Left => r,
                Anchor::Tab => RECT { right: r.right + grow, ..r },
                Anchor::TabEnd => RECT { left: r.left + grow, right: r.right + grow, ..r },
                Anchor::Right => RECT { left: r.left + dw, right: r.right + dw, ..r },
                Anchor::Stretch => RECT { right: (r.right + dw).max(r.left + 1), ..r },
            })
            .collect()
    }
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
    /// Fenster, Fensterrahmen und Oberkante der Seite (relativ zur Fensterecke).
    want: Option<(isize, RECT, i32)>,
    /// Wann sich zuletzt die Fenstergröße geändert hat (während des Ziehens nicht suchen).
    sized_at: Option<Instant>,
    found: Option<Found>,
    state: State,
    started: bool,
    /// Neu suchen (Anlass gemeldet).
    poke: bool,
    /// Fenster für die Meldung „neues Ergebnis“.
    notify: isize,
    msg: u32,
}

static SHARED: Mutex<Shared> = Mutex::new(Shared {
    want: None,
    sized_at: None,
    found: None,
    state: State::Pending,
    started: false,
    poke: false,
    notify: 0,
    msg: 0,
});
static WAKE: Condvar = Condvar::new();

/// Ziel für die Meldung „neues Ergebnis“ (PostMessage ohne Parameter).
pub fn set_notify(hwnd: HWND, msg: u32) {
    let mut s = SHARED.lock().unwrap();
    s.notify = hwnd.0 as isize;
    s.msg = msg;
}

/// Tabs von `hwnd` suchen lassen (oder mit None aufhören). Hat sich Fenster, Rahmen oder Lage der
/// Seite geändert, wird sofort neu gesucht. Startet den Thread beim ersten Mal.
pub fn request(want: Option<(HWND, RECT, i32)>) {
    let mut s = SHARED.lock().unwrap();
    let w = want.map(|(h, r, top)| (h.0 as isize, r, top));
    if s.want == w {
        return;
    }
    if let Some((h, r, top)) = w {
        // Anderes Fenster oder anderes Layout: altes Ergebnis passt nicht mehr.
        if s.found.as_ref().map(|f| f.hwnd != h || f.content_top != top).unwrap_or(false) {
            s.found = None;
        }
        if s.want.map(|x| x.0) != Some(h) && s.state != State::Unavailable {
            s.state = State::Pending;
        }
        // Nur verschoben: die Rechtecke gelten relativ zur Fensterecke weiter, nichts suchen.
        let size = |r: RECT| (r.right - r.left, r.bottom - r.top);
        let same_place = s.want.map(|x| x.0 == h && x.2 == top && size(x.1) == size(r)).unwrap_or(false);
        if !same_place {
            if s.want.map(|x| x.0 == h && size(x.1) != size(r)).unwrap_or(false) {
                s.sized_at = Some(Instant::now());
            }
            s.poke = true;
        }
    }
    s.want = w;
    if w.is_some() && !s.started {
        s.started = true;
        let _ = std::thread::Builder::new().name("zenium-tabs".into()).spawn(worker);
    }
    WAKE.notify_one();
}

/// Anlass melden (Tab-Ereignis aus Windows oder UI Automation).
pub fn poke() {
    SHARED.lock().unwrap().poke = true;
    WAKE.notify_one();
}

pub fn state() -> State {
    SHARED.lock().unwrap().state
}

/// Letztes Ergebnis für dieses Fenster und diese Lage der Seite.
pub fn latest(hwnd: HWND, content_top: i32) -> Option<Found> {
    let s = SHARED.lock().unwrap();
    let f = s.found.as_ref()?;
    (f.hwnd == hwnd.0 as isize && f.content_top == content_top).then(|| f.clone())
}

/// Meldet „Tab dazu/weg“ an der Tableiste.
#[implement(IUIAutomationStructureChangedEventHandler)]
struct OnChange;

impl IUIAutomationStructureChangedEventHandler_Impl for OnChange_Impl {
    fn HandleStructureChangedEvent(&self, _sender: Option<&IUIAutomationElement>, _t: StructureChangeType, _id: *const SAFEARRAY) -> windows::core::Result<()> {
        poke();
        Ok(())
    }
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
        let handler: IUIAutomationStructureChangedEventHandler = OnChange.into();
        // Tableiste, an der das Ereignis gerade hängt.
        let mut watched: Option<IUIAutomationElement> = None;
        let mut misses = 0;
        // Nachlauf nach einem Anlass: so lange kurz hintereinander suchen, bis zweimal dasselbe kommt.
        let mut follow = 0u32;
        // Durchläufe ohne Änderung hintereinander: dann ruhiger werden (z. B. ständige Ereignisse
        // von einer Ladeanimation), bei der nächsten Änderung wieder schnell.
        let mut idle = 0u32;
        let mut last_run = Instant::now();
        loop {
            // Warten auf Anlass, Nachlauf oder Absicherung.
            let want = {
                let mut s = SHARED.lock().unwrap();
                loop {
                    if s.want.is_some() && (s.poke || follow > 0) {
                        break;
                    }
                    let wait = if s.want.is_none() {
                        Duration::from_secs(5)
                    } else {
                        Duration::from_millis(5000).saturating_sub(last_run.elapsed())
                    };
                    if s.want.is_some() && wait.is_zero() {
                        break;
                    }
                    s = WAKE.wait_timeout(s, wait.max(Duration::from_millis(1))).unwrap().0;
                }
                // Fenster wird gerade in der Größe gezogen: erst danach suchen (bis dahin rechnet
                // der Player mit den letzten Tabs weiter, ohne Sprünge).
                if let Some(at) = s.sized_at {
                    let quiet = Duration::from_millis(140);
                    if at.elapsed() < quiet {
                        let left = quiet - at.elapsed();
                        drop(s);
                        std::thread::sleep(left);
                        continue;
                    }
                    s.sized_at = None;
                }
                if s.poke {
                    s.poke = false;
                    follow = follow.max(3);
                }
                s.want
            };
            let Some((h, _, content_top)) = want else { continue };
            let gap = Duration::from_millis(if idle >= 4 { 400 } else { 60 });
            if last_run.elapsed() < gap {
                std::thread::sleep(gap - last_run.elapsed());
            }
            let hwnd = HWND(h as *mut _);
            let frame = win::frame_bounds(hwnd);
            let scale = win::dpi_scale(hwnd);
            let t0 = Instant::now();
            let res = walker.run(&uia, hwnd, frame, content_top, scale);
            last_run = Instant::now();
            // Fenster hat sich während der Suche bewegt: Ergebnis passt evtl. nicht, nochmal.
            if win::frame_bounds(hwnd) != frame {
                follow = follow.max(2);
                continue;
            }
            let ms = t0.elapsed().as_millis();
            let mut post = false;
            let mut strip = None;
            {
                let mut s = SHARED.lock().unwrap();
                match res {
                    Some(r) if r.tabs > 0 => {
                        let found = Found { hwnd: h, frame, content_top, tabs: r.tabs, rects: r.rects, full: r.full };
                        misses = 0;
                        s.state = State::Works;
                        if s.found.as_ref() != Some(&found) {
                            crate::log(&format!("UI Automation: {} Tabs, {} Elemente ({ms} ms)", found.tabs, found.rects.len()));
                            s.found = Some(found);
                            post = true;
                            follow = follow.max(2); // bewegt sich noch: gleich nochmal
                            idle = 0;
                        } else {
                            follow = follow.saturating_sub(1);
                            idle += 1;
                        }
                        strip = r.strip;
                    }
                    other => {
                        misses += 1;
                        follow = follow.saturating_sub(1);
                        crate::log(&format!("UI Automation: keine Tabs gefunden ({}, {ms} ms)", if other.is_some() { "leer" } else { "Fehler" }));
                        // Nie Tabs gefunden: dann geht es hier nicht. Hat es schon geklappt, nur
                        // abwarten (Helium baut die Leiste z. B. gerade um).
                        if misses >= 4 && s.state == State::Pending {
                            s.state = State::Unavailable;
                            post = true;
                        }
                    }
                }
                if post && s.notify != 0 {
                    let _ = windows::Win32::UI::WindowsAndMessaging::PostMessageW(HWND(s.notify as *mut _), s.msg, WPARAM(0), LPARAM(0));
                }
            }
            // Ereignis an die (evtl. neue) Tableiste hängen. Ohne Sperre: Entfernen wartet auf
            // laufende Ereignisse, und die wollen die Sperre.
            if let Some(strip) = strip {
                let same = watched.as_ref().map(|w| uia.CompareElements(w, &strip).map(|b| b.as_bool()).unwrap_or(false)).unwrap_or(false);
                if !same {
                    if let Some(old) = watched.take() {
                        let _ = uia.RemoveStructureChangedEventHandler(&old, &handler);
                    }
                    match uia.AddStructureChangedEventHandler(&strip, TreeScope_Subtree, None, &handler) {
                        Ok(()) => watched = Some(strip),
                        Err(e) => crate::log(&format!("UI Automation: Ereignis nicht angemeldet: {e}")),
                    }
                }
            }
        }
    }
}

struct Walk {
    tabs: usize,
    rects: Vec<(RECT, Anchor)>,
    /// Element, dessen Kinder die Tabs sind.
    strip: Option<IUIAutomationElement>,
    full: bool,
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
    unsafe fn run(&self, uia: &IUIAutomation, hwnd: HWND, frame: RECT, content_top: i32, scale: f64) -> Option<Walk> {
        let root = uia.ElementFromHandle(hwnd).ok()?;
        let limit = frame.top + content_top;
        let mut items = Vec::new();
        let mut w = Walk { tabs: 0, rects: Vec::new(), strip: None, full: false };
        let mut budget = 2500usize;
        self.walk(&root, frame, limit, 0, &mut items, &mut w, &mut budget);
        // Was deutlich rechts vom letzten Tab steht, hängt am rechten Rand; das Adressfeld dehnt sich.
        let last_tab = items.iter().filter(|x| x.1 == UIA_TabItemControlTypeId).map(|x| x.0.right).max().unwrap_or(0);
        let near = (48.0 * scale) as i32;
        let slack = (4.0 * scale) as i32;
        w.rects = items
            .into_iter()
            .map(|(r, ct)| {
                let a = if ct == UIA_TabItemControlTypeId {
                    Anchor::Tab
                } else if ct == UIA_EditControlTypeId {
                    Anchor::Stretch
                } else if r.left >= last_tab + near {
                    Anchor::Right
                } else if r.left >= last_tab - slack {
                    Anchor::TabEnd
                } else {
                    Anchor::Left
                };
                (r, a)
            })
            .collect();
        // Voll: zwischen Ende der Tableiste und den Knöpfen rechts (in derselben Zeile) ist
        // kaum Platz. Dann hat Chromium die Tabs gestaucht.
        let tabs: Vec<RECT> = w.rects.iter().filter(|x| x.1 == Anchor::Tab).map(|x| x.0).collect();
        if let (Some(t0), Some(t1)) = (tabs.iter().map(|r| r.top).min(), tabs.iter().map(|r| r.bottom).max()) {
            let end = w.rects.iter().filter(|x| matches!(x.1, Anchor::Tab | Anchor::TabEnd)).map(|x| x.0.right).max().unwrap_or(0);
            let width = frame.right - frame.left;
            let limit_r = w
                .rects
                .iter()
                .filter(|x| x.1 == Anchor::Right && x.0.top < t1 && x.0.bottom > t0)
                .map(|x| x.0.left)
                .min()
                .unwrap_or(width - (138.0 * scale) as i32)
                .min(width - (138.0 * scale) as i32);
            w.full = limit_r - end < (100.0 * scale) as i32;
        }
        Some(w)
    }

    #[allow(clippy::too_many_arguments)]
    unsafe fn walk(&self, e: &IUIAutomationElement, frame: RECT, limit: i32, depth: u32, items: &mut Vec<(RECT, UIA_CONTROLTYPE_ID)>, w: &mut Walk, budget: &mut usize) {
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
                if empty && !off && !is_item(ct) {
                    self.walk(&k, frame, limit, depth + 1, items, w, budget);
                }
                continue;
            }
            if is_item(ct) {
                if ct == UIA_TabItemControlTypeId {
                    w.tabs += 1;
                    if w.strip.is_none() {
                        w.strip = Some(e.clone());
                    }
                }
                let rr = RECT {
                    left: r.left - frame.left,
                    top: r.top - frame.top,
                    right: r.right - frame.left,
                    bottom: r.bottom.min(limit) - frame.top,
                };
                items.push((rr, ct));
            } else {
                self.walk(&k, frame, limit, depth + 1, items, w, budget);
            }
        }
    }
}

/// Einmal direkt suchen (nur für `--diag`).
pub fn scan_once(hwnd: HWND, frame: RECT, content_top: i32) -> Result<(usize, Vec<RECT>), String> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let uia: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).map_err(|e| e.to_string())?;
        let w = Walker::new(&uia).map_err(|e| e.to_string())?;
        let r = w.run(&uia, hwnd, frame, content_top, win::dpi_scale(hwnd)).ok_or_else(|| "kein Element für das Fenster".to_string())?;
        Ok((r.tabs, r.rects.into_iter().map(|x| x.0).collect()))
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
