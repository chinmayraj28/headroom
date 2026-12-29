//! A small drawing kit over tiny-skia, in logical points.

use super::Action;
use super::text::{Fonts, Weight};
use super::theme::Rgba;
use tiny_skia::{
    Color, FillRule, FilterQuality, GradientStop, LineCap, LineJoin, LinearGradient, Paint, Path, PathBuilder, Pixmap,
    PixmapMut, PixmapPaint, Point, PremultipliedColorU8, Shader, SpreadMode, Stroke, Transform,
};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

pub const fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect { x, y, w, h }
}

impl Rect {
    pub fn right(&self) -> f32 {
        self.x + self.w
    }
    pub fn bottom(&self) -> f32 {
        self.y + self.h
    }
    pub fn mid(&self) -> f32 {
        self.y + self.h / 2.0
    }
    pub fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.x && x < self.right() && y >= self.y && y < self.bottom()
    }
    pub fn inset(&self, dx: f32, dy: f32) -> Rect {
        rect(self.x + dx, self.y + dy, self.w - 2.0 * dx, self.h - 2.0 * dy)
    }
}

#[derive(Clone, Copy, PartialEq)]
pub enum Align {
    Left,
    Right,
    Center,
}

/// Something clickable drawn this frame.
pub struct Hit {
    pub rect: Rect,
    pub action: Action,
}

#[derive(Clone, Copy)]
pub struct Style {
    pub size: f32,
    pub weight: Weight,
    pub color: Rgba,
}

pub const fn style(size: f32, weight: Weight, color: Rgba) -> Style {
    Style { size, weight, color }
}

pub struct Canvas<'a> {
    data: &'a mut [u8],
    width: u32,
    height: u32,
    pub scale: f32,
    fonts: &'a mut Fonts,
    hits: &'a mut Vec<Hit>,
    pointer: Option<(f32, f32)>,
    /// Visible rows in pixels; drawing and hit testing outside is dropped.
    clip: (u32, u32),
}

