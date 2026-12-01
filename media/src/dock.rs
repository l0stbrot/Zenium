// Das eigentliche Player-Fenster. Es gehört (Win32-"Owner") dem Helium-Fenster:
// liegt dadurch immer direkt über Helium, nie über anderen Programmen, und Windows
// blendet es beim Minimieren von Helium automatisch mit aus.

use std::cell::Cell;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Instant;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::media::{Cmd, Cover, Media, Snapshot};
use crate::render::{rf, Col, Gfx, Painter, Surface};
use crate::settings::Settings;
use crate::{detect, tracker, win};

pub const CLASS: PCWSTR = w!("ZeniumMediaPlayer");

thread_local! {
    /// Mauszeiger, den WM_SETCURSOR setzt (ohne den Zustand ausleihen zu müssen).
    pub static CURSOR: Cell<PCWSTR> = const { Cell::new(IDC_ARROW) };
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Hit {
    None,
    Back,
    Prev,
    Play,
    Next,
    Fwd,
    Seek,
    Tab(usize),
    Done,
    Move,
    Resize,
    Vol,
    VolBar,
}

struct Pal {
    card: Col,
    fg: Col,
    muted: Col,
    hover: Col,
    pressed: Col,
}

fn palette(bar: Col) -> Pal {
    let dark = bar.lum() < 0.5;
    let fg = if dark { Col::rgb(0xEE, 0xEF, 0xF2) } else { Col::rgb(0x1A, 0x1B, 0x1F) };
    Pal {
        card: bar.mix(fg, if dark { 0.07 } else { 0.05 }),
        fg,
        muted: fg.a(0x9A as f32 / 255.0),
        hover: fg.a(0x1F as f32 / 255.0),
        pressed: fg.a(0x30 as f32 / 255.0),
    }
}

/// Wo was liegt, in DIP relativ zur oberen linken Ecke (aufgeklappt).
/// Die Tastenreihe liegt immer unten; eingeklappt ist nur sie sichtbar (`compact_h`).
struct Layout {
    h: f32,
    compact_h: f32,
    tabs: Vec<D2D_RECT_F>,
    cover: D2D_RECT_F,
    text_x: f32,
    row_y: f32,
    track: D2D_RECT_F,
    seek: D2D_RECT_F,
    /// Zeit links/rechts neben dem Fortschritt (leer, wenn zu schmal).
    t_left: Option<D2D_RECT_F>,
    t_right: Option<D2D_RECT_F>,
    /// Kleines Cover links in der Tastenreihe (nur eingeklappt sichtbar).
    mini: Option<D2D_RECT_F>,
    btns: Vec<(Hit, D2D_RECT_F)>,
}

fn contains(r: &D2D_RECT_F, x: f32, y: f32) -> bool {
    x >= r.left && x < r.right && y >= r.top && y < r.bottom
}


/// `pad`: Rand unter der Tastenreihe (gespiegelt oben: darüber). Oben in der Tableiste knapp,
/// damit der Player in der niedrigen Leiste größer werden kann.
fn layout(w: f32, tabs: usize, skip: bool, pad: f32) -> Layout {
    let mut y = 8.0;
    let mut tab_rects = Vec::new();
    if tabs >= 2 {
        let n = tabs.min(4);
        let cell = (w - 16.0) / n as f32;
        for i in 0..n {
            let x = 8.0 + cell * i as f32;
            let right = if i + 1 == n { x + cell } else { x + cell - 4.0 };
            tab_rects.push(rf(x, y, right, y + 28.0));
        }
        y += 36.0;
    }
    let cover = rf(8.0, y, 48.0, y + 40.0);
    let row_y = y;
    y += 40.0 + 6.0;

    // Fortschritt wie in Zen: 0:12 ━━━━━━━━ 2:29:18
    let times = w >= 200.0;
    let tw = 40.0;
    let (bl, br) = if times { (8.0 + tw + 4.0, w - 8.0 - tw - 4.0) } else { (8.0, w - 8.0) };
    let seek = rf(bl, y, br, y + 14.0);
    let track = rf(bl, y + 5.0, br, y + 9.0);
    let t_left = times.then(|| rf(8.0, y, 8.0 + tw, y + 14.0));
    let t_right = times.then(|| rf(w - 8.0 - tw, y, w - 8.0, y + 14.0));
    y += 14.0 + 4.0;

    // Tastenreihe: [Cover] … [10s zurück] Zurück (Play) Weiter [10s vor] … [Lautstärke]
    // Die Tasten werden im freien Platz zwischen Cover und Lautsprecher zentriert. Reicht er nicht,
    // fällt zuerst das kleine Cover weg (aufgeklappt steht es ohnehin oben), dann rücken die Tasten
    // enger zusammen; die 10-Sekunden-Tasten bleiben, solange der Platz irgendwie reicht.
    let row_top = y;
    let vol = w >= 160.0;
    let right_end = if vol { w - 8.0 - 26.0 - 2.0 } else { w - 8.0 };
    let group = |skip: bool, tight: bool| -> Vec<(Hit, f32, f32, f32)> {
        // (Breite Zurück/Weiter, Breite 10 s, Play, Abstand um Play)
        let (bw, sw, pw, pg) = if tight { (24.0, 22.0, 28.0, 2.0) } else { (26.0, 24.0, 30.0, 5.0) };
        let mut v = Vec::new();
        if skip {
            v.push((Hit::Back, sw, 0.0, 0.0));
        }
        v.push((Hit::Prev, bw, 0.0, 0.0));
        v.push((Hit::Play, pw, pg, pg));
        v.push((Hit::Next, bw, 0.0, 0.0));
        if skip {
            v.push((Hit::Fwd, sw, 0.0, 0.0));
        }
        v
    };
    let width = |v: &Vec<(Hit, f32, f32, f32)>| v.iter().map(|i| i.1 + i.2 + i.3).sum::<f32>();
    let mini_end = 10.0 + 24.0 + 2.0;
    let mut choice = None;
    // (Tasten, mit Mini-Cover) in absteigender Wunschreihenfolge
    for (sk, tight, mini) in [(skip, false, true), (skip, true, true), (skip, false, false), (skip, true, false), (false, false, true), (false, false, false), (false, true, false)] {
        let items = group(sk, tight);
        let left = if mini && w >= 150.0 { mini_end } else { 8.0 };
        if width(&items) <= right_end - left {
            choice = Some((items, left, mini && w >= 150.0));
            break;
        }
    }
    let (items, left, mini_on) = choice.unwrap_or_else(|| (group(false, true), 8.0, false));
    let total = width(&items);
    let mut x = left + ((right_end - left) - total) / 2.0;
    let mut btns = Vec::new();
    for (hit, bw, before, after) in items {
        x += before;
        let top = row_top + (34.0 - bw) / 2.0;
        btns.push((hit, rf(x, top, x + bw, top + bw)));
        x += bw + after;
    }
    if vol {
        btns.push((Hit::Vol, rf(w - 8.0 - 26.0, row_top + 4.0, w - 8.0, row_top + 30.0)));
    }
    let mini = mini_on.then(|| rf(10.0, row_top + 5.0, 34.0, row_top + 29.0));
    y += 34.0 + pad;
    Layout { h: y, compact_h: 6.0 + 34.0 + pad, tabs: tab_rects, cover, text_x: 58.0, row_y, track, seek, t_left, t_right, mini, btns }
}

/// Spiegelt das Layout senkrecht: Tastenreihe oben, Rest klappt nach unten auf
/// (für den Platz in den waagerechten Leisten oben im Fenster).
fn flip(mut l: Layout) -> Layout {
    let h = l.h;
    let f = |r: D2D_RECT_F| rf(r.left, h - r.bottom, r.right, h - r.top);
    l.tabs = l.tabs.into_iter().map(f).collect();
    l.cover = f(l.cover);
    l.row_y = l.cover.top;
    l.track = f(l.track);
    l.seek = f(l.seek);
    l.t_left = l.t_left.map(f);
    l.t_right = l.t_right.map(f);
    l.mini = l.mini.map(f);
    l.btns = l.btns.into_iter().map(|(hit, r)| (hit, f(r))).collect();
    l
}

/// Wo Helium seine Tabs hat (automatisch aus der Lage des Seiteninhalts erkannt).
#[derive(Clone, Copy, PartialEq, Debug)]
enum Side {
    /// Vertikale Tabs links: Player unten in der Seitenleiste.
    Left,
    /// Vertikale Tabs rechts.
    Right,
    /// Klassisch, Dynamisch, Kompakt: Player an einem freien Platz in den Leisten oben.
    Top,
}

fn ease(t: f32) -> f32 {
    // sanft an- und auslaufend
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn fmt_time(t: i64) -> String {
    let s = (t.max(0) / 10_000_000) as u64;
    let (h, m, sec) = (s / 3600, (s / 60) % 60, s % 60);
    if h > 0 { format!("{h}:{m:02}:{sec:02}") } else { format!("{m}:{sec:02}") }
}

struct Drag {
    start: POINT,
    left: f64,
    bottom: f64,
    width: f64,
    resize: bool,
}

pub struct Dock {
    pub hwnd: HWND,
    owner: HWND,
    shown: bool,
    alpha: f32,
    edit: bool,
    last_rect: RECT,
    bar: Col,
    pal: Pal,
    auto_width: Option<f64>,
    collapsed: bool,
    pending_key: f64,
    pending_hits: u32,
    last_h_px: i32,
    layout_works: bool,
    side: Side,
    /// Freier Platz oben (nur Side::Top), Seitenoberkante relativ zum Fenster, Inhaltsgröße
    /// beim letzten Suchen, Zeitpunkt der letzten Suche, Suche nachholen.
    slot: Option<detect::Slot>,
    content_top: i32,
    content_key: (i32, i32, i32, i32),
    top_scan_at: Option<Instant>,
    top_dirty: bool,
    /// Fenstergröße/Leisten haben sich geändert (neues Ergebnis sofort übernehmen),
    /// abweichendes Ergebnis wartet auf Bestätigung.
    top_resized: bool,
    top_pending: Option<Option<detect::Slot>>,
    /// Zuletzt geänderte Inhaltsgröße (Fenster wird gezogen): solange nicht suchen.
    top_resize_at: Option<Instant>,
    /// Angezeigte Größe oben; läuft weich auf `slot.f` zu.
    f_anim: f64,
    /// Geschwindigkeit von f_anim (Feder: weich, aber ohne Nachhinken).
    f_vel: f64,
    /// Nur Helium hat sich bewegt (`follow`): bei gleicher Größe nicht neu zeichnen, nur verschieben.
    light: bool,
    /// Fenstergröße bei der letzten Platzberechnung (ändert sie sich, wird gerade gezogen).
    last_fsize: (i32, i32),
    /// Woraus das zuletzt gezeichnete Bild entstand.
    render_key: Option<(i32, i32, u64, u32, u32, bool, bool)>,
    /// Bildquelle für die Messung oben (wird einmal festgelegt), Anzahl gleicher neuer Messungen.
    top_source: detect::Source,
    top_hits: u32,
    /// Letzter Grund, warum oben nicht gemessen wurde (nur fürs Protokoll).
    top_skip: &'static str,
    /// Player sitzt gerade oben (Tastenreihe oben, klappt nach unten auf).
    top: bool,
    pub status: &'static str,
    surf: Surface,
    scale: f64,
    w_dip: f32,
    hover: Hit,
    pressed: Hit,
    drag: Option<Drag>,
    tracking: bool,
    pub snap: Snapshot,
    pixbuf: Vec<u32>,
    countdown: i32,
    /// Aufgeklappt 0..1 (animiert), Maus ist über dem Player, seit wann draußen.
    expand: f32,
    hover_in: bool,
    leave_since: Option<Instant>,
    compact_on: bool,
    h_dip: f32,
    /// Lautstärke-Regler statt Fortschritt (Maus über dem Lautsprecher), gerade gezogen,
    /// zuletzt selbst gesetzter Wert (bis der Mixer ihn bestätigt).
    vol_mode: bool,
    vol_drag: bool,
    vol_local: Option<(f32, Instant)>,
    anim_at: Option<Instant>,
    // Bitmap-Cache fürs Cover, damit nicht jedes Bild neu hochgeladen wird
    _covers: HashMap<usize, Arc<Cover>>,
}

impl Dock {
    pub fn new(proc_: WNDPROC) -> Dock {
        let bar = theme_fallback();
        let mut d = Dock {
            hwnd: HWND::default(),
            owner: HWND::default(),
            shown: false,
            alpha: 0.0,
            edit: false,
            last_rect: RECT::default(),
            bar,
            pal: palette(bar),
            auto_width: None,
            collapsed: false,
            pending_key: f64::NAN,
            pending_hits: 0,
            last_h_px: 0,
            layout_works: false,
            side: Side::Left,
            slot: None,
            content_top: 0,
            content_key: (0, 0, 0, 0),
            top_scan_at: None,
            top_dirty: false,
            top_resized: false,
            top_pending: None,
            top_resize_at: None,
            f_anim: 1.0,
            f_vel: 0.0,
            light: false,
            last_fsize: (0, 0),
            render_key: None,
            top_source: detect::Source::Unknown,
            top_hits: 0,
            top_skip: "",
            top: false,
            status: crate::t("noch nicht erkannt", "not detected yet"),
            surf: Surface::new(),
            scale: 1.0,
            w_dip: 232.0,
            hover: Hit::None,
            pressed: Hit::None,
            drag: None,
            tracking: false,
            snap: Snapshot::default(),
            pixbuf: Vec::new(),
            countdown: 0,
            expand: 0.0,
            hover_in: false,
            leave_since: None,
            compact_on: true,
            h_dip: 0.0,
            vol_mode: false,
            vol_drag: false,
            vol_local: None,
            anim_at: None,
            _covers: HashMap::new(),
        };
        d.create(proc_);
        d
    }

    fn create(&mut self, proc_: WNDPROC) {
        unsafe {
            let hinst = GetModuleHandleW(None).unwrap_or_default();
            let wc = WNDCLASSW { lpfnWndProc: proc_, hInstance: hinst.into(), lpszClassName: CLASS, hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(), ..Default::default() };
            RegisterClassW(&wc); // beim zweiten Mal schlägt das fehl, die Klasse gibt es dann schon
            self.hwnd = CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                CLASS,
                w!("Zenium Media Player"),
                WS_POPUP,
                0, 0, 1, 1,
                None, None, hinst, None,
            )
            .unwrap_or_default();
        }
        self.owner = HWND::default();
        self.tracking = false;
        self.hover = Hit::None;
        self.pressed = Hit::None;
        self.drag = None;
        self.shown = false;
        self.alpha = 0.0;
        self.last_rect = RECT::default();
    }

    /// Fenster wurde mit seinem Besitzer zerstört: neues anlegen.
    pub fn ensure_window(&mut self, proc_: WNDPROC) {
        if unsafe { !IsWindow(self.hwnd).as_bool() } {
            self.create(proc_);
        }
    }

    pub fn is_edit(&self) -> bool {
        self.edit
    }

    pub fn set_edit(&mut self, on: bool, s: &Settings, m: &Media, g: &Gfx) {
        self.edit = on;
        if !on {
            s.save();
        }
        self.refresh(s, m, g);
    }

    pub fn refresh(&mut self, s: &Settings, m: &Media, g: &Gfx) {
        self.last_rect = RECT::default();
        self.snap = m.snapshot();
        self.update(s, g);
    }

    /// Helium hat sich bewegt oder in der Größe geändert.
    pub fn follow(&mut self, s: &Settings, g: &Gfx) {
        self.light = true;
        self.update(s, g);
        self.light = false;
        if tracker::take_foreground_changed() {
            self.sample_color(s, g);
        }
    }

    pub fn media_changed(&mut self, s: &Settings, m: &Media, g: &Gfx) {
        self.snap = m.snapshot();
        self.update(s, g);
    }

    fn tabs_count(&self, s: &Settings) -> usize {
        if s.multi_source { self.snap.sources.len() } else { 0 }
    }

    // ------------------------------------------------------------------ Position & Sichtbarkeit

    pub fn update(&mut self, s: &Settings, g: &Gfx) {
        let t = tracker::target();
        let visible = unsafe {
            !t.is_invalid() && IsWindow(t).as_bool() && IsWindowVisible(t).as_bool() && !IsIconic(t).as_bool()
        } && !win::is_cloaked(t)
            && !win::is_fullscreen(t);
        if visible {
            self.layout_works = self.detect_layout(s, t);
        }
        let top_mode = s.auto_width && self.side == Side::Top;
        // Tabs oben: Tabs und Knöpfe im Hintergrund über die Bedienungshilfe lesen lassen. Neu
        // gesucht wird, wenn sich Fenster oder Layout ändern (und bei Tab dazu/weg).
        // Nur solange der Player überhaupt zu sehen sein soll (sonst bleibt auch Helium unbehelligt).
        let would_show = s.enabled && visible && (self.edit || !s.hide_when_no_media || self.snap.state.is_some());
        crate::tabs::request((would_show && top_mode).then(|| (t, win::frame_bounds(t), self.content_top)));
        // Mit Tabs aus der Bedienungshilfe sofort (auch während des Ziehens) neu rechnen; kostet nichts.
        if visible && top_mode && self.top_source == detect::Source::Uia {
            self.scan_top(s, t);
        }
        // Oben ohne freien Platz: unten links zeigen (abschaltbar, dann ausblenden). Im
        // Anpassen-Modus immer unten links wie von Hand.
        let collapsed_hidden = s.auto_width && !self.edit && if top_mode { self.slot.is_none() && !s.top_fallback } else { self.collapsed };
        let wanted = s.enabled && visible && !collapsed_hidden && (self.edit || !s.hide_when_no_media || self.snap.state.is_some());

        if !wanted {
            // Kein Helium-Fenster mehr: Besitzer lösen, damit Windows unser Fenster nicht mit abräumt.
            if !self.owner.is_invalid() && (t != self.owner || unsafe { !IsWindow(self.owner).as_bool() }) {
                unsafe { SetWindowLongPtrW(self.hwnd, GWLP_HWNDPARENT, 0) };
                self.owner = HWND::default();
            }
            self.set_shown(false);
            self.hover_in = false;
            self.leave_since = None;
            return;
        }

        let mut owner_changed = false;
        if self.owner != t {
            unsafe { SetWindowLongPtrW(self.hwnd, GWLP_HWNDPARENT, t.0 as isize) };
            self.owner = t;
            owner_changed = true;
        }

        let dpi = win::dpi_scale(t);
        let r = win::frame_bounds(t);
        let slot = if top_mode { self.slot } else { None };
        // Oben wird der Player bei knappem Platz etwas kleiner gezeichnet (Faktor f).
        let scale = dpi * if slot.is_some() { self.f_anim } else { 1.0 };
        self.scale = scale;
        let w_dip = match slot {
            Some(_) => detect::nat_width(s.width),
            None => {
                let base = if s.auto_width && self.side != Side::Top { self.auto_width.unwrap_or(s.width) } else { s.width };
                base.min((r.right - r.left) as f64 / scale - s.offset_left - 4.0).max(120.0)
            }
        };
        self.w_dip = w_dip as f32;
        self.top = slot.is_some();
        let lay = self.cur_layout(s);
        self.compact_on = s.compact && !self.edit;
        let h_dip = lay.compact_h + (lay.h - lay.compact_h) * self.ex();
        self.h_dip = h_dip;

        let w = (w_dip * scale).round() as i32;
        // Fenster immer in voller Höhe (oben durchsichtig und damit für die Maus durchlässig):
        // Beim Aufklappen wird nur neu gezeichnet, nicht verschoben oder in der Größe geändert.
        let h = (lay.h as f64 * scale).round() as i32;
        // Für die Kantenerkennung immer die volle Höhe, damit sie nicht mit dem Aufklappen springt.
        self.last_h_px = (lay.h as f64 * scale).round() as i32;
        let (mut x, mut y) = match slot {
            Some(sl) => (r.left + (r.right - r.left).min(5000) - sl.xr - w, r.top + sl.y),
            None if s.auto_width && self.side == Side::Right => {
                (r.right - (s.offset_left * scale).round() as i32 - w, r.bottom - (s.offset_bottom * scale).round() as i32 - h)
            }
            None => (r.left + (s.offset_left * scale).round() as i32, r.bottom - (s.offset_bottom * scale).round() as i32 - h),
        };
        x = x.clamp(r.left, r.left.max(r.right - w));
        y = y.clamp(r.top, r.top.max(r.bottom - h));
        let rect = RECT { left: x, top: y, right: x + w, bottom: y + h };
        let moved = rect != self.last_rect;
        self.last_rect = rect;

        // Helium nur verschoben und Bild unverändert: Fenster nur mitziehen. Neu zeichnen kostet
        // mehr Zeit, als zwischen zwei Bewegungs-Ereignissen ist, und ließe den Player hinterherhinken.
        let key = (w, h, self.scale.to_bits(), self.w_dip.to_bits(), self.h_dip.to_bits(), self.top, self.compact_on);
        if std::mem::take(&mut self.light) && self.shown && !owner_changed && self.render_key == Some(key) {
            if moved {
                unsafe {
                    let _ = SetWindowPos(self.hwnd, None, x, y, 0, 0, SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_NOZORDER | SWP_NOSIZE | SWP_NOREDRAW);
                }
            }
            return;
        }
        self.render_key = Some(key);

        // Erst Inhalt (und Größe/Position) setzen, dann einsortieren und zeigen. Das Bild setzt
        // Größe und Lage gleich mit (UpdateLayeredWindow).
        self.render(s, g);

        if owner_changed || !self.shown {
            unsafe {
                // Direkt über Helium einsortieren, nicht über Fenster, die gerade vor Helium liegen.
                let mut after = GetWindow(t, GW_HWNDPREV).unwrap_or_default();
                while after == self.hwnd && !after.is_invalid() {
                    after = GetWindow(after, GW_HWNDPREV).unwrap_or_default();
                }
                if after.is_invalid() || win::ex_style(after) & WS_EX_TOPMOST.0 as isize != 0 {
                    after = HWND_TOP;
                }
                let _ = SetWindowPos(self.hwnd, after, x, y, w, h, SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_SHOWWINDOW);
            }
        }
        let _ = moved;

        if !self.shown {
            self.set_shown(true);
            self.sample_color(s, g);
        }
    }

    fn set_shown(&mut self, show: bool) {
        if show == self.shown {
            return;
        }
        self.shown = show;
        crate::start_anim();
    }

    /// Aufgeklappt-Anteil (mit Easing). Ohne Kompakt-Modus immer ganz aufgeklappt.
    fn ex(&self) -> f32 {
        if self.compact_on { ease(self.expand) } else { 1.0 }
    }

    /// Ein Schritt der Animationen (alle 16 ms): Ein-/Ausblenden und Auf-/Zuklappen.
    /// Liefert true, solange noch etwas läuft.
    pub fn anim_step(&mut self, s: &Settings, g: &Gfx) -> bool {
        // Maus ist gegangen: kurz warten (kein Flackern beim Streifen), dann zuklappen.
        if let Some(t0) = self.leave_since {
            let busy = self.drag.is_some() || self.vol_drag || self.pressed != Hit::None;
            if !busy && t0.elapsed().as_millis() >= 350 {
                self.leave_since = None;
                let c = win::cursor();
                let r = self.card_rect();
                if c.x >= r.left && c.x < r.right && c.y >= r.top && c.y < r.bottom {
                    self.tracking = false; // doch noch drin: beim nächsten Bewegen neu verfolgen
                } else {
                    self.hover_in = false;
                    self.vol_mode = false;
                }
            }
        }
        let ex_target = if self.hover_in && self.shown { 1.0 } else { 0.0 };
        let mut resized = false;
        // Nach echter Zeit statt nach Takten: Windows-Zeitgeber schwanken, die Bewegung nicht.
        let now = Instant::now();
        let dt = self.anim_at.map(|t| (now - t).as_secs_f32() * 1000.0).unwrap_or(16.0).clamp(1.0, 50.0);
        self.anim_at = Some(now);
        if self.expand != ex_target {
            let step = dt / 220.0;
            self.expand = if ex_target > self.expand { (self.expand + step).min(1.0) } else { (self.expand - step).max(0.0) };
            resized = self.compact_on && self.shown;
            if self.compact_on {
                let lay = self.cur_layout(s);
                self.h_dip = lay.compact_h + (lay.h - lay.compact_h) * self.ex();
            }
        }
        // Größe oben weich anpassen (Platz wird knapper/größer).
        let f_target = self.slot.map(|sl| sl.f).unwrap_or(self.f_anim);
        let mut sized = false;
        if self.top && ((self.f_anim - f_target).abs() > 0.001 || self.f_vel.abs() > 0.01) {
            // Kritisch gedämpfte Feder: folgt einem wandernden Ziel ohne Ruckeln (Geschwindigkeit
            // bleibt stetig) und kommt ohne Überschwingen in ~150 ms an. In kleinen Schritten
            // rechnen, damit schwankende Zeitgeber nichts ausmachen.
            let omega = 28.0f64;
            let mut left = dt as f64 / 1000.0;
            while left > 0.0 {
                let h = left.min(0.004);
                let acc = omega * omega * (f_target - self.f_anim) - 2.0 * omega * self.f_vel;
                self.f_vel += acc * h;
                self.f_anim += self.f_vel * h;
                left -= h;
            }
            if (self.f_anim - f_target).abs() <= 0.001 && self.f_vel.abs() <= 0.01 {
                self.f_anim = f_target;
                self.f_vel = 0.0;
            }
            sized = true;
        }
        let a_target = if self.shown { 1.0 } else { 0.0 };
        let mut faded = false;
        if self.alpha != a_target {
            let step = dt / if self.shown { 140.0 } else { 110.0 };
            self.alpha = if self.shown { (self.alpha + step).min(1.0) } else { (self.alpha - step).max(0.0) };
            if self.alpha <= 0.0 && !self.shown {
                unsafe {
                    let _ = ShowWindow(self.hwnd, SW_HIDE);
                }
            } else {
                faded = true;
            }
        }
        if sized {
            self.update(s, g); // neue Größe und Lage, zeichnet selbst
        } else if resized || faded {
            self.render(s, g);
        }
        let running = self.alpha != a_target || self.expand != ex_target || self.leave_since.is_some() || (self.top && (self.f_anim - f_target).abs() > 0.001);
        if !running {
            self.anim_at = None;
        }
        running
    }

    // ------------------------------------------------------------------ Takt

    /// Alle 250 ms (bei Wiedergabe) bzw. 1000 ms. Liefert das gewünschte Intervall.
    pub fn tick(&mut self, s: &Settings, g: &Gfx) -> u32 {
        if !s.enabled {
            // Player ausgeschaltet: nichts erkennen, nichts aufnehmen, nur selten nachsehen.
            if self.shown {
                self.update(s, g);
            }
            return 2000;
        }
        self.countdown -= 1;
        if self.countdown <= 0 {
            self.countdown = 12;
            tracker::refresh();
            self.update(s, g);
        }
        // Leistenfarbe selten nachprüfen (Pixel vom Bildschirm lesen ist langsam); bei
        // Fensterwechsel (aktiv/inaktiv ändert die Farbe) sofort, siehe `follow`.
        if self.shown && s.match_bar_color && self.countdown % 12 == 0 {
            self.sample_color(s, g);
        }
        if self.countdown % 2 == 0 {
            self.detect_pixels(s, g);
        }
        if self.top_dirty || self.countdown % 2 == 0 {
            self.detect_top(s, g);
        }
        let playing = self.snap.state.as_ref().map(|x| x.playing).unwrap_or(false);
        // Fortschritt nur neu zeichnen, wenn er zu sehen ist (eingeklappt im Kompakt-Modus nicht).
        let progress_visible = !(self.compact_on && self.expand <= 0.0);
        if self.shown && playing && progress_visible {
            self.render(s, g); // Fortschritt
            250
        } else {
            1000
        }
    }

    // ------------------------------------------------------------------ Breite der Tableiste

    /// Erkennt die Tab-Ausrichtung von Helium an der Lage des Seiteninhalts:
    /// viel Platz links = vertikale Tabs links, rechts = vertikale Tabs rechts,
    /// sonst Tabs oben (Klassisch, Dynamisch, Kompakt oder eingeklappte Seitenleiste).
    fn detect_layout(&mut self, s: &Settings, t: HWND) -> bool {
        if !s.auto_width {
            return false;
        }
        let r = win::frame_bounds(t);
        let Some(c) = detect::content_rect(t, r) else { return false };
        let sc = win::dpi_scale(t);
        let left = (c.left - r.left) as f64 / sc;
        let right = (r.right - c.right) as f64 / sc;
        if left >= 100.0 || right >= 100.0 {
            let side = if left >= right { Side::Left } else { Side::Right };
            if side != self.side {
                self.side = side;
                self.last_rect = RECT::default();
            }
            self.status = if side == Side::Left {
                crate::t("vertikale Tabs links", "vertical tabs on the left")
            } else {
                crate::t("vertikale Tabs rechts", "vertical tabs on the right")
            };
            self.apply_edge(s, if side == Side::Left { left } else { right }, true);
            return true;
        }
        let key = (c.left - r.left, c.top - r.top, c.right - c.left, c.bottom - c.top);
        let entered = self.side != Side::Top;
        if entered || key != self.content_key {
            self.side = Side::Top;
            self.content_key = key;
            self.content_top = c.top - r.top;
            self.top_dirty = true;
            self.top_resized = true;
            self.top_resize_at = Some(Instant::now());
            crate::log(&format!("Inhalt {key:?}{}", if entered { " (Modus oben)" } else { "" }));
        }
        // Beim Wechsel in den Modus sofort suchen. Während das Fenster gezogen wird, nicht
        // (Player hängt fest an der Ecke und läuft mit); danach im Takt.
        if self.top_dirty && (entered || self.slot.is_none() && self.top_scan_at.is_none()) {
            self.scan_top(s, t);
        }
        true
    }

    /// Freien Platz oben suchen. Liefert true, wenn sich Platz oder Sichtbarkeit geändert haben.
    fn scan_top(&mut self, s: &Settings, t: HWND) -> bool {
        let r = win::frame_bounds(t);
        let own = self.shown.then_some(self.last_rect);
        let mut buf = std::mem::take(&mut self.pixbuf);
        let m = detect::top_slot(t, r, r.top + self.content_top, win::dpi_scale(t), s.width, own, &mut self.top_source, &mut buf);
        self.pixbuf = buf;
        // Tabs aus der Bedienungshilfe brauchen kein Bild: Puffer (bis einige MB) freigeben.
        if self.top_source == detect::Source::Uia && self.pixbuf.capacity() > 0 {
            self.pixbuf = Vec::new();
        }
        self.top_scan_at = Some(Instant::now());
        self.top_dirty = false;
        let resized = std::mem::take(&mut self.top_resized);
        let slot = match m {
            detect::Measure::Done(sl) => sl,
            detect::Measure::Failed => {
                if self.top_source != detect::Source::Uia {
                    crate::log(&format!("scan {:?}: fehlgeschlagen, bleibt {:?}", self.top_source, self.slot));
                }
                return false;
            }
        };
        if self.top_source == detect::Source::Uia {
            return self.take_slot(slot, t, r);
        }
        self.status = if slot.is_some() {
            crate::t("Tabs oben, freier Platz gefunden", "tabs on top, free spot found")
        } else {
            crate::t("Tabs oben, kein freier Platz", "tabs on top, no free spot")
        };
        // Beruhigung: kleine Messschwankungen zählen als „gleich“. Größer werden nur bei deutlich
        // mehr Platz (Hysterese). Echte Änderungen gelten erst nach drei gleichen Messungen
        // hintereinander; nach einer Größenänderung des Fensters sofort.
        let near = |a: Option<detect::Slot>, b: Option<detect::Slot>| match (a, b) {
            (None, None) => true,
            (Some(a), Some(b)) => (a.xr - b.xr).abs() <= 6 && (a.y - b.y).abs() <= 3 && (b.f - a.f) < 0.12 && (a.f - b.f) < 0.05,
            _ => false,
        };
        let cur = self.slot;
        let verdict;
        if !resized && near(cur, slot) {
            self.top_pending = None;
            self.top_hits = 0;
            verdict = "gleich";
        } else if !resized && cur.is_some() {
            match self.top_pending {
                Some(p) if near(p, slot) || near(slot, p) => self.top_hits += 1,
                _ => {
                    self.top_pending = Some(slot);
                    self.top_hits = 1;
                }
            }
            verdict = if self.top_hits >= 3 { "übernommen" } else { "wartet" };
        } else {
            verdict = if resized { "übernommen (Größe)" } else { "übernommen (neu)" };
            self.top_hits = 3;
        }
        let tabs = if self.top_source == detect::Source::Uia { crate::tabs::latest(t, self.content_top).map(|f| format!(" {} Tabs", f.tabs)).unwrap_or_default() } else { String::new() };
        crate::log(&format!("scan {:?}{tabs}: {:?} -> {verdict} (aktuell {:?})", self.top_source, slot, cur));
        if self.top_hits < 3 || verdict == "gleich" {
            return false;
        }
        self.top_pending = None;
        self.top_hits = 0;
        if slot == cur {
            return false;
        }
        // Größe weich nachführen; beim ersten Erscheinen gleich in der richtigen Größe.
        match (cur, slot) {
            (Some(_), Some(_)) if self.shown => crate::start_anim(),
            (_, Some(n)) => {
                self.f_anim = n.f;
                self.f_vel = 0.0;
            }
            _ => {}
        }
        self.slot = slot;
        self.last_rect = RECT::default();
        true
    }

    /// Tabs aus der Bedienungshilfe sind genau: ohne Beruhigung sofort übernehmen. Nur beim
    /// Erscheinen etwas Luft verlangen, damit er an der Grenze nicht an- und ausgeht.
    fn take_slot(&mut self, mut slot: Option<detect::Slot>, t: HWND, r: RECT) -> bool {
        let cur = self.slot;
        let size = (r.right - r.left, r.bottom - r.top);
        let resizing = size != self.last_fsize;
        self.last_fsize = size;
        if cur.is_none() && slot.map(|n| n.f < detect::F_MIN + 0.06).unwrap_or(false) {
            slot = None;
        }
        self.status = if slot.is_some() {
            crate::t("Tabs oben, freier Platz gefunden", "tabs on top, free spot found")
        } else {
            crate::t("Tabs oben, kein Platz, unten links", "tabs on top, no room, bottom left")
        };
        if slot == cur {
            return false;
        }
        let big = match (cur, slot) {
            (Some(a), Some(b)) => (a.f - b.f).abs() >= 0.1 || a.xr != b.xr,
            _ => true,
        };
        if big {
            let tabs = crate::tabs::latest(t, self.content_top).map(|f| f.tabs).unwrap_or(0);
            crate::log(&format!("UIA {tabs} Tabs, Breite {}: {:?} (vorher {:?})", r.right - r.left, slot, cur));
        }
        // Während das Fenster gezogen wird: Größe hängt fest am Fenster (kein Nachlaufen, sonst
        // ragt der Player beim schnellen Kleinerziehen kurz in die Tabs). Sonst (Tab dazu/weg,
        // Korrektur nach dem Ziehen) weich über die Feder.
        match (cur, slot) {
            (Some(_), Some(n)) if self.shown && !resizing => {
                let _ = n;
                crate::start_anim()
            }
            (_, Some(n)) => {
                self.f_anim = n.f;
                self.f_vel = 0.0;
            }
            _ => {}
        }
        self.slot = slot;
        self.last_rect = RECT::default();
        true
    }

    /// Neues Ergebnis der Tab-Suche (aus dem Hintergrund-Thread gemeldet).
    pub fn tabs_changed(&mut self, s: &Settings, g: &Gfx) {
        if !s.auto_width || self.side != Side::Top || self.drag.is_some() {
            return;
        }
        let t = tracker::target();
        if t.is_invalid() {
            return;
        }
        self.scan_top(s, t);
        self.update(s, g);
    }

    /// Im Takt: Platz oben prüfen (Tabs können dazukommen, Leisten sich ändern). Mit Tabs aus der
    /// Bedienungshilfe nicht nötig: dann kommt jede Änderung als Meldung.
    fn detect_top(&mut self, s: &Settings, g: &Gfx) {
        if !s.auto_width || self.side != Side::Top || self.drag.is_some() || self.top_source == detect::Source::Uia {
            return;
        }
        let skip = |d: &mut Dock, why: &'static str| {
            if d.top_skip != why {
                crate::log(&format!("keine Messung: {why}"));
                d.top_skip = why;
            }
        };
        if self.hover_in {
            return skip(self, "Maus auf dem Player");
        }
        let t = tracker::target();
        if t.is_invalid() || unsafe { IsIconic(t).as_bool() } || win::is_fullscreen(t) || win::is_cloaked(t) {
            return skip(self, "Helium nicht sichtbar");
        }
        // Fenster wird gerade gezogen: erst danach messen.
        if self.top_resize_at.map(|at| at.elapsed().as_millis() < 250).unwrap_or(false) {
            return skip(self, "Fenster wird gezogen");
        }
        // Mit Platz häufig nur, solange Helium (oder ein Fenster von Helium) vorne ist; sonst selten.
        let fg = unsafe { GetForegroundWindow() };
        let front = !fg.is_invalid() && (fg == t || unsafe { GetAncestor(fg, GA_ROOTOWNER) } == t || win::same_process(fg, t));
        if self.slot.is_some() && !self.top_dirty && !front && self.countdown % 8 != 0 {
            return skip(self, "Helium nicht vorne");
        }
        self.top_skip = "";
        if self.scan_top(s, t) {
            self.update(s, g);
        }
    }

    fn detect_pixels(&mut self, s: &Settings, g: &Gfx) {
        if !s.auto_width || self.drag.is_some() || self.layout_works || self.side != Side::Left {
            return;
        }
        let t = tracker::target();
        if t.is_invalid() || unsafe { IsIconic(t).as_bool() } || win::is_fullscreen(t) {
            return;
        }
        if unsafe { GetForegroundWindow() } != t {
            return;
        }
        let sc = win::dpi_scale(t);
        let r = win::frame_bounds(t);
        let h = if self.last_h_px > 0 { self.last_h_px } else { (108.0 * sc).round() as i32 };
        let top = r.bottom - (s.offset_bottom * sc).round() as i32 - h;
        let mut buf = std::mem::take(&mut self.pixbuf);
        let edge = detect::pixel_edge(r, sc, top, &mut buf);
        self.pixbuf = buf;
        let Some(edge) = edge else { return }; // keine sichere Kante: alten Wert behalten, nie raten
        self.status = crate::t("über die Farbkante", "from the color edge");
        if self.apply_edge(s, edge, false) {
            self.update(s, g);
        }
    }

    /// Liefert true, wenn sich Breite oder Eingeklappt-Zustand geändert haben.
    fn apply_edge(&mut self, s: &Settings, edge: f64, confirmed: bool) -> bool {
        let collapsed = edge < 100.0;
        // Rechts derselbe Abstand wie links, damit der Player mittig in der Leiste sitzt.
        let width = (edge - 2.0 * s.offset_left).max(120.0).round();
        let key = if collapsed { -1.0 } else { width };
        if !confirmed {
            // Farbkante erst übernehmen, wenn zwei Messungen hintereinander dasselbe sagen.
            if (key - self.pending_key).abs() <= 1.0 {
                self.pending_hits += 1;
            } else {
                self.pending_key = key;
                self.pending_hits = 1;
            }
            if self.pending_hits < 2 {
                return false;
            }
        }
        let changed = collapsed != self.collapsed || (!collapsed && self.auto_width.map(|a| (a - width).abs() > 0.5).unwrap_or(true));
        if !changed {
            return false;
        }
        self.collapsed = collapsed;
        if !collapsed {
            self.auto_width = Some(width);
        }
        self.last_rect = RECT::default();
        true
    }

    // ------------------------------------------------------------------ Farbe der Tableiste

    // Liest ein paar Pixel der Helium-Tableiste direkt neben dem Player und übernimmt deren Farbe.
    fn sample_color(&mut self, s: &Settings, g: &Gfx) {
        if !s.match_bar_color || !self.shown || self.owner.is_invalid() {
            return;
        }
        let r = self.card_rect();
        let sc = win::dpi_scale(self.owner);
        let d = |dip: f64| (dip * sc).round() as i32;
        let (mx, my) = ((r.left + r.right) / 2, (r.top + r.bottom) / 2);
        let mut pts = Vec::new();
        if self.top {
            // Oben: links und rechts neben der Tastenreihe.
            let cy = r.top + (self.cur_layout(s).compact_h as f64 * self.scale / 2.0).round() as i32;
            pts.push(POINT { x: r.left - d(5.0), y: cy });
            pts.push(POINT { x: r.right + d(5.0), y: cy });
            pts.push(POINT { x: r.right + d(9.0), y: cy });
        } else if s.offset_bottom >= 4.0 {
            pts.push(POINT { x: mx, y: r.bottom + d(s.offset_bottom / 2.0) });
        }
        if s.offset_left >= 4.0 && !self.top {
            pts.push(POINT { x: r.left - d(s.offset_left / 2.0), y: my });
        }
        if !self.top {
            pts.push(POINT { x: r.left + d(6.0), y: r.top - d(4.0) });
            pts.push(POINT { x: r.right - d(6.0), y: r.top - d(4.0) });
            pts.push(POINT { x: r.right + d(3.0), y: my });
        }

        let mut counts: Vec<(u32, u32)> = Vec::new();
        unsafe {
            let hdc = GetDC(None);
            for p in pts {
                // Nur Pixel zählen, die wirklich zu Helium gehören (kein anderes Fenster davor).
                let at = WindowFromPoint(p);
                if at.is_invalid() || GetAncestor(at, GA_ROOT) != self.owner {
                    continue;
                }
                let c = GetPixel(hdc, p.x, p.y).0;
                if c == 0xFFFF_FFFF {
                    continue;
                }
                match counts.iter_mut().find(|e| e.0 == c) {
                    Some(e) => e.1 += 1,
                    None => counts.push((c, 1)),
                }
            }
            ReleaseDC(None, hdc);
        }
        // Häufigste Farbe gewinnt, damit ein gehoverter Tab das Ergebnis nicht verfälscht.
        let Some(&(c, _)) = counts.iter().max_by_key(|e| e.1) else { return };
        let col = Col::rgb(c as u8, (c >> 8) as u8, (c >> 16) as u8);
        if col != self.bar {
            self.apply_colors(col, s);
            self.render(s, g);
        }
    }

    pub fn apply_colors(&mut self, mut bar: Col, s: &Settings) {
        if !s.match_bar_color {
            if let Some((r, gg, b)) = s.parse_fallback() {
                bar = Col::rgb(r, gg, b);
            }
        }
        self.bar = bar;
        self.pal = palette(bar);
    }

    pub fn reset_colors(&mut self, s: &Settings) {
        self.apply_colors(theme_fallback(), s);
    }

    // ------------------------------------------------------------------ Zeichnen

    pub fn render(&mut self, s: &Settings, g: &Gfx) {
        let r = self.last_rect;
        let (w, h) = (r.right - r.left, r.bottom - r.top);
        if w <= 0 || h <= 0 {
            return;
        }
        let sc = self.scale as f32;
        let wd = self.w_dip;
        let lay = self.cur_layout(s);
        let (hd, ex) = (self.h_dip, self.ex());
        let vol = self.shown_volume();
        let vm = self.vol_mode;
        let snap = &self.snap;
        let pal = &self.pal;
        let (hover, pressed, edit, top) = (self.hover, self.pressed, self.edit, self.top);
        let _ = self.surf.draw(g, w, h, sc, |p| {
            draw(p, pal, &lay, wd, hd, ex, snap, hover, pressed, edit, vol, vm, top);
        });
        let alpha = (self.alpha.clamp(0.0, 1.0) * 255.0).round() as u8;
        self.surf.present(self.hwnd, r.left, r.top, alpha);
    }

    /// Layout des Players: Tastenreihe unten (oben gespiegelt, wenn der Player oben sitzt).
    fn cur_layout(&self, s: &Settings) -> Layout {
        let l = layout(self.w_dip, self.tabs_count(s), s.show_skip_buttons, if self.top { 2.0 } else { 6.0 });
        if self.top { flip(l) } else { l }
    }

    /// Sichtbare Karte in Bildschirmpixeln (unten bzw. oben im Fenster, Höhe je nach Aufklappen).
    fn card_rect(&self) -> RECT {
        let mut r = self.last_rect;
        let h = (self.h_dip as f64 * self.scale).round() as i32;
        if self.top {
            r.bottom = r.top + h;
        } else {
            r.top = r.bottom - h;
        }
        r
    }

    /// Lautstärke zum Anzeigen: eben selbst gesetzt, sonst was der Mixer meldet.
    fn shown_volume(&self) -> Option<(f32, bool)> {
        let st = self.snap.state.as_ref()?;
        let v = st.volume?;
        match self.vol_local {
            Some((lv, t)) if t.elapsed().as_millis() < 1500 => Some((lv, st.muted && lv <= 0.0)),
            _ => Some((v, st.muted)),
        }
    }

    fn set_volume(&mut self, v: f32, m: &Media) {
        let v = (v * 100.0).round().clamp(0.0, 100.0) / 100.0;
        self.vol_local = Some((v, Instant::now()));
        m.send(Cmd::Volume(v));
    }

    /// Bereich vom Regler bis zum Lautsprecher: solange die Maus hier ist, bleibt der Regler sichtbar.
    fn in_vol_zone(&self, s: &Settings, x: f32, y: f32) -> bool {
        let lay = self.cur_layout(s);
        let Some((_, v)) = lay.btns.iter().find(|b| b.0 == Hit::Vol) else { return false };
        let (lo, hi) = if self.top { (v.top, lay.seek.bottom + 4.0) } else { (lay.seek.top - 4.0, v.bottom) };
        x >= lay.seek.left - 6.0 && y >= lo && y < hi
    }

    fn volume_at(&self, s: &Settings, x: f32) -> f32 {
        let lay = self.cur_layout(s);
        ((x - lay.track.left) / (lay.track.right - lay.track.left)).clamp(0.0, 1.0)
    }

    /// Mausrad über Lautsprecher oder Lautstärke-Regler: ±5 %.
    pub fn on_wheel(&mut self, delta: i16, l: LPARAM, s: &Settings, m: &Media, g: &Gfx) {
        let mut p = POINT { x: (l.0 & 0xFFFF) as i16 as i32, y: ((l.0 >> 16) & 0xFFFF) as i16 as i32 };
        unsafe {
            let _ = ScreenToClient(self.hwnd, &mut p);
        }
        let (x, y) = (p.x as f32 / self.scale as f32, p.y as f32 / self.scale as f32);
        let h = self.hit(s, x, y);
        if h != Hit::Vol && h != Hit::VolBar {
            return;
        }
        let Some((v, _)) = self.shown_volume() else { return };
        self.set_volume(v + 0.05 * (delta as f32 / 120.0), m);
        self.render(s, g);
    }

    // ------------------------------------------------------------------ Maus

    fn hit(&self, s: &Settings, x: f32, y: f32) -> Hit {
        let lay = self.cur_layout(s);
        if if self.top { y >= self.h_dip } else { y < lay.h - self.h_dip } {
            return Hit::None; // außerhalb der (eingeklappten) Karte
        }
        if self.edit {
            if contains(&done_rect(self.w_dip, lay.h), x, y) {
                return Hit::Done;
            }
            return if x > self.w_dip - 10.0 { Hit::Resize } else { Hit::Move };
        }
        for (i, t) in lay.tabs.iter().enumerate() {
            if contains(t, x, y) {
                return Hit::Tab(i);
            }
        }
        let st = self.snap.state.as_ref();
        for (hit, r) in &lay.btns {
            if contains(r, x, y) {
                let ok = match (hit, st) {
                    (_, None) => false,
                    (Hit::Prev, Some(s)) => s.can_prev,
                    (Hit::Next, Some(s)) => s.can_next,
                    (Hit::Play, Some(s)) => s.can_play_pause,
                    (Hit::Vol, Some(s)) => s.volume.is_some(),
                    (_, Some(s)) => s.can_seek,
                };
                return if ok { *hit } else { Hit::None };
            }
        }
        if contains(&lay.seek, x, y) || (self.vol_mode && y >= lay.seek.top - 3.0 && y < lay.seek.bottom + 3.0 && x >= lay.seek.left - 6.0 && x < lay.seek.right + 6.0) {
            if self.vol_mode && st.map(|s| s.volume.is_some()).unwrap_or(false) {
                return Hit::VolBar;
            }
            if let Some(s) = st {
                if s.can_seek && s.duration > 0 {
                    return Hit::Seek;
                }
            }
        }
        Hit::None
    }

    fn local(&self, l: LPARAM) -> (f32, f32) {
        let x = (l.0 & 0xFFFF) as i16 as f32 / self.scale as f32;
        let y = ((l.0 >> 16) & 0xFFFF) as i16 as f32 / self.scale as f32;
        (x, y)
    }

    pub fn on_move(&mut self, l: LPARAM, s: &mut Settings, m: &Media, g: &Gfx) {
        self.leave_since = None;
        if !self.hover_in {
            self.hover_in = true;
            if self.compact_on {
                crate::start_anim();
            }
            // Lautstärke frisch lesen (kann im Windows-Mixer geändert worden sein).
            if let Some(src) = self.snap.sources.iter().find(|x| x.selected) {
                m.send(Cmd::Refresh(src.id.clone()));
            }
        }
        if self.vol_drag {
            let (x, _) = self.local(l);
            let v = self.volume_at(s, x);
            self.set_volume(v, m);
            self.render(s, g);
            return;
        }
        if !self.tracking {
            let mut tme = TRACKMOUSEEVENT { cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: self.hwnd, dwHoverTime: 0 };
            unsafe {
                let _ = TrackMouseEvent(&mut tme);
            }
            self.tracking = true;
        }
        if let Some(d) = &self.drag {
            let now = win::cursor();
            let (dx, dy) = ((now.x - d.start.x) as f64 / self.scale, (now.y - d.start.y) as f64 / self.scale);
            if d.resize {
                s.width = (d.width + dx).max(140.0).round();
            } else {
                s.offset_left = (d.left + dx).max(0.0).round();
                s.offset_bottom = (d.bottom - dy).max(0.0).round();
            }
            self.update(s, g);
            return;
        }
        let (x, y) = self.local(l);
        let mut h = self.hit(s, x, y);
        // Über dem Lautsprecher wird der Fortschritt zum Lautstärke-Regler, bis die Maus beide verlässt.
        let vm = h == Hit::Vol || (self.vol_mode && self.in_vol_zone(s, x, y));
        if vm != self.vol_mode {
            self.vol_mode = vm;
            h = self.hit(s, x, y);
            self.render(s, g);
        }
        CURSOR.with(|c| {
            c.set(match h {
                Hit::Move => IDC_SIZEALL,
                Hit::Resize => IDC_SIZEWE,
                Hit::Seek | Hit::VolBar => IDC_HAND,
                _ => IDC_ARROW,
            })
        });
        if h != self.hover {
            self.hover = h;
            self.render(s, g);
        }
    }

    pub fn on_leave(&mut self, s: &Settings, g: &Gfx) {
        self.tracking = false;
        if self.hover_in {
            self.leave_since = Some(Instant::now());
            crate::start_anim();
        }
        if self.vol_mode && !self.vol_drag {
            self.vol_mode = false;
            self.hover = Hit::None;
            self.render(s, g);
        }
        if self.drag.is_none() && (self.hover != Hit::None || self.pressed != Hit::None) {
            self.hover = Hit::None;
            self.pressed = Hit::None;
            self.render(s, g);
        }
    }

    /// Liefert true, wenn der Anpassen-Modus über „Fertig“ beendet wurde.
    pub fn on_down(&mut self, l: LPARAM, s: &mut Settings, m: &Media, g: &Gfx) {
        let (x, y) = self.local(l);
        let h = self.hit(s, x, y);
        self.pressed = h;
        unsafe { SetCapture(self.hwnd) };
        match h {
            Hit::Move | Hit::Resize => {
                let resize = h == Hit::Resize;
                // Breite von Hand ziehen schaltet die automatische Breite ab.
                if resize && s.auto_width {
                    s.auto_width = false;
                    s.width = self.w_dip.round() as f64;
                }
                self.drag = Some(Drag { start: win::cursor(), left: s.offset_left, bottom: s.offset_bottom, width: s.width, resize });
            }
            Hit::VolBar => {
                self.vol_drag = true;
                let v = self.volume_at(s, x);
                self.set_volume(v, m);
            }
            Hit::Seek => {
                if let Some(st) = &self.snap.state {
                    let lay = self.cur_layout(s);
                    let f = ((x - lay.track.left) / (lay.track.right - lay.track.left)).clamp(0.0, 1.0);
                    m.send(Cmd::Seek((st.duration as f64 * f as f64) as i64));
                }
            }
            _ => {}
        }
        self.render(s, g);
    }

    /// Liefert true, wenn „Fertig“ gedrückt wurde.
    pub fn on_up(&mut self, l: LPARAM, s: &mut Settings, m: &Media, g: &Gfx) -> bool {
        unsafe {
            let _ = ReleaseCapture();
        }
        if self.vol_drag {
            self.vol_drag = false;
            self.pressed = Hit::None;
            self.render(s, g);
            return false;
        }
        if self.drag.take().is_some() {
            s.save();
            self.pressed = Hit::None;
            return false;
        }
        let (x, y) = self.local(l);
        let h = self.hit(s, x, y);
        let was = self.pressed;
        self.pressed = Hit::None;
        let mut done = false;
        if h == was {
            match h {
                Hit::Play => m.send(Cmd::Toggle),
                Hit::Prev => m.send(Cmd::Prev),
                Hit::Next => m.send(Cmd::Next),
                Hit::Back => self.skip(m, -10),
                Hit::Fwd => self.skip(m, 10),
                Hit::Vol => {
                    self.vol_local = None;
                    m.send(Cmd::ToggleMute);
                }
                Hit::Tab(i) => {
                    if let Some(src) = self.snap.sources.get(i) {
                        m.send(Cmd::Select(src.id.clone()));
                    }
                }
                Hit::Done => done = true,
                _ => {}
            }
        }
        self.render(s, g);
        done
    }

    fn skip(&self, m: &Media, secs: i64) {
        let Some(st) = &self.snap.state else { return };
        if !st.can_seek {
            return;
        }
        let max = (st.duration - 10_000_000).max(0);
        let pos = (st.current_position() + secs * 10_000_000).clamp(0, max);
        m.send(Cmd::Seek(pos));
    }
}

