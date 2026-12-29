//! Live readings and actions on Windows 10 and 11.

mod actions;
mod devices;
mod gpu;
mod icons;
mod identity;
mod nt;
mod package;
mod processes;
mod system;
mod text;

pub use actions::{copy, icon, reveal, stop};

use super::{Detail, Source};
use crate::model::Snapshot;
use std::time::Instant;

pub struct NativeSource {
    memory: system::MemoryMeter,
    cpu: system::CpuMeter,
    processes: processes::ProcessMeter,
    network: devices::NetworkMeter,
    disk: devices::DiskMeter,
    gpu: gpu::GpuMeter,
    last_full: Option<Instant>,
}

impl NativeSource {
    pub fn new() -> NativeSource {
        NativeSource {
            memory: system::MemoryMeter::new(),
            cpu: system::CpuMeter::default(),
            processes: processes::ProcessMeter::new(),
            network: devices::NetworkMeter::default(),
            disk: devices::DiskMeter::new(),
            gpu: gpu::GpuMeter::default(),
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
        // Compressed memory is only visible as a process, so even a glance needs
        // the list. It is a single call that takes a millisecond or two.
        self.processes.refresh();
        let memory = self.memory.sample(self.processes.compressed_memory());
        if detail == Detail::Glance {
            self.gpu.rest();
            return Snapshot { memory, ..Snapshot::default() };
        }
        let now = Instant::now();
        // The first reading has nothing to compare with, so all its rates are
        // zero whatever the divisor.
        let seconds = self.last_full.replace(now).map_or(1.0, |last| now.duration_since(last).as_secs_f64()).max(0.001);
        Snapshot {
            memory,
            cpu: self.cpu.sample(self.processes.thread_count()),
            network: self.network.sample(seconds),
            disk: self.disk.sample(now, seconds),
            gpu: self.gpu.sample(now),
            battery: devices::battery(),
            processes: self.processes.sample(),
        }
    }
}

#[cfg(test)]
mod tests;
