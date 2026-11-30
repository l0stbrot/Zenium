// Eigenes Tray-Menü im Stil von Windows 11: abgerundet, Schatten, Schalter statt Häkchen,
// folgt Hell/Dunkel der Taskleiste und der Akzentfarbe von Windows.
// (Übernommen aus Helium Media Dock; zeichnet mit dem Software-Renderer aus zenium-media.)

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

use zenium_media::render::{rf, Col, Gfx, Painter, Surface};
use crate::win;

pub const CLASS: PCWSTR = w!("ZeniumMenu");

#[derive(Clone, PartialEq, Debug)]
pub enum Id {
    Glass,
    Media,
    Position,
    Open,
    Quit,
    Info,
}

#[allow(dead_code)] // Expand/Child: aufklappbare Listen, derzeit ungenutzt
pub enum Kind {
    Toggle(bool),
    Action,
    Expand,
    /// Eintrag in einer aufklappbaren Liste; true = ausgewählt
    Child(bool),
    Sep,
}

pub struct Item {
    pub id: Id,
    pub glyph: char,
    pub text: String,
    pub hint: Option<String>,
    pub kind: Kind,
    pub children: Vec<Item>,
}

impl Item {
    pub fn toggle(id: Id, glyph: char, text: &str, hint: Option<String>, on: bool) -> Item {
        Item { id, glyph, text: text.into(), hint, kind: Kind::Toggle(on), children: vec![] }
    }
    pub fn action(id: Id, glyph: char, text: &str, hint: Option<String>) -> Item {
        Item { id, glyph, text: text.into(), hint, kind: Kind::Action, children: vec![] }
    }
    pub fn sep() -> Item {
        Item { id: Id::Info, glyph: ' ', text: String::new(), hint: None, kind: Kind::Sep, children: vec![] }
    }
}

struct Theme {
    dark: bool,
    bg: Col,
    border: Col,
    fg: Col,
    muted: Col,
    hover: Col,
    pressed: Col,
    line: Col,
    accent: Col,
    on_accent: Col,
}

fn theme() -> Theme {
    // Das Traymenü folgt der Taskleiste, also dem Systemmodus (nicht dem App-Modus).
    let light = win::system_light();
    let (r, g, b) = win::accent(light);
    let accent = Col::rgb(r, g, b);
    let on_accent = if accent.lum() > 0.55 { Col::rgb(0, 0, 0) } else { Col::rgb(255, 255, 255) };
    let k = |a: u8| a as f32 / 255.0;
    if light {
        let black = Col::rgb(0, 0, 0);
        Theme { dark: false, bg: Col::rgb(0xF9, 0xF9, 0xF9), border: black.a(k(0x1F)), fg: Col::rgb(0x1A, 0x1A, 0x1A), muted: black.a(k(0x9E)),
            hover: black.a(k(0x0A)), pressed: black.a(k(0x14)), line: black.a(k(0x14)), accent, on_accent }
    } else {
        let white = Col::rgb(255, 255, 255);
        Theme { dark: true, bg: Col::rgb(0x2C, 0x2C, 0x2C), border: Col::rgb(0, 0, 0).a(k(0x33)), fg: white, muted: white.a(k(0xA8)),
            hover: white.a(k(0x0F)), pressed: white.a(k(0x08)), line: white.a(k(0x15)), accent, on_accent }
    }
}

const MARGIN: f32 = 14.0; // Platz für den Schatten
const CARD_W: f32 = 300.0;
const HEADER_H: f32 = 52.0;
const LINE_H: f32 = 7.0;

/// Eine sichtbare Zeile: Index-Pfad ins Item-Baum (oberste Ebene, optional Kind).
#[derive(Clone, Copy, PartialEq)]
struct Path(usize, Option<usize>);

struct Row {
    path: Path,
    y: f32,
    h: f32,
}

pub struct Menu {
    pub hwnd: HWND,
    items: Vec<Item>,
    open: Vec<bool>,
    title: String,
    status: String,
    th: Theme,
    surf: Surface,
    rows: Vec<Row>,
    w_dip: f32,
    h_dip: f32,
    scale: f64,
    anchor: POINT,
    pos: POINT,
    hover: Option<Path>,
    pressed: Option<Path>,
    tracking: bool,
    alpha: f32,
    slide: f32,
    pub closing: bool,
    pub closed: bool,
    opened: std::time::Instant,
}

