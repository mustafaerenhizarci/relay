//! Now playing via MediaRemote. Since macOS 15.4 MediaRemote only answers
//! Apple-signed processes, so `native/nowplaying.m` (built into a dylib)
//! runs inside /usr/bin/perl and streams JSON lines to us.

use crate::NowPlaying;
use base64::Engine;
use parking_lot::Mutex;
use serde::Deserialize;
use std::io::{BufRead, BufReader};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant};

static DYLIB: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/nowplaying.dylib"));

/// Stop the helper when nobody asked for a while.
const IDLE: Duration = Duration::from_secs(30);

#[derive(Deserialize)]
struct Line {
    #[serde(default)]
    active: bool,
    #[serde(default)]
    title: String,
    #[serde(default)]
    artist: String,
    #[serde(default)]
    album: String,
    #[serde(default)]
    app: String,
    #[serde(default)]
    playing: bool,
    #[serde(default)]
    duration: f64,
    #[serde(default)]
    elapsed: f64,
    #[serde(default)]
    artwork_id: String,
    artwork: Option<String>,
}

struct Latest {
    info: Option<NowPlaying>,
    /// When `info` was read, to advance the elapsed time.
    at: Instant,
}

#[derive(Default)]
struct Helper {
    child: Option<Child>,
    last_query: Option<Instant>,
}

pub struct Reader {
    latest: Arc<Mutex<Latest>>,
    helper: Arc<Mutex<Helper>>,
}

impl Reader {
    pub fn new() -> Self {
        Self {
            latest: Arc::new(Mutex::new(Latest {
                info: None,
                at: Instant::now(),
            })),
            helper: Arc::new(Mutex::new(Helper::default())),
        }
    }

    pub fn get(&self) -> Option<NowPlaying> {
        self.ensure_running();
        let l = self.latest.lock();
        let mut info = l.info.clone()?;
        if info.playing {
            info.elapsed_secs += l.at.elapsed().as_secs_f32();
            if info.duration_secs > 0.0 {
                info.elapsed_secs = info.elapsed_secs.min(info.duration_secs);
            }
        }
        Some(info)
    }

    fn ensure_running(&self) {
        let mut h = self.helper.lock();
        h.last_query = Some(Instant::now());
        if let Some(c) = &mut h.child
            && c.try_wait().ok().flatten().is_none()
        {
            return;
        }
        h.child = None;
        match spawn() {
            Ok(mut child) => {
                let stdout = child.stdout.take();
                h.child = Some(child);
                drop(h);
                if let Some(out) = stdout {
                    let latest = self.latest.clone();
                    std::thread::spawn(move || read_lines(out, latest));
                }
                let helper = self.helper.clone();
                std::thread::spawn(move || reap_when_idle(helper));
            }
            Err(e) => tracing::warn!("now playing helper: {e}"),
        }
    }
}

impl Drop for Reader {
    fn drop(&mut self) {
        if let Some(mut c) = self.helper.lock().child.take() {
            let _ = c.kill();
            let _ = c.wait();
        }
    }
}

fn dylib_path() -> std::io::Result<PathBuf> {
    let dir = std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("Library/Caches/dev.relay.agent");
    std::fs::create_dir_all(&dir)?;
    // Name by content so an update never loads an old copy.
    let mut h: u64 = 1469598103934665603;
    for b in DYLIB {
        h = (h ^ u64::from(*b)).wrapping_mul(1099511628211);
    }
    let path = dir.join(format!("nowplaying-{h:016x}.dylib"));
    if !path.exists() {
        let tmp = path.with_extension("tmp");
        std::fs::write(&tmp, DYLIB)?;
        std::fs::rename(&tmp, &path)?;
    }
    Ok(path)
}

fn spawn() -> std::io::Result<Child> {
    let path = dylib_path()?;
    let script = r#"use DynaLoader; my $l = DynaLoader::dl_load_file($ARGV[0], 0) or die DynaLoader::dl_error(); my $s = DynaLoader::dl_find_symbol($l, "relay_now_playing_run") or die DynaLoader::dl_error(); &{DynaLoader::dl_install_xsub("main::run", $s)};"#;
    Command::new("/usr/bin/perl")
        .arg("-e")
        .arg(script)
        .arg(path)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
}

fn read_lines(out: std::process::ChildStdout, latest: Arc<Mutex<Latest>>) {
    let mut artwork: Option<(String, Arc<Vec<u8>>)> = None;
    for line in BufReader::new(out).lines() {
        let Ok(line) = line else { break };
        let Ok(l) = serde_json::from_str::<Line>(&line) else {
            continue;
        };
        if let Some(b64) = &l.artwork
            && let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(b64)
        {
            artwork = Some((l.artwork_id.clone(), Arc::new(bytes)));
        }
        let art = artwork
            .as_ref()
            .filter(|(id, _)| !l.artwork_id.is_empty() && *id == l.artwork_id)
            .map(|(_, b)| b.clone());
        let info = l.active.then(|| NowPlaying {
            title: l.title,
            artist: l.artist,
            album: l.album,
            app_name: l.app,
            playing: l.playing,
            duration_secs: l.duration as f32,
            elapsed_secs: l.elapsed as f32,
            artwork_id: if art.is_some() {
                l.artwork_id
            } else {
                String::new()
            },
            artwork: art,
        });
        let mut g = latest.lock();
        g.info = info;
        g.at = Instant::now();
    }
}

fn reap_when_idle(helper: Arc<Mutex<Helper>>) {
    loop {
        std::thread::sleep(Duration::from_secs(5));
        let mut h = helper.lock();
        let Some(child) = &mut h.child else { return };
        if child.try_wait().ok().flatten().is_some() {
            h.child = None;
            return;
        }
        if h.last_query.is_some_and(|t| t.elapsed() > IDLE) {
            let mut c = h.child.take().unwrap();
            let _ = c.kill();
            let _ = c.wait();
            return;
        }
    }
}
