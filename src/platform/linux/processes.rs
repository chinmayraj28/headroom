//! The process list, with processor time and memory per process.

use super::desktop::Apps;
use super::identity::{self, Identity, Role};
use super::reader::Reader;
use crate::model::Process;
use std::collections::HashMap;
use std::fs;
use std::sync::Arc;
use std::time::Instant;

pub struct ProcessMeter {
    own_pid: i32,
    own_uid: libc::uid_t,
    ticks_per_second: f64,
    page_size: u64,
    apps: Apps,
    pids: Vec<i32>,
    known: HashMap<i32, Known>,
    round: u32,
}

/// What is remembered about a process between readings.
struct Known {
    /// Tells it apart from another process that is given the same pid later.
    started: u64,
    comm: Comm,
    parent: i32,
    identity: Identity,
    /// Whether this is the process that the app as a whole stands or falls with.
    is_main: bool,
    /// The round in which it was last seen.
    round: u32,
    read_at: Instant,
    ticks: u64,
    faults: u64,
    cpu: f32,
    /// Whether it has been active since its memory was last measured.
    was_active: bool,
    resident: u64,
    swapped: u64,
}

/// The kernel's own name for a process, padded with zeroes.
type Comm = [u8; 16];

/// The interesting parts of `/proc/<pid>/stat`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Stat {
    comm: Comm,
    comm_len: usize,
    parent: i32,
    in_terminal: bool,
    /// Times that a page of memory had to be found for it.
    faults: u64,
    /// Processor time in user mode and in the kernel.
    ticks: u64,
    /// In ticks since boot.
    started: u64,
}

impl Stat {
    /// `None` for threads of the kernel, and for processes that have ended but
    /// whose parent has yet to take note.
    fn parse(line: &[u8]) -> Option<Stat> {
        const KERNEL_THREAD: u64 = 0x0020_0000;
        // The name can contain anything, including spaces and brackets.
        let open = line.iter().position(|&b| b == b'(')?;
        let close = line.iter().rposition(|&b| b == b')')?;
        let name = line.get(open + 1..close)?;
        let mut comm = Comm::default();
        let comm_len = name.len().min(comm.len());
        comm[..comm_len].copy_from_slice(&name[..comm_len]);

        let mut fields = str::from_utf8(&line[close + 1..]).ok()?.split_ascii_whitespace();
        let state = fields.next()?;
        let parent = fields.next()?.parse().ok()?;
        let terminal = fields.nth(2)?;
        let flags: u64 = fields.nth(1)?.parse().ok()?;
        let minor_faults: u64 = fields.next()?.parse().ok()?;
        let major_faults: u64 = fields.nth(1)?.parse().ok()?;
        let user: u64 = fields.nth(1)?.parse().ok()?;
        let system: u64 = fields.next()?.parse().ok()?;
        let started = fields.nth(6)?.parse().ok()?;
        if flags & KERNEL_THREAD != 0 || matches!(state, "Z" | "X" | "x") {
            return None;
        }
        Some(Stat {
            comm,
            comm_len,
            parent,
            in_terminal: terminal != "0",
            faults: minor_faults.wrapping_add(major_faults),
            ticks: user.wrapping_add(system),
            started,
        })
    }
}

impl ProcessMeter {
    pub fn new() -> ProcessMeter {
        // SAFETY: these always succeed.
        let (own_uid, ticks, page) =
            unsafe { (libc::geteuid(), libc::sysconf(libc::_SC_CLK_TCK), libc::sysconf(libc::_SC_PAGESIZE)) };
        ProcessMeter {
            own_pid: std::process::id() as i32,
            own_uid,
            ticks_per_second: if ticks > 0 { ticks as f64 } else { 100.0 },
            page_size: if page > 0 { page as u64 } else { 4096 },
            apps: Apps::default(),
            pids: Vec::new(),
            known: HashMap::new(),
            round: 0,
        }
    }

