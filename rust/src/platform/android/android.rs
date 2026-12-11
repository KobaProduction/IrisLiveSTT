//! Android native composition root; the existing Java IME remains the host.
//! No Linux/macOS/iOS executable or desktop activity is defined here.
#[cfg(any(target_os = "android", feature = "bridge-check"))]
mod bridge;
mod core;

pub use core::{AndroidCore, AndroidSnapshot, android_intent};

#[cfg(any(target_os = "android", feature = "bridge-check"))]
mod renderer;
