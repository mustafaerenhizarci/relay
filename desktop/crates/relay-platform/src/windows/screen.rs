//! Live screen capture with GDI: scaled copies of one monitor, pointer drawn in.

use crate::{Capture, DisplayInfo, Frame};
use std::ffi::c_void;
use std::mem::size_of;
use std::time::{Duration, Instant};
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CAPTUREBLT, CreateCompatibleDC, CreateDIBSection,
    DIB_RGB_COLORS, DeleteDC, DeleteObject, GdiFlush, GetDC, HALFTONE, HGDIOBJ, ReleaseDC, SRCCOPY,
    SelectObject, SetBrushOrgEx, SetStretchBltMode, StretchBlt,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CURSOR_SHOWING, CURSORINFO, DI_NORMAL, DrawIconEx, GetCursorInfo, GetIconInfo,
    GetSystemMetrics, ICONINFO, SM_CXCURSOR, SM_CYCURSOR,
};

pub struct WinCapture {
    screen: DisplayInfo,
    out_w: i32,
    out_h: i32,
    interval: Duration,
    next_at: Instant,
    last: Vec<u8>,
}

pub fn start(screen: DisplayInfo, max_width: u32, fps: u32) -> Result<Box<dyn Capture>, String> {
    if screen.width <= 0 || screen.height <= 0 {
        return Err("That screen has no size.".into());
    }
    let out_w = screen.width.min(max_width.max(320) as i32);
    let out_h = (i64::from(screen.height) * i64::from(out_w) / i64::from(screen.width)) as i32;
    Ok(Box::new(WinCapture {
        screen,
        out_w,
        out_h,
        interval: Duration::from_millis(1000 / u64::from(fps.clamp(1, 30))),
        next_at: Instant::now(),
        last: Vec::new(),
    }))
}

impl Capture for WinCapture {
    fn next_frame(&mut self, timeout: Duration) -> Option<Frame> {
        let wait = self.next_at.saturating_duration_since(Instant::now());
        if wait > timeout {
            std::thread::sleep(timeout);
            return None;
        }
        std::thread::sleep(wait);
        self.next_at = Instant::now() + self.interval;
        let pixels = unsafe { self.grab() }?;
        if pixels == self.last {
            return None; // unchanged
        }
        self.last = pixels.clone();
        Some(Frame {
            width: self.out_w as u32,
            height: self.out_h as u32,
            bgra: pixels,
        })
    }
}

impl WinCapture {
    unsafe fn grab(&self) -> Option<Vec<u8>> {
        let s = &self.screen;
        let (w, h) = (self.out_w, self.out_h);
        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        unsafe {
            let screen_dc = GetDC(None);
            let mem = CreateCompatibleDC(Some(screen_dc));
            let mut bits: *mut c_void = std::ptr::null_mut();
            let Ok(bitmap) = CreateDIBSection(Some(mem), &bmi, DIB_RGB_COLORS, &mut bits, None, 0)
            else {
                let _ = DeleteDC(mem);
                ReleaseDC(None, screen_dc);
                return None;
            };
            let old = SelectObject(mem, HGDIOBJ(bitmap.0));
            SetStretchBltMode(mem, HALFTONE);
            let _ = SetBrushOrgEx(mem, 0, 0, None);
            let ok = StretchBlt(
                mem,
                0,
                0,
                w,
                h,
                Some(screen_dc),
                s.x,
                s.y,
                s.width,
                s.height,
                SRCCOPY | CAPTUREBLT,
            )
            .as_bool();
            if ok {
                self.draw_cursor(mem);
            }
            let _ = GdiFlush();
            let pixels = (ok && !bits.is_null()).then(|| {
                std::slice::from_raw_parts(bits as *const u8, (w * h * 4) as usize).to_vec()
            });
            SelectObject(mem, old);
            let _ = DeleteObject(HGDIOBJ(bitmap.0));
            let _ = DeleteDC(mem);
            ReleaseDC(None, screen_dc);
            pixels
        }
    }

    unsafe fn draw_cursor(&self, dc: windows::Win32::Graphics::Gdi::HDC) {
        let s = &self.screen;
        unsafe {
            let mut ci = CURSORINFO {
                cbSize: size_of::<CURSORINFO>() as u32,
                ..Default::default()
            };
            if GetCursorInfo(&mut ci).is_err() || ci.flags.0 & CURSOR_SHOWING.0 == 0 {
                return;
            }
            let scale = f64::from(self.out_w) / f64::from(s.width);
            let mut info = ICONINFO::default();
            let (hx, hy) = if GetIconInfo(ci.hCursor.into(), &mut info).is_ok() {
                if !info.hbmColor.is_invalid() {
                    let _ = DeleteObject(HGDIOBJ(info.hbmColor.0));
                }
                if !info.hbmMask.is_invalid() {
                    let _ = DeleteObject(HGDIOBJ(info.hbmMask.0));
                }
                (info.xHotspot as i32, info.yHotspot as i32)
            } else {
                (0, 0)
            };
            let x = f64::from(ci.ptScreenPos.x - s.x - hx) * scale;
            let y = f64::from(ci.ptScreenPos.y - s.y - hy) * scale;
            // Keep the pointer readable on small frames.
            let size = (f64::from(GetSystemMetrics(SM_CXCURSOR)) * scale.max(0.6)) as i32;
            let size_y = (f64::from(GetSystemMetrics(SM_CYCURSOR)) * scale.max(0.6)) as i32;
            let _ = DrawIconEx(
                dc,
                x as i32,
                y as i32,
                ci.hCursor.into(),
                size,
                size_y,
                0,
                None,
                DI_NORMAL,
            );
        }
    }
}
