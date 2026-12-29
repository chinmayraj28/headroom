//! Memory, processor and thread figures straight from the kernel.

use super::ffi::{self, SendRight};
use super::iokit;
use crate::model::{Core, CoreKind, Cpu, Memory, Pressure};
use std::ffi::{CStr, c_int};
use std::mem::{MaybeUninit, size_of};
use std::ptr;

/// Read a fixed-size sysctl value.
///
/// # Safety
/// Every bit pattern must be a valid `T`.
unsafe fn sysctl_value<T: Copy>(name: &CStr) -> Option<T> {
    let mut value = MaybeUninit::<T>::uninit();
    let mut len = size_of::<T>();
    // SAFETY: `len` is the size of `value`; the caller vouches for the contents.
    unsafe {
        let rc = ffi::sysctlbyname(name.as_ptr(), value.as_mut_ptr().cast(), &mut len, ptr::null_mut(), 0);
        (rc == 0 && len == size_of::<T>()).then(|| value.assume_init())
    }
}

fn sysctl_int(name: &CStr) -> Option<c_int> {
    // SAFETY: any bits make an integer.
    unsafe { sysctl_value(name) }
}

pub fn sysctl_string(name: &CStr) -> Option<String> {
    let mut buf = [0u8; 256];
    let mut len = buf.len();
    // SAFETY: `len` is the size of `buf`.
    let rc = unsafe { ffi::sysctlbyname(name.as_ptr(), buf.as_mut_ptr().cast(), &mut len, ptr::null_mut(), 0) };
    if rc != 0 {
        return None;
    }
    let text = CStr::from_bytes_until_nul(buf.get(..len)?).ok()?;
    Some(text.to_string_lossy().trim().to_owned())
}

/// Converts the kernel's time units to nanoseconds. They are the same thing on
/// Intel, but one unit is 41.67 ns on Apple Silicon.
#[derive(Clone, Copy)]
pub struct Timebase {
    numer: u32,
    denom: u32,
}

impl Timebase {
    pub fn new() -> Timebase {
        let mut info = ffi::MachTimebaseInfo::default();
        // SAFETY: `info` is a valid out pointer.
        let rc = unsafe { ffi::mach_timebase_info(&mut info) };
        if rc == ffi::KERN_SUCCESS && info.numer != 0 && info.denom != 0 {
            Timebase { numer: info.numer, denom: info.denom }
        } else {
            Timebase { numer: 1, denom: 1 }
        }
    }

    pub fn to_ns(self, units: u64) -> u64 {
        (u128::from(units) * u128::from(self.numer) / u128::from(self.denom)) as u64
    }
}

type Ticks = [u32; ffi::CPU_STATE_MAX];

pub struct Kernel {
    host: SendRight,
    processor_set: Option<SendRight>,
    page_size: u64,
    total_memory: u64,
    core_kinds: Vec<CoreKind>,
    ticks: Vec<Ticks>,
}

impl Kernel {
    pub fn new() -> Kernel {
        let host = SendRight::host();
        let processor_set = SendRight::default_processor_set(&host);
        let mut page_size = 0usize;
        // SAFETY: `page_size` is a valid out pointer.
        let rc = unsafe { ffi::host_page_size(host.name(), &mut page_size) };
        if rc != ffi::KERN_SUCCESS || page_size == 0 {
            page_size = if cfg!(target_arch = "aarch64") { 16384 } else { 4096 };
        }
        Kernel {
            host,
            processor_set,
            page_size: page_size as u64,
            // SAFETY: any bits make an integer.
            total_memory: unsafe { sysctl_value(c"hw.memsize") }.unwrap_or(0),
            core_kinds: Vec::new(),
            ticks: Vec::new(),
        }
    }

    pub fn memory(&self) -> Memory {
        let mut memory = Memory {
            total: self.total_memory,
            pressure: match sysctl_int(c"kern.memorystatus_vm_pressure_level") {
                Some(2) => Pressure::Warning,
                Some(4) => Pressure::Critical,
                _ => Pressure::Normal,
            },
            ..Memory::default()
        };
        // SAFETY: `xsw_usage` is plain integers.
        if let Some(swap) = unsafe { sysctl_value::<libc::xsw_usage>(c"vm.swapusage") } {
            memory.swap_used = swap.xsu_used;
        }

        let mut vm = ffi::VmStatistics64::default();
        let mut count = (size_of::<ffi::VmStatistics64>() / size_of::<c_int>()) as u32;
        // SAFETY: `count` is the size of `vm` in integers.
        let rc =
            unsafe { ffi::host_statistics64(self.host.name(), ffi::HOST_VM_INFO64, (&raw mut vm).cast(), &mut count) };
        if rc == ffi::KERN_SUCCESS {
            // The same sums as Activity Monitor.
            let bytes = |pages: u32| u64::from(pages) * self.page_size;
            memory.app = bytes(vm.internal_page_count.saturating_sub(vm.purgeable_count));
            memory.wired = bytes(vm.wire_count);
            memory.compressed = bytes(vm.compressor_page_count);
            memory.cached = bytes(vm.external_page_count) + bytes(vm.purgeable_count);
        }
        memory
    }

