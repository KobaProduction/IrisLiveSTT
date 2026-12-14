//! Ordered, non-blocking microphone ingress for real-time capture adapters.
//! The device callback/reader appends packets to this unbounded FIFO; one
//! dispatcher applies backpressure to the bounded application command queue.
use crate::ClientHandle;
use iris_live_stt_application::Intent;
use iris_live_stt_domain::Owner;
use std::{
    io,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
        mpsc::{self, Sender},
    },
    thread::{self, JoinHandle},
};

/// `TinyASR`'s live encoder advances on 320 ms windows. Coalescing the smaller
/// device packets avoids paying command/worker overhead for every 40-80 ms read.
const AUDIO_BATCH_SAMPLES: usize = 5_120;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AudioIngressError {
    Closed,
}

enum Message {
    Audio { generation: u64, pcm: Vec<f32> },
    Pause(Owner),
    Finalize(Owner),
    Shutdown,
}

#[derive(Default)]
struct Metrics {
    pending: AtomicU64,
    high_water: AtomicU64,
    failures: AtomicU64,
}

/// Cloneable producer handle. Sending only appends to the ingress FIFO; it
/// never waits for the recognizer or the application command queue.
#[derive(Clone)]
pub struct AudioIngressSender {
    sender: Sender<Message>,
    metrics: Arc<Metrics>,
}

impl AudioIngressSender {
    /// Append one ordered PCM packet.
    /// # Errors
    /// The dispatcher has already stopped.
    pub fn send(&self, generation: u64, pcm: Vec<f32>) -> Result<(), AudioIngressError> {
        let pending = self.metrics.pending.fetch_add(1, Ordering::AcqRel) + 1;
        self.metrics
            .high_water
            .fetch_max(pending, Ordering::Relaxed);
        if self
            .sender
            .send(Message::Audio { generation, pcm })
            .is_err()
        {
            self.metrics.pending.fetch_sub(1, Ordering::AcqRel);
            return Err(AudioIngressError::Closed);
        }
        Ok(())
    }

    /// Append a pause barrier after every packet already submitted by this producer.
    /// # Errors
    /// The dispatcher has already stopped.
    pub fn pause(&self, owner: Owner) -> Result<(), AudioIngressError> {
        self.sender
            .send(Message::Pause(owner))
            .map_err(|_| AudioIngressError::Closed)
    }

    /// Append a finalization barrier after every packet already submitted by
    /// this producer. The dispatcher forwards it only after those packets have
    /// entered the application queue.
    /// # Errors
    /// The dispatcher has already stopped.
    pub fn finalize(&self, owner: Owner) -> Result<(), AudioIngressError> {
        self.sender
            .send(Message::Finalize(owner))
            .map_err(|_| AudioIngressError::Closed)
    }

    /// Number of capture packets waiting in this ingress FIFO (not core-queue batches).
    #[must_use]
    pub fn pending_packets(&self) -> u64 {
        self.metrics.pending.load(Ordering::Acquire)
    }

    /// Peak number of capture packets waiting in this ingress FIFO.
    #[must_use]
    pub fn high_water_packets(&self) -> u64 {
        self.metrics.high_water.load(Ordering::Acquire)
    }
}

fn flush_batch(
    client: &ClientHandle,
    batch: &mut Vec<f32>,
    generation: &mut Option<u64>,
    packet_count: &mut u64,
    metrics: &Metrics,
) -> bool {
    if batch.is_empty() {
        let empty_packets = core::mem::replace(packet_count, 0);
        if empty_packets > 0 {
            metrics.pending.fetch_sub(empty_packets, Ordering::AcqRel);
        }
        *generation = None;
        return true;
    }
    let Some(generation) = generation.take() else {
        return false;
    };
    let packet_count = core::mem::replace(packet_count, 0);
    let pcm = core::mem::replace(batch, Vec::with_capacity(AUDIO_BATCH_SAMPLES));
    let accepted = client.send_audio(generation, pcm).is_ok();
    metrics.pending.fetch_sub(packet_count, Ordering::AcqRel);
    if !accepted {
        metrics.failures.fetch_add(packet_count, Ordering::Relaxed);
    }
    accepted
}

fn append_audio_batch(
    client: &ClientHandle,
    batch: &mut Vec<f32>,
    generation: &mut Option<u64>,
    packet_count: &mut u64,
    metrics: &Metrics,
    next_generation: u64,
    pcm: Vec<f32>,
) -> bool {
    if generation.is_some_and(|current| current != next_generation)
        && !flush_batch(client, batch, generation, packet_count, metrics)
    {
        return false;
    }
    *generation = Some(next_generation);
    batch.extend(pcm);
    *packet_count += 1;
    batch.len() < AUDIO_BATCH_SAMPLES
        || flush_batch(client, batch, generation, packet_count, metrics)
}

