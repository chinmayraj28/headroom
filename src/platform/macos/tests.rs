//! These run against the real machine, so they check plausibility, not values.

use super::*;
use crate::model::{GB, MB, Process};
use crate::platform::Stop;
use std::process::Command;
use std::time::Duration;

fn own_process(snapshot: &Snapshot) -> &Process {
    let pid = std::process::id() as i32;
    snapshot.processes.iter().find(|p| p.pid == pid).expect("own process is listed")
}

/// Processor time used by this process so far, as told by a different API.
fn own_cpu_time() -> Duration {
    // SAFETY: zeroes are a valid `rusage`, and the pointer is good for the call.
    let usage = unsafe {
        let mut usage: libc::rusage = std::mem::zeroed();
        assert_eq!(libc::getrusage(libc::RUSAGE_SELF, &mut usage), 0);
        usage
    };
    let time = |t: libc::timeval| Duration::from_secs(t.tv_sec as u64) + Duration::from_micros(t.tv_usec as u64);
    time(usage.ru_utime) + time(usage.ru_stime)
}

#[test]
fn memory_adds_up() {
    let memory = NativeSource::new().sample(Detail::Glance).memory;
    assert!(memory.total > GB, "{memory:?}");
    assert!(memory.app + memory.wired + memory.compressed <= memory.total, "{memory:?}");
    assert!(memory.used() > 100 * MB, "{memory:?}");
}

#[test]
fn own_process_is_listed() {
    let snapshot = NativeSource::new().sample(Detail::Full);
    let own = own_process(&snapshot);
    assert!((MB..2 * GB).contains(&own.mem), "{own:?}");
    assert_eq!(own.cpu, 0.0, "the first sample has nothing to compare with");
    assert!(!own.can_quit);
    assert!(!own.name.is_empty());
}

#[test]
fn processes_of_other_users_have_figures() {
    let snapshot = NativeSource::new().sample(Detail::Full);
    let launchd = snapshot.processes.iter().find(|p| p.pid == 1).expect("launchd is listed");
    assert_eq!(&*launchd.name, "launchd");
    assert!(launchd.mem > MB, "{launchd:?}");
    assert!(!launchd.can_quit);
}

/// Processor times come in units that only equal nanoseconds on Intel.
#[test]
fn a_busy_thread_shows_up() {
    let mut source = NativeSource::new();
    source.sample(Detail::Full);
    let (time, start) = (own_cpu_time(), Instant::now());
    while start.elapsed() < Duration::from_millis(300) {
        std::hint::spin_loop();
    }
    let snapshot = source.sample(Detail::Full);
    let expected = (own_cpu_time() - time).as_secs_f32() / start.elapsed().as_secs_f32();
    let cpu = own_process(&snapshot).cpu;
    assert!(cpu > 0.3, "{cpu}");
    // Other tests run at the same time, so compare rather than set a maximum.
    assert!((0.5..2.0).contains(&(cpu / expected)), "{cpu}, but getrusage says {expected}");
    assert!(snapshot.cpu.total() > 0.0);
    assert!(snapshot.cpu.cores.iter().all(|core| (0.0..=1.0).contains(&core.load)));
}

#[test]
fn every_core_is_listed() {
    let cpu = NativeSource::new().sample(Detail::Full).cpu;
    let expected = std::thread::available_parallelism().unwrap().get();
    assert_eq!(cpu.cores.len(), expected);
    assert!(cpu.threads as usize > expected);
}

#[test]
fn disk_has_a_size() {
    let disk = NativeSource::new().sample(Detail::Full).disk;
    assert!(disk.total > disk.free, "{disk:?}");
    assert!(disk.free > 0, "{disk:?}");
}

#[test]
fn stops_a_process() {
    for how in [Stop::Quit, Stop::Force] {
        let mut child = Command::new("/bin/sleep").arg("60").spawn().unwrap();
        stop(&[child.id() as i32], how).unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        while child.try_wait().unwrap().is_none() {
            assert!(Instant::now() < deadline, "still running after {how:?}");
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

#[test]
fn refuses_to_stop_what_it_must_not() {
    for pid in [-1, 0, 1, std::process::id() as i32] {
        assert!(stop(&[pid], Stop::Force).is_err(), "{pid}");
    }
}

#[test]
fn draws_an_icon() {
    let finder = "/System/Library/CoreServices/Finder.app";
    let icon = icon(finder, 32).expect("Finder has an icon");
    assert_eq!(icon.rgba.len(), 32 * 32 * 4);
    assert!(icon.rgba.as_chunks::<4>().0.iter().any(|pixel| pixel[3] == 255));
    assert!(super::icon("/no/such.app", 32).is_none());
}
