//! Everything on screen.
//!
//! The UI is a plain state machine: feed it [`Event`]s and snapshots, call
//! [`Ui::render`] when it says it needs a redraw, and carry out the
//! [`Command`]s it hands back. It never touches the OS, so the same code
//! renders the app window and the preview images.
//!
//! Drawing a frame also records where the clickable areas are ([`paint::Hit`]);
//! the next event is matched against the last frame drawn.

pub(crate) mod chart;
mod dial;
pub mod format;
pub(crate) mod history;
mod map;
mod mini;
mod pages;
pub(crate) mod paint;
mod panel;
mod signal;
#[cfg(test)]
mod tests;
pub(crate) mod text;
pub(crate) mod theme;
mod widgets;

use crate::model::{AppGroup, Health, Snapshot, group_apps};
use crate::platform::{Icon, Stop};
use crate::settings::{INTERVALS, Look, Mode, Settings};
use crate::storage::{Folder, ScanUpdate};
use crate::update::Status;
use history::{History, KEEP};
use paint::{Canvas, Hit, Rect};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};
use text::Fonts;
use theme::Theme;
use tiny_skia::Pixmap;

/// Positions are logical points from the top left of the window.
#[derive(Clone, Debug)]
pub enum Event {
    PointerMoved {
        x: f32,
        y: f32,
    },
    PointerLeft,
    Pressed {
        right: bool,
    },
    Released {
        right: bool,
    },
    /// Points; positive `dy` moves the content down (towards the top).
    Scrolled {
        dy: f32,
    },
    Key(Key),
    /// Typed text, already composed.
    Text(String),
    FocusChanged(bool),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Up,
    Down,
    Tab,
    BackTab,
    Enter,
    Escape,
    Backspace,
    /// Cmd-comma
    Settings,
    /// Cmd-F
    Find,
    /// Cmd-1 ..= Cmd-9
    Digit(u8),
}

/// Something the UI wants the shell to do.
#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    Stop {
        pids: Vec<i32>,
        name: Arc<str>,
        how: Stop,
    },
    /// Fetch this bundle's icon and hand it back through [`Ui::set_icon`].
    LoadIcon {
        bundle: Arc<str>,
        size: u32,
    },
    Reveal(PathBuf),
    Copy(String),
    ScanStorage,
    /// Save these, and apply the ones the shell owns: reading interval, menu bar
    /// text, and the window's own light or dark appearance.
    SettingsChanged(Settings),
    SetPaused(bool),
    /// Resize the window's content area, in points.
    Resize {
        width: f32,
        height: f32,
    },
    /// From the mini view: open the full window, close the mini view, and pass
    /// `then` to the full window's UI as a key press.
    OpenWindow {
        then: Option<Key>,
    },
    /// From the mini view: close it.
    Dismiss,
    /// Ask for the latest version now, and report through [`Ui::update_status`].
    CheckForUpdate,
    /// The person agreed: install the version last reported as available, then restart.
    InstallUpdate,
    /// Move the window with the pointer (the user grabbed the title area).
    DragWindow,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Appearance {
    Light,
    Dark,
}

/// Room left at the top left for the traffic lights, in points.
pub const TITLE_BAR: f32 = 38.0;
/// Height at which the traffic lights sit, so our own controls can line up.
const TITLE_MID: f32 = 16.0;
/// Smallest content size, in points.
pub const MIN_SIZE: (f32, f32) = (360.0, 520.0);
/// First-launch content size of the simple view, in points.
pub const START_SIZE: (f32, f32) = (380.0, 640.0);
/// Content size of the mini view under the menu bar, in points.
pub const MINI_SIZE: (f32, f32) = (320.0, 432.0);
const ADVANCED_WIDTH: f32 = 800.0;

/// How long "Force quit" must be held.
const HOLD: Duration = Duration::from_millis(800);
/// After this long, an app that ignored Quit can be forced.
const STUBBORN: Duration = Duration::from_secs(5);
/// After this long we assume the person cancelled the quit.
const FORGET: Duration = Duration::from_secs(30);
/// When a row leaves, the next one slides under the pointer. Quit clicks this
/// soon afterwards were meant for the row that left.
const SETTLE: Duration = Duration::from_millis(900);
const TOAST: Duration = Duration::from_secs(4);
const FRAME: Duration = Duration::from_millis(16);

/// A page of the advanced view.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Page {
    Memory,
    Processor,
    Processes,
    Storage,
    Network,
    Graphics,
    Battery,
}

