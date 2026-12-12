//! Own the external editor's COM/UIA objects and live provisional text on one
//! dedicated Windows thread. The eframe/OSD loop never blocks on a host editor.
use crate::focused_input::{EditFailure, EditorTarget};
use eframe::egui;
use iris_live_stt_domain::transcript::Transcript;
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, SyncSender, TrySendError},
    },
    thread,
    time::{Duration, Instant},
};

pub enum Command {
    Acquire {
        committed: String,
        generation: u64,
    },
    Update {
        committed: String,
        partial: String,
        generation: u64,
        revision: u64,
        queued_at: Instant,
    },
    Release,
}

pub enum Event {
    Acquired,
    Ignored,
    Delivered { revision: u64, latency: Duration },
    Retry(String),
    Failed(String),
}

pub struct InputWriter {
    commands: SyncSender<Command>,
    pub events: Receiver<Event>,
    enabled: Arc<AtomicBool>,
}

impl InputWriter {
    pub fn spawn(ctx: egui::Context) -> Result<Self, String> {
        let (commands, requests) = mpsc::sync_channel(2);
        let (events_tx, events) = mpsc::channel();
        let enabled = Arc::new(AtomicBool::new(false));
        let worker_enabled = Arc::clone(&enabled);
        thread::Builder::new()
            .name("iris-editor-input".into())
            .spawn(move || run(&requests, &events_tx, &ctx, &worker_enabled))
            .map_err(|error| error.to_string())?;
        Ok(Self {
            commands,
            events,
            enabled,
        })
    }

    /// A bounded queue coalesces queued interim revisions without blocking
    /// the UI. The latest snapshot is retried if the worker is occupied.
    pub fn offer(&self, command: Command) -> Result<bool, String> {
        match self.commands.try_send(command) {
            Ok(()) => Ok(true),
            Err(TrySendError::Full(_)) => Ok(false),
            Err(TrySendError::Disconnected(_)) => Err("Editor input worker stopped".into()),
        }
    }

    /// Immediately prohibit any queued stale text from a closed session.
    pub fn release(&self) {
        self.enabled.store(false, Ordering::Release);
        let _ = self.commands.try_send(Command::Release);
    }
}

fn run(
    requests: &Receiver<Command>,
    results: &mpsc::Sender<Event>,
    ctx: &egui::Context,
    enabled: &AtomicBool,
) {
    let mut target = None;
    let mut cursor = Cursor::default();
    let mut deferred = None;
    let mut failed_checks = 0u8;
    while let Some(next) = deferred.take().or_else(|| requests.recv().ok()) {
        let command = coalesce(next, requests, &mut deferred);
        let event = match command {
            Command::Acquire {
                committed,
                generation,
            } => {
                let acquired = EditorTarget::capture();
                match acquired {
                    Ok(Some(editor)) => {
                        cursor.begin(&committed, generation, editor.supports_live_preview());
                        target = Some(editor);
                        enabled.store(true, Ordering::Release);
                        failed_checks = 0;
                        Some(Event::Acquired)
                    }
                    Ok(None) => Some(Event::Ignored),
                    Err(error) => Some(Event::Failed(error)),
                }
            }
            Command::Update {
                committed,
                partial,
                generation,
                revision,
                queued_at,
            } => update_editor(
                &mut target,
                &mut cursor,
                enabled,
                &mut failed_checks,
                (&committed, &partial, generation),
                (revision, queued_at),
            ),
            Command::Release => {
                target = None;
                enabled.store(false, Ordering::Release);
                None
            }
        };
        if let Some(event) = event {
            if results.send(event).is_err() {
                break;
            }
            ctx.request_repaint();
        }
    }
}

fn coalesce(
    first: Command,
    requests: &Receiver<Command>,
    deferred: &mut Option<Command>,
) -> Command {
    if !matches!(first, Command::Update { .. }) {
        return first;
    }
    let mut newest = first;
    while let Ok(next) = requests.try_recv() {
        if matches!(next, Command::Update { .. }) {
            newest = next;
        } else {
            *deferred = Some(next);
            break;
        }
    }
    newest
}

fn update_editor(
    target: &mut Option<EditorTarget>,
    cursor: &mut Cursor,
    enabled: &AtomicBool,
    failed_checks: &mut u8,
    speech: (&str, &str, u64),
    event: (u64, Instant),
) -> Option<Event> {
    if !enabled.load(Ordering::Acquire) {
        return None;
    }
    let editor = target.as_ref()?;
    let (committed, partial, generation) = speech;
    let result = cursor
        .plan(committed, partial, generation)
        .map_err(EditFailure::Validation)
        .and_then(|next| {
            if next.previous != next.replacement {
                editor.replace_owned(&next.previous, &next.replacement)?;
            }
            cursor.commit(next);
            Ok(())
        });
    match result {
        Ok(()) => {
            *failed_checks = 0;
            Some(Event::Delivered {
                revision: event.0,
                latency: event.1.elapsed(),
            })
        }
        Err(EditFailure::Validation(problem)) if *failed_checks < 2 => {
            *failed_checks += 1;
            Some(Event::Retry(problem))
        }
        Err(EditFailure::Validation(problem) | EditFailure::Injection(problem)) => {
            enabled.store(false, Ordering::Release);
            *target = None;
            Some(Event::Failed(problem))
        }
    }
}

