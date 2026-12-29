//! Numbers as people read them.

use crate::model::{GB, KB, MB};

/// Memory, in the binary units Activity Monitor uses.
pub fn mem(b: u64) -> String {
    if b >= GB {
        format!("{:.1} GB", b as f64 / GB as f64)
    } else if b >= MB {
        format!("{} MB", b / MB)
    } else {
        format!("{} KB", b / KB)
    }
}

/// Storage, in the decimal units Finder uses.
pub fn disk(b: u64) -> String {
    let b = b as f64;
    match b {
        b if b >= 1e12 => format!("{:.2} TB", b / 1e12),
        b if b >= 1e11 => format!("{:.0} GB", b / 1e9),
        b if b >= 1e9 => format!("{:.1} GB", b / 1e9),
        b if b >= 1e6 => format!("{:.0} MB", b / 1e6),
        b => format!("{:.0} KB", b / 1e3),
    }
}

pub fn rate(b: f64) -> String {
    match b {
        b if b >= 1e9 => format!("{:.1} GB/s", b / 1e9),
        b if b >= 1e8 => format!("{:.0} MB/s", b / 1e6),
        b if b >= 1e6 => format!("{:.1} MB/s", b / 1e6),
        b => format!("{:.0} KB/s", b / 1e3),
    }
}

/// Fraction to whole percent.
pub fn pct(f: f32) -> String {
    format!("{:.0}%", f * 100.0)
}

/// Processor share of one process; small values keep a decimal.
pub fn cpu(f: f32) -> String {
    let p = f * 100.0;
    if p >= 9.95 { format!("{p:.0}%") } else { format!("{p:.1}%") }
}

/// Zero means macOS wouldn't say.
pub fn power(mw: f32) -> String {
    if mw <= 0.0 {
        "–".into()
    } else if mw >= 1000.0 {
        format!("{:.1} W", mw / 1000.0)
    } else {
        format!("{mw:.0} mW")
    }
}

pub fn minutes(m: u32) -> String {
    match (m / 60, m % 60) {
        (0, m) => format!("{m} min"),
        (h, 0) => format!("{h} h"),
        (h, m) => format!("{h} h {m} min"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reads_naturally() {
        assert_eq!(mem(519 * MB), "519 MB");
        assert_eq!(mem(GB * 3 / 2), "1.5 GB");
        assert_eq!(disk(58_200_000_000), "58.2 GB");
        assert_eq!(disk(494_000_000_000), "494 GB");
        assert_eq!(rate(18_400.0), "18 KB/s");
        assert_eq!(cpu(0.084), "8.4%");
        assert_eq!(cpu(1.27), "127%");
        assert_eq!(minutes(299), "4 h 59 min");
    }
}
