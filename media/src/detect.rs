// Findet heraus, wo die vertikale Tableiste von Helium aufhört bzw. wo in den waagerechten
// Leisten (Klassisch, Dynamisch, Kompakt) Platz für den Player ist.
// Weg 1 (bevorzugt): Fensterlayout. Chromium legt für den Seiteninhalt ein eigenes Kindfenster an
//   ("Chrome_RenderWidgetHostHWND"). Dessen linke Kante ist genau der rechte Rand der Tableiste,
//   unabhängig davon, welche Farben die Seite hat.
// Weg 2 (Notlösung): Farbkante. Sucht eine senkrechte Kante, die in sehr vielen Zeilen an derselben
//   Stelle liegt (Trennlinie oder Farbwechsel zur Seite).

use std::collections::HashMap;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Storage::Xps::{PrintWindow, PRINT_WINDOW_FLAGS};
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::win;

/// Rechteck des Seiteninhalts (größtes "Chrome_RenderWidgetHostHWND") in Bildschirmpixeln,
/// oder None wenn keins gefunden wurde.
pub fn content_rect(top: HWND, frame: RECT) -> Option<RECT> {
    struct Best {
        r: RECT,
        area: i64,
    }
    unsafe extern "system" fn cb(h: HWND, l: LPARAM) -> BOOL {
        let best = &mut *(l.0 as *mut Best);
        if !IsWindowVisible(h).as_bool() || win::class_name(h) != "Chrome_RenderWidgetHostHWND" {
            return TRUE;
        }
        let mut r = RECT::default();
        let _ = GetWindowRect(h, &mut r);
        let (w, hh) = (r.right - r.left, r.bottom - r.top);
        let area = w as i64 * hh as i64;
        // Kleine Inhaltsfenster (Popups, Erweiterungs-Menüs) ignorieren.
        if w > 200 && hh > 150 && area > best.area {
            best.r = r;
            best.area = area;
        }
        TRUE
    }
    let mut best = Best { r: RECT::default(), area: 0 };
    unsafe {
        let _ = EnumChildWindows(top, Some(cb), LPARAM(&mut best as *mut _ as isize));
    }
    if best.area == 0 {
        return None;
    }
    if best.r.left < frame.left - 2 || best.r.right > frame.right + 2 {
        return None;
    }
    Some(best.r)
}

/// Freier Platz in den Leisten über der Seite (Tab- und Symbolleiste), relativ zur oberen linken
/// Fensterecke in physischen Pixeln. `f`: Verkleinerung des Players (1.0 = normal).
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Slot {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub f: f64,
}

/// Helium selbst zeichnen lassen (ohne unseren Player und ohne Glas davor). Nur der obere Streifen
/// (Breite x Höhe ab der sichtbaren Fensterecke). Liefert false, wenn das Bild leer/schwarz bleibt.
fn print_top(top: HWND, frame: RECT, w: i32, h: i32, buf: &mut Vec<u32>) -> bool {
    unsafe {
        let mut wr = RECT::default();
        if GetWindowRect(top, &mut wr).is_err() {
            return false;
        }
        // PrintWindow zeichnet ab der Fensterecke inkl. unsichtbarer Ränder: so viel mehr aufnehmen.
        let (ox, oy) = ((frame.left - wr.left).max(0), (frame.top - wr.top).max(0));
        let (cw, ch) = (w + ox, h + oy);
        let screen = GetDC(None);
        let mem = CreateCompatibleDC(screen);
        ReleaseDC(None, screen);
        let mut ok = false;
        if let Ok((dib, bits)) = crate::render::new_dib(cw, ch) {
            let old = SelectObject(mem, dib);
            // 2 = PW_RENDERFULLCONTENT: auch per GPU gezeichnete Inhalte (Chromium).
            if PrintWindow(top, mem, PRINT_WINDOW_FLAGS(2)).as_bool() {
                let all = std::slice::from_raw_parts(bits as *const u32, (cw * ch) as usize);
                buf.clear();
                buf.reserve((w * h) as usize);
                for y in 0..h {
                    let row = ((y + oy) * cw + ox) as usize;
                    buf.extend_from_slice(&all[row..row + w as usize]);
                }
                // Schwarzes/leeres Bild = PrintWindow hat nichts geliefert.
                let filled = buf.iter().step_by(37).filter(|&&p| p & 0xFFFFFF != 0).count();
                ok = filled * 5 > buf.len() / 37;
            }
            SelectObject(mem, old);
            let _ = DeleteObject(dib);
        }
        let _ = DeleteDC(mem);
        ok
    }
}

