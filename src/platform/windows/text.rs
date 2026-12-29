//! Between Rust's strings and the UTF-16 that Windows speaks.

use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;

/// With a zero at the end.
pub fn wide(text: impl AsRef<OsStr>) -> Vec<u16> {
    text.as_ref().encode_wide().chain([0]).collect()
}

/// Up to the first zero, or all of it.
pub fn narrow(text: &[u16]) -> String {
    let len = text.iter().position(|&unit| unit == 0).unwrap_or(text.len());
    String::from_utf16_lossy(&text[..len])
}

/// Windows ignores case in paths, and reports them the way they were typed.
pub fn strip_prefix<'a>(path: &'a str, prefix: &str) -> Option<&'a str> {
    let (start, rest) = path.split_at_checked(prefix.len())?;
    start.eq_ignore_ascii_case(prefix).then_some(rest)
}

/// The part of `path` below `folder`, if it is in there at any depth.
pub fn within<'a>(path: &'a str, folder: &str) -> Option<&'a str> {
    strip_prefix(path, folder)?.strip_prefix('\\')
}

pub fn file_name(path: &str) -> &str {
    path.rsplit('\\').next().unwrap_or(path)
}

/// "chrome.exe" is "chrome".
pub fn stem(file: &str) -> &str {
    let dot = file.len().saturating_sub(4);
    match file.split_at_checked(dot) {
        Some((stem, extension)) if !stem.is_empty() && extension.eq_ignore_ascii_case(".exe") => stem,
        _ => file,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_are_compared_without_case() {
        assert_eq!(within(r"C:\WINDOWS\explorer.exe", r"C:\Windows"), Some("explorer.exe"));
        assert_eq!(within(r"C:\Windows2\a.exe", r"C:\Windows"), None);
        assert_eq!(within(r"C:\Wind", r"C:\Windows"), None);
        assert_eq!(within("é", "a"), None);
    }

    #[test]
    fn stems() {
        assert_eq!(stem("chrome.EXE"), "chrome");
        assert_eq!(stem("System"), "System");
        assert_eq!(stem(".exe"), ".exe");
        assert_eq!(stem("ééé"), "ééé");
        assert_eq!(file_name(r"C:\a\b.exe"), "b.exe");
    }

    #[test]
    fn strings_end_at_the_first_zero() {
        assert_eq!(narrow(&wide("héllo")), "héllo");
        assert_eq!(narrow(&[104, 105]), "hi");
        assert_eq!(narrow(&[104, 0, 105]), "h");
    }
}
