//! Charge and time left, from `/sys/class/power_supply`.

use super::reader::Reader;
use crate::model::Battery;
use std::time::{Duration, Instant};

#[derive(Default)]
pub struct BatteryMeter {
    shown: Option<Battery>,
    read_at: Option<Instant>,
    /// Watts going in or out, evened out over a few readings.
    watts: Option<(bool, f64)>,
}

/// One battery, in watt hours and watts.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Cell {
    now: f64,
    full: f64,
    watts: f64,
    status: Status,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Status {
    Charging,
    Discharging,
    /// Full, or held at a level to make it last longer.
    Holding,
}

#[derive(Default)]
struct Supplies {
    cells: Vec<Cell>,
    /// Whether the wall socket or, on machines without one, a USB charger is connected.
    mains: Option<bool>,
    usb: Option<bool>,
}

impl BatteryMeter {
    /// Some laptops take milliseconds to answer, and not much happens in a second.
    const INTERVAL: Duration = Duration::from_millis(4900);

    pub fn sample(&mut self, reader: &mut Reader, now: Instant) -> Option<Battery> {
        if self.read_at.is_none_or(|at| now.duration_since(at) >= Self::INTERVAL) {
            self.read_at = Some(now);
            self.shown = self.combine(&supplies(reader));
        }
        self.shown
    }

    /// Several batteries act as one large one.
    fn combine(&mut self, supplies: &Supplies) -> Option<Battery> {
        let cells = &supplies.cells;
        let sum = |value: fn(&Cell) -> f64| cells.iter().map(value).sum::<f64>();
        let (now, full) = (sum(|c| c.now), sum(|c| c.full));
        if full <= 0.0 {
            return None;
        }
        let charging = cells.iter().any(|c| c.status == Status::Charging);
        let discharging = cells.iter().any(|c| c.status == Status::Discharging);
        // A USB port also counts as connected while it charges a phone.
        let plugged_in =
            charging || supplies.mains.or(supplies.usb.map(|usb| usb && !discharging)).unwrap_or(!discharging);

        let watts = if charging || !plugged_in { sum(|c| c.watts) } else { 0.0 };
        self.watts = (watts > 0.0).then_some(match self.watts {
            Some((was_charging, average)) if was_charging == charging => (charging, average * 0.7 + watts * 0.3),
            _ => (charging, watts),
        });
        let minutes = self.watts.map(|(charging, watts)| (if charging { full - now } else { now }) / watts * 60.0);
        Some(Battery {
            level: ((now / full) as f32).clamp(0.0, 1.0),
            charging,
            plugged_in,
            // A trickle makes for silly numbers.
            minutes_left: minutes.filter(|m| (1.0..6000.0).contains(m)).map(|m| m as u32),
        })
    }
}

fn supplies(reader: &mut Reader) -> Supplies {
    let mut supplies = Supplies::default();
    let Ok(folder) = std::fs::read_dir("/sys/class/power_supply") else {
        return supplies;
    };
    for entry in folder.flatten() {
        let path = entry.path();
        let path = path.display();
        let mut kind = [0; 16];
        let kind = match reader.bytes(format_args!("{path}/type")) {
            Some(text) if text.len() <= kind.len() => {
                kind[..text.len()].copy_from_slice(text);
                &kind[..text.len()]
            }
            _ => continue,
        };
        if let Some(properties) = reader.text(format_args!("{path}/uevent")) {
            supplies.add(kind.trim_ascii(), properties);
        }
    }
    supplies
}

impl Supplies {
    /// `properties` is a `uevent` file, which has everything there is to know
    /// about a supply in lines like `POWER_SUPPLY_STATUS=Discharging`.
    fn add(&mut self, kind: &[u8], properties: &str) {
        let property = |name: &str| {
            properties
                .lines()
                .find_map(|line| line.strip_prefix("POWER_SUPPLY_")?.strip_prefix(name)?.strip_prefix('='))
        };
        // Mice, headphones and game controllers have batteries too.
        if property("SCOPE") == Some("Device") {
            return;
        }
        let connected = || property("ONLINE").is_some_and(|online| online != "0");
        match kind {
            b"Mains" => self.mains = Some(self.mains.unwrap_or(false) | connected()),
            b"USB" | b"Wireless" => self.usb = Some(self.usb.unwrap_or(false) | connected()),
            b"Battery" if property("PRESENT") != Some("0") => self.cells.extend(Cell::parse(property)),
            _ => {}
        }
    }
}

