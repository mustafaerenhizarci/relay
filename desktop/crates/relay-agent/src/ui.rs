//! The settings / pairing window.

use crate::app_state::Shared;
use qrcode::{Color, QrCode};
use slint::{Image, ModelRc, Rgba8Pixel, SharedPixelBuffer, SharedString, VecModel};
use std::time::{SystemTime, UNIX_EPOCH};

slint::include_modules!();

/// Re-reads the shared state into the window. Runs on the UI thread.
pub fn refresh(window: &MainWindow, state: &Shared, last_uri: &mut String) {
    let mut st = state.lock();
    let uri = st.pairing_uri();
    if uri != *last_uri {
        window.set_qr(qr_image(&uri));
        *last_uri = uri;
    }
    window.set_address(SharedString::from(format!(
        "{} · {}:{}",
        st.host_name, st.host, st.port
    )));
    window.set_connected(st.connected.is_some());
    window.set_connected_name(SharedString::from(st.connected.clone().unwrap_or_default()));
    window.set_status_text(SharedString::from(status_text(&st.connected)));
    window.set_needs_permission(!st.has_permission);
    window.set_update_status(SharedString::from(
        st.update_status.clone().unwrap_or_default(),
    ));
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let devices: Vec<Device> = st
        .pairing
        .devices()
        .iter()
        .map(|d| Device {
            id: d.token_id as i32,
            name: SharedString::from(d.name.as_str()),
            subtitle: SharedString::from(if st.connected.as_deref() == Some(d.name.as_str()) {
                "Connected now".to_string()
            } else {
                format!("Paired {}", ago(now.saturating_sub(d.paired_at)))
            }),
        })
        .collect();
    window.set_devices(ModelRc::new(VecModel::from(devices)));
}

pub fn status_text(connected: &Option<String>) -> String {
    match connected {
        Some(_) => "Connected".to_string(),
        None => "Waiting for your phone".to_string(),
    }
}

fn ago(secs: u64) -> String {
    match secs {
        0..=59 => "just now".into(),
        60..=3599 => format!("{} min ago", secs / 60),
        3600..=86_399 => format!("{} h ago", secs / 3600),
        _ => format!("{} days ago", secs / 86_400),
    }
}

/// Renders a QR code as a black-on-white image (4-module quiet zone).
fn qr_image(data: &str) -> Image {
    let Ok(code) = QrCode::new(data.as_bytes()) else {
        return Image::default();
    };
    let modules = code.width();
    let colors = code.to_colors();
    let quiet = 2;
    let scale = 6;
    let size = (modules + quiet * 2) * scale;
    let mut buf = SharedPixelBuffer::<Rgba8Pixel>::new(size as u32, size as u32);
    let pixels = buf.make_mut_slice();
    for y in 0..size {
        for x in 0..size {
            let (mx, my) = (x / scale, y / scale);
            let dark = mx >= quiet
                && my >= quiet
                && mx < modules + quiet
                && my < modules + quiet
                && colors[(my - quiet) * modules + (mx - quiet)] == Color::Dark;
            let v = if dark { 0 } else { 255 };
            pixels[y * size + x] = Rgba8Pixel {
                r: v,
                g: v,
                b: v,
                a: 255,
            };
        }
    }
    Image::from_rgba8(buf)
}
