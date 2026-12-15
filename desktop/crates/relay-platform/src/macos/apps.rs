//! Running apps: list via NSWorkspace, act via NSRunningApplication and the
//! Accessibility API (raise / un-minimize / fullscreen windows).

use crate::{AppActionKind, AppInfo, ICON_SIZE};
use core_foundation::base::{CFType, CFTypeRef, TCFType};
use core_foundation::boolean::CFBoolean;
use core_foundation::string::{CFString, CFStringRef};
use objc2::AnyThread;
use objc2::rc::Retained;
use objc2_app_kit::{
    NSApplicationActivationOptions, NSApplicationActivationPolicy, NSBitmapImageFileType,
    NSBitmapImageRep, NSCompositingOperation, NSDeviceRGBColorSpace, NSGraphicsContext,
    NSRunningApplication, NSWorkspace,
};
use objc2_foundation::{NSDictionary, NSPoint, NSRect, NSSize};
use std::ffi::c_void;

type AXUIElementRef = *const c_void;

#[link(name = "ApplicationServices", kind = "framework")]
unsafe extern "C" {
    fn AXUIElementCreateApplication(pid: i32) -> AXUIElementRef;
    fn AXUIElementCopyAttributeValue(
        element: AXUIElementRef,
        attribute: CFStringRef,
        value: *mut CFTypeRef,
    ) -> i32;
    fn AXUIElementSetAttributeValue(
        element: AXUIElementRef,
        attribute: CFStringRef,
        value: CFTypeRef,
    ) -> i32;
    fn AXUIElementPerformAction(element: AXUIElementRef, action: CFStringRef) -> i32;
}

/// An owned AXUIElement (released on drop).
struct Ax(CFType);

impl Ax {
    fn app(pid: i32) -> Option<Ax> {
        let r = unsafe { AXUIElementCreateApplication(pid) };
        (!r.is_null()).then(|| Ax(unsafe { CFType::wrap_under_create_rule(r) }))
    }

    fn raw(&self) -> AXUIElementRef {
        self.0.as_CFTypeRef()
    }

    fn get(&self, attr: &str) -> Option<CFType> {
        let mut value: CFTypeRef = std::ptr::null();
        let name = CFString::new(attr);
        let err = unsafe {
            AXUIElementCopyAttributeValue(self.raw(), name.as_concrete_TypeRef(), &mut value)
        };
        (err == 0 && !value.is_null()).then(|| unsafe { CFType::wrap_under_create_rule(value) })
    }

    fn get_bool(&self, attr: &str) -> Option<bool> {
        self.get(attr)?.downcast::<CFBoolean>().map(bool::from)
    }

    fn set_bool(&self, attr: &str, value: bool) -> bool {
        let name = CFString::new(attr);
        let v = if value {
            CFBoolean::true_value()
        } else {
            CFBoolean::false_value()
        };
        unsafe {
            AXUIElementSetAttributeValue(self.raw(), name.as_concrete_TypeRef(), v.as_CFTypeRef())
                == 0
        }
    }

    fn perform(&self, action: &str) -> bool {
        let name = CFString::new(action);
        unsafe { AXUIElementPerformAction(self.raw(), name.as_concrete_TypeRef()) == 0 }
    }

    /// The app's main (or focused, or first) window.
    fn main_window(&self) -> Option<Ax> {
        for attr in ["AXMainWindow", "AXFocusedWindow"] {
            if let Some(w) = self.get(attr) {
                return Some(Ax(w));
            }
        }
        let windows = self.get("AXWindows")?;
        let array = windows.downcast::<core_foundation::array::CFArray>()?;
        let first = array.get(0)?;
        Some(Ax(unsafe { CFType::wrap_under_get_rule(*first) }))
    }
}

fn regular_apps() -> Vec<Retained<NSRunningApplication>> {
    let workspace = NSWorkspace::sharedWorkspace();
    workspace
        .runningApplications()
        .iter()
        .filter(|a| a.activationPolicy() == NSApplicationActivationPolicy::Regular)
        .filter(|a| a.processIdentifier() != std::process::id() as i32)
        .collect()
}

