//! Native Windows integrations: shell launching, window switching, and clipboard capture.

#![allow(dead_code)]

pub mod clipboard;
pub mod shell;
#[allow(clippy::module_inception)]
pub mod windows;
