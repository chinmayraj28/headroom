//! Detail pages, shared by the advanced view of every look.

use super::chart::{area, ceiling};
use super::format as f;
use super::paint::*;
use super::text::Weight::*;
use super::theme::{Metric, Rgba, Theme};
use super::widgets::*;
use super::*;
use crate::model::CoreKind;

impl Page {
    pub(super) fn title(self) -> &'static str {
        match self {
            Page::Memory => "Memory",
            Page::Processor => "Processor",
            Page::Processes => "Processes",
            Page::Storage => "Storage",
            Page::Network => "Network",
            Page::Graphics => "Graphics",
            Page::Battery => "Battery",
        }
    }
}

/// Draw `page` into `r`. `back` adds a way out, for looks where pages open over an overview.
pub(super) fn draw(s: &mut State, h: &History, c: &mut Canvas, t: &Theme, mut r: Rect, page: Page, back: bool) {
    if back {
        let st = style(13.0, Medium, t.ink2);
        let q = rect(r.x - 8.0, r.y - 2.0, 74.0, 26.0);
        if c.hit(q, Action::Do(Do::Back)) {
            c.round(q, 7.0, t.ink.alpha(0.08));
        }
        let y = q.mid();
        c.polyline(&[(r.x + 5.0, y - 4.5), (r.x + 0.5, y), (r.x + 5.0, y + 4.5)], 1.6, t.ink2);
        c.text("All", r.x + 14.0, y, Align::Left, st);
        c.text(page.title(), r.x + r.w / 2.0, y, Align::Center, style(13.0, Semi, t.ink));
        r = rect(r.x, r.y + 34.0, r.w, r.h - 34.0);
    }
    match page {
        Page::Memory => memory(s, h, c, t, r),
        Page::Processor => processor(s, h, c, t, r),
        Page::Processes => processes(s, c, t, r),
        Page::Storage => storage(s, h, c, t, r),
        Page::Network => network(s, h, c, t, r),
        Page::Graphics => graphics(s, h, c, t, r),
        Page::Battery => battery(s, c, t, r),
    }
}

/// Headline figure with a quiet explanation. Returns where content starts.
fn headline(s: &State, c: &mut Canvas, t: &Theme, r: Rect, value: &str, rest: &str, spans: bool) -> f32 {
    let w = c.text(value, r.x - 1.0, r.y + 20.0, Align::Left, style(34.0, Semi, t.ink));
    let limit = r.w - w - 10.0 - if spans { 118.0 } else { 0.0 };
    let st = style(14.0, Regular, t.ink2);
    if c.text_width(rest, st) <= limit {
        c.text(rest, r.x + w + 9.0, r.y + 25.0, Align::Left, st);
        if spans {
            span_switch(s, c, t, r.right(), r.y + 20.0);
        }
        r.y + 56.0
    } else {
        if spans {
            span_switch(s, c, t, r.right(), r.y + 20.0);
        }
        c.text_fit(rest, r.x, r.y + 50.0, r.w, st);
        r.y + 74.0
    }
}

fn graph_height(r: Rect) -> f32 {
    (r.h * 0.3).clamp(96.0, 230.0)
}

fn memory(s: &mut State, h: &History, c: &mut Canvas, t: &Theme, r: Rect) {
    let m = s.snap.memory;
    let gigs = m.total as f32 / crate::model::GB as f32;
    let y = headline(s, c, t, r, &f::mem(m.used()), &format!("used of {gigs:.0} GB"), true);
    let gh = graph_height(r);
    let color = t.metric(Metric::Memory, if t.look == Look::Signal { level_of(s) } else { 0.0 });
    graph(s, c, t, rect(r.x, y, r.w, gh), &h.memory, 1.0, color, |v| gigabytes(v * gigs));
    let y = y + gh + 14.0;
    let fills = shades(color, t.ground);
    cells(c, rect(r.x, y, r.w, 30.0), &m, fills, t.ink3.alpha(0.5));
    let cols = if r.w < 460.0 { 3 } else { 5 };
    for i in 0..5 {
        let x = r.x + (i % cols) as f32 * r.w / cols as f32;
        let ky = y + 50.0 + (i / cols) as f32 * 42.0;
        kind(s, c, i, x, ky, fills.get(i).copied(), t.ink, t.ink2);
    }
    let y = y + 88.0 + (4 / cols) as f32 * 42.0;
    apps_below(s, c, t, rect(r.x, y, r.w, r.bottom() - y), Page::Memory);
}

