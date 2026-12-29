//! The few AppKit calls winit does not cover. Main thread only.

use objc2::ffi::class_addMethod;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Bool, Imp, Sel};
use objc2::{AllocAnyThread, MainThreadMarker, class, msg_send, sel};
use objc2_app_kit::{
    NSApplication, NSApplicationActivationOptions, NSApplicationActivationPolicy, NSColorSpace, NSEvent, NSFont,
    NSFontWeightRegular, NSPopUpMenuWindowLevel, NSRunningApplication, NSScreen, NSStatusItem, NSTrackingArea,
    NSTrackingAreaOptions, NSView, NSViewLayerContentsRedrawPolicy, NSWindow, NSWindowCollectionBehavior, NSWorkspace,
};
use objc2_foundation::{NSPoint, NSRect, NSSize};
use std::sync::OnceLock;
use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use winit::window::Window;

fn main_thread() -> MainThreadMarker {
    MainThreadMarker::new().expect("AppKit is main thread only")
}

fn app() -> Retained<NSApplication> {
    NSApplication::sharedApplication(main_thread())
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
    hide();
    app().setActivationPolicy(NSApplicationActivationPolicy::Accessory);
}

/// Hiding is what makes macOS go back to the app used before this one.
pub fn hide() {
    app().hide(None);
}

/// Another app that had the focus.
pub struct Previous(Retained<NSRunningApplication>);

impl Previous {
    /// The app in front, unless it is this one.
    pub fn now() -> Option<Previous> {
        if app().isActive() {
            return None;
        }
        NSWorkspace::sharedWorkspace().frontmostApplication().map(Previous)
    }

