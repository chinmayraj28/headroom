//! The process list, with processor time, memory and energy per process.

use super::ffi;
use super::identity::{Identity, Resolver};
use super::kernel::Timebase;
use crate::model::Process;
use std::collections::HashMap;
use std::ffi::c_int;
use std::io::{self, Read};
use std::mem::size_of;
use std::process::{Command, Stdio};
use std::ptr;
use std::time::{Duration, Instant};

pub struct ProcessMeter {
    own_pid: i32,
    own_uid: libc::uid_t,
    timebase: Timebase,
    resolver: Resolver,
    /// The newest `rusage_info` version this kernel knows.
    rusage_version: c_int,
    pids: Vec<i32>,
    known: HashMap<i32, Known>,
    round: u32,
    ps: Ps,
}

/// What is remembered about a process between readings.
struct Known {
    key: Key,
    identity: Identity,
    /// The round in which it was last seen.
    round: u32,
    /// The counters of the last reading, to take the next difference from.
    last: Option<(Instant, Usage)>,
    shown: Option<Figures>,
}

/// Tells processes apart even when a pid is reused or replaces its program.
type Key = (u64, i32);

#[derive(Clone, Copy)]
struct Usage {
    cpu_ns: u64,
    energy_nj: u64,
    mem: u64,
}

#[derive(Clone, Copy)]
struct Figures {
    cpu: f32,
    mem: u64,
    power_mw: Option<f32>,
}

impl Known {
    fn update(&mut self, now: Instant, usage: Usage) {
        let (then, last) = self.last.replace((now, usage)).unwrap_or((now, usage));
        let seconds = now.duration_since(then).as_secs_f64().max(0.001);
        let cpu_ns = usage.cpu_ns.saturating_sub(last.cpu_ns) as f64;
        let energy_nj = usage.energy_nj.saturating_sub(last.energy_nj) as f64;
        self.shown = Some(Figures {
            cpu: (cpu_ns / 1e9 / seconds) as f32,
            mem: usage.mem,
            // The counter stays at zero on hardware that does not measure energy.
            power_mw: (last.energy_nj > 0).then_some((energy_nj / 1e6 / seconds) as f32),
        });
    }
}

impl ProcessMeter {
    pub fn new() -> ProcessMeter {
        ProcessMeter {
            own_pid: std::process::id() as i32,
            // SAFETY: always succeeds.
            own_uid: unsafe { libc::geteuid() },
            timebase: Timebase::new(),
            resolver: Resolver::new(),
            rusage_version: ffi::RUSAGE_INFO_V6,
            pids: Vec::new(),
            known: HashMap::new(),
            round: 0,
            ps: Ps::default(),
        }
    }

    pub fn sample(&mut self) -> Vec<Process> {
        self.round = self.round.wrapping_add(1);
        self.list_pids();
        let now = Instant::now();

        // Without root the kernel only tells us about our own user's processes.
        let sees_everything = self.own_uid == 0;
        let mut any_foreign = false;
        for i in 0..self.pids.len() {
            let pid = self.pids[i];
            let Some(process) = self.recognise(pid) else {
                continue;
            };
            if process.identity.uid == self.own_uid || sees_everything {
                if let Some(usage) = self.usage(pid)
                    && let Some(process) = self.known.get_mut(&pid)
                {
                    process.update(now, usage);
                }
            } else {
                any_foreign = true;
            }
        }
        let round = self.round;
        self.known.retain(|_, process| process.round == round);

        if any_foreign && let Some(now) = self.ps.refresh() {
            for (pid, usage) in self.ps.rows() {
                if let Some(process) = self.known.get_mut(&pid)
                    && process.identity.uid != self.own_uid
                {
                    process.update(now, usage);
                }
            }
        }

        // The hash map's order is arbitrary; follow the kernel's instead.
        let mut processes = Vec::with_capacity(self.known.len());
        processes.extend(self.pids.iter().filter_map(|pid| {
            let Known { identity, shown, .. } = self.known.get(pid)?;
            let shown = (*shown)?;
            Some(Process {
                pid: *pid,
                name: identity.name.clone(),
                app: identity.app.clone(),
                bundle: identity.bundle.clone(),
                cpu: shown.cpu,
                mem: shown.mem,
                power_mw: shown.power_mw,
                can_quit: *pid > 1
                    && *pid != self.own_pid
                    && !identity.essential
                    && (identity.uid == self.own_uid || sees_everything),
            })
        }));
        processes
    }

    fn list_pids(&mut self) {
        // SAFETY: with no buffer it only returns a count, which has some slack.
        let expected = unsafe { ffi::proc_listallpids(ptr::null_mut(), 0) };
        self.pids.clear();
        self.pids.resize(expected.max(0) as usize + 32, 0);
        let bytes = self.pids.len() * size_of::<i32>();
        // SAFETY: `bytes` is the size of the buffer.
        let found = unsafe { ffi::proc_listallpids(self.pids.as_mut_ptr().cast(), bytes as c_int) };
        self.pids.truncate(found.max(0) as usize);
    }

