// Zenium-Media (früher Helium Media Dock): Player unten in der vertikalen Tableiste von Helium.
//
// Eigenständiges Modul: eigener Zustand, eigenes unsichtbares Fenster (Timer, Medien- und
// Fensterereignisse), eigener Medien-Thread, eigene Einstellungsdatei. Kennt das Glas-Modul
// nicht. Die Zenium-Oberfläche steuert es nur über die öffentlichen Funktionen unten und
// erfährt Änderungen über `Hooks`.

mod detect;
mod dock;
mod mainwin;
mod media;
pub mod render;
pub mod settings;
mod tabs;
mod tracker;
mod win;

use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::*;

use dock::Dock;
use media::{Cmd, Media};
use render::Gfx;
pub use settings::Settings;

const WM_MEDIA: u32 = WM_APP + 12;
const WM_DOCK_GONE: u32 = WM_APP + 14;
const WM_TABS: u32 = WM_APP + 15;
const WM_MOUSELEAVE_: u32 = 0x02A3;
const T_TICK: usize = 1;
const T_ANIM: usize = 2;
const HOST_CLASS: PCWSTR = w!("ZeniumMediaHost");

static MAIN: AtomicIsize = AtomicIsize::new(0);

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
}

/// Rückmeldungen an die Oberfläche (Zenium). Alle Aufrufe kommen im UI-Thread an.
#[derive(Clone, Copy)]
pub struct Hooks {
    /// Wiedergabe, Quellen oder Einstellungen haben sich geändert.
    pub changed: fn(),
}

/// Was gerade spielt (für Oberfläche und Tray-Text).
#[derive(Clone)]
pub struct NowPlaying {
    pub title: String,
    pub artist: String,
    pub playing: bool,
    /// Anzeigename der Quelle, z. B. "Helium" oder "Spotify"
    pub source: String,
}

/// Was die Oberfläche anzeigt.
#[derive(Clone)]
pub struct View {
    pub settings: Settings,
    pub now: Option<NowPlaying>,
    /// App-IDs aller Quellen, die gerade Medien melden
    pub sources: Vec<String>,
    /// Wie die Breite der Tableiste erkannt wurde
    pub width_status: &'static str,
    /// Position wird gerade angepasst
    pub editing: bool,
}

fn main_hwnd() -> HWND {
    win::hwnd(MAIN.load(Ordering::Relaxed))
}

/// Animations-Takt (60 Hz) starten; läuft, bis nichts mehr animiert.
/// Takt kommt aus einem eigenen Thread, der auf jedes Bild von Windows wartet (DwmFlush):
/// gleichmäßig im Bildschirmtakt statt im groben 16-ms-Zeitgeber (der mal 15, mal 31 ms liefert).
pub(crate) fn start_anim() {
    ANIM_KICK.store(true, Ordering::Release);
    if ANIM_ON.swap(true, Ordering::AcqRel) {
        return;
    }
    let main = MAIN.load(Ordering::Relaxed);
    let ok = std::thread::Builder::new()
        .name("zenium-anim".into())
        .spawn(move || {
            while ANIM_ON.load(Ordering::Acquire) {
                let t0 = std::time::Instant::now();
                let flushed = unsafe { windows::Win32::Graphics::Dwm::DwmFlush().is_ok() };
                // Ohne DWM-Takt (oder wenn er sofort zurückkehrt): selbst ~60 Hz warten.
                if !flushed || t0.elapsed() < std::time::Duration::from_millis(4) {
                    std::thread::sleep(std::time::Duration::from_millis(15));
                }
                if !ANIM_FRAME.swap(true, Ordering::AcqRel) {
                    unsafe {
                        let _ = PostMessageW(win::hwnd(main), WM_ANIM, WPARAM(0), LPARAM(0));
                    }
                }
            }
        })
        .is_ok();
    if !ok {
        ANIM_ON.store(false, Ordering::Release);
        unsafe {
            SetTimer(main_hwnd(), T_ANIM, 16, None);
        }
    }
}

static ANIM_ON: AtomicBool = AtomicBool::new(false);
static ANIM_FRAME: AtomicBool = AtomicBool::new(false);
/// Während eines Schritts neu angestoßen: nicht anhalten.
static ANIM_KICK: AtomicBool = AtomicBool::new(false);
const WM_ANIM: u32 = WM_APP + 16;

