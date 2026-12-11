//! Own the external editor's COM/UIA objects and live provisional text on one
//! dedicated Windows thread. The eframe/OSD loop never blocks on a host editor.
use crate::focused_input::EditorTarget;
use eframe::egui;
use iris_live_stt_domain::transcript::Transcript;
use std::{
    sync::mpsc::{self, Receiver, SyncSender, TrySendError},
    thread,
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
    },
    Release,
}

pub enum Event {
    Acquired,
    Ignored,
    Delivered(u64),
    Failed(String),
}

pub struct InputWriter {
    commands: SyncSender<Command>,
    pub events: Receiver<Event>,
}

impl InputWriter {
    pub fn spawn(ctx: egui::Context) -> Result<Self, String> {
        let (commands, requests) = mpsc::sync_channel(2);
        let (events_tx, events) = mpsc::channel();
        thread::Builder::new()
            .name("iris-editor-input".into())
            .spawn(move || run(requests, events_tx, ctx))
            .map_err(|error| error.to_string())?;
        Ok(Self { commands, events })
    }

    /// A bounded queue coalesces interim ASR updates; the latest snapshot
    /// is retried by DesktopApp if this queue is temporarily full.
    pub fn offer(&self, command: Command) -> Result<bool, String> {
        match self.commands.try_send(command) {
            Ok(()) => Ok(true),
            Err(TrySendError::Full(_)) => Ok(false),
            Err(TrySendError::Disconnected(_)) => Err("Editor input worker stopped".into()),
        }
    }
}

fn run(requests: Receiver<Command>, results: mpsc::Sender<Event>, ctx: egui::Context) {
    let mut target = None;
    let mut cursor = Cursor::default();
    while let Ok(command) = requests.recv() {
        let event = match command {
            Command::Acquire {
                committed,
                generation,
            } => match EditorTarget::capture() {
                Ok(Some(editor)) => {
                    let live = editor.supports_live_preview();
                    cursor.begin(&committed, generation, live);
                    target = Some(editor);
                    Event::Acquired
                }
                Ok(None) => Event::Ignored,
                Err(error) => Event::Failed(error),
            },
            Command::Update {
                committed,
                partial,
                generation,
                revision,
            } => {
                if let Some(editor) = target.as_ref() {
                    let result = cursor
                        .plan(&committed, &partial, generation)
                        .and_then(|next| {
                            if next.previous != next.replacement {
                                editor.replace_owned(&next.previous, &next.replacement)?;
                            }
                            cursor.commit(next);
                            Ok(())
                        });
                    match result {
                        Ok(()) => Event::Delivered(revision),
                        Err(error) => {
                            // Fail closed after a potentially partial keyboard injection:
                            // never repeat an unknown number of already delivered keys.
                            target = None;
                            Event::Failed(error)
                        }
                    }
                } else {
                    Event::Ignored
                }
            }
            Command::Release => {
                target = None;
                continue;
            }
        };
        if results.send(event).is_err() {
            break;
        }
        ctx.request_repaint();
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
    use super::Cursor;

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
