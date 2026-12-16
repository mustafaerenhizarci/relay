//! Installed apps (the .app bundles in the Applications folders).

use crate::InstalledApp;
use objc2_app_kit::NSWorkspace;
use objc2_foundation::NSString;
use std::path::{Path, PathBuf};

fn roots() -> Vec<PathBuf> {
    let mut roots: Vec<PathBuf> = [
        "/Applications",
        "/Applications/Utilities",
        "/System/Applications",
        "/System/Applications/Utilities",
    ]
    .iter()
    .map(PathBuf::from)
    .collect();
    if let Some(home) = std::env::var_os("HOME") {
        roots.push(Path::new(&home).join("Applications"));
    }
    roots
}

fn is_app(p: &Path) -> bool {
    p.extension().is_some_and(|e| e == "app")
}

/// Apps in the Applications folders (and one level of subfolders), by name.
pub fn installed() -> Vec<InstalledApp> {
    let mut apps: Vec<InstalledApp> = Vec::new();
    let mut add = |path: PathBuf| {
        let name = path.file_stem().map(|s| s.to_string_lossy().into_owned());
        if let Some(name) = name
            && !apps.iter().any(|a| a.name == name)
        {
            apps.push(InstalledApp {
                id: path.to_string_lossy().into_owned(),
                name,
            });
        }
    };
    for root in roots() {
        let Ok(entries) = std::fs::read_dir(&root) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if is_app(&path) {
                add(path);
            } else if path.is_dir() && root.ends_with("Applications") {
                // e.g. /Applications/Adobe Photoshop 2026/Adobe Photoshop 2026.app
                if let Ok(inner) = std::fs::read_dir(&path) {
                    inner
                        .flatten()
                        .map(|e| e.path())
                        .filter(|p| is_app(p))
                        .for_each(&mut add);
                }
            }
        }
    }
    apps.sort_by_key(|a| a.name.to_lowercase());
    apps
}

/// Only paths we listed ourselves are accepted from the phone.
fn known(id: &str) -> bool {
    let path = Path::new(id);
    is_app(path)
        && !id.contains("/../")
        && roots().iter().any(|r| path.starts_with(r))
        && path.exists()
}

pub fn icon(id: &str) -> Option<Vec<u8>> {
    if !known(id) {
        return None;
    }
    let image = NSWorkspace::sharedWorkspace().iconForFile(&NSString::from_str(id));
    super::apps::render_png(&image)
}

pub fn launch(id: &str) -> Result<(), String> {
    if !known(id) {
        return Err("That app isn't installed any more.".into());
    }
    let status = std::process::Command::new("/usr/bin/open")
        .arg(id)
        .status()
        .map_err(|e| e.to_string())?;
    if status.success() {
        Ok(())
    } else {
        Err("macOS couldn't open the app.".into())
    }
}
