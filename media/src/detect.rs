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
/// Fensterecke bzw. vom rechten Rand in physischen Pixeln. `f`: Verkleinerung des Players (1.0 = normal).
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Slot {
    /// Abstand des rechten Player-Rands vom rechten Fensterrand (Platz hängt an den Fenstertasten,
    /// läuft beim Größerziehen also mit).
    pub xr: i32,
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
/// Heliums eigenes Bild (PrintWindow); nur wenn das nicht geht, die Bildschirmaufnahme.
#[allow(clippy::too_many_arguments)]
pub fn top_slot(top: HWND, frame: RECT, content_top: i32, scale: f64, want_w: f64, own: Option<RECT>, source: &mut Source, buf: &mut Vec<u32>) -> Measure {
    let px = |dip: f64| (dip * scale).round() as i32;
    let w = (frame.right - frame.left).min(5000);
    let h = (content_top - frame.top).min(px(240.0));
    if w < px(300.0) || h < px(24.0) {
        return Measure::Done(None);
    }
    // Einmal entschieden, bleibt die Quelle fest: ein Wechsel zwischen Heliums eigenem Bild und der
    // Bildschirmaufnahme (andere Farben, Glas nur in der Aufnahme) ließe den Player springen.
    // Schlägt die gewählte Quelle einmal fehl, gilt die Messung als ausgefallen (nichts ändern).
    // Bevorzugt: Tabs und Knöpfe aus der Bedienungshilfe. Hat das einmal geklappt, bleibt es dabei;
    // ein fehlendes oder veraltetes Ergebnis (Fenster gerade verändert) heißt dann nur: abwarten.
    if matches!(*source, Source::Unknown | Source::Uia) {
        let state = crate::tabs::state();
        if *source == Source::Uia || state != crate::tabs::State::Unavailable {
            return match crate::tabs::latest(top, content_top - frame.top) {
                Some(f) => {
                    *source = Source::Uia;
                    // Rechtecke an die aktuelle Breite anpassen (Fenster wird evtl. gerade gezogen,
                    // die nächste Suche läuft schon).
                    Measure::Done(slot_from_rects(&f.rects_for(frame.right - frame.left), w, h, scale, want_w))
                }
                None => Measure::Failed,
            };
        }
    }
    if *source != Source::Screen {
        if print_top(top, frame, w, h, buf) {
            *source = Source::Print;
            return Measure::Done(find_slot(buf, w, h, scale, want_w, None, false));
        }
        if *source == Source::Print {
            return Measure::Failed;
        }
        *source = Source::Screen;
    }
    if !capture(frame.left, frame.top, w, h, buf) {
        return Measure::Failed;
    }
    let own = own.map(|r| (r.left - frame.left, r.top - frame.top, r.right - frame.left, r.bottom - frame.top));
    Measure::Done(find_slot(buf, w, h, scale, want_w, own, true))
}

/// Woher das Bild der oberen Leisten kommt.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Source {
    Unknown,
    /// Tabs und Knöpfe aus der Bedienungshilfe (UI Automation).
    Uia,
    Print,
    Screen,
}

/// Ergebnis einer Messung: Platz (oder keiner), oder die Messung ist ausgefallen.
pub enum Measure {
    Done(Option<Slot>),
    Failed,
}

