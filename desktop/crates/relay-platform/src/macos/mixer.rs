//! Per-app volume: a thin wrapper over `native/mixer.m`.

use crate::{AppVolume, MixerState};
use serde::Deserialize;
use std::ffi::{CStr, c_char};

unsafe extern "C" {
    fn relay_mixer_list() -> *mut c_char;
    fn relay_mixer_set(pid: i32, level: f32, muted: i32) -> *mut c_char;
    fn relay_free(s: *mut c_char);
}

fn take(p: *mut c_char) -> Option<String> {
    if p.is_null() {
        return None;
    }
    let s = unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned();
    unsafe { relay_free(p) };
    Some(s)
}

#[derive(Deserialize)]
struct List {
    supported: bool,
    message: String,
    apps: Vec<Entry>,
}

#[derive(Deserialize)]
struct Entry {
    pid: i32,
    name: String,
    level: f32,
    muted: bool,
    playing: bool,
}

pub fn list() -> MixerState {
    let Some(json) = take(unsafe { relay_mixer_list() }) else {
        return MixerState::default();
    };
    let Ok(list) = serde_json::from_str::<List>(&json) else {
        return MixerState::default();
    };
    let mut apps: Vec<AppVolume> = list
        .apps
        .into_iter()
        .map(|e| AppVolume {
            id: format!("pid:{}", e.pid),
            name: e.name,
            level: e.level,
            muted: e.muted,
            playing: e.playing,
        })
        .collect();
    apps.sort_by(|a, b| {
        b.playing
            .cmp(&a.playing)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    MixerState {
        supported: list.supported,
        message: list.message,
        apps,
    }
}

pub fn set(id: &str, level: f32, muted: bool) -> Result<(), String> {
    let pid: i32 = id
        .strip_prefix("pid:")
        .and_then(|p| p.parse().ok())
        .ok_or("Unknown app.")?;
    match take(unsafe { relay_mixer_set(pid, level, muted as i32) }) {
        None => Ok(()),
        Some(e) => Err(e),
    }
}
