//! One copy per user session. The first owns a named event; a second one finds it,
//! sets it to ask for the window, and leaves.

use super::super::app::Message;
use std::ptr::null;
use std::sync::OnceLock;
use windows_sys::Win32::Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE, WAIT_OBJECT_0};
use windows_sys::Win32::System::Threading::{CreateEventW, INFINITE, SetEvent, WaitForSingleObject};
use windows_sys::Win32::UI::WindowsAndMessaging::{ASFW_ANY, AllowSetForegroundWindow};
use windows_sys::core::w;
use winit::event_loop::EventLoopProxy;

/// The event, as an address because raw handles cannot be shared between threads.
/// Open until the process ends, which is what marks it as the running copy.
static EVENT: OnceLock<usize> = OnceLock::new();

/// Returns false if another copy is running. It shows its window if `wants_window`.
pub fn is_only_copy(wants_window: bool) -> bool {
    // SAFETY: the name is a valid string, and the handle is checked before use.
    unsafe {
        let event = CreateEventW(null(), 0, 0, w!("Local\\Headroom.Open"));
        let taken = GetLastError() == ERROR_ALREADY_EXISTS;
        if event.is_null() {
            return true;
        }
        if taken {
            if wants_window {
                // Windows only lets the program in use bring up a window. That is us, so pass it on.
                AllowSetForegroundWindow(ASFW_ANY);
                SetEvent(event);
            }
            CloseHandle(event);
            return false;
        }
        let _ = EVENT.set(event as usize);
    }
    true
}

/// Pass on what later copies ask for.
pub fn listen(proxy: &EventLoopProxy<Message>) {
    let Some(&event) = EVENT.get() else {
        return;
    };
    let proxy = proxy.clone();
    let _ = std::thread::Builder::new().name("instance".into()).spawn(move || {
        // SAFETY: the event stays open for as long as the process runs.
        while unsafe { WaitForSingleObject(event as HANDLE, INFINITE) } == WAIT_OBJECT_0 {
            if proxy.send_event(Message::Open(None)).is_err() {
                return;
            }
        }
    });
}
