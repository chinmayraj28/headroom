use super::appkit;
use super::input::Input;
use super::menu::{self, MenuBar};
use super::sampler::{Reading, Sampler, View};
use super::window::{Pane, Place, appearance};
use headroom::platform::{self, Detail, demo::DemoSource};
use headroom::settings::Settings;
use headroom::storage::{self, Folder, ScanUpdate};
use headroom::ui::{Appearance, Command, Event, Key, Ui};
use objc2::rc::autoreleasepool;
use std::collections::VecDeque;
use std::error::Error;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tray_icon::menu::MenuEvent;
use tray_icon::{MouseButton, MouseButtonState, TrayIconEvent};
use winit::application::ApplicationHandler;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::platform::macos::EventLoopBuilderExtMacOS;
use winit::window::WindowId;

/// Longest stretch to spend loading icons before letting the event loop turn.
const ICON_TIME: Duration = Duration::from_millis(6);

/// News from other threads and from AppKit callbacks.
enum Message {
    Reading(Reading),
    Scan(ScanUpdate),
    /// The menu bar item was clicked.
    Toggle,
    /// Show the window, whatever state it is in.
    Open,
    /// "Settings…" was picked from the app menu.
    Settings,
}

/// Runs until the user quits. `demo` asks for made-up data with these settings,
/// leaving the saved ones alone.
pub fn run(demo: Option<Settings>) -> Result<(), Box<dyn Error>> {
    let (demo, settings) = match demo {
        Some(settings) => (true, settings),
        None => (false, Settings::load()),
    };
    let event_loop = EventLoop::with_user_event().with_default_menu(false).build()?;
    let proxy = event_loop.create_proxy();
    forward_clicks(&proxy);

    let to = proxy.clone();
    let sampler = Sampler::start(
        move || {
            if demo { Box::new(DemoSource::new()) } else { platform::source() }
        },
        move |reading| to.send_event(Message::Reading(reading)).is_ok(),
    )?;

    sampler.set_interval(interval(&settings));

    let mut app = App {
        demo,
        proxy,
        sampler,
        ui: Ui::new(settings.clone(), Appearance::Light),
        settings,
        input: Input::default(),
        pane: None,
        place: None,
        menu_bar: None,
        icons: VecDeque::new(),
        trim: false,
    };
    event_loop.run_app(&mut app)?;
    Ok(())
}

fn forward_clicks(proxy: &EventLoopProxy<Message>) {
    let to = proxy.clone();
    TrayIconEvent::set_event_handler(Some(move |event| {
        if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = event {
            let _ = to.send_event(Message::Toggle);
        }
    }));
    let to = proxy.clone();
    MenuEvent::set_event_handler(Some(Arc::new(move |event: MenuEvent| {
        let message = match event.id().as_ref() {
            menu::OPEN => Message::Open,
            menu::SETTINGS => Message::Settings,
            _ => return,
        };
        let _ = to.send_event(message);
    })));
    let to = proxy.clone();
    appkit::on_reopen(move || {
        let _ = to.send_event(Message::Open);
    });
}

fn interval(settings: &Settings) -> Duration {
    Duration::from_millis(settings.interval_ms.into())
}

struct App {
    demo: bool,
    settings: Settings,
    proxy: EventLoopProxy<Message>,
    sampler: Sampler,
    ui: Ui,
    input: Input,
    /// `None` while only the menu bar item is showing.
    pane: Option<Pane>,
    place: Option<Place>,
    menu_bar: Option<MenuBar>,
    /// Icons the UI is waiting for, as bundle path and size.
    icons: VecDeque<(Arc<str>, u32)>,
    /// The window has just gone: return its memory at the next quiet moment.
    trim: bool,
}

impl App {
    fn open(&mut self, event_loop: &ActiveEventLoop) {
        appkit::come_forward();
        if self.pane.is_none() {
            // The system may have changed sides while there was no window to tell us.
            if let Some(theme) = event_loop.system_theme() {
                self.ui.set_appearance(appearance(theme));
            }
            let size = self.ui.start_size();
            match Pane::open(event_loop, self.place, size, self.settings.mode) {
                Ok(pane) => {
                    self.pane = Some(pane);
                    self.draw();
                    self.sampler.set_view(View::Visible);
                }
                Err(e) => eprintln!("headroom: could not open the window: {e}"),
            }
        }
        if let Some(pane) = &self.pane {
            pane.window.set_minimized(false);
            pane.window.focus_window();
        }
    }

