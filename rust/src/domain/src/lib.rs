//! Platform-independent capture/session ownership contract for Iris Live STT.
//!
//! This is the first **non-integrated** Rust migration slice. The existing
//! Android engine and IME remain authoritative until the JNI adapter ships.
//! Follows Blazer's domain/application/platform separation, not its VPN types.
#![forbid(unsafe_code)]

pub mod language;
pub mod release;
pub mod settings;
pub mod transcript;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Owner {
    ActivityLive,
    ActivityNote,
    VoiceKeyboard,
    RecognitionService,
}

impl Owner {
    #[must_use]
    pub const fn ends_on_background(self) -> bool {
        matches!(self, Self::ActivityLive | Self::ActivityNote)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Default)]
pub enum Phase {
    #[default]
    Idle,
    Capturing(Owner),
    Paused(Owner),
    Releasing(Owner),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Command {
    Start(Owner),
    Pause(Owner),
    Resume(Owner),
    Stop(Owner),
    Backgrounded(Owner),
    Released(Owner),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Effect {
    BeginCapture(Owner),
    SuspendCapture(Owner),
    ResumeCapture(Owner),
    EndCapture(Owner),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Outcome {
    Applied,
    Queued,
    Rejected,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Transition {
    pub outcome: Outcome,
    pub effects: Vec<Effect>,
    pub revision: u64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Snapshot {
    pub phase: Phase,
    pub next_owner: Option<Owner>,
    pub revision: u64,
}

#[derive(Debug, Default)]
pub struct SessionCoordinator {
    phase: Phase,
    next_owner: Option<Owner>,
    revision: u64,
}

impl SessionCoordinator {
    #[must_use]
    pub const fn snapshot(&self) -> Snapshot {
        Snapshot {
            phase: self.phase,
            next_owner: self.next_owner,
            revision: self.revision,
        }
    }

    /// The effects are commands, **not** acknowledgements. Platform adapters
    /// must invoke `Released` only after the mic and native session are freed.
    /// A queued new owner never gets `BeginCapture` while release is pending.
    pub fn dispatch(&mut self, command: Command) -> Transition {
        let mut effects = Vec::new();
        let outcome = match (self.phase, command) {
            (Phase::Idle, Command::Start(owner)) => {
                self.phase = Phase::Capturing(owner);
                effects.push(Effect::BeginCapture(owner));
                Outcome::Applied
            }
            (Phase::Releasing(old), Command::Start(next))
                if old != next && self.next_owner.is_none() =>
            {
                self.next_owner = Some(next);
                Outcome::Queued
            }
            (Phase::Capturing(current), Command::Pause(owner)) if current == owner => {
                self.phase = Phase::Paused(owner);
                effects.push(Effect::SuspendCapture(owner));
                Outcome::Applied
            }
            (Phase::Paused(current), Command::Resume(owner)) if current == owner => {
                self.phase = Phase::Capturing(owner);
                effects.push(Effect::ResumeCapture(owner));
                Outcome::Applied
            }
            (Phase::Capturing(current) | Phase::Paused(current), Command::Stop(owner))
                if current == owner =>
            {
                self.phase = Phase::Releasing(owner);
                effects.push(Effect::EndCapture(owner));
                Outcome::Applied
            }
            (Phase::Capturing(current) | Phase::Paused(current), Command::Backgrounded(owner))
                if current == owner && owner.ends_on_background() =>
            {
                self.phase = Phase::Releasing(owner);
                effects.push(Effect::EndCapture(owner));
                Outcome::Applied
            }
            (Phase::Releasing(current), Command::Released(owner)) if current == owner => {
                if let Some(next) = self.next_owner.take() {
                    self.phase = Phase::Capturing(next);
                    effects.push(Effect::BeginCapture(next));
                } else {
                    self.phase = Phase::Idle;
                }
                Outcome::Applied
            }
            _ => Outcome::Rejected,
        };
        if matches!(outcome, Outcome::Applied | Outcome::Queued) {
            self.revision = self.revision.saturating_add(1);
        }
        Transition {
            outcome,
            effects,
            revision: self.revision,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn applied(transition: &Transition, effect: Effect) {
        assert_eq!(transition.outcome, Outcome::Applied);
        assert_eq!(transition.effects, [effect]);
    }

    #[test]
    fn activity_releases_native_session_before_voice_keyboard_starts() {
        let mut core = SessionCoordinator::default();
        applied(
            &core.dispatch(Command::Start(Owner::ActivityLive)),
            Effect::BeginCapture(Owner::ActivityLive),
        );
        assert_eq!(
            core.dispatch(Command::Start(Owner::VoiceKeyboard)).outcome,
            Outcome::Rejected
        );
        applied(
            &core.dispatch(Command::Backgrounded(Owner::ActivityLive)),
            Effect::EndCapture(Owner::ActivityLive),
        );
        let queued = core.dispatch(Command::Start(Owner::VoiceKeyboard));
        assert_eq!(queued.outcome, Outcome::Queued);
        assert!(queued.effects.is_empty());
        assert_eq!(core.snapshot().phase, Phase::Releasing(Owner::ActivityLive));
        assert_eq!(core.snapshot().next_owner, Some(Owner::VoiceKeyboard));
        applied(
            &core.dispatch(Command::Released(Owner::ActivityLive)),
            Effect::BeginCapture(Owner::VoiceKeyboard),
        );
        assert_eq!(
            core.snapshot().phase,
            Phase::Capturing(Owner::VoiceKeyboard)
        );
        applied(
            &core.dispatch(Command::Stop(Owner::VoiceKeyboard)),
            Effect::EndCapture(Owner::VoiceKeyboard),
        );
        assert_eq!(
            core.dispatch(Command::Released(Owner::VoiceKeyboard))
                .outcome,
            Outcome::Applied
        );
        assert_eq!(core.snapshot().phase, Phase::Idle);
    }

    #[test]
    fn pause_and_resume_preserve_ownership() {
        let mut core = SessionCoordinator::default();
        core.dispatch(Command::Start(Owner::VoiceKeyboard));
        applied(
            &core.dispatch(Command::Pause(Owner::VoiceKeyboard)),
            Effect::SuspendCapture(Owner::VoiceKeyboard),
        );
        assert_eq!(core.snapshot().phase, Phase::Paused(Owner::VoiceKeyboard));
        assert_eq!(
            core.dispatch(Command::Start(Owner::ActivityLive)).outcome,
            Outcome::Rejected
        );
        applied(
            &core.dispatch(Command::Resume(Owner::VoiceKeyboard)),
            Effect::ResumeCapture(Owner::VoiceKeyboard),
        );
        assert_eq!(
            core.snapshot().phase,
            Phase::Capturing(Owner::VoiceKeyboard)
        );
        assert_eq!(
            core.dispatch(Command::Backgrounded(Owner::VoiceKeyboard))
                .outcome,
            Outcome::Rejected
        );
    }

    #[test]
    fn wrong_owner_cannot_free_or_stop_current_capture() {
        let mut core = SessionCoordinator::default();
        core.dispatch(Command::Start(Owner::ActivityLive));
        let original = core.snapshot();
        assert_eq!(
            core.dispatch(Command::Stop(Owner::VoiceKeyboard)).outcome,
            Outcome::Rejected
        );
        assert_eq!(
            core.dispatch(Command::Released(Owner::VoiceKeyboard))
                .outcome,
            Outcome::Rejected
        );
        assert_eq!(core.snapshot(), original);
    }

    #[test]
    fn just_one_pending_owner_and_no_out_of_order_release() {
        let mut core = SessionCoordinator::default();
        core.dispatch(Command::Start(Owner::ActivityLive));
        core.dispatch(Command::Stop(Owner::ActivityLive));
        assert_eq!(
            core.dispatch(Command::Start(Owner::VoiceKeyboard)).outcome,
            Outcome::Queued
        );
        assert_eq!(
            core.dispatch(Command::Start(Owner::RecognitionService))
                .outcome,
            Outcome::Rejected
        );
        assert_eq!(
            core.dispatch(Command::Released(Owner::RecognitionService))
                .outcome,
            Outcome::Rejected
        );
        applied(
            &core.dispatch(Command::Released(Owner::ActivityLive)),
            Effect::BeginCapture(Owner::VoiceKeyboard),
        );
    }

    #[test]
    fn note_recorder_stops_on_activity_background() {
        let mut core = SessionCoordinator::default();
        core.dispatch(Command::Start(Owner::ActivityNote));
        applied(
            &core.dispatch(Command::Backgrounded(Owner::ActivityNote)),
            Effect::EndCapture(Owner::ActivityNote),
        );
        core.dispatch(Command::Released(Owner::ActivityNote));
        assert_eq!(core.snapshot().phase, Phase::Idle);
    }

    #[test]
    fn no_double_begin_or_double_release() {
        let mut core = SessionCoordinator::default();
        let first = core.dispatch(Command::Start(Owner::ActivityLive));
        assert_eq!(first.revision, 1);
        assert_eq!(
            core.dispatch(Command::Start(Owner::ActivityLive)).outcome,
            Outcome::Rejected
        );
        let second = core.dispatch(Command::Stop(Owner::ActivityLive));
        assert_eq!(second.revision, 2);
        assert_eq!(
            core.dispatch(Command::Stop(Owner::ActivityLive)).outcome,
            Outcome::Rejected
        );
        let third = core.dispatch(Command::Released(Owner::ActivityLive));
        assert_eq!(third.revision, 3);
        assert_eq!(
            core.dispatch(Command::Released(Owner::ActivityLive))
                .outcome,
            Outcome::Rejected
        );
    }
}
