// Findet heraus, wo die vertikale Tableiste von Helium aufhört.
// Weg 1 (bevorzugt): Fensterlayout. Chromium legt für den Seiteninhalt ein eigenes Kindfenster an
//   ("Chrome_RenderWidgetHostHWND"). Dessen linke Kante ist genau der rechte Rand der Tableiste,
//   unabhängig davon, welche Farben die Seite hat.
// Weg 2 (Notlösung): Farbkante. Sucht eine senkrechte Kante, die in sehr vielen Zeilen an derselben
//   Stelle liegt (Trennlinie oder Farbwechsel zur Seite).

use std::collections::HashMap;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::win;

/// Abstand der Inhaltskante vom linken Fensterrand in DIP, oder None wenn kein Inhaltsfenster gefunden.
pub fn layout_edge(top: HWND, frame: RECT, scale: f64) -> Option<f64> {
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
    Some((best.r.left - frame.left) as f64 / scale)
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
