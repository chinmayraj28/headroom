//! The window and the pixels in it. Dropping a [`Pane`] frees both.

use super::os::{self, Anchor};
use super::pixels::rgba_to_rgb;
use headroom::settings::Mode;
use headroom::ui::{self, Appearance, Ui};
use softbuffer::{Context, Surface};
use std::error::Error;
use std::num::NonZeroU32;
use std::rc::Rc;
use std::time::{Duration, Instant};
use tiny_skia::PixmapMut;
use winit::dpi::{LogicalSize, PhysicalPosition, Position};
use winit::event_loop::{ActiveEventLoop, OwnedDisplayHandle};
use winit::window::{Theme, Window, WindowAttributes, WindowButtons};

/// No point drawing faster than the fastest displays can show.
const MIN_FRAME: Duration = Duration::from_millis(8);

/// Where a window was, so that it can come back there.
#[derive(Clone, Copy)]
pub struct Place {
    /// Wayland does not tell.
    position: Option<Position>,
    size: LogicalSize<f64>,
}

pub struct Pane {
    surface: Surface<OwnedDisplayHandle, Rc<Window>>,
    pub window: Rc<Window>,
    /// Minimised or completely covered: drawing would be wasted.
    pub hidden: bool,
    last_draw: Option<Instant>,
    /// Colours the title bar was last given.
    tint: Option<([u8; 3], [u8; 3])>,
}

impl Pane {
    pub fn open(
        event_loop: &ActiveEventLoop,
        place: Option<Place>,
        start_size: (f32, f32),
        mode: Mode,
    ) -> Result<Pane, Box<dyn Error>> {
        let (width, height) = start_size;
        let size = place.map_or(LogicalSize::new(width.into(), height.into()), |p| p.size);
        let mut attributes = Window::default_attributes()
            .with_title("Headroom")
            .with_inner_size(size)
            .with_theme(theme(mode))
            .with_min_inner_size(LogicalSize::new(ui::MIN_SIZE.0, ui::MIN_SIZE.1));
        if let Some(position) = place.and_then(|p| p.position).filter(|&p| on_a_screen(event_loop, p)) {
            attributes = attributes.with_position(position);
        }
        Pane::new(event_loop, os::dress_window(attributes))
    }

    /// The mini view, hanging from the menu bar or tray. It stays invisible until
    /// [`os::pop_up`], so that its first picture can be ready in time.
    pub fn open_mini(event_loop: &ActiveEventLoop, anchor: &Anchor, mode: Mode) -> Result<Pane, Box<dyn Error>> {
        let attributes = Window::default_attributes()
            .with_title("Headroom")
            .with_inner_size(LogicalSize::new(ui::MINI_SIZE.0, ui::MINI_SIZE.1))
            .with_theme(theme(mode))
            .with_visible(false)
            .with_decorations(false)
            .with_resizable(false)
            .with_enabled_buttons(WindowButtons::empty());
        let pane = Pane::new(event_loop, os::dress_mini(attributes, event_loop, anchor))?;
        os::hang(&pane.window, anchor);
        Ok(pane)
    }

    fn new(event_loop: &ActiveEventLoop, attributes: WindowAttributes) -> Result<Pane, Box<dyn Error>> {
        let window = Rc::new(event_loop.create_window(attributes)?);
        os::prepare(&window);
        let context = Context::new(event_loop.owned_display_handle())?;
        let surface = Surface::new(&context, window.clone())?;
        Ok(Pane { surface, window, hidden: false, last_draw: None, tint: None })
    }

    pub fn place(&self) -> Place {
        let scale = self.window.scale_factor();
        Place {
            position: self.window.outer_position().ok().map(|p| on_the_desk(p, scale)),
            size: self.window.inner_size().to_logical(scale),
        }
    }

    /// Dresses the title bar to match. Returns the system's appearance if that
    /// is what the window now follows.
    pub fn set_mode(&mut self, mode: Mode) -> Option<Appearance> {
        self.window.set_theme(theme(mode));
        self.tint = None;
        // Changes are not reported while a mode is forced, so catch up now.
        let follows = mode == Mode::System;
        self.window.theme().filter(|_| follows).map(appearance)
    }

    /// Earliest moment the next frame is worth drawing.
    pub fn next_frame(&self) -> Option<Instant> {
        self.last_draw.map(|t| t + MIN_FRAME)
    }

    /// The UI draws straight into the buffer that goes on screen, so there is
    /// never a second copy of the picture. The buffer starts out zeroed.
    pub fn draw(&mut self, ui: &mut Ui) -> Result<(), Box<dyn Error>> {
        let size = self.window.inner_size();
        let (Some(width), Some(height)) = (NonZeroU32::new(size.width), NonZeroU32::new(size.height)) else {
            return Ok(());
        };
        let now = Instant::now();
        self.last_draw = Some(now);
        self.surface.resize(width, height)?;
        let mut buffer = self.surface.buffer_mut()?;
        let bytes = bytemuck::cast_slice_mut(&mut buffer);
        if let Some(mut target) = PixmapMut::from_bytes(bytes, size.width, size.height) {
            ui.render(&mut target, self.window.scale_factor() as f32, now);
        }
        rgba_to_rgb(&mut buffer);
        self.window.pre_present_notify();
        buffer.present()?;
        let colors = ui.title_colors();
        if self.tint.replace(colors) != Some(colors) {
            os::tint(&self.window, colors.0, colors.1);
        }
        Ok(())
    }
}

/// What to ask of the window; `None` follows the system.
fn theme(mode: Mode) -> Option<Theme> {
    match mode {
        Mode::System => None,
        Mode::Light => Some(Theme::Light),
        Mode::Dark => Some(Theme::Dark),
    }
}

pub fn appearance(theme: Theme) -> Appearance {
    match theme {
        Theme::Light => Appearance::Light,
        Theme::Dark => Appearance::Dark,
    }
}

/// A position that means the same place whatever the scale of the display it is on.
/// macOS lays displays out side by side in points, other systems in pixels.
fn on_the_desk(position: PhysicalPosition<i32>, scale: f64) -> Position {
    if cfg!(target_os = "macos") { position.to_logical::<f64>(scale).into() } else { position.into() }
}

/// Displays come and go. Is there one under the title bar of a window at `position`?
fn on_a_screen(event_loop: &ActiveEventLoop, position: Position) -> bool {
    let plain = |position| match position {
        Position::Logical(p) => (p.x, p.y),
        Position::Physical(p) => (p.x.into(), p.y.into()),
    };
    let (x, y) = plain(position);
    let (x, y) = (x + 40.0, y + 10.0);
    event_loop.available_monitors().any(|monitor| {
        let (left, top) = plain(on_the_desk(monitor.position(), monitor.scale_factor()));
        let size = monitor.size();
        let (width, height): (f64, f64) = if matches!(position, Position::Logical(_)) {
            size.to_logical::<f64>(monitor.scale_factor()).into()
        } else {
            size.cast::<f64>().into()
        };
        (left..left + width).contains(&x) && (top..top + height).contains(&y)
    })
}
