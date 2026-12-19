//! Groundtruth's desktop app.

// No console window behind the app on Windows (debug builds keep it, for the logs).
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod basemap;
mod building;
mod draw;
mod editor;
mod home;
mod installed;
mod jobs;
mod library;
mod preview3d;
mod result;
mod search;
mod settings;
mod share;
mod text;
mod theme;
#[cfg(test)]
mod ui_tests;

fn main() -> eframe::Result {
    text::init(library::load_prefs().language);
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Groundtruth")
            .with_app_id("groundtruth")
            .with_inner_size([1280.0, 820.0])
            .with_min_inner_size([960.0, 640.0]),
        ..Default::default()
    };
    eframe::run_native("Groundtruth", options, Box::new(|cc| Ok(Box::new(app::App::new(cc)))))
}
