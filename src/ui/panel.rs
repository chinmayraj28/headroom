//! Settings.

use super::map::treemap;
use super::paint::*;
use super::text::Weight::*;
use super::theme::{Field, Metric, Theme, hex};
use super::widgets::*;
use super::*;
use crate::model::Health;

const LOOKS: [(Look, &str, &str); 3] = [
    (Look::Signal, "Signal", "The window turns the colour of its health"),
    (Look::Dial, "Dial", "One big gauge and a board of graphs"),
    (Look::Map, "Map", "Apps as tiles, sized by memory"),
];

pub(super) fn draw(s: &mut State, c: &mut Canvas, t: &Theme) {
    let (w, h) = c.size();
    let width = (w - 40.0).min(460.0);
    let (l, r) = ((w - width) / 2.0, (w + width) / 2.0);
    button(c, "Done", w - 12.0, TITLE_MID, t.button, t.button_ink, Some(Do::Settings(false)));
    c.text("Settings", l - 1.0, 70.0, Align::Left, style(30.0, Semi, t.ink));

    c.text("Look", l, 116.0, Align::Left, style(13.0, Semi, t.ink));
    let gap = 12.0;
    let cw = (width - 2.0 * gap) / 3.0;
    // Smaller pictures leave room for every row in a short window.
    let ch = (cw * 1.12).min((h - 410.0).max(70.0));
    for (i, (look, name, _)) in LOOKS.into_iter().enumerate() {
        let q = rect(l + (cw + gap) * i as f32, 134.0, cw, ch);
        let on = s.settings.look == look;
        let over = c.hit(rect(q.x, q.y, q.w, q.h + 28.0), Action::Do(Do::SetLook(look)));
        thumbnail(s, c, q, look);
        if on {
            c.round_line(rect(q.x - 4.0, q.y - 4.0, q.w + 8.0, q.h + 8.0), 14.0, 2.5, t.ink);
        } else if over {
            c.round_line(rect(q.x - 4.0, q.y - 4.0, q.w + 8.0, q.h + 8.0), 14.0, 2.0, t.ink3.alpha(0.6));
        }
        let st = style(13.0, if on { Semi } else { Medium }, if on { t.ink } else { t.ink2 });
        c.text(name, q.x + q.w / 2.0, q.bottom() + 18.0, Align::Center, st);
    }
    let mut y = 134.0 + ch + 42.0;
    if let Some((_, _, about)) = LOOKS.iter().find(|k| k.0 == s.settings.look) {
        c.text(about, w / 2.0, y, Align::Center, style(12.0, Regular, t.ink2));
    }
    y += 30.0;

    let row = |c: &mut Canvas, y: f32, name: &str| {
        c.fill(rect(l, y, width, 1.0), t.line);
        c.text(name, l, y + 25.0, Align::Left, style(13.0, Medium, t.ink));
    };
    row(c, y, "Appearance");
    let modes = [("System", Mode::System), ("Light", Mode::Light), ("Dark", Mode::Dark)];
    let on = modes.iter().position(|m| m.1 == s.settings.mode).unwrap_or(0);
    let items = modes.map(|(n, m)| (n.to_string(), Do::SetMode(m))).to_vec();
    segmented(c, r, y + 25.0, items, on, t.switch());

    y += 50.0;
    row(c, y, "Update every");
    let on = INTERVALS.iter().position(|&i| i == s.settings.interval_ms).unwrap_or(1);
    let items = INTERVALS.map(|i| (interval_label(i), Do::SetInterval(i))).to_vec();
    segmented(c, r, y + 25.0, items, on, t.switch());

    y += 50.0;
    // Only macOS has room for words beside the icon.
    if cfg!(target_os = "macos") {
        row(c, y, "Percentage in the menu bar");
        let on = s.settings.menu_bar_percent;
        toggle(c, t, r, y + 25.0, on, Do::MenuBarPercent(!on));
        y += 50.0;
    }
    updates(s, c, t, l, r, y);
    y += 54.0;
    c.fill(rect(l, y, width, 1.0), t.line);

    if h > y + 34.0 {
        let text = concat!("Headroom ", env!("CARGO_PKG_VERSION"));
        c.text(text, w / 2.0, h - 20.0, Align::Center, style(12.0, Regular, t.ink3));
    }
}

