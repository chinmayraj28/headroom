//! Line graphs of recent history. The newest reading is always at the right edge.

use super::paint::{Canvas, Rect};
use super::theme::Rgba;
use std::collections::VecDeque;
use tiny_skia::PathBuilder;

/// Draw the last `count` readings, scaled so `max` touches the top.
#[allow(clippy::too_many_arguments)]
pub fn area(c: &mut Canvas, r: Rect, data: &VecDeque<f32>, count: usize, max: f32, width: f32, line: Rgba, fill: f32) {
    let shown = data.len().min(count);
    if shown < 2 || max <= 0.0 {
        return;
    }
    let step = r.w / (count - 1) as f32;
    let x0 = r.right() - step * (shown - 1) as f32;
    let pts: Vec<(f32, f32)> = data
        .iter()
        .skip(data.len() - shown)
        .enumerate()
        .map(|(i, v)| (x0 + step * i as f32, r.bottom() - (v / max).clamp(0.0, 1.0) * r.h))
        .collect();

    // Horizontal-tangent curves: smooth, and never overshoot a real reading.
    let trace = |b: &mut PathBuilder| {
        for w in pts.windows(2) {
            let ((x0, y0), (x1, y1)) = (w[0], w[1]);
            let m = (x0 + x1) / 2.0;
            b.cubic_to(m, y0, m, y1, x1, y1);
        }
    };
    if fill > 0.0 {
        let mut b = PathBuilder::new();
        b.move_to(pts[0].0, r.bottom());
        b.line_to(pts[0].0, pts[0].1);
        trace(&mut b);
        b.line_to(r.right(), r.bottom());
        b.close();
        if let Some(p) = b.finish() {
            c.path_fade(&p, r.y, r.bottom(), line.alpha(fill), line.alpha(fill * 0.12));
        }
    }
    let mut b = PathBuilder::new();
    b.move_to(pts[0].0, pts[0].1);
    trace(&mut b);
    if let Some(p) = b.finish() {
        c.stroke(&p, width, line);
    }
}

/// A round number at or above the largest recent value, for graphs without a natural maximum.
pub fn ceiling(data: &VecDeque<f32>, count: usize, floor: f32) -> f32 {
    let peak = data.iter().rev().take(count).copied().fold(floor, f32::max);
    let p = 10f32.powf(peak.log10().floor());
    [1.0, 2.0, 2.5, 5.0, 10.0].into_iter().map(|k| k * p).find(|&v| v >= peak).unwrap_or(peak)
}
