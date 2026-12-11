//! Native tinyasr decoder owned by a dedicated model thread.
//! No unsafe self-referential `Session<'m>` storage: each session borrows a
//! model only for the lifetime of the worker's inner receive loop.
use crate::model_directory::ModelDirectory;
use iris_live_stt_application::{ModelDescriptor, PortError, SpeechEvent, SpeechPort};
use iris_live_stt_domain::language::{LanguageSelection, LanguageTag};
use std::{
    sync::mpsc::{self, Receiver, Sender, SyncSender},
    thread::{self, JoinHandle},
};
use tinyasr::{Event, Files, Models, Options, Session, Word};

type EventsResult = Result<Vec<SpeechEvent>, PortError>;
type LanguagesResult = Result<Vec<LanguageTag>, PortError>;

enum Request {
    Languages(String, Sender<LanguagesResult>),
    Start(String, LanguageSelection, Sender<Result<(), PortError>>),
    Push(Vec<f32>, Sender<EventsResult>),
    Finish(Sender<EventsResult>),
    Clear(Sender<Result<(), PortError>>),
    Shutdown,
}

struct Loaded {
    name: String,
    models: Models,
}

pub struct NativeRecognizer {
    directory: ModelDirectory,
    sender: Option<SyncSender<Request>>,
    worker: Option<JoinHandle<()>>,
}

impl NativeRecognizer {
    /// A lazily loaded model is always created and consumed on this thread.
    ///
    /// # Errors
    /// Returns an error when the decoder thread cannot be spawned.
    pub fn new(directory: ModelDirectory) -> Result<Self, PortError> {
        let (sender, receiver) = mpsc::sync_channel(8);
        let root = directory.clone();
        let worker = thread::Builder::new()
            .name("iris-live-stt-asr".into())
            .spawn(move || worker_loop(&root, &receiver))
            .map_err(|error| PortError::new(error.to_string()))?;
        Ok(Self {
            directory,
            sender: Some(sender),
            worker: Some(worker),
        })
    }

    fn send<T>(
        &self,
        message: impl FnOnce(Sender<Result<T, PortError>>) -> Request,
    ) -> Result<T, PortError> {
        let (reply, result) = mpsc::channel();
        self.sender
            .as_ref()
            .ok_or_else(|| PortError::new("Decoder thread already closed"))?
            .send(message(reply))
            .map_err(|error| PortError::new(error.to_string()))?;
        result
            .recv()
            .map_err(|error| PortError::new(error.to_string()))?
    }
}

impl SpeechPort for NativeRecognizer {
    fn models(&self) -> Result<Vec<ModelDescriptor>, PortError> {
        self.directory.list()
    }

    fn languages(&self, name: &str) -> LanguagesResult {
        self.send(|reply| Request::Languages(name.to_owned(), reply))
    }

    fn start(&mut self, model: &str, languages: &LanguageSelection) -> Result<(), PortError> {
        self.send(|reply| Request::Start(model.to_owned(), languages.clone(), reply))
    }

    fn push(&mut self, pcm: &[f32]) -> EventsResult {
        self.send(|reply| Request::Push(pcm.to_vec(), reply))
    }

    fn finish(&mut self) -> EventsResult {
        self.send(Request::Finish)
    }

    fn clear_segment(&mut self) -> Result<(), PortError> {
        self.send(Request::Clear)
    }
}

impl Drop for NativeRecognizer {
    fn drop(&mut self) {
        if let Some(sender) = self.sender.take() {
            let _ = sender.try_send(Request::Shutdown);
            drop(sender);
        }
        // If a bounded queue is full, dropping the sender closes the channel.
        // No detached worker ever shares a native handle with another thread.
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

fn worker_loop(directory: &ModelDirectory, receiver: &Receiver<Request>) {
    let mut loaded: Option<Loaded> = None;
    while let Ok(request) = receiver.recv() {
        match request {
            Request::Languages(name, reply) => {
                let result = ensure_model(&mut loaded, directory, &name).and_then(model_languages);
                let _ = reply.send(result);
            }
            Request::Start(name, policy, reply) => {
                let result = ensure_model(&mut loaded, directory, &name)
                    .and_then(|model| selected_languages(model, &policy));
                match result {
                    Ok(languages) => {
                        let _ = reply.send(Ok(()));
                        if let Some(model) = loaded.as_ref()
                            && !session_loop(receiver, &model.models, &languages)
                        {
                            break;
                        }
                    }
                    Err(error) => {
                        let _ = reply.send(Err(error));
                    }
                }
            }
            Request::Finish(reply) => {
                let _ = reply.send(Ok(Vec::new()));
            }
            Request::Push(_, reply) => {
                let _ = reply.send(Err(PortError::new("No active ASR")));
            }
            Request::Clear(reply) => {
                let _ = reply.send(Err(PortError::new("No active ASR")));
            }
            Request::Shutdown => break,
        }
    }
}

fn ensure_model<'a>(
    cache: &'a mut Option<Loaded>,
    root: &ModelDirectory,
    name: &str,
) -> Result<&'a Models, PortError> {
    if cache.as_ref().is_none_or(|loaded| loaded.name != name) {
        let (asr, vad) = root.read(name)?;
        let models = Models::load(Files {
            asr: &asr,
            vad: &vad,
        })
        .map_err(PortError::new)?;
        *cache = Some(Loaded {
            name: name.to_owned(),
            models,
        });
    }
    cache
        .as_ref()
        .map(|loaded| &loaded.models)
        .ok_or_else(|| PortError::new("Decoder failed to retain model"))
}

fn model_languages(model: &Models) -> LanguagesResult {
    model
        .langs()
        .into_iter()
        .map(|tag| {
            LanguageTag::parse(tag)
                .map_err(|error| PortError::new(format!("Model language: {error:?}")))
        })
        .collect()
}

