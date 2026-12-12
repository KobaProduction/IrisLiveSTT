//! Shared egui 0.37 application for Windows and the Android renderer.
//! Uses Blazer's adaptive screen/navigation pattern with speech-owned state.
mod layout;
mod screens;
mod theme;
mod view;
mod widgets;

pub use layout::Viewport;
pub use screens::PlatformSlot;
pub use view::SpeechView;
