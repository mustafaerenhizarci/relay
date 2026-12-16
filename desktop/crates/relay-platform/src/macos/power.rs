//! Sleep, restart, shut down and friends.

use crate::PowerAction;
use std::process::Command;

fn run(program: &str, args: &[&str]) -> Result<(), String> {
    let out = Command::new(program)
        .args(args)
        .output()
        .map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}

/// Asks loginwindow directly: no confirmation dialog, apps can still
/// object (unsaved documents), like choosing it from the Apple menu.
fn loginwindow(event: &str) -> Result<(), String> {
    run(
        "/usr/bin/osascript",
        &[
            "-e",
            &format!("tell application \"loginwindow\" to «event aevt{event}»"),
        ],
    )
}

/// Lock is done by the caller (Ctrl+Cmd+Q needs the input injector).
pub fn power(action: PowerAction) -> Result<(), String> {
    match action {
        PowerAction::Sleep => run("/usr/bin/pmset", &["sleepnow"]),
        PowerAction::DisplayOff => run("/usr/bin/pmset", &["displaysleepnow"]),
        PowerAction::Restart => loginwindow("rrst"),
        PowerAction::ShutDown => loginwindow("rsdn"),
        PowerAction::SignOut => loginwindow("rlgo"),
        PowerAction::Lock => Ok(()),
    }
}
