//! Tray / menu bar icon and menu.

use anyhow::Result;
use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, TrayIcon, TrayIconBuilder};

pub enum TrayAction {
    ShowWindow,
    Quit,
}

pub struct Tray {
    _icon: TrayIcon,
    status: MenuItem,
}

impl Tray {
    /// Must be called on the main thread once the event loop is running.
    pub fn new(on_action: impl Fn(TrayAction) + Send + Sync + 'static) -> Result<Self> {
        let status = MenuItem::new("Waiting for your phone", false, None);
        let show = MenuItem::new("Pair new phone / Settings…", true, None);
        let quit = MenuItem::new("Quit Relay", true, None);
        let menu = Menu::new();
        menu.append(&status)?;
        menu.append(&PredefinedMenuItem::separator())?;
        menu.append(&show)?;
        menu.append(&quit)?;

        let (show_id, quit_id) = (show.id().clone(), quit.id().clone());
        MenuEvent::set_event_handler(Some(std::sync::Arc::new(move |e: MenuEvent| {
            if e.id == show_id {
                on_action(TrayAction::ShowWindow);
            } else if e.id == quit_id {
                on_action(TrayAction::Quit);
            }
        })));

        let builder = TrayIconBuilder::new();
        // macOS tints template images for light/dark menu bars.
        #[cfg(target_os = "macos")]
        let builder = builder.with_icon_templated(icon()?);
        #[cfg(not(target_os = "macos"))]
        let builder = builder.with_icon(icon()?);
        let icon = builder
            .with_tooltip("Relay")
            .with_menu(Box::new(menu))
            .build()?;
        Ok(Self {
            _icon: icon,
            status,
        })
    }

    pub fn set_status(&self, text: &str) {
        self.status.set_text(text);
    }
}

/// Draws the tray glyph: a ring with a centre dot ("signal"), 44×44 RGBA.
/// macOS: black + alpha, tinted by the system as a template image.
/// Windows: white glyph on an indigo disc, readable on light and dark taskbars.
fn icon() -> Result<Icon> {
    const N: u32 = 44;
    let c = (N as f32 - 1.0) / 2.0;
    let mut rgba = Vec::with_capacity((N * N * 4) as usize);
    for y in 0..N {
        for x in 0..N {
            let d = ((x as f32 - c).powi(2) + (y as f32 - c).powi(2)).sqrt();
            let glyph = coverage(d, 12.0, 16.5).max(coverage(d, -1.0, 6.0));
            let px = if cfg!(target_os = "macos") {
                let a = coverage(d, 14.0, 19.0).max(coverage(d, -1.0, 6.5));
                [0, 0, 0, (a * 255.0) as u8]
            } else {
                let disc = coverage(d, -1.0, 21.5);
                let mix = |bg: f32| (bg + (255.0 - bg) * glyph) as u8;
                [mix(91.0), mix(91.0), mix(240.0), (disc * 255.0) as u8]
            };
            rgba.extend_from_slice(&px);
        }
    }
    Ok(Icon::from_rgba(rgba, N, N)?)
}

fn coverage(d: f32, inner: f32, outer: f32) -> f32 {
    let a = (d - inner + 0.5).clamp(0.0, 1.0);
    let b = (outer - d + 0.5).clamp(0.0, 1.0);
    a.min(b)
}
