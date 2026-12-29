//! Where to put windows, on systems that measure screens in pixels from the top left.

use winit::dpi::{LogicalSize, PhysicalPosition};
use winit::window::Window;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Area {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl Area {
    fn middle(self) -> (i32, i32) {
        (self.x + self.width / 2, self.y + self.height / 2)
    }
}

/// Where to put a view of `size` that belongs to `item` in the tray, inside `room`,
/// the part of the screen that the taskbar leaves free.
pub fn beside(item: Area, room: Area, size: (i32, i32), gap: i32) -> PhysicalPosition<i32> {
    let (width, height) = size;
    let (x, y) = item.middle();
    let (right, bottom) = (room.x + room.width, room.y + room.height);
    let (x, y) = if x < room.x {
        (room.x + gap, y - height / 2)
    } else if x >= right {
        (right - gap - width, y - height / 2)
    } else if y < room.y {
        (x - width / 2, room.y + gap)
    } else if y >= bottom {
        (x - width / 2, bottom - gap - height)
    } else if item.y - gap - height >= room.y {
        // The bar hides itself, or the item is in the overflow: above it, or else below.
        (x - width / 2, item.y - gap - height)
    } else {
        (x - width / 2, item.y + item.height + gap)
    };
    PhysicalPosition::new(
        keep_inside(x, width, room.x + gap, room.width - 2 * gap),
        keep_inside(y, height, room.y + gap, room.height - 2 * gap),
    )
}

/// Moves something `length` long as little as possible to fit it in `room`.
fn keep_inside(at: i32, length: i32, start: i32, room: i32) -> i32 {
    at.min(start + room - length).max(start)
}

/// Resize the content, keeping the top left corner where it is unless that would
/// push the window out of `room`.
pub fn resize(window: &Window, width: f64, height: f64, room: Option<Area>) {
    let mut size = LogicalSize::new(width, height).to_physical::<i32>(window.scale_factor());
    let (inner, outer) = (window.inner_size().cast::<i32>(), window.outer_size().cast::<i32>());
    let (sides, bars) = (outer.width - inner.width, outer.height - inner.height);
    if let Some(room) = room {
        size.width = size.width.min(room.width - sides);
        size.height = size.height.min(room.height - bars);
    }
    let _ = window.request_inner_size(size);
    // Wayland does not tell where windows are.
    if let (Some(room), Ok(at)) = (room, window.outer_position()) {
        let x = keep_inside(at.x, size.width + sides, room.x, room.width);
        let y = keep_inside(at.y, size.height + bars, room.y, room.height);
        if (x, y) != (at.x, at.y) {
            window.set_outer_position(PhysicalPosition::new(x, y));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const VIEW: (i32, i32) = (320, 432);

    fn area(x: i32, y: i32, width: i32, height: i32) -> Area {
        Area { x, y, width, height }
    }

    fn at(item: Area, room: Area) -> (i32, i32) {
        beside(item, room, VIEW, 10).into()
    }

    #[test]
    fn hangs_from_the_taskbar_on_any_side() {
        // Below, near the right edge: moved in from it.
        assert_eq!(at(area(1800, 1044, 24, 24), area(0, 0, 1920, 1032)), (1590, 590));
        // Above.
        assert_eq!(at(area(1000, 4, 24, 24), area(0, 40, 1920, 1040)), (852, 50));
        // At the left, near the bottom.
        assert_eq!(at(area(10, 1000, 24, 24), area(48, 0, 1872, 1080)), (58, 638));
        // At the right.
        assert_eq!(at(area(1880, 500, 24, 24), area(0, 0, 1860, 1080)), (1530, 296));
    }

    #[test]
    fn stays_beside_an_item_that_floats() {
        let room = area(0, 0, 1920, 1080);
        assert_eq!(at(area(1000, 900, 24, 24), room), (852, 458));
        assert_eq!(at(area(1000, 100, 24, 24), room), (852, 134));
    }

    #[test]
    fn follows_screens_left_of_the_first() {
        assert_eq!(at(area(-100, 1050, 24, 24), area(-1280, 0, 1280, 1032)), (-330, 590));
    }

    #[test]
    fn a_small_screen_keeps_the_top_left_in_view() {
        assert_eq!(at(area(100, 390, 24, 24), area(0, 0, 300, 380)), (10, 10));
    }
}
