use super::appkit::{self, Anchor, Previous};
use super::input::Input;
use super::menu::{self, MenuBar};
use super::sampler::{Reading, Sampler, View};
use super::window::{Pane, Place, appearance};
use crate::Show;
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
use winit::platform::macos::{ActivationPolicy, EventLoopBuilderExtMacOS};
use winit::window::WindowId;

/// Longest stretch to spend loading icons before letting the event loop turn.
const ICON_TIME: Duration = Duration::from_millis(6);

/// Clicking the menu bar item can take the focus from the mini view, which
/// closes it, before the click itself arrives. This is how far apart the two
/// can be and still be one click.
const SAME_CLICK: Duration = Duration::from_millis(250);

/// News from other threads and from AppKit callbacks.
enum Message {
    Reading(Reading),
    Scan(Which, ScanUpdate),
    /// The mouse went down on the menu bar item.
    ItemPressed,
    /// And came up again.
    ItemClicked(Option<Anchor>),
    /// Show the full window, whatever state it is in, and press this key in it.
    Open(Option<Key>),
}

/// The two places a UI can be.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Which {
    Window,
    Mini,
}

/// Runs until the user quits, starting with whatever `show` says. `demo` asks for made-up data with these settings,
/// leaving the saved ones alone.
pub fn run(demo: Option<Settings>, show: Show) -> Result<(), Box<dyn Error>> {
    let (demo, settings) = match demo {
        Some(settings) => (true, settings),
        None => (false, Settings::load()),
    };
    let mut builder = EventLoop::with_user_event();
    builder.with_default_menu(false);
    if show != Show::Window {
        builder.with_activation_policy(ActivationPolicy::Accessory).with_activate_ignoring_other_apps(false);
    }
    let event_loop = builder.build()?;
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
        show,
        proxy,
        sampler,
        main: Face::new(Ui::new(settings.clone(), Appearance::Light)),
        mini: None,
        settings,
        place: None,
        paused: false,
        menu_bar: None,
        mini_closed: None,
        press_closes: false,
        icons: VecDeque::new(),
        trim: false,
    };
    if show == Show::Nothing {
        app.update_sampler();
    }
    event_loop.run_app(&mut app)?;
    Ok(())
}

fn forward_clicks(proxy: &EventLoopProxy<Message>) {
    let to = proxy.clone();
    TrayIconEvent::set_event_handler(Some(move |event| {
        if let TrayIconEvent::Click { button: MouseButton::Left, button_state, .. } = event {
            let _ = to.send_event(match button_state {
                MouseButtonState::Down => Message::ItemPressed,
                MouseButtonState::Up => Message::ItemClicked(appkit::clicked_anchor()),
            });
        }
    }));
    let to = proxy.clone();
    MenuEvent::set_event_handler(Some(Arc::new(move |event: MenuEvent| {
        let message = match event.id().as_ref() {
            menu::OPEN => Message::Open(None),
            menu::SETTINGS => Message::Open(Some(Key::Settings)),
            _ => return,
        };
        let _ = to.send_event(message);
    })));
    let to = proxy.clone();
    appkit::on_reopen(move || {
        let _ = to.send_event(Message::Open(None));
    });
}

fn interval(settings: &Settings) -> Duration {
    Duration::from_millis(settings.interval_ms.into())
}

/// A UI, and the window it is showing in if it has one.
struct Face {
    ui: Ui,
    input: Input,
    pane: Option<Pane>,
}

impl Face {
    fn new(ui: Ui) -> Face {
        Face { ui, input: Input::default(), pane: None }
    }

    fn draw(&mut self) {
        if let Some(pane) = self.pane.as_mut().filter(|p| !p.hidden)
            && let Err(e) = pane.draw(&mut self.ui)
        {
            eprintln!("headroom: could not draw: {e}");
        }
    }

    /// Asks for a frame if one is due. Otherwise says when one will be.
    fn schedule(&self, now: Instant) -> Option<Instant> {
        let pane = self.pane.as_ref().filter(|p| !p.hidden)?;
        let due = if self.ui.needs_redraw() { now } else { self.ui.wake_at()? };
        let due = pane.next_frame().map_or(due, |next| due.max(next));
        if due > now {
            return Some(due);
        }
        pane.window.request_redraw();
        None
    }
}

