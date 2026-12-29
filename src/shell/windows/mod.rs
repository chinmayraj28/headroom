//! What is particular to Windows.

mod instance;
mod tray;

pub use instance::is_only_copy;
pub use tray::Tray;

use super::app::Message;
use super::placement::{self, Area};
use std::error::Error;
use std::sync::Arc;
use tray_icon::menu::MenuEvent;
use tray_icon::{MouseButton, MouseButtonState, TrayIconEvent};
use windows_sys::Win32::Foundation::{HWND, INVALID_HANDLE_VALUE, POINT, RECT};
use windows_sys::Win32::Graphics::Gdi::{
    GetMonitorInfoW, HMONITOR, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint, MonitorFromWindow,
};
use windows_sys::Win32::System::Console::{ATTACH_PARENT_PROCESS, AttachConsole, GetStdHandle, STD_OUTPUT_HANDLE};
use windows_sys::Win32::System::Threading::{
    GetCurrentProcess, GetCurrentThread, SetProcessWorkingSetSize, SetThreadPriority, THREAD_PRIORITY_BELOW_NORMAL,
};
use winit::dpi::LogicalSize;
use winit::error::EventLoopError;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, EventLoop, EventLoopProxy};
use winit::platform::windows::{Color, CornerPreference, IconExtWindows, WindowAttributesExtWindows, WindowExtWindows};
use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use winit::window::{Icon, Theme, Window, WindowAttributes, WindowLevel};

/// Release builds have no console of their own, so print to the one they were
/// started from. Only for commands that end by themselves: closing a console also
/// ends the programs attached to it.
pub fn use_console() {
    // SAFETY: plain calls without pointers.
    unsafe {
        let output = GetStdHandle(STD_OUTPUT_HANDLE);
        // Otherwise the output already goes somewhere, such as a file.
        if output.is_null() || output == INVALID_HANDLE_VALUE {
            AttachConsole(ATTACH_PARENT_PROCESS);
        }
    }
}

pub fn event_loop(_in_front: bool) -> Result<EventLoop<Message>, EventLoopError> {
    // This also declares the process aware of each display's scale.
    EventLoop::with_user_event().build()
}

/// Pass on what happens outside the windows.
pub fn listen(proxy: &EventLoopProxy<Message>) {
    let to = proxy.clone();
    TrayIconEvent::set_event_handler(Some(move |event| {
        let message = match event {
            TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, rect, .. } => {
                Message::ItemClicked(Some(Anchor::at(rect)))
            }
            // The second press of a double click comes under another name.
            TrayIconEvent::Click { button: MouseButton::Left, .. }
            | TrayIconEvent::DoubleClick { button: MouseButton::Left, .. } => Message::ItemPressed,
            _ => return,
        };
        let _ = to.send_event(message);
    }));
    let to = proxy.clone();
    MenuEvent::set_event_handler(Some(Arc::new(move |event: MenuEvent| {
        if let Some(message) = tray::chosen(&event) {
            let _ = to.send_event(message);
        }
    })));
    instance::listen(proxy);
}

pub fn started() -> Result<(), Box<dyn Error>> {
    Ok(())
}

pub fn dress_window(attributes: WindowAttributes) -> WindowAttributes {
    /// Where the build script puts the icon.
    const ICON: u16 = 1;
    let icon = |size| Icon::from_resource(ICON, size).ok();
    attributes
        .with_class_name("Headroom")
        .with_window_icon(icon(None))
        .with_taskbar_icon(icon(Some(winit::dpi::PhysicalSize::new(64, 64))))
}

pub fn dress_mini(attributes: WindowAttributes, _event_loop: &ActiveEventLoop, _anchor: &Anchor) -> WindowAttributes {
    attributes
        .with_class_name("Headroom")
        .with_window_level(WindowLevel::AlwaysOnTop)
        .with_skip_taskbar(true)
        .with_undecorated_shadow(true)
        .with_corner_preference(CornerPreference::Round)
}

pub fn prepare(window: &Window) {
    // Windows places new windows without minding the taskbar. The mini view has a
    // place of its own.
    if window.is_decorated() {
        let size = window.inner_size().to_logical::<f64>(window.scale_factor());
        resize(window, size.width, size.height);
    }
}

