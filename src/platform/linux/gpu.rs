//! How busy the graphics processor is, as far as its driver tells everyone.

use super::reader::Reader;
use crate::model::Gpu;
use std::ffi::{CStr, c_char, c_int, c_uint, c_void};
use std::fs::File;
use std::io::{BufRead, BufReader};
use std::mem::transmute;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

#[derive(Default)]
pub struct GpuMeter {
    cards: Option<Vec<Card>>,
}

struct Card {
    /// The PCI device, or the platform device on a system on a chip.
    device: PathBuf,
    driver: Driver,
    name: Option<Arc<str>>,
}

enum Driver {
    /// amdgpu keeps a percentage.
    Busy(PathBuf),
    /// Intel's drivers count the milliseconds spent asleep. That makes anything
    /// but sleep count as busy, so it reads somewhat high under light loads.
    Asleep {
        file: PathBuf,
        last: Option<(Instant, u64)>,
    },
    Nvidia(Nvidia),
}

impl GpuMeter {
    /// The busiest GPU, on machines that have more than one.
    pub fn sample(&mut self, reader: &mut Reader, now: Instant) -> Option<Gpu> {
        let cards = self.cards.get_or_insert_with(find_cards);
        let busiest = cards
            .iter_mut()
            .filter_map(|card| Some((card.load(reader, now)?, card)))
            .max_by(|(a, _), (b, _)| a.total_cmp(b));
        let (load, card) = busiest?;
        let name = card.name.get_or_insert_with(|| name(&card.device, &card.driver, reader));
        Some(Gpu { name: name.clone(), load: load.clamp(0.0, 1.0) })
    }
}

impl Card {
    fn load(&mut self, reader: &mut Reader, now: Instant) -> Option<f32> {
        // Asking would wake up a card that is switched off to save power.
        if reader.text(format_args!("{}/power/runtime_status", self.device.display())) == Some("suspended\n") {
            return None;
        }
        match &mut self.driver {
            Driver::Busy(file) => Some(reader.value::<f32>(format_args!("{}", file.display()))? / 100.0),
            Driver::Asleep { file, last } => {
                let asleep = reader.value(format_args!("{}", file.display()))?;
                let (then, before) = last.replace((now, asleep)).unwrap_or((now, asleep));
                Some(awake(asleep.wrapping_sub(before), now.duration_since(then).as_millis() as u64))
            }
            Driver::Nvidia(card) => card.load(),
        }
    }
}

/// The share of `elapsed` milliseconds that was not spent asleep.
fn awake(asleep: u64, elapsed: u64) -> f32 {
    if elapsed == 0 || asleep > elapsed { 0.0 } else { 1.0 - asleep as f32 / elapsed as f32 }
}

fn find_cards() -> Vec<Card> {
    let mut cards = Vec::new();
    for entry in std::fs::read_dir("/sys/class/drm").into_iter().flatten().flatten() {
        // `card0` is a card, but `card0-HDMI-A-1` is a connector on it.
        let is_card = entry.file_name().to_str().and_then(|name| name.strip_prefix("card")?.parse::<u32>().ok());
        if is_card.is_none() {
            continue;
        }
        let card = entry.path();
        let device = card.join("device");
        let busy = device.join("gpu_busy_percent");
        let asleep = ["gt/gt0/rc6_residency_ms", "power/rc6_residency_ms", "device/tile0/gt0/gtidle/idle_residency_ms"]
            .map(|file| card.join(file));
        if busy.exists() {
            cards.push(Card { device, driver: Driver::Busy(busy), name: None });
        } else if let Some(file) = asleep.into_iter().find(|file| file.exists()) {
            cards.push(Card { device, driver: Driver::Asleep { file, last: None }, name: None });
        }
    }
    cards.extend(nvidia_cards());
    cards
}

fn name(device: &Path, driver: &Driver, reader: &mut Reader) -> Arc<str> {
    if let Driver::Nvidia(card) = driver
        && let Some(name) = card.name()
    {
        return name.into();
    }
    let mut id = |file: &str| {
        let text = reader.text(format_args!("{}/{file}", device.display()))?;
        u16::from_str_radix(text.trim().strip_prefix("0x")?, 16).ok()
    };
    let (vendor, model) = (id("vendor").unwrap_or(0), id("device").unwrap_or(0));
    let brand = match vendor {
        0x1002 => "AMD",
        0x8086 => "Intel",
        0x10de => "NVIDIA",
        _ => return "GPU".into(),
    };
    let list = ["/usr/share/hwdata/pci.ids", "/usr/share/misc/pci.ids"].iter().find_map(|path| File::open(path).ok());
    match list.and_then(|file| look_up(BufReader::new(file), vendor, model)) {
        Some(model) => format!("{brand} {model}").into(),
        None => format!("{brand} GPU").into(),
    }
}

/// Find a device in the list of PCI ids, which looks like this:
///
/// ```text
/// 1002  Advanced Micro Devices, Inc. [AMD/ATI]
///         1681  Rembrandt [Radeon 680M]
/// ```
fn look_up(mut list: impl BufRead, vendor: u16, model: u16) -> Option<String> {
    let (vendor, model) = (format!("{vendor:04x}  "), format!("\t{model:04x}  "));
    let (mut line, mut in_vendor) = (Vec::new(), false);
    loop {
        line.clear();
        if list.read_until(b'\n', &mut line).ok()? == 0 {
            return None;
        }
        if in_vendor && line.starts_with(model.as_bytes()) {
            let name = String::from_utf8_lossy(&line[model.len()..]);
            // The name it is sold under is in brackets, after the one engineers use.
            let sold_as = name.split_once('[').and_then(|(_, rest)| rest.split_once(']')).map(|(name, _)| name);
            return Some(sold_as.unwrap_or(&name).trim().to_owned());
        }
        if line.first().is_some_and(|&c| c != b'\t' && c != b'#' && c != b'\n') {
            if in_vendor {
                return None;
            }
            in_vendor = line.starts_with(vendor.as_bytes());
        }
    }
}

