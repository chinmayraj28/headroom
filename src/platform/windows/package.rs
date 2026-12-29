//! Apps that come as a package, from the Microsoft Store or with Windows.
//!
//! Each has a folder of its own with a manifest in it, which says what the app
//! is called and where its pictures are.

use super::icons;
use super::text::{narrow, wide};
use crate::platform::Icon;
use std::fs;
use std::path::Path;
use std::ptr;
use windows_sys::Win32::UI::Shell::SHLoadIndirectString;

/// The folder of the package that a program is in, such as
/// `C:\Program Files\WindowsApps\Microsoft.Paint_11.1.0.0_x64__8wekyb3d8bbwe`.
pub fn folder(program: &str) -> Option<&str> {
    let mut start = 0;
    let mut in_store = false;
    for part in program.split('\\') {
        let end = start + part.len();
        // The last part is the program itself.
        if in_store && part.contains('_') && end < program.len() {
            return Some(&program[..end]);
        }
        in_store = part.eq_ignore_ascii_case("WindowsApps") || part.eq_ignore_ascii_case("SystemApps");
        start = end + 1;
    }
    None
}

pub struct Manifest {
    text: String,
    /// Identifies the publisher, and ends the name of the folder.
    publisher: String,
}

impl Manifest {
    pub fn read(folder: &str) -> Option<Manifest> {
        let text = fs::read_to_string(Path::new(folder).join("AppxManifest.xml")).ok()?;
        let publisher = folder.rsplit('_').next()?.to_owned();
        Some(Manifest { text, publisher })
    }

    /// File names of the programs that are apps, rather than helpers.
    pub fn programs(&self) -> Vec<String> {
        tags(&self.text, "Application")
            .filter_map(|tag| attribute(tag, "Executable"))
            .filter_map(|path| path.rsplit(['\\', '/']).next())
            .map(str::to_owned)
            .collect()
    }

    /// The name in the Start menu.
    pub fn display_name(&self) -> Option<String> {
        let name = attribute(tags(&self.text, "VisualElements").next()?, "DisplayName")?;
        let name = match name.strip_prefix("ms-resource:") {
            Some(resource) => self.resource(resource)?,
            None => unescape(name),
        };
        let name = name.trim();
        (!name.is_empty()).then(|| name.to_owned())
    }

    /// Look a text up in the user's language.
    fn resource(&self, resource: &str) -> Option<String> {
        let source = wide(self.resource_address(resource)?);
        let mut text = [0u16; 256];
        // SAFETY: a string that ends with a zero, and a buffer of the size passed.
        let status =
            unsafe { SHLoadIndirectString(source.as_ptr(), text.as_mut_ptr(), text.len() as u32, ptr::null()) };
        (status >= 0).then(|| narrow(&text))
    }

    /// Names of resources come in several degrees of completeness.
    fn resource_address(&self, resource: &str) -> Option<String> {
        let identity = tags(&self.text, "Identity").next()?;
        let part = |name| attribute(identity, name).unwrap_or_default();
        let name = part("Name");
        let architecture = attribute(identity, "ProcessorArchitecture").unwrap_or("neutral");
        let package = format!("{name}_{}_{architecture}_{}_{}", part("Version"), part("ResourceId"), self.publisher);
        let resource = if resource.starts_with("//") && !resource.starts_with("///") {
            resource.to_owned()
        } else {
            match resource.trim_start_matches('/') {
                path if path.contains('/') => format!("//{name}/{path}"),
                key => format!("//{name}/Resources/{key}"),
            }
        };
        Some(format!("@{{{package}?ms-resource:{resource}}}"))
    }

    /// The picture used in lists, relative to the folder.
    fn logo(&self) -> Option<&str> {
        let look = tags(&self.text, "VisualElements").next()?;
        attribute(look, "Square44x44Logo").or_else(|| attribute(look, "Square150x150Logo"))
    }
}

/// Start tags with this name, whatever their namespace.
fn tags<'a>(xml: &'a str, name: &str) -> impl Iterator<Item = &'a str> {
    xml.split('<').skip(1).filter_map(move |tag| {
        let tag = tag.split('>').next()?;
        let full_name = tag.split([' ', '\t', '\r', '\n', '/']).next()?;
        (full_name.rsplit(':').next() == Some(name)).then_some(tag)
    })
}

fn attribute<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    tag.match_indices(name).find_map(|(at, _)| {
        if !tag[..at].ends_with(char::is_whitespace) {
            return None;
        }
        let value = tag[at + name.len()..].trim_start().strip_prefix('=')?.trim_start();
        let quote = value.chars().next().filter(|c| matches!(c, '"' | '\''))?;
        value[1..].split(quote).next()
    })
}

fn unescape(text: &str) -> String {
    text.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'").replace("&amp;", "&")
}

