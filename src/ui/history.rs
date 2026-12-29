//! Recent readings, kept as plain numbers for the graphs.

use crate::model::{CoreKind, Snapshot};
use std::collections::VecDeque;

/// Readings kept per series: five minutes at one a second.
pub const KEEP: usize = 300;

pub type Series = VecDeque<f32>;

#[derive(Default)]
pub struct History {
    pub memory: Series,
    pub cpu: Series,
    pub gpu: Series,
    pub down: Series,
    pub up: Series,
    pub read: Series,
    pub write: Series,
    pub battery: Series,
    pub cores: Vec<(CoreKind, Series)>,
}

fn add(s: &mut Series, v: f32) {
    if s.len() == KEEP {
        s.pop_front();
    }
    s.push_back(if v.is_finite() { v } else { 0.0 });
}

impl History {
    pub fn push(&mut self, s: &Snapshot) {
        add(&mut self.memory, s.memory.used_fraction());
        add(&mut self.cpu, s.cpu.total());
        add(&mut self.down, s.network.down as f32);
        add(&mut self.up, s.network.up as f32);
        add(&mut self.read, s.disk.read as f32);
        add(&mut self.write, s.disk.write as f32);
        if let Some(g) = &s.gpu {
            add(&mut self.gpu, g.load);
        }
        if let Some(b) = &s.battery {
            add(&mut self.battery, b.level);
        }
        if self.cores.len() != s.cpu.cores.len() {
            self.cores = s.cpu.cores.iter().map(|c| (c.kind, Series::new())).collect();
        }
        for (h, c) in self.cores.iter_mut().zip(&s.cpu.cores) {
            add(&mut h.1, c.load);
        }
    }
}
