// Zeichnen mit Direct2D/DirectWrite im Software-Modus (keine Grafikkarte, kein Treiber im Prozess)
// in eine Bitmap, die per UpdateLayeredWindow mit echter Transparenz auf den Bildschirm kommt.

use std::ffi::c_void;
use windows::core::{w, HSTRING};
use windows::Foundation::Numerics::Matrix3x2;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Col(pub f32, pub f32, pub f32, pub f32);

impl Col {
    pub fn rgb(r: u8, g: u8, b: u8) -> Col {
        Col(r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0, 1.0)
    }
    pub fn a(self, a: f32) -> Col {
        Col(self.0, self.1, self.2, self.3 * a)
    }
    pub fn mix(self, o: Col, t: f32) -> Col {
        Col(self.0 + (o.0 - self.0) * t, self.1 + (o.1 - self.1) * t, self.2 + (o.2 - self.2) * t, self.3)
    }
    pub fn lum(self) -> f32 {
        0.2126 * self.0 + 0.7152 * self.1 + 0.0722 * self.2
    }
    fn d2(self) -> D2D1_COLOR_F {
        D2D1_COLOR_F { r: self.0, g: self.1, b: self.2, a: self.3 }
    }
}

pub fn rf(l: f32, t: f32, r: f32, b: f32) -> D2D_RECT_F {
    D2D_RECT_F { left: l, top: t, right: r, bottom: b }
}

pub struct Fonts {
    pub title: IDWriteTextFormat,
    pub body: IDWriteTextFormat,
    pub small: IDWriteTextFormat,
    pub small_bold: IDWriteTextFormat,
    pub ten: IDWriteTextFormat,
    pub hint_center: IDWriteTextFormat,
    pub btn_center: IDWriteTextFormat,
    pub menu: IDWriteTextFormat,
    pub header: IDWriteTextFormat,
    pub status: IDWriteTextFormat,
    pub glyph: IDWriteTextFormat,
    pub glyph_small: IDWriteTextFormat,
    pub hint_wrap: IDWriteTextFormat,
    pub time: IDWriteTextFormat,
    pub time_r: IDWriteTextFormat,
}

pub struct Icons {
    pub play: ID2D1Geometry,
    pub pause: ID2D1Geometry,
    pub prev: ID2D1Geometry,
    pub next: ID2D1Geometry,
    pub bars: ID2D1Geometry,
    pub arc_back: ID2D1Geometry,
    pub arc_fwd: ID2D1Geometry,
    /// Lautsprecher (gefüllt), Schallwellen und Kreuz (Linien, mit Strichbreite zeichnen).
    pub speaker: ID2D1Geometry,
    pub wave1: ID2D1Geometry,
    pub wave2: ID2D1Geometry,
    pub cross: ID2D1Geometry,
}

pub struct Gfx {
    pub d2d: ID2D1Factory,
    pub dw: IDWriteFactory,
    pub f: Fonts,
    pub icons: Icons,
    pub round: ID2D1StrokeStyle,
    pub dash: ID2D1StrokeStyle,
}

