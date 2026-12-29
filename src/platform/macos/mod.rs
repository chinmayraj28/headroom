//! Live readings and actions on macOS.

mod actions;
mod ffi;
mod identity;
mod iokit;
mod kernel;
mod network;
mod processes;

pub use actions::{copy, icon, reveal, stop};

use super::{Detail, Source};
use crate::model::Snapshot;
use objc2::rc::autoreleasepool;
use std::time::Instant;

pub struct NativeSource {
    kernel: kernel::Kernel,
    processes: processes::ProcessMeter,
    network: network::NetworkMeter,
    disk: iokit::DiskMeter,
    gpu: iokit::GpuMeter,
    last_full: Option<Instant>,
}

impl NativeSource {
    pub fn new() -> NativeSource {
        NativeSource {
            kernel: kernel::Kernel::new(),
            processes: processes::ProcessMeter::new(),
            network: network::NetworkMeter::default(),
            disk: iokit::DiskMeter::default(),
            gpu: iokit::GpuMeter::default(),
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
        let memory = self.kernel.memory();
        if detail == Detail::Glance {
            return Snapshot { memory, ..Snapshot::default() };
        }
        // A background thread has no pool of its own, and would leak without one.
        autoreleasepool(|_| {
            let now = Instant::now();
            // The first reading has nothing to compare with, so all its rates are
            // zero whatever the divisor.
            let seconds =
                self.last_full.replace(now).map_or(1.0, |last| now.duration_since(last).as_secs_f64()).max(0.001);
            Snapshot {
                memory,
                cpu: self.kernel.cpu(),
                network: self.network.sample(seconds),
                disk: self.disk.sample(now, seconds),
                gpu: self.gpu.sample(),
                battery: iokit::battery(),
                processes: self.processes.sample(),
            }
        })
    }
}

#[cfg(test)]
mod tests;
