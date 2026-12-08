// Einstellungen in %APPDATA%\Zenium\glass.ini (einfaches key=value).

use std::path::PathBuf;

#[derive(Clone, PartialEq)]
pub struct Config {
    pub enabled: bool,
    pub key: (u8, u8, u8),
    pub acrylic: bool,
    pub glass: u8, // 10..100 %
    pub tint: u8,  // 0..100 %
    pub launch_helium: bool,
    pub shortcuts: bool,
    pub helium_path: String,
    /// false = Classic (Zenium legt das Glas von außen an), true = Windhawk (Mod in Helium).
    pub windhawk: bool,
    /// Glas nur zeigen, solange im Fenster die Startseite der Tab-Manager-Erweiterung offen ist
    /// (erkannt am unsichtbaren Zeichen im Titel, siehe `START_MARKER`). Sonst bleibt Helium deckend.
    pub start_only: bool,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            enabled: true,
            key: (30, 32, 32),
            acrylic: true,
            glass: 100,
            tint: 50,
            launch_helium: false,
            shortcuts: false,
            helium_path: crate::system::default_helium_path(),
            windhawk: false,
            start_only: false,
        }
    }
}

pub fn dir() -> PathBuf {
    let base = std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("."));
    base.join("Zenium")
}

pub fn path() -> PathBuf {
    dir().join("glass.ini")
}

/// Unsichtbare Zeichen (U+2063 U+2060), die die Startseite der Tab-Manager-Erweiterung an ihren
/// Titel hängt. Chromium übernimmt den Tab-Titel unverändert in den Fenstertitel, so erkennt
/// Zenium die Startseite ohne Verbindung zur Erweiterung und ohne Bildschirmauswertung.
pub const START_MARKER: &str = "\u{2063}\u{2060}";

fn b(v: &str) -> bool {
    v.trim() == "1"
}

impl Config {
    pub fn load() -> Config {
        let mut c = Config::default();
        let t = std::fs::read_to_string(path());
        let Ok(t) = t else { return c };
        for line in t.lines() {
            let Some((k, v)) = line.split_once('=') else { continue };
            let v = v.trim();
            match k.trim() {
                "enabled" => c.enabled = b(v),
                "key" => {
                    let p: Vec<u8> = v.split(',').filter_map(|x| x.trim().parse().ok()).collect();
                    if p.len() == 3 {
                        c.key = (p[0], p[1], p[2]);
                    }
                }
                "acrylic" => c.acrylic = b(v),
                "glass" => c.glass = v.parse::<u8>().unwrap_or(100).clamp(10, 100),
                "tint" => c.tint = v.parse::<u8>().unwrap_or(50).min(100),
                "launch_helium" => c.launch_helium = b(v),
                "shortcuts" => c.shortcuts = b(v),
                "helium_path" if !v.is_empty() => c.helium_path = v.to_string(),
                "mode" => c.windhawk = v == "windhawk",
                "start_only" => c.start_only = b(v),
                _ => {}
            }
        }
        c
    }

    pub fn save(&self) {
        let _ = std::fs::create_dir_all(dir());
        let s = format!(
            "enabled={}\nkey={},{},{}\nacrylic={}\nglass={}\ntint={}\nlaunch_helium={}\nshortcuts={}\nhelium_path={}\nmode={}\nstart_only={}\n",
            self.enabled as u8, self.key.0, self.key.1, self.key.2, self.acrylic as u8, self.glass, self.tint,
            self.launch_helium as u8, self.shortcuts as u8, self.helium_path,
            if self.windhawk { "windhawk" } else { "classic" },
            self.start_only as u8
        );
        let _ = std::fs::write(path(), s);
    }

    pub fn key_ref(&self) -> u32 {
        self.key.0 as u32 | ((self.key.1 as u32) << 8) | ((self.key.2 as u32) << 16)
    }
}
