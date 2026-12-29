//! How busy the graphics processor is, from Windows' performance counters.

use super::text::{narrow, wide};
use crate::model::Gpu;
use std::mem::size_of;
use std::ptr;
use std::slice;
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::ERROR_SUCCESS;
use windows_sys::Win32::Graphics::Gdi::{DISPLAY_DEVICE_PRIMARY_DEVICE, DISPLAY_DEVICEW, EnumDisplayDevicesW};
use windows_sys::Win32::System::Performance::{
    PDH_CSTATUS_NEW_DATA, PDH_CSTATUS_VALID_DATA, PDH_FMT_COUNTERVALUE_ITEM_W, PDH_FMT_DOUBLE, PDH_HCOUNTER,
    PDH_HQUERY, PDH_MORE_DATA, PdhAddEnglishCounterW, PdhCloseQuery, PdhCollectQueryData, PdhGetFormattedCounterArrayW,
    PdhOpenQueryW,
};
use windows_sys::Win32::System::Registry::{
    HKEY, HKEY_LOCAL_MACHINE, KEY_READ, RRF_RT_REG_QWORD, RRF_RT_REG_SZ, RegCloseKey, RegEnumKeyExW, RegGetValueW,
    RegOpenKeyExW,
};

/// Drawing only. Including video and copying would mean several times as many
/// counters, as every process has its own for each part of the processor.
const COUNTER: &str = r"\GPU Engine(*engtype_3D)\Utilization Percentage";

#[derive(Default)]
pub struct GpuMeter {
    query: Option<Query>,
    /// The counters do not exist on this machine.
    is_missing: bool,
    collected_at: Option<Instant>,
    /// Whether `load` was measured since the query was opened.
    is_ready: bool,
    load: f32,
    /// The adapter that `name` belongs to.
    adapter: Option<u64>,
    name: Option<Arc<str>>,
}

impl GpuMeter {
    /// Collecting is comparatively costly, so not on every sample. Slightly under
    /// two seconds, so that a timer that fires early does not stretch it.
    const INTERVAL: Duration = Duration::from_millis(1900);

    /// The busiest one, on machines that have more.
    pub fn sample(&mut self, now: Instant) -> Option<Gpu> {
        if self.is_missing {
            return None;
        }
        if self.query.is_none() {
            self.query = Query::open();
            self.is_missing = self.query.is_none();
            self.is_ready = false;
            self.load = 0.0;
        }
        let is_due = self.collected_at.is_none_or(|at| now.duration_since(at) >= Self::INTERVAL);
        if is_due || !self.is_ready {
            self.collected_at = Some(now);
            if let Some((adapter, load)) = self.query.as_mut()?.busiest() {
                self.is_ready = true;
                self.load = load;
                if self.name.is_none() || self.adapter != Some(adapter) {
                    self.adapter = Some(adapter);
                    self.name = Some(adapter_name(adapter).as_deref().unwrap_or("GPU").into());
                }
            }
        }
        // Without a name nothing has been drawn yet, as on a server.
        Some(Gpu { name: self.name.clone()?, load: self.load })
    }

    /// Let go of the counters while nobody is looking.
    pub fn rest(&mut self) {
        self.query = None;
    }
}

struct Query {
    query: PDH_HQUERY,
    counter: PDH_HCOUNTER,
    /// Whole words, because the values are aligned to them.
    buffer: Vec<u64>,
}

// SAFETY: a query may be used from any thread, though only one at a time.
unsafe impl Send for Query {}

impl Drop for Query {
    fn drop(&mut self) {
        // SAFETY: opened in `open`. Takes the counter with it.
        unsafe { PdhCloseQuery(self.query) };
    }
}

