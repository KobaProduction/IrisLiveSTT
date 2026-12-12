#![cfg_attr(windows, windows_subsystem = "windows")]
//! Iris Live native desktop entrypoint — Windows x64 only.
#[cfg(not(windows))]
compile_error!("The Iris Live desktop binary only supports Windows");

#[cfg(windows)]
mod audio;
#[cfg(windows)]
mod desktop;
#[cfg(windows)]
mod desktop_chrome;
#[cfg(windows)]
mod dictation_panel;
#[cfg(windows)]
mod focused_input;
#[cfg(windows)]
mod hotkey;
#[cfg(windows)]
mod input_writer;
#[cfg(windows)]
mod model_dialog;
mod model_downloads;
#[cfg(windows)]
mod tray;
#[cfg(windows)]
mod updates;
#[cfg(windows)]
mod voice_metrics;
#[cfg(windows)]
mod window_chrome;

#[cfg(all(windows, test))]
mod integration_tests;

#[cfg(windows)]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let background = match args.as_slice() {
        [] => false,
        [argument] if argument == "--background" => true,
        _ => return Err("Usage: IrisLive.exe [--background]".into()),
    };
    // An elevated NSIS Setup must never leak its administrator token to
    // the resident GUI/microphone process. Shell plug-ins may fall back
    // to the caller's token if Explorer COM is unavailable.
    if win_desktop_utils::is_elevated()? {
        return Err("Iris Live cannot run with administrator privileges".into());
    }
    if let Err(problem) = desktop::run(background) {
        let _ = rfd::MessageDialog::new()
            .set_title("Iris Live")
            .set_description(format!("Не удалось запустить Iris Live:\n{problem}"))
            .set_level(rfd::MessageLevel::Error)
            .show();
        return Err(problem);
    }
    Ok(())
}