/// What a row or tile stands for.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) enum RowKey {
    App(Arc<str>),
    Pid(i32),
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Row {
    pub key: RowKey,
    pub name: Arc<str>,
    pub bundle: Option<Arc<str>>,
    pub pids: Vec<i32>,
    pub stoppable: Vec<i32>,
    pub cpu: f32,
    pub mem: u64,
    pub power: f32,
    pub can_quit: bool,
}

impl Row {
    fn of_app(g: &AppGroup) -> Row {
        Row {
            key: RowKey::App(g.bundle.clone().unwrap_or_else(|| g.name.clone())),
            name: g.name.clone(),
            bundle: g.bundle.clone(),
            pids: g.pids.clone(),
            stoppable: g.stoppable.clone(),
            cpu: g.cpu,
            mem: g.mem,
            power: g.power_mw,
            can_quit: g.can_quit,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Sort {
    Name,
    Cpu,
    Mem,
    Power,
}

/// Lists that scroll and keep their own order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum ListId {
    Simple,
    Overview,
    Page(Page),
}

/// What a click on something means.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Action {
    /// Swallows clicks so they don't reach what is underneath.
    Block,
    /// Nothing to click, but redraw as the pointer moves across.
    Track,
    Do(Do),
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Do {
    Advanced(bool),
    Open(Page),
    Back,
    SortBy(Sort),
    Grouped(bool),
    Menu(Row),
    Quit(Row),
    Force(Row),
    CloseMenu,
    Reveal(PathBuf),
    Copy(String),
    Search,
    ClearSearch,
    Long(bool),
    NextInterval,
    Pause,
    Scan,
    Settings(bool),
    OpenWindow,
    SetLook(Look),
    SetMode(Mode),
    SetInterval(u32),
    MenuBarPercent(bool),
    AutoUpdate(bool),
    CheckUpdate,
    InstallUpdate,
}

pub(crate) struct Menu {
    pub row: Row,
    pub x: f32,
    pub y: f32,
    /// Item under the keyboard, if any.
    pub focus: Option<usize>,
}

struct Hold {
    row: Row,
    since: Instant,
}

struct Stopping {
    key: RowKey,
    pids: Vec<i32>,
    since: Instant,
}

/// How a Quit button should present itself.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum QuitState {
    Ready,
    Asked,
    Stubborn,
}

#[derive(Default)]
pub(crate) struct Scan {
    pub running: bool,
    pub done: bool,
    pub folders: Vec<Folder>,
}

/// Everything the drawing code reads.
pub(crate) struct State {
    pub settings: Settings,
    pub system: Appearance,
    pub snap: Snapshot,
    pub apps: Vec<AppGroup>,
    pub history: History,
    /// This is the small view under the menu bar, not the window.
    pub mini: bool,
    pub advanced: bool,
    pub page: Page,
    /// In looks with an overview, whether a page is open on top of it.
    pub page_open: bool,
    pub sort: Sort,
    pub grouped: bool,
    pub search: String,
    pub searching: bool,
    pub long: bool,
    pub paused: bool,
    pub in_settings: bool,
    pub menu: Option<Menu>,
    pub selected: Option<RowKey>,
    pub scan: Scan,
    pub update: Option<Status>,
    pub toast: Option<(String, Instant)>,
    /// Explanation to show beside whatever the pointer is on.
    pub tip: Option<(Rect, String)>,
    pub now: Instant,
    icons: HashMap<Arc<str>, Option<Pixmap>>,
    order: HashMap<ListId, Vec<RowKey>>,
    scroll: HashMap<ListId, f32>,
    /// Scrollable areas in the last frame, with how far each can go.
    scrollers: Vec<(Rect, ListId, f32)>,
    /// Rows shown in the last frame, for the arrow keys.
    rows: Vec<(Row, Rect, ListId)>,
    hold: Option<Hold>,
    stopping: Vec<Stopping>,
    /// When something we stopped was last seen to be gone.
    departed: Option<Instant>,
    commands: Vec<Command>,
    simple_size: (f32, f32),
    advanced_size: (f32, f32),
}

pub struct Ui {
    s: State,
    fonts: Fonts,
    hits: Vec<Hit>,
    pointer: Option<(f32, f32)>,
    /// Index into `hits` of what is under the pointer.
    hot: Option<usize>,
    pressed: Option<Action>,
    dirty: bool,
}

impl Ui {
    /// `system` is the system's current appearance; settings may override it.
    pub fn new(settings: Settings, system: Appearance) -> Ui {
        let s = State {
            mini: false,
            advanced: settings.advanced,
            settings,
            system,
            snap: Snapshot::default(),
            apps: Vec::new(),
            history: History::default(),
            page: Page::Memory,
            page_open: false,
            sort: Sort::Mem,
            grouped: true,
            search: String::new(),
            searching: false,
            long: false,
            paused: false,
            in_settings: false,
            menu: None,
            selected: None,
            scan: Scan::default(),
            update: None,
            toast: None,
            tip: None,
            now: Instant::now(),
            icons: HashMap::new(),
            order: HashMap::new(),
            scroll: HashMap::new(),
            scrollers: Vec::new(),
            rows: Vec::new(),
            hold: None,
            stopping: Vec::new(),
            departed: None,
            commands: Vec::new(),
            simple_size: START_SIZE,
            advanced_size: (ADVANCED_WIDTH, START_SIZE.1),
        };
        Ui { s, fonts: Fonts::new(), hits: Vec::new(), pointer: None, hot: None, pressed: None, dirty: true }
    }

