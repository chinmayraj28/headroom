//! Text: three weights of Geist, rasterised on demand and cached.

use ab_glyph::{Font, FontRef, GlyphId, ScaleFont};
use std::collections::HashMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Weight {
    Regular,
    Medium,
    Semi,
}

/// Coverage bitmap of one glyph at one size and sub-pixel offset.
pub struct Bitmap {
    pub left: i32,
    pub top: i32,
    pub width: u32,
    pub coverage: Vec<u8>,
}

#[derive(PartialEq, Eq, Hash)]
struct Key {
    weight: Weight,
    glyph: u16,
    /// Size in 1/4 px.
    size: u16,
    /// Horizontal sub-pixel position in quarters.
    sub: u8,
}

pub struct Fonts {
    faces: [FontRef<'static>; 3],
    cache: HashMap<Key, Bitmap>,
}

/// Enough for every size on screen; beyond this the cache starts over.
const CACHE_LIMIT: usize = 1500;

impl Fonts {
    pub fn new() -> Fonts {
        let face = |b: &'static [u8]| FontRef::try_from_slice(b).expect("bundled font is valid");
        Fonts {
            faces: [
                face(include_bytes!("../../assets/fonts/Geist-Regular.ttf")),
                face(include_bytes!("../../assets/fonts/Geist-Medium.ttf")),
                face(include_bytes!("../../assets/fonts/Geist-SemiBold.ttf")),
            ],
            cache: HashMap::new(),
        }
    }

    fn face(&self, w: Weight) -> &FontRef<'static> {
        &self.faces[w as usize]
    }

    /// Advance of a character in pixels. In small text all digits share one
    /// width so live numbers don't jitter; headline numbers are set normally.
    pub fn advance(&self, ch: char, size: f32, w: Weight) -> f32 {
        let f = self.face(w).as_scaled(px_scale(self.face(w), size));
        let ch = if tabular(ch, size) { '0' } else { ch };
        f.h_advance(f.glyph_id(ch)) + tracking(size)
    }

    pub fn width(&self, s: &str, size: f32, w: Weight) -> f32 {
        s.chars().map(|c| self.advance(c, size, w)).sum()
    }

    /// How far a digit is nudged to sit centred in the shared digit width.
    pub fn digit_nudge(&self, ch: char, size: f32, w: Weight) -> f32 {
        if !tabular(ch, size) {
            return 0.0;
        }
        let f = self.face(w).as_scaled(px_scale(self.face(w), size));
        (f.h_advance(f.glyph_id('0')) - f.h_advance(f.glyph_id(ch))) / 2.0
    }

    pub fn glyph(&mut self, ch: char, size: f32, sub: u8, weight: Weight) -> &Bitmap {
        if self.cache.len() > CACHE_LIMIT {
            self.cache.clear();
        }
        let font = &self.faces[weight as usize];
        let mut id = font.glyph_id(ch);
        if id == GlyphId(0) {
            id = font.glyph_id('·');
        }
        let key = Key { weight, glyph: id.0, size: (size * 4.0).round() as u16, sub };
        self.cache.entry(key).or_insert_with(|| {
            let g = id.with_scale_and_position(px_scale(font, size), ab_glyph::point(sub as f32 / 4.0, 0.0));
            let Some(o) = font.outline_glyph(g) else {
                return Bitmap { left: 0, top: 0, width: 0, coverage: Vec::new() };
            };
            let b = o.px_bounds();
            let width = b.width().ceil() as u32;
            let height = b.height().ceil() as u32;
            let mut coverage = vec![0u8; (width * height) as usize];
            o.draw(|x, y, c| {
                if x < width && y < height {
                    // A touch of extra weight keeps small text from looking thin.
                    coverage[(y * width + x) as usize] = (c.clamp(0.0, 1.0).powf(0.85) * 255.0) as u8;
                }
            });
            Bitmap { left: b.min.x as i32, top: b.min.y as i32, width, coverage }
        })
    }
}

impl Default for Fonts {
    fn default() -> Self {
        Self::new()
    }
}

/// `size` means the em size, as in CSS; ab_glyph scales by ascent-to-descent.
fn px_scale(f: &FontRef<'static>, size: f32) -> ab_glyph::PxScale {
    let em = f.units_per_em().unwrap_or(1000.0);
    ab_glyph::PxScale::from(size * f.height_unscaled() / em)
}

fn tabular(ch: char, size: f32) -> bool {
    ch.is_ascii_digit() && size < 32.0
}

/// Large type is set tighter. `size` is in physical pixels, so this is
/// proportional rather than stepped.
fn tracking(size: f32) -> f32 {
    if size > 40.0 { -0.03 * size } else { -0.003 * size }
}
