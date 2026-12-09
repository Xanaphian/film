//! Arayüz (egui).

use crate::catalog::{self, Kind, Meta, Preview, Target};
use crate::config::Config;
use crate::history::{self, Entry};
use crate::play::{self, Event, Outcome, PlayOptions};
use crate::social::{self, SocialUi};
use crate::sources::{self, human_size, Source};
use crate::theme::{self as t, BadgeKind};
use crate::torbox::{TbFile, TbTorrent, TorBox};
use crate::updater::{self, Release};
use egui::{Align, Color32, ColorImage, CornerRadius, Layout, Pos2, Rect, RichText, Sense, Stroke, TextureHandle, Ui, Vec2};
use std::collections::{BTreeSet, HashMap};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};

const PAD: f32 = 36.0;
const GAP: f32 = 14.0;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    Home,
    Browse(Kind),
    Search,
    Library,
    Settings,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Slot {
    Home(Kind),
    Browse,
    Search(Kind),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Filter {
    All,
    Uhd,
    Dv,
    Atmos,
    Remux,
    Ready,
}

impl Filter {
    fn label(self) -> &'static str {
        match self {
            Filter::All => "Tümü",
            Filter::Uhd => "4K",
            Filter::Dv => "Dolby Vision",
            Filter::Atmos => "Atmos",
            Filter::Remux => "Remux",
            Filter::Ready => "Hemen hazır",
        }
    }
    fn matches(self, s: &Source) -> bool {
        match self {
            Filter::All => true,
            Filter::Uhd => s.tags.contains(&"4K"),
            Filter::Dv => s.tags.contains(&"Dolby Vision"),
            Filter::Atmos => s.tags.contains(&"Atmos"),
            Filter::Remux => s.tags.contains(&"REMUX"),
            Filter::Ready => s.cached,
        }
    }
}

enum Msg {
    Catalog(Slot, u64, Result<Vec<Preview>, String>),
    Meta(String, Result<Meta, String>),
    Sources(String, Vec<Source>, Vec<String>),
    Image(String, Option<ColorImage>),
    Watch(Event),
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

#[derive(Default)]
struct Row {
    items: Vec<Preview>,
    loading: bool,
    error: Option<String>,
    req: u64,
}

struct Detail {
    preview: Preview,
    meta: Option<Meta>,
    loading: bool,
    error: Option<String>,
    season: u32,
    target: Option<Target>,
    target_key: String,
    sources: Vec<Source>,
    sources_loading: bool,
    warnings: Vec<String>,
    autoplay: bool,
    filter: Filter,
}

struct Playback {
    label: String,
    status: String,
    playing: bool,
    position: f64,
    duration: f64,
    cancel: Arc<AtomicBool>,
    entry: Option<Entry>,
    /// Gömülü oynatıcıya girdi iletimi (Windows)
    remote: Option<crate::player::Remote>,
}

enum Action {
    Nav(Page),
    Open(Preview),
    Back,
    FindSources(Target, bool),
    Watch(Target, Source),
    Resume(Entry),
    Forget(String),
    Season(u32),
    Filter(Filter),
    PlayLib(i64, TbFile),
    HeroIndex(usize),
    Search,
}

pub struct App {
    cfg: Config,
    wid: Option<i64>,
    tx: Sender<Msg>,
    rx: Receiver<Msg>,
    img_tx: Sender<(String, (u32, u32), egui::Context)>,
    page: Page,
    query: String,
    rows: HashMap<Slot, Row>,
    detail: Option<Detail>,
    images: HashMap<String, Img>,
    logo: Option<egui::TextureHandle>,
    adv_open: bool,
    playback: Option<Playback>,
    last_link: Option<String>,
    toast: Option<(String, bool, f64)>,
    library: Vec<TbTorrent>,
    lib_loading: bool,
    lib_error: Option<String>,
    history: Vec<Entry>,
    hero_index: usize,
    hero_changed: f64,
    key_input: String,
    player_input: String,
    langs_input: String,
    settings_msg: Option<String>,
    update: Option<Release>,
    update_msg: Option<String>,
    updating: bool,
    started: bool,
    req_counter: u64,
    /// Hesap, profil ve sosyal özellikler
    social: SocialUi,
}

fn spawn_image_pool(tx: Sender<Msg>) -> Sender<(String, (u32, u32), egui::Context)> {
    let (itx, irx) = channel::<(String, (u32, u32), egui::Context)>();
    let irx = Arc::new(Mutex::new(irx));
    for _ in 0..6 {
        let irx = irx.clone();
        let tx = tx.clone();
        std::thread::spawn(move || loop {
            let job = irx.lock().ok().and_then(|r| r.recv().ok());
            let Some((url, (w, h), ctx)) = job else { break };
            let img = crate::http::CLIENT
                .get(&url)
                .send()
                .ok()
                .and_then(|r| r.bytes().ok())
                .and_then(|b| image::load_from_memory(&b).ok())
                .map(|i| {
                    let i = i.thumbnail(w, h).to_rgba8();
                    ColorImage::from_rgba_unmultiplied([i.width() as usize, i.height() as usize], i.as_raw())
                });
            let _ = tx.send(Msg::Image(url, img));
            ctx.request_repaint();
        });
    }
    itx
}

/// Pencere kimliği (mpv'yi uygulamanın içine gömmek için).
fn window_id(cc: &eframe::CreationContext<'_>) -> Option<i64> {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    let h = cc.window_handle().ok()?;
    match h.as_raw() {
        RawWindowHandle::Win32(w) => Some(w.hwnd.get() as i64),
        RawWindowHandle::Xlib(x) => Some(x.window as i64),
        RawWindowHandle::Xcb(x) => Some(x.window.get() as i64),
        _ => None,
    }
}

fn year_kind(p: &Preview) -> String {
    let k = match p.kind {
        Kind::Movie => "Film",
        Kind::Series => "Dizi",
        Kind::Anime => "Anime",
    };
    match &p.year {
        Some(y) => format!("{} · {k}", y.trim_end_matches('–').trim_end_matches('-')),
        None => k.to_string(),
    }
}

fn clip(s: &str, n: usize) -> String {
    if s.chars().count() <= n {
        s.to_string()
    } else {
        let cut: String = s.chars().take(n).collect();
        format!("{}…", cut.trim_end())
    }
}

fn target_key(t: &Target) -> String {
    match (&t.imdb, t.season, t.episode, &t.kitsu) {
        (_, _, _, Some((k, e))) => format!("kitsu:{k}:{e}"),
        (Some(i), Some(s), Some(e), _) => format!("{i}:{s}:{e}"),
        (Some(i), _, _, _) => i.clone(),
        _ => t.title.clone(),
    }
}

/// Başlıktan ses bilgisini çıkar.
fn audio_label(title: &str) -> String {
    let u = title.to_uppercase().replace(['.', '_'], " ");
    let mut parts = Vec::new();
    for (pat, name) in [
        ("TRUEHD", "Dolby TrueHD"),
        ("DTS-HD", "DTS-HD MA"),
        ("DTS-X", "DTS:X"),
        ("DDP", "Dolby Digital+"),
        ("EAC3", "Dolby Digital+"),
        ("DD5", "Dolby Digital"),
        ("AC3", "Dolby Digital"),
        ("AAC", "AAC"),
        ("FLAC", "FLAC"),
        ("OPUS", "Opus"),
    ] {
        if u.contains(pat) {
            parts.push(name);
            break;
        }
    }
    if u.contains("ATMOS") {
        parts.push("Atmos");
    }
    for (ch, label) in [("7 1", "7.1"), ("5 1", "5.1"), ("2 0", "2.0")] {
        if u.contains(ch) {
            parts.push(label);
            break;
        }
    }
    if parts.is_empty() {
        "Belirtilmemiş".into()
    } else {
        parts.join(" ")
    }
}

fn video_label(s: &Source) -> String {
    let res = s
        .tags
        .iter()
        .find(|x| ["4K", "1440p", "1080p", "720p", "SD"].contains(x))
        .copied()
        .unwrap_or("?");
    let hdr = if s.tags.contains(&"Dolby Vision") {
        "Dolby Vision"
    } else if s.tags.contains(&"HDR10+") {
        "HDR10+"
    } else if s.tags.contains(&"HDR") {
        "HDR"
    } else {
        "SDR"
    };
    format!("{res} · {hdr}")
}

fn origin_label(s: &Source) -> String {
    let kind = s
        .tags
        .iter()
        .find(|x| ["REMUX", "BluRay", "WEB-DL", "WEBRip"].contains(x))
        .map(|x| if *x == "REMUX" { "Remux" } else { x })
        .unwrap_or("Bilinmiyor");
    format!("{kind} · {}", s.origin)
}

/// Altyazı görünüm önizlemesi
fn sub_preview(ui: &mut Ui, cfg: &Config) {
    let w = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, 150.0), Sense::hover());
    // basit "sahne": üstten alta koyulaşan gök
    t::vgradient(ui, rect, Color32::from_rgb(70, 92, 120), Color32::from_rgb(18, 20, 26));
    let p = ui.painter();
    p.text(rect.left_top() + Vec2::new(14.0, 12.0), egui::Align2::LEFT_TOP, "Önizleme", t::fm(11.5), Color32::from_rgba_unmultiplied(255, 255, 255, 150));
    let size = 22.0 * crate::config::SUB_SCALES[(cfg.sub_size as usize).min(3)];
    let font = if cfg.sub_style == 2 { t::fd(size) } else { t::fm(size) };
    let color = if cfg.sub_color == 1 {
        let (r, g, b) = crate::config::SUB_YELLOW;
        Color32::from_rgb(r, g, b)
    } else {
        Color32::WHITE
    };
    let text = "Yüzünü bile görmemiştin.";
    let pos = egui::pos2(rect.center().x, rect.bottom() - 22.0);
    let al = egui::Align2::CENTER_BOTTOM;
    match cfg.sub_style {
        1 => {
            p.text(pos + Vec2::new(2.5, 2.5), al, text, font.clone(), Color32::from_black_alpha(200));
        }
        _ => {
            let o = if cfg.sub_style == 2 { 2.4 } else { 1.8 };
            for (dx, dy) in [(-o, 0.0), (o, 0.0), (0.0, -o), (0.0, o), (-o, -o), (o, o), (-o, o), (o, -o)] {
                p.text(pos + Vec2::new(dx, dy), al, text, font.clone(), Color32::BLACK);
            }
        }
    }
    p.text(pos, al, text, font, color);
}

fn load_logo(ctx: &egui::Context) -> Option<egui::TextureHandle> {
    let img = image::load_from_memory(include_bytes!("../assets/logo.png")).ok()?.to_rgba8();
    let ci = ColorImage::from_rgba_unmultiplied([img.width() as usize, img.height() as usize], img.as_raw());
    Some(ctx.load_texture("logo", ci, egui::TextureOptions::LINEAR))
}

fn play_icon(ui: &Ui, c: Pos2, r: f32) {
    ui.painter().circle_filled(c, r, Color32::from_rgba_unmultiplied(255, 255, 255, 235));
    let s = r * 0.42;
    let tri = vec![c + Vec2::new(-s * 0.7, -s), c + Vec2::new(-s * 0.7, s), c + Vec2::new(s, 0.0)];
    ui.painter().add(egui::Shape::convex_polygon(tri, t::BG, Stroke::NONE));
}