/// Whole numbers for the scale, a decimal for readings in between.
fn gigabytes(v: f32) -> String {
    if (v - v.round()).abs() < 0.05 { format!("{v:.0} GB") } else { format!("{v:.1} GB") }
}

/// How alarming memory is, as a load, so its graph matches the health colour.
fn level_of(s: &State) -> f32 {
    use crate::model::Health;
    match Health::of(&s.snap.memory) {
        Health::Healthy => 0.0,
        Health::Busy => 0.8,
        Health::Strained => 0.9,
        Health::Critical => 1.0,
    }
}

/// Four steps of one colour, for the four kinds of memory.
pub(super) fn shades(c: Rgba, under: Rgba) -> [Rgba; 4] {
    [1.0, 0.66, 0.42, 0.22].map(|k| c.over(under, k))
}

/// Rule, column titles, and the list of apps filling the rest of a page.
fn apps_below(s: &mut State, c: &mut Canvas, t: &Theme, r: Rect, page: Page) {
    if r.h < 70.0 {
        return;
    }
    c.fill(rect(r.x, r.y, r.w, 1.0), t.line);
    table_header(s, c, t, rect(r.x, r.y + 8.0, r.w, 28.0), "Apps");
    let body = rect(r.x, r.y + 38.0, r.w, r.h - 38.0);
    list(s, c, t, body, ListId::Page(page), RowStyle::Table, true, "", t.ground);
}

fn processor(s: &mut State, h: &History, c: &mut Canvas, t: &Theme, r: Rect) {
    let total = s.snap.cpu.total();
    let n = s.snap.cpu.cores.len();
    let rest = format!("{} apps, {} system, {n} cores", f::pct(s.snap.cpu.user), f::pct(s.snap.cpu.system));
    let y = headline(s, c, t, r, &f::pct(total), &rest, true);
    let gh = graph_height(r);
    let color = t.metric(Metric::Processor, total);
    graph(s, c, t, rect(r.x, y, r.w, gh), &h.cpu, 1.0, color, f::pct);
    let mut y = y + gh + 16.0;
    if n > 0 {
        // As many across as fit, preferring full rows.
        let fit = ((r.w / 54.0) as usize).clamp(1, 12).min(n);
        let cols = (fit.div_ceil(2)..=fit).rev().find(|&k| n.is_multiple_of(k)).unwrap_or(fit);
        let gap = 12.0;
        let cw = (r.w - gap * (cols - 1) as f32) / cols as f32;
        let (mut e, mut p) = (0, 0);
        for (i, (kind, series)) in h.cores.iter().enumerate() {
            let label = match kind {
                CoreKind::Efficiency => {
                    e += 1;
                    format!("E{e}")
                }
                CoreKind::Performance => {
                    p += 1;
                    format!("P{p}")
                }
            };
            let q = rect(r.x + (i % cols) as f32 * (cw + gap), y + (i / cols) as f32 * 52.0, cw, 42.0);
            let load = series.back().copied().unwrap_or(0.0);
            c.text(&label, q.x, q.y + 6.0, Align::Left, style(11.0, Medium, t.ink3));
            c.text(&f::pct(load), q.right(), q.y + 6.0, Align::Right, style(11.0, Medium, t.ink2));
            c.fill(rect(q.x, q.bottom(), q.w, 1.0), t.line);
            area(
                c,
                rect(q.x, q.y + 16.0, q.w, 26.0),
                series,
                s.span() / 2,
                1.0,
                1.25,
                t.metric(Metric::Processor, load),
                0.25,
            );
            if c.hit(q, Action::Block) {
                let about = match kind {
                    CoreKind::Efficiency => "Efficiency core: slower, sips power. Background work goes here first.",
                    CoreKind::Performance => "Performance core: fast. Used when something needs doing now.",
                };
                s.tip = Some((q, about.into()));
            }
        }
        y += n.div_ceil(cols) as f32 * 52.0 + 4.0;
    }
    apps_below(s, c, t, rect(r.x, y, r.w, r.bottom() - y), Page::Processor);
}

