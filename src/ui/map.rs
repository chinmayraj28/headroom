//! "Map": every app is a tile as large as the memory it holds, and the warmer
//! the tile, the harder it is working.

use super::chart::{area, ceiling};
use super::format as f;
use super::paint::*;
use super::text::Weight::*;
use super::theme::{Metric, Rgba, Theme, WHITE, hex};
use super::widgets::*;
use super::*;
use crate::model::{GB, Health};
use crate::words;

/// Squarified treemap: rectangles with areas in proportion to `sizes`.
/// Works best with the largest first.
pub(super) fn treemap(mut r: Rect, sizes: &[f32]) -> Vec<Rect> {
    let sum: f32 = sizes.iter().sum();
    if sum <= 0.0 {
        return vec![Rect::default(); sizes.len()];
    }
    let k = r.w * r.h / sum;
    let mut out = Vec::with_capacity(sizes.len());
    let mut i = 0;
    while i < sizes.len() {
        let side = r.w.min(r.h).max(1.0);
        // How far from square the worst rectangle in a strip would be.
        let worst = |strip: &[f32]| {
            let depth = (strip.iter().sum::<f32>() * k / side).max(1e-3);
            strip
                .iter()
                .map(|v| (v * k / depth).max(1e-3))
                .map(|len| (len / depth).max(depth / len))
                .fold(0.0, f32::max)
        };
        let mut n = 1;
        while i + n < sizes.len() && worst(&sizes[i..=i + n]) <= worst(&sizes[i..i + n]) {
            n += 1;
        }
        let strip = &sizes[i..i + n];
        let depth = strip.iter().sum::<f32>() * k / side;
        let across = r.w >= r.h;
        let mut at = 0.0;
        for v in strip {
            let len = v * k / depth.max(1e-3);
            out.push(if across { rect(r.x, r.y + at, depth, len) } else { rect(r.x + at, r.y, len, depth) });
            at += len;
        }
        r = if across {
            rect(r.x + depth, r.y, (r.w - depth).max(0.0), r.h)
        } else {
            rect(r.x, r.y + depth, r.w, (r.h - depth).max(0.0))
        };
        i += n;
    }
    out
}

/// Tile colours from idle to flat out, with the ink for each.
pub(super) fn heat(cpu: f32, dark: bool) -> (Rgba, Rgba) {
    let (ground, ink) = match cpu {
        v if v > 0.5 => (0xFF5A1F, 0x240900),
        v if v > 0.2 => (0xFF9A5C, 0x2B1000),
        v if v > 0.05 => (0xFFC79E, 0x33190A),
        _ if dark => (0xDADDE3, 0x17191E),
        _ => (0xFFFFFF, 0x17191E),
    };
    (hex(ground), hex(ink))
}

const FREE: &str = "Free";
const REST: &str = "Everything else";

/// Biggest first, but two tiles only trade places once one is clearly bigger,
/// so the map doesn't shuffle on every reading.
fn settle(items: &mut [(RowKey, f32)], old: &[RowKey]) {
    let place: HashMap<&RowKey, usize> = old.iter().enumerate().map(|(i, k)| (k, i)).collect();
    items.sort_by(|a, b| b.1.total_cmp(&a.1));
    items.sort_by_key(|i| place.get(&i.0).copied().unwrap_or(usize::MAX));
    // Insertion sort with a threshold.
    for i in 1..items.len() {
        let mut j = i;
        while j > 0 && items[j].1 > items[j - 1].1 * 1.12 {
            items.swap(j, j - 1);
            j -= 1;
        }
    }
}

