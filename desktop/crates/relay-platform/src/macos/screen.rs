//! Live screen capture with ScreenCaptureKit.
//!
//! macOS delivers a frame only when the screen changes, already scaled to the
//! size we ask for. We keep just the newest one; older frames are dropped.

use crate::{Capture, Frame};
use block2::RcBlock;
use dispatch2::DispatchQueue;
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2::{AnyThread, DefinedClass, define_class, msg_send};
use objc2_core_media::{CMSampleBuffer, CMTime};
use objc2_core_video::{
    CVPixelBufferGetBaseAddress, CVPixelBufferGetBytesPerRow, CVPixelBufferGetHeight,
    CVPixelBufferGetWidth, CVPixelBufferLockBaseAddress, CVPixelBufferLockFlags,
    CVPixelBufferUnlockBaseAddress,
};
use objc2_foundation::{NSArray, NSError, NSObject, NSObjectProtocol};
use objc2_screen_capture_kit::{
    SCContentFilter, SCShareableContent, SCStream, SCStreamConfiguration, SCStreamOutput,
    SCStreamOutputType,
};
use parking_lot::{Condvar, Mutex};
use std::sync::Arc;
use std::sync::mpsc;
use std::time::Duration;

/// kCVPixelFormatType_32BGRA
const BGRA: u32 = u32::from_be_bytes(*b"BGRA");

#[derive(Default)]
struct Slot {
    frame: Mutex<Option<Frame>>,
    ready: Condvar,
}

define_class!(
    #[unsafe(super(NSObject))]
    #[name = "RelayStreamOutput"]
    #[ivars = Arc<Slot>]
    struct Output;

    unsafe impl NSObjectProtocol for Output {}

    unsafe impl SCStreamOutput for Output {
        #[unsafe(method(stream:didOutputSampleBuffer:ofType:))]
        unsafe fn did_output(&self, _stream: &SCStream, sample: &CMSampleBuffer, kind: SCStreamOutputType) {
            if kind != SCStreamOutputType::Screen {
                return;
            }
            // Idle frames (nothing changed) carry no image.
            if let Some(frame) = unsafe { copy_frame(sample) } {
                let slot = self.ivars();
                *slot.frame.lock() = Some(frame);
                slot.ready.notify_one();
            }
        }
    }
);

impl Output {
    fn new(slot: Arc<Slot>) -> Retained<Self> {
        let this = Self::alloc().set_ivars(slot);
        unsafe { msg_send![super(this), init] }
    }
}

unsafe fn copy_frame(sample: &CMSampleBuffer) -> Option<Frame> {
    let image = unsafe { sample.image_buffer() }?;
    unsafe {
        if CVPixelBufferLockBaseAddress(&image, CVPixelBufferLockFlags::ReadOnly) != 0 {
            return None;
        }
    }
    let width = CVPixelBufferGetWidth(&image);
    let height = CVPixelBufferGetHeight(&image);
    let stride = CVPixelBufferGetBytesPerRow(&image);
    let base = CVPixelBufferGetBaseAddress(&image) as *const u8;
    let frame = (!base.is_null() && width > 0 && height > 0).then(|| {
        let row = width * 4;
        let mut bgra = Vec::with_capacity(row * height);
        for y in 0..height {
            let line = unsafe { std::slice::from_raw_parts(base.add(y * stride), row) };
            bgra.extend_from_slice(line);
        }
        Frame {
            width: width as u32,
            height: height as u32,
            bgra,
        }
    });
    unsafe {
        CVPixelBufferUnlockBaseAddress(&image, CVPixelBufferLockFlags::ReadOnly);
    }
    frame
}

/// ScreenCaptureKit objects aren't Send, but they're only handed over once,
/// from the completion handler to the waiting thread.
struct Handoff<T>(T);
unsafe impl<T> Send for Handoff<T> {}

