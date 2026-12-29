//! These run against the real machine, so they check plausibility, not values.

use super::*;
use crate::model::{GB, MB, Process};
use crate::platform::Stop;
use std::process::{Child, Command};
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

fn sleeper() -> Child {
    Command::new("sleep").arg("60").spawn().unwrap()
}

fn wait_for_end(child: &mut Child) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while child.try_wait().unwrap().is_none() {
        assert!(Instant::now() < deadline, "still running");
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn memory_adds_up() {
    let snapshot = NativeSource::new().sample(Detail::Glance);
    let memory = snapshot.memory;
    assert!(memory.total > GB / 2, "{memory:?}");
    assert!(memory.app + memory.wired + memory.compressed <= memory.total, "{memory:?}");
    assert!(memory.used() + memory.cached <= memory.total, "{memory:?}");
    assert!(memory.used() > 50 * MB, "{memory:?}");
    assert!(memory.wired > MB, "{memory:?}");
    assert!(snapshot.processes.is_empty());
}

#[test]
fn own_process_is_listed() {
    let ballast = std::hint::black_box(vec![1u8; 50 * MB as usize]);
    let snapshot = NativeSource::new().sample(Detail::Full);
    let own = own_process(&snapshot);
    assert!((50 * MB..2 * GB).contains(&own.mem), "{own:?}");
    assert_eq!(own.cpu, 0.0, "the first sample has nothing to compare with");
    assert!(!own.can_quit);
    assert!(own.name.starts_with("headroom"), "{own:?}");
    drop(ballast);
}

#[test]
fn growth_shows_at_once() {
    let mut source = NativeSource::new();
    source.sample(Detail::Full);
    let before = own_process(&source.sample(Detail::Full)).mem;
    let ballast = std::hint::black_box(vec![1u8; 100 * MB as usize]);
    let after = own_process(&source.sample(Detail::Full)).mem;
    // Other tests come and go in the meantime.
    assert!(after > before + 40 * MB, "{before} and then {after}");
    drop(ballast);
}

#[test]
fn the_first_process_is_off_limits() {
    let snapshot = NativeSource::new().sample(Detail::Full);
    let first = snapshot.processes.iter().find(|p| p.pid == 1).expect("the first process is listed");
    assert!(!first.can_quit && !first.name.is_empty(), "{first:?}");
    // Threads of the kernel are not programs.
    assert!(snapshot.processes.iter().all(|p| &*p.name != "kthreadd"));
}

#[test]
fn a_busy_thread_shows_up() {
    let mut source = NativeSource::new();
    source.sample(Detail::Full);
    let (time, start) = (own_cpu_time(), Instant::now());
    while start.elapsed() < Duration::from_millis(500) {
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
    // This process may be confined to fewer cores than there are.
    let expected = std::thread::available_parallelism().unwrap().get();
    assert!(cpu.cores.len() >= expected, "{cpu:?}");
    assert!(cpu.threads as usize > expected, "{cpu:?}");
}

#[test]
fn disk_has_a_size() {
    let disk = NativeSource::new().sample(Detail::Full).disk;
    assert!(disk.total > disk.free, "{disk:?}");
}

#[test]
fn stops_a_process() {
    for how in [Stop::Quit, Stop::Force] {
        let mut child = sleeper();
        stop(&[child.id() as i32], how).unwrap();
        wait_for_end(&mut child);
        // It takes no further notice of processes that are gone.
        stop(&[child.id() as i32], how).unwrap();
    }
    let mut children = [sleeper(), sleeper()];
    stop(&children.each_ref().map(|child| child.id() as i32), Stop::Quit).unwrap();
    children.iter_mut().for_each(wait_for_end);
}

#[test]
fn refuses_to_stop_what_it_must_not() {
    for pid in [-1, 0, 1, std::process::id() as i32] {
        assert!(stop(&[pid], Stop::Force).is_err(), "{pid}");
    }
}

/// `cargo test --release --lib -- --ignored --nocapture cost_of_a_reading`
#[test]
#[ignore = "a measurement, not a test"]
fn cost_of_a_reading() {
    let mut children: Vec<Child> = (0..500).map(|_| sleeper()).collect();
    std::thread::sleep(Duration::from_millis(500));
    let mut source = NativeSource::new();
    let mut time = |detail| {
        let start = Instant::now();
        let snapshot = source.sample(detail);
        (start.elapsed(), snapshot.processes.len())
    };
    println!("first:  {:?}", time(Detail::Full));
    let mut full: Vec<_> = (0..50).map(|_| time(Detail::Full)).collect();
    full.sort();
    println!("full:   {:?}", full[full.len() / 2]);
    let mut glance: Vec<_> = (0..50).map(|_| time(Detail::Glance)).collect();
    glance.sort();
    println!("glance: {:?}", glance[glance.len() / 2]);
    for child in &mut children {
        let _ = child.kill();
        let _ = child.wait();
    }
}
