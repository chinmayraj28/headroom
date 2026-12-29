//! These run against the real machine, so they check plausibility, not values.

use super::*;
use crate::model::{GB, MB, Process, group_apps};
use crate::platform::Stop;
use std::process::Command;
use std::time::Duration;
use windows_sys::Win32::Foundation::FILETIME;
use windows_sys::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};

fn own_process(snapshot: &Snapshot) -> &Process {
    let pid = std::process::id() as i32;
    snapshot.processes.iter().find(|p| p.pid == pid).expect("own process is listed")
}

/// Processor time used by this process so far, as told by a different API.
fn own_cpu_time() -> Duration {
    let mut times = [FILETIME::default(); 4];
    let [created, exited, kernel, user] = &mut times;
    // SAFETY: valid out pointers.
    assert!(unsafe { GetProcessTimes(GetCurrentProcess(), created, exited, kernel, user) } != 0);
    let time =
        |t: FILETIME| Duration::from_nanos((u64::from(t.dwHighDateTime) << 32 | u64::from(t.dwLowDateTime)) * 100);
    time(times[2]) + time(times[3])
}

fn windows() -> String {
    identity::windows_folder()
}

/// Something that keeps running, and has no window.
fn spawn_ping() -> std::process::Child {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    Command::new("ping")
        .args(["-n", "60", "127.0.0.1"])
        .stdout(std::process::Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .unwrap()
}

#[test]
fn memory_adds_up() {
    let memory = NativeSource::new().sample(Detail::Glance).memory;
    assert!(memory.total > GB, "{memory:?}");
    assert!(memory.app + memory.wired + memory.compressed + memory.cached <= memory.total, "{memory:?}");
    assert!(memory.used() > 100 * MB, "{memory:?}");
    assert!(memory.wired > 0 && memory.cached > 0, "{memory:?}");
}

#[test]
fn own_process_is_listed() {
    let snapshot = NativeSource::new().sample(Detail::Full);
    let own = own_process(&snapshot);
    assert!((MB / 2..2 * GB).contains(&own.mem), "{own:?}");
    assert_eq!(own.cpu, 0.0, "the first sample has nothing to compare with");
    assert!(!own.can_quit);
    let program = std::env::current_exe().unwrap();
    let bundle = own.bundle.as_deref().expect("a program has a path");
    assert!(bundle.eq_ignore_ascii_case(&program.to_string_lossy()), "{own:?}");
    assert!(!own.app.is_empty() && !own.app.ends_with(".exe"), "{own:?}");
}

#[test]
fn parts_of_windows_are_listed_but_left_alone() {
    let snapshot = NativeSource::new().sample(Detail::Full);
    let find = |name: &str| snapshot.processes.iter().filter(|p| p.name.eq_ignore_ascii_case(name)).collect::<Vec<_>>();
    assert_eq!(find("System").len(), 1);
    for name in ["System", "csrss.exe", "services.exe", "lsass.exe", "svchost.exe"] {
        let found = find(name);
        assert!(!found.is_empty(), "{name} is listed");
        assert!(found.iter().all(|p| !p.can_quit), "{found:?}");
    }
    assert!(find("svchost.exe").iter().all(|p| &*p.app == "Service Host" && p.mem > 0));
    let hosts = group_apps(&snapshot.processes).into_iter().filter(|g| &*g.name == "Service Host");
    assert_eq!(hosts.count(), 1);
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
    assert!((0.5..2.0).contains(&(cpu / expected)), "{cpu}, but GetProcessTimes says {expected}");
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
    assert!(disk.total_read > 0, "{disk:?}");
}

#[test]
fn network_counts_from_the_start() {
    let mut source = NativeSource::new();
    let first = source.sample(Detail::Full).network;
    assert_eq!((first.down, first.up), (0.0, 0.0));
    let second = source.sample(Detail::Full).network;
    assert!(second.total_down >= first.total_down && second.total_up >= first.total_up);
}

#[test]
fn force_stops_a_process() {
    let mut child = spawn_ping();
    let pid = child.id() as i32;
    let listed = NativeSource::new().sample(Detail::Full).processes;
    assert!(listed.iter().any(|p| p.pid == pid && p.can_quit), "ours to stop");

    // It has no window, so there is nothing to ask.
    let reason = stop(&[pid], Stop::Quit).unwrap_err();
    assert!(reason.contains("force quit"), "{reason}");
    assert!(child.try_wait().unwrap().is_none());

    stop(&[pid], Stop::Force).unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    while child.try_wait().unwrap().is_none() {
        assert!(Instant::now() < deadline, "still running");
        std::thread::sleep(Duration::from_millis(20));
    }
    // Stopping what is already gone is not a problem.
    stop(&[pid], Stop::Force).unwrap();
}

#[test]
fn refuses_to_stop_what_it_must_not() {
    for pid in [-1, 0, 4, std::process::id() as i32] {
        assert!(stop(&[pid], Stop::Force).is_err(), "{pid}");
    }
    // Quitting politely, in case this ever fails.
    let snapshot = NativeSource::new().sample(Detail::Full);
    for name in ["explorer.exe", "csrss.exe", "winlogon.exe", "svchost.exe"] {
        for p in snapshot.processes.iter().filter(|p| p.name.eq_ignore_ascii_case(name)) {
            assert!(stop(&[p.pid], Stop::Quit).is_err(), "{p:?}");
        }
    }
}

#[test]
fn draws_an_icon() {
    let explorer = format!(r"{}\explorer.exe", windows());
    for size in [16, 32, 64] {
        let icon = icon(&explorer, size).expect("Explorer has an icon");
        assert_eq!(icon.rgba.len(), (size * size * 4) as usize);
        assert!(icon.rgba.as_chunks::<4>().0.iter().any(|pixel| pixel[3] == 255));
        assert!(icon.rgba.as_chunks::<4>().0.iter().any(|pixel| pixel[3] == 0), "the corners are clear");
    }
    assert!(super::icon(r"C:\no\such.exe", 32).is_none());
}

/// Every package that comes with Windows and has a picture should show it.
#[test]
fn packages_have_names_and_icons() {
    let Ok(folders) = std::fs::read_dir(format!(r"{}\SystemApps", windows())) else {
        return; // Windows Server without a desktop
    };
    let folders: Vec<_> = folders.flatten().map(|f| f.path().to_string_lossy().into_owned()).collect();
    let manifests: Vec<_> = folders.iter().filter_map(|f| package::Manifest::read(f)).collect();
    if manifests.is_empty() {
        return;
    }
    assert!(manifests.iter().any(|m| !m.programs().is_empty()));
    assert!(manifests.iter().filter_map(|m| m.display_name()).any(|name| !name.contains("ms-resource")));
    assert!(folders.iter().any(|folder| icon(folder, 32).is_some()));
}

#[test]
fn handles_are_closed() {
    use windows_sys::Win32::System::Threading::GetProcessHandleCount;
    let count = || {
        let mut count = 0;
        // SAFETY: a valid out pointer.
        unsafe { GetProcessHandleCount(GetCurrentProcess(), &mut count) };
        count
    };
    // The first time, Windows opens a few things that it keeps.
    NativeSource::new().sample(Detail::Full);
    let before = count();
    for _ in 0..20 {
        NativeSource::new().sample(Detail::Full);
    }
    // Every process is opened each time, so a leak would mean thousands. Other
    // tests come and go meanwhile.
    assert!(count() < before + 200, "{before}, then {}", count());
}
