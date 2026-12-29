//! Renders the real UI to PNG files, without a window or a Mac.
//! `cargo run --example preview -- <output dir> [name filter]`

use headroom::model::GB;
use headroom::platform::demo::{DemoSource, Scene};
use headroom::platform::{Detail, Source};
use headroom::settings::{Look, Mode, Settings};
use headroom::storage::{Folder, ScanUpdate};
use headroom::ui::{Appearance, Event, Key, MINI_SIZE, START_SIZE, Ui};
use headroom::update::Status;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use tiny_skia::Pixmap;

const SCALE: f32 = 2.0;
const WIDE: (f32, f32) = (800.0, 640.0);

struct Shot {
    ui: Ui,
    px: Pixmap,
    now: Instant,
}

impl Shot {
    fn new(look: Look, mode: Mode, advanced: bool, scene: Scene, size: (f32, f32)) -> Shot {
        let settings = Settings { look, mode, advanced, ..Settings::default() };
        let mut ui = Ui::new(settings, Appearance::Dark);
        let mut source = DemoSource::with(scene);
        for _ in 0..97 {
            ui.push(source.sample(Detail::Full));
        }
        let px = Pixmap::new((size.0 * SCALE) as u32, (size.1 * SCALE) as u32).expect("valid size");
        let mut s = Shot { ui, px, now: Instant::now() };
        s.draw();
        s
    }
    /// The mini view that goes with this window.
    fn mini(mut self) -> Shot {
        self.ui = self.ui.mini();
        self.px = Pixmap::new((MINI_SIZE.0 * SCALE) as u32, (MINI_SIZE.1 * SCALE) as u32).expect("valid size");
        self.draw();
        self
    }
    fn draw(&mut self) {
        self.ui.render(&mut self.px.as_mut(), SCALE, self.now);
    }
    fn hover(&mut self, x: f32, y: f32) -> &mut Self {
        self.ui.event(Event::PointerMoved { x, y }, self.now);
        self.draw();
        self
    }
    fn click(&mut self, x: f32, y: f32) -> &mut Self {
        self.hover(x, y);
        self.ui.event(Event::Pressed { right: false }, self.now);
        self.ui.event(Event::Released { right: false }, self.now);
        self.draw();
        self
    }
    fn key(&mut self, k: Key) -> &mut Self {
        self.ui.event(Event::Key(k), self.now);
        self.draw();
        self
    }
    fn text(&mut self, t: &str) -> &mut Self {
        self.ui.event(Event::Text(t.into()), self.now);
        self.draw();
        self
    }
    fn save(&mut self, dir: &Path, name: &str) {
        self.draw();
        let file = std::fs::File::create(dir.join(format!("{name}.png"))).expect("writable output directory");
        let mut e = png::Encoder::new(std::io::BufWriter::new(file), self.px.width(), self.px.height());
        e.set_color(png::ColorType::Rgba);
        e.set_depth(png::BitDepth::Eight);
        e.write_header().and_then(|mut w| w.write_image_data(self.px.data())).expect("image written");
    }
}

fn main() {
    let mut args = std::env::args().skip(1);
    let dir = PathBuf::from(args.next().unwrap_or_else(|| "preview".into()));
    let filter = args.next().unwrap_or_default();
    std::fs::create_dir_all(&dir).expect("output directory");

    let looks = [("signal", Look::Signal), ("dial", Look::Dial), ("map", Look::Map)];
    for (name, look) in looks {
        if !name.contains(&filter) {
            continue;
        }
        for (m, mode) in [("dark", Mode::Dark), ("light", Mode::Light)] {
            Shot::new(look, mode, false, Scene::Healthy, START_SIZE).save(&dir, &format!("{name}-simple-{m}"));
            Shot::new(look, mode, false, Scene::Healthy, START_SIZE).mini().save(&dir, &format!("{name}-mini-{m}"));
            Shot::new(look, mode, true, Scene::Healthy, WIDE).save(&dir, &format!("{name}-advanced-{m}"));
        }
        for (n, scene) in [("busy", Scene::Busy), ("strained", Scene::Strained), ("critical", Scene::Critical)] {
            Shot::new(look, Mode::Dark, false, scene, START_SIZE).save(&dir, &format!("{name}-simple-{n}"));
        }
        let mut s = Shot::new(look, Mode::Dark, false, Scene::Critical, START_SIZE).mini();
        s.hover(160.0, 260.0).save(&dir, &format!("{name}-mini-critical"));
        for i in 1..=7 {
            let mut s = Shot::new(look, Mode::Dark, true, Scene::Healthy, WIDE);
            s.key(Key::Digit(i)).save(&dir, &format!("{name}-page{i}"));
        }
        Shot::new(look, Mode::Dark, true, Scene::Healthy, (420.0, 640.0))
            .save(&dir, &format!("{name}-advanced-narrow"));
        Shot::new(look, Mode::Dark, true, Scene::Healthy, (1200.0, 860.0))
            .save(&dir, &format!("{name}-advanced-large"));
        let mut s = Shot::new(look, Mode::Dark, false, Scene::Healthy, START_SIZE);
        s.click(150.0, 460.0).hover(200.0, 520.0).save(&dir, &format!("{name}-menu"));
        s.key(Key::Escape).key(Key::Settings).save(&dir, &format!("{name}-settings"));
        let mut s = Shot::new(look, Mode::Dark, false, Scene::Healthy, START_SIZE);
        s.ui.update_status(Status::Available { version: "0.3.0".into() });
        s.save(&dir, &format!("{name}-update"));
        s.key(Key::Settings).save(&dir, &format!("{name}-update-settings"));
    }

    if "extra".contains(&filter) {
        let mut s = Shot::new(Look::Signal, Mode::Dark, true, Scene::Healthy, WIDE);
        s.key(Key::Find).text("chr").save(&dir, "extra-search");
        s.key(Key::Digit(1)).hover(500.0, 180.0).save(&dir, "extra-graph-hover");
        s.key(Key::Digit(4));
        for (label, size) in
            [("Applications", 61), ("App data", 47), ("Developer", 38), ("Downloads", 22), ("Caches", 9)]
        {
            s.ui.scan_update(ScanUpdate::Folder(Folder { label, path: "/".into(), size: size * GB }));
        }
        s.ui.scan_update(ScanUpdate::Done);
        s.save(&dir, "extra-scan");

        let mut s = Shot::new(Look::Signal, Mode::Dark, false, Scene::Strained, START_SIZE);
        s.hover(100.0, 230.0).save(&dir, "extra-tip");
        // Ask the second app to quit, then see what happens when it refuses.
        s.click(335.0, 450.0).save(&dir, "extra-quitting");
        println!("commands: {:?}", s.ui.take_commands());
        s.now += Duration::from_secs(6);
        s.hover(335.0, 450.0);
        s.ui.event(Event::Pressed { right: false }, s.now);
        s.now += Duration::from_millis(500);
        s.save(&dir, "extra-force");
        s.now += Duration::from_millis(400);
        s.ui.notify("Safari has unsaved work and asked to stay open");
        s.save(&dir, "extra-toast");
        println!("commands: {:?}", s.ui.take_commands());
    }
}
