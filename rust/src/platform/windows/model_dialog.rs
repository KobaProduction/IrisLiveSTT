//! Native Windows model-file selector via the safe Rust file dialog API.
//! Validation, bounded file copy and collision refusal are in `ModelDirectory`.
use std::path::PathBuf;

pub fn select_model_file() -> Option<PathBuf> {
    rfd::FileDialog::new()
        .set_title("Импорт модели Iris Live STT")
        .add_filter("tinyasr (*.tzf; *.onnx)", &["tzf", "onnx"])
        .pick_file()
}