fn find(id: &str) -> Option<Retained<NSRunningApplication>> {
    let pid: i32 = id.strip_prefix("pid:")?.parse().ok()?;
    NSRunningApplication::runningApplicationWithProcessIdentifier(pid)
}

pub fn list() -> Vec<AppInfo> {
    let mut apps: Vec<AppInfo> = regular_apps()
        .iter()
        .map(|a| AppInfo {
            id: format!("pid:{}", a.processIdentifier()),
            name: a
                .localizedName()
                .map(|n| n.to_string())
                .unwrap_or_else(|| "App".into()),
            title: String::new(),
            active: a.isActive(),
        })
        .collect();
    apps.sort_by(|a, b| {
        b.active
            .cmp(&a.active)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    apps
}

pub fn icon(id: &str) -> Option<Vec<u8>> {
    let app = find(id)?;
    let image = app.icon()?;
    let size = ICON_SIZE as isize;
    unsafe {
        let rep = NSBitmapImageRep::initWithBitmapDataPlanes_pixelsWide_pixelsHigh_bitsPerSample_samplesPerPixel_hasAlpha_isPlanar_colorSpaceName_bytesPerRow_bitsPerPixel(
            NSBitmapImageRep::alloc(),
            std::ptr::null_mut(),
            size,
            size,
            8,
            4,
            true,
            false,
            NSDeviceRGBColorSpace,
            0,
            0,
        )?;
        let context = NSGraphicsContext::graphicsContextWithBitmapImageRep(&rep)?;
        NSGraphicsContext::saveGraphicsState_class();
        NSGraphicsContext::setCurrentContext(Some(&context));
        let rect = NSRect::new(
            NSPoint::new(0.0, 0.0),
            NSSize::new(size as f64, size as f64),
        );
        image.drawInRect_fromRect_operation_fraction(
            rect,
            NSRect::ZERO,
            NSCompositingOperation::Copy,
            1.0,
        );
        context.flushGraphics();
        NSGraphicsContext::restoreGraphicsState_class();
        let data = rep
            .representationUsingType_properties(NSBitmapImageFileType::PNG, &NSDictionary::new())?;
        Some(data.to_vec())
    }
}

pub fn action(id: &str, kind: AppActionKind) -> Result<(), String> {
    let app = find(id).ok_or("This app is no longer running.")?;
    let pid = app.processIdentifier();
    match kind {
        AppActionKind::Activate => {
            activate(&app, pid);
            Ok(())
        }
        AppActionKind::Fullscreen => {
            activate(&app, pid);
            let window = Ax::app(pid)
                .and_then(|a| a.main_window())
                .ok_or("This app has no window to make fullscreen.")?;
            let current = window.get_bool("AXFullScreen").unwrap_or(false);
            if window.set_bool("AXFullScreen", !current) {
                Ok(())
            } else {
                Err("This app doesn't support fullscreen.".into())
            }
        }
        AppActionKind::Close => {
            if app.terminate() {
                Ok(())
            } else {
                Err("The app refused to quit.".into())
            }
        }
        AppActionKind::ForceQuit => {
            if app.forceTerminate() {
                Ok(())
            } else {
                Err("Couldn't force quit the app.".into())
            }
        }
    }
}

fn activate(app: &NSRunningApplication, pid: i32) {
    app.unhide();
    #[allow(deprecated)]
    app.activateWithOptions(NSApplicationActivationOptions::ActivateAllWindows);
    if let Some(ax) = Ax::app(pid) {
        ax.set_bool("AXFrontmost", true);
        if let Some(window) = ax.main_window() {
            if window.get_bool("AXMinimized") == Some(true) {
                window.set_bool("AXMinimized", false);
            }
            window.perform("AXRaise");
        }
    }
}
