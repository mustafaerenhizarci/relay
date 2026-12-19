//! Demo mode (`RELAY_DEMO=1`): a made-up computer for screenshots and
//! recordings. Phone input changes nothing on the real machine; apps, now
//! playing, the mixer and the screen are invented. Icons come from apps
//! that ship with macOS.

use parking_lot::Mutex;
use relay_core::proto::v1 as pb;
use relay_platform::{
    AppActionKind, AppInfo, AppVolume, Button, ButtonAction, Capture, DisplayInfo, Frame,
    InstalledApp, KeyTarget, MediaAction, MixerState, Modifiers, NowPlaying, Platform, PowerAction,
};
use std::sync::Arc;
use std::time::{Duration, Instant};

pub const HOST_NAME: &str = "Studio Mac";

pub fn enabled() -> bool {
    std::env::var_os("RELAY_DEMO").is_some_and(|v| v != "0")
}

const W: i32 = 1512;
const H: i32 = 982;

const APPS: &[(&str, &str)] = &[
    ("Music", "/System/Applications/Music.app"),
    ("Safari", "/Applications/Safari.app"),
    ("Notes", "/System/Applications/Notes.app"),
    ("Calendar", "/System/Applications/Calendar.app"),
    ("Photos", "/System/Applications/Photos.app"),
    ("Mail", "/System/Applications/Mail.app"),
    ("Maps", "/System/Applications/Maps.app"),
    ("Terminal", "/System/Applications/Utilities/Terminal.app"),
];

const INSTALLED: &[(&str, &str)] = &[
    ("App Store", "/System/Applications/App Store.app"),
    ("Books", "/System/Applications/Books.app"),
    ("Calculator", "/System/Applications/Calculator.app"),
    ("Calendar", "/System/Applications/Calendar.app"),
    ("FaceTime", "/System/Applications/FaceTime.app"),
    ("Freeform", "/System/Applications/Freeform.app"),
    ("Mail", "/System/Applications/Mail.app"),
    ("Maps", "/System/Applications/Maps.app"),
    ("Messages", "/System/Applications/Messages.app"),
    ("Music", "/System/Applications/Music.app"),
    ("Notes", "/System/Applications/Notes.app"),
    ("Photos", "/System/Applications/Photos.app"),
    ("Podcasts", "/System/Applications/Podcasts.app"),
    ("Reminders", "/System/Applications/Reminders.app"),
    ("Safari", "/Applications/Safari.app"),
    (
        "System Settings",
        "/System/Applications/System Settings.app",
    ),
    ("Terminal", "/System/Applications/Utilities/Terminal.app"),
    ("TV", "/System/Applications/TV.app"),
];

/// (title, artist, album, seconds, colors of the generated cover)
type Track = (
    &'static str,
    &'static str,
    &'static str,
    f32,
    [u8; 3],
    [u8; 3],
);
const TRACKS: &[Track] = &[
    (
        "Midnight Drive",
        "Neon Coast",
        "Afterglow",
        214.0,
        [255, 94, 98],
        [80, 40, 160],
    ),
    (
        "Paper Planes",
        "The Quiet Hours",
        "Blue Rooms",
        187.0,
        [40, 190, 220],
        [20, 60, 120],
    ),
    (
        "Northern Lights",
        "Aurora Fields",
        "Polar",
        243.0,
        [60, 220, 140],
        [30, 50, 90],
    ),
];

struct State {
    volume: f32,
    muted: bool,
    track: usize,
    playing: bool,
    /// Elapsed seconds at `since`.
    elapsed: f32,
    since: Instant,
    mixer: Vec<(String, f32, bool)>,
    active_app: usize,
    cursor: (f64, f64),
    cursor_gen: u64,
    covers: Vec<Arc<Vec<u8>>>,
}

pub struct DemoPlatform {
    real: Arc<dyn Platform>,
    state: Arc<Mutex<State>>,
}

impl DemoPlatform {
    pub fn new(real: Arc<dyn Platform>) -> Self {
        let covers = TRACKS.iter().map(|t| Arc::new(cover(t.4, t.5))).collect();
        Self {
            real,
            state: Arc::new(Mutex::new(State {
                volume: 0.56,
                muted: false,
                track: 0,
                playing: true,
                elapsed: 72.0,
                since: Instant::now(),
                mixer: vec![
                    ("demo:Music".into(), 0.8, false),
                    ("demo:Safari".into(), 0.45, false),
                    ("demo:FaceTime".into(), 1.0, false),
                ],
                active_app: 0,
                cursor: (f64::from(W) * 0.55, f64::from(H) * 0.45),
                cursor_gen: 0,
                covers,
            })),
        }
    }