    /// A small companion for the menu bar, starting from what this UI already knows.
    /// It is a separate [`Ui`]: push it snapshots, send it events, and drop it when
    /// it closes.
    pub fn mini(&self) -> Ui {
        let mut ui = Ui::new(self.s.settings.clone(), self.s.system);
        ui.s.mini = true;
        ui.s.advanced = false;
        ui.s.paused = self.s.paused;
        ui.s.snap = self.s.snap.clone();
        ui.s.update = self.s.update.clone();
        ui.s.apps = self.s.apps.clone();
        // Icons still on their way to the window are asked for again.
        ui.s.icons =
            self.s.icons.iter().filter(|(_, px)| px.is_some()).map(|(k, px)| (k.clone(), px.clone())).collect();
        ui
    }

    /// Content size to open at, in points.
    pub fn start_size(&self) -> (f32, f32) {
        if self.s.mini {
            return MINI_SIZE;
        }
        if self.s.advanced { self.s.advanced_size } else { self.s.simple_size }
    }

    /// The system switched between light and dark.
    pub fn set_appearance(&mut self, system: Appearance) {
        self.dirty |= self.s.system != system;
        self.s.system = system;
    }

    pub fn push(&mut self, snapshot: Snapshot) {
        let s = &mut self.s;
        s.history.push(&snapshot);
        // Glances carry no process list; keep showing the last full one.
        if !snapshot.processes.is_empty() {
            s.apps = group_apps(&snapshot.processes);
            let alive = |pid: &i32| snapshot.processes.iter().any(|p| p.pid == *pid);
            let before = s.stopping.len();
            s.stopping.retain(|x| x.pids.iter().any(alive));
            if s.stopping.len() < before {
                s.departed = Some(Instant::now());
            }
            if s.menu.as_ref().is_some_and(|m| !m.row.pids.iter().any(alive)) {
                s.menu = None;
                s.hold = None;
            }
        }
        s.snap = snapshot;
        self.dirty = true;
    }

    pub fn set_icon(&mut self, bundle: &str, icon: Option<Icon>) {
        let px = icon.and_then(|i| paint::to_pixmap(i.size, &i.rgba));
        self.s.icons.insert(bundle.into(), px);
        self.dirty = true;
    }

    pub fn scan_update(&mut self, update: ScanUpdate) {
        let scan = &mut self.s.scan;
        match update {
            ScanUpdate::Folder(f) => {
                scan.folders.push(f);
                scan.folders.sort_by_key(|f| std::cmp::Reverse(f.size));
            }
            ScanUpdate::Done => {
                scan.running = false;
                scan.done = true;
            }
        }
        self.dirty = true;
    }

    /// News about a newer version.
    pub fn update_status(&mut self, status: Status) {
        self.dirty |= self.s.update != Some(status.clone());
        self.s.update = Some(status);
    }

    /// Background and text colour of the top edge of the picture, as RGB, so that
    /// a title bar drawn by the system can match it.
    pub fn title_colors(&self) -> ([u8; 3], [u8; 3]) {
        let t = Theme::new(self.s.settings.look, self.s.appearance());
        let field = self.s.settings.look == Look::Signal && !self.s.advanced && !self.s.in_settings;
        let (ground, ink) = if field && self.s.snap.memory.total > 0 {
            let f = theme::Field::of(Health::of(&self.s.snap.memory));
            (f.ground, f.ink)
        } else {
            (t.ground, t.ink)
        };
        ([ground.0, ground.1, ground.2], [ink.0, ink.1, ink.2])
    }

