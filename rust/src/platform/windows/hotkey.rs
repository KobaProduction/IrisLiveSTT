//! Global Iris voice controls. Main toggle ends and finalizes; pause is a
//! separate chord. This adapter does not inspect or log typed keys.
use eframe::egui;
use global_hotkey::{
    GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState,
    hotkey::{Code, HotKey, Modifiers},
};
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver},
    },
    thread::{self, JoinHandle},
    time::Duration,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum HotkeyAction {
    ToggleRecording,
    PauseResume,
}

pub const TOGGLE_LABEL: &str = "Ctrl+Alt+Space";
pub const PAUSE_LABEL: &str = "Ctrl+Alt+P";

pub struct HotkeyListener {
    pub events: Receiver<HotkeyAction>,
    manager: GlobalHotKeyManager,
    primary: HotKey,
    pause: Option<HotKey>,
    pub warning: Option<String>,
    stop: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
}

impl HotkeyListener {
    pub fn register(ctx: egui::Context) -> Result<Self, String> {
        // Both must be registered on the eframe event thread. No partial
        // registration may survive a failure of the second shortcut.
        let manager = GlobalHotKeyManager::new().map_err(|error| error.to_string())?;
        let modifiers = Some(Modifiers::CONTROL | Modifiers::ALT);
        let primary = HotKey::new(modifiers, Code::Space);
        let pause = HotKey::new(modifiers, Code::KeyP);
        manager
            .register(primary)
            .map_err(|error| error.to_string())?;
        // Pause must not disable the more important start/finish hotkey if
        // another application already owns its global chord.
        let (pause, warning) = match manager.register(pause) {
            Ok(()) => (Some(pause), None),
            Err(error) => (None, Some(format!("{PAUSE_LABEL} недоступен: {error}"))),
        };
        let (sender, events) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        let cancel = Arc::clone(&stop);
        let worker = thread::Builder::new()
            .name("iris-global-voice-hotkeys".into())
            .spawn(move || {
                while !cancel.load(Ordering::Acquire) {
                    if let Ok(event) =
                        GlobalHotKeyEvent::receiver().recv_timeout(Duration::from_millis(120))
                        && event.state == HotKeyState::Pressed
                        && let Some(action) =
                            classify_hotkey(event.id, primary.id(), pause.map(|key| key.id()))
                    {
                        if sender.send(action).is_err() {
                            break;
                        }
                        ctx.request_repaint();
                    }
                }
            });
        let worker = match worker {
            Ok(worker) => worker,
            Err(error) => {
                if let Some(pause) = pause {
                    let _ = manager.unregister(pause);
                }
                let _ = manager.unregister(primary);
                return Err(error.to_string());
            }
        };
        Ok(Self {
            events,
            manager,
            primary,
            pause,
            warning,
            stop,
            worker: Some(worker),
        })
    }
}

fn classify_hotkey(event: u32, primary: u32, pause: Option<u32>) -> Option<HotkeyAction> {
    if event == primary {
        Some(HotkeyAction::ToggleRecording)
    } else if pause == Some(event) {
        Some(HotkeyAction::PauseResume)
    } else {
        None
    }
}

impl Drop for HotkeyListener {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
        if let Some(pause) = self.pause {
            let _ = self.manager.unregister(pause);
        }
        let _ = self.manager.unregister(self.primary);
    }
}

#[cfg(test)]
mod tests {
    use super::{HotkeyAction, classify_hotkey};
    #[test]
    fn finishing_and_pausing_have_distinct_shortcut_actions() {
        assert_eq!(
            classify_hotkey(20, 20, Some(21)),
            Some(HotkeyAction::ToggleRecording)
        );
        assert_eq!(
            classify_hotkey(21, 20, Some(21)),
            Some(HotkeyAction::PauseResume)
        );
        assert_eq!(classify_hotkey(22, 20, Some(21)), None);
        assert_eq!(
            classify_hotkey(20, 20, None),
            Some(HotkeyAction::ToggleRecording)
        );
        assert_eq!(classify_hotkey(21, 20, None), None);
    }
}
