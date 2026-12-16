//! Running apps: list via NSWorkspace, act via NSRunningApplication and the
//! Accessibility API (raise / un-minimize / fullscreen windows).

use crate::{AppActionKind, AppInfo, DisplayInfo, ICON_SIZE, display_for_rect, place_on};
use core_foundation::base::{CFType, CFTypeRef, TCFType};
use core_foundation::boolean::CFBoolean;
use core_foundation::string::{CFString, CFStringRef};
use core_graphics::display::CGDisplay;
use core_graphics::geometry::{CGPoint, CGSize};
use objc2::AnyThread;
use objc2::rc::Retained;
use objc2_app_kit::{
    NSApplicationActivationOptions, NSApplicationActivationPolicy, NSBitmapImageFileType,
    NSBitmapImageRep, NSCompositingOperation, NSDeviceRGBColorSpace, NSGraphicsContext, NSImage,
    NSRunningApplication, NSWorkspace,
};
use objc2_foundation::{NSDictionary, NSPoint, NSRect, NSSize};
use std::ffi::c_void;
use std::time::Duration;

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
    fn AXUIElementSetMessagingTimeout(element: AXUIElementRef, seconds: f32) -> i32;
    fn AXValueCreate(kind: u32, value: *const c_void) -> CFTypeRef;
    fn AXValueGetValue(value: CFTypeRef, kind: u32, out: *mut c_void) -> bool;
}

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGGetOnlineDisplayList(max: u32, displays: *mut u32, count: *mut u32) -> i32;
    fn CGDisplayMirrorsDisplay(display: u32) -> u32;
}

/// Online displays, including sleeping ones (the "active" list is empty while
/// the screens sleep), minus mirrors.
fn online_displays() -> Vec<u32> {
    let mut ids = [0u32; 16];
    let mut count = 0u32;
    if unsafe { CGGetOnlineDisplayList(ids.len() as u32, ids.as_mut_ptr(), &mut count) } != 0 {
        return Vec::new();
    }
    ids[..count as usize]
        .iter()
        .copied()
        .filter(|&id| unsafe { CGDisplayMirrorsDisplay(id) } == 0)
        .collect()
}

const AX_VALUE_CG_POINT: u32 = 1;
const AX_VALUE_CG_SIZE: u32 = 2;

/// An owned AXUIElement (released on drop).
struct Ax(CFType);

impl Ax {
    fn app(pid: i32) -> Option<Ax> {
        let r = unsafe { AXUIElementCreateApplication(pid) };
        if r.is_null() {
            return None;
        }
        // A hung app would otherwise block every call for ~6 s.
        unsafe { AXUIElementSetMessagingTimeout(r, 0.3) };
        Some(Ax(unsafe { CFType::wrap_under_create_rule(r) }))
    }

    fn get_value<T: Default>(&self, attr: &str, kind: u32) -> Option<T> {
        let v = self.get(attr)?;
        let mut out = T::default();
        let ok = unsafe { AXValueGetValue(v.as_CFTypeRef(), kind, (&mut out as *mut T).cast()) };
        ok.then_some(out)
    }

    fn set_value<T>(&self, attr: &str, kind: u32, value: &T) -> bool {
        let v = unsafe { AXValueCreate(kind, (value as *const T).cast()) };
        if v.is_null() {
            return false;
        }
        let v = unsafe { CFType::wrap_under_create_rule(v) };
        let name = CFString::new(attr);
        unsafe {
            AXUIElementSetAttributeValue(self.raw(), name.as_concrete_TypeRef(), v.as_CFTypeRef())
                == 0
        }
    }

    /// Window frame (x, y, w, h) in global top-left-origin coordinates.
    fn frame(&self) -> Option<(f64, f64, f64, f64)> {
        let p: Point = self.get_value("AXPosition", AX_VALUE_CG_POINT)?;
        let s: Size = self.get_value("AXSize", AX_VALUE_CG_SIZE)?;
        Some((p.0.x, p.0.y, s.0.width, s.0.height))
    }

