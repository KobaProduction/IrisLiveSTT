//! Central Russian and English catalog, modeled on Blazer's typed messages.
use iris_live_stt_domain::settings::Locale;

macro_rules! messages {
    ($( $name:ident => ($ru:literal, $en:literal) ),+ $(,)?) => {
        #[derive(Clone, Copy, Debug, Eq, PartialEq)]
        pub enum Key { $( $name ),+ }

        impl Key { pub const ALL: &'static [Self] = &[ $( Self::$name ),+ ]; }

        #[must_use]
        pub const fn text(locale: Locale, key: Key) -> &'static str {
            match (locale, key) {
                $( (Locale::Russian, Key::$name) => $ru,
                   (Locale::English, Key::$name) => $en ),+
            }
        }
    }
}

messages! {
AppName => ("Iris Live", "Iris Live"),
Home => ("Диктовка", "Dictation"),
Models => ("Модели", "Models"),
Settings => ("Настройки", "Settings"),
About => ("О программе", "About"),
Model => ("Модель", "Model"),
ChooseModel => ("Выбрать модель", "Choose model"),
InstalledModels => ("Установленные модели", "Installed models"),
AudioInput => ("Источник звука", "Audio input"),
Interface => ("Интерфейс", "Interface"),
DevelopedBy => ("Разработчик", "Developer"),
Platforms => ("Платформы", "Platforms"),
Languages => ("Языки распознавания модели", "Model recognition languages"),
InterfaceLanguage => ("Язык интерфейса", "Interface language"),
Ukrainian => ("Украинский", "Ukrainian"),
ModelLanguagesHint => ("Выберите языки, которые модель должна распознавать. Авто использует все языки модели.", "Choose the languages this model can recognize. Automatic uses all model languages."),
Auto => ("Авто", "Automatic"),
Manual => ("Вручную", "Manual"),
Record => ("Запись", "Record"),
Pause => ("Пауза", "Pause"),
Resume => ("Пуск", "Resume"),
Stop => ("Стоп", "Stop"),
Live => ("В реальном времени", "Live recognition"),
Clear => ("Очистить", "Clear"),
ImportModel => ("Импорт модели", "Import model"),
EmptyModels => ("Поместите модель .tzf и silero_vad.onnx в папку моделей", "Place a .tzf model and silero_vad.onnx in the models folder"),
Transcript => ("Результат", "Transcript"),
EmptyTranscript => ("Здесь появится распознанный текст", "Recognized text will appear here"),
CurrentModel => ("Текущая модель", "Current model"),
MicrophoneMeter => ("Индикатор микрофона", "Microphone meter"),
Appearance => ("Оформление", "Appearance"),
System => ("Системная", "System"),
Dark => ("Тёмная", "Dark"),
Light => ("Светлая", "Light"),
Russian => ("Русский", "Russian"),
English => ("Английский", "English"),
Updates => ("Обновления", "Updates"),
CheckUpdates => ("Открыть выпуски GitHub", "Open GitHub releases"),
UpdateNotIntegrated => ("Windows-обновления ещё не опубликованы; установка из приложения пока недоступна.", "Windows releases are not published; in-app installation is not available yet."),
MissingModel => ("Сначала выберите модель", "Select a model first"),
Offline => ("Обработка на устройстве", "On-device processing"),
SharedCore => ("Общее ядро Windows и Android", "Shared Windows and Android core"),
Selected => ("Выбрано", "Selected"),
Error => ("Ошибка", "Error"),
VoiceKeyboard => ("Голосовая клавиатура", "Voice keyboard"),
MicrophoneCapture => ("Захват микрофона выполняется на устройстве", "Microphone capture runs on-device"),
}

#[cfg(test)]
mod tests {
    use super::{Key, text};
    use iris_live_stt_domain::settings::Locale;

    #[test]
    fn localized_controls_do_not_expose_untranslated_keys() {
        for locale in [Locale::Russian, Locale::English] {
            for key in Key::ALL {
                assert!(!text(locale, *key).is_empty());
            }
        }
        assert_eq!(text(Locale::Russian, Key::Resume), "Пуск");
    }
}