/// Sucht in den Leisten über der Seite eine freie, ruhige Fläche für den Player.
/// `content_top`: Oberkante der Seite (Bildschirmpixel). `want_w`: gewünschte Breite in DIP.
/// `own`: eigenes Player-Fenster (Bildschirmpixel), falls es bei der Bildschirmaufnahme mit im Bild ist.
/// `cur`: bisheriger Platz; bleibt er frei, wird er behalten (kein Springen).
/// Erst Heliums eigenes Bild (PrintWindow), findet das nichts, die Bildschirmaufnahme.
#[allow(clippy::too_many_arguments)]
pub fn top_slot(top: HWND, frame: RECT, content_top: i32, scale: f64, want_w: f64, own: Option<RECT>, cur: Option<Slot>, buf: &mut Vec<u32>) -> Option<Slot> {
    let px = |dip: f64| (dip * scale).round() as i32;
    let w = (frame.right - frame.left).min(5000);
    let h = (content_top - frame.top).min(px(240.0));
    if w < px(300.0) || h < px(24.0) {
        return None;
    }
    if print_top(top, frame, w, h, buf) {
        if let Some(sl) = find_slot(buf, w, h, scale, want_w, None, cur, false) {
            return Some(sl);
        }
    }
    if !capture(frame.left, frame.top, w, h, buf) {
        return None;
    }
    let own = own.map(|r| (r.left - frame.left, r.top - frame.top, r.right - frame.left, r.bottom - frame.top));
    find_slot(buf, w, h, scale, want_w, own, cur, true)
}

/// Auswertung eines Bildes der oberen Leisten (w x h, BGRA).
/// `screen`: Bildschirmaufnahme (evtl. mit Glas dahinter): dann zählt auch eine ruhige, leicht
/// unruhige Fläche (Unschärfe, Rauschen) als frei, nicht nur exakt die Leistenfarbe.
#[allow(clippy::too_many_arguments)]
fn find_slot(buf: &[u32], w: i32, h: i32, scale: f64, want_w: f64, own: Option<(i32, i32, i32, i32)>, cur: Option<Slot>, screen: bool) -> Option<Slot> {
    let px = |dip: f64| (dip * scale).round() as i32;
    if buf.len() < (w * h) as usize {
        return None;
    }
    let at = |x: i32, y: i32| buf[(y * w + x) as usize] & 0xFFFFFF;

    // Hintergrund je Zeile: Farbe am linken Rand (dort ist in allen Layouts Leistenfläche).
    // Ist der linke Rand nicht einfarbig, die häufigste Farbe der Zeile.
    let lx = px(3.0).max(1);
    let mut bg = vec![0u32; h as usize];
    for y in 0..h {
        let c = at(lx, y);
        let uniform = (lx..lx + px(6.0)).all(|x| x < w && diff(at(x, y), c) <= 8);
        bg[y as usize] = if uniform {
            c
        } else {
            let mut counts: HashMap<u32, u32> = HashMap::new();
            for x in (0..w).step_by(3) {
                *counts.entry(at(x, y)).or_default() += 1;
            }
            counts.into_iter().max_by_key(|kv| kv.1).map(|kv| kv.0).unwrap_or(c)
        };
    }
    let inside_own = |x: i32, y: i32| own.map(|(l, t, r, b)| x >= l && x < r && y >= t && y < b).unwrap_or(false);
    let free = |x: i32, y: i32| -> bool {
        if inside_own(x, y) {
            return true;
        }
        let c = at(x, y);
        if diff(c, bg[y as usize]) <= 8 {
            return true;
        }
        // Glas/Unschärfe: keine Kante zu den Nachbarn (Text, Symbole, Ränder haben harte Kanten).
        screen && x > 0 && y > 0 && diff(c, at(x - 1, y)) <= 12 && diff(c, at(x, y - 1)) <= 12
    };
    // down[y][x]: wie viele Zeilen ab y nach unten frei sind (bei gleicher Hintergrundfarbe).
    let mut down = vec![0u16; (w * h) as usize];
    for y in (0..h).rev() {
        for x in 0..w {
            let i = (y * w + x) as usize;
            if free(x, y) {
                let same = y + 1 < h && (screen || diff(bg[y as usize], bg[y as usize + 1]) <= 8);
                down[i] = 1 + if same { down[i + w as usize] } else { 0 };
            }
        }
    }
    let col_ok = |x0: i32, x1: i32, y: i32, need: u16| (x0..x1).all(|x| down[(y * w + x) as usize] >= need);

    let margin = px(12.0);
    // Rechts bleiben die Fenstertasten (Minimieren usw.) frei, links der Rand.
    let (lo, hi) = (px(8.0), w - px(146.0));
    // Bisherigen Platz behalten, solange er (mit Rand) frei bleibt.
    if let Some(c) = cur {
        let need = px(46.0 * c.f);
        if c.y >= 0 && c.y + need <= h && c.x - margin >= 0 && c.x + c.w + margin <= w && col_ok(c.x - margin, c.x + c.w + margin, c.y, need as u16) {
            return Some(c);
        }
    }
    // Vom größten zum kleinsten Player (0.6 = Tastenreihe gut 27 DIP hoch, passt in jede Tableiste).
    for f in [1.0, 0.9, 0.8, 0.7, 0.6] {
        let need_h = px(46.0 * f) as u16;
        let min_w = px(170.0 * f);
        let max_w = px(want_w.clamp(170.0, 260.0) * f);
        if need_h as i32 > h {
            continue;
        }
        // Beste freie Strecke: die breiteste; bei Gleichstand die weiter oben.
        let mut best: Option<(i32, i32, i32)> = None; // (y, x0, x1)
        for y in 0..=(h - need_h as i32) {
            let mut x = lo;
            while x < hi {
                if down[(y * w + x) as usize] < need_h {
                    x += 1;
                    continue;
                }
                let s = x;
                while x < hi && down[(y * w + x) as usize] >= need_h {
                    x += 1;
                }
                let len = x - s;
                if len >= min_w + 2 * margin && best.map(|b| len > b.2 - b.1).unwrap_or(true) {
                    best = Some((y, s, x));
                }
            }
        }
        let Some((y, x0, x1)) = best else { continue };
        let pw = (x1 - x0 - 2 * margin).min(max_w);
        // Rechts in der Strecke: weg von wachsenden Tabs, nah an den Fenstertasten.
        let px0 = x1 - margin - pw;
        // Senkrecht mittig im freien Bereich dieser Spalten.
        let mut y_top = y;
        while y_top > 0 && col_ok(px0, px0 + pw, y_top - 1, need_h) {
            y_top -= 1;
        }
        let mut y_bot = y;
        while y_bot + 1 + need_h as i32 <= h && col_ok(px0, px0 + pw, y_bot + 1, need_h) {
            y_bot += 1;
        }
        return Some(Slot { x: px0, y: (y_top + y_bot) / 2, w: pw, f });
    }
    None
}