fn selected_languages(
    model: &Models,
    policy: &LanguageSelection,
) -> Result<Vec<String>, PortError> {
    let allowed = model_languages(model)?;
    let selected = match policy {
        LanguageSelection::Automatic => allowed,
        LanguageSelection::Manual(tags) => {
            LanguageSelection::manual(tags.clone(), &allowed)
                .map_err(|error| PortError::new(format!("Language selection: {error:?}")))?;
            tags.clone()
        }
    };
    Ok(selected
        .into_iter()
        .map(|lang| lang.as_str().to_owned())
        .collect())
}

fn session_loop(receiver: &Receiver<Request>, models: &Models, language_codes: &[String]) -> bool {
    let names: Vec<&str> = language_codes.iter().map(String::as_str).collect();
    let mut session = Session::new(models, &names, Options::default());
    while let Ok(request) = receiver.recv() {
        match request {
            Request::Push(samples, reply) => {
                let events = session.push(&samples);
                let _ = reply.send(convert(events));
            }
            Request::Finish(reply) => {
                let _ = reply.send(convert(session.finish()));
                return true;
            }
            Request::Clear(reply) => {
                // The old recognizer instance may hold an uncommitted tail.
                // Replace it without outputting that obsolete transcript.
                session = Session::new(models, &names, Options::default());
                let _ = reply.send(Ok(()));
            }
            Request::Languages(_, reply) => {
                let _ = reply.send(model_languages(models));
            }
            Request::Start(_, _, reply) => {
                let _ = reply.send(Err(PortError::new("One native decoder per session")));
            }
            Request::Shutdown => return false,
        }
    }
    false
}

fn convert(events: Vec<Event>) -> EventsResult {
    events
        .into_iter()
        .filter_map(|event| match event {
            Event::Commit(words) => Some(Ok(SpeechEvent::Final(words_text(&words)))),
            Event::Partial { open, tail } => {
                let mut text = words_text(&open);
                append_words(&mut text, &tail);
                Some(Ok(SpeechEvent::Partial(text)))
            }
            Event::Language(tag) => Some(
                LanguageTag::parse(&tag)
                    .map(SpeechEvent::Language)
                    .map_err(|error| {
                        PortError::new(format!("Invalid decoder language: {error:?}"))
                    }),
            ),
            Event::Eou { .. } => None,
        })
        .collect()
}

fn words_text(words: &[Word]) -> String {
    let mut result = String::new();
    append_words(&mut result, words);
    result
}

fn append_words(result: &mut String, words: &[Word]) {
    for word in words {
        if !result.is_empty() && !word.join {
            result.push(' ');
        }
        result.push_str(&word.text);
    }
}

#[cfg(test)]
mod tests {
    use super::{NativeRecognizer, convert};
    use crate::ModelDirectory;
    use iris_live_stt_application::{SpeechEvent, SpeechPort};
    use tinyasr::{Event, Word};

    #[test]
    fn mapped_decoder_words_respect_join_flags() -> Result<(), String> {
        let words = vec![
            Word {
                text: "hello".into(),
                start: 0.0,
                end: 0.3,
                join: false,
            },
            Word {
                text: "world".into(),
                start: 0.3,
                end: 0.5,
                join: false,
            },
            Word {
                text: "!".into(),
                start: 0.5,
                end: 0.6,
                join: true,
            },
        ];
        let events = convert(vec![Event::Commit(words)]).map_err(|error| error.detail)?;
        assert_eq!(events, vec![SpeechEvent::Final("hello world!".into())]);
        Ok(())
    }

    #[test]
    #[ignore = "requires locally verified pinned TZF3 models and Silero VAD"]
    fn verified_models_load_and_process_silent_audio() -> Result<(), String> {
        let folder = std::env::var_os("IRIS_MODEL_DIR")
            .ok_or("IRIS_MODEL_DIR must point to a verified models directory")?;
        let mut native =
            NativeRecognizer::new(ModelDirectory::new(folder)).map_err(|error| error.detail)?;
        let models = native.models().map_err(|error| error.detail)?;
        for name in ["en-ru-uk", "en-fa"] {
            if !models.iter().any(|model| model.id == name) {
                return Err(format!("Pinned pack missing from model catalogue: {name}"));
            }
        }
        let langs = native.languages("en-ru-uk").map_err(|error| error.detail)?;
        let tags: Vec<&str> = langs
            .iter()
            .map(iris_live_stt_domain::language::LanguageTag::as_str)
            .collect();
        if !["en", "ru", "uk"].iter().all(|tag| tags.contains(tag)) {
            return Err(format!("Unexpected EN/RU/UK model languages: {tags:?}"));
        }
        native
            .start(
                "en-ru-uk",
                &iris_live_stt_domain::language::LanguageSelection::Automatic,
            )
            .map_err(|error| error.detail)?;
        let silence = vec![0.0; 5_120];
        let _events = native.push(&silence).map_err(|error| error.detail)?;
        let _tail = native.finish().map_err(|error| error.detail)?;
        Ok(())
    }

    #[test]
    fn absent_decoder_pack_never_pretends_to_record() -> Result<(), String> {
        let mut native = NativeRecognizer::new(ModelDirectory::new("nonexistent-fixture"))
            .map_err(|error| error.detail)?;
        assert!(native.models().map_err(|error| error.detail)?.is_empty());
        assert!(
            native
                .start(
                    "missing",
                    &iris_live_stt_domain::language::LanguageSelection::default()
                )
                .is_err()
        );
        assert!(native.push(&[0.0; 320]).is_err());
        Ok(())
    }
}
