//! Icons of programs, as plain pixels.

use super::text::wide;
use crate::platform::Icon;
use std::ptr;
use std::slice;
use windows_sys::Win32::Foundation::{FreeLibrary, HMODULE, HRSRC};
use windows_sys::Win32::Graphics::Gdi::{
    BI_RGB, BITMAP, BITMAPINFO, BITMAPINFOHEADER, DIB_RGB_COLORS, DeleteObject, GetDC, GetDIBits, GetObjectW, HBITMAP,
    ReleaseDC,
};
use windows_sys::Win32::System::LibraryLoader::{
    EnumResourceNamesW, FindResourceW, LOAD_LIBRARY_AS_DATAFILE, LOAD_LIBRARY_AS_IMAGE_RESOURCE, LoadLibraryExW,
    LoadResource, LockResource, SizeofResource,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateIconFromResourceEx, DestroyIcon, GetIconInfo, HICON, ICONINFO, PrivateExtractIconsW, RT_GROUP_ICON, RT_ICON,
};

/// The version of the icon format, which has not changed since Windows 3.
const ICON_VERSION: u32 = 0x0003_0000;

/// The first icon in a program, which is the one Explorer shows.
pub fn from_program(path: &str, size: u32) -> Option<Icon> {
    let path = wide(path);
    // Windows can do all of this in one call, but picks the nearest size and
    // stretches it, so 64 pixels would come from 48. Hence only as a last resort,
    // such as when the icons are kept in a separate file.
    let own = Resources::open(&path).and_then(|resources| from_image(resources.icon(size)?, size));
    own.or_else(|| {
        let (mut icon, mut id) = (ptr::null_mut(), 0);
        let side = size as i32;
        // SAFETY: a valid path and out pointers for the one icon asked for.
        let found = unsafe { PrivateExtractIconsW(path.as_ptr(), 0, side, side, &mut icon, &mut id, 1, 0) };
        (found == 1).then(|| OwnedIcon::new(icon)?.draw(size))?
    })
}

/// From one image of an icon, or a whole PNG file, which is the same to Windows.
pub fn from_image(image: &[u8], size: u32) -> Option<Icon> {
    // SAFETY: the length is that of the slice.
    let icon =
        unsafe { CreateIconFromResourceEx(image.as_ptr(), u32::try_from(image.len()).ok()?, 1, ICON_VERSION, 0, 0, 0) };
    OwnedIcon::new(icon)?.draw(size)
}

/// A program opened for what is inside, without running any of it.
struct Resources(HMODULE);

impl Drop for Resources {
    fn drop(&mut self) {
        // SAFETY: loaded in `open`, and nothing borrowed from it is left.
        unsafe { FreeLibrary(self.0) };
    }
}

impl Resources {
    fn open(path: &[u16]) -> Option<Resources> {
        let how = LOAD_LIBRARY_AS_DATAFILE | LOAD_LIBRARY_AS_IMAGE_RESOURCE;
        // SAFETY: the path ends with a zero.
        let module = unsafe { LoadLibraryExW(path.as_ptr(), ptr::null_mut(), how) };
        (!module.is_null()).then_some(Resources(module))
    }

    fn bytes(&self, resource: HRSRC) -> Option<&[u8]> {
        // SAFETY: the resource is from this module, and stays for as long.
        unsafe {
            if resource.is_null() {
                return None;
            }
            let data = LockResource(LoadResource(self.0, resource)).cast::<u8>();
            (!data.is_null()).then(|| slice::from_raw_parts(data, SizeofResource(self.0, resource) as usize))
        }
    }

    /// The most suitable image of the first icon.
    fn icon(&self, size: u32) -> Option<&[u8]> {
        /// The name is only valid in here, so use it on the spot.
        unsafe extern "system" fn first(module: HMODULE, kind: *const u16, name: *const u16, found: isize) -> i32 {
            // SAFETY: `found` is the pointer passed below.
            unsafe { *(found as *mut HRSRC) = FindResourceW(module, name, kind) };
            0
        }
        let mut group: HRSRC = ptr::null_mut();
        // SAFETY: the callback is only used during the call. An image goes by its
        // number, which takes the place of a pointer to its name.
        unsafe {
            EnumResourceNamesW(self.0, RT_GROUP_ICON, Some(first), &raw mut group as isize);
            let id = choose(self.bytes(group)?, size)?;
            self.bytes(FindResourceW(self.0, id as usize as *const u16, RT_ICON))
        }
    }
}

