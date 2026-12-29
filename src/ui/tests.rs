//! Drives the UI the way a person would: by position, against what was drawn.

use super::*;
use crate::platform::demo::{DemoSource, Scene};
use crate::platform::{Detail, Source};
use tiny_skia::Pixmap;

struct Rig {
    ui: Ui,
    source: DemoSource,
    px: Pixmap,
    now: Instant,
}

impl Rig {
    fn new(look: Look, advanced: bool) -> Rig {
        let mut ui = Ui::new(Settings { look, advanced, ..Settings::default() }, Appearance::Dark);
        let (w, h) = ui.start_size();
        let mut source = DemoSource::with(Scene::Healthy);
        ui.push(source.sample(Detail::Full));
        ui.push(source.sample(Detail::Full));
        let mut r = Rig { ui, source, px: Pixmap::new(w as u32, h as u32).unwrap(), now: Instant::now() };
        r.draw();
        r.ui.take_commands();
        r
    }
    fn draw(&mut self) {
        self.ui.render(&mut self.px.as_mut(), 1.0, self.now);
    }
    fn send(&mut self, e: Event) {
        self.ui.event(e, self.now);
        self.draw();
    }
    /// Middle of the first clickable area whose action matches.
    fn find(&self, want: impl Fn(&Do) -> bool) -> (f32, f32) {
        let hit = self.ui.hits.iter().find(|h| matches!(&h.action, Action::Do(d) if want(d)));
        let r = hit.expect("nothing on screen does that").rect;
        (r.x + r.w / 2.0, r.mid())
    }
    fn point(&mut self, (x, y): (f32, f32)) {
        self.send(Event::PointerMoved { x, y });
    }
    fn click(&mut self, want: impl Fn(&Do) -> bool) {
        let at = self.find(want);
        self.point(at);
        self.send(Event::Pressed { right: false });
        self.send(Event::Released { right: false });
    }
    fn stops(&mut self) -> Vec<Stop> {
        let c = self.ui.take_commands();
        c.into_iter().filter_map(|c| if let Command::Stop { how, .. } = c { Some(how) } else { None }).collect()
    }
}

#[test]
fn quitting_takes_one_click_and_forcing_takes_a_hold() {
    let mut r = Rig::new(Look::Signal, false);
    let row = r.find(|d| matches!(d, Do::Menu(_)));
    r.point(row);
    r.click(|d| matches!(d, Do::Quit(_)));
    assert_eq!(r.stops(), [Stop::Quit]);

    // It ignores us, so after a while it can be forced.
    r.now += STUBBORN + Duration::from_millis(1);
    r.draw();
    let force = r.find(|d| matches!(d, Do::Force(_)));
    r.point(force);

    // A click isn't enough...
    r.send(Event::Pressed { right: false });
    r.now += HOLD / 2;
    r.send(Event::Released { right: false });
    r.now += HOLD;
    r.draw();
    assert_eq!(r.stops(), []);

    // ...and holding fires exactly once.
    r.send(Event::Pressed { right: false });
    r.now += HOLD;
    r.draw();
    r.now += HOLD;
    r.draw();
    r.send(Event::Released { right: false });
    assert_eq!(r.stops(), [Stop::Force]);
}

#[test]
fn a_double_click_does_not_take_the_next_app_too() {
    let mut r = Rig::new(Look::Signal, false);
    let row = r.find(|d| matches!(d, Do::Menu(_)));
    r.point(row);
    let quit = r.find(|d| matches!(d, Do::Quit(_)));
    r.click(|d| matches!(d, Do::Quit(_)));
    assert_eq!(r.stops(), [Stop::Quit]);

    // The app goes, and the next row takes its place under the pointer.
    let mut s = r.source.sample(Detail::Full);
    s.processes.retain(|p| &*p.app != "Google Chrome");
    r.now = Instant::now();
    r.ui.push(s);
    r.draw();
    r.point(quit);
    r.click(|d| matches!(d, Do::Quit(_)));
    assert_eq!(r.stops(), []);
    r.now += SETTLE + Duration::from_millis(50);
    r.click(|d| matches!(d, Do::Quit(_)));
    assert_eq!(r.stops(), [Stop::Quit]);
}

