//! The menu bar item and the app menu.

use super::appkit::{self, Anchor};
use headroom::model::Memory;
use tiny_skia::{Color, FillRule, Paint, PathBuilder, Pixmap, Transform};
use tray_icon::menu::accelerator::{Accelerator, Code, Modifiers};
use tray_icon::menu::{Menu, MenuItem, PredefinedMenuItem, Submenu};
use tray_icon::{Icon, TrayIcon, TrayIconBuilder};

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
pub struct MenuBar {
    tray: TrayIcon,
    with_percent: bool,
    percent: Option<u32>,
    lit: usize,
}

impl MenuBar {
    pub fn new(with_percent: bool) -> Result<MenuBar> {
        let menu = Menu::with_items(&[
            &MenuItem::with_id(OPEN, "Open Headroom", true, None),
            &MenuItem::with_id(SETTINGS, "Settings…", true, None),
            &PredefinedMenuItem::separator(),
            &PredefinedMenuItem::quit(Some("Quit Headroom")),
        ])?;
        let tray = TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_menu_on_left_click(false)
            .with_icon_templated(gauge(0)?)
            .with_tooltip("Headroom")
            .with_autosave_name("headroom")
            .build()?;
        if let Some(item) = tray.ns_status_item() {
            appkit::use_steady_digits(&item);
        }
        Ok(MenuBar { tray, with_percent, percent: None, lit: 0 })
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
            && let Ok(icon) = gauge(lit)
            && self.tray.set_icon_templated(Some(icon)).is_ok()
        {
            self.lit = lit;
        }
    }
}

const COLUMNS: usize = 2;
const ROWS: usize = 4;

fn lit_cells(used: f32) -> usize {
    (used * (COLUMNS * ROWS) as f32).round() as usize
}

/// The app icon in miniature: a stack of cells, lit from the bottom. macOS
/// recolours template images, so only the alpha channel matters.
fn gauge(lit: usize) -> Result<Icon> {
    // Pixels at 2x. The picture is 16 points tall, as Apple suggests.
    const WIDTH: u32 = 22;
    const HEIGHT: u32 = 32;
    const CELL: (f32, f32) = (10.0, 6.0);
    const GAP: f32 = 2.0;

    let mut picture = Pixmap::new(WIDTH, HEIGHT).ok_or("no memory for the menu bar icon")?;
    let mut paint = Paint::default();
    for i in 0..COLUMNS * ROWS {
        let (column, row) = (i % COLUMNS, ROWS - 1 - i / COLUMNS);
        let x = column as f32 * (CELL.0 + GAP);
        let y = 1.0 + row as f32 * (CELL.1 + GAP);
        let alpha = if i < lit { 255 } else { 77 };
        paint.set_color(Color::from_rgba8(0, 0, 0, alpha));
        if let Some(cell) = rounded(x, y, CELL.0, CELL.1, 1.5) {
            let rule = FillRule::Winding;
            picture.fill_path(&cell, &paint, rule, Transform::identity(), None);
        }
    }
    Ok(Icon::from_rgba_with_scale(picture.take(), WIDTH, HEIGHT, 2.0)?)
}

fn rounded(x: f32, y: f32, w: f32, h: f32, r: f32) -> Option<tiny_skia::Path> {
    let (right, bottom) = (x + w, y + h);
    let mut p = PathBuilder::new();
    p.move_to(x + r, y);
    p.line_to(right - r, y);
    p.quad_to(right, y, right, y + r);
    p.line_to(right, bottom - r);
    p.quad_to(right, bottom, right - r, bottom);
    p.line_to(x + r, bottom);
    p.quad_to(x, bottom, x, bottom - r);
    p.line_to(x, y + r);
    p.quad_to(x, y, x + r, y);
    p.close();
    p.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gauge_fills_with_use() {
        assert_eq!([0.0, 0.5, 0.78, 1.0].map(lit_cells), [0, 4, 6, 8]);
        assert!(gauge(5).is_ok());
    }
}