    /// `swapping` says whether any memory is swapped out at all.
    pub fn sample(&mut self, reader: &mut Reader, swapping: bool) -> Vec<Process> {
        self.round = self.round.wrapping_add(1);
        self.list_pids();
        let now = Instant::now();

        let mut strangers = Vec::new();
        for i in 0..self.pids.len() {
            let pid = self.pids[i];
            let Some(stat) = reader.bytes(format_args!("/proc/{pid}/stat")).and_then(Stat::parse) else {
                continue;
            };
            match self.known.get_mut(&pid) {
                Some(known) if known.started == stat.started => {
                    known.update(now, &stat, self.ticks_per_second);
                    known.round = self.round;
                    if known.comm != stat.comm {
                        // It went on to run another program, or took another name.
                        strangers.push((pid, stat));
                    }
                }
                _ => strangers.push((pid, stat)),
            }
        }
        let before = self.known.len();
        let round = self.round;
        self.known.retain(|_, known| known.round == round);
        let changed = !strangers.is_empty() || self.known.len() != before;
        self.meet(reader, strangers, now);
        if changed {
            self.find_main_processes();
        }
        self.measure_memory(reader, swapping);

        // The hash map's order is arbitrary; follow the kernel's instead.
        let mut processes = Vec::with_capacity(self.known.len());
        processes.extend(self.pids.iter().filter_map(|&pid| Some(self.describe(pid, self.known.get(&pid)?))));
        processes
    }

    fn describe(&self, pid: i32, known: &Known) -> Process {
        let identity = &known.identity;
        let app = identity.app.as_ref();
        let app_name = app.map_or(&identity.name, |app| &app.name);
        let name = match app {
            Some(app) if known.is_main => app.name.clone(),
            // Only the main process may go by the name of the app.
            Some(app) if identity.name == app.name => format!("{} Helper", app.name).into(),
            _ => identity.name.clone(),
        };
        Process {
            pid,
            name,
            app: app_name.clone(),
            bundle: app.map(|app| app.bundle.clone()),
            cpu: known.cpu,
            mem: known.resident + known.swapped,
            power_mw: None,
            can_quit: pid > 1
                && pid != self.own_pid
                && !identity.essential
                && (identity.uid == self.own_uid || self.own_uid == 0),
        }
    }

    fn list_pids(&mut self) {
        self.pids.clear();
        let entries = fs::read_dir("/proc").into_iter().flatten().flatten();
        self.pids.extend(entries.filter_map(|entry| entry.file_name().to_str()?.parse::<i32>().ok()));
    }

    /// Get to know processes that are new, or that became something else.
    fn meet(&mut self, reader: &mut Reader, mut strangers: Vec<(i32, Stat)>, now: Instant) {
        if strangers.is_empty() {
            return;
        }
        self.apps.refresh();
        // Parents go before the processes they started, which can take after them.
        strangers.sort_unstable_by_key(|&(pid, stat)| (stat.started, pid));
        for (pid, stat) in strangers {
            let comm = &stat.comm[..stat.comm_len];
            let Some(mut identity) = identity::identify(reader, &mut self.apps, pid, comm, stat.in_terminal) else {
                self.known.remove(&pid);
                continue;
            };
            if let Some(parent) = self.known.get(&stat.parent)
                && parent.identity.adopts(&identity)
            {
                identity.app = parent.identity.app.clone();
            }
            match self.known.get_mut(&pid) {
                Some(known) => {
                    known.identity = identity;
                    known.comm = stat.comm;
                }
                None => {
                    let known = Known {
                        started: stat.started,
                        comm: stat.comm,
                        parent: stat.parent,
                        identity,
                        is_main: false,
                        round: self.round,
                        read_at: now,
                        ticks: stat.ticks,
                        faults: stat.faults,
                        cpu: 0.0,
                        was_active: true,
                        resident: 0,
                        swapped: 0,
                    };
                    self.known.insert(pid, known);
                }
            }
        }
    }