/// Auswertung eines Bildes der oberen Leisten (w x h, BGRA).
/// Frei = die Leistenfarbe der Zeile. Platz immer ganz rechts vor den Fenstertasten (fester Abstand). `screen`: Bildschirmaufnahme, dort liegt evtl. Glas (Unschärfe,
/// Rauschen) unter der Leiste: dann reicht eine ähnliche Farbe ohne harte Kante zu den Nachbarn. Gewählt wird die oberste Leiste mit genug Platz
/// (bei Klassisch/Kompakt die Tableiste), darin ganz rechts vor den Fenstertasten. So ist das
/// Ergebnis bei gleichem Fenster immer gleich und hängt nicht vom vorherigen Platz ab.
fn find_slot(buf: &[u32], w: i32, h: i32, scale: f64, want_w: f64, own: Option<(i32, i32, i32, i32)>, screen: bool) -> Option<Slot> {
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
        let uniform = (lx..lx + px(6.0)).all(|x| x < w && diff(at(x, y), c) <= if screen { 16 } else { 8 });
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
    // Eigenes Fenster (nur in der Bildschirmaufnahme sichtbar) zählt als frei, sonst wiche der
    // Player vor sich selbst aus.
    let inside_own = |x: i32, y: i32| own.map(|(l, t, r, b)| x >= l && x < r && y >= t && y < b).unwrap_or(false);
    let (tol, edge) = if screen { (50, 28) } else { (8, i32::MAX) };
    let free = |x: i32, y: i32| {
        if inside_own(x, y) {
            return true;
        }
        let c = at(x, y);
        diff(c, bg[y as usize]) <= tol && (!screen || x == 0 || y == 0 || (diff(c, at(x - 1, y)) <= edge && diff(c, at(x, y - 1)) <= edge))
    };
    // down[y][x]: wie viele Zeilen ab y nach unten frei sind (bei gleicher Hintergrundfarbe).
    let mut down = vec![0u16; (w * h) as usize];
    for y in (0..h).rev() {
        for x in 0..w {
            let i = (y * w + x) as usize;
            if free(x, y) {
                let same = y + 1 < h && diff(bg[y as usize], bg[y as usize + 1]) <= tol;
                down[i] = 1 + if same { down[i + w as usize] } else { 0 };
            }
        }
    }

    // Der Player hat oben eine feste Stelle: rechts vor den Fenstertasten, etwas Abstand nach oben.
    // Gesucht wird nur, wie groß er dort sein darf: die ganze Fläche (Breite nat_w * f, Höhe
    // 42 DIP * f) muss frei sein. Kleiner als F_MIN: ausblenden.
    let nat_w = nat_width(want_w);
    // Rechter Anker: links neben dem, was rechts oben in der obersten Leiste steht. Bei Klassisch
    // sind das nur die Fenstertasten, bei Dynamisch/Kompakt zusätzlich die Erweiterungen und das
    // Menü. Von den Fenstertasten aus nach links gehen, bis eine Lücke von mind. 40 DIP kommt.
    let (band0, band1) = (px(TOP_DIP).min(h - 1), px(TOP_DIP + 24.0).min(h));
    // Mind. 3 belegte Zeilen: Symbole sind hoch, eine durchgehende Rahmenlinie zählt nicht.
    let col_busy = |x: i32| (band0..band1).filter(|&y| !free(x, y)).count() >= 3;
    let start = w - px(CAPTION_DIP);
    let gap_need = px(40.0);
    let mut x = start;
    let mut gap = 0;
    while x > px(8.0) && gap < gap_need {
        x -= 1;
        if col_busy(x) {
            gap = 0;
        } else {
            gap += 1;
        }
    }
    if gap < gap_need {
        return None;
    }
    let x1 = x + gap - px(RIGHT_GAP_DIP);
    if x1 <= px(68.0) {
        return None;
    }
    // Oberkante: ab TOP_DIP die erste Zeile, ab der es rechts frei ist (Fensterrahmen, Linien und
    // Kanten oben unterscheiden sich je nach Fensterzustand um ein paar Pixel).
    let need_min = px(42.0 * F_MIN);
    let y0 = (px(TOP_DIP)..=px(TOP_DIP + 8.0)).find(|&y| y + need_min <= h && (x1 - px(60.0)..x1).all(|x| down[(y * w + x) as usize] as i32 >= need_min))?;
    let fits = |f: f64| {
        let (pw, ph) = (px(nat_w * f), px(42.0 * f));
        let x0 = x1 - pw;
        x0 >= px(8.0) && y0 + ph + px(BOTTOM_DIP) <= h && (x0..x1).all(|x| down[(y0 * w + x) as usize] as i32 >= ph)
    };
    let mut f = F_MAX;
    while f >= F_MIN && !fits(f) {
        f -= 0.02;
    }
    if f < F_MIN {
        return None;
    }
    let pw = px(nat_w * f);
    Some(Slot { xr: w - x1, y: y0, w: pw, f })
}