#[test]
fn sliding_off_a_button_cancels_it() {
    let mut r = Rig::new(Look::Dial, false);
    let row = r.find(|d| matches!(d, Do::Menu(_)));
    r.point(row);
    let quit = r.find(|d| matches!(d, Do::Quit(_)));
    r.point(quit);
    r.send(Event::Pressed { right: false });
    r.point((quit.0, 5.0));
    r.send(Event::Released { right: false });
    assert_eq!(r.stops(), []);
}

#[test]
fn a_menu_blocks_what_is_beneath_it() {
    let mut r = Rig::new(Look::Map, false);
    r.click(|d| matches!(d, Do::Menu(_)));
    assert!(r.ui.s.menu.is_some());
    // Clicking a tile elsewhere only closes the menu.
    r.point((40.0, 300.0));
    r.send(Event::Pressed { right: false });
    r.send(Event::Released { right: false });
    assert!(r.ui.s.menu.is_none());
    assert!(r.ui.s.selected.is_none());
    assert_eq!(r.stops(), []);
}

#[test]
fn protected_processes_offer_no_quit() {
    let mut r = Rig::new(Look::Signal, true);
    r.send(Event::Key(Key::Find));
    r.send(Event::Text("windowserver".into()));
    let row = r.find(|d| matches!(d, Do::Menu(_)));
    r.point(row);
    r.click(|d| matches!(d, Do::Menu(_)));
    assert!(r.ui.s.menu.is_some());
    assert!(!r.ui.hits.iter().any(|h| matches!(h.action, Action::Do(Do::Quit(_) | Do::Force(_)))));
}

#[test]
fn rows_hold_still_under_the_pointer() {
    let mut r = Rig::new(Look::Signal, false);
    r.click(|d| matches!(d, Do::SortBy(Sort::Cpu)));
    let keys = |r: &Rig| r.ui.s.rows.iter().map(|x| x.0.key.clone()).collect::<Vec<_>>();
    let row = r.find(|d| matches!(d, Do::Menu(_)));
    r.point(row);
    let before = keys(&r);
    for _ in 0..40 {
        let s = r.source.sample(Detail::Full);
        r.ui.push(s);
        r.draw();
        assert_eq!(keys(&r), before);
    }
}

#[test]
fn choosing_a_look_applies_and_saves_it() {
    let mut r = Rig::new(Look::Signal, false);
    r.send(Event::Key(Key::Settings));
    r.click(|d| *d == Do::SetLook(Look::Map));
    let saved = r.ui.take_commands();
    assert!(matches!(&saved[..], [Command::SettingsChanged(s)] if s.look == Look::Map));
}

#[test]
fn keyboard_reaches_the_menu() {
    let mut r = Rig::new(Look::Dial, false);
    for k in [Key::Down, Key::Down, Key::Enter, Key::Enter] {
        r.send(Event::Key(k));
    }
    assert_eq!(r.stops(), [Stop::Quit]);
}

#[test]
fn it_sleeps_when_nothing_is_happening() {
    let mut r = Rig::new(Look::Signal, false);
    assert!(!r.ui.needs_redraw());
    assert_eq!(r.ui.wake_at(), None);
    // Moving within one row changes nothing.
    let (x, y) = r.find(|d| matches!(d, Do::Menu(_)));
    r.point((x, y));
    r.draw();
    r.ui.event(Event::PointerMoved { x: x + 3.0, y }, r.now);
    assert!(!r.ui.needs_redraw());
}

