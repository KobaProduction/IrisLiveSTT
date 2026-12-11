//! Windows global Ctrl+Alt+Space hotkey via an audited safe Rust dependency.
//! No unsafe blocks, low-level keyboard hook, clipboard access, or key logging.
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

pub struct HotkeyListener {
    pub events: Receiver<()>,
    manager: GlobalHotKeyManager,
    hotkey: HotKey,
    stop: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
}

impl HotkeyListener {
    pub fn register(ctx: egui::Context) -> Result<Self, String> {
        // Construct on the eframe event thread, which owns the Windows GUI loop.
        let manager = GlobalHotKeyManager::new().map_err(|error| error.to_string())?;
        let hotkey = HotKey::new(Some(Modifiers::CONTROL | Modifiers::ALT), Code::Space);
        manager
            .register(hotkey)
            .map_err(|error| error.to_string())?;
        let (sender, events) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        let cancel = Arc::clone(&stop);
        let worker = thread::Builder::new()
            .name("iris-global-hotkey-events".into())
            .spawn(move || {
                while !cancel.load(Ordering::Acquire) {
                    if let Ok(event) =
                        GlobalHotKeyEvent::receiver().recv_timeout(Duration::from_millis(120))
                        && event.id == hotkey.id()
                        && event.state == HotKeyState::Pressed
                    {
                        if sender.send(()).is_err() {
                            break;
                        }
                        ctx.request_repaint();
                    }
                }
            })
            .map_err(|error| error.to_string())?;
        Ok(Self {
            events,
            manager,
            hotkey,
            stop,
            worker: Some(worker),
        })
    }
}

impl Drop for HotkeyListener {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
        let _ = self.manager.unregister(self.hotkey);
    }
}
