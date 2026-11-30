// Tray-Symbol über Shell_NotifyIcon. Das Symbol wird von Hand gezeichnet, einfarbig wie die
// Windows-11-Symbole und passend zum Hell/Dunkel-Modus der Taskleiste: ein Browserfenster mit
// Tableiste links. Ist der Glas-Effekt aus, wird die Tableiste nur als Umriss gezeigt.

use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

pub const WM_TRAY: u32 = WM_APP + 1;

pub struct Tray {
    hwnd: HWND,
    icon: HICON,
    added: bool,
    tip: String,
    state: Option<(bool, bool)>, // (hell, Glas an)
}

impl Tray {
    pub fn new(hwnd: HWND) -> Tray {
        Tray { hwnd, icon: HICON::default(), added: false, tip: "Zenium".into(), state: None }
    }

    fn data(&self, flags: NOTIFY_ICON_DATA_FLAGS) -> NOTIFYICONDATAW {
        let mut d = NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self.hwnd,
            uID: 1,
            uFlags: flags,
            uCallbackMessage: WM_TRAY,
            hIcon: self.icon,
            ..Default::default()
        };
        for (i, c) in self.tip.encode_utf16().take(127).enumerate() {
            d.szTip[i] = c;
        }
        d
    }

    fn apply(&mut self) {
        let d = self.data(NIF_MESSAGE | NIF_ICON | NIF_TIP);
        let ok = unsafe { Shell_NotifyIconW(if self.added { NIM_MODIFY } else { NIM_ADD }, &d).as_bool() };
        self.added = ok || self.added;
    }

    /// Explorer wurde neu gestartet: Symbol neu anmelden.
    pub fn readd(&mut self) {
        self.added = false;
        self.apply();
    }

    /// Symbol und Text setzen; zeichnet nur neu, wenn sich etwas geändert hat (oder `force`).
    pub fn set(&mut self, light: bool, glass_on: bool, tip: &str, force: bool) {
        let tip_changed = tip != self.tip;
        if !force && !tip_changed && self.state == Some((light, glass_on)) {
            return;
        }
        self.tip = tip.to_string();
        if force || self.state != Some((light, glass_on)) {
            self.state = Some((light, glass_on));
            let old = self.icon;
            self.icon = draw_icon(light, glass_on);
            self.apply();
            if !old.is_invalid() {
                unsafe {
                    let _ = DestroyIcon(old);
                }
            }
        } else {
            self.apply();
        }
    }

    pub fn remove(&mut self) {
        let d = self.data(NOTIFY_ICON_DATA_FLAGS(0));
        unsafe {
            let _ = Shell_NotifyIconW(NIM_DELETE, &d);
            if !self.icon.is_invalid() {
                let _ = DestroyIcon(self.icon);
            }
        }
        self.icon = HICON::default();
        self.added = false;
    }
}

/// Liegt ein Punkt in einem abgerundeten Rechteck? (für Kantenglättung per Mehrfachabtastung)
fn in_round(px: f32, py: f32, x: f32, y: f32, w: f32, h: f32, r: f32) -> bool {
    if px < x || px > x + w || py < y || py > y + h {
        return false;
    }
    let cx = px.clamp(x + r, x + w - r);
    let cy = py.clamp(y + r, y + h - r);
    let (dx, dy) = (px - cx, py - cy);
    dx * dx + dy * dy <= r * r
}

fn draw_icon(light: bool, glass_on: bool) -> HICON {
    unsafe {
        let n = GetSystemMetrics(SM_CXSMICON).max(16);
        let rgb = if light { 0x1A1A1Au32 } else { 0xFFFFFFu32 };
        let nf = n as f32;
        // Fensterrahmen: Außen- minus Innenkontur
        let (fx, fy, fw, fh) = (nf * 0.06, nf * 0.16, nf * 0.88, nf * 0.68);
        let t = (nf * 0.085).max(1.2);
        let rad = nf * 0.16;
        // Tableiste
        let (bx, by, bw, bh) = (fx + t + nf * 0.06, fy + t + nf * 0.06, nf * 0.2, fh - 2.0 * t - nf * 0.12);
        let bt = (nf * 0.07).max(1.0);

        let mut px = vec![0u32; (n * n) as usize];
        const SS: i32 = 4;
        for yy in 0..n {
            for xx in 0..n {
                let mut cov = 0;
                for sy in 0..SS {
                    for sx in 0..SS {
                        let x = xx as f32 + (sx as f32 + 0.5) / SS as f32;
                        let y = yy as f32 + (sy as f32 + 0.5) / SS as f32;
                        let frame = in_round(x, y, fx, fy, fw, fh, rad) && !in_round(x, y, fx + t, fy + t, fw - 2.0 * t, fh - 2.0 * t, (rad - t).max(0.5));
                        let bar = if glass_on {
                            in_round(x, y, bx, by, bw, bh, nf * 0.05)
                        } else {
                            in_round(x, y, bx, by, bw, bh, nf * 0.05) && !in_round(x, y, bx + bt, by + bt, bw - 2.0 * bt, bh - 2.0 * bt, 0.3)
                        };
                        if frame || bar {
                            cov += 1;
                        }
                    }
                }
                if cov > 0 {
                    // "Gerade" Alpha-Werte (nicht vormultipliziert), wie Windows-Symbole es erwarten.
                    let alpha = (255 * cov / (SS * SS)) as u32;
                    px[(yy * n + xx) as usize] = (alpha << 24) | rgb;
                }
            }
        }

        let Ok((color, bits)) = zenium_media::render::new_dib(n, n) else { return HICON::default() };
        std::ptr::copy_nonoverlapping(px.as_ptr(), bits as *mut u32, px.len());
        let stride = ((n + 15) / 16 * 2) as usize;
        let zeros = vec![0u8; stride * n as usize];
        let mask = CreateBitmap(n, n, 1, 1, Some(zeros.as_ptr() as *const _));
        let info = ICONINFO { fIcon: TRUE, xHotspot: 0, yHotspot: 0, hbmMask: mask, hbmColor: color };
        let icon = CreateIconIndirect(&info).unwrap_or_default();
        let _ = DeleteObject(color);
        let _ = DeleteObject(mask);
        icon
    }
}