/// Picks from a list of images: the smallest that is large enough or else the
/// largest, preferring full colour. Returns its number.
fn choose(group: &[u8], size: u32) -> Option<u16> {
    // A header of three numbers, then 14 bytes for each image: width, height,
    // colours, nothing, planes, bits per pixel, length and number.
    let entries = group.get(6..)?.as_chunks::<14>().0;
    let word = |entry: &[u8; 14], at: usize| u16::from_le_bytes([entry[at], entry[at + 1]]);
    let best = entries.iter().max_by_key(|entry| {
        // It is a single byte, in which zero stands for 256.
        let width = if entry[0] == 0 { 256 } else { u32::from(entry[0]) };
        let fit = if width >= size { 2000 - width } else { width };
        (word(entry, 6), fit)
    })?;
    Some(word(best, 12))
}

struct OwnedIcon(HICON);

impl Drop for OwnedIcon {
    fn drop(&mut self) {
        // SAFETY: we made it.
        unsafe { DestroyIcon(self.0) };
    }
}

struct OwnedBitmap(HBITMAP);

impl Drop for OwnedBitmap {
    fn drop(&mut self) {
        // SAFETY: ours, and not selected anywhere.
        unsafe { DeleteObject(self.0) };
    }
}

impl OwnedIcon {
    fn new(icon: HICON) -> Option<OwnedIcon> {
        (!icon.is_null()).then_some(OwnedIcon(icon))
    }

    fn draw(&self, size: u32) -> Option<Icon> {
        let mut info = ICONINFO::default();
        // SAFETY: a live icon and a valid out pointer.
        if unsafe { GetIconInfo(self.0, &mut info) } == 0 {
            return None;
        }
        // Both are copies that belong to us. Icons in black and white have no
        // colour bitmap, and nobody has made one in a long time.
        let (colour, mask) = (OwnedBitmap(info.hbmColor), OwnedBitmap(info.hbmMask));
        let (width, height, mut pixels) = colour.pixels()?;
        if pixels.iter().all(|pixel| pixel[3] == 0) {
            // From before there was transparency: white in the mask is see-through.
            let mask = mask.pixels().filter(|&(w, h, _)| (w, h) == (width, height));
            for (i, pixel) in pixels.iter_mut().enumerate() {
                let is_clear = mask.as_ref().is_some_and(|(_, _, mask)| mask[i][0] != 0);
                pixel[3] = if is_clear { 0 } else { 255 };
            }
        }
        Some(Icon { size, rgba: resize(&pixels, width, height, size as usize) })
    }
}

impl OwnedBitmap {
    /// Width, height and pixels as red, green, blue, alpha, from the top.
    fn pixels(&self) -> Option<(usize, usize, Vec<[u8; 4]>)> {
        let mut bitmap = BITMAP::default();
        // SAFETY: the size passed is that of the struct.
        if unsafe { GetObjectW(self.0, size_of::<BITMAP>() as i32, (&raw mut bitmap).cast()) } == 0 {
            return None;
        }
        let (width, height) = (bitmap.bmWidth, bitmap.bmHeight);
        if !(1..=1024).contains(&width) || !(1..=1024).contains(&height) {
            return None;
        }
        let mut format = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                biHeight: -height, // from the top
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut pixels = vec![[0u8; 4]; (width * height) as usize];
        // SAFETY: the buffer holds `height` rows of `width` pixels of 32 bits.
        let rows = unsafe {
            let screen = GetDC(ptr::null_mut());
            let to = pixels.as_mut_ptr().cast();
            let rows = GetDIBits(screen, self.0, 0, height as u32, to, &mut format, DIB_RGB_COLORS);
            ReleaseDC(ptr::null_mut(), screen);
            rows
        };
        pixels.iter_mut().for_each(|pixel| pixel.swap(0, 2));
        (rows == height).then_some((width as usize, height as usize, pixels))
    }
}

