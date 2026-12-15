//! Top-level windows (what the taskbar shows): list, icons, activate,
//! maximize, close and kill.

use crate::{AppActionKind, AppInfo, ICON_SIZE};
use std::ffi::c_void;
use std::mem::size_of;
use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM, WPARAM};
use windows::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute};
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, DIB_RGB_COLORS, DeleteObject, GetDC, GetDIBits, HGDIOBJ,
    ReleaseDC,
};
use windows::Win32::Storage::FileSystem::{
    GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW,
};
use windows::Win32::System::Threading::{
    OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_TERMINATE,
    QueryFullProcessImageNameW, TerminateProcess,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    INPUT, INPUT_0, INPUT_KEYBOARD, KEYBD_EVENT_FLAGS, KEYBDINPUT, KEYEVENTF_KEYUP, SendInput,
    VK_MENU,
};
use windows::Win32::UI::WindowsAndMessaging::{
    DestroyIcon, EnumWindows, GW_OWNER, GWL_EXSTYLE, GetForegroundWindow, GetIconInfo, GetWindow,
    GetWindowLongW, GetWindowTextLengthW, GetWindowTextW, GetWindowThreadProcessId, HICON,
    ICONINFO, IsIconic, IsWindowVisible, IsZoomed, PostMessageW, PrivateExtractIconsW, SW_MAXIMIZE,
    SW_RESTORE, SetForegroundWindow, ShowWindow, WM_CLOSE, WS_EX_TOOLWINDOW,
};
use windows::core::{BOOL, PCWSTR, PWSTR, w};

fn hwnd_id(h: HWND) -> String {
    format!("hwnd:{}", h.0 as usize)
}

fn parse_id(id: &str) -> Option<HWND> {
    let v: usize = id.strip_prefix("hwnd:")?.parse().ok()?;
    Some(HWND(v as *mut c_void))
}

unsafe extern "system" fn collect(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let out = unsafe { &mut *(lparam.0 as *mut Vec<HWND>) };
    if is_app_window(hwnd) {
        out.push(hwnd);
    }
    BOOL(1)
}

fn is_app_window(hwnd: HWND) -> bool {
    unsafe {
        if !IsWindowVisible(hwnd).as_bool() {
            return false;
        }
        if GetWindow(hwnd, GW_OWNER).is_ok_and(|o| !o.0.is_null()) {
            return false;
        }
        if (GetWindowLongW(hwnd, GWL_EXSTYLE) as u32) & WS_EX_TOOLWINDOW.0 != 0 {
            return false;
        }
        let mut cloaked: u32 = 0;
        let _ = DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED,
            (&mut cloaked as *mut u32).cast(),
            size_of::<u32>() as u32,
        );
        if cloaked != 0 {
            return false;
        }
        GetWindowTextLengthW(hwnd) > 0
    }
}

fn title(hwnd: HWND) -> String {
    unsafe {
        let len = GetWindowTextLengthW(hwnd);
        let mut buf = vec![0u16; len as usize + 1];
        let n = GetWindowTextW(hwnd, &mut buf);
        String::from_utf16_lossy(&buf[..n as usize])
    }
}

fn pid(hwnd: HWND) -> u32 {
    let mut pid = 0u32;
    unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
    pid
}

fn exe_path(pid: u32) -> Option<Vec<u16>> {
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = vec![0u16; 1024];
        let mut len = buf.len() as u32;
        let ok =
            QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len);
        let _ = CloseHandle(h);
        ok.ok()?;
        buf.truncate(len as usize);
        buf.push(0);
        Some(buf)
    }
}

/// The exe's "FileDescription" (e.g. "Google Chrome"), else its file stem.
fn friendly_name(path: &[u16]) -> String {
    let stem = {
        let s = String::from_utf16_lossy(&path[..path.len().saturating_sub(1)]);
        std::path::Path::new(&s)
            .file_stem()
            .map(|x| x.to_string_lossy().into_owned())
            .unwrap_or_default()
    };
    unsafe {
        let p = PCWSTR(path.as_ptr());
        let size = GetFileVersionInfoSizeW(p, None);
        if size == 0 {
            return stem;
        }
        let mut data = vec![0u8; size as usize];
        if GetFileVersionInfoW(p, None, size, data.as_mut_ptr().cast()).is_err() {
            return stem;
        }
        let mut ptr: *mut c_void = std::ptr::null_mut();
        let mut len = 0u32;
        if !VerQueryValueW(
            data.as_ptr().cast(),
            w!("\\VarFileInfo\\Translation"),
            &mut ptr,
            &mut len,
        )
        .as_bool()
            || len < 4
        {
            return stem;
        }
        let lang = *(ptr as *const u16);
        let codepage = *((ptr as *const u16).add(1));
        let key: Vec<u16> = format!("\\StringFileInfo\\{lang:04x}{codepage:04x}\\FileDescription")
            .encode_utf16()
            .chain(Some(0))
            .collect();
        if VerQueryValueW(
            data.as_ptr().cast(),
            PCWSTR(key.as_ptr()),
            &mut ptr,
            &mut len,
        )
        .as_bool()
            && len > 1
        {
            let s = std::slice::from_raw_parts(ptr as *const u16, len as usize - 1);
            let name = String::from_utf16_lossy(s).trim().to_string();
            if !name.is_empty() {
                return name;
            }
        }
        stem
    }
}

