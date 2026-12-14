//! Iris Live's own screens. No VPN domain or platform-specific code.
use crate::{theme, widgets};
use egui::{Color32, Ui};
use iris_live_stt_application::{Intent, Snapshot};
use iris_live_stt_domain::{
    Phase,
    language::{LanguageSelection, LanguageTag},
    settings::{Appearance, Locale},
};
use iris_live_stt_presentation::{Key, Screen, primary_action, text};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PlatformSlot {
    ModelImport,
    Microphone,
    AudioMeter,
    Updates,
}

pub fn home(
    ui: &mut Ui,
    snapshot: &Snapshot,
    show_transcript: bool,
    screen: &mut Screen,
    submit: &mut dyn FnMut(Intent),
    show_audio_meter: bool,
    platform: &mut dyn FnMut(PlatformSlot, &mut Ui),
) {
    let locale = snapshot.settings.locale;
    widgets::section(ui, text(locale, Key::Live), |ui| {
        let selected_model = selected_model(snapshot);
        let model_label = selected_model.map_or_else(
            || text(locale, Key::MissingModel),
            |model| model.label.as_str(),
        );
        widgets::labeled_row(ui, text(locale, Key::Model), |ui| {
            ui.add(egui::Label::new(model_label).truncate())
                .on_hover_text(model_label);
        });
        if selected_model.is_none() {
            choose_model_action(ui, locale, screen);
        } else {
            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                let (action, intent) = primary_action(snapshot);
                if ui
                    .add_enabled(
                        action.enabled,
                        egui::Button::new(text(locale, action.label)),
                    )
                    .clicked()
                    && let Some(intent) = intent
                {
                    submit(intent);
                }
                let owner = match snapshot.phase {
                    Phase::Capturing(owner) | Phase::Paused(owner) => Some(owner),
                    Phase::Idle | Phase::Releasing(_) => None,
                };
                if ui
                    .add_enabled(owner.is_some(), egui::Button::new(text(locale, Key::Stop)))
                    .clicked()
                    && let Some(owner) = owner
                {
                    submit(Intent::Finalize(owner));
                }
            });
        }
    });
    if show_audio_meter
        && snapshot.settings.microphone_meter
        && matches!(snapshot.phase, Phase::Capturing(_))
    {
        widgets::section(ui, text(locale, Key::AudioInput), |ui| {
            platform(PlatformSlot::AudioMeter, ui);
        });
    }
    if !show_transcript {
        ui.weak(if locale == Locale::Russian {
            "Внешняя диктовка: текст направляется прямо в выбранное поле."
        } else {
            "External dictation: words go directly into the selected field."
        });
        return;
    }
    widgets::section(ui, text(locale, Key::Transcript), |ui| {
        let transcript = &snapshot.transcript;
        if transcript.is_empty() {
            ui.weak(text(locale, Key::EmptyTranscript));
            ui.add_space(8.0);
        } else {
            ui.label(transcript.committed());
        }
        if !transcript.partial().is_empty() {
            ui.label(
                egui::RichText::new(transcript.partial())
                    .color(theme::signal())
                    .italics(),
            );
        }
        if !transcript.is_empty() && ui.button(text(locale, Key::Clear)).clicked() {
            submit(Intent::ClearTranscript);
        }
    });
}

fn choose_model_action(ui: &mut Ui, locale: Locale, screen: &mut Screen) -> egui::Response {
    let response = ui.button(text(locale, Key::ChooseModel));
    if response.clicked() {
        *screen = Screen::Models;
    }
    response
}