fn processes(s: &mut State, c: &mut Canvas, t: &Theme, r: Rect) {
    let items = vec![("Apps".into(), Do::Grouped(true)), ("Processes".into(), Do::Grouped(false))];
    let left = segmented(c, r.right(), r.y + 16.0, items, !s.grouped as usize, t.switch());
    let q = rect(r.x, r.y, left - r.x - 10.0, 32.0);
    c.hit(q, Action::Do(Do::Search));
    c.round(q, 9.0, if t.look == Look::Dial { t.card } else { t.line.alpha(0.55) });
    if s.searching {
        c.round_line(q, 9.0, 1.5, t.ink2);
    }
    c.ring(q.x + 16.0, q.mid() - 1.0, 4.5, 1.5, t.ink3);
    c.polyline(&[(q.x + 19.4, q.mid() + 2.4), (q.x + 22.5, q.mid() + 5.5)], 1.5, t.ink3);
    let (tx, room) = (q.x + 31.0, q.w - 62.0);
    let st = style(13.0, Medium, t.ink);
    let mut end = tx;
    if s.search.is_empty() {
        let n = if s.grouped { s.apps.len() } else { s.snap.processes.len() };
        if !s.searching {
            let hint = format!("Search {n} {}", if s.grouped { "apps" } else { "processes" });
            c.text_fit(&hint, tx, q.mid(), room, Style { color: t.ink3, ..st });
        }
    } else {
        end += c.text_fit(&s.search, tx, q.mid(), room, st) + 1.0;
        let x = rect(q.right() - 28.0, q.y + 4.0, 24.0, 24.0);
        let over = c.hit(x, Action::Do(Do::ClearSearch));
        let (cx, cy) = (x.x + 12.0, x.mid());
        let k = if over { t.ink } else { t.ink3 };
        c.polyline(&[(cx - 3.5, cy - 3.5), (cx + 3.5, cy + 3.5)], 1.6, k);
        c.polyline(&[(cx + 3.5, cy - 3.5), (cx - 3.5, cy + 3.5)], 1.6, k);
    }
    if s.searching {
        c.fill(rect(end, q.mid() - 8.0, 1.5, 16.0), t.ink);
    }
    table_header(s, c, t, rect(r.x, r.y + 42.0, r.w, 28.0), "Name");
    let body = rect(r.x, r.y + 72.0, r.w, r.h - 72.0);
    let (grouped, search) = (s.grouped, s.search.clone());
    list(s, c, t, body, ListId::Page(Page::Processes), RowStyle::Table, grouped, &search, t.ground);
}

/// A titled graph with its current value.
#[allow(clippy::too_many_arguments)]
fn flow(s: &State, c: &mut Canvas, t: &Theme, r: Rect, name: &str, now: f64, data: &history::Series, m: Metric) {
    c.text(name, r.x, r.y + 8.0, Align::Left, style(13.0, Semi, t.ink));
    let w = c.text_width(name, style(13.0, Semi, t.ink));
    c.text(&f::rate(now), r.x + w + 8.0, r.y + 8.0, Align::Left, style(13.0, Regular, t.ink2));
    let max = ceiling(data, s.span(), 10_000.0);
    graph(s, c, t, rect(r.x, r.y + 26.0, r.w, r.h - 26.0), data, max, t.metric(m, 0.0), |v| {
        f::rate(v as f64).replace(".0 ", " ")
    });
}

