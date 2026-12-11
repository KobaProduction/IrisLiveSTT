use iris_live_stt_application::{Intent, RequestId, SubmitError};
use std::{
    collections::VecDeque,
    sync::{Condvar, Mutex},
};

const NORMAL_CAPACITY: usize = 16;

#[derive(Default)]
struct State {
    normal: VecDeque<(RequestId, Intent)>,
    urgent: Option<(RequestId, Intent)>,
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
        if (intent.is_urgent() && state.urgent.is_some())
            || (!intent.is_urgent() && state.normal.len() >= NORMAL_CAPACITY)
        {
            return Err(SubmitError::Busy);
        }
        state.next_id = state.next_id.checked_add(1).ok_or(SubmitError::Stopped)?;
        let id = RequestId(state.next_id);
        if matches!(intent, Intent::Stop(_) | Intent::Backgrounded(_)) {
            state
                .normal
                .retain(|(_, queued)| !matches!(queued, Intent::Audio { .. } | Intent::Start(_)));
        }
        if intent.is_urgent() {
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
            if let Some(item) = state.urgent.take().or_else(|| state.normal.pop_front()) {
                return Some(item);
            }
            state = self.ready.wait(state).ok()?;
        }
    }

    pub(super) fn close(&self) {
        if let Ok(mut state) = self.state.lock() {
            state.closed = true;
            state.urgent = None;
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
    fn stop_uses_reserved_slot_even_when_audio_queue_is_full() -> Result<(), SubmitError> {
        let queue = CommandQueue::new();
        for _ in 0..16 {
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
