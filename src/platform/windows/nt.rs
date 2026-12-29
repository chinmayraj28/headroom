//! `NtQuerySystemInformation`, which is where Task Manager gets its figures too.
//!
//! One call describes every process on the machine, including those of other
//! users, without opening any of them. Microsoft documents the function but only
//! part of what it returns. The layouts here follow the phnt headers of System
//! Informer, and have been the same since Windows 7 or longer.

use std::ffi::c_void;
use std::mem::{offset_of, size_of};
use std::slice;
use windows_sys::Wdk::System::SystemInformation::{NtQuerySystemInformation, SYSTEM_INFORMATION_CLASS};
use windows_sys::Win32::Foundation::{STATUS_INFO_LENGTH_MISMATCH, UNICODE_STRING};

const PERFORMANCE: SYSTEM_INFORMATION_CLASS = 2;
const PROCESSES: SYSTEM_INFORMATION_CLASS = 5;
const PROCESSOR_TIMES: SYSTEM_INFORMATION_CLASS = 8;
const MEMORY_LISTS: SYSTEM_INFORMATION_CLASS = 80;
const PROCESS_PATH: SYSTEM_INFORMATION_CLASS = 88;

#[link(name = "ntdll", kind = "raw-dylib")]
unsafe extern "system" {
    /// Like the plain version, for questions that are about something in particular.
    fn NtQuerySystemInformationEx(
        class: SYSTEM_INFORMATION_CLASS,
        input: *const c_void,
        input_len: u32,
        output: *mut c_void,
        output_len: u32,
        returned: *mut u32,
    ) -> i32;
}

/// The start of `SYSTEM_PERFORMANCE_INFORMATION`, in pages. It grows at the end
/// from one version of Windows to the next, so there is room to spare.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Performance {
    _io_bytes: [u64; 4],
    _io_counts: [u32; 3],
    _available_and_commit: [u32; 4],
    _faults: [u32; 13],
    _paged_pool: u32,
    pub nonpaged_pool: u32,
    _allocations: [u32; 5],
    pub resident_system_code: u32,
    _lookaside: [u32; 6],
    pub resident_paged_pool: u32,
    pub resident_drivers: u32,
    _rest: [u8; 848],
}

/// `SYSTEM_MEMORY_LIST_INFORMATION`, in pages.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct MemoryLists {
    _zeroed: usize,
    _free: usize,
    pub modified: usize,
    pub modified_no_write: usize,
    _bad: usize,
    /// The standby list, by priority.
    pub standby: [usize; 8],
    _repurposed: [usize; 8],
    _modified_page_file: usize,
}

/// `SYSTEM_PROCESSOR_PERFORMANCE_INFORMATION`, in units of 100 ns.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct ProcessorTimes {
    pub idle: i64,
    /// Includes the idle time.
    pub kernel: i64,
    pub user: i64,
    _interrupts: [i64; 3],
}

/// `SYSTEM_PROCESS_INFORMATION`, without the threads that follow it.
#[repr(C)]
#[derive(Clone, Copy)]
struct ProcessRecord {
    next: u32,
    threads: u32,
    private_working_set: u64,
    _faults: [u32; 2],
    _cycles: u64,
    created: i64,
    user_time: i64,
    kernel_time: i64,
    name: UNICODE_STRING,
    _priority: i32,
    pid: usize,
    parent: usize,
    _handles_and_session: [u32; 2],
    _key: usize,
    _virtual: [usize; 2],
    _page_faults: u32,
    _peak_working_set: usize,
    working_set: usize,
    _pools: [usize; 4],
    _page_file: [usize; 3],
    _io: [u64; 6],
}

/// `SYSTEM_PROCESS_ID_INFORMATION`
#[repr(C)]
struct ProcessPath {
    pid: usize,
    path: UNICODE_STRING,
}