impl Gfx {
    pub fn new() -> windows::core::Result<Gfx> {
        unsafe {
            let d2d: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let dw: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;

            // Segoe UI Variable gibt es ab Windows 11, sonst Segoe UI.
            let text_family = if has_family(&dw, "Segoe UI Variable Text") { "Segoe UI Variable Text" } else { "Segoe UI" };
            let icon_family = if has_family(&dw, "Segoe Fluent Icons") { "Segoe Fluent Icons" } else { "Segoe MDL2 Assets" };
            let mk = |fam: &str, size: f32, weight: DWRITE_FONT_WEIGHT, align: DWRITE_TEXT_ALIGNMENT| -> windows::core::Result<IDWriteTextFormat> {
                let tf = dw.CreateTextFormat(&HSTRING::from(fam), None, weight, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, size, w!("de-de"))?;
                tf.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
                tf.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
                tf.SetTextAlignment(align)?;
                let sign = dw.CreateEllipsisTrimmingSign(&tf)?;
                let trim = DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, delimiter: 0, delimiterCount: 0 };
                tf.SetTrimming(&trim, &sign)?;
                Ok(tf)
            };
            let lead = DWRITE_TEXT_ALIGNMENT_LEADING;
            let center = DWRITE_TEXT_ALIGNMENT_CENTER;
            let f = Fonts {
                title: mk(text_family, 12.5, DWRITE_FONT_WEIGHT_SEMI_BOLD, lead)?,
                body: mk(text_family, 11.5, DWRITE_FONT_WEIGHT_NORMAL, lead)?,
                small: mk(text_family, 11.5, DWRITE_FONT_WEIGHT_NORMAL, lead)?,
                small_bold: mk(text_family, 11.5, DWRITE_FONT_WEIGHT_SEMI_BOLD, lead)?,
                ten: mk(text_family, 5.9, DWRITE_FONT_WEIGHT_BOLD, center)?,
                hint_center: mk(text_family, 11.0, DWRITE_FONT_WEIGHT_NORMAL, center)?,
                btn_center: mk(text_family, 12.0, DWRITE_FONT_WEIGHT_SEMI_BOLD, center)?,
                menu: mk(text_family, 13.0, DWRITE_FONT_WEIGHT_NORMAL, lead)?,
                header: mk(text_family, 13.5, DWRITE_FONT_WEIGHT_SEMI_BOLD, lead)?,
                status: mk(text_family, 12.0, DWRITE_FONT_WEIGHT_NORMAL, lead)?,
                glyph: mk(icon_family, 14.0, DWRITE_FONT_WEIGHT_NORMAL, center)?,
                glyph_small: mk(icon_family, 11.0, DWRITE_FONT_WEIGHT_NORMAL, center)?,
                time: mk(text_family, 10.5, DWRITE_FONT_WEIGHT_NORMAL, lead)?,
                time_r: mk(text_family, 10.5, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_TRAILING)?,
                hint_wrap: {
                    let tf = mk(text_family, 11.5, DWRITE_FONT_WEIGHT_NORMAL, lead)?;
                    tf.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP)?;
                    tf.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_NEAR)?;
                    tf
                },
            };

            let round = d2d.CreateStrokeStyle(&D2D1_STROKE_STYLE_PROPERTIES {
                startCap: D2D1_CAP_STYLE_ROUND, endCap: D2D1_CAP_STYLE_ROUND, dashCap: D2D1_CAP_STYLE_ROUND,
                lineJoin: D2D1_LINE_JOIN_ROUND, miterLimit: 10.0, dashStyle: D2D1_DASH_STYLE_SOLID, dashOffset: 0.0,
            }, None)?;
            let dash = d2d.CreateStrokeStyle(&D2D1_STROKE_STYLE_PROPERTIES {
                startCap: D2D1_CAP_STYLE_FLAT, endCap: D2D1_CAP_STYLE_FLAT, dashCap: D2D1_CAP_STYLE_FLAT,
                lineJoin: D2D1_LINE_JOIN_ROUND, miterLimit: 10.0, dashStyle: D2D1_DASH_STYLE_CUSTOM, dashOffset: 0.0,
            }, Some(&[3.0, 2.0]))?;

            let icons = Icons {
                play: path(&d2d, &[Seg::M(8.5, 5.6), Seg::C(8.5, 4.4, 9.8, 3.7, 10.8, 4.4), Seg::L(19.2, 10.4), Seg::C(20.1, 11.0, 20.1, 12.4, 19.2, 13.0),
                    Seg::L(10.8, 19.0), Seg::C(9.8, 19.7, 8.5, 19.0, 8.5, 17.8), Seg::Z], true)?,
                pause: group(&d2d, &[rr(&d2d, 6.5, 4.5, 4.0, 15.0, 1.8)?, rr(&d2d, 13.5, 4.5, 4.0, 15.0, 1.8)?])?,
                prev: group(&d2d, &[rr(&d2d, 4.5, 5.0, 2.6, 14.0, 1.3)?, path(&d2d, &[Seg::M(19.5, 6.4), Seg::C(19.5, 5.2, 18.2, 4.5, 17.2, 5.2), Seg::L(9.6, 10.8),
                    Seg::C(8.8, 11.4, 8.8, 12.6, 9.6, 13.2), Seg::L(17.2, 18.8), Seg::C(18.2, 19.5, 19.5, 18.8, 19.5, 17.6), Seg::Z], true)?])?,
                next: group(&d2d, &[rr(&d2d, 16.9, 5.0, 2.6, 14.0, 1.3)?, path(&d2d, &[Seg::M(4.5, 6.4), Seg::C(4.5, 5.2, 5.8, 4.5, 6.8, 5.2), Seg::L(14.4, 10.8),
                    Seg::C(15.2, 11.4, 15.2, 12.6, 14.4, 13.2), Seg::L(6.8, 18.8), Seg::C(5.8, 19.5, 4.5, 18.8, 4.5, 17.6), Seg::Z], true)?])?,
                bars: group(&d2d, &[rr(&d2d, 5.0, 9.0, 3.0, 10.0, 1.5)?, rr(&d2d, 10.5, 5.0, 3.0, 14.0, 1.5)?, rr(&d2d, 16.0, 11.0, 3.0, 8.0, 1.5)?])?,
                // Offener Kreisbogen mit Pfeilspitze oben; für "vor" gespiegelt.
                arc_back: path(&d2d, &[Seg::M(12.0, 5.0), Seg::A(8.0, 5.07, 9.0, true, true), Seg::M(14.6, 2.6), Seg::L(11.6, 5.0), Seg::L(14.6, 7.4)], false)?,
                arc_fwd: path(&d2d, &[Seg::M(12.0, 5.0), Seg::A(8.0, 18.93, 9.0, true, false), Seg::M(9.4, 2.6), Seg::L(12.4, 5.0), Seg::L(9.4, 7.4)], false)?,
                speaker: path(&d2d, &[Seg::M(3.5, 9.6), Seg::C(3.5, 9.0, 4.0, 8.5, 4.6, 8.5), Seg::L(7.6, 8.5), Seg::L(11.4, 5.2),
                    Seg::C(12.0, 4.7, 13.0, 5.1, 13.0, 5.9), Seg::L(13.0, 18.1), Seg::C(13.0, 18.9, 12.0, 19.3, 11.4, 18.8),
                    Seg::L(7.6, 15.5), Seg::L(4.6, 15.5), Seg::C(4.0, 15.5, 3.5, 15.0, 3.5, 14.4), Seg::Z], true)?,
                wave1: path(&d2d, &[Seg::M(16.0, 9.0), Seg::A(4.2, 16.0, 15.0, false, true)], false)?,
                wave2: path(&d2d, &[Seg::M(18.4, 6.4), Seg::A(7.6, 18.4, 17.6, false, true)], false)?,
                cross: path(&d2d, &[Seg::M(16.5, 9.5), Seg::L(21.0, 14.5), Seg::M(21.0, 9.5), Seg::L(16.5, 14.5)], false)?,
            };
            Ok(Gfx { d2d, dw, f, icons, round, dash })
        }
    }

    /// Höhe eines (umbrechenden) Textes bei gegebener Breite, in DIP.
    pub fn text_height(&self, s: &str, fmt: &IDWriteTextFormat, max_w: f32) -> f32 {
        let w: Vec<u16> = s.encode_utf16().collect();
        unsafe {
            let Ok(layout) = self.dw.CreateTextLayout(&w, fmt, max_w, 1000.0) else { return 16.0 };
            let mut m = DWRITE_TEXT_METRICS::default();
            if layout.GetMetrics(&mut m).is_err() {
                return 16.0;
            }
            m.height
        }
    }
}