    /// Show a short message, e.g. why a process could not be stopped.
    pub fn notify(&mut self, message: &str) {
        self.s.toast = Some((message.to_string(), self.s.now.max(Instant::now())));
        self.dirty = true;
    }

    /// Commands queued since the last call.
    pub fn take_commands(&mut self) -> Vec<Command> {
        std::mem::take(&mut self.s.commands)
    }

    /// True when the picture is out of date.
    pub fn needs_redraw(&self) -> bool {
        self.dirty || self.wake_at().is_some_and(|t| t <= Instant::now())
    }

    /// When the UI wants to be redrawn even if nothing else happens
    /// (press-and-hold, messages timing out). `None` means it can sleep.
    pub fn wake_at(&self) -> Option<Instant> {
        let hold = self.s.hold.as_ref().map(|_| self.s.now + FRAME);
        let toast = self.s.toast.as_ref().map(|t| t.1 + TOAST);
        [hold, toast].into_iter().flatten().min()
    }

    pub fn event(&mut self, event: Event, now: Instant) {
        self.s.now = now;
        match event {
            Event::PointerMoved { x, y } => {
                self.pointer = Some((x, y));
                self.retarget();
            }
            Event::PointerLeft => {
                self.pointer = None;
                self.s.hold = None;
                self.pressed = None;
                self.retarget();
            }
            Event::Pressed { right } => self.press(right),
            Event::Released { right } => {
                self.s.hold = None;
                self.dirty = true;
                let was = self.pressed.take();
                if !right && was.is_some() && was == self.target() {
                    self.act(was);
                }
            }
            Event::Scrolled { dy } => self.scroll(dy),
            Event::Key(k) => self.key(k),
            Event::Text(t) => {
                if self.s.searching {
                    self.s.search.extend(t.chars().filter(|c| !c.is_control()));
                    self.search_changed();
                }
            }
            Event::FocusChanged(on) => {
                if !on {
                    self.s.menu = None;
                    self.s.hold = None;
                }
                self.dirty = true;
            }
        }
    }

    fn target(&self) -> Option<Action> {
        self.hot.and_then(|i| self.hits.get(i)).map(|h| h.action.clone())
    }

    fn retarget(&mut self) {
        let hot = self.pointer.and_then(|(x, y)| self.hits.iter().rposition(|h| h.rect.contains(x, y)));
        let tracking = hot.is_some_and(|i| self.hits[i].action == Action::Track);
        self.dirty |= hot != self.hot || tracking;
        self.hot = hot;
    }

    fn press(&mut self, right: bool) {
        self.dirty = true;
        let target = self.target();
        if right {
            // Secondary click on a row, wherever on it, opens its menu.
            let under = self.pointer.and_then(|(x, y)| {
                self.hits.iter().rev().filter(|h| h.rect.contains(x, y)).find_map(|h| match &h.action {
                    Action::Do(Do::Menu(r)) => Some(r.clone()),
                    _ => None,
                })
            });
            match under {
                Some(r) if self.s.menu.is_none() => self.run(Do::Menu(r)),
                _ => self.s.menu = None,
            }
            return;
        }
        match &target {
            None => {
                self.s.searching = false;
                if !self.s.mini && self.pointer.is_some_and(|(_, y)| y < TITLE_BAR) {
                    self.s.commands.push(Command::DragWindow);
                }
            }
            Some(Action::Do(Do::Force(row))) => {
                self.s.hold = Some(Hold { row: row.clone(), since: self.s.now });
            }
            _ => {}
        }
        self.pressed = target;
    }

    fn scroll(&mut self, dy: f32) {
        if self.s.menu.is_some() {
            return;
        }
        let Some((x, y)) = self.pointer else { return };
        if let Some(&(_, id, max)) = self.s.scrollers.iter().rev().find(|(r, _, _)| r.contains(x, y)) {
            let at = self.s.scroll.entry(id).or_default();
            let next = (*at - dy).clamp(0.0, max);
            self.dirty |= next != *at;
            *at = next;
        }
    }

