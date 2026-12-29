//! The tray item, for desktops that show StatusNotifierItems: KDE, most smaller
//! desktops, and GNOME with an extension.

use super::super::app::Message;
use super::super::gauge::{gauge, lit_cells};
use super::{Anchor, theme};
use headroom::model::Memory;
use headroom::ui::Key;
use ksni::blocking::{Handle, TrayMethods};
use ksni::menu::{MenuItem, StandardItem};
use ksni::{Category, Icon, ToolTip};
use std::error::Error;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use winit::event_loop::EventLoopProxy;
use winit::window::Theme;

/// Panels pick the size that suits them.
const SIDES: [u32; 2] = [22, 44];

pub struct Tray {
    /// Empty until the desktop has been reached.
    handle: Arc<OnceLock<Handle<Item>>>,
    shown: Arc<AtomicBool>,
    face: Face,
    with_percent: bool,
}

/// What the item looks like.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Face {
    percent: Option<u32>,
    lit: usize,
    dark_ink: bool,
    with_percent: bool,
}

/// What the tray service knows. It lives on a thread of its own.
struct Item {
    proxy: EventLoopProxy<Message>,
    shown: Arc<AtomicBool>,
    face: Face,
}

impl Tray {
    /// Reaching the desktop can take a while, so that happens in the background.
    pub fn new(proxy: &EventLoopProxy<Message>, with_percent: bool) -> Result<Tray, Box<dyn Error>> {
        let (handle, shown) = (Arc::new(OnceLock::new()), Arc::new(AtomicBool::new(false)));
        let face = Face { with_percent, ..Face::default() };
        let item = Item { proxy: proxy.clone(), shown: shown.clone(), face };
        let tray = Tray { handle: handle.clone(), shown, face, with_percent };
        std::thread::Builder::new().name("tray".into()).spawn(move || {
            let shown = item.shown.clone();
            shown.store(true, Ordering::Relaxed);
            // The panel may start later than we do. Until then `tray_unavailable` says so.
            match item.assume_sni_available(true).spawn() {
                Ok(reached) => {
                    let _ = handle.set(reached);
                }
                Err(_) => shown.store(false, Ordering::Relaxed),
            }
        })?;
        Ok(tray)
    }

    /// Whether there is a panel that shows the item.
    pub fn is_shown(&self) -> bool {
        self.shown.load(Ordering::Relaxed)
    }

    pub fn set_with_percent(&mut self, with_percent: bool) {
        self.with_percent = with_percent;
        self.update(Face { with_percent, ..self.face });
    }

    pub fn show(&mut self, memory: &Memory) {
        if memory.total == 0 {
            return;
        }
        let used = memory.used_fraction();
        self.update(Face {
            percent: Some((used * 100.0).round() as u32),
            lit: lit_cells(used),
            dark_ink: has_light_panel() && theme::known() == Some(Theme::Light),
            with_percent: self.with_percent,
        });
    }

    fn update(&mut self, face: Face) {
        if let Some(handle) = self.handle.get().filter(|_| face != self.face) {
            handle.update(|item| item.face = face);
            self.face = face;
        }
    }

    /// Nobody tells where the item is until it is clicked.
    pub fn anchor(&self) -> Option<Anchor> {
        Some(Anchor(None))
    }

    pub fn highlight(&self, _on: bool) {}
}

/// Plasma's panel goes light and dark with the rest. Most others are always dark.
fn has_light_panel() -> bool {
    std::env::var("XDG_CURRENT_DESKTOP").is_ok_and(|d| d.split(':').any(|d| d == "KDE"))
}

impl Item {
    fn send(&self, message: Message) {
        let _ = self.proxy.send_event(message);
    }

    fn label(&self) -> Option<String> {
        self.face.percent.map(|p| format!("{p}%"))
    }
}

impl ksni::Tray for Item {
    fn id(&self) -> String {
        super::APP_ID.into()
    }

    fn title(&self) -> String {
        "Headroom".into()
    }

    fn category(&self) -> Category {
        Category::Hardware
    }

    fn icon_pixmap(&self) -> Vec<Icon> {
        let ink = if self.face.dark_ink { [0x23, 0x26, 0x29] } else { [0xFF; 3] };
        SIDES.iter().filter_map(|&side| Some(to_argb(&gauge(self.face.lit, side, side, ink)?))).collect()
    }

    fn tool_tip(&self) -> ToolTip {
        let description = self.label().map(|p| format!("{p} of memory used")).unwrap_or_default();
        ToolTip { title: "Headroom".into(), description, ..ToolTip::default() }
    }

    fn x_ayatana_label(&self) -> String {
        self.label().filter(|_| self.face.with_percent).unwrap_or_default()
    }

    fn x_ayatana_label_guide(&self) -> String {
        "100%".into()
    }

    fn activate(&mut self, x: i32, y: i32, token: Option<String>) {
        super::set_token(token);
        // The panel reports whole clicks only.
        self.send(Message::ItemPressed);
        self.send(Message::ItemClicked(Some(Anchor(Some((x, y)).filter(|&at| at != (0, 0))))));
    }

    fn menu(&self) -> Vec<MenuItem<Self>> {
        let item = |label: &str, message: fn() -> Message| {
            MenuItem::from(StandardItem {
                label: label.into(),
                activate: Box::new(move |item: &mut Self, token| {
                    super::set_token(token);
                    item.send(message());
                }),
                ..StandardItem::default()
            })
        };
        vec![
            item("Open Headroom", || Message::Open(None)),
            item("Settings…", || Message::Open(Some(Key::Settings))),
            MenuItem::Separator,
            item("Quit Headroom", || Message::Quit),
        ]
    }

    fn tray_available(&self) {
        self.shown.store(true, Ordering::Relaxed);
    }

    fn tray_unavailable(&self, _: ksni::Error) -> bool {
        self.shown.store(false, Ordering::Relaxed);
        // Panels restart, so keep waiting for one.
        true
    }
}

/// Straight alpha, with the alpha first, is what panels expect.
fn to_argb(picture: &tiny_skia::Pixmap) -> Icon {
    let data = picture.pixels().iter().flat_map(|p| {
        let c = p.demultiply();
        [c.alpha(), c.red(), c.green(), c.blue()]
    });
    Icon { width: picture.width() as i32, height: picture.height() as i32, data: data.collect() }
}