impl Menu {
    pub fn show(proc_: WNDPROC, g: &Gfx, title: &str, status: &str, items: Vec<Item>) -> Menu {
        let hwnd = unsafe {
            let hinst = GetModuleHandleW(None).unwrap_or_default();
            let wc = WNDCLASSW { lpfnWndProc: proc_, hInstance: hinst.into(), lpszClassName: CLASS, hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(), ..Default::default() };
            RegisterClassW(&wc);
            CreateWindowExW(WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_TOPMOST, CLASS, w!("Zenium"), WS_POPUP, 0, 0, 1, 1, None, None, hinst, None)
                .unwrap_or_default()
        };
        let n = items.len();
        let mut m = Menu {
            hwnd,
            items,
            open: vec![false; n],
            title: title.into(),
            status: status.into(),
            th: theme(),
            surf: Surface::new(),
            rows: vec![],
            w_dip: CARD_W + 2.0 * MARGIN,
            h_dip: 0.0,
            scale: 1.0,
            anchor: win::cursor(),
            pos: POINT::default(),
            hover: None,
            pressed: None,
            tracking: false,
            alpha: 0.0,
            slide: 8.0,
            closing: false,
            closed: false,
            opened: std::time::Instant::now(),
        };
        m.relayout(g);
        m.render(g);
        unsafe {
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            let _ = SetForegroundWindow(hwnd);
            let _ = SetFocus(hwnd);
        }
        crate::start_anim();
        m
    }

    fn item(&self, p: Path) -> &Item {
        match p.1 {
            None => &self.items[p.0],
            Some(c) => &self.items[p.0].children[c],
        }
    }

    fn item_mut(&mut self, p: Path) -> &mut Item {
        match p.1 {
            None => &mut self.items[p.0],
            Some(c) => &mut self.items[p.0].children[c],
        }
    }

    fn row_height(&self, g: &Gfx, it: &Item, depth: usize) -> f32 {
        if let Kind::Sep = it.kind {
            return LINE_H;
        }
        let Some(h) = &it.hint else { return 36.0 };
        let label_w = self.label_right(it) - self.label_left(depth);
        let hh = g.text_height(h, &g.f.hint_wrap, label_w);
        (7.0 + 18.0 + 1.0 + hh + 7.0).max(36.0)
    }

    fn content_left(&self) -> f32 {
        MARGIN + 1.0 + 4.0
    }

    fn content_right(&self) -> f32 {
        MARGIN + CARD_W - 5.0
    }

    fn label_left(&self, depth: usize) -> f32 {
        self.content_left() + 10.0 + if depth > 0 { 44.0 } else { 30.0 }
    }

    fn label_right(&self, it: &Item) -> f32 {
        let r = self.content_right() - 10.0;
        match it.kind {
            Kind::Toggle(_) => r - 48.0 - 8.0,
            Kind::Expand => r - 14.0 - 8.0,
            _ => r - 8.0,
        }
    }

    fn relayout(&mut self, g: &Gfx) {
        let mut y = MARGIN + 1.0 + 4.0 + HEADER_H + LINE_H;
        let mut rows = Vec::new();
        for i in 0..self.items.len() {
            let h = self.row_height(g, &self.items[i], 0);
            rows.push(Row { path: Path(i, None), y, h });
            y += h;
            if self.open[i] {
                for c in 0..self.items[i].children.len() {
                    let h = self.row_height(g, &self.items[i].children[c], 1);
                    rows.push(Row { path: Path(i, Some(c)), y, h });
                    y += h;
                }
            }
        }
        self.rows = rows;
        self.h_dip = y + 4.0 + 1.0 + MARGIN;
        self.place();
    }

    /// Untere rechte Ecke am Mauszeiger (wie Windows-Traymenüs), im Arbeitsbereich gehalten.
    fn place(&mut self) {
        let (work, s) = win::work_area_at(self.anchor);
        self.scale = s;
        let w = (self.w_dip as f64 * s).round() as i32;
        let h = (self.h_dip as f64 * s).round() as i32;
        let m = (MARGIN as f64 * s).round() as i32;
        let x = (self.anchor.x - w + m).clamp(work.left - m, (work.left - m).max(work.right - w + m));
        let y = (self.anchor.y - h + m).clamp(work.top - m, (work.top - m).max(work.bottom - h + m));
        self.pos = POINT { x, y };
    }