    fn search_changed(&mut self) {
        let id = ListId::Page(Page::Processes);
        self.s.order.remove(&id);
        self.s.scroll.remove(&id);
        self.s.selected = None;
        self.dirty = true;
    }

    fn key(&mut self, k: Key) {
        self.dirty = true;
        let s = &mut self.s;
        match k {
            Key::Settings => self.run(Do::Settings(true)),
            // The mini view has no pages of its own.
            Key::Find | Key::Digit(_) if s.mini => s.commands.push(Command::OpenWindow { then: Some(k) }),
            Key::Escape => {
                if s.menu.take().is_some() {
                    s.hold = None;
                } else if s.mini {
                    s.commands.push(Command::Dismiss);
                } else if s.in_settings {
                    s.in_settings = false;
                } else if s.searching || !s.search.is_empty() {
                    s.searching = false;
                    s.search.clear();
                    self.search_changed();
                } else {
                    s.page_open = false;
                    s.selected = None;
                }
            }
            Key::Find => {
                self.run(Do::Advanced(true));
                self.run(Do::Open(Page::Processes));
                self.s.searching = true;
            }
            Key::Digit(n) => {
                if let Some(&p) = self.s.pages().get((n as usize).wrapping_sub(1)) {
                    self.run(Do::Advanced(true));
                    self.run(Do::Open(p));
                }
            }
            Key::Backspace => {
                if s.searching && s.search.pop().is_some() {
                    self.search_changed();
                }
            }
            Key::Up | Key::BackTab => self.step(-1),
            Key::Down | Key::Tab => self.step(1),
            Key::Enter => {
                if let Some(m) = &s.menu {
                    let picked = m.focus.and_then(|i| widgets::menu_items(s, &m.row).into_iter().nth(i));
                    match picked.map(|i| i.action) {
                        // Holding is a pointer gesture; from the keyboard it takes two deliberate steps already.
                        Some(Do::Force(row)) => self.force(row),
                        Some(a) => self.run(a),
                        None => {}
                    }
                } else if let Some((row, r, _)) = s.rows.iter().find(|(r, _, _)| Some(&r.key) == s.selected.as_ref()) {
                    s.menu = Some(Menu { row: row.clone(), x: r.x + 40.0, y: r.bottom(), focus: Some(0) });
                }
            }
        }
    }

    /// Move the keyboard selection through the menu or the list on screen.
    fn step(&mut self, by: isize) {
        let s = &mut self.s;
        if s.in_settings {
            return;
        }
        if let Some(m) = &s.menu {
            let n = widgets::menu_items(s, &m.row).len() as isize;
            let next = m.focus.map_or(if by > 0 { 0 } else { n - 1 }, |i| (i as isize + by).rem_euclid(n.max(1)));
            if let Some(m) = &mut s.menu {
                m.focus = (n > 0).then_some(next as usize);
            }
            return;
        }
        let at = s.rows.iter().position(|(r, _, _)| Some(&r.key) == s.selected.as_ref());
        let next = match at {
            Some(i) => (i as isize + by).clamp(0, s.rows.len() as isize - 1),
            None => 0,
        };
        let Some((row, r, id)) = s.rows.get(next as usize) else { return };
        s.selected = Some(row.key.clone());
        // Keep the selection on screen.
        if let Some((view, _, max)) = s.scrollers.iter().find(|(_, i, _)| i == id) {
            let at = s.scroll.entry(*id).or_default();
            if r.y < view.y {
                *at = (*at - (view.y - r.y)).max(0.0);
            } else if r.bottom() > view.bottom() - 12.0 {
                *at = (*at + r.bottom() - view.bottom() + 12.0).min(*max);
            }
        }
    }

    fn act(&mut self, a: Option<Action>) {
        if let Some(Action::Do(d)) = a {
            self.run(d);
        }
    }