unsafe fn has_family(dw: &IDWriteFactory, name: &str) -> bool {
    let mut coll: Option<IDWriteFontCollection> = None;
    if dw.GetSystemFontCollection(&mut coll, false).is_err() {
        return false;
    }
    let Some(coll) = coll else { return false };
    let (mut idx, mut exists) = (0u32, BOOL(0));
    coll.FindFamilyName(&HSTRING::from(name), &mut idx, &mut exists).is_ok() && exists.as_bool()
}

pub enum Seg {
    M(f32, f32),
    L(f32, f32),
    C(f32, f32, f32, f32, f32, f32),
    /// Bogen: Radius, Ziel x/y, großer Bogen, im Uhrzeigersinn
    A(f32, f32, f32, bool, bool),
    Z,
}

fn pt(x: f32, y: f32) -> D2D_POINT_2F {
    D2D_POINT_2F { x, y }
}

unsafe fn path(f: &ID2D1Factory, segs: &[Seg], filled: bool) -> windows::core::Result<ID2D1Geometry> {
    let g = f.CreatePathGeometry()?;
    let sink = g.Open()?;
    let begin = if filled { D2D1_FIGURE_BEGIN_FILLED } else { D2D1_FIGURE_BEGIN_HOLLOW };
    let mut open = false;
    for s in segs {
        match *s {
            Seg::M(x, y) => {
                if open {
                    sink.EndFigure(D2D1_FIGURE_END_OPEN);
                }
                sink.BeginFigure(pt(x, y), begin);
                open = true;
            }
            Seg::L(x, y) => sink.AddLine(pt(x, y)),
            Seg::C(a, b, c, d, e, g2) => sink.AddBezier(&D2D1_BEZIER_SEGMENT { point1: pt(a, b), point2: pt(c, d), point3: pt(e, g2) }),
            Seg::A(r, x, y, large, cw) => sink.AddArc(&D2D1_ARC_SEGMENT {
                point: pt(x, y),
                size: D2D_SIZE_F { width: r, height: r },
                rotationAngle: 0.0,
                sweepDirection: if cw { D2D1_SWEEP_DIRECTION_CLOCKWISE } else { D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE },
                arcSize: if large { D2D1_ARC_SIZE_LARGE } else { D2D1_ARC_SIZE_SMALL },
            }),
            Seg::Z => {
                sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                open = false;
            }
        }
    }
    if open {
        sink.EndFigure(D2D1_FIGURE_END_OPEN);
    }
    sink.Close()?;
    Ok(g.into())
}

