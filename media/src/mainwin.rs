// Prüft, ob ein Helium-Fenster ein normales Browserfenster ist (mit Tableiste) und nicht etwa
// ein Popup-Fenster einer Erweiterung (z. B. Bitwardens „Popout“), ein App- oder Popup-Fenster.
// Solche Fenster haben in Win32 dieselbe Klasse und denselben Rahmen wie das Hauptfenster; der
// einzige sichere Unterschied ist die fehlende Tableiste. Die liest die Windows-Bedienungshilfe
// (UI Automation) aus, in einem eigenen Thread, damit ein langsames Helium den Player nicht bremst.
// Die Webseite (Document) wird nie durchsucht.
//
// Geht UI Automation nicht oder liefert sie Fehler, gilt jedes Fenster als Hauptfenster (wie vor
// dieser Prüfung): lieber einmal falsch geheftet als gar kein Player.

use std::collections::VecDeque;
use std::sync::{Condvar, Mutex};
use std::time::Duration;
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::*;
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::WindowsAndMessaging::{IsIconic, IsWindow, PostMessageW};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Verdict {
    /// Noch nicht geprüft (Prüfung läuft).
    Unknown,
    /// Hat eine Tableiste: normales Browserfenster.
    Main,
    /// Keine Tableiste: Popup, App-Fenster, Erweiterungsfenster.
    NotMain,
}

/// Versuche, bevor ein Fenster ohne gefundene Tabs als „kein Hauptfenster“ gilt. Chromium baut
/// den Baum der Bedienungshilfe beim ersten Zugriff erst auf; ein frisches Fenster kann daher
/// kurz leer wirken.
const TRIES: u8 = 5;

struct Inner {
    /// Fenster → (Ergebnis, Fehlversuche). Wenige Einträge, daher eine einfache Liste.
    verdicts: Vec<(isize, Verdict, u8)>,
    queue: VecDeque<isize>,
    started: bool,
    /// UI Automation geht nicht: alles gilt als Hauptfenster.
    broken: bool,
    notify: isize,
    msg: u32,
}

static INNER: Mutex<Inner> = Mutex::new(Inner {
    verdicts: Vec::new(),
    queue: VecDeque::new(),
    started: false,
    broken: false,
    notify: 0,
    msg: 0,
});
static WAKE: Condvar = Condvar::new();

/// Ziel für die Meldung „Prüfung fertig“ (PostMessage ohne Parameter).
pub fn set_notify(hwnd: HWND, msg: u32) {
    let mut s = INNER.lock().unwrap();
    s.notify = hwnd.0 as isize;
    s.msg = msg;
}

/// Ergebnis für `h`. Ist es noch nicht bekannt, wird die Prüfung angestoßen (Meldung, sobald fertig).
pub fn verdict(h: HWND) -> Verdict {
    let key = h.0 as isize;
    let mut s = INNER.lock().unwrap();
    if s.broken {
        return Verdict::Main;
    }
    if let Some(x) = s.verdicts.iter().find(|x| x.0 == key) {
        return x.1;
    }
    // Alte Einträge (geschlossene Fenster) gelegentlich aufräumen; Handles werden wiederverwendet.
    if s.verdicts.len() > 64 {
        s.verdicts.retain(|x| unsafe { IsWindow(HWND(x.0 as *mut _)).as_bool() });
    }
    s.verdicts.push((key, Verdict::Unknown, 0));
    s.queue.push_back(key);
    if !s.started {
        s.started = true;
        let _ = std::thread::Builder::new().name("zenium-mainwin".into()).spawn(worker);
    }
    WAKE.notify_one();
    Verdict::Unknown
}

/// Nur nachsehen, nichts anstoßen.
pub fn known(h: HWND) -> Verdict {
    let s = INNER.lock().unwrap();
    if s.broken {
        return Verdict::Main;
    }
    s.verdicts.iter().find(|x| x.0 == h.0 as isize).map(|x| x.1).unwrap_or(Verdict::Unknown)
}

fn post(s: &Inner) {
    if s.notify != 0 {
        unsafe {
            let _ = PostMessageW(HWND(s.notify as *mut _), s.msg, WPARAM(0), LPARAM(0));
        }
    }
}