    pub fn render(&mut self, g: &Gfx) {
        let s = self.scale;
        let w = (self.w_dip as f64 * s).round() as i32;
        let h = (self.h_dip as f64 * s).round() as i32;
        let mut surf = std::mem::replace(&mut self.surf, Surface::new());
        let me = &*self;
        let _ = surf.draw(g, w, h, s as f32, |p| me.paint(p));
        let y = self.pos.y + (self.slide as f64 * s).round() as i32;
        surf.present(self.hwnd, self.pos.x, y, (self.alpha.clamp(0.0, 1.0) * 255.0) as u8);
        self.surf = surf;
    }

    fn paint(&self, p: &Painter) {
        let g = p.g;
        let th = &self.th;
        let card = rf(MARGIN, MARGIN, MARGIN + CARD_W, self.h_dip - MARGIN);

        // Weicher Schatten aus vielen leicht durchsichtigen, wachsenden Rechtecken, etwas nach unten versetzt.
        let op = if th.dark { 0.45 } else { 0.16 };
        for i in (1..=12).rev() {
            let e = i as f32;
            let r = rf(card.left - e + 1.0, card.top - e + 4.0, card.right + e - 1.0, card.bottom + e + 2.0);
            p.fill_round(r, 8.0 + e, Col(0.0, 0.0, 0.0, op * 0.085));
        }
        p.fill_round(card, 8.0, th.bg);
        p.stroke_round(rf(card.left + 0.5, card.top + 0.5, card.right - 0.5, card.bottom - 0.5), 7.5, th.border, 1.0, false);

        // Kopf: Akzent-Kachel mit Equalizer, Titel, Status
        let (cl, cr) = (self.content_left(), self.content_right());
        let top = MARGIN + 1.0 + 4.0;
        let badge = rf(cl + 10.0, top + 10.0, cl + 42.0, top + 42.0);
        p.fill_round(badge, 8.0, th.accent);
        // Zenium-Zeichen: Browserfenster mit Tableiste links
        let f = rf(badge.left + 8.0, badge.top + 9.0, badge.right - 8.0, badge.bottom - 9.0);
        p.stroke_round(f, 2.5, th.on_accent, 1.6, false);
        p.fill_round(rf(f.left + 2.5, f.top + 2.5, f.left + 7.0, f.bottom - 2.5), 1.2, th.on_accent);
        p.text(&self.title, &g.f.header, rf(badge.right + 11.0, top + 9.0, cr - 10.0, top + 27.0), th.fg);
        p.text(&self.status, &g.f.status, rf(badge.right + 11.0, top + 27.0, cr - 10.0, top + 44.0), th.muted);
        line(p, th, top + HEADER_H);

        for row in &self.rows {
            let it = self.item(row.path);
            let depth = if row.path.1.is_some() { 1 } else { 0 };
            if let Kind::Sep = it.kind {
                line(p, th, row.y);
                continue;
            }
            let r = rf(cl, row.y, cr, row.y + row.h);
            let clickable = it.id != Id::Info;
            if clickable && self.pressed == Some(row.path) && self.hover == Some(row.path) {
                p.fill_round(r, 5.0, th.pressed);
            } else if clickable && self.hover == Some(row.path) {
                p.fill_round(r, 5.0, th.hover);
            }
            let x = cl + 10.0;
            let label_top = if it.hint.is_some() { row.y + 7.0 } else { row.y + (row.h - 18.0) / 2.0 };
            // Symbol
            if depth == 0 {
                let gy = label_top + 9.0;
                p.text(&it.glyph.to_string(), &g.f.glyph, rf(x, gy - 10.0, x + 16.0, gy + 10.0), th.fg);
            } else if let Kind::Child(true) = it.kind {
                let gx = x + 44.0 - 12.0 - 8.0;
                p.text("\u{E73E}", &g.f.glyph, rf(gx - 8.0, row.y, gx + 8.0, row.y + row.h), th.accent);
            }
            // Text und Hinweis
            let ll = self.label_left(depth);
            let lr = self.label_right(it);
            p.text(&it.text, &g.f.menu, rf(ll, label_top, lr, label_top + 18.0), th.fg);
            if let Some(h) = &it.hint {
                p.text(h, &g.f.hint_wrap, rf(ll, label_top + 19.0, lr, row.y + row.h - 6.0), th.muted);
            }
            // Rechts: Schalter oder Pfeil
            let right = cr - 10.0;
            let cy = row.y + row.h / 2.0;
            match it.kind {
                Kind::Toggle(on) => {
                    let tr = rf(right - 40.0, cy - 10.0, right, cy + 10.0);
                    if on {
                        p.fill_round(tr, 10.0, th.accent);
                        p.fill_circle(tr.right - 4.0 - 6.0, cy, 6.0, th.on_accent);
                    } else {
                        p.stroke_round(rf(tr.left + 0.5, tr.top + 0.5, tr.right - 0.5, tr.bottom - 0.5), 9.5, th.muted, 1.0, false);
                        p.fill_circle(tr.left + 5.0 + 5.0, cy, 5.0, th.muted);
                    }
                }
                Kind::Expand => {
                    let glyph = if self.open[row.path.0] { "\u{E70E}" } else { "\u{E70D}" };
                    p.text(glyph, &g.f.glyph_small, rf(right - 14.0, row.y, right, row.y + row.h), th.muted);
                }
                _ => {}
            }
        }
    }

