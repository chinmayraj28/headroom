//! `headroom --probe`: one reading as plain text, for bug reports and CI.

use headroom::model::{CoreKind, GB, Health, KB, MB, Snapshot, group_apps};
use headroom::platform::{self, Detail};
use std::fmt::Write;
use std::time::{Duration, Instant};

/// Rates need two readings, so this takes about a second.
pub fn run() -> String {
    let mut source = platform::source();
    source.sample(Detail::Full);
    std::thread::sleep(Duration::from_secs(1));
    let start = Instant::now();
    let snapshot = source.sample(Detail::Full);
    let took = start.elapsed();

    let mut out = format!("Headroom {}\n\n", env!("CARGO_PKG_VERSION"));
    // Writing to a String cannot fail.
    let _ = describe(&mut out, &snapshot);
    let _ = writeln!(out, "\nReading took {:.1} ms", took.as_secs_f64() * 1e3);
    out
}

fn describe(out: &mut String, s: &Snapshot) -> std::fmt::Result {
    let m = &s.memory;
    writeln!(
        out,
        "Memory    {} of {} used ({:.0}%), {}",
        size(m.used()),
        size(m.total),
        m.used_fraction() * 100.0,
        Health::of(m).word(),
    )?;
    writeln!(
        out,
        "          app {}, wired {}, compressed {}, cached {}",
        size(m.app),
        size(m.wired),
        size(m.compressed),
        size(m.cached),
    )?;
    writeln!(out, "          swap {}, pressure {:?}", size(m.swap_used), m.pressure)?;

    let count = |kind| s.cpu.cores.iter().filter(|c| c.kind == kind).count();
    writeln!(
        out,
        "CPU       {:.0}% ({:.0}% user, {:.0}% system), {} performance + {} efficiency cores, {} threads",
        s.cpu.total() * 100.0,
        s.cpu.user * 100.0,
        s.cpu.system * 100.0,
        count(CoreKind::Performance),
        count(CoreKind::Efficiency),
        s.cpu.threads,
    )?;
    match &s.gpu {
        Some(gpu) => writeln!(out, "GPU       {:.0}%, {}", gpu.load * 100.0, gpu.name)?,
        None => writeln!(out, "GPU       not available")?,
    }
    let d = &s.disk;
    writeln!(
        out,
        "Disk      {} free of {}, read {}/s, write {}/s",
        size(d.free),
        size(d.total),
        size(d.read as u64),
        size(d.write as u64),
    )?;
    let n = &s.network;
    writeln!(out, "Network   down {}/s, up {}/s", size(n.down as u64), size(n.up as u64))?;
    match &s.battery {
        Some(b) => writeln!(
            out,
            "Battery   {:.0}%, {}",
            b.level * 100.0,
            match (b.charging, b.plugged_in) {
                (true, _) => "charging",
                (false, true) => "plugged in",
                (false, false) => "on battery",
            },
        )?,
        None => writeln!(out, "Battery   none")?,
    }

    let apps = group_apps(&s.processes);
    writeln!(out, "\n{} processes in {} apps, largest first:", s.processes.len(), apps.len())?;
    for app in apps.iter().take(12) {
        writeln!(out, "{:>9}  {:>5.1}% cpu  {} ({})", size(app.mem), app.cpu * 100.0, app.name, app.pids.len(),)?;
    }
    Ok(())
}

fn size(bytes: u64) -> String {
    let b = bytes as f64;
    match bytes {
        GB.. => format!("{:.1} GB", b / GB as f64),
        MB.. => format!("{:.0} MB", b / MB as f64),
        KB.. => format!("{:.0} KB", b / KB as f64),
        _ => format!("{bytes} B"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes() {
        assert_eq!(size(12), "12 B");
        assert_eq!(size(3 * KB), "3 KB");
        assert_eq!(size(250 * MB), "250 MB");
        assert_eq!(size(16 * GB), "16.0 GB");
    }

    #[test]
    fn describes_an_empty_snapshot() {
        let mut out = String::new();
        describe(&mut out, &Snapshot::default()).unwrap();
        assert!(out.contains("GPU       not available"));
        assert!(out.contains("0 processes in 0 apps"));
    }
}
