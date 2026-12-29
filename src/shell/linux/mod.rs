//! What is particular to Linux, on X11 and on Wayland.

mod instance;
mod theme;
mod tray;

pub use instance::{is_only_copy, listen};
pub use theme::{check as check_theme, system as system_theme};
pub use tray::Tray;

use super::app::Message;
use super::gauge;
use super::placement::{self, Area};
use headroom::ui::MINI_SIZE;
use std::error::Error;
use std::sync::{Mutex, PoisonError};
use winit::dpi::{LogicalSize, PhysicalPosition};
use winit::error::EventLoopError;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, EventLoop};
use winit::monitor::MonitorHandle;
use winit::platform::startup_notify::WindowAttributesExtStartupNotify;
use winit::platform::x11::{WindowAttributesExtX11, WindowType};
use winit::window::{ActivationToken, Icon, Theme, Window, WindowAttributes, WindowLevel};

/// What desktops match against the name of `headroom.desktop`.
const APP_ID: &str = "headroom";

/// Proof for the desktop that the next window is something the user asked for, so
/// that it may come to the front. Each is good for one window.
static TOKEN: Mutex<Option<String>> = Mutex::new(None);

fn set_token(token: Option<String>) {
    *TOKEN.lock().unwrap_or_else(PoisonError::into_inner) = token.filter(|t| !t.is_empty());
}

/// The token that whoever started this process passed on to it.
fn launch_token() -> Option<String> {
    ["XDG_ACTIVATION_TOKEN", "DESKTOP_STARTUP_ID"].into_iter().find_map(|name| std::env::var(name).ok())
}

/// Terminals are ready to be printed to.
pub fn use_console() {}

pub fn event_loop(_in_front: bool) -> Result<EventLoop<Message>, EventLoopError> {
    set_token(launch_token());
    EventLoop::with_user_event().build()
}

pub fn started() -> Result<(), Box<dyn Error>> {
    Ok(())
}

pub fn dress_window(attributes: WindowAttributes) -> WindowAttributes {
    const ICON: u32 = 64;
    let icon = gauge::app_icon(ICON).and_then(|i| Icon::from_rgba(i.take(), ICON, ICON).ok());
    dress(attributes).with_window_icon(icon)
}

pub fn dress_mini(
    mut attributes: WindowAttributes,
    event_loop: &ActiveEventLoop,
    &anchor: &Anchor,
) -> WindowAttributes {
    attributes.position = beside(event_loop, anchor).map(Into::into);
    // Desktops leave utility windows out of their taskbars.
    dress(attributes).with_x11_window_type(vec![WindowType::Utility])
}

fn dress(mut attributes: WindowAttributes) -> WindowAttributes {
    // For Wayland, and for X11 where it becomes WM_CLASS.
    attributes = WindowAttributesExtX11::with_name(attributes, APP_ID, APP_ID);
    attributes.preferred_theme = attributes.preferred_theme.or(theme::known());
    if let Some(token) = TOKEN.lock().unwrap_or_else(PoisonError::into_inner).take() {
        attributes = attributes.with_activation_token(ActivationToken::from_raw(token));
    }
    attributes
}

pub fn prepare(_window: &Window) {}

/// Title bars here come in light and dark only: take the one closest to the picture.
pub fn tint(window: &Window, ground: [u8; 3], _ink: [u8; 3]) {
    let [r, g, b] = ground.map(u32::from);
    let light = r * 299 + g * 587 + b * 114 > 128_000;
    window.set_theme(Some(if light { Theme::Light } else { Theme::Dark }));
}

/// Where the tray item was clicked, in pixels. `None` if the desktop did not say.
#[derive(Clone, Copy, Debug)]
pub struct Anchor(Option<(i32, i32)>);

/// Where the mini view goes: next to where the tray was clicked. On Wayland the
/// desktop decides on the place.
fn beside(event_loop: &ActiveEventLoop, anchor: Anchor) -> Option<PhysicalPosition<i32>> {
    /// From the middle of a panel to just outside it, in points.
    const REACH: f64 = 20.0;
    const GAP: f64 = 8.0;

    let monitors: Vec<MonitorHandle> = event_loop.available_monitors().collect();
    let holds = |m: &&MonitorHandle, (x, y): (i32, i32)| {
        let a = area(m);
        (a.x..a.x + a.width).contains(&x) && (a.y..a.y + a.height).contains(&y)
    };
    let clicked = anchor.0.and_then(|at| Some((at, monitors.iter().find(|m| holds(m, at))?.clone())));
    let (at, monitor) = clicked.or_else(|| {
        // Without a click to go by, take the top right corner, where many trays are.
        let first = event_loop.primary_monitor().or_else(|| monitors.first().cloned())?;
        let room = area(&first);
        Some(((room.x + room.width, room.y), first))
    })?;
    let scale = monitor.scale_factor();
    let reach = (REACH * scale) as i32;
    let item = Area { x: at.0 - reach, y: at.1 - reach, width: 2 * reach, height: 2 * reach };
    let size = LogicalSize::<f32>::from(MINI_SIZE).to_physical::<i32>(scale);
    Some(placement::beside(item, area(&monitor), size.into(), (GAP * scale) as i32))
}

/// Window managers want to know the place before the window is there: see [`dress_mini`].
pub fn hang(_window: &Window, _anchor: &Anchor) {}

fn area(monitor: &MonitorHandle) -> Area {
    let (PhysicalPosition { x, y }, size) = (monitor.position(), monitor.size().cast::<i32>());
    Area { x, y, width: size.width, height: size.height }
}

pub fn pop_up(window: &Window, _alone: bool) {
    window.set_visible(true);
    // Window managers only listen once the window is there.
    window.set_window_level(WindowLevel::AlwaysOnTop);
    window.focus_window();
}

pub fn resize(window: &Window, width: f64, height: f64) {
    placement::resize(window, width, height, window.current_monitor().as_ref().map(area));
}

/// The window that had the focus. Window managers go back to it by themselves.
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
pub fn hidden(event: &WindowEvent) -> Option<bool> {
    match event {
        WindowEvent::Occluded(hidden) => Some(*hidden),
        _ => None,
    }
}

pub fn pool<T>(work: impl FnOnce() -> T) -> T {
    work()
}

/// Readings are never urgent. On Linux this is about the calling thread only.
pub fn lower_priority() {
    // SAFETY: no pointers involved, and failing does no harm.
    unsafe { libc::setpriority(libc::PRIO_PROCESS, 0, 5) };
}

/// Hand freed memory back to the system now.
pub fn trim_memory() {
    // SAFETY: may be called at any time.
    #[cfg(target_env = "gnu")]
    unsafe {
        libc::malloc_trim(0)
    };
}
