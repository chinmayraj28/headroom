//! Live readings and actions on Linux.
//!
//! Everything comes straight from `/proc` and `/sys`. Files can be missing there,
//! because of an old kernel, another kind of processor or a container, and then
//! the figures that depend on them are left at zero.

mod actions;
mod battery;
mod cpu;
mod desktop;
mod devices;
mod gpu;
mod icons;
mod identity;
mod memory;
mod processes;
mod reader;

pub use actions::{copy, reveal, stop};
pub use icons::icon;

use super::{Detail, Source};
use crate::model::Snapshot;
use std::time::Instant;

pub struct NativeSource {
    reader: reader::Reader,
    cpu: cpu::CpuMeter,
    processes: processes::ProcessMeter,
    network: devices::NetworkMeter,
    disk: devices::DiskMeter,
    gpu: gpu::GpuMeter,
    battery: battery::BatteryMeter,
    last_full: Option<Instant>,
}

impl NativeSource {
    pub fn new() -> NativeSource {
        NativeSource {
            reader: reader::Reader::new(),
            cpu: cpu::CpuMeter::default(),
            processes: processes::ProcessMeter::new(),
            network: devices::NetworkMeter::default(),
            disk: devices::DiskMeter::default(),
            gpu: gpu::GpuMeter::default(),
            battery: battery::BatteryMeter::default(),
            last_full: None,
        }
    }
}

impl Default for NativeSource {
    fn default() -> NativeSource {
        NativeSource::new()
    }
}

impl Source for NativeSource {
    fn sample(&mut self, detail: Detail) -> Snapshot {
        let reader = &mut self.reader;
        let (memory, swapping) = memory::read(reader);
        if detail == Detail::Glance {
            return Snapshot { memory, ..Snapshot::default() };
        }
        let now = Instant::now();
        // The first reading has nothing to compare with, so all its rates are
        // zero whatever the divisor.
        let seconds = self.last_full.replace(now).map_or(1.0, |last| now.duration_since(last).as_secs_f64()).max(0.001);
        Snapshot {
            memory,
            cpu: self.cpu.sample(reader),
            network: self.network.sample(reader, seconds),
            disk: self.disk.sample(reader, seconds),
            gpu: self.gpu.sample(reader, now),
            battery: self.battery.sample(reader, now),
            processes: self.processes.sample(reader, swapping),
        }
    }
}

#[cfg(test)]
mod tests;