    /// Decide which process of each app is the app itself.
    ///
    /// That is the first one to be started that isn't a helper of another, not
    /// counting the likes of `bwrap` that only prepare things for it. An app that
    /// was opened twice has two.
    fn find_main_processes(&mut self) {
        let mut candidates: Vec<(Arc<str>, bool, u64, i32)> = Vec::new();
        for (&pid, known) in &self.known {
            if let Some(app) = &known.identity.app {
                let leads = known.identity.role == Role::Program && !self.has_parent_in_app(known);
                candidates.push((app.bundle.clone(), !leads, known.started, pid));
            }
        }
        // Each app's best candidate comes first.
        candidates.sort_unstable();
        for known in self.known.values_mut() {
            known.is_main = false;
        }
        for app in candidates.chunk_by(|a, b| a.0 == b.0) {
            let Some(name) = self.known.get(&app[0].3).map(|first| first.identity.name.clone()) else {
                continue;
            };
            for (i, (_, follows, _, pid)) in app.iter().enumerate() {
                if let Some(known) = self.known.get_mut(pid) {
                    known.is_main = i == 0 || (!follows && known.identity.name == name);
                }
            }
        }
    }

    fn has_parent_in_app(&self, known: &Known) -> bool {
        let bundle = |known: &Known| known.identity.app.as_ref().map(|app| app.bundle.clone());
        let own = bundle(known);
        let mut known = known;
        // A chain of parents can't be longer than this unless it was read while
        // it changed, and has a loop in it.
        for _ in 0..self.known.len() {
            match self.known.get(&known.parent) {
                Some(parent) if bundle(parent) == own => {
                    if parent.identity.role != Role::Wrapper {
                        return true;
                    }
                    known = parent;
                }
                _ => return false,
            }
        }
        false
    }

    /// Memory that a process has for itself, in RAM or swapped out: roughly what
    /// ending it would free. Program code and libraries are left out, as those are
    /// shared and can be read from disk again, and so are buffers shared between
    /// processes, which would be counted once for each of them.
    ///
    /// This is what GNOME's System Monitor calls "Memory", plus swap. Dividing up
    /// shared memory fairly makes the kernel walk through all of it, which takes
    /// several times as long as everything else put together.
    fn measure_memory(&mut self, reader: &mut Reader, swapping: bool) {
        /// Idle processes, and the swapped part of all of them, hardly change.
        /// Those are spread out over this many readings.
        const TURNS: u32 = 8;
        for (&pid, known) in &mut self.known {
            let is_due = self.round == 1 || self.round.wrapping_add(pid as u32).is_multiple_of(TURNS);
            if (is_due || known.was_active)
                && let Some(pages) = reader.text(format_args!("/proc/{pid}/statm")).and_then(parse_private_pages)
            {
                known.resident = pages * self.page_size;
                known.was_active = false;
            }
            if !swapping {
                known.swapped = 0;
            } else if is_due && let Some(status) = reader.bytes(format_args!("/proc/{pid}/status")) {
                known.swapped = parse_swapped(status).unwrap_or(0);
            }
        }
    }
}

impl Known {
    fn update(&mut self, now: Instant, stat: &Stat, ticks_per_second: f64) {
        let seconds = now.duration_since(self.read_at).as_secs_f64().max(0.001);
        self.cpu = (stat.ticks.saturating_sub(self.ticks) as f64 / ticks_per_second / seconds) as f32;
        // Using more memory takes page faults, and most processes are idle.
        self.was_active |= (self.ticks, self.faults) != (stat.ticks, stat.faults);
        (self.ticks, self.faults) = (stat.ticks, stat.faults);
        self.read_at = now;
        // Orphans get a new parent.
        self.parent = stat.parent;
    }
}

/// `/proc/<pid>/statm` has the pages in use, those in RAM and the shared ones
/// among them, followed by some numbers of no interest.
fn parse_private_pages(text: &str) -> Option<u64> {
    let mut fields = text.split_ascii_whitespace().skip(1).map(str::parse::<u64>);
    let (resident, shared) = (fields.next()?.ok()?, fields.next()?.ok()?);
    Some(resident.saturating_sub(shared))
}

/// The `VmSwap:    1234 kB` line of `/proc/<pid>/status`.
fn parse_swapped(status: &[u8]) -> Option<u64> {
    let line = status.split(|&b| b == b'\n').find_map(|line| line.strip_prefix(b"VmSwap:"))?;
    let kb: u64 = str::from_utf8(line).ok()?.split_ascii_whitespace().next()?.parse().ok()?;
    Some(kb * 1024)
}

#[cfg(test)]
mod tests {
    use super::super::desktop::App;
    use super::*;

