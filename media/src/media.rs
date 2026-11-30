// Medien aus der Windows-Mediensteuerung (dieselbe Quelle wie das Lautstärke-Popup von Windows).
// Läuft komplett in einem eigenen Thread: alle (blockierenden) Abfragen passieren dort, die
// Oberfläche bekommt nur fertige Schnappschüsse und eine Nachricht, dass sich etwas geändert hat.

use std::collections::{HashMap, HashSet};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use windows::core::{IUnknown, Interface, Result};
use windows::Foundation::{EventRegistrationToken, TypedEventHandler};
use windows::Media::Control::*;
use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::Media::Audio::ISimpleAudioVolume;
use windows::Win32::System::Com::{CoCreateInstance, IStream, CLSCTX_INPROC_SERVER};
use windows::Win32::System::WinRT::{CreateStreamOverRandomAccessStream, RoInitialize, RO_INIT_MULTITHREADED};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

use crate::win;

type Session = GlobalSystemMediaTransportControlsSession;
type Manager = GlobalSystemMediaTransportControlsSessionManager;

/// Cover, bereits klein dekodiert (kürzere Seite 96 px), BGRA vormultipliziert.
pub struct Cover {
    pub w: u32,
    pub h: u32,
    pub px: Vec<u8>,
}

#[derive(Clone)]
pub struct MediaState {
    pub title: String,
    pub artist: String,
    pub cover: Option<Arc<Cover>>,
    pub playing: bool,
    pub can_prev: bool,
    pub can_next: bool,
    pub can_play_pause: bool,
    pub can_seek: bool,
    /// Alle Zeiten in 100-ns-Schritten.
    pub position: i64,
    pub duration: i64,
    pub position_at: i64,
    /// Lautstärke der Quelle im Windows-Mixer 0..1 (None = keine Audio-Sitzung gefunden).
    pub volume: Option<f32>,
    pub muted: bool,
}

impl MediaState {
    /// Position jetzt, hochgerechnet seit der letzten Meldung der Quelle.
    pub fn current_position(&self) -> i64 {
        let mut p = self.position;
        if self.playing && self.position_at > 0 {
            p += win::now_filetime() - self.position_at;
        }
        p.clamp(0, self.duration.max(0))
    }
}

#[derive(Clone)]
pub struct SourceInfo {
    pub id: String,
    pub name: String,
    #[allow(dead_code)]
    pub title: String,
    pub cover: Option<Arc<Cover>>,
    pub playing: bool,
    pub selected: bool,
}

#[derive(Clone, Default)]
pub struct Snapshot {
    pub state: Option<MediaState>,
    pub sources: Vec<SourceInfo>,
    pub all_ids: Vec<String>,
}

pub enum Cmd {
    Resync,
    Refresh(String),
    Select(String),
    Toggle,
    Next,
    Prev,
    Seek(i64),
    SetFilter(bool, Vec<String>),
    /// Titel-/Coverdaten der Quelle haben sich geändert: Cover neu lesen.
    Props(String),
    Volume(f32),
    ToggleMute,
}

pub struct Media {
    tx: Sender<Cmd>,
    shared: Arc<Mutex<Snapshot>>,
}

impl Media {
    /// notify: Fenster, das bei Änderungen `msg` bekommt.
    pub fn start(notify: isize, msg: u32, multi: bool, contains: Vec<String>) -> Media {
        let (tx, rx) = channel();
        let shared = Arc::new(Mutex::new(Snapshot::default()));
        let w = Worker {
            tx: tx.clone(),
            shared: shared.clone(),
            notify,
            msg,
            mgr: None,
            entries: HashMap::new(),
            selected: None,
            selected_at: Instant::now(),
            multi,
            contains,
        };
        std::thread::spawn(move || w.run(rx));
        Media { tx, shared }
    }

    pub fn send(&self, c: Cmd) {
        let _ = self.tx.send(c);
    }

    pub fn snapshot(&self) -> Snapshot {
        self.shared.lock().map(|s| s.clone()).unwrap_or_default()
    }
}

struct Entry {
    session: Session,
    tokens: [EventRegistrationToken; 3],
    state: Option<MediaState>,
    cover_key: String,
    cover: Option<Arc<Cover>>,
    cover_hash: u64,
    cover_dirty: bool,
    vol_read: Option<Instant>,
    last_playing: Option<Instant>,
    started_at: Option<Instant>,
}