fn storage(s: &mut State, h: &History, c: &mut Canvas, t: &Theme, r: Rect) {
    let d = s.snap.disk;
    let used = if d.total == 0 { 0.0 } else { 1.0 - d.free as f32 / d.total as f32 };
    let y = headline(s, c, t, r, &f::disk(d.free), &format!("free of {}", f::disk(d.total)), true);
    bar(c, rect(r.x, y, r.w, 10.0), used, t.line, t.metric(Metric::Storage, used));
    let y = y + 28.0;
    let gh = graph_height(r) + 6.0;
    let half = (r.w - 24.0) / 2.0;
    let mut y = if half > 210.0 {
        flow(s, c, t, rect(r.x, y, half, gh), "Reading", d.read, &h.read, Metric::Storage);
        flow(s, c, t, rect(r.x + half + 24.0, y, half, gh), "Writing", d.write, &h.write, Metric::Storage);
        y + gh + 10.0
    } else {
        flow(s, c, t, rect(r.x, y, r.w, 116.0), "Reading", d.read, &h.read, Metric::Storage);
        flow(s, c, t, rect(r.x, y + 124.0, r.w, 116.0), "Writing", d.write, &h.write, Metric::Storage);
        y + 250.0
    };
    c.fill(rect(r.x, y, r.w, 1.0), t.line);
    y += 24.0;
    c.text("What's taking up space", r.x, y, Align::Left, style(13.0, Semi, t.ink));
    if s.scan.running {
        c.text("Measuring…", r.right(), y, Align::Right, style(12.0, Medium, t.ink2));
    } else {
        let label = if s.scan.done { "Measure again" } else { "Measure" };
        button(c, label, r.right(), y, t.button, t.button_ink, Some(Do::Scan));
    }
    y += 20.0;
    let folders = s.scan.folders.clone();
    if folders.is_empty() {
        let text = if cfg!(target_os = "macos") {
            "Adds up your main folders. macOS may ask before Headroom can look inside some of them."
        } else {
            "Adds up your main folders. Only runs when you ask."
        };
        let st = style(12.0, Regular, t.ink2);
        for (i, l) in c.wrap(text, r.w - 20.0, st).iter().enumerate() {
            c.text(l, r.x, y + 6.0 + 17.0 * i as f32, Align::Left, st);
        }
        return;
    }
    let top = folders[0].size.max(1) as f32;
    let color = t.metric(Metric::Storage, 0.0);
    let body = rect(r.x - 10.0, y, r.w + 20.0, r.bottom() - y);
    scroller(s, c, body, ListId::Page(Page::Storage), 30.0, folders.len(), t.ground, |_, c, i, q| {
        let d = &folders[i];
        if c.hit(q, Action::Do(Do::Reveal(d.path.clone()))) {
            c.round(q.inset(0.0, 1.0), 8.0, t.hover);
        }
        c.text(d.label, q.x + 10.0, q.mid(), Align::Left, style(13.0, Medium, t.ink));
        c.text(&f::disk(d.size), q.x + 190.0, q.mid(), Align::Right, style(13.0, Semi, t.ink));
        bar(c, rect(q.x + 206.0, q.mid() - 2.0, q.w - 216.0, 4.0), d.size as f32 / top, t.line, color);
    });
}

fn network(s: &mut State, h: &History, c: &mut Canvas, t: &Theme, r: Rect) {
    let n = s.snap.network;
    let y = headline(s, c, t, r, &f::rate(n.down), "coming in", true);
    let gh = ((r.bottom() - y - 60.0) / 2.0).clamp(110.0, 260.0);
    flow(s, c, t, rect(r.x, y, r.w, gh), "Download", n.down, &h.down, Metric::Network);
    flow(s, c, t, rect(r.x, y + gh + 12.0, r.w, gh), "Upload", n.up, &h.up, Metric::Network);
    let y = y + 2.0 * gh + 34.0;
    let text = format!("{} received and {} sent since startup", f::disk(n.total_down), f::disk(n.total_up));
    c.text_fit(&text, r.x, y, r.w, style(12.0, Regular, t.ink2));
}

fn graphics(s: &mut State, h: &History, c: &mut Canvas, t: &Theme, r: Rect) {
    let Some(g) = s.snap.gpu.clone() else { return };
    let y = headline(s, c, t, r, &f::pct(g.load), &format!("busy, {}", g.name), true);
    let gh = (r.bottom() - y - 10.0).clamp(120.0, 520.0);
    graph(s, c, t, rect(r.x, y, r.w, gh), &h.gpu, 1.0, t.metric(Metric::Graphics, g.load), f::pct);
}

fn battery(s: &mut State, c: &mut Canvas, t: &Theme, r: Rect) {
    let Some(b) = s.snap.battery else { return };
    let y = headline(s, c, t, r, &f::pct(b.level), &battery_note(&b), false);
    let low = if b.level < 0.1 && !b.plugged_in { 1.0 } else { 0.0 };
    bar(c, rect(r.x, y, r.w, 10.0), b.level, t.line, t.metric(Metric::Battery, low));
    let y = y + 30.0;
    apps_below(s, c, t, rect(r.x, y, r.w, r.bottom() - y), Page::Battery);
}

pub(super) fn battery_note(b: &crate::model::Battery) -> String {
    match (b.charging, b.plugged_in, b.minutes_left) {
        (true, _, Some(m)) => format!("full in {}", f::minutes(m)),
        (true, _, None) => "charging".into(),
        (_, true, _) => "plugged in".into(),
        (_, _, Some(m)) => format!("{} left", f::minutes(m)),
        _ => "on battery".into(),
    }
}
