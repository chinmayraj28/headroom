//! App icons, as installed by the apps themselves or by an icon theme.

use super::desktop::{Entry, data_folders};
use crate::platform::Icon;
use std::fs::{self, File};
use std::io::{BufRead, BufReader, Cursor, Read, Seek};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::Duration;

/// Apps install into the first. The others have icons for the apps that come
/// with a desktop.
const THEMES: &[&str] = &["hicolor", "Adwaita", "Yaru", "breeze", "Papirus", "oxygen", "gnome", "HighContrast"];
const SIZES: &[u32] = &[16, 22, 24, 32, 36, 48, 64, 72, 96, 128, 192, 256, 512, 1024];

/// `bundle` is the path of a `.desktop` file.
pub fn icon(bundle: &str, size: u32) -> Option<Icon> {
    if size == 0 || size > 1024 {
        return None;
    }
    let text = fs::read(bundle).ok()?;
    let text = String::from_utf8_lossy(&text);
    let name = Entry::parse(&text).icon;
    let rgba = if name.starts_with('/') { load(Path::new(name), size) } else { find(name, &data_folders(), size) }?;
    Some(Icon { size, rgba })
}

/// Look for a large enough image first, then for a drawing, then for anything.
fn find(name: &str, folders: &[PathBuf], size: u32) -> Option<Vec<u8>> {
    // An extension should not be there, but sometimes is.
    let name = [".png", ".svg", ".xpm"].iter().find_map(|end| name.strip_suffix(end)).unwrap_or(name);
    if name.is_empty() || name.contains('/') {
        return None;
    }
    let first = |mut paths: &mut dyn Iterator<Item = PathBuf>| Iterator::find(&mut paths, |path| path.is_file());
    let in_themes = |inside: &str| {
        let paths = THEMES.iter().flat_map(|theme| folders.iter().map(move |f| f.join("icons").join(theme)));
        first(&mut paths.map(|theme| theme.join(inside)))
    };
    let image = |size: &u32| in_themes(&format!("{size}x{size}/apps/{name}.png"));

    let large = SIZES.iter().filter(|&&s| s >= size).find_map(image);
    let drawing = || {
        ["scalable/apps", "apps/scalable", "apps/64", "apps/48", "64x64/apps", "48x48/apps"]
            .iter()
            .find_map(|folder| in_themes(&format!("{folder}/{name}.svg")))
    };
    let loose = |kind: &str| first(&mut folders.iter().map(|f| f.join("pixmaps").join(format!("{name}.{kind}"))));
    let small = || SIZES.iter().rev().filter(|&&s| s < size).find_map(image);

    let load = |path: PathBuf| load(&path, size);
    large
        .and_then(load)
        .or_else(|| drawing().and_then(load))
        .or_else(|| loose("png").and_then(load))
        .or_else(|| small().and_then(load))
        .or_else(|| loose("svg").and_then(load))
}

fn load(path: &Path, size: u32) -> Option<Vec<u8>> {
    let (rgba, width, height) = match path.extension()?.to_str()? {
        "png" => decode(BufReader::new(File::open(path).ok()?)),
        "svg" => decode(Cursor::new(draw(path, size)?)),
        _ => None,
    }?;
    Some(scale(&rgba, width, height, size))
}

/// Turn an SVG into a PNG with the help of a program that comes with most
/// desktops. An SVG renderer of our own would be larger than the rest of this
/// app, for something that happens once per icon.
fn draw(path: &Path, size: u32) -> Option<Vec<u8>> {
    let size = size.to_string();
    let mut rsvg = Command::new("rsvg-convert");
    rsvg.args(["--keep-aspect-ratio", "--width", &size, "--height", &size]).arg(path);
    let mut pixbuf = Command::new("gdk-pixbuf-thumbnailer");
    pixbuf.args(["--size", &size]).arg(path).arg("/proc/self/fd/1");
    output(rsvg).or_else(|| output(pixbuf))
}

/// What a program prints, unless it takes suspiciously long.
fn output(mut command: Command) -> Option<Vec<u8>> {
    const PATIENCE: Duration = Duration::from_secs(1);
    let mut child = command.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().ok()?;
    let mut stdout = child.stdout.take()?;
    let (sender, receiver) = mpsc::channel();
    let reader = std::thread::Builder::new().stack_size(64 * 1024).spawn(move || {
        let mut data = Vec::new();
        let _ = stdout.read_to_end(&mut data);
        let _ = sender.send(data);
    });
    let data = reader.ok().and_then(|_| receiver.recv_timeout(PATIENCE).ok());
    if data.is_none() {
        let _ = child.kill();
    }
    let status = child.wait().ok()?;
    data.filter(|data| status.success() && !data.is_empty())
}

