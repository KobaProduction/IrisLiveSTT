//! UI reads one borrowed snapshot and emits typed application commands.
use crate::{
    layout::Viewport,
    screens::{self, PlatformSlot},
    theme,
};
use egui::{Context, Ui};
use iris_live_stt_application::{Intent, Snapshot};
use iris_live_stt_domain::{Owner, Phase, settings::Locale};
use iris_live_stt_presentation::{Controller, Key, Screen, text};

pub struct SpeechView {
    controller: Controller,
    screen: Screen,
    viewport: Viewport,
    appearance: iris_live_stt_domain::settings::Appearance,
    external_dictation: bool,
}

impl SpeechView {
    #[must_use]
    pub fn new(context: &Context, controller: Controller) -> Self {
        theme::apply(context, controller.snapshot().settings.appearance);
        let appearance = controller.snapshot().settings.appearance;
        Self {
            controller,
            screen: Screen::Home,
            viewport: Viewport::Mobile,
            appearance,
            external_dictation: false,
        }
    }

    pub fn ui(&mut self, ui: &mut Ui) {
        self.ui_with(ui, &mut |slot, ui| {
            if slot == PlatformSlot::Updates {
                ui.weak("Обновление доступно через установленное приложение Windows или Android.");
            }
        });
    }

    pub fn ui_with(&mut self, ui: &mut Ui, platform: &mut dyn FnMut(PlatformSlot, &mut Ui)) {
        self.controller.refresh();
        let snapshot = self.controller.snapshot().clone();
        match snapshot.phase {
            Phase::Capturing(Owner::VoiceKeyboard) | Phase::Paused(Owner::VoiceKeyboard) => {
                self.external_dictation = true;
            }
            Phase::Capturing(Owner::ActivityLive) => self.external_dictation = false,
            _ => {}
        }
        if self.appearance != snapshot.settings.appearance {
            theme::apply(ui.ctx(), snapshot.settings.appearance);
            self.appearance = snapshot.settings.appearance;
        }
        self.viewport = Viewport::from_width(ui.available_width());
        self.render(ui, &snapshot, platform);
    }

    fn render(
        &mut self,
        ui: &mut Ui,
        snapshot: &Snapshot,
        platform: &mut dyn FnMut(PlatformSlot, &mut Ui),
    ) {
        match self.viewport {
            Viewport::Mobile => self.mobile(ui, snapshot, platform),
            Viewport::Tablet | Viewport::Desktop => self.wide(ui, snapshot, platform),
        }
    }

    fn mobile(
        &mut self,
        ui: &mut Ui,
        snapshot: &Snapshot,
        platform: &mut dyn FnMut(PlatformSlot, &mut Ui),
    ) {
        Self::title(ui, snapshot);
        ui.add_space(12.0);
        // Navigation must remain visible even when the transcript scrolls.
        self.navigation(ui, snapshot);
        ui.separator();
        egui::ScrollArea::vertical()
            .id_salt("iris-mobile-scroll")
            .auto_shrink([false, false])
            .show(ui, |content| self.content(content, snapshot, platform));
    }

    fn wide(
        &mut self,
        ui: &mut Ui,
        snapshot: &Snapshot,
        platform: &mut dyn FnMut(PlatformSlot, &mut Ui),
    ) {
        let nav_width = self.viewport.sidebar_width();
        let available_width = ui.available_width();
        let gap = 2.0_f32.mul_add(ui.spacing().item_spacing.x, 2.0);
        let page_width = (available_width - nav_width - gap).max(1.0);
        let height = ui.available_height().max(1.0);
        ui.horizontal_top(|row| {
            row.allocate_ui_with_layout(
                egui::vec2(nav_width, height),
                egui::Layout::top_down(egui::Align::Min),
                |nav| self.navigation(nav, snapshot),
            );
            row.separator();
            row.allocate_ui_with_layout(
                egui::vec2(page_width, height),
                egui::Layout::top_down(egui::Align::Min),
                |page| {
                    page.set_width(page_width);
                    Self::title(page, snapshot);
                    page.add_space(12.0);
                    egui::ScrollArea::vertical()
                        .id_salt("iris-desktop-scroll")
                        .auto_shrink([false, false])
                        .show(page, |content| self.content(content, snapshot, platform));
                },
            );
        });
    }

    fn title(ui: &mut Ui, snapshot: &Snapshot) {
        ui.heading(text(snapshot.settings.locale, Key::AppName));
        ui.label(
            egui::RichText::new(text(snapshot.settings.locale, Key::Offline))
                .color(theme::accent()),
        );
    }