pub fn list() -> Vec<AppInfo> {
    let mut windows: Vec<HWND> = Vec::new();
    unsafe {
        let _ = EnumWindows(Some(collect), LPARAM(&mut windows as *mut _ as isize));
    }
    let me = std::process::id();
    let fg = unsafe { GetForegroundWindow() };
    windows
        .into_iter()
        .filter(|&h| pid(h) != me)
        .map(|h| {
            let name = exe_path(pid(h))
                .map(|p| friendly_name(&p))
                .unwrap_or_default();
            let t = title(h);
            AppInfo {
                id: hwnd_id(h),
                name: if name.is_empty() { t.clone() } else { name },
                title: t,
                active: h == fg,
            }
        })
        .collect()
}

pub fn icon(id: &str) -> Option<Vec<u8>> {
    let hwnd = parse_id(id)?;
    let path = exe_path(pid(hwnd))?;
    unsafe {
        let mut path_buf = [0u16; 260];
        let n = path.len().min(path_buf.len());
        path_buf[..n].copy_from_slice(&path[..n]);
        let mut icon = [HICON::default()];
        let got = PrivateExtractIconsW(
            &path_buf,
            0,
            ICON_SIZE as i32,
            ICON_SIZE as i32,
            Some(&mut icon),
            None,
            0,
        );
        if got == 0 || icon[0].is_invalid() {
            return None;
        }
        let png = icon_to_png(icon[0]);
        let _ = DestroyIcon(icon[0]);
        png
    }
}

unsafe fn icon_to_png(icon: HICON) -> Option<Vec<u8>> {
    unsafe {
        let mut info = ICONINFO::default();
        GetIconInfo(icon, &mut info).ok()?;
        let size = ICON_SIZE as i32;
        let mut bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: size,
                biHeight: -size, // top-down
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut pixels = vec![0u8; (size * size * 4) as usize];
        let dc = GetDC(None);
        let lines = GetDIBits(
            dc,
            info.hbmColor,
            0,
            size as u32,
            Some(pixels.as_mut_ptr().cast()),
            &mut bmi,
            DIB_RGB_COLORS,
        );
        ReleaseDC(None, dc);
        let _ = DeleteObject(HGDIOBJ(info.hbmColor.0));
        let _ = DeleteObject(HGDIOBJ(info.hbmMask.0));
        if lines == 0 {
            return None;
        }
        // BGRA -> RGBA; icons without alpha get an opaque alpha channel.
        let has_alpha = pixels.chunks(4).any(|p| p[3] != 0);
        for p in pixels.chunks_mut(4) {
            p.swap(0, 2);
            if !has_alpha {
                p[3] = 255;
            }
        }
        let mut out = Vec::new();
        {
            let mut enc = png::Encoder::new(&mut out, ICON_SIZE, ICON_SIZE);
            enc.set_color(png::ColorType::Rgba);
            enc.set_depth(png::BitDepth::Eight);
            let mut writer = enc.write_header().ok()?;
            writer.write_image_data(&pixels).ok()?;
        }
        Some(out)
    }
}

fn alt_tap() {
    // Windows only lets the foreground process change the foreground window;
    // a synthetic Alt press lifts that restriction for us.
    let key = |flags| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: VK_MENU,
                wScan: 0,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    };
    unsafe {
        SendInput(
            &[key(KEYBD_EVENT_FLAGS(0)), key(KEYEVENTF_KEYUP)],
            size_of::<INPUT>() as i32,
        );
    }
}

fn activate(hwnd: HWND) {
    unsafe {
        if IsIconic(hwnd).as_bool() {
            let _ = ShowWindow(hwnd, SW_RESTORE);
        }
        alt_tap();
        let _ = SetForegroundWindow(hwnd);
    }
}

pub fn action(id: &str, kind: AppActionKind) -> Result<(), String> {
    let hwnd = parse_id(id).ok_or("Unknown window.")?;
    if !unsafe { IsWindowVisible(hwnd) }.as_bool() {
        return Err("This window is no longer open.".into());
    }
    match kind {
        AppActionKind::Activate => activate(hwnd),
        AppActionKind::Fullscreen => unsafe {
            let cmd = if IsZoomed(hwnd).as_bool() {
                SW_RESTORE
            } else {
                SW_MAXIMIZE
            };
            let _ = ShowWindow(hwnd, cmd);
            activate(hwnd);
        },
        AppActionKind::Close => unsafe {
            PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0))
                .map_err(|e| format!("Couldn't close the window: {e}"))?;
        },
        AppActionKind::ForceQuit => unsafe {
            let h = OpenProcess(PROCESS_TERMINATE, false, pid(hwnd)).map_err(|_| {
                "Windows didn't allow ending this app (it may run as administrator).".to_string()
            })?;
            let r = TerminateProcess(h, 1);
            let _ = CloseHandle(h);
            r.map_err(|e| format!("Couldn't end the app: {e}"))?;
        },
    }
    Ok(())
}