    fn run(&mut self, d: Do) {
        self.dirty = true;
        let s = &mut self.s;
        if !matches!(d, Do::Search | Do::ClearSearch | Do::SortBy(_) | Do::Grouped(_) | Do::Menu(_)) {
            s.searching = false;
        }
        match d {
            Do::Advanced(on) => {
                s.in_settings = false;
                if s.advanced != on {
                    s.advanced = on;
                    s.selected = None;
                    s.settings.advanced = on;
                    let (width, height) = if on { s.advanced_size } else { s.simple_size };
                    s.commands.push(Command::Resize { width, height });
                    s.changed();
                }
            }
            Do::OpenWindow => s.commands.push(Command::OpenWindow { then: None }),
            Do::Settings(_) if s.mini => s.commands.push(Command::OpenWindow { then: Some(Key::Settings) }),
            Do::Open(p) if s.mini => {
                let n = s.pages().iter().position(|&x| x == p).map_or(1, |i| i as u8 + 1);
                s.commands.push(Command::OpenWindow { then: Some(Key::Digit(n)) });
            }
            Do::Open(p) => {
                if !s.advanced {
                    self.run(Do::Advanced(true));
                }
                let s = &mut self.s;
                s.page = p;
                s.page_open = true;
                s.selected = None;
                s.sort = match p {
                    Page::Processor => Sort::Cpu,
                    Page::Battery => Sort::Power,
                    _ => Sort::Mem,
                };
                s.order.clear();
            }
            Do::Back => {
                s.page_open = false;
                s.sort = Sort::Mem;
                s.order.clear();
            }
            Do::SortBy(by) => {
                s.sort = by;
                s.order.clear();
                s.scroll.clear();
            }
            Do::Grouped(on) => {
                s.grouped = on;
                s.order.clear();
                s.scroll.clear();
            }
            Do::Menu(row) => {
                let (x, y) = self.pointer.unwrap_or_default();
                s.selected = Some(row.key.clone());
                s.menu = Some(Menu { row, x, y, focus: None });
            }
            Do::CloseMenu => {
                s.menu = None;
                s.selected = None;
            }
            Do::Quit(_) if s.departed.is_some_and(|t| s.now.saturating_duration_since(t) < SETTLE) => {}
            Do::Quit(row) => {
                s.menu = None;
                s.stopping.retain(|x| x.key != row.key);
                s.stopping.push(Stopping { key: row.key.clone(), pids: row.stoppable.clone(), since: s.now });
                s.commands.push(Command::Stop { pids: row.stoppable, name: row.name, how: Stop::Quit });
            }
            // Completed by holding, not by clicking.
            Do::Force(_) => {}
            Do::Reveal(p) => {
                s.menu = None;
                s.commands.push(Command::Reveal(p));
            }
            Do::Copy(t) => {
                s.menu = None;
                s.toast = Some((format!("Copied {t}"), s.now));
                s.commands.push(Command::Copy(t));
            }
            Do::Search => s.searching = true,
            Do::ClearSearch => {
                s.search.clear();
                self.search_changed();
            }
            Do::Long(on) => s.long = on,
            Do::NextInterval => {
                let at = INTERVALS.iter().position(|&i| i == s.settings.interval_ms).unwrap_or(0);
                s.settings.interval_ms = INTERVALS[(at + 1) % INTERVALS.len()];
                s.changed();
            }
            Do::Pause => {
                s.paused = !s.paused;
                s.commands.push(Command::SetPaused(s.paused));
            }
            Do::Scan => {
                if !s.scan.running {
                    s.scan = Scan { running: true, ..Scan::default() };
                    s.commands.push(Command::ScanStorage);
                }
            }
            Do::Settings(on) => {
                s.menu = None;
                s.in_settings = on;
            }
            Do::SetLook(l) => {
                s.settings.look = l;
                s.page_open = false;
                s.changed();
            }
            Do::SetMode(m) => {
                s.settings.mode = m;
                s.changed();
            }
            Do::SetInterval(ms) => {
                s.settings.interval_ms = ms;
                s.changed();
            }
            Do::AutoUpdate(on) => {
                s.settings.check_updates = on;
                s.changed();
            }
            Do::CheckUpdate => {
                s.update = Some(Status::Checking);
                s.commands.push(Command::CheckForUpdate);
            }
            Do::InstallUpdate => {
                s.update = Some(Status::Installing);
                s.commands.push(Command::InstallUpdate);
            }
            Do::MenuBarPercent(on) => {
                s.settings.menu_bar_percent = on;
                s.changed();
            }
        }
    }

    fn force(&mut self, row: Row) {
        let s = &mut self.s;
        s.menu = None;
        s.stopping.retain(|x| x.key != row.key);
        s.stopping.push(Stopping { key: row.key, pids: row.stoppable.clone(), since: s.now });
        s.commands.push(Command::Stop { pids: row.stoppable, name: row.name, how: Stop::Force });
        self.dirty = true;
    }

