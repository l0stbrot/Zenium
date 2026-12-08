#![allow(dead_code)]
// Zenium-Glas (früher Helium Glass): Milchglas-Tableiste für Helium.
//
// Eigenständiges Modul: eigener Zustand, eigenes unsichtbares Fenster (Timer, Tastenkürzel,
// WinEvent-Nachrichten), eigene Einstellungsdatei. Kennt den Media Player nicht.
// Die Zenium-Oberfläche steuert es nur über die öffentlichen Funktionen unten und erfährt
// Änderungen über `Hooks`.

mod backing;
pub mod config;
mod draw;
mod engine;
mod picker;
mod system;

pub use config::Config;
pub use engine::Status;

use engine::Engine;
use std::cell::RefCell;
use std::time::{Duration, Instant};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::System::LibraryLoader::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

pub(crate) const WM_PICK_DONE: u32 = WM_APP + 3;
pub(crate) const WM_PICK_UNHOOK: u32 = WM_APP + 4;
pub(crate) const HK_TOGGLE: i32 = 1;
pub(crate) const HK_PICK: i32 = 2;
pub(crate) const HK_ESC: i32 = 3;
pub(crate) const T_SCAN: usize = 1;
pub(crate) const T_PICK: usize = 2;
pub(crate) const T_RESTART: usize = 3;
pub(crate) const T_PAGE: usize = 4;
const HOST_CLASS: PCWSTR = w!("ZeniumGlassHost");

/// Rückmeldungen an die Oberfläche (Zenium). Alle Aufrufe kommen im UI-Thread an.
#[derive(Clone, Copy)]
pub struct Hooks {
    /// Zustand oder Einstellungen haben sich geändert (neu zeichnen, Tray-Text).
    pub changed: fn(),
    /// Kurze Meldung für den Nutzer.
    pub notice: fn(&str),
    /// Einstellungsfenster während der Farbaufnahme aus- und danach wieder einblenden.
    pub hide_ui: fn(),
    pub show_ui: fn(),
}

fn nop() {}
fn nop_str(_: &str) {}

/// Was die Oberfläche anzeigt.
#[derive(Clone)]
pub struct View {
    pub cfg: Config,
    pub status: Status,
    /// Helium-Prozess läuft
    pub running: bool,
    pub restarting: bool,
    pub picking: bool,
}

pub(crate) struct App {
    pub cfg: Config,
    pub eng: Engine,
    pub status: Status,
    pub running: bool,
    pub owner: HWND,
    pub picking: bool,
    pub restart_until: Option<Instant>,
    pub hooks: Hooks,
    /// Windhawk-Modus: dem Mod wurde „pausieren“ geschickt (während der Farbaufnahme).
    pub mod_paused: bool,
}

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
}

/// Zugriff auf den Zustand. None, falls gerade schon jemand zugreift (Wiedereintritt) oder
/// das Modul nicht läuft. **Nie** Fenster-Funktionen, die synchron Nachrichten an eigene
/// Fenster schicken, innerhalb aufrufen: erst Daten kopieren, dann außerhalb handeln.
pub(crate) fn app<R>(f: impl FnOnce(&mut App) -> R) -> Option<R> {
    APP.with(|s| s.try_borrow_mut().ok().and_then(|mut b| b.as_mut().map(f)))
}

pub(crate) fn owner() -> HWND {
    app(|a| a.owner).unwrap_or_default()
}

fn hooks() -> Hooks {
    app(|a| a.hooks).unwrap_or(Hooks { changed: nop, notice: nop_str, hide_ui: nop, show_ui: nop })
}

pub(crate) fn notice(text: &str) {
    (hooks().notice)(text);
}

pub(crate) fn changed() {
    (hooks().changed)();
}

pub(crate) fn hide_ui() {
    (hooks().hide_ui)();
}

pub(crate) fn show_ui() {
    (hooks().show_ui)();
}

/// Helium-Fenster neu prüfen und Zustand anwenden.
pub(crate) fn refresh() {
    backing::rescan_done();
    let ch = app(|a| {
        let on = !a.picking;
        let st = a.eng.update(&a.cfg, on);
        // Prozessliste nur, wenn kein Fenster gefunden wurde (Helium läuft evtl. ohne Fenster).
        let running = st.windows > 0 || system::helium_running();
        let ch = st != a.status || running != a.running;
        arm_page_timer(a);
        a.status = st;
        a.running = running;
        // Windhawk-Modus: Mod während der Farbaufnahme pausieren (sonst sieht man das Glas statt der Farbe).
        let pause = if a.cfg.windhawk && a.picking != a.mod_paused {
            a.mod_paused = a.picking;
            Some(if a.picking { 1 } else { 2 })
        } else {
            None
        };
        (ch, pause)
    });
    let (ch, pause) = ch.unwrap_or((false, None));
    // Außerhalb des Zustands senden: SendMessageTimeout kann eigene Nachrichten verarbeiten.
    if let Some(cmd) = pause {
        engine::notify_mod(cmd);
    }
    if ch {
        changed();
    }
}