fn send_boundary(
    client: &ClientHandle,
    batch: &mut Vec<f32>,
    generation: &mut Option<u64>,
    packet_count: &mut u64,
    metrics: &Metrics,
    owner: Owner,
    pause: bool,
) -> bool {
    if !flush_batch(client, batch, generation, packet_count, metrics) {
        return false;
    }
    let intent = if pause {
        Intent::Pause(owner)
    } else {
        Intent::Finalize(owner)
    };
    if client.send(intent).is_err() {
        metrics.failures.fetch_add(1, Ordering::Relaxed);
        return false;
    }
    true
}

fn dispatch_loop(client: &ClientHandle, receiver: mpsc::Receiver<Message>, metrics: &Metrics) {
    let mut batch = Vec::with_capacity(AUDIO_BATCH_SAMPLES);
    let mut generation = None;
    let mut packet_count = 0u64;
    for message in receiver {
        match message {
            Message::Audio {
                generation: next_generation,
                pcm,
            } => {
                if !append_audio_batch(
                    client,
                    &mut batch,
                    &mut generation,
                    &mut packet_count,
                    metrics,
                    next_generation,
                    pcm,
                ) {
                    break;
                }
            }
            Message::Pause(owner) => {
                if !send_boundary(
                    client,
                    &mut batch,
                    &mut generation,
                    &mut packet_count,
                    metrics,
                    owner,
                    true,
                ) {
                    break;
                }
            }
            Message::Finalize(owner) => {
                if !send_boundary(
                    client,
                    &mut batch,
                    &mut generation,
                    &mut packet_count,
                    metrics,
                    owner,
                    false,
                ) {
                    break;
                }
            }
            Message::Shutdown => {
                let _ = flush_batch(
                    client,
                    &mut batch,
                    &mut generation,
                    &mut packet_count,
                    metrics,
                );
                break;
            }
        }
    }
}

/// Owns the sole dispatcher that transfers ingress packets into the bounded
/// command queue.
///
/// Drop the capture producer first, then finish this object to drain every
/// packet before sending a UI-driven `Finalize` command.
pub struct AudioIngress {
    sender: Option<Sender<Message>>,
    worker: Option<JoinHandle<()>>,
    metrics: Arc<Metrics>,
}

impl AudioIngress {
    /// # Errors
    /// The dispatcher thread could not be created.
    pub fn spawn(client: ClientHandle) -> io::Result<Self> {
        let (sender, receiver) = mpsc::channel();
        let metrics = Arc::new(Metrics::default());
        let worker_metrics = Arc::clone(&metrics);
        let worker = thread::Builder::new()
            .name("iris-audio-dispatch".into())
            .spawn(move || dispatch_loop(&client, receiver, &worker_metrics))?;
        Ok(Self {
            sender: Some(sender),
            worker: Some(worker),
            metrics,
        })
    }

    #[must_use]
    pub fn sender(&self) -> Option<AudioIngressSender> {
        self.sender.as_ref().map(|sender| AudioIngressSender {
            sender: sender.clone(),
            metrics: Arc::clone(&self.metrics),
        })
    }

    /// Enqueue a Pause/Finalize boundary after capture has stopped, then hand the
    /// backlog to the dispatcher without waiting on the UI thread.
    ///
    /// The detached worker owns its `ClientHandle`; it continues draining PCM
    /// before the serialized application can acknowledge the boundary.
    /// # Errors
    /// The dispatcher was already closed.
    pub fn detach_after(&mut self, owner: Owner, pause: bool) -> Result<(), AudioIngressError> {
        let sender = self.sender.take().ok_or(AudioIngressError::Closed)?;
        let boundary = if pause {
            Message::Pause(owner)
        } else {
            Message::Finalize(owner)
        };
        let result = sender.send(boundary).map_err(|_| AudioIngressError::Closed);
        let _ = sender.send(Message::Shutdown);
        drop(sender);
        // Dropping a JoinHandle detaches the thread; no core work runs on the UI thread.
        drop(self.worker.take());
        result
    }

    /// Stop the dispatcher without blocking the UI. Use only for cancellation;
    /// normal user Stop must use `detach_after` so the final transcript survives.
    pub fn detach_cancel(&mut self) {
        if let Some(sender) = self.sender.take() {
            let _ = sender.send(Message::Shutdown);
        }
        drop(self.worker.take());
    }

    /// Close ingress, wait for the dispatcher to drain, and return packets
    /// rejected because the application was already stopping.
    pub fn finish(&mut self) -> u64 {
        if let Some(sender) = self.sender.take() {
            let _ = sender.send(Message::Shutdown);
        }
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
        let pending = self.metrics.pending.swap(0, Ordering::AcqRel);
        if pending > 0 {
            self.metrics.failures.fetch_add(pending, Ordering::Relaxed);
        }
        self.metrics.failures.load(Ordering::Acquire)
    }

    #[must_use]
    pub fn pending_packets(&self) -> u64 {
        self.metrics.pending.load(Ordering::Acquire)
    }

    #[must_use]
    pub fn high_water_packets(&self) -> u64 {
        self.metrics.high_water.load(Ordering::Acquire)
    }
}

impl Drop for AudioIngress {
    fn drop(&mut self) {
        if self.worker.is_some() {
            let _ = self.finish();
        }
    }
}
