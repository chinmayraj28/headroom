//! How long a frame takes to draw, and how much memory the UI holds on to.
//! `cargo run --release --example bench`

use headroom::platform::demo::DemoSource;
use headroom::platform::{Detail, Source};
use headroom::settings::{Look, Settings};
use headroom::ui::{Appearance, Ui};
use std::time::Instant;
use tiny_skia::Pixmap;

fn main() {
    for look in [Look::Signal, Look::Dial, Look::Map] {
        for advanced in [false, true] {
            let mut ui = Ui::new(Settings { look, advanced, ..Settings::default() }, Appearance::Dark);
            let (w, h) = ui.start_size();
            let mut px = Pixmap::new(w as u32 * 2, h as u32 * 2).expect("valid size");
            let mut source = DemoSource::new();
            let mut total = 0.0;
            const N: u32 = 200;
            for _ in 0..N {
                ui.push(source.sample(Detail::Full));
                let t = Instant::now();
                ui.render(&mut px.as_mut(), 2.0, t);
                total += t.elapsed().as_secs_f64();
            }
            println!(
                "{look:?} {}: {:.2} ms a frame",
                if advanced { "advanced" } else { "simple" },
                total * 1e3 / N as f64
            );
        }
    }
    if let Ok(s) = std::fs::read_to_string("/proc/self/status") {
        s.lines().filter(|l| l.starts_with("VmRSS") || l.starts_with("RssAnon")).for_each(|l| println!("{l}"));
    }
}
