// Zeichen-Hilfsmodul für das Einstellungsfenster: Direct2D/DirectWrite im Software-Modus
// (glatte Kanten, moderne Schrift, kein Grafiktreiber im Prozess).

use std::cell::RefCell;
use std::collections::HashMap;
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dxgi::Common::*;

#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct R {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl R {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> R {
        R { x, y, w, h }
    }
    pub fn contains(&self, px: f32, py: f32) -> bool {
        px >= self.x && px < self.x + self.w && py >= self.y && py < self.y + self.h
    }
    pub fn inset(&self, d: f32) -> R {
        R::new(self.x + d, self.y + d, self.w - 2.0 * d, self.h - 2.0 * d)
    }
    fn d2d(&self) -> D2D_RECT_F {
        D2D_RECT_F { left: self.x, top: self.y, right: self.x + self.w, bottom: self.y + self.h }
    }
}

#[derive(Clone, Copy)]
pub enum Align {
    Left,
    Center,
    Right,
}

pub fn rgb(c: u32) -> D2D1_COLOR_F {
    rgba(c, 1.0)
}

pub fn rgba(c: u32, a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: ((c >> 16) & 0xFF) as f32 / 255.0,
        g: ((c >> 8) & 0xFF) as f32 / 255.0,
        b: (c & 0xFF) as f32 / 255.0,
        a,
    }
}

struct Gfx {
    d2d: ID2D1Factory,
    dw: IDWriteFactory,
    text: HSTRING,
    icons: HSTRING,
    formats: RefCell<HashMap<(u32, u32, bool), IDWriteTextFormat>>,
}

thread_local! {
    static GFX: RefCell<Option<std::rc::Rc<Gfx>>> = const { RefCell::new(None) };
}

fn has_font(dw: &IDWriteFactory, name: PCWSTR) -> bool {
    unsafe {
        let mut coll: Option<IDWriteFontCollection> = None;
        if dw.GetSystemFontCollection(&mut coll, false).is_err() {
            return false;
        }
        let Some(coll) = coll else { return false };
        let mut idx = 0u32;
        let mut exists = BOOL(0);
        coll.FindFamilyName(name, &mut idx, &mut exists).is_ok() && exists.as_bool()
    }
}

fn gfx() -> std::rc::Rc<Gfx> {
    GFX.with(|g| {
        if let Some(x) = g.borrow().as_ref() {
            return x.clone();
        }
        unsafe {
            let d2d: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None).expect("d2d");
            let dw: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED).expect("dwrite");
            let text = if has_font(&dw, w!("Segoe UI Variable Text")) { "Segoe UI Variable Text" } else { "Segoe UI" };
            let icons = if has_font(&dw, w!("Segoe Fluent Icons")) { "Segoe Fluent Icons" } else { "Segoe MDL2 Assets" };
            let x = std::rc::Rc::new(Gfx {
                d2d,
                dw,
                text: HSTRING::from(text),
                icons: HSTRING::from(icons),
                formats: RefCell::new(HashMap::new()),
            });
            *g.borrow_mut() = Some(x.clone());
            x
        }
    })
}

fn format(size: f32, weight: u32, icon: bool) -> Option<IDWriteTextFormat> {
    let g = gfx();
    let k = ((size * 10.0) as u32, weight, icon);
    if let Some(f) = g.formats.borrow().get(&k) {
        return Some(f.clone());
    }
    unsafe {
        let fam = if icon { &g.icons } else { &g.text };
        let f = g
            .dw
            .CreateTextFormat(fam, None, DWRITE_FONT_WEIGHT(weight as i32), DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, size, w!("de-de"))
            .ok()?;
        let _ = f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
        if let Ok(sign) = g.dw.CreateEllipsisTrimmingSign(&f) {
            let t = DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, delimiter: 0, delimiterCount: 0 };
            let _ = f.SetTrimming(&t, &sign);
        }
        g.formats.borrow_mut().insert(k, f.clone());
        Some(f)
    }
}

