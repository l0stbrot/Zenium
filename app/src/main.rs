#![windows_subsystem = "windows"]
// Zenium: Glas-Tableiste und Media Player für den Browser Helium in einem Programm.
//
// Diese Hülle besitzt nur: Einzelinstanz, Symbol im Infobereich, Tray-Menü,
// Einstellungsfenster, Autostart und den Umstieg von den alten Programmen.
// Die eigentlichen Funktionen leben getrennt in den Bibliotheken
//   zenium_glass  (glass/)  und  zenium_media  (media/)
// und werden nur über deren öffentliche Funktionen angesprochen.

mod draw;
mod i18n;
mod menu;
mod system;
mod theme;
mod tray;
mod ui;
mod win;

use i18n::t;
use menu::{Id, Item, Menu};
use std::cell::RefCell;
use std::sync::atomic::{AtomicIsize, Ordering};
use std::time::Instant;
use tray::{Tray, WM_TRAY};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::VK_ESCAPE;
use windows::Win32::UI::WindowsAndMessaging::*;
use zenium_media::render::Gfx;

const WM_APP_SHOW: u32 = WM_APP + 2;
const WM_CHANGED: u32 = WM_APP + 5;
const WM_MENU_CLOSE: u32 = WM_APP + 13;
const WM_MOUSELEAVE_: u32 = 0x02A3;
const T_ANIM: usize = 2;
const T_MENU: usize = 3;
const HOST_CLASS: PCWSTR = w!("ZeniumHost");

static HOST: AtomicIsize = AtomicIsize::new(0);

struct Shell {
    tray: Tray,
    g: Option<Gfx>,
    menu: Option<Menu>,
    menu_closed_at: Option<Instant>,
}