impl Query {
    fn open() -> Option<Query> {
        // SAFETY: valid out pointers, and the path ends with a zero.
        unsafe {
            let mut query = ptr::null_mut();
            if PdhOpenQueryW(ptr::null(), 0, &mut query) != ERROR_SUCCESS {
                return None;
            }
            let mut query = Query { query, counter: ptr::null_mut(), buffer: Vec::new() };
            let status = PdhAddEnglishCounterW(query.query, wide(COUNTER).as_ptr(), 0, &mut query.counter);
            (status == ERROR_SUCCESS).then_some(query)
        }
    }

    /// The adapter with the busiest engine, and how busy that is, 0..=1, since the
    /// last call. The first call has nothing to compare with.
    fn busiest(&mut self) -> Option<(u64, f32)> {
        // SAFETY: an open query.
        if unsafe { PdhCollectQueryData(self.query) } != ERROR_SUCCESS {
            return None;
        }
        let mut engines: Vec<(String, f64)> = Vec::new();
        for (instance, percent) in self.values() {
            // pid_4804_luid_0x00000000_0x0000CF6E_phys_0_eng_0_engtype_3D
            let Some((_, engine)) = instance.split_once("_luid_") else {
                continue;
            };
            match engines.iter_mut().find(|(known, _)| known == engine) {
                Some((_, sum)) => *sum += percent,
                None => engines.push((engine.to_owned(), percent)),
            }
        }
        let (engine, percent) = engines.into_iter().max_by(|a, b| a.1.total_cmp(&b.1))?;
        Some((adapter_id(&engine)?, (percent / 100.0).clamp(0.0, 1.0) as f32))
    }

    /// One value for each process and engine.
    fn values(&mut self) -> impl Iterator<Item = (String, f64)> {
        let mut count = 0;
        for _ in 0..4 {
            let mut size = (self.buffer.len() * 8) as u32;
            // SAFETY: `size` is the size of the buffer.
            let status = unsafe {
                let items = self.buffer.as_mut_ptr().cast();
                PdhGetFormattedCounterArrayW(self.counter, PDH_FMT_DOUBLE, &mut size, &mut count, items)
            };
            if status == ERROR_SUCCESS && size as usize <= self.buffer.len() * 8 {
                break;
            }
            count = 0;
            if status != PDH_MORE_DATA {
                break;
            }
            self.buffer.resize((size as usize).div_ceil(8) + 512, 0);
        }
        let fits = self.buffer.len() * 8 / size_of::<PDH_FMT_COUNTERVALUE_ITEM_W>();
        // SAFETY: the buffer is aligned, and starts with this many items.
        let items = unsafe {
            slice::from_raw_parts(
                self.buffer.as_ptr().cast::<PDH_FMT_COUNTERVALUE_ITEM_W>(),
                (count as usize).min(fits),
            )
        };
        items.iter().filter_map(|item| {
            if !matches!(item.FmtValue.CStatus, PDH_CSTATUS_VALID_DATA | PDH_CSTATUS_NEW_DATA) {
                return None;
            }
            // SAFETY: the format asked for says which part of the union is used, and
            // the names are strings further on in the same buffer.
            unsafe { Some((string_at(item.szName), item.FmtValue.Anonymous.doubleValue)) }
        })
    }
}

/// # Safety
/// `text` must be null or lead to a string that ends with a zero.
unsafe fn string_at(text: *const u16) -> String {
    if text.is_null() {
        return String::new();
    }
    // SAFETY: the caller vouches for the zero.
    unsafe {
        let len = (0..).take_while(|&i| *text.add(i) != 0).count();
        String::from_utf16_lossy(slice::from_raw_parts(text, len))
    }
}

/// The number behind `0x00000000_0x0000CF6E_phys_0...`, which Windows gives to
/// each adapter when it starts.
fn adapter_id(engine: &str) -> Option<u64> {
    let mut parts = engine.split('_').map(|part| u32::from_str_radix(part.strip_prefix("0x")?, 16).ok());
    let (high, low) = (parts.next()??, parts.next()??);
    Some(u64::from(high) << 32 | u64::from(low))
}