    fn close(&mut self) {
        let Some(pane) = self.pane.take() else {
            return;
        };
        self.place = pane.place();
        drop(pane);
        self.input = Input::default();
        self.trim = true;
        self.sampler.set_view(View::Closed);
        appkit::step_back();
    }

    fn toggle(&mut self, event_loop: &ActiveEventLoop) {
        if self.pane.as_ref().is_some_and(|p| p.window.has_focus()) {
            self.close();
        } else {
            self.open(event_loop);
        }
    }

    fn draw(&mut self) {
        if let Some(pane) = self.pane.as_mut().filter(|p| !p.hidden)
            && let Err(e) = pane.draw(&mut self.ui)
        {
            eprintln!("headroom: could not draw: {e}");
        }
    }

    fn receive(&mut self, event_loop: &ActiveEventLoop, message: Message) {
        match message {
            Message::Reading(reading) => {
                if let Some(menu_bar) = &mut self.menu_bar {
                    menu_bar.show(&reading.snapshot.memory);
                }
                // Glances are for the menu bar; most of the snapshot is blank.
                if reading.detail == Detail::Full {
                    self.ui.push(reading.snapshot);
                }
                if std::mem::take(&mut self.trim) {
                    appkit::trim_memory();
                }
            }
            Message::Scan(update) => self.ui.scan_update(update),
            Message::Toggle => self.toggle(event_loop),
            Message::Open => self.open(event_loop),
            Message::Settings => {
                self.open(event_loop);
                self.ui.event(Event::Key(Key::Settings), Instant::now());
            }
        }
    }

    fn handle(&mut self, event: WindowEvent) {
        let Some(pane) = &mut self.pane else {
            return;
        };
        match event {
            WindowEvent::CloseRequested => self.close(),
            WindowEvent::RedrawRequested => self.draw(),
            // Drawing here, not on the next turn of the loop, keeps the picture
            // in step with the window's edge during a live resize.
            WindowEvent::Resized(_) => self.draw(),
            WindowEvent::ThemeChanged(theme) => self.ui.set_appearance(appearance(theme)),
            WindowEvent::Occluded(hidden) => {
                pane.hidden = hidden;
                self.sampler.set_view(if hidden { View::Hidden } else { View::Visible });
                self.draw();
            }
            event => {
                if let Some(event) = self.input.translate(&event, pane.window.scale_factor()) {
                    self.ui.event(event, Instant::now());
                }
            }
        }
        // Not left for later: a window drag has to start during the click.
        self.carry_out();
    }

    fn carry_out(&mut self) {
        for command in self.ui.take_commands() {
            match command {
                Command::Stop { .. } if self.demo => {
                    // The process ids are made up and could belong to anyone.
                    self.ui.notify("This is demo data, so nothing was stopped");
                }
                Command::Stop { pids, how, .. } => {
                    if let Err(reason) = platform::stop(&pids, how) {
                        self.ui.notify(&reason);
                    }
                    self.sampler.hurry();
                }
                Command::LoadIcon { bundle, size } => self.icons.push_back((bundle, size)),
                Command::Reveal(path) => platform::reveal(&path),
                Command::Copy(text) => platform::copy(&text),
                Command::ScanStorage => self.scan_storage(),
                Command::SettingsChanged(settings) => self.apply(settings),
                Command::SetPaused(paused) => self.sampler.set_paused(paused),
                Command::Resize { width, height } => {
                    if let Some(pane) = &self.pane {
                        appkit::resize(&pane.window, width.into(), height.into());
                        self.draw();
                    }
                }
                // Sent only by the mini view, which has no window yet.
                Command::OpenWindow { .. } | Command::Dismiss => {}
                Command::DragWindow => {
                    if let Some(pane) = &self.pane {
                        let _ = pane.window.drag_window();
                        // The system keeps the button release that ends the drag.
                        self.ui.event(Event::Released { right: false }, Instant::now());
                    }
                }
            }
        }
    }

