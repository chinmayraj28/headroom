//! How memory is being used, from `/proc/meminfo` and friends.

use super::reader::Reader;
use crate::model::{MB, Memory, Pressure};

/// The fields of `/proc/meminfo` that matter here, in bytes. Those the kernel
/// is too old to have stay at zero.
#[derive(Clone, Copy, Debug, Default)]
struct Meminfo {
    total: u64,
    free: u64,
    available: Option<u64>,
    /// File contents and other things that can be read or built again.
    reclaimable: u64,
    /// What the kernel holds for itself and cannot give back.
    kernel: u64,
    /// Size of the compressed pool in front of a swap device.
    zswap: u64,
    /// How much was put in that pool, before compression.
    zswapped: u64,
    swap_total: u64,
    swap_free: u64,
}

impl Meminfo {
    fn parse(text: &str) -> Meminfo {
        let mut info = Meminfo::default();
        let (mut shared, mut stacks, mut vmalloc) = (0, 0, 0);
        for line in text.lines() {
            let Some((key, value)) = line.split_once(':') else {
                continue;
            };
            let Some(kb) = value.split_ascii_whitespace().next().and_then(|n| n.parse::<u64>().ok()) else {
                continue;
            };
            let bytes = kb.saturating_mul(1024);
            match key {
                "MemTotal" => info.total = bytes,
                "MemFree" => info.free = bytes,
                "MemAvailable" => info.available = Some(bytes),
                "Buffers" | "Cached" | "SReclaimable" => info.reclaimable += bytes,
                "Shmem" => shared = bytes,
                "SUnreclaim" | "PageTables" | "SecPageTables" | "Percpu" | "Hugetlb" => info.kernel += bytes,
                "KernelStack" => stacks = bytes,
                "VmallocUsed" => vmalloc = bytes,
                "Zswap" => info.zswap = bytes,
                "Zswapped" => info.zswapped = bytes,
                "SwapTotal" => info.swap_total = bytes,
                "SwapFree" => info.swap_free = bytes,
                _ => {}
            }
        }
        // Shared memory is counted as cached, but there is no file to reread it from.
        info.reclaimable = info.reclaimable.saturating_sub(shared);
        // Kernel stacks usually come out of the vmalloc area, so don't add them twice.
        info.kernel += stacks.max(vmalloc);
        info
    }

    fn available(&self) -> u64 {
        // Kernels before 3.14 leave the estimate to us.
        self.available.unwrap_or(self.free + self.reclaimable).min(self.total)
    }
}

/// Swap in use, split by whether it lives on a disk or in compressed memory.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Swap {
    disk: u64,
    zram: u64,
}

/// `/proc/swaps`: a heading, then `/dev/zram0  partition  8388604  1024  100`.
fn parse_swaps(text: &str, mut on_zram: impl FnMut(&str)) -> Swap {
    let mut swap = Swap::default();
    for line in text.lines().skip(1) {
        // The path may hold anything but white space, so it is safe to split.
        let mut columns = line.split_ascii_whitespace();
        let (Some(path), Some(used)) = (columns.next(), columns.nth(2)) else {
            continue;
        };
        let used = used.parse::<u64>().unwrap_or(0).saturating_mul(1024);
        match path.strip_prefix("/dev/") {
            Some(device) if device.starts_with("zram") => {
                swap.zram += used;
                on_zram(device);
            }
            _ => swap.disk += used,
        }
    }
    swap
}

/// The third number of a zram `mm_stat` is the memory it takes up in total.
fn parse_mm_stat(text: &str) -> u64 {
    text.split_ascii_whitespace().nth(2).and_then(|n| n.parse().ok()).unwrap_or(0)
}

/// Share of the last ten seconds, in percent, lost to waiting for memory: by at
/// least one task, and by all of them at once.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Stalls {
    some: f32,
    full: f32,
}

