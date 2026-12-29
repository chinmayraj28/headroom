//! Network interfaces, drives and the battery.

use super::identity::windows_folder;
use super::text::wide;
use crate::model::{Battery, Disk, Network};
use std::fs::{File, OpenOptions};
use std::mem::size_of;
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::AsRawHandle;
use std::ptr;
use std::slice;
use std::time::{Duration, Instant};
use windows_sys::Win32::NetworkManagement::IpHelper::{FreeMibTable, GetIfTable2, MIB_IF_ROW2};
use windows_sys::Win32::NetworkManagement::Ndis::IfOperStatusUp;
use windows_sys::Win32::Storage::FileSystem::{BusTypeFileBackedVirtual, GetDiskFreeSpaceExW};
use windows_sys::Win32::System::IO::DeviceIoControl;
use windows_sys::Win32::System::Ioctl::{
    DISK_PERFORMANCE, IOCTL_DISK_PERFORMANCE, IOCTL_STORAGE_QUERY_PROPERTY, STORAGE_DEVICE_DESCRIPTOR,
    STORAGE_PROPERTY_QUERY,
};
use windows_sys::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};

/// Adds up how far counters have moved, each of which can come, go and start over.
#[derive(Default)]
struct Counters(Vec<Counter>);

struct Counter {
    id: u64,
    raw: [u64; 2],
    total: [u64; 2],
}

impl Counters {
    /// Returns how much was added since the last update.
    fn update(&mut self, id: u64, raw: [u64; 2]) -> [u64; 2] {
        let Some(counter) = self.0.iter_mut().find(|counter| counter.id == id) else {
            self.0.push(Counter { id, raw, total: raw });
            return [0, 0];
        };
        let mut added = [0, 0];
        for (i, &raw) in raw.iter().enumerate() {
            // Going backwards means that the device was reset.
            added[i] = raw.checked_sub(counter.raw[i]).unwrap_or(raw);
            counter.raw[i] = raw;
            counter.total[i] += added[i];
        }
        added
    }

    fn totals(&self) -> [u64; 2] {
        self.0.iter().fold([0, 0], |sum, counter| [sum[0] + counter.total[0], sum[1] + counter.total[1]])
    }
}

#[derive(Default)]
pub struct NetworkMeter {
    interfaces: Counters,
}

impl NetworkMeter {
    pub fn sample(&mut self, seconds: f64) -> Network {
        let (mut down, mut up) = (0, 0);
        for_each_interface(|interface| {
            if is_physical(interface) && interface.OperStatus == IfOperStatusUp {
                // SAFETY: every variant of the union is the same 64 bits.
                let id = unsafe { interface.InterfaceLuid.Value };
                let [received, sent] = self.interfaces.update(id, [interface.InOctets, interface.OutOctets]);
                down += received;
                up += sent;
            }
        });
        let [total_down, total_up] = self.interfaces.totals();
        Network { down: down as f64 / seconds, up: up as f64 / seconds, total_down, total_up }
    }
}

/// Traffic passes through several layers that each count it, such as filters and
/// virtual switches. Only the hardware counts everything exactly once.
fn is_physical(interface: &MIB_IF_ROW2) -> bool {
    const HARDWARE: u8 = 1 << 0;
    const FILTER: u8 = 1 << 1;
    interface.InterfaceAndOperStatusFlags._bitfield & (HARDWARE | FILTER) == HARDWARE
}

fn for_each_interface(mut each: impl FnMut(&MIB_IF_ROW2)) {
    let mut table = ptr::null_mut();
    // SAFETY: on success `table` leads to as many rows as it says, which stay
    // until they are freed.
    unsafe {
        if GetIfTable2(&mut table) != 0 || table.is_null() {
            return;
        }
        let rows = (&raw const (*table).Table).cast::<MIB_IF_ROW2>();
        slice::from_raw_parts(rows, (*table).NumEntries as usize).iter().for_each(&mut each);
        FreeMibTable(table.cast());
    }
}

pub struct DiskMeter {
    /// The drive Windows is on, as `C:\`.
    system_drive: Vec<u16>,
    drives: Vec<u32>,
    looked_at: Option<Instant>,
    traffic: Counters,
}

impl DiskMeter {
    /// How long a newly attached drive can go unnoticed.
    const LOOK_AGAIN: Duration = Duration::from_secs(30);
    /// Drives are numbered from zero, with gaps where one was removed.
    const HIGHEST: u32 = 31;

