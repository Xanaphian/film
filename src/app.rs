//! egui arayüzü.

use crate::catalog::{self, Episode, Kind, Meta, Preview, Target};
use crate::config::Config;
use crate::play::{self, Outcome};
use crate::sources::{self, human_size, Source};
use crate::torbox::{TbFile, TbTorrent, TorBox};
use crate::updater::{self, Release};
use egui::{Color32, ColorImage, RichText, TextureHandle, Vec2};
use std::collections::{BTreeSet, HashMap};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};

const CARD_W: f32 = 150.0;
const CARD_H: f32 = 222.0;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab {
    Browse(Kind),
    Library,
    Settings,
}

enum Msg {
    Catalog(u64, Result<Vec<Preview>, String>),
    Meta(String, Result<Meta, String>),
    Sources(String, Vec<Source>, Vec<String>),
    Image(String, Option<ColorImage>),
    WatchProgress(String),
    WatchDone(Result<Outcome, String>),
    Library(Result<Vec<TbTorrent>, String>),
    KeyTest(Result<String, String>),
    UpdateCheck(bool, Result<Option<Release>, String>),
    UpdateInstalled(Result<std::path::PathBuf, String>),
}

enum Img {
    Loading,
    Ready(TextureHandle),
    Failed,
}

struct Detail {
    preview: Preview,
    meta: Option<Meta>,
    loading: bool,
    season: u32,
    target: Option<Target>,
    target_key: String,
    sources: Vec<Source>,
    sources_loading: bool,
    warnings: Vec<String>,
    autoplay: bool,
}

struct WatchJob {
    label: String,
    progress: String,
    cancel: Arc<AtomicBool>,
}

pub struct App {
    cfg: Config,
    tx: Sender<Msg>,
    rx: Receiver<Msg>,
    img_tx: Sender<(String, egui::Context)>,
    tab: Tab,
    query: String,
    results: Vec<Preview>,
    catalog_loading: bool,
    catalog_req: u64,
    catalog_error: Option<String>,
    detail: Option<Detail>,
    images: HashMap<String, Img>,
    watch: Option<WatchJob>,
    last_link: Option<String>,
    toast: Option<(String, bool)>,
    library: Vec<TbTorrent>,
    lib_loading: bool,
    lib_error: Option<String>,
    key_input: String,
    player_input: String,
    langs_input: String,
    settings_msg: Option<String>,
    started: bool,
    update: Option<Release>,
    update_msg: Option<String>,
    updating: bool,
}

