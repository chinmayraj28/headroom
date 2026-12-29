//! Who a process is: its name, its owner and the app it belongs to.

use super::nt::{self, Listed};
use super::package::{self, Manifest};
use super::text::{file_name, narrow, stem, strip_prefix, wide, within};
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::ptr;
use std::slice;
use std::sync::Arc;
use windows_sys::Win32::Foundation::HANDLE;
use windows_sys::Win32::Security::{GetLengthSid, GetTokenInformation, TOKEN_QUERY, TOKEN_USER, TokenUser};
use windows_sys::Win32::Storage::FileSystem::{
    GetFileVersionInfoSizeW, GetFileVersionInfoW, GetLogicalDrives, QueryDosDeviceW, VerQueryValueW,
};
use windows_sys::Win32::System::SystemInformation::GetSystemWindowsDirectoryW;
use windows_sys::Win32::System::Threading::{
    GetCurrentProcess, OpenProcess, OpenProcessToken, PROCESS_ACCESS_RIGHTS, PROCESS_QUERY_LIMITED_INFORMATION,
    PROCESS_TERMINATE, QueryFullProcessImageNameW,
};

/// Programs that take the session down, or come straight back, when stopped.
/// Only honoured for those that ship with Windows, see [`is_essential`].
const ESSENTIAL: &[&str] = &[
    "ApplicationFrameHost",
    "LogonUI",
    "LsaIso",
    "RuntimeBroker",
    "SearchHost",
    "ShellExperienceHost",
    "ShellHost",
    "StartMenuExperienceHost",
    "TextInputHost",
    "WUDFHost",
    "audiodg",
    "csrss",
    "ctfmon",
    "dwm",
    "explorer",
    "fontdrvhost",
    "lsass",
    "services",
    "sihost",
    "smss",
    "svchost",
    "taskhostw",
    "userinit",
    "wininit",
    "winlogon",
];

/// Facts that hold for as long as a process runs.
pub struct Identity {
    /// The name of the app for its main process, the file name for all others.
    pub name: Arc<str>,
    pub app: Arc<App>,
    pub can_quit: bool,
    file: Box<str>,
}

/// Shared by all processes of an app, so belonging together is being the same one.
pub struct App {
    pub name: Arc<str>,
    /// The program that is the app or, for one that comes as a package, its folder.
    pub bundle: Option<Arc<str>>,
    home: Home,
}

/// Where an app lives, which decides what else belongs to it.
enum Home {
    /// The kernel's own processes have no program.
    Nowhere,
    /// Parts of Windows sit side by side in one folder without being one app.
    Windows,
    Folder(Box<str>),
    /// With the names of its main programs.
    Package(Vec<String>),
}

pub struct Resolver {
    own_pid: i32,
    own_user: Option<UserId>,
    windows: Box<str>,
    drives: Drives,
}

impl Resolver {
    pub fn new() -> Resolver {
        Resolver {
            own_pid: std::process::id() as i32,
            // SAFETY: always succeeds, and needs no closing.
            own_user: user_of(unsafe { GetCurrentProcess() }),
            windows: windows_folder().into(),
            drives: Drives::default(),
        }
    }

