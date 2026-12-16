//! Start Relay when the user logs in (macOS LaunchAgent, Windows Run key).
//!
//! Installed builds turn it on the first time they run; the window's
//! switch changes it afterwards.

use auto_launch::{AutoLaunch, AutoLaunchBuilder, MacOSLaunchMode, WindowsEnableMode};

/// Passed by the login item: start quietly in the tray.
pub const BACKGROUND_ARG: &str = "--background";

fn launcher() -> Option<AutoLaunch> {
    if !crate::update::installable() {
        return None;
    }
    let exe = std::env::current_exe().ok()?;
    AutoLaunchBuilder::new()
        .set_app_name(if cfg!(target_os = "macos") {
            "dev.relay.agent"
        } else {
            "Relay"
        })
        .set_app_path(&exe.to_string_lossy())
        .set_args(&[BACKGROUND_ARG])
        .set_macos_launch_mode(MacOSLaunchMode::LaunchAgent)
        .set_windows_enable_mode(WindowsEnableMode::CurrentUser)
        .build()
        .ok()
}

/// None for development builds (the switch is hidden then).
pub fn enabled() -> Option<bool> {
    launcher()?.is_enabled().ok()
}

pub fn set(enabled: bool) {
    let Some(l) = launcher() else { return };
    let result = if enabled { l.enable() } else { l.disable() };
    if let Err(e) = result {
        tracing::warn!("changing start at login: {e}");
    }
}

/// Turns start-at-login on once, the first time an installed build runs.
pub fn init() {
    let marker = relay_core::config_dir().join("autostart-configured");
    if marker.exists() || launcher().is_none() {
        return;
    }
    set(true);
    let _ = std::fs::write(marker, "1");
}
