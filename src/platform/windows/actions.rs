//! Things that change something: stopping processes, Explorer and the clipboard.

use super::identity::{description, is_essential, open, program, windows_folder};
use super::nt;
use super::processes::started;
use super::text::{file_name, stem, wide};
use super::{icons, package};
use crate::platform::{Icon, Stop};
use std::io;
use std::os::windows::io::{AsRawHandle, OwnedHandle};
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::Command;
use std::ptr;
use std::time::Duration;
use windows_sys::Win32::Foundation::{
    ERROR_ACCESS_DENIED, ERROR_INVALID_PARAMETER, FILETIME, GlobalFree, HWND, LPARAM, WAIT_OBJECT_0,
};
use windows_sys::Win32::System::DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData};
use windows_sys::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock};
use windows_sys::Win32::System::Threading::{
    GetProcessTimes, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE, PROCESS_TERMINATE, TerminateProcess,
    WaitForSingleObject,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetActiveWindow;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    EnumWindows, FindWindowExW, GW_OWNER, GetWindow, GetWindowThreadProcessId, IsWindowVisible, PostMessageW, WM_CLOSE,
};

pub fn stop(pids: &[i32], how: Stop) -> Result<(), String> {
    if pids.contains(&(std::process::id() as i32)) {
        return Err("Headroom can't stop itself.".into());
    }
    // 0 and 4 are the kernel.
    if pids.iter().any(|&pid| pid <= 4) {
        return Err("Windows can't run without this process.".into());
    }
    let windows = windows_folder();
    // Look at all of them before touching any.
    let mut targets = Vec::with_capacity(pids.len());
    let mut result = Ok(());
    for &pid in pids {
        match Target::open(pid, how) {
            Ok(Some(target)) if target.is_essential(&windows) => {
                return Err(format!("Windows can't run without {}.", target.name()));
            }
            Ok(Some(target)) => targets.push(target),
            Ok(None) => {} // already gone
            Err(problem) => result = result.and(Err(problem)),
        }
    }
    let stopped = match how {
        Stop::Quit => quit(&targets),
        Stop::Force => {
            // An app is older than the helpers it started. Going first keeps it
            // from starting replacements.
            targets.sort_by_key(|target| target.created);
            let mut result = Ok(());
            for target in &targets {
                result = result.and(target.terminate());
            }
            result
        }
    };
    result.and(stopped)
}

/// A process about to be stopped. While it is open, its number is not reused.
struct Target {
    pid: i32,
    process: OwnedHandle,
    path: Option<String>,
    created: i64,
}

impl Target {
    /// `None` if there is no such process any more.
    fn open(pid: i32, how: Stop) -> Result<Option<Target>, String> {
        let access = match how {
            Stop::Quit => PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE,
            Stop::Force => PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE | PROCESS_TERMINATE,
        };
        let Some(process) = open(pid, access) else {
            let error = io::Error::last_os_error();
            return match error.raw_os_error().map(|code| code as u32) {
                Some(ERROR_INVALID_PARAMETER) => Ok(None),
                Some(ERROR_ACCESS_DENIED) => {
                    let path = nt::process_path(pid);
                    Err(out_of_reach(
                        &path.map_or_else(|| format!("Process {pid}"), |path| file_name(&path).to_owned()),
                    ))
                }
                _ => Err(format!("Couldn't stop process {pid}: {error}")),
            };
        };
        let created = creation_time(&process);
        let is_another = started(pid).is_some_and(|expected| expected != created);
        let target = Target { pid, path: program(&process), process, created };
        Ok((!is_another && !target.has_ended()).then_some(target))
    }

    fn is_essential(&self, windows: &str) -> bool {
        is_essential(self.path.as_deref().map_or("", file_name), self.path.as_deref(), windows)
    }

    /// For messages, so finding out may take a moment.
    fn name(&self) -> String {
        match &self.path {
            Some(path) => description(path).unwrap_or_else(|| stem(file_name(path)).to_owned()),
            None => format!("process {}", self.pid),
        }
    }

    /// A process that has ended stays around for as long as anyone has it open.
    fn has_ended(&self) -> bool {
        // SAFETY: a live handle, and no waiting.
        unsafe { WaitForSingleObject(self.process.as_raw_handle(), 0) == WAIT_OBJECT_0 }
    }

    fn terminate(&self) -> Result<(), String> {
        // SAFETY: a live handle.
        if unsafe { TerminateProcess(self.process.as_raw_handle(), 1) } != 0 {
            return Ok(());
        }
        let error = io::Error::last_os_error();
        // Access is also denied to a process that is on its way out.
        if self.has_ended() {
            Ok(())
        } else if error.raw_os_error() == Some(ERROR_ACCESS_DENIED as i32) {
            Err(out_of_reach(&self.name()))
        } else {
            Err(format!("Couldn't stop {}: {error}", self.name()))
        }
    }
}

fn out_of_reach(name: &str) -> String {
    format!("{name} belongs to Windows, an administrator or another user, so it can't be stopped here.")
}

