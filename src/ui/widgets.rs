//! Pieces shared by every look.

use super::chart::area;
use super::format as f;
use super::history::Series;
use super::paint::*;
use super::text::Weight::*;
use super::theme::{Metric, Rgba, Theme, WHITE, hex};
use super::*;
use crate::glossary;
use crate::model::{GB, Memory};
use crate::words;

/// Kinds of memory, each with an explanation in which "{}" is the system's name.
const MEMORY_KINDS: [(&str, &str); 5] = [
    ("Apps", "Memory your apps are using right now."),
    ("System", "Held by {} itself. It can't be moved or shrunk."),
    ("Compressed", "Squeezed by {} to make room. Normal in small amounts."),
    ("Reusable", "Recently used files kept handy. Given up as soon as an app needs the room."),
    ("Swap on disk", "Moved to your disk because memory was full. Much slower to use."),
];

pub(super) fn memory_amounts(m: &Memory) -> [u64; 5] {
    [m.app, m.wired, m.compressed, m.cached, m.swap_used]
}

// ---- controls ----

/// Colours of a switch: track, selected part, its text, the other text.
#[derive(Clone, Copy)]
pub(super) struct Switch(pub Rgba, pub Rgba, pub Rgba, pub Rgba);

impl Theme {
    pub(super) fn switch(&self) -> Switch {
        Switch(self.line.alpha(0.8), self.on, self.on_ink, self.ink2)
    }
}

/// A row of choices, one selected. Returns its left edge.
pub(super) fn segmented(c: &mut Canvas, right: f32, mid: f32, items: Vec<(String, Do)>, on: usize, k: Switch) -> f32 {
    let st = style(12.0, Medium, k.3);
    let widths: Vec<f32> = items.iter().map(|i| c.text_width(&i.0, st) + 20.0).collect();
    let total: f32 = widths.iter().sum::<f32>() + 4.0;
    let r = rect(right - total, mid - 13.0, total, 26.0);
    c.round(r, 8.0, k.0);
    let mut x = r.x + 2.0;
    for (i, ((label, act), w)) in items.into_iter().zip(widths).enumerate() {
        let q = rect(x, r.y + 2.0, w, 22.0);
        let over = c.hit(rect(x, r.y, w, r.h), Action::Do(act));
        if i == on {
            c.round(q, 6.5, k.1);
        } else if over {
            c.round(q, 6.5, k.3.alpha(0.14));
        }
        c.text(&label, x + w / 2.0, mid, Align::Center, Style { color: if i == on { k.2 } else { k.3 }, ..st });
        x += w;
    }
    r.x
}

/// The Simple / Advanced switch and the settings gear, at the top right of every screen.
pub(super) fn title_controls(s: &State, c: &mut Canvas, k: Switch) {
    let (w, _) = c.size();
    let items = vec![("Simple".into(), Do::Advanced(false)), ("Advanced".into(), Do::Advanced(true))];
    let left = segmented(c, w - 10.0, TITLE_MID, items, s.advanced as usize, k);
    let r = rect(left - 32.0, TITLE_MID - 13.0, 26.0, 26.0);
    if c.hit(r, Action::Do(Do::Settings(true))) {
        c.round(r, 8.0, k.0);
    }
    gear(c, r.x + 13.0, r.y + 13.0, k.3);
    // Settings is where the person says yes to it.
    if s.newer().is_some() && r.x > words::TITLE_INSET + 130.0 {
        button(c, "Update", r.x - 6.0, TITLE_MID, k.1, k.2, Some(Do::Settings(true)));
    } else if s.newer().is_some() {
        c.circle(r.right() - 5.0, r.y + 6.0, 4.0, k.2);
        c.circle(r.right() - 5.0, r.y + 6.0, 3.0, theme::Field::of(crate::model::Health::Critical).ground);
    }
}

pub(super) fn gear(c: &mut Canvas, cx: f32, cy: f32, color: Rgba) {
    let mut pts = Vec::with_capacity(33);
    for i in 0..=32 {
        // Eight teeth, each two points out and two points in.
        let r = if i % 4 < 2 { 7.0 } else { 5.3 };
        let a = (i as f32 - 0.5) / 32.0 * std::f32::consts::TAU;
        pts.push((cx + r * a.cos(), cy + r * a.sin()));
    }
    c.polyline(&pts, 1.4, color);
    c.ring(cx, cy, 2.2, 1.4, color);
}

