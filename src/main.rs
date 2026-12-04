//! Live Chat Overlay — TikTok / YouTube / Twitch + TTS semua bahasa + filter.
//! 100% Rust: tanpa Electron, tanpa Chromium.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod config;
mod events;
mod fonts;
mod hub;
mod images;
mod runtime;
mod shape;
mod sources;
mod tts;
mod util;
mod winfix;

fn main() -> eframe::Result {
    // TLS memakai `ring` (murni Rust + C kecil): tidak butuh OpenSSL / CMake / NASM.
    let _ = rustls::crypto::ring::default_provider().install_default();

    let settings = config::Settings::load();
    // `--demo`: komentar contoh multi-bahasa untuk mencoba tampilan, TTS, dan filter.
    let demo = std::env::args().any(|a| a == "--demo");
    let mut viewport = eframe::egui::ViewportBuilder::default()
        .with_title("Live Chat Overlay")
        .with_inner_size(settings.window_size)
        .with_min_inner_size([config::MIN_WINDOW.0, config::MIN_WINDOW.1])
        .with_resizable(true)
        .with_decorations(false)
        .with_transparent(true);
    // Posisi terakhir diingat; bila belum ada, `App::first_frame` menaruhnya di kanan atas.
    if let Some(pos) = settings.window_pos {
        viewport = viewport.with_position(pos);
    }
    // Ikon jendela/taskbar (ikon di file .exe ditempel oleh build.rs).
    if let Ok(icon) = eframe::icon_data::from_png_bytes(include_bytes!("../assets/icon.png")) {
        viewport = viewport.with_icon(icon);
    }
    if settings.always_on_top {
        viewport = viewport.with_always_on_top();
    }
    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };
    eframe::run_native(
        "Live Chat Overlay",
        options,
        Box::new(move |cc| Ok(Box::new(app::App::new(cc, settings, demo)))),
    )
}
