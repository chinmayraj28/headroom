//! Believable made-up readings, for screenshots and for working on the UI
//! anywhere. The same number of samples always gives the same picture.

use super::{Detail, Source};
use crate::model::*;

/// What the pretend Mac is going through.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Scene {
    #[default]
    Healthy,
    Busy,
    Strained,
    Critical,
}

/// App, helper count, memory in MB, processor share.
const APPS: &[(&str, &str, u32, f32, f32)] = &[
    ("Google Chrome", "/Applications/Google Chrome.app", 19, 1740.0, 0.21),
    ("Safari", "/Applications/Safari.app", 12, 1530.0, 0.12),
    ("Figma", "/Applications/Figma.app", 6, 1120.0, 0.09),
    ("Visual Studio Code", "/Applications/Visual Studio Code.app", 9, 807.0, 0.14),
    ("Dia", "/Applications/Dia.app", 4, 537.0, 0.03),
    ("Slack", "/Applications/Slack.app", 5, 412.0, 0.02),
    ("Spotify", "/Applications/Spotify.app", 8, 336.0, 0.04),
    ("Notion", "/Applications/Notion.app", 4, 298.0, 0.01),
    ("Mail", "/System/Applications/Mail.app", 2, 184.0, 0.01),
    ("Terminal", "/System/Applications/Utilities/Terminal.app", 1, 96.0, 0.02),
    ("Finder", "/System/Library/CoreServices/Finder.app", 1, 88.0, 0.01),
    ("Calendar", "/System/Applications/Calendar.app", 1, 74.0, 0.0),
];

const SYSTEM: &[(&str, f32, f32, bool)] = &[
    ("node", 268.0, 0.18, true),
    ("WindowServer", 199.0, 0.33, false),
    ("mds_stores", 142.0, 0.06, false),
    ("com.apple.DriverKit-AppleBCMWLAN", 43.0, 0.04, false),
    ("coreaudiod", 21.0, 0.02, false),
    ("cloudd", 18.0, 0.0, true),
    ("logd", 19.0, 0.01, false),
    ("trustd", 13.0, 0.03, true),
    ("fseventsd", 4.0, 0.0, false),
    ("launchd", 19.0, 0.0, false),
];

pub struct DemoSource {
    scene: Scene,
    tick: u32,
}

impl DemoSource {
    pub fn new() -> Self {
        Self::with(Scene::Healthy)
    }
    pub fn with(scene: Scene) -> Self {
        DemoSource { scene, tick: 0 }
    }

    /// Smooth wobble in -1..=1, different for every `seed`.
    fn wave(&self, seed: f32) -> f32 {
        let t = self.tick as f32;
        ((t * 0.23 + seed * 1.7).sin() + (t * 0.61 + seed * 4.1).sin() * 0.6 + (t * 1.37 + seed * 2.3).sin() * 0.35)
            / 1.95
    }

    /// Mostly quiet with the odd burst, 0..=1.
    fn burst(&self, seed: f32) -> f32 {
        self.wave(seed).max(0.0).powi(4) + 0.03 + 0.02 * self.wave(seed + 9.0).abs()
    }
}

impl Default for DemoSource {
    fn default() -> Self {
        Self::new()
    }
}

