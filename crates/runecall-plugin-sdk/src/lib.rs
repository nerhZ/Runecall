#![deny(unsafe_code)]

pub use runecall_plugin_proto as proto;

pub mod builders;
pub mod runtime;

pub use runtime::{HostClient, Plugin, SdkError, run_io, run_stdio};
