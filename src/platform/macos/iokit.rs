//! Everything read from the I/O Registry: disk traffic, GPU load, battery and
//! the layout of the processor.

use super::kernel::sysctl_string;
use crate::model::{Battery, CoreKind, Disk, Gpu};
use objc2_core_foundation::{
    CFArray, CFBoolean, CFData, CFDictionary, CFNumber, CFRetained, CFString, CFType, CFURL, ConcreteType,
    kCFURLVolumeAvailableCapacityForImportantUsageKey,
};
use std::ffi::{CStr, c_char, c_void};
use std::ptr::{self, NonNull};
use std::sync::Arc;
use std::time::{Duration, Instant};

type IoObject = u32;

/// Lets IOKit pick its default port; the documented value is zero.
const MAIN_PORT: u32 = 0;
const ITERATE_RECURSIVELY: u32 = 1;
const ITERATE_PARENTS: u32 = 2;

#[link(name = "IOKit", kind = "framework")]
unsafe extern "C" {
    fn IOServiceMatching(class: *const c_char) -> *mut c_void;
    /// Consumes `matching`.
    fn IOServiceGetMatchingServices(main_port: u32, matching: *mut c_void, iterator: *mut IoObject) -> i32;
    fn IOIteratorNext(iterator: IoObject) -> IoObject;
    fn IOObjectRelease(object: IoObject) -> i32;
    fn IORegistryEntryFromPath(main_port: u32, path: *const c_char) -> IoObject;
    fn IORegistryEntryGetChildIterator(entry: IoObject, plane: *const c_char, iterator: *mut IoObject) -> i32;
    fn IORegistryEntryCreateCFProperty(
        entry: IoObject,
        key: &CFString,
        allocator: *const c_void,
        options: u32,
    ) -> Option<NonNull<CFType>>;
    fn IORegistryEntrySearchCFProperty(
        entry: IoObject,
        plane: *const c_char,
        key: &CFString,
        allocator: *const c_void,
        options: u32,
    ) -> Option<NonNull<CFType>>;

    fn IOPSCopyPowerSourcesInfo() -> Option<NonNull<CFType>>;
    fn IOPSCopyPowerSourcesList(info: &CFType) -> Option<NonNull<CFArray>>;
    /// The result belongs to `info`.
    fn IOPSGetPowerSourceDescription(info: &CFType, source: &CFType) -> *const CFDictionary;
}

/// An owned reference to a registry entry or iterator.
struct Object(IoObject);

impl Drop for Object {
    fn drop(&mut self) {
        // SAFETY: we own one reference.
        unsafe { IOObjectRelease(self.0) };
    }
}

impl Object {
    fn at_path(path: &CStr) -> Option<Object> {
        // SAFETY: a valid C string, well under the 512 byte limit for paths.
        let entry = unsafe { IORegistryEntryFromPath(MAIN_PORT, path.as_ptr()) };
        (entry != 0).then(|| Object(entry))
    }

    fn property<T: ConcreteType>(&self, key: &str) -> Option<CFRetained<T>> {
        // SAFETY: valid arguments; the returned object is ours to release.
        let value = unsafe {
            IORegistryEntryCreateCFProperty(self.0, &CFString::from_str(key), ptr::null(), 0)
                .map(|p| CFRetained::from_raw(p))
        };
        value?.downcast().ok()
    }

    /// Like `property`, but falls back to the entries above this one.
    fn inherited_property(&self, key: &str) -> Option<CFRetained<CFType>> {
        // SAFETY: valid arguments; the returned object is ours to release.
        unsafe {
            IORegistryEntrySearchCFProperty(
                self.0,
                c"IOService".as_ptr(),
                &CFString::from_str(key),
                ptr::null(),
                ITERATE_RECURSIVELY | ITERATE_PARENTS,
            )
            .map(|p| CFRetained::from_raw(p))
        }
    }

    fn children(&self, plane: &CStr) -> Entries {
        let mut iterator = 0;
        // SAFETY: valid arguments; the iterator is ours to release.
        let rc = unsafe { IORegistryEntryGetChildIterator(self.0, plane.as_ptr(), &mut iterator) };
        Entries((rc == 0 && iterator != 0).then(|| Object(iterator)))
    }
}

struct Entries(Option<Object>);

impl Iterator for Entries {
    type Item = Object;

    fn next(&mut self) -> Option<Object> {
        // SAFETY: a live iterator; every entry it returns is ours to release.
        let entry = unsafe { IOIteratorNext(self.0.as_ref()?.0) };
        (entry != 0).then(|| Object(entry))
    }
}