    fn navigation(&mut self, ui: &mut Ui, snapshot: &Snapshot) {
        let pages = [
            (Screen::Home, Key::Home),
            (Screen::Models, Key::Models),
            (Screen::Settings, Key::Settings),
            (Screen::About, Key::About),
        ];
        if self.viewport == Viewport::Mobile {
            let spacing = ui.spacing().item_spacing.x;
            let button_width = (3.0_f32.mul_add(-spacing, ui.available_width()) / 4.0).max(64.0);
            ui.horizontal_wrapped(|nav| {
                for (page, label) in pages {
                    self.navigation_button(nav, page, label, snapshot, button_width);
                }
            });
        } else {
            for (page, label) in pages {
                let button_width = ui.available_width();
                self.navigation_button(ui, page, label, snapshot, button_width);
                ui.add_space(4.0);
            }
        }
    }

    fn navigation_button(
        &mut self,
        ui: &mut Ui,
        page: Screen,
        label: Key,
        snapshot: &Snapshot,
        width: f32,
    ) {
        let selected = self.screen == page;
        let mut button = egui::Button::new(text(snapshot.settings.locale, label));
        if selected {
            button = button.fill(theme::accent().gamma_multiply(0.28));
        }
        if ui.add_sized([width, 34.0], button).clicked() {
            self.screen = page;
        }
    }

    fn content(
        &mut self,
        ui: &mut Ui,
        snapshot: &Snapshot,
        platform: &mut dyn FnMut(PlatformSlot, &mut Ui),
    ) {
        let mut submit = |intent: Intent| {
            self.controller.submit(intent);
        };
        match self.screen {
            Screen::Home => screens::home(ui, snapshot, !self.external_dictation, &mut submit),
            Screen::Models => screens::models(ui, snapshot, &mut submit, platform),
            Screen::Settings => screens::settings(ui, snapshot, &mut submit, platform),
            Screen::About => screens::about(ui, snapshot),
        }
        if let Some(error) = &snapshot.last_error {
            ui.add_space(8.0);
            ui.colored_label(egui::Color32::from_rgb(230, 94, 98), error);
            if ui
                .button(text(snapshot.settings.locale, Key::Clear))
                .clicked()
            {
                self.controller.submit(Intent::DismissError);
            }
        }
    }

    pub fn close(&mut self) {
        self.controller.close();
    }
    #[must_use]
    pub const fn screen(&self) -> Screen {
        self.screen
    }
    #[must_use]
    pub const fn locale(&self) -> Locale {
        self.controller.snapshot().settings.locale
    }
}

#[cfg(test)]
mod tests {
    use super::SpeechView;
    use egui::{Context, RawInput, Rect, pos2};
    use iris_live_stt_application::{
        ClientSession, Intent, Notifier, RequestId, Snapshot, SubmitError,
    };
    use iris_live_stt_domain::{Phase, settings::Settings, transcript::Transcript};
    use iris_live_stt_presentation::Controller;
    use std::sync::Arc;

    struct SnapshotOnly(Snapshot);

    impl ClientSession for SnapshotOnly {
        fn snapshot(&self) -> Option<Snapshot> {
            Some(self.0.clone())
        }
        fn send(&self, _: Intent) -> Result<RequestId, SubmitError> {
            Ok(RequestId(1))
        }
        fn subscribe(&self, _: Notifier) -> Result<u64, SubmitError> {
            Ok(1)
        }
        fn unsubscribe(&self, _: u64) {}
        fn shutdown(&self) {}
    }

    #[test]
    fn egui_renders_mobile_tablet_and_windows_without_platform_services() -> Result<(), SubmitError>
    {
        let snapshot = Snapshot {
            revision: 1,
            phase: Phase::Idle,
            selected_model: None,
            models: Vec::new(),
            transcript: Transcript::default(),
            settings: Settings::default(),
            last_error: None,
        };
        let context = Context::default();
        let controller = Controller::new(Box::new(SnapshotOnly(snapshot)), Arc::new(|| {}))?;
        let mut view = SpeechView::new(&context, controller);
        for (width, height) in [(390.0, 780.0), (750.0, 1000.0), (1200.0, 780.0)] {
            let raw = RawInput {
                screen_rect: Some(Rect::from_min_max(pos2(0.0, 0.0), pos2(width, height))),
                ..RawInput::default()
            };
            let mut output = context.run_ui(raw, |ui| view.ui(ui));
            assert!(!output.shapes.is_empty(), "No shapes for width {width}");
            output.textures_delta.clear();
        }
        Ok(())
    }
}