/// Windows 11 lets the title bar have any colour. Windows 10 ignores this, and
/// its title bar is just light or dark.
pub fn tint(window: &Window, ground: [u8; 3], ink: [u8; 3]) {
    let color = |[r, g, b]: [u8; 3]| Color::from_rgb(r, g, b);
    window.set_title_background_color(Some(color(ground)));
    window.set_title_text_color(color(ink));
}

pub fn system_theme(event_loop: &ActiveEventLoop, _proxy: &EventLoopProxy<Message>) -> Option<Theme> {
    event_loop.system_theme()
}

/// winit reports changes.
pub fn check_theme(_proxy: &EventLoopProxy<Message>) {}

/// The tray item on the screen, in pixels.
#[derive(Clone, Copy, Debug)]
pub struct Anchor(Area);

impl Anchor {
    fn at(rect: tray_icon::Rect) -> Anchor {
        let (x, y) = (rect.position.x as i32, rect.position.y as i32);
        Anchor(Area { x, y, width: rect.size.width as i32, height: rect.size.height as i32 })
    }
}

/// Put the mini view beside the tray item, on whichever edge the taskbar is.
pub fn hang(window: &Window, anchor: &Anchor) {
    /// Between the taskbar and the view, in points.
    const GAP: f64 = 12.0;

    let item = anchor.0;
    let middle = POINT { x: item.x + item.width / 2, y: item.y + item.height / 2 };
    // SAFETY: a plain call.
    let monitor = unsafe { MonitorFromPoint(middle, MONITOR_DEFAULTTONEAREST) };
    let Some(room) = work_area(monitor) else {
        return;
    };
    let size: LogicalSize<f32> = headroom::ui::MINI_SIZE.into();
    // Moving to another display can change the scale, and with it the size and the place.
    for _ in 0..2 {
        let scale = window.scale_factor();
        let _ = window.request_inner_size(size);
        let at = placement::beside(item, room, size.to_physical::<i32>(scale).into(), (GAP * scale) as i32);
        window.set_outer_position(at);
    }
}

/// The part of a display that the taskbar leaves free.
fn work_area(monitor: HMONITOR) -> Option<Area> {
    let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    // SAFETY: `info` is valid, and says how large it is.
    let found = unsafe { GetMonitorInfoW(monitor, &raw mut info) } != 0;
    let RECT { left, top, right, bottom } = info.rcWork;
    found.then_some(Area { x: left, y: top, width: right - left, height: bottom - top })
}

fn hwnd(window: &Window) -> Option<HWND> {
    match window.window_handle().ok()?.as_raw() {
        RawWindowHandle::Win32(handle) => Some(handle.hwnd.get() as HWND),
        _ => None,
    }
}

pub fn pop_up(window: &Window, _alone: bool) {
    window.set_visible(true);
    // Showing a window gives it a taskbar button, so take it away again.
    window.set_skip_taskbar(true);
    window.focus_window();
}

pub fn resize(window: &Window, width: f64, height: f64) {
    // SAFETY: the handle belongs to a live window.
    let monitor = hwnd(window).map(|hwnd| unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) });
    placement::resize(window, width, height, monitor.and_then(work_area));
}

/// The window that had the focus. Windows goes back to it by itself.
pub struct Previous;

impl Previous {
    pub fn now() -> Option<Previous> {
        None
    }

    pub fn return_focus(&self) {}
}

// An app has no state of its own here, apart from its windows.
pub fn come_forward() {}
pub fn step_back() {}
pub fn hide() {}

/// Whether `event` says that the window can no longer be seen, or that it can again.
/// Windows only tells by giving a minimised window no size.
pub fn hidden(event: &WindowEvent) -> Option<bool> {
    match event {
        WindowEvent::Resized(size) => Some(size.width == 0 || size.height == 0),
        _ => None,
    }
}

pub fn pool<T>(work: impl FnOnce() -> T) -> T {
    work()
}

/// Readings are never urgent.
pub fn lower_priority() {
    // SAFETY: only affects the calling thread.
    unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL) };
}

/// Hand memory that only the window needed back to the system now.
pub fn trim_memory() {
    // SAFETY: the largest values ask Windows to take out every page it can. Those
    // still in use come back as they are touched.
    unsafe { SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX) };
}
