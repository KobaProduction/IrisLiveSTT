use iris_live_stt_application::{Intent, RequestId, SubmitError};
use std::{
    collections::VecDeque,
    sync::{Condvar, Mutex},
};

// AudioIngress coalesces device reads into 320 ms model windows: 128 * 320 ms ~= 40.96 s.
// PCM waits for queue space; Pause/Finalize are ordered barriers, while emergency Stop is urgent.
const NORMAL_CAPACITY: usize = 128;

#[derive(Default)]
struct State {
    normal: VecDeque<(RequestId, Intent)>,
    urgent: Option<(RequestId, Intent)>,
    barrier_after_queue: Option<(RequestId, Intent)>,
    next_id: u64,
    closed: bool,
}

pub struct CommandQueue {
    state: Mutex<State>,
    ready: Condvar,
    space: Condvar,
}

impl CommandQueue {
    pub(super) fn new() -> Self {
        Self {
            state: Mutex::new(State::default()),
            ready: Condvar::new(),
            space: Condvar::new(),
        }
    }

    pub(super) fn send(&self, intent: Intent) -> Result<RequestId, SubmitError> {
        let mut state = self.state.lock().map_err(|_| SubmitError::Poisoned)?;
        if state.closed {
            return Err(SubmitError::Stopped);
        }
        let barrier = matches!(intent, Intent::Finalize(_) | Intent::Pause(_));
        let urgent = intent.is_urgent();
        if (urgent && state.urgent.is_some())
            || (state.barrier_after_queue.is_some() && !urgent)
            || (!urgent && !barrier && state.normal.len() >= NORMAL_CAPACITY)
        {
            return Err(SubmitError::Busy);
        }
        state.next_id = state.next_id.checked_add(1).ok_or(SubmitError::Stopped)?;
        let id = RequestId(state.next_id);
        if matches!(intent, Intent::Stop(_) | Intent::Backgrounded(_)) {
            state
                .normal
                .retain(|(_, queued)| !matches!(queued, Intent::Audio { .. } | Intent::Start(_)));
            state.barrier_after_queue = None;
        }
        if barrier {
            state.barrier_after_queue = Some((id, intent));
        } else if urgent {
            state.urgent = Some((id, intent));
        } else {
            state.normal.push_back((id, intent));
        }
        let wake_audio = barrier || urgent;
        drop(state);
        self.ready.notify_one();
        if wake_audio {
            self.space.notify_all();
        }
        Ok(id)
    }

    /// Lossless audio submission from a non-real-time dispatcher. Unlike UI commands,
    /// PCM waits for queue space instead of being rejected when the decoder is briefly busy.
    pub(super) fn send_audio(
        &self,
        generation: u64,
        pcm: Vec<f32>,
    ) -> Result<RequestId, SubmitError> {
        let mut state = self.state.lock().map_err(|_| SubmitError::Poisoned)?;
        loop {
            if state.closed {
                return Err(SubmitError::Stopped);
            }
            if state.urgent.is_some() || state.barrier_after_queue.is_some() {
                return Err(SubmitError::Busy);
            }
            if state.normal.len() < NORMAL_CAPACITY {
                state.next_id = state.next_id.checked_add(1).ok_or(SubmitError::Stopped)?;
                let id = RequestId(state.next_id);
                state
                    .normal
                    .push_back((id, Intent::Audio { generation, pcm }));
                drop(state);
                self.ready.notify_one();
                return Ok(id);
            }
            state = self.space.wait(state).map_err(|_| SubmitError::Poisoned)?;
        }
    }

    pub(super) fn recv(&self) -> Option<(RequestId, Intent)> {
        let mut state = self.state.lock().ok()?;
        loop {
            if state.closed {
                return None;
            }
            if let Some(item) = state.urgent.take() {
                return Some(item);
            }
            if let Some(item) = state.normal.pop_front() {
                drop(state);
                self.space.notify_one();
                return Some(item);
            }
            if let Some(item) = state.barrier_after_queue.take() {
                return Some(item);
            }
            state = self.ready.wait(state).ok()?;
        }
    }

