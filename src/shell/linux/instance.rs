//! One copy per user session. A second one asks the first to show its window, over
//! a socket in the user's private runtime directory, and leaves.

use super::super::app::Message;
use std::io::{Read, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Duration;
use winit::event_loop::EventLoopProxy;

/// First word of the request to show the window. An activation token follows.
const OPEN: &str = "open ";

/// Held between [`is_only_copy`] and [`listen`].
static LISTENER: Mutex<Option<UnixListener>> = Mutex::new(None);

fn path() -> Option<PathBuf> {
    let dir = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from)?;
    dir.is_absolute().then(|| dir.join("headroom.sock"))
}

/// Returns false if another copy is running. It shows its window if `wants_window`.
pub fn is_only_copy(wants_window: bool) -> bool {
    // Without a private place for the socket, let every copy run.
    let Some(path) = path() else {
        return true;
    };
    if let Ok(mut first) = UnixStream::connect(&path) {
        if wants_window {
            let _ = write!(first, "{OPEN}{}", super::launch_token().unwrap_or_default());
        }
        return false;
    }
    // Nobody answers, so any socket there was left behind.
    let _ = std::fs::remove_file(&path);
    if let (Ok(listener), Ok(mut slot)) = (UnixListener::bind(&path), LISTENER.lock()) {
        *slot = Some(listener);
    }
    true
}

/// Pass on what later copies ask for.
pub fn listen(proxy: &EventLoopProxy<Message>) {
    let Some(listener) = LISTENER.lock().ok().and_then(|mut slot| slot.take()) else {
        return;
    };
    let proxy = proxy.clone();
    let _ = std::thread::Builder::new().name("instance".into()).spawn(move || {
        for stream in listener.incoming().flatten() {
            let mut request = String::new();
            let _ = stream.set_read_timeout(Some(Duration::from_secs(1)));
            let read = stream.take(1024).read_to_string(&mut request);
            if let (Ok(_), Some(token)) = (read, request.strip_prefix(OPEN)) {
                super::set_token(Some(token.to_owned()));
                if proxy.send_event(Message::Open(None)).is_err() {
                    return;
                }
            }
        }
    });
}