    /// Load since the previous call; all zero the first time.
    pub fn cpu(&mut self) -> Cpu {
        let mut cpu = Cpu { threads: self.thread_count(), ..Cpu::default() };
        let Some(now) = self.read_ticks() else {
            return cpu;
        };
        if self.core_kinds.len() != now.len() {
            self.core_kinds = core_kinds(now.len());
        }

        let (mut user, mut system, mut all) = (0, 0, 0);
        cpu.cores.reserve_exact(now.len());
        for (i, (new, &kind)) in now.iter().zip(&self.core_kinds).enumerate() {
            let old = self.ticks.get(i).unwrap_or(new);
            let delta = |state: usize| tick_delta(old[state], new[state]);
            let core_user = delta(ffi::CPU_STATE_USER) + delta(ffi::CPU_STATE_NICE);
            let core_system = delta(ffi::CPU_STATE_SYSTEM);
            let core_all = core_user + core_system + delta(ffi::CPU_STATE_IDLE);
            user += core_user;
            system += core_system;
            all += core_all;
            cpu.cores.push(Core { kind, load: fraction(core_user + core_system, core_all) });
        }
        cpu.user = fraction(user, all);
        cpu.system = fraction(system, all);
        self.ticks = now;
        cpu
    }

    fn read_ticks(&self) -> Option<Vec<Ticks>> {
        let (mut cores, mut info, mut count) = (0u32, ptr::null_mut::<c_int>(), 0u32);
        // SAFETY: three valid out pointers. On success the kernel maps `count`
        // integers at `info` into our address space, and they are ours to free.
        unsafe {
            let rc = ffi::host_processor_info(
                self.host.name(),
                ffi::PROCESSOR_CPU_LOAD_INFO,
                &mut cores,
                &mut info,
                &mut count,
            );
            if rc != ffi::KERN_SUCCESS || info.is_null() {
                return None;
            }
            let cores = (cores as usize).min(count as usize / ffi::CPU_STATE_MAX);
            let ticks = std::slice::from_raw_parts(info.cast::<Ticks>(), cores).to_vec();
            ffi::vm_deallocate(ffi::task_self(), info as usize, count as usize * size_of::<c_int>());
            Some(ticks)
        }
    }

    /// Threads on the whole machine, including those of other users.
    fn thread_count(&self) -> u32 {
        let Some(set) = &self.processor_set else {
            return 0;
        };
        let mut load = ffi::ProcessorSetLoadInfo::default();
        let mut count = (size_of::<ffi::ProcessorSetLoadInfo>() / size_of::<c_int>()) as u32;
        // SAFETY: `count` is the size of `load` in integers.
        let rc = unsafe {
            ffi::processor_set_statistics(set.name(), ffi::PROCESSOR_SET_LOAD_INFO, (&raw mut load).cast(), &mut count)
        };
        if rc == ffi::KERN_SUCCESS { load.thread_count.max(0) as u32 } else { 0 }
    }
}

/// Tick counters are 32 bits wide and wrap. A tiny step backwards, which the
/// kernel does not rule out, must not be mistaken for a wrap.
fn tick_delta(old: u32, new: u32) -> u64 {
    let delta = new.wrapping_sub(old);
    if delta > u32::MAX / 2 { 0 } else { u64::from(delta) }
}

fn fraction(part: u64, whole: u64) -> f32 {
    if whole == 0 { 0.0 } else { (part as f64 / whole as f64) as f32 }
}

/// The kind of each core, in the order `host_processor_info` lists them.
fn core_kinds(count: usize) -> Vec<CoreKind> {
    // The kernel numbers cores in device tree order, so the tree is authoritative.
    let kinds = iokit::core_kinds();
    if kinds.len() == count {
        return kinds;
    }
    // Otherwise go by the counts: efficiency cores come first on every Mac with
    // a single die. Intel Macs do not have these keys at all.
    let is_efficiency = sysctl_string(c"hw.perflevel1.name").as_deref() == Some("Efficiency");
    let efficiency = match sysctl_int(c"hw.perflevel1.logicalcpu") {
        Some(n) if is_efficiency => n.max(0) as usize,
        _ => 0,
    };
    (0..count).map(|i| if i < efficiency { CoreKind::Efficiency } else { CoreKind::Performance }).collect()
}
