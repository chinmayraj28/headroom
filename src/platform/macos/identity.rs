//! Who a process is: its name, its owner and the app it belongs to.

use super::ffi;
use std::ffi::{CStr, c_int, c_void};
use std::mem::{size_of, transmute};
use std::sync::Arc;

/// Processes that take the session down, or come straight back, when stopped.
/// Only honoured for programs that ship with macOS, see [`is_essential`].
const ESSENTIAL: &[&str] = &[
    "ControlCenter",
    "Dock",
    "Finder",
    "NotificationCenter",
    "SystemUIServer",
    "UserEventAgent",
    "WallpaperAgent",
    "WindowManager",
    "WindowServer",
    "cfprefsd",
    "coreaudiod",
    "distnoted",
    "kernel_task",
    "launchd",
    "launchservicesd",
    "loginwindow",
    "lsd",
    "opendirectoryd",
    "pboard",
    "runningboardd",
    "secd",
    "talagent",
    "tccd",
    "trustd",
    "usernoted",
];

/// Facts that hold for as long as a process runs the same program.
pub struct Identity {
    pub name: Arc<str>,
    pub app: Arc<str>,
    pub bundle: Option<Arc<str>>,
    pub uid: libc::uid_t,
    pub essential: bool,
}

type ResponsiblePid = unsafe extern "C" fn(c_int) -> c_int;

/// Looks processes up, reusing one path buffer.
pub struct Resolver {
    path: Vec<u8>,
    responsible_pid: Option<ResponsiblePid>,
}

impl Resolver {
    pub fn new() -> Resolver {
        // Not in any header, but it is how macOS itself decides which app a
        // helper is acting for. Do without if it ever goes away.
        // SAFETY: a null result becomes None, and the signature is the known one.
        let responsible_pid = unsafe {
            transmute::<*mut c_void, Option<ResponsiblePid>>(libc::dlsym(
                libc::RTLD_DEFAULT,
                c"responsibility_get_pid_responsible_for_pid".as_ptr(),
            ))
        };
        Resolver { path: vec![0; ffi::PROC_PIDPATHINFO_MAXSIZE], responsible_pid }
    }

    /// `None` if there is no such process, or it has exited.
    pub fn identify(&mut self, pid: i32) -> Option<Identity> {
        let info = short_info(pid)?;
        let path = self.path(pid);
        let name: Arc<str> = path.as_deref().and_then(name_from_path).map_or_else(|| command_name(&info), Into::into);
        let essential = is_essential(&name, path.as_deref());
        let bundle = path.and_then(|path| self.bundle(pid, &path));
        Some(Identity {
            app: bundle.as_deref().map_or_else(|| name.clone(), app_name),
            name,
            bundle: bundle.map(Into::into),
            uid: info.pbsi_uid,
            essential,
        })
    }

    pub fn path(&mut self, pid: i32) -> Option<String> {
        // SAFETY: the size is that of the buffer.
        let len = unsafe { ffi::proc_pidpath(pid, self.path.as_mut_ptr().cast(), self.path.len() as u32) };
        let path = self.path.get(..usize::try_from(len).ok()?)?;
        (!path.is_empty()).then(|| String::from_utf8_lossy(path).into_owned())
    }

    /// The app that a process at `path` belongs to.
    ///
    /// XPC services and extensions often live outside the app they work for:
    /// every Safari tab is a `com.apple.WebKit.WebContent` inside WebKit. Those
    /// are credited to the app responsible for them. Other programs are not,
    /// because a terminal is responsible for everything started from its shells
    /// and would swallow the lot.
    pub fn bundle(&mut self, pid: i32, path: &str) -> Option<String> {
        if let Some(bundle) = outermost_bundle(path) {
            return Some(bundle.to_owned());
        }
        if !path.contains(".xpc/") && !path.contains(".appex/") {
            return None;
        }
        // SAFETY: takes any pid and returns another, or a negative error.
        let owner = unsafe { self.responsible_pid?(pid) };
        if owner <= 1 || owner == pid {
            return None;
        }
        let path = self.path(owner)?;
        outermost_bundle(&path).map(str::to_owned)
    }
}