struct Worker {
    tx: Sender<Cmd>,
    shared: Arc<Mutex<Snapshot>>,
    notify: isize,
    msg: u32,
    mgr: Option<Manager>,
    entries: HashMap<String, Entry>,
    selected: Option<String>,
    selected_at: Instant,
    multi: bool,
    contains: Vec<String>,
}

impl Worker {
    fn run(mut self, rx: Receiver<Cmd>) {
        unsafe {
            let _ = RoInitialize(RO_INIT_MULTITHREADED);
        }
        if let Ok(m) = Manager::RequestAsync().and_then(|op| op.get()) {
            let tx = self.tx.clone();
            let _ = m.SessionsChanged(&TypedEventHandler::new(move |_, _| {
                let _ = tx.send(Cmd::Resync);
                Ok(())
            }));
            self.mgr = Some(m);
        }
        self.resync();
        self.publish();

        // Ereignisse sammeln und gebündelt abarbeiten (Zeitleisten-Ereignisse kommen oft in Schüben).
        while let Ok(first) = rx.recv() {
            let mut cmds = vec![first];
            while let Ok(c) = rx.try_recv() {
                cmds.push(c);
            }
            let mut resync = false;
            let mut refresh = HashSet::new();
            let mut volume = None;
            let mut mute = false;
            for c in cmds {
                match c {
                    Cmd::Resync => resync = true,
                    Cmd::Refresh(id) => {
                        refresh.insert(id);
                    }
                    Cmd::Props(id) => {
                        if let Some(e) = self.entries.get_mut(&id) {
                            e.cover_dirty = true;
                        }
                        refresh.insert(id);
                    }
                    // Beim Ziehen kommen viele Werte: nur den letzten setzen.
                    Cmd::Volume(v) => volume = Some(v),
                    Cmd::ToggleMute => mute = !mute,
                    Cmd::SetFilter(multi, contains) => {
                        self.multi = multi;
                        self.contains = contains;
                        resync = true;
                    }
                    Cmd::Select(id) => {
                        if self.entries.contains_key(&id) {
                            self.selected = Some(id);
                            self.selected_at = Instant::now();
                        }
                    }
                    other => self.control(other),
                }
            }
            if resync {
                self.resync();
            }
            if volume.is_some() || mute {
                if let Some(id) = self.selected.clone() {
                    self.set_volume(&id, volume, mute);
                    refresh.insert(id);
                }
            }
            for id in refresh {
                self.refresh(&id);
            }
            self.pick();
            self.publish();
        }
    }

    fn matches(&self, id: &str) -> bool {
        let l = id.to_lowercase();
        self.multi || self.contains.is_empty() || self.contains.iter().any(|m| !m.is_empty() && l.contains(&m.to_lowercase()))
    }

    fn all_sessions(&self) -> Vec<(String, Session)> {
        let mut out = Vec::new();
        if let Some(m) = &self.mgr {
            if let Ok(list) = m.GetSessions() {
                for s in list {
                    if let Ok(id) = s.SourceAppUserModelId() {
                        out.push((id.to_string(), s));
                    }
                }
            }
        }
        out
    }

    fn resync(&mut self) {
        let mut now: HashMap<String, Session> = HashMap::new();
        for (id, s) in self.all_sessions() {
            if self.matches(&id) {
                now.entry(id).or_insert(s);
            }
        }
        let stale: Vec<String> = self.entries.keys().filter(|k| !now.contains_key(*k)).cloned().collect();
        for id in stale {
            if let Some(e) = self.entries.remove(&id) {
                let _ = e.session.RemoveMediaPropertiesChanged(e.tokens[0]);
                let _ = e.session.RemovePlaybackInfoChanged(e.tokens[1]);
                let _ = e.session.RemoveTimelinePropertiesChanged(e.tokens[2]);
            }
        }
        for (id, s) in now {
            if self.entries.contains_key(&id) {
                continue;
            }
            let t0 = s.MediaPropertiesChanged(&TypedEventHandler::new(props_handler(self.tx.clone(), id.clone()))).unwrap_or_default();
            let t1 = s.PlaybackInfoChanged(&TypedEventHandler::new(refresh_handler(self.tx.clone(), id.clone()))).unwrap_or_default();
            let t2 = s.TimelinePropertiesChanged(&TypedEventHandler::new(refresh_handler(self.tx.clone(), id.clone()))).unwrap_or_default();
            self.entries.insert(id.clone(), Entry {
                session: s,
                tokens: [t0, t1, t2],
                state: None,
                cover_key: String::new(),
                cover: None,
                cover_hash: 0,
                cover_dirty: true,
                vol_read: None,
                last_playing: None,
                started_at: None,
            });
            self.refresh(&id);
        }
    }