/// Scale to a square of `size`, averaging when that makes it smaller.
fn resize(pixels: &[[u8; 4]], width: usize, height: usize, size: usize) -> Vec<u8> {
    if (width, height) == (size, size) {
        return pixels.as_flattened().to_vec();
    }
    // Colours count for as much as they are visible, or the edges would darken.
    let source = pixels.iter().map(|&[r, g, b, a]| {
        let alpha = f32::from(a) / 255.0;
        [f32::from(r) * alpha, f32::from(g) * alpha, f32::from(b) * alpha, f32::from(a)]
    });
    // Each pass resizes the rows and turns the picture on its side.
    let narrow = resize_rows(&source.collect::<Vec<_>>(), width, size);
    let done = resize_rows(&narrow, height, size);
    let to_byte = |value: f32| value.round().clamp(0.0, 255.0) as u8;
    done.iter()
        .flat_map(|&[r, g, b, a]| {
            let scale = if a > 0.0 { 255.0 / a } else { 0.0 };
            [to_byte(r * scale), to_byte(g * scale), to_byte(b * scale), to_byte(a)]
        })
        .collect()
}

fn resize_rows(pixels: &[[f32; 4]], width: usize, size: usize) -> Vec<[f32; 4]> {
    let rows = pixels.len() / width;
    let scale = width as f32 / size as f32;
    let reach = scale.max(1.0);
    let mut out = vec![[0.0; 4]; rows * size];
    for x in 0..size {
        let centre = (x as f32 + 0.5) * scale - 0.5;
        let first = (centre - reach).ceil().max(0.0) as usize;
        let last = ((centre + reach).floor() as usize).min(width - 1);
        let weight = |i: usize| (1.0 - (i as f32 - centre).abs() / reach).max(0.0);
        let total: f32 = (first..=last).map(weight).sum();
        for y in 0..rows {
            let sum = &mut out[x * rows + y];
            for i in first..=last {
                let share = weight(i) / total;
                for (sum, value) in sum.iter_mut().zip(pixels[y * width + i]) {
                    *sum += value * share;
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_the_best_image() {
        let entry = |width: u8, bits: u8, id: u8| [width, width, 0, 0, 1, 0, bits, 0, 0, 0, 0, 0, id, 0];
        let mut group = vec![0, 0, 1, 0, 5, 0];
        for e in [entry(16, 32, 1), entry(48, 32, 2), entry(0, 32, 3), entry(64, 8, 4), entry(32, 32, 5)] {
            group.extend(e);
        }
        assert_eq!(choose(&group, 32), Some(5));
        assert_eq!(choose(&group, 40), Some(2));
        assert_eq!(choose(&group, 64), Some(3));
        assert_eq!(choose(&group[..6 + 28], 64), Some(2));
        assert_eq!(choose(&[], 64), None);
        assert_eq!(choose(&group[..6], 64), None);
    }

    #[test]
    fn resizing_keeps_colours_and_edges() {
        let red = [200, 10, 20, 255];
        for (from, to) in [(256, 64), (48, 64), (32, 32), (1, 5)] {
            let out = resize(&vec![red; from * from], from, from, to);
            assert_eq!(out.len(), to * to * 4);
            assert!(out.as_chunks().0.iter().all(|&pixel| pixel == red), "{from} to {to}");
        }
        // Red beside nothing: half visible, but as red as before. The picture
        // must also still be the right way up.
        let out = resize(&[red, [0; 4], red, [0; 4]], 2, 2, 1);
        assert_eq!(out, [200, 10, 20, 128]);
        let out = resize(&[red, red, [0; 4], [0; 4]], 2, 2, 4);
        assert_eq!((out[3], out[4 * 15 + 3]), (255, 0));
    }

    /// The pictures of packaged apps are drawn this way.
    #[test]
    fn a_png_file_will_do() {
        let pixels: Vec<[u8; 4]> =
            (0..48 * 48).map(|i| if i < 48 * 24 { [250, 100, 0, 255] } else { [0; 4] }).collect();
        let mut file = Vec::new();
        let mut encoder = png::Encoder::new(&mut file, 48, 48);
        encoder.set_color(png::ColorType::Rgba);
        encoder.write_header().unwrap().write_image_data(pixels.as_flattened()).unwrap();

        let icon = from_image(&file, 48).expect("draws a PNG file");
        assert_eq!(icon.rgba, pixels.as_flattened());
        let icon = from_image(&file, 64).expect("draws a PNG file");
        assert_eq!((icon.size, icon.rgba.len()), (64, 64 * 64 * 4));
        assert_eq!((&icon.rgba[..4], icon.rgba[64 * 64 * 4 - 1]), (&[250, 100, 0, 255][..], 0));
        assert!(from_image(b"not a picture", 64).is_none());
    }
}
