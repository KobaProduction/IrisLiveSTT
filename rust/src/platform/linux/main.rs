//! Linux Iris Live native GUI and reproducible PCM test host.
#[cfg(target_os = "linux")]
mod desktop;
#[cfg(target_os = "linux")]
mod input;
#[cfg(target_os = "linux")]
mod offscreen;
#[cfg(target_os = "linux")]
mod probe;

#[cfg(target_os = "linux")]
use input::InputSource;
#[cfg(target_os = "linux")]
use std::{ffi::OsString, path::PathBuf};

#[cfg(target_os = "linux")]
enum Mode {
    Gui(desktop::Options),
    Probe(InputSource, bool),
    RenderPreview(PathBuf),
}

#[cfg(target_os = "linux")]
fn parse_cli(args: &[OsString]) -> Result<Mode, String> {
    let source = InputSource::Pulse;
    let options = desktop::Options {
        source,
        screenshot: None,
    };
    match args {
        [] => Ok(Mode::Gui(options)),
        [a] if a == "--demo-tone" => Ok(Mode::Gui(desktop::Options {
            source: InputSource::Tone,
            screenshot: None,
        })),
        [a, path] if a == "--render-preview" => Ok(Mode::RenderPreview(PathBuf::from(path))),
        [a] if a == "--probe-tone" => Ok(Mode::Probe(InputSource::Tone, false)),
        [a, path] if a == "--probe-pcm16" => {
            Ok(Mode::Probe(InputSource::Pcm(PathBuf::from(path)), false))
        }
        [a, path] if a == "--transcribe-pcm16" => {
            Ok(Mode::Probe(InputSource::Pcm(PathBuf::from(path)), true))
        }
        [a, path] if a == "--pcm16" => Ok(Mode::Gui(desktop::Options {
            source: InputSource::Pcm(PathBuf::from(path)),
            screenshot: None,
        })),
        [a, path] if a == "--screenshot" => Ok(Mode::Gui(desktop::Options {
            source: InputSource::Pulse,
            screenshot: Some(PathBuf::from(path)),
        })),
        [a, b, path] if a == "--demo-tone" && b == "--screenshot" => {
            Ok(Mode::Gui(desktop::Options {
                source: InputSource::Tone,
                screenshot: Some(PathBuf::from(path)),
            }))
        }
        _ => Err("Usage: iris-live-linux [--demo-tone] [--pcm16 FILE] [--screenshot PNG] | --probe-tone | --probe-pcm16 FILE | --transcribe-pcm16 FILE".into()),
    }
}

#[cfg(target_os = "linux")]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args = std::env::args_os().skip(1).collect::<Vec<_>>();
    match parse_cli(&args)? {
        Mode::Gui(options) => desktop::run(options),
        Mode::Probe(source, transcribe) => probe::run(&source, transcribe),
        Mode::RenderPreview(path) => offscreen::capture(&path),
    }
}

#[cfg(not(target_os = "linux"))]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    Err("iris-live-linux must be executed on a Linux host".into())
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::{Mode, parse_cli};
    #[test]
    fn cli_selects_probe_without_opening_a_window() {
        let args = ["--probe-tone".into()];
        assert!(matches!(parse_cli(&args), Ok(Mode::Probe(_, false))));
        assert!(parse_cli(&["--screenshot".into()]).is_err());
    }
}