    fn set_frame(&self, x: f64, y: f64, w: f64, h: f64) {
        let point = CGPoint::new(x, y);
        let size = CGSize::new(w, h);
        // Position first so the new size fits, then size, then position again
        // because some apps clamp the origin while resizing.
        self.set_value("AXPosition", AX_VALUE_CG_POINT, &point);
        self.set_value("AXSize", AX_VALUE_CG_SIZE, &size);
        self.set_value("AXPosition", AX_VALUE_CG_POINT, &point);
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

struct Point(CGPoint);
impl Default for Point {
    fn default() -> Self {
        Point(CGPoint::new(0.0, 0.0))
    }
}
struct Size(CGSize);
impl Default for Size {
    fn default() -> Self {
        Size(CGSize::new(0.0, 0.0))
    }
}

pub fn displays() -> Vec<DisplayInfo> {
    let main = CGDisplay::main().id;
    let mut ids = online_displays();
    ids.sort_by_key(|&id| (id != main, id));
    let externals = ids
        .iter()
        .filter(|&&id| !CGDisplay::new(id).is_builtin())
        .count();
    let mut n = 0;
    ids.iter()
        .map(|&id| {
            let d = CGDisplay::new(id);
            let b = d.bounds();
            let name = if d.is_builtin() {
                "Built-in display".to_string()
            } else if externals == 1 {
                "External display".to_string()
            } else {
                n += 1;
                format!("External display {n}")
            };
            DisplayInfo {
                id: id.to_string(),
                name,
                primary: id == main,
                x: b.origin.x.round() as i32,
                y: b.origin.y.round() as i32,
                width: b.size.width.round() as i32,
                height: b.size.height.round() as i32,
            }
        })
        .collect()
}

/// Pixels per point of a display (2 on Retina).
pub(crate) fn backing_scale(id: u32) -> f64 {
    let d = CGDisplay::new(id);
    let points = d.bounds().size.width;
    let pixels = d
        .display_mode()
        .map(|m| m.pixel_width() as f64)
        .unwrap_or(points);
    if points > 0.0 { pixels / points } else { 1.0 }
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
    let screens = displays();
    let multi = screens.len() > 1;
    let mut apps: Vec<AppInfo> = regular_apps()
        .iter()
        .map(|a| AppInfo {
            // Only worth the Accessibility round-trips with several screens.
            display_id: if multi {
                Ax::app(a.processIdentifier())
                    .and_then(|ax| ax.main_window())
                    .and_then(|w| w.frame())
                    .and_then(|(x, y, w, h)| display_for_rect(&screens, x, y, w, h))
                    .map(|d| d.id.clone())
                    .unwrap_or_default()
            } else {
                screens.first().map(|d| d.id.clone()).unwrap_or_default()
            },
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
    render_png(&*app.icon()?)
}

/// Draws an image into an [`ICON_SIZE`]² PNG.
pub(crate) fn render_png(image: &NSImage) -> Option<Vec<u8>> {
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
        AppActionKind::MoveToDisplay(target) => {
            let screens = displays();
            let to = screens
                .iter()
                .find(|d| d.id == target)
                .ok_or("That display is no longer connected.")?;
            let window = Ax::app(pid)
                .and_then(|a| a.main_window())
                .ok_or("This app has no window to move.")?;
            let fullscreen = window.get_bool("AXFullScreen") == Some(true);
            if fullscreen {
                // Fullscreen windows live in their own Space and can't be moved.
                window.set_bool("AXFullScreen", false);
                std::thread::sleep(Duration::from_millis(900));
            }
            let (x, y, w, h) = window
                .frame()
                .ok_or("Couldn't read the window's position.")?;
            let from = display_for_rect(&screens, x, y, w, h)
                .ok_or("Couldn't find the window's display.")?;
            let (x2, y2, w2, h2) = place_on(from, to, x, y, w, h);
            window.set_frame(x2, y2, w2, h2);
            if fullscreen {
                std::thread::sleep(Duration::from_millis(300));
                window.set_bool("AXFullScreen", true);
            }
            activate(&app, pid);
            Ok(())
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