fn hover_ring(ui: &Ui, rect: Rect, radius: u8, strong: bool) {
    let c = if strong { t::TEXT } else { Color32::from_rgba_unmultiplied(255, 255, 255, 90) };
    ui.painter().rect_stroke(rect, CornerRadius::same(radius), Stroke::new(1.5, c), egui::StrokeKind::Inside);
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        t::install(&cc.egui_ctx);
        let cfg = Config::load();
        crate::backend::set_base(&cfg);
        let (tx, rx) = channel();
        let img_tx = spawn_image_pool(tx.clone());
        let page = if cfg.effective_key().is_empty() { Page::Settings } else { Page::Home };
        Self {
            key_input: cfg.api_key.clone(),
            player_input: cfg.player.clone(),
            langs_input: cfg.sub_langs.join(", "),
            wid: window_id(cc),
            cfg,
            tx,
            rx,
            img_tx,
            page,
            query: String::new(),
            rows: HashMap::new(),
            detail: None,
            images: HashMap::new(),
            logo: load_logo(&cc.egui_ctx),
            adv_open: false,
            playback: None,
            last_link: None,
            toast: None,
            library: vec![],
            lib_loading: false,
            lib_error: None,
            history: history::load(),
            hero_index: 0,
            hero_changed: 0.0,
            settings_msg: None,
            update: None,
            update_msg: None,
            updating: false,
            started: false,
            req_counter: 0,
            social: SocialUi::default(),
        }
    }

    fn tb(&self) -> TorBox {
        TorBox::new(self.cfg.effective_key())
    }

    fn toast(&mut self, ctx: &egui::Context, text: impl Into<String>, error: bool) {
        self.toast = Some((text.into(), error, ctx.input(|i| i.time)));
    }

    // ------------------------------------------------------------------ işler

    fn load_row(&mut self, slot: Slot, kind: Kind, query: String, ctx: &egui::Context) {
        self.req_counter += 1;
        let id = self.req_counter;
        let row = self.rows.entry(slot).or_default();
        row.loading = true;
        row.error = None;
        row.req = id;
        if slot == Slot::Browse || matches!(slot, Slot::Search(_)) {
            row.items.clear();
        }
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(Msg::Catalog(slot, id, catalog::catalog(kind, &query)));
            ctx.request_repaint();
        });
    }

    fn ensure_row(&mut self, slot: Slot, kind: Kind, ctx: &egui::Context) {
        if !self.rows.contains_key(&slot) {
            self.load_row(slot, kind, String::new(), ctx);
        }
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
            error: None,
            season: 1,
            target: None,
            target_key: String::new(),
            sources: vec![],
            sources_loading: false,
            warnings: vec![],
            autoplay: false,
            filter: Filter::All,
        });
        ctx.data_mut(|d| d.insert_temp(egui::Id::unique("scroll_top"), true));
    }

    fn find_sources(&mut self, target: Target, autoplay: bool, ctx: &egui::Context) {
        let Some(d) = self.detail.as_mut() else { return };
        let key = target_key(&target);
        d.target = Some(target.clone());
        d.target_key = key.clone();
        d.sources.clear();
        d.warnings.clear();
        d.sources_loading = true;
        d.autoplay = autoplay;
        d.filter = Filter::All;
        let tb = self.tb();
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let (list, warn) = sources::find(&tb, &target);
            let _ = tx.send(Msg::Sources(key, list, warn));
            ctx.request_repaint();
        });
    }

    fn history_entry(&self, target: &Target, source: &Source) -> Entry {
        let (meta_id, kind, stype, poster, background) = match &self.detail {
            Some(d) => {
                let p = d.meta.as_ref().map(|m| &m.preview).unwrap_or(&d.preview);
                (p.id.clone(), p.kind.key().to_string(), p.stype.clone(), p.poster.clone(), p.background.clone())
            }
            None => Default::default(),
        };
        let key = target_key(target);
        let prev = self.history.iter().find(|e| e.key == key);
        Entry {
            key,
            meta_id,
            kind,
            stype,
            title: target.title.clone(),
            poster: poster.or_else(|| prev.and_then(|p| p.poster.clone())),
            background: background.or_else(|| prev.and_then(|p| p.background.clone())),
            imdb: target.imdb.clone(),
            season: target.season,
            episode: target.episode,
            kitsu: target.kitsu.clone(),
            hash: source.hash.clone(),
            source_title: source.title.clone(),
            filename: source.filename.clone(),
            position: prev.map(|p| p.position).unwrap_or(0.0),
            duration: prev.map(|p| p.duration).unwrap_or(0.0),
            updated: history::now(),
        }
    }

    fn start_watch(&mut self, target: Target, source: Source, start: Option<f64>, entry: Entry, ctx: &egui::Context) {
        let start = if self.cfg.resume { start } else { None };
        if self.playback.is_some() {
            self.toast(ctx, "Zaten bir video hazırlanıyor", true);
            return;
        }
        let cancel = Arc::new(AtomicBool::new(false));
        let label = match (target.season, target.episode) {
            (Some(s), Some(e)) => format!("{} · S{s:02}E{e:02}", target.title),
            _ => target.title.clone(),
        };
        self.playback = Some(Playback {
            label,
            status: "Hazırlanıyor…".into(),
            playing: false,
            position: 0.0,
            duration: 0.0,
            cancel: cancel.clone(),
            entry: Some(entry),
            remote: None,
        });
        let tb = self.tb();
        let cfg = self.cfg.clone();
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        let wid = self.wid;
        std::thread::spawn(move || {
            let etx = tx.clone();
            let ectx = ctx.clone();
            let res = play::watch(&tb, &cfg, &target, &source, PlayOptions { wid, start }, cancel, move |e| {
                let _ = etx.send(Msg::Watch(e));
                ectx.request_repaint();
            });
            let _ = tx.send(Msg::WatchDone(res));
            ctx.request_repaint();
        });
    }

    fn resume(&mut self, e: Entry, ctx: &egui::Context) {
        let target = Target {
            title: e.title.clone(),
            imdb: e.imdb.clone(),
            season: e.season,
            episode: e.episode,
            kitsu: e.kitsu.clone(),
        };
        let source = Source {
            hash: e.hash.clone(),
            title: e.source_title.clone(),
            size: None,
            seeders: None,
            cached: true,
            origin: String::new(),
            filename: e.filename.clone(),
            score: 0,
            tags: vec![],
        };
        let start = (!e.finished()).then_some(e.position);
        self.start_watch(target, source, start, e, ctx);
    }

    fn play_library_file(&mut self, torrent_id: i64, file: TbFile, ctx: &egui::Context) {
        if self.playback.is_some() {
            return;
        }
        let tb = self.tb();
        let cfg = self.cfg.clone();
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        let cancel = Arc::new(AtomicBool::new(false));
        self.playback = Some(Playback {
            label: file.short_name.clone(),
            status: "Akış linki alınıyor…".into(),
            playing: false,
            position: 0.0,
            duration: 0.0,
            cancel: cancel.clone(),
            entry: None,
            remote: None,
        });
        let wid = self.wid;
        std::thread::spawn(move || {
            let etx = tx.clone();
            let ectx = ctx.clone();
            let res = play::play_file(&tb, &cfg, torrent_id, &file, PlayOptions { wid, start: None }, cancel, move |e| {
                let _ = etx.send(Msg::Watch(e));
                ectx.request_repaint();
            });
            let _ = tx.send(Msg::WatchDone(res));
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

    fn texture(&mut self, url: &str, max: (u32, u32), ctx: &egui::Context) -> Option<TextureHandle> {
        match self.images.get(url) {
            Some(Img::Ready(t)) => Some(t.clone()),
            Some(_) => None,
            None => {
                self.images.insert(url.to_string(), Img::Loading);
                let _ = self.img_tx.send((url.to_string(), max, ctx.clone()));
                None
            }
        }
    }

    fn poster_tex(&mut self, url: Option<&str>, ctx: &egui::Context) -> Option<TextureHandle> {
        url.and_then(|u| self.texture(u, (400, 600), ctx))
    }

    fn backdrop_tex(&mut self, url: Option<&str>, ctx: &egui::Context) -> Option<TextureHandle> {
        url.and_then(|u| self.texture(u, (1920, 1080), ctx))
    }

    fn save_progress(&mut self) {
        if let Some(e) = self.playback.as_ref().and_then(|p| p.entry.clone()) {
            self.social.push_history(&e);
            history::upsert(&mut self.history, e);
            history::save(&self.history);
        }
    }

    fn process_messages(&mut self, ctx: &egui::Context) {
        while let Ok(msg) = self.rx.try_recv() {
            match msg {
                Msg::Catalog(slot, id, res) => {
                    if let Some(row) = self.rows.get_mut(&slot).filter(|r| r.req == id) {
                        row.loading = false;
                        match res {
                            Ok(list) => row.items = list,
                            Err(e) => row.error = Some(e),
                        }
                    }
                }
                Msg::Meta(id, res) => {
                    let last_season = self.history.iter().find(|h| h.meta_id == id).and_then(|h| h.season);
                    if let Some(d) = self.detail.as_mut().filter(|d| d.preview.id == id) {
                        d.loading = false;
                        match res {
                            Ok(m) => {
                                d.season = last_season
                                    .or_else(|| m.episodes.iter().map(|e| e.season).find(|s| *s > 0))
                                    .unwrap_or(1);
                                d.meta = Some(m);
                            }
                            Err(e) => d.error = Some(e),
                        }
                    }
                }
                Msg::Sources(key, list, warn) => {
                    let mut auto: Option<(Target, Source)> = None;
                    let mut none = false;
                    if let Some(d) = self.detail.as_mut().filter(|d| d.target_key == key) {
                        d.sources_loading = false;
                        d.sources = list;
                        d.warnings = warn;
                        if d.autoplay {
                            d.autoplay = false;
                            let only_cached = self.cfg.only_cached;
                            let cfg = &self.cfg;
                            let pick = d
                                .sources
                                .iter()
                                .find(|s| (!only_cached || s.cached) && cfg.quality_ok(&s.tags))
                                .or_else(|| d.sources.iter().find(|s| !only_cached || s.cached))
                                .cloned();
                            match (d.target.clone(), pick) {
                                (Some(t), Some(s)) => auto = Some((t, s)),
                                _ => none = true,
                            }
                        }
                    }
                    if none {
                        self.toast(ctx, "Uygun kaynak bulunamadı", true);
                    }
                    if let Some((tg, s)) = auto {
                        self.watch_with_history(tg, s, ctx);
                    }
                }
                Msg::Image(url, img) => {
                    let state = match img {
                        Some(ci) => Img::Ready(ctx.load_texture(&url, ci, egui::TextureOptions::LINEAR)),
                        None => Img::Failed,
                    };
                    self.images.insert(url, state);
                }
                Msg::Watch(ev) => {
                    let mut save = false;
                    if let Some(p) = self.playback.as_mut() {
                        match ev {
                            Event::Status(s) => p.status = s,
                            Event::Playing { player, url, note, ipc, embedded } => {
                                p.playing = true;
                                if cfg!(windows) && embedded {
                                    p.remote = ipc.map(|i| crate::player::Remote::connect(i, self.wid));
                                }
                                p.status = if note.is_empty() { player } else { note };
                                self.last_link = Some(url);
                                save = true;
                            }
                            Event::Progress(pos, dur) => {
                                p.position = pos;
                                p.duration = dur;
                                if let Some(e) = p.entry.as_mut() {
                                    e.position = pos;
                                    e.duration = dur;
                                    e.updated = history::now();
                                }
                            }
                            Event::Fullscreen(on) => {
                                ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(on));
                            }
                        }
                    }
                    if save {
                        self.save_progress();
                    }
                }
                Msg::WatchDone(res) => {
                    match res {
                        Ok(o) => {
                            if let Some(p) = self.playback.as_mut() {
                                if let Some(e) = p.entry.as_mut() {
                                    if let Some(pos) = o.position {
                                        e.position = pos;
                                    }
                                    if let Some(d) = o.duration {
                                        e.duration = d;
                                    }
                                    if e.filename.is_none() {
                                        e.filename = o.filename.clone();
                                    }
                                }
                            }
                            let played = o.player.is_some();
                            if played {
                                self.save_progress();
                            }
                            self.last_link = Some(o.url.clone());
                            if !played {
                                self.toast(ctx, o.note, true);
                            }
                        }
                        Err(e) => self.toast(ctx, e, true),
                    }
                    self.playback = None;
                }
                Msg::Library(res) => {
                    self.lib_loading = false;
                    match res {
                        Ok(l) => self.library = l,
                        Err(e) => self.lib_error = Some(e),
                    }
                }
                Msg::KeyTest(res) => {
                    self.settings_msg = Some(match res {
                        Ok(s) => format!("Bağlantı başarılı · {s}"),
                        Err(e) => format!("Hata: {e}"),
                    });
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
            }
        }
    }

    fn watch_with_history(&mut self, tg: Target, s: Source, ctx: &egui::Context) {
        let e = self.history_entry(&tg, &s);
        let start = (!e.finished() && e.hash == s.hash && e.position > 0.0).then_some(e.position);
        self.start_watch(tg, s, start, e, ctx);
    }

    fn apply(&mut self, actions: Vec<Action>, ctx: &egui::Context) {
        for a in actions {
            match a {
                Action::Nav(p) => {
                    self.detail = None;
                    let changed = self.page != p;
                    self.page = p;
                    match p {
                        Page::Browse(k) if changed || !self.rows.contains_key(&Slot::Browse) => {
                            self.load_row(Slot::Browse, k, String::new(), ctx)
                        }
                        Page::Library => self.load_library(ctx),
                        _ => {}
                    }
                    ctx.data_mut(|d| d.insert_temp(egui::Id::unique("scroll_top"), true));
                }
                Action::Open(p) => self.open_detail(p, ctx),
                Action::Back => self.detail = None,
                Action::FindSources(tg, auto) => self.find_sources(tg, auto, ctx),
                Action::Watch(tg, s) => self.watch_with_history(tg, s, ctx),
                Action::Resume(e) => self.resume(e, ctx),
                Action::Forget(key) => {
                    self.social.forget_history(&key);
                    self.history.retain(|e| e.key != key);
                    history::save(&self.history);
                }
                Action::Season(s) => {
                    if let Some(d) = self.detail.as_mut() {
                        d.season = s;
                    }
                }
                Action::Filter(f) => {
                    if let Some(d) = self.detail.as_mut() {
                        d.filter = f;
                    }
                }
                Action::PlayLib(id, f) => self.play_library_file(id, f, ctx),
                Action::HeroIndex(i) => {
                    self.hero_index = i;
                    self.hero_changed = ctx.input(|i| i.time);
                }
                Action::Search => {
                    let q = self.query.trim().to_string();
                    if q.is_empty() {
                        continue;
                    }
                    self.detail = None;
                    self.page = Page::Search;
                    for k in [Kind::Movie, Kind::Series, Kind::Anime] {
                        self.load_row(Slot::Search(k), k, q.clone(), ctx);
                    }
                    ctx.data_mut(|d| d.insert_temp(egui::Id::unique("scroll_top"), true));
                }
            }
        }
    }

    // ------------------------------------------------------------------ görünüm

    fn nav(&mut self, ui: &mut Ui, acts: &mut Vec<Action>) {
        // Üst çubuğun boş yerleri pencereyi taşır (çift tık: büyüt/küçült)
        let ctx = ui.ctx().clone();
        let maximized = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
        let top = ui.max_rect().min;
        let drag_rect = egui::Rect::from_min_size(top, Vec2::new(ui.max_rect().width(), 62.0));
        let drag = ui.interact(drag_rect, egui::Id::unique("title-drag"), Sense::click_and_drag());
        if drag.double_clicked() {
            ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(!maximized));
        } else if drag.drag_started() {
            ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
        }
        ui.add_space(14.0);
        ui.horizontal(|ui| {
            ui.add_space(PAD - 8.0);
            let brand = ui
                .scope(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    ui.horizontal(|ui| {
                        if let Some(logo) = &self.logo {
                            ui.add(egui::Image::new((logo.id(), Vec2::splat(36.0))));
                        }
                        ui.label(RichText::new("Watch Naphian").font(t::fd(21.0)).color(t::TEXT));
                    })
                    .response
                })
                .inner
                .interact(Sense::click());
            if brand.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                acts.push(Action::Nav(Page::Home));
            }
            ui.add_space(22.0);
            let items = [
                ("Ana sayfa", Page::Home),
                ("Filmler", Page::Browse(Kind::Movie)),
                ("Diziler", Page::Browse(Kind::Series)),
                ("Anime", Page::Browse(Kind::Anime)),
                ("Kütüphanem", Page::Library),
            ];
            ui.spacing_mut().item_spacing.x = 4.0;
            for (label, p) in items {
                let selected = self.page == p && self.detail.is_none();
                let color = if selected { t::TEXT } else { t::TEXT_DIM };
                let galley = ui.painter().layout_no_wrap(label.to_string(), t::fm(14.0), color);
                let (rect, r) = ui.allocate_exact_size(galley.size() + Vec2::new(24.0, 12.0), Sense::click());
                if selected {
                    ui.painter().rect_filled(rect, CornerRadius::same(255), Color32::from_rgba_unmultiplied(255, 255, 255, 26));
                } else if r.hovered() {
                    ui.painter().rect_filled(rect, CornerRadius::same(255), Color32::from_rgba_unmultiplied(255, 255, 255, 12));
                }
                ui.painter().galley(rect.center() - galley.size() / 2.0, galley, color);
                if r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                    acts.push(Action::Nav(p));
                }
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                ui.add_space(10.0);
                window_buttons(ui, &ctx, maximized);
                ui.add_space(14.0);
                ui.spacing_mut().item_spacing.x = 10.0;
                self.with_social(|s, app| s.nav_buttons(ui, app));
                if t::pill_small(ui, "Ayarlar", self.page == Page::Settings && self.detail.is_none()).clicked() {
                    acts.push(Action::Nav(Page::Settings));
                }
                let edit = egui::TextEdit::singleline(&mut self.query)
                    .hint_text(RichText::new("Film, dizi, anime ara").color(t::TEXT_FAINT))
                    .font(t::f(13.5))
                    .margin(Vec2::new(14.0, 7.0))
                    .desired_width(240.0);
                let r = ui.add(edit);
                if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    acts.push(Action::Search);
                }
            });
        });
        ui.add_space(12.0);
    }

    fn update_banner(&mut self, ui: &mut Ui) {
        let Some(rel) = self.update.clone() else { return };
        let ctx = ui.ctx().clone();
        egui::Frame::new()
            .fill(t::SURFACE_2)
            .inner_margin(egui::Margin::symmetric(PAD as i8, 10))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(format!("Yeni sürüm hazır · v{}", rel.version)).font(t::fs(13.5)));
                    ui.label(RichText::new(format!("şu an v{}", updater::CURRENT)).color(t::TEXT_FAINT).font(t::f(12.5)));
                    if self.updating {
                        ui.spinner();
                    } else if rel.asset_url.is_some() {
                        if t::pill_small(ui, "Şimdi güncelle", true).clicked() {
                            self.install_update(&ctx);
                        }
                    } else {
                        ui.hyperlink_to("Sürüm sayfası", &rel.page);
                    }
                    if let Some(m) = &self.update_msg {
                        ui.label(RichText::new(m).color(t::TEXT_DIM));
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if !self.updating && t::pill_small(ui, "Sonra", false).clicked() {
                            self.update = None;
                        }
                    });
                });
            });
    }

    // ----- poster kartı

    fn poster_card(&mut self, ui: &mut Ui, p: &Preview, w: f32, acts: &mut Vec<Action>) {
        let ctx = ui.ctx().clone();
        let h = w * 1.5;
        let tex = self.poster_tex(p.poster.as_deref(), &ctx);
        ui.allocate_ui_with_layout(Vec2::new(w, h + 52.0), Layout::top_down(Align::Min), |ui| {
            ui.set_width(w);
            ui.spacing_mut().item_spacing.y = 2.0;
            let (rect, r) = ui.allocate_exact_size(Vec2::new(w, h), Sense::click());
            if ui.is_rect_visible(rect) {
                ui.painter().rect_filled(rect, CornerRadius::same(10), t::SURFACE_2);
                if let Some(tx) = &tex {
                    t::paint_cover(ui, rect, tx.id(), tx.resolution_vec2(), 10, Color32::WHITE);
                } else {
                    let g = ui.painter().layout(clip(&p.name, 40), t::fs(14.0), t::TEXT_FAINT, w - 24.0);
                    ui.painter().galley(rect.center() - g.size() / 2.0, g, t::TEXT_FAINT);
                }
                if let Some(rt) = p.rating.as_deref().filter(|r| !r.is_empty()) {
                    let g = ui.painter().layout_no_wrap(format!("★ {rt}"), t::fs(11.5), t::TEXT);
                    let br = Rect::from_min_size(rect.left_bottom() + Vec2::new(8.0, -30.0), g.size() + Vec2::new(12.0, 8.0));
                    ui.painter().rect_filled(br, CornerRadius::same(6), Color32::from_rgba_unmultiplied(0, 0, 0, 170));
                    ui.painter().galley(br.min + Vec2::new(6.0, 4.0), g, t::TEXT);
                }
                if r.hovered() {
                    ui.painter().rect_filled(rect, CornerRadius::same(10), Color32::from_rgba_unmultiplied(255, 255, 255, 14));
                    hover_ring(ui, rect, 10, false);
                }
            }
            ui.add_space(6.0);
            let title = ui.add(egui::Label::new(RichText::new(&p.name).font(t::fs(13.5)).color(t::TEXT)).truncate().sense(Sense::click()));
            ui.label(RichText::new(year_kind(p)).font(t::f(12.0)).color(t::TEXT_FAINT));
            if r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() || title.clicked() {
                acts.push(Action::Open(p.clone()));
            }
        });
    }

    fn poster_row(&mut self, ui: &mut Ui, slot: Slot, title: &str, more: Option<Page>, acts: &mut Vec<Action>) {
        let (items, loading, error) = match self.rows.get(&slot) {
            Some(r) => (r.items.clone(), r.loading, r.error.clone()),
            None => (vec![], true, None),
        };
        ui.horizontal(|ui| {
            ui.add_space(PAD);
            ui.label(RichText::new(title).font(t::fs(19.0)));
            if let Some(p) = more {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.add_space(PAD);
                    let r = ui.add(egui::Label::new(RichText::new("Tümünü gör  ›").font(t::fm(13.0)).color(t::TEXT_DIM)).sense(Sense::click()));
                    if r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                        acts.push(Action::Nav(p));
                    }
                });
            }
        });
        ui.add_space(4.0);
        if let Some(e) = error {
            ui.horizontal(|ui| {
                ui.add_space(PAD);
                ui.label(RichText::new(clip(&e, 140)).color(t::DANGER).font(t::f(12.5)));
            });
        }
        egui::ScrollArea::horizontal()
            .id_salt(("row", title))
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
            .show(ui, |ui| {
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = GAP;
                    ui.add_space(PAD);
                    if loading && items.is_empty() {
                        for _ in 0..8 {
                            let (r, _) = ui.allocate_exact_size(Vec2::new(168.0, 252.0), Sense::hover());
                            ui.painter().rect_filled(r, CornerRadius::same(10), t::SURFACE);
                        }
                    }
                    for p in items.iter().take(30) {
                        self.poster_card(ui, p, 168.0, acts);
                    }
                    ui.add_space(PAD);
                });
            });
        ui.add_space(20.0);
    }

    fn poster_grid(&mut self, ui: &mut Ui, items: &[Preview], acts: &mut Vec<Action>) {
        let avail = ui.available_width() - PAD * 2.0;
        let n = ((avail + GAP) / (176.0 + GAP)).floor().max(2.0);
        let w = (avail - GAP * (n - 1.0)) / n;
        for row in items.chunks(n as usize) {
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = GAP;
                ui.add_space(PAD);
                for p in row {
                    self.poster_card(ui, p, w, acts);
                }
            });
            ui.add_space(14.0);
        }
    }

    // ----- ana sayfa

    fn hero(&mut self, ui: &mut Ui, acts: &mut Vec<Action>) {
        let ctx = ui.ctx().clone();
        let candidates: Vec<Preview> = self
            .rows
            .get(&Slot::Home(Kind::Movie))
            .map(|r| r.items.iter().filter(|p| p.background.is_some()).take(6).cloned().collect())
            .unwrap_or_default();
        let w = ui.available_width();
        let h = (w * 0.42).clamp(400.0, 620.0);
        let (rect, _) = ui.allocate_exact_size(Vec2::new(w, h), Sense::hover());
        if candidates.is_empty() {
            ui.painter().rect_filled(rect, CornerRadius::ZERO, t::SURFACE);
            return;
        }
        let now = ctx.input(|i| i.time);
        if now - self.hero_changed > 9.0 {
            self.hero_changed = now;
            if now > 1.0 {
                self.hero_index = (self.hero_index + 1) % candidates.len();
            }
        }
        ctx.request_repaint_after(std::time::Duration::from_secs(1));
        let idx = self.hero_index % candidates.len();
        let p = candidates[idx].clone();

        if let Some(tx) = self.backdrop_tex(p.background.as_deref(), &ctx) {
            t::paint_cover(ui, rect, tx.id(), tx.resolution_vec2(), 0, Color32::WHITE);
        }
        t::hgradient(ui, Rect::from_min_max(rect.min, Pos2::new(rect.left() + w * 0.65, rect.bottom())), t::alpha(t::BG, 235), t::alpha(t::BG, 0));
        t::vgradient(ui, Rect::from_min_max(Pos2::new(rect.left(), rect.bottom() - h * 0.55), rect.max), t::alpha(t::BG, 0), t::BG);
        t::vgradient(ui, Rect::from_min_max(rect.min, Pos2::new(rect.right(), rect.top() + 90.0)), t::alpha(t::BG, 200), t::alpha(t::BG, 0));

        let content = Rect::from_min_max(
            Pos2::new(rect.left() + PAD, rect.top() + 40.0),
            Pos2::new(rect.left() + (w * 0.5).max(480.0), rect.bottom() - 34.0),
        );
        let mut cui = ui.new_child(egui::UiBuilder::new().max_rect(content).layout(Layout::bottom_up(Align::Min)));
        cui.horizontal(|ui| {
            if t::pill(ui, "▶  İzle", true).clicked() {
                acts.push(Action::Open(p.clone()));
            }
            if t::pill(ui, "Detaylar", false).clicked() {
                acts.push(Action::Open(p.clone()));
            }
        });
        cui.add_space(12.0);
        if let Some(d) = &p.description {
            cui.add(egui::Label::new(RichText::new(clip(d, 200)).font(t::f(14.5)).color(t::TEXT_DIM)).wrap());
        }
        let mut meta = vec![];
        if let Some(y) = &p.year {
            meta.push(y.clone());
        }
        meta.extend(p.genres.iter().take(3).cloned());
        if let Some(r) = &p.rating {
            meta.push(format!("IMDb {r}"));
        }
        cui.label(RichText::new(meta.join("  ·  ")).font(t::fm(13.5)).color(t::TEXT));
        cui.add_space(2.0);
        cui.add(egui::Label::new(RichText::new(&p.name).font(t::fd(54.0)).color(t::TEXT)).wrap());

        let dots_y = rect.bottom() - 44.0;
        let mut x = rect.right() - PAD - candidates.len() as f32 * 34.0;
        for i in 0..candidates.len() {
            let r = Rect::from_min_size(Pos2::new(x, dots_y), Vec2::new(26.0, 3.0));
            let resp = ui.interact(r.expand(6.0), egui::Id::unique(("hero_dot", i)), Sense::click());
            ui.painter().rect_filled(r, CornerRadius::same(2), if i == idx { t::TEXT } else { Color32::from_rgba_unmultiplied(255, 255, 255, 60) });
            if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                acts.push(Action::HeroIndex(i));
            }
            x += 34.0;
        }
    }

    fn continue_row(&mut self, ui: &mut Ui, acts: &mut Vec<Action>) {
        let items: Vec<Entry> = self.history.iter().filter(|e| !e.finished()).take(12).cloned().collect();
        if items.is_empty() {
            return;
        }
        let ctx = ui.ctx().clone();
        ui.horizontal(|ui| {
            ui.add_space(PAD);
            ui.label(RichText::new("Kaldığın yerden devam et").font(t::fs(19.0)));
        });
        ui.add_space(4.0);
        egui::ScrollArea::horizontal()
            .id_salt("continue")
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
            .show(ui, |ui| {
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = GAP;
                    ui.add_space(PAD);
                    for e in items {
                        let w = 300.0;
                        let h = w * 9.0 / 16.0;
                        let (rect, r) = ui.allocate_exact_size(Vec2::new(w, h), Sense::click());
                        ui.painter().rect_filled(rect, CornerRadius::same(12), t::SURFACE_2);
                        let img = e.background.clone().or(e.poster.clone());
                        if let Some(tx) = self.backdrop_tex(img.as_deref(), &ctx) {
                            t::paint_cover(ui, rect, tx.id(), tx.resolution_vec2(), 12, Color32::WHITE);
                        }
                        let shade = Rect::from_min_max(Pos2::new(rect.left(), rect.top() + h * 0.35), rect.max);
                        t::vgradient(ui, shade, Color32::TRANSPARENT, Color32::from_rgba_unmultiplied(0, 0, 0, 225));
                        let tg = ui.painter().layout(clip(&e.title, 34), t::fs(15.0), t::TEXT, w - 28.0);
                        let sub = ui.painter().layout_no_wrap(e.remaining_label(), t::f(12.0), t::TEXT_DIM);
                        let base = rect.left_bottom() + Vec2::new(14.0, -20.0);
                        ui.painter().galley(base - Vec2::new(0.0, sub.size().y + tg.size().y + 4.0), tg, t::TEXT);
                        ui.painter().galley(base - Vec2::new(0.0, sub.size().y), sub, t::TEXT_DIM);
                        t::progress_bar(ui, Rect::from_min_size(rect.left_bottom() + Vec2::new(14.0, -12.0), Vec2::new(w - 28.0, 3.0)), e.progress());
                        if r.hovered() {
                            hover_ring(ui, rect, 12, false);
                            play_icon(ui, rect.center(), 24.0);
                        }
                        let r = r.on_hover_cursor(egui::CursorIcon::PointingHand);
                        if r.clicked() {
                            acts.push(Action::Resume(e.clone()));
                        }
                        r.context_menu(|ui| {
                            if ui.button("Listeden kaldır").clicked() {
                                acts.push(Action::Forget(e.key.clone()));
                                ui.close();
                            }
                        });
                    }
                    ui.add_space(PAD);
                });
            });
        ui.add_space(22.0);
    }

    /// Sosyal arayüzü, App'in doku önbelleğini kullanarak çalıştırır.
    fn with_social<R>(&mut self, f: impl FnOnce(&mut SocialUi, &mut App) -> R) -> R {
        let mut s = std::mem::take(&mut self.social);
        let r = f(&mut s, self);
        self.social = s;
        r
    }

    /// Ana sayfada profile özel, türlere ayrılmış öneri satırları
    fn personal_rows(&mut self, ui: &mut Ui, acts: &mut Vec<Action>) {
        let ctx = ui.ctx().clone();
        self.social.ensure_recs(&ctx);
        let rows = self.social.rec_rows();
        let (loading, error) = self.social.recs_status();
        if rows.is_empty() {
            if loading {
                ui.horizontal(|ui| {
                    ui.add_space(PAD);
                    ui.spinner();
                    ui.label(RichText::new("Sana özel öneriler hazırlanıyor…").color(t::TEXT_DIM));
                });
                ui.add_space(16.0);
            } else if let Some(e) = error {
                ui.horizontal(|ui| {
                    ui.add_space(PAD);
                    ui.label(RichText::new(format!("Öneriler alınamadı: {}", clip(&e, 120))).color(t::TEXT_FAINT).font(t::f(12.5)));
                });
                ui.add_space(10.0);
            }
            return;
        }
        for (title, items) in rows {
            ui.horizontal(|ui| {
                ui.add_space(PAD);
                ui.label(RichText::new(&title).font(t::fs(19.0)));
                ui.label(RichText::new("Sana özel").font(t::fm(11.5)).color(t::READY_FG));
            });
            ui.add_space(4.0);
            egui::ScrollArea::horizontal()
                .id_salt(("rec", title.clone()))
                .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                .show(ui, |ui| {
                    ui.horizontal_top(|ui| {
                        ui.spacing_mut().item_spacing.x = GAP;
                        ui.add_space(PAD);
                        for p in &items {
                            self.poster_card(ui, p, 168.0, acts);
                        }
                        ui.add_space(PAD);
                    });
                });
            ui.add_space(20.0);
        }
    }

    fn home(&mut self, ui: &mut Ui, acts: &mut Vec<Action>) {
        let ctx = ui.ctx().clone();
        for k in [Kind::Movie, Kind::Series, Kind::Anime] {
            self.ensure_row(Slot::Home(k), k, &ctx);
        }
        self.hero(ui, acts);
        ui.add_space(6.0);
        self.continue_row(ui, acts);
        self.personal_rows(ui, acts);
        self.poster_row(ui, Slot::Home(Kind::Movie), "Popüler filmler", Some(Page::Browse(Kind::Movie)), acts);
        self.poster_row(ui, Slot::Home(Kind::Series), "Popüler diziler", Some(Page::Browse(Kind::Series)), acts);
        self.poster_row(ui, Slot::Home(Kind::Anime), "Şu an trend animeler", Some(Page::Browse(Kind::Anime)), acts);
        ui.add_space(30.0);
    }

    fn browse(&mut self, ui: &mut Ui, kind: Kind, acts: &mut Vec<Action>) {
        let (items, loading, error) = match self.rows.get(&Slot::Browse) {
            Some(r) => (r.items.clone(), r.loading, r.error.clone()),
            None => (vec![], true, None),
        };
        ui.add_space(18.0);
        ui.horizontal(|ui| {
            ui.add_space(PAD);
            ui.label(RichText::new(kind.label()).font(t::fd(34.0)));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add_space(PAD);
                if !items.is_empty() {
                    ui.label(RichText::new(format!("{} içerik", items.len())).color(t::TEXT_FAINT).font(t::f(13.0)));
                }
            });
        });
        ui.add_space(14.0);
        if loading && items.is_empty() {
            ui.horizontal(|ui| {
                ui.add_space(PAD);
                ui.spinner();
            });
        }
        if let Some(e) = error {
            ui.horizontal(|ui| {
                ui.add_space(PAD);
                ui.label(RichText::new(e).color(t::DANGER));
            });
        }
        self.poster_grid(ui, &items, acts);
        ui.add_space(30.0);
    }

    fn search(&mut self, ui: &mut Ui, acts: &mut Vec<Action>) {
        ui.add_space(18.0);
        ui.horizontal(|ui| {
            ui.add_space(PAD);
            ui.label(RichText::new(format!("“{}”", self.query.trim())).font(t::fd(30.0)));
        });
        ui.add_space(10.0);
        let mut any = false;
        for k in [Kind::Movie, Kind::Series, Kind::Anime] {
            let empty = self.rows.get(&Slot::Search(k)).map(|r| !r.loading && r.items.is_empty()).unwrap_or(false);
            if empty {
                continue;
            }
            any = true;
            self.poster_row(ui, Slot::Search(k), k.label(), None, acts);
        }
        if !any {
            ui.horizontal(|ui| {
                ui.add_space(PAD);
                ui.label(RichText::new("Sonuç bulunamadı.").color(t::TEXT_DIM));
            });
        }
    }

    // ----- detay

    fn detail_view(&mut self, ui: &mut Ui, acts: &mut Vec<Action>) {
        let ctx = ui.ctx().clone();
        let Some(d) = self.detail.as_ref() else { return };
        let preview = d.meta.as_ref().map(|m| m.preview.clone()).unwrap_or_else(|| d.preview.clone());
        let meta = d.meta.clone();
        let loading = d.loading;
        let error = d.error.clone();

        let w = ui.available_width();
        let hero_h = (w * 0.40).clamp(440.0, 580.0);
        let (rect, _) = ui.allocate_exact_size(Vec2::new(w, hero_h), Sense::hover());
        if let Some(tx) = self.backdrop_tex(preview.background.as_deref(), &ctx) {
            t::paint_cover(ui, rect, tx.id(), tx.resolution_vec2(), 0, Color32::from_gray(160));
        }
        t::hgradient(ui, Rect::from_min_max(rect.min, Pos2::new(rect.left() + w * 0.75, rect.bottom())), t::alpha(t::BG, 245), t::alpha(t::BG, 40));
        t::vgradient(ui, Rect::from_min_max(Pos2::new(rect.left(), rect.bottom() - hero_h * 0.5), rect.max), t::alpha(t::BG, 0), t::BG);

        let inner = rect.shrink2(Vec2::new(PAD, 0.0));
        let mut cui = ui.new_child(egui::UiBuilder::new().max_rect(inner).layout(Layout::top_down(Align::Min)));
        cui.add_space(16.0);
        let back = cui.add(egui::Label::new(RichText::new("‹  Geri dön").font(t::fm(13.0)).color(t::TEXT_DIM)).sense(Sense::click()));
        if back.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
            acts.push(Action::Back);
        }
        cui.add_space(18.0);
        let history = self.history.clone();
        cui.horizontal_top(|ui| {
            let pw = 210.0;
            let (pr, _) = ui.allocate_exact_size(Vec2::new(pw, pw * 1.5), Sense::hover());
            ui.painter().rect_filled(pr, CornerRadius::same(12), t::SURFACE_2);
            if let Some(tx) = self.poster_tex(preview.poster.as_deref(), &ctx) {
                t::paint_cover(ui, pr, tx.id(), tx.resolution_vec2(), 12, Color32::WHITE);
            }
            ui.add_space(26.0);
            ui.vertical(|ui| {
                ui.set_max_width((w - pw - PAD * 2.0 - 40.0).min(720.0));
                let mut top = vec![];
                if let Some(y) = &preview.year {
                    top.push(y.clone());
                }
                top.push(match preview.kind {
                    Kind::Movie => "Film".to_string(),
                    Kind::Series => "TV dizisi".to_string(),
                    Kind::Anime => "Anime".to_string(),
                });
                if let Some(rt) = meta.as_ref().and_then(|m| m.runtime.clone()) {
                    top.push(rt);
                }
                ui.label(RichText::new(top.join("  ·  ")).font(t::fm(13.0)).color(t::TEXT_DIM));
                ui.add(egui::Label::new(RichText::new(&preview.name).font(t::fd(46.0))).wrap());
                if !preview.genres.is_empty() {
                    ui.label(RichText::new(preview.genres.join("  ·  ")).font(t::f(13.5)).color(t::TEXT_DIM));
                }
                if let Some(r) = &preview.rating {
                    ui.add_space(4.0);
                    egui::Frame::new()
                        .fill(Color32::from_rgba_unmultiplied(255, 255, 255, 16))
                        .stroke(Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 255, 255, 24)))
                        .corner_radius(10.0)
                        .inner_margin(egui::Margin::symmetric(12, 6))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.label(RichText::new("IMDb").font(t::fs(11.0)).color(t::TEXT_FAINT));
                                ui.label(RichText::new(r).font(t::fd(20.0)).color(t::TEXT));
                            });
                        });
                }
                ui.add_space(6.0);
                if let Some(desc) = &preview.description {
                    ui.add(egui::Label::new(RichText::new(clip(desc, 420)).font(t::f(14.5)).color(t::TEXT_DIM)).wrap());
                }
                ui.add_space(12.0);
                if loading {
                    ui.spinner();
                }
                if let Some(e) = &error {
                    ui.label(RichText::new(e).color(t::DANGER));
                }
                if let Some(m) = &meta {
                    let target = if m.episodes.is_empty() {
                        Some(catalog::movie_target(m))
                    } else {
                        let last = history.iter().find(|h| h.meta_id == preview.id);
                        let ep = last
                            .and_then(|h| m.episodes.iter().find(|e| Some(e.season) == h.season && Some(e.episode) == h.episode))
                            .or_else(|| m.episodes.iter().find(|e| e.season > 0))
                            .or(m.episodes.first());
                        ep.map(|e| e.target.clone())
                    };
                    ui.horizontal(|ui| {
                        if let Some(tg) = target {
                            let label = match (tg.season, tg.episode, &tg.kitsu) {
                                (_, _, Some((_, e))) if !m.episodes.is_empty() => format!("▶  İzle · {e}. bölüm"),
                                (Some(s), Some(e), _) => format!("▶  İzle · S{s} B{e}"),
                                _ => "▶  En iyi kalitede izle".to_string(),
                            };
                            if t::pill(ui, &label, true).clicked() {
                                acts.push(Action::FindSources(tg.clone(), true));
                            }
                            if t::pill(ui, "Sürümleri göster", false).clicked() {
                                acts.push(Action::FindSources(tg, false));
                            }
                        }
                    });
                }
                ui.add_space(8.0);
                let pv = preview.clone();
                self.with_social(|s, app| s.detail_section(ui, &pv, app));
            });
        });

        if let Some(m) = &meta {
            if !m.episodes.is_empty() {
                ui.add_space(8.0);
                self.episodes(ui, m, acts);
            }
        }
        self.sources_section(ui, acts);
        ui.add_space(24.0);
        ui.horizontal(|ui| {
            ui.add_space(PAD);
            ui.vertical(|ui| {
                ui.set_max_width((w - PAD * 2.0).min(900.0));
                self.with_social(|s, app| s.comments_section(ui, &preview, app));
            });
        });
        ui.add_space(40.0);
    }

    fn episodes(&mut self, ui: &mut Ui, m: &Meta, acts: &mut Vec<Action>) {
        let ctx = ui.ctx().clone();
        let d = self.detail.as_ref().unwrap();
        let season = d.season;
        let current = d.target.clone();
        let seasons: BTreeSet<u32> = m.episodes.iter().map(|e| e.season).collect();
        ui.horizontal_wrapped(|ui| {
            ui.add_space(PAD);
            ui.label(RichText::new("Bölümler").font(t::fs(20.0)));
            ui.add_space(12.0);
            if seasons.len() > 1 {
                for s in &seasons {
                    let label = if *s == 0 { "Özel".to_string() } else { format!("{s}. Sezon") };
                    if t::chip(ui, &label, None, season == *s).clicked() {
                        acts.push(Action::Season(*s));
                    }
                }
            }
        });
        ui.add_space(8.0);
        let eps: Vec<_> = m.episodes.iter().filter(|e| e.season == season).cloned().collect();
        let avail = ui.available_width() - PAD * 2.0;
        let n = ((avail + GAP) / (280.0 + GAP)).floor().max(1.0);
        let cw = (avail - GAP * (n - 1.0)) / n;
        let watched: HashMap<String, f32> = self.history.iter().map(|h| (h.key.clone(), h.progress())).collect();
        for row in eps.chunks(n as usize) {
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = GAP;
                ui.add_space(PAD);
                for e in row {
                    ui.allocate_ui_with_layout(Vec2::new(cw, cw * 9.0 / 16.0 + 64.0), Layout::top_down(Align::Min), |ui| {
                        ui.set_width(cw);
                        ui.spacing_mut().item_spacing.y = 2.0;
                        let ih = cw * 9.0 / 16.0;
                        let (rect, r) = ui.allocate_exact_size(Vec2::new(cw, ih), Sense::click());
                        ui.painter().rect_filled(rect, CornerRadius::same(10), t::SURFACE_2);
                        if let Some(tx) = e.thumbnail.as_deref().and_then(|u| self.texture(u, (640, 360), &ctx)) {
                            t::paint_cover(ui, rect, tx.id(), tx.resolution_vec2(), 10, Color32::WHITE);
                        } else {
                            let g = ui.painter().layout_no_wrap(format!("{}", e.episode), t::fd(30.0), t::TEXT_FAINT);
                            ui.painter().galley(rect.center() - g.size() / 2.0, g, t::TEXT_FAINT);
                        }
                        let key = target_key(&e.target);
                        let selected = current.as_ref().map(|c| target_key(c) == key).unwrap_or(false);
                        if let Some(p) = watched.get(&key) {
                            t::progress_bar(ui, Rect::from_min_size(rect.left_bottom() + Vec2::new(10.0, -10.0), Vec2::new(cw - 20.0, 3.0)), p.max(0.03));
                        }
                        if r.hovered() || selected {
                            hover_ring(ui, rect, 10, selected);
                        }
                        if r.hovered() {
                            play_icon(ui, rect.center(), 22.0);
                        }
                        ui.add_space(6.0);
                        ui.add(egui::Label::new(RichText::new(format!("{}. {}", e.episode, e.title)).font(t::fs(13.5))).truncate());
                        if let Some(o) = &e.overview {
                            ui.add(egui::Label::new(RichText::new(clip(o, 90)).font(t::f(12.0)).color(t::TEXT_FAINT)).wrap());
                        }
                        let r = r.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text("Tıkla: sürümleri göster · Çift tıkla: hemen izle");
                        if r.double_clicked() {
                            acts.push(Action::FindSources(e.target.clone(), true));
                        } else if r.clicked() {
                            acts.push(Action::FindSources(e.target.clone(), false));
                        }
                    });
                }
            });
            ui.add_space(10.0);
        }
    }

    fn sources_section(&mut self, ui: &mut Ui, acts: &mut Vec<Action>) {
        let Some(d) = self.detail.as_ref() else { return };
        let Some(target) = d.target.clone() else { return };
        let filter = d.filter;
        let sources = d.sources.clone();
        let loading = d.sources_loading;
        let warnings = d.warnings.clone();
        let only_cached = self.cfg.only_cached;
        let mut list: Vec<&Source> =
            sources.iter().filter(|s| (!only_cached || s.cached) && self.cfg.quality_ok(&s.tags)).collect();
        if list.is_empty() {
            // Sınırın altında kaynak yoksa hepsini göster
            list = sources.iter().filter(|s| !only_cached || s.cached).collect();
        }

        ui.add_space(14.0);
        ui.horizontal(|ui| {
            ui.add_space(PAD);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                let heading = match (target.season, target.episode, &target.kitsu) {
                    (_, _, Some((_, e))) => format!("Sürüm seç · {e}. bölüm"),
                    (Some(s), Some(e), _) => format!("Sürüm seç · S{s} B{e}"),
                    _ => "Sürüm seç".to_string(),
                };
                ui.label(RichText::new(heading).font(t::fs(20.0)));
                let ready = list.iter().filter(|s| s.cached).count();
                ui.label(RichText::new(format!("{} seçenek · {} hemen hazır", list.len(), ready)).font(t::f(12.5)).color(t::TEXT_FAINT));
            });
        });
        ui.add_space(8.0);
        ui.horizontal_wrapped(|ui| {
            ui.add_space(PAD);
            ui.spacing_mut().item_spacing.x = 8.0;
            for f in [Filter::All, Filter::Uhd, Filter::Dv, Filter::Atmos, Filter::Remux, Filter::Ready] {
                let n = list.iter().filter(|s| f.matches(s)).count();
                if n == 0 && f != Filter::All {
                    continue;
                }
                if t::chip(ui, f.label(), Some(n), filter == f).clicked() {
                    acts.push(Action::Filter(f));
                }
            }
        });
        ui.add_space(10.0);
        if loading {
            ui.horizontal(|ui| {
                ui.add_space(PAD);
                ui.spinner();
                ui.label(RichText::new("Kaynaklar aranıyor, TorBox önbelleği kontrol ediliyor…").color(t::TEXT_DIM));
            });
        }
        if !loading && list.is_empty() {
            ui.horizontal(|ui| {
                ui.add_space(PAD);
                ui.label(RichText::new("Kaynak bulunamadı.").color(t::TEXT_DIM));
            });
            for w in &warnings {
                ui.horizontal(|ui| {
                    ui.add_space(PAD);
                    ui.label(RichText::new(clip(w, 160)).font(t::f(12.0)).color(t::TEXT_FAINT));
                });
            }
        }
        let card_w = (ui.available_width() - PAD * 2.0).min(940.0);
        for s in list.into_iter().filter(|s| filter.matches(s)).take(60) {
            ui.horizontal(|ui| {
                ui.add_space(PAD);
                let resp = egui::Frame::new()
                    .fill(t::SURFACE)
                    .stroke(Stroke::new(1.0, t::BORDER))
                    .corner_radius(12.0)
                    .inner_margin(egui::Margin::symmetric(18, 14))
                    .show(ui, |ui| {
                        ui.set_width(card_w - 36.0);
                        ui.horizontal(|ui| {
                            ui.vertical(|ui| {
                                ui.set_width(card_w - 36.0 - 200.0);
                                ui.spacing_mut().item_spacing.y = 6.0;
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 6.0;
                                    for tag in &s.tags {
                                        let kind = match *tag {
                                            "4K" => BadgeKind::Strong,
                                            "HEVC" | "AV1" | "1080p" | "720p" | "SD" | "1440p" => continue,
                                            _ => BadgeKind::Plain,
                                        };
                                        t::badge(ui, tag, kind);
                                    }
                                    if s.cached {
                                        t::badge(ui, "Hemen hazır", BadgeKind::Ready);
                                    }
                                });
                                egui::Grid::new(("src", &s.hash)).num_columns(3).min_col_width(150.0).spacing([24.0, 1.0]).show(ui, |ui| {
                                    for l in ["Görüntü", "Ses", "Kaynak"] {
                                        ui.label(RichText::new(l).font(t::f(11.0)).color(t::TEXT_FAINT));
                                    }
                                    ui.end_row();
                                    ui.label(RichText::new(video_label(s)).font(t::fs(13.0)));
                                    ui.label(RichText::new(audio_label(&s.title)).font(t::fs(13.0)));
                                    ui.label(RichText::new(origin_label(s)).font(t::fs(13.0)));
                                    ui.end_row();
                                });
                                ui.add(egui::Label::new(RichText::new(&s.title).font(egui::FontId::monospace(11.0)).color(t::TEXT_FAINT)).truncate())
                                    .on_hover_text(&s.title);
                            });
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if t::pill_small(ui, "İzle", true).clicked() {
                                    acts.push(Action::Watch(target.clone(), s.clone()));
                                }
                                ui.add_space(10.0);
                                ui.with_layout(Layout::top_down(Align::Max), |ui| {
                                    ui.spacing_mut().item_spacing.y = 0.0;
                                    ui.add_space(14.0);
                                    ui.label(RichText::new(s.size.map(human_size).unwrap_or_else(|| "—".into())).font(t::fd(19.0)));
                                    if let Some(x) = s.seeders {
                                        ui.label(RichText::new(format!("{x} kaynak")).font(t::f(12.0)).color(t::TEXT_FAINT));
                                    }
                                });
                            });
                        });
                    });
                let _ = resp;
            });
            ui.add_space(8.0);
        }
        if !warnings.is_empty() && !sources.is_empty() {
            ui.horizontal(|ui| {
                ui.add_space(PAD);
                ui.collapsing(RichText::new("Bazı kaynak servislerine ulaşılamadı").font(t::f(12.0)).color(t::TEXT_FAINT), |ui| {
                    for w in &warnings {
                        ui.label(RichText::new(w).font(t::f(11.5)).color(t::TEXT_FAINT));
                    }
                });
            });
        }
    }

    // ----- kütüphane & ayarlar

    fn library_view(&mut self, ui: &mut Ui, acts: &mut Vec<Action>) {
        ui.add_space(18.0);
        ui.horizontal(|ui| {
            ui.add_space(PAD);
            ui.label(RichText::new("TorBox kütüphanem").font(t::fd(34.0)));
            ui.add_space(10.0);
            if t::pill_small(ui, "Yenile", false).clicked() {
                let ctx = ui.ctx().clone();
                self.load_library(&ctx);
            }
            if self.lib_loading {
                ui.spinner();
            }
        });
        ui.add_space(12.0);
        if let Some(e) = &self.lib_error {
            ui.horizontal(|ui| {
                ui.add_space(PAD);
                ui.label(RichText::new(e).color(t::DANGER));
            });
        }
        let w = (ui.available_width() - PAD * 2.0).min(940.0);
        for tr in self.library.clone() {
            ui.horizontal(|ui| {
                ui.add_space(PAD);
                egui::Frame::new()
                    .fill(t::SURFACE)
                    .stroke(Stroke::new(1.0, t::BORDER))
                    .corner_radius(12.0)
                    .inner_margin(egui::Margin::symmetric(18, 14))
                    .show(ui, |ui| ui.vertical(|ui| {
                        ui.set_width(w - 36.0);
                        ui.horizontal(|ui| {
                            ui.add(egui::Label::new(RichText::new(&tr.name).font(t::fs(14.0))).truncate());
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if tr.ready() {
                                    t::badge(ui, "Hazır", BadgeKind::Ready);
                                } else {
                                    let pct = if tr.progress <= 1.0 { tr.progress * 100.0 } else { tr.progress };
                                    t::badge(ui, &format!("%{pct:.0}"), BadgeKind::Plain);
                                }
                                ui.label(RichText::new(human_size(tr.size)).color(t::TEXT_FAINT));
                            });
                        });
                        for f in tr.files.iter().filter(|f| play::is_video(&f.name)) {
                            ui.horizontal(|ui| {
                                let r = ui.add_enabled_ui(tr.ready(), |ui| t::pill_small(ui, "Oynat", false)).inner;
                                if r.clicked() {
                                    acts.push(Action::PlayLib(tr.id, f.clone()));
                                }
                                ui.add(egui::Label::new(RichText::new(&f.short_name).font(t::f(13.0)).color(t::TEXT_DIM)).truncate());
                                ui.label(RichText::new(human_size(f.size)).font(t::f(12.0)).color(t::TEXT_FAINT));
                            });
                        }
                    }));
            });
            ui.add_space(8.0);
        }
    }

    fn settings_view(&mut self, ui: &mut Ui) {
        const LANGS: [(&str, &str); 10] = [
            ("tur", "Türkçe"),
            ("eng", "İngilizce"),
            ("ger", "Almanca"),
            ("fre", "Fransızca"),
            ("spa", "İspanyolca"),
            ("ita", "İtalyanca"),
            ("ara", "Arapça"),
            ("rus", "Rusça"),
            ("jpn", "Japonca"),
            ("por", "Portekizce"),
        ];
        let ctx = ui.ctx().clone();
        let mut changed = false;
        let width = (ui.available_width() - PAD * 2.0).min(820.0);

        ui.add_space(18.0);
        ui.horizontal(|ui| {
            ui.add_space(PAD);
            ui.vertical(|ui| {
                ui.label(RichText::new("Ayarlar").font(t::fd(34.0)));
                ui.label(RichText::new("Değişiklikler otomatik kaydedilir.").font(t::f(13.0)).color(t::TEXT_FAINT));
            });
        });
        ui.add_space(14.0);

        // Kart + satır yardımcıları
        let card = |ui: &mut Ui, title: &str, sub: &str, body: &mut dyn FnMut(&mut Ui)| {
            ui.horizontal(|ui| {
                ui.add_space(PAD);
                egui::Frame::new()
                    .fill(t::SURFACE)
                    .stroke(Stroke::new(1.0, t::BORDER))
                    .corner_radius(16.0)
                    .inner_margin(egui::Margin::symmetric(24, 20))
                    .show(ui, |ui| {
                        ui.vertical(|ui| {
                            ui.set_width(width - 48.0);
                            ui.label(RichText::new(title).font(t::fd(19.0)));
                            if !sub.is_empty() {
                                ui.label(RichText::new(sub).font(t::f(12.5)).color(t::TEXT_FAINT));
                            }
                            ui.add_space(12.0);
                            body(ui);
                        });
                    });
            });
            ui.add_space(14.0);
        };
        fn row(ui: &mut Ui, label: &str, hint: &str, control: impl FnOnce(&mut Ui)) {
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 1.0;
                    ui.label(RichText::new(label).font(t::fm(14.0)));
                    if !hint.is_empty() {
                        ui.label(RichText::new(hint).font(t::f(12.0)).color(t::TEXT_FAINT));
                    }
                });
                ui.with_layout(Layout::right_to_left(Align::Center), control);
            });
            ui.add_space(10.0);
        }

        // --- Altyazı
        let cfg = &mut self.cfg;
        card(ui, "Altyazı", "Altyazılar otomatik indirilir. Video oynarken alttaki menüden de değiştirebilirsin.", &mut |ui| {
            ui.label(RichText::new("Diller").font(t::fm(14.0)));
            ui.label(RichText::new("Önce 1 numaralı dil aranır. Sırayı değiştirmek için kaldırıp yeniden seç.").font(t::f(12.0)).color(t::TEXT_FAINT));
            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(8.0, 8.0);
                for (code, name) in LANGS {
                    let order = cfg.sub_langs.iter().position(|l| l == code);
                    if t::order_chip(ui, name, order).clicked() {
                        if let Some(i) = order {
                            if cfg.sub_langs.len() > 1 {
                                cfg.sub_langs.remove(i);
                            }
                        } else {
                            cfg.sub_langs.push(code.to_string());
                        }
                        changed = true;
                    }
                }
            });
            ui.add_space(16.0);
            row(ui, "Altyazıyı otomatik aç", "Kapalıysa altyazı indirilir ama sen açana kadar görünmez.", |ui| {
                changed |= t::toggle(ui, &mut cfg.sub_auto).changed();
            });
            row(ui, "Boyut", "", |ui| {
                let mut v = cfg.sub_size as usize;
                if t::segmented(ui, &mut v, &["Küçük", "Orta", "Büyük", "Çok büyük"]) {
                    cfg.sub_size = v as u8;
                    changed = true;
                }
            });
            row(ui, "Stil", "", |ui| {
                let mut v = cfg.sub_style as usize;
                if t::segmented(ui, &mut v, &["Klasik", "Gölgeli", "Kalın"]) {
                    cfg.sub_style = v as u8;
                    changed = true;
                }
            });
            row(ui, "Renk", "", |ui| {
                let mut v = cfg.sub_color as usize;
                if t::segmented(ui, &mut v, &["Beyaz", "Sarı"]) {
                    cfg.sub_color = v as u8;
                    changed = true;
                }
            });
            ui.add_space(4.0);
            sub_preview(ui, cfg);
        });

        // --- Oynatma
        card(ui, "Oynatma", "", &mut |ui| {
            row(ui, "Kaldığın yerden devam et", "Yarım kalan filmler ve bölümler aynı saniyeden açılır.", |ui| {
                changed |= t::toggle(ui, &mut cfg.resume).changed();
            });
            row(ui, "Uygulamanın içinde oynat", "Kapalıysa video ayrı bir pencerede açılır.", |ui| {
                changed |= t::toggle(ui, &mut cfg.embed_player).changed();
            });
            row(ui, "Ses dili", "Videoda varsa bu dil seçilir.", |ui| {
                let opts = ["", "tur", "eng"];
                let mut v = opts.iter().position(|o| *o == cfg.audio_lang).unwrap_or(0);
                if t::segmented(ui, &mut v, &["Orijinal", "Türkçe", "İngilizce"]) {
                    cfg.audio_lang = opts[v].to_string();
                    changed = true;
                }
            });
        });

        // --- Kalite
        card(ui, "Kalite", "", &mut |ui| {
            row(ui, "En yüksek çözünürlük", "İnternetin yavaşsa düşür; yoksa en iyisi seçilir.", |ui| {
                let opts = [0u32, 1080, 720];
                let mut v = opts.iter().position(|o| *o == cfg.max_quality).unwrap_or(0);
                if t::segmented(ui, &mut v, &["En iyi (4K)", "1080p", "720p"]) {
                    cfg.max_quality = opts[v];
                    changed = true;
                }
            });
            row(ui, "Sadece hemen açılanlar", "Beklemeden başlayan (TorBox'ta hazır) sürümleri göster.", |ui| {
                changed |= t::toggle(ui, &mut cfg.only_cached).changed();
            });
        });

        if changed {
            self.langs_input = self.cfg.sub_langs.join(", ");
            self.settings_msg = match self.cfg.save() {
                Ok(_) => None,
                Err(e) => Some(format!("Kaydedilemedi: {e}")),
            };
        }

        // --- Gelişmiş
        let adv_open = self.adv_open;
        let mut toggle_adv = false;
        let mut save_adv = false;
        let mut test = false;
        let key_input = &mut self.key_input;
        let player_input = &mut self.player_input;
        let settings_msg = self.settings_msg.clone();
        card(ui, "Gelişmiş", "", &mut |ui| {
            let r = ui.horizontal(|ui| {
                ui.label(RichText::new("TorBox hesabı ve oynatıcı").font(t::fm(14.0)).color(t::TEXT_DIM));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    t::pill_small(ui, if adv_open { "Gizle" } else { "Göster" }, false)
                })
                .inner
            });
            if r.inner.clicked() {
                toggle_adv = true;
            }
            if adv_open {
                ui.add_space(12.0);
                ui.label(RichText::new("TorBox API anahtarı").font(t::fm(14.0)));
                let hint = if Config::has_default_key() {
                    "Boş bırakırsan uygulamanın ortak anahtarı kullanılır."
                } else {
                    "torbox.app → Settings → API Key"
                };
                ui.label(RichText::new(hint).font(t::f(12.0)).color(t::TEXT_FAINT));
                ui.add_space(6.0);
                ui.add(
                    egui::TextEdit::singleline(key_input)
                        .password(true)
                        .hint_text(if Config::has_default_key() { "Ortak anahtar kullanılıyor" } else { "" })
                        .margin(Vec2::new(12.0, 8.0))
                        .desired_width(f32::INFINITY),
                );
                ui.add_space(12.0);
                ui.label(RichText::new("Oynatıcı").font(t::fm(14.0)));
                ui.label(RichText::new("mpv otomatik bulunur. Bulunamazsa mpv.exe'nin tam yolunu yaz.").font(t::f(12.0)).color(t::TEXT_FAINT));
                ui.add_space(6.0);
                ui.add(egui::TextEdit::singleline(player_input).hint_text("mpv").margin(Vec2::new(12.0, 8.0)).desired_width(f32::INFINITY));
                ui.add_space(14.0);
                ui.horizontal(|ui| {
                    if t::pill_small(ui, "Kaydet", true).clicked() {
                        save_adv = true;
                    }
                    if t::pill_small(ui, "Bağlantıyı test et", false).clicked() {
                        test = true;
                    }
                    if let Some(m) = &settings_msg {
                        ui.label(RichText::new(m).color(t::TEXT_DIM));
                    }
                });
            }
        });
        if toggle_adv {
            self.adv_open = !self.adv_open;
        }
        if save_adv {
            self.cfg.api_key = self.key_input.trim().to_string();
            self.cfg.player = self.player_input.trim().to_string();
            self.settings_msg = Some(match self.cfg.save() {
                Ok(_) => "Kaydedildi.".into(),
                Err(e) => format!("Kaydedilemedi: {e}"),
            });
        }
        if test {
            let key = if self.key_input.trim().is_empty() { self.cfg.effective_key() } else { self.key_input.trim().to_string() };
            let tb = TorBox::new(key);
            let tx = self.tx.clone();
            let c2 = ctx.clone();
            self.settings_msg = Some("Test ediliyor…".into());
            std::thread::spawn(move || {
                let res = tb.me().map(|v| {
                    let plan = v.get("plan").map(|p| p.to_string()).unwrap_or_default();
                    format!("plan {plan}")
                });
                let _ = tx.send(Msg::KeyTest(res));
                c2.request_repaint();
            });
        }

        // --- Hakkında
        let logo = self.logo.clone();
        let mut check = false;
        let update_msg = if self.update.is_none() { self.update_msg.clone() } else { None };
        card(ui, "Hakkında", "", &mut |ui| {
            ui.horizontal(|ui| {
                if let Some(l) = &logo {
                    ui.add(egui::Image::new((l.id(), Vec2::splat(56.0))));
                }
                ui.add_space(6.0);
                ui.vertical(|ui| {
                    ui.add_space(6.0);
                    ui.label(RichText::new("Watch Naphian").font(t::fd(18.0)));
                    ui.label(RichText::new(format!("Sürüm {}", updater::CURRENT)).font(t::f(12.5)).color(t::TEXT_DIM));
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if t::pill_small(ui, "Güncellemeleri kontrol et", false).clicked() {
                        check = true;
                    }
                    if let Some(m) = &update_msg {
                        ui.label(RichText::new(m).color(t::TEXT_DIM));
                    }
                });
            });
        });
        if check {
            self.check_update(&ctx, true);
        }
        ui.add_space(20.0);
    }

    // ----- katmanlar: oynatma kartı, bildirim

    fn overlays(&mut self, ctx: &egui::Context) {
        if let Some(p) = &self.playback {
            let screen = ctx.content_rect();
            egui::Area::new(egui::Id::unique("playback_dim"))
                .order(egui::Order::Foreground)
                .fixed_pos(screen.min)
                .show(ctx, |ui| {
                    ui.painter().rect_filled(screen, CornerRadius::ZERO, Color32::from_rgba_unmultiplied(0, 0, 0, 200));
                    ui.allocate_rect(screen, Sense::click());
                });
            let cancel = p.cancel.clone();
            egui::Area::new(egui::Id::unique("playback_card"))
                .order(egui::Order::Tooltip)
                .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
                .show(ctx, |ui| {
                    egui::Frame::new()
                        .fill(t::SURFACE)
                        .stroke(Stroke::new(1.0, t::BORDER))
                        .corner_radius(16.0)
                        .inner_margin(egui::Margin::same(26))
                        .show(ui, |ui| {
                            ui.set_width(440.0);
                            ui.label(RichText::new(if p.playing { "Oynatılıyor" } else { "Hazırlanıyor" }).font(t::fm(12.0)).color(t::TEXT_FAINT));
                            ui.add(egui::Label::new(RichText::new(&p.label).font(t::fd(22.0))).wrap());
                            ui.add_space(6.0);
                            ui.horizontal(|ui| {
                                if !p.playing {
                                    ui.spinner();
                                }
                                ui.add(egui::Label::new(RichText::new(&p.status).color(t::TEXT_DIM)).wrap());
                            });
                            if p.playing && p.duration > 0.0 {
                                ui.add_space(8.0);
                                let (r, _) = ui.allocate_exact_size(Vec2::new(440.0, 4.0), Sense::hover());
                                t::progress_bar(ui, r, (p.position / p.duration) as f32);
                            }
                            if p.playing {
                                ui.add_space(4.0);
                                ui.label(RichText::new("Videodan çıkmak için ESC").font(t::f(12.0)).color(t::TEXT_FAINT));
                            }
                            ui.add_space(12.0);
                            if t::pill_small(ui, if p.playing { "Durdur" } else { "İptal" }, false).clicked() {
                                cancel.store(true, Ordering::Relaxed);
                            }
                        });
                });
        }

        if let Some((text, error, at)) = self.toast.clone() {
            let now = ctx.input(|i| i.time);
            if now - at > 10.0 {
                self.toast = None;
            } else {
                ctx.request_repaint_after(std::time::Duration::from_secs(1));
                egui::Area::new(egui::Id::unique("toast"))
                    .order(egui::Order::Tooltip)
                    .anchor(egui::Align2::CENTER_BOTTOM, Vec2::new(0.0, -28.0))
                    .show(ctx, |ui| {
                        egui::Frame::new()
                            .fill(t::SURFACE_2)
                            .stroke(Stroke::new(1.0, if error { t::alpha(t::DANGER, 120) } else { t::BORDER }))
                            .corner_radius(12.0)
                            .inner_margin(egui::Margin::symmetric(18, 12))
                            .show(ui, |ui| {
                                ui.set_max_width(640.0);
                                ui.horizontal(|ui| {
                                    ui.add(egui::Label::new(RichText::new(&text).color(if error { t::DANGER } else { t::TEXT })).wrap());
                                    if error && self.last_link.is_some() && t::pill_small(ui, "Linki kopyala", false).clicked() {
                                        ui.ctx().copy_text(self.last_link.clone().unwrap_or_default());
                                    }
                                    if t::pill_small(ui, "Kapat", false).clicked() {
                                        self.toast = None;
                                    }
                                });
                            });
                    });
            }
        }
    }
}

