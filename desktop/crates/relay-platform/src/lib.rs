//! OS integration: input injection and volume control.

use std::sync::Arc;

#[cfg(target_os = "macos")]
mod macos;
#[cfg(windows)]
mod windows;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    Left,
    Right,
    Middle,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ButtonAction {
    Click,
    Down,
    Up,
    DoubleClick,
    /// A press that starts a drag: never counted as part of a double click
    /// (a double click on a title bar would zoom the window instead).
    DragDown,
}

/// Mirrors `relay.v1.Key`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Enter,
    Backspace,
    Tab,
    Escape,
    Space,
    Delete,
    Left,
    Right,
    Up,
    Down,
    Home,
    End,
    PageUp,
    PageDown,
    /// F1..=F12
    F(u8),
}

/// Bitmask: SHIFT=1, CTRL=2, ALT=4, META=8 (Cmd / Win).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Modifiers(pub u32);

impl Modifiers {
    pub const SHIFT: u32 = 1;
    pub const CTRL: u32 = 2;
    pub const ALT: u32 = 4;
    pub const META: u32 = 8;

    pub fn has(self, m: u32) -> bool {
        self.0 & m != 0
    }
}

/// A key to press: a named key or a character (used with modifiers, e.g. Cmd+C).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyTarget {
    Named(Key),
    Char(char),
}

/// A running app (macOS) or top-level window (Windows).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppInfo {
    /// Opaque id, stable while the app / window lives.
    pub id: String,
    pub name: String,
    pub title: String,
    pub active: bool,
    /// Display showing the app's main window; empty if unknown.
    pub display_id: String,
}

/// A connected screen in global desktop coordinates.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DisplayInfo {
    pub id: String,
    pub name: String,
    pub primary: bool,
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl DisplayInfo {
    pub fn contains(&self, x: f64, y: f64) -> bool {
        x >= f64::from(self.x)
            && y >= f64::from(self.y)
            && x < f64::from(self.x + self.width)
            && y < f64::from(self.y + self.height)
    }
}

/// The display containing the centre of a rect, else the nearest one.
pub fn display_for_rect(
    displays: &[DisplayInfo],
    x: f64,
    y: f64,
    w: f64,
    h: f64,
) -> Option<&DisplayInfo> {
    let (cx, cy) = (x + w / 2.0, y + h / 2.0);
    displays.iter().find(|d| d.contains(cx, cy)).or_else(|| {
        displays.iter().min_by(|a, b| {
            let dist = |d: &DisplayInfo| {
                let dx = (f64::from(d.x) + f64::from(d.width) / 2.0) - cx;
                let dy = (f64::from(d.y) + f64::from(d.height) / 2.0) - cy;
                dx * dx + dy * dy
            };
            dist(a).total_cmp(&dist(b))
        })
    })
}

