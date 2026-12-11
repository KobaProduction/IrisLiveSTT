//! Compact egui dictation palette, configured nonactivating via viewport API.
//! No clear/settings controls: the focused editor owns its existing text.
//! UI Automation restores the editor focus after palette-button clicks.
use eframe::egui::{self, ViewportBuilder, ViewportId};
use iris_live_stt_application::Intent;
use iris_live_stt_client_core::ClientHandle;
use iris_live_stt_domain::{Owner, Phase, settings::Locale};
use std::sync::{
    Arc,
    atomic::{AtomicU32, Ordering},
};
const TITLE: &str = "Iris Live STT — диктовка";

pub fn show(
    ctx: &egui::Context,
    client: &ClientHandle,
    level: &Arc<AtomicU32>,
    problem: Option<&str>,
) {
    let id = ViewportId::from_hash_of("iris-voice-toolbar");
    let builder = ViewportBuilder::default()
        .with_title(TITLE)
        .with_inner_size([420.0, 144.0])
        .with_min_inner_size([380.0, 128.0])
        .with_resizable(false)
        .with_decorations(false)
        .with_active(false)
        .with_always_on_top();
    let client = client.clone();
    let level = Arc::clone(level);
    let problem = problem.map(str::to_owned);
    ctx.show_viewport_deferred(id, builder, move |ui, _| {
        panel(ui, &client, &level, problem.as_deref());
    });
    ctx.request_repaint_after(std::time::Duration::from_millis(70));
}

fn panel(ui: &mut egui::Ui, client: &ClientHandle, level: &AtomicU32, problem: Option<&str>) {
    let Some(snapshot) = client.snapshot() else {
        ui.colored_label(egui::Color32::RED, "ASR service unavailable");
        return;
    };
    let russian = snapshot.settings.locale == Locale::Russian;
    let listening = matches!(snapshot.phase, Phase::Capturing(Owner::VoiceKeyboard));
    let paused = matches!(snapshot.phase, Phase::Paused(Owner::VoiceKeyboard));
    let caption = if listening { "●" } else { "Ⅱ" };
    let message = if listening {
        if russian {
            "Слушаю · Ctrl+Alt+Пробел"
        } else {
            "Listening · Ctrl+Alt+Space"
        }
    } else if russian {
        "На паузе · Ctrl+Alt+Пробел"
    } else {
        "Paused · Ctrl+Alt+Space"
    };
    ui.add_space(8.0);
    ui.horizontal(|row| {
        row.heading(caption);
        row.label(message);
    });
    if let Some(error) = problem.or(snapshot.last_error.as_deref()) {
        ui.colored_label(egui::Color32::from_rgb(240, 110, 110), error);
    } else {
        let partial = snapshot.transcript.partial();
        ui.label(if partial.is_empty() { "…" } else { partial });
    }
    let peak = f32::from_bits(level.load(Ordering::Acquire)).clamp(0.0, 1.0);
    ui.add(egui::ProgressBar::new(peak).desired_width(ui.available_width()));
    panel_buttons(ui, client, listening, paused, russian);
    if ui.ctx().input(|input| input.viewport().close_requested()) {
        let _ = client.send(Intent::Stop(Owner::VoiceKeyboard));
    }
}

fn panel_buttons(
    ui: &mut egui::Ui,
    client: &ClientHandle,
    listening: bool,
    paused: bool,
    russian: bool,
) {
    ui.horizontal(|row| {
        let toggle = if listening {
            if russian { "Пауза" } else { "Pause" }
        } else if russian {
            "Продолжить"
        } else {
            "Resume"
        };
        let intent = if listening {
            Intent::Pause(Owner::VoiceKeyboard)
        } else {
            Intent::Resume(Owner::VoiceKeyboard)
        };
        if row
            .add_enabled(
                listening || paused,
                egui::Button::new(toggle).min_size(egui::vec2(154.0, 31.0)),
            )
            .clicked()
        {
            let _ = client.send(intent);
        }
        let stop = if russian {
            "Остановить"
        } else {
            "Stop"
        };
        if row
            .add(egui::Button::new(stop).min_size(egui::vec2(125.0, 31.0)))
            .clicked()
        {
            let _ = client.send(Intent::Stop(Owner::VoiceKeyboard));
        }
    });
}