/// The small view under the menu bar item. Exists only while it is open.
struct Mini {
    face: Face,
    /// Who had the focus before, if it was another app.
    previous: Option<Previous>,
    /// winit reports a loss of focus for every new window; only believe one
    /// that follows a gain.
    had_focus: bool,
    /// Opened from the command line, and not to be closed by a stray click.
    stays: bool,
    /// Set to close it once AppKit has finished with the event that said so.
    leaving: Option<Leave>,
}

#[derive(Clone, Copy, PartialEq)]
enum Leave {
    /// The user is done with it: the focus goes back to where it was.
    Dismissed,
    /// The focus has already gone somewhere else.
    LostFocus,
}

struct App {
    demo: bool,
    show: Show,
    settings: Settings,
    proxy: EventLoopProxy<Message>,
    sampler: Sampler,
    /// The full window's UI, which outlives the window.
    main: Face,
    mini: Option<Mini>,
    /// Where the full window was when it closed.
    place: Option<Place>,
    /// The full window has been paused. The mini view never is.
    paused: bool,
    menu_bar: Option<MenuBar>,
    mini_closed: Option<Instant>,
    /// The mouse button went down on the menu bar item to close the mini view,
    /// so letting go must not open it again.
    press_closes: bool,
    /// Icons the UIs are waiting for, as bundle path and size.
    icons: VecDeque<(Arc<str>, u32)>,
    /// A window has just gone: return its memory at the next quiet moment.
    trim: bool,
}

impl App {
    fn face(&mut self, which: Which) -> Option<&mut Face> {
        match which {
            Which::Window => Some(&mut self.main),
            Which::Mini => self.mini.as_mut().map(|m| &mut m.face),
        }
    }

    fn faces(&mut self) -> impl Iterator<Item = &mut Face> {
        std::iter::once(&mut self.main).chain(self.mini.as_mut().map(|m| &mut m.face))
    }

    fn open_window(&mut self, event_loop: &ActiveEventLoop) {
        self.close_mini(Leave::LostFocus);
        appkit::come_forward();
        if self.main.pane.is_none() {
            self.follow_system(event_loop);
            let size = self.main.ui.start_size();
            match Pane::open(event_loop, self.place, size, self.settings.mode) {
                Ok(pane) => {
                    self.main.pane = Some(pane);
                    self.main.draw();
                    self.update_sampler();
                }
                Err(e) => eprintln!("headroom: could not open the window: {e}"),
            }
        }
        if let Some(pane) = &self.main.pane {
            pane.window.set_minimized(false);
            pane.window.focus_window();
        }
    }

    fn close_window(&mut self) {
        let Some(pane) = self.main.pane.take() else {
            return;
        };
        self.place = pane.place();
        drop(pane);
        self.main.input = Input::default();
        self.trim = true;
        self.update_sampler();
        appkit::step_back();
    }

    fn open_mini(&mut self, event_loop: &ActiveEventLoop, anchor: Anchor, stays: bool) {
        let previous = Previous::now();
        self.follow_system(event_loop);
        let mut face = Face::new(self.main.ui.mini());
        match Pane::open_mini(event_loop, anchor, self.settings.mode) {
            Ok(pane) => face.pane = Some(pane),
            Err(e) => {
                eprintln!("headroom: could not open the mini view: {e}");
                return;
            }
        }
        face.draw();
        if let Some(pane) = &face.pane {
            appkit::pop_up(&pane.window, self.main.pane.is_none());
        }
        self.mini = Some(Mini { face, previous, had_focus: false, stays, leaving: None });
        if let Some(menu_bar) = &self.menu_bar {
            menu_bar.highlight(true);
        }
        self.update_sampler();
        self.sampler.read_now();
    }

    fn close_mini(&mut self, why: Leave) {
        let Some(mini) = self.mini.take() else {
            return;
        };
        let alone = self.main.pane.is_none();
        if why == Leave::Dismissed
            && !alone
            && let Some(previous) = &mini.previous
        {
            // Before the window goes, or macOS would pick our other one instead.
            previous.return_focus();
        }
        drop(mini);
        if why == Leave::Dismissed && alone {
            appkit::hide();
        }
        if let Some(menu_bar) = &self.menu_bar {
            menu_bar.highlight(false);
        }
        self.mini_closed = Some(Instant::now());
        self.trim = true;
        self.update_sampler();
    }

