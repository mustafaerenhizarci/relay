//! macOS Accessibility permission (required to post input events).

use core_foundation::base::TCFType;
use core_foundation::boolean::CFBoolean;
use core_foundation::dictionary::CFDictionary;
use core_foundation::string::{CFString, CFStringRef};

#[link(name = "ApplicationServices", kind = "framework")]
unsafe extern "C" {
    fn AXIsProcessTrusted() -> bool;
    fn AXIsProcessTrustedWithOptions(options: core_foundation::dictionary::CFDictionaryRef)
    -> bool;
    static kAXTrustedCheckOptionPrompt: CFStringRef;
}

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGPreflightScreenCaptureAccess() -> bool;
    fn CGRequestScreenCaptureAccess() -> bool;
}

/// Screen Recording permission (needed to show the screen on the phone).
pub fn can_capture_screen() -> bool {
    unsafe { CGPreflightScreenCaptureAccess() }
}

/// Asks once with the system prompt, then opens the Screen Recording pane.
pub fn request_screen_capture() {
    if unsafe { CGRequestScreenCaptureAccess() } {
        return;
    }
    let _ = std::process::Command::new("open")
        .arg("x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture")
        .spawn();
}

pub fn is_trusted() -> bool {
    unsafe { AXIsProcessTrusted() }
}

/// Shows the system prompt and opens the Accessibility pane.
///
/// macOS stores the code signature it saw when access was granted. An entry
/// left over from a differently signed build (e.g. an ad-hoc signed 0.1.x)
/// still shows as switched on but never matches this binary, and toggling it
/// doesn't refresh it. So when we're not trusted we first drop our own entry;
/// the prompt below then adds a fresh one that the user only has to turn on.
pub fn prompt() {
    reset_stale_entry();
    unsafe {
        let key = CFString::wrap_under_get_rule(kAXTrustedCheckOptionPrompt);
        let opts = CFDictionary::from_CFType_pairs(&[(key, CFBoolean::true_value())]);
        AXIsProcessTrustedWithOptions(opts.as_concrete_TypeRef());
    }
    let _ = std::process::Command::new("open")
        .arg("x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility")
        .spawn();
}

fn reset_stale_entry() {
    let Some(bundle_id) = bundle_id() else {
        return; // not running from an app bundle (development build)
    };
    let _ = std::process::Command::new("/usr/bin/tccutil")
        .args(["reset", "Accessibility", &bundle_id])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status();
}

/// CFBundleIdentifier of the enclosing .app, if any.
fn bundle_id() -> Option<String> {
    let exe = std::env::current_exe().ok()?;
    let contents = exe.parent()?.parent()?; // Relay.app/Contents/MacOS/relay
    if contents.file_name()? != "Contents" {
        return None;
    }
    let plist = std::fs::read_to_string(contents.join("Info.plist")).ok()?;
    let key = plist.find("<key>CFBundleIdentifier</key>")?;
    let rest = &plist[key..];
    let start = rest.find("<string>")? + "<string>".len();
    let end = rest[start..].find("</string>")?;
    Some(rest[start..start + end].trim().to_string())
}