fn post_main(msg: u32) {
    unsafe {
        let _ = PostMessageW(main_hwnd(), msg, WPARAM(0), LPARAM(0));
    }
}

/// Zugriff auf den Zustand. Ist er gerade ausgeliehen (Fensternachricht während einer
/// laufenden Aktion), passiert nichts: die Nachricht ist dann ohnehin eine Folge davon.
fn with_app<R>(f: impl FnOnce(&mut App) -> R) -> Option<R> {
    APP.with(|a| a.try_borrow_mut().ok().and_then(|mut g| g.as_mut().map(f)))
}

struct App {
    s: Settings,
    g: Gfx,
    media: Media,
    dock: Dock,
    tick_ms: u32,
    exiting: bool,
    hooks: Hooks,
}

impl App {
    fn reselect(&self) {
        self.media.send(Cmd::SetFilter(self.s.multi_source, self.s.media_source_contains.clone()));
    }

    fn saved(&mut self) {
        self.s.save();
        self.dock.refresh(&self.s, &self.media, &self.g);
    }
}

fn changed() {
    if let Some(h) = with_app(|a| a.hooks) {
        (h.changed)();
    }
}

// ------------------------------------------------------------------ Öffentliche Schnittstelle

/// Modul starten. Gibt false zurück, wenn es schon läuft oder nicht zeichnen kann.
pub fn start(hooks: Hooks) -> bool {
    if is_started() {
        return false;
    }
    unsafe {
        let s = Settings::load();
        if !Settings::path().exists() {
            s.save();
        }

        // Unsichtbares Fenster (kein Nachrichtenfenster, damit es auch Rundsendungen bekommt).
        let hinst = GetModuleHandleW(None).unwrap_or_default();
        let wc = WNDCLASSW { lpfnWndProc: Some(main_proc), hInstance: hinst.into(), lpszClassName: HOST_CLASS, ..Default::default() };
        RegisterClassW(&wc);
        let main = CreateWindowExW(WS_EX_TOOLWINDOW, HOST_CLASS, w!("Zenium Media"), WS_POPUP, 0, 0, 0, 0, None, None, hinst, None)
            .unwrap_or_default();
        MAIN.store(main.0 as isize, Ordering::Relaxed);
        tabs::set_notify(main, WM_TABS);

        let Ok(g) = Gfx::new() else {
            let _ = DestroyWindow(main);
            return false;
        };

        tracker::start(main, s.browser_path_contains.clone());
        let media = Media::start(main.0 as isize, WM_MEDIA, s.multi_source, s.media_source_contains.clone());
        let mut dock = Dock::new(Some(dock_proc));
        dock.reset_colors(&s);

        APP.with(|a| {
            *a.borrow_mut() = Some(App { s, g, media, dock, tick_ms: 250, exiting: false, hooks });
        });
        with_app(|a| a.dock.update(&a.s, &a.g));
        SetTimer(main, T_TICK, 250, None);
    }
    true
}

pub fn is_started() -> bool {
    APP.with(|s| s.try_borrow().map(|b| b.is_some()).unwrap_or(true))
}

/// Player schließen und Modul beenden (beim Programmende).
pub fn stop() {
    let dock = with_app(|a| {
        a.exiting = true;
        a.dock.hwnd
    });
    tracker::stop();
    unsafe {
        if let Some(d) = dock {
            let _ = DestroyWindow(d);
        }
        let _ = DestroyWindow(main_hwnd());
    }
    APP.with(|s| {
        if let Ok(mut b) = s.try_borrow_mut() {
            *b = None; // der Medien-Thread läuft bis zum Programmende still weiter
        }
    });
}

pub fn view() -> Option<View> {
    with_app(|a| {
        let snap = &a.dock.snap;
        let now = snap.state.as_ref().map(|st| {
            let source = snap.sources.iter().find(|x| x.selected).map(|x| x.name.clone()).unwrap_or_default();
            NowPlaying { title: st.title.clone(), artist: st.artist.clone(), playing: st.playing, source }
        });
        View { settings: a.s.clone(), now, sources: snap.all_ids.clone(), width_status: a.dock.status, editing: a.dock.is_edit() }
    })
}