    fn path_of(id: &str) -> Option<&'static str> {
        let name = id.strip_prefix("demo:")?;
        APPS.iter()
            .chain(INSTALLED)
            .find(|(n, _)| *n == name)
            .map(|(_, p)| *p)
    }

    fn move_cursor(&self, x: f64, y: f64) {
        let mut s = self.state.lock();
        s.cursor = (
            x.clamp(0.0, f64::from(W - 1)),
            y.clamp(0.0, f64::from(H - 1)),
        );
        s.cursor_gen += 1;
    }
}

impl State {
    fn elapsed_now(&self) -> f32 {
        let len = TRACKS[self.track].3;
        let e = self.elapsed
            + if self.playing {
                self.since.elapsed().as_secs_f32()
            } else {
                0.0
            };
        e % len
    }
    fn set_track(&mut self, track: usize) {
        self.track = track % TRACKS.len();
        self.elapsed = 0.0;
        self.since = Instant::now();
    }
}

fn display() -> DisplayInfo {
    DisplayInfo {
        id: "demo".into(),
        name: "Built-in Retina Display".into(),
        primary: true,
        x: 0,
        y: 0,
        width: W,
        height: H,
    }
}

impl Platform for DemoPlatform {
    fn move_pointer(&self, dx: f64, dy: f64) {
        let (x, y) = self.state.lock().cursor;
        self.move_cursor(x + dx, y + dy);
    }
    fn button(&self, _: Button, _: ButtonAction) {}
    fn release_buttons(&self) {}
    fn scroll(&self, _: f64, _: f64) {}
    fn type_text(&self, _: &str) {}
    fn key(&self, _: KeyTarget, _: Modifiers) {}
    fn volume(&self) -> (f32, bool) {
        let s = self.state.lock();
        (s.volume, s.muted)
    }
    fn set_volume(&self, level: f32) {
        let mut s = self.state.lock();
        s.volume = level;
        if level > 0.0 {
            s.muted = false;
        }
    }
    fn set_muted(&self, muted: bool) {
        self.state.lock().muted = muted;
    }
    fn has_input_permission(&self) -> bool {
        true
    }
    fn request_input_permission(&self) {}
    fn list_apps(&self) -> Vec<AppInfo> {
        let active = self.state.lock().active_app;
        let mut apps: Vec<AppInfo> = APPS
            .iter()
            .enumerate()
            .map(|(i, (name, _))| AppInfo {
                id: format!("demo:{name}"),
                name: (*name).into(),
                title: String::new(),
                active: i == active,
                display_id: "demo".into(),
            })
            .collect();
        apps.sort_by_key(|a| !a.active);
        apps
    }
    fn app_icon(&self, id: &str) -> Option<Vec<u8>> {
        self.real.installed_icon(Self::path_of(id)?)
    }
    fn app_action(&self, id: &str, action: AppActionKind) -> Result<(), String> {
        if matches!(action, AppActionKind::Activate)
            && let Some(i) = APPS
                .iter()
                .position(|(n, _)| Some(*n) == id.strip_prefix("demo:"))
        {
            self.state.lock().active_app = i;
        }
        Ok(())
    }
    fn displays(&self) -> Vec<DisplayInfo> {
        vec![display()]
    }
    fn media(&self, action: MediaAction) {
        let mut s = self.state.lock();
        match action {
            MediaAction::PlayPause => {
                s.elapsed = s.elapsed_now();
                s.since = Instant::now();
                s.playing = !s.playing;
            }
            MediaAction::Next => {
                let t = s.track + 1;
                s.set_track(t);
                s.playing = true;
            }
            MediaAction::Previous => {
                let t = s.track + TRACKS.len() - 1;
                s.set_track(t);
                s.playing = true;
            }
        }
    }
    fn power(&self, _: PowerAction) -> Result<(), String> {
        Ok(())
    }
    fn installed_apps(&self) -> Vec<InstalledApp> {
        INSTALLED
            .iter()
            .map(|(name, path)| InstalledApp {
                id: (*path).into(),
                name: (*name).into(),
            })
            .collect()
    }
    fn installed_icon(&self, id: &str) -> Option<Vec<u8>> {
        self.real.installed_icon(id)
    }
    fn launch(&self, _: &str) -> Result<(), String> {
        Ok(())
    }
    fn screens(&self) -> Vec<DisplayInfo> {
        vec![display()]
    }
    fn has_screen_permission(&self) -> bool {
        true
    }
    fn request_screen_permission(&self) {}
    fn start_capture(&self, _: &str, max_width: u32, _: u32) -> Result<Box<dyn Capture>, String> {
        let width = max_width.clamp(320, W as u32);
        let height = (u64::from(width) * H as u64 / W as u64) as u32;
        Ok(Box::new(DemoCapture {
            state: self.state.clone(),
            background: desktop(width, height),
            width,
            height,
            last_gen: u64::MAX,
        }))
    }
    fn pointer_to(&self, x: f64, y: f64) {
        self.move_cursor(x, y);
    }
    fn now_playing(&self) -> Option<NowPlaying> {
        let s = self.state.lock();
        let t = TRACKS[s.track];
        Some(NowPlaying {
            title: t.0.into(),
            artist: t.1.into(),
            album: t.2.into(),
            app_name: "Music".into(),
            playing: s.playing,
            duration_secs: t.3,
            elapsed_secs: s.elapsed_now(),
            artwork_id: format!("demo-{}", s.track),
            artwork: Some(s.covers[s.track].clone()),
        })
    }
    fn mixer(&self) -> MixerState {
        let s = self.state.lock();
        MixerState {
            supported: true,
            message: String::new(),
            apps: s
                .mixer
                .iter()
                .map(|(id, level, muted)| AppVolume {
                    id: id.clone(),
                    name: id.trim_start_matches("demo:").into(),
                    level: *level,
                    muted: *muted,
                    playing: id == "demo:Music" && s.playing || id == "demo:Safari",
                })
                .collect(),
        }
    }
    fn set_app_volume(&self, id: &str, level: f32, muted: bool) -> Result<(), String> {
        let mut s = self.state.lock();
        if let Some(e) = s.mixer.iter_mut().find(|e| e.0 == id) {
            e.1 = level;
            e.2 = muted;
        }
        Ok(())
    }
    fn mixer_icon(&self, id: &str) -> Option<Vec<u8>> {
        self.app_icon(id)
    }
}