    /// `apps` are those of all processes known so far.
    pub fn identify<'a>(
        &mut self,
        process: &Listed,
        parent: Option<&Identity>,
        apps: impl Iterator<Item = &'a Arc<App>>,
    ) -> Identity {
        let handle = open(process.pid, PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_TERMINATE);
        // Being allowed to end it is what matters: another user's processes, and
        // our own when run as administrator, are out of reach.
        let is_ours = handle.as_ref().is_some_and(|h| self.own_user.is_some() && user_of(raw(h)) == self.own_user);
        let handle = handle.or_else(|| open(process.pid, PROCESS_QUERY_LIMITED_INFORMATION));
        let path = handle.as_ref().and_then(program).or_else(|| self.drives.program(process.pid));

        let file: Box<str> = match &path {
            Some(path) => file_name(path).into(),
            None => match String::from_utf16_lossy(process.name).as_str() {
                "MemCompression" => "Memory Compression".into(),
                "" => format!("Process {}", process.pid).into(),
                name => name.into(),
            },
        };
        let can_quit = is_ours
            && process.pid > 4
            && process.pid != self.own_pid
            && !is_essential(&file, path.as_deref(), &self.windows);

        let Some(path) = path else {
            let name: Arc<str> = file.as_ref().into();
            let app = App { name: name.clone(), bundle: None, home: Home::Nowhere };
            return Identity { name, app: Arc::new(app), can_quit, file };
        };
        let app = match parent {
            Some(parent) if belongs_to(&path, parent) => parent.app.clone(),
            _ => self.app_of(&path, apps),
        };
        let started_itself = parent.is_some_and(|parent| Arc::ptr_eq(&parent.app, &app));
        let is_main = match &app.home {
            Home::Nowhere | Home::Windows => false,
            Home::Folder(_) => !started_itself && app.bundle.as_ref().is_some_and(|b| b.eq_ignore_ascii_case(&path)),
            Home::Package(programs) => !started_itself && programs.iter().any(|p| p.eq_ignore_ascii_case(&file)),
        };
        Identity { name: if is_main { app.name.clone() } else { file.as_ref().into() }, app, can_quit, file }
    }

    /// The app that a program is, or that its package holds.
    fn app_of<'a>(&self, path: &str, mut apps: impl Iterator<Item = &'a Arc<App>>) -> Arc<App> {
        let package = package::folder(path);
        let bundle = package.unwrap_or(path);
        if let Some(app) = apps.find(|app| app.bundle.as_ref().is_some_and(|b| b.eq_ignore_ascii_case(bundle))) {
            return app.clone();
        }

        let manifest = package.and_then(Manifest::read);
        let own_name = || match description(path) {
            _ if file_name(path).eq_ignore_ascii_case("svchost.exe") => "Service Host".into(),
            Some(name) => name,
            None => stem(file_name(path)).to_owned(),
        };
        Arc::new(App {
            name: manifest.as_ref().and_then(Manifest::display_name).unwrap_or_else(own_name).into(),
            bundle: Some(bundle.into()),
            home: match (package, app_folder(path)) {
                (Some(_), _) => {
                    let programs = manifest.map(|m| m.programs()).filter(|programs| !programs.is_empty());
                    Home::Package(programs.unwrap_or_else(|| vec![file_name(path).to_owned()]))
                }
                (None, Some(folder)) if within(path, &self.windows).is_none() => Home::Folder(folder.into()),
                _ => Home::Windows,
            },
        })
    }
}