    /// The system may have changed between light and dark while there was no
    /// window to tell us.
    fn follow_system(&mut self, event_loop: &ActiveEventLoop) {
        if let Some(theme) = event_loop.system_theme() {
            self.main.ui.set_appearance(appearance(theme));
        }
    }

    fn update_sampler(&self) {
        let view = match (&self.mini, &self.main.pane) {
            (Some(_), _) => View::Visible,
            (None, Some(pane)) if pane.hidden => View::Hidden,
            (None, Some(_)) => View::Visible,
            (None, None) => View::Closed,
        };
        self.sampler.set_view(view);
        self.sampler.set_paused(self.paused && self.mini.is_none());
    }

    fn receive(&mut self, event_loop: &ActiveEventLoop, message: Message) {
        match message {
            Message::Reading(reading) => self.take_reading(event_loop, reading),
            Message::Scan(which, update) => {
                if let Some(face) = self.face(which) {
                    face.ui.scan_update(update);
                }
            }
            Message::ItemPressed => {
                self.press_closes = self.mini.is_some() || self.mini_closed.is_some_and(|at| at.elapsed() < SAME_CLICK);
            }
            Message::ItemClicked(anchor) => {
                let anchor = anchor.or_else(|| self.menu_bar.as_ref()?.anchor());
                if std::mem::take(&mut self.press_closes) {
                    self.close_mini(Leave::Dismissed);
                } else if let Some(anchor) = anchor {
                    self.open_mini(event_loop, anchor, false);
                }
            }
            Message::Open(key) => {
                self.open_window(event_loop);
                if let Some(key) = key {
                    self.main.ui.event(Event::Key(key), Instant::now());
                }
            }
        }
    }

    fn take_reading(&mut self, event_loop: &ActiveEventLoop, reading: Reading) {
        if let Some(menu_bar) = &mut self.menu_bar {
            menu_bar.show(&reading.snapshot.memory);
        }
        // Glances are for the menu bar; most of the snapshot is blank.
        if reading.detail == Detail::Full {
            if let Some(mini) = &mut self.mini {
                mini.face.ui.push(reading.snapshot.clone());
            }
            if !self.paused {
                self.main.ui.push(reading.snapshot);
            }
        }
        if std::mem::take(&mut self.trim) {
            appkit::trim_memory();
        }
        // The menu bar takes a moment to give a new item its place.
        if self.show == Show::Mini
            && let Some(anchor) = self.menu_bar.as_ref().and_then(MenuBar::anchor)
        {
            self.show = Show::Nothing;
            self.open_mini(event_loop, anchor, true);
        }
    }

    fn handle(&mut self, which: Which, event: WindowEvent) {
        if let (Which::Mini, Some(mini)) = (which, &mut self.mini) {
            match event {
                WindowEvent::Focused(true) => mini.had_focus = true,
                WindowEvent::Focused(false) if mini.had_focus && !mini.stays => {
                    mini.leaving = Some(Leave::LostFocus);
                }
                _ => {}
            }
        }
        let Some(face) = self.face(which) else {
            return;
        };
        let Some(pane) = &mut face.pane else {
            return;
        };
        match event {
            WindowEvent::CloseRequested => match which {
                Which::Window => self.close_window(),
                Which::Mini => self.dismiss_mini(),
            },
            WindowEvent::RedrawRequested => face.draw(),
            // Drawing here, not on the next turn of the loop, keeps the picture
            // in step with the window's edge during a live resize.
            WindowEvent::Resized(_) => face.draw(),
            WindowEvent::ThemeChanged(theme) => {
                self.faces().for_each(|f| f.ui.set_appearance(appearance(theme)));
            }
            WindowEvent::Occluded(hidden) => {
                pane.hidden = hidden;
                face.draw();
                self.update_sampler();
            }
            event => {
                if let Some(event) = face.input.translate(&event, pane.window.scale_factor()) {
                    face.ui.event(event, Instant::now());
                }
            }
        }
        // Not left for later: a window drag has to start during the click.
        self.carry_out(which);
    }

