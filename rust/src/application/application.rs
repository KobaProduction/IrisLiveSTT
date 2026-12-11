//! Serialize recognition use cases and map port failures to truthful state.
mod client;
mod commands;
mod ports;
mod service;
mod snapshot;

pub use client::{ClientSession, Notifier, RequestId, SubmitError};
pub use commands::Intent;
pub use ports::{ModelDescriptor, PortError, SettingsPort, SpeechEvent, SpeechPort};
pub use service::SpeechApplication;
pub use snapshot::Snapshot;

#[cfg(test)]
mod tests;
