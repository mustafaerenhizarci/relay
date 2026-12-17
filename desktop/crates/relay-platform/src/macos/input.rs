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
use std::time::{Duration, Instant};

#[derive(Default)]
struct State {
    /// Buttons currently held down (for drag events).
    left: bool,
    right: bool,
    middle: bool,
    /// Scroll fractions not sent yet (events carry whole pixels).
    scroll_rest: (f64, f64),
    /// The last button press, to count double and triple clicks.
    last_press: Option<Press>,
}

#[derive(Clone, Copy)]
struct Press {
    button: Button,
    at: Instant,
    pos: CGPoint,
    count: i64,
}

/// Presses this close in place (points) can form a double click.
const DOUBLE_CLICK_DISTANCE: f64 = 10.0;

/// The user's double-click speed from System Settings.
fn double_click_interval() -> Duration {
    let secs = objc2_app_kit::NSEvent::doubleClickInterval();
    Duration::from_secs_f64(if secs > 0.0 { secs.min(2.0) } else { 0.5 })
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

    /// Posts a press or release. macOS only sees a double click when the
    /// second press says so (its click state), so we count presses like the
    /// system does: same button, same spot, within the double-click speed.
    fn post_button(&self, button: Button, down: bool) {
        let Some(src) = source() else { return };
        let (ty, btn) = match (button, down) {
            (Button::Left, true) => (CGEventType::LeftMouseDown, CGMouseButton::Left),
            (Button::Left, false) => (CGEventType::LeftMouseUp, CGMouseButton::Left),
            (Button::Right, true) => (CGEventType::RightMouseDown, CGMouseButton::Right),
            (Button::Right, false) => (CGEventType::RightMouseUp, CGMouseButton::Right),
            (Button::Middle, true) => (CGEventType::OtherMouseDown, CGMouseButton::Center),
            (Button::Middle, false) => (CGEventType::OtherMouseUp, CGMouseButton::Center),
        };
        let pos = cursor();
        let click_state = {
            let mut st = self.state.lock();
            match button {
                Button::Left => st.left = down,
                Button::Right => st.right = down,
                Button::Middle => st.middle = down,
            }
            if down {
                let now = Instant::now();
                let count = match st.last_press {
                    Some(p)
                        if p.button == button
                            && now.duration_since(p.at) <= double_click_interval()
                            && (p.pos.x - pos.x).hypot(p.pos.y - pos.y)
                                <= DOUBLE_CLICK_DISTANCE =>
                    {
                        p.count + 1
                    }
                    _ => 1,
                };
                st.last_press = Some(Press {
                    button,
                    at: now,
                    pos,
                    count,
                });
                count
            } else {
                st.last_press
                    .filter(|p| p.button == button)
                    .map_or(1, |p| p.count)
            }
        };
        if let Ok(e) = CGEvent::new_mouse_event(src, ty, pos, btn) {
            e.set_integer_value_field(EventField::MOUSE_EVENT_CLICK_STATE, click_state);
            e.post(CGEventTapLocation::HID);
        }
    }

    pub fn button(&self, button: Button, action: ButtonAction) {
        match action {
            ButtonAction::Down => self.post_button(button, true),
            ButtonAction::DragDown => {
                self.state.lock().last_press = None;
                self.post_button(button, true);
            }
            ButtonAction::Up => self.post_button(button, false),
            ButtonAction::Click => {
                self.post_button(button, true);
                self.post_button(button, false);
            }
            ButtonAction::DoubleClick => {
                // A fresh pair, not chained onto an earlier click.
                self.state.lock().last_press = None;
                for _ in 0..2 {
                    self.post_button(button, true);
                    self.post_button(button, false);
                }
            }
        }
    }

    pub fn release_buttons(&self) {
        let held = {
            let st = self.state.lock();
            [
                (Button::Left, st.left),
                (Button::Right, st.right),
                (Button::Middle, st.middle),
            ]
        };
        for (button, down) in held {
            if down {
                self.post_button(button, false);
            }
        }
    }

    pub fn scroll(&self, dx: f64, dy: f64) {
        let Some(src) = source() else { return };
        // Keep the fractions, so slow scrolls and inertia tails aren't lost.
        let (x, y) = {
            let mut st = self.state.lock();
            let x = st.scroll_rest.0 + dx;
            let y = st.scroll_rest.1 + dy;
            let (ix, iy) = (x.trunc(), y.trunc());
            st.scroll_rest = (x - ix, y - iy);
            (ix as i32, iy as i32)
        };
        if x == 0 && y == 0 {
            return;
        }
        if let Ok(e) = CGEvent::new_scroll_event(src, ScrollEventUnit::PIXEL, 2, y, x, 0) {
            // Smooth, trackpad-style scrolling rather than wheel notches.
            e.set_integer_value_field(EventField::SCROLL_WHEEL_EVENT_IS_CONTINUOUS, 1);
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