impl Cell {
    fn parse<'a>(property: impl Fn(&str) -> Option<&'a str>) -> Option<Cell> {
        // Everything comes in millionths. Some drivers have a negative current
        // while discharging.
        let number = |name: &str| property(name)?.parse::<f64>().ok().map(|n| n.abs() / 1e6);
        let volts = number("VOLTAGE_NOW").filter(|&v| v > 0.0).or_else(|| number("VOLTAGE_MIN_DESIGN")).unwrap_or(0.0);
        let watt_hours = |suffix: &str| {
            number(&format!("ENERGY_{suffix}")).or_else(|| Some(number(&format!("CHARGE_{suffix}"))? * volts))
        };
        let full = watt_hours("FULL").filter(|&full| full > 0.0).or_else(|| watt_hours("FULL_DESIGN"));
        let watts = number("POWER_NOW").or_else(|| Some(number("CURRENT_NOW")? * volts)).unwrap_or(0.0);
        let (now, full, watts) = match (watt_hours("NOW"), full) {
            (Some(now), Some(full)) if full > 0.0 => (now.min(full), full, watts),
            // Down to just a percentage, which says nothing about time.
            _ => (property("CAPACITY")?.parse::<f64>().ok()? / 100.0, 1.0, 0.0),
        };
        Some(Cell {
            now,
            full,
            watts,
            status: match property("STATUS") {
                Some("Charging") => Status::Charging,
                Some("Discharging") => Status::Discharging,
                _ => Status::Holding,
            },
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const THINKPAD: &str = "\
DEVTYPE=power_supply
POWER_SUPPLY_NAME=BAT0
POWER_SUPPLY_TYPE=Battery
POWER_SUPPLY_STATUS=Discharging
POWER_SUPPLY_PRESENT=1
POWER_SUPPLY_TECHNOLOGY=Li-poly
POWER_SUPPLY_VOLTAGE_NOW=11850000
POWER_SUPPLY_POWER_NOW=8000000
POWER_SUPPLY_ENERGY_FULL_DESIGN=57000000
POWER_SUPPLY_ENERGY_FULL=50000000
POWER_SUPPLY_ENERGY_NOW=30000000
POWER_SUPPLY_CAPACITY=60
";
    const SECOND: &str = "\
POWER_SUPPLY_STATUS=Not charging
POWER_SUPPLY_PRESENT=1
POWER_SUPPLY_VOLTAGE_NOW=10000000
POWER_SUPPLY_CURRENT_NOW=0
POWER_SUPPLY_CHARGE_FULL=5000000
POWER_SUPPLY_CHARGE_NOW=5000000
";
    const MOUSE: &str = "POWER_SUPPLY_STATUS=Discharging\nPOWER_SUPPLY_SCOPE=Device\nPOWER_SUPPLY_CAPACITY=5\n";

    fn battery(supplies: &[(&str, &str)]) -> Option<Battery> {
        let mut all = Supplies::default();
        for (kind, properties) in supplies {
            all.add(kind.as_bytes(), properties);
        }
        BatteryMeter::default().combine(&all)
    }

    #[test]
    fn two_batteries_are_combined() {
        let b = battery(&[("Battery", THINKPAD), ("Battery", SECOND), ("Mains", "POWER_SUPPLY_ONLINE=0\n")]).unwrap();
        assert_eq!((b.level, b.charging, b.plugged_in), (0.8, false, false));
        assert_eq!(b.minutes_left, Some(80 * 60 / 8));
    }

    #[test]
    fn charging() {
        let text = THINKPAD.replace("Discharging", "Charging");
        let b = battery(&[("Battery", &text), ("Mains", "POWER_SUPPLY_ONLINE=1\n"), ("Battery", MOUSE)]).unwrap();
        assert_eq!((b.level, b.charging, b.plugged_in), (0.6, true, true));
        assert_eq!(b.minutes_left, Some(20 * 60 / 8));
    }

    #[test]
    fn odd_ones() {
        assert!(battery(&[]).is_none());
        assert!(battery(&[("Battery", MOUSE), ("Mains", "POWER_SUPPLY_ONLINE=1\n")]).is_none());
        let b = battery(&[("Battery", "POWER_SUPPLY_STATUS=Full\nPOWER_SUPPLY_CAPACITY=100\n")]).unwrap();
        assert_eq!((b.level, b.charging, b.plugged_in, b.minutes_left), (1.0, false, true, None));
        // Powering a phone from the USB port.
        let b = battery(&[("Battery", THINKPAD), ("USB", "POWER_SUPPLY_ONLINE=1\n")]).unwrap();
        assert!(!b.plugged_in);
    }
}