    #[test]
    fn stat_lines() {
        let line = b"4242 (Web (Content) x) S 4200 4100 4100 0 -1 4194560 90210 0 12 0 731 269 0 0 20 0 28 0 \
                     123456 2915336192 60210 18446744073709551615 1 1 0 0 0 0 0 0 0 0 0 0 17 3 0 0 0 0 0\n";
        let stat = Stat::parse(line).unwrap();
        assert_eq!(&stat.comm[..stat.comm_len], b"Web (Content) x");
        assert_eq!((stat.parent, stat.ticks, stat.started, stat.in_terminal), (4200, 1000, 123_456, false));
        assert_eq!(stat.faults, 90_222);

        let kernel = b"17 (ksoftirqd/0) S 2 0 0 0 -1 69238848 0 0 0 0 0 5 0 0 20 0 1 0 9 0 0 0";
        assert_eq!(Stat::parse(kernel), None);
        let zombie = b"17 (sh) Z 2 0 0 0 -1 4194560 0 0 0 0 0 5 0 0 20 0 1 0 9 0 0 0";
        assert_eq!(Stat::parse(zombie), None);
        assert_eq!(Stat::parse(b""), None);
        assert_eq!(Stat::parse(b"1 (x) S 0"), None);
    }

    #[test]
    fn memory_files() {
        assert_eq!(parse_private_pages("71356 2700 900 1200 0 3000 0\n"), Some(1800));
        assert_eq!(parse_private_pages("0 0 0 0 0 0 0\n"), Some(0));
        assert_eq!(parse_swapped(b"Name:\tx\nVmRSS:\t  99 kB\nVmSwap:\t    12 kB\nThreads:\t1\n"), Some(12 * 1024));
        assert_eq!(parse_swapped(b"Name:\tkthreadd\n"), None);
    }

    /// `(pid, parent, name, role)`, started in the order of their pids.
    fn mains(processes: &[(i32, i32, &str, Role)]) -> Vec<i32> {
        let app = Arc::new(App { name: "App".into(), bundle: "/app.desktop".into(), opens_others: None });
        let mut meter = ProcessMeter::new();
        for &(pid, parent, name, role) in processes {
            let identity = Identity {
                name: name.into(),
                app: Some(app.clone()),
                role,
                uid: 1000,
                essential: false,
                in_terminal: false,
            };
            let known = Known {
                started: pid as u64,
                comm: Comm::default(),
                parent,
                identity,
                is_main: false,
                round: 0,
                read_at: Instant::now(),
                ticks: 0,
                faults: 0,
                cpu: 0.0,
                was_active: false,
                resident: 0,
                swapped: 0,
            };
            meter.known.insert(pid, known);
        }
        meter.find_main_processes();
        let mut mains: Vec<i32> = meter.known.iter().filter(|(_, known)| known.is_main).map(|(&pid, _)| pid).collect();
        mains.sort_unstable();
        mains
    }

    #[test]
    fn main_processes() {
        use Role::{Helper, Program, Wrapper};
        // The crash handler of a browser lets go of its parent.
        let browser = [
            (10, 1, "chrome", Program),
            (12, 1, "chrome_crashpad_handler", Program),
            (13, 10, "App Helper", Helper),
            (14, 13, "App Helper (Renderer)", Helper),
        ];
        assert_eq!(mains(&browser), [10]);
        let sandboxed = [
            (20, 1, "bwrap", Wrapper),
            (21, 20, "xdg-dbus-proxy", Wrapper),
            (22, 20, "bwrap", Wrapper),
            (23, 22, "spotify", Program),
            (24, 23, "App Helper", Helper),
        ];
        assert_eq!(mains(&sandboxed), [23]);
        let opened_twice = [(30, 1, "gimp", Program), (31, 30, "script-fu", Program), (40, 1, "gimp", Program)];
        assert_eq!(mains(&opened_twice), [30, 40]);
        // Always at least one, whatever is left.
        assert_eq!(mains(&[(50, 1, "sh", Wrapper), (51, 50, "bash", Wrapper)]), [50]);
        // Two that claim to be each other's parent.
        assert_eq!(mains(&[(60, 61, "sh", Wrapper), (61, 60, "bash", Wrapper)]), [60]);
    }
}
