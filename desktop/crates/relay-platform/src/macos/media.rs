//! Media keys (play/pause, next, previous) as the system-defined events the
//! keyboard's media row produces, so whichever app owns "Now Playing" reacts.

use crate::MediaAction;
use objc2::runtime::{AnyClass, AnyObject};
use objc2::{Encode, Encoding, RefEncode, msg_send};

#[link(name = "ApplicationServices", kind = "framework")]
unsafe extern "C" {
    fn CGEventPost(tap: u32, event: *mut CGEventRefTarget);
}

const NX_KEYTYPE_PLAY: isize = 16;
const NX_KEYTYPE_NEXT: isize = 17;
const NX_KEYTYPE_PREVIOUS: isize = 18;
const NS_EVENT_TYPE_SYSTEM_DEFINED: usize = 14;
const NX_SUBTYPE_AUX_CONTROL_BUTTONS: i16 = 8;
const KCG_HID_EVENT_TAP: u32 = 0;

#[repr(C)]
#[derive(Clone, Copy)]
struct Point {
    x: f64,
    y: f64,
}

unsafe impl Encode for Point {
    const ENCODING: Encoding = Encoding::Struct("CGPoint", &[f64::ENCODING, f64::ENCODING]);
}

/// Opaque `struct __CGEvent`, so `-[NSEvent CGEvent]` type-checks.
#[repr(C)]
struct CGEventRefTarget {
    _private: [u8; 0],
}

unsafe impl RefEncode for CGEventRefTarget {
    const ENCODING_REF: Encoding = Encoding::Pointer(&Encoding::Struct("__CGEvent", &[]));
}

pub fn press(action: MediaAction) {
    let key = match action {
        MediaAction::PlayPause => NX_KEYTYPE_PLAY,
        MediaAction::Next => NX_KEYTYPE_NEXT,
        MediaAction::Previous => NX_KEYTYPE_PREVIOUS,
    };
    post(key, true);
    post(key, false);
}

fn post(key: isize, down: bool) {
    let Some(class) = AnyClass::get(c"NSEvent") else {
        return;
    };
    let flags: usize = if down { 0xa00 } else { 0xb00 };
    let data1: isize = (key << 16) | ((if down { 0xa } else { 0xb }) << 8);
    unsafe {
        let event: *mut AnyObject = msg_send![
            class,
            otherEventWithType: NS_EVENT_TYPE_SYSTEM_DEFINED,
            location: Point { x: 0.0, y: 0.0 },
            modifierFlags: flags,
            timestamp: 0.0f64,
            windowNumber: 0isize,
            context: std::ptr::null_mut::<AnyObject>(),
            subtype: NX_SUBTYPE_AUX_CONTROL_BUTTONS,
            data1: data1,
            data2: -1isize
        ];
        if event.is_null() {
            return;
        }
        let cg: *mut CGEventRefTarget = msg_send![event, CGEvent];
        if !cg.is_null() {
            CGEventPost(KCG_HID_EVENT_TAP, cg);
        }
    }
}
