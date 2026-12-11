//! Derive available actions without querying the decoder from the UI.
use crate::Key;
use iris_live_stt_application::{Intent, Snapshot};
use iris_live_stt_domain::{Owner, Phase};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Default)]
pub enum Screen {
    #[default]
    Home,
    Models,
    Settings,
    About,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Action {
    pub label: Key,
    pub enabled: bool,
}

#[must_use]
pub fn primary_action(snapshot: &Snapshot) -> (Action, Option<Intent>) {
    match snapshot.phase {
        Phase::Idle => (
            Action {
                label: Key::Record,
                enabled: snapshot.selected_model.is_some(),
            },
            snapshot
                .selected_model
                .as_ref()
                .map(|_| Intent::Start(Owner::ActivityLive)),
        ),
        Phase::Capturing(owner) => (
            Action {
                label: Key::Pause,
                enabled: true,
            },
            Some(Intent::Pause(owner)),
        ),
        Phase::Paused(owner) => (
            Action {
                label: Key::Resume,
                enabled: true,
            },
            Some(Intent::Resume(owner)),
        ),
        Phase::Releasing(_) => (
            Action {
                label: Key::Stop,
                enabled: false,
            },
            None,
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::{Key, primary_action};
    use iris_live_stt_application::Snapshot;
    use iris_live_stt_domain::{Phase, settings::Settings, transcript::Transcript};

    #[test]
    fn disabled_start_is_truthful_before_a_model_is_loaded() {
        let snapshot = Snapshot {
            revision: 0,
            phase: Phase::Idle,
            selected_model: None,
            models: Vec::new(),
            transcript: Transcript::default(),
            settings: Settings::default(),
            last_error: None,
        };
        let (action, command) = primary_action(&snapshot);
        assert_eq!(action.label, Key::Record);
        assert!(!action.enabled);
        assert!(command.is_none());
    }
}