#[test]
fn the_mini_view_leads_to_the_window() {
    let window = Rig::new(Look::Dial, true);
    let (w, h) = MINI_SIZE;
    let mut r = Rig { ui: window.ui.mini(), px: Pixmap::new(w as u32, h as u32).unwrap(), ..window };
    r.draw();
    r.click(|d| *d == Do::Open(Page::Processor));
    r.click(|d| *d == Do::Settings(true));
    r.send(Event::Key(Key::Escape));
    let mut c = r.ui.take_commands();
    c.retain(|c| !matches!(c, Command::LoadIcon { .. }));
    let open = |k| Command::OpenWindow { then: Some(k) };
    assert_eq!(c, [open(Key::Digit(2)), open(Key::Settings), Command::Dismiss]);
}

#[test]
fn an_update_waits_for_a_yes() {
    let mut r = Rig::new(Look::Signal, true);
    r.ui.update_status(Status::Available { version: "9.0.0".into() });
    r.draw();
    assert_eq!(r.ui.take_commands(), []);
    // The button in the title bar only leads to Settings.
    r.click(|d| *d == Do::Settings(true));
    assert_eq!(r.ui.take_commands(), []);
    r.click(|d| *d == Do::InstallUpdate);
    assert_eq!(r.ui.take_commands(), [Command::InstallUpdate]);
    // And it can't be asked for twice.
    assert!(!r.ui.hits.iter().any(|h| h.action == Action::Do(Do::InstallUpdate)));
}

/// Random input at awkward sizes, on Macs with missing parts, must never panic.
#[test]
fn survives_anything() {
    let mut seed = 7u32;
    let mut rnd = move |n: u32| {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        seed % n
    };
    for round in 0..45u32 {
        let look = [Look::Signal, Look::Dial, Look::Map][round as usize % 3];
        let mut r = Rig::new(look, round % 2 == 0);
        if round % 5 == 0 {
            r.ui = r.ui.mini();
        }
        for _ in 0..60 {
            match rnd(16) {
                0 => r.px = Pixmap::new(1 + rnd(1400), 1 + rnd(1000)).unwrap(),
                1 => {
                    let mut s = r.source.sample(Detail::Full);
                    match rnd(6) {
                        0 => s = Snapshot::default(),
                        1 => s.gpu = None,
                        2 => s.battery = None,
                        3 => s.cpu.cores.truncate(rnd(4) as usize),
                        4 => s.processes.truncate(rnd(3) as usize),
                        _ => {
                            s.memory.total *= 1 + rnd(12) as u64;
                            s.disk.total = 0;
                        }
                    }
                    r.ui.push(s);
                }
                2 => {
                    let k = [Key::Up, Key::Down, Key::Tab, Key::Enter, Key::Escape, Key::Backspace, Key::Find];
                    r.ui.event(Event::Key(k[rnd(7) as usize]), r.now);
                }
                3 => r.ui.event(Event::Key(Key::Digit(rnd(10) as u8)), r.now),
                4 if rnd(2) == 0 => r.ui.update_status(Status::Available { version: "9.0.0".into() }),
                4 => r.ui.event(Event::Text("a日é\n".into()), r.now),
                5 => r.ui.event(Event::Scrolled { dy: rnd(400) as f32 - 200.0 }, r.now),
                6 => r.ui.event(Event::PointerLeft, r.now),
                7 => r.now += Duration::from_millis(rnd(4000) as u64),
                8 | 9 => r.ui.event(Event::Pressed { right: rnd(4) == 0 }, r.now),
                10 | 11 => r.ui.event(Event::Released { right: false }, r.now),
                _ => {
                    // Usually aim at something real.
                    let n = r.ui.hits.len() as u32;
                    let (x, y) = if n > 0 && rnd(4) > 0 {
                        let h = r.ui.hits[rnd(n) as usize].rect;
                        (h.x + h.w / 2.0, h.mid())
                    } else {
                        (rnd(1400) as f32, rnd(1000) as f32)
                    };
                    r.ui.event(Event::PointerMoved { x, y }, r.now);
                }
            }
            r.draw();
        }
    }
}