    fn dismiss_mini(&mut self) {
        if let Some(mini) = &mut self.mini {
            mini.leaving = Some(Leave::Dismissed);
        }
    }

    fn carry_out(&mut self, which: Which) {
        let commands = self.face(which).map(|f| f.ui.take_commands()).unwrap_or_default();
        for command in commands {
            match command {
                Command::Stop { .. } if self.demo => {
                    // The process ids are made up and could belong to anyone.
                    self.notify(which, "This is demo data, so nothing was stopped");
                }
                Command::Stop { pids, how, .. } => {
                    if let Err(reason) = platform::stop(&pids, how) {
                        self.notify(which, &reason);
                    }
                    self.sampler.hurry();
                }
                Command::LoadIcon { bundle, size } => self.icons.push_back((bundle, size)),
                Command::Reveal(path) => platform::reveal(&path),
                Command::Copy(text) => platform::copy(&text),
                Command::ScanStorage => self.scan_storage(which),
                Command::SettingsChanged(settings) => self.apply(settings),
                Command::SetPaused(paused) => {
                    self.paused = paused;
                    self.update_sampler();
                }
                Command::OpenWindow { then } => {
                    // By message, because it closes the window this may have come from.
                    let _ = self.proxy.send_event(Message::Open(then));
                }
                Command::CheckForUpdate | Command::InstallUpdate => {}
                Command::Dismiss => self.dismiss_mini(),
                // The mini view keeps its size and its place.
                Command::Resize { .. } | Command::DragWindow if which == Which::Mini => {}
                Command::Resize { width, height } => {
                    if let Some(pane) = &self.main.pane {
                        appkit::resize(&pane.window, width.into(), height.into());
                        self.main.draw();
                    }
                }
                Command::DragWindow => {
                    if let Some(pane) = &self.main.pane {
                        let _ = pane.window.drag_window();
                        // The system keeps the button release that ends the drag.
                        self.main.ui.event(Event::Released { right: false }, Instant::now());
                    }
                }
            }
        }
    }

    fn notify(&mut self, which: Which, message: &str) {
        if let Some(face) = self.face(which) {
            face.ui.notify(message);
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
        if settings.mode != self.settings.mode {
            for face in self.faces() {
                if let Some(system) = face.pane.as_ref().and_then(|p| p.set_mode(settings.mode)) {
                    face.ui.set_appearance(system);
                }
            }
        }
        self.settings = settings;
    }

    fn scan_storage(&self, which: Which) {
        let proxy = self.proxy.clone();
        let report = move |update| {
            let _ = proxy.send_event(Message::Scan(which, update));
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
            if let Some(mini) = &mut self.mini {
                mini.face.ui.set_icon(&bundle, icon.clone());
            }
            self.main.ui.set_icon(&bundle, icon);
        }
    }

    fn schedule(&mut self) -> ControlFlow {
        let now = Instant::now();
        let icons = (!self.icons.is_empty()).then_some(now);
        let frame = self.faces().filter_map(|f| f.schedule(now)).min();
        icons.or(frame).map_or(ControlFlow::Wait, ControlFlow::WaitUntil)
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
            if self.show == Show::Window {
                self.open_window(event_loop);
            }
        });
    }

    fn user_event(&mut self, event_loop: &ActiveEventLoop, message: Message) {
        autoreleasepool(|_| self.receive(event_loop, message));
    }

    fn window_event(&mut self, _: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        let shows = |face: &Face| face.pane.as_ref().is_some_and(|p| p.window.id() == id);
        let which = if shows(&self.main) {
            Which::Window
        } else if self.mini.as_ref().is_some_and(|m| shows(&m.face)) {
            Which::Mini
        } else {
            // Events can still arrive for a window that has just been closed.
            return;
        };
        autoreleasepool(|_| self.handle(which, event));
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        autoreleasepool(|_| {
            self.carry_out(Which::Window);
            self.carry_out(Which::Mini);
            if let Some(why) = self.mini.as_ref().and_then(|m| m.leaving) {
                self.close_mini(why);
            }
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
