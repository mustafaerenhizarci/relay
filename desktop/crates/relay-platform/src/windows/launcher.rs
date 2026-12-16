//! Installed apps: the Start menu's shortcuts.

use crate::{ICON_SIZE, InstalledApp};
use std::ffi::c_void;
use std::mem::size_of;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS,
    DeleteDC, DeleteObject, GdiFlush, HGDIOBJ, SelectObject,
};
use windows::Win32::Storage::FileSystem::FILE_FLAGS_AND_ATTRIBUTES;
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
use windows::Win32::UI::Controls::{IImageList, ILD_TRANSPARENT};
use windows::Win32::UI::Shell::{
    SHFILEINFOW, SHGFI_SYSICONINDEX, SHGetFileInfoW, SHGetImageList, SHIL_JUMBO, ShellExecuteW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    DI_NORMAL, DestroyIcon, DrawIconEx, HICON, SW_SHOWNORMAL,
};
use windows::core::{PCWSTR, w};

fn roots() -> Vec<PathBuf> {
    ["APPDATA", "PROGRAMDATA"]
        .iter()
        .filter_map(std::env::var_os)
        .map(|base| Path::new(&base).join(r"Microsoft\Windows\Start Menu\Programs"))
        .collect()
}

fn is_link(p: &Path) -> bool {
    p.extension().is_some_and(|e| e.eq_ignore_ascii_case("lnk"))
}

fn walk(dir: &Path, depth: u32, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for path in entries.flatten().map(|e| e.path()) {
        if path.is_dir() {
            if depth < 3 {
                walk(&path, depth + 1, out);
            }
        } else if is_link(&path) {
            out.push(path);
        }
    }
}

pub fn installed() -> Vec<InstalledApp> {
    let mut links = Vec::new();
    for root in roots() {
        walk(&root, 0, &mut links);
    }
    let mut apps: Vec<InstalledApp> = Vec::new();
    for path in links {
        let Some(name) = path.file_stem().map(|s| s.to_string_lossy().into_owned()) else {
            continue;
        };
        let lower = name.to_lowercase();
        if lower.contains("uninstall")
            || lower.contains("readme")
            || apps.iter().any(|a| a.name == name)
        {
            continue;
        }
        apps.push(InstalledApp {
            id: path.to_string_lossy().into_owned(),
            name,
        });
    }
    apps.sort_by_key(|a| a.name.to_lowercase());
    apps
}

/// Only shortcuts we listed ourselves are accepted from the phone.
fn known(id: &str) -> bool {
    let path = Path::new(id);
    is_link(path)
        && !id.contains("..")
        && roots().iter().any(|r| path.starts_with(r))
        && path.exists()
}

fn wide(s: &str) -> Vec<u16> {
    std::ffi::OsStr::new(s).encode_wide().chain([0]).collect()
}

pub fn icon(id: &str) -> Option<Vec<u8>> {
    if !known(id) {
        return None;
    }
    let path = wide(id);
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let mut info = SHFILEINFOW::default();
        let ok = SHGetFileInfoW(
            PCWSTR(path.as_ptr()),
            FILE_FLAGS_AND_ATTRIBUTES(0),
            Some(&mut info),
            size_of::<SHFILEINFOW>() as u32,
            SHGFI_SYSICONINDEX,
        );
        if ok == 0 {
            return None;
        }
        let list: IImageList = SHGetImageList(SHIL_JUMBO as i32).ok()?;
        let icon = list.GetIcon(info.iIcon, ILD_TRANSPARENT.0).ok()?;
        let png = draw(icon);
        let _ = DestroyIcon(icon);
        png
    }
}

/// Renders an icon of any size into an [`ICON_SIZE`]² PNG.
unsafe fn draw(icon: HICON) -> Option<Vec<u8>> {
    let size = ICON_SIZE as i32;
    let bmi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: size,
            biHeight: -size,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    unsafe {
        let dc = CreateCompatibleDC(None);
        let mut bits: *mut c_void = std::ptr::null_mut();
        let Ok(bitmap) = CreateDIBSection(Some(dc), &bmi, DIB_RGB_COLORS, &mut bits, None, 0)
        else {
            let _ = DeleteDC(dc);
            return None;
        };
        let old = SelectObject(dc, HGDIOBJ(bitmap.0));
        let drawn = DrawIconEx(dc, 0, 0, icon, size, size, 0, None, DI_NORMAL).is_ok();
        let _ = GdiFlush();
        let pixels = (drawn && !bits.is_null()).then(|| {
            std::slice::from_raw_parts(bits as *const u8, (size * size * 4) as usize).to_vec()
        });
        SelectObject(dc, old);
        let _ = DeleteObject(HGDIOBJ(bitmap.0));
        let _ = DeleteDC(dc);
        super::apps::bgra_to_png(pixels?)
    }
}

pub fn launch(id: &str) -> Result<(), String> {
    if !known(id) {
        return Err("That app isn't installed any more.".into());
    }
    let path = wide(id);
    let result = unsafe {
        ShellExecuteW(
            None,
            w!("open"),
            PCWSTR(path.as_ptr()),
            None,
            None,
            SW_SHOWNORMAL,
        )
    };
    if result.0 as isize > 32 {
        Ok(())
    } else {
        Err("Windows couldn't open the app.".into())
    }
}