/// „Nur Startseite“: aufgeschobenes Ausschalten planen (Zeitgeber setzt keine Nachrichten ab,
/// darf also innerhalb von `app` laufen).
fn arm_page_timer(a: &mut App) {
    if a.eng.off_pending {
        a.eng.off_pending = false;
        unsafe {
            SetTimer(a.owner, T_PAGE, engine::OFF_DELAY_MS, None);
        }
    }
}

/// Titel eines Helium-Fensters mit Glas hat sich geändert (aus dem WinEvent-Hook).
pub(crate) fn title_changed(h: HWND) {
    let done = app(|a| {
        if a.picking || !a.cfg.start_only {
            return;
        }
        let cfg = a.cfg.clone();
        a.eng.page_changed(h, &cfg);
        arm_page_timer(a);
    });
    if done.is_none() {
        // Gerade belegt (Wiedereintritt): gleich vollständig neu prüfen.
        backing::rescan();
    }
}

fn page_tick() {
    unsafe {
        let _ = KillTimer(owner(), T_PAGE);
    }
    app(|a| {
        let cfg = a.cfg.clone();
        a.eng.settle(&cfg);
        arm_page_timer(a);
    });
}

/// Einstellungen geändert: Aussehen anwenden, ggf. speichern, neu prüfen.
pub(crate) fn config_changed(save: bool) {
    if let Some(cfg) = app(|a| a.cfg.clone()) {
        engine::apply_look(&cfg);
        if save {
            cfg.save();
        }
    }
    // Der Windhawk-Mod liest glass.ini selbst; Bescheid geben, bevor Zenium neu anwendet
    // (beim Wechsel zu Classic räumt der Mod so erst auf). Ohne Mod passiert nichts.
    engine::notify_mod(0);
    refresh();
    changed();
}

// ------------------------------------------------------------ Öffentliche Schnittstelle

/// Modul starten. Gibt false zurück, wenn es schon läuft.
pub fn start(hooks: Hooks) -> bool {
    if is_started() {
        return false;
    }
    unsafe {
        let inst = GetModuleHandleW(None).unwrap_or_default();
        let wc = WNDCLASSW { lpfnWndProc: Some(host_proc), hInstance: inst.into(), lpszClassName: HOST_CLASS, ..Default::default() };
        RegisterClassW(&wc);
        // Unsichtbares, normales Fenster (kein Nachrichtenfenster, damit WM_ENDSESSION ankommt).
        let host = CreateWindowExW(WS_EX_TOOLWINDOW, HOST_CLASS, w!("Zenium Glas"), WS_POPUP, 0, 0, 0, 0, None, None, inst, None)
            .unwrap_or_default();

        let cfg = Config::load();
        if !config::path().exists() {
            cfg.save();
        }
        APP.with(|s| {
            *s.borrow_mut() = Some(App {
                cfg: cfg.clone(),
                eng: Engine::default(),
                status: Status::default(),
                running: false,
                owner: host,
                picking: false,
                restart_until: None,
                hooks,
                mod_paused: false,
            })
        });
        backing::init(host);
        engine::apply_look(&cfg);
        let _ = RegisterHotKey(host, HK_TOGGLE, MOD_CONTROL | MOD_ALT | MOD_NOREPEAT, 'T' as u32);
        let _ = RegisterHotKey(host, HK_PICK, MOD_CONTROL | MOD_ALT | MOD_NOREPEAT, 'K' as u32);
        picker::init();

        // Helium-Updates können Verknüpfungen neu schreiben: beim Start erneut eintragen.
        if cfg.shortcuts {
            system::patch_shortcuts(&cfg.helium_path, true);
        }
        if cfg.launch_helium && !system::helium_running() {
            system::launch_helium(&cfg.helium_path);
        }
        refresh();
        // Ereignisse (Vordergrund, neues Fenster, Vollbild) lösen sofort eine Prüfung aus;
        // der Zeitgeber ist nur das Sicherheitsnetz.
        SetTimer(host, T_SCAN, 4000, None);
    }
    true
}

