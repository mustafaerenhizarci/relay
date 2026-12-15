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
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AppActionKind {
    Activate,
    Fullscreen,
    Close,
    ForceQuit,
}

/// Icon edge length in pixels for [`Platform::app_icon`].
pub const ICON_SIZE: u32 = 96;

pub trait Platform: Send + Sync {
    /// Relative pointer movement in pixels.
    fn move_pointer(&self, dx: f64, dy: f64);
    fn button(&self, button: Button, action: ButtonAction);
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
