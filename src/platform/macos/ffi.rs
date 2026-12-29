//! Kernel interfaces that `libc` lacks or marks as deprecated.
//!
//! Layouts follow the headers in <https://github.com/apple-oss-distributions/xnu>
//! and are pinned by the assertions next to them.

use std::ffi::{c_char, c_int, c_void};
use std::mem::{offset_of, size_of};

pub type KernReturn = c_int;
pub type Port = u32;

pub const KERN_SUCCESS: KernReturn = 0;

// mach/host_info.h, mach/processor_info.h
pub const HOST_VM_INFO64: c_int = 4;
pub const PROCESSOR_CPU_LOAD_INFO: c_int = 2;
pub const PROCESSOR_SET_LOAD_INFO: c_int = 4;

// mach/machine.h: indices into a core's tick counters.
pub const CPU_STATE_MAX: usize = 4;
pub const CPU_STATE_USER: usize = 0;
pub const CPU_STATE_SYSTEM: usize = 1;
pub const CPU_STATE_IDLE: usize = 2;
pub const CPU_STATE_NICE: usize = 3;

// sys/proc_info.h, sys/proc_info_private.h, sys/resource.h
pub const PROC_PIDT_SHORTBSDINFO: c_int = 13;
pub const PROC_PIDUNIQIDENTIFIERINFO: c_int = 17;
pub const PROC_PIDPATHINFO_MAXSIZE: usize = 4 * 1024;
pub const RUSAGE_INFO_V2: c_int = 2;
pub const RUSAGE_INFO_V4: c_int = 4;
pub const RUSAGE_INFO_V6: c_int = 6;

/// `vm_statistics64` up to and including revision 1, which every supported
/// macOS fills in. All counts are in kernel pages.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct VmStatistics64 {
    pub free_count: u32,
    pub active_count: u32,
    pub inactive_count: u32,
    pub wire_count: u32,
    pub zero_fill_count: u64,
    pub reactivations: u64,
    pub pageins: u64,
    pub pageouts: u64,
    pub faults: u64,
    pub cow_faults: u64,
    pub lookups: u64,
    pub hits: u64,
    pub purges: u64,
    pub purgeable_count: u32,
    pub speculative_count: u32,
    pub decompressions: u64,
    pub compressions: u64,
    pub swapins: u64,
    pub swapouts: u64,
    pub compressor_page_count: u32,
    pub throttled_count: u32,
    pub external_page_count: u32,
    pub internal_page_count: u32,
    pub total_uncompressed_pages_in_compressor: u64,
}
const _: () = assert!(size_of::<VmStatistics64>() == 152);
const _: () = assert!(offset_of!(VmStatistics64, purgeable_count) == 88);
const _: () = assert!(offset_of!(VmStatistics64, compressor_page_count) == 128);

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct ProcessorSetLoadInfo {
    pub task_count: c_int,
    pub thread_count: c_int,
    pub load_average: c_int,
    pub mach_factor: c_int,
}
const _: () = assert!(size_of::<ProcessorSetLoadInfo>() == 16);

/// `rusage_info_v6`. Older versions are prefixes of it, so one buffer serves
/// them all; fields a version does not know stay zero.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct RusageInfo {
    pub uuid: [u8; 16],
    /// Mach absolute time units, not nanoseconds.
    pub user_time: u64,
    /// Mach absolute time units, not nanoseconds.
    pub system_time: u64,
    pub wakeups_and_paging: [u64; 4],
    pub resident_size: u64,
    pub phys_footprint: u64,
    pub unused: [u64; 32],
    /// Nanojoules since the process started. Version 6 only.
    pub energy_nj: u64,
    pub tail: [u64; 15],
}
const _: () = assert!(size_of::<RusageInfo>() == 464);
const _: () = assert!(offset_of!(RusageInfo, phys_footprint) == 72);
const _: () = assert!(offset_of!(RusageInfo, energy_nj) == 336);
const _: () = assert!(offset_of!(RusageInfo, phys_footprint) == offset_of!(libc::rusage_info_v4, ri_phys_footprint));
// Version 4 ends after 35 counters; `energy_nj` is the sixth one after that.
const _: () = assert!(size_of::<libc::rusage_info_v4>() + 5 * 8 == 336);

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct ProcUniqIdentifierInfo {
    pub uuid: [u8; 16],
    /// Never reused while the machine is up, unlike the pid.
    pub uniqueid: u64,
    pub parent_uniqueid: u64,
    /// Changes when the process calls `exec`.
    pub idversion: i32,
    pub orig_parent_idversion: i32,
    pub reserved: [u64; 2],
}
const _: () = assert!(size_of::<ProcUniqIdentifierInfo>() == 56);

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct MachTimebaseInfo {
    pub numer: u32,
    pub denom: u32,
}