/// Nur zur Fehlersuche (`Zenium.exe --diag`): beide Aufnahmen der oberen Leisten als BMP und
/// was die Suche daraus macht, als Text.
pub fn diagnose(top: HWND, dir: &std::path::Path) -> String {
    use std::fmt::Write;
    let mut log = String::new();
    let frame = win::frame_bounds(top);
    let scale = win::dpi_scale(top);
    let _ = writeln!(log, "frame {:?} scale {scale}", (frame.left, frame.top, frame.right, frame.bottom));
    let Some(c) = content_rect(top, frame) else {
        let _ = writeln!(log, "kein Inhaltsfenster gefunden");
        return log;
    };
    let _ = writeln!(log, "content {:?}", (c.left, c.top, c.right, c.bottom));
    let _ = writeln!(log, "links {} DIP, rechts {} DIP, oben {} DIP", (c.left - frame.left) as f64 / scale, (frame.right - c.right) as f64 / scale, (c.top - frame.top) as f64 / scale);
    let w = (frame.right - frame.left).min(5000);
    let h = (c.top - frame.top).min((240.0 * scale) as i32);
    let _ = writeln!(log, "Streifen {w} x {h}");
    if w <= 0 || h <= 0 {
        return log;
    }
    let mut buf = Vec::new();
    let printed = print_top(top, frame, w, h, &mut buf);
    let _ = writeln!(log, "PrintWindow: {}", if printed { "ok" } else { "leer/fehlgeschlagen" });
    if !buf.is_empty() {
        save_bmp(&dir.join("zenium-diag-print.bmp"), &buf, w, h);
        let _ = writeln!(log, "  Platz: {:?}", find_slot(&buf, w, h, scale, 232.0, None, None, false));
    }
    let shot = capture(frame.left, frame.top, w, h, &mut buf);
    let _ = writeln!(log, "Bildschirm: {}", if shot { "ok" } else { "fehlgeschlagen" });
    if shot {
        save_bmp(&dir.join("zenium-diag-screen.bmp"), &buf, w, h);
        let _ = writeln!(log, "  Platz: {:?}", find_slot(&buf, w, h, scale, 232.0, None, None, true));
    }
    log
}

