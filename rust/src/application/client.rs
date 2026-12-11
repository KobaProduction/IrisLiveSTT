//! An application port for any UI host; never depends on a concrete core.
use crate::{Intent, Snapshot};
use std::sync::Arc;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub struct RequestId(pub u64);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SubmitError {
    Busy,
    Stopped,
    Poisoned,
}

pub type Notifier = Arc<dyn Fn() + Send + Sync>;

pub trait ClientSession: Send + Sync {
    fn snapshot(&self) -> Option<Snapshot>;
    /// # Errors
    /// A bounded queue is full, stopped or its lock is poisoned.
    fn send(&self, intent: Intent) -> Result<RequestId, SubmitError>;
    /// # Errors
    /// An observer ID cannot be assigned or its registry is unavailable.
    fn subscribe(&self, callback: Notifier) -> Result<u64, SubmitError>;
    fn unsubscribe(&self, observer_id: u64);
    fn shutdown(&self);
}