    pub fn return_focus(&self) {
        self.0.activateWithOptions(NSApplicationActivationOptions::empty());
    }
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

fn ns_window(window: &Window) -> Option<Retained<NSWindow>> {
    ns_view(window)?.window()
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
    let Some(ns_window) = ns_window(window) else {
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

/// The middle of a menu bar item's lower edge, in AppKit's screen coordinates.
/// These are points on one plane shared by all displays, whatever their scale.
#[derive(Clone, Copy, Debug)]
pub struct Anchor {
    x: f64,
    y: f64,
}

impl Anchor {
    fn under(window: &NSWindow) -> Anchor {
        let frame = window.frame();
        Anchor { x: frame.origin.x + frame.size.width / 2.0, y: frame.origin.y }
    }
}

/// The menu bar item under the click being handled right now. With several
/// displays the item appears on each, and this is the one that was clicked.
pub fn clicked_anchor() -> Option<Anchor> {
    let window = app().currentEvent()?.window(main_thread())?;
    Some(Anchor::under(&window))
}

/// Where the item is, or `None` while it has not been given a place yet.
pub fn item_anchor(item: &NSStatusItem) -> Option<Anchor> {
    let window = item.button(main_thread())?.window()?;
    window.screen().map(|_| Anchor::under(&window))
}

pub fn highlight(item: &NSStatusItem, on: bool) {
    if let Some(button) = item.button(main_thread()) {
        button.highlight(on);
    }
}

/// Whether a point is along the top edge of a screen, where the menu bar is.
fn in_menu_bar(at: Anchor, screen: NSRect) -> bool {
    /// More than the tallest bar, on Macs with a notch.
    const REACH: f64 = 50.0;
    let top = screen.origin.y + screen.size.height;
    (screen.origin.x..=screen.origin.x + screen.size.width).contains(&at.x) && (top - REACH..=top + 1.0).contains(&at.y)
}

/// Dress a borderless, transparent window as a menu bar popover and hang it
/// from `anchor`.
pub fn hang(window: &Window, &anchor: &Anchor) {
    /// Between the menu bar and the popover.
    const GAP: f64 = 5.0;
    /// Kept clear at the sides of the screen.
    const MARGIN: f64 = 8.0;
    const RADIUS: f64 = 12.0;

    let (Some(view), Some(ns_window)) = (ns_view(window), ns_window(window)) else {
        return;
    };
    // SAFETY: winit's views are layer-backed, and these are CALayer properties.
    unsafe {
        let layer: Option<Retained<AnyObject>> = msg_send![&view, layer];
        if let Some(layer) = layer {
            let () = msg_send![&layer, setCornerRadius: RADIUS];
            let () = msg_send![&layer, setMasksToBounds: true];
        }
    }
    // macOS does not send pointer movement to a borderless pop-up by itself, and
    // without it nothing would react to hovering.
    let options = NSTrackingAreaOptions::MouseMoved
        | NSTrackingAreaOptions::MouseEnteredAndExited
        | NSTrackingAreaOptions::ActiveAlways
        | NSTrackingAreaOptions::InVisibleRect;
    // SAFETY: the owner is the view itself, which outlives its tracking areas and
    // implements the mouse methods; there is no user info.
    unsafe {
        let area = NSTrackingArea::initWithRect_options_owner_userInfo(
            NSTrackingArea::alloc(),
            view.bounds(),
            options,
            Some(&view),
            None,
        );
        view.addTrackingArea(&area);
    }
    ns_window.setLevel(NSPopUpMenuWindowLevel);
    ns_window.setCollectionBehavior(
        NSWindowCollectionBehavior::CanJoinAllSpaces
            | NSWindowCollectionBehavior::FullScreenAuxiliary
            | NSWindowCollectionBehavior::Transient
            | NSWindowCollectionBehavior::IgnoresCycle,
    );
    ns_window.setExcludedFromWindowsMenu(true);

    let size = ns_window.frame().size;
    let screens = NSScreen::screens(main_thread());
    // Recent macOS draws the items itself and may report a place off screen.
    // The pointer is the next best guide: it has just clicked the item.
    let mouse = NSEvent::mouseLocation();
    let guesses = [anchor, Anchor { x: mouse.x, y: mouse.y }];
    let found = guesses.into_iter().find_map(|a| screens.iter().find(|s| in_menu_bar(a, s.frame())).map(|s| (a, s)));
    let (anchor, screen) = match found {
        Some((a, s)) => (a, Some(s)),
        // Neither will do: the top right corner is where the items live.
        None => {
            let main = screens.iter().next();
            let corner = main.as_ref().map(|s| s.visibleFrame());
            let at = |r: NSRect| Anchor { x: r.origin.x + r.size.width, y: r.origin.y + r.size.height };
            (corner.map_or(anchor, at), main)
        }
    };
    let mut origin = NSPoint::new(anchor.x - size.width / 2.0, anchor.y - GAP - size.height);
    if let Some(screen) = screen {
        let room = screen.visibleFrame();
        // Hang from the bar's lower edge, wherever on the bar the anchor is.
        origin.y = origin.y.min(room.origin.y + room.size.height - GAP - size.height);
        let width = room.size.width - 2.0 * MARGIN;
        origin.x = keep_inside(origin.x, size.width, room.origin.x + MARGIN, width);
        origin.y = keep_inside(origin.y, size.height, room.origin.y, room.size.height);
    }
    ns_window.setFrameOrigin(origin);
}

/// Bring up a popover and give it the keyboard. `alone` says there is no other
/// window that must stay where it is.
pub fn pop_up(window: &Window, alone: bool) {
    let Some(ns_window) = ns_window(window) else {
        return;
    };
    let app = app();
    app.unhideWithoutActivation();
    ns_window.makeKeyAndOrderFront(None);
    // The shadow follows the rounded corners only if they are on screen by the
    // time it is worked out.
    // SAFETY: a class method without arguments.
    let () = unsafe { msg_send![class!(CATransaction), flush] };
    ns_window.invalidateShadow();
    #[allow(deprecated)]
    if alone {
        app.activateIgnoringOtherApps(true);
    } else {
        // Unlike the call above, this leaves the app's other windows behind.
        let options = NSApplicationActivationOptions::ActivateIgnoringOtherApps;
        NSRunningApplication::currentApplication().activateWithOptions(options);
    }
}

/// Digits of equal width, so neighbouring items do not shuffle as the number changes.
pub fn use_steady_digits(item: &NSStatusItem) {
    if let Some(button) = item.button(main_thread()) {
        // 0 asks for the standard menu bar size.
        let size = NSFont::menuBarFontOfSize(0.0).pointSize();
        // SAFETY: a constant exported by AppKit.
        let weight = unsafe { NSFontWeightRegular };
        button.setFont(Some(&NSFont::monospacedDigitSystemFontOfSize_weight(size, weight)));
    }
}

/// Readings are never urgent; let the efficiency cores have them.
pub fn lower_priority() {
    // SAFETY: only affects the calling thread.
    unsafe { libc::pthread_set_qos_class_self_np(libc::qos_class_t::QOS_CLASS_UTILITY, 0) };
}

/// Hand freed memory back to the system now rather than when it next asks.
pub fn trim_memory() {
    unsafe extern "C" {
        fn malloc_zone_pressure_relief(zone: *mut std::ffi::c_void, goal: usize) -> usize;
    }
    // SAFETY: a null zone means every zone, and 0 means as much as possible.
    unsafe { malloc_zone_pressure_relief(std::ptr::null_mut(), 0) };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_top_edge_counts_as_menu_bar() {
        let screen = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(1024.0, 768.0));
        let at = |x, y| in_menu_bar(Anchor { x, y }, screen);
        assert!(at(767.0, 738.0));
        assert!(at(767.0, 768.0));
        assert!(!at(31.0, -23.0));
        assert!(!at(500.0, 400.0));
        assert!(!at(2000.0, 740.0));
    }
}