pub(super) fn draw_map(s: &mut State, c: &mut Canvas, t: &Theme, r: Rect) {
    let m = s.snap.memory;
    // Tiles below about 40 x 30 points can't carry a name; gather those up instead.
    let room = ((r.w * r.h) / 9000.0).clamp(5.0, 26.0) as usize;
    let least = m.total as f32 * 2200.0 / (r.w * r.h);
    let shown: Vec<Row> = s.apps.iter().take(room).filter(|g| g.mem as f32 > least).map(Row::of_app).collect();
    let apps: f32 = shown.iter().map(|g| g.mem as f32).sum();
    let mut items: Vec<(RowKey, f32)> = shown.iter().map(|g| (g.key.clone(), g.mem as f32)).collect();
    let floor = least * 1.2;
    items.push((RowKey::App(FREE.into()), (m.available() as f32).max(floor)));
    items.push((RowKey::App(REST.into()), (m.used() as f32 - apps).max(floor)));
    let id = ListId::Overview;
    let old = s.order.remove(&id).unwrap_or_default();
    settle(&mut items, &old);
    s.order.insert(id, items.iter().map(|i| i.0.clone()).collect());

    let rects = treemap(r, &items.iter().map(|i| i.1).collect::<Vec<_>>());
    for ((key, size), q) in items.into_iter().zip(rects) {
        let q = q.inset(1.5, 1.5);
        match shown.iter().find(|g| g.key == key) {
            Some(row) => {
                s.rows.push((row.clone(), q, id));
                let over = c.hit(q, Action::Do(Do::Menu(row.clone())));
                let (ground, ink) = heat(row.cpu, t.dark);
                let gone = s.quit_state(&row.key);
                c.round(q, 6.0, if gone == QuitState::Asked { ground.alpha(0.45) } else { ground });
                let value = match gone {
                    QuitState::Ready => f::mem(row.mem),
                    QuitState::Asked => "Quitting…".into(),
                    QuitState::Stubborn => "Won't quit".into(),
                };
                let words = if gone == QuitState::Asked && t.dark { t.ink } else { ink };
                label(c, q, &row.name, &value, words);
                if over || s.selected.as_ref() == Some(&row.key) {
                    c.round_line(q, 6.0, 2.5, if t.dark { WHITE } else { t.ink });
                }
                if over {
                    let text =
                        format!("{}: {}, {} processor. Click for options.", row.name, f::mem(row.mem), f::cpu(row.cpu));
                    s.tip = Some((q, text));
                }
            }
            None if key == RowKey::App(FREE.into()) => {
                c.round_line(q, 6.0, 1.5, t.ink3.alpha(0.6));
                label(c, q, FREE, &f::mem(m.available()), t.ink);
            }
            None => {
                let over = c.hit(q, Action::Do(Do::Open(Page::Processes)));
                c.round(q, 6.0, if t.dark { hex(0x2A2D34) } else { hex(0xD3D6DC) });
                label(c, q, REST, &f::mem(size as u64), t.ink);
                if over {
                    c.round_line(q, 6.0, 2.5, t.ink3);
                    s.tip = Some((q, format!("{} itself, background services and smaller apps.", words::SYSTEM)));
                }
            }
        }
    }
}

fn label(c: &mut Canvas, q: Rect, name: &str, value: &str, ink: Rgba) {
    if q.w < 34.0 || q.h < 22.0 {
        return;
    }
    let big = q.w > 96.0 && q.h > 58.0;
    let pad = if big { 10.0 } else { 7.0 };
    let room = q.w - pad * 1.6;
    c.text_fit(name, q.x + pad, q.y + pad + 6.0, room, style(if big { 14.0 } else { 12.0 }, Semi, ink));
    let st = if big { style(20.0, Semi, ink.alpha(0.92)) } else { style(12.0, Regular, ink.alpha(0.92)) };
    if q.h > 40.0 && c.text_width(value, st) <= room {
        c.text(value, q.x + pad, q.y + pad + if big { 29.0 } else { 22.0 }, Align::Left, st);
    }
}

/// How to read the map.
fn key(c: &mut Canvas, t: &Theme, l: f32, r: f32, y: f32) {
    let st = style(12.0, Regular, t.ink2);
    c.text("Bigger holds more memory", l, y, Align::Left, st);
    let mut x = r - c.text("busier", r, y, Align::Right, st) - 7.0;
    for cpu in [0.6, 0.3, 0.1, 0.0] {
        x -= 11.0;
        c.round(rect(x, y - 5.0, 10.0, 10.0), 3.0, heat(cpu, t.dark).0);
        x -= 1.0;
    }
}