struct DemoCapture {
    state: Arc<Mutex<State>>,
    background: Vec<u8>,
    width: u32,
    height: u32,
    last_gen: u64,
}

impl Capture for DemoCapture {
    fn next_frame(&mut self, timeout: Duration) -> Option<Frame> {
        let deadline = Instant::now() + timeout;
        loop {
            let (cursor, generation) = {
                let s = self.state.lock();
                (s.cursor, s.cursor_gen)
            };
            if generation != self.last_gen {
                self.last_gen = generation;
                let mut bgra = self.background.clone();
                let scale = f64::from(self.width) / f64::from(W);
                draw_cursor(
                    &mut bgra,
                    self.width,
                    self.height,
                    (cursor.0 * scale) as i32,
                    (cursor.1 * scale) as i32,
                    (scale * 1.6).max(0.6),
                );
                return Some(Frame {
                    width: self.width,
                    height: self.height,
                    bgra,
                });
            }
            if Instant::now() >= deadline {
                return None;
            }
            std::thread::sleep(Duration::from_millis(16));
        }
    }
}

// ---- drawing ----

fn lerp(a: u8, b: u8, t: f32) -> u8 {
    (f32::from(a) + (f32::from(b) - f32::from(a)) * t).round() as u8
}

fn put(buf: &mut [u8], w: u32, x: i32, y: i32, rgb: [u8; 3], alpha: f32) {
    if x < 0 || y < 0 || x >= w as i32 {
        return;
    }
    let i = ((y as u32 * w + x as u32) * 4) as usize;
    if i + 3 >= buf.len() {
        return;
    }
    buf[i] = lerp(buf[i], rgb[2], alpha);
    buf[i + 1] = lerp(buf[i + 1], rgb[1], alpha);
    buf[i + 2] = lerp(buf[i + 2], rgb[0], alpha);
    buf[i + 3] = 255;
}

