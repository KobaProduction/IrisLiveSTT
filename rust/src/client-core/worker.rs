use crate::queue::CommandQueue;
use iris_live_stt_application::{ClientSession, Notifier, RequestId, SubmitError};
use iris_live_stt_application::{Intent, Snapshot, SpeechApplication};
use iris_live_stt_domain::Phase;
use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex, RwLock},
    thread::{self, JoinHandle},
};

type Observer = Notifier;

#[derive(Default)]
struct Observers {
    callbacks: BTreeMap<u64, Observer>,
    next_id: u64,
}

struct Runtime {
    queue: Arc<CommandQueue>,
    snapshot: Arc<RwLock<Snapshot>>,
    observers: Arc<Mutex<Observers>>,
    worker: Mutex<Option<JoinHandle<()>>>,
}

#[derive(Clone)]
pub struct ClientHandle {
    runtime: Arc<Runtime>,
}

impl ClientHandle {
    /// A single worker owns the entire application and both injected ports.
    ///
    /// # Errors
    /// Returns the OS thread creation error, without a partially active core.
    pub fn spawn(mut application: SpeechApplication) -> Result<Self, std::io::Error> {
        let queue = Arc::new(CommandQueue::new());
        let snapshot = Arc::new(RwLock::new(application.snapshot()));
        let observers = Arc::new(Mutex::new(Observers::default()));
        let worker = thread::Builder::new()
            .name("iris-live-stt-core".into())
            .spawn({
                let queue = queue.clone();
                let snapshot = snapshot.clone();
                let observers = observers.clone();
                move || run_core(&mut application, &queue, &snapshot, &observers)
            })?;
        Ok(Self {
            runtime: Arc::new(Runtime {
                queue,
                snapshot,
                observers,
                worker: Mutex::new(Some(worker)),
            }),
        })
    }

    /// Queue a PCM packet with backpressure. Use from a dispatcher thread, never a
    /// real-time device callback; queue saturation waits for the core worker instead
    /// of turning an ordinary decoder delay into a hole in the recording.
    ///
    /// # Errors
    /// The core is stopping, finalization has already been queued, or its queue lock is poisoned.
    pub fn send_audio(&self, generation: u64, pcm: Vec<f32>) -> Result<RequestId, SubmitError> {
        self.runtime.queue.send_audio(generation, pcm)
    }

    /// An urgent Stop has a dedicated slot, even if PCM requests filled the queue.
    ///
    /// # Errors
    /// The bounded queue is busy, stopped, or contains a poisoned lock.
    pub fn send(&self, intent: Intent) -> Result<RequestId, SubmitError> {
        self.runtime.queue.send(intent)
    }

    #[must_use]
    pub fn snapshot(&self) -> Option<Snapshot> {
        self.runtime.snapshot.read().ok().map(|state| state.clone())
    }

    /// Registers an event-driven repaint hook; returns an opaque observer ID.
    /// # Errors
    /// The subscription registry is poisoned or its ID space exhausted.
    pub fn subscribe(&self, callback: Observer) -> Result<u64, SubmitError> {
        let mut observers = self
            .runtime
            .observers
            .lock()
            .map_err(|_| SubmitError::Poisoned)?;
        observers.next_id = observers
            .next_id
            .checked_add(1)
            .ok_or(SubmitError::Stopped)?;
        let id = observers.next_id;
        observers.callbacks.insert(id, callback);
        drop(observers);
        Ok(id)
    }

    pub fn unsubscribe(&self, id: u64) {
        if let Ok(mut observers) = self.runtime.observers.lock() {
            observers.callbacks.remove(&id);
        }
    }

    pub fn shutdown(&self) {
        self.runtime.queue.close();
    }
}

impl Drop for Runtime {
    fn drop(&mut self) {
        self.queue.close();
        if let Ok(mut guard) = self.worker.lock()
            && let Some(worker) = guard.take()
        {
            let _ = worker.join();
        }
    }
}

fn run_core(
    application: &mut SpeechApplication,
    queue: &CommandQueue,
    snapshot: &RwLock<Snapshot>,
    observers: &Mutex<Observers>,
) {
    while let Some((_, command)) = queue.recv() {
        let previous_revision = application.revision();
        application.dispatch(command);
        if application.revision() != previous_revision {
            publish(application.snapshot(), snapshot, observers);
        }
    }
    // Dropping the last handle can never leave a microphone session running.
    match application.snapshot().phase {
        Phase::Capturing(owner) | Phase::Paused(owner) => {
            application.dispatch(Intent::Stop(owner));
        }
        Phase::Idle | Phase::Releasing(_) => {}
    }
    publish(application.snapshot(), snapshot, observers);
}

fn publish(next: Snapshot, snapshot: &RwLock<Snapshot>, observers: &Mutex<Observers>) {
    if let Ok(mut state) = snapshot.write() {
        *state = next;
    }
    // Never call external notifiers while holding the registry mutex.
    let callbacks = observers
        .lock()
        .map(|state| state.callbacks.values().cloned().collect::<Vec<_>>())
        .unwrap_or_default();
    for notify in callbacks {
        notify();
    }
}

impl ClientSession for ClientHandle {
    fn snapshot(&self) -> Option<Snapshot> {
        Self::snapshot(self)
    }
    fn send(&self, intent: Intent) -> Result<RequestId, SubmitError> {
        Self::send(self, intent)
    }
    fn subscribe(&self, callback: Notifier) -> Result<u64, SubmitError> {
        Self::subscribe(self, callback)
    }
    fn unsubscribe(&self, id: u64) {
        Self::unsubscribe(self, id);
    }
    fn shutdown(&self) {
        Self::shutdown(self);
    }
}