impl<'a> Canvas<'a> {
    pub fn new(
        target: &'a mut PixmapMut,
        scale: f32,
        fonts: &'a mut Fonts,
        hits: &'a mut Vec<Hit>,
        pointer: Option<(f32, f32)>,
    ) -> Canvas<'a> {
        let (width, height) = (target.width(), target.height());
        hits.clear();
        Canvas { data: target.data_mut(), width, height, scale, fonts, hits, pointer, clip: (0, height) }
    }

    /// Size in points.
    pub fn size(&self) -> (f32, f32) {
        (self.width as f32 / self.scale, self.height as f32 / self.scale)
    }

    /// Restrict drawing to a horizontal band while `f` runs.
    pub fn clipped<T>(&mut self, top: f32, bottom: f32, f: impl FnOnce(&mut Self) -> T) -> T {
        let old = self.clip;
        let px = |v: f32| ((v * self.scale).round().max(0.0) as u32).min(self.height);
        self.clip = (px(top).max(old.0), px(bottom).min(old.1));
        let out = f(self);
        self.clip = old;
        out
    }

    /// Pixels are stored row by row, so a band of rows is itself a pixmap:
    /// clipping costs nothing.
    fn band(&mut self, f: impl FnOnce(&mut PixmapMut, Transform)) {
        let (y0, y1) = self.clip;
        if y1 <= y0 {
            return;
        }
        let stride = self.width as usize * 4;
        let rows = &mut self.data[y0 as usize * stride..y1 as usize * stride];
        if let Some(mut px) = PixmapMut::from_bytes(rows, self.width, y1 - y0) {
            let t = Transform::from_scale(self.scale, self.scale).post_translate(0.0, -(y0 as f32));
            f(&mut px, t);
        }
    }

    // ---- interaction ----

    fn visible(&self, r: Rect) -> Option<Rect> {
        let top = r.y.max(self.clip.0 as f32 / self.scale);
        let bottom = r.bottom().min(self.clip.1 as f32 / self.scale);
        (bottom > top).then(|| rect(r.x, top, r.w, bottom - top))
    }

    /// Is the pointer over this area?
    pub fn hovering(&self, r: Rect) -> bool {
        let Some((x, y)) = self.pointer else { return false };
        self.visible(r).is_some_and(|r| r.contains(x, y))
    }

    /// Make an area clickable. Later areas sit on top of earlier ones.
    /// Returns whether the pointer is over it.
    pub fn hit(&mut self, r: Rect, action: Action) -> bool {
        if let Some(v) = self.visible(r) {
            self.hits.push(Hit { rect: v, action });
        }
        self.hovering(r)
    }

    pub fn pointer(&self) -> Option<(f32, f32)> {
        self.pointer
    }

    /// Hide the pointer from everything drawn next (used beneath a menu).
    pub fn set_pointer(&mut self, p: Option<(f32, f32)>) {
        self.pointer = p;
    }

    // ---- shapes ----

    pub fn fill(&mut self, r: Rect, c: Rgba) {
        // Snap to whole pixels so edges stay crisp.
        let s = self.scale;
        let snap = |v: f32| (v * s).round() / s;
        let (x0, y0, x1, y1) = (snap(r.x), snap(r.y), snap(r.right()), snap(r.bottom()));
        let Some(q) = tiny_skia::Rect::from_ltrb(x0, y0, x1.max(x0 + 1.0 / s), y1.max(y0 + 1.0 / s)) else { return };
        let mut p = paint(c);
        p.anti_alias = false;
        self.band(|px, t| px.fill_rect(q, &p, t, None));
    }

    pub fn round(&mut self, r: Rect, radius: f32, c: Rgba) {
        if let Some(path) = rounded(r, radius) {
            self.path(&path, c);
        }
    }

    pub fn round_line(&mut self, r: Rect, radius: f32, width: f32, c: Rgba) {
        let h = width / 2.0;
        if let Some(path) = rounded(r.inset(h, h), radius - h) {
            self.stroke(&path, width, c);
        }
    }

    pub fn path(&mut self, path: &Path, c: Rgba) {
        self.band(|px, t| px.fill_path(path, &paint(c), FillRule::Winding, t, None));
    }

    pub fn stroke(&mut self, path: &Path, width: f32, c: Rgba) {
        let s = Stroke { width, line_cap: LineCap::Round, line_join: LineJoin::Round, ..Default::default() };
        self.band(|px, t| px.stroke_path(path, &paint(c), &s, t, None));
    }

    pub fn polyline(&mut self, points: &[(f32, f32)], width: f32, c: Rgba) {
        let mut b = PathBuilder::new();
        for (i, &(x, y)) in points.iter().enumerate() {
            if i == 0 { b.move_to(x, y) } else { b.line_to(x, y) }
        }
        if let Some(p) = b.finish() {
            self.stroke(&p, width, c);
        }
    }

    pub fn circle(&mut self, x: f32, y: f32, r: f32, c: Rgba) {
        if let Some(p) = PathBuilder::from_circle(x, y, r) {
            self.path(&p, c);
        }
    }

    pub fn ring(&mut self, x: f32, y: f32, r: f32, width: f32, c: Rgba) {
        if let Some(p) = PathBuilder::from_circle(x, y, r) {
            self.stroke(&p, width, c);
        }
    }

    /// Thick arc from `a` to `b`, in turns clockwise from the top.
    #[allow(clippy::too_many_arguments)]
    pub fn arc(&mut self, cx: f32, cy: f32, r: f32, a: f32, b: f32, width: f32, c: Rgba) {
        let n = ((b - a).abs() * 96.0).ceil().max(2.0) as usize;
        let points: Vec<(f32, f32)> = (0..=n)
            .map(|i| {
                let t = (a + (b - a) * i as f32 / n as f32) * std::f32::consts::TAU;
                (cx + r * t.sin(), cy - r * t.cos())
            })
            .collect();
        self.polyline(&points, width, c);
    }

    /// Fill a path with a vertical fade between two colours.
    pub fn path_fade(&mut self, path: &Path, y0: f32, y1: f32, a: Rgba, b: Rgba) {
        let stops = vec![GradientStop::new(0.0, color(a)), GradientStop::new(1.0, color(b))];
        let g = LinearGradient::new(
            Point::from_xy(0.0, y0),
            Point::from_xy(0.0, y1),
            stops,
            SpreadMode::Pad,
            Transform::identity(),
        );
        let p = Paint { shader: g.unwrap_or(Shader::SolidColor(color(a))), anti_alias: true, ..Default::default() };
        self.band(|px, t| px.fill_path(path, &p, FillRule::Winding, t, None));
    }

    /// Soft edge where scrolling content meets something fixed.
    pub fn fade(&mut self, r: Rect, a: Rgba, b: Rgba) {
        if let Some(q) = tiny_skia::Rect::from_xywh(r.x, r.y, r.w, r.h) {
            self.path_fade(&PathBuilder::from_rect(q), r.y, r.bottom(), a, b);
        }
    }

    pub fn image(&mut self, img: &Pixmap, r: Rect) {
        let k = r.w / img.width() as f32;
        let p = PixmapPaint { quality: FilterQuality::Bilinear, ..Default::default() };
        self.band(|px, t| {
            let t = t.pre_translate(r.x, r.y).pre_scale(k, k);
            px.draw_pixmap(0, 0, img.as_ref(), &p, t, None);
        });
    }

    // ---- text ----

    pub fn text_width(&self, s: &str, st: Style) -> f32 {
        self.fonts.width(s, st.size * self.scale, st.weight) / self.scale
    }

    /// Draw one line, vertically centred (by capital height) on `mid`.
    /// Returns its width.
    pub fn text(&mut self, s: &str, x: f32, mid: f32, align: Align, st: Style) -> f32 {
        let w = self.text_width(s, st);
        let left = match align {
            Align::Left => x,
            Align::Right => x - w,
            Align::Center => x - w / 2.0,
        };
        let size = st.size * self.scale;
        // Geist's capitals are 0.71 em tall.
        let baseline = (mid * self.scale + size * 0.355).round() as i32;
        let mut pen = left * self.scale;
        for ch in s.chars() {
            let at = pen + self.fonts.digit_nudge(ch, size, st.weight);
            self.glyph(ch, at, baseline, size, st);
            pen += self.fonts.advance(ch, size, st.weight);
        }
        w
    }

    /// Like [`text`](Self::text) but shortened with an ellipsis to fit `max`.
    pub fn text_fit(&mut self, s: &str, x: f32, mid: f32, max: f32, st: Style) -> f32 {
        if self.text_width(s, st) <= max {
            return self.text(s, x, mid, Align::Left, st);
        }
        let mut room = max - self.text_width("…", st);
        let mut short = String::new();
        for ch in s.chars() {
            room -= self.fonts.advance(ch, st.size * self.scale, st.weight) / self.scale;
            if room < 0.0 {
                break;
            }
            short.push(ch);
        }
        let short = format!("{}…", short.trim_end());
        self.text(&short, x, mid, Align::Left, st)
    }

    /// Wrap to `max` width. Returns the lines.
    pub fn wrap(&self, s: &str, max: f32, st: Style) -> Vec<String> {
        let mut lines = vec![String::new()];
        for word in s.split(' ') {
            let line = lines.last_mut().expect("never empty");
            let next = if line.is_empty() { word.to_string() } else { format!("{line} {word}") };
            if self.text_width(&next, st) > max && !line.is_empty() {
                lines.push(word.to_string());
            } else {
                *line = next;
            }
        }
        lines
    }

    fn glyph(&mut self, ch: char, x: f32, baseline: i32, size: f32, st: Style) {
        let q = (x * 4.0).round() as i32;
        let (ix, sub) = (q.div_euclid(4), q.rem_euclid(4) as u8);
        let g = self.fonts.glyph(ch, size, sub, st.weight);
        if g.width == 0 {
            return;
        }
        let Rgba(r, gr, b, a) = st.color;
        for (row, line) in g.coverage.chunks_exact(g.width as usize).enumerate() {
            let y = baseline + g.top + row as i32;
            if y < self.clip.0 as i32 || y >= self.clip.1 as i32 {
                continue;
            }
            for (col, &cov) in line.iter().enumerate() {
                let x = ix + g.left + col as i32;
                if cov == 0 || x < 0 || x >= self.width as i32 {
                    continue;
                }
                let at = (y as usize * self.width as usize + x as usize) * 4;
                let k = cov as u32 * a as u32 / 255;
                let inv = 255 - k;
                let d = &mut self.data[at..at + 4];
                for (d, s) in d.iter_mut().zip([r, gr, b, 255]) {
                    *d = ((s as u32 * k + *d as u32 * inv + 127) / 255) as u8;
                }
            }
        }
    }
}