    pub fn new() -> DiskMeter {
        let root = windows_folder().get(..3).unwrap_or(r"C:\").to_owned();
        DiskMeter { system_drive: wide(root), drives: Vec::new(), looked_at: None, traffic: Counters::default() }
    }

    pub fn sample(&mut self, now: Instant, seconds: f64) -> Disk {
        if self.looked_at.is_none_or(|at| now.duration_since(at) >= Self::LOOK_AGAIN) {
            self.looked_at = Some(now);
            self.drives.clear();
            self.drives.extend((0..=Self::HIGHEST).filter(|&n| open_drive(n).is_some_and(|drive| !is_file(&drive))));
        }
        let (mut read, mut written) = (0, 0);
        for &number in &self.drives {
            // Kept open, a drive could not be removed safely.
            if let Some(traffic) = open_drive(number).as_ref().and_then(drive_traffic) {
                let added = self.traffic.update(number.into(), traffic);
                read += added[0];
                written += added[1];
            }
        }
        let [total_read, total_written] = self.traffic.totals();
        let (total, free) = capacity(&self.system_drive);
        Disk { total, free, read: read as f64 / seconds, write: written as f64 / seconds, total_read, total_written }
    }
}

/// Asking for no access at all is enough for questions about the drive, and does
/// not take an administrator.
fn open_drive(number: u32) -> Option<File> {
    OpenOptions::new().access_mode(0).open(format!(r"\\.\PhysicalDrive{number}")).ok()
}

/// Bytes read and written since Windows started.
fn drive_traffic(drive: &File) -> Option<[u64; 2]> {
    let mut stats = DISK_PERFORMANCE::default();
    let size = size_of::<DISK_PERFORMANCE>() as u32;
    // SAFETY: a live handle, no input, and the size of the output is right.
    let ok = unsafe {
        DeviceIoControl(
            drive.as_raw_handle(),
            IOCTL_DISK_PERFORMANCE,
            ptr::null(),
            0,
            (&raw mut stats).cast(),
            size,
            &mut 0,
            ptr::null_mut(),
        )
    };
    (ok != 0).then_some([stats.BytesRead.max(0) as u64, stats.BytesWritten.max(0) as u64])
}

/// Whether a drive is really a file on another one, whose traffic would be
/// counted twice.
fn is_file(drive: &File) -> bool {
    // Zeroes ask for the standard description of the device.
    let query = STORAGE_PROPERTY_QUERY::default();
    let mut device = STORAGE_DEVICE_DESCRIPTOR::default();
    // SAFETY: a live handle, and both sizes are those of the structs. What does
    // not fit in the output is left out.
    let ok = unsafe {
        DeviceIoControl(
            drive.as_raw_handle(),
            IOCTL_STORAGE_QUERY_PROPERTY,
            (&raw const query).cast(),
            size_of::<STORAGE_PROPERTY_QUERY>() as u32,
            (&raw mut device).cast(),
            size_of::<STORAGE_DEVICE_DESCRIPTOR>() as u32,
            &mut 0,
            ptr::null_mut(),
        )
    };
    ok != 0 && device.BusType == BusTypeFileBackedVirtual
}

/// Total and free bytes.
fn capacity(root: &[u16]) -> (u64, u64) {
    let (mut free, mut total) = (0, 0);
    // SAFETY: the path ends with a zero, and the pointers are valid.
    let ok = unsafe { GetDiskFreeSpaceExW(root.as_ptr(), &mut free, &mut total, ptr::null_mut()) };
    if ok == 0 { (0, 0) } else { (total, free.min(total)) }
}

pub fn battery() -> Option<Battery> {
    let mut status = SYSTEM_POWER_STATUS::default();
    // SAFETY: a valid out pointer.
    if unsafe { GetSystemPowerStatus(&mut status) } == 0 {
        return None;
    }
    describe_battery(&status)
}

fn describe_battery(status: &SYSTEM_POWER_STATUS) -> Option<Battery> {
    const CHARGING: u8 = 8;
    const NO_BATTERY: u8 = 128;
    const UNKNOWN: u8 = 255;
    // Unknown has all bits set, so the second test covers it too.
    if status.BatteryLifePercent == UNKNOWN || status.BatteryFlag & NO_BATTERY != 0 {
        return None;
    }
    let plugged_in = status.ACLineStatus == 1;
    Some(Battery {
        level: f32::from(status.BatteryLifePercent.min(100)) / 100.0,
        charging: status.BatteryFlag & CHARGING != 0,
        plugged_in,
        // In seconds, or -1 while Windows is working it out. It never says how
        // long charging will take.
        minutes_left: (!plugged_in && status.BatteryLifeTime != u32::MAX)
            .then_some(status.BatteryLifeTime / 60)
            .filter(|&minutes| minutes > 0),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counters_survive_resets_and_newcomers() {
        let mut counters = Counters::default();
        assert_eq!(counters.update(1, [1000, 50]), [0, 0]);
        assert_eq!(counters.update(1, [1200, 50]), [200, 0]);
        assert_eq!(counters.update(1, [30, 60]), [30, 10]);
        assert_eq!(counters.update(2, [5, 5]), [0, 0]);
        assert_eq!(counters.totals(), [1235, 65]);
    }

    #[test]
    fn describes_batteries() {
        let status = |line, flag, percent, seconds| SYSTEM_POWER_STATUS {
            ACLineStatus: line,
            BatteryFlag: flag,
            BatteryLifePercent: percent,
            BatteryLifeTime: seconds,
            ..Default::default()
        };
        assert!(describe_battery(&status(1, 128, 255, u32::MAX)).is_none());
        assert!(describe_battery(&status(255, 255, 255, u32::MAX)).is_none());
        let b = describe_battery(&status(0, 1, 80, 7260)).unwrap();
        assert_eq!((b.level, b.charging, b.plugged_in, b.minutes_left), (0.8, false, false, Some(121)));
        let b = describe_battery(&status(1, 8, 40, u32::MAX)).unwrap();
        assert_eq!((b.charging, b.plugged_in, b.minutes_left), (true, true, None));
    }
}