impl Source for DemoSource {
    fn sample(&mut self, _: Detail) -> Snapshot {
        self.tick += 1;
        let gb = |v: f32| (v.max(0.0) * GB as f32) as u64;
        // App, wired, compressed, cached, swap; then memory and processor factors.
        let (m, pressure, grow, load) = match self.scene {
            Scene::Healthy => ([5.6, 2.4, 3.1, 2.8, 1.2], Pressure::Normal, 1.0, 0.24),
            Scene::Busy => ([7.4, 2.5, 3.8, 1.4, 2.5], Pressure::Normal, 1.3, 0.46),
            Scene::Strained => ([7.6, 2.6, 4.5, 0.8, 5.4], Pressure::Warning, 1.45, 0.66),
            Scene::Critical => ([7.5, 2.8, 5.3, 0.2, 11.0], Pressure::Critical, 1.6, 0.9),
        };
        let memory = Memory {
            total: 16 * GB,
            app: gb(m[0] + 0.12 * self.wave(1.0)),
            wired: gb(m[1]),
            compressed: gb(m[2] + 0.05 * self.wave(2.0)),
            cached: gb(m[3]),
            swap_used: gb(m[4]),
            pressure,
        };

        // All cores rise and fall together, as they do under real work.
        let swing = 0.13 * self.wave(20.0) + 0.3 * self.burst(13.0);
        let cores: Vec<Core> = (0..10)
            .map(|i| {
                let kind = if i < 6 { CoreKind::Efficiency } else { CoreKind::Performance };
                let base = if i < 6 { load * 1.3 - i as f32 * 0.03 } else { load * 0.75 };
                Core { kind, load: (base + swing + 0.12 * self.wave(i as f32 + 3.0)).clamp(0.02, 1.0) }
            })
            .collect();
        let total = cores.iter().map(|c| c.load).sum::<f32>() / cores.len() as f32;

        let mut processes = Vec::new();
        let mut pid = 410;
        for (i, &(app, bundle, count, mb, cpu)) in APPS.iter().enumerate() {
            let mb = mb * grow * (1.0 + 0.02 * self.wave(i as f32));
            for n in 0..count {
                // The first process of an app is the big one.
                let share = if count == 1 {
                    1.0
                } else if n == 0 {
                    0.3
                } else {
                    let k = count as f32 - 1.0;
                    0.7 * 2.0 * (k - (n as f32 - 1.0) - 0.5) / (k * k)
                };
                pid += 7;
                let name = match n {
                    0 => app.to_string(),
                    1 => format!("{app} Helper (GPU)"),
                    2 => format!("{app} Helper"),
                    _ => format!("{app} Helper (Renderer)"),
                };
                let cpu = (cpu * share * (1.0 + 0.5 * self.wave(pid as f32))).max(0.0);
                processes.push(Process {
                    pid,
                    name: name.into(),
                    app: app.into(),
                    bundle: Some(bundle.into()),
                    cpu,
                    mem: (mb * share * MB as f32) as u64,
                    power_mw: Some(cpu * 2100.0),
                    can_quit: true,
                });
            }
        }
        for (i, &(name, mb, cpu, can_quit)) in SYSTEM.iter().enumerate() {
            processes.push(Process {
                pid: if name == "launchd" { 1 } else { 300 + i as i32 * 11 },
                name: name.into(),
                app: name.into(),
                bundle: None,
                cpu: (cpu * (1.0 + 0.4 * self.wave(i as f32 + 40.0))).max(0.0),
                mem: (mb * MB as f32) as u64,
                power_mw: can_quit.then_some(cpu * 1800.0),
                can_quit,
            });
        }

        let t = self.tick as f64;
        Snapshot {
            memory,
            cpu: Cpu { user: total * 0.62, system: total * 0.38, cores, threads: 4543 },
            network: Network {
                down: self.burst(5.0) as f64 * 5.2e6,
                up: self.burst(6.4) as f64 * 9.0e5,
                total_down: 2_410_000_000 + (t * 9e4) as u64,
                total_up: 418_000_000 + (t * 2e4) as u64,
            },
            disk: Disk {
                total: 494_380_000_000,
                free: 58_200_000_000,
                read: self.burst(7.9) as f64 * 2.4e8,
                write: self.burst(8.8) as f64 * 4.1e7,
                total_read: 590_440_000_000,
                total_written: 176_600_000_000,
            },
            gpu: Some(Gpu { name: "Apple M4".into(), load: (0.16 + 0.12 * self.wave(11.0)).clamp(0.01, 1.0) }),
            battery: Some(Battery { level: 0.73, charging: false, plugged_in: false, minutes_left: Some(299) }),
            processes,
        }
    }
}