fn theme_fallback() -> Col {
    if win::apps_light() { Col::rgb(0xF3, 0xF3, 0xF3) } else { Col::rgb(0x20, 0x21, 0x24) }
}

fn done_rect(w: f32, h: f32) -> D2D_RECT_F {
    let cx = w / 2.0;
    let top = (h - 60.0) / 2.0 + 36.0;
    rf(cx - 32.0, top, cx + 32.0, top + 24.0)
}

/// Cover oder Platzhalter.
fn cover_or_bars(p: &Painter, pal: &Pal, c: Option<&Arc<Cover>>, r: D2D_RECT_F, rad: f32, op: f32) {
    match c {
        Some(c) => {
            let key: Arc<dyn std::any::Any + Send + Sync> = c.clone();
            p.image_round(&key, &c.px, c.w, c.h, r, rad, op)
        }
        None => {
            let s = (r.right - r.left) * 0.45;
            p.fill_round(r, rad, pal.hover.a(op));
            p.icon(&p.g.icons.bars, (r.left + r.right - s) / 2.0, (r.top + r.bottom - s) / 2.0, s, pal.muted.a(op), None);
        }
    }
}

/// `h`: aktuelle Höhe der Karte, `ex`: aufgeklappt 0..1, `vol`: (Lautstärke, stumm), `vol_mode`: Regler zeigen.
#[allow(clippy::too_many_arguments)]
fn draw(p: &Painter, pal: &Pal, lay: &Layout, w: f32, card_h: f32, ex: f32, snap: &Snapshot, hover: Hit, pressed: Hit, edit: bool, vol: Option<(f32, bool)>, vol_mode: bool, top: bool) {
    let g = p.g;
    // Im Anpassen-Modus tritt der Inhalt zurück, damit die Hinweise lesbar sind.
    let k = if edit { 0.22 } else { 1.0 };
    let h = lay.h;
    let card = if top { rf(0.0, 0.0, w, card_h) } else { rf(0.0, h - card_h, w, h) };
    p.fill_round(card, 12.0, pal.card);
    let st = snap.state.as_ref();

    // Oberer Teil (Tabs, Cover und Titel, Fortschritt): blendet beim Aufklappen ein.
    let up = ((ex - 0.35) / 0.65).clamp(0.0, 1.0) * k;
    if up > 0.0 {
        p.clip(card);

        // Medien-Tabs
        for (i, r) in lay.tabs.iter().enumerate() {
            let Some(src) = snap.sources.get(i) else { break };
            if src.selected || hover == Hit::Tab(i) {
                p.fill_round(*r, 8.0, pal.hover.a(up));
            }
            let cy = (r.top + r.bottom) / 2.0;
            let th = rf(r.left + 4.0, cy - 10.0, r.left + 24.0, cy + 10.0);
            cover_or_bars(p, pal, if edit { None } else { src.cover.as_ref() }, th, 5.0, up);
            let dot = src.playing && !src.selected;
            let right = r.right - 7.0 - if dot { 10.0 } else { 0.0 };
            let fmt = if src.selected { &g.f.small_bold } else { &g.f.small };
            let col = if src.selected { pal.fg } else { pal.muted };
            p.text(&src.name, fmt, rf(r.left + 30.0, r.top, right.max(r.left + 30.0), r.bottom), col.a(up));
            if dot {
                // Kleiner Punkt: diese Quelle spielt gerade im Hintergrund.
                p.fill_circle(r.right - 7.0 - 2.5, cy, 2.5, pal.fg.a(up));
            }
        }

        // Cover, Titel und Künstler
        cover_or_bars(p, pal, if edit { None } else { st.and_then(|s| s.cover.as_ref()) }, lay.cover, 8.0, up);
        let (title, artist) = match st {
            Some(s) => (s.title.as_str(), s.artist.as_str()),
            None if edit => (crate::t("Beispiel: hier läuft Musik", "Example: music playing"), crate::t("Position einstellen", "Set the position")),
            None => (crate::t("Keine Wiedergabe", "Nothing playing"), ""),
        };
        let tx = lay.text_x;
        let y = lay.row_y;
        if artist.is_empty() {
            p.text(title, &g.f.title, rf(tx, y + 11.0, w - 10.0, y + 29.0), pal.fg.a(up));
        } else {
            p.text(title, &g.f.title, rf(tx, y + 3.0, w - 10.0, y + 21.0), pal.fg.a(up));
            p.text(artist, &g.f.body, rf(tx, y + 21.0, w - 10.0, y + 37.0), pal.muted.a(up));
        }

        // Fortschritt bzw. Lautstärke-Regler
        match (vol_mode, vol) {
            (true, Some((v, muted))) => {
                let tr = lay.track;
                let grow = if hover == Hit::VolBar { 1.0 } else { 0.0 };
                let bar = rf(tr.left, tr.top - grow, tr.right, tr.bottom + grow);
                p.fill_round(bar, 3.0, pal.hover.a(up));
                let fw = (tr.right - tr.left) * if muted { 0.0 } else { v };
                if fw > 0.5 {
                    p.fill_round(rf(bar.left, bar.top, bar.left + fw.max(4.0), bar.bottom), 3.0, pal.fg.a(up));
                }
                // Griff
                let cx = tr.left + fw;
                p.fill_circle(cx.clamp(tr.left + 5.0, tr.right - 5.0), (tr.top + tr.bottom) / 2.0, 5.0, pal.fg.a(up));
                if let Some(r) = lay.t_left {
                    p.icon(&g.icons.speaker, r.left, r.top - 1.0, 16.0, pal.muted.a(up), None);
                }
                if let Some(r) = lay.t_right {
                    let label = if muted { crate::t("Stumm", "Muted").to_string() } else { format!("{} %", (v * 100.0).round()) };
                    p.text(&label, &g.f.time_r, r, pal.muted.a(up));
                }
            }
            _ => {
                if let Some(s) = st {
                    if s.duration > 0 {
                        p.fill_round(lay.track, 2.0, pal.hover.a(up));
                        let pos = s.current_position();
                        let f = pos as f32 / s.duration as f32;
                        let fw = (lay.track.right - lay.track.left) * f.clamp(0.0, 1.0);
                        if fw > 0.5 {
                            p.fill_round(rf(lay.track.left, lay.track.top, lay.track.left + fw.max(4.0), lay.track.bottom), 2.0, pal.fg.a(up));
                        }
                        if let (Some(l), Some(r)) = (lay.t_left, lay.t_right) {
                            p.text(&fmt_time(pos), &g.f.time, l, pal.muted.a(up));
                            p.text(&fmt_time(s.duration), &g.f.time_r, r, pal.muted.a(up));
                        }
                    }
                }
            }
        }
        p.unclip();
    }

    // Kleines Cover links in der Tastenreihe: nur eingeklappt (aufgeklappt steht es oben groß).
    if let Some(r) = lay.mini {
        let op = (1.0 - ex * 1.8).clamp(0.0, 1.0) * k;
        if op > 0.0 && !edit && st.is_some() {
            cover_or_bars(p, pal, st.and_then(|s| s.cover.as_ref()), r, 6.0, op);
        }
    }

    // Knöpfe
    for (hit, r) in &lay.btns {
        let enabled = match (hit, st) {
            (Hit::Vol, _) => vol.is_some(),
            (_, None) => false,
            (Hit::Prev, Some(s)) => s.can_prev,
            (Hit::Next, Some(s)) => s.can_next,
            (Hit::Play, Some(s)) => s.can_play_pause,
            (_, Some(s)) => s.can_seek,
        };
        let op = if enabled { k } else { 0.32 * k };
        let (cx, cy) = ((r.left + r.right) / 2.0, (r.top + r.bottom) / 2.0);
        let bw = r.right - r.left;
        let is_hover = enabled && !edit && hover == *hit;
        let is_pressed = is_hover && pressed == *hit;
        if *hit == Hit::Play {
            // Gefüllter Kreis, Icon in Kartenfarbe
            let rad = bw / 2.0 * if is_pressed { 0.93 } else { 1.0 };
            let fill_op = if is_hover { 0.88 } else { 1.0 };
            p.fill_circle(cx, cy, rad, pal.fg.a(op * fill_op));
            let playing = st.map(|s| s.playing).unwrap_or(false);
            let geo = if playing { &g.icons.pause } else { &g.icons.play };
            let isz = bw * 0.44 * if is_pressed { 0.93 } else { 1.0 };
            // Icon in Kartenfarbe (wirkt wie ausgestanzt, auch wenn der Kreis halb durchsichtig ist).
            p.icon(geo, cx - isz / 2.0, cy - isz / 2.0, isz, pal.card, None);
            continue;
        }
        if is_pressed {
            p.fill_circle(cx, cy, bw / 2.0, pal.pressed);
        } else if is_hover || (*hit == Hit::Vol && vol_mode && enabled && !edit) {
            p.fill_circle(cx, cy, bw / 2.0, pal.hover);
        }
        match hit {
            Hit::Prev | Hit::Next => {
                let geo = if *hit == Hit::Prev { &g.icons.prev } else { &g.icons.next };
                let sz = (bw * 0.54).min(15.0);
                p.icon(geo, cx - sz / 2.0, cy - sz / 2.0, sz, pal.fg.a(op), None);
            }
            Hit::Back | Hit::Fwd => {
                let geo = if *hit == Hit::Back { &g.icons.arc_back } else { &g.icons.arc_fwd };
                let sz = (bw * 0.75).min(19.0);
                p.icon(geo, cx - sz / 2.0, cy - sz / 2.0, sz, pal.fg.a(op), Some(1.9 * 19.0 / sz));
                let off = 2.2 * sz / 24.0;
                p.text("10", &g.f.ten, rf(cx - 8.0, cy - 6.0 + off, cx + 8.0, cy + 6.0 + off), pal.fg.a(op));
            }
            Hit::Vol => {
                let sz = (bw * 0.66).min(18.0);
                let (x0, y0) = (cx - sz / 2.0, cy - sz / 2.0);
                let c = pal.fg.a(op);
                p.icon(&g.icons.speaker, x0, y0, sz, c, None);
                let (v, muted) = vol.unwrap_or((1.0, false));
                if muted || v <= 0.0 {
                    p.icon(&g.icons.cross, x0, y0, sz, c, Some(1.9));
                } else {
                    p.icon(&g.icons.wave1, x0, y0, sz, c, Some(1.9));
                    if v >= 0.5 {
                        p.icon(&g.icons.wave2, x0, y0, sz, c, Some(1.9));
                    }
                }
            }
            _ => {}
        }
    }

    // Anpassen-Modus: Rahmen, Griff rechts, Hinweise, „Fertig“
    if edit {
        let blue = Col::rgb(0x5B, 0x8C, 0xFF);
        p.clip(rf(w - 8.0, 0.0, w, h));
        p.fill_round(rf(w - 30.0, 0.0, w, h), 12.0, blue.a(0x40 as f32 / 255.0));
        p.unclip();
        p.stroke_round(rf(0.75, 0.75, w - 0.75, h - 0.75), 11.25, blue, 1.5, true);
        let top = (h - 60.0) / 2.0;
        p.text(crate::t("Ziehen zum Verschieben", "Drag to move"), &g.f.hint_center, rf(10.0, top, w - 14.0, top + 15.0), pal.fg);
        p.text(crate::t("Rechter Rand: Breite", "Right edge: width"), &g.f.hint_center, rf(10.0, top + 15.0, w - 14.0, top + 30.0), pal.muted);
        let d = done_rect(w, h);
        let bg = if pressed == Hit::Done { pal.pressed } else if hover == Hit::Done { pal.hover.mix(pal.pressed, 0.5) } else { pal.hover };
        p.fill_round(d, 6.0, bg);
        p.text(crate::t("Fertig", "Done"), &g.f.btn_center, d, pal.fg);
    }
}

