# Koba Speech shared Rust core (migration groundwork)

This is a non-integrated, pure Rust `domain` workspace inspired by the layer
boundaries of [Blazer](https://github.com/KobaProduction/Blazer). It is **not**
yet the Android JNI implementation, audio decoder or egui application.

Run `cargo test --manifest-path rust/Cargo.toml --locked --offline` from the
repository root. Read [`docs/RUST_MIGRATION.md`](../docs/RUST_MIGRATION.md)
for the phased adapter, signing and OS lifecycle contracts.
