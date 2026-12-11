//! Blazer-style controller: render cached snapshots, dispatch typed commands.
use iris_live_stt_application::{ClientSession, Intent, Notifier, Snapshot, SubmitError};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

pub struct Controller {
    client: Box<dyn ClientSession>,
    snapshot: Snapshot,
    dirty: Arc<AtomicBool>,
    observer: u64,
    last_submit_error: Option<SubmitError>,
}

impl Controller {
    /// Installs a notifier. GUI hosts may call egui `Context::request_repaint`
    /// inside it; Android hosts post an update on the UI looper.
    ///
    /// # Errors
    /// The client is already stopped or cannot register this observer.
    pub fn new(client: Box<dyn ClientSession>, repaint: Notifier) -> Result<Self, SubmitError> {
        let snapshot = client.snapshot().ok_or(SubmitError::Stopped)?;
        let dirty = Arc::new(AtomicBool::new(true));
        let listener = dirty.clone();
        let observer = client.subscribe(Arc::new(move || {
            listener.store(true, Ordering::Release);
            repaint();
        }))?;
        Ok(Self {
            client,
            snapshot,
            dirty,
            observer,
            last_submit_error: None,
        })
    }

    pub fn refresh(&mut self) {
        if self.dirty.swap(false, Ordering::AcqRel)
            && let Some(next) = self.client.snapshot()
        {
            self.snapshot = next;
        }
    }

    #[must_use]
    pub const fn snapshot(&self) -> &Snapshot {
        &self.snapshot
    }

    #[must_use]
    pub const fn submit_error(&self) -> Option<SubmitError> {
        self.last_submit_error
    }

    pub fn submit(&mut self, command: Intent) -> bool {
        match self.client.send(command) {
            Ok(_) => {
                self.last_submit_error = None;
                true
            }
            Err(error) => {
                self.last_submit_error = Some(error);
                false
            }
        }
    }

    pub fn close(&mut self) {
        self.client.shutdown();
    }
}

impl Drop for Controller {
    fn drop(&mut self) {
        self.client.unsubscribe(self.observer);
    }
}