const _: () = {
    use windows_sys::Win32::System::WindowsProgramming as documented;
    assert!(size_of::<usize>() == 8, "Headroom is made for 64-bit Windows");
    assert!(size_of::<Performance>() == 1024);
    assert!(offset_of!(Performance, nonpaged_pool) == 116);
    assert!(offset_of!(Performance, resident_system_code) == 140);
    assert!(offset_of!(Performance, resident_paged_pool) == 168);
    assert!(offset_of!(Performance, resident_drivers) == 172);
    assert!(size_of::<MemoryLists>() == 176);
    assert!(size_of::<ProcessorTimes>() == size_of::<documented::SYSTEM_PROCESSOR_PERFORMANCE_INFORMATION>());
    assert!(size_of::<ProcessRecord>() == size_of::<documented::SYSTEM_PROCESS_INFORMATION>());
    assert!(offset_of!(ProcessRecord, created) == 32);
    assert!(offset_of!(ProcessRecord, name) == offset_of!(documented::SYSTEM_PROCESS_INFORMATION, ImageName));
    assert!(offset_of!(ProcessRecord, pid) == offset_of!(documented::SYSTEM_PROCESS_INFORMATION, UniqueProcessId));
    assert!(offset_of!(ProcessRecord, parent) == 88);
    assert!(
        offset_of!(ProcessRecord, working_set) == offset_of!(documented::SYSTEM_PROCESS_INFORMATION, WorkingSetSize)
    );
    assert!(size_of::<ProcessPath>() == 24);
};

/// # Safety
/// Every bit pattern, zeroes included, must be a valid `T`.
unsafe fn fixed<T: Copy>(class: SYSTEM_INFORMATION_CLASS) -> Option<T> {
    // SAFETY: the caller vouches for the contents, and the size is that of `value`.
    unsafe {
        let mut value: T = std::mem::zeroed();
        let status = NtQuerySystemInformation(class, (&raw mut value).cast(), size_of::<T>() as u32, &mut 0);
        (status >= 0).then_some(value)
    }
}

pub fn performance() -> Option<Performance> {
    // SAFETY: plain integers.
    unsafe { fixed(PERFORMANCE) }
}

/// `None` where Windows wants a privilege for this.
pub fn memory_lists() -> Option<MemoryLists> {
    // SAFETY: plain integers.
    unsafe { fixed(MEMORY_LISTS) }
}

/// Appends the times of every processor in a group. With only one group the
/// plain call will do.
pub fn processor_times(group: Option<u16>, out: &mut Vec<ProcessorTimes>) {
    // A group never has more than 64.
    let mut times = [ProcessorTimes::default(); 64];
    let (buffer, len, mut returned) = (times.as_mut_ptr().cast(), size_of_val(&times) as u32, 0);
    // SAFETY: `len` is the size of the buffer, and 2 that of a group number.
    let status = unsafe {
        match &group {
            Some(group) => {
                NtQuerySystemInformationEx(PROCESSOR_TIMES, (&raw const *group).cast(), 2, buffer, len, &mut returned)
            }
            None => NtQuerySystemInformation(PROCESSOR_TIMES, buffer, len, &mut returned),
        }
    };
    if status >= 0 {
        let count = returned as usize / size_of::<ProcessorTimes>();
        out.extend_from_slice(&times[..count.min(times.len())]);
    }
}

/// The program of any process, as a kernel path such as
/// `\Device\HarddiskVolume3\Windows\explorer.exe`. Works without opening it.
pub fn process_path(pid: i32) -> Option<String> {
    let mut buffer = [0u16; 1024];
    let mut info = ProcessPath {
        pid: pid as usize,
        path: UNICODE_STRING { Length: 0, MaximumLength: size_of_val(&buffer) as u16, Buffer: buffer.as_mut_ptr() },
    };
    // SAFETY: both sizes are those of what they describe.
    let status = unsafe {
        NtQuerySystemInformation(PROCESS_PATH, (&raw mut info).cast(), size_of::<ProcessPath>() as u32, &mut 0)
    };
    let path = buffer.get(..usize::from(info.path.Length) / 2)?;
    (status >= 0 && !path.is_empty()).then(|| String::from_utf16_lossy(path))
}