    pub(super) fn close(&self) {
        if let Ok(mut state) = self.state.lock() {
            state.closed = true;
            state.urgent = None;
            state.barrier_after_queue = None;
            state.normal.clear();
        }
        self.ready.notify_all();
        self.space.notify_all();
    }
}

#[cfg(test)]
mod tests {
    use super::{CommandQueue, SubmitError};
    use iris_live_stt_application::Intent;
    use iris_live_stt_domain::Owner;

    fn sample_value(sample: usize) -> f32 {
        f32::from(u16::try_from(sample).unwrap_or_default())
    }

    #[test]
    fn finalization_drains_previously_accepted_audio_before_closing() -> Result<(), SubmitError> {
        let queue = CommandQueue::new();
        for sample in [0.1, 0.2, 0.3] {
            queue.send(Intent::Audio {
                generation: 1,
                pcm: vec![sample],
            })?;
        }
        queue.send(Intent::Finalize(Owner::VoiceKeyboard))?;
        assert_eq!(
            queue.send(Intent::Audio {
                generation: 1,
                pcm: vec![0.4]
            }),
            Err(SubmitError::Busy)
        );
        for expected in [0.1, 0.2, 0.3] {
            let item = queue.recv().ok_or(SubmitError::Stopped)?;
            assert!(matches!(item.1, Intent::Audio { pcm, .. } if pcm == vec![expected]));
        }
        assert!(matches!(
            queue.recv().ok_or(SubmitError::Stopped)?.1,
            Intent::Finalize(Owner::VoiceKeyboard)
        ));
        queue.close();
        Ok(())
    }

    #[test]
    fn audio_sender_waits_for_space_and_preserves_fifo_order() -> Result<(), SubmitError> {
        use std::{sync::mpsc, thread, time::Duration};

        let queue = std::sync::Arc::new(CommandQueue::new());
        for sample in 0..super::NORMAL_CAPACITY {
            queue.send(Intent::Audio {
                generation: 1,
                pcm: vec![sample_value(sample)],
            })?;
        }
        let (started_tx, started_rx) = mpsc::channel();
        let (result_tx, result_rx) = mpsc::channel();
        let producer_queue = std::sync::Arc::clone(&queue);
        let producer = thread::spawn(move || {
            let _ = started_tx.send(());
            let result = producer_queue.send_audio(1, vec![999.0]);
            let _ = result_tx.send(result);
        });
        started_rx
            .recv_timeout(Duration::from_secs(1))
            .map_err(|_| SubmitError::Stopped)?;
        assert!(
            result_rx.try_recv().is_err(),
            "full queue must apply backpressure"
        );
        for sample in 0..super::NORMAL_CAPACITY {
            let item = queue.recv().ok_or(SubmitError::Stopped)?;
            assert!(
                matches!(item.1, Intent::Audio { pcm, .. } if pcm == vec![sample_value(sample)])
            );
            if sample == 0 {
                let accepted = result_rx
                    .recv_timeout(Duration::from_secs(1))
                    .map_err(|_| SubmitError::Stopped)?
                    .map_err(|_| SubmitError::Busy)?;
                assert!(accepted.0 > 0);
            }
        }
        let last = queue.recv().ok_or(SubmitError::Stopped)?;
        assert!(matches!(last.1, Intent::Audio { pcm, .. } if pcm == vec![999.0]));
        producer.join().map_err(|_| SubmitError::Stopped)?;
        queue.close();
        Ok(())
    }