fn spawn_image_pool(tx: Sender<Msg>) -> Sender<(String, egui::Context)> {
    let (itx, irx) = channel::<(String, egui::Context)>();
    let irx = Arc::new(Mutex::new(irx));
    for _ in 0..6 {
        let irx = irx.clone();
        let tx = tx.clone();
        std::thread::spawn(move || loop {
            let job = irx.lock().ok().and_then(|r| r.recv().ok());
            let Some((url, ctx)) = job else { break };
            let img = crate::http::CLIENT
                .get(&url)
                .send()
                .ok()
                .and_then(|r| r.bytes().ok())
                .and_then(|b| image::load_from_memory(&b).ok())
                .map(|i| {
                    let i = i.thumbnail(300, 450).to_rgba8();
                    ColorImage::from_rgba_unmultiplied(
                        [i.width() as usize, i.height() as usize],
                        i.as_raw(),
                    )
                });
            let _ = tx.send(Msg::Image(url, img));
            ctx.request_repaint();
        });
    }
    itx
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let mut style = (*cc.egui_ctx.global_style()).clone();
        style.visuals = egui::Visuals::dark();
        style.spacing.item_spacing = Vec2::new(8.0, 8.0);
        cc.egui_ctx.set_global_style(style);

        let cfg = Config::load();
        let (tx, rx) = channel();
        let img_tx = spawn_image_pool(tx.clone());
        let tab = if cfg.api_key.is_empty() { Tab::Settings } else { Tab::Browse(Kind::Movie) };
        Self {
            key_input: cfg.api_key.clone(),
            player_input: cfg.player.clone(),
            langs_input: cfg.sub_langs.join(", "),
            cfg,
            tx,
            rx,
            img_tx,
            tab,
            query: String::new(),
            results: vec![],
            catalog_loading: false,
            catalog_req: 0,
            catalog_error: None,
            detail: None,
            images: HashMap::new(),
            watch: None,
            last_link: None,
            toast: None,
            library: vec![],
            lib_loading: false,
            lib_error: None,
            settings_msg: None,
            started: false,
            update: None,
            update_msg: None,
            updating: false,
        }
    }

    fn tb(&self) -> TorBox {
        TorBox::new(self.cfg.api_key.clone())
    }

    fn kind(&self) -> Kind {
        match self.tab {
            Tab::Browse(k) => k,
            _ => Kind::Movie,
        }
    }

    // ---------------- arka plan işleri ----------------

    fn load_catalog(&mut self, ctx: &egui::Context) {
        self.catalog_req += 1;
        let id = self.catalog_req;
        let kind = self.kind();
        let q = self.query.clone();
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        self.catalog_loading = true;
        self.catalog_error = None;
        std::thread::spawn(move || {
            let _ = tx.send(Msg::Catalog(id, catalog::catalog(kind, &q)));
            ctx.request_repaint();
        });
    }

    fn open_detail(&mut self, p: Preview, ctx: &egui::Context) {
        let tx = self.tx.clone();
        let ctx2 = ctx.clone();
        let pp = p.clone();
        std::thread::spawn(move || {
            let _ = tx.send(Msg::Meta(pp.id.clone(), catalog::meta(&pp)));
            ctx2.request_repaint();
        });
        self.detail = Some(Detail {
            preview: p,
            meta: None,
            loading: true,
            season: 1,
            target: None,
            target_key: String::new(),
            sources: vec![],
            sources_loading: false,
            warnings: vec![],
            autoplay: false,
        });
    }

    fn find_sources(&mut self, target: Target, autoplay: bool, ctx: &egui::Context) {
        let Some(d) = self.detail.as_mut() else { return };
        let key = format!("{:?}{:?}{:?}{:?}", target.imdb, target.season, target.episode, target.kitsu);
        d.target = Some(target.clone());
        d.target_key = key.clone();
        d.sources.clear();
        d.warnings.clear();
        d.sources_loading = true;
        d.autoplay = autoplay;
        let tb = self.tb();
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let (list, warn) = sources::find(&tb, &target);
            let _ = tx.send(Msg::Sources(key, list, warn));
            ctx.request_repaint();
        });
    }

    fn start_watch(&mut self, target: Target, source: Source, ctx: &egui::Context) {
        if self.watch.is_some() {
            self.toast = Some(("Zaten bir video hazırlanıyor".into(), true));
            return;
        }
        let cancel = Arc::new(AtomicBool::new(false));
        let label = match (target.season, target.episode) {
            (Some(s), Some(e)) => format!("{} S{s:02}E{e:02}", target.title),
            _ => target.title.clone(),
        };
        self.watch = Some(WatchJob { label, progress: "Başlıyor…".into(), cancel: cancel.clone() });
        let tb = self.tb();
        let cfg = self.cfg.clone();
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let ptx = tx.clone();
            let pctx = ctx.clone();
            let res = play::watch(&tb, &cfg, &target, &source, cancel, move |p| {
                let _ = ptx.send(Msg::WatchProgress(p));
                pctx.request_repaint();
            });
            let _ = tx.send(Msg::WatchDone(res));
            ctx.request_repaint();
        });
    }

    fn play_library_file(&mut self, torrent_id: i64, file: TbFile, ctx: &egui::Context) {
        let tb = self.tb();
        let cfg = self.cfg.clone();
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        self.watch = Some(WatchJob {
            label: file.short_name.clone(),
            progress: "Akış linki alınıyor…".into(),
            cancel: Arc::new(AtomicBool::new(false)),
        });
        std::thread::spawn(move || {
            let _ = tx.send(Msg::WatchDone(play::play_file(&tb, &cfg, torrent_id, &file)));
            ctx.request_repaint();
        });
    }

    fn load_library(&mut self, ctx: &egui::Context) {
        let tb = self.tb();
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        self.lib_loading = true;
        self.lib_error = None;
        std::thread::spawn(move || {
            let _ = tx.send(Msg::Library(tb.my_list()));
            ctx.request_repaint();
        });
    }

    /// `manual`: kullanıcı butona bastıysa "güncelsiniz" mesajı da gösterilir.
    fn check_update(&mut self, ctx: &egui::Context, manual: bool) {
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        if manual {
            self.update_msg = Some("Kontrol ediliyor…".into());
        }
        std::thread::spawn(move || {
            let _ = tx.send(Msg::UpdateCheck(manual, updater::check()));
            ctx.request_repaint();
        });
    }

    fn install_update(&mut self, ctx: &egui::Context) {
        let Some(rel) = self.update.clone() else { return };
        self.updating = true;
        self.update_msg = Some(format!("v{} indiriliyor…", rel.version));
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(Msg::UpdateInstalled(updater::install(&rel)));
            ctx.request_repaint();
        });
    }

    fn update_banner(&mut self, ui: &mut egui::Ui) {
        let Some(rel) = self.update.clone() else { return };
        let ctx = ui.ctx().clone();
        egui::Frame::new()
            .fill(Color32::from_rgb(20, 70, 110))
            .corner_radius(6.0)
            .inner_margin(8.0)
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(format!("Yeni sürüm var: v{} (şu an v{})", rel.version, updater::CURRENT)).strong());
                    if self.updating {
                        ui.spinner();
                    } else if rel.asset_url.is_some() {
                        if ui.button("Şimdi güncelle").clicked() {
                            self.install_update(&ctx);
                        }
                    } else {
                        ui.hyperlink_to("Release sayfasını aç", &rel.page);
                    }
                    if let Some(m) = &self.update_msg {
                        ui.label(m);
                    }
                    if !self.updating && ui.small_button("Sonra").clicked() {
                        self.update = None;
                    }
                });
                if !rel.notes.trim().is_empty() {
                    ui.collapsing("Neler yeni?", |ui| ui.label(&rel.notes));
                }
            });
    }

    fn texture(&mut self, url: &str, ctx: &egui::Context) -> Option<TextureHandle> {
        match self.images.get(url) {
            Some(Img::Ready(t)) => Some(t.clone()),
            Some(_) => None,
            None => {
                self.images.insert(url.to_string(), Img::Loading);
                let _ = self.img_tx.send((url.to_string(), ctx.clone()));
                None
            }
        }
    }

    fn process_messages(&mut self, ctx: &egui::Context) {
        while let Ok(msg) = self.rx.try_recv() {
            match msg {
                Msg::Catalog(id, res) if id == self.catalog_req => {
                    self.catalog_loading = false;
                    match res {
                        Ok(list) => self.results = list,
                        Err(e) => self.catalog_error = Some(e),
                    }
                }
                Msg::Catalog(..) => {}
                Msg::Meta(id, res) => {
                    if let Some(d) = self.detail.as_mut().filter(|d| d.preview.id == id) {
                        d.loading = false;
                        match res {
                            Ok(m) => {
                                d.season = m
                                    .episodes
                                    .iter()
                                    .map(|e| e.season)
                                    .find(|s| *s > 0)
                                    .unwrap_or(1);
                                d.meta = Some(m);
                            }
                            Err(e) => d.warnings.push(e),
                        }
                    }
                }
                Msg::Sources(key, list, warn) => {
                    let mut auto: Option<(Target, Source)> = None;
                    if let Some(d) = self.detail.as_mut().filter(|d| d.target_key == key) {
                        d.sources_loading = false;
                        d.sources = list;
                        d.warnings = warn;
                        if d.autoplay {
                            d.autoplay = false;
                            let only_cached = self.cfg.only_cached;
                            if let (Some(t), Some(s)) = (
                                d.target.clone(),
                                d.sources.iter().find(|s| !only_cached || s.cached).cloned(),
                            ) {
                                auto = Some((t, s));
                            } else {
                                self.toast = Some(("Uygun kaynak bulunamadı".into(), true));
                            }
                        }
                    }
                    if let Some((t, s)) = auto {
                        self.start_watch(t, s, ctx);
                    }
                }
                Msg::Image(url, img) => {
                    let state = match img {
                        Some(ci) => Img::Ready(ctx.load_texture(&url, ci, Default::default())),
                        None => Img::Failed,
                    };
                    self.images.insert(url, state);
                }
                Msg::WatchProgress(p) => {
                    if let Some(w) = self.watch.as_mut() {
                        w.progress = p;
                    }
                }
                Msg::WatchDone(res) => {
                    self.watch = None;
                    match res {
                        Ok(o) => {
                            self.last_link = Some(o.url.clone());
                            let failed = o.player.is_none();
                            let text = match o.player {
                                Some(p) => format!("{p} ile oynatılıyor. {}", o.note),
                                None => format!("Link hazır ama oynatıcı açılamadı: {}", o.note),
                            };
                            self.toast = Some((text, failed));
                        }
                        Err(e) => self.toast = Some((e, true)),
                    }
                }
                Msg::Library(res) => {
                    self.lib_loading = false;
                    match res {
                        Ok(l) => self.library = l,
                        Err(e) => self.lib_error = Some(e),
                    }
                }
                Msg::UpdateCheck(manual, res) => match res {
                    Ok(Some(rel)) => {
                        self.update_msg = None;
                        self.update = Some(rel);
                    }
                    Ok(None) => {
                        if manual {
                            self.update_msg = Some(format!("Güncelsiniz (v{}).", updater::CURRENT));
                        }
                    }
                    Err(e) => {
                        if manual {
                            self.update_msg = Some(e);
                        }
                    }
                },
                Msg::UpdateInstalled(res) => {
                    self.updating = false;
                    match res {
                        Ok(exe) => updater::restart(&exe),
                        Err(e) => self.update_msg = Some(e),
                    }
                }
                Msg::KeyTest(res) => {
                    self.settings_msg = Some(match res {
                        Ok(s) => format!("Bağlantı başarılı: {s}"),
                        Err(e) => format!("Hata: {e}"),
                    });
                }
            }
        }
    }

    // ---------------- arayüz ----------------

    fn top_bar(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        ui.horizontal(|ui| {
            ui.heading(RichText::new("torbank").strong());
            ui.separator();
            for k in [Kind::Movie, Kind::Series, Kind::Anime] {
                if ui.selectable_label(self.tab == Tab::Browse(k), k.label()).clicked() {
                    if self.tab != Tab::Browse(k) {
                        self.tab = Tab::Browse(k);
                        self.detail = None;
                        self.results.clear();
                        self.load_catalog(&ctx);
                    } else {
                        self.detail = None;
                    }
                }
            }
            if ui.selectable_label(self.tab == Tab::Library, "TorBox Kütüphanem").clicked() {
                self.tab = Tab::Library;
                self.load_library(&ctx);
            }
            if ui.selectable_label(self.tab == Tab::Settings, "Ayarlar").clicked() {
                self.tab = Tab::Settings;
            }
            if let Tab::Browse(_) = self.tab {
                ui.separator();
                let r = ui.add(
                    egui::TextEdit::singleline(&mut self.query)
                        .hint_text("Ara: film, dizi, anime…")
                        .desired_width(260.0),
                );
                let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                if ui.button("Ara").clicked() || enter {
                    self.detail = None;
                    self.load_catalog(&ctx);
                }
                if !self.query.is_empty() && ui.button("Temizle").clicked() {
                    self.query.clear();
                    self.detail = None;
                    self.load_catalog(&ctx);
                }
            }
        });
    }

    fn status_bar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_wrapped(|ui| {
            if let Some(w) = &self.watch {
                ui.spinner();
                ui.label(RichText::new(&w.label).strong());
                ui.label(&w.progress);
                if ui.button("İptal").clicked() {
                    w.cancel.store(true, Ordering::Relaxed);
                }
            } else if let Some((t, err)) = &self.toast {
                let color = if *err { Color32::LIGHT_RED } else { Color32::LIGHT_GREEN };
                ui.label(RichText::new(t).color(color));
                if ui.small_button("Kapat").clicked() {
                    self.toast = None;
                }
            } else {
                ui.label(RichText::new("Hazır").weak());
            }
            if let Some(link) = &self.last_link {
                if ui.small_button("Son linki kopyala").clicked() {
                    ui.ctx().copy_text(link.clone());
                }
            }
        });
    }

    fn grid(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        if self.catalog_loading {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label("Yükleniyor…");
            });
        }
        if let Some(e) = &self.catalog_error {
            ui.colored_label(Color32::LIGHT_RED, e);
        }
        if !self.catalog_loading && self.results.is_empty() && self.catalog_error.is_none() {
            ui.label("Sonuç yok.");
        }
        let mut clicked: Option<Preview> = None;
        let results = self.results.clone();
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            let per_row = ((ui.available_width() + 8.0) / (CARD_W + 8.0)).floor().max(1.0) as usize;
            for row in results.chunks(per_row) {
                ui.horizontal_top(|ui| {
                    for p in row {
                        if self.card(ui, p, &ctx) {
                            clicked = Some(p.clone());
                        }
                    }
                });
                ui.add_space(6.0);
            }
        });
        if let Some(p) = clicked {
            self.open_detail(p, &ctx);
        }
    }

    fn card(&mut self, ui: &mut egui::Ui, p: &Preview, ctx: &egui::Context) -> bool {
        let tex = p.poster.as_deref().and_then(|u| self.texture(u, ctx));
        let resp = ui
            .vertical(|ui| {
                ui.set_width(CARD_W);
                let size = Vec2::new(CARD_W, CARD_H);
                let r = match tex {
                    Some(t) => ui.add(
                        egui::Image::new((t.id(), size))
                            .corner_radius(6.0)
                            .sense(egui::Sense::click()),
                    ),
                    None => {
                        let (rect, r) = ui.allocate_exact_size(size, egui::Sense::click());
                        ui.painter().rect_filled(rect, 6.0, Color32::from_gray(40));
                        ui.painter().text(
                            rect.center(),
                            egui::Align2::CENTER_CENTER,
                            "?",
                            egui::FontId::proportional(32.0),
                            Color32::GRAY,
                        );
                        r
                    }
                };
                let t = ui.add(
                    egui::Label::new(RichText::new(&p.name).strong())
                        .truncate()
                        .sense(egui::Sense::click()),
                );
                if let Some(y) = &p.year {
                    ui.label(RichText::new(y).weak().small());
                }
                r.clicked() || t.clicked()
            })
            .inner;
        resp
    }

    fn detail_view(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let Some(d) = self.detail.as_ref() else { return };
        let preview = d.preview.clone();
        let meta = d.meta.clone();
        let loading = d.loading;

        let mut back = false;
        let mut want_sources: Option<(Target, bool)> = None;
        let mut want_watch: Option<(Target, Source)> = None;
        let mut new_season: Option<u32> = None;

        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            if ui.button("< Geri").clicked() {
                back = true;
            }
            ui.horizontal_top(|ui| {
                let poster = meta
                    .as_ref()
                    .and_then(|m| m.preview.poster.clone())
                    .or(preview.poster.clone());
                if let Some(t) = poster.as_deref().and_then(|u| self.texture(u, &ctx)) {
                    ui.add(egui::Image::new((t.id(), Vec2::new(200.0, 296.0))).corner_radius(8.0));
                }
                ui.vertical(|ui| {
                    ui.heading(RichText::new(&preview.name).size(26.0).strong());
                    if loading {
                        ui.spinner();
                    }
                    if let Some(m) = &meta {
                        ui.horizontal_wrapped(|ui| {
                            if let Some(y) = &m.preview.year {
                                ui.label(y);
                            }
                            if let Some(r) = &m.rating {
                                ui.label(format!("IMDb {r}"));
                            }
                            if let Some(rt) = &m.runtime {
                                ui.label(rt.clone());
                            }
                            if !m.genres.is_empty() {
                                ui.label(RichText::new(m.genres.join(" · ")).weak());
                            }
                        });
                        ui.add_space(4.0);
                        ui.label(&m.description);
                        ui.add_space(8.0);
                        let is_movie = m.episodes.is_empty();
                        if is_movie {
                            let t = catalog::movie_target(m);
                            ui.horizontal(|ui| {
                                if ui
                                    .add(egui::Button::new(RichText::new("En iyi kalitede izle").size(18.0)))
                                    .clicked()
                                {
                                    want_sources = Some((t.clone(), true));
                                }
                                if ui.button("Kaynakları göster").clicked() {
                                    want_sources = Some((t, false));
                                }
                            });
                        }
                    }
                });
            });

            if let Some(m) = &meta {
                if !m.episodes.is_empty() {
                    ui.separator();
                    let seasons: BTreeSet<u32> = m.episodes.iter().map(|e| e.season).collect();
                    let d = self.detail.as_ref().unwrap();
                    ui.horizontal_wrapped(|ui| {
                        ui.label("Sezon:");
                        for s in &seasons {
                            let label = if *s == 0 { "Özel".to_string() } else { s.to_string() };
                            if ui.selectable_label(d.season == *s, label).clicked() {
                                new_season = Some(*s);
                            }
                        }
                    });
                    let eps: Vec<&Episode> = m.episodes.iter().filter(|e| e.season == d.season).collect();
                    let current = d.target.clone();
                    egui::Grid::new("eps").striped(true).num_columns(3).show(ui, |ui| {
                        for e in eps {
                            let selected = current
                                .as_ref()
                                .map(|t| t.season == e.target.season && t.episode == e.target.episode && t.kitsu == e.target.kitsu)
                                .unwrap_or(false);
                            ui.label(RichText::new(format!("{}. bölüm", e.episode)).strong());
                            ui.label(if selected { RichText::new(&e.title).color(Color32::LIGHT_BLUE) } else { RichText::new(&e.title) });
                            ui.horizontal(|ui| {
                                if ui.button("İzle").clicked() {
                                    want_sources = Some((e.target.clone(), true));
                                }
                                if ui.button("Kaynaklar").clicked() {
                                    want_sources = Some((e.target.clone(), false));
                                }
                            });
                            ui.end_row();
                        }
                    });
                }
            }

            let d = self.detail.as_ref().unwrap();
            if d.target.is_some() {
                ui.separator();
                ui.heading("Kaynaklar");
                if d.sources_loading {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label("TorBox ve Torrentio'da aranıyor, önbellek kontrol ediliyor…");
                    });
                }
                if !d.warnings.is_empty() {
                    if d.sources.is_empty() {
                        for w in &d.warnings {
                            ui.colored_label(Color32::from_rgb(230, 180, 80), format!("Uyarı: {w}"));
                        }
                    } else {
                        ui.collapsing(RichText::new("Bazı kaynak servislerine ulaşılamadı (ayrıntı)").weak().small(), |ui| {
                            for w in &d.warnings {
                                ui.label(RichText::new(w).weak().small());
                            }
                        });
                    }
                }
                if !d.sources_loading && d.sources.is_empty() {
                    ui.label("Kaynak bulunamadı.");
                }
                let only_cached = self.cfg.only_cached;
                let target = d.target.clone().unwrap();
                egui::Grid::new("sources").striped(true).num_columns(6).show(ui, |ui| {
                    for s in d.sources.iter().filter(|s| !only_cached || s.cached).take(80) {
                        if s.cached {
                            ui.label(RichText::new("Anında").color(Color32::LIGHT_GREEN));
                        } else {
                            ui.label(RichText::new("İndirilecek").weak());
                        }
                        ui.horizontal(|ui| {
                            for t in &s.tags {
                                let c = match *t {
                                    "4K" | "REMUX" | "IMAX" => Color32::GOLD,
                                    "Dolby Vision" | "HDR" | "HDR10+" | "Atmos" => Color32::from_rgb(140, 190, 255),
                                    "CAM" => Color32::LIGHT_RED,
                                    _ => Color32::LIGHT_GRAY,
                                };
                                ui.label(RichText::new(*t).color(c).strong().small());
                            }
                        });
                        ui.scope(|ui| {
                            ui.set_max_width(460.0);
                            ui.add(egui::Label::new(RichText::new(&s.title).small()).truncate())
                                .on_hover_text(format!("{}\nKaynak: {}", s.title, s.origin));
                        });
                        ui.label(s.size.map(human_size).unwrap_or_default());
                        ui.label(s.seeders.map(|x| format!("{x} seed")).unwrap_or_default());
                        if ui.button("İzle").clicked() {
                            want_watch = Some((target.clone(), s.clone()));
                        }
                        ui.end_row();
                    }
                });
            }
        });

        if back {
            self.detail = None;
            return;
        }
        if let Some(s) = new_season {
            if let Some(d) = self.detail.as_mut() {
                d.season = s;
            }
        }
        if let Some((t, auto)) = want_sources {
            self.find_sources(t, auto, &ctx);
        }
        if let Some((t, s)) = want_watch {
            self.start_watch(t, s, &ctx);
        }
    }

    fn library_view(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        ui.horizontal(|ui| {
            ui.heading("TorBox Kütüphanem");
            if ui.button("Yenile").clicked() {
                self.load_library(&ctx);
            }
            if self.lib_loading {
                ui.spinner();
            }
        });
        if let Some(e) = &self.lib_error {
            ui.colored_label(Color32::LIGHT_RED, e);
        }
        let mut play: Option<(i64, TbFile)> = None;
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            for t in &self.library {
                let state = if t.ready() {
                    RichText::new("hazır").color(Color32::LIGHT_GREEN)
                } else {
                    let pct = if t.progress <= 1.0 { t.progress * 100.0 } else { t.progress };
                    RichText::new(format!("{} %{pct:.0}", t.download_state)).weak()
                };
                egui::CollapsingHeader::new(format!("{}  ({})", t.name, human_size(t.size)))
                    .id_salt(t.id)
                    .show(ui, |ui| {
                        ui.label(state);
                        for f in t.files.iter().filter(|f| play::is_video(&f.name)) {
                            ui.horizontal(|ui| {
                                if ui.add_enabled(t.ready(), egui::Button::new("Oynat")).clicked() {
                                    play = Some((t.id, f.clone()));
                                }
                                ui.label(&f.short_name);
                                ui.label(RichText::new(human_size(f.size)).weak());
                            });
                        }
                    });
            }
        });
        if let Some((id, f)) = play {
            self.play_library_file(id, f, &ctx);
        }
    }

    fn settings_view(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        ui.heading("Ayarlar");
        ui.add_space(6.0);
        egui::Grid::new("settings").num_columns(2).spacing([12.0, 10.0]).show(ui, |ui| {
            ui.label("TorBox API anahtarı");
            ui.add(egui::TextEdit::singleline(&mut self.key_input).password(true).desired_width(360.0));
            ui.end_row();
            ui.label("Oynatıcı");
            ui.add(egui::TextEdit::singleline(&mut self.player_input).hint_text("mpv").desired_width(360.0));
            ui.end_row();
            ui.label("Altyazı dilleri");
            ui.add(egui::TextEdit::singleline(&mut self.langs_input).hint_text("tur, eng").desired_width(360.0));
            ui.end_row();
            ui.label("");
            ui.checkbox(&mut self.cfg.only_cached, "Sadece anında açılan (önbellekteki) kaynakları göster");
            ui.end_row();
        });
        ui.horizontal(|ui| {
            if ui.button("Kaydet").clicked() {
                self.cfg.api_key = self.key_input.trim().to_string();
                self.cfg.player = self.player_input.trim().to_string();
                self.cfg.sub_langs = self
                    .langs_input
                    .split(',')
                    .map(|s| s.trim().to_lowercase())
                    .filter(|s| !s.is_empty())
                    .collect();
                self.settings_msg = Some(match self.cfg.save() {
                    Ok(p) => format!("Kaydedildi: {}", p.display()),
                    Err(e) => format!("Kaydedilemedi: {e}"),
                });
            }
            if ui.button("Bağlantıyı test et").clicked() {
                let tb = TorBox::new(self.key_input.trim().to_string());
                let tx = self.tx.clone();
                let ctx = ctx.clone();
                self.settings_msg = Some("Test ediliyor…".into());
                std::thread::spawn(move || {
                    let res = tb.me().map(|v| {
                        let email = v.get("email").and_then(|x| x.as_str()).unwrap_or("?");
                        let plan = v.get("plan").map(|p| p.to_string()).unwrap_or_default();
                        format!("{email} (plan {plan})")
                    });
                    let _ = tx.send(Msg::KeyTest(res));
                    ctx.request_repaint();
                });
            }
        });
        if let Some(m) = &self.settings_msg {
            ui.label(m);
        }
        ui.add_space(12.0);
        ui.label(RichText::new(
            "API anahtarı yalnızca bu bilgisayardaki ayar dosyasında saklanır, repoya girmez. \
             TORBOX_API_KEY ortam değişkeni varsa o önceliklidir. \
             Oynatma için mpv önerilir (gömülü + harici altyazı, 4K/HDR desteği).",
        ).weak());
        if let Some(p) = Config::path() {
            ui.label(RichText::new(format!("Ayar dosyası: {}", p.display())).weak().small());
        }
        ui.add_space(12.0);
        ui.separator();
        ui.horizontal(|ui| {
            ui.label(format!("Sürüm: v{}", updater::CURRENT));
            if ui.button("Güncellemeleri kontrol et").clicked() {
                self.check_update(&ctx, true);
            }
            if self.update.is_none() {
                if let Some(m) = &self.update_msg {
                    ui.label(m);
                }
            }
        });
    }
}

impl eframe::App for App {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if !self.started {
            self.started = true;
            self.check_update(ctx, false);
            if let Tab::Browse(_) = self.tab {
                self.load_catalog(ctx);
            }
        }
        self.process_messages(ctx);
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        egui::Panel::top("top").show(ui, |ui| {
            ui.add_space(4.0);
            self.top_bar(ui);
            ui.add_space(2.0);
        });
        egui::Panel::bottom("status").show(ui, |ui| {
            self.status_bar(ui);
        });
        egui::CentralPanel::default().show(ui, |ui| {
            self.update_banner(ui);
            self.central(ui);
        });
    }
}

impl App {
    fn central(&mut self, ui: &mut egui::Ui) {
        match self.tab {
            Tab::Settings => self.settings_view(ui),
            Tab::Library => self.library_view(ui),
            Tab::Browse(_) => {
                if self.cfg.api_key.is_empty() {
                    ui.colored_label(
                        Color32::from_rgb(230, 180, 80),
                        "TorBox API anahtarı ayarlanmamış. Ayarlar sekmesinden ekleyin.",
                    );
                }
                if self.detail.is_some() {
                    self.detail_view(ui);
                } else {
                    self.grid(ui);
                }
            }
        }
    }
}
