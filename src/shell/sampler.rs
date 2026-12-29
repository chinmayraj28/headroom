//! The background thread that takes readings, and how often it takes them.

use headroom::model::Snapshot;
use headroom::platform::{Detail, Source};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::{Duration, Instant};

/// How much of the window the user can see.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum View {
    Visible,
    /// Open, but minimised or behind other windows.
    Hidden,
    /// Only the menu bar item is left.
    Closed,
}

pub struct Reading {
    pub snapshot: Snapshot,
    pub detail: Detail,
}

enum Control {
    View(View),
    Interval(Duration),
    Paused(bool),
    /// Take the next reading within this time.
    Within(Duration),
}

/// Dropping the handle ends the thread.
pub struct Sampler {
    controls: Sender<Control>,
}

/// Pace while nobody is looking at the window.
const SLOW: Duration = Duration::from_secs(5);
/// Rates measured over less than this are mostly noise.
const MIN_GAP: Duration = Duration::from_millis(250);
/// The first full reading has no rates yet, so the second follows quickly.
const SECOND: Duration = Duration::from_millis(500);
/// Roughly how long an app takes to go away once told to.
const HURRY: Duration = Duration::from_millis(400);

impl Sampler {
    /// `make` runs on the new thread. `report` is called there for every reading
    /// and returns false once nobody is listening.
    pub fn start(
        make: impl FnOnce() -> Box<dyn Source> + Send + 'static,
        report: impl Fn(Reading) -> bool + Send + 'static,
    ) -> std::io::Result<Sampler> {
        let (controls, inbox) = channel();
        std::thread::Builder::new().name("sampler".into()).spawn(move || run(make(), &inbox, report))?;
        Ok(Sampler { controls })
    }

    pub fn set_view(&self, view: View) {
        self.send(Control::View(view));
    }
    pub fn set_interval(&self, interval: Duration) {
        self.send(Control::Interval(interval));
    }
    pub fn set_paused(&self, paused: bool) {
        self.send(Control::Paused(paused));
    }
    /// An app was just told to quit: see soon whether it did.
    pub fn hurry(&self) {
        self.send(Control::Within(HURRY));
    }
    pub fn read_now(&self) {
        self.send(Control::Within(Duration::ZERO));
    }

    fn send(&self, control: Control) {
        // Fails only if the thread is gone, and then there is nothing to control.
        let _ = self.controls.send(control);
    }
}

struct Plan {
    view: View,
    interval: Duration,
    paused: bool,
}

impl Plan {
    /// What to read, and how long to wait between readings. While paused the
    /// window gets nothing, but the menu bar still deserves a current number.
    fn pace(&self) -> (Detail, Duration) {
        match (self.view, self.paused) {
            (View::Visible, false) => (Detail::Full, self.interval),
            (View::Hidden, false) => (Detail::Full, self.interval.max(SLOW)),
            _ => (Detail::Glance, SLOW),
        }
    }
}

fn run(mut source: Box<dyn Source>, inbox: &Receiver<Control>, report: impl Fn(Reading) -> bool) {
    lower_priority();
    let mut plan = Plan { view: View::Visible, interval: Duration::from_secs(1), paused: false };
    let mut last: Option<(Instant, Detail)> = None;
    let mut due = Instant::now();
    // The latest reading is a full one without rates, so another is owed soon.
    let mut owed = false;
    loop {
        match inbox.recv_timeout(due.saturating_duration_since(Instant::now())) {
            Ok(Control::Within(time)) => {
                let soonest = last.map_or(due, |(at, _)| at + MIN_GAP);
                due = due.min(soonest.max(Instant::now() + time));
            }
            Ok(control) => {
                let before = plan.pace();
                match control {
                    Control::View(view) => plan.view = view,
                    Control::Interval(interval) => plan.interval = interval.max(MIN_GAP),
                    Control::Paused(paused) => plan.paused = paused,
                    Control::Within(_) => unreachable!("handled above"),
                }
                let after = plan.pace();
                if let Some((at, _)) = last.filter(|_| after != before) {
                    // Someone who has just come back wants current numbers now.
                    let back = after.0 == Detail::Full && (before.0 == Detail::Glance || after.1 < before.1);
                    let wait = match after {
                        _ if back => MIN_GAP,
                        (Detail::Full, wait) if owed => wait.min(SECOND),
                        (_, wait) => wait,
                    };
                    due = at + wait;
                }
            }
            Err(RecvTimeoutError::Disconnected) => return,
            Err(RecvTimeoutError::Timeout) => {
                let (detail, mut wait) = plan.pace();
                owed = detail == Detail::Full && last.is_none_or(|(_, d)| d == Detail::Glance);
                if owed {
                    wait = wait.min(SECOND);
                }
                let snapshot = with_pool(|| source.sample(detail));
                if !report(Reading { snapshot, detail }) {
                    return;
                }
                let now = Instant::now();
                last = Some((now, detail));
                due = now + wait;
            }
        }
    }
}

