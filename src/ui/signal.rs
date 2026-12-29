//! "Signal": the window takes on the colour of its health.

use super::chart::{area, ceiling};
use super::format as f;
use super::paint::*;
use super::text::Weight::*;
use super::theme::{Field, Theme};
use super::widgets::*;
use super::*;
use crate::model::{GB, Health};

const FIELD: f32 = 266.0;

pub(super) fn simple(s: &mut State, _: &History, c: &mut Canvas, t: &Theme) {
    let (w, h) = c.size();
    let m = s.snap.memory;
    let health = Health::of(&m);
    let Field { ground, ink } = Field::of(health);
    let (l, r) = (20.0, w - 20.0);
    c.fill(rect(0.0, 0.0, w, FIELD), ground);
    title_controls(s, c, Switch(ink.alpha(0.1), ink, ground, ink.alpha(0.85)));

    c.text(health.word(), l - 2.0, 78.0, Align::Left, style(50.0, Semi, ink));
    let x = l + c.text(&f::mem(m.available()), l, 117.0, Align::Left, style(16.0, Semi, ink));
    let of = format!(" free of {} GB", (m.total as f64 / GB as f64).round());
    c.text(&of, x, 117.0, Align::Left, style(16.0, Regular, ink.alpha(0.85)));

    let fills = [1.0, 0.66, 0.42, 0.2].map(|k| ink.alpha(k));
    cells(c, rect(l, 142.0, r - l, 56.0), &m, fills, ink.alpha(0.32));
    // Columns are as wide as their names need.
    let k = (r - l) / 340.0;
    for (i, x) in [0.0, 80.0, 168.0, 268.0].into_iter().enumerate() {
        kind(s, c, i, l + x * k, 221.0, Some(fills[i]), ink, ink.alpha(0.88));
    }

    let col = (r - l - 32.0) / 3.0;
    for (i, st) in stats(s).into_iter().enumerate() {
        let x = l + (col + 16.0) * i as f32;
        let q = rect(x - 8.0, 280.0, col + 16.0, 58.0);
        if c.hit(q, Action::Do(Do::Open(st.page))) {
            c.round(q, 9.0, t.hover);
        }
        c.text(st.name, x, 293.0, Align::Left, style(12.0, Medium, t.ink2));
        c.text(&st.value, x, 312.0, Align::Left, style(18.0, Semi, t.ink));
        bar(c, rect(x, 327.0, col, 4.0), st.fill, t.line, t.level(st.alarm));
    }
    c.fill(rect(0.0, 350.0, w, 1.0), t.line);
    list_title(s, c, t, l, r, 372.0);
    list(s, c, t, rect(l, 390.0, r - l, h - 390.0), ListId::Simple, RowStyle::Roomy, true, "", t.ground);
}

/// "Using the most" with Memory / Processor to choose between.
pub(super) fn list_title(s: &State, c: &mut Canvas, t: &Theme, l: f32, r: f32, y: f32) {
    c.text("Using the most", l, y, Align::Left, style(13.0, Semi, t.ink));
    let mut x = r;
    for (name, by) in [("Processor", Sort::Cpu), ("Memory", Sort::Mem)] {
        let on = s.sort == by;
        let st = style(12.0, if on { Semi } else { Medium }, if on { t.ink } else { t.ink3 });
        x -= link(c, name, x, y, Align::Right, st, Do::SortBy(by)) + 14.0;
    }
}

/// One of the three figures under the headline.
pub(super) struct Stat {
    pub name: &'static str,
    pub value: String,
    /// How full to draw it.
    pub fill: f32,
    /// How worrying it is.
    pub alarm: f32,
    pub page: Page,
}

pub(super) fn stats(s: &State) -> [Stat; 3] {
    let cpu = s.snap.cpu.total();
    let d = s.snap.disk;
    let full = if d.total == 0 { 0.0 } else { 1.0 - d.free as f32 / d.total as f32 };
    let third = match (s.snap.battery, &s.snap.gpu) {
        (Some(b), _) => Stat {
            name: if b.charging { "Charging" } else { "Battery" },
            value: f::pct(b.level),
            fill: b.level,
            alarm: match b.level {
                l if b.plugged_in || l > 0.2 => 0.0,
                l if l > 0.1 => 0.8,
                _ => 1.0,
            },
            page: Page::Battery,
        },
        (None, Some(g)) => {
            Stat { name: "Graphics", value: f::pct(g.load), fill: g.load, alarm: g.load, page: Page::Graphics }
        }
        (None, None) => {
            Stat { name: "Download", value: f::rate(s.snap.network.down), fill: 0.0, alarm: 0.0, page: Page::Network }
        }
    };
    [
        Stat { name: "Processor", value: f::pct(cpu), fill: cpu, alarm: cpu, page: Page::Processor },
        Stat { name: "Storage free", value: f::disk(d.free), fill: full, alarm: full, page: Page::Storage },
        third,
    ]
}

