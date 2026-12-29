//! Small pictures of a stack of cells, lit from the bottom: how full memory is.

use tiny_skia::{Color, FillRule, Paint, PathBuilder, Pixmap, Transform};

const COLUMNS: usize = 2;
const ROWS: usize = 4;

/// How many cells to light when this much is used.
pub fn lit_cells(used: f32) -> usize {
    (used * (COLUMNS * ROWS) as f32).round() as usize
}

/// The gauge in one colour, in the middle of a transparent picture.
pub fn gauge(lit: usize, width: u32, height: u32, ink: [u8; 3]) -> Option<Pixmap> {
    let mut picture = Pixmap::new(width, height)?;
    let [r, g, b] = ink;
    let (on, off) = (Color::from_rgba8(r, g, b, 255), Color::from_rgba8(r, g, b, 77));
    cells(&mut picture, height, lit, on, off);
    Some(picture)
}

/// The app icon, near enough, for windows of a system that has no better one.
#[cfg(target_os = "linux")]
pub fn app_icon(side: u32) -> Option<Pixmap> {
    let mut picture = Pixmap::new(side, side)?;
    let mut paint = Paint::default();
    paint.set_color(Color::from_rgba8(0x1A, 0x1F, 0x2A, 255));
    let (edge, size) = (side as f32 * 0.07, side as f32 * 0.86);
    let body = rounded(edge, edge, size, size, size * 0.22)?;
    picture.fill_path(&body, &paint, FillRule::Winding, Transform::identity(), None);
    let (mint, empty) = (Color::from_rgba8(0x7E, 0xE0, 0xBF, 255), Color::from_rgba8(0x8F, 0xA0, 0xBC, 80));
    cells(&mut picture, side * 6 / 10, 5, mint, empty);
    Some(picture)
}

/// Draws the cells about `height` tall, on whole pixels so that they stay sharp.
fn cells(picture: &mut Pixmap, height: u32, lit: usize, on: Color, off: Color) {
    let rows = ROWS as u32;
    let gap = ((height + 8) / 16).max(1);
    let tall = (height.saturating_sub(gap * (rows - 1)) / rows).max(1);
    let wide = (tall * 5 + 1) / 3;
    let left = picture.width().saturating_sub(wide * COLUMNS as u32 + gap) / 2;
    let top = picture.height().saturating_sub(tall * rows + gap * (rows - 1)) / 2;

    let mut paint = Paint::default();
    for i in 0..COLUMNS * ROWS {
        let (column, row) = ((i % COLUMNS) as u32, (ROWS - 1 - i / COLUMNS) as u32);
        paint.set_color(if i < lit { on } else { off });
        let (x, y) = (left + column * (wide + gap), top + row * (tall + gap));
        if let Some(cell) = rounded(x as f32, y as f32, wide as f32, tall as f32, tall as f32 / 4.0) {
            picture.fill_path(&cell, &paint, FillRule::Winding, Transform::identity(), None);
        }
    }
}

fn rounded(x: f32, y: f32, w: f32, h: f32, r: f32) -> Option<tiny_skia::Path> {
    let (right, bottom) = (x + w, y + h);
    let mut p = PathBuilder::new();
    p.move_to(x + r, y);
    p.line_to(right - r, y);
    p.quad_to(right, y, right, y + r);
    p.line_to(right, bottom - r);
    p.quad_to(right, bottom, right - r, bottom);
    p.line_to(x + r, bottom);
    p.quad_to(x, bottom, x, bottom - r);
    p.line_to(x, y + r);
    p.quad_to(x, y, x + r, y);
    p.close();
    p.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gauge_fills_with_use() {
        assert_eq!([0.0, 0.5, 0.78, 1.0].map(lit_cells), [0, 4, 6, 8]);
        let ink = |lit| {
            let picture = gauge(lit, 22, 32, [0, 0, 0]).unwrap();
            picture.pixels().iter().map(|p| u32::from(p.alpha())).sum::<u32>()
        };
        assert!(ink(0) < ink(5) && ink(5) < ink(8));
    }

    #[test]
    fn cells_fit_every_size() {
        for side in 14..=64 {
            let picture = gauge(8, side, side, [255; 3]).unwrap();
            let row = |y: u32| (0..side).any(|x| picture.pixel(x, y).unwrap().alpha() > 0);
            // At most a couple of empty rows, and the same number above and below.
            let above = (0..side).position(row).unwrap();
            let below = (0..side).rev().position(row).unwrap();
            assert!(above <= 2 && below.abs_diff(above) <= 1, "{side}: {above} above, {below} below");
        }
    }
}
