//! Colours for each look, in light and dark.

use super::Appearance;
use crate::model::Health;
use crate::settings::Look;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rgba(pub u8, pub u8, pub u8, pub u8);

pub const fn hex(v: u32) -> Rgba {
    Rgba((v >> 16) as u8, (v >> 8) as u8, v as u8, 255)
}

pub const WHITE: Rgba = hex(0xFFFFFF);

impl Rgba {
    /// Same colour at a fraction of its opacity.
    pub fn alpha(self, a: f32) -> Rgba {
        Rgba(self.0, self.1, self.2, (self.3 as f32 * a.clamp(0.0, 1.0)) as u8)
    }

    /// Opaque blend: all of `self` at 1, all of `under` at 0.
    pub fn over(self, under: Rgba, k: f32) -> Rgba {
        let m = |a: u8, b: u8| (a as f32 * k + b as f32 * (1.0 - k)).round() as u8;
        Rgba(m(self.0, under.0), m(self.1, under.1), m(self.2, under.2), 255)
    }
}

/// A solid field and the ink that is legible on it.
#[derive(Clone, Copy)]
pub struct Field {
    pub ground: Rgba,
    pub ink: Rgba,
}

impl Field {
    pub fn of(h: Health) -> Field {
        let (ground, ink) = match h {
            Health::Healthy => (0x86E3C1, 0x08271D),
            Health::Busy => (0xFFD45E, 0x2E2000),
            Health::Strained => (0xFF9F60, 0x341300),
            Health::Critical => (0xFF6F69, 0x360407),
        };
        Field { ground: hex(ground), ink: hex(ink) }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Metric {
    Memory,
    Processor,
    Storage,
    Network,
    Graphics,
    Battery,
}

#[derive(Clone, Copy)]
pub struct Theme {
    pub look: Look,
    pub dark: bool,
    pub ground: Rgba,
    /// Surface that sits on the ground: cards, menus.
    pub card: Rgba,
    pub hover: Rgba,
    pub line: Rgba,
    pub ink: Rgba,
    pub ink2: Rgba,
    pub ink3: Rgba,
    pub danger: Rgba,
    /// Selected half of a switch, and its text.
    pub on: Rgba,
    pub on_ink: Rgba,
    /// Buttons.
    pub button: Rgba,
    pub button_ink: Rgba,
}

impl Theme {
    pub fn new(look: Look, a: Appearance) -> Theme {
        let dark = a == Appearance::Dark;
        let mut t = if dark {
            Theme {
                look,
                dark,
                ground: hex(0x17191E),
                card: hex(0x262A32),
                hover: hex(0x20232A),
                line: hex(0x2C3039),
                ink: hex(0xF2F3F5),
                ink2: hex(0xA6ADB9),
                ink3: hex(0x8A92A0),
                danger: hex(0xFF8580),
                on: hex(0x454B57),
                on_ink: hex(0xF2F3F5),
                button: hex(0xF2F3F5),
                button_ink: hex(0x17191E),
            }
        } else {
            Theme {
                look,
                dark,
                ground: hex(0xFBFBFC),
                card: WHITE,
                hover: hex(0xF0F1F4),
                line: hex(0xE2E4E9),
                ink: hex(0x17191E),
                ink2: hex(0x565D6A),
                ink3: hex(0x676E7B),
                danger: hex(0xC42B34),
                on: hex(0x17191E),
                on_ink: hex(0xFBFBFC),
                button: hex(0x17191E),
                button_ink: hex(0xFBFBFC),
            }
        };
        match (look, dark) {
            (Look::Signal, _) => {}
            (Look::Dial, true) => {
                t.ground = hex(0x1C1C1F);
                t.card = hex(0x28282C);
                t.hover = hex(0x333338);
                t.line = hex(0x3A3A40);
                t.on = hex(0x55555E);
                t.button = hex(0x62B0FF);
                t.button_ink = hex(0x06203B);
            }
            (Look::Dial, false) => {
                t.ground = hex(0xECECEF);
                t.hover = hex(0xF1F1F4);
                t.line = hex(0xDEDEE4);
                t.on = WHITE;
                t.on_ink = t.ink;
                t.button = hex(0x1F78E0);
                t.button_ink = WHITE;
            }
            (Look::Map, true) => {
                t.ground = hex(0x121316);
                t.card = hex(0x24262C);
                t.hover = hex(0x1D1F24);
                t.line = hex(0x2B2D33);
                t.on = t.ink;
                t.on_ink = t.ground;
            }
            (Look::Map, false) => {
                t.ground = hex(0xE8E9EC);
                t.hover = hex(0xDDDFE4);
                t.line = hex(0xCDD0D6);
            }
        }
        t
    }

    /// Line colour for something that is `load` (0..=1) busy.
    pub fn level(&self, load: f32) -> Rgba {
        self.health(match load {
            l if l < 0.7 => Health::Healthy,
            l if l < 0.85 => Health::Busy,
            l if l < 0.95 => Health::Strained,
            _ => Health::Critical,
        })
    }

    /// Health colour that is legible on the ground.
    pub fn health(&self, h: Health) -> Rgba {
        if self.dark {
            return Field::of(h).ground;
        }
        hex(match h {
            Health::Healthy => 0x0E8460,
            Health::Busy => 0x936600,
            Health::Strained => 0xB84E0B,
            Health::Critical => 0xCF2F38,
        })
    }

    /// Colour of one metric's graph in this look.
    pub fn metric(&self, m: Metric, load: f32) -> Rgba {
        match (self.look, self.dark) {
            (Look::Signal, _) => self.level(load),
            (Look::Dial, dark) => {
                let (d, l) = match m {
                    Metric::Memory => (0x62B0FF, 0x1F78E0),
                    Metric::Processor => (0xFF8E66, 0xCF4A1D),
                    Metric::Network => (0x4FD6C4, 0x0B8577),
                    Metric::Storage => (0xF4C653, 0x946A00),
                    Metric::Graphics => (0xF08CC0, 0xCB4590),
                    Metric::Battery => (0x86D66C, 0x36851F),
                };
                hex(if dark { d } else { l })
            }
            (Look::Map, dark) if m == Metric::Memory => hex(if dark { 0xFF6B33 } else { 0xD03F08 }),
            (Look::Map, _) => self.ink,
        }
    }
}