/// Nur zum Entwickeln: Player-Varianten ohne Helium und ohne Medien in Dateien zeichnen.
#[cfg(feature = "preview")]
pub fn preview(g: &Gfx, dir: &str) {
    use crate::media::{MediaState, SourceInfo};
    let cover = |r: u8, gg: u8, b: u8| {
        let mut px = Vec::new();
        for y in 0..96u32 {
            for x in 0..96u32 {
                let t = (x + y) as f32 / 190.0;
                px.extend_from_slice(&[(b as f32 * (1.0 - t)) as u8, (gg as f32 * (0.5 + t / 2.0)) as u8, (r as f32 * t + 40.0) as u8, 255]);
            }
        }
        Some(Arc::new(Cover { w: 96, h: 96, px }))
    };
    let state = MediaState {
        title: "Midnight City (Extended Mix) — sehr langer Titel".into(),
        artist: "M83".into(),
        cover: cover(220, 120, 255),
        playing: true,
        can_prev: true,
        can_next: true,
        can_play_pause: true,
        can_seek: true,
        position: 1_000_000_000,
        duration: 2_440_000_000,
        position_at: 0,
        volume: Some(0.65),
        muted: false,
    };
    let src = |id: &str, name: &str, sel: bool, playing: bool, c| SourceInfo { id: id.into(), name: name.into(), title: String::new(), cover: c, playing, selected: sel };
    let two = Snapshot {
        state: Some(state.clone()),
        sources: vec![src("helium", "Helium", true, true, cover(220, 120, 255)), src("spotify", "Spotify", false, true, None)],
        all_ids: vec![],
    };
    let one = Snapshot { state: Some(MediaState { playing: false, ..state.clone() }), sources: vec![], all_ids: vec![] };
    let none = Snapshot::default();
    let dark = palette(Col::rgb(0x20, 0x21, 0x24));
    let light = palette(Col::rgb(0xF3, 0xF3, 0xF3));
    let cases: Vec<(&str, &Pal, f32, &Snapshot, Hit, bool, f32, f32, bool)> = vec![
        ("dark-232", &dark, 232.0, &one, Hit::None, false, 1.0, 1.0, false),
        ("dark-232-compact", &dark, 232.0, &one, Hit::None, false, 1.0, 0.0, false),
        ("dark-232-half", &dark, 232.0, &one, Hit::None, false, 1.0, 0.5, false),
        ("dark-232-vol", &dark, 232.0, &one, Hit::VolBar, false, 1.0, 1.0, true),
        ("dark-tabs", &dark, 232.0, &two, Hit::Next, false, 1.0, 1.0, false),
        ("light-tabs", &light, 280.0, &two, Hit::Play, false, 1.0, 1.0, false),
        ("light-compact", &light, 280.0, &two, Hit::None, false, 1.0, 0.0, false),
        ("dark-narrow", &dark, 170.0, &one, Hit::None, false, 1.0, 1.0, false),
        ("dark-none", &dark, 232.0, &none, Hit::None, false, 1.0, 0.0, false),
        ("dark-edit", &dark, 232.0, &none, Hit::Done, true, 1.0, 1.0, false),
        ("dark-150", &dark, 232.0, &two, Hit::Tab(1), false, 1.5, 1.0, false),
    ];
    for (name, pal, w, snap, hover, edit, sc, ex, vm) in cases {
        let tabs = snap.sources.len();
        let full = layout(w, tabs, true, 6.0);
        let hd = full.compact_h + (full.h - full.compact_h) * ease(ex);
        let lay = full;
        let vol = snap.state.as_ref().and_then(|s| s.volume.map(|v| (v, s.muted)));
        let mut surf = Surface::new();
        let (pw, ph) = ((w * sc).round() as i32, (lay.h * sc).round() as i32);
        let _ = surf.draw(g, pw, ph, sc, |p| draw(p, pal, &lay, w, hd, ease(ex), snap, hover, Hit::None, edit, vol, vm, false));
        surf.dump(&format!("{dir}\\dock-{name}.raw"));
    }
}