fn services(class: &CStr) -> Entries {
    let mut iterator = 0;
    // SAFETY: the matching dictionary is consumed by the second call, and the
    // iterator is ours to release.
    let rc = unsafe {
        let matching = IOServiceMatching(class.as_ptr());
        if matching.is_null() {
            return Entries(None);
        }
        IOServiceGetMatchingServices(MAIN_PORT, matching, &mut iterator)
    };
    Entries((rc == 0 && iterator != 0).then(|| Object(iterator)))
}

fn value<T: ConcreteType>(dict: &CFDictionary, key: &str) -> Option<CFRetained<T>> {
    // SAFETY: property lists have string keys and object values.
    let dict = unsafe { dict.cast_unchecked::<CFString, CFType>() };
    dict.get(&CFString::from_str(key))?.downcast().ok()
}

fn number(dict: &CFDictionary, key: &str) -> Option<i64> {
    value::<CFNumber>(dict, key)?.as_i64()
}

fn is_true(dict: &CFDictionary, key: &str) -> bool {
    value::<CFBoolean>(dict, key).is_some_and(|b| b.as_bool())
}

fn is_text(dict: &CFDictionary, key: &str, expected: &str) -> bool {
    value::<CFString>(dict, key).is_some_and(|s| s.to_string() == expected)
}

/// The kind of each core in kernel order. Empty when the machine does not say,
/// which includes every Intel Mac.
pub fn core_kinds() -> Vec<CoreKind> {
    let Some(cpus) = Object::at_path(c"IODeviceTree:/cpus") else {
        return Vec::new();
    };
    let mut cores: Vec<(u32, CoreKind)> = cpus
        .children(c"IODeviceTree")
        .enumerate()
        .filter_map(|(position, cpu)| {
            let cluster = cpu.property::<CFData>("cluster-type")?.to_vec();
            let kind = match cluster.first()? {
                b'E' => CoreKind::Efficiency,
                _ => CoreKind::Performance,
            };
            let id = ["logical-cpu-id", "cpu-id"]
                .iter()
                .find_map(|key| cpu.property::<CFData>(key))
                .and_then(|id| Some(u32::from_le_bytes(id.to_vec().get(..4)?.try_into().ok()?)))
                .unwrap_or(position as u32);
            Some((id, kind))
        })
        .collect();
    cores.sort_by_key(|&(id, _)| id);
    cores.into_iter().map(|(_, kind)| kind).collect()
}

#[derive(Default)]
pub struct DiskMeter {
    capacity: (u64, u64),
    capacity_read_at: Option<Instant>,
    traffic: Option<(u64, u64)>,
}

impl DiskMeter {
    /// Working out the free space involves asking other processes what they could
    /// purge, so the answer is kept for a while.
    const CAPACITY_LIFETIME: Duration = Duration::from_secs(30);

    pub fn sample(&mut self, now: Instant, seconds: f64) -> Disk {
        let (read, written) = traffic();
        // A drive that is unplugged takes its share of the sum with it.
        let (old_read, old_written) = self.traffic.replace((read, written)).unwrap_or((read, written));

        if self.capacity_read_at.is_none_or(|at| now.duration_since(at) >= Self::CAPACITY_LIFETIME) {
            self.capacity = capacity();
            self.capacity_read_at = Some(now);
        }

        Disk {
            total: self.capacity.0,
            free: self.capacity.1,
            read: read.saturating_sub(old_read) as f64 / seconds,
            write: written.saturating_sub(old_written) as f64 / seconds,
            total_read: read,
            total_written: written,
        }
    }
}

/// Bytes read and written by all drives since they were attached.
fn traffic() -> (u64, u64) {
    let (mut read, mut written) = (0, 0);
    for driver in services(c"IOBlockStorageDriver") {
        if let Some(stats) = driver.property::<CFDictionary>("Statistics") {
            let bytes = |key| number(&stats, key).unwrap_or(0).max(0) as u64;
            read += bytes("Bytes (Read)");
            written += bytes("Bytes (Write)");
        }
    }
    (read, written)
}

/// Total and free bytes of the startup volume.
fn capacity() -> (u64, u64) {
    let Some((total, unused)) = volume_size(c"/System/Volumes/Data").or_else(|| volume_size(c"/")) else {
        return (0, 0);
    };
    // Finder counts space that macOS can purge on demand as free too.
    let free = finder_free_space().filter(|&n| n > 0).unwrap_or(unused);
    (total, free.min(total))
}