unsafe fn rr(f: &ID2D1Factory, x: f32, y: f32, w: f32, h: f32, r: f32) -> windows::core::Result<ID2D1Geometry> {
    Ok(f.CreateRoundedRectangleGeometry(&D2D1_ROUNDED_RECT { rect: rf(x, y, x + w, y + h), radiusX: r, radiusY: r })?.into())
}

unsafe fn group(f: &ID2D1Factory, parts: &[ID2D1Geometry]) -> windows::core::Result<ID2D1Geometry> {
    let list: Vec<Option<ID2D1Geometry>> = parts.iter().cloned().map(Some).collect();
    Ok(f.CreateGeometryGroup(D2D1_FILL_MODE_WINDING, &list)?.into())
}

// ------------------------------------------------------------------ Zeichenfläche

/// Bitmap + Direct2D-Ziel für ein Fenster. Wird nur bei Größenänderung neu angelegt.
pub struct Surface {
    /// Genutzte Größe (was auf den Bildschirm kommt).
    pub w: i32,
    pub h: i32,
    /// Angelegte Größe (mit Reserve, damit kleine Größenänderungen nichts neu anlegen).
    cap_w: i32,
    cap_h: i32,
    /// Bilder (Cover), schon für dieses Ziel hochgeladen. Gilt nur, solange `rt` lebt.
    images: std::cell::RefCell<Vec<(std::sync::Arc<dyn std::any::Any + Send + Sync>, ID2D1Bitmap)>>,
    dc: HDC,
    dib: HBITMAP,
    old: HGDIOBJ,
    pub bits: *mut c_void,
    rt: Option<ID2D1DCRenderTarget>,
}

impl Surface {
    pub fn new() -> Surface {
        Surface { w: 0, h: 0, cap_w: 0, cap_h: 0, images: Default::default(), dc: HDC::default(), dib: HBITMAP::default(), old: HGDIOBJ::default(), bits: std::ptr::null_mut(), rt: None }
    }

    fn ensure(&mut self, g: &Gfx, w: i32, h: i32) -> windows::core::Result<()> {
        // Passt in die vorhandene Fläche (und die ist nicht viel zu groß): weiterverwenden.
        // Beim Ziehen und Animieren ändert sich die Größe in jedem Bild; neu anlegen kostet dann mehr
        // als das Zeichnen selbst.
        let slack = 160;
        if self.rt.is_some() && w <= self.cap_w && h <= self.cap_h && self.cap_w - w <= slack && self.cap_h - h <= slack {
            self.w = w;
            self.h = h;
            return Ok(());
        }
        self.free();
        let (cw, ch) = (((w + 63) / 64) * 64 + 64, ((h + 31) / 32) * 32 + 32);
        unsafe {
            self.dc = CreateCompatibleDC(None);
            let (dib, bits) = new_dib(cw, ch)?;
            self.dib = dib;
            self.bits = bits;
            self.old = SelectObject(self.dc, self.dib);
            let props = D2D1_RENDER_TARGET_PROPERTIES {
                r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
                pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
                dpiX: 96.0,
                dpiY: 96.0,
                usage: D2D1_RENDER_TARGET_USAGE_NONE,
                minLevel: D2D1_FEATURE_LEVEL_DEFAULT,
            };
            let rt = g.d2d.CreateDCRenderTarget(&props)?;
            rt.BindDC(self.dc, &RECT { left: 0, top: 0, right: cw, bottom: ch })?;
            self.rt = Some(rt);
        }
        self.cap_w = cw;
        self.cap_h = ch;
        self.w = w;
        self.h = h;
        Ok(())
    }