fn creation_time(process: &OwnedHandle) -> i64 {
    let mut times = [FILETIME::default(); 4];
    let [created, exited, kernel, user] = &mut times;
    // SAFETY: a live handle and valid out pointers.
    unsafe { GetProcessTimes(process.as_raw_handle(), created, exited, kernel, user) };
    i64::from(times[0].dwHighDateTime) << 32 | i64::from(times[0].dwLowDateTime)
}

/// Do what clicking the close button does, so that apps can offer to save.
///
/// There is no polite way to end a program without a window. Anything that could
/// be sent would reach the wrong ones too, such as the shell it runs in.
fn quit(targets: &[Target]) -> Result<(), String> {
    let Some(first) = targets.iter().min_by_key(|target| target.created) else {
        return Ok(());
    };
    let mut windows = Windows { targets, main: Vec::new(), owned: Vec::new() };
    // SAFETY: the callback is only used during the call, with this same pointer.
    unsafe { EnumWindows(Some(Windows::visit), &raw mut windows as LPARAM) };
    // Dialogs close along with the window they belong to. Some old apps have
    // nothing but windows that belong to an invisible one.
    let close = if windows.main.is_empty() { windows.owned } else { windows.main };
    if close.is_empty() {
        return Err(format!("{} has no window to close. Try force quitting it.", first.name()));
    }
    let mut result = Ok(());
    for window in close {
        // SAFETY: a window that is gone by now is an error like any other.
        if unsafe { PostMessageW(window, WM_CLOSE, 0, 0) } == 0
            && io::Error::last_os_error().raw_os_error() == Some(ERROR_ACCESS_DENIED as i32)
        {
            result = Err(out_of_reach(&first.name()));
        }
    }
    result
}

/// The visible top-level windows of some processes.
struct Windows<'a> {
    targets: &'a [Target],
    main: Vec<HWND>,
    owned: Vec<HWND>,
}

impl Windows<'_> {
    unsafe extern "system" fn visit(window: HWND, windows: LPARAM) -> i32 {
        // SAFETY: the pointer passed in `quit`, which nothing else uses meanwhile.
        let windows = unsafe { &mut *(windows as *mut Windows) };
        // SAFETY: these fail cleanly for a window that has just gone.
        unsafe {
            if IsWindowVisible(window) != 0 && (windows.has(window) || windows.has(framed(window))) {
                let is_owned = !GetWindow(window, GW_OWNER).is_null();
                if is_owned { &mut windows.owned } else { &mut windows.main }.push(window);
            }
        }
        1
    }

    fn has(&self, window: HWND) -> bool {
        let mut pid = 0;
        // SAFETY: fails cleanly, null included, and leaves `pid` at zero.
        unsafe { GetWindowThreadProcessId(window, &mut pid) };
        self.targets.iter().any(|target| target.pid as u32 == pid)
    }
}

/// Store apps live inside a frame that belongs to a part of Windows. Returns the
/// app's own window, or null if this is not such a frame.
fn framed(window: HWND) -> HWND {
    let class = windows_sys::core::w!("Windows.UI.Core.CoreWindow");
    // SAFETY: a string that ends with a zero, and any window.
    unsafe { FindWindowExW(window, ptr::null_mut(), class, ptr::null()) }
}

pub fn icon(bundle: &str, size: u32) -> Option<Icon> {
    if size == 0 || size > 1024 {
        return None;
    }
    if Path::new(bundle).is_dir() { package::icon(bundle, size) } else { icons::from_program(bundle, size) }
}

pub fn reveal(path: &Path) {
    let mut argument = std::ffi::OsString::from("/select,\"");
    argument.push(path);
    argument.push("\"");
    // Explorer wants its quotes exactly there. If it can't be started there is
    // nobody to tell.
    let _ = Command::new(Path::new(&windows_folder()).join("explorer.exe")).raw_arg(argument).spawn();
}

pub fn copy(text: &str) {
    const UNICODE_TEXT: u32 = 13;
    // The clipboard has to belong to a window of ours, and another program may be
    // using it for a moment.
    // SAFETY: only concerns the calling thread's windows.
    let owner = unsafe { GetActiveWindow() };
    let is_open = (0..10).any(|attempt| {
        if attempt > 0 {
            std::thread::sleep(Duration::from_millis(5));
        }
        // SAFETY: a window of ours, or null.
        unsafe { OpenClipboard(owner) != 0 }
    });
    if !is_open {
        return;
    }
    let text = wide(text);
    // SAFETY: the clipboard is open. The memory is as large as the text, and ours
    // to free unless the clipboard takes it.
    unsafe {
        EmptyClipboard();
        let memory = GlobalAlloc(GMEM_MOVEABLE, size_of_val(&text[..]));
        if !memory.is_null() {
            let to = GlobalLock(memory).cast::<u16>();
            if !to.is_null() {
                ptr::copy_nonoverlapping(text.as_ptr(), to, text.len());
                GlobalUnlock(memory);
            }
            if to.is_null() || SetClipboardData(UNICODE_TEXT, memory).is_null() {
                GlobalFree(memory);
            }
        }
        CloseClipboard();
    }
}
