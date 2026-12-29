//! "Dial": a big gauge up front, and a board of graphs behind it.

use super::chart::{area, ceiling};
use super::format as f;
use super::paint::*;
use super::signal::stats;
use super::text::Weight::*;
use super::theme::{Metric, Rgba, Theme};
use super::widgets::*;
use super::*;
use crate::model::{CoreKind, GB, Health};
use crate::words;

pub(super) fn simple(s: &mut State, _: &History, c: &mut Canvas, t: &Theme) {
    let (w, h) = c.size();
    let m = s.snap.memory;
    let health = Health::of(&m);
    let mark = t.health(health);
    title_controls(s, c, t.switch());

    let (cx, cy, r) = (w / 2.0, 162.0, 92.0);
    // Three quarters of a circle, open at the bottom.
    let turn = |v: f32| -0.375 + 0.75 * v.min(1.0);
    let part = |b: u64| b as f32 / m.total as f32;
    let color = if health >= Health::Strained { mark } else { t.metric(Metric::Memory, 0.0) };
    c.arc(cx, cy, r, turn(0.0), turn(1.0), 18.0, t.line);
    let ends = [part(m.app + m.wired + m.compressed), part(m.app + m.wired), part(m.app)];
    for (v, k) in ends.into_iter().zip([0.42, 0.68, 1.0]) {
        c.arc(cx, cy, r, turn(0.0), turn(v), 18.0, color.over(t.ground, k));
    }
    let free = f::mem(m.available());
    let (number, unit) = free.split_once(' ').unwrap_or((&free, ""));
    c.text(number, cx, cy - 8.0, Align::Center, style(54.0, Semi, t.ink));
    let of = format!("{unit} free of {} GB", (m.total as f64 / GB as f64).round());
    c.text(&of, cx, cy + 32.0, Align::Center, style(13.0, Medium, t.ink2));
    let word = style(15.0, Semi, mark);
    let ww = c.text_width(health.word(), word);
    c.circle(cx - ww / 2.0 - 5.0, cy + 78.0, 4.0, mark);
    c.text(health.word(), cx + 6.0, cy + 78.0, Align::Center, word);
    if c.hit(rect(cx - r, cy - r, 2.0 * r, 2.0 * r), Action::Do(Do::Open(Page::Memory))) {
        let text = format!(
            "Apps {}, system {}, compressed {}. Another {} is reusable and counts as free.",
            f::mem(m.app),
            f::mem(m.wired),
            f::mem(m.compressed),
            f::mem(m.cached)
        );
        s.tip = Some((rect(cx - r, cy, 2.0 * r, 58.0), text));
    }

    let col = (w - 24.0 - 16.0) / 3.0;
    for (i, st) in stats(s).into_iter().enumerate() {
        let q = rect(12.0 + (col + 8.0) * i as f32, 268.0, col, 62.0);
        let over = c.hit(q, Action::Do(Do::Open(st.page)));
        c.round(q, 12.0, if over { t.hover } else { t.card });
        let metric = [Metric::Processor, Metric::Storage, page_metric(st.page)][i];
        let color = if st.alarm >= 0.95 { t.health(Health::Critical) } else { t.metric(metric, 0.0) };
        c.ring(q.x + 24.0, q.mid(), 13.0, 5.0, t.line);
        c.arc(q.x + 24.0, q.mid(), 13.0, 0.0, st.fill.clamp(0.0, 1.0), 5.0, color);
        // "58.2 GB" is a digit too long for this space.
        let value = if i == 1 { round_gb(s.snap.disk.free) } else { st.value };
        c.text_fit(&value, q.x + 46.0, q.mid() - 8.0, q.w - 50.0, style(14.0, Semi, t.ink));
        c.text_fit(
            if i == 1 { "Free disk" } else { st.name },
            q.x + 46.0,
            q.mid() + 10.0,
            q.w - 50.0,
            style(11.0, Medium, t.ink2),
        );
    }

    let card = rect(12.0, 338.0, w - 24.0, h + 40.0 - 338.0);
    c.round(card, 12.0, t.card);
    super::signal::list_title(s, c, t, card.x + 14.0, card.right() - 14.0, 358.0);
    let body = rect(card.x + 14.0, 374.0, card.w - 28.0, h - 374.0);
    list(s, c, t, body, ListId::Simple, RowStyle::Plain, true, "", t.card);
}

fn round_gb(b: u64) -> String {
    if b >= 1_000_000_000_000 { f::disk(b) } else { format!("{:.0} GB", b as f64 / 1e9) }
}