thread_local! {
    static SHELL: RefCell<Option<Shell>> = const { RefCell::new(None) };
    static TASKBAR_CREATED: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
    static CHANGE_PENDING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

fn with_shell<R>(f: impl FnOnce(&mut Shell) -> R) -> Option<R> {
    SHELL.with(|s| s.try_borrow_mut().ok().and_then(|mut b| b.as_mut().map(f)))
}

pub fn host() -> HWND {
    win::hwnd(HOST.load(Ordering::Relaxed))
}

/// Animations-Takt (60 Hz) fürs Tray-Menü; läuft, bis nichts mehr animiert.
pub fn start_anim() {
    unsafe {
        SetTimer(host(), T_ANIM, 16, None);
    }
}

fn app_icon(size: i32) -> HICON {
    unsafe {
        let inst = GetModuleHandleW(None).unwrap_or_default();
        LoadImageW(inst, PCWSTR(1 as *const u16), IMAGE_ICON, size, size, LR_DEFAULTCOLOR)
            .map(|h| HICON(h.0))
            .unwrap_or_default()
    }
}

pub fn big_icon() -> HICON {
    unsafe { app_icon(GetSystemMetrics(SM_CXICON)) }
}

pub fn small_icon() -> HICON {
    unsafe { app_icon(GetSystemMetrics(SM_CXSMICON)) }
}

// ------------------------------------------------------------ Rückmeldungen der Module

/// Ein Modul meldet eine Änderung. Gebündelt über eine Nachricht, damit das Neuzeichnen
/// nie mitten in einer laufenden Aktion eines Moduls passiert.
fn module_changed() {
    if !CHANGE_PENDING.with(|p| p.replace(true)) {
        unsafe {
            let _ = PostMessageW(host(), WM_CHANGED, WPARAM(0), LPARAM(0));
        }
    }
}

fn glass_hooks() -> zenium_glass::Hooks {
    zenium_glass::Hooks { changed: module_changed, notice: ui::notice, hide_ui: ui::hide_temp, show_ui: ui::show }
}

fn media_hooks() -> zenium_media::Hooks {
    zenium_media::Hooks { changed: module_changed }
}

/// Tray-Symbol und -Text auf den aktuellen Stand bringen.
fn update_tray(force: bool) {
    let g = zenium_glass::view();
    let m = zenium_media::view();
    let glass_on = g.as_ref().map(|v| v.cfg.enabled).unwrap_or(false);
    let glass = match &g {
        Some(v) if !v.cfg.enabled => t("Glas aus", "Glass off"),
        Some(v) if v.status.active => t("Glas aktiv", "Glass active"),
        Some(_) => t("Glas wartet auf Helium", "Glass waiting for Helium"),
        None => "",
    };
    let mut tip = format!("Zenium · {glass}");
    if let Some(m) = &m {
        if !m.settings.enabled {
            tip.push_str(t(" · Player aus", " · Player off"));
        } else if let Some(n) = &m.now {
            tip.push_str("\n");
            tip.push_str(if n.playing { t("Spielt: ", "Playing: ") } else { t("Pausiert: ", "Paused: ") });
            tip.push_str(&n.title);
        }
    }
    let tip: String = tip.chars().take(120).collect();
    let light = win::system_light();
    with_shell(|s| s.tray.set(light, glass_on, &tip, force));
}

// ------------------------------------------------------------ Tray-Menü

fn status_line() -> String {
    let g = zenium_glass::view();
    let m = zenium_media::view();
    let glass = match &g {
        Some(v) if !v.cfg.enabled => t("Glas aus", "Glass off"),
        Some(v) if v.status.active => t("Glas aktiv", "Glass active"),
        Some(v) if v.status.windows > 0 && !v.status.flag_ok => t("Helium ohne Glas-Modus", "Helium without glass mode"),
        Some(_) => t("Glas wartet auf Helium", "Glass waiting for Helium"),
        None => t("Glas nicht gestartet", "Glass not started"),
    };
    let media = match &m {
        Some(v) if !v.settings.enabled => t("Player aus", "Player off").to_string(),
        Some(v) => match &v.now {
            Some(n) => format!("{}{}", if n.playing { t("Spielt: ", "Playing: ") } else { t("Pausiert: ", "Paused: ") }, n.title),
            None => t("keine Wiedergabe", "nothing playing").to_string(),
        },
        None => String::new(),
    };
    if media.is_empty() { glass.to_string() } else { format!("{glass} · {media}") }
}

fn toggle_menu() {
    // Daten außerhalb des Shell-Zugriffs sammeln
    let status = status_line();
    let glass_on = zenium_glass::view().map(|v| v.cfg.enabled).unwrap_or(false);
    let mv = zenium_media::view();
    let media_on = mv.as_ref().map(|v| v.settings.enabled).unwrap_or(false);
    let editing = mv.as_ref().map(|v| v.editing).unwrap_or(false);

    let old = with_shell(|s| {
        if let Some(m) = &mut s.menu {
            if !m.closing {
                m.close();
                return (None, true);
            }
        }
        // Ein noch ausblendendes Menü sofort wegräumen.
        let old = s.menu.take().map(|m| m.hwnd);
        // Der Klick aufs Tray-Symbol hat das Menü eben erst geschlossen: nicht gleich wieder öffnen.
        let just = s.menu_closed_at.map(|t| t.elapsed().as_millis() < 350).unwrap_or(false);
        (old, just)
    });
    let Some((old, skip)) = old else { return };
    if let Some(h) = old {
        unsafe {
            let _ = DestroyWindow(h);
        }
    }
    if skip {
        return;
    }
    let items = vec![
        Item::toggle(Id::Glass, '\u{E790}', t("Glas-Effekt", "Glass effect"), None, glass_on),
        Item::toggle(Id::Media, '\u{E8D6}', t("Media Player", "Media player"), None, media_on),
        Item::action(
            Id::Position,
            if editing { '\u{E8FB}' } else { '\u{E7C2}' },
            if editing { t("Anpassen beenden", "Finish adjusting") } else { t("Player-Position anpassen", "Adjust player position") },
            None,
        ),
        Item::sep(),
        Item::action(Id::Open, '\u{E713}', t("Einstellungen", "Settings"), None),
        Item::action(Id::Quit, '\u{E711}', t("Zenium beenden", "Quit Zenium"), None),
    ];
    // Grafik fürs Menü erst beim ersten Öffnen anlegen (spart Speicher, wenn nie benutzt).
    with_shell(|s| {
        if s.g.is_none() {
            s.g = Gfx::new().ok();
        }
        if let Some(g) = &s.g {
            s.menu = Some(Menu::show(Some(menu_proc), g, "Zenium", &status, items));
        }
    });
    unsafe {
        SetTimer(host(), T_MENU, 250, None);
    }
}

fn menu_action(id: Id, v: bool) {
    match id {
        Id::Glass => zenium_glass::set_enabled(v),
        Id::Media => zenium_media::update(|s| s.enabled = v),
        Id::Position => {
            if zenium_media::toggle_edit() {
                ui::notice(t("Player in Helium ziehen. Rechter Rand ändert die Breite, dann „Fertig“.", "Drag the player inside Helium. The right edge changes the width, then click “Done”."));
            }
        }
        Id::Open => ui::show(),
        Id::Quit => quit(),
        Id::Info => {}
    }
    ui::refresh_views();
    ui::invalidate();
}

pub fn quit() {
    ui::hide();
    zenium_media::stop();
    zenium_glass::stop(); // stellt Helium wieder her
    with_shell(|s| s.tray.remove());
    unsafe {
        let _ = DestroyWindow(host());
    }
}

// ------------------------------------------------------------ Fensterprozeduren

unsafe extern "system" fn host_proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_TRAY => {
            match (lp.0 & 0xFFFF) as u32 {
                WM_LBUTTONUP => ui::toggle(),
                WM_RBUTTONUP => toggle_menu(),
                _ => {}
            }
            LRESULT(0)
        }
        WM_CHANGED => {
            CHANGE_PENDING.with(|p| p.set(false));
            update_tray(false);
            ui::invalidate();
            LRESULT(0)
        }
        WM_APP_SHOW => {
            ui::show();
            LRESULT(0)
        }
        WM_MENU_CLOSE => {
            with_shell(|s| {
                if let Some(m) = &mut s.menu {
                    if !m.closing {
                        m.close();
                        s.menu_closed_at = Some(Instant::now());
                    }
                }
            });
            LRESULT(0)
        }
        WM_TIMER if wp.0 == T_MENU => {
            // Falls Windows dem Menü den Fokus verweigert hat, kommt kein "inaktiv": dann hier schließen.
            let open = with_shell(|s| {
                if let Some(m) = &mut s.menu {
                    if !m.closing && m.age_ms() > 600 && GetForegroundWindow() != m.hwnd {
                        m.close();
                    }
                    true
                } else {
                    false
                }
            });
            if open != Some(true) {
                let _ = KillTimer(h, T_MENU);
            }
            LRESULT(0)
        }
        WM_TIMER if wp.0 == T_ANIM => {
            let running = with_shell(|s| {
                let r = match (&mut s.menu, &s.g) {
                    (Some(m), Some(g)) => m.anim_step(g),
                    _ => false,
                };
                if s.menu.as_ref().map(|m| m.closed).unwrap_or(false) {
                    s.menu = None;
                    // Zeichenspeicher des Menüs freigeben; beim nächsten Öffnen neu angelegt.
                    s.g = None;
                }
                r
            });
            if running != Some(true) {
                let _ = KillTimer(h, T_ANIM);
            }
            LRESULT(0)
        }
        WM_SETTINGCHANGE => {
            let p = PCWSTR(lp.0 as *const u16);
            if !p.is_null() && p.to_string().unwrap_or_default() == "ImmersiveColorSet" {
                update_tray(true);
                ui::theme_changed();
            }
            DefWindowProcW(h, msg, wp, lp)
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ if msg == TASKBAR_CREATED.with(|t| t.get()) && msg != 0 => {
            // Explorer neu gestartet: Symbol wieder anmelden.
            with_shell(|s| s.tray.readd());
            update_tray(true);
            LRESULT(0)
        }
        _ => DefWindowProcW(h, msg, wp, lp),
    }
}

