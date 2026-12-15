//! Default output device volume via CoreAudio / AudioHardwareService.

use std::ffi::c_void;
use std::mem::size_of;
use std::ptr;

#[repr(C)]
struct Address {
    selector: u32,
    scope: u32,
    element: u32,
}

const fn fourcc(s: &[u8; 4]) -> u32 {
    u32::from_be_bytes(*s)
}

const SYSTEM_OBJECT: u32 = 1;
const DEFAULT_OUTPUT: u32 = fourcc(b"dOut");
const SCOPE_GLOBAL: u32 = fourcc(b"glob");
const SCOPE_OUTPUT: u32 = fourcc(b"outp");
const ELEMENT_MAIN: u32 = 0;
const VIRTUAL_MAIN_VOLUME: u32 = fourcc(b"vmvc");
const MUTE: u32 = fourcc(b"mute");

#[link(name = "CoreAudio", kind = "framework")]
unsafe extern "C" {
    fn AudioObjectGetPropertyData(
        id: u32,
        addr: *const Address,
        qsize: u32,
        qdata: *const c_void,
        size: *mut u32,
        data: *mut c_void,
    ) -> i32;
    fn AudioObjectSetPropertyData(
        id: u32,
        addr: *const Address,
        qsize: u32,
        qdata: *const c_void,
        size: u32,
        data: *const c_void,
    ) -> i32;
}

#[link(name = "AudioToolbox", kind = "framework")]
unsafe extern "C" {
    fn AudioHardwareServiceGetPropertyData(
        id: u32,
        addr: *const Address,
        qsize: u32,
        qdata: *const c_void,
        size: *mut u32,
        data: *mut c_void,
    ) -> i32;
    fn AudioHardwareServiceSetPropertyData(
        id: u32,
        addr: *const Address,
        qsize: u32,
        qdata: *const c_void,
        size: u32,
        data: *const c_void,
    ) -> i32;
}

fn default_output() -> Option<u32> {
    let addr = Address {
        selector: DEFAULT_OUTPUT,
        scope: SCOPE_GLOBAL,
        element: ELEMENT_MAIN,
    };
    let mut id: u32 = 0;
    let mut size = size_of::<u32>() as u32;
    let st = unsafe {
        AudioObjectGetPropertyData(
            SYSTEM_OBJECT,
            &addr,
            0,
            ptr::null(),
            &mut size,
            (&mut id as *mut u32).cast(),
        )
    };
    (st == 0 && id != 0).then_some(id)
}

pub fn volume() -> Option<f32> {
    let dev = default_output()?;
    let addr = Address {
        selector: VIRTUAL_MAIN_VOLUME,
        scope: SCOPE_OUTPUT,
        element: ELEMENT_MAIN,
    };
    let mut v: f32 = 0.0;
    let mut size = size_of::<f32>() as u32;
    let st = unsafe {
        AudioHardwareServiceGetPropertyData(
            dev,
            &addr,
            0,
            ptr::null(),
            &mut size,
            (&mut v as *mut f32).cast(),
        )
    };
    (st == 0).then_some(v)
}

pub fn set_volume(level: f32) {
    let Some(dev) = default_output() else { return };
    let addr = Address {
        selector: VIRTUAL_MAIN_VOLUME,
        scope: SCOPE_OUTPUT,
        element: ELEMENT_MAIN,
    };
    let st = unsafe {
        AudioHardwareServiceSetPropertyData(
            dev,
            &addr,
            0,
            ptr::null(),
            size_of::<f32>() as u32,
            (&level as *const f32).cast(),
        )
    };
    if st != 0 {
        tracing::warn!("setting volume failed: OSStatus {st}");
    }
    if level > 0.0 && muted() == Some(true) {
        set_muted(false);
    }
}

pub fn muted() -> Option<bool> {
    let dev = default_output()?;
    let addr = Address {
        selector: MUTE,
        scope: SCOPE_OUTPUT,
        element: ELEMENT_MAIN,
    };
    let mut v: u32 = 0;
    let mut size = size_of::<u32>() as u32;
    let st = unsafe {
        AudioObjectGetPropertyData(
            dev,
            &addr,
            0,
            ptr::null(),
            &mut size,
            (&mut v as *mut u32).cast(),
        )
    };
    (st == 0).then_some(v != 0)
}

pub fn set_muted(muted: bool) {
    let Some(dev) = default_output() else { return };
    let addr = Address {
        selector: MUTE,
        scope: SCOPE_OUTPUT,
        element: ELEMENT_MAIN,
    };
    let v: u32 = muted.into();
    let st = unsafe {
        AudioObjectSetPropertyData(
            dev,
            &addr,
            0,
            ptr::null(),
            size_of::<u32>() as u32,
            (&v as *const u32).cast(),
        )
    };
    if st != 0 {
        tracing::warn!("setting mute failed: OSStatus {st}");
    }
}
