//! Per-app volume through the audio sessions on the default output (what
//! the Volume Mixer shows), grouped by executable.

use super::apps::{exe_icon, exe_path, friendly_name};
use crate::{AppVolume, MixerState};
use std::collections::BTreeMap;
use windows::Win32::Media::Audio::{
    AudioSessionStateActive, AudioSessionStateExpired, IAudioSessionControl2,
    IAudioSessionManager2, IMMDeviceEnumerator, ISimpleAudioVolume, MMDeviceEnumerator,
    eMultimedia, eRender,
};
use windows::Win32::System::Com::{
    CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx,
};
use windows::core::{GUID, Interface, Result};

struct Session {
    path: Vec<u16>,
    volume: ISimpleAudioVolume,
    active: bool,
}

fn sessions() -> Result<Vec<Session>> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let enumerator: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let device = enumerator.GetDefaultAudioEndpoint(eRender, eMultimedia)?;
        let manager: IAudioSessionManager2 = device.Activate(CLSCTX_ALL, None)?;
        let list = manager.GetSessionEnumerator()?;
        let mut out = Vec::new();
        for i in 0..list.GetCount()? {
            let Ok(control) = list.GetSession(i) else {
                continue;
            };
            let Ok(c2) = control.cast::<IAudioSessionControl2>() else {
                continue;
            };
            if c2.IsSystemSoundsSession().0 == 0 {
                continue; // S_OK: the system sounds session
            }
            let state = c2.GetState().unwrap_or(AudioSessionStateExpired);
            if state == AudioSessionStateExpired {
                continue;
            }
            let pid = c2.GetProcessId().unwrap_or(0);
            if pid == 0 || pid == std::process::id() {
                continue;
            }
            let Some(path) = exe_path(pid) else { continue };
            let Ok(volume) = control.cast::<ISimpleAudioVolume>() else {
                continue;
            };
            out.push(Session {
                path,
                volume,
                active: state == AudioSessionStateActive,
            });
        }
        Ok(out)
    }
}

fn id_for(path: &[u16]) -> String {
    format!(
        "exe:{}",
        String::from_utf16_lossy(&path[..path.len().saturating_sub(1)]).to_lowercase()
    )
}

pub fn list() -> MixerState {
    let Ok(all) = sessions() else {
        return MixerState {
            supported: true,
            message: "Couldn't read the sound mixer.".into(),
            apps: Vec::new(),
        };
    };
    let mut groups: BTreeMap<String, AppVolume> = BTreeMap::new();
    for s in &all {
        let id = id_for(&s.path);
        let (level, muted) = unsafe {
            (
                s.volume.GetMasterVolume().unwrap_or(1.0),
                s.volume.GetMute().map(|m| m.as_bool()).unwrap_or(false),
            )
        };
        let entry = groups.entry(id.clone()).or_insert_with(|| AppVolume {
            id,
            name: friendly_name(&s.path),
            level,
            muted,
            playing: false,
        });
        entry.playing |= s.active;
        // Several sessions: show the loudest, muted only if all are.
        entry.level = entry.level.max(level);
        entry.muted &= muted;
    }
    let mut apps: Vec<AppVolume> = groups.into_values().collect();
    apps.sort_by(|a, b| {
        b.playing
            .cmp(&a.playing)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    MixerState {
        supported: true,
        message: String::new(),
        apps,
    }
}

pub fn set(id: &str, level: f32, muted: bool) -> std::result::Result<(), String> {
    let all = sessions().map_err(|e| e.message())?;
    let mut found = false;
    for s in all.iter().filter(|s| id_for(&s.path) == id) {
        found = true;
        unsafe {
            let _ = s
                .volume
                .SetMasterVolume(level.clamp(0.0, 1.0), &GUID::zeroed());
            let _ = s.volume.SetMute(muted, &GUID::zeroed());
        }
    }
    if found {
        Ok(())
    } else {
        Err("That app stopped playing sound.".into())
    }
}

pub fn icon(id: &str) -> Option<Vec<u8>> {
    let path = id.strip_prefix("exe:")?;
    let wide: Vec<u16> = path.encode_utf16().chain(Some(0)).collect();
    exe_icon(&wide)
}