    /// Look a process up, or get to know it if it is new.
    fn recognise(&mut self, pid: i32) -> Option<&Known> {
        let key = key(pid);
        if self.known.get(&pid).is_none_or(|known| known.key != key) {
            self.known.remove(&pid);
            let identity = self.resolver.identify(pid)?;
            self.known.insert(pid, Known { key, identity, round: self.round, last: None, shown: None });
        }
        let known = self.known.get_mut(&pid)?;
        known.round = self.round;
        Some(known)
    }

    fn usage(&mut self, pid: i32) -> Option<Usage> {
        let mut info = ffi::RusageInfo::default();
        loop {
            // SAFETY: the buffer is as large as the newest version asked for.
            let rc = unsafe { ffi::proc_pid_rusage(pid, self.rusage_version, (&raw mut info).cast()) };
            if rc == 0 {
                break;
            }
            let unknown_version = io::Error::last_os_error().raw_os_error() == Some(libc::EINVAL);
            self.rusage_version = match self.rusage_version {
                ffi::RUSAGE_INFO_V6 if unknown_version => ffi::RUSAGE_INFO_V4,
                ffi::RUSAGE_INFO_V4 if unknown_version => ffi::RUSAGE_INFO_V2,
                _ => return None,
            };
        }
        Some(Usage {
            cpu_ns: self.timebase.to_ns(info.user_time.saturating_add(info.system_time)),
            energy_nj: info.energy_nj,
            mem: info.phys_footprint,
        })
    }
}

/// Falls back to zeroes, which leaves only the pid to tell processes apart.
fn key(pid: i32) -> Key {
    const SIZE: c_int = size_of::<ffi::ProcUniqIdentifierInfo>() as c_int;
    let mut info = ffi::ProcUniqIdentifierInfo::default();
    // SAFETY: the size passed is that of the struct.
    unsafe {
        ffi::proc_pidinfo(pid, ffi::PROC_PIDUNIQIDENTIFIERINFO, 0, (&raw mut info).cast(), SIZE);
    }
    (info.uniqueid, info.idversion)
}

/// Readings of other users' processes, by way of `/bin/ps`, which is allowed to
/// see them. Starting a program is comparatively costly, so not on every sample.
#[derive(Default)]
struct Ps {
    output: Vec<u8>,
    ran_at: Option<Instant>,
}

impl Ps {
    /// Slightly under three seconds, so a one second timer that fires a little
    /// early does not stretch it to four.
    const INTERVAL: Duration = Duration::from_millis(2900);

    /// Run `ps` if it is due. Returns when the new readings were taken.
    fn refresh(&mut self) -> Option<Instant> {
        if self.ran_at.is_some_and(|at| at.elapsed() < Self::INTERVAL) {
            return None;
        }
        let now = Instant::now();
        self.ran_at = Some(now);
        self.run().ok()?;
        Some(now)
    }

    fn run(&mut self) -> io::Result<()> {
        self.output.clear();
        let mut child = Command::new("/bin/ps")
            .args(["-A", "-o", "pid=", "-o", "rss=", "-o", "time="])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        let read = match child.stdout.take() {
            Some(mut stdout) => stdout.read_to_end(&mut self.output),
            None => Ok(0),
        };
        child.wait()?;
        read.map(drop)
    }

    fn rows(&self) -> impl Iterator<Item = (i32, Usage)> {
        self.output.split(|&byte| byte == b'\n').filter_map(|line| parse_ps_row(str::from_utf8(line).ok()?))
    }
}

/// `  123  45678   12:34.56`: pid, resident kilobytes, processor time.
fn parse_ps_row(line: &str) -> Option<(i32, Usage)> {
    let mut columns = line.split_whitespace();
    let pid = columns.next()?.parse().ok()?;
    let resident_kb: u64 = columns.next()?.parse().ok()?;
    let seconds = columns
        .next()?
        .split(':')
        .try_fold(0.0, |total, part| part.parse::<f64>().ok().map(|part| total * 60.0 + part))?;
    let usage = Usage { cpu_ns: (seconds * 1e9) as u64, energy_nj: 0, mem: resident_kb * 1024 };
    Some((pid, usage))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_ps_rows() {
        let (pid, usage) = parse_ps_row("  388 123456 151:07.25").unwrap();
        assert_eq!((pid, usage.mem), (388, 123_456 * 1024));
        assert_eq!(usage.cpu_ns, 9_067_250_000_000);
        assert!(parse_ps_row("").is_none());
        assert!(parse_ps_row("1 2 -").is_none());
    }
}