/// Küçült / büyüt / kapat (sağdan sola eklenir)
fn window_buttons(ui: &mut Ui, ctx: &egui::Context, maximized: bool) {
    #[derive(Clone, Copy)]
    enum B {
        Close,
        Max,
        Min,
    }
    for b in [B::Close, B::Max, B::Min] {
        let (rect, r) = ui.allocate_exact_size(Vec2::new(40.0, 32.0), Sense::click());
        let p = ui.painter();
        if r.hovered() {
            let fill = match b {
                B::Close => Color32::from_rgb(196, 43, 28),
                _ => Color32::from_rgba_unmultiplied(255, 255, 255, 20),
            };
            p.rect_filled(rect, CornerRadius::same(8), fill);
        }
        let c = rect.center();
        let col = if r.hovered() { t::TEXT } else { t::TEXT_DIM };
        let st = egui::Stroke::new(1.3, col);
        let h = 5.0;
        match b {
            B::Close => {
                p.line_segment([c + Vec2::new(-h, -h), c + Vec2::new(h, h)], st);
                p.line_segment([c + Vec2::new(-h, h), c + Vec2::new(h, -h)], st);
            }
            B::Max => {
                if maximized {
                    let back = egui::Rect::from_center_size(c + Vec2::new(1.5, -1.5), Vec2::splat(8.0));
                    let front = egui::Rect::from_center_size(c + Vec2::new(-1.5, 1.5), Vec2::splat(8.0));
                    p.rect_stroke(back, CornerRadius::same(2), st, egui::StrokeKind::Middle);
                    p.rect_filled(front, CornerRadius::same(2), t::BG);
                    p.rect_stroke(front, CornerRadius::same(2), st, egui::StrokeKind::Middle);
                } else {
                    p.rect_stroke(egui::Rect::from_center_size(c, Vec2::splat(10.0)), CornerRadius::same(2), st, egui::StrokeKind::Middle);
                }
            }
            B::Min => {
                p.line_segment([c + Vec2::new(-h, 0.0), c + Vec2::new(h, 0.0)], st);
            }
        }
        if r.clicked() {
            match b {
                B::Close => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
                B::Max => ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(!maximized)),
                B::Min => ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true)),
            }
        }
    }
}