/// One process, as listed by the kernel.
pub struct Listed<'a> {
    pub pid: i32,
    /// Whoever started it. May have exited, and the number may be in use again.
    pub parent: i32,
    pub threads: u32,
    /// Units of 100 ns since 1601. Zero for the kernel's own.
    pub created: i64,
    /// Units of 100 ns, user and kernel together.
    pub cpu_time: u64,
    pub working_set: u64,
    pub private_working_set: u64,
    /// File name of the program, in UTF-16.
    pub name: &'a [u16],
}

/// Every process at one moment, in the order they were started.
#[derive(Default)]
pub struct ProcessList {
    /// Whole words, because the records are aligned to them.
    buffer: Vec<u64>,
    /// Bytes in use.
    len: usize,
}

impl ProcessList {
    pub fn refresh(&mut self) {
        self.len = 0;
        // More processes can start between being told the size and asking again.
        for _ in 0..8 {
            let size = self.buffer.len() * 8;
            let mut returned = 0;
            // SAFETY: `size` is the size of the buffer.
            let status = unsafe {
                NtQuerySystemInformation(PROCESSES, self.buffer.as_mut_ptr().cast(), size as u32, &mut returned)
            };
            if status >= 0 {
                self.len = (returned as usize).min(size);
                return;
            }
            if status != STATUS_INFO_LENGTH_MISMATCH {
                return;
            }
            let wanted = (returned as usize).max(size) + 32 * 1024;
            // Nothing in the old one is worth copying.
            self.buffer = Vec::new();
            self.buffer.resize(wanted.div_ceil(8), 0);
        }
    }

    pub fn iter(&self) -> impl Iterator<Item = Listed<'_>> {
        // SAFETY: `len` never exceeds the size of the buffer.
        let bytes = unsafe { slice::from_raw_parts(self.buffer.as_ptr().cast::<u8>(), self.len) };
        let mut at = (self.len > 0).then_some(0usize);
        std::iter::from_fn(move || {
            let start = at?;
            let record = bytes.get(start..)?.get(..size_of::<ProcessRecord>())?;
            // SAFETY: just checked to be large enough, and any bits are valid.
            let record = unsafe { record.as_ptr().cast::<ProcessRecord>().read_unaligned() };
            at = (record.next != 0).then(|| start + record.next as usize);
            Some(Listed {
                pid: record.pid as i32,
                parent: record.parent as i32,
                threads: record.threads,
                created: record.created,
                cpu_time: record.user_time.max(0) as u64 + record.kernel_time.max(0) as u64,
                working_set: record.working_set as u64,
                private_working_set: record.private_working_set,
                name: name_within(bytes, &record.name),
            })
        })
    }
}

/// The names are stored behind the records, in the same buffer.
fn name_within<'a>(bytes: &'a [u8], name: &UNICODE_STRING) -> &'a [u16] {
    let start = (name.Buffer as usize).wrapping_sub(bytes.as_ptr() as usize);
    let end = start.wrapping_add(usize::from(name.Length));
    let Some(text) = bytes.get(start..end) else {
        return &[];
    };
    // SAFETY: any bits make a `u16`; what is not aligned is left out.
    let (before, text, _) = unsafe { text.align_to::<u16>() };
    if before.is_empty() { text } else { &[] }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_processes_in_one_go() {
        let mut list = ProcessList::default();
        assert_eq!(list.iter().count(), 0);
        list.refresh();
        assert!(list.iter().count() > 2);
        let own = list.iter().find(|p| p.pid == std::process::id() as i32).expect("own process is listed");
        let program = std::env::current_exe().unwrap();
        let name = String::from_utf16_lossy(own.name);
        assert_eq!(name, program.file_name().unwrap().to_string_lossy());
        assert!(own.threads > 0 && own.created > 0 && own.parent > 0);
    }

    #[test]
    fn finds_programs_without_opening_the_process() {
        let path = process_path(std::process::id() as i32).expect("own path");
        assert!(path.starts_with(r"\Device\"), "{path}");
        assert!(path.to_lowercase().ends_with(".exe"), "{path}");
        assert!(process_path(-4).is_none());
    }
}