fn save_bmp(path: &std::path::Path, px: &[u32], w: i32, h: i32) {
    let size = (w * h * 4) as u32;
    let mut b = Vec::with_capacity(54 + size as usize);
    b.extend_from_slice(b"BM");
    b.extend_from_slice(&(54 + size).to_le_bytes());
    b.extend_from_slice(&0u32.to_le_bytes());
    b.extend_from_slice(&54u32.to_le_bytes());
    b.extend_from_slice(&40u32.to_le_bytes());
    b.extend_from_slice(&w.to_le_bytes());
    b.extend_from_slice(&(-h).to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes());
    b.extend_from_slice(&32u16.to_le_bytes());
    b.extend_from_slice(&[0u8; 24]);
    for p in px.iter().take((w * h) as usize) {
        b.extend_from_slice(&(p | 0xFF00_0000).to_le_bytes());
    }
    let _ = std::fs::write(path, b);
}

/// Bildschirmausschnitt lesen (BGRA, oben nach unten). Puffer wird wiederverwendet.
fn capture(x: i32, y: i32, w: i32, h: i32, buf: &mut Vec<u32>) -> bool {
    unsafe {
        let screen = GetDC(None);
        let mem = CreateCompatibleDC(screen);
        let ok = match crate::render::new_dib(w, h) {
            Ok((dib, bits)) => {
                let old = SelectObject(mem, dib);
                let ok = BitBlt(mem, 0, 0, w, h, screen, x, y, SRCCOPY).is_ok();
                SelectObject(mem, old);
                if ok {
                    buf.clear();
                    buf.extend_from_slice(std::slice::from_raw_parts(bits as *const u32, (w * h) as usize));
                }
                let _ = DeleteObject(dib);
                ok
            }
            Err(_) => false,
        };
        let _ = DeleteDC(mem);
        ReleaseDC(None, screen);
        ok
    }
}

fn diff(a: u32, b: u32) -> i32 {
    let d = |s: u32| (((a >> s) & 0xFF) as i32 - ((b >> s) & 0xFF) as i32).abs();
    d(16) + d(8) + d(0)
}

/// Farbkanten-Suche. player_top: Oberkante des Players (physische px); gemessen wird darüber.
pub fn pixel_edge(frame: RECT, scale: f64, player_top: i32, buf: &mut Vec<u32>) -> Option<f64> {
    let px = |dip: f64| (dip * scale).round() as i32;
    let fh = frame.bottom - frame.top;
    let fw = frame.right - frame.left;

    // Viele Zeilen im unteren Teil der Leiste (dort sind meist keine Tabs), über dem Player.
    let y_top = frame.top + (fh as f64 * 0.3) as i32;
    let y_bottom = player_top - px(6.0);
    if y_bottom - y_top < px(60.0) {
        return None;
    }
    let step = px(10.0).max(1);
    let mut rows = Vec::new();
    let mut y = y_bottom;
    while y >= y_top && rows.len() < 48 {
        rows.push(y);
        y -= step;
    }
    if rows.len() < 6 {
        return None;
    }
    let cap_w = (fw / 2).min(px(600.0)).min(1600);
    if cap_w < px(120.0) {
        return None;
    }
    let y_min = *rows.iter().min().unwrap();
    let y_max = *rows.iter().max().unwrap();
    let cap_h = y_max - y_min + 1;
    if !capture(frame.left, y_min, cap_w, cap_h, buf) {
        return None;
    }
    let at = |x: i32, y: i32| buf[((y - y_min) * cap_w + x) as usize] & 0xFFFFFF;

    // Leistenfarbe: häufigste Farbe ganz links.
    let mut counts: HashMap<u32, u32> = HashMap::new();
    for x in px(2.0)..=px(8.0) {
        for &y in &rows {
            *counts.entry(at(x, y)).or_default() += 1;
        }
    }
    let bar = counts.into_iter().max_by_key(|kv| kv.1)?.0;

    // Für jede Spalte zählen, in wie vielen Zeilen genau hier die Leistenfarbe endet:
    // links davon 3 px Leistenfarbe, an der Spalte selbst deutlich etwas anderes.
    let need = (rows.len() as f64 * 0.6).ceil() as usize;
    for x in px(100.0).max(3)..cap_w {
        let mut support = 0;
        for &y in &rows {
            if diff(at(x, y), bar) < 9 {
                continue;
            }
            if diff(at(x - 1, y), bar) <= 5 && diff(at(x - 2, y), bar) <= 5 && diff(at(x - 3, y), bar) <= 5 {
                support += 1;
            }
        }
        if support >= need {
            return Some(x as f64 / scale); // die erste solche Kante von links ist der Leistenrand
        }
    }
    None
}