pub(super) fn advanced(s: &mut State, h: &History, c: &mut Canvas, t: &Theme) {
    let (w, height) = c.size();
    let m = s.snap.memory;
    let health = Health::of(&m);
    let Field { ground, ink } = Field::of(health);
    let roomy = w >= 640.0;
    let side = if roomy { 208.0 } else { 116.0 };
    c.fill(rect(0.0, 0.0, side, height), ground);
    let pad = if roomy { 20.0 } else { 14.0 };
    c.text(health.word(), pad - 1.0, 64.0, Align::Left, style(if roomy { 30.0 } else { 20.0 }, Semi, ink));
    let free = format!("{} free", f::mem(m.available()));
    c.text(&free, pad, if roomy { 90.0 } else { 84.0 }, Align::Left, style(12.5, Medium, ink.alpha(0.88)));

    let pages = s.pages();
    let step = ((height - 112.0 - 48.0) / pages.len() as f32).min(58.0);
    let n = 60;
    for (i, &p) in pages.iter().enumerate() {
        let r = rect(pad - 10.0, 110.0 + step * i as f32, side - 2.0 * (pad - 10.0), step - 4.0);
        let on = s.page == p;
        let over = c.hit(r, Action::Do(Do::Open(p)));
        if on {
            c.round(r, 10.0, ink);
        } else if over {
            c.round(r, 10.0, ink.alpha(0.1));
        }
        let k = if on { ground } else { ink };
        let (value, series) = match p {
            Page::Memory => (f::mem(m.used()), Some((&h.memory, 1.0))),
            Page::Processor => (f::pct(s.snap.cpu.total()), Some((&h.cpu, 1.0))),
            Page::Processes => (format!("{} running", s.snap.processes.len()), None),
            Page::Storage => (format!("{} free", f::disk(s.snap.disk.free)), Some((&h.read, ceiling(&h.read, n, 1e6)))),
            Page::Network => (f::rate(s.snap.network.down), Some((&h.down, ceiling(&h.down, n, 1e4)))),
            Page::Graphics => (f::pct(s.snap.gpu.as_ref().map_or(0.0, |g| g.load)), Some((&h.gpu, 1.0))),
            Page::Battery => (f::pct(s.snap.battery.map_or(0.0, |b| b.level)), None),
        };
        c.text(p.title(), r.x + 11.0, r.mid() - 9.0, Align::Left, style(13.0, Semi, k));
        c.text_fit(&value, r.x + 11.0, r.mid() + 9.0, r.w - 14.0, style(12.0, Medium, k.alpha(0.88)));
        if !roomy {
            continue;
        }
        let g = rect(r.right() - 76.0, r.mid() - 14.0, 64.0, 28.0);
        if let Some((series, max)) = series {
            area(c, g, series, n, max, 1.5, k, 0.18);
        } else if let (Page::Battery, Some(b)) = (p, s.snap.battery) {
            let shell = rect(g.right() - 34.0, g.mid() - 7.5, 30.0, 15.0);
            c.round_line(shell, 4.0, 1.5, k);
            c.round(rect(shell.right() + 1.5, shell.mid() - 2.5, 2.0, 5.0), 1.0, k);
            c.round(rect(shell.x + 3.0, shell.y + 3.0, (24.0 * b.level).max(2.0), 9.0), 2.0, k);
        }
    }
    if roomy {
        pace(s, c, 20.0, Some(side - 20.0), height - 24.0, ink);
    } else {
        // No room for the interval here; it is in Settings too.
        let word = if s.paused { "Resume" } else { "Pause" };
        link(c, word, pad, height - 24.0, Align::Left, style(12.0, Medium, ink), Do::Pause);
    }

    title_controls(s, c, t.switch());
    let gap = if roomy { 26.0 } else { 18.0 };
    let r = rect(side + gap, 52.0, w - side - gap - 22.0, height - 52.0);
    pages::draw(s, h, c, t, r, s.page, false);
}
