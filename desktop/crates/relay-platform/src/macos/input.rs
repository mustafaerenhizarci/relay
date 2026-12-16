//! Input injection with Quartz events.

use super::keys;
use crate::{Button, ButtonAction, KeyTarget, Modifiers};
use core_graphics::display::CGDisplay;
use core_graphics::event::{
    CGEvent, CGEventFlags, CGEventTapLocation, CGEventType, CGMouseButton, EventField,
    ScrollEventUnit,
};
use core_graphics::event_source::{CGEventSource, CGEventSourceStateID};
use core_graphics::geometry::CGPoint;
use parking_lot::Mutex;

#[derive(Default)]
struct State {
    /// Buttons currently held down (for drag events).
    left: bool,
    right: bool,
    middle: bool,
}

pub struct Input {
    state: Mutex<State>,
}

fn source() -> Option<CGEventSource> {
    CGEventSource::new(CGEventSourceStateID::HIDSystemState).ok()
}

fn cursor() -> CGPoint {
    source()
        .and_then(|s| CGEvent::new(s).ok())
        .map(|e| e.location())
        .unwrap_or(CGPoint::new(0.0, 0.0))
}

/// Keeps the point inside the union of active displays.
fn clamp(p: CGPoint) -> CGPoint {
    let ids = CGDisplay::active_displays().unwrap_or_default();
    let mut best = p;
    let mut best_dist = f64::MAX;
    for id in ids {
        let b = CGDisplay::new(id).bounds();
        let x = p.x.clamp(b.origin.x, b.origin.x + b.size.width - 1.0);
        let y = p.y.clamp(b.origin.y, b.origin.y + b.size.height - 1.0);
        let d = (x - p.x).powi(2) + (y - p.y).powi(2);
        if d == 0.0 {
            return p;
        }
        if d < best_dist {
            best_dist = d;
            best = CGPoint::new(x, y);
        }
    }
    best
}

fn mods_to_flags(m: Modifiers) -> CGEventFlags {
    let mut f = CGEventFlags::CGEventFlagNull;
    if m.has(Modifiers::SHIFT) {
        f |= CGEventFlags::CGEventFlagShift;
    }
    if m.has(Modifiers::CTRL) {
        f |= CGEventFlags::CGEventFlagControl;
    }
    if m.has(Modifiers::ALT) {
        f |= CGEventFlags::CGEventFlagAlternate;
    }
    if m.has(Modifiers::META) {
        f |= CGEventFlags::CGEventFlagCommand;
    }
    f
}

impl Input {
    pub fn new() -> Self {
        Self {
            state: Mutex::new(State::default()),
        }
    }

    pub fn move_pointer(&self, dx: f64, dy: f64) {
        let cur = cursor();
        self.post_move(clamp(CGPoint::new(cur.x + dx, cur.y + dy)), dx, dy);
    }

    /// Absolute move in global display coordinates (points).
    pub fn move_to(&self, x: f64, y: f64) {
        let cur = cursor();
        let target = clamp(CGPoint::new(x, y));
        self.post_move(target, target.x - cur.x, target.y - cur.y);
    }

    fn post_move(&self, target: CGPoint, dx: f64, dy: f64) {
        let Some(src) = source() else { return };
        let st = self.state.lock();
        let (ty, btn) = if st.left {
            (CGEventType::LeftMouseDragged, CGMouseButton::Left)
        } else if st.right {
            (CGEventType::RightMouseDragged, CGMouseButton::Right)
        } else if st.middle {
            (CGEventType::OtherMouseDragged, CGMouseButton::Center)
        } else {
            (CGEventType::MouseMoved, CGMouseButton::Left)
        };
        drop(st);
        if let Ok(e) = CGEvent::new_mouse_event(src, ty, target, btn) {
            e.set_integer_value_field(EventField::MOUSE_EVENT_DELTA_X, dx.round() as i64);
            e.set_integer_value_field(EventField::MOUSE_EVENT_DELTA_Y, dy.round() as i64);
            e.post(CGEventTapLocation::HID);
        }
    }

    fn post_button(&self, button: Button, down: bool, click_state: i64) {
        let Some(src) = source() else { return };
        let (ty, btn) = match (button, down) {
            (Button::Left, true) => (CGEventType::LeftMouseDown, CGMouseButton::Left),
            (Button::Left, false) => (CGEventType::LeftMouseUp, CGMouseButton::Left),
            (Button::Right, true) => (CGEventType::RightMouseDown, CGMouseButton::Right),
            (Button::Right, false) => (CGEventType::RightMouseUp, CGMouseButton::Right),
            (Button::Middle, true) => (CGEventType::OtherMouseDown, CGMouseButton::Center),
            (Button::Middle, false) => (CGEventType::OtherMouseUp, CGMouseButton::Center),
        };
        {
            let mut st = self.state.lock();
            match button {
                Button::Left => st.left = down,
                Button::Right => st.right = down,
                Button::Middle => st.middle = down,
            }
        }
        if let Ok(e) = CGEvent::new_mouse_event(src, ty, cursor(), btn) {
            e.set_integer_value_field(EventField::MOUSE_EVENT_CLICK_STATE, click_state);
            e.post(CGEventTapLocation::HID);
        }
    }

    pub fn button(&self, button: Button, action: ButtonAction) {
        match action {
            ButtonAction::Down => self.post_button(button, true, 1),
            ButtonAction::Up => self.post_button(button, false, 1),
            ButtonAction::Click => {
                self.post_button(button, true, 1);
                self.post_button(button, false, 1);
            }
            ButtonAction::DoubleClick => {
                self.post_button(button, true, 1);
                self.post_button(button, false, 1);
                self.post_button(button, true, 2);
                self.post_button(button, false, 2);
            }
        }
    }

    pub fn scroll(&self, dx: f64, dy: f64) {
        let Some(src) = source() else { return };
        if let Ok(e) = CGEvent::new_scroll_event(
            src,
            ScrollEventUnit::PIXEL,
            2,
            dy.round() as i32,
            dx.round() as i32,
            0,
        ) {
            e.post(CGEventTapLocation::HID);
        }
    }

    pub fn type_text(&self, text: &str) {
        let units: Vec<u16> = text.encode_utf16().collect();
        for chunk in units.chunks(20) {
            for down in [true, false] {
                let Some(src) = source() else { return };
                if let Ok(e) = CGEvent::new_keyboard_event(src, 0, down) {
                    e.set_string_from_utf16_unchecked(chunk);
                    e.post(CGEventTapLocation::HID);
                }
            }
        }
    }

    pub fn key(&self, key: KeyTarget, mods: Modifiers) {
        let code = match key {
            KeyTarget::Named(k) => keys::named(k),
            KeyTarget::Char(c) => match keys::for_char(c) {
                Some(code) => code,
                None => {
                    if mods.0 == 0 {
                        self.type_text(&c.to_string());
                    }
                    return;
                }
            },
        };
        let flags = mods_to_flags(mods);
        for down in [true, false] {
            let Some(src) = source() else { return };
            if let Ok(e) = CGEvent::new_keyboard_event(src, code, down) {
                if flags != CGEventFlags::CGEventFlagNull {
                    e.set_flags(flags);
                }
                e.post(CGEventTapLocation::HID);
            }
        }
    }
}
