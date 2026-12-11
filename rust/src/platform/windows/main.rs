//! Iris Live STT native desktop entrypoint — Windows x64 only.
#[cfg(not(windows))]
compile_error!("The Iris Live STT desktop binary only supports Windows");

#[cfg(windows)]
mod audio;
#[cfg(windows)]
mod desktop;
#[cfg(windows)]
mod dictation_panel;
#[cfg(windows)]
mod focused_input;
#[cfg(windows)]
mod hotkey;
#[cfg(windows)]
mod model_dialog;

#[cfg(all(windows, test))]
mod integration_tests;

#[cfg(windows)]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    desktop::run()
}
