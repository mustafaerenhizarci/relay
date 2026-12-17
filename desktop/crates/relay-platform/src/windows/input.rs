//! Input injection with `SendInput`.

use super::keys;
use crate::{Button, ButtonAction, KeyTarget, Modifiers};
use parking_lot::Mutex;
use std::mem::size_of;
use std::time::{Duration, Instant};
use windows::Win32::UI::Input::KeyboardAndMouse::*;

/// Wheel units per pixel of finger movement (120 = one notch ≈ 40 px).
const WHEEL_PER_PIXEL: f64 = 3.0;

#[derive(Default)]
struct Acc {
    x: f64,
    y: f64,
    wheel_x: f64,
    wheel_y: f64,
    /// Buttons held down (left, right, middle), to release on disconnect.
    held: [bool; 3],
    last_down: Option<Instant>,
}

pub struct Input {
    acc: Mutex<Acc>,
}

fn mouse(dx: i32, dy: i32, data: i32, flags: MOUSE_EVENT_FLAGS) -> INPUT {
    INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dx,
                dy,
                mouseData: data as u32,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}

fn key_input(vk: VIRTUAL_KEY, scan: u16, flags: KEYBD_EVENT_FLAGS) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                wScan: scan,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}

fn send(inputs: &[INPUT]) {
    if inputs.is_empty() {
        return;
    }
    let sent = unsafe { SendInput(inputs, size_of::<INPUT>() as i32) };
    if sent as usize != inputs.len() {
        tracing::debug!("SendInput sent {sent}/{} events", inputs.len());
    }
}

fn vk_event(vk: VIRTUAL_KEY, up: bool) -> INPUT {
    let mut flags = KEYBD_EVENT_FLAGS(0);
    if keys::is_extended(vk) {
        flags |= KEYEVENTF_EXTENDEDKEY;
    }
    if up {
        flags |= KEYEVENTF_KEYUP;
    }
    key_input(vk, 0, flags)
}

impl Input {
    pub fn new() -> Self {
        Self {
            acc: Mutex::new(Acc::default()),
        }
    }

    pub fn move_pointer(&self, dx: f64, dy: f64) {
        let (ix, iy) = {
            let mut a = self.acc.lock();
            a.x += dx;
            a.y += dy;
            let (ix, iy) = (a.x.trunc(), a.y.trunc());
            a.x -= ix;
            a.y -= iy;
            (ix as i32, iy as i32)
        };
        if ix != 0 || iy != 0 {
            send(&[mouse(ix, iy, 0, MOUSEEVENTF_MOVE)]);
        }
    }

    /// Absolute move to virtual-desktop pixel coordinates.
    pub fn move_to(&self, x: f64, y: f64) {
        use windows::Win32::UI::WindowsAndMessaging::{
            GetSystemMetrics, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN,
            SM_YVIRTUALSCREEN,
        };
        let (vx, vy, vw, vh) = unsafe {
            (
                GetSystemMetrics(SM_XVIRTUALSCREEN),
                GetSystemMetrics(SM_YVIRTUALSCREEN),
                GetSystemMetrics(SM_CXVIRTUALSCREEN).max(2),
                GetSystemMetrics(SM_CYVIRTUALSCREEN).max(2),
            )
        };
        // SendInput's absolute coordinates span 0..=65535 across the desktop.
        let nx = ((x - f64::from(vx)) * 65535.0 / f64::from(vw - 1)).round() as i32;
        let ny = ((y - f64::from(vy)) * 65535.0 / f64::from(vh - 1)).round() as i32;
        send(&[mouse(
            nx.clamp(0, 65535),
            ny.clamp(0, 65535),
            0,
            MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK,
        )]);
    }

