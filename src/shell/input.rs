//! winit events in, UI events out.

use headroom::ui::{Event, Key};
use winit::event::{ElementState, KeyEvent, MouseButton, MouseScrollDelta, WindowEvent};
use winit::keyboard::{Key as Logical, KeyCode, ModifiersState, NamedKey, PhysicalKey};

const MAC: bool = cfg!(target_os = "macos");

/// Points per notch of a wheel that only reports lines, about what browsers use.
const LINE: f32 = if MAC { 40.0 } else { 80.0 };

/// Shortcuts for the shell itself. On macOS the app menu takes care of these.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shortcut {
    Close,
    Quit,
}

#[derive(Default)]
pub struct Input {
    modifiers: ModifiersState,
    /// The left button is standing in for the right one, because Control was
    /// held when it went down. Only macOS has that custom.
    as_right: bool,
}

impl Input {
    pub fn translate(&mut self, event: &WindowEvent, scale: f64) -> Option<Event> {
        Some(match event {
            WindowEvent::CursorMoved { position, .. } => {
                let p = position.to_logical(scale);
                Event::PointerMoved { x: p.x, y: p.y }
            }
            WindowEvent::CursorLeft { .. } => Event::PointerLeft,
            WindowEvent::MouseInput { state, button, .. } => self.button(*state, *button)?,
            // The system has already applied the "natural scrolling" setting:
            // positive means the content should move down.
            WindowEvent::MouseWheel { delta, .. } => Event::Scrolled {
                dy: match delta {
                    MouseScrollDelta::LineDelta(_, y) => y * LINE,
                    MouseScrollDelta::PixelDelta(p) => p.to_logical::<f32>(scale).y,
                },
            },
            WindowEvent::ModifiersChanged(m) => {
                self.modifiers = m.state();
                return None;
            }
            WindowEvent::KeyboardInput { event, .. } if event.state.is_pressed() => key(event, self.modifiers)?,
            WindowEvent::Focused(focused) => Event::FocusChanged(*focused),
            _ => return None,
        })
    }

    /// Call this first: what it recognises is not for the UI.
    pub fn shortcut(&self, event: &WindowEvent) -> Option<Shortcut> {
        let WindowEvent::KeyboardInput { event, .. } = event else {
            return None;
        };
        if MAC || !event.state.is_pressed() || !is_command(self.modifiers) {
            return None;
        }
        match event.logical_key.to_text()? {
            "w" | "W" => Some(Shortcut::Close),
            "q" | "Q" => Some(Shortcut::Quit),
            _ => None,
        }
    }

    fn button(&mut self, state: ElementState, button: MouseButton) -> Option<Event> {
        let pressed = state.is_pressed();
        let right = match button {
            MouseButton::Left => {
                if pressed {
                    self.as_right = MAC && self.modifiers.control_key();
                }
                self.as_right
            }
            MouseButton::Right => true,
            _ => return None,
        };
        Some(if pressed { Event::Pressed { right } } else { Event::Released { right } })
    }
}

/// Whether the key that shortcuts start with is down: Cmd, or Ctrl elsewhere.
fn is_command(modifiers: ModifiersState) -> bool {
    // Ctrl and Alt together are how some layouts reach their third symbols.
    if MAC { modifiers.super_key() } else { modifiers.control_key() && !modifiers.alt_key() }
}

fn key(event: &KeyEvent, modifiers: ModifiersState) -> Option<Event> {
    if is_command(modifiers) {
        return shortcut(event).map(Event::Key);
    }
    let (alt, control) = (modifiers.alt_key(), modifiers.control_key());
    let other = if MAC { control } else { modifiers.super_key() || alt && !control };
    if other {
        return None;
    }
    let key = match &event.logical_key {
        Logical::Named(NamedKey::ArrowUp) => Key::Up,
        Logical::Named(NamedKey::ArrowDown) => Key::Down,
        Logical::Named(NamedKey::Tab) if modifiers.shift_key() => Key::BackTab,
        Logical::Named(NamedKey::Tab) => Key::Tab,
        Logical::Named(NamedKey::Enter) => Key::Enter,
        Logical::Named(NamedKey::Escape) => Key::Escape,
        Logical::Named(NamedKey::Backspace) => Key::Backspace,
        _ => {
            let text = event.text.as_ref()?;
            let printable = !text.is_empty() && !text.chars().any(char::is_control);
            return printable.then(|| Event::Text(text.to_string()));
        }
    };
    Some(Event::Key(key))
}

