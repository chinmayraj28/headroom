//! Processor load per core, and what kind of core each one is.

use super::reader::Reader;
use crate::model::{Core, CoreKind, Cpu};

/// Time a core has spent since boot, in clock ticks.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Ticks {
    core: u32,
    user: u64,
    system: u64,
    /// Idle, or taken by another virtual machine.
    other: u64,
}

/// The `cpuN` lines of `/proc/stat`. Cores that are switched off have none.
fn parse_stat(text: &str, out: &mut Vec<Ticks>) {
    out.clear();
    for line in text.lines().skip_while(|line| !line.starts_with("cpu")).take_while(|line| line.starts_with("cpu")) {
        let mut columns = line["cpu".len()..].split(' ');
        // The first line has no number: it is the sum of the others.
        let Some(core) = columns.next().and_then(|n| n.parse().ok()) else {
            continue;
        };
        let mut next = || columns.next().and_then(|n| n.parse::<u64>().ok()).unwrap_or(0);
        // Time spent running virtual machines comes last, but is already in `user`.
        let [user, nice, system, idle, iowait, irq, softirq, steal] = std::array::from_fn(|_| next());
        out.push(Ticks { core, user: user + nice, system: system + irq + softirq, other: idle + iowait + steal });
    }
}

#[derive(Default)]
pub struct CpuMeter {
    now: Vec<Ticks>,
    last: Vec<Ticks>,
    kinds: Vec<CoreKind>,
}

impl CpuMeter {
    /// Load since the previous call; all zero the first time.
    pub fn sample(&mut self, reader: &mut Reader) -> Cpu {
        let threads = reader.text(format_args!("/proc/loadavg")).and_then(parse_threads).unwrap_or(0);
        let Some(text) = reader.text(format_args!("/proc/stat")) else {
            return Cpu { threads, ..Cpu::default() };
        };
        parse_stat(text, &mut self.now);
        let same_cores = self.now.iter().map(|t| t.core).eq(self.last.iter().map(|t| t.core));
        if !same_cores || self.kinds.is_empty() {
            self.kinds = core_kinds(reader, &self.now);
        }
        let cpu = self.load(threads);
        std::mem::swap(&mut self.now, &mut self.last);
        cpu
    }

    fn load(&self, threads: u32) -> Cpu {
        let (mut user, mut system, mut all) = (0, 0, 0);
        let mut cores = Vec::with_capacity(self.now.len());
        for (i, new) in self.now.iter().enumerate() {
            // Cores that were just switched on start from here.
            let old = match self.last.get(i) {
                Some(old) if old.core == new.core => old,
                _ => self.last.iter().find(|old| old.core == new.core).unwrap_or(new),
            };
            // The kernel lets idle time step back a little now and then.
            let core_user = new.user.saturating_sub(old.user);
            let core_system = new.system.saturating_sub(old.system);
            let core_all = core_user + core_system + new.other.saturating_sub(old.other);
            user += core_user;
            system += core_system;
            all += core_all;
            let kind = self.kinds.get(i).copied().unwrap_or(CoreKind::Performance);
            cores.push(Core { kind, load: fraction(core_user + core_system, core_all) });
        }
        Cpu { user: fraction(user, all), system: fraction(system, all), cores, threads }
    }
}

fn fraction(part: u64, whole: u64) -> f32 {
    if whole == 0 { 0.0 } else { (part as f64 / whole as f64) as f32 }
}

/// `0.20 0.18 0.12 1/1080 11206`: the fourth field is running/total threads.
fn parse_threads(text: &str) -> Option<u32> {
    text.split_ascii_whitespace().nth(3)?.split_once('/')?.1.parse().ok()
}

fn core_kinds(reader: &mut Reader, cores: &[Ticks]) -> Vec<CoreKind> {
    // Intel's hybrid chips have a separate performance counter for each kind.
    if let Some(list) = reader.text(format_args!("/sys/devices/cpu_atom/cpus")) {
        return cores.iter().map(|t| if in_list(list, t.core) { EFFICIENCY } else { PERFORMANCE }).collect();
    }
    // On ARM the scheduler knows how much work each core can do.
    let mut capacity = |t: &Ticks| reader.value(format_args!("/sys/devices/system/cpu/cpu{}/cpu_capacity", t.core));
    kinds_by_capacity(&cores.iter().map_while(&mut capacity).collect::<Vec<u32>>(), cores.len())
}