impl Stalls {
    fn parse(text: &str) -> Stalls {
        let average = |kind: &str| {
            let line = text.lines().find_map(|line| line.strip_prefix(kind))?;
            line.split_ascii_whitespace().find_map(|field| field.strip_prefix("avg10="))?.parse().ok()
        };
        Stalls { some: average("some").unwrap_or(0.0), full: average("full").unwrap_or(0.0) }
    }
}

/// Linux has no single verdict like the one macOS gives, so this makes one.
///
/// A healthy desktop spends next to no time stalled. At a tenth of the time it
/// feels sluggish, and once everything stands still for a quarter of the time it
/// is barely usable; `systemd-oomd` starts ending programs not far beyond that.
/// Stalls only count while memory is short, because a container that runs into
/// its own limit also causes them.
///
/// Having almost nothing left is trouble whether or not anything stalls yet, as
/// without swap the next step is the kernel ending a program.
fn pressure(total: u64, available: u64, stalls: Stalls) -> Pressure {
    let short = available < total / 3;
    if available < (total / 50).min(256 * MB) || (short && stalls.full >= 25.0) {
        Pressure::Critical
    } else if available < (total / 20).min(512 * MB) || (short && (stalls.some >= 10.0 || stalls.full >= 5.0)) {
        Pressure::Warning
    } else {
        Pressure::Normal
    }
}

/// Sort what is known into the kinds the app shows. They add up to exactly what
/// the kernel says is not available.
fn breakdown(info: &Meminfo, swap: Swap, zram: u64, stalls: Stalls) -> Memory {
    let available = info.available();
    let used = info.total - available;
    let wired = info.kernel.min(used);
    let compressed = info.zswap.saturating_add(zram).min(used - wired);
    Memory {
        total: info.total,
        app: used - wired - compressed,
        wired,
        compressed,
        cached: info.reclaimable.min(available),
        // What zswap holds has a place reserved on disk, but isn't there yet.
        swap_used: swap.disk.saturating_sub(info.zswapped),
        pressure: pressure(info.total, available, stalls),
    }
}

