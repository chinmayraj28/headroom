//! Headroom: how much room your computer has left, and what is using it.
//!
//! * [`model`]    plain data describing one reading of the machine
//! * [`platform`] where readings come from, and what can be done to a process
//! * [`settings`] what the user has chosen
//! * [`storage`]  on-demand folder size scan
//! * [`glossary`] plain-language descriptions of common background processes
//! * [`update`]   finding and installing new versions
//! * [`words`]    what this system calls things
//! * [`ui`]       everything on screen, drawn in software into a pixel buffer

pub mod glossary;
pub mod model;
pub mod platform;
pub mod settings;
pub mod storage;
pub mod ui;
pub mod update;
pub mod words;