/// Whether to look for new versions, what came of it, and the way to get one.
fn updates(s: &mut State, c: &mut Canvas, t: &Theme, l: f32, r: f32, y: f32) {
    c.fill(rect(l, y, r - l, 1.0), t.line);
    let title = style(13.0, Medium, t.ink);
    let note = style(12.0, Regular, t.ink2);
    if let Some(version) = s.newer() {
        c.text(&format!("Version {version} is ready"), l, y + 19.0, Align::Left, style(13.0, Semi, t.ink));
        c.text("Restarts Headroom", l, y + 37.0, Align::Left, note);
        button(c, "Update now", r, y + 27.0, t.button, t.button_ink, Some(Do::InstallUpdate));
        return;
    }
    c.text("Look for new versions", l, y + 19.0, Align::Left, title);
    let on = s.settings.check_updates;
    toggle(c, t, r, y + 27.0, on, Do::AutoUpdate(!on));
    let (text, can_check) = match &s.update {
        Some(Status::Checking) => ("Checking…".to_string(), false),
        Some(Status::Installing) => ("Updating…".to_string(), false),
        Some(Status::Current) => ("You have the latest".to_string(), true),
        Some(Status::Failed(why)) => (why.clone(), true),
        _ if on => ("Once a day".to_string(), true),
        _ => ("Off".to_string(), true),
    };
    let room = r - l - 60.0 - if can_check { 78.0 } else { 0.0 };
    let w = c.text_fit(&text, l, y + 37.0, room, note);
    let q = rect(l, y + 28.0, w, 18.0);
    if w >= room - 12.0 && c.hit(q, Action::Block) {
        s.tip = Some((q, text));
    }
    if can_check {
        link(c, "Check now", l + w + 12.0, y + 37.0, Align::Left, style(12.0, Semi, t.ink), Do::CheckUpdate);
    }
}

fn toggle(c: &mut Canvas, t: &Theme, right: f32, mid: f32, on: bool, act: Do) {
    let q = rect(right - 40.0, mid - 12.0, 40.0, 24.0);
    c.hit(q.inset(-6.0, -6.0), Action::Do(act));
    let green = hex(if t.dark { 0x35B889 } else { 0x149A70 });
    c.round(q, 12.0, if on { green } else { t.ink3.over(t.ground, 0.45) });
    c.circle(if on { q.right() - 12.0 } else { q.x + 12.0 }, q.mid(), 9.5, hex(0xFFFFFF));
}

/// A miniature of a look, in its own colours.
fn thumbnail(s: &State, c: &mut Canvas, q: Rect, look: Look) {
    let t = Theme::new(look, s.appearance());
    c.round(q, 10.0, t.ground);
    let p = 9.0;
    let inner = q.inset(p, p);
    let lines = |c: &mut Canvas, from: f32, ground| {
        for i in 0..3 {
            let y = from + 11.0 * i as f32;
            if y + 6.0 > q.bottom() - 5.0 {
                break;
            }
            c.round(rect(inner.x, y, 6.0, 6.0), 2.0, t.ink3);
            c.round(rect(inner.x + 10.0, y + 1.5, inner.w * (0.55 - 0.1 * i as f32), 3.0), 1.5, ground);
        }
    };
    match look {
        Look::Signal => {
            let f = Field::of(Health::of(&s.snap.memory));
            let h = q.h * 0.54;
            c.round(rect(q.x, q.y, q.w, h), 10.0, f.ground);
            c.fill(rect(q.x, q.y + h - 12.0, q.w, 12.0), f.ground);
            c.round(rect(inner.x, q.y + 14.0, inner.w * 0.58, 8.0), 3.0, f.ink);
            let n = 8;
            let cw = (inner.w - 2.0 * (n - 1) as f32) / n as f32;
            for i in 0..n {
                let k = [1.0, 1.0, 1.0, 0.6, 0.6, 0.35, 0.15, 0.15][i];
                c.round(rect(inner.x + (cw + 2.0) * i as f32, q.y + h - 26.0, cw, 17.0), 2.0, f.ink.alpha(k));
            }
            lines(c, q.y + h + 10.0, t.ink2);
        }
        Look::Dial => {
            let (cx, r) = (q.x + q.w / 2.0, q.w * 0.25);
            let cy = q.y + r + 14.0;
            let color = t.metric(Metric::Memory, 0.0);
            c.arc(cx, cy, r, -0.375, 0.375, 6.0, t.line);
            c.arc(cx, cy, r, -0.375, 0.14, 6.0, color);
            c.round(rect(cx - 8.0, cy - 3.0, 16.0, 6.0), 2.5, t.ink);
            let y = cy + r + 5.0;
            c.round(rect(q.x + 5.0, y, q.w - 10.0, q.bottom() - y - 5.0), 6.0, t.card);
            lines(c, y + 7.0, t.ink2);
        }
        Look::Map => {
            let fills = [None, Some(0.0), Some(0.6), Some(0.3), Some(0.1), Some(0.0), Some(0.0)];
            let area = rect(q.x + 6.0, q.y + 6.0, q.w - 12.0, q.h - 12.0);
            for (r, k) in treemap(area, &[5.0, 3.6, 2.6, 2.0, 1.4, 0.9, 0.7]).into_iter().zip(fills) {
                let r = r.inset(1.0, 1.0);
                match k {
                    None => c.round_line(r, 3.5, 1.25, t.ink3),
                    Some(k) => c.round(r, 3.5, super::map::heat(k, t.dark).0),
                }
            }
        }
    }
    c.round_line(q, 10.0, 1.0, t.ink3.alpha(0.3));
}
