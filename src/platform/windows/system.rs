//! Memory and processors as a whole.

use super::nt;
use crate::model::{Core, CoreKind, Cpu, Memory, Pressure};
use std::ffi::c_void;
use std::mem::{offset_of, size_of};
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::ptr;
use windows_sys::Win32::System::Memory::{
    CreateMemoryResourceNotification, LowMemoryResourceNotification, QueryMemoryResourceNotification,
};
use windows_sys::Win32::System::ProcessStatus::{
    ENUM_PAGE_FILE_INFORMATION, EnumPageFilesW, GetPerformanceInfo, PERFORMANCE_INFORMATION,
};
use windows_sys::Win32::System::SystemInformation::{
    CpuSetInformation, GetSystemCpuSetInformation, GetSystemInfo, GlobalMemoryStatusEx, MEMORYSTATUSEX,
    SYSTEM_CPU_SET_INFORMATION, SYSTEM_INFO,
};
use windows_sys::Win32::System::Threading::GetActiveProcessorGroupCount;

pub struct MemoryMeter {
    page_size: u64,
    /// Signalled by Windows while physical memory is about to run out.
    low_memory: Option<OwnedHandle>,
}

impl MemoryMeter {
    pub fn new() -> MemoryMeter {
        // SAFETY: `info` is a valid out pointer, and a handle that is not null is
        // ours to close.
        unsafe {
            let mut info = SYSTEM_INFO::default();
            GetSystemInfo(&mut info);
            let handle = CreateMemoryResourceNotification(LowMemoryResourceNotification);
            MemoryMeter {
                page_size: u64::from(info.dwPageSize.max(4096)),
                low_memory: (!handle.is_null()).then(|| OwnedHandle::from_raw_handle(handle)),
            }
        }
    }

    /// `compressed` is the size of the compression store, which Windows keeps in
    /// a process of its own.
    pub fn sample(&self, compressed: u64) -> Memory {
        let mut status = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
        // SAFETY: a valid pointer, with the size filled in.
        if unsafe { GlobalMemoryStatusEx(&mut status) } == 0 {
            return Memory::default();
        }
        let (total, available) = (status.ullTotalPhys, status.ullAvailPhys);
        let bytes = |pages: usize| pages as u64 * self.page_size;

        let (standby, modified) = match nt::memory_lists() {
            Some(lists) => (bytes(lists.standby.iter().sum()), bytes(lists.modified + lists.modified_no_write)),
            // Slightly too much, as it includes the part of the cache in use.
            None => (self.system_cache().min(available), 0),
        };
        let kernel = nt::performance().map_or(0, |p| {
            [p.nonpaged_pool, p.resident_paged_pool, p.resident_drivers, p.resident_system_code]
                .iter()
                .map(|&pages| bytes(pages as usize))
                .sum()
        });
        let state = Strain {
            low_memory: self.is_low(),
            available: fraction(available, total),
            // Named after the page file, but these are the commit limit and what
            // is left of it.
            committed: 1.0 - fraction(status.ullAvailPageFile, status.ullTotalPageFile),
        };
        Memory {
            swap_used: self.page_files_used(),
            pressure: state.pressure(),
            ..divide(total, available, standby, modified, kernel, compressed)
        }
    }

    fn system_cache(&self) -> u64 {
        const SIZE: u32 = size_of::<PERFORMANCE_INFORMATION>() as u32;
        let mut info = PERFORMANCE_INFORMATION::default();
        // SAFETY: the size passed is that of the struct.
        let ok = unsafe { GetPerformanceInfo(&mut info, SIZE) };
        if ok == 0 { 0 } else { info.SystemCache as u64 * self.page_size }
    }

    fn is_low(&self) -> bool {
        self.low_memory.as_ref().is_some_and(|handle| {
            let mut low = 0;
            // SAFETY: a live handle and a valid out pointer.
            unsafe { QueryMemoryResourceNotification(handle.as_raw_handle(), &mut low) != 0 && low != 0 }
        })
    }