/// Whether a program is a helper of the app that started it.
///
/// Being started by an app is not enough: editors and terminals start all kinds
/// of programs. It also has to be installed along with it.
fn belongs_to(path: &str, parent: &Identity) -> bool {
    if parent.app.bundle.is_none() || parent.file.eq_ignore_ascii_case("svchost.exe") {
        return false;
    }
    // WebView is a browser that apps borrow to show their own pages.
    if file_name(path).eq_ignore_ascii_case("msedgewebview2.exe") {
        return true;
    }
    match &parent.app.home {
        // Steam keeps games in its own folder, but they are apps too.
        Home::Folder(folder) => {
            within(path, folder).is_some_and(|rest| strip_prefix(rest, r"steamapps\common\").is_none())
        }
        _ => false,
    }
}

/// The folder an app is installed in, judging by its main program.
fn app_folder(program: &str) -> Option<&str> {
    const INNER: &[&str] = &["bin", "bin32", "bin64", "binaries", "win32", "win64", "x64", "x86", "arm64"];
    let mut folder = program.rsplit_once('\\')?.0;
    while let Some((outer, name)) = folder.rsplit_once('\\') {
        if !INNER.iter().any(|inner| inner.eq_ignore_ascii_case(name)) {
            return Some(folder);
        }
        folder = outer;
    }
    // Everything on the drive is in there.
    None
}

/// Whether Windows needs this process to keep the session going.
pub fn is_essential(file: &str, path: Option<&str>, windows: &str) -> bool {
    // Only the kernel's processes, such as "Registry", have no program at all.
    // Where Windows won't tell, better safe than sorry.
    path.is_none_or(|path| {
        within(path, windows).is_some() && ESSENTIAL.iter().any(|name| name.eq_ignore_ascii_case(stem(file)))
    })
}

pub fn windows_folder() -> String {
    let mut buffer = [0u16; 260];
    // SAFETY: the size passed is that of the buffer.
    let len = unsafe { GetSystemWindowsDirectoryW(buffer.as_mut_ptr(), buffer.len() as u32) } as usize;
    match buffer.get(..len) {
        Some(path) if len > 0 => String::from_utf16_lossy(path),
        _ => r"C:\Windows".into(),
    }
}

pub fn open(pid: i32, access: PROCESS_ACCESS_RIGHTS) -> Option<OwnedHandle> {
    // SAFETY: a handle that is not null is ours to close.
    unsafe {
        let handle = OpenProcess(access, 0, pid as u32);
        (!handle.is_null()).then(|| OwnedHandle::from_raw_handle(handle))
    }
}

fn raw(handle: &OwnedHandle) -> HANDLE {
    handle.as_raw_handle()
}

/// The full path of what a process runs.
pub fn program(process: &OwnedHandle) -> Option<String> {
    let mut buffer = [0u16; 1024];
    let mut len = buffer.len() as u32;
    // SAFETY: `len` is the size of the buffer.
    let ok = unsafe { QueryFullProcessImageNameW(raw(process), 0, buffer.as_mut_ptr(), &mut len) };
    let path = buffer.get(..len as usize)?;
    (ok != 0 && !path.is_empty()).then(|| String::from_utf16_lossy(path))
}

/// The security identifier of a user. Equal bytes mean the same user.
#[derive(PartialEq)]
struct UserId(Vec<u8>);

fn user_of(process: HANDLE) -> Option<UserId> {
    let mut token = ptr::null_mut();
    // SAFETY: `token` is a valid out pointer, and ours to close on success.
    let token = unsafe {
        if OpenProcessToken(process, TOKEN_QUERY, &mut token) == 0 {
            return None;
        }
        OwnedHandle::from_raw_handle(token)
    };
    // An identifier has at most 68 bytes, and comes after a pointer to it.
    let mut user = [0u64; 16];
    // SAFETY: the size passed is that of the buffer. On success it starts with a
    // `TOKEN_USER`, whose pointer leads to a valid identifier further on.
    unsafe {
        let size = size_of_val(&user) as u32;
        if GetTokenInformation(raw(&token), TokenUser, user.as_mut_ptr().cast(), size, &mut 0) == 0 {
            return None;
        }
        let sid = (*user.as_ptr().cast::<TOKEN_USER>()).User.Sid;
        Some(UserId(slice::from_raw_parts(sid.cast::<u8>(), GetLengthSid(sid) as usize).to_vec()))
    }
}

/// Translates kernel paths, which name volumes instead of drive letters.
#[derive(Default)]
struct Drives(Vec<(String, char)>);

impl Drives {
    /// The program of a process that can't be opened.
    fn program(&mut self, pid: i32) -> Option<String> {
        let path = nt::process_path(pid)?;
        self.translate(&path).or_else(|| {
            // Perhaps a drive that was not there last time.
            self.0 = drives();
            self.translate(&path)
        })
    }

    fn translate(&self, path: &str) -> Option<String> {
        self.0.iter().find_map(|(volume, letter)| within(path, volume).map(|rest| format!(r"{letter}:\{rest}")))
    }
}

fn drives() -> Vec<(String, char)> {
    // SAFETY: no arguments.
    let present = unsafe { GetLogicalDrives() };
    ('A'..='Z')
        .enumerate()
        .filter(|(bit, _)| present & (1 << bit) != 0)
        .filter_map(|(_, letter)| {
            let mut volume = [0u16; 260];
            // SAFETY: the size passed is that of the buffer.
            let len = unsafe {
                QueryDosDeviceW(wide(format!("{letter}:")).as_ptr(), volume.as_mut_ptr(), volume.len() as u32)
            };
            (len > 0).then(|| (narrow(&volume), letter))
        })
        .collect()
}

/// What a program calls itself, such as "Google Chrome" for chrome.exe. This is
/// the name Task Manager shows.
pub fn description(path: &str) -> Option<String> {
    let path = wide(path);
    // SAFETY: a valid path, and a buffer of the size asked for.
    let info = unsafe {
        let size = GetFileVersionInfoSizeW(path.as_ptr(), ptr::null_mut());
        let mut info = vec![0u32; (size as usize).div_ceil(4)];
        if size == 0 || GetFileVersionInfoW(path.as_ptr(), 0, size, info.as_mut_ptr().cast()) == 0 {
            return None;
        }
        info
    };
    // Each language and code page has its own strings.
    let translations = version_value(&info, r"\VarFileInfo\Translation").unwrap_or(&[]);
    let listed = translations.as_chunks::<2>().0.iter().map(|&[language, code_page]| (language, code_page));
    let usual = [(0x0409, 1200), (0x0409, 1252), (0, 1200)];
    listed.chain(usual).find_map(|(language, code_page)| {
        let text = version_value(&info, &format!(r"\StringFileInfo\{language:04x}{code_page:04x}\FileDescription"))?;
        let text = narrow(text);
        let text = text.trim();
        (!text.is_empty()).then(|| text.to_owned())
    })
}

fn version_value<'a>(info: &'a [u32], name: &str) -> Option<&'a [u16]> {
    let (mut value, mut len) = (ptr::null_mut(), 0u32);
    // SAFETY: `info` was filled by `GetFileVersionInfoW`.
    let ok = unsafe { VerQueryValueW(info.as_ptr().cast(), wide(name).as_ptr(), &mut value, &mut len) };
    if ok == 0 || value.is_null() {
        return None;
    }
    // Strings are measured in characters, everything else in bytes. Going by the
    // room left in the buffer is right for both, as strings end with a zero.
    let is_text = name.starts_with(r"\StringFileInfo");
    let units: &[u16] = bytemuck::cast_slice(info);
    let start = (value as usize).checked_sub(units.as_ptr() as usize)? / 2;
    let len = len as usize / if is_text { 1 } else { 2 };
    units.get(start..)?.get(..len)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn identity(program: &str) -> Identity {
        let app = App {
            name: "App".into(),
            bundle: Some(program.into()),
            home: Home::Folder(app_folder(program).unwrap().into()),
        };
        Identity { name: "App".into(), app: Arc::new(app), can_quit: true, file: file_name(program).into() }
    }

    #[test]
    fn helpers_belong_to_the_app_they_came_with() {
        let code = identity(r"C:\Users\me\AppData\Local\Programs\Microsoft VS Code\Code.exe");
        let rg = r"C:\Users\me\AppData\Local\Programs\Microsoft VS Code\resources\app\rg.exe";
        assert!(belongs_to(rg, &code));
        assert!(!belongs_to(r"C:\Program Files\nodejs\node.exe", &code));
        assert!(!belongs_to(r"C:\Windows\System32\cmd.exe", &code));
        assert!(belongs_to(r"C:\Program Files (x86)\Microsoft\EdgeWebView\msedgewebview2.exe", &code));

        let steam = identity(r"C:\Program Files (x86)\Steam\steam.exe");
        assert!(belongs_to(r"C:\Program Files (x86)\Steam\bin\cef\steamwebhelper.exe", &steam));
        assert!(!belongs_to(r"C:\Program Files (x86)\Steam\steamapps\common\Portal\portal.exe", &steam));
    }

    #[test]
    fn app_folders() {
        assert_eq!(app_folder(r"C:\Program Files\IDEA\bin\idea64.exe"), Some(r"C:\Program Files\IDEA"));
        assert_eq!(app_folder(r"D:\Game\Binaries\Win64\game.exe"), Some(r"D:\Game"));
        assert_eq!(app_folder(r"C:\setup.exe"), None);
        assert_eq!(app_folder(r"C:\bin\tool.exe"), None);
        assert_eq!(app_folder("tool.exe"), None);
    }

    #[test]
    fn only_the_real_explorer_is_essential() {
        let windows = r"C:\Windows";
        assert!(is_essential("explorer.exe", Some(r"C:\WINDOWS\Explorer.EXE"), windows));
        assert!(!is_essential("explorer.exe", Some(r"C:\Games\explorer.exe"), windows));
        assert!(!is_essential("notepad.exe", Some(r"C:\Windows\notepad.exe"), windows));
        assert!(is_essential("Registry", None, windows));
    }

    #[test]
    fn users_are_told_apart() {
        // SAFETY: always succeeds.
        let own = || user_of(unsafe { GetCurrentProcess() }).unwrap();
        assert!(own() == own());
        let mut other = own();
        other.0[8] ^= 1;
        assert!(own() != other);
    }

    #[test]
    fn programs_say_what_they_are() {
        let windows = windows_folder();
        assert!(description(&format!(r"{windows}\explorer.exe")).is_some());
        assert!(description(r"C:\no\such.exe").is_none());
    }
}
