//! When to look for a new version, and what to say about it.

use headroom::update::{Release, Status};
use std::time::{Duration, SystemTime};

/// Leaves starting up alone.
const FIRST: Duration = Duration::from_secs(15);
const DAY: Duration = Duration::from_secs(24 * 60 * 60);

pub struct Updates {
    /// When to look next. Wall-clock time, because computers sleep.
    next: SystemTime,
    doing: Option<Doing>,
    /// The version last reported as available.
    found: Option<Release>,
    status: Option<Status>,
}

#[derive(Clone, Copy, PartialEq)]
enum Doing {
    /// `asked` says that the person is waiting for the outcome.
    Checking {
        asked: bool,
    },
    Installing,
}

impl Updates {
    pub fn new(now: SystemTime) -> Updates {
        Updates { next: now + FIRST, doing: None, found: None, status: None }
    }

    /// What a new view should show.
    pub fn status(&self) -> Option<&Status> {
        self.status.as_ref()
    }

    /// Whether the daily check should start now.
    pub fn is_due(&mut self, now: SystemTime) -> bool {
        // Far in the future means that the clock was wrong before.
        let due = now >= self.next || now + DAY < self.next;
        if !due || self.doing.is_some() {
            return false;
        }
        self.next = now + DAY;
        self.doing = Some(Doing::Checking { asked: false });
        true
    }

    /// The person asks for a check. Returns whether to start one.
    pub fn ask(&mut self, now: SystemTime) -> bool {
        if self.doing == Some(Doing::Installing) {
            return false;
        }
        let start = self.doing.is_none();
        self.next = now + DAY;
        self.doing = Some(Doing::Checking { asked: true });
        self.status = Some(Status::Checking);
        start
    }

    /// A check has finished.
    pub fn checked(&mut self, result: Result<Option<Release>, String>) {
        let asked = self.doing.take() == Some(Doing::Checking { asked: true });
        match result {
            Ok(release) => {
                self.status = Some(match &release {
                    Some(release) => Status::Available { version: release.version.clone() },
                    None => Status::Current,
                });
                self.found = release;
            }
            Err(reason) if asked => self.status = Some(Status::Failed(reason)),
            // Nobody asked, so nobody needs to know. There is another day.
            Err(_) => {}
        }
    }

    /// The person agrees to install. Returns what, unless there is nothing or it
    /// is already happening.
    pub fn install(&mut self) -> Option<Release> {
        if self.doing.is_some() {
            return None;
        }
        let release = self.found.clone()?;
        self.doing = Some(Doing::Installing);
        self.status = Some(Status::Installing);
        Some(release)
    }

    pub fn install_failed(&mut self, reason: String) {
        self.doing = None;
        self.status = Some(Status::Failed(reason));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const START: SystemTime = SystemTime::UNIX_EPOCH;
    const HOUR: Duration = Duration::from_secs(3600);

    fn release() -> Release {
        Release { version: "9.0.0".into(), url: String::new(), sha256: String::new() }
    }

    #[test]
    fn checks_soon_and_then_daily() {
        let start = START + 1000 * DAY;
        let mut updates = Updates::new(start);
        assert!(!updates.is_due(start));
        assert!(updates.is_due(start + FIRST));
        // Not while one is under way.
        assert!(!updates.is_due(start + 2 * DAY));
        updates.checked(Ok(None));
        assert!(!updates.is_due(start + 23 * HOUR));
        assert!(updates.is_due(start + FIRST + DAY));
        updates.checked(Ok(None));
        // The clock is set back by a year.
        assert!(updates.is_due(start - 365 * DAY));
    }

    #[test]
    fn only_a_check_someone_asked_for_reports_failure() {
        let mut updates = Updates::new(START);
        assert!(updates.is_due(START + FIRST));
        updates.checked(Err("offline".into()));
        assert_eq!(updates.status(), None);

        assert!(updates.ask(START + FIRST));
        assert_eq!(updates.status(), Some(&Status::Checking));
        assert!(!updates.ask(START + FIRST));
        updates.checked(Err("offline".into()));
        assert_eq!(updates.status(), Some(&Status::Failed("offline".into())));
    }

    #[test]
    fn asking_during_the_daily_check_makes_it_speak_up() {
        let mut updates = Updates::new(START);
        assert!(updates.is_due(START + FIRST));
        assert!(!updates.ask(START + FIRST));
        updates.checked(Err("offline".into()));
        assert_eq!(updates.status(), Some(&Status::Failed("offline".into())));
    }

    #[test]
    fn installs_what_was_found_once() {
        let mut updates = Updates::new(START);
        assert_eq!(updates.install(), None);
        assert!(updates.ask(START));
        updates.checked(Ok(Some(release())));
        assert_eq!(updates.status(), Some(&Status::Available { version: "9.0.0".into() }));
        assert_eq!(updates.install(), Some(release()));
        assert_eq!(updates.install(), None);
        assert!(!updates.ask(START) && !updates.is_due(START + DAY));
        updates.install_failed("disk full".into());
        // It can be tried again.
        assert_eq!(updates.install(), Some(release()));
    }
}