pub fn models(
    ui: &mut Ui,
    snapshot: &Snapshot,
    submit: &mut dyn FnMut(Intent),
    platform: &mut dyn FnMut(PlatformSlot, &mut Ui),
) {
    let locale = snapshot.settings.locale;
    widgets::section(ui, text(locale, Key::InstalledModels), |ui| {
        if snapshot.models.is_empty() {
            ui.label(text(locale, Key::EmptyModels));
        }
        for model in &snapshot.models {
            let selected = snapshot.selected_model.as_deref() == Some(model.id.as_str());
            let button = egui::Button::selectable(selected, &model.label)
                .truncate()
                .min_size(egui::vec2(ui.available_width(), 32.0));
            if ui.add(button).clicked() {
                submit(Intent::SelectModel(model.id.clone()));
            }
        }
        ui.horizontal(|row| {
            if row
                .add(
                    egui::Button::new(if locale == Locale::Russian {
                        "Обновить список"
                    } else {
                        "Refresh models"
                    })
                    .truncate(),
                )
                .clicked()
            {
                submit(Intent::RefreshModels);
            }
        });
        ui.separator();
        platform(PlatformSlot::ModelImport, ui);
    });
    widgets::section(ui, text(locale, Key::Languages), |ui| {
        ui.weak(text(locale, Key::ModelLanguagesHint));
        let selection = &snapshot.settings.language_selection;
        let idle = snapshot.phase == Phase::Idle;
        let model = selected_model(snapshot);
        let Some(model) = model else {
            ui.weak(text(locale, Key::MissingModel));
            return;
        };
        ui.add(egui::Label::new(egui::RichText::new(&model.label).strong()).truncate());
        ui.add_enabled_ui(idle, |ui| {
            ui.horizontal_wrapped(|ui| {
                if ui
                    .radio(selection.is_automatic(), text(locale, Key::Auto))
                    .clicked()
                {
                    submit(Intent::SetLanguages(LanguageSelection::Automatic));
                }
                if ui
                    .radio(!selection.is_automatic(), text(locale, Key::Manual))
                    .clicked()
                    && let Some(first) = preferred_language(&model.languages, locale)
                {
                    submit(Intent::SetLanguages(LanguageSelection::Manual(vec![
                        first.clone(),
                    ])));
                }
            });
            if !selection.is_automatic() {
                manual_languages(ui, model.languages.as_slice(), selection, locale, submit);
            }
        });
    });
}

fn selected_model(snapshot: &Snapshot) -> Option<&iris_live_stt_application::ModelDescriptor> {
    snapshot
        .models
        .iter()
        .find(|model| snapshot.selected_model.as_ref() == Some(&model.id))
}

fn preferred_language(available: &[LanguageTag], locale: Locale) -> Option<&LanguageTag> {
    let preferred = if locale == Locale::Russian {
        "ru"
    } else {
        "en"
    };
    available
        .iter()
        .find(|tag| tag.as_str() == preferred)
        .or_else(|| available.first())
}

fn language_name(tag: &LanguageTag, locale: Locale) -> &str {
    match tag.as_str() {
        "ru" => text(locale, Key::Russian),
        "en" => text(locale, Key::English),
        "uk" => text(locale, Key::Ukrainian),
        _ => tag.as_str(),
    }
}

fn manual_languages(
    ui: &mut Ui,
    available: &[LanguageTag],
    selection: &LanguageSelection,
    locale: Locale,
    submit: &mut dyn FnMut(Intent),
) {
    ui.horizontal_wrapped(|ui| {
        for tag in available {
            let enabled = selection.selected().contains(tag);
            let mut chosen = enabled;
            if ui
                .checkbox(&mut chosen, language_name(tag, locale))
                .changed()
            {
                let mut selected = selection.selected().to_vec();
                if enabled {
                    selected.retain(|candidate| candidate != tag);
                } else {
                    selected.push(tag.clone());
                }
                if !selected.is_empty() {
                    submit(Intent::SetLanguages(LanguageSelection::Manual(selected)));
                }
            }
        }
    });
}

pub fn settings(
    ui: &mut Ui,
    snapshot: &Snapshot,
    submit: &mut dyn FnMut(Intent),
    platform: &mut dyn FnMut(PlatformSlot, &mut Ui),
) {
    let locale = snapshot.settings.locale;
    widgets::section(ui, text(locale, Key::AudioInput), |ui| {
        platform(PlatformSlot::Microphone, ui);
        let mut meter = snapshot.settings.microphone_meter;
        if ui
            .checkbox(
                &mut meter,
                if locale == Locale::Russian {
                    "Показывать диагностику Peak/RMS"
                } else {
                    "Show Peak/RMS diagnostics"
                },
            )
            .on_hover_text(if locale == Locale::Russian {
                "Peak — максимальная амплитуда, RMS — среднеквадратичный уровень. В настольных версиях значения отображаются на экране «Диктовка» во время записи; Windows также показывает их в панели голосового ввода. Для проверки без диктовки используйте предпросмотр микрофона в настройках настольной версии."
            } else {
                "Peak is the maximum amplitude; RMS is the root-mean-square level. Desktop builds show live values on Dictation during recording; Windows also shows them in the voice panel. Use the desktop microphone preview in Settings to test without dictation."
            })
            .changed()
        {
            submit(Intent::ShowMicLevel(meter));
        }
    });
    widgets::section(ui, text(locale, Key::Interface), |ui| {
        interface_settings(ui, snapshot, submit);
    });
}