pub(super) fn button(c: &mut Canvas, label: &str, right: f32, mid: f32, bg: Rgba, ink: Rgba, act: Option<Do>) -> f32 {
    let st = style(12.0, Medium, ink);
    let w = c.text_width(label, st) + 22.0;
    let r = rect(right - w, mid - 12.0, w, 24.0);
    let over = act.is_some_and(|a| c.hit(r, Action::Do(a)));
    c.round(r, 7.0, if over { bg.alpha(0.85) } else { bg });
    c.text(label, r.x + w / 2.0, mid, Align::Center, st);
    w
}

/// Text that acts as a button. `align` is where `x` sits.
pub(super) fn link(c: &mut Canvas, label: &str, x: f32, mid: f32, align: Align, st: Style, act: Do) -> f32 {
    let w = c.text_width(label, st);
    let left = if align == Align::Right { x - w } else { x };
    let r = rect(left - 7.0, mid - 12.0, w + 14.0, 24.0);
    if c.hit(r, Action::Do(act)) {
        c.round(r, 7.0, st.color.alpha(0.12));
    }
    c.text(label, left, mid, Align::Left, st)
}

pub(super) fn interval_label(ms: u32) -> String {
    if ms.is_multiple_of(1000) { format!("{} s", ms / 1000) } else { format!("{:.1} s", ms as f32 / 1000.0) }
}

/// "Every 1 s" and "Pause", for the edge of an advanced view. Returns the right edge.
pub(super) fn pace(s: &State, c: &mut Canvas, x: f32, pause_right: Option<f32>, mid: f32, ink: Rgba) -> f32 {
    let st = style(12.0, Medium, ink);
    let label = format!("Every {}", interval_label(s.settings.interval_ms));
    let at = x + link(c, &label, x, mid, Align::Left, st, Do::NextInterval);
    let word = if s.paused { "Resume" } else { "Pause" };
    match pause_right {
        Some(r) => {
            link(c, word, r, mid, Align::Right, st, Do::Pause);
            r
        }
        None => at + 16.0 + link(c, word, at + 16.0, mid, Align::Left, st, Do::Pause),
    }
}

pub(super) fn bar(c: &mut Canvas, r: Rect, v: f32, track: Rgba, on: Rgba) {
    c.round(r, r.h / 2.0, track);
    if v > 0.0 {
        c.round(rect(r.x, r.y, (r.w * v.min(1.0)).max(r.h), r.h), r.h / 2.0, on);
    }
}

// ---- memory ----

/// One cell per gigabyte (more on very large Macs), filled from the left by
/// each kind of memory in turn. A cell takes the colour of what fills its middle.
pub(super) fn cells(c: &mut Canvas, r: Rect, m: &Memory, fills: [Rgba; 4], empty: Rgba) {
    let gigs = (m.total as f64 / GB as f64).round().max(1.0) as usize;
    let mut unit = 1;
    while gigs / unit > 32 {
        unit *= 2;
    }
    let n = gigs.div_ceil(unit);
    let rows = if n > 24 { 2 } else { 1 };
    let per_row = n.div_ceil(rows);
    let gap = if per_row > 18 { 3.0 } else { 4.0 };
    let (cw, ch) = ((r.w - gap * (per_row - 1) as f32) / per_row as f32, (r.h - gap * (rows - 1) as f32) / rows as f32);
    let mut edges = [0f32; 5];
    for (i, v) in [m.app, m.wired, m.compressed, m.cached].into_iter().enumerate() {
        edges[i + 1] = edges[i] + v as f32 / (GB * unit as u64) as f32;
    }
    for i in 0..n {
        let x = r.x + (i % per_row) as f32 * (cw + gap);
        let y = r.y + (i / per_row) as f32 * (ch + gap);
        let cell = rect(x, y, cw, ch);
        let mid = i as f32 + 0.5;
        match (0..4).find(|&k| mid >= edges[k] && mid < edges[k + 1]) {
            Some(k) => c.round(cell, 4.5, fills[k]),
            None => c.round_line(cell, 4.5, 1.25, empty),
        }
    }
}

