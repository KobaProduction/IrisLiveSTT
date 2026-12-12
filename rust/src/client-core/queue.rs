use iris_live_stt_application::{Intent, RequestId, SubmitError};
use std::{
    collections::VecDeque,
    sync::{Condvar, Mutex},
};

// 64 * 80 ms ~= 5.12 seconds, matching the prior buffered audio budget
// despite smaller low-latency resampler packets. Stop is always urgent.
const NORMAL_CAPACITY: usize = 64;

#[derive(Default)]
struct State {
    normal: VecDeque<(RequestId, Intent)>,
    urgent: Option<(RequestId, Intent)>,
    finalize_after_queue: Option<(RequestId, Intent)>,
    next_id: u64,
    closed: bool,
}

pub struct CommandQueue {
    state: Mutex<State>,
    ready: Condvar,
}

impl CommandQueue {
    pub(super) fn new() -> Self {
        Self {
            state: Mutex::new(State::default()),
            ready: Condvar::new(),
        }
    }

    pub(super) fn send(&self, intent: Intent) -> Result<RequestId, SubmitError> {
        let mut state = self.state.lock().map_err(|_| SubmitError::Poisoned)?;
        if state.closed {
            return Err(SubmitError::Stopped);
        }
        let finalize = matches!(intent, Intent::Finalize(_));
        if (intent.is_urgent() && state.urgent.is_some())
            || (state.finalize_after_queue.is_some() && !intent.is_urgent())
            || (!intent.is_urgent() && !finalize && state.normal.len() >= NORMAL_CAPACITY)
        {
            return Err(SubmitError::Busy);
        }
        state.next_id = state.next_id.checked_add(1).ok_or(SubmitError::Stopped)?;
        let id = RequestId(state.next_id);
        if matches!(intent, Intent::Stop(_) | Intent::Backgrounded(_)) {
            state
                .normal
                .retain(|(_, queued)| !matches!(queued, Intent::Audio { .. } | Intent::Start(_)));
            state.finalize_after_queue = None;
        }
        if finalize {
            state.finalize_after_queue = Some((id, intent));
        } else if intent.is_urgent() {
            state.urgent = Some((id, intent));
        } else {
            state.normal.push_back((id, intent));
        }
        drop(state);
        self.ready.notify_one();
        Ok(id)
    }

    pub(super) fn recv(&self) -> Option<(RequestId, Intent)> {
        let mut state = self.state.lock().ok()?;
        loop {
            if state.closed {
                return None;
            }
            if let Some(item) = state
                .urgent
                .take()
                .or_else(|| state.normal.pop_front())
                .or_else(|| state.finalize_after_queue.take())
            {
                return Some(item);
            }
            state = self.ready.wait(state).ok()?;
        }
    }

    pub(super) fn close(&self) {
        if let Ok(mut state) = self.state.lock() {
            state.closed = true;
            state.urgent = None;
            state.finalize_after_queue = None;
            state.normal.clear();
        }
        self.ready.notify_all();
    }
}

#[cfg(test)]
mod tests {
    use super::{CommandQueue, SubmitError};
    use iris_live_stt_application::Intent;
    use iris_live_stt_domain::Owner;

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
