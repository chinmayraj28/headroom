//! The process list, with processor time and memory per process.

use super::identity::{Identity, Resolver};
use super::nt::ProcessList;
use crate::model::Process;
use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};
use std::time::Instant;

/// Not a program but a placeholder for unused processor time.
const IDLE: i32 = 0;

/// When each process in the last reading was started. Windows is quick to give
/// the number of a finished process to a new one, and this keeps a click on
/// "quit" from hitting the newcomer.
static STARTED: Mutex<Vec<(i32, i64)>> = Mutex::new(Vec::new());

/// When the process last shown as `pid` was started.
pub fn started(pid: i32) -> Option<i64> {
    let started = STARTED.lock().unwrap_or_else(PoisonError::into_inner);
    started.iter().find(|&&(listed, _)| listed == pid).map(|&(_, created)| created)
}

pub struct ProcessMeter {
    resolver: Resolver,
    list: ProcessList,
    listed_at: Option<Instant>,
    known: HashMap<i32, Known>,
    round: u32,
    last_sample: Option<Instant>,
}

/// What is remembered about a process between readings.
pub struct Known {
    /// Tells it apart from a later process with the same number.
    created: i64,
    pub identity: Identity,
    /// The round in which it was last seen.
    round: u32,
    cpu_time: u64,
}

impl ProcessMeter {
    pub fn new() -> ProcessMeter {
        ProcessMeter {
            resolver: Resolver::new(),
            list: ProcessList::default(),
            listed_at: None,
            known: HashMap::new(),
            round: 0,
            last_sample: None,
        }
    }

    /// Fetch the list that the other functions report on.
    pub fn refresh(&mut self) {
        self.list.refresh();
        self.listed_at = Some(Instant::now());
    }

    /// The working set of the process that holds compressed memory is exactly that.
    pub fn compressed_memory(&self) -> u64 {
        let is_store = |name: &[u16]| ["Memory Compression", "MemCompression"].iter().any(|n| name_is(name, n));
        self.list.iter().find(|p| is_store(p.name)).map_or(0, |p| p.working_set)
    }

    pub fn thread_count(&self) -> u32 {
        self.list.iter().filter(|p| p.pid != IDLE).map(|p| p.threads).sum()
    }

    /// Processor use is averaged since the previous call; zero the first time.
    pub fn sample(&mut self) -> Vec<Process> {
        self.round = self.round.wrapping_add(1);
        let now = self.listed_at.unwrap_or_else(Instant::now);
        let seconds =
            self.last_sample.replace(now).map_or(1.0, |last| now.duration_since(last).as_secs_f64()).max(0.001);

        let mut processes = Vec::with_capacity(self.known.len() + 16);
        // Parents come before their children, because the list is in order of age.
        for p in self.list.iter().filter(|p| p.pid != IDLE) {
            if self.known.get(&p.pid).is_none_or(|known| known.created != p.created) {
                self.known.remove(&p.pid);
                // A parent younger than its child only happens to have the number.
                let parent = self.known.get(&p.parent).filter(|parent| parent.created <= p.created);
                let apps = self.known.values().map(|known| &known.identity.app);
                let identity = self.resolver.identify(&p, parent.map(|parent| &parent.identity), apps);
                let known = Known { created: p.created, identity, round: self.round, cpu_time: p.cpu_time };
                self.known.insert(p.pid, known);
            }
            let Some(known) = self.known.get_mut(&p.pid) else {
                continue;
            };
            known.round = self.round;
            let cpu_time = p.cpu_time.saturating_sub(std::mem::replace(&mut known.cpu_time, p.cpu_time));
            processes.push(Process {
                pid: p.pid,
                name: known.identity.name.clone(),
                app: known.identity.app.name.clone(),
                bundle: known.identity.app.bundle.clone(),
                cpu: (cpu_time as f64 / 1e7 / seconds) as f32,
                mem: p.private_working_set,
                power_mw: None,
                can_quit: known.identity.can_quit,
            });
        }
        let round = self.round;
        self.known.retain(|_, known| known.round == round);

        let mut started = STARTED.lock().unwrap_or_else(PoisonError::into_inner);
        started.clear();
        started.extend(self.known.iter().map(|(&pid, known)| (pid, known.created)));
        processes
    }
}

fn name_is(name: &[u16], expected: &str) -> bool {
    name.iter().copied().eq(expected.encode_utf16())
}