/// Başlık çubuğu olmadığı için kenarlardan boyutlandırma
fn edge_resize(ctx: &egui::Context) {
    let (maximized, fullscreen) = ctx.input(|i| {
        (i.viewport().maximized.unwrap_or(false), i.viewport().fullscreen.unwrap_or(false))
    });
    if maximized || fullscreen {
        return;
    }
    let Some(pos) = ctx.input(|i| i.pointer.hover_pos()) else { return };
    let screen = ctx.content_rect();
    let m = 6.0;
    let (l, r) = (pos.x - screen.left() < m, screen.right() - pos.x < m);
    let (tp, b) = (pos.y - screen.top() < m, screen.bottom() - pos.y < m);
    use egui::viewport::ResizeDirection as D;
    use egui::CursorIcon as C;
    let dir = match (l, r, tp, b) {
        (true, _, true, _) => Some((D::NorthWest, C::ResizeNorthWest)),
        (_, true, true, _) => Some((D::NorthEast, C::ResizeNorthEast)),
        (true, _, _, true) => Some((D::SouthWest, C::ResizeSouthWest)),
        (_, true, _, true) => Some((D::SouthEast, C::ResizeSouthEast)),
        (true, ..) => Some((D::West, C::ResizeWest)),
        (_, true, ..) => Some((D::East, C::ResizeEast)),
        (_, _, true, _) => Some((D::North, C::ResizeNorth)),
        (_, _, _, true) => Some((D::South, C::ResizeSouth)),
        _ => None,
    };
    if let Some((d, cursor)) = dir {
        ctx.set_cursor_icon(cursor);
        if ctx.input(|i| i.pointer.primary_pressed()) {
            ctx.send_viewport_cmd(egui::ViewportCommand::BeginResize(d));
        }
    }
}