    fn refresh(&mut self, id: &str) {
        let Some(e) = self.entries.get_mut(id) else { return };
        let s = e.session.clone();
        let res: Result<()> = (|| {
            let props = s.TryGetMediaPropertiesAsync()?.get()?;
            let info = s.GetPlaybackInfo()?;
            let tl = s.GetTimelineProperties()?;
            let c = info.Controls()?;
            let title = props.Title().map(|t| t.to_string()).unwrap_or_default();
            let artist = props.Artist().map(|t| t.to_string()).unwrap_or_default();

            // Cover: Chromium meldet den neuen Titel oft, bevor das Vorschaubild da ist, und liefert
            // anfangs manchmal noch das alte. Deshalb bei neuem Titel sofort und nach kurzer Zeit
            // noch zweimal nachladen, und bei jeder Eigenschafts-Meldung erneut prüfen.
            let key = format!("{title}|{artist}");
            let new_track = key != e.cover_key;
            if new_track || e.cover_dirty {
                e.cover_dirty = false;
                let loaded = load_cover(&props);
                match loaded {
                    Some(c) => {
                        let h = hash_px(&c.px);
                        if new_track || h != e.cover_hash {
                            e.cover_hash = h;
                            e.cover = Some(c);
                        }
                    }
                    // Neuer Titel ohne (lesbares) Bild: Platzhalter statt des alten Covers.
                    None if new_track => {
                        e.cover = None;
                        e.cover_hash = 0;
                    }
                    None => {}
                }
                if new_track {
                    e.cover_key = key;
                    let (tx, id2) = (self.tx.clone(), id.to_string());
                    std::thread::spawn(move || {
                        for ms in [700u64, 2500] {
                            std::thread::sleep(std::time::Duration::from_millis(ms));
                            if tx.send(Cmd::Props(id2.clone())).is_err() {
                                return;
                            }
                        }
                    });
                }
            }

            // Lautstärke aus dem Windows-Mixer, höchstens einmal pro Sekunde (oder nach einer Änderung).
            let old_vol = e.state.as_ref().map(|s| (s.volume, s.muted)).unwrap_or((None, false));
            let (volume, muted) = if e.vol_read.map(|t| t.elapsed().as_millis() < 1000).unwrap_or(false) {
                old_vol
            } else {
                e.vol_read = Some(Instant::now());
                read_volume(&audio_keys(id))
            };

            let playing = info.PlaybackStatus()? == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing;
            if playing && !e.state.as_ref().map(|s| s.playing).unwrap_or(false) {
                e.started_at = Some(Instant::now());
            }
            if playing {
                e.last_playing = Some(Instant::now());
            }
            let start = tl.StartTime()?.Duration;
            let duration = tl.EndTime()?.Duration - start;
            e.state = Some(MediaState {
                title: if title.trim().is_empty() { crate::t("Unbekannter Titel", "Unknown title").into() } else { title },
                artist,
                cover: e.cover.clone(),
                playing,
                can_prev: c.IsPreviousEnabled()?,
                can_next: c.IsNextEnabled()?,
                can_play_pause: c.IsPlayPauseToggleEnabled()? || c.IsPlayEnabled()? || c.IsPauseEnabled()?,
                can_seek: c.IsPlaybackPositionEnabled()? && duration > 0,
                position: tl.Position()?.Duration - start,
                duration,
                position_at: tl.LastUpdatedTime()?.UniversalTime,
                volume,
                muted,
            });
            Ok(())
        })();
        if res.is_err() {
            e.state = None; // Quelle verschwand während der Abfrage
        }
    }

