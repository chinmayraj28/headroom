use super::{Detail, Icon, Source, Stop};
use crate::model::Snapshot;
use std::path::Path;

pub struct NativeSource {}

impl NativeSource {
    pub fn new() -> Self {
        NativeSource {}
    }
}

impl Source for NativeSource {
    fn sample(&mut self, _: Detail) -> Snapshot {
        Snapshot::default()
    }
}

pub fn stop(_: &[i32], _: Stop) -> Result<(), String> {
    Err("Not available yet.".into())
}

pub fn icon(_: &str, _: u32) -> Option<Icon> {
    None
}

pub fn reveal(_: &Path) {}

pub fn copy(_: &str) {}