/// Where a window of size `w`×`h` at `x`,`y` on `from` lands on `to`: same
/// relative position, shrunk to fit.
pub fn place_on(
    from: &DisplayInfo,
    to: &DisplayInfo,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
) -> (f64, f64, f64, f64) {
    let w2 = w.min(f64::from(to.width));
    let h2 = h.min(f64::from(to.height));
    let rel = |pos: f64, origin: i32, span: i32, size: f64| {
        let room = f64::from(span) - size;
        if room <= 0.0 {
            0.0
        } else {
            ((pos - f64::from(origin)) / room).clamp(0.0, 1.0)
        }
    };
    let rx = rel(x, from.x, from.width, w);
    let ry = rel(y, from.y, from.height, h);
    let x2 = f64::from(to.x) + rx * (f64::from(to.width) - w2);
    let y2 = f64::from(to.y) + ry * (f64::from(to.height) - h2);
    (x2, y2, w2, h2)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AppActionKind {
    Activate,
    Fullscreen,
    Close,
    ForceQuit,
    MoveToDisplay(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MediaAction {
    PlayPause,
    Next,
    Previous,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PowerAction {
    Sleep,
    Lock,
    DisplayOff,
    Restart,
    ShutDown,
    SignOut,
}

/// An app that can be started (installed, not necessarily running).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InstalledApp {
    /// Opaque id (a path); only ids from [`Platform::installed_apps`] launch.
    pub id: String,
    pub name: String,
}

/// One captured screen image, BGRA, tightly packed (width * 4 bytes a row).
pub struct Frame {
    pub width: u32,
    pub height: u32,
    pub bgra: Vec<u8>,
}

/// A running screen capture; dropping it stops the capture.
pub trait Capture {
    /// The next new frame, waiting up to `timeout`; None if the screen
    /// didn't change.
    fn next_frame(&mut self, timeout: std::time::Duration) -> Option<Frame>;
}

/// What the computer is playing.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct NowPlaying {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub app_name: String,
    pub playing: bool,
    pub duration_secs: f32,
    pub elapsed_secs: f32,
    /// Changes when the artwork does; empty without artwork.
    pub artwork_id: String,
    /// JPEG or PNG.
    pub artwork: Option<std::sync::Arc<Vec<u8>>>,
}

/// One app in the volume mixer.
#[derive(Clone, Debug, PartialEq)]
pub struct AppVolume {
    pub id: String,
    pub name: String,
    pub level: f32,
    pub muted: bool,
    pub playing: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct MixerState {
    pub supported: bool,
    /// Why per-app volume doesn't work, or the last error.
    pub message: String,
    pub apps: Vec<AppVolume>,
}

/// Icon edge length in pixels for [`Platform::app_icon`].
pub const ICON_SIZE: u32 = 96;

pub trait Platform: Send + Sync {
    /// Relative pointer movement in pixels.
    fn move_pointer(&self, dx: f64, dy: f64);
    fn button(&self, button: Button, action: ButtonAction);
    /// Releases any button still held (the phone went away mid-drag).
    fn release_buttons(&self);
    /// Scroll in pixels; positive `dy` moves the view up (content down), positive
    /// `dx` moves the view left (content right).
    fn scroll(&self, dx: f64, dy: f64);
    /// Types arbitrary Unicode text, independent of the keyboard layout.
    fn type_text(&self, text: &str);
    fn key(&self, key: KeyTarget, mods: Modifiers);
    /// Current output volume (0..=1) and mute state.
    fn volume(&self) -> (f32, bool);
    fn set_volume(&self, level: f32);
    fn set_muted(&self, muted: bool);
    /// Whether the OS lets us inject input (macOS Accessibility).
    fn has_input_permission(&self) -> bool;
    /// Asks the OS for input permission / opens the right settings pane.
    fn request_input_permission(&self);
    /// Apps the user can switch to, frontmost first.
    fn list_apps(&self) -> Vec<AppInfo>;
    /// The app's icon as a PNG of [`ICON_SIZE`]².
    fn app_icon(&self, id: &str) -> Option<Vec<u8>>;
    fn app_action(&self, id: &str, action: AppActionKind) -> Result<(), String>;
    /// Connected displays, primary first.
    fn displays(&self) -> Vec<DisplayInfo>;
    fn media(&self, action: MediaAction);
    fn power(&self, action: PowerAction) -> Result<(), String>;
    /// Apps the user can start, by name.
    fn installed_apps(&self) -> Vec<InstalledApp>;
    fn installed_icon(&self, id: &str) -> Option<Vec<u8>>;
    fn launch(&self, id: &str) -> Result<(), String>;
    /// Screens with their full bounds in global pointer coordinates.
    fn screens(&self) -> Vec<DisplayInfo>;
    /// Whether screen capture is allowed (macOS Screen Recording).
    fn has_screen_permission(&self) -> bool;
    fn request_screen_permission(&self);
    /// Captures a screen scaled to at most `max_width`, at most `fps` a second.
    fn start_capture(
        &self,
        display_id: &str,
        max_width: u32,
        fps: u32,
    ) -> Result<Box<dyn Capture>, String>;
    /// Moves the pointer to global coordinates (dragging if a button is held).
    fn pointer_to(&self, x: f64, y: f64);
    /// What's playing, if anything.
    fn now_playing(&self) -> Option<NowPlaying>;
    /// Apps that play sound, with their volume.
    fn mixer(&self) -> MixerState;
    fn set_app_volume(&self, id: &str, level: f32, muted: bool) -> Result<(), String>;
    /// Icon (PNG, [`ICON_SIZE`]²) for a mixer app id.
    fn mixer_icon(&self, id: &str) -> Option<Vec<u8>>;
}

pub fn platform() -> Arc<dyn Platform> {
    #[cfg(target_os = "macos")]
    {
        Arc::new(macos::MacPlatform::new())
    }
    #[cfg(windows)]
    {
        Arc::new(windows::WinPlatform::new())
    }
}
