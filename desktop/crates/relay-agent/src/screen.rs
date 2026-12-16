//! Streams one screen to the phone as JPEG frames.
//!
//! A frame goes out only when the screen changed and the phone acknowledged
//! the previous one, so a slow link never builds a backlog: in between,
//! newer frames simply replace older ones. JPEG quality adapts to keep
//! frames around 150 KB.

use parking_lot::{Condvar, Mutex};
use relay_core::proto::v1::{ScreenFrame, ServerMessage, server_message::Payload as S};
use relay_platform::Platform;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use tokio::sync::mpsc;

const TARGET_BYTES: usize = 150 * 1024;
/// Stay well below the 1 MiB frame limit.
const MAX_BYTES: usize = 800 * 1024;
/// Send anyway if an acknowledgement got lost.
const ACK_TIMEOUT: Duration = Duration::from_secs(3);

#[derive(Default)]
struct Acks {
    acked: Mutex<u32>,
    changed: Condvar,
}

pub struct ScreenStream {
    stop: Arc<AtomicBool>,
    acks: Arc<Acks>,
}

impl Drop for ScreenStream {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        self.acks.changed.notify_all();
    }
}

impl ScreenStream {
    /// Starts capturing on a thread of its own; errors (no permission, no
    /// such screen) come back before any frame is sent.
    pub fn start(
        platform: Arc<dyn Platform>,
        display_id: String,
        max_width: u32,
        fps: u32,
        tx: mpsc::Sender<ServerMessage>,
    ) -> Result<ScreenStream, String> {
        let stop = Arc::new(AtomicBool::new(false));
        let acks = Arc::new(Acks::default());
        let (ready_tx, ready_rx) = std::sync::mpsc::channel();
        {
            let (stop, acks) = (stop.clone(), acks.clone());
            std::thread::Builder::new()
                .name("screen".into())
                .spawn(move || {
                    let capture = match platform.start_capture(&display_id, max_width, fps) {
                        Ok(c) => {
                            let _ = ready_tx.send(Ok(()));
                            c
                        }
                        Err(e) => {
                            let _ = ready_tx.send(Err(e));
                            return;
                        }
                    };
                    run(capture, display_id, stop, acks, tx);
                })
                .map_err(|e| e.to_string())?;
        }
        ready_rx
            .recv_timeout(Duration::from_secs(8))
            .map_err(|_| "The screen didn't start in time.".to_string())??;
        Ok(ScreenStream { stop, acks })
    }

    pub fn ack(&self, seq: u32) {
        let mut acked = self.acks.acked.lock();
        if seq > *acked {
            *acked = seq;
        }
        self.acks.changed.notify_all();
    }
}

fn run(
    mut capture: Box<dyn relay_platform::Capture>,
    display_id: String,
    stop: Arc<AtomicBool>,
    acks: Arc<Acks>,
    tx: mpsc::Sender<ServerMessage>,
) {
    let mut seq = 0u32;
    let mut quality = 70u8;
    let mut pending: Option<relay_platform::Frame> = None;
    let mut sent_at = Instant::now();
    while !stop.load(Ordering::Relaxed) {
        // Keep the newest frame while waiting for the phone.
        if let Some(f) = capture.next_frame(Duration::from_millis(250)) {
            pending = Some(f);
        }
        if pending.is_none() {
            continue;
        }
        {
            let mut acked = acks.acked.lock();
            if *acked < seq && sent_at.elapsed() < ACK_TIMEOUT {
                acks.changed
                    .wait_for(&mut acked, Duration::from_millis(100));
                if *acked < seq {
                    continue; // still in flight: grab a newer frame meanwhile
                }
            }
        }
        let Some(frame) = pending.take() else {
            continue;
        };
        let Some(jpeg) = encode(&frame, quality) else {
            continue;
        };
        // Adapt quality to the frame size (screens full of photos vs. text).
        if jpeg.len() > TARGET_BYTES * 3 / 2 && quality > 35 {
            quality -= 10;
        } else if jpeg.len() < TARGET_BYTES / 2 && quality < 75 {
            quality += 5;
        }
        if jpeg.len() > MAX_BYTES {
            continue;
        }
        seq += 1;
        let msg = ServerMessage {
            reply_to: 0,
            payload: Some(S::ScreenFrame(ScreenFrame {
                seq,
                display_id: display_id.clone(),
                jpeg,
                width: frame.width,
                height: frame.height,
            })),
        };
        sent_at = Instant::now();
        if tx.blocking_send(msg).is_err() {
            break; // connection gone
        }
    }
}

fn encode(frame: &relay_platform::Frame, quality: u8) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(TARGET_BYTES);
    let encoder = jpeg_encoder::Encoder::new(&mut out, quality);
    encoder
        .encode(
            &frame.bgra,
            u16::try_from(frame.width).ok()?,
            u16::try_from(frame.height).ok()?,
            jpeg_encoder::ColorType::Bgra,
        )
        .ok()?;
    Some(out)
}
