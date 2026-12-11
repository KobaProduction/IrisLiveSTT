//! One serialized client worker, snapshot revisions and event notifications.
//! Neither renderer nor Android Activity owns native tinyasr state.
mod queue;
mod worker;

pub use iris_live_stt_application::{RequestId, SubmitError};
pub use worker::ClientHandle;

#[cfg(test)]
mod tests;
