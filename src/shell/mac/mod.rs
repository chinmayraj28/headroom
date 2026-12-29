//! What is particular to macOS.

mod appkit;
mod menu;

pub use appkit::{
    Anchor, Previous, come_forward, hang, hide, lower_priority, pop_up, prepare, resize, step_back, trim_memory,
};
pub use menu::Tray;

use super::app::Message;
use headroom::ui::Key;
use objc2::rc::autoreleasepool;
use std::error::Error;
use std::sync::Arc;
use tray_icon::menu::MenuEvent;
use tray_icon::{MouseButton, MouseButtonState, TrayIconEvent};
use winit::error::EventLoopError;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, EventLoop, EventLoopProxy};
use winit::platform::macos::{ActivationPolicy, EventLoopBuilderExtMacOS, WindowAttributesExtMacOS};
use winit::window::{Theme, Window, WindowAttributes};

/// Terminals are ready to be printed to.
pub fn use_console() {}

/// macOS itself sees to it that there is only one.
pub fn is_only_copy(_wants_window: bool) -> bool {
    true
}

/// `in_front` says whether to start as an ordinary app or in the menu bar only.
pub fn event_loop(in_front: bool) -> Result<EventLoop<Message>, EventLoopError> {
    let mut builder = EventLoop::with_user_event();
    builder.with_default_menu(false);
    if !in_front {
        builder.with_activation_policy(ActivationPolicy::Accessory).with_activate_ignoring_other_apps(false);
    }
    builder.build()
}

/// Pass on what happens outside the windows.
pub fn listen(proxy: &EventLoopProxy<Message>) {
    let to = proxy.clone();
    TrayIconEvent::set_event_handler(Some(move |event| {
        if let TrayIconEvent::Click { button: MouseButton::Left, button_state, .. } = event {
            let _ = to.send_event(match button_state {
                MouseButtonState::Down => Message::ItemPressed,
                MouseButtonState::Up => Message::ItemClicked(appkit::clicked_anchor()),
            });
        }
    }));
    let to = proxy.clone();
    MenuEvent::set_event_handler(Some(Arc::new(move |event: MenuEvent| {
        let message = match event.id().as_ref() {
            menu::OPEN => Message::Open(None),
            menu::SETTINGS => Message::Open(Some(Key::Settings)),
            _ => return,
        };
        let _ = to.send_event(message);
    })));
    let to = proxy.clone();
    appkit::on_reopen(move || {
        let _ = to.send_event(Message::Open(None));
    });
}

/// The event loop is running, but there is nothing on screen yet.
pub fn started() -> Result<(), Box<dyn Error>> {
    menu::install_app_menu()
}

pub fn dress_window(attributes: WindowAttributes) -> WindowAttributes {
    attributes.with_titlebar_transparent(true).with_title_hidden(true).with_fullsize_content_view(true)
}

pub fn dress_mini(attributes: WindowAttributes, _event_loop: &ActiveEventLoop, _anchor: &Anchor) -> WindowAttributes {
    attributes.with_transparent(true)
}

/// The title bar is transparent, so it matches the picture by itself.
pub fn tint(_window: &Window, _ground: [u8; 3], _ink: [u8; 3]) {}

pub fn system_theme(event_loop: &ActiveEventLoop, _proxy: &EventLoopProxy<Message>) -> Option<Theme> {
    event_loop.system_theme()
}

/// winit reports changes.
pub fn check_theme(_proxy: &EventLoopProxy<Message>) {}

/// Whether `event` says that the window can no longer be seen, or that it can again.
pub fn hidden(event: &WindowEvent) -> Option<bool> {
    match event {
        WindowEvent::Occluded(hidden) => Some(*hidden),
        _ => None,
    }
}

/// Callbacks caused by timers and other threads can run many times before AppKit
/// drains its own autorelease pool, and other threads have none at all, so each
/// piece of work brings a pool along.
pub fn pool<T>(work: impl FnOnce() -> T) -> T {
    autoreleasepool(|_| work())
}