pub struct MacCapture {
    stream: Retained<SCStream>,
    _output: Retained<Output>,
    slot: Arc<Slot>,
}

impl Drop for MacCapture {
    fn drop(&mut self) {
        unsafe { self.stream.stopCaptureWithCompletionHandler(None) };
    }
}

impl Capture for MacCapture {
    fn next_frame(&mut self, timeout: Duration) -> Option<Frame> {
        let mut frame = self.slot.frame.lock();
        if frame.is_none() {
            self.slot.ready.wait_for(&mut frame, timeout);
        }
        frame.take()
    }
}

fn error_text(err: *mut NSError) -> String {
    unsafe { err.as_ref() }
        .map(|e| e.localizedDescription().to_string())
        .unwrap_or_else(|| "unknown error".into())
}

pub fn start(display_id: u32, max_width: u32, fps: u32) -> Result<Box<dyn Capture>, String> {
    // 1. Find the display among the shareable content.
    let (tx, rx) = mpsc::channel::<Result<Handoff<Retained<SCShareableContent>>, String>>();
    let handler = RcBlock::new(move |content: *mut SCShareableContent, err: *mut NSError| {
        let result = match unsafe { Retained::retain(content) } {
            Some(c) => Ok(Handoff(c)),
            None => Err(error_text(err)),
        };
        let _ = tx.send(result);
    });
    unsafe { SCShareableContent::getShareableContentWithCompletionHandler(&handler) };
    let content = rx
        .recv_timeout(Duration::from_secs(5))
        .map_err(|_| "macOS didn't answer the screen request".to_string())??
        .0;
    let displays = unsafe { content.displays() };
    let display = displays
        .iter()
        .find(|d| unsafe { d.displayID() } == display_id)
        .or_else(|| displays.firstObject())
        .ok_or("no screen to capture")?;

    // 2. Configure: scaled BGRA frames with the pointer drawn in.
    let (w, h) = unsafe { (display.width() as f64, display.height() as f64) };
    let scale = crate::macos::apps::backing_scale(display_id);
    let full_w = w * scale;
    let width = full_w.min(f64::from(max_width)).max(320.0);
    let height = (h * width / w).round();
    let config = unsafe { SCStreamConfiguration::new() };
    unsafe {
        config.setWidth(width as usize);
        config.setHeight(height as usize);
        config.setPixelFormat(BGRA);
        config.setShowsCursor(true);
        config.setQueueDepth(3);
        config.setMinimumFrameInterval(CMTime::new(1, fps.clamp(1, 30) as i32));
    }
    let filter = unsafe {
        SCContentFilter::initWithDisplay_excludingWindows(
            SCContentFilter::alloc(),
            &display,
            &NSArray::new(),
        )
    };

    // 3. Start the stream and wait until macOS confirms.
    let slot = Arc::new(Slot::default());
    let output = Output::new(slot.clone());
    let stream = unsafe {
        SCStream::initWithFilter_configuration_delegate(SCStream::alloc(), &filter, &config, None)
    };
    let queue = DispatchQueue::new("dev.relay.capture", None);
    unsafe {
        stream
            .addStreamOutput_type_sampleHandlerQueue_error(
                ProtocolObject::from_ref(&*output),
                SCStreamOutputType::Screen,
                Some(&queue),
            )
            .map_err(|e| e.localizedDescription().to_string())?;
    }
    let (tx, rx) = mpsc::channel::<Result<(), String>>();
    let started = RcBlock::new(move |err: *mut NSError| {
        let _ = tx.send(if err.is_null() {
            Ok(())
        } else {
            Err(error_text(err))
        });
    });
    unsafe { stream.startCaptureWithCompletionHandler(Some(&started)) };
    rx.recv_timeout(Duration::from_secs(5))
        .map_err(|_| "macOS didn't start the screen capture".to_string())??;

    Ok(Box::new(MacCapture {
        stream,
        _output: output,
        slot,
    }))
}