pub fn is_started() -> bool {
    APP.with(|s| s.try_borrow().map(|b| b.is_some()).unwrap_or(true))
}

/// Helium vollständig wiederherstellen und das Modul beenden (beim Programmende).
pub fn stop() {
    let host = owner();
    app(|a| a.eng.shutdown());
    if !host.is_invalid() {
        unsafe {
            let _ = UnregisterHotKey(host, HK_TOGGLE);
            let _ = UnregisterHotKey(host, HK_PICK);
            let _ = DestroyWindow(host);
        }
    }
    APP.with(|s| {
        if let Ok(mut b) = s.try_borrow_mut() {
            *b = None;
        }
    });
}

pub fn view() -> Option<View> {
    app(|a| View {
        cfg: a.cfg.clone(),
        status: a.status,
        running: a.running,
        restarting: a.restart_until.is_some(),
        picking: a.picking,
    })
}

pub fn set_enabled(on: bool) {
    app(|a| a.cfg.enabled = on);
    config_changed(true);
}

pub fn toggle_enabled() {
    app(|a| a.cfg.enabled = !a.cfg.enabled);
    config_changed(true);
}

/// true = Acrylic (Milchglas), false = klar getönt.
pub fn set_acrylic(on: bool) {
    app(|a| a.cfg.acrylic = on);
    config_changed(true);
}

/// Glas-Stärke (10–100) live setzen; `save` erst beim Loslassen des Reglers.
pub fn set_glass(v: u8, save: bool) {
    let ch = app(|a| std::mem::replace(&mut a.cfg.glass, v.clamp(10, 100)) != a.cfg.glass).unwrap_or(false);
    look_changed(ch, save);
}

/// Tönung (0–100) live setzen.
pub fn set_tint(v: u8, save: bool) {
    let ch = app(|a| std::mem::replace(&mut a.cfg.tint, v.min(100)) != a.cfg.tint).unwrap_or(false);
    look_changed(ch, save);
}

fn look_changed(ch: bool, save: bool) {
    // Windhawk-Modus: der Mod sieht nur die Datei, also auch beim Ziehen speichern.
    let wh = app(|a| a.cfg.windhawk).unwrap_or(false);
    if save || (wh && ch) {
        config_changed(true);
    } else if ch {
        if let Some(cfg) = app(|a| a.cfg.clone()) {
            engine::apply_look(&cfg);
        }
        changed();
    }
}

/// Glas nur auf der Startseite der Tab-Manager-Erweiterung.
pub fn set_start_only(on: bool) {
    app(|a| a.cfg.start_only = on);
    config_changed(true);
}

/// Classic (false) oder Windhawk-Modus (true).
pub fn set_windhawk(on: bool) {
    app(|a| a.cfg.windhawk = on);
    config_changed(true);
}

/// Quelltext des Windhawk-Mods (wird in Windhawk unter „Neuen Mod erstellen“ eingefügt).
pub const MOD_SOURCE: &str = include_str!("../../windhawk/zenium-glass.wh.cpp");

/// Mod-Code in die Zwischenablage kopieren und zusätzlich als Datei in %APPDATA%\Zenium ablegen.
pub fn copy_mod_code(owner_hwnd: HWND) {
    let _ = std::fs::create_dir_all(config::dir());
    let _ = std::fs::write(config::dir().join("zenium-glass.wh.cpp"), MOD_SOURCE);
    if system::copy_text(owner_hwnd, MOD_SOURCE) {
        notice(t("Kopiert. Windhawk: „Neuen Mod erstellen“, alles ersetzen, einfügen, kompilieren, Helium neu starten.", "Copied. Windhawk: “Create a new mod”, replace all, paste, compile, restart Helium."));
    } else {
        notice(t("Kopieren hat nicht geklappt. Die Datei liegt im Einstellungsordner (zenium-glass.wh.cpp).", "Copying failed. The file is in the settings folder (zenium-glass.wh.cpp)."));
    }
}

/// windhawk.net im Standardbrowser öffnen.
pub fn open_windhawk_site() {
    system::open_url("https://windhawk.net");
}

/// Leistenfarbe mit der Maus aufnehmen (blendet die Oberfläche währenddessen aus).
pub fn pick_color() {
    picker::start();
}

pub fn set_launch_helium(on: bool) {
    app(|a| a.cfg.launch_helium = on);
    config_changed(true);
}