    /// Bytes really stored in page files, as opposed to merely promised.
    fn page_files_used(&self) -> u64 {
        unsafe extern "system" fn add(pages: *mut c_void, file: *mut ENUM_PAGE_FILE_INFORMATION, _: *const u16) -> i32 {
            // SAFETY: `pages` is the integer passed below, and Windows passes a
            // valid description.
            unsafe { *pages.cast::<usize>() += (*file).TotalInUse };
            1
        }
        let mut pages = 0usize;
        // SAFETY: the callback is only used during the call.
        unsafe { EnumPageFilesW(Some(add), (&raw mut pages).cast()) };
        pages as u64 * self.page_size
    }
}

/// Splits physical memory the way Task Manager draws it.
///
/// Used is what is neither available nor waiting to be written to disk (the
/// "modified" pages, which can be reused right after). Of that, Windows says how
/// much the kernel and compression take; apps have the rest.
fn divide(total: u64, available: u64, standby: u64, modified: u64, kernel: u64, compressed: u64) -> Memory {
    let used = total.saturating_sub(available).saturating_sub(modified);
    let wired = kernel.min(used);
    let compressed = compressed.min(used - wired);
    Memory {
        total,
        app: used - wired - compressed,
        wired,
        compressed,
        cached: (standby + modified).min(total - used),
        ..Memory::default()
    }
}

/// What tells a machine in trouble from one that is merely busy. Fractions are 0..=1.
struct Strain {
    /// Windows' own signal. It means tens of megabytes, not a percentage.
    low_memory: bool,
    /// Of physical memory.
    available: f32,
    /// Memory promised to programs, out of everything physical memory and page
    /// files can hold. At 100% programs are refused more, and usually crash.
    committed: f32,
}

impl Strain {
    /// Windows has no pressure level like macOS, so these limits are ours. They
    /// are high on purpose: a page file that Windows manages grows once 90% is
    /// promised, so that alone is no reason to worry anyone.
    fn pressure(&self) -> Pressure {
        if self.committed > 0.97 || (self.low_memory && self.committed > 0.9) {
            Pressure::Critical
        } else if self.low_memory || self.available < 0.03 || (self.committed > 0.9 && self.available < 0.1) {
            Pressure::Warning
        } else {
            Pressure::Normal
        }
    }
}

#[derive(Default)]
pub struct CpuMeter {
    kinds: Vec<CoreKind>,
    times: Vec<nt::ProcessorTimes>,
    last: Vec<nt::ProcessorTimes>,
}

impl CpuMeter {
    /// Load since the previous call; all zero the first time.
    pub fn sample(&mut self, threads: u32) -> Cpu {
        std::mem::swap(&mut self.times, &mut self.last);
        self.times.clear();
        // SAFETY: no arguments.
        match unsafe { GetActiveProcessorGroupCount() } {
            0 | 1 => nt::processor_times(None, &mut self.times),
            // More than 64 processors are divided into groups.
            groups => (0..groups).for_each(|group| nt::processor_times(Some(group), &mut self.times)),
        }
        if self.kinds.len() != self.times.len() {
            self.kinds = core_kinds(self.times.len());
        }

        let mut cpu = Cpu { threads, ..Cpu::default() };
        let (mut user, mut system, mut all) = (0, 0, 0);
        cpu.cores.reserve_exact(self.times.len());
        for (i, (new, &kind)) in self.times.iter().zip(&self.kinds).enumerate() {
            let old = self.last.get(i).unwrap_or(new);
            let delta = |new: i64, old: i64| new.saturating_sub(old).max(0) as u64;
            let core_user = delta(new.user, old.user);
            let core_kernel = delta(new.kernel, old.kernel);
            let core_system = core_kernel.saturating_sub(delta(new.idle, old.idle));
            user += core_user;
            system += core_system;
            all += core_user + core_kernel;
            cpu.cores.push(Core { kind, load: fraction(core_user + core_system, core_user + core_kernel) });
        }
        cpu.user = fraction(user, all);
        cpu.system = fraction(system, all);
        cpu
    }
}

fn fraction(part: u64, whole: u64) -> f32 {
    if whole == 0 { 0.0 } else { (part as f64 / whole as f64) as f32 }
}

/// The kind of each processor, in the order their times are listed.
fn core_kinds(count: usize) -> Vec<CoreKind> {
    let mut classes = efficiency_classes();
    classes.sort_unstable();
    if classes.len() != count {
        return vec![CoreKind::Performance; count];
    }
    kinds_of(classes.iter().map(|&(_, _, class)| class))
}