/// A card known to NVIDIA's management library, which comes with the driver.
struct Nvidia {
    handle: *mut c_void,
    utilization: unsafe extern "C" fn(*mut c_void, *mut Utilization) -> c_int,
    name: unsafe extern "C" fn(*mut c_void, *mut c_char, c_uint) -> c_int,
}

// SAFETY: the library may be called from any thread, and its handles are not
// tied to the one they came from.
unsafe impl Send for Nvidia {}

#[repr(C)]
#[derive(Default)]
struct Utilization {
    gpu: c_uint,
    memory: c_uint,
}

impl Nvidia {
    fn load(&self) -> Option<f32> {
        let mut utilization = Utilization::default();
        // SAFETY: the handle came from the library and the pointer is good for the call.
        let rc = unsafe { (self.utilization)(self.handle, &mut utilization) };
        (rc == 0).then_some(utilization.gpu as f32 / 100.0)
    }

    fn name(&self) -> Option<String> {
        let mut name = [0u8; 96];
        // SAFETY: the length is one less than that of the buffer.
        let rc = unsafe { (self.name)(self.handle, name.as_mut_ptr().cast(), name.len() as c_uint - 1) };
        let name = CStr::from_bytes_until_nul(&name).ok()?.to_str().ok()?;
        (rc == 0 && !name.is_empty()).then(|| name.to_owned())
    }
}

fn nvidia_cards() -> Vec<Card> {
    // The folder is there when the driver is loaded, and has a link per card.
    let device = std::fs::read_dir("/sys/bus/pci/drivers/nvidia")
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .find(|path| path.join("vendor").exists());
    let Some(device) = device else {
        return Vec::new();
    };
    // Laptops switch the card off when nothing uses it. The library counts as
    // use, so a monitor would keep it on and drain the battery.
    if std::fs::read(device.join("power/control")).is_ok_and(|control| control.starts_with(b"auto")) {
        return Vec::new();
    }
    // SAFETY: see there.
    let cards = unsafe { load_nvml() }.unwrap_or_default();
    let card = |nvidia| Card { device: device.clone(), driver: Driver::Nvidia(nvidia), name: None };
    cards.into_iter().map(card).collect()
}

/// # Safety
/// Relies on `libnvidia-ml.so.1` being what it says it is.
unsafe fn load_nvml() -> Option<Vec<Nvidia>> {
    // SAFETY: the signatures are those in `nvml.h`, which are stable; new
    // versions of a function get a new name. The library is never unloaded.
    unsafe {
        let library = libc::dlopen(c"libnvidia-ml.so.1".as_ptr(), libc::RTLD_NOW | libc::RTLD_LOCAL);
        if library.is_null() {
            return None;
        }
        let find = |name: &CStr| {
            let symbol = libc::dlsym(library, name.as_ptr());
            (!symbol.is_null()).then_some(symbol)
        };
        let init: unsafe extern "C" fn() -> c_int = transmute(find(c"nvmlInit_v2")?);
        let count: unsafe extern "C" fn(*mut c_uint) -> c_int = transmute(find(c"nvmlDeviceGetCount_v2")?);
        let by_index: unsafe extern "C" fn(c_uint, *mut *mut c_void) -> c_int =
            transmute(find(c"nvmlDeviceGetHandleByIndex_v2")?);
        let utilization: unsafe extern "C" fn(*mut c_void, *mut Utilization) -> c_int =
            transmute(find(c"nvmlDeviceGetUtilizationRates")?);
        let name: unsafe extern "C" fn(*mut c_void, *mut c_char, c_uint) -> c_int =
            transmute(find(c"nvmlDeviceGetName")?);

        let mut cards = 0;
        if init() != 0 || count(&mut cards) != 0 {
            return None;
        }
        let handle = |index| {
            let mut handle = std::ptr::null_mut();
            (by_index(index, &mut handle) == 0 && !handle.is_null()).then_some(handle)
        };
        Some((0..cards).filter_map(handle).map(|handle| Nvidia { handle, utilization, name }).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PCI_IDS: &[u8] = b"\
# List of PCI ID's
0e11  Compaq Computer Corporation
\t1681  Not this one
1002  Advanced Micro Devices, Inc. [AMD/ATI]
\t1636  Renoir
\t1681  Rembrandt [Radeon 680M]
\t\t103c 8990  A subsystem
1003  ULSI Systems
\t0201  US201
";

    #[test]
    fn names() {
        assert_eq!(look_up(PCI_IDS, 0x1002, 0x1681).as_deref(), Some("Radeon 680M"));
        assert_eq!(look_up(PCI_IDS, 0x1002, 0x1636).as_deref(), Some("Renoir"));
        assert_eq!(look_up(PCI_IDS, 0x1002, 0x0201), None);
        assert_eq!(look_up(PCI_IDS, 0x8086, 0x1681), None);
    }

    #[test]
    fn asleep_or_not() {
        assert_eq!(awake(750, 1000), 0.25);
        assert_eq!(awake(1003, 1000), 0.0);
        assert_eq!(awake(0, 0), 0.0);
    }
}