/// Readings are never urgent; let the efficiency cores have them.
#[cfg(target_os = "macos")]
fn lower_priority() {
    // SAFETY: only affects the calling thread.
    unsafe { libc::pthread_set_qos_class_self_np(libc::qos_class_t::QOS_CLASS_UTILITY, 0) };
}

/// Threads outside AppKit's run loop have to drain autoreleased objects themselves.
#[cfg(target_os = "macos")]
fn with_pool<T>(f: impl FnOnce() -> T) -> T {
    objc2::rc::autoreleasepool(|_| f())
}

#[cfg(not(target_os = "macos"))]
fn lower_priority() {}

#[cfg(not(target_os = "macos"))]
fn with_pool<T>(f: impl FnOnce() -> T) -> T {
    f()
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Fake;
    impl Source for Fake {
        fn sample(&mut self, _: Detail) -> Snapshot {
            Snapshot::default()
        }
    }

    fn start() -> (Sampler, Receiver<Detail>) {
        let (tx, rx) = channel();
        let sampler = Sampler::start(|| Box::new(Fake), move |r| tx.send(r.detail).is_ok()).unwrap();
        (sampler, rx)
    }

    #[test]
    fn paces() {
        let mut plan = Plan { view: View::Visible, interval: Duration::from_secs(2), paused: false };
        assert_eq!(plan.pace(), (Detail::Full, Duration::from_secs(2)));
        plan.view = View::Hidden;
        assert_eq!(plan.pace(), (Detail::Full, SLOW));
        plan.view = View::Closed;
        assert_eq!(plan.pace(), (Detail::Glance, SLOW));
        plan.view = View::Visible;
        plan.paused = true;
        assert_eq!(plan.pace(), (Detail::Glance, SLOW));
    }

    #[test]
    fn two_quick_readings_then_glances_when_closed() {
        let (sampler, rx) = start();
        let second = Duration::from_secs(1);
        assert_eq!(rx.recv_timeout(second), Ok(Detail::Full));
        assert_eq!(rx.recv_timeout(second), Ok(Detail::Full));
        sampler.set_view(View::Closed);
        assert!(rx.recv_timeout(Duration::from_millis(1200)).is_err());
        // Coming back does not wait for the slow timer.
        sampler.set_view(View::Visible);
        assert_eq!(rx.recv_timeout(second), Ok(Detail::Full));
    }

    #[test]
    fn hurry_brings_the_next_reading_forward() {
        let (sampler, rx) = start();
        sampler.set_interval(Duration::from_secs(60));
        for _ in 0..2 {
            assert!(rx.recv_timeout(Duration::from_secs(1)).is_ok());
        }
        sampler.hurry();
        assert!(rx.recv_timeout(Duration::from_secs(1)).is_ok());
    }

    #[test]
    fn a_slower_pace_still_gets_its_second_reading() {
        let (sampler, rx) = start();
        assert!(rx.recv_timeout(Duration::from_secs(1)).is_ok());
        sampler.set_interval(Duration::from_secs(60));
        assert!(rx.recv_timeout(Duration::from_secs(1)).is_ok());
    }

    #[test]
    fn read_now_does_not_wait() {
        let (sampler, rx) = start();
        sampler.set_interval(Duration::from_secs(60));
        for _ in 0..2 {
            assert!(rx.recv_timeout(Duration::from_secs(1)).is_ok());
        }
        sampler.read_now();
        assert!(rx.recv_timeout(Duration::from_secs(1)).is_ok());
    }

    #[test]
    fn dropping_the_handle_ends_the_thread() {
        let (sampler, rx) = start();
        drop(sampler);
        let closed = std::iter::repeat_with(|| rx.recv_timeout(Duration::from_secs(1)))
            .take(3)
            .any(|r| r == Err(RecvTimeoutError::Disconnected));
        assert!(closed);
    }
}