    // Auswahlregel: die gewählte Quelle bleibt, solange es sie gibt. Ist sie pausiert und woanders
    // startet etwas NEU, springt der Player dorthin (wie bei Zen). Fehlt sie, nimm die zuletzt laufende.
    fn pick(&mut self) {
        let valid: Vec<&String> = self.entries.iter().filter(|(_, e)| e.state.is_some()).map(|(k, _)| k).collect();
        if valid.is_empty() {
            return self.choose(self.entries.keys().next().cloned());
        }
        let sel_valid = self.selected.as_ref().map(|s| valid.contains(&s)).unwrap_or(false);
        if !sel_valid {
            let best = valid.iter().max_by_key(|k| {
                let e = &self.entries[**k];
                (e.state.as_ref().unwrap().playing, e.last_playing)
            });
            let id = best.map(|k| (*k).clone());
            return self.choose(id);
        }
        let sel = self.selected.clone().unwrap();
        if self.entries[&sel].state.as_ref().unwrap().playing {
            return;
        }
        let since = self.selected_at;
        let started = self.entries.iter()
            .filter(|(_, e)| e.state.as_ref().map(|s| s.playing).unwrap_or(false) && e.started_at.map(|t| t > since).unwrap_or(false))
            .max_by_key(|(_, e)| e.started_at)
            .map(|(k, _)| k.clone());
        if started.is_some() {
            self.choose(started);
        }
    }

    fn choose(&mut self, id: Option<String>) {
        if id != self.selected {
            self.selected = id;
            self.selected_at = Instant::now();
        }
    }

    fn set_volume(&mut self, id: &str, v: Option<f32>, toggle_mute: bool) {
        let vols = audio_sessions(&audio_keys(id));
        if vols.is_empty() {
            return;
        }
        unsafe {
            let muted = vols[0].GetMute().map(|b| b.as_bool()).unwrap_or(false);
            for s in &vols {
                if let Some(v) = v {
                    let _ = s.SetMasterVolume(v.clamp(0.0, 1.0), std::ptr::null());
                    // Lauter stellen hebt Stummschalten auf (wie in Windows).
                    if muted && v > 0.0 {
                        let _ = s.SetMute(false, std::ptr::null());
                    }
                }
                if toggle_mute {
                    let _ = s.SetMute(!muted, std::ptr::null());
                }
            }
        }
        if let Some(e) = self.entries.get_mut(id) {
            e.vol_read = None;
        }
    }

    fn current(&self) -> Option<&Session> {
        self.selected.as_ref().and_then(|id| self.entries.get(id)).map(|e| &e.session)
    }

    fn control(&self, c: Cmd) {
        let Some(s) = self.current() else { return };
        let _ = match c {
            Cmd::Toggle => s.TryTogglePlayPauseAsync().and_then(|o| o.get()),
            Cmd::Next => s.TrySkipNextAsync().and_then(|o| o.get()),
            Cmd::Prev => s.TrySkipPreviousAsync().and_then(|o| o.get()),
            Cmd::Seek(pos) => s
                .GetTimelineProperties()
                .and_then(|tl| tl.StartTime())
                .and_then(|st| s.TryChangePlaybackPositionAsync(st.Duration + pos))
                .and_then(|o| o.get()),
            _ => Ok(false),
        };
    }

    fn publish(&self) {
        let mut ids: Vec<&String> = self.entries.keys().collect();
        ids.sort_by_key(|k| k.to_lowercase());
        let sources = ids.iter()
            .filter_map(|k| {
                let e = &self.entries[*k];
                e.state.as_ref().map(|s| SourceInfo {
                    id: (*k).clone(),
                    name: friendly_name(k),
                    title: s.title.clone(),
                    cover: s.cover.clone(),
                    playing: s.playing,
                    selected: self.selected.as_deref() == Some(k.as_str()),
                })
            })
            .collect();
        let state = self.selected.as_ref().and_then(|id| self.entries.get(id)).and_then(|e| e.state.clone());
        let mut all: Vec<String> = self.all_sessions().into_iter().map(|(id, _)| id).collect();
        all.dedup();
        if let Ok(mut snap) = self.shared.lock() {
            *snap = Snapshot { state, sources, all_ids: all };
        }
        unsafe {
            let _ = PostMessageW(win::hwnd(self.notify), self.msg, WPARAM(0), LPARAM(0));
        }
    }
}