fn post_host(msg: u32) {
    unsafe {
        let _ = PostMessageW(host(), msg, WPARAM(0), LPARAM(0));
    }
}

unsafe extern "system" fn menu_proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_ACTIVATE => {
            if (wp.0 & 0xFFFF) as u32 == WA_INACTIVE {
                post_host(WM_MENU_CLOSE);
            }
            DefWindowProcW(h, msg, wp, lp)
        }
        WM_KEYDOWN if wp.0 == VK_ESCAPE.0 as usize => {
            post_host(WM_MENU_CLOSE);
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            with_shell(|s| {
                if let (Some(m), Some(g)) = (&mut s.menu, &s.g) {
                    m.on_move(lp, g);
                }
            });
            LRESULT(0)
        }
        WM_MOUSELEAVE_ => {
            with_shell(|s| {
                if let (Some(m), Some(g)) = (&mut s.menu, &s.g) {
                    m.on_leave(g);
                }
            });
            LRESULT(0)
        }
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
            with_shell(|s| {
                if let (Some(m), Some(g)) = (&mut s.menu, &s.g) {
                    m.on_down(lp, g);
                }
            });
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            // Erst auswerten, dann (außerhalb des Shell-Zugriffs) die Aktion ausführen.
            let r = with_shell(|s| match (&mut s.menu, &s.g) {
                (Some(m), Some(g)) => m.on_up(lp, g),
                _ => None,
            })
            .flatten();
            if let Some((id, v)) = r {
                menu_action(id, v);
            }
            LRESULT(0)
        }
        _ => DefWindowProcW(h, msg, wp, lp),
    }
}

