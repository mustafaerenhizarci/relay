//! Now playing from the system media controls (what the volume flyout
//! shows), including the thumbnail.

use crate::NowPlaying;
use parking_lot::Mutex;
use std::sync::Arc;
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSessionManager as Manager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
};
use windows::Storage::Streams::DataReader;
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};

/// Thumbnails bigger than this are skipped (they must fit a frame).
const MAX_ART: u64 = 800 * 1024;

#[derive(Default)]
pub struct Reader {
    manager: Mutex<Option<Manager>>,
    /// (track key, artwork) of the last thumbnail read.
    art: Mutex<Option<(String, Arc<Vec<u8>>)>>,
}

impl Reader {
    pub fn get(&self) -> Option<NowPlaying> {
        self.read().ok().flatten()
    }

    fn read(&self) -> windows::core::Result<Option<NowPlaying>> {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        let manager = {
            let mut m = self.manager.lock();
            if m.is_none() {
                *m = Some(Manager::RequestAsync()?.join()?);
            }
            m.clone().unwrap()
        };
        let Ok(session) = manager.GetCurrentSession() else {
            return Ok(None);
        };
        let props = session.TryGetMediaPropertiesAsync()?.join()?;
        let title = props.Title()?.to_string_lossy();
        let artist = props.Artist()?.to_string_lossy();
        let album = props.AlbumTitle()?.to_string_lossy();
        if title.is_empty() && artist.is_empty() {
            return Ok(None);
        }
        let playing = session.GetPlaybackInfo()?.PlaybackStatus()? == Status::Playing;
        let app = session.SourceAppUserModelId()?.to_string_lossy();
        let app_name = app
            .rsplit(['\\', '!'])
            .next()
            .unwrap_or(&app)
            .trim_end_matches(".exe")
            .to_string();

        let (mut duration, mut elapsed) = (0.0f32, 0.0f32);
        if let Ok(t) = session.GetTimelineProperties() {
            let ticks = |v: i64| v as f32 / 10_000_000.0;
            let start = t.StartTime().map(|v| v.duration).unwrap_or(0);
            duration = ticks(t.EndTime().map(|v| v.duration).unwrap_or(0) - start);
            elapsed = ticks(t.Position().map(|v| v.duration).unwrap_or(0) - start);
            if playing && let Ok(updated) = t.LastUpdatedTime() {
                // DateTime counts 100 ns since 1601; SystemTime since 1970.
                let now = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_nanos() as i64 / 100 + 116_444_736_000_000_000)
                    .unwrap_or(updated.universal_time);
                elapsed += ticks((now - updated.universal_time).max(0));
            }
            if duration > 0.0 {
                elapsed = elapsed.clamp(0.0, duration);
            } else {
                elapsed = elapsed.max(0.0);
            }
        }

        let key = format!("{app}\u{1}{title}\u{1}{artist}\u{1}{album}");
        let art = {
            let mut cache = self.art.lock();
            match &*cache {
                Some((k, a)) if *k == key => Some(a.clone()),
                _ => {
                    let a = props
                        .Thumbnail()
                        .ok()
                        .and_then(|t| thumbnail(&t).ok())
                        .map(Arc::new);
                    // No picture yet (apps often set it a moment later): try again next time.
                    if let Some(a) = &a {
                        *cache = Some((key.clone(), a.clone()));
                    }
                    a
                }
            }
        };
        let artwork_id = if art.is_some() {
            format!("{:x}", fnv(key.as_bytes()))
        } else {
            String::new()
        };
        Ok(Some(NowPlaying {
            title,
            artist,
            album,
            app_name,
            playing,
            duration_secs: duration,
            elapsed_secs: elapsed,
            artwork_id,
            artwork: art,
        }))
    }
}

fn thumbnail(
    r: &windows::Storage::Streams::IRandomAccessStreamReference,
) -> windows::core::Result<Vec<u8>> {
    let stream = r.OpenReadAsync()?.join()?;
    let size = stream.Size()?;
    if size == 0 || size > MAX_ART {
        return Err(windows::core::Error::empty());
    }
    let reader = DataReader::CreateDataReader(&stream.GetInputStreamAt(0)?)?;
    reader.LoadAsync(size as u32)?.join()?;
    let mut buf = vec![0u8; size as usize];
    reader.ReadBytes(&mut buf)?;
    Ok(buf)
}

fn fnv(b: &[u8]) -> u64 {
    b.iter().fold(1469598103934665603u64, |h, x| {
        (h ^ u64::from(*x)).wrapping_mul(1099511628211)
    })
}