/// Cover klein dekodieren: kürzere Seite 96 px. Ein volles YouTube-Vorschaubild wären sonst ~3,6 MB.
fn load_cover(props: &GlobalSystemMediaTransportControlsSessionMediaProperties) -> Option<Arc<Cover>> {
    let r = props.Thumbnail().ok()?;
    let stream = r.OpenReadAsync().ok()?.get().ok()?;
    unsafe {
        let unk: IUnknown = stream.cast().ok()?;
        let istream: IStream = CreateStreamOverRandomAccessStream(&unk).ok()?;
        let wic: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
        let dec = wic.CreateDecoderFromStream(&istream, std::ptr::null(), WICDecodeMetadataCacheOnDemand).ok()?;
        let frame = dec.GetFrame(0).ok()?;
        let (mut w, mut h) = (0u32, 0u32);
        frame.GetSize(&mut w, &mut h).ok()?;
        if w == 0 || h == 0 {
            return None;
        }
        let k = 96.0 / (w.min(h) as f64);
        let (tw, th) = (((w as f64 * k).round() as u32).max(1), ((h as f64 * k).round() as u32).max(1));
        let scaler = wic.CreateBitmapScaler().ok()?;
        scaler.Initialize(&frame, tw, th, WICBitmapInterpolationModeFant).ok()?;
        let conv = wic.CreateFormatConverter().ok()?;
        conv.Initialize(&scaler, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom).ok()?;
        let mut px = vec![0u8; (tw * th * 4) as usize];
        conv.CopyPixels(std::ptr::null(), tw * 4, &mut px).ok()?;
        Some(Arc::new(Cover { w: tw, h: th, px }))
    }
}

/// Lesbarer Name aus der App-ID, z. B. "SpotifyAB.SpotifyMusic_…!Spotify" -> "Spotify".
pub fn friendly_name(id: &str) -> String {
    let l = id.to_lowercase();
    for (k, n) in [("helium", "Helium"), ("spotify", "Spotify"), ("chrome", "Chrome"), ("firefox", "Firefox"),
                   ("zen", "Zen"), ("vlc", "VLC"), ("msedge", "Edge"), ("vivaldi", "Vivaldi"), ("discord", "Discord")] {
        if l.contains(k) {
            return n.into();
        }
    }
    let mut n = id.rsplit('!').next().unwrap_or(id).to_string();
    n = n.rsplit('\\').next().unwrap_or(&n).to_string();
    if let Some(stripped) = n.strip_suffix(".exe") {
        n = stripped.to_string();
    }
    if let Some(last) = n.rsplit('.').next() {
        n = last.to_string();
    }
    let mut c = n.chars();
    match c.next() {
        Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
        None => id.to_string(),
    }
}

fn props_handler<A>(tx: Sender<Cmd>, id: String) -> impl Fn(&Option<Session>, &Option<A>) -> Result<()> + Send + 'static {
    move |_, _| {
        let _ = tx.send(Cmd::Props(id.clone()));
        Ok(())
    }
}

fn hash_px(px: &[u8]) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    px.hash(&mut h);
    h.finish()
}

// ------------------------------------------------------------------ Lautstärke (Windows-Mixer)

/// Woran die Audio-Sitzungen der Quelle erkannt werden: Teilstücke des Programmnamens.
fn audio_keys(id: &str) -> Vec<String> {
    let mut keys = vec![friendly_name(id).to_lowercase()];
    let l = id.to_lowercase();
    let file = l.rsplit(['\\', '/']).next().unwrap_or(&l);
    if let Some(stem) = file.strip_suffix(".exe") {
        keys.push(stem.to_string());
    }
    keys.push(l.clone()); // Paket-Apps: die App-ID steht direkt in der Sitzungskennung
    keys.retain(|k| k.len() >= 3);
    keys.dedup();
    keys
}