#[derive(Default)]
struct Cursor {
    baseline: String,
    committed: String,
    visible_final: String,
    provisional: String,
    generation: u64,
    live: bool,
}

struct Plan {
    previous: String,
    replacement: String,
    next_committed: String,
    next_visible_final: String,
    next_provisional: String,
}

impl Cursor {
    fn begin(&mut self, committed: &str, generation: u64, live: bool) {
        committed.clone_into(&mut self.baseline);
        committed.clone_into(&mut self.committed);
        self.visible_final.clear();
        self.provisional.clear();
        self.generation = generation;
        self.live = live;
    }

    fn plan(&self, committed: &str, partial: &str, generation: u64) -> Result<Plan, String> {
        if self.generation != generation || !committed.starts_with(&self.committed) {
            return Err("ASR segment changed while writing to an external editor".into());
        }
        let since_start = committed
            .strip_prefix(&self.baseline)
            .ok_or("Speech history changed during external dictation")?;
        // The global transcript inserts a separator against earlier sessions.
        // That separator is NOT part of the newly selected external editor.
        let visible = if self.baseline.is_empty() {
            since_start
        } else {
            since_start.strip_prefix(' ').unwrap_or(since_start)
        };
        let finalized = visible
            .strip_prefix(&self.visible_final)
            .ok_or("Speech transcript was rewritten during external dictation")?;
        let next_provisional = if self.live {
            Transcript::inline_partial_after(visible, partial)
        } else {
            String::new()
        };
        Ok(Plan {
            previous: self.provisional.clone(),
            replacement: format!("{finalized}{next_provisional}"),
            next_committed: committed.to_owned(),
            next_visible_final: visible.to_owned(),
            next_provisional,
        })
    }

    fn commit(&mut self, plan: Plan) {
        self.committed = plan.next_committed;
        self.visible_final = plan.next_visible_final;
        self.provisional = plan.next_provisional;
    }
}

#[cfg(test)]
mod tests {
    use super::{Command, Cursor, coalesce};
    use std::{sync::mpsc, time::Instant};

    #[test]
    fn coalescing_retains_only_latest_hypothesis_without_skipping_stop() -> Result<(), String> {
        let (sender, requests) = mpsc::channel();
        for revision in [1, 2, 3] {
            sender
                .send(Command::Update {
                    committed: String::new(),
                    partial: format!("text{revision}"),
                    generation: 1,
                    revision,
                    queued_at: Instant::now(),
                })
                .map_err(|error| error.to_string())?;
        }
        sender
            .send(Command::Release)
            .map_err(|error| error.to_string())?;
        let first = requests.recv().map_err(|error| error.to_string())?;
        let mut pending = None;
        let newest = coalesce(first, &requests, &mut pending);
        assert!(matches!(newest, Command::Update { revision: 3, .. }));
        assert!(matches!(pending, Some(Command::Release)));
        Ok(())
    }

    #[test]
    fn text_appears_in_editor_before_finalization_without_duplication() -> Result<(), String> {
        let mut cursor = Cursor::default();
        cursor.begin("", 0, true);
        let first = cursor.plan("", "при", 0)?;
        assert_eq!((&*first.previous, &*first.replacement), ("", "при"));
        cursor.commit(first);
        let corrected = cursor.plan("", "привет", 0)?;
        assert_eq!(
            (&*corrected.previous, &*corrected.replacement),
            ("при", "привет")
        );
        cursor.commit(corrected);
        let final_result = cursor.plan("Привет", "", 0)?;
        assert_eq!(
            (&*final_result.previous, &*final_result.replacement),
            ("привет", "Привет")
        );
        cursor.commit(final_result);
        let next = cursor.plan("Привет", "мир", 0)?;
        assert_eq!((&*next.previous, &*next.replacement), ("", " мир"));
        cursor.commit(next);
        let finalized = cursor.plan("Привет мир", "", 0)?;
        assert_eq!(
            (&*finalized.previous, &*finalized.replacement),
            (" мир", " мир")
        );
        cursor.commit(finalized);
        let duplicate = cursor.plan("Привет мир", "", 0)?;
        assert_eq!(duplicate.previous, duplicate.replacement);
        Ok(())
    }

    #[test]
    fn previous_session_history_never_leaks_into_new_editor() -> Result<(), String> {
        let mut cursor = Cursor::default();
        cursor.begin("historical words", 7, true);
        let preview = cursor.plan("historical words", "привет", 7)?;
        assert_eq!(preview.replacement, "привет");
        cursor.commit(preview);
        let final_text = cursor.plan("historical words привет", "", 7)?;
        assert_eq!(final_text.previous, "привет");
        assert_eq!(final_text.replacement, "привет");
        cursor.commit(final_text);
        let next = cursor.plan("historical words привет", "мир", 7)?;
        assert_eq!(next.replacement, " мир");
        Ok(())
    }

    #[test]
    fn unsupported_editor_receives_only_finalized_text() -> Result<(), String> {
        let mut cursor = Cursor::default();
        cursor.begin("old", 4, false);
        let draft = cursor.plan("old", "new", 4)?;
        assert_eq!(draft.replacement, "");
        cursor.commit(draft);
        let final_text = cursor.plan("old new", "", 4)?;
        assert_eq!(final_text.replacement, "new");
        assert!(cursor.plan("reset", "", 4).is_err());
        assert!(cursor.plan("old", "", 5).is_err());
        Ok(())
    }
}
