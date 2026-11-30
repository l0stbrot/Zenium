// Farben des Einstellungsfensters. Folgen Hell/Dunkel ("Standard-App-Modus") und der
// Akzentfarbe von Windows, Werte angelehnt an die Windows-11-Einstellungen (WinUI 3).

use crate::draw::{rgb, rgba};
use crate::win;
use windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F;

#[allow(dead_code)]
#[derive(Clone, Copy)]
pub struct Theme {
    pub dark: bool,
    /// Fensterhintergrund
    pub bg: D2D1_COLOR_F,
    /// Karten (Einstellungszeilen)
    pub card: D2D1_COLOR_F,
    pub card_hover: D2D1_COLOR_F,
    pub card_border: D2D1_COLOR_F,
    pub text: D2D1_COLOR_F,
    pub text2: D2D1_COLOR_F,
    pub text3: D2D1_COLOR_F,
    pub accent: D2D1_COLOR_F,
    pub accent_hover: D2D1_COLOR_F,
    pub accent_press: D2D1_COLOR_F,
    /// Text/Symbole auf Akzentfläche
    pub on_accent: D2D1_COLOR_F,
    /// Knöpfe
    pub ctrl: D2D1_COLOR_F,
    pub ctrl_hover: D2D1_COLOR_F,
    pub ctrl_press: D2D1_COLOR_F,
    pub ctrl_border: D2D1_COLOR_F,
    /// Schalter aus: Rand und Knopf
    pub toggle_off: D2D1_COLOR_F,
    /// Schieberegler: Schiene und Daumen
    pub track: D2D1_COLOR_F,
    pub thumb: D2D1_COLOR_F,
    /// Navigation: Auswahl und Hover
    pub nav_sel: D2D1_COLOR_F,
    pub nav_hover: D2D1_COLOR_F,
    pub divider: D2D1_COLOR_F,
    /// Statusfarben (Hinweisleisten)
    pub ok: D2D1_COLOR_F,
    pub ok_bg: D2D1_COLOR_F,
    pub warn: D2D1_COLOR_F,
    pub warn_bg: D2D1_COLOR_F,
    pub info_bg: D2D1_COLOR_F,
}

fn from_rgb((r, g, b): (u8, u8, u8)) -> u32 {
    ((r as u32) << 16) | ((g as u32) << 8) | b as u32
}

fn lum(c: u32) -> f32 {
    let f = |v: u32| (v & 0xFF) as f32 / 255.0;
    0.2126 * f(c >> 16) + 0.7152 * f(c >> 8) + 0.0722 * f(c)
}

fn mix(a: u32, b: u32, t: f32) -> u32 {
    let ch = |s: u32| {
        let x = ((a >> s) & 0xFF) as f32;
        let y = ((b >> s) & 0xFF) as f32;
        ((x + (y - x) * t).round() as u32) << s
    };
    ch(16) | ch(8) | ch(0)
}

pub fn current() -> Theme {
    let light = win::apps_light();
    let acc = from_rgb(win::accent(light));
    let on_accent = if lum(acc) > 0.55 { rgb(0x000000) } else { rgb(0xFFFFFF) };
    if light {
        Theme {
            dark: false,
            bg: rgb(0xF3F3F3),
            card: rgb(0xFBFBFB),
            card_hover: rgb(0xF6F6F6),
            card_border: rgba(0x000000, 0.08),
            text: rgb(0x1A1A1A),
            text2: rgb(0x5F5F5F),
            text3: rgb(0x868686),
            accent: rgb(acc),
            accent_hover: rgb(mix(acc, 0xFFFFFF, 0.1)),
            accent_press: rgb(mix(acc, 0xFFFFFF, 0.2)),
            on_accent,
            ctrl: rgb(0xFEFEFE),
            ctrl_hover: rgb(0xF9F9F9),
            ctrl_press: rgb(0xF2F2F2),
            ctrl_border: rgba(0x000000, 0.12),
            toggle_off: rgb(0x5C5C5C),
            track: rgba(0x000000, 0.28),
            thumb: rgb(0xFFFFFF),
            nav_sel: rgba(0x000000, 0.055),
            nav_hover: rgba(0x000000, 0.035),
            divider: rgba(0x000000, 0.08),
            ok: rgb(0x0F7B0F),
            ok_bg: rgb(0xDFF6DD),
            warn: rgb(0x9D5D00),
            warn_bg: rgb(0xFFF4CE),
            info_bg: rgb(mix(acc, 0xFFFFFF, 0.86)),
        }
    } else {
        Theme {
            dark: true,
            bg: rgb(0x202020),
            card: rgb(0x2B2B2B),
            card_hover: rgb(0x323232),
            card_border: rgba(0x000000, 0.25),
            text: rgb(0xFFFFFF),
            text2: rgb(0xC5C5C5),
            text3: rgb(0x9D9D9D),
            accent: rgb(acc),
            accent_hover: rgb(mix(acc, 0x000000, 0.1)),
            accent_press: rgb(mix(acc, 0x000000, 0.2)),
            on_accent,
            ctrl: rgb(0x373737),
            ctrl_hover: rgb(0x3D3D3D),
            ctrl_press: rgb(0x323232),
            ctrl_border: rgba(0xFFFFFF, 0.08),
            toggle_off: rgb(0xCFCFCF),
            track: rgba(0xFFFFFF, 0.28),
            thumb: rgb(0x454545),
            nav_sel: rgba(0xFFFFFF, 0.06),
            nav_hover: rgba(0xFFFFFF, 0.04),
            divider: rgba(0xFFFFFF, 0.07),
            ok: rgb(0x6CCB5F),
            ok_bg: rgb(0x393D1B),
            warn: rgb(0xFCE100),
            warn_bg: rgb(0x433519),
            info_bg: rgb(mix(acc, 0x202020, 0.82)),
        }
    }
}