/// Swatch, name and amount for one kind of memory; explains itself on hover.
#[allow(clippy::too_many_arguments)]
pub(super) fn kind(
    s: &mut State,
    c: &mut Canvas,
    i: usize,
    x: f32,
    y: f32,
    swatch: Option<Rgba>,
    ink: Rgba,
    dim: Rgba,
) {
    let dot = rect(x, y - 4.0, 8.0, 8.0);
    match swatch {
        Some(k) => c.round(dot, 2.5, k),
        None => c.round_line(dot, 2.5, 1.25, dim),
    }
    let (name, about) = MEMORY_KINDS[i];
    let w = c.text(name, x + 13.0, y, Align::Left, style(12.0, Medium, dim));
    c.text(&f::mem(memory_amounts(&s.snap.memory)[i]), x + 13.0, y + 17.0, Align::Left, style(13.0, Semi, ink));
    let r = rect(x - 4.0, y - 10.0, w + 21.0, 38.0);
    if c.hit(r, Action::Block) {
        s.tip = Some((r, about.replace("{}", words::SYSTEM)));
    }
}

// ---- graphs ----

pub(super) fn ago(secs: f32) -> String {
    let s = secs.round() as u32;
    match s {
        0 => "now".into(),
        s if s < 60 => format!("{s} s ago"),
        s if s < 120 => "1 min ago".into(),
        s => format!("{} min ago", s / 60),
    }
}

/// A full graph: grid, scale down the right, time along the bottom, reading under the pointer.
#[allow(clippy::too_many_arguments)]
pub(super) fn graph(
    s: &State,
    c: &mut Canvas,
    t: &Theme,
    r: Rect,
    data: &Series,
    max: f32,
    color: Rgba,
    label: impl Fn(f32) -> String,
) {
    let st = style(11.0, Medium, t.ink3);
    let gutter = [1.0, 0.5].map(|k| c.text_width(&label(max * k), st)).into_iter().fold(0.0, f32::max) + 10.0;
    let p = rect(r.x, r.y, r.w - gutter, r.h - 22.0);
    for k in [0.0, 0.5, 1.0] {
        let y = p.y + p.h * k;
        c.fill(rect(p.x, y, p.w, 1.0), t.line);
        c.text(&label(max * (1.0 - k)), r.right(), y, Align::Right, st);
    }
    let n = s.span();
    let step = s.settings.interval_ms as f32 / 1000.0;
    c.text(&ago(n as f32 * step), p.x, p.bottom() + 14.0, Align::Left, st);
    c.text("now", p.right(), p.bottom() + 14.0, Align::Right, st);
    area(c, p, data, n, max, 2.0, color, 0.3);

    if !c.hit(p, Action::Track) {
        return;
    }
    let Some((px, _)) = c.pointer() else { return };
    let back = ((p.right() - px) / p.w * (n - 1) as f32).round() as usize;
    if back >= data.len() {
        return;
    }
    let v = data[data.len() - 1 - back];
    let x = p.right() - back as f32 * p.w / (n - 1) as f32;
    let y = p.bottom() - (v / max).clamp(0.0, 1.0) * p.h;
    c.fill(rect(x - 0.5, p.y, 1.0, p.h), t.ink3.alpha(0.6));
    c.circle(x, y, 5.5, t.ground);
    c.circle(x, y, 3.5, color);
    let text = format!("{}, {}", label(v), ago(back as f32 * step));
    let bst = style(12.0, Medium, t.ink);
    let w = c.text_width(&text, bst) + 18.0;
    let bx = (x - w / 2.0).clamp(p.x, (p.right() - w).max(p.x));
    let by = if y - p.y > 42.0 { y - 38.0 } else { y + 14.0 };
    float(c, t, rect(bx, by, w, 24.0), 7.0);
    c.text(&text, bx + 9.0, by + 12.0, Align::Left, bst);
}

/// The two time spans a graph can show.
pub(super) fn span_switch(s: &State, c: &mut Canvas, t: &Theme, right: f32, mid: f32) {
    let label = |n: usize| {
        let secs = n as f32 * s.settings.interval_ms as f32 / 1000.0;
        if secs < 60.0 { format!("{secs:.0} s") } else { format!("{:.0} min", secs / 60.0) }
    };
    let items = vec![(label(KEEP / 5), Do::Long(false)), (label(KEEP), Do::Long(true))];
    segmented(c, right, mid, items, s.long as usize, t.switch());
}