fn short_info(pid: i32) -> Option<libc::proc_bsdshortinfo> {
    const SIZE: c_int = size_of::<libc::proc_bsdshortinfo>() as c_int;
    // SAFETY: the struct is plain integers and characters, so zeroes are valid,
    // and the size passed is its own.
    unsafe {
        let mut info: libc::proc_bsdshortinfo = std::mem::zeroed();
        let written = ffi::proc_pidinfo(pid, ffi::PROC_PIDT_SHORTBSDINFO, 0, (&raw mut info).cast(), SIZE);
        (written == SIZE).then_some(info)
    }
}

/// The kernel's own name for a process, at most 15 characters.
fn command_name(info: &libc::proc_bsdshortinfo) -> Arc<str> {
    let bytes = info.pbsi_comm.map(|c| c as u8);
    match CStr::from_bytes_until_nul(&bytes) {
        Ok(name) => name.to_string_lossy().into(),
        Err(_) => String::from_utf8_lossy(&bytes).into(),
    }
}

/// The file name, unless that is a bare version number: tools that update
/// themselves like to install as `tool/versions/1.2.3`.
fn name_from_path(path: &str) -> Option<&str> {
    let has_letters = |part: &&str| part.contains(char::is_alphabetic);
    let mut parts = path.rsplit('/');
    let file = parts.next().filter(|name| !name.is_empty())?;
    if has_letters(&file) {
        return Some(file);
    }
    let folder = parts.filter(has_letters).find(|&part| part != "versions" && part != "bin");
    Some(folder.unwrap_or(file))
}

/// "/Applications/A.app/Contents/Helpers/B.app/Contents/MacOS/B" is part of
/// "/Applications/A.app". A folder that merely has a name ending in `.app`,
/// such as a checkout of a website, does not count.
pub fn outermost_bundle(path: &str) -> Option<&str> {
    path.match_indices(".app/").find_map(|(at, suffix)| {
        let inside = &path[at + suffix.len()..];
        let is_bundle = inside.starts_with("Contents/")
            || inside.starts_with("Wrapper/") // iPhone and iPad apps
            || !inside.contains('/'); // apps in the iOS Simulator
        is_bundle.then(|| &path[..at + ".app".len()])
    })
}

fn app_name(bundle: &str) -> Arc<str> {
    let folder = bundle.rsplit('/').next().unwrap_or(bundle);
    folder.strip_suffix(".app").unwrap_or(folder).into()
}

/// Whether macOS needs this process to keep the session going.
fn is_essential(name: &str, path: Option<&str>) -> bool {
    let from_apple = path.is_none_or(|path| {
        ["/System/", "/usr/libexec/", "/usr/sbin/", "/sbin/"].iter().any(|folder| path.starts_with(folder))
    });
    from_apple && ESSENTIAL.contains(&name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_outermost_bundle() {
        let helper = "/Applications/Google Chrome.app/Contents/Frameworks/Google Chrome \
                      Framework.framework/Versions/1/Helpers/Google Chrome Helper.app/Contents/\
                      MacOS/Google Chrome Helper";
        assert_eq!(outermost_bundle(helper), Some("/Applications/Google Chrome.app"));
        assert_eq!(app_name("/Applications/Google Chrome.app").as_ref(), "Google Chrome");
        assert_eq!(outermost_bundle("/Users/me/my.app/node_modules/.bin/esbuild"), None);
        assert_eq!(outermost_bundle("/opt/homebrew/bin/node"), None);
    }

    #[test]
    fn names_come_from_the_path() {
        assert_eq!(name_from_path("/opt/homebrew/bin/node"), Some("node"));
        assert_eq!(name_from_path("/Users/me/.local/share/tool/versions/2.1.3"), Some("tool"));
        assert_eq!(name_from_path("/1/2"), Some("2"));
    }

    #[test]
    fn only_apples_dock_is_essential() {
        let dock = "/System/Library/CoreServices/Dock.app/Contents/MacOS/Dock";
        assert!(is_essential("Dock", Some(dock)));
        assert!(!is_essential("Dock", Some("/Applications/Dock.app/Contents/MacOS/Dock")));
    }
}
