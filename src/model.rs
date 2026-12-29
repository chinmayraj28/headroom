//! Plain data describing one reading of the machine. No OS calls here.

use std::sync::Arc;

pub const KB: u64 = 1024;
pub const MB: u64 = 1024 * KB;
pub const GB: u64 = 1024 * MB;

/// The kernel's own opinion of memory pressure.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Pressure {
    #[default]
    Normal,
    Warning,
    Critical,
}

/// All sizes in bytes. `app + wired + compressed` is what counts as used;
/// `cached` can be handed back at any time so it counts as available.
#[derive(Clone, Copy, Debug, Default)]
pub struct Memory {
    pub total: u64,
    pub app: u64,
    pub wired: u64,
    pub compressed: u64,
    pub cached: u64,
    pub swap_used: u64,
    pub pressure: Pressure,
}

impl Memory {
    pub fn used(&self) -> u64 {
        (self.app + self.wired + self.compressed).min(self.total)
    }
    pub fn available(&self) -> u64 {
        self.total - self.used()
    }
    /// 0..=1
    pub fn used_fraction(&self) -> f32 {
        if self.total == 0 { 0.0 } else { self.used() as f32 / self.total as f32 }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CoreKind {
    Performance,
    Efficiency,
}

#[derive(Clone, Copy, Debug)]
pub struct Core {
    pub kind: CoreKind,
    /// 0..=1
    pub load: f32,
}

/// Fractions of the whole machine, 0..=1.
#[derive(Clone, Debug, Default)]
pub struct Cpu {
    pub user: f32,
    pub system: f32,
    pub cores: Vec<Core>,
    pub threads: u32,
}

impl Cpu {
    pub fn total(&self) -> f32 {
        (self.user + self.system).clamp(0.0, 1.0)
    }
}

/// Rates are bytes per second; totals are bytes since boot.
#[derive(Clone, Copy, Debug, Default)]
pub struct Network {
    pub down: f64,
    pub up: f64,
    pub total_down: u64,
    pub total_up: u64,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Disk {
    pub total: u64,
    pub free: u64,
    pub read: f64,
    pub write: f64,
    pub total_read: u64,
    pub total_written: u64,
}

#[derive(Clone, Debug)]
pub struct Gpu {
    pub name: Arc<str>,
    /// 0..=1
    pub load: f32,
}

#[derive(Clone, Copy, Debug)]
pub struct Battery {
    /// 0..=1
    pub level: f32,
    pub charging: bool,
    pub plugged_in: bool,
    /// Minutes until empty (or until full while charging), when known.
    pub minutes_left: Option<u32>,
}

#[derive(Clone, Debug)]
pub struct Process {
    pub pid: i32,
    pub name: Arc<str>,
    /// Name of the app that owns this process ("Google Chrome" for every Chrome helper).
    /// Equal to `name` for things that are not part of an app.
    pub app: Arc<str>,
    /// Path of the owning `.app` bundle, if any. Used for icons and grouping.
    pub bundle: Option<Arc<str>>,
    /// Fraction of ONE core, so 1.0 == 100% and a process can exceed it.
    pub cpu: f32,
    /// Physical footprint in bytes (what Activity Monitor calls "Memory").
    pub mem: u64,
    /// Average draw since the previous reading, in milliwatts, when the OS will say.
    pub power_mw: Option<f32>,
    /// False for processes owned by someone else and those macOS cannot run without.
    pub can_quit: bool,
}

/// One complete reading.
#[derive(Clone, Debug, Default)]
pub struct Snapshot {
    pub memory: Memory,
    pub cpu: Cpu,
    pub network: Network,
    pub disk: Disk,
    pub gpu: Option<Gpu>,
    pub battery: Option<Battery>,
    pub processes: Vec<Process>,
}

/// Processes belonging to the same app, added together.
#[derive(Clone, Debug)]
pub struct AppGroup {
    pub name: Arc<str>,
    pub bundle: Option<Arc<str>>,
    pub pids: Vec<i32>,
    /// The ones that may be stopped. An app can have a helper that belongs to the
    /// system, such as an updater, without that making the app itself off limits.
    pub stoppable: Vec<i32>,
    pub cpu: f32,
    pub mem: u64,
    /// Milliwatts, counting only processes the OS reports on.
    pub power_mw: f32,
    pub can_quit: bool,
}

/// Group processes by owning app, largest memory first.
pub fn group_apps(processes: &[Process]) -> Vec<AppGroup> {
    use std::collections::HashMap;
    let mut index: HashMap<&str, usize> = HashMap::new();
    let mut out: Vec<AppGroup> = Vec::new();
    for p in processes {
        let key = p.bundle.as_deref().unwrap_or(&p.app);
        let i = *index.entry(key).or_insert_with(|| {
            out.push(AppGroup {
                name: p.app.clone(),
                bundle: p.bundle.clone(),
                pids: Vec::new(),
                stoppable: Vec::new(),
                cpu: 0.0,
                mem: 0,
                power_mw: 0.0,
                can_quit: false,
            });
            out.len() - 1
        });
        let g = &mut out[i];
        g.pids.push(p.pid);
        g.cpu += p.cpu;
        g.mem += p.mem;
        g.power_mw += p.power_mw.unwrap_or(0.0);
        if p.can_quit {
            g.stoppable.push(p.pid);
            // The process named after the app is the app; the rest are its helpers.
            g.can_quit |= p.name == p.app;
        }
    }
    for g in &mut out {
        g.can_quit |= g.stoppable.len() == g.pids.len();
    }
    out.sort_by(|a, b| b.mem.cmp(&a.mem).then_with(|| a.name.cmp(&b.name)));
    out
}

/// The one-word answer.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Health {
    #[default]
    Healthy,
    Busy,
    Strained,
    Critical,
}

impl Health {
    /// The kernel's pressure level leads; how full memory is and how much has
    /// spilled to swap only refine it. A Mac that is 80% full with normal
    /// pressure is working as designed, so fullness alone never says Critical.
    pub fn of(m: &Memory) -> Health {
        let used = m.used_fraction();
        let swap = if m.total == 0 { 0.0 } else { m.swap_used as f32 / m.total as f32 };
        match m.pressure {
            Pressure::Critical => Health::Critical,
            Pressure::Warning if used > 0.92 || swap > 0.75 => Health::Critical,
            Pressure::Warning => Health::Strained,
            Pressure::Normal if used > 0.92 => Health::Strained,
            Pressure::Normal if used > 0.82 || swap > 0.5 => Health::Busy,
            Pressure::Normal => Health::Healthy,
        }
    }
    pub fn word(self) -> &'static str {
        match self {
            Health::Healthy => "Healthy",
            Health::Busy => "Busy",
            Health::Strained => "Strained",
            Health::Critical => "Critical",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mem(used_gb: f32, swap_gb: f32, pressure: Pressure) -> Memory {
        Memory {
            total: 16 * GB,
            app: (used_gb * GB as f32) as u64,
            swap_used: (swap_gb * GB as f32) as u64,
            pressure,
            ..Default::default()
        }
    }

    #[test]
    fn health_levels() {
        assert_eq!(Health::of(&mem(12.3, 2.5, Pressure::Normal)), Health::Healthy);
        assert_eq!(Health::of(&mem(13.8, 2.5, Pressure::Normal)), Health::Busy);
        assert_eq!(Health::of(&mem(15.0, 2.5, Pressure::Normal)), Health::Strained);
        assert_eq!(Health::of(&mem(13.0, 2.5, Pressure::Warning)), Health::Strained);
        assert_eq!(Health::of(&mem(15.5, 2.5, Pressure::Warning)), Health::Critical);
        assert_eq!(Health::of(&mem(8.0, 0.0, Pressure::Critical)), Health::Critical);
    }

    #[test]
    fn groups_by_bundle() {
        let p = |pid, name: &str, app: &str, bundle: Option<&str>, mem, can_quit| Process {
            pid,
            name: name.into(),
            app: app.into(),
            bundle: bundle.map(Into::into),
            cpu: 0.1,
            mem,
            power_mw: None,
            can_quit,
        };
        let g = group_apps(&[
            p(1, "node", "node", None, 10, true),
            p(2, "Chrome", "Chrome", Some("/A/Chrome.app"), 5, true),
            p(3, "Chrome Helper", "Chrome", Some("/A/Chrome.app"), 7, false),
        ]);
        assert_eq!(g.len(), 2);
        assert_eq!((&*g[0].name, g[0].mem, g[0].pids.len()), ("Chrome", 12, 2));
        // The system's helper doesn't stop Chrome from being quit, and is left alone.
        assert_eq!((g[0].can_quit, &g[0].stoppable[..]), (true, &[2][..]));

        let g = group_apps(&[
            p(4, "Finder", "Finder", Some("/S/Finder.app"), 5, false),
            p(5, "Finder Helper", "Finder", Some("/S/Finder.app"), 7, true),
        ]);
        assert!(!g[0].can_quit);
    }
}