    #[test]
    fn finalize_wakes_blocked_audio_producer_and_remains_after_accepted_pcm()
    -> Result<(), SubmitError> {
        use std::{sync::mpsc, thread, time::Duration};

        let queue = std::sync::Arc::new(CommandQueue::new());
        for sample in 0..super::NORMAL_CAPACITY {
            queue.send(Intent::Audio {
                generation: 1,
                pcm: vec![sample_value(sample)],
            })?;
        }
        let (started_tx, started_rx) = mpsc::channel();
        let (result_tx, result_rx) = mpsc::channel();
        let producer_queue = std::sync::Arc::clone(&queue);
        let producer = thread::spawn(move || {
            let _ = started_tx.send(());
            let _ = result_tx.send(producer_queue.send_audio(1, vec![999.0]));
        });
        started_rx
            .recv_timeout(Duration::from_secs(1))
            .map_err(|_| SubmitError::Stopped)?;
        queue.send(Intent::Finalize(Owner::VoiceKeyboard))?;
        assert_eq!(
            result_rx
                .recv_timeout(Duration::from_secs(1))
                .map_err(|_| SubmitError::Stopped)?,
            Err(SubmitError::Busy)
        );
        for sample in 0..super::NORMAL_CAPACITY {
            let item = queue.recv().ok_or(SubmitError::Stopped)?;
            assert!(
                matches!(item.1, Intent::Audio { pcm, .. } if pcm == vec![sample_value(sample)])
            );
        }
        assert!(matches!(
            queue.recv().ok_or(SubmitError::Stopped)?.1,
            Intent::Finalize(Owner::VoiceKeyboard)
        ));
        producer.join().map_err(|_| SubmitError::Stopped)?;
        queue.close();
        Ok(())
    }

    #[test]
    fn pause_is_ordered_after_accepted_pcm_and_wakes_blocked_producers() -> Result<(), SubmitError>
    {
        use std::{sync::mpsc, thread, time::Duration};

        let queue = std::sync::Arc::new(CommandQueue::new());
        for sample in 0..super::NORMAL_CAPACITY {
            queue.send(Intent::Audio {
                generation: 1,
                pcm: vec![sample_value(sample)],
            })?;
        }
        let (started_tx, started_rx) = mpsc::channel();
        let (result_tx, result_rx) = mpsc::channel();
        let producer_queue = std::sync::Arc::clone(&queue);
        let producer = thread::spawn(move || {
            let _ = started_tx.send(());
            let _ = result_tx.send(producer_queue.send_audio(1, vec![999.0]));
        });
        started_rx
            .recv_timeout(Duration::from_secs(1))
            .map_err(|_| SubmitError::Stopped)?;
        queue.send(Intent::Pause(Owner::VoiceKeyboard))?;
        assert_eq!(
            result_rx
                .recv_timeout(Duration::from_secs(1))
                .map_err(|_| SubmitError::Stopped)?,
            Err(SubmitError::Busy)
        );
        for sample in 0..super::NORMAL_CAPACITY {
            let item = queue.recv().ok_or(SubmitError::Stopped)?;
            assert!(
                matches!(item.1, Intent::Audio { pcm, .. } if pcm == vec![sample_value(sample)])
            );
        }
        assert!(matches!(
            queue.recv().ok_or(SubmitError::Stopped)?.1,
            Intent::Pause(Owner::VoiceKeyboard)
        ));
        producer.join().map_err(|_| SubmitError::Stopped)?;
        queue.close();
        Ok(())
    }

    #[test]
    fn emergency_stop_can_override_pending_finalization() -> Result<(), SubmitError> {
        let queue = CommandQueue::new();
        queue.send(Intent::Audio {
            generation: 1,
            pcm: vec![1.0],
        })?;
        queue.send(Intent::Finalize(Owner::VoiceKeyboard))?;
        queue.send(Intent::Stop(Owner::VoiceKeyboard))?;
        assert!(matches!(
            queue.recv().ok_or(SubmitError::Stopped)?.1,
            Intent::Stop(Owner::VoiceKeyboard)
        ));
        queue.close();
        Ok(())
    }

    #[test]
    fn stop_uses_reserved_slot_even_when_audio_queue_is_full() -> Result<(), SubmitError> {
        let queue = CommandQueue::new();
        for _ in 0..super::NORMAL_CAPACITY {
            queue.send(Intent::Audio {
                generation: 0,
                pcm: vec![0.0],
            })?;
        }
        assert_eq!(queue.send(Intent::RefreshModels), Err(SubmitError::Busy));
        queue.send(Intent::Stop(Owner::VoiceKeyboard))?;
        let first = queue.recv().ok_or(SubmitError::Stopped)?;
        assert!(matches!(first.1, Intent::Stop(Owner::VoiceKeyboard)));
        queue.close();
        assert!(queue.recv().is_none());
        Ok(())
    }
}