pub(super) fn simple(s: &mut State, _: &History, c: &mut Canvas, t: &Theme) {
    let (w, h) = c.size();
    let m = s.snap.memory;
    let health = Health::of(&m);
    title_controls(s, c, t.switch());
    let (l, r) = (14.0, w - 14.0);
    c.text(health.word(), l - 1.0, 66.0, Align::Left, style(32.0, Semi, t.health(health)));
    c.text(&f::mem(m.available()), r, 58.0, Align::Right, style(16.0, Semi, t.ink));
    let of = format!("free of {} GB", (m.total as f64 / GB as f64).round());
    c.text(&of, r, 76.0, Align::Right, style(12.0, Regular, t.ink2));
    key(c, t, l, r, 102.0);
    draw_map(s, c, t, rect(l - 1.5, 116.0, r - l + 3.0, h - 116.0 - 66.0));

    let [cpu, disk, third] = super::signal::stats(s);
    let mut all = vec![
        (cpu.name, cpu.value, cpu.page),
        (disk.name, disk.value, disk.page),
        (third.name, third.value, third.page),
    ];
    if third.page != Page::Network {
        all.push(("Download", f::rate(s.snap.network.down), Page::Network));
    }
    let k = (r - l) / 352.0;
    for ((name, value, page), x) in all.into_iter().zip([0.0, 88.0, 190.0, 268.0]) {
        let x = l + x * k;
        let q = rect(x - 7.0, h - 56.0, 84.0 * k, 46.0);
        if c.hit(q, Action::Do(Do::Open(page))) {
            c.round(q, 8.0, t.hover);
        }
        c.text(name, x, h - 43.0, Align::Left, style(12.0, Medium, t.ink2));
        c.text(&value, x, h - 24.0, Align::Left, style(16.0, Semi, t.ink));
    }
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

    // The map steps aside when the window is too narrow for both.
    let left = if w >= 640.0 { (w * 0.46).min(620.0) } else { 0.0 };
    if left > 0.0 {
        key(c, t, 14.0, left - 1.5, 56.0);
        draw_map(s, c, t, rect(12.5, 70.0, left - 12.5, height - 70.0 - 12.5));
    }
    let (l, r) = (left + 20.0, w - 18.0);
    if s.page_open {
        pages::draw(s, h, c, t, rect(l, 46.0, r - l, height - 46.0), s.page, true);
        return;
    }

    let n = s.span();
    let snap = &s.snap;
    let mut strips = vec![
        (
            Page::Memory,
            "Memory",
            f::pct(snap.memory.used_fraction()),
            format!("{} swap", f::mem(snap.memory.swap_used)),
            &h.memory,
            1.0,
        ),
        (
            Page::Processor,
            "Processor",
            f::pct(snap.cpu.total()),
            format!("{} cores", snap.cpu.cores.len()),
            &h.cpu,
            1.0,
        ),
    ];
    if let Some(g) = &snap.gpu {
        strips.push((Page::Graphics, "Graphics", f::pct(g.load), g.name.to_string(), &h.gpu, 1.0));
    }
    let down = ceiling(&h.down, n, 1e4);
    let (read, write) = (ceiling(&h.read, n, 1e6), ceiling(&h.write, n, 1e6));
    let since = |b| format!("{} since startup", f::disk(b));
    strips.push((Page::Network, "Download", f::rate(snap.network.down), since(snap.network.total_down), &h.down, down));
    strips.push((
        Page::Storage,
        "Disk read",
        f::rate(snap.disk.read),
        format!("{} free", f::disk(snap.disk.free)),
        &h.read,
        read,
    ));
    strips.push((
        Page::Storage,
        "Disk write",
        f::rate(snap.disk.write),
        since(snap.disk.total_written),
        &h.write,
        write,
    ));

    let step = ((height - 44.0) * 0.6 / strips.len() as f32).clamp(44.0, 74.0);
    let count = strips.len();
    for (i, (page, name, value, note, series, max)) in strips.into_iter().enumerate() {
        let y = 44.0 + step * i as f32;
        let q = rect(l - 8.0, y, r - l + 16.0, step - 2.0);
        if c.hit(q, Action::Do(Do::Open(page))) {
            c.round(q, 8.0, t.hover);
        }
        c.text(name, l, y + 13.0, Align::Left, style(12.0, Medium, t.ink2));
        c.text(&value, l, y + 32.0, Align::Left, style(17.0, Semi, t.ink));
        c.text(&note, r, y + 10.0, Align::Right, style(11.0, Medium, t.ink3));
        let p = rect(l + 104.0, y + 19.0, r - l - 104.0, step - 26.0);
        c.fill(rect(p.x, p.bottom(), p.w, 1.0), t.line);
        let metric = if page == Page::Memory { Metric::Memory } else { Metric::Processor };
        area(c, p, series, n, max, 1.75, t.metric(metric, 0.0), 0.18);
    }
    let y = 44.0 + step * count as f32 + 6.0;
    table_header(s, c, t, rect(l, y, r - l, 28.0), "Apps");
    link(c, "Search all", l + 46.0, y + 14.0, Align::Left, style(12.0, Medium, t.ink3), Do::Open(Page::Processes));
    c.fill(rect(l, y + 29.0, r - l, 1.0), t.line);
    list(
        s,
        c,
        t,
        rect(l, y + 32.0, r - l, height - y - 32.0),
        ListId::Page(Page::Memory),
        RowStyle::Table,
        true,
        "",
        t.ground,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn treemap_fills_the_space_in_proportion() {
        let r = rect(10.0, 20.0, 300.0, 400.0);
        let sizes = [6.0, 5.0, 3.0, 2.0, 1.0, 1.0, 0.5];
        let out = treemap(r, &sizes);
        let unit = r.w * r.h / sizes.iter().sum::<f32>();
        for (q, s) in out.iter().zip(sizes) {
            assert!((q.w * q.h - s * unit).abs() < 1.0);
            assert!(q.x >= r.x - 0.1 && q.right() <= r.right() + 0.1);
            assert!(q.y >= r.y - 0.1 && q.bottom() <= r.bottom() + 0.1);
        }
    }

    #[test]
    fn tiles_only_swap_when_clearly_bigger() {
        let k = |s: &str| RowKey::App(s.into());
        let old = [k("a"), k("b")];
        let mut close = vec![(k("a"), 100.0), (k("b"), 105.0)];
        settle(&mut close, &old);
        assert_eq!(close[0].0, k("a"));
        let mut far = vec![(k("a"), 100.0), (k("b"), 150.0)];
        settle(&mut far, &old);
        assert_eq!(far[0].0, k("b"));
    }
}