impl App {
    /// Windows'ta gömülü mpv fare/klavye almaz: olayları IPC ile ona iletiriz.
    fn forward_input(&mut self, ctx: &egui::Context) {
        let Some(remote) = self.playback.as_ref().and_then(|p| p.remote.as_ref()) else { return };
        let ppp = ctx.pixels_per_point();
        let px = |p: egui::Pos2| ((p.x * ppp).round() as i32, (p.y * ppp).round() as i32);
        let events = ctx.input(|i| i.events.clone());
        for ev in events {
            match ev {
                // Windows'ta imleç, tıklama ve tuşlar doğrudan okunuyor (player::win_input)
                egui::Event::PointerMoved(p) if !cfg!(windows) => {
                    let (x, y) = px(p);
                    remote.mouse(x, y);
                }
                egui::Event::PointerButton { pos, button, pressed, .. } if !cfg!(windows) => {
                    let (x, y) = px(pos);
                    remote.mouse(x, y);
                    let name = match button {
                        egui::PointerButton::Primary => "MBTN_LEFT",
                        egui::PointerButton::Secondary => "MBTN_RIGHT",
                        egui::PointerButton::Middle => "MBTN_MID",
                        _ => continue,
                    };
                    if pressed {
                        remote.key_down(name);
                    } else {
                        remote.key_up(name);
                    }
                }
                egui::Event::MouseWheel { delta, .. } => {
                    if delta.y > 0.0 {
                        remote.key_press("WHEEL_UP");
                    } else if delta.y < 0.0 {
                        remote.key_press("WHEEL_DOWN");
                    }
                }
                egui::Event::Key { key, pressed: true, .. } if !cfg!(windows) => {
                    use egui::Key as K;
                    let name = match key {
                        K::Space => "SPACE",
                        K::Escape => "ESC",
                        K::Enter => "ENTER",
                        K::Backspace => "BS",
                        K::ArrowLeft => "LEFT",
                        K::ArrowRight => "RIGHT",
                        K::ArrowUp => "UP",
                        K::ArrowDown => "DOWN",
                        K::F => "f",
                        K::M => "m",
                        K::Q => "q",
                        K::J => "j",
                        K::V => "v",
                        _ => continue,
                    };
                    remote.key_press(name);
                }
                _ => {}
            }
        }
    }
}