/// Cmd or Ctrl plus something.
fn shortcut(event: &KeyEvent) -> Option<Key> {
    if let Logical::Character(c) = &event.logical_key {
        match c.as_str() {
            "f" | "F" => return Some(Key::Find),
            "," => return Some(Key::Settings),
            _ => {}
        }
    }
    // By position: some layouts need Shift to type a digit.
    let PhysicalKey::Code(code) = event.physical_key else {
        return None;
    };
    Some(Key::Digit(match code {
        KeyCode::Digit1 | KeyCode::Numpad1 => 1,
        KeyCode::Digit2 | KeyCode::Numpad2 => 2,
        KeyCode::Digit3 | KeyCode::Numpad3 => 3,
        KeyCode::Digit4 | KeyCode::Numpad4 => 4,
        KeyCode::Digit5 | KeyCode::Numpad5 => 5,
        KeyCode::Digit6 | KeyCode::Numpad6 => 6,
        KeyCode::Digit7 | KeyCode::Numpad7 => 7,
        KeyCode::Digit8 | KeyCode::Numpad8 => 8,
        KeyCode::Digit9 | KeyCode::Numpad9 => 9,
        _ => return None,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use winit::dpi::PhysicalPosition;
    use winit::event::{DeviceId, TouchPhase};

    fn click(input: &mut Input, state: ElementState) -> Option<Event> {
        let event = WindowEvent::MouseInput { device_id: DeviceId::dummy(), state, button: MouseButton::Left };
        input.translate(&event, 2.0)
    }

    #[test]
    fn pointer_and_scroll_are_in_points() {
        let mut input = Input::default();
        let moved =
            WindowEvent::CursorMoved { device_id: DeviceId::dummy(), position: PhysicalPosition::new(100.0, 50.0) };
        assert!(matches!(input.translate(&moved, 2.0), Some(Event::PointerMoved { x: 50.0, y: 25.0 })));
        let mut scrolled = |delta| {
            let event = WindowEvent::MouseWheel { device_id: DeviceId::dummy(), delta, phase: TouchPhase::Moved };
            match input.translate(&event, 2.0) {
                Some(Event::Scrolled { dy }) => dy,
                other => panic!("unexpected {other:?}"),
            }
        };
        let pixels = MouseScrollDelta::PixelDelta(PhysicalPosition::new(0.0, -8.0));
        assert_eq!(scrolled(pixels), -4.0);
        assert_eq!(scrolled(MouseScrollDelta::LineDelta(0.0, 1.0)), LINE);
    }

    #[test]
    fn command_is_the_key_people_expect() {
        let command = if MAC { ModifiersState::SUPER } else { ModifiersState::CONTROL };
        assert!(is_command(command));
        assert!(!is_command(ModifiersState::empty()));
        assert!(MAC || !is_command(ModifiersState::CONTROL | ModifiersState::ALT));
    }

    #[test]
    fn control_click_on_a_mac_stays_a_right_click_until_release() {
        let mut input = Input { modifiers: ModifiersState::CONTROL, ..Default::default() };
        assert!(matches!(click(&mut input, ElementState::Pressed), Some(Event::Pressed { right: MAC })));
        input.modifiers = ModifiersState::empty();
        assert!(matches!(click(&mut input, ElementState::Released), Some(Event::Released { right: MAC })));
        assert!(matches!(click(&mut input, ElementState::Pressed), Some(Event::Pressed { right: false })));
    }
}
