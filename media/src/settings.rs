// Einstellungen in %APPDATA%\Zenium\media.json (JSON, Schlüssel in PascalCase).

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Serialize, Deserialize, Clone)]
#[serde(rename_all = "PascalCase", default)]
pub struct Settings {
    /// Player überhaupt anzeigen (Hauptschalter in Zenium). Fehlt in alten Dateien = an.
    pub enabled: bool,
    /// Woran Helium-Fenster erkannt werden: Teilstücke des Programmpfads (Groß/klein egal).
    pub browser_path_contains: Vec<String>,
    /// Feste Medienquelle (nur wenn MultiSource aus ist): Teilstück der App-ID.
    pub media_source_contains: Vec<String>,
    /// Abstand zur unteren linken Ecke des Helium-Fensters in DIP (100 % Skalierung).
    pub offset_left: f64,
    pub offset_bottom: f64,
    /// Breite, solange keine Tableiste erkannt wurde oder AutoWidth aus ist.
    pub width: f64,
    pub auto_width: bool,
    pub show_skip_buttons: bool,
    /// Alle Quellen verfolgen und bei mehreren eine Medien-Tableiste zeigen.
    pub multi_source: bool,
    pub hide_when_no_media: bool,
    /// Wie in Zen: nur die Tastenleiste, Titel/Fortschritt/Tabs klappen bei Mausberührung auf.
    pub compact: bool,
    /// Tabs oben und dort kein Platz: Player unten links zeigen statt ausblenden.
    pub top_fallback: bool,
    pub match_bar_color: bool,
    /// Feste Farbe wie "#1F2127", wenn MatchBarColor aus ist.
    pub fallback_bar_color: String,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            enabled: true,
            browser_path_contains: vec![r"\imput\Helium\".into(), r"\helium.exe".into()],
            media_source_contains: vec!["helium".into()],
            offset_left: 8.0,
            offset_bottom: 8.0,
            width: 232.0,
            auto_width: true,
            show_skip_buttons: true,
            multi_source: true,
            hide_when_no_media: true,
            compact: true,
            top_fallback: true,
            match_bar_color: true,
            fallback_bar_color: String::new(),
        }
    }
}

impl Settings {
    pub fn dir() -> PathBuf {
        let base = std::env::var("APPDATA").unwrap_or_else(|_| ".".into());
        PathBuf::from(base).join("Zenium")
    }

    pub fn path() -> PathBuf {
        Self::dir().join("media.json")
    }

    /// Datei der früheren App „Helium Media Dock“.

    pub fn load() -> Settings {
        std::fs::read_to_string(Self::path())
            .ok()
            .and_then(|s| serde_json::from_str(s.trim_start_matches('\u{feff}')).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) {
        let _ = std::fs::create_dir_all(Self::dir());
        if let Ok(s) = serde_json::to_string_pretty(self) {
            let _ = std::fs::write(Self::path(), s);
        }
    }

    pub fn parse_fallback(&self) -> Option<(u8, u8, u8)> {
        let h = self.fallback_bar_color.trim().trim_start_matches('#');
        if h.len() != 6 {
            return None;
        }
        let v = u32::from_str_radix(h, 16).ok()?;
        Some(((v >> 16) as u8, (v >> 8) as u8, v as u8))
    }
}