    /// Draw into `target`. `scale` is physical pixels per point.
    pub fn render(&mut self, target: &mut tiny_skia::PixmapMut, scale: f32, now: Instant) {
        self.s.now = now;
        if self.s.toast.as_ref().is_some_and(|t| now >= t.1 + TOAST) {
            self.s.toast = None;
        }
        self.s.stopping.retain(|x| now < x.since + FORGET);
        if self.s.hold.as_ref().is_some_and(|h| now >= h.since + HOLD)
            && let Some(h) = self.s.hold.take()
        {
            self.pressed = None;
            self.force(h.row);
        }

        let s = &mut self.s;
        let t = Theme::new(s.settings.look, s.appearance());
        let size = (target.width() as f32 / scale, target.height() as f32 / scale);
        if s.advanced {
            s.advanced_size = size;
        } else if !s.mini {
            s.simple_size = size;
        }
        s.scrollers.clear();
        s.rows.clear();
        s.tip = None;

        // A menu is modal: nothing beneath it reacts to the pointer.
        let beneath = if s.menu.is_some() { None } else { self.pointer };
        let mut c = Canvas::new(target, scale, &mut self.fonts, &mut self.hits, beneath);
        c.fill(paint::rect(0.0, 0.0, size.0, size.1), t.ground);
        if s.in_settings {
            panel::draw(s, &mut c, &t);
        } else if s.snap.memory.total == 0 {
            widgets::waiting(&mut c, &t);
        } else if s.mini {
            mini::draw(s, &mut c, &t);
        } else {
            // Lent out while drawing, so pages can read it and still update the state.
            let h = std::mem::take(&mut s.history);
            match (s.settings.look, s.advanced) {
                (Look::Signal, false) => signal::simple(s, &h, &mut c, &t),
                (Look::Signal, true) => signal::advanced(s, &h, &mut c, &t),
                (Look::Dial, false) => dial::simple(s, &h, &mut c, &t),
                (Look::Dial, true) => dial::advanced(s, &h, &mut c, &t),
                (Look::Map, false) => map::simple(s, &h, &mut c, &t),
                (Look::Map, true) => map::advanced(s, &h, &mut c, &t),
            }
            s.history = h;
        }
        if let Some((near, text)) = s.tip.take() {
            widgets::tooltip(&mut c, &t, near, &text);
        }
        c.set_pointer(self.pointer);
        widgets::menu(s, &mut c, &t);
        widgets::toast(s, &mut c, &t);

        self.dirty = false;
        // The layout may have moved under a still pointer.
        let was = self.hot;
        self.retarget();
        let tracking = self.hot.is_some_and(|i| self.hits[i].action == Action::Track);
        self.dirty = self.hot != was && !tracking && was.is_none();
    }
}

impl State {
    fn changed(&mut self) {
        self.commands.push(Command::SettingsChanged(self.settings.clone()));
    }

    pub fn appearance(&self) -> Appearance {
        match self.settings.mode {
            Mode::System => self.system,
            Mode::Light => Appearance::Light,
            Mode::Dark => Appearance::Dark,
        }
    }

    /// Pages that make sense on this Mac.
    pub fn pages(&self) -> Vec<Page> {
        let mut p = vec![Page::Memory, Page::Processor, Page::Processes, Page::Storage, Page::Network];
        if self.snap.gpu.is_some() {
            p.push(Page::Graphics);
        }
        if self.snap.battery.is_some() {
            p.push(Page::Battery);
        }
        p
    }

    /// The newer version on offer, if there is one.
    pub fn newer(&self) -> Option<&str> {
        match &self.update {
            Some(Status::Available { version }) => Some(version),
            _ => None,
        }
    }

    /// How many readings the graphs show.
    pub fn span(&self) -> usize {
        if self.long { KEEP } else { KEEP / 5 }
    }

    pub fn quit_state(&self, key: &RowKey) -> QuitState {
        match self.stopping.iter().find(|x| x.key == *key) {
            None => QuitState::Ready,
            Some(x) if self.now < x.since + STUBBORN => QuitState::Asked,
            Some(_) => QuitState::Stubborn,
        }
    }

    /// 0..=1 while this row's force quit is being held.
    pub fn held(&self, key: &RowKey) -> f32 {
        match &self.hold {
            Some(h) if h.row.key == *key => {
                (self.now.saturating_duration_since(h.since).as_secs_f32() / HOLD.as_secs_f32()).min(1.0)
            }
            _ => 0.0,
        }
    }
}