fn page_metric(p: Page) -> Metric {
    match p {
        Page::Memory | Page::Processes => Metric::Memory,
        Page::Processor => Metric::Processor,
        Page::Storage => Metric::Storage,
        Page::Network => Metric::Network,
        Page::Graphics => Metric::Graphics,
        Page::Battery => Metric::Battery,
    }
}

/// Card with a title and a figure; opens its page. Returns the space inside.
fn card(c: &mut Canvas, t: &Theme, q: Rect, page: Page, value: &str) -> Rect {
    let over = c.hit(q, Action::Do(Do::Open(page)));
    c.round(q, 13.0, if over { t.hover } else { t.card });
    let color = t.metric(page_metric(page), 0.0);
    let w = c.text(page.title(), q.x + 14.0, q.y + 20.0, Align::Left, style(13.0, Semi, color));
    let st = style(13.0, Semi, t.ink);
    if c.text_width(value, st) < q.w - w - 38.0 {
        c.text(value, q.right() - 14.0, q.y + 20.0, Align::Right, st);
    }
    rect(q.x + 14.0, q.y + 38.0, q.w - 28.0, q.h - 52.0)
}

pub(super) fn advanced(s: &mut State, h: &History, c: &mut Canvas, t: &Theme) {
    let (w, height) = c.size();
    let health = Health::of(&s.snap.memory);
    let x = words::TITLE_INSET
        + c.text(health.word(), words::TITLE_INSET, TITLE_MID, Align::Left, style(13.0, Semi, t.health(health)));
    if w > 480.0 {
        pace(s, c, x + 18.0, None, TITLE_MID, t.ink2);
    }
    title_controls(s, c, t.switch());
    if s.page_open {
        pages::draw(s, h, c, t, rect(24.0, 46.0, w - 48.0, height - 46.0), s.page, true);
        return;
    }

    let gap = 10.0;
    let (x0, mut y) = (12.0, 42.0);
    let full = w - 24.0;
    let wide = w >= 640.0;
    let third = if wide { (full - 2.0 * gap) / 3.0 } else { (full - gap) / 2.0 };
    let tall = if wide { 196.0 } else { 150.0 };

    let q = rect(x0, y, if wide { third * 2.0 + gap } else { full }, tall);
    processor(s, h, c, t, q);
    if wide {
        memory(s, h, c, t, rect(x0 + 2.0 * (third + gap), y, third, tall), true);
    }
    y += tall + gap;

    let low = if wide { 122.0 } else { 104.0 };
    let mut small: Vec<Page> = vec![Page::Network, Page::Storage];
    if !wide {
        small.insert(0, Page::Memory);
    }
    // The last slot goes to graphics, or to battery on the odd Mac without a readable GPU.
    small.extend(if s.snap.gpu.is_some() { Some(Page::Graphics) } else { s.snap.battery.map(|_| Page::Battery) });
    let cols = if wide { small.len().min(3) } else { 2 };
    let each = (full - gap * (cols - 1) as f32) / cols as f32;
    for (i, &p) in small.iter().enumerate() {
        let q = rect(x0 + (i % cols) as f32 * (each + gap), y + (i / cols) as f32 * (low + gap), each, low);
        small_card(s, h, c, t, q, p);
    }
    y += small.len().div_ceil(cols) as f32 * (low + gap);

    if height - y > 80.0 {
        let q = rect(x0, y, full, height - y + 40.0);
        c.round(q, 13.0, t.card);
        let inner = rect(q.x + 14.0, q.y + 6.0, q.w - 28.0, 28.0);
        table_header(s, c, t, inner, "Apps");
        let st = style(12.0, Medium, t.ink3);
        link(c, "Search all", inner.x + 46.0, inner.mid(), Align::Left, st, Do::Open(Page::Processes));
        let body = rect(inner.x, q.y + 38.0, inner.w, height - q.y - 38.0);
        list(s, c, t, body, ListId::Overview, RowStyle::Table, true, "", t.card);
    }
}

fn grid(c: &mut Canvas, t: &Theme, p: Rect) {
    for k in [0.0, 0.5, 1.0] {
        c.fill(rect(p.x, p.y + p.h * k, p.w, 1.0), t.line);
    }
}