    /// Zeichnet mit Skalierung `scale` (DIP -> Pixel). Die Fläche ist vorher komplett transparent.
    pub fn draw(&mut self, g: &Gfx, w: i32, h: i32, scale: f32, f: impl FnOnce(&Painter)) -> windows::core::Result<()> {
        self.ensure(g, w.max(1), h.max(1))?;
        let rt = self.rt.as_ref().unwrap();
        unsafe {
            rt.BeginDraw();
            rt.Clear(Some(&Col(0.0, 0.0, 0.0, 0.0).d2()));
            rt.SetTransform(&Matrix3x2 { M11: scale, M12: 0.0, M21: 0.0, M22: scale, M31: 0.0, M32: 0.0 });
            let p = Painter { rt: rt.clone().into(), g, scale, images: Some(&self.images) };
            f(&p);
            let r = rt.EndDraw(None, None);
            if r.is_err() {
                // Ziel verloren (passiert im Software-Modus praktisch nie): beim nächsten Mal neu anlegen.
                self.rt = None;
            }
        }
        Ok(())
    }

    /// Bringt den Inhalt mit Transparenz auf das Fenster, optional an neue Position.
    pub fn present(&self, hwnd: HWND, x: i32, y: i32, alpha: u8) {
        unsafe {
            let screen = GetDC(None);
            let pos = POINT { x, y };
            let size = SIZE { cx: self.w, cy: self.h };
            let src = POINT { x: 0, y: 0 };
            let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: alpha, AlphaFormat: AC_SRC_ALPHA as u8 };
            let _ = UpdateLayeredWindow(hwnd, screen, Some(&pos), Some(&size), self.dc, Some(&src), COLORREF(0), Some(&blend), ULW_ALPHA);
            ReleaseDC(None, screen);
        }
    }

    fn free(&mut self) {
        self.rt = None;
        self.images.borrow_mut().clear();
        self.cap_w = 0;
        self.cap_h = 0;
        unsafe {
            if !self.dc.is_invalid() {
                SelectObject(self.dc, self.old);
                let _ = DeleteObject(self.dib);
                let _ = DeleteDC(self.dc);
            }
        }
        self.dc = HDC::default();
        self.dib = HBITMAP::default();
    }
}

#[cfg(feature = "preview")]
impl Surface {
    pub fn dump(&self, path: &str) {
        let all = unsafe { std::slice::from_raw_parts(self.bits as *const u8, (self.cap_w * self.cap_h * 4) as usize) };
        let mut out = Vec::new();
        out.extend_from_slice(&(self.w as u32).to_le_bytes());
        out.extend_from_slice(&(self.h as u32).to_le_bytes());
        for y in 0..self.h {
            let o = (y * self.cap_w * 4) as usize;
            out.extend_from_slice(&all[o..o + (self.w * 4) as usize]);
        }
        let _ = std::fs::write(path, out);
    }
}

impl Drop for Surface {
    fn drop(&mut self) {
        self.free();
    }
}

pub unsafe fn new_dib(w: i32, h: i32) -> windows::core::Result<(HBITMAP, *mut c_void)> {
    let bmi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -h,
            biPlanes: 1,
            biBitCount: 32,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut bits = std::ptr::null_mut();
    let dib = CreateDIBSection(None, &bmi, DIB_RGB_COLORS, &mut bits, None, 0)?;
    Ok((dib, bits))
}

// ------------------------------------------------------------------ Zeichenbefehle

pub struct Painter<'a> {
    rt: ID2D1RenderTarget,
    pub g: &'a Gfx,
    pub scale: f32,
    images: Option<&'a std::cell::RefCell<Vec<(std::sync::Arc<dyn std::any::Any + Send + Sync>, ID2D1Bitmap)>>>,
}