    fn apply(&mut self, settings: Settings) {
        if !self.demo
            && let Err(e) = settings.save()
        {
            eprintln!("headroom: could not save settings: {e}");
        }
        self.sampler.set_interval(interval(&settings));
        if let Some(menu_bar) = &mut self.menu_bar {
            menu_bar.set_with_percent(settings.menu_bar_percent);
        }
        if settings.mode != self.settings.mode
            && let Some(pane) = &self.pane
            && let Some(system) = pane.set_mode(settings.mode)
        {
            self.ui.set_appearance(system);
        }
        self.settings = settings;
    }

    fn scan_storage(&self) {
        let proxy = self.proxy.clone();
        let report = move |update| {
            let _ = proxy.send_event(Message::Scan(update));
        };
        if self.demo {
            demo_scan(report);
        } else {
            storage::scan(report);
        }
    }

    /// Reading an icon can take several milliseconds, so do a few per turn.
    fn load_icons(&mut self) {
        let start = Instant::now();
        while start.elapsed() < ICON_TIME
            && let Some((bundle, size)) = self.icons.pop_front()
        {
            let icon = platform::icon(&bundle, size);
            self.ui.set_icon(&bundle, icon);
        }
    }

    /// Asks for a frame if one is due, and says when to look again.
    fn schedule(&self) -> ControlFlow {
        let now = Instant::now();
        if !self.icons.is_empty() {
            return ControlFlow::WaitUntil(now);
        }
        let Some(pane) = self.pane.as_ref().filter(|p| !p.hidden) else {
            return ControlFlow::Wait;
        };
        let due = if self.ui.needs_redraw() { Some(now) } else { self.ui.wake_at() };
        match due.map(|t| pane.next_frame().map_or(t, |next| t.max(next))) {
            Some(at) if at > now => ControlFlow::WaitUntil(at),
            Some(_) => {
                pane.window.request_redraw();
                ControlFlow::Wait
            }
            None => ControlFlow::Wait,
        }
    }
}

// Callbacks caused by timers and other threads can run many times before AppKit
// drains its own autorelease pool, so each one brings a pool along.
impl ApplicationHandler<Message> for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        autoreleasepool(|_| {
            if let Err(e) = menu::install_app_menu() {
                eprintln!("headroom: no app menu: {e}");
            }
            match MenuBar::new(self.settings.menu_bar_percent) {
                Ok(menu_bar) => self.menu_bar = Some(menu_bar),
                Err(e) => eprintln!("headroom: no menu bar item: {e}"),
            }
            self.open(event_loop);
        });
    }

    fn user_event(&mut self, event_loop: &ActiveEventLoop, message: Message) {
        autoreleasepool(|_| self.receive(event_loop, message));
    }

    fn window_event(&mut self, _: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        // Events can still arrive for a window that has just been closed.
        if self.pane.as_ref().is_some_and(|p| p.window.id() == id) {
            autoreleasepool(|_| self.handle(event));
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        autoreleasepool(|_| {
            self.carry_out();
            self.load_icons();
            event_loop.set_control_flow(self.schedule());
        });
    }
}

/// Stand-in for a real scan, so screenshots do not show anyone's folders.
fn demo_scan(report: impl Fn(ScanUpdate)) {
    const FOLDERS: [(&str, &str, f64); 7] = [
        ("Applications", "/Applications", 48.2),
        ("Downloads", "/Users/you/Downloads", 21.7),
        ("Documents", "/Users/you/Documents", 12.4),
        ("Movies", "/Users/you/Movies", 36.9),
        ("Pictures", "/Users/you/Pictures", 64.3),
        ("Developer", "/Users/you/Library/Developer", 29.5),
        ("Caches", "/Users/you/Library/Caches", 8.8),
    ];
    for (label, path, gb) in FOLDERS {
        report(ScanUpdate::Folder(Folder { label, path: path.into(), size: (gb * headroom::model::GB as f64) as u64 }));
    }
    report(ScanUpdate::Done);
}