// ---- app rows ----

/// The app's own icon, or a coloured initial until it arrives.
pub(super) fn icon(s: &mut State, c: &mut Canvas, row: &Row, x: f32, mid: f32, size: f32) {
    let r = rect(x, mid - size / 2.0, size, size);
    if let Some(b) = &row.bundle {
        match s.icons.get(b) {
            Some(Some(px)) => {
                // Finder icons carry their own margin; enlarge to match the tiles.
                c.image(px, r.inset(-size * 0.08, -size * 0.08));
                return;
            }
            Some(None) => {}
            None => {
                s.icons.insert(b.clone(), None);
                s.commands.push(Command::LoadIcon { bundle: b.clone(), size: 64 });
            }
        }
    }
    const HUES: [u32; 8] = [0x4F7CAC, 0xB8654A, 0x4E8052, 0x8A6FA8, 0x96722A, 0x3F858A, 0x9C5470, 0x667085];
    let sum: usize = row.name.bytes().map(usize::from).sum();
    c.round(r, size * 0.24, hex(HUES[sum % HUES.len()]));
    let initial: String = row.name.chars().take(1).flat_map(char::to_uppercase).collect();
    c.text(&initial, x + size / 2.0, mid, Align::Center, style(size * 0.52, Semi, WHITE));
}

fn processes(n: usize) -> String {
    if n == 1 { "1 process".into() } else { format!("{n} processes") }
}