fn interface_settings(ui: &mut Ui, snapshot: &Snapshot, submit: &mut dyn FnMut(Intent)) {
    let locale = snapshot.settings.locale;
    widgets::labeled_row(ui, text(locale, Key::InterfaceLanguage), |ui| {
        for (value, label) in [
            (Locale::Russian, Key::Russian),
            (Locale::English, Key::English),
        ] {
            if ui
                .add(egui::Button::selectable(
                    locale == value,
                    text(locale, label),
                ))
                .clicked()
            {
                submit(Intent::SetLocale(value));
            }
        }
    });
    ui.add_space(12.0);
    widgets::labeled_row(ui, text(locale, Key::Appearance), |ui| {
        for (value, label) in [
            (Appearance::System, Key::System),
            (Appearance::Dark, Key::Dark),
            (Appearance::Light, Key::Light),
        ] {
            if ui
                .add(egui::Button::selectable(
                    snapshot.settings.appearance == value,
                    text(locale, label),
                ))
                .clicked()
            {
                submit(Intent::SetAppearance(value));
            }
        }
    });
}

pub fn about(ui: &mut Ui, snapshot: &Snapshot, platform: &mut dyn FnMut(PlatformSlot, &mut Ui)) {
    let locale = snapshot.settings.locale;
    widgets::section(ui, "Iris Live", |ui| {
        widgets::labeled_row(ui, text(locale, Key::DevelopedBy), |ui| {
            ui.label("Koba Production");
        });
        widgets::labeled_row(ui, text(locale, Key::Platforms), |ui| {
            ui.label("Windows · Android");
        });
        ui.separator();
        ui.weak(text(locale, Key::SharedCore));
        ui.weak(text(locale, Key::Offline));
        ui.colored_label(Color32::GRAY, text(locale, Key::MicrophoneCapture));
    });
    widgets::section(ui, text(locale, Key::Updates), |ui| {
        platform(PlatformSlot::Updates, ui);
    });
}

#[cfg(test)]
mod tests {
    use super::choose_model_action;
    use egui::{Context, Event, Modifiers, PointerButton, RawInput, Rect, pos2};
    use iris_live_stt_domain::settings::Locale;
    use iris_live_stt_presentation::Screen;

    #[test]
    fn choose_model_button_navigates_to_models() {
        let context = Context::default();
        let mut screen = Screen::Home;
        let mut button = Rect::NOTHING;
        let bounds = Rect::from_min_size(pos2(0.0, 0.0), egui::vec2(320.0, 120.0));
        let mut output = context.run_ui(
            RawInput {
                screen_rect: Some(bounds),
                ..RawInput::default()
            },
            |ui| {
                button = choose_model_action(ui, Locale::Russian, &mut screen).rect;
            },
        );
        assert_eq!(screen, Screen::Home);
        output.textures_delta.clear();

        let pointer = button.center();
        let mut output = context.run_ui(
            RawInput {
                screen_rect: Some(bounds),
                events: vec![
                    Event::PointerMoved(pointer),
                    Event::PointerButton {
                        pos: pointer,
                        button: PointerButton::Primary,
                        pressed: true,
                        modifiers: Modifiers::default(),
                    },
                    Event::PointerButton {
                        pos: pointer,
                        button: PointerButton::Primary,
                        pressed: false,
                        modifiers: Modifiers::default(),
                    },
                ],
                ..RawInput::default()
            },
            |ui| {
                choose_model_action(ui, Locale::Russian, &mut screen);
            },
        );
        assert_eq!(screen, Screen::Models);
        output.textures_delta.clear();
    }
}

#[cfg(test)]
mod selected_model_tests {
    use super::selected_model;
    use iris_live_stt_application::{ModelDescriptor, Snapshot};
    use iris_live_stt_domain::{Phase, settings::Settings, transcript::Transcript};

    #[test]
    fn selected_model_resolves_to_display_label_not_internal_id() {
        let mut snapshot = Snapshot {
            revision: 1,
            phase: Phase::Idle,
            selected_model: Some("internal-pack-id".into()),
            models: vec![ModelDescriptor {
                id: "internal-pack-id".into(),
                label: "English + Russian model".into(),
                languages: Vec::new(),
            }],
            transcript: Transcript::default(),
            settings: Settings::default(),
            last_error: None,
        };
        assert_eq!(
            selected_model(&snapshot).map(|model| model.label.as_str()),
            Some("English + Russian model")
        );

        snapshot.selected_model = Some("stale-id".into());
        assert!(selected_model(&snapshot).is_none());
    }
}
