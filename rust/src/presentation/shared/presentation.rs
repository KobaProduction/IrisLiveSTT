//! Toolkit-neutral presentation state. Borrowed snapshots and typed intents.
mod controller;
mod localization;
mod model;

pub use controller::Controller;
pub use localization::{Key, text};
pub use model::{Action, Screen, primary_action};
