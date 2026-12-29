//! Pixel format conversion between tiny-skia and softbuffer.

/// Turns opaque RGBA bytes, viewed as native `u32`s, into `0x00RRGGBB` in place.
/// Works on two pixels at a time because release builds favour size over
/// automatic vectorisation.
pub fn rgba_to_rgb(pixels: &mut [u32]) {
    const GREEN: u64 = 0x0000_FF00_0000_FF00;
    const LOW: u64 = 0x0000_00FF_0000_00FF;
    let (pairs, rest) = pixels.as_chunks_mut::<2>();
    for pair in pairs {
        let v = u64::from(pair[0]) | u64::from(pair[1]) << 32;
        let v = v & GREEN | (v & LOW) << 16 | v >> 16 & LOW;
        *pair = [v as u32, (v >> 32) as u32];
    }
    for p in rest {
        *p = *p & 0xFF00 | (*p & 0xFF) << 16 | *p >> 16 & 0xFF;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn swaps_red_and_blue_and_drops_alpha() {
        let bytes = [[1u8, 2, 3, 255], [250, 128, 0, 255], [9, 8, 7, 255]];
        let mut pixels = bytes.map(u32::from_le_bytes);
        rgba_to_rgb(&mut pixels);
        assert_eq!(pixels, [0x01_02_03, 0xFA_80_00, 0x09_08_07]);
    }
}