/// Rounded rectangle in frame pixels.
#[allow(clippy::too_many_arguments)]
fn rect(
    buf: &mut [u8],
    w: u32,
    x0: f32,
    y0: f32,
    rw: f32,
    rh: f32,
    r: f32,
    rgb: [u8; 3],
    alpha: f32,
) {
    for y in y0.floor() as i32..(y0 + rh).ceil() as i32 {
        for x in x0.floor() as i32..(x0 + rw).ceil() as i32 {
            let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
            let dx = (x0 + r - px).max(px - (x0 + rw - r)).max(0.0);
            let dy = (y0 + r - py).max(py - (y0 + rh - r)).max(0.0);
            let d = (dx * dx + dy * dy).sqrt() - r;
            let cover = (0.5 - d).clamp(0.0, 1.0);
            if cover > 0.0 {
                put(buf, w, x, y, rgb, alpha * cover);
            }
        }
    }
}

/// A made-up desktop: wallpaper, menu bar, two windows and a dock.
fn desktop(w: u32, h: u32) -> Vec<u8> {
    let mut buf = vec![0u8; (w * h * 4) as usize];
    for y in 0..h {
        for x in 0..w {
            let t = (x as f32 / w as f32) * 0.55 + (y as f32 / h as f32) * 0.45;
            let wave =
                ((x as f32 / w as f32 * 6.0).sin() * 0.08 + 0.08) * (1.0 - y as f32 / h as f32);
            let top = [36, 56, 150];
            let bottom = [214, 96, 140];
            let c = [
                lerp(top[0], bottom[0], (t + wave).min(1.0)),
                lerp(top[1], bottom[1], t),
                lerp(top[2], bottom[2], t),
            ];
            put(&mut buf, w, x as i32, y as i32, c, 1.0);
        }
    }
    let s = w as f32 / W as f32;
    // Menu bar
    rect(
        &mut buf,
        w,
        0.0,
        0.0,
        w as f32,
        30.0 * s,
        0.0,
        [20, 20, 30],
        0.35,
    );
    // Windows
    for (x, y, ww, wh, dark) in [
        (120.0, 110.0, 760.0, 520.0, false),
        (640.0, 260.0, 720.0, 470.0, true),
    ] {
        let (x, y, ww, wh) = (x * s, y * s, ww * s, wh * s);
        rect(
            &mut buf,
            w,
            x + 6.0 * s,
            y + 14.0 * s,
            ww,
            wh,
            16.0 * s,
            [0, 0, 0],
            0.18,
        );
        let body = if dark { [32, 33, 40] } else { [248, 248, 250] };
        rect(&mut buf, w, x, y, ww, wh, 14.0 * s, body, 1.0);
        let bar = if dark { [44, 45, 54] } else { [232, 232, 236] };
        rect(&mut buf, w, x, y, ww, 44.0 * s, 14.0 * s, bar, 1.0);
        rect(&mut buf, w, x, y + 30.0 * s, ww, 14.0 * s, 0.0, bar, 1.0);
        for (i, c) in [[255, 95, 87], [254, 188, 46], [40, 200, 64]]
            .iter()
            .enumerate()
        {
            let cx = x + (20.0 + i as f32 * 20.0) * s;
            rect(
                &mut buf,
                w,
                cx - 6.0 * s,
                y + 16.0 * s,
                12.0 * s,
                12.0 * s,
                6.0 * s,
                *c,
                1.0,
            );
        }
        let line = if dark { [80, 82, 96] } else { [210, 212, 220] };
        for i in 0..8 {
            let lw = ww * (0.55 + 0.35 * ((i * 37 % 10) as f32 / 10.0)) - 60.0 * s;
            rect(
                &mut buf,
                w,
                x + 28.0 * s,
                y + (76.0 + i as f32 * 40.0) * s,
                lw,
                14.0 * s,
                7.0 * s,
                line,
                1.0,
            );
        }
        if dark {
            rect(
                &mut buf,
                w,
                x + 28.0 * s,
                y + 76.0 * s,
                180.0 * s,
                14.0 * s,
                7.0 * s,
                [120, 200, 255],
                1.0,
            );
        } else {
            rect(
                &mut buf,
                w,
                x + 28.0 * s,
                y + 76.0 * s,
                260.0 * s,
                22.0 * s,
                8.0 * s,
                [30, 30, 40],
                1.0,
            );
        }
    }
    // Dock
    let icons = 9.0;
    let size = 54.0 * s;
    let gap = 12.0 * s;
    let dock_w = icons * size + (icons + 1.0) * gap;
    let dx = (w as f32 - dock_w) / 2.0;
    let dy = h as f32 - size - 26.0 * s;
    rect(
        &mut buf,
        w,
        dx,
        dy - gap,
        dock_w,
        size + 2.0 * gap,
        22.0 * s,
        [255, 255, 255],
        0.28,
    );
    let colors = [
        [52, 120, 246],
        [252, 60, 68],
        [255, 204, 0],
        [88, 86, 214],
        [52, 199, 89],
        [255, 149, 0],
        [90, 200, 250],
        [175, 82, 222],
        [142, 142, 147],
    ];
    for (i, c) in colors.iter().enumerate() {
        let x = dx + gap + i as f32 * (size + gap);
        rect(&mut buf, w, x, dy, size, size, 13.0 * s, *c, 1.0);
    }
    buf
}