/// The reading, and whether any program's memory has been swapped out.
pub fn read(reader: &mut Reader) -> (Memory, bool) {
    let Some(info) = reader.text(format_args!("/proc/meminfo")).map(Meminfo::parse) else {
        return Default::default();
    };
    let mut swap = Swap { disk: info.swap_total.saturating_sub(info.swap_free), zram: 0 };
    let mut zram = 0;
    if info.swap_total > 0 {
        let mut devices: Vec<String> = Vec::new();
        if let Some(text) = reader.text(format_args!("/proc/swaps")) {
            swap = parse_swaps(text, |device| devices.push(device.to_owned()));
        }
        for device in devices {
            zram += reader.text(format_args!("/sys/block/{device}/mm_stat")).map_or(0, parse_mm_stat);
        }
    }
    let stalls = reader.text(format_args!("/proc/pressure/memory")).map_or_else(Stalls::default, Stalls::parse);
    (breakdown(&info, swap, zram, stalls), swap.disk + swap.zram > 0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{GB, KB};

    /// A 16 GB laptop with zswap in front of a swap file, cut down to size.
    const LAPTOP: &str = "\
MemTotal:       16216532 kB
MemFree:          812344 kB
MemAvailable:    6021232 kB
Buffers:          310220 kB
Cached:          5902144 kB
SwapCached:        20480 kB
Shmem:            901120 kB
SwapTotal:       8388604 kB
SwapFree:        7340028 kB
Zswap:            204800 kB
Zswapped:         614400 kB
KReclaimable:     402112 kB
Slab:             803424 kB
SReclaimable:     402112 kB
SUnreclaim:       401312 kB
KernelStack:       24576 kB
PageTables:       102400 kB
SecPageTables:      4096 kB
VmallocTotal:   34359738367 kB
VmallocUsed:       96256 kB
Percpu:            16384 kB
HugePages_Total:       0
Hugetlb:               0 kB
";

    /// Fedora swaps to compressed memory out of the box.
    const ZRAM_SWAPS: &str = "\
Filename\t\t\t\tType\t\tSize\t\tUsed\t\tPriority
/dev/zram0                              partition\t8388604\t\t2097152\t\t100
/swapfile                               file\t\t4194300\t\t1024\t\t-2
";
    const ZRAM_MM_STAT: &str = "2147483648 536870912 549453824        0 549453824      312   120000    1000     2000\n";

    #[test]
    fn adds_up_on_a_laptop() {
        let info = Meminfo::parse(LAPTOP);
        let swap = Swap { disk: info.swap_total - info.swap_free, zram: 0 };
        let m = breakdown(&info, swap, 0, Stalls::default());
        assert_eq!(m.total, 16_216_532 * KB);
        assert_eq!(m.available(), 6_021_232 * KB);
        assert_eq!(m.wired, (401_312 + 96_256 + 102_400 + 4096 + 16_384) * KB);
        assert_eq!(m.compressed, 204_800 * KB);
        assert_eq!(m.app + m.wired + m.compressed, m.used());
        assert_eq!(m.cached, (310_220 + 5_902_144 + 402_112 - 901_120) * KB);
        assert_eq!(m.swap_used, (1_048_576 - 614_400) * KB);
        assert_eq!(m.pressure, Pressure::Normal);
    }

    #[test]
    fn zram_is_memory_not_disk() {
        let mut devices = Vec::new();
        let swap = parse_swaps(ZRAM_SWAPS, |device| devices.push(device.to_owned()));
        assert_eq!(swap, Swap { disk: MB, zram: 2 * GB });
        assert_eq!(devices, ["zram0"]);
        let info = Meminfo { zswap: 0, zswapped: 0, ..Meminfo::parse(LAPTOP) };
        let m = breakdown(&info, swap, parse_mm_stat(ZRAM_MM_STAT), Stalls::default());
        assert_eq!((m.compressed, m.swap_used), (549_453_824, MB));
        assert_eq!(m.available(), 6_021_232 * KB);
    }

    #[test]
    fn nothing_exceeds_the_total() {
        // Nonsense in, but still something that adds up out.
        let text = "MemTotal: 1000 kB\nMemAvailable: 900 kB\nCached: 5000 kB\nSUnreclaim: 5000 kB\nZswap: 5000 kB\n";
        let m = breakdown(&Meminfo::parse(text), Swap::default(), 0, Stalls::default());
        assert_eq!((m.app, m.wired, m.compressed, m.cached), (0, 100 * KB, 0, 900 * KB));
        let old = "MemTotal: 1000 kB\nMemFree: 100 kB\nBuffers: 50 kB\nCached: 300 kB\nShmem: 100 kB\n";
        assert_eq!(Meminfo::parse(old).available(), 350 * KB);
        assert_eq!(breakdown(&Meminfo::parse(""), Swap::default(), 9, Stalls::default()).used(), 0);
    }

    #[test]
    fn pressure_needs_both_stalls_and_shortage() {
        let stalls = Stalls::parse(
            "some avg10=12.50 avg60=3.10 avg300=0.80 total=123456\nfull avg10=2.25 avg60=0.50 avg300=0.10 total=4567\n",
        );
        assert_eq!(stalls, Stalls { some: 12.5, full: 2.25 });
        assert_eq!(pressure(16 * GB, 2 * GB, stalls), Pressure::Warning);
        assert_eq!(pressure(16 * GB, 9 * GB, stalls), Pressure::Normal);
        assert_eq!(pressure(16 * GB, 2 * GB, Stalls { some: 60.0, full: 30.0 }), Pressure::Critical);
        // Without stall figures only running dry counts.
        assert_eq!(pressure(16 * GB, GB, Stalls::default()), Pressure::Normal);
        assert_eq!(pressure(16 * GB, 400 * MB, Stalls::default()), Pressure::Warning);
        assert_eq!(pressure(16 * GB, 200 * MB, Stalls::default()), Pressure::Critical);
    }
}