/// Einstellung ändern, speichern und den Player neu ausrichten. Die Sonderfälle
/// (Quellenfilter, Farben) erledigt diese Funktion selbst.
pub fn update(f: impl FnOnce(&mut Settings)) {
    with_app(|a| {
        let old = a.s.clone();
        f(&mut a.s);
        if old.multi_source != a.s.multi_source || old.media_source_contains != a.s.media_source_contains {
            a.reselect();
        }
        if old.match_bar_color != a.s.match_bar_color || old.fallback_bar_color != a.s.fallback_bar_color {
            a.dock.reset_colors(&a.s);
        }
        if !a.s.enabled && a.dock.is_edit() {
            a.dock.set_edit(false, &a.s, &a.media, &a.g);
        }
        a.saved();
    });
    changed();
}

/// Position und Breite mit der Maus anpassen (an/aus). Gibt den neuen Zustand zurück.
pub fn toggle_edit() -> bool {
    let on = with_app(|a| {
        let on = !a.dock.is_edit();
        if on && !a.s.enabled {
            a.s.enabled = true;
        }
        a.dock.set_edit(on, &a.s, &a.media, &a.g);
        on
    })
    .unwrap_or(false);
    changed();
    on
}

/// Einstellungsdatei neu einlesen (nach Bearbeiten von Hand).
pub fn reload() {
    with_app(|a| {
        a.s = Settings::load();
        tracker::set_contains(a.s.browser_path_contains.clone());
        tracker::refresh();
        a.reselect();
        a.dock.reset_colors(&a.s);
        a.dock.refresh(&a.s, &a.media, &a.g);
    });
    changed();
}

/// Anzeigename einer Medienquelle (App-ID), z. B. "Spotify".
pub fn source_name(id: &str) -> String {
    media::friendly_name(id)
}

// ------------------------------------------------------------------ Fensterprozeduren

unsafe extern "system" fn main_proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        tracker::WM_TRACK_VERIFIED => {
            tracker::on_verified();
            with_app(|a| a.dock.follow(&a.s, &a.g));
            LRESULT(0)
        }
        tracker::WM_TRACK_UPDATE => {
            tracker::clear_pending();
            with_app(|a| a.dock.follow(&a.s, &a.g));
            LRESULT(0)
        }
        WM_MEDIA => {
            with_app(|a| a.dock.media_changed(&a.s, &a.media, &a.g));
            changed();
            LRESULT(0)
        }
        WM_TABS => {
            // Neues Ergebnis der Tab-Suche: sofort übernehmen.
            with_app(|a| a.dock.tabs_changed(&a.s, &a.g));
            LRESULT(0)
        }
        WM_DOCK_GONE => {
            // Das Fenster gehört Helium. Schließt Helium sein Fenster, nimmt Windows unseres mit;
            // dann einfach ein neues erzeugen, das sich ans nächste Helium-Fenster hängt.
            with_app(|a| {
                if !a.exiting {
                    a.dock.ensure_window(Some(dock_proc));
                    a.dock.refresh(&a.s, &a.media, &a.g);
                }
            });
            LRESULT(0)
        }
        WM_TIMER if wp.0 == T_TICK => {
            with_app(|a| {
                let want = a.dock.tick(&a.s, &a.g);
                if want != a.tick_ms {
                    a.tick_ms = want;
                    SetTimer(h, T_TICK, want, None);
                }
            });
            LRESULT(0)
        }
        WM_ANIM => {
            ANIM_FRAME.store(false, Ordering::Release);
            ANIM_KICK.store(false, Ordering::Release);
            let running = with_app(|a| a.dock.anim_step(&a.s, &a.g));
            if running != Some(true) && !ANIM_KICK.load(Ordering::Acquire) {
                ANIM_ON.store(false, Ordering::Release);
            }
            LRESULT(0)
        }
        WM_TIMER if wp.0 == T_ANIM => {
            let running = with_app(|a| a.dock.anim_step(&a.s, &a.g));
            if running != Some(true) {
                let _ = KillTimer(h, T_ANIM);
            }
            LRESULT(0)
        }
        WM_SETTINGCHANGE => {
            // Hell/Dunkel umgeschaltet: Ersatzfarbe neu.
            let p = PCWSTR(lp.0 as *const u16);
            if !p.is_null() && p.to_string().unwrap_or_default() == "ImmersiveColorSet" {
                with_app(|a| {
                    if !a.s.match_bar_color {
                        a.dock.reset_colors(&a.s);
                        a.dock.render(&a.s, &a.g);
                    }
                });
            }
            DefWindowProcW(h, msg, wp, lp)
        }
        WM_DISPLAYCHANGE => {
            with_app(|a| a.dock.refresh(&a.s, &a.media, &a.g));
            LRESULT(0)
        }
        // Nur Zenium selbst beendet das Modul (stop()); ein WM_CLOSE von außen ignorieren.
        WM_CLOSE => LRESULT(0),
        _ => DefWindowProcW(h, msg, wp, lp),
    }
}

