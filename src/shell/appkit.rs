//! The few AppKit calls winit does not cover. Main thread only.

use objc2::ffi::class_addMethod;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Bool, Imp, Sel};
use objc2::{MainThreadMarker, sel};
use objc2_app_kit::{
    NSApplication, NSApplicationActivationPolicy, NSColorSpace, NSFont, NSFontWeightRegular, NSStatusItem, NSView,
    NSViewLayerContentsRedrawPolicy,
};
use objc2_foundation::{NSPoint, NSRect, NSSize};
use std::sync::OnceLock;
use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use winit::window::Window;

fn app() -> Retained<NSApplication> {
    let mtm = MainThreadMarker::new().expect("AppKit is main thread only");
    NSApplication::sharedApplication(mtm)
}

/// Be an ordinary app: Dock icon, app menu, frontmost.
pub fn come_forward() {
    let app = app();
    app.setActivationPolicy(NSApplicationActivationPolicy::Regular);
    app.unhide(None);
    // The replacement, `activate`, needs macOS 14.
    #[allow(deprecated)]
    app.activateIgnoringOtherApps(true);
}

/// Live in the menu bar only, and give the focus back to whichever app had it.
pub fn step_back() {
    let app = app();
    app.hide(None);
    app.setActivationPolicy(NSApplicationActivationPolicy::Accessory);
}

type Reopen = Box<dyn Fn() + Send + Sync>;
static REOPEN: OnceLock<Reopen> = OnceLock::new();

/// Calls `f` when the user opens the app while it is already running, by
/// clicking it in the Dock or Finder. winit's app delegate has no hook for this,
/// so the method is added to its class.
pub fn on_reopen(f: impl Fn() + Send + Sync + 'static) {
    if REOPEN.set(Box::new(f)).is_err() {
        return;
    }
    let app = app();
    let Some(delegate) = app.delegate() else {
        return;
    };

    extern "C-unwind" fn should_handle_reopen(
        _delegate: *const AnyObject,
        _sel: Sel,
        _app: *const AnyObject,
        _has_visible_windows: Bool,
    ) -> Bool {
        if let Some(reopen) = REOPEN.get() {
            reopen();
        }
        Bool::NO
    }

    // `BOOL applicationShouldHandleReopen:(id) hasVisibleWindows:(BOOL)`
    #[cfg(target_arch = "aarch64")]
    let types = c"B@:@B";
    #[cfg(not(target_arch = "aarch64"))]
    let types = c"c@:@c";
    let object: &AnyObject = (*delegate).as_ref();
    // SAFETY: the function matches both the type string and the documented
    // signature of the method, and classes are never deallocated.
    unsafe {
        let imp = std::mem::transmute::<extern "C-unwind" fn(*const AnyObject, Sel, *const AnyObject, Bool) -> Bool, Imp>(
            should_handle_reopen,
        );
        class_addMethod(
            std::ptr::from_ref(object.class()).cast_mut(),
            sel!(applicationShouldHandleReopen:hasVisibleWindows:),
            imp,
            types.as_ptr(),
        );
    }
    // AppKit may note what a delegate responds to when it is set, so set it again.
    app.setDelegate(None);
    app.setDelegate(Some(&delegate));
}

fn ns_view(window: &Window) -> Option<Retained<NSView>> {
    let RawWindowHandle::AppKit(handle) = window.window_handle().ok()?.as_raw() else {
        return None;
    };
    // SAFETY: winit hands out a valid NSView, and only on the main thread.
    unsafe { Retained::retain(handle.ns_view.as_ptr().cast()) }
}

/// Set up a new window for drawing into a layer of our own.
pub fn prepare(window: &Window) {
    let Some(view) = ns_view(window) else {
        return;
    };
    // softbuffer adds a layer on top of the view's. Without this AppKit would
    // also keep a window-sized backing store for the view's own, empty, layer.
    view.setLayerContentsRedrawPolicy(NSViewLayerContentsRedrawPolicy::Never);
    if let Some(window) = view.window() {
        // softbuffer's pixels are in device colours. Declaring the window sRGB
        // stops them looking oversaturated on wide-gamut displays.
        window.setColorSpace(Some(&NSColorSpace::sRGBColorSpace()));
    }
}

/// Resize the content, keeping the top left corner where it is unless that
/// would push the window off the screen.
pub fn resize(window: &Window, width: f64, height: f64) {
    let Some(ns_window) = ns_view(window).and_then(|v| v.window()) else {
        return;
    };
    let old = ns_window.frame();
    let content = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(width, height));
    let mut size = ns_window.frameRectForContentRect(content).size;
    let room = ns_window.screen().map(|s| s.visibleFrame());
    if let Some(room) = room {
        size.width = size.width.min(room.size.width);
        size.height = size.height.min(room.size.height);
    }
    // AppKit measures from the bottom of the screen.
    let top = old.origin.y + old.size.height;
    let mut origin = NSPoint::new(old.origin.x, top - size.height);
    if let Some(room) = room {
        origin.x = keep_inside(origin.x, size.width, room.origin.x, room.size.width);
        origin.y = keep_inside(origin.y, size.height, room.origin.y, room.size.height);
    }
    ns_window.setFrame_display(NSRect::new(origin, size), true);
}

/// Moves something `length` long as little as possible to fit it in `room`.
fn keep_inside(at: f64, length: f64, start: f64, room: f64) -> f64 {
    at.min(start + room - length).max(start)
}

/// Digits of equal width, so neighbouring items do not shuffle as the number changes.
pub fn use_steady_digits(item: &NSStatusItem) {
    let mtm = MainThreadMarker::new().expect("AppKit is main thread only");
    if let Some(button) = item.button(mtm) {
        // 0 asks for the standard menu bar size.
        let size = NSFont::menuBarFontOfSize(0.0).pointSize();
        // SAFETY: a constant exported by AppKit.
        let weight = unsafe { NSFontWeightRegular };
        button.setFont(Some(&NSFont::monospacedDigitSystemFontOfSize_weight(size, weight)));
    }
}

/// Hand freed memory back to the system now rather than when it next asks.
pub fn trim_memory() {
    unsafe extern "C" {
        fn malloc_zone_pressure_relief(zone: *mut std::ffi::c_void, goal: usize) -> usize;
    }
    // SAFETY: a null zone means every zone, and 0 means as much as possible.
    unsafe { malloc_zone_pressure_relief(std::ptr::null_mut(), 0) };
}