/// Straight-alpha RGBA, width and height.
fn decode(source: impl BufRead + Seek) -> Option<(Vec<u8>, usize, usize)> {
    let mut decoder = png::Decoder::new(source);
    decoder.set_transformations(png::Transformations::normalize_to_color8() | png::Transformations::ALPHA);
    let mut reader = decoder.read_info().ok()?;
    let mut data = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut data).ok()?;
    data.truncate(info.buffer_size());
    let rgba = match info.color_type {
        png::ColorType::Rgba => data,
        png::ColorType::GrayscaleAlpha => {
            data.as_chunks::<2>().0.iter().flat_map(|&[grey, alpha]| [grey, grey, grey, alpha]).collect()
        }
        _ => return None,
    };
    let (width, height) = (info.width as usize, info.height as usize);
    (width > 0 && height > 0 && rgba.len() == width * height * 4).then_some((rgba, width, height))
}

/// Fit an image into a square. Each pixel becomes the average of the area that it
/// covers in the original.
fn scale(rgba: &[u8], width: usize, height: usize, size: u32) -> Vec<u8> {
    let size = size as usize;
    if (width, height) == (size, size) {
        return rgba.to_vec();
    }
    let pixels = rgba.as_chunks::<4>().0;
    let side = width.max(height) as f32;
    let step = side / size as f32;
    // Which pixels of the original a new one covers, and how much of each.
    let covered = |index: usize, length: usize| {
        let start = index as f32 * step - (side - length as f32) / 2.0;
        let end = start + step;
        let range = start.max(0.0) as usize..(end.ceil().max(0.0) as usize).min(length);
        range.map(move |i| (i, (end.min(i as f32 + 1.0) - start.max(i as f32)).max(0.0)))
    };
    let mut out = Vec::with_capacity(size * size * 4);
    for y in 0..size {
        for x in 0..size {
            let (mut colour, mut opacity) = ([0.0f32; 3], 0.0f32);
            for (row, tall) in covered(y, height) {
                for (column, wide) in covered(x, width) {
                    let pixel = pixels[row * width + column];
                    let weight = f32::from(pixel[3]) * tall * wide;
                    opacity += weight;
                    for (sum, &channel) in colour.iter_mut().zip(&pixel) {
                        *sum += f32::from(channel) * weight;
                    }
                }
            }
            let round = |value: f32| (value + 0.5) as u8;
            let divisor = if opacity > 0.0 { opacity } else { 1.0 };
            out.extend(colour.map(|sum| round(sum / divisor)));
            out.push(round(opacity / (step * step)));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write_png(path: &Path, side: u32, colour: png::ColorType, pixel: &[u8]) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let mut encoder = png::Encoder::new(File::create(path).unwrap(), side, side);
        encoder.set_color(colour);
        let data = pixel.repeat((side * side) as usize);
        encoder.write_header().unwrap().write_image_data(&data).unwrap();
    }

    #[test]
    fn finds_and_loads_icons() {
        let root = std::env::temp_dir().join(format!("headroom-icons-{}", std::process::id()));
        write_png(&root.join("icons/hicolor/16x16/apps/thing.png"), 16, png::ColorType::Rgb, &[9, 9, 9]);
        write_png(&root.join("icons/hicolor/128x128/apps/thing.png"), 128, png::ColorType::Rgb, &[200, 100, 50]);
        write_png(&root.join("pixmaps/grey.png"), 20, png::ColorType::Grayscale, &[77]);
        let folders = [PathBuf::from("/nonexistent"), root.clone()];

        let large = find("thing", &folders, 48).unwrap();
        assert_eq!(large.len(), 48 * 48 * 4);
        assert_eq!(large[..4], [200, 100, 50, 255]);
        assert_eq!(find("thing.png", &folders, 16).unwrap()[..4], [9, 9, 9, 255]);
        assert_eq!(find("grey", &folders, 32).unwrap()[..4], [77, 77, 77, 255]);
        assert!(find("missing", &folders, 32).is_none());

        let entry = root.join("thing.desktop");
        let text = format!("[Desktop Entry]\nName=Thing\nIcon={}/pixmaps/grey.png\n", root.display());
        fs::write(&entry, text).unwrap();
        assert_eq!(icon(entry.to_str().unwrap(), 26).unwrap().rgba.len(), 26 * 26 * 4);
        assert!(icon("/no/such.desktop", 32).is_none());
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn scaling_averages() {
        // Transparent pixels do not bleed their colour into the rest.
        let checkers = [[255, 0, 0, 255], [0, 255, 0, 0], [0, 255, 0, 0], [255, 0, 0, 255]].concat();
        assert_eq!(scale(&checkers, 2, 2, 1), [255, 0, 0, 128]);
        assert_eq!(scale(&[1, 2, 3, 255], 1, 1, 2), [1, 2, 3, 255].repeat(4));
        // Twice as wide as high: empty above and below.
        let wide = scale(&[10, 20, 30, 255].repeat(8), 4, 2, 4);
        assert_eq!(wide[..4], [0, 0, 0, 0]);
        assert_eq!(wide[4 * 4..4 * 4 + 4], [10, 20, 30, 255]);
        // Not a whole number of pixels.
        assert!(scale(&[50, 60, 70, 255].repeat(49), 7, 7, 3).chunks(4).all(|p| p == [50, 60, 70, 255]));
    }
}