impl Painter<'_> {
    fn brush(&self, c: Col) -> Option<ID2D1SolidColorBrush> {
        unsafe { self.rt.CreateSolidColorBrush(&c.d2(), None).ok() }
    }

    pub fn fill_round(&self, r: D2D_RECT_F, rad: f32, c: Col) {
        if let Some(b) = self.brush(c) {
            unsafe { self.rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r, radiusX: rad, radiusY: rad }, &b) }
        }
    }

    pub fn stroke_round(&self, r: D2D_RECT_F, rad: f32, c: Col, width: f32, dashed: bool) {
        if let Some(b) = self.brush(c) {
            let style = if dashed { &self.g.dash } else { &self.g.round };
            unsafe { self.rt.DrawRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r, radiusX: rad, radiusY: rad }, &b, width, style) }
        }
    }

    pub fn fill_circle(&self, cx: f32, cy: f32, r: f32, c: Col) {
        if let Some(b) = self.brush(c) {
            unsafe { self.rt.FillEllipse(&D2D1_ELLIPSE { point: pt(cx, cy), radiusX: r, radiusY: r }, &b) }
        }
    }

    pub fn text(&self, s: &str, fmt: &IDWriteTextFormat, r: D2D_RECT_F, c: Col) {
        if s.is_empty() {
            return;
        }
        let w: Vec<u16> = s.encode_utf16().collect();
        if let Some(b) = self.brush(c) {
            unsafe { self.rt.DrawText(&w, fmt, &r, &b, D2D1_DRAW_TEXT_OPTIONS_CLIP, DWRITE_MEASURING_MODE_NATURAL) }
        }
    }

    pub fn clip(&self, r: D2D_RECT_F) {
        unsafe { self.rt.PushAxisAlignedClip(&r, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE) }
    }

    pub fn unclip(&self) {
        unsafe { self.rt.PopAxisAlignedClip() }
    }

    /// Icon aus dem 24er-Raster bei (x, y) in Größe `size` zeichnen.
    pub fn icon(&self, geo: &ID2D1Geometry, x: f32, y: f32, size: f32, c: Col, stroke: Option<f32>) {
        let k = size / 24.0;
        let s = self.scale;
        unsafe {
            self.rt.SetTransform(&Matrix3x2 { M11: k * s, M12: 0.0, M21: 0.0, M22: k * s, M31: x * s, M32: y * s });
            if let Some(b) = self.brush(c) {
                match stroke {
                    Some(w) => self.rt.DrawGeometry(geo, &b, w, &self.g.round),
                    None => self.rt.FillGeometry(geo, &b, None),
                }
            }
            self.rt.SetTransform(&Matrix3x2 { M11: s, M12: 0.0, M21: 0.0, M22: s, M31: 0.0, M32: 0.0 });
        }
    }

    /// Bild (z. B. Cover) abgerundet und zugeschnitten ("füllen") in r zeichnen.
    /// `key`: Besitzer der Pixel (z. B. das Cover); dasselbe Bild wird nur einmal hochgeladen.
    pub fn image_round(&self, key: &std::sync::Arc<dyn std::any::Any + Send + Sync>, px: &[u8], iw: u32, ih: u32, r: D2D_RECT_F, rad: f32, opacity: f32) {
        unsafe {
            let cached = self.images.and_then(|c| c.borrow().iter().find(|e| std::sync::Arc::ptr_eq(&e.0, key)).map(|e| e.1.clone()));
            let bmp = match cached {
                Some(b) => b,
                None => {
                    let props = D2D1_BITMAP_PROPERTIES {
                        pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
                        dpiX: 96.0,
                        dpiY: 96.0,
                    };
                    let Ok(b) = self.rt.CreateBitmap(D2D_SIZE_U { width: iw, height: ih }, Some(px.as_ptr() as *const c_void), iw * 4, &props) else { return };
                    if let Some(c) = self.images {
                        let mut c = c.borrow_mut();
                        // Nur wenige behalten (aktuelles Cover + Medien-Tabs); das Arc hält die Pixel
                        // am Leben, damit kein anderes Bild dieselbe Adresse bekommt.
                        if c.len() >= 6 {
                            c.remove(0);
                        }
                        c.push((key.clone(), b.clone()));
                    }
                    b
                }
            };
            let Ok(brush) = self.rt.CreateBitmapBrush(&bmp, None, None) else { return };
            brush.SetOpacity(opacity);
            let (rw, rh) = (r.right - r.left, r.bottom - r.top);
            let k = (rw / iw as f32).max(rh / ih as f32);
            let ox = r.left + (rw - iw as f32 * k) / 2.0;
            let oy = r.top + (rh - ih as f32 * k) / 2.0;
            brush.SetTransform(&Matrix3x2 { M11: k, M12: 0.0, M21: 0.0, M22: k, M31: ox, M32: oy });
            self.rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r, radiusX: rad, radiusY: rad }, &brush);
        }
    }
}