fn color(c: Rgba) -> Color {
    Color::from_rgba8(c.0, c.1, c.2, c.3)
}

fn paint(c: Rgba) -> Paint<'static> {
    let mut p = Paint::default();
    p.set_color(color(c));
    p
}

pub fn rounded(r: Rect, radius: f32) -> Option<Path> {
    if r.w <= 0.0 || r.h <= 0.0 {
        return None;
    }
    let q = radius.clamp(0.0, r.w.min(r.h) / 2.0);
    // Control point distance that makes a cubic approximate a quarter circle.
    let k = q * 0.4477;
    let (l, t, rt, b) = (r.x, r.y, r.right(), r.bottom());
    let mut p = PathBuilder::new();
    p.move_to(l + q, t);
    p.line_to(rt - q, t);
    p.cubic_to(rt - k, t, rt, t + k, rt, t + q);
    p.line_to(rt, b - q);
    p.cubic_to(rt, b - k, rt - k, b, rt - q, b);
    p.line_to(l + q, b);
    p.cubic_to(l + k, b, l, b - k, l, b - q);
    p.line_to(l, t + q);
    p.cubic_to(l, t + k, l + k, t, l + q, t);
    p.close();
    p.finish()
}

/// Straight RGBA to a premultiplied pixmap.
pub fn to_pixmap(size: u32, rgba: &[u8]) -> Option<Pixmap> {
    let mut px = Pixmap::new(size, size)?;
    if rgba.len() != px.data().len() {
        return None;
    }
    for (d, s) in px.pixels_mut().iter_mut().zip(rgba.as_chunks::<4>().0) {
        let m = |c: u8| (c as u32 * s[3] as u32 / 255) as u8;
        *d = PremultipliedColorU8::from_rgba(m(s[0]), m(s[1]), m(s[2]), s[3])?;
    }
    Some(px)
}