fn worker() {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let uia: Option<IUIAutomation> = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).ok();
        let check = uia.as_ref().and_then(|u| Check::new(u).ok());
        let (Some(uia), Some(check)) = (uia, check) else {
            crate::log("Hauptfenster-Prüfung: UI Automation nicht verfügbar, alle Helium-Fenster zählen");
            let mut s = INNER.lock().unwrap();
            s.broken = true;
            s.queue.clear();
            post(&s);
            return;
        };
        loop {
            let key = {
                let mut s = INNER.lock().unwrap();
                loop {
                    if let Some(k) = s.queue.pop_front() {
                        break k;
                    }
                    s = WAKE.wait(s).unwrap();
                }
            };
            let h = HWND(key as *mut _);
            if !IsWindow(h).as_bool() {
                INNER.lock().unwrap().verdicts.retain(|x| x.0 != key);
                continue;
            }
            // Minimiert, auf anderem Desktop oder im Vollbild (F11 blendet die Tableiste aus): jetzt
            // nicht entscheidbar. Eintrag vergessen; die nächste Abfrage stößt die Prüfung neu an.
            if IsIconic(h).as_bool() || crate::win::is_cloaked(h) || crate::win::is_fullscreen(h) {
                INNER.lock().unwrap().verdicts.retain(|x| x.0 != key);
                continue;
            }
            let res = check.has_tabs(&uia, h);
            let mut s = INNER.lock().unwrap();
            let Some(entry) = s.verdicts.iter_mut().find(|x| x.0 == key) else { continue };
            let done = match res {
                Some(true) => {
                    entry.1 = Verdict::Main;
                    true
                }
                // Fehler beim Lesen: nicht raten, wie bisher als Hauptfenster behandeln.
                None => {
                    entry.1 = Verdict::Main;
                    crate::log(&format!("Hauptfenster-Prüfung {key:#x}: Fehler, zählt als Hauptfenster"));
                    true
                }
                Some(false) => {
                    entry.2 += 1;
                    if entry.2 >= TRIES {
                        entry.1 = Verdict::NotMain;
                        true
                    } else {
                        false
                    }
                }
            };
            if done {
                let v = entry.1;
                crate::log(&format!("Hauptfenster-Prüfung {key:#x}: {v:?}"));
                post(&s);
            } else {
                drop(s);
                // Kurz warten, dann nochmal (Chromium baut den Baum evtl. gerade auf).
                std::thread::sleep(Duration::from_millis(400));
                INNER.lock().unwrap().queue.push_back(key);
            }
        }
    }
}

struct Check {
    cache: IUIAutomationCacheRequest,
    all: IUIAutomationCondition,
}

impl Check {
    unsafe fn new(uia: &IUIAutomation) -> windows::core::Result<Check> {
        let cache = uia.CreateCacheRequest()?;
        cache.AddProperty(UIA_ControlTypePropertyId)?;
        cache.AddProperty(UIA_BoundingRectanglePropertyId)?;
        cache.AddProperty(UIA_IsOffscreenPropertyId)?;
        let all = uia.CreateTrueCondition()?;
        Ok(Check { cache, all })
    }

    /// Gibt es im Fenster (außerhalb der Webseite) einen sichtbaren Tab? None bei Fehler.
    unsafe fn has_tabs(&self, uia: &IUIAutomation, h: HWND) -> Option<bool> {
        let root = uia.ElementFromHandle(h).ok()?;
        let mut budget = 3000usize;
        Some(self.walk(&root, 0, &mut budget))
    }

    unsafe fn walk(&self, e: &IUIAutomationElement, depth: u32, budget: &mut usize) -> bool {
        if depth > 24 || *budget == 0 {
            return false;
        }
        let Ok(kids) = e.FindAllBuildCache(TreeScope_Children, &self.all, &self.cache) else { return false };
        let n = kids.Length().unwrap_or(0);
        for i in 0..n {
            if *budget == 0 {
                return false;
            }
            *budget -= 1;
            let Ok(k) = kids.GetElement(i) else { continue };
            let ct = k.CachedControlType().unwrap_or_default();
            if ct == UIA_DocumentControlTypeId {
                continue; // Webseite: nie hinein (Tabs auf einer Seite zählen nicht)
            }
            if ct == UIA_TabItemControlTypeId {
                // Versteckte Tableisten (Popup-Fenster) haben kein Rechteck oder liegen außerhalb.
                let r = k.CachedBoundingRectangle().unwrap_or_default();
                let off = k.CachedIsOffscreen().map(|b| b.as_bool()).unwrap_or(false);
                if !off && r.right - r.left > 1 && r.bottom - r.top > 1 {
                    return true;
                }
                continue;
            }
            if self.walk(&k, depth + 1, budget) {
                return true;
            }
        }
        false
    }
}
