//! Traffic counters of network interfaces and disks, and free space.

use super::reader::Reader;
use crate::model::{Disk, Network};
use std::ffi::CStr;
use std::path::Path;

/// A pair of byte counters for each of a set of devices.
#[derive(Default)]
struct Counters {
    devices: Vec<Device>,
}

struct Device {
    name: Box<str>,
    /// Whether it is actual hardware. The rest is only remembered to save
    /// looking it up again.
    real: bool,
    seen: bool,
    raw: [u64; 2],
    total: [u64; 2],
    delta: [u64; 2],
}

impl Counters {
    fn begin(&mut self) {
        for device in &mut self.devices {
            device.seen = false;
            device.delta = [0; 2];
        }
    }

    fn update(&mut self, name: &str, raw: [u64; 2], is_real: impl FnOnce(&str) -> bool) {
        let Some(device) = self.devices.iter_mut().find(|device| *device.name == *name) else {
            let real = is_real(name);
            self.devices.push(Device { name: name.into(), real, seen: true, raw, total: raw, delta: [0; 2] });
            return;
        };
        device.seen = true;
        for (i, &raw) in raw.iter().enumerate() {
            // A smaller number means that the device was reset or replaced.
            let delta = raw.checked_sub(device.raw[i]).unwrap_or(raw);
            device.delta[i] = delta;
            device.total[i] += delta;
            device.raw[i] = raw;
        }
    }

    /// Forget virtual devices that are gone: containers go through many. Real
    /// ones are kept so that the totals never go down.
    fn end(&mut self) {
        self.devices.retain(|device| device.seen || device.real);
    }

    /// What was added since the last time, and the totals.
    fn sum(&self, include: impl Fn(&Device) -> bool) -> ([u64; 2], [u64; 2]) {
        let mut sums = ([0; 2], [0; 2]);
        for device in self.devices.iter().filter(|device| include(device)) {
            for i in 0..2 {
                sums.0[i] += device.delta[i];
                sums.1[i] += device.total[i];
            }
        }
        sums
    }
}

#[derive(Default)]
pub struct NetworkMeter {
    interfaces: Counters,
}

impl NetworkMeter {
    pub fn sample(&mut self, reader: &mut Reader, seconds: f64) -> Network {
        self.interfaces.begin();
        if let Some(text) = reader.text(format_args!("/proc/net/dev")) {
            for (name, bytes) in text.lines().filter_map(parse_interface) {
                self.interfaces
                    .update(name, bytes, |name| Path::new("/sys/class/net").join(name).join("device").exists());
            }
        }
        self.interfaces.end();
        // Tunnels and bridges are left out: their traffic also crosses a real
        // interface. In a container there may be nothing but virtual ones.
        let has_hardware = self.interfaces.devices.iter().any(|i| i.real);
        let (delta, total) = self.interfaces.sum(|i| if has_hardware { i.real } else { !is_virtual_name(&i.name) });
        Network {
            down: delta[0] as f64 / seconds,
            up: delta[1] as f64 / seconds,
            total_down: total[0],
            total_up: total[1],
        }
    }
}

/// `  eth0: 1500 10 0 0 0 0 0 0 900 8 …`: bytes received come first, bytes sent ninth.
fn parse_interface(line: &str) -> Option<(&str, [u64; 2])> {
    let (name, counters) = line.split_once(':')?;
    let mut counters = counters.split_ascii_whitespace();
    let down = counters.next()?.parse().ok()?;
    let up = counters.nth(7)?.parse().ok()?;
    Some((name.trim(), [down, up]))
}

fn is_virtual_name(name: &str) -> bool {
    const PREFIXES: &[&str] = &[
        "bond",
        "br",
        "cali",
        "cni",
        "docker",
        "dummy",
        "flannel",
        "ifb",
        "lo",
        "lxc",
        "lxdbr",
        "podman",
        "sit",
        "tailscale",
        "tap",
        "tun",
        "vboxnet",
        "veth",
        "virbr",
        "vmnet",
        "wg",
        "zt",
    ];
    PREFIXES.iter().any(|prefix| name.starts_with(prefix))
}

#[derive(Default)]
pub struct DiskMeter {
    disks: Counters,
}