/// The higher the class, the faster the core. All are zero on ordinary processors.
fn kinds_of(classes: impl Iterator<Item = u8> + Clone) -> Vec<CoreKind> {
    let (lowest, highest) = (classes.clone().min(), classes.clone().max());
    let is_efficient = |class| lowest != highest && Some(class) == lowest;
    classes.map(|class| if is_efficient(class) { CoreKind::Efficiency } else { CoreKind::Performance }).collect()
}

/// As (group, number within the group, class).
fn efficiency_classes() -> Vec<(u16, u8, u8)> {
    let mut len = 0;
    // SAFETY: with no buffer it only returns the size.
    unsafe { GetSystemCpuSetInformation(ptr::null_mut(), 0, &mut len, ptr::null_mut(), 0) };
    let mut buffer = vec![0u64; (len as usize).div_ceil(8)];
    let size = (buffer.len() * 8) as u32;
    // SAFETY: `size` is the size of the buffer.
    let ok = unsafe { GetSystemCpuSetInformation(buffer.as_mut_ptr().cast(), size, &mut len, ptr::null_mut(), 0) } != 0;
    let bytes: &[u8] = bytemuck::cast_slice(&buffer);
    let mut rest = if ok { bytes.get(..len as usize).unwrap_or(&[]) } else { &[] };

    let mut classes = Vec::new();
    // Each record starts with its size, so that later versions can add to it.
    while let Some(record) = rest.get(..size_of::<SYSTEM_CPU_SET_INFORMATION>()) {
        // SAFETY: just checked to be large enough, and any bits are valid.
        let record = unsafe { record.as_ptr().cast::<SYSTEM_CPU_SET_INFORMATION>().read_unaligned() };
        if record.Type == CpuSetInformation {
            // SAFETY: the type says which part of the union is in use.
            let set = unsafe { record.Anonymous.CpuSet };
            classes.push((set.Group, set.LogicalProcessorIndex, set.EfficiencyClass));
        }
        rest = rest.get((record.Size as usize).max(1)..).unwrap_or(&[]);
    }
    classes
}

const _: () = {
    assert!(size_of::<SYSTEM_CPU_SET_INFORMATION>() == 32);
    assert!(offset_of!(SYSTEM_CPU_SET_INFORMATION, Anonymous) == 8);
};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::GB;

    #[test]
    fn memory_is_divided_without_gaps() {
        let m = divide(16 * GB, 6 * GB, 5 * GB, GB, 2 * GB, 3 * GB);
        assert_eq!((m.used(), m.available()), (9 * GB, 7 * GB));
        assert_eq!((m.app, m.wired, m.compressed, m.cached), (4 * GB, 2 * GB, 3 * GB, 6 * GB));

        // The figures are not all taken at the same instant.
        let m = divide(16 * GB, 15 * GB, 20 * GB, 0, 2 * GB, GB);
        assert_eq!((m.app, m.wired, m.compressed, m.cached), (0, GB, 0, 15 * GB));
        assert_eq!(divide(GB, 2 * GB, 0, 0, 0, 0).used(), 0);
    }

    #[test]
    fn a_busy_machine_is_not_under_pressure() {
        let pressure = |low_memory, available, committed| Strain { low_memory, available, committed }.pressure();
        assert_eq!(pressure(false, 0.4, 0.5), Pressure::Normal);
        assert_eq!(pressure(false, 0.05, 0.85), Pressure::Normal);
        assert_eq!(pressure(false, 0.3, 0.95), Pressure::Normal);
        assert_eq!(pressure(false, 0.08, 0.92), Pressure::Warning);
        assert_eq!(pressure(false, 0.02, 0.5), Pressure::Warning);
        assert_eq!(pressure(true, 0.05, 0.6), Pressure::Warning);
        assert_eq!(pressure(true, 0.05, 0.92), Pressure::Critical);
        assert_eq!(pressure(false, 0.3, 0.98), Pressure::Critical);
    }

    #[test]
    fn the_lowest_class_is_the_efficient_one() {
        use CoreKind::{Efficiency as E, Performance as P};
        assert_eq!(kinds_of([0, 0].into_iter()), [P, P]);
        assert_eq!(kinds_of([1, 1, 0, 0].into_iter()), [P, P, E, E]);
        assert_eq!(kinds_of([2, 1, 0].into_iter()), [P, P, E]);
    }
}
