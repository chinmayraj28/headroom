//! Is a file a program for this computer?

use super::tools;
use std::path::Path;
use std::time::Duration;

/// The start of a file, enough for the headers below.
#[cfg(not(target_os = "macos"))]
pub fn head(path: &Path) -> Vec<u8> {
    use std::io::Read;
    let mut head = Vec::new();
    if let Ok(file) = std::fs::File::open(path) {
        let _ = file.take(4096).read_to_end(&mut head);
    }
    head
}

/// A little-endian number at `at`.
#[cfg(any(not(target_os = "macos"), test))]
fn number<const N: usize>(bytes: &[u8], at: usize) -> Option<u32> {
    let bytes = bytes.get(at..at.checked_add(N)?)?;
    Some(bytes.iter().rev().fold(0, |n, b| n << 8 | u32::from(*b)))
}

/// A 64-bit Linux program for `arch`.
#[cfg(any(target_os = "linux", test))]
pub fn is_elf(head: &[u8], arch: &str) -> bool {
    let machine = match arch {
        "x86_64" => 0x3e,
        "aarch64" => 0xb7,
        _ => return false,
    };
    // 64-bit, little-endian; executable or position-independent.
    head.starts_with(b"\x7fELF\x02\x01")
        && matches!(number::<2>(head, 16), Some(2 | 3))
        && number::<2>(head, 18) == Some(machine)
}

/// An AppImage is a program with a mark in an unused part of its header.
#[cfg(any(target_os = "linux", test))]
pub fn is_app_image(head: &[u8], arch: &str) -> bool {
    is_elf(head, arch) && head.get(8..11) == Some(b"AI\x02")
}

/// A 64-bit Windows program for `arch`.
#[cfg(any(windows, test))]
pub fn is_exe(head: &[u8], arch: &str) -> bool {
    let machine = match arch {
        "x86_64" => 0x8664,
        "aarch64" => 0xaa64,
        _ => return false,
    };
    const PROGRAM: u32 = 0x0002;
    const LIBRARY: u32 = 0x2000;
    let Some(pe) = number::<4>(head, 0x3c).map(|at| at as usize).filter(|_| head.starts_with(b"MZ")) else {
        return false;
    };
    head.get(pe..).is_some_and(|h| h.starts_with(b"PE\0\0"))
        && number::<2>(head, pe + 4) == Some(machine)
        && number::<2>(head, pe + 22).is_some_and(|flags| flags & (PROGRAM | LIBRARY) == PROGRAM)
}

/// Start it once, just to have it say its version. This finds out about a system that is
/// too old for it, or a missing library, while the working version is still in place.
pub fn starts(program: &Path, version: &str) -> Result<(), String> {
    let printed = tools::output(tools::command(program).arg("--version"), Duration::from_secs(30));
    let printed = printed.ok_or("The new version doesn't run on this computer, so nothing was changed.")?;
    // A program without a console may have nowhere to print to.
    if !printed.trim().is_empty() && printed.split_whitespace().last() != Some(version) {
        return Err("The download isn't the version it should be, so it wasn't used.".into());
    }
    Ok(())
}