const PERFORMANCE: CoreKind = CoreKind::Performance;
const EFFICIENCY: CoreKind = CoreKind::Efficiency;

/// The smallest cores are the efficient ones, if they are clearly smaller than
/// the largest. Otherwise identical cores can differ by a few percent.
fn kinds_by_capacity(capacities: &[u32], count: usize) -> Vec<CoreKind> {
    let (smallest, largest) = capacities.iter().fold((u32::MAX, 0), |(lo, hi), &c| (lo.min(c), hi.max(c)));
    if capacities.len() != count || u64::from(smallest) * 4 > u64::from(largest) * 3 {
        return vec![PERFORMANCE; count];
    }
    let limit = smallest + smallest / 10;
    capacities.iter().map(|&c| if c <= limit { EFFICIENCY } else { PERFORMANCE }).collect()
}

/// Whether a list like `0-3,8,10-11` includes `number`.
fn in_list(list: &str, number: u32) -> bool {
    list.trim().split(',').any(|range| {
        let (first, last) = range.split_once('-').unwrap_or((range, range));
        matches!((first.parse::<u32>(), last.parse::<u32>()), (Ok(a), Ok(b)) if (a..=b).contains(&number))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const BEFORE: &str = "\
cpu  2200 100 700 9000 500 30 70 0 1000 0
cpu0 1100 100 400 4000 500 30 70 0 1000 0
cpu2 1100 0 300 5000 0 0 0 0 0 0
intr 1234 5 6 7
ctxt 99
";
    const AFTER: &str = "\
cpu  2260 100 720 9090 530 30 70 0 1050 0
cpu0 1160 100 410 4000 530 30 70 0 1050 0
cpu2 1100 0 310 5090 0 0 0 0 0 0
cpu3 500 0 500 500 0 0 0 0 0 0
intr 1234 5 6 7
";

    #[test]
    fn load_is_the_difference() {
        let mut meter = CpuMeter { kinds: vec![PERFORMANCE; 2], ..CpuMeter::default() };
        parse_stat(BEFORE, &mut meter.now);
        assert_eq!(meter.now[0], Ticks { core: 0, user: 1200, system: 500, other: 4500 });
        assert_eq!(meter.now.len(), 2);
        std::mem::swap(&mut meter.now, &mut meter.last);
        parse_stat(AFTER, &mut meter.now);
        let cpu = meter.load(7);
        // Waiting for the disk is idle, and guest time isn't counted twice.
        assert_eq!(cpu.cores[0].load, 0.7);
        assert_eq!(cpu.cores[1].load, 0.1);
        assert_eq!(cpu.cores[2].load, 0.0, "a core that was off has no history");
        assert_eq!((cpu.user, cpu.system), (0.3, 0.1));
        assert_eq!(cpu.threads, 7);
    }

    #[test]
    fn hybrid_chips() {
        // A Core i7-12700H: 6 hyper-threaded fast cores, then 8 small ones.
        assert!(!in_list("12-19\n", 11));
        assert!(in_list("12-19\n", 12) && in_list("12-19\n", 19));
        assert!(in_list("0,2-3,9", 9) && !in_list("0,2-3,9", 1) && !in_list("\n", 0));

        use CoreKind::{Efficiency as E, Performance as P};
        // Rockchip RK3588, whose fast cores are not all rated the same.
        assert_eq!(kinds_by_capacity(&[530, 530, 530, 530, 1008, 1008, 1024, 1024], 8), [E, E, E, E, P, P, P, P]);
        assert_eq!(kinds_by_capacity(&[250, 250, 620, 620, 1024], 5), [E, E, P, P, P]);
        assert_eq!(kinds_by_capacity(&[1008, 1024], 2), [P, P]);
        assert_eq!(kinds_by_capacity(&[], 2), [P, P]);
    }

    #[test]
    fn threads() {
        assert_eq!(parse_threads("0.20 0.18 0.12 1/1080 11206\n"), Some(1080));
        assert_eq!(parse_threads(""), None);
    }
}