/// The app's picture, from the version that suits `size` best.
pub fn icon(folder: &str, size: u32) -> Option<Icon> {
    let logo = Path::new(folder).join(Manifest::read(folder)?.logo()?);
    let stem = logo.file_stem()?.to_str()?.to_lowercase();
    // The manifest says "Logo.png", but the files are "Logo.scale-200.png" and so on.
    let best = fs::read_dir(logo.parent()?)
        .ok()?
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().to_str()?.to_lowercase();
            Some((mismatch(name.strip_prefix(&stem)?.strip_suffix(".png")?, size)?, entry.path()))
        })
        .min_by_key(|&(mismatch, _)| mismatch)?;
    icons::from_image(&fs::read(best.1).ok()?, size)
}

/// How far a version of a picture is from what is wanted, judging by the middle
/// of its name, such as `.targetsize-48_altform-unplated`. `None` if it is no use.
fn mismatch(qualifiers: &str, size: u32) -> Option<u32> {
    let (mut pixels, mut penalty) = (44u32, 300u32);
    for qualifier in qualifiers.split(['.', '_']).filter(|q| !q.is_empty()) {
        match qualifier.split_once('-')? {
            // These fill their square. The others have a wide margin.
            ("targetsize", n) => (pixels, penalty) = (n.parse().ok()?, penalty.min(2)),
            ("scale", percent) => pixels = percent.parse::<u16>().ok().map(|n| 44 * u32::from(n) / 100)?,
            ("altform", "unplated") => {}
            ("altform", "lightunplated") => penalty += 2,
            // Made for high contrast, other languages and so on.
            _ => return None,
        }
    }
    if !qualifiers.contains("unplated") {
        penalty += 1;
    }
    // Making a picture smaller looks better than making it larger.
    Some(penalty.saturating_add(if pixels >= size { pixels - size } else { 1000 + size - pixels }))
}

#[cfg(test)]
mod tests {
    use super::*;

    const MANIFEST: &str = r#"<?xml version="1.0"?>
<Package xmlns:uap="x">
  <Identity Name="Microsoft.Paint" Publisher="CN=x" Version="11.1.0.0" ProcessorArchitecture="x64" />
  <Properties><DisplayName>ms-resource:Store</DisplayName></Properties>
  <Applications>
    <Application Id="App" Executable="PaintApp\mspaint.exe" EntryPoint="x">
      <uap:VisualElements
        DisplayName="Paint &amp; Draw" Square150x150Logo="Assets\Tile.png" Square44x44Logo='Assets\List.png'>
      </uap:VisualElements>
      <Extension Executable="helper.exe" />
    </Application>
  </Applications>
</Package>"#;

    fn manifest() -> Manifest {
        Manifest { text: MANIFEST.into(), publisher: "8wekyb3d8bbwe".into() }
    }

    #[test]
    fn finds_the_package_folder() {
        let paint = r"C:\Program Files\WindowsApps\Microsoft.Paint_11.1.0.0_x64__8wekyb3d8bbwe";
        assert_eq!(folder(&format!(r"{paint}\PaintApp\mspaint.exe")), Some(paint));
        let search = r"C:\Windows\SystemApps\MicrosoftWindows.Client.CBS_cw5n1h2txyewy";
        assert_eq!(folder(&format!(r"{search}\SearchHost.exe")), Some(search));
        assert_eq!(folder(r"C:\Program Files\WindowsApps\a_b.exe"), None);
        assert_eq!(folder(r"C:\Windows\explorer.exe"), None);
    }

    #[test]
    fn reads_manifests() {
        let manifest = manifest();
        assert_eq!(manifest.programs(), ["mspaint.exe"]);
        assert_eq!(manifest.display_name().as_deref(), Some("Paint & Draw"));
        assert_eq!(manifest.logo(), Some(r"Assets\List.png"));
    }

    #[test]
    fn completes_resource_names() {
        let address = |resource| manifest().resource_address(resource).unwrap();
        let package = "@{Microsoft.Paint_11.1.0.0_x64__8wekyb3d8bbwe?ms-resource:";
        let expected = format!("{package}//Microsoft.Paint/Resources/Name}}");
        for resource in ["Name", "Resources/Name", "/Resources/Name", "///Resources/Name"] {
            assert_eq!(address(resource), expected, "{resource}");
        }
        assert_eq!(address("//Other/Resources/Name"), format!("{package}//Other/Resources/Name}}"));
    }

    #[test]
    fn prefers_pictures_of_the_right_size() {
        let best = |size, names: &[&'static str]| *names.iter().min_by_key(|n| mismatch(n, size).unwrap()).unwrap();
        let names = [
            "",
            ".scale-400",
            ".targetsize-32_altform-unplated",
            ".targetsize-96",
            ".targetsize-96_altform-unplated",
            ".targetsize-256_altform-unplated",
        ];
        assert_eq!(best(64, &names), ".targetsize-96_altform-unplated");
        assert_eq!(best(32, &names), ".targetsize-32_altform-unplated");
        assert_eq!(best(64, &[".scale-100", ".scale-200", ""]), ".scale-200");
        assert!(mismatch(".targetsize-96_contrast-black", 64).is_none());
        assert!(mismatch("wide", 64).is_none());
    }
}