unsafe extern "system" fn dock_proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        // Ein Klick auf den Player nimmt Helium nicht den Fokus weg.
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_SETCURSOR if (lp.0 & 0xFFFF) as u32 == HTCLIENT => {
            let id = dock::CURSOR.with(|c| c.get());
            SetCursor(LoadCursorW(None, id).unwrap_or_default());
            LRESULT(1)
        }
        WM_MOUSEMOVE => {
            with_app(|a| a.dock.on_move(lp, &mut a.s, &a.media, &a.g));
            LRESULT(0)
        }
        WM_MOUSELEAVE_ => {
            with_app(|a| a.dock.on_leave(&a.s, &a.g));
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            let delta = ((wp.0 >> 16) & 0xFFFF) as i16;
            with_app(|a| a.dock.on_wheel(delta, lp, &a.s, &a.media, &a.g));
            LRESULT(0)
        }
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
            with_app(|a| a.dock.on_down(lp, &mut a.s, &a.media, &a.g));
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let done = with_app(|a| {
                if a.dock.on_up(lp, &mut a.s, &a.media, &a.g) {
                    a.dock.set_edit(false, &a.s, &a.media, &a.g);
                    true
                } else {
                    false
                }
            });
            if done == Some(true) {
                changed();
            }
            LRESULT(0)
        }
        WM_DESTROY => {
            post_main(WM_DOCK_GONE);
            LRESULT(0)
        }
        _ => DefWindowProcW(h, msg, wp, lp),
    }
}

// ------------------------------------------------------------------ Sprache

static ENGLISH: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Von Zenium gesetzt: Texte auf Englisch statt Deutsch.
pub fn set_english(on: bool) {
    ENGLISH.store(on, std::sync::atomic::Ordering::Relaxed);
}

pub(crate) fn en() -> bool {
    ENGLISH.load(std::sync::atomic::Ordering::Relaxed)
}

/// Text in der eingestellten Sprache.
pub(crate) fn t(de: &'static str, en_: &'static str) -> &'static str {
    if en() { en_ } else { de }
}

/// Fehlersuche für die Platzsuche oben (`Zenium.exe --diag`): legt Bilder und ein Protokoll
/// in `dir` ab und liefert das Protokoll.
pub fn diagnose(dir: &std::path::Path) -> String {
    let s = Settings::load();
    tracker::set_contains(s.browser_path_contains.clone());
    tracker::refresh();
    let t = tracker::target();
    let log = if t.is_invalid() {
        "kein Helium-Fenster gefunden\n".to_string()
    } else {
        detect::diagnose(t, dir)
    };
    let _ = std::fs::write(dir.join("zenium-diag.txt"), &log);
    tracker::stop();
    log
}

// ------------------------------------------------------------------ Protokoll (Fehlersuche)

static LOG: std::sync::Mutex<Option<std::fs::File>> = std::sync::Mutex::new(None);

/// Protokoll der Platzsuche oben einschalten (`Zenium.exe --log`): Datei neben der exe.
pub fn enable_log(path: &std::path::Path) {
    if let Ok(f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
        if let Ok(mut l) = LOG.lock() {
            *l = Some(f);
        }
    }
    log("--- Protokoll gestartet");
}

pub(crate) fn log(msg: &str) {
    use std::io::Write;
    if let Ok(mut l) = LOG.lock() {
        if let Some(f) = l.as_mut() {
            let ms = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() % 86_400_000).unwrap_or(0);
            let (h, m, s, x) = (ms / 3_600_000, ms / 60_000 % 60, ms / 1000 % 60, ms % 1000);
            let _ = writeln!(f, "{h:02}:{m:02}:{s:02}.{x:03} UTC  {msg}");
        }
    }
}
