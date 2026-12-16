//! Sleep, lock, restart, shut down and friends.

use crate::PowerAction;
use std::os::windows::process::CommandExt;
use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::System::Power::SetSuspendState;
use windows::Win32::System::Shutdown::LockWorkStation;
use windows::Win32::UI::WindowsAndMessaging::{
    HWND_BROADCAST, PostMessageW, SC_MONITORPOWER, WM_SYSCOMMAND,
};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// shutdown.exe asks apps to close, like the Start menu does.
fn shutdown(args: &[&str]) -> Result<(), String> {
    let status = std::process::Command::new("shutdown")
        .args(args)
        .creation_flags(CREATE_NO_WINDOW)
        .status()
        .map_err(|e| e.to_string())?;
    if status.success() {
        Ok(())
    } else {
        Err("Windows refused.".into())
    }
}

pub fn power(action: PowerAction) -> Result<(), String> {
    unsafe {
        match action {
            PowerAction::Sleep => {
                if SetSuspendState(0, 0, 0) != 0 {
                    Ok(())
                } else {
                    Err("This PC can't sleep right now.".into())
                }
            }
            PowerAction::Lock => LockWorkStation().map_err(|e| e.to_string()),
            PowerAction::DisplayOff => PostMessageW(
                Some(HWND_BROADCAST),
                WM_SYSCOMMAND,
                WPARAM(SC_MONITORPOWER as usize),
                LPARAM(2),
            )
            .map_err(|e| e.to_string()),
            PowerAction::Restart => shutdown(&["/r", "/t", "0"]),
            PowerAction::ShutDown => shutdown(&["/s", "/t", "0"]),
            PowerAction::SignOut => shutdown(&["/l"]),
        }
    }
}
