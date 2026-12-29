//! Whether the desktop is light or dark. winit does not know, but the desktop
//! portal does, and `dbus-send` can ask it without keeping a connection around.

use super::super::app::Message;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;
use winit::event_loop::{ActiveEventLoop, EventLoopProxy};
use winit::window::Theme;

/// How long a new window will wait to open in the right colours.
const PATIENCE: Duration = Duration::from_millis(100);

const UNKNOWN: u8 = 0;
const LIGHT: u8 = 1;
const DARK: u8 = 2;
/// The last answer.
static KNOWN: AtomicU8 = AtomicU8::new(UNKNOWN);

pub fn known() -> Option<Theme> {
    match KNOWN.load(Ordering::Relaxed) {
        LIGHT => Some(Theme::Light),
        DARK => Some(Theme::Dark),
        _ => None,
    }
}

/// Ask now, for a window about to open. An answer that takes too long arrives
/// as a message instead.
pub fn system(_event_loop: &ActiveEventLoop, proxy: &EventLoopProxy<Message>) -> Option<Theme> {
    let answer = ask(proxy);
    answer.recv_timeout(PATIENCE).ok().or_else(known)
}

/// Find out whether anything changed.
pub fn check(proxy: &EventLoopProxy<Message>) {
    ask(proxy);
}

fn ask(proxy: &EventLoopProxy<Message>) -> Receiver<Theme> {
    let (answer, receiver) = channel();
    let proxy = proxy.clone();
    // Without a thread to spare there will simply be no answer.
    let _ = std::thread::Builder::new().name("theme".into()).spawn(move || {
        if let Some(theme) = read_portal() {
            let code = if theme == Theme::Dark { DARK } else { LIGHT };
            KNOWN.store(code, Ordering::Relaxed);
            if answer.send(theme).is_err() {
                let _ = proxy.send_event(Message::Theme(theme));
            }
        }
    });
    receiver
}

fn read_portal() -> Option<Theme> {
    let output = Command::new("dbus-send")
        .args(["--session", "--print-reply=literal", "--reply-timeout=2000"])
        .args(["--dest=org.freedesktop.portal.Desktop", "/org/freedesktop/portal/desktop"])
        .args(["org.freedesktop.portal.Settings.Read"])
        .args(["string:org.freedesktop.appearance", "string:color-scheme"])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    parse(&String::from_utf8_lossy(&output.stdout))
}

/// The answer looks like "variant variant uint32 1". 0 means no preference.
fn parse(reply: &str) -> Option<Theme> {
    match reply.split_whitespace().last()? {
        "1" => Some(Theme::Dark),
        "0" | "2" => Some(Theme::Light),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn understands_the_portal() {
        assert_eq!(parse("   variant       variant          uint32 1\n"), Some(Theme::Dark));
        assert_eq!(parse("   variant       variant          uint32 2\n"), Some(Theme::Light));
        assert_eq!(parse(""), None);
    }
}