/// Rows for a list, sorted. While the pointer rests on the list the order is
/// held, so nothing slides out from under a click.
pub(super) fn rows(s: &mut State, id: ListId, grouped: bool, filter: &str, hold: bool) -> Vec<Row> {
    let needle = filter.trim().to_lowercase();
    let matches = |name: &str| needle.is_empty() || name.to_lowercase().contains(&needle);
    let mut out: Vec<Row> = if grouped {
        s.apps.iter().filter(|g| matches(&g.name)).map(Row::of_app).collect()
    } else {
        let all = s.snap.processes.iter();
        all.filter(|p| matches(&p.name) || matches(&p.app) || p.pid.to_string() == needle)
            .map(|p| Row {
                key: RowKey::Pid(p.pid),
                name: p.name.clone(),
                bundle: p.bundle.clone(),
                pids: vec![p.pid],
                stoppable: if p.can_quit { vec![p.pid] } else { Vec::new() },
                cpu: p.cpu,
                mem: p.mem,
                power: p.power_mw.unwrap_or(0.0),
                can_quit: p.can_quit,
            })
            .collect()
    };
    match s.sort {
        Sort::Name => out.sort_by_cached_key(|r| r.name.to_lowercase()),
        Sort::Mem => out.sort_by_key(|r| std::cmp::Reverse(r.mem)),
        Sort::Cpu => out.sort_by(|a, b| b.cpu.total_cmp(&a.cpu).then(b.mem.cmp(&a.mem))),
        Sort::Power => out.sort_by(|a, b| b.power.total_cmp(&a.power).then(b.mem.cmp(&a.mem))),
    }
    if (hold || s.menu.is_some())
        && let Some(old) = s.order.get(&id)
    {
        let place: HashMap<&RowKey, usize> = old.iter().enumerate().map(|(i, k)| (k, i)).collect();
        out.sort_by_key(|r| place.get(&r.key).copied().unwrap_or(usize::MAX));
    }
    s.order.insert(id, out.iter().map(|r| r.key.clone()).collect());
    out
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum RowStyle {
    /// Two lines and a small bar.
    Roomy,
    /// One line with hairlines between.
    Plain,
    /// Columns.
    Table,
}

/// Scroll a list of `n` rows inside `r`: calls `draw(first_visible..)` with each row's area.
#[allow(clippy::too_many_arguments)]
pub(super) fn scroller(
    s: &mut State,
    c: &mut Canvas,
    r: Rect,
    id: ListId,
    row_h: f32,
    n: usize,
    under: Rgba,
    mut draw: impl FnMut(&mut State, &mut Canvas, usize, Rect),
) {
    let max = (n as f32 * row_h - r.h + 10.0).max(0.0);
    let at = s.scroll.entry(id).or_default();
    *at = at.clamp(0.0, max);
    let at = *at;
    s.scrollers.push((r, id, max));
    c.clipped(r.y, r.bottom(), |c| {
        let first = (at / row_h) as usize;
        for i in first..n {
            let y = r.y + i as f32 * row_h - at;
            if y > r.bottom() {
                break;
            }
            draw(s, c, i, rect(r.x, y, r.w, row_h));
        }
        if at > 0.5 {
            c.fade(rect(r.x, r.y, r.w, 14.0), under, under.alpha(0.0));
        }
        if at < max - 0.5 {
            c.fade(rect(r.x, r.bottom() - 22.0, r.w, 22.0), under.alpha(0.0), under);
        }
        if max > 0.0 && c.hovering(r) {
            let h = (r.h * r.h / (r.h + max)).max(28.0);
            let y = r.y + 2.0 + (r.h - h - 4.0) * at / max;
            c.round(rect(r.right() - 5.0, y, 3.0, h), 1.5, rgba_contrast(under).alpha(0.35));
        }
    });
}

fn rgba_contrast(under: Rgba) -> Rgba {
    if under.1 > 128 { hex(0x000000) } else { WHITE }
}

/// List of apps or processes filling `r`. Rows extend `bleed` points past the
/// text on both sides for their highlight.
#[allow(clippy::too_many_arguments)]
pub(super) fn list(
    s: &mut State,
    c: &mut Canvas,
    t: &Theme,
    r: Rect,
    id: ListId,
    look: RowStyle,
    grouped: bool,
    filter: &str,
    under: Rgba,
) {
    const BLEED: f32 = 10.0;
    let outer = rect(r.x - BLEED, r.y, r.w + 2.0 * BLEED, r.h);
    let hold = c.hovering(outer);
    let rows = rows(s, id, grouped, filter, hold);
    if rows.is_empty() {
        let text = if filter.is_empty() { "Nothing to show yet" } else { "No matches" };
        c.text(text, r.x + r.w / 2.0, r.y + 40.0, Align::Center, style(13.0, Medium, t.ink3));
        return;
    }
    let row_h = match look {
        RowStyle::Roomy => 40.0,
        RowStyle::Plain => 38.0,
        RowStyle::Table => 30.0,
    };
    let sort = s.sort;
    let share = |row: &Row| match sort {
        Sort::Cpu => row.cpu,
        Sort::Power => row.power,
        _ => row.mem as f32,
    };
    let top = rows.iter().map(share).fold(0.0, f32::max).max(1e-6);
    scroller(s, c, outer, id, row_h, rows.len(), under, |s, c, i, q| {
        let row = &rows[i];
        s.rows.push((row.clone(), q, id));
        let over = c.hit(q, Action::Do(Do::Menu(row.clone())));
        let picked = s.menu.as_ref().is_some_and(|m| m.row.key == row.key) || s.selected.as_ref() == Some(&row.key);
        if over || picked {
            c.round(q.inset(0.0, 1.0), 9.0, t.hover);
        } else if look == RowStyle::Plain && i > 0 {
            c.fill(rect(r.x + 38.0, q.y, r.w - 38.0, 1.0), t.line);
        }
        let k = share(row) / top;
        row_body(s, c, t, rect(r.x, q.y, r.w, q.h), row, look, sort, k, over);
    });
}

#[allow(clippy::too_many_arguments)]
fn row_body(
    s: &mut State,
    c: &mut Canvas,
    t: &Theme,
    r: Rect,
    row: &Row,
    look: RowStyle,
    sort: Sort,
    k: f32,
    over: bool,
) {
    let (l, right, mid) = (r.x, r.right(), r.mid());
    let state = s.quit_state(&row.key);
    let busy = row.can_quit && (over || state != QuitState::Ready);
    let dim = |st: Style| Style { color: if state == QuitState::Asked { st.color.alpha(0.5) } else { st.color }, ..st };
    let strong = dim(style(13.0, Semi, t.ink));
    let soft = dim(style(13.0, Regular, t.ink2));
    let color = t.metric(if sort == Sort::Cpu { Metric::Processor } else { Metric::Memory }, 0.0);
    // Room taken by the button when there is one.
    let used = if busy { quit_button(s, c, t, row, right, mid, state) + 12.0 } else { 0.0 };

    if look != RowStyle::Table {
        icon(s, c, row, l, mid, 26.0);
        let value = match sort {
            Sort::Cpu => f::cpu(row.cpu),
            Sort::Power => f::power(row.power),
            _ => f::mem(row.mem),
        };
        let vw = c.text_width(&value, strong);
        let room = r.w - 38.0 - vw - used - 14.0;
        if look == RowStyle::Plain {
            c.text_fit(&row.name, l + 38.0, mid, room, dim(style(13.0, Medium, t.ink)));
            c.text(&value, right - used, mid, Align::Right, soft);
            return;
        }
        c.text_fit(&row.name, l + 36.0, mid - 7.0, room, dim(style(13.0, Medium, t.ink)));
        c.text(&processes(row.pids.len()), l + 36.0, mid + 8.0, Align::Left, style(11.0, Regular, t.ink3));
        if busy {
            c.text(&value, right - used, mid, Align::Right, strong);
        } else {
            c.text(&value, right, mid - 5.0, Align::Right, strong);
            let w = (64.0 * k).max(3.0);
            c.round(rect(right - w, mid + 6.0, w, 3.0), 1.5, color.alpha(0.8));
        }
        return;
    }

    let cols = Columns::new(r);
    icon(s, c, row, l, mid, 20.0);
    let value_left = if cols.bar.is_some() || !busy { cols.cpu - 52.0 } else { right - used - 66.0 };
    let suffix = match &row.key {
        RowKey::App(_) if row.pids.len() > 1 => row.pids.len().to_string(),
        RowKey::App(_) => String::new(),
        RowKey::Pid(p) => p.to_string(),
    };
    let sst = style(12.0, Regular, t.ink3);
    let sw = if suffix.is_empty() { 0.0 } else { c.text_width(&suffix, sst) + 8.0 };
    let x = l + 30.0;
    let w = c.text_fit(&row.name, x, mid, value_left - x - sw - 8.0, dim(style(13.0, Medium, t.ink)));
    c.text(&suffix, x + w + 8.0, mid, Align::Left, sst);

    let pick = |on: bool| if on { strong } else { soft };
    let first = if sort == Sort::Power { f::power(row.power) } else { f::cpu(row.cpu) };
    let wide_button = used > 100.0;
    match cols.bar {
        Some(_) if wide_button => {
            c.text(&f::mem(row.mem), right - used, mid, Align::Right, pick(sort == Sort::Mem));
        }
        Some(b) => {
            c.text(&first, cols.cpu, mid, Align::Right, pick(matches!(sort, Sort::Cpu | Sort::Power)));
            c.text(&f::mem(row.mem), cols.mem, mid, Align::Right, pick(sort == Sort::Mem));
            if !busy {
                bar(c, rect(b, mid - 2.0, right - b, 4.0), k, t.line, color);
            }
        }
        None if busy => {
            c.text(&f::mem(row.mem), right - used, mid, Align::Right, pick(sort == Sort::Mem));
        }
        None => {
            c.text(&first, cols.cpu, mid, Align::Right, pick(matches!(sort, Sort::Cpu | Sort::Power)));
            c.text(&f::mem(row.mem), cols.mem, mid, Align::Right, pick(sort == Sort::Mem));
        }
    }
}

struct Columns {
    cpu: f32,
    mem: f32,
    bar: Option<f32>,
}

impl Columns {
    fn new(r: Rect) -> Columns {
        let right = r.right();
        if r.w > 430.0 {
            Columns { cpu: right - 186.0, mem: right - 106.0, bar: Some(right - 90.0) }
        } else {
            Columns { cpu: right - 80.0, mem: right, bar: None }
        }
    }
}

/// Column titles for a [`RowStyle::Table`] list; clicking one sorts by it.
pub(super) fn table_header(s: &State, c: &mut Canvas, t: &Theme, r: Rect, title: &str) {
    let cols = Columns::new(r);
    let st = style(13.0, Semi, t.ink);
    if s.sort == Sort::Name {
        c.fill(rect(r.x, r.mid() + 8.0, c.text_width(title, st), 1.5), t.ink);
    }
    link(c, title, r.x, r.mid(), Align::Left, st, Do::SortBy(Sort::Name));
    let first = if s.sort == Sort::Power { ("Power", Sort::Power) } else { ("Processor", Sort::Cpu) };
    for (x, (name, by)) in [(cols.cpu, first), (cols.mem, ("Memory", Sort::Mem))] {
        let on = s.sort == by;
        let st = style(12.0, if on { Semi } else { Medium }, if on { t.ink } else { t.ink3 });
        link(c, name, x, r.mid(), Align::Right, st, Do::SortBy(by));
    }
}

/// Returns the button's width.
fn quit_button(s: &State, c: &mut Canvas, t: &Theme, row: &Row, right: f32, mid: f32, state: QuitState) -> f32 {
    match state {
        QuitState::Ready => button(c, "Quit", right, mid, t.button, t.button_ink, Some(Do::Quit(row.clone()))),
        QuitState::Asked => {
            let st = style(12.0, Medium, t.ink2);
            c.text("Quitting…", right, mid, Align::Right, st)
        }
        QuitState::Stubborn => {
            let label = "Hold to force quit";
            let st = style(12.0, Medium, t.danger);
            let w = c.text_width(label, st) + 22.0;
            let r = rect(right - w, mid - 12.0, w, 24.0);
            let over = c.hit(r, Action::Do(Do::Force(row.clone())));
            c.round(r, 7.0, t.danger.alpha(if over { 0.22 } else { 0.14 }));
            let held = s.held(&row.key);
            if held > 0.0 {
                c.round(rect(r.x, r.y, (r.w * held).max(14.0), r.h), 7.0, t.danger.alpha(0.45));
            }
            c.text(label, r.x + w / 2.0, mid, Align::Center, st);
            w
        }
    }
}

// ---- floating things ----

/// A raised surface with a soft shadow.
fn float(c: &mut Canvas, t: &Theme, r: Rect, radius: f32) {
    for i in 1..=4 {
        let g = i as f32 * 2.0;
        let q = rect(r.x - g, r.y - g + 3.0, r.w + 2.0 * g, r.h + 2.0 * g);
        c.round(q, radius + g, hex(0x000000).alpha(if t.dark { 0.09 } else { 0.035 }));
    }
    c.round(r, radius, t.card);
    c.round_line(r, radius, 1.0, if t.dark { WHITE.alpha(0.12) } else { hex(0x000000).alpha(0.12) });
}

pub(super) fn tooltip(c: &mut Canvas, t: &Theme, near: Rect, text: &str) {
    let (w, h) = c.size();
    let st = style(12.0, Regular, t.ink);
    let lines = c.wrap(text, 210.0, st);
    let tw = lines.iter().map(|l| c.text_width(l, st)).fold(0.0, f32::max) + 22.0;
    let th = lines.len() as f32 * 16.0 + 14.0;
    let x = (near.x + near.w / 2.0 - tw / 2.0).clamp(8.0, (w - tw - 8.0).max(8.0));
    let y = if near.bottom() + 6.0 + th < h { near.bottom() + 6.0 } else { near.y - 6.0 - th };
    float(c, t, rect(x, y, tw, th), 8.0);
    for (i, l) in lines.iter().enumerate() {
        c.text(l, x + 11.0, y + 15.0 + 16.0 * i as f32, Align::Left, st);
    }
}

pub(super) struct Item {
    pub label: String,
    pub hint: String,
    pub action: Do,
}

/// What can be done with a row, in menu order.
pub(super) fn menu_items(s: &State, row: &Row) -> Vec<Item> {
    let item = |label: &str, hint: String, action| Item { label: label.into(), hint, action };
    let mut out = Vec::new();
    if row.can_quit {
        if s.quit_state(&row.key) == QuitState::Ready {
            out.push(item("Quit", String::new(), Do::Quit(row.clone())));
        }
        out.push(item("Hold to force quit", String::new(), Do::Force(row.clone())));
    }
    if let (Some(b), Some(label)) = (&row.bundle, words::REVEAL) {
        out.push(item(label, String::new(), Do::Reveal(PathBuf::from(&**b))));
    }
    if let [pid] = row.pids[..] {
        out.push(item("Copy process ID", pid.to_string(), Do::Copy(pid.to_string())));
    }
    out.push(item("Copy name", String::new(), Do::Copy(row.name.to_string())));
    out
}

pub(super) fn menu(s: &State, c: &mut Canvas, t: &Theme) {
    let Some(m) = &s.menu else { return };
    let (w, h) = c.size();
    c.hit(rect(0.0, 0.0, w, h), Action::Do(Do::CloseMenu));

    const W: f32 = 248.0;
    // An app may go by a friendlier name than the program the glossary knows.
    let programs = || s.snap.processes.iter().filter(|p| m.row.pids.contains(&p.pid));
    let known = glossary::describe(&m.row.name).or_else(|| programs().find_map(|p| glossary::describe(&p.name)));
    let note = match known {
        Some(d) => d.to_string(),
        None if !m.row.can_quit => {
            format!("Part of {} or owned by another user, so it can't be quit from here.", words::SYSTEM)
        }
        None => String::new(),
    };
    let nst = style(12.0, Regular, t.ink2);
    let lines = if note.is_empty() { Vec::new() } else { c.wrap(&note, W - 28.0, nst) };
    let items = menu_items(s, &m.row);
    let head = 50.0 + lines.len() as f32 * 16.0 + if lines.is_empty() { 0.0 } else { 6.0 };
    let height = head + 11.0 + items.len() as f32 * 28.0;
    let x = m.x.min(w - W - 8.0).max(8.0);
    let y = (m.y + 4.0).min(h - height - 8.0).max(8.0);
    let r = rect(x, y, W, height);
    c.hit(r, Action::Block);
    float(c, t, r, 11.0);

    c.text_fit(&m.row.name, x + 14.0, y + 19.0, W - 28.0, style(13.0, Semi, t.ink));
    let mut facts = format!("{}  ·  {} processor", f::mem(m.row.mem), f::cpu(m.row.cpu));
    if m.row.pids.len() > 1 {
        facts += &format!("  ·  {} processes", m.row.pids.len());
    }
    c.text(&facts, x + 14.0, y + 37.0, Align::Left, style(12.0, Regular, t.ink3));
    for (i, l) in lines.iter().enumerate() {
        c.text(l, x + 14.0, y + 59.0 + 16.0 * i as f32, Align::Left, nst);
    }
    c.fill(rect(x, y + head, W, 1.0), t.line);
    for (i, it) in items.into_iter().enumerate() {
        let q = rect(x + 5.0, y + head + 5.5 + 28.0 * i as f32, W - 10.0, 28.0);
        let forced = matches!(it.action, Do::Force(_));
        let danger = forced || matches!(it.action, Do::Quit(_));
        let over = c.hit(q, Action::Do(it.action));
        if over || m.focus == Some(i) {
            c.round(q, 7.0, if danger { t.danger.alpha(0.16) } else { t.ink.alpha(0.09) });
        }
        let held = if forced { s.held(&m.row.key) } else { 0.0 };
        if held > 0.0 {
            c.round(rect(q.x, q.y, (q.w * held).max(14.0), q.h), 7.0, t.danger.alpha(0.4));
        }
        c.text(&it.label, q.x + 9.0, q.mid(), Align::Left, style(13.0, Medium, if danger { t.danger } else { t.ink }));
        c.text(&it.hint, q.right() - 9.0, q.mid(), Align::Right, style(12.0, Regular, t.ink3));
    }
}

pub(super) fn toast(s: &State, c: &mut Canvas, t: &Theme) {
    let Some((text, _)) = &s.toast else { return };
    let (w, h) = c.size();
    let st = style(13.0, Medium, t.ink);
    let lines = c.wrap(text, w - 72.0, st);
    let tw = lines.iter().map(|l| c.text_width(l, st)).fold(0.0, f32::max) + 28.0;
    let th = lines.len() as f32 * 18.0 + 16.0;
    let r = rect((w - tw) / 2.0, h - th - 16.0, tw, th);
    float(c, t, r, 10.0);
    for (i, l) in lines.iter().enumerate() {
        c.text(l, w / 2.0, r.y + 17.0 + 18.0 * i as f32, Align::Center, st);
    }
}

pub(super) fn waiting(c: &mut Canvas, t: &Theme) {
    let (w, h) = c.size();
    c.text("Taking a first look…", w / 2.0, h / 2.0, Align::Center, style(14.0, Medium, t.ink2));
}
