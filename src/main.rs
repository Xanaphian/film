#![cfg_attr(all(not(debug_assertions), target_os = "windows"), windows_subsystem = "windows")]

mod app;
mod backend;
mod birlikte;
mod social;
mod catalog;
mod config;
mod http;
mod goruntu;
mod play;
mod player;
mod oynatici;
mod skip;
mod youtube;
mod sources;
mod sports;
mod altyazi_esle;
mod subs;
mod torbox;
mod updater;
mod hazirlik;
mod dosya_sec;
mod icizler;
mod history;
mod theme;
mod tmdb;
mod downloads;
mod local;
mod spor;
mod takvim;
mod uzak;

fn app_icon() -> egui::IconData {
    let img = image::load_from_memory(include_bytes!("../assets/logo.png"))
        .map(|i| i.to_rgba8())
        .unwrap_or_else(|_| image::RgbaImage::new(1, 1));
    egui::IconData { width: img.width(), height: img.height(), rgba: img.into_raw() }
}

fn main() -> eframe::Result<()> {
    config::deneme_hazirla();
    // naphian://izle/<kod> bağlantısıyla açıldık: uygulama zaten açıksa davet ona gider
    let davet = std::env::args().nth(1).and_then(|a| birlikte::davet_kodu(&a));
    if let Some(k) = &davet {
        if birlikte::acik_olana_ver(&format!("naphian://izle/{k}")) {
            return Ok(());
        }
    }
    if !config::DENEME {
        birlikte::baglantiyi_kaydet();
    }
    // ilk açılışta oynatıcı çıkarılır; "İzle"ye basılana kadar biter
    std::thread::spawn(oynatici::hazir);
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(config::UYGULAMA)
            .with_icon(app_icon())
            .with_inner_size([1280.0, 820.0])
            .with_min_inner_size([800.0, 500.0])
            // Windows başlık çubuğu yok: pencere düğmeleri uygulamanın üst çubuğunda
            .with_decorations(false)
            // Pencereli tam ekran (kenarlıksız, görev çubuğu dahil bütün ekran) ilk
            // karede açılır: app.rs `keep_window_full`. Burada açılınca kayıtlı
            // "büyütülmüş" pencereyle çakışıp altta görev çubuğu boyu boşluk kalıyordu.
            .with_maximized(false)
            .with_resizable(true),
        // Pencere boyutu/konumu kaydedilmez (tam ekranla çakışmasın)
        persist_window: false,
        ..Default::default()
    };
    eframe::run_native(if config::DENEME { "torbank-test" } else { "torbank" }, options, Box::new(|cc| Ok(Box::new(app::App::new(cc, davet)))))
}