fn processor(s: &State, h: &History, c: &mut Canvas, t: &Theme, q: Rect) {
    let cpu = &s.snap.cpu;
    let n = cpu.cores.len();
    let p = card(c, t, q, Page::Processor, &format!("{} of {n} cores", f::pct(cpu.total())));
    let color = t.metric(Metric::Processor, 0.0);
    // Per-core graphs need about 45 points each to be readable.
    let cores = n > 0 && p.w / n as f32 > 45.0 && q.h > 180.0;
    let main = rect(p.x, p.y + 4.0, p.w, if cores { p.h - 52.0 } else { p.h });
    grid(c, t, main);
    area(c, main, &h.cpu, s.span(), 1.0, 2.0, color, 0.32);
    if !cores {
        return;
    }
    let gap = 8.0;
    let cw = (p.w - gap * (n - 1) as f32) / n as f32;
    let efficient = cpu.cores.iter().filter(|c| c.kind == CoreKind::Efficiency).count();
    let (mut e, mut pf) = (0, 0);
    for (i, (kind, series)) in h.cores.iter().enumerate() {
        let (letter, k) = match kind {
            CoreKind::Efficiency => (&mut e, "E"),
            CoreKind::Performance => (&mut pf, if efficient > 0 { "P" } else { "" }),
        };
        *letter += 1;
        let label = format!("{k}{letter}");
        let x = p.x + (cw + gap) * i as f32;
        area(c, rect(x, q.bottom() - 48.0, cw, 20.0), series, 30, 1.0, 1.25, color, 0.25);
        c.text(&label, x, q.bottom() - 17.0, Align::Left, style(11.0, Medium, t.ink3));
        let load = series.back().copied().unwrap_or(0.0);
        c.text(&f::pct(load), x + cw, q.bottom() - 17.0, Align::Right, style(11.0, Medium, t.ink2));
    }
}

fn memory(s: &State, h: &History, c: &mut Canvas, t: &Theme, q: Rect, amounts: bool) {
    let m = s.snap.memory;
    let color = memory_color(s, t);
    let p = card(c, t, q, Page::Memory, &format!("{} of {:.0}", f::mem(m.used()), m.total as f64 / GB as f64));
    let g = rect(p.x, p.y + 4.0, p.w, if amounts { 62.0 } else { p.h });
    c.fill(rect(g.x, g.bottom(), g.w, 1.0), t.line);
    area(c, g, &h.memory, s.span(), 1.0, 2.0, color, 0.32);
    if !amounts {
        return;
    }
    let kinds = [("Apps", m.app), ("System", m.wired), ("Compressed", m.compressed), ("Swap", m.swap_used)];
    for (i, (n, v)) in kinds.into_iter().enumerate() {
        let (x, y) = (p.x + (i % 2) as f32 * p.w / 2.0, g.bottom() + 18.0 + (i / 2) as f32 * 37.0);
        c.text(n, x, y, Align::Left, style(11.0, Medium, t.ink2));
        c.text(&f::mem(v), x, y + 16.0, Align::Left, style(13.0, Semi, t.ink));
    }
}

/// Blue, unless memory is in real trouble.
fn memory_color(s: &State, t: &Theme) -> Rgba {
    match Health::of(&s.snap.memory) {
        h if h >= Health::Strained => t.health(h),
        _ => t.metric(Metric::Memory, 0.0),
    }
}

fn small_card(s: &State, h: &History, c: &mut Canvas, t: &Theme, q: Rect, p: Page) {
    let n = s.span();
    let color = t.metric(page_metric(p), 0.0);
    match p {
        Page::Memory => memory(s, h, c, t, q, false),
        Page::Network => {
            let r = card(c, t, q, p, &format!("↓ {}", f::rate(s.snap.network.down)));
            let half = (r.h - 6.0) / 2.0;
            // Both on one scale, so the taller one really is the bigger one.
            let max = ceiling(&h.down, n, 1e4).max(ceiling(&h.up, n, 1e4));
            area(c, rect(r.x, r.y, r.w, half), &h.down, n, max, 1.75, color, 0.3);
            area(c, rect(r.x, r.y + half + 6.0, r.w, half), &h.up, n, max, 1.75, color.alpha(0.65), 0.2);
        }
        Page::Storage => {
            let d = s.snap.disk;
            let r = card(c, t, q, p, &format!("{} free", f::disk(d.free)));
            let used = if d.total == 0 { 0.0 } else { 1.0 - d.free as f32 / d.total as f32 };
            area(c, rect(r.x, r.y, r.w, r.h - 16.0), &h.read, n, ceiling(&h.read, n, 1e6), 1.75, color, 0.3);
            bar(c, rect(r.x, r.bottom() - 6.0, r.w, 6.0), used, t.line, color);
        }
        Page::Graphics => {
            let load = s.snap.gpu.as_ref().map_or(0.0, |g| g.load);
            let r = card(c, t, q, p, &f::pct(load));
            area(c, r, &h.gpu, n, 1.0, 1.75, color, 0.3);
        }
        _ => {
            let level = s.snap.battery.map_or(0.0, |b| b.level);
            let r = card(c, t, q, p, &f::pct(level));
            bar(c, rect(r.x, r.mid() - 4.0, r.w, 8.0), level, t.line, color);
        }
    }
}
