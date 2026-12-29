//! The mini view under the menu bar: the simple view, boiled down, in the current look.

use super::format as f;
use super::map;
use super::paint::*;
use super::signal::stats;
use super::text::Weight::*;
use super::theme::{Field, Metric, Theme};
use super::widgets::*;
use super::*;
use crate::model::Health;

const HEAD: f32 = 128.0;
const FOOT: f32 = 42.0;

pub(super) fn draw(s: &mut State, c: &mut Canvas, t: &Theme) {
    let (w, h) = c.size();
    let (l, r) = (16.0, w - 16.0);
    let m = s.snap.memory;
    let health = Health::of(&m);
    let free = f::mem(m.available());

    match t.look {
        Look::Signal => {
            let Field { ground, ink } = Field::of(health);
            c.fill(rect(0.0, 0.0, w, HEAD), ground);
            c.text(health.word(), l - 1.0, 34.0, Align::Left, style(32.0, Semi, ink));
            c.text(&free, r, 27.0, Align::Right, style(15.0, Semi, ink));
            c.text("free", r, 44.0, Align::Right, style(12.0, Medium, ink.alpha(0.88)));
            let fills = [1.0, 0.66, 0.42, 0.2].map(|k| ink.alpha(k));
            cells(c, rect(l, 66.0, r - l, 42.0), &m, fills, ink.alpha(0.32));
            if c.hit(rect(l, 66.0, r - l, 42.0), Action::Do(Do::Open(Page::Memory))) {
                s.tip = Some((rect(l, 66.0, r - l, 42.0), breakdown(s)));
            }
        }
        Look::Dial => {
            let (cx, cy, radius) = (l + 48.0, 70.0, 43.0);
            let mark = t.health(health);
            let color = if health >= Health::Strained { mark } else { t.metric(Metric::Memory, 0.0) };
            let turn = |v: f32| -0.375 + 0.75 * v.min(1.0);
            c.arc(cx, cy, radius, turn(0.0), turn(1.0), 10.0, t.line);
            c.arc(cx, cy, radius, turn(0.0), turn(m.used_fraction()), 10.0, color);
            c.text(&f::pct(m.used_fraction()), cx, cy, Align::Center, style(20.0, Semi, t.ink));
            c.text(&free, l + 116.0, 56.0, Align::Left, style(28.0, Semi, t.ink));
            let word = style(14.0, Semi, mark);
            let x = l + 117.0 + c.text("free  ", l + 117.0, 86.0, Align::Left, style(14.0, Medium, t.ink2));
            c.text(health.word(), x, 86.0, Align::Left, word);
            let q = rect(l, 20.0, r - l, 96.0);
            if c.hit(q, Action::Do(Do::Open(Page::Memory))) {
                s.tip = Some((q, breakdown(s)));
            }
        }
        Look::Map => {
            c.text(health.word(), l - 1.0, 28.0, Align::Left, style(24.0, Semi, t.health(health)));
            c.text(&format!("{free} free"), r, 28.0, Align::Right, style(14.0, Semi, t.ink));
            // The map is the list here, so it takes the list's space too.
            map::draw_map(s, c, t, rect(l - 1.5, 50.0, r - l + 3.0, h - 50.0 - FOOT - 60.0));
            figures(s, c, t, l, r, h - FOOT - 50.0);
            footer(s, c, t, l, r, h);
            return;
        }
    }
    figures(s, c, t, l, r, HEAD + 12.0);
    let top = HEAD + 62.0;
    c.fill(rect(l, top, r - l, 1.0), t.line);
    let body = rect(l, top + 4.0, r - l, h - FOOT - top - 4.0);
    list(s, c, t, body, ListId::Simple, RowStyle::Plain, true, "", t.ground);
    footer(s, c, t, l, r, h);
}

fn breakdown(s: &State) -> String {
    let m = s.snap.memory;
    format!("Apps {}, system {}, compressed {}.", f::mem(m.app), f::mem(m.wired), f::mem(m.compressed))
}

/// Processor, storage and battery on one line.
fn figures(s: &State, c: &mut Canvas, t: &Theme, l: f32, r: f32, y: f32) {
    let col = (r - l - 24.0) / 3.0;
    let metrics = [Metric::Processor, Metric::Storage, Metric::Battery];
    for (i, st) in stats(s).into_iter().enumerate() {
        let x = l + (col + 12.0) * i as f32;
        let q = rect(x - 6.0, y - 5.0, col + 12.0, 48.0);
        if c.hit(q, Action::Do(Do::Open(st.page))) {
            c.round(q, 8.0, t.hover);
        }
        c.text(st.name, x, y + 6.0, Align::Left, style(11.5, Medium, t.ink2));
        c.text(&st.value, x, y + 22.0, Align::Left, style(15.0, Semi, t.ink));
        let color = if t.look == Look::Dial { t.metric(metrics[i], 0.0) } else { t.level(st.alarm) };
        bar(c, rect(x, y + 34.0, col, 3.0), st.fill, t.line, color);
    }
}

fn footer(s: &State, c: &mut Canvas, t: &Theme, l: f32, r: f32, h: f32) {
    let y = h - FOOT;
    c.fill(rect(0.0, y, r + 16.0, FOOT), t.ground);
    c.fill(rect(0.0, y, r + 16.0, 1.0), t.line);
    let mid = y + FOOT / 2.0;
    link(c, "Open Headroom", l, mid, Align::Left, style(13.0, Medium, t.ink), Do::OpenWindow);
    let q = rect(r - 20.0, mid - 13.0, 26.0, 26.0);
    if c.hit(q, Action::Do(Do::Settings(true))) {
        c.round(q, 8.0, t.ink.alpha(0.1));
    }
    gear(c, q.x + 13.0, mid, t.ink2);
    if s.newer().is_some() {
        button(c, "Update", q.x - 6.0, mid, t.button, t.button_ink, Some(Do::Settings(true)));
    }
}