pub struct Canvas {
    pub rt: ID2D1HwndRenderTarget,
    brush: ID2D1SolidColorBrush,
}

impl Canvas {
    pub fn new(hwnd: HWND, dpi: u32) -> Option<Canvas> {
        let g = gfx();
        unsafe {
            let mut rc = RECT::default();
            let _ = windows::Win32::UI::WindowsAndMessaging::GetClientRect(hwnd, &mut rc);
            let props = D2D1_RENDER_TARGET_PROPERTIES {
                r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
                pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_IGNORE },
                dpiX: dpi as f32,
                dpiY: dpi as f32,
                ..Default::default()
            };
            let hp = D2D1_HWND_RENDER_TARGET_PROPERTIES {
                hwnd,
                pixelSize: D2D_SIZE_U { width: (rc.right - rc.left).max(1) as u32, height: (rc.bottom - rc.top).max(1) as u32 },
                presentOptions: D2D1_PRESENT_OPTIONS_NONE,
            };
            let rt = g.d2d.CreateHwndRenderTarget(&props, &hp).ok()?;
            rt.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            let brush = rt.CreateSolidColorBrush(&rgb(0xFFFFFF), None).ok()?;
            Some(Canvas { rt, brush })
        }
    }

    pub fn resize(&self, w: u32, h: u32) {
        unsafe {
            let _ = self.rt.Resize(&D2D_SIZE_U { width: w.max(1), height: h.max(1) });
        }
    }

    pub fn set_dpi(&self, dpi: u32) {
        unsafe { self.rt.SetDpi(dpi as f32, dpi as f32) };
    }

    pub fn begin(&self, bg: D2D1_COLOR_F) {
        unsafe {
            self.rt.BeginDraw();
            self.rt.Clear(Some(&bg));
        }
    }

    /// Zeichnen auf ein Rechteck beschränken (bis `unclip`).
    pub fn clip(&self, r: R) {
        unsafe { self.rt.PushAxisAlignedClip(&r.d2d(), D2D1_ANTIALIAS_MODE_ALIASED) };
    }

    pub fn unclip(&self) {
        unsafe { self.rt.PopAxisAlignedClip() };
    }

    /// Breite eines Textes in DIP.
    pub fn text_width(&self, s: &str, size: f32, weight: u32) -> f32 {
        let Some(f) = format(size, weight, false) else { return s.chars().count() as f32 * size * 0.55 };
        let t: Vec<u16> = s.encode_utf16().collect();
        unsafe {
            let Ok(l) = gfx().dw.CreateTextLayout(&t, &f, 10000.0, 100.0) else { return 0.0 };
            let mut m = DWRITE_TEXT_METRICS::default();
            if l.GetMetrics(&mut m).is_ok() { m.widthIncludingTrailingWhitespace } else { 0.0 }
        }
    }

    /// false = Zeichenfläche neu erzeugen (z. B. Grafiktreiber neu gestartet).
    pub fn end(&self) -> bool {
        unsafe { self.rt.EndDraw(None, None).is_ok() }
    }

    fn col(&self, c: D2D1_COLOR_F) -> &ID2D1SolidColorBrush {
        unsafe { self.brush.SetColor(&c) };
        &self.brush
    }

    pub fn fill_round(&self, r: R, rad: f32, c: D2D1_COLOR_F) {
        let rr = D2D1_ROUNDED_RECT { rect: r.d2d(), radiusX: rad, radiusY: rad };
        unsafe { self.rt.FillRoundedRectangle(&rr, self.col(c)) };
    }

    pub fn stroke_round(&self, r: R, rad: f32, c: D2D1_COLOR_F, width: f32) {
        let h = width / 2.0;
        let rr = D2D1_ROUNDED_RECT { rect: R::new(r.x + h, r.y + h, r.w - width, r.h - width).d2d(), radiusX: rad, radiusY: rad };
        unsafe { self.rt.DrawRoundedRectangle(&rr, self.col(c), width, None) };
    }

    pub fn fill_circle(&self, cx: f32, cy: f32, rad: f32, c: D2D1_COLOR_F) {
        let e = D2D1_ELLIPSE { point: D2D_POINT_2F { x: cx, y: cy }, radiusX: rad, radiusY: rad };
        unsafe { self.rt.FillEllipse(&e, self.col(c)) };
    }

    pub fn stroke_circle(&self, cx: f32, cy: f32, rad: f32, c: D2D1_COLOR_F, width: f32) {
        let e = D2D1_ELLIPSE { point: D2D_POINT_2F { x: cx, y: cy }, radiusX: rad, radiusY: rad };
        unsafe { self.rt.DrawEllipse(&e, self.col(c), width, None) };
    }

    #[allow(dead_code)]
    pub fn line(&self, x1: f32, y1: f32, x2: f32, y2: f32, c: D2D1_COLOR_F, width: f32) {
        unsafe {
            self.rt.DrawLine(D2D_POINT_2F { x: x1, y: y1 }, D2D_POINT_2F { x: x2, y: y2 }, self.col(c), width, None);
        }
    }

    fn draw_str(&self, s: &str, r: R, size: f32, weight: u32, c: D2D1_COLOR_F, align: Align, icon: bool) {
        let Some(f) = format(size, weight, icon) else { return };
        let t: Vec<u16> = s.encode_utf16().collect();
        unsafe {
            let _ = f.SetTextAlignment(match align {
                Align::Left => DWRITE_TEXT_ALIGNMENT_LEADING,
                Align::Center => DWRITE_TEXT_ALIGNMENT_CENTER,
                Align::Right => DWRITE_TEXT_ALIGNMENT_TRAILING,
            });
            let _ = f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
            self.rt.DrawText(&t, &f, &r.d2d(), self.col(c), D2D1_DRAW_TEXT_OPTIONS_CLIP, DWRITE_MEASURING_MODE_NATURAL);
        }
    }

    pub fn text(&self, s: &str, r: R, size: f32, weight: u32, c: D2D1_COLOR_F, align: Align) {
        self.draw_str(s, r, size, weight, c, align, false);
    }

    pub fn icon(&self, glyph: char, r: R, size: f32, c: D2D1_COLOR_F) {
        self.draw_str(&glyph.to_string(), r, size, 400, c, Align::Center, true);
    }

    /// Zenium-Symbol (Verlauf + Browserfenster mit Tableiste), passend zur .ico-Datei.
    pub fn app_icon(&self, r: R) {
        unsafe {
            let stops = [
                D2D1_GRADIENT_STOP { position: 0.0, color: rgb(0x38BDF8) },
                D2D1_GRADIENT_STOP { position: 1.0, color: rgb(0x7C3AED) },
            ];
            if let Ok(coll) = self.rt.CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP) {
                let props = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                    startPoint: D2D_POINT_2F { x: r.x, y: r.y },
                    endPoint: D2D_POINT_2F { x: r.x + r.w, y: r.y + r.h },
                };
                if let Ok(b) = self.rt.CreateLinearGradientBrush(&props, None, &coll) {
                    let rr = D2D1_ROUNDED_RECT { rect: r.d2d(), radiusX: r.w * 0.26, radiusY: r.w * 0.26 };
                    self.rt.FillRoundedRectangle(&rr, &b);
                }
            }
        }
        let f = R::new(r.x + r.w * 0.2, r.y + r.h * 0.25, r.w * 0.6, r.h * 0.5);
        let sw = (r.w * 0.06).max(1.0);
        self.fill_round(f, r.w * 0.08, rgba(0xFFFFFF, 0.28));
        self.stroke_round(f, r.w * 0.08, rgba(0xFFFFFF, 0.95), sw);
        self.fill_round(R::new(f.x + sw * 1.6, f.y + sw * 1.6, f.w * 0.26, f.h - sw * 3.2), r.w * 0.03, rgba(0xFFFFFF, 0.95));
    }
}
