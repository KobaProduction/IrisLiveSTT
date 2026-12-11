#![cfg_attr(windows, windows_subsystem = "windows")]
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
#[cfg(windows)]
mod tray;

#[cfg(all(windows, test))]
mod integration_tests;

#[cfg(windows)]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let background = match args.as_slice() {
        [] => false,
        [argument] if argument == "--background" => true,
        _ => return Err("Usage: IrisLiveSTT.exe [--background]".into()),
    };
    if let Err(problem) = desktop::run(background) {
        let _ = rfd::MessageDialog::new()
            .set_title("Iris Live STT")
            .set_description(format!("Не удалось запустить Iris Live STT:\n{problem}"))
            .set_level(rfd::MessageLevel::Error)
            .show();
        return Err(problem);
    }
    Ok(())
}