fn volume_size(path: &CStr) -> Option<(u64, u64)> {
    // SAFETY: `statfs` is plain integers and character arrays, so zeroes are
    // valid, and the pointers are good for the call.
    let stats = unsafe {
        let mut stats: libc::statfs = std::mem::zeroed();
        (libc::statfs(path.as_ptr(), &mut stats) == 0).then_some(stats)
    }?;
    let block = u64::from(stats.f_bsize);
    Some((stats.f_blocks * block, stats.f_bavail * block))
}

fn finder_free_space() -> Option<u64> {
    let volume = CFURL::from_directory_path("/")?;
    let mut value: *mut CFType = ptr::null_mut();
    // SAFETY: the out pointer is valid, an error pointer is optional, and a
    // returned value is ours to release.
    let value = unsafe {
        volume.resource_property_for_key(
            kCFURLVolumeAvailableCapacityForImportantUsageKey,
            (&raw mut value).cast(),
            ptr::null_mut(),
        );
        CFRetained::from_raw(NonNull::new(value)?)
    };
    value.downcast_ref::<CFNumber>()?.as_i64()?.try_into().ok()
}

#[derive(Default)]
pub struct GpuMeter {
    name: Option<Arc<str>>,
}

impl GpuMeter {
    /// The busiest GPU, on Macs that have more than one.
    pub fn sample(&mut self) -> Option<Gpu> {
        let (load, gpu) = services(c"IOAccelerator")
            .filter_map(|gpu| {
                let stats = gpu.property::<CFDictionary>("PerformanceStatistics")?;
                let percent = number(&stats, "Device Utilization %").or_else(|| number(&stats, "GPU Activity(%)"))?;
                Some((percent, gpu))
            })
            .max_by_key(|&(percent, _)| percent)?;
        let name = self.name.get_or_insert_with(|| gpu_name(&gpu));
        Some(Gpu { name: name.clone(), load: load.clamp(0, 100) as f32 / 100.0 })
    }
}

fn gpu_name(gpu: &Object) -> Arc<str> {
    // On Apple Silicon the GPU goes by the name of the whole chip.
    if let Some(chip) = sysctl_string(c"machdep.cpu.brand_string")
        && chip.starts_with("Apple")
    {
        return chip.into();
    }
    // Elsewhere the PCI device above it has the name, as a string or as bytes.
    let model = gpu.inherited_property("model").and_then(|model| {
        if let Some(text) = model.downcast_ref::<CFString>() {
            return Some(text.to_string());
        }
        let bytes = model.downcast_ref::<CFData>()?.to_vec();
        let text = String::from_utf8_lossy(&bytes);
        Some(text.trim_end_matches('\0').trim().to_owned())
    });
    model.filter(|m| !m.is_empty()).as_deref().unwrap_or("GPU").into()
}

/// The built-in battery, or `None` on a desktop Mac.
pub fn battery() -> Option<Battery> {
    // SAFETY: both calls return objects that are ours to release.
    let (info, sources) = unsafe {
        let info = CFRetained::from_raw(IOPSCopyPowerSourcesInfo()?);
        let sources = CFRetained::from_raw(IOPSCopyPowerSourcesList(&info)?);
        (info, sources)
    };
    // SAFETY: the list holds opaque Core Foundation objects.
    let sources = unsafe { sources.cast_unchecked::<CFType>() };
    sources.iter().find_map(|source| {
        // SAFETY: `source` came from `info`, which outlives the borrowed result.
        let battery = unsafe { IOPSGetPowerSourceDescription(&info, &source).as_ref() }?;
        if !is_text(battery, "Type", "InternalBattery") {
            return None;
        }
        let level = number(battery, "Current Capacity")? as f32;
        let full = number(battery, "Max Capacity").filter(|&n| n > 0)? as f32;
        let charging = is_true(battery, "Is Charging");
        let plugged_in = is_text(battery, "Power Source State", "AC Power");
        // -1 means macOS is still working it out.
        let minutes = match (charging, plugged_in) {
            (true, _) => number(battery, "Time to Full Charge"),
            (false, false) => number(battery, "Time to Empty"),
            (false, true) => None,
        };
        Some(Battery {
            level: (level / full).clamp(0.0, 1.0),
            charging,
            plugged_in,
            minutes_left: minutes.and_then(|m| u32::try_from(m).ok()).filter(|&m| m > 0),
        })
    })
}