fn draw_cursor(buf: &mut [u8], w: u32, h: u32, x: i32, y: i32, scale: f64) {
    // Arrow: a white triangle with a dark edge.
    let size = (18.0 * scale) as i32;
    for dy in -1..=size + 1 {
        for dx in -1..=size + 1 {
            let inside = |dx: i32, dy: i32| {
                dx >= 0 && dy >= 0 && dy <= size && dx <= dy * 2 / 3 && dx + dy <= size * 5 / 4
            };
            let (px, py) = (x + dx, y + dy);
            if py < 0 || py >= h as i32 {
                continue;
            }
            if inside(dx, dy) {
                put(buf, w, px, py, [255, 255, 255], 1.0);
            } else if inside(dx - 1, dy)
                || inside(dx + 1, dy)
                || inside(dx, dy - 1)
                || inside(dx, dy + 1)
            {
                put(buf, w, px, py, [0, 0, 0], 0.9);
            }
        }
    }
}

/// A generated album cover (JPEG): a gradient with a soft sun.
fn cover(a: [u8; 3], b: [u8; 3]) -> Vec<u8> {
    const N: u16 = 360;
    let mut rgb = Vec::with_capacity(usize::from(N) * usize::from(N) * 3);
    for y in 0..N {
        for x in 0..N {
            let t = (f32::from(x) + f32::from(y)) / (2.0 * f32::from(N));
            let (cx, cy) = (f32::from(x) - 180.0, f32::from(y) - 150.0);
            let sun = (1.0 - ((cx * cx + cy * cy).sqrt() / 95.0)).clamp(0.0, 1.0);
            let horizon = if y > 230 { 0.35 } else { 0.0 };
            for i in 0..3 {
                let base = f32::from(lerp(a[i], b[i], t));
                let v = base + (255.0 - base) * sun.powf(0.6) * 0.85 - base * horizon;
                rgb.push(v.clamp(0.0, 255.0) as u8);
            }
        }
    }
    let mut out = Vec::new();
    let _ =
        jpeg_encoder::Encoder::new(&mut out, 88).encode(&rgb, N, N, jpeg_encoder::ColorType::Rgb);
    out
}

/// Replaces the real machine's figures with made-up ones.
pub fn dress_stats(stats: &mut pb::SystemStats) {
    const GB: u64 = 1 << 30;
    let t = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0.0, |d| d.as_secs_f32());
    if !stats.os_name.is_empty() || !stats.cpu_name.is_empty() {
        stats.os_name = "macOS 26.2".into();
        stats.cpu_name = "Apple M4".into();
        stats.cpu_cores = 10;
    }
    stats.cpu_percent = 22.0 + 6.0 * (t / 3.0).sin();
    stats.memory_used = 11 * GB + GB / 3;
    stats.memory_total = 24 * GB;
    stats.disk_used = 318 * GB;
    stats.disk_total = 494 * GB;
    stats.uptime_secs = 3 * 86_400 + 5 * 3600 + 12 * 60;
    stats.battery_percent = 84;
    stats.charging = false;
    let top = [
        ("Safari", 38.0, 1_450),
        ("Music", 12.5, 420),
        ("WindowServer", 9.8, 310),
        ("Photos", 6.1, 690),
        ("Notes", 2.4, 180),
    ];
    stats.top = top
        .iter()
        .enumerate()
        .map(|(i, (name, cpu, mb))| pb::ProcessUsage {
            name: (*name).into(),
            cpu_percent: (cpu + 3.0 * ((t + i as f32) / 2.0).sin()).max(0.4),
            memory_bytes: mb * (1 << 20),
        })
        .collect();
}