const _: () = assert!(size_of::<libc::proc_bsdshortinfo>() == 64);
const _: () = assert!(size_of::<libc::xsw_usage>() == 32);
const _: () = assert!(size_of::<libc::if_data64>() == 128);
const _: () = assert!(size_of::<libc::ifmibdata>() == 180);
const _: () = assert!(offset_of!(libc::ifmibdata, ifmd_data) == 52);

unsafe extern "C" {
    static mach_task_self_: Port;

    fn mach_host_self() -> Port;
    fn mach_port_deallocate(task: Port, name: Port) -> KernReturn;
    pub fn mach_timebase_info(info: *mut MachTimebaseInfo) -> KernReturn;
    pub fn vm_deallocate(task: Port, address: usize, size: usize) -> KernReturn;

    pub fn host_page_size(host: Port, size: *mut usize) -> KernReturn;
    pub fn host_statistics64(host: Port, flavor: c_int, info: *mut c_int, count: *mut u32) -> KernReturn;
    pub fn host_processor_info(
        host: Port,
        flavor: c_int,
        processor_count: *mut u32,
        info: *mut *mut c_int,
        info_count: *mut u32,
    ) -> KernReturn;
    fn processor_set_default(host: Port, set: *mut Port) -> KernReturn;
    pub fn processor_set_statistics(set: Port, flavor: c_int, info: *mut c_int, count: *mut u32) -> KernReturn;

    pub fn proc_listallpids(buffer: *mut c_void, size: c_int) -> c_int;
    pub fn proc_pidinfo(pid: c_int, flavor: c_int, arg: u64, buffer: *mut c_void, size: c_int) -> c_int;
    pub fn proc_pidpath(pid: c_int, buffer: *mut c_void, size: u32) -> c_int;
    /// The header types `buffer` as `rusage_info_t *`, but it is the struct itself.
    pub fn proc_pid_rusage(pid: c_int, flavor: c_int, buffer: *mut c_void) -> c_int;

    pub fn sysctlbyname(
        name: *const c_char,
        old: *mut c_void,
        old_len: *mut usize,
        new: *mut c_void,
        new_len: usize,
    ) -> c_int;
    pub fn sysctl(
        name: *mut c_int,
        name_len: u32,
        old: *mut c_void,
        old_len: *mut usize,
        new: *mut c_void,
        new_len: usize,
    ) -> c_int;
}

/// Our own task port. Borrowed: it must not be deallocated.
pub fn task_self() -> Port {
    // SAFETY: set by libSystem before main and never written again.
    unsafe { mach_task_self_ }
}

/// A Mach send right that is given back when dropped.
pub struct SendRight(Port);

impl SendRight {
    pub fn host() -> SendRight {
        // SAFETY: no preconditions; every call adds a reference that Drop returns.
        SendRight(unsafe { mach_host_self() })
    }

    pub fn default_processor_set(host: &SendRight) -> Option<SendRight> {
        let mut set = 0;
        // SAFETY: `set` is a valid place for the returned right.
        let rc = unsafe { processor_set_default(host.0, &mut set) };
        (rc == KERN_SUCCESS).then(|| SendRight(set))
    }

    pub fn name(&self) -> Port {
        self.0
    }
}

impl Drop for SendRight {
    fn drop(&mut self) {
        // SAFETY: we own one reference to this right.
        unsafe { mach_port_deallocate(task_self(), self.0) };
    }
}
