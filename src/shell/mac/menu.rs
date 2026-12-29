//! The menu bar item and the app menu.

use super::super::app::Message;
use super::super::gauge::{gauge, lit_cells};
use super::appkit::{self, Anchor};
use headroom::model::Memory;
use tray_icon::menu::accelerator::{Accelerator, Code, Modifiers};
use tray_icon::menu::{Menu, MenuItem, PredefinedMenuItem, Submenu};
use tray_icon::{Icon, TrayIcon, TrayIconBuilder};
use winit::event_loop::EventLoopProxy;

pub const OPEN: &str = "open";
pub const SETTINGS: &str = "settings";

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

/// Installs the app menu, which is also what makes Cmd-Q, W, M and H work.
pub fn install_app_menu() -> Result<()> {
    let comma = Accelerator::new(Modifiers::META, Code::Comma);
    let app = Submenu::with_items(
        "Headroom",
        true,
        &[
            &PredefinedMenuItem::about(Some("About Headroom"), None),
            &PredefinedMenuItem::separator(),
            &MenuItem::with_id(SETTINGS, "Settings…", true, Some(comma)),
            &PredefinedMenuItem::separator(),
            &PredefinedMenuItem::hide(Some("Hide Headroom")),
            &PredefinedMenuItem::hide_others(None),
            &PredefinedMenuItem::show_all(None),
            &PredefinedMenuItem::separator(),
            &PredefinedMenuItem::quit(Some("Quit Headroom")),
        ],
    )?;
    let window = Submenu::with_items(
        "Window",
        true,
        &[
            &PredefinedMenuItem::minimize(None),
            &PredefinedMenuItem::maximize(None),
            &PredefinedMenuItem::separator(),
            &PredefinedMenuItem::close_window(None),
        ],
    )?;
    Menu::with_items(&[&app, &window])?.init_for_nsapp();
    window.set_as_windows_menu_for_nsapp();
    Ok(())
}

/// The menu bar item: how full memory is, as a tiny gauge and a number.
pub struct Tray {
    tray: TrayIcon,
    with_percent: bool,
    percent: Option<u32>,
    lit: usize,
}

impl Tray {
    pub fn new(_proxy: &EventLoopProxy<Message>, with_percent: bool) -> Result<Tray> {
        let menu = Menu::with_items(&[
            &MenuItem::with_id(OPEN, "Open Headroom", true, None),
            &MenuItem::with_id(SETTINGS, "Settings…", true, None),
            &PredefinedMenuItem::separator(),
            &PredefinedMenuItem::quit(Some("Quit Headroom")),
        ])?;
        let tray = TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_menu_on_left_click(false)
            .with_icon_templated(picture(0)?)
            .with_tooltip("Headroom")
            .with_autosave_name("headroom")
            .build()?;
        if let Some(item) = tray.ns_status_item() {
            appkit::use_steady_digits(&item);
        }
        Ok(Tray { tray, with_percent, percent: None, lit: 0 })
    }

    /// macOS always has a menu bar.
    pub fn is_shown(&self) -> bool {
        true
    }

    pub fn set_with_percent(&mut self, with_percent: bool) {
        if self.with_percent != with_percent {
            self.with_percent = with_percent;
            self.update_title();
        }
    }

    fn update_title(&self) {
        let percent = self.percent.filter(|_| self.with_percent);
        self.tray.set_title(percent.map(|p| format!("{p}%")));
    }

    /// Where a view opened from the item should hang, once the item is on screen.
    pub fn anchor(&self) -> Option<Anchor> {
        self.tray.ns_status_item().and_then(|item| appkit::item_anchor(&item))
    }

    pub fn highlight(&self, on: bool) {
        if let Some(item) = self.tray.ns_status_item() {
            appkit::highlight(&item, on);
        }
    }

    pub fn show(&mut self, memory: &Memory) {
        if memory.total == 0 {
            return;
        }
        let used = memory.used_fraction();
        let percent = (used * 100.0).round() as u32;
        if self.percent.replace(percent) != Some(percent) {
            self.update_title();
        }
        let lit = lit_cells(used);
        if lit != self.lit
            && let Ok(icon) = picture(lit)
            && self.tray.set_icon_templated(Some(icon)).is_ok()
        {
            self.lit = lit;
        }
    }
}

/// The gauge as macOS wants it: a template image that it recolours itself, so only
/// the alpha channel matters.
fn picture(lit: usize) -> Result<Icon> {
    // Pixels at 2x. The picture is 16 points tall, as Apple suggests.
    const WIDTH: u32 = 22;
    const HEIGHT: u32 = 32;
    let gauge = gauge(lit, WIDTH, HEIGHT, [0; 3]).ok_or("no memory for the menu bar icon")?;
    Ok(Icon::from_rgba_with_scale(gauge.take(), WIDTH, HEIGHT, 2.0)?)
}