// ------------------------------------------------------------ Start

fn main() {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        if std::env::args().any(|a| a == "--diag") {
            // Fehlersuche Media Player: 3 s Zeit, um Helium nach vorne zu holen.
            std::thread::sleep(std::time::Duration::from_secs(3));
            let dir = std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.to_path_buf())).unwrap_or_default();
            let log = zenium_media::diagnose(&dir);
            let text = windows::core::HSTRING::from(format!("{log}\nGespeichert in {}", dir.display()));
            MessageBoxW(None, &text, w!("Zenium Diagnose"), MB_OK);
            return;
        }
        if std::env::args().any(|a| a == "--log") {
            if let Some(dir) = std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.to_path_buf())) {
                zenium_media::enable_log(&dir.join("zenium-log.txt"));
            }
        }
        let tray_only = std::env::args().any(|a| a == "--tray");
        let _mutex = CreateMutexW(None, true, w!("Local\\Zenium"));
        if GetLastError() == ERROR_ALREADY_EXISTS {
            // Läuft schon: dort das Fenster öffnen.
            if let Ok(o) = FindWindowW(HOST_CLASS, None) {
                let _ = PostMessageW(o, WM_APP_SHOW, WPARAM(0), LPARAM(0));
            }
            return;
        }
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);

        let first_run = !system::dir().exists();
        system::repair_autostart();
        i18n::set(system::load_lang());

        let inst = GetModuleHandleW(None).unwrap_or_default();
        let wc = WNDCLASSW { lpfnWndProc: Some(host_proc), hInstance: inst.into(), lpszClassName: HOST_CLASS, ..Default::default() };
        RegisterClassW(&wc);
        // Unsichtbares Fenster als Besitzer: so bekommt das Einstellungsfenster kein Taskleisten-Symbol.
        let h = CreateWindowExW(WS_EX_TOOLWINDOW, HOST_CLASS, w!("Zenium"), WS_POPUP, 0, 0, 0, 0, None, None, inst, None)
            .unwrap_or_default();
        HOST.store(h.0 as isize, Ordering::Relaxed);
        TASKBAR_CREATED.with(|t| t.set(RegisterWindowMessageW(w!("TaskbarCreated"))));
        let _ = ChangeWindowMessageFilterEx(h, TASKBAR_CREATED.with(|t| t.get()), MSGFLT_ALLOW, None);

        SHELL.with(|s| *s.borrow_mut() = Some(Shell { tray: Tray::new(h), g: None, menu: None, menu_closed_at: None }));
        ui::init();

        // Die beiden Funktionen starten unabhängig voneinander.
        zenium_glass::start(glass_hooks());
        if !zenium_media::start(media_hooks()) {
            ui::notice(t("Der Media Player konnte nicht starten (Zeichnen nicht möglich).", "The media player could not start (drawing not available)."));
        }
        update_tray(true);

        if !tray_only || first_run {
            ui::show();
        }

        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&m);
            DispatchMessageW(&m);
        }
    }
}
