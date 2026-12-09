#![cfg_attr(all(not(debug_assertions), target_os = "windows"), windows_subsystem = "windows")]

mod app;
mod catalog;
mod config;
mod http;
mod play;
mod player;
mod sources;
mod subs;
mod torbox;
mod updater;
mod history;
mod theme;

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("torbank")
            .with_inner_size([1280.0, 820.0])
            .with_min_inner_size([800.0, 500.0])
            // Windows başlık çubuğu yok: pencere düğmeleri uygulamanın üst çubuğunda
            .with_decorations(false)
            .with_resizable(true),
        ..Default::default()
    };
    eframe::run_native("torbank", options, Box::new(|cc| Ok(Box::new(app::App::new(cc)))))
}