/// DirectX keeps a list of adapters in the registry. Failing that, go by the one
/// that drives the main screen.
fn adapter_name(adapter: u64) -> Option<String> {
    directx_adapter(adapter).or_else(primary_adapter).map(|name| name.trim().to_owned()).filter(|n| !n.is_empty())
}

struct Key(HKEY);

impl Drop for Key {
    fn drop(&mut self) {
        // SAFETY: opened in `directx_adapter`.
        unsafe { RegCloseKey(self.0) };
    }
}

fn directx_adapter(adapter: u64) -> Option<String> {
    let mut key = ptr::null_mut();
    let path = wide(r"SOFTWARE\Microsoft\DirectX");
    // SAFETY: a string that ends with a zero and a valid out pointer.
    let status = unsafe { RegOpenKeyExW(HKEY_LOCAL_MACHINE, path.as_ptr(), 0, KEY_READ, &mut key) };
    if status != ERROR_SUCCESS {
        return None;
    }
    let key = Key(key);
    (0..64).map_while(|index| subkey(&key, index)).find_map(|subkey| {
        let mut id = 0u64;
        let mut size = size_of::<u64>() as u32;
        let mut name = [0u16; 256];
        let mut name_size = size_of_val(&name) as u32;
        // SAFETY: the strings end with a zero, and the sizes are those of the
        // buffers.
        unsafe {
            let read = |value: &str, kind, to, size| {
                let value = wide(value);
                RegGetValueW(key.0, subkey.as_ptr(), value.as_ptr(), kind, ptr::null_mut(), to, size) == ERROR_SUCCESS
            };
            (read("AdapterLuid", RRF_RT_REG_QWORD, (&raw mut id).cast(), &mut size)
                && id == adapter
                && read("Description", RRF_RT_REG_SZ, name.as_mut_ptr().cast(), &mut name_size))
            .then(|| narrow(&name))
        }
    })
}

fn subkey(key: &Key, index: u32) -> Option<[u16; 256]> {
    let mut name = [0u16; 256];
    let mut len = name.len() as u32;
    // SAFETY: an open key, and `len` is the size of the buffer.
    let status = unsafe {
        RegEnumKeyExW(
            key.0,
            index,
            name.as_mut_ptr(),
            &mut len,
            ptr::null(),
            ptr::null_mut(),
            ptr::null_mut(),
            ptr::null_mut(),
        )
    };
    (status == ERROR_SUCCESS).then_some(name)
}

fn primary_adapter() -> Option<String> {
    (0..16).map_while(display_device).find_map(|device| {
        (device.StateFlags & DISPLAY_DEVICE_PRIMARY_DEVICE != 0).then(|| narrow(&device.DeviceString))
    })
}

fn display_device(index: u32) -> Option<DISPLAY_DEVICEW> {
    let mut device = DISPLAY_DEVICEW { cb: size_of::<DISPLAY_DEVICEW>() as u32, ..Default::default() };
    // SAFETY: a valid struct with its size filled in.
    (unsafe { EnumDisplayDevicesW(ptr::null(), index, &mut device, 0) } != 0).then_some(device)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adapters_are_read_from_counter_names() {
        assert_eq!(adapter_id("0x00000000_0x0000CF6E_phys_0_eng_0_engtype_3D"), Some(0xCF6E));
        assert_eq!(adapter_id("0x00000001_0x00000002_phys_0"), Some(0x1_0000_0002));
        assert_eq!(adapter_id("phys_0"), None);
    }

    #[test]
    fn asking_twice_is_harmless() {
        let mut meter = GpuMeter::default();
        let start = Instant::now();
        meter.sample(start);
        if let Some(gpu) = meter.sample(start + Duration::from_secs(3)) {
            assert!((0.0..=1.0).contains(&gpu.load) && !gpu.name.is_empty(), "{gpu:?}");
        }
        meter.rest();
        meter.sample(start + Duration::from_secs(6));
    }
}