/// Alle Audio-Sitzungen (auf allen aktiven Ausgabegeräten), deren Programm zu `keys` passt.
fn audio_sessions(keys: &[String]) -> Vec<ISimpleAudioVolume> {
    use windows::Win32::Media::Audio::*;
    let mut out = Vec::new();
    if keys.is_empty() {
        return out;
    }
    let mut seen: Vec<String> = Vec::new();
    unsafe {
        let Ok(en) = CoCreateInstance::<_, IMMDeviceEnumerator>(&MMDeviceEnumerator, None, CLSCTX_INPROC_SERVER) else { return out };
        let Ok(devs) = en.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE) else { return out };
        let n = devs.GetCount().unwrap_or(0);
        for i in 0..n {
            let Ok(dev) = devs.Item(i) else { continue };
            let Ok(mgr) = dev.Activate::<IAudioSessionManager2>(CLSCTX_INPROC_SERVER, None) else { continue };
            let Ok(list) = mgr.GetSessionEnumerator() else { continue };
            let m = list.GetCount().unwrap_or(0);
            for j in 0..m {
                let Ok(ctl) = list.GetSession(j) else { continue };
                let Ok(ctl2) = ctl.cast::<IAudioSessionControl2>() else { continue };
                if ctl2.IsSystemSoundsSession() == windows::Win32::Foundation::S_OK {
                    continue;
                }
                // Programm der Sitzung: über die Prozess-ID und, falls die fehlt (Chromium teilt eine
                // Sitzung oft über mehrere Prozesse), über die Sitzungskennung, die den exe-Pfad enthält.
                let mut hay = String::new();
                if let Ok(pid) = ctl2.GetProcessId() {
                    if pid != 0 {
                        hay.push_str(&win::process_path(pid).unwrap_or_default());
                    }
                }
                for id in [ctl2.GetSessionInstanceIdentifier(), ctl2.GetSessionIdentifier()].into_iter().flatten() {
                    hay.push('|');
                    hay.push_str(&id.to_string().unwrap_or_default());
                    windows::Win32::System::Com::CoTaskMemFree(Some(id.0 as *const _));
                }
                if let Ok(n) = ctl.GetDisplayName() {
                    hay.push('|');
                    hay.push_str(&n.to_string().unwrap_or_default());
                    windows::Win32::System::Com::CoTaskMemFree(Some(n.0 as *const _));
                }
                let hay = hay.to_lowercase();
                seen.push(hay.clone());
                if keys.iter().any(|k| hay.contains(k.as_str())) {
                    if let Ok(v) = ctl.cast::<ISimpleAudioVolume>() {
                        out.push(v);
                    }
                }
            }
        }
    }
    if out.is_empty() {
        log_no_match(keys, &seen);
    }
    out
}

/// Einmal pro Quelle aufschreiben, welche Mixer-Sitzungen es gab, wenn keine passte
/// (%APPDATA%\Zenium\audio.log), damit sich die Zuordnung nachbessern lässt.
fn log_no_match(keys: &[String], seen: &[String]) {
    use std::sync::OnceLock;
    static LOGGED: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();
    let k = keys.join(",");
    let set = LOGGED.get_or_init(|| Mutex::new(HashSet::new()));
    if let Ok(mut s) = set.lock() {
        if !s.insert(k.clone()) {
            return;
        }
    }
    let mut text = format!("No mixer session for source [{k}]. Sessions found:\n");
    for h in seen {
        text.push_str("  ");
        text.push_str(h);
        text.push('\n');
    }
    let path = crate::settings::Settings::dir().join("audio.log");
    use std::io::Write;
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
        let _ = f.write_all(text.as_bytes());
    }
}

fn read_volume(keys: &[String]) -> (Option<f32>, bool) {
    let vols = audio_sessions(keys);
    let Some(v) = vols.first() else { return (None, false) };
    unsafe {
        let level = vols.iter().filter_map(|s| s.GetMasterVolume().ok()).fold(0.0f32, f32::max);
        let muted = v.GetMute().map(|b| b.as_bool()).unwrap_or(false);
        (Some(level), muted)
    }
}

fn refresh_handler<A>(tx: Sender<Cmd>, id: String) -> impl Fn(&Option<Session>, &Option<A>) -> Result<()> + Send + 'static {
    move |_, _| {
        let _ = tx.send(Cmd::Refresh(id.clone()));
        Ok(())
    }
}
