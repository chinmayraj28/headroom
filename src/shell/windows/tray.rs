//! The tray item.

use super::super::app::Message;
use super::super::gauge::{gauge, lit_cells};
use super::Anchor;
use headroom::model::Memory;
use headroom::ui::Key;
use std::ptr::null_mut;
use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, TrayIcon, TrayIconBuilder};
use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};
use windows_sys::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CXSMICON};
use windows_sys::core::w;
use winit::event_loop::EventLoopProxy;

const OPEN: &str = "open";
const SETTINGS: &str = "settings";
const QUIT: &str = "quit";

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

pub struct Tray {
    tray: TrayIcon,
    percent: Option<u32>,
    picture: Picture,
}

/// Everything that the icon depends on.
#[derive(Clone, Copy, PartialEq)]
struct Picture {
    lit: usize,
    /// In pixels.
    side: u32,
    on_light: bool,
}

impl Picture {
    fn now(lit: usize) -> Picture {
        // SAFETY: a plain call.
        let side = unsafe { GetSystemMetrics(SM_CXSMICON) };
        Picture { lit, side: side.clamp(16, 64) as u32, on_light: taskbar_is_light() }
    }

    fn draw(self) -> Result<Icon> {
        let ink = if self.on_light { [0x1B; 3] } else { [0xFF; 3] };
        let gauge = gauge(self.lit, self.side, self.side, ink).ok_or("no memory for the tray icon")?;
        let rgba = gauge.pixels().iter().flat_map(|p| {
            let c = p.demultiply();
            [c.red(), c.green(), c.blue(), c.alpha()]
        });
        Ok(Icon::from_rgba(rgba.collect(), self.side, self.side)?)
    }
}

/// The taskbar can be light or dark independently of the apps.
fn taskbar_is_light() -> bool {
    let mut light = 0u32;
    let mut size = size_of::<u32>() as u32;
    // SAFETY: the strings are valid, and `size` is how much room `light` has.
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
            w!("SystemUsesLightTheme"),
            RRF_RT_REG_DWORD,
            null_mut(),
            (&raw mut light).cast(),
            &raw mut size,
        )
    };
    status == 0 && light != 0
}

/// What the person picked from the item's menu.
pub fn chosen(event: &MenuEvent) -> Option<Message> {
    match event.id().as_ref() {
        OPEN => Some(Message::Open(None)),
        SETTINGS => Some(Message::Open(Some(Key::Settings))),
        QUIT => Some(Message::Quit),
        _ => None,
    }
}

impl Tray {
    pub fn new(_proxy: &EventLoopProxy<Message>, _with_percent: bool) -> Result<Tray> {
        let menu = Menu::with_items(&[
            &MenuItem::with_id(OPEN, "Open Headroom", true, None),
            &MenuItem::with_id(SETTINGS, "Settings…", true, None),
            &PredefinedMenuItem::separator(),
            &MenuItem::with_id(QUIT, "Quit Headroom", true, None),
        ])?;
        let picture = Picture::now(0);
        let tray = TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_menu_on_left_click(false)
            .with_icon(picture.draw()?)
            .with_tooltip("Headroom")
            .build()?;
        Ok(Tray { tray, percent: None, picture })
    }

    /// Windows always has a tray.
    pub fn is_shown(&self) -> bool {
        true
    }

    /// There is no room for text in this tray. The number is in the tooltip.
    pub fn set_with_percent(&mut self, _with_percent: bool) {}

    pub fn show(&mut self, memory: &Memory) {
        if memory.total == 0 {
            return;
        }
        let used = memory.used_fraction();
        let percent = (used * 100.0).round() as u32;
        if self.percent != Some(percent)
            && self.tray.set_tooltip(Some(format!("Headroom: {percent}% of memory used"))).is_ok()
        {
            self.percent = Some(percent);
        }
        let picture = Picture::now(lit_cells(used));
        if picture != self.picture
            && let Ok(icon) = picture.draw()
            && self.tray.set_icon(Some(icon)).is_ok()
        {
            self.picture = picture;
        }
    }

    pub fn anchor(&self) -> Option<Anchor> {
        self.tray.rect().map(Anchor::at)
    }

    pub fn highlight(&self, _on: bool) {}
}