/// Platz aus den Rechtecken von Tabs, Knöpfen und Adressfeld (relativ zur Fensterecke, Pixel).
/// Gleiche feste Stelle wie bei der Farb-Erkennung: rechts oben vor den Fenstertasten bzw. links
/// neben Erweiterungen und Menü; die Größe ist die größte, bei der der Player keinen Tab und keinen
/// Knopf berührt (mit Abstand) und über der Seite bleibt.
pub fn slot_from_rects(rects: &[RECT], w: i32, h: i32, scale: f64, want_w: f64) -> Option<Slot> {
    let px = |dip: f64| (dip * scale).round() as i32;
    let y0 = px(TOP_DIP);
    let start = w - px(CAPTION_DIP);
    let gap_need = px(40.0);
    let (gx, gy) = (px(8.0), px(2.0));
    let nat_w = nat_width(want_w);
    // Rechter Anker für eine Höhe: links neben allem, was in den Zeilen, die der Player bei dieser
    // Größe überdeckt, rechts zusammenhängend steht (Fenstertasten, Erweiterungen, Menü). Reicht
    // der Player bis in die Symbolleiste, rückt er links neben deren Symbole, statt kleiner zu bleiben.
    let anchor = |ph: i32| -> Option<i32> {
        let (b0, b1) = (y0, (y0 + ph + gy).max(y0 + px(24.0)));
        let band: Vec<&RECT> = rects.iter().filter(|r| r.top < b1 && r.bottom > b0).collect();
        let mut a = start;
        loop {
            let next = band.iter().filter(|r| r.right > a - gap_need && r.left < a.max(start + 1)).map(|r| r.left).min();
            match next {
                Some(l) if l < a => a = l,
                _ => break,
            }
        }
        let x1 = a - px(RIGHT_GAP_DIP);
        (x1 > px(68.0)).then_some(x1)
    };
    let place = |f: f64| -> Option<i32> {
        let (pw, ph) = (px(nat_w * f), px(42.0 * f));
        if y0 + ph + px(BOTTOM_DIP) > h {
            return None;
        }
        let x1 = anchor(ph)?;
        let x0 = x1 - pw;
        let hit = rects.iter().any(|r| r.left - gx < x1 && r.right + gx > x0 && r.top < y0 + ph + gy && r.bottom > y0);
        (x0 >= px(8.0) && !hit).then_some(x1)
    };
    // Von groß nach klein grob suchen, dann fein nachschärfen (stufenlos).
    let mut f = F_MAX;
    while f >= F_MIN && place(f).is_none() {
        f -= 0.02;
    }
    if f < F_MIN {
        return None;
    }
    let mut best = f;
    let mut t = f + 0.002;
    while t < (f + 0.02).min(F_MAX + 1e-9) {
        if place(t).is_some() {
            best = t;
        }
        t += 0.002;
    }
    let x1 = place(best)?;
    Some(Slot { xr: w - x1, y: y0, w: px(nat_w * best), f: best })
}

/// Kleinste/größte Skalierung oben, Breite der Fenstertasten, Abstand zum Nachbarn rechts
/// und vom oberen Rand, in DIP.
pub const F_MIN: f64 = 0.6;
pub const F_MAX: f64 = 1.6;
pub const CAPTION_DIP: f64 = 138.0;
pub const RIGHT_GAP_DIP: f64 = 12.0;
pub const TOP_DIP: f64 = 4.0;
/// Freier Streifen unter dem Player bis zur Seite, so breit wie oben über der Karte
/// (TOP_DIP + 2 DIP Rand im Fenster).
pub const BOTTOM_DIP: f64 = 6.0;

/// Natürliche Breite des Players oben (bei f = 1) in DIP.
pub fn nat_width(want_w: f64) -> f64 {
    want_w.clamp(200.0, 260.0)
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
    match crate::tabs::scan_once(top, frame, c.top - frame.top) {
        Ok((tabs, rects)) => {
            let _ = writeln!(log, "UI Automation: {tabs} Tabs, {} Elemente", rects.len());
            for r in &rects {
                let _ = writeln!(log, "  {:?}", (r.left, r.top, r.right, r.bottom));
            }
            let _ = writeln!(log, "  Platz: {:?}", slot_from_rects(&rects, w, h, scale, 232.0));
        }
        Err(e) => {
            let _ = writeln!(log, "UI Automation: {e}");
        }
    }
    let mut buf = Vec::new();
    let printed = print_top(top, frame, w, h, &mut buf);
    let _ = writeln!(log, "PrintWindow: {}", if printed { "ok" } else { "leer/fehlgeschlagen" });
    if !buf.is_empty() {
        save_bmp(&dir.join("zenium-diag-print.bmp"), &buf, w, h);
        let _ = writeln!(log, "  Platz: {:?}", find_slot(&buf, w, h, scale, 232.0, None, false));
    }
    let shot = capture(frame.left, frame.top, w, h, &mut buf);
    let _ = writeln!(log, "Bildschirm: {}", if shot { "ok" } else { "fehlgeschlagen" });
    if shot {
        save_bmp(&dir.join("zenium-diag-screen.bmp"), &buf, w, h);
        let _ = writeln!(log, "  Platz: {:?}", find_slot(&buf, w, h, scale, 232.0, None, true));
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
