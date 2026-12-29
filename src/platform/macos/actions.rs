//! Things that change something: stopping processes, Finder and the clipboard.

use super::identity::{Resolver, outermost_bundle};
use crate::platform::{Icon, Stop};
use objc2::rc::{Retained, autoreleasepool};
use objc2_app_kit::{
    NSApplicationActivationPolicy, NSGraphicsContext, NSImageInterpolation, NSPasteboard, NSPasteboardTypeString,
    NSRunningApplication, NSWorkspace,
};
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use objc2_core_graphics::{
    CGBitmapContextCreate, CGColorSpace, CGImageAlphaInfo, CGImageByteOrderInfo, kCGColorSpaceSRGB,
};
use objc2_foundation::{NSArray, NSString, NSURL};
use std::io;
use std::path::Path;

pub fn stop(pids: &[i32], how: Stop) -> Result<(), String> {
    if pids.contains(&(std::process::id() as i32)) {
        return Err("Headroom can't stop itself.".into());
    }
    if pids.iter().any(|&pid| pid <= 1) {
        return Err("macOS can't run without this process.".into());
    }
    autoreleasepool(|_| match how {
        Stop::Quit => quit(pids),
        Stop::Force => {
            // An app usually has a lower pid than the helpers it started. Going
            // first keeps it from starting replacements.
            let mut pids = pids.to_vec();
            pids.sort_unstable();
            signal_all(pids.into_iter(), libc::SIGKILL)
        }
    })
}

/// Ask apps to quit the way the Dock does, and send everything else a signal.
/// Helpers are left alone when their app is on the list: it brings them down
/// itself, and pulling them out from under it looks like a crash.
fn quit(pids: &[i32]) -> Result<(), String> {
    let mut resolver = Resolver::new();
    let mut apps: Vec<(Retained<NSRunningApplication>, Option<String>)> = Vec::new();
    let mut others: Vec<(i32, Option<String>)> = Vec::new();
    for &pid in pids {
        let path = resolver.path(pid);
        let bundle = path.as_deref().and_then(|path| resolver.bundle(pid, path));
        match NSRunningApplication::runningApplicationWithProcessIdentifier(pid) {
            Some(app) if is_main_app(&app, path.as_deref()) => apps.push((app, bundle)),
            _ => others.push((pid, bundle)),
        }
    }

    let is_covered =
        |bundle: &Option<String>| bundle.is_some() && apps.iter().any(|(_, app_bundle)| app_bundle == bundle);
    let rest = others.iter().filter(|(_, bundle)| !is_covered(bundle));
    let mut result = signal_all(rest.map(|&(pid, _)| pid), libc::SIGTERM);
    for (app, _) in &apps {
        if !app.terminate() && !app.isTerminated() {
            let name = app.localizedName().map_or_else(|| "The app".into(), |n| n.to_string());
            result = result.and(Err(format!("{name} didn't respond. Try force quitting it.")));
        }
    }
    result
}

/// Whether this process can be asked to quit as an app, rather than being one of
/// the helpers that also register with the system.
fn is_main_app(app: &NSRunningApplication, path: Option<&str>) -> bool {
    match app.activationPolicy() {
        NSApplicationActivationPolicy::Regular => true,
        // Menu bar apps have no Dock icon, but then neither do many helpers.
        NSApplicationActivationPolicy::Accessory => path.is_some_and(|path| {
            outermost_bundle(path)
                .and_then(|bundle| path.strip_prefix(bundle)?.strip_prefix("/Contents/MacOS/"))
                .is_some_and(|file| !file.contains('/'))
        }),
        _ => false,
    }
}

/// Signals every process, even after a failure, and reports the first problem.
fn signal_all(pids: impl Iterator<Item = i32>, signal: i32) -> Result<(), String> {
    let mut result = Ok(());
    for pid in pids {
        // SAFETY: `stop` has ruled out the special meanings of zero and below.
        if unsafe { libc::kill(pid, signal) } == 0 {
            continue;
        }
        let error = io::Error::last_os_error();
        let problem = match error.raw_os_error() {
            Some(libc::ESRCH) => continue, // already gone
            Some(libc::EPERM) => {
                let name =
                    Resolver::new().identify(pid).map_or_else(|| format!("Process {pid}"), |p| p.name.to_string());
                format!("{name} belongs to macOS or another user, so it can't be stopped here.")
            }
            _ => format!("Couldn't stop process {pid}: {error}"),
        };
        result = result.and(Err(problem));
    }
    result
}

pub fn icon(bundle: &str, size: u32) -> Option<Icon> {
    if size == 0 || size > 1024 || !Path::new(bundle).exists() {
        return None;
    }
    autoreleasepool(|_| {
        let image = NSWorkspace::sharedWorkspace().iconForFile(&NSString::from_str(bundle));
        let side = size as usize;
        let mut rgba = vec![0u8; side * side * 4];
        // SAFETY: a constant exported by Core Graphics.
        let color_space = CGColorSpace::with_name(Some(unsafe { kCGColorSpaceSRGB }))?;
        {
            // SAFETY: the buffer holds `side` rows of `side * 4` bytes, and nothing
            // draws into the context after this block.
            let context = unsafe {
                CGBitmapContextCreate(
                    rgba.as_mut_ptr().cast(),
                    side,
                    side,
                    8,
                    side * 4,
                    Some(&color_space),
                    CGImageAlphaInfo::PremultipliedLast.0 | CGImageByteOrderInfo::Order32Big.0,
                )
            }?;
            let graphics = NSGraphicsContext::graphicsContextWithCGContext_flipped(&context, false);
            graphics.setImageInterpolation(NSImageInterpolation::High);
            NSGraphicsContext::saveGraphicsState_class();
            NSGraphicsContext::setCurrentContext(Some(&graphics));
            let side = f64::from(size);
            image.drawInRect(CGRect::new(CGPoint::ZERO, CGSize::new(side, side)));
            graphics.flushGraphics();
            NSGraphicsContext::restoreGraphicsState_class();
        }
        unpremultiply(&mut rgba);
        Some(Icon { size, rgba })
    })
}

fn unpremultiply(rgba: &mut [u8]) {
    for pixel in rgba.as_chunks_mut::<4>().0 {
        let alpha = u32::from(pixel[3]);
        if alpha == 0 || alpha == 255 {
            continue;
        }
        for channel in &mut pixel[..3] {
            *channel = ((u32::from(*channel) * 255 + alpha / 2) / alpha).min(255) as u8;
        }
    }
}

pub fn reveal(path: &Path) {
    autoreleasepool(|_| {
        if let Some(url) = NSURL::from_file_path(path) {
            let urls = NSArray::from_retained_slice(&[url]);
            NSWorkspace::sharedWorkspace().activateFileViewerSelectingURLs(&urls);
        }
    });
}

pub fn copy(text: &str) {
    autoreleasepool(|_| {
        let pasteboard = NSPasteboard::generalPasteboard();
        pasteboard.clearContents();
        // SAFETY: a constant exported by AppKit.
        pasteboard.setString_forType(&NSString::from_str(text), unsafe { NSPasteboardTypeString });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_are_restored_from_premultiplied_ones() {
        let mut pixels = [64, 128, 0, 128, 9, 9, 9, 255, 0, 0, 0, 0];
        unpremultiply(&mut pixels);
        assert_eq!(pixels, [128, 255, 0, 128, 9, 9, 9, 255, 0, 0, 0, 0]);
    }
}
