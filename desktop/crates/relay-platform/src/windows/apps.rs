//! Top-level windows (what the taskbar shows): list, icons, activate,
//! maximize, close and kill.

use crate::{AppActionKind, AppInfo, DisplayInfo, ICON_SIZE, MediaAction, place_on};
use std::ffi::c_void;
use std::mem::size_of;
use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute};
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, DIB_RGB_COLORS, DeleteObject, EnumDisplayMonitors, GetDC,
    GetDIBits, GetMonitorInfoW, HDC, HGDIOBJ, HMONITOR, MONITOR_DEFAULTTONEAREST, MONITORINFO,
    MONITORINFOEXW, MonitorFromWindow, ReleaseDC,
};
use windows::Win32::Storage::FileSystem::{
    GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW,
};
use windows::Win32::System::Threading::{
    OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_TERMINATE,
    QueryFullProcessImageNameW, TerminateProcess,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    INPUT, INPUT_0, INPUT_KEYBOARD, KEYBD_EVENT_FLAGS, KEYBDINPUT, KEYEVENTF_EXTENDEDKEY,
    KEYEVENTF_KEYUP, SendInput, VIRTUAL_KEY, VK_MEDIA_NEXT_TRACK, VK_MEDIA_PLAY_PAUSE,
    VK_MEDIA_PREV_TRACK, VK_MENU,
};
use windows::Win32::UI::WindowsAndMessaging::{
    DestroyIcon, EnumWindows, GW_OWNER, GWL_EXSTYLE, GetForegroundWindow, GetIconInfo, GetWindow,
    GetWindowLongW, GetWindowRect, GetWindowTextLengthW, GetWindowTextW, GetWindowThreadProcessId,
    HICON, ICONINFO, IsIconic, IsWindowVisible, IsZoomed, MONITORINFOF_PRIMARY, PostMessageW,
    PrivateExtractIconsW, SW_MAXIMIZE, SW_RESTORE, SWP_NOACTIVATE, SWP_NOZORDER,
    SetForegroundWindow, SetWindowPos, ShowWindow, WM_CLOSE, WS_EX_TOOLWINDOW,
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

pub(crate) fn exe_path(pid: u32) -> Option<Vec<u16>> {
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
pub(crate) fn friendly_name(path: &[u16]) -> String {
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

struct Monitor {
    info: DisplayInfo,
    /// Work area (screen minus taskbar), where windows are placed.
    work: DisplayInfo,
}

unsafe extern "system" fn collect_monitor(
    m: HMONITOR,
    _: HDC,
    _: *mut RECT,
    lparam: LPARAM,
) -> BOOL {
    let out = unsafe { &mut *(lparam.0 as *mut Vec<HMONITOR>) };
    out.push(m);
    BOOL(1)
}

fn rect_display(id: &str, name: &str, primary: bool, r: RECT) -> DisplayInfo {
    DisplayInfo {
        id: id.to_string(),
        name: name.to_string(),
        primary,
        x: r.left,
        y: r.top,
        width: r.right - r.left,
        height: r.bottom - r.top,
    }
}

fn monitor(m: HMONITOR) -> Option<Monitor> {
    let mut info = MONITORINFOEXW {
        monitorInfo: MONITORINFO {
            cbSize: size_of::<MONITORINFOEXW>() as u32,
            ..Default::default()
        },
        ..Default::default()
    };
    unsafe {
        GetMonitorInfoW(m, &mut info.monitorInfo as *mut MONITORINFO)
            .ok()
            .ok()?
    };
    let end = info
        .szDevice
        .iter()
        .position(|&c| c == 0)
        .unwrap_or(info.szDevice.len());
    let id = String::from_utf16_lossy(&info.szDevice[..end]);
    let primary = info.monitorInfo.dwFlags & MONITORINFOF_PRIMARY != 0;
    Some(Monitor {
        info: rect_display(&id, "", primary, info.monitorInfo.rcMonitor),
        work: rect_display(&id, "", primary, info.monitorInfo.rcWork),
    })
}

fn monitors() -> Vec<Monitor> {
    let mut handles: Vec<HMONITOR> = Vec::new();
    unsafe {
        let _ = EnumDisplayMonitors(
            None,
            None,
            Some(collect_monitor),
            LPARAM(&mut handles as *mut _ as isize),
        );
    }
    let mut list: Vec<Monitor> = handles.into_iter().filter_map(monitor).collect();
    // Primary first, then left to right.
    list.sort_by_key(|m| (!m.info.primary, m.info.x, m.info.y));
    let many = list.len() > 1;
    for (i, m) in list.iter_mut().enumerate() {
        m.info.name = match (i, many) {
            (0, false) => "Display".to_string(),
            (0, true) => "Display 1 (main)".to_string(),
            _ => format!("Display {}", i + 1),
        };
    }
    list
}

pub fn displays() -> Vec<DisplayInfo> {
    monitors().into_iter().map(|m| m.info).collect()
}

fn window_monitor_id(hwnd: HWND) -> String {
    let m = unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) };
    monitor(m).map(|m| m.info.id).unwrap_or_default()
}

fn move_to(hwnd: HWND, target: &str) -> Result<(), String> {
    let all = monitors();
    let to = all
        .iter()
        .find(|m| m.info.id == target)
        .ok_or("That display is no longer connected.")?;
    let from_id = window_monitor_id(hwnd);
    let from = all
        .iter()
        .find(|m| m.info.id == from_id)
        .ok_or("Couldn't find the window's display.")?;
    unsafe {
        let maximized = IsZoomed(hwnd).as_bool();
        if maximized || IsIconic(hwnd).as_bool() {
            let _ = ShowWindow(hwnd, SW_RESTORE);
        }
        let mut r = RECT::default();
        GetWindowRect(hwnd, &mut r).map_err(|e| e.to_string())?;
        let (x, y, w, h) = place_on(
            &from.work,
            &to.work,
            f64::from(r.left),
            f64::from(r.top),
            f64::from(r.right - r.left),
            f64::from(r.bottom - r.top),
        );
        SetWindowPos(
            hwnd,
            None,
            x as i32,
            y as i32,
            w as i32,
            h as i32,
            SWP_NOZORDER | SWP_NOACTIVATE,
        )
        .map_err(|e| format!("Couldn't move the window: {e}"))?;
        if maximized {
            let _ = ShowWindow(hwnd, SW_MAXIMIZE);
        }
    }
    activate(hwnd);
    Ok(())
}

pub fn media(action: MediaAction) {
    let vk = match action {
        MediaAction::PlayPause => VK_MEDIA_PLAY_PAUSE,
        MediaAction::Next => VK_MEDIA_NEXT_TRACK,
        MediaAction::Previous => VK_MEDIA_PREV_TRACK,
    };
    send_keys(
        vk,
        &[
            KEYEVENTF_EXTENDEDKEY,
            KEYEVENTF_EXTENDEDKEY | KEYEVENTF_KEYUP,
        ],
    );
}

fn send_keys(vk: VIRTUAL_KEY, flags: &[KEYBD_EVENT_FLAGS]) {
    let inputs: Vec<INPUT> = flags
        .iter()
        .map(|&f| INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: vk,
                    wScan: 0,
                    dwFlags: f,
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        })
        .collect();
    unsafe {
        SendInput(&inputs, size_of::<INPUT>() as i32);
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
                display_id: window_monitor_id(h),
            }
        })
        .collect()
}

pub fn icon(id: &str) -> Option<Vec<u8>> {
    let hwnd = parse_id(id)?;
    exe_icon(&exe_path(pid(hwnd))?)
}

/// The exe's icon as an [`ICON_SIZE`]² PNG; `path` is NUL-terminated UTF-16.
pub(crate) fn exe_icon(path: &[u16]) -> Option<Vec<u8>> {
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
        bgra_to_png(pixels)
    }
}

/// [`ICON_SIZE`]² BGRA pixels to PNG; icons without alpha become opaque.
pub(crate) fn bgra_to_png(mut pixels: Vec<u8>) -> Option<Vec<u8>> {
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

fn alt_tap() {
    // Windows only lets the foreground process change the foreground window;
    // a synthetic Alt press lifts that restriction for us.
    send_keys(VK_MENU, &[KEYBD_EVENT_FLAGS(0), KEYEVENTF_KEYUP]);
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
        AppActionKind::MoveToDisplay(target) => move_to(hwnd, &target)?,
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
