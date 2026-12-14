//! One serialized client worker, snapshot revisions and event notifications.
//! Neither renderer nor Android Activity owns native tinyasr state.
mod audio_ingress;
mod queue;
mod worker;

pub use audio_ingress::{AudioIngress, AudioIngressError, AudioIngressSender};
pub use iris_live_stt_application::{RequestId, SubmitError};
pub use worker::ClientHandle;

#[cfg(test)]
mod tests;