impl DiskMeter {
    pub fn sample(&mut self, reader: &mut Reader, seconds: f64) -> Disk {
        self.disks.begin();
        if let Some(text) = reader.text(format_args!("/proc/diskstats")) {
            for (name, bytes) in text.lines().filter_map(parse_disk) {
                // Partitions are not in this folder, and encrypted volumes, RAID
                // sets, disk images and the like have no device to them.
                self.disks.update(name, bytes, |name| Path::new("/sys/block").join(name).join("device").exists());
            }
        }
        self.disks.end();
        let (delta, total) = self.disks.sum(|disk| disk.real);
        let (size, free) = capacity();
        Disk {
            total: size,
            free,
            read: delta[0] as f64 / seconds,
            write: delta[1] as f64 / seconds,
            total_read: total[0],
            total_written: total[1],
        }
    }
}

/// `259 0 nvme0n1 reads merged sectors ms writes merged sectors …`
fn parse_disk(line: &str) -> Option<(&str, [u64; 2])> {
    /// Whatever the disk itself uses, the kernel counts in these.
    const SECTOR: u64 = 512;
    let mut columns = line.split_ascii_whitespace().skip(2);
    let name = columns.next()?;
    let read: u64 = columns.nth(2)?.parse().ok()?;
    let written: u64 = columns.nth(3)?.parse().ok()?;
    Some((name, [read.saturating_mul(SECTOR), written.saturating_mul(SECTOR)]))
}

/// Total and free bytes of the system volume. Distributions with a read-only
/// system keep everything that can grow next to the home folders.
fn capacity() -> (u64, u64) {
    let (root, read_only) = volume_size(c"/").unwrap_or_default();
    match volume_size(c"/home") {
        Some((home, _)) if read_only => home,
        _ => root,
    }
}

fn volume_size(path: &CStr) -> Option<((u64, u64), bool)> {
    // SAFETY: `statvfs` is plain integers, so zeroes are valid, and the pointers
    // are good for the call.
    let stats = unsafe {
        let mut stats: libc::statvfs64 = std::mem::zeroed();
        (libc::statvfs64(path.as_ptr(), &mut stats) == 0).then_some(stats)
    }?;
    #[allow(clippy::unnecessary_cast)] // narrower on 32-bit systems
    let block = stats.f_frsize as u64;
    let size = (stats.f_blocks.saturating_mul(block), stats.f_bavail.saturating_mul(block));
    #[allow(clippy::unnecessary_cast)]
    Some((size, stats.f_flag as u64 & libc::ST_RDONLY as u64 != 0))
}

#[cfg(test)]
mod tests {
    use super::*;

    const NET_DEV: &str = "\
Inter-|   Receive                                                |  Transmit
 face |bytes    packets errs drop fifo frame compressed multicast|bytes    packets errs drop fifo colls carrier compressed
    lo:  500000    1000    0    0    0     0          0         0   500000    1000    0    0    0     0       0          0
wlp2s0:12345678   20000    0    0    0     0          0         0  2345678    9000    0    0    0     0       0          0
docker0:   777       7    0    0    0     0          0         0      888       8    0    0    0     0       0          0
";

    #[test]
    fn interfaces() {
        let found: Vec<_> = NET_DEV.lines().filter_map(parse_interface).collect();
        assert_eq!(found[1], ("wlp2s0", [12_345_678, 2_345_678]));
        assert_eq!(found.len(), 3);
        assert!(is_virtual_name("lo") && is_virtual_name("docker0") && is_virtual_name("vethab12"));
        assert!(!is_virtual_name("eth0") && !is_virtual_name("wlp2s0") && !is_virtual_name("enp3s0"));
    }

    #[test]
    fn disks() {
        let line = " 259       0 nvme0n1 181412 40107 13006882 40581 327640 211563 21203994 412345 0 91364 480274";
        assert_eq!(parse_disk(line), Some(("nvme0n1", [13_006_882 * 512, 21_203_994 * 512])));
        assert_eq!(parse_disk("259 0 nvme0n1 1 2"), None);
    }

    #[test]
    fn counters_survive_resets_and_removal() {
        let mut c = Counters::default();
        let mut round = |values: &[(&str, u64)]| {
            c.begin();
            for &(name, value) in values {
                c.update(name, [value, 0], |name| name.starts_with("eth"));
            }
            c.end();
            let (delta, total) = c.sum(|device| device.real);
            (delta[0], total[0], c.devices.len())
        };
        assert_eq!(round(&[("eth0", 1000), ("veth1", 5)]), (0, 1000, 2));
        assert_eq!(round(&[("eth0", 1500), ("veth2", 5)]), (500, 1500, 2));
        assert_eq!(round(&[("eth0", 200)]), (200, 1700, 1));
        assert_eq!(round(&[]), (0, 1700, 1));
    }
}