    pub fn button(&self, button: Button, action: ButtonAction) {
        let (down, up) = match button {
            Button::Left => (MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP),
            Button::Right => (MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP),
            Button::Middle => (MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP),
        };
        let d = mouse(0, 0, 0, down);
        let u = mouse(0, 0, 0, up);
        let i = button as usize;
        if action == ButtonAction::DragDown {
            // Windows turns a second press within the double-click time into
            // a double click (a title bar would maximize instead of moving),
            // so a drag that follows a tap waits that time out.
            let since = self.acc.lock().last_down.map(|t| t.elapsed());
            let limit = Duration::from_millis(u64::from(unsafe { GetDoubleClickTime() }).min(900));
            if let Some(since) = since.filter(|s| *s < limit) {
                std::thread::sleep(limit - since + Duration::from_millis(15));
            }
        }
        {
            let mut a = self.acc.lock();
            match action {
                ButtonAction::Down | ButtonAction::DragDown => a.held[i] = true,
                ButtonAction::Up => a.held[i] = false,
                _ => {}
            }
            if action != ButtonAction::Up {
                a.last_down = Some(Instant::now());
            }
        }
        match action {
            ButtonAction::Down | ButtonAction::DragDown => send(&[d]),
            ButtonAction::Up => send(&[u]),
            ButtonAction::Click => send(&[d, u]),
            ButtonAction::DoubleClick => send(&[d, u, d, u]),
        }
    }

    pub fn release_buttons(&self) {
        let held = std::mem::take(&mut self.acc.lock().held);
        let ups = [
            MOUSEEVENTF_LEFTUP,
            MOUSEEVENTF_RIGHTUP,
            MOUSEEVENTF_MIDDLEUP,
        ];
        for (i, up) in ups.into_iter().enumerate() {
            if held[i] {
                send(&[mouse(0, 0, 0, up)]);
            }
        }
    }

    pub fn scroll(&self, dx: f64, dy: f64) {
        let (wx, wy) = {
            let mut a = self.acc.lock();
            a.wheel_x += -dx * WHEEL_PER_PIXEL;
            a.wheel_y += dy * WHEEL_PER_PIXEL;
            let (wx, wy) = (a.wheel_x.trunc(), a.wheel_y.trunc());
            a.wheel_x -= wx;
            a.wheel_y -= wy;
            (wx as i32, wy as i32)
        };
        let mut events = Vec::with_capacity(2);
        if wy != 0 {
            events.push(mouse(0, 0, wy, MOUSEEVENTF_WHEEL));
        }
        if wx != 0 {
            events.push(mouse(0, 0, wx, MOUSEEVENTF_HWHEEL));
        }
        send(&events);
    }

    pub fn type_text(&self, text: &str) {
        let mut events = Vec::new();
        for unit in text.encode_utf16() {
            if unit == u16::from(b'\n') {
                events.push(vk_event(VK_RETURN, false));
                events.push(vk_event(VK_RETURN, true));
                continue;
            }
            events.push(key_input(VIRTUAL_KEY(0), unit, KEYEVENTF_UNICODE));
            events.push(key_input(
                VIRTUAL_KEY(0),
                unit,
                KEYEVENTF_UNICODE | KEYEVENTF_KEYUP,
            ));
        }
        send(&events);
    }

    pub fn key(&self, key: KeyTarget, mods: Modifiers) {
        let vk = match key {
            KeyTarget::Named(k) => keys::named(k),
            KeyTarget::Char(c) => match keys::for_char(c) {
                Some(vk) => vk,
                None => {
                    if mods.0 == 0 {
                        self.type_text(&c.to_string());
                    }
                    return;
                }
            },
        };
        let mut mod_keys = Vec::new();
        if mods.has(Modifiers::CTRL) {
            mod_keys.push(VK_CONTROL);
        }
        if mods.has(Modifiers::SHIFT) {
            mod_keys.push(VK_SHIFT);
        }
        if mods.has(Modifiers::ALT) {
            mod_keys.push(VK_MENU);
        }
        if mods.has(Modifiers::META) {
            mod_keys.push(VK_LWIN);
        }
        let mut events: Vec<INPUT> = mod_keys.iter().map(|&m| vk_event(m, false)).collect();
        events.push(vk_event(vk, false));
        events.push(vk_event(vk, true));
        events.extend(mod_keys.iter().rev().map(|&m| vk_event(m, true)));
        send(&events);
    }
}