    fn row_at(&self, l: LPARAM) -> Option<Path> {
        let x = (l.0 & 0xFFFF) as i16 as f32 / self.scale as f32;
        let y = ((l.0 >> 16) & 0xFFFF) as i16 as f32 / self.scale as f32;
        if x < self.content_left() || x > self.content_right() {
            return None;
        }
        self.rows
            .iter()
            .find(|r| y >= r.y && y < r.y + r.h)
            .map(|r| r.path)
            .filter(|p| !matches!(self.item(*p).kind, Kind::Sep) && self.item(*p).id != Id::Info)
    }

    pub fn on_move(&mut self, l: LPARAM, g: &Gfx) {
        if !self.tracking {
            let mut tme = TRACKMOUSEEVENT { cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: self.hwnd, dwHoverTime: 0 };
            unsafe {
                let _ = TrackMouseEvent(&mut tme);
            }
            self.tracking = true;
        }
        let h = self.row_at(l);
        if h != self.hover {
            self.hover = h;
            self.render(g);
        }
    }

    pub fn on_leave(&mut self, g: &Gfx) {
        self.tracking = false;
        if self.hover.is_some() {
            self.hover = None;
            self.pressed = None;
            self.render(g);
        }
    }

    pub fn on_down(&mut self, l: LPARAM, g: &Gfx) {
        self.pressed = self.row_at(l);
        self.render(g);
    }

    /// Klick ausgewertet: Liefert (Eintrag, neuer Schalterwert) für Schalter und Aktionen.
    pub fn on_up(&mut self, l: LPARAM, g: &Gfx) -> Option<(Id, bool)> {
        let at = self.row_at(l);
        let was = self.pressed.take();
        if at.is_none() || at != was {
            self.render(g);
            return None;
        }
        let p = at.unwrap();
        let result = match self.item(p).kind {
            Kind::Toggle(on) => {
                self.item_mut(p).kind = Kind::Toggle(!on);
                Some((self.item(p).id.clone(), !on))
            }
            Kind::Expand => {
                self.open[p.0] = !self.open[p.0];
                self.relayout(g);
                None
            }
            Kind::Action => {
                self.close();
                Some((self.item(p).id.clone(), true))
            }
            Kind::Child(_) => {
                if let Some(parent) = self.items.get_mut(p.0) {
                    for c in parent.children.iter_mut() {
                        if let Kind::Child(_) = c.kind {
                            c.kind = Kind::Child(false);
                        }
                    }
                }
                self.item_mut(p).kind = Kind::Child(true);
                self.close();
                Some((self.item(p).id.clone(), true))
            }
            Kind::Sep => None,
        };
        self.render(g);
        result
    }

    pub fn age_ms(&self) -> u128 {
        self.opened.elapsed().as_millis()
    }

    pub fn close(&mut self) {
        if !self.closing {
            self.closing = true;
            crate::start_anim();
        }
    }

    /// Ein Animationsschritt. Liefert true, solange noch etwas läuft.
    pub fn anim_step(&mut self, g: &Gfx) -> bool {
        if self.closed {
            return false;
        }
        if self.closing {
            self.alpha -= 16.0 / 90.0;
            if self.alpha <= 0.0 {
                self.closed = true;
                unsafe {
                    let _ = DestroyWindow(self.hwnd);
                }
                return false;
            }
        } else {
            if self.alpha >= 1.0 && self.slide <= 0.0 {
                return false;
            }
            self.alpha = (self.alpha + 16.0 / 120.0).min(1.0);
            // Ease-out: schnell los, sanft ankommen
            self.slide = if self.slide < 0.3 { 0.0 } else { self.slide * 0.72 };
        }
        self.render(g);
        true
    }
}

fn line(p: &Painter, th: &Theme, y: f32) {
    p.fill_round(rf(MARGIN + 1.0, y + 2.0, MARGIN + CARD_W - 1.0, y + 3.0), 0.0, th.line);
}