impl eframe::App for App {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if !self.started {
            self.started = true;
            self.check_update(ctx, false);
        }
        self.process_messages(ctx);
        for ev in self.social.poll(ctx) {
            match ev {
                social::Event::Open(p) => self.apply(vec![Action::Open(p)], ctx),
                social::Event::History(list) => {
                    self.history = list;
                    history::save(&self.history);
                }
                social::Event::Toast(m, err) => self.toast(ctx, m, err),
            }
        }
        if let Some(p) = SocialUi::take_open(ctx) {
            self.apply(vec![Action::Open(p)], ctx);
        }
        self.forward_input(ctx);
    }

    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        if self.playback.as_ref().is_some_and(|p| p.remote.is_some()) {
            // Video pencerenin tamamını kaplıyor; alttaki arayüz tıklanmasın
            egui::CentralPanel::default().frame(egui::Frame::new().fill(egui::Color32::BLACK)).show(ui, |_| {});
            return;
        }
        // Giriş şifresi, hesap ve profil seçimi tamamlanmadan ana arayüz açılmaz
        if !self.with_social(|s, app| s.gate(ui, app)) {
            edge_resize(&ctx);
            return;
        }
        let mut acts = Vec::new();
        egui::Panel::top("nav").frame(egui::Frame::new().fill(t::BG)).show_separator_line(false).show(ui, |ui| {
            self.nav(ui, &mut acts);
            self.update_banner(ui);
        });
        self.with_social(|s, app| s.chat_panel(ui, app));
        egui::CentralPanel::default().frame(egui::Frame::new().fill(t::BG)).show(ui, |ui| {
            let mut sa = egui::ScrollArea::vertical().auto_shrink(false);
            if ctx.data_mut(|d| d.remove_temp::<bool>(egui::Id::unique("scroll_top"))).unwrap_or(false) {
                sa = sa.vertical_scroll_offset(0.0);
            }
            let id = match (self.detail.is_some(), self.page) {
                (true, _) => "detail".to_string(),
                (_, Page::Home) => "home".into(),
                (_, Page::Browse(k)) => format!("browse-{}", k.key()),
                (_, Page::Search) => "search".into(),
                (_, Page::Library) => "library".into(),
                (_, Page::Settings) => "settings".into(),
            };
            sa.id_salt(id).show(ui, |ui| {
                if self.cfg.effective_key().is_empty() && self.page != Page::Settings {
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        ui.add_space(PAD);
                        ui.label(RichText::new("TorBox API anahtarı ayarlanmamış. Ayarlar'dan ekleyin.").color(t::READY_FG));
                    });
                }
                if self.detail.is_some() {
                    self.detail_view(ui, &mut acts);
                } else {
                    match self.page {
                        Page::Home => self.home(ui, &mut acts),
                        Page::Browse(k) => self.browse(ui, k, &mut acts),
                        Page::Search => self.search(ui, &mut acts),
                        Page::Library => self.library_view(ui, &mut acts),
                        Page::Settings => self.settings_view(ui),
                    }
                }
            });
        });
        self.overlays(&ctx);
        ctx.data_mut(|d| d.insert_temp(egui::Id::unique("history-snapshot"), self.history.clone()));
        self.with_social(|s, app| s.overlays(&ctx, app));
        self.apply(acts, &ctx);
        edge_resize(&ctx);
    }
}

impl social::Textures for App {
    fn tex(&mut self, url: &str, ctx: &egui::Context) -> Option<TextureHandle> {
        self.texture(url, (400, 600), ctx)
    }
}