/// Startparameter in Helium-Verknüpfungen eintragen oder entfernen.
pub fn set_shortcuts(on: bool) {
    let Some(path) = app(|a| {
        a.cfg.shortcuts = on;
        a.cfg.helium_path.clone()
    }) else { return };
    config_changed(true);
    let n = system::patch_shortcuts(&path, on);
    notice(&match (on, n) {
        (true, 0) => t("Keine Helium-Verknüpfung zu ändern gefunden (oder schon angepasst).", "No Helium shortcut to change was found (or already adjusted).").to_string(),
        (true, n) if en() => format!("{n} Helium shortcut(s) now start in glass mode."),
        (true, n) => format!("{n} Helium-Verknüpfung(en) starten jetzt mit Glas-Modus."),
        (false, n) if en() => format!("{n} shortcut(s) restored."),
        (false, n) => format!("{n} Verknüpfung(en) zurückgesetzt."),
    });
}

/// Dateiauswahl für chrome.exe von Helium.
pub fn browse_helium_path(parent: HWND) {
    let cur = app(|a| a.cfg.helium_path.clone()).unwrap_or_default();
    if let Some(p) = system::browse_exe(parent, &cur) {
        app(|a| a.cfg.helium_path = p);
        config_changed(true);
    }
}

/// Knopf in der Statusmeldung: Helium starten oder mit Glas-Modus neu starten.
pub fn status_action() {
    let running = app(|a| a.running).unwrap_or(false);
    if running {
        restart_helium()
    } else {
        launch_helium()
    }
}

pub fn launch_helium() {
    let path = app(|a| a.cfg.helium_path.clone()).unwrap_or_default();
    if system::launch_helium(&path) {
        notice(t("Helium wird mit Glas-Modus gestartet …", "Starting Helium in glass mode …"));
    } else {
        notice(t("Helium wurde nicht gefunden. Bitte den Pfad unter „Helium-Programm“ prüfen.", "Helium was not found. Please check the path under “Helium program”."));
    }
}

pub fn restart_helium() {
    app(|a| a.restart_until = Some(Instant::now() + Duration::from_secs(15)));
    system::close_helium();
    unsafe {
        SetTimer(owner(), T_RESTART, 300, None);
    }
    changed();
}

/// Einstellungsdatei neu einlesen (nach Bearbeiten von Hand).
pub fn reload() {
    let cfg = Config::load();
    app(|a| a.cfg = cfg);
    config_changed(false);
}

fn restart_tick() {
    let Some(until) = app(|a| a.restart_until).flatten() else {
        unsafe {
            let _ = KillTimer(owner(), T_RESTART);
        }
        return;
    };
    if !system::helium_running() {
        app(|a| a.restart_until = None);
        unsafe {
            let _ = KillTimer(owner(), T_RESTART);
        }
        launch_helium();
    } else if Instant::now() > until {
        app(|a| a.restart_until = None);
        unsafe {
            let _ = KillTimer(owner(), T_RESTART);
        }
        notice(t("Helium hat sich nicht beendet. Bitte Helium ganz schließen und dann hier starten.", "Helium did not close. Please close Helium completely and start it from here."));
    }
    changed();
}

// ------------------------------------------------------------ Hintergrundfenster

unsafe extern "system" fn host_proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_HOTKEY => {
            match wp.0 as i32 {
                HK_TOGGLE => toggle_enabled(),
                HK_PICK => picker::quick_pick(),
                HK_ESC => picker::finish(false, POINT::default()),
                _ => {}
            }
            LRESULT(0)
        }
        WM_TIMER => {
            match wp.0 {
                T_SCAN => {
                    if !app(|a| a.picking).unwrap_or(true) {
                        refresh();
                    }
                }
                T_PICK => picker::track(),
                T_RESTART => restart_tick(),
                T_PAGE => page_tick(),
                _ => {}
            }
            LRESULT(0)
        }
        backing::WM_SYNC => {
            backing::sync();
            LRESULT(0)
        }
        backing::WM_RESCAN => {
            if app(|a| a.picking).unwrap_or(true) {
                backing::rescan_done();
            } else {
                refresh();
            }
            LRESULT(0)
        }
        WM_PICK_DONE => {
            let p = POINT { x: (lp.0 & 0xFFFF) as i16 as i32, y: ((lp.0 >> 16) & 0xFFFF) as i16 as i32 };
            picker::finish(wp.0 == 1, p);
            LRESULT(0)
        }
        WM_PICK_UNHOOK => {
            picker::unhook();
            LRESULT(0)
        }
        WM_ENDSESSION if wp.0 != 0 => {
            app(|a| a.eng.shutdown());
            LRESULT(0)
        }
        // Nur Zenium selbst beendet das Modul (stop()); ein WM_CLOSE von außen ignorieren.
        WM_CLOSE => LRESULT(0),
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
