//! UI reads one borrowed snapshot and emits typed application commands.
use crate::{
    layout::{MobileNavigation, Viewport},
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
        self.viewport
            .vertical_scroll(ui, "iris-mobile-scroll", |content| {
                self.content(content, snapshot, platform);
            });
    }

    fn wide(
        &mut self,
        ui: &mut Ui,
        snapshot: &Snapshot,
        platform: &mut dyn FnMut(PlatformSlot, &mut Ui),
    ) {
        let nav_width = self.viewport.sidebar_width();
        let height = ui.available_height().max(1.0);
        ui.horizontal_top(|row| {
            row.allocate_ui_with_layout(
                egui::vec2(nav_width, height),
                egui::Layout::top_down(egui::Align::Min),
                |nav| self.navigation(nav, snapshot),
            );
            row.separator();
            // Measure actual remaining room after nav + separator. Static
            // subtraction was 4 points too optimistic at the 600px break.
            let page_width = row.available_width().max(1.0);
            row.allocate_ui_with_layout(
                egui::vec2(page_width, height),
                egui::Layout::top_down(egui::Align::Min),
                |page| {
                    page.set_width(page_width);
                    Self::title(page, snapshot);
                    page.add_space(12.0);
                    self.viewport
                        .vertical_scroll(page, "iris-desktop-scroll", |content| {
                            self.content(content, snapshot, platform);
                        });
                },
            );
        });
    }

    /// Keep a one-line heading even in a 130-point snapped viewport.
    /// A secondary status label is not useful when it forces the window wider.
    fn title(ui: &mut Ui, snapshot: &Snapshot) -> egui::Response {
        let width = ui.available_width();
        let name = text(snapshot.settings.locale, Key::AppName);
        let visible = if width < 155.0 { "Iris" } else { name };
        let response = ui
            .add(egui::Label::new(egui::RichText::new(visible).heading()).truncate())
            .on_hover_text(name);
        if width >= 360.0 {
            let description = text(snapshot.settings.locale, Key::Offline);
            ui.add(
                egui::Label::new(egui::RichText::new(description).color(theme::accent()))
                    .truncate(),
            )
            .on_hover_text(description);
        }
        response
    }

    fn navigation(&mut self, ui: &mut Ui, snapshot: &Snapshot) {
        let pages = [
            (Screen::Home, Key::Home),
            (Screen::Models, Key::Models),
            (Screen::Settings, Key::Settings),
            (Screen::About, Key::About),
        ];
        if self.viewport != Viewport::Mobile {
            for (page, label) in pages {
                let button_width = ui.available_width();
                self.navigation_button(ui, page, label, snapshot, button_width);
                ui.add_space(4.0);
            }
            return;
        }
        let width = ui.available_width();
        match MobileNavigation::from_width(width) {
            MobileNavigation::Selector => {
                let key = pages
                    .iter()
                    .find(|(page, _)| *page == self.screen)
                    .map_or(Key::Home, |(_, label)| *label);
                egui::ComboBox::from_id_salt("iris-compact-navigation")
                    .width(width.max(1.0))
                    .selected_text(text(snapshot.settings.locale, key))
                    .show_ui(ui, |choices| {
                        for (page, label) in pages {
                            choices.selectable_value(
                                &mut self.screen,
                                page,
                                text(snapshot.settings.locale, label),
                            );
                        }
                    });
            }
            MobileNavigation::Grid => {
                let gap = ui.spacing().item_spacing.x;
                let button_width = ((width - gap) * 0.5).max(1.0);
                // egui Grid remembers prior column widths, so reducing the
                // viewport after a wider frame can leave a stale wide layout.
                // Two explicit rows recalculate widths on every frame.
                for row in pages.chunks_exact(2) {
                    ui.horizontal(|nav| {
                        for &(page, label) in row {
                            self.navigation_button(nav, page, label, snapshot, button_width);
                        }
                    });
                }
            }
            MobileNavigation::Row => {
                let gap = ui.spacing().item_spacing.x;
                let button_width = (3.0_f32.mul_add(-gap, width) / 4.0).max(1.0);
                ui.horizontal(|nav| {
                    for (page, label) in pages {
                        self.navigation_button(nav, page, label, snapshot, button_width);
                    }
                });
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
        let mut button = egui::Button::new(text(snapshot.settings.locale, label)).truncate();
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
    use iris_live_stt_domain::{
        Phase,
        settings::{Locale, Settings},
        transcript::Transcript,
    };
    use iris_live_stt_presentation::{Controller, Screen};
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
    fn title_stays_on_one_line_even_when_viewport_is_130_points_wide() {
        for locale in [Locale::Russian, Locale::English] {
            let settings = Settings {
                locale,
                ..Settings::default()
            };
            let snapshot = Snapshot {
                revision: 1,
                phase: Phase::Idle,
                selected_model: None,
                models: Vec::new(),
                transcript: Transcript::default(),
                settings,
                last_error: None,
            };
            for width in [130.0, 170.0, 240.0, 320.0, 390.0, 440.0] {
                let context = Context::default();
                let raw = RawInput {
                    screen_rect: Some(Rect::from_min_size(
                        pos2(0.0, 0.0),
                        egui::vec2(width, 270.0),
                    )),
                    ..RawInput::default()
                };
                let mut header = Rect::NOTHING;
                let mut output = context.run_ui(raw, |ui| {
                    header = SpeechView::title(ui, &snapshot).rect;
                });
                assert!(
                    header.width() <= width + 1.0,
                    "Header exceeded {width} points: {header:?}"
                );
                assert!(
                    header.height() < 42.0,
                    "Header wrapped at {width} points: {header:?}"
                );
                output.textures_delta.clear();
            }
        }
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
        for screen in [
            Screen::Home,
            Screen::Models,
            Screen::Settings,
            Screen::About,
        ] {
            view.screen = screen;
            for (width, height) in [
                (130.0, 180.0),
                (240.0, 280.0),
                (320.0, 480.0),
                (390.0, 780.0),
                (440.0, 480.0),
                (590.0, 630.0),
                (600.0, 700.0),
                (750.0, 1000.0),
                (1200.0, 780.0),
            ] {
                let raw = RawInput {
                    screen_rect: Some(Rect::from_min_max(pos2(0.0, 0.0), pos2(width, height))),
                    ..RawInput::default()
                };
                let mut used_width = 0.0;
                let mut output = context.run_ui(raw, |ui| {
                    view.ui(ui);
                    used_width = ui.min_rect().width();
                });
                assert!(!output.shapes.is_empty(), "No shapes for width {width}");
                assert!(
                    used_width <= width + 1.0,
                    "{screen:?} expanded a {width}-point viewport to {used_width} points"
                );
                output.textures_delta.clear();
            }
        }
        Ok(())
    }
}
