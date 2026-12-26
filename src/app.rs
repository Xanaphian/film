//! Arayüz (egui).

mod pages;

use crate::birlikte::{self, Oda};
use crate::catalog::{self, Kind, Meta, Preview, Src, Target};
use crate::downloads::{self, Downloads};
use crate::local::Local;
use crate::tmdb;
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
    Sports,
    Settings,
    Person(u64),
}

/// Bir yatay satırın / ızgaranın kaynağı (tür + katalog).
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
struct Feed {
    kind: Kind,
    src: Src,
}

impl Feed {
    fn new(kind: Kind, src: Src) -> Self {
        Self { kind, src }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum LibTab {
    Continue,
    Watched,
    Downloads,
    TorBox,
}

struct PersonState {
    id: u64,
    page: Option<tmdb::PersonPage>,
    error: Option<String>,
}

enum Msg {
    Catalog(Feed, u64, usize, Result<Vec<Preview>, String>),
    Extras(String, Result<tmdb::Extras, String>),
    People(String, Result<Vec<tmdb::Person>, String>),
    PersonLoaded(u64, Result<tmdb::PersonPage, String>),
    Meta(String, Result<Meta, String>),
    Sources(String, Vec<Source>, Vec<String>),
    Youtube(String, Result<Vec<crate::youtube::Video>, String>),
    /// Detay kimliği, resmî Türkçe bölümler
    Resmi(String, Vec<crate::backend::ResmiVideo>, bool),
    Image(String, Option<ColorImage>),
    Watch(Event),
    WatchDone(Result<Outcome, String>),
    Library(Result<Vec<TbTorrent>, String>),
    /// Profil, hazırlanmış yeni bölümler
    YeniBolumler(i64, Vec<crate::backend::YeniBolum>),
    KeyTest(Result<String, String>),
    /// Birlikte izleme odası açıldı / açılamadı
    OdaAcildi(Result<Arc<Oda>, String>),
    /// naphian://izle/<kod> bağlantısına tıklandı
    Davet(String),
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
    /// Sonuna gelindi (daha fazla öğe yok)
    end: bool,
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
    extras: Option<tmdb::Extras>,
    /// Diğer sürümler açık mı
    alt_open: bool,
    /// Elle seçilen kalite ("4K HDR"); yoksa en iyisi kendiliğinden seçilir
    kalite: Option<String>,
    /// Yabancı yapımda seçim: Some(true) Türkçe dublaj, yoksa altyazılı (orijinal ses)
    dublaj: Option<bool>,
    /// Uzun animelerde bölüm aralığı (ör. 101–200 için 100)
    ep_from: u32,
    /// Türk yapımları için YouTube'daki resmi yayınlar
    yt: Vec<crate::youtube::Video>,
    yt_key: String,
    yt_loading: bool,
    /// Oynatılamayan resmî yayın: başka kaynak da yoksa tarayıcıda açılır
    yt_olmadi: Option<String>,
    /// Resmî YouTube kanallarındaki Türkçe dublajlı bölümler, listesi açık mı
    resmi: Vec<crate::backend::ResmiVideo>,
    resmi_acik: bool,
    /// Bölümlerin katalogdaki karşılıkları bulundu mu
    resmi_eslesti: bool,
}

struct Playback {
    label: String,
    status: String,
    playing: bool,
    position: f64,
    duration: f64,
    cancel: Arc<AtomicBool>,
    entry: Option<Entry>,
    /// Kalınan dakikanın en son yazıldığı an
    kaydedildi: std::time::Instant,
    /// Gömülü oynatıcıya girdi iletimi (Windows)
    remote: Option<crate::player::Remote>,
    /// Davetle izleniyor (üyelik gerekmez: giriş ekranından önce de açılır)
    misafir: bool,
}

impl Playback {
    fn new(label: impl Into<String>, status: &str, entry: Option<Entry>) -> Self {
        Self {
            label: label.into(),
            status: status.into(),
            playing: false,
            position: 0.0,
            duration: 0.0,
            cancel: Arc::new(AtomicBool::new(false)),
            entry,
            kaydedildi: std::time::Instant::now(),
            remote: None,
            misafir: false,
        }
    }
}

enum Action {
    /// Oynatılacak kalite seçildi (None: kendiliğinden); başlatmaz, hazırlatır
    Kalite(Option<String>),
    Nav(Page),
    Open(Preview),
    Back,
    FindSources(Target, bool),
    /// Bölüm kartının üstünde duruldu: o bölüm arkada hazırlanır
    BolumHazirla(Target),
    Watch(Target, Source),
    WatchYoutube(Target, crate::youtube::Video),
    /// Resmî Türkçe bölüm: YouTube kimliği, ekranda görünecek ad
    WatchResmi(String, String),
    ToggleResmi,
    Resume(Entry),
    Forget(String),
    Season(u32),
    PlayLib(i64, TbFile),
    HeroIndex(usize),
    Search,
    LoadMore(Feed),
    BrowseGenre(Option<String>),
    OpenPerson(u64),
    PersonBack,
    Trailer(String),
    Download(Target, Option<Source>),
    DlCancel(String),
    DlRetry(String),
    DlRemove(String, bool),
    PlayDownload(String),
    OpenFolder,
    LibTab(LibTab),
    /// Yapıştırılan bağlantı ya da magnet TorBox üzerinden indirilir
    WebIndir(String),
    EpRange(u32),
    ToggleAlt,
    /// true Türkçe dublaj, false altyazılı
    Dublaj(bool),
    OpenEntry(Entry),
    InstallUpdate,
    /// Birlikte izlemeyi aç / kapat
    Birlikte,
    BirlikteKopyala,
}

pub struct App {
    cfg: Config,
    wid: Option<i64>,
    tx: Sender<Msg>,
    rx: Receiver<Msg>,
    img_tx: Sender<(String, (u32, u32), egui::Context)>,
    page: Page,
    query: String,
    rows: HashMap<Feed, Row>,
    browse_genre: Option<String>,
    people: Vec<tmdb::Person>,
    person: Option<PersonState>,
    /// Oyuncu sayfasından geri dönünce açılacak detay
    detail_stack: Vec<Detail>,
    downloads: Downloads,
    lib_tab: LibTab,
    local: Local,
    /// Üst çubuğun yüksekliği (içerik altından kayar)
    nav_h: f32,
    /// Üst çubuğun arkasında kalan büyük görsel (bulanık çizilir)
    nav_under: Option<(String, Rect)>,
    /// Satır kaydırma istekleri (ok düğmeleri)
    scroll_req: HashMap<String, f32>,
    last_update_check: f64,
    /// Takip edilen dizilerin hazırlanmış yeni bölümleri; en son hangi profil için ne zaman soruldu
    yeni_bolumler: Vec<crate::backend::YeniBolum>,
    yeni_soruldu: (i64, f64),
    /// Kütüphanem > İndirilenler'e yapıştırılan bağlantı
    web_input: String,
    /// Açık sayfadaki yapımın takvimi
    takvim: Option<(String, crate::takvim::Bilgi)>,
    detail: Option<Detail>,
    images: HashMap<String, Img>,
    /// resmin son kullanıldığı kare (uzun süre görünmeyen dokular bellekten atılır)
    img_used: HashMap<String, u64>,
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
    settings_msg: Option<String>,
    update: Option<Release>,
    update_msg: Option<String>,
    updating: bool,
    /// Güncelleme kuruldu ama video açık: kapanınca yeniden başlanır
    guncel_exe: Option<std::path::PathBuf>,
    started: bool,
    req_counter: u64,
    sports: crate::sports::Sports,
    /// Hesap, profil ve sosyal özellikler
    social: SocialUi,
    /// Birlikte izleme: açık oda (varsa oynatılan her şey onunla eşitlenir)
    oda: Option<Arc<Oda>>,
    oda_aciliyor: bool,
    /// Odaya en son bildirilen sıradaki film ve kaçıncı bildirim olduğu
    sirada: String,
    sirada_no: Arc<std::sync::atomic::AtomicU64>,
    /// Şu an seçili kopyanın odadaki sıra numarası (daha bildirilmediyse 0)
    sirada_bildirilen: Arc<std::sync::atomic::AtomicI64>,
}

fn spawn_image_pool(tx: Sender<Msg>) -> Sender<(String, (u32, u32), egui::Context)> {
    let (itx, irx) = channel::<(String, (u32, u32), egui::Context)>();
    let irx = Arc::new(Mutex::new(irx));
    for _ in 0..6 {
        let irx = irx.clone();
        let tx = tx.clone();
        std::thread::spawn(move || loop {
            let job = irx.lock().ok().and_then(|r| r.recv().ok());
            let Some((key, (w, h), ctx)) = job else { break };
            // "blur:" önekli istekler: üst çubuğun arkası için küçük ve bulanık kopya
            let blur = key.starts_with("blur:");
            let url = key.trim_start_matches("blur:").to_string();
            let img = crate::http::CLIENT
                .get(&url)
                .send()
                .ok()
                .and_then(|r| r.bytes().ok())
                .and_then(|b| image::load_from_memory(&b).ok())
                .map(|i| {
                    let i = if blur { i.thumbnail(160, 90).blur(4.0) } else { i.thumbnail(w, h) };
                    let i = i.to_rgba8();
                    ColorImage::from_rgba_unmultiplied([i.width() as usize, i.height() as usize], i.as_raw())
                });
            let _ = tx.send(Msg::Image(key, img));
            ctx.request_repaint();
        });
    }
    itx
}

/// Windows 11, kenarlıksız pencerenin çevresine 1 piksellik renkli çerçeve
/// çizer (tam ekranda ekranın en üstünde/altında ince çizgi olarak görünür).
/// Çerçeve rengi "yok" yapılır; Windows 10'da bu ayar yoktur, sessizce geçer.
#[cfg(windows)]
fn hide_window_border(hwnd: i64) {
    use windows_sys::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_BORDER_COLOR, DWMWA_COLOR_NONE};
    let none: u32 = DWMWA_COLOR_NONE;
    unsafe {
        DwmSetWindowAttribute(
            hwnd as windows_sys::Win32::Foundation::HWND,
            DWMWA_BORDER_COLOR as _,
            &none as *const u32 as *const core::ffi::c_void,
            std::mem::size_of::<u32>() as u32,
        );
    }
}
#[cfg(not(windows))]
fn hide_window_border(_hwnd: i64) {}

/// Ekranı birebir kaplayan OpenGL penceresini bazı sürücüler (AMD) öne gelince masaüstü
/// birleştiricisini atlayıp doğrudan ekrana basıyor: içine gömülen oynatıcı görünmüyor,
/// ekran siyah kalıyor, yalnız Alt+Tab'da bir an beliriyor. Pencere ekrandan 1 piksel
/// uzun tutulunca sürücü onu tam ekran saymıyor.
#[cfg(windows)]
fn tam_ekran_payi(hwnd: i64) {
    use windows_sys::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST};
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetWindowRect, SetWindowPos, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOZORDER};
    let h = hwnd as windows_sys::Win32::Foundation::HWND;
    unsafe {
        let mut p = std::mem::zeroed();
        let mut m: MONITORINFO = std::mem::zeroed();
        m.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        if GetWindowRect(h, &mut p) == 0 || GetMonitorInfoW(MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST), &mut m) == 0 {
            return;
        }
        let e = m.rcMonitor;
        if (p.left, p.top, p.right, p.bottom) == (e.left, e.top, e.right, e.bottom) {
            SetWindowPos(h, std::ptr::null_mut(), 0, 0, e.right - e.left, e.bottom - e.top + 1, SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE);
        }
    }
}
#[cfg(not(windows))]
fn tam_ekran_payi(_hwnd: i64) {}

/// Pencere kimliği (mpv'yi uygulamanın içine gömmek için).
fn window_id(cc: &eframe::CreationContext<'_>) -> Option<i64> {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    let h = cc.window_handle().ok()?;
    match h.as_raw() {
        RawWindowHandle::Win32(w) => {
            hide_window_border(w.hwnd.get() as i64);
            Some(w.hwnd.get() as i64)
        }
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

pub fn target_key(t: &Target) -> String {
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



/// Altyazı görünüm önizlemesi
fn sub_preview(ui: &mut Ui, cfg: &Config) {
    let w = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, 150.0), Sense::hover());
    // basit "sahne": üstten alta koyulaşan gök
    t::vgradient(ui, rect, Color32::from_rgb(70, 92, 120), Color32::from_rgb(18, 20, 26));
    let p = ui.painter();
    p.text(rect.left_top() + Vec2::new(14.0, 12.0), egui::Align2::LEFT_TOP, "Önizleme", t::fm(11.5), Color32::from_rgba_unmultiplied(255, 255, 255, 150));
    let size = 22.0 * cfg.sub_scale();
    let font = if cfg.sub_style == 2 { t::fd(size) } else { t::fm(size) };
    let color = if cfg.sub_color == 1 {
        let (r, g, b) = crate::config::SUB_YELLOW;
        Color32::from_rgb(r, g, b)
    } else {
        Color32::WHITE
    };
    let text = "Yüzünü bile görmemiştin.";
    let pos = egui::pos2(rect.center().x, rect.bottom() - 22.0 - (rect.height() - 40.0) * cfg.sub_pos as f32 / 100.0);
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
    pub fn new(cc: &eframe::CreationContext<'_>, davet: Option<String>) -> Self {
        t::install(&cc.egui_ctx);
        let cfg = Config::load();
        crate::backend::set_base(&cfg);
        let (tx, rx) = channel();
        let img_tx = spawn_image_pool(tx.clone());
        if let Some(k) = davet {
            let _ = tx.send(Msg::Davet(k));
        }
        let (dtx, dctx) = (tx.clone(), cc.egui_ctx.clone());
        birlikte::davet_bekle(move |k| {
            let _ = dtx.send(Msg::Davet(k));
            dctx.request_repaint();
        });
        let page = Page::Home;
        tmdb::set_key(&cfg.tmdb_key);
        Self {
            key_input: cfg.api_key.clone(),
            player_input: cfg.player.clone(),
            wid: window_id(cc),
            cfg,
            tx,
            rx,
            img_tx,
            page,
            query: String::new(),
            rows: HashMap::new(),
            browse_genre: None,
            people: vec![],
            person: None,
            detail_stack: vec![],
            downloads: Downloads::load(),
            lib_tab: LibTab::Continue,
            local: Local::load(),
            nav_h: 64.0,
            nav_under: None,
            scroll_req: HashMap::new(),
            last_update_check: 0.0,
            yeni_bolumler: vec![],
            yeni_soruldu: (0, 0.0),
            web_input: String::new(),
            takvim: None,
            detail: None,
            images: HashMap::new(),
            img_used: HashMap::new(),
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
            guncel_exe: None,
            started: false,
            req_counter: 0,
            sports: Default::default(),
            social: SocialUi::default(),
            oda: None,
            oda_aciliyor: false,
            sirada: String::new(),
            sirada_no: Default::default(),
            sirada_bildirilen: Default::default(),
        }
    }

    fn tb(&self) -> TorBox {
        TorBox::new(self.cfg.effective_key())
    }

    fn toast(&mut self, ctx: &egui::Context, text: impl Into<String>, error: bool) {
        self.toast = Some((text.into(), error, ctx.input(|i| i.time)));
    }

    // ------------------------------------------------------------------ işler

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
            extras: None,
            alt_open: false,
            kalite: None,
            dublaj: None,
            ep_from: 0,
            yt: vec![],
            yt_key: String::new(),
            yt_loading: false,
            yt_olmadi: None,
            resmi: vec![],
            resmi_acik: false,
            resmi_eslesti: true,
        });
        ctx.data_mut(|d| d.insert_temp(egui::Id::unique("scroll_top"), true));
    }

    /// Açık detay sayfası bir Türk yapımı mı (TMDB orijinal dili ya da Cinemeta ülkesi)
    fn detail_turkish(&self) -> bool {
        let Some(d) = self.detail.as_ref() else { return false };
        d.extras.as_ref().is_some_and(|x| x.original_language == "tr")
            || d.meta.as_ref().is_some_and(|m| catalog::is_turkish_country(m.country.as_deref()))
    }

    /// Açık yabancı yapımın Türkçe dublajlı kopyası bulundu mu
    fn dublaj_var(&self) -> bool {
        !self.detail_turkish() && self.detail.as_ref().is_some_and(|d| !sources::dublajli(&d.sources, self.cfg.only_cached).is_empty())
    }

    /// Dublaj seçili mi (seçilmediyse altyazılı izlenir)
    fn dublaj_secili(&self) -> bool {
        self.dublaj_var() && self.detail.as_ref().and_then(|d| d.dublaj).unwrap_or(false)
    }

    /// Yapımın kendi dili (ISO 639-1); ayrıntılar daha yüklenmediyse `None`
    fn orijinal_dil(&self) -> Option<String> {
        let d = self.detail.as_ref()?;
        if d.target.as_ref().is_some_and(|t| t.kitsu.is_some()) {
            return Some("ja".into());
        }
        d.extras.as_ref().map(|x| x.original_language.clone()).filter(|l| l.len() == 2 && l != "xx")
    }

    /// Oynatıcıya verilecek ses dili: dublajda Türkçe, altyazılıda hep yapımın kendi dili
    /// (bilinmiyorsa `None`: oynatırken bulunur).
    fn secilen_ses(&self) -> Option<String> {
        if self.detail_turkish() {
            None
        } else if self.dublaj_secili() {
            Some("tr".into())
        } else {
            self.orijinal_dil()
        }
    }

    /// Gösterilecek/oynatılacak kaynaklar: Türk yapımlarında yalnızca Türkçe sesli olanlar,
    /// dublaj seçiliyse yalnızca dublajlılar, altyazılıda başka dile dublajlı olmayanlar.
    fn usable_sources(&self) -> Vec<Source> {
        let Some(d) = self.detail.as_ref() else { return vec![] };
        if self.detail_turkish() {
            sources::turkish_only(&d.sources)
        } else if self.dublaj_secili() {
            sources::dublajli(&d.sources, self.cfg.only_cached)
        } else if let Some(dil) = self.orijinal_dil() {
            sources::orijinal_sesli(&d.sources, &dil)
        } else {
            d.sources.clone()
        }
    }

    /// Türk yapımının resmî YouTube yayınını bulur (bir hedef için bir kez).
    fn find_youtube(&mut self, ctx: &egui::Context) {
        if !self.detail_turkish() {
            return;
        }
        let Some(d) = self.detail.as_mut() else { return };
        let Some(target) = d.target.clone() else { return };
        let key = target_key(&target);
        if d.yt_key == key {
            return;
        }
        d.yt_key = key.clone();
        d.yt.clear();
        d.yt_loading = true;
        let p = d.meta.as_ref().map(|m| &m.preview).unwrap_or(&d.preview).clone();
        let (tx, ctx) = (self.tx.clone(), ctx.clone());
        std::thread::spawn(move || {
            let res = crate::backend::yerli(&p, target.season.zip(target.episode)).map(|v| v.into_iter().collect());
            let _ = tx.send(Msg::Youtube(key, res));
            ctx.request_repaint();
        });
    }

    /// Yapımın resmî YouTube kanallarındaki Türkçe bölümleri.
    fn resmi_bak(&mut self, ctx: &egui::Context) {
        let Some(d) = self.detail.as_ref() else { return };
        let Some(m) = d.meta.as_ref() else { return };
        let x = d.extras.clone().unwrap_or_default();
        let ad = x.original_title.filter(|_| x.original_language == "en").unwrap_or_else(|| m.preview.name.clone());
        let yil = m.preview.year.as_deref().and_then(|y| y.get(..4)).and_then(|y| y.parse().ok()).unwrap_or(0);
        let (id, dizi, ad_tr) = (d.preview.id.clone(), !m.episodes.is_empty(), x.ad_tr.unwrap_or_default());
        let (tx, ctx) = (self.tx.clone(), ctx.clone());
        let imdb = m.preview.id.clone();
        std::thread::spawn(move || {
            // ilk açılışta sunucu bölümleri arkada eşler, yarım dakikayı bulabilir
            for n in 0..20 {
                let Ok((l, eslesti)) = crate::backend::resmi_dublaj(&imdb, &ad, &ad_tr, dizi, yil) else { return };
                if n == 0 || eslesti {
                    let _ = tx.send(Msg::Resmi(id.clone(), l, eslesti));
                    ctx.request_repaint();
                }
                if eslesti {
                    return;
                }
                std::thread::sleep(std::time::Duration::from_secs(4));
            }
            let _ = tx.send(Msg::Resmi(id, vec![], true));
        });
    }

    fn watch_youtube(&mut self, target: Target, video: crate::youtube::Video, ctx: &egui::Context) {
        let kaynak = Source {
            hash: video.kaynak(),
            title: video.title,
            size: None,
            seeders: None,
            cached: true,
            origin: String::new(),
            filename: None,
            score: 0,
            tags: vec![],
            audio_tr: None,
            sesler: vec![],
        };
        self.watch_with_history(target, kaynak, ctx);
    }

    /// YouTube'dan açılamayan yapım öteki kaynaklardan açılır.
    fn youtube_acilmadi(&mut self, e: &Entry, ctx: &egui::Context) -> bool {
        let Some(id) = crate::youtube::Video::kimlik(&e.hash).map(String::from) else { return false };
        let Some(d) = self.detail.as_mut().filter(|d| d.target_key == e.key) else { return false };
        let Some(t) = d.target.clone() else { return false };
        d.yt.clear();
        d.yt_olmadi = Some(id);
        self.find_sources(t, true, ctx);
        true
    }

    /// Hiç kaynak çıkmadı: bilinen resmî yayın varsa YouTube'un sitesinde açılır.
    fn kaynak_yok(&mut self, ctx: &egui::Context) {
        match self.detail.as_mut().and_then(|d| d.yt_olmadi.take()) {
            Some(id) => {
                ctx.open_url(egui::OpenUrl::new_tab(format!("https://www.youtube.com/watch?v={id}")));
                self.toast(ctx, "Uygulamada açılamadı, YouTube'da açıldı", false);
            }
            None => self.toast(ctx, "Uygun kaynak bulunamadı", true),
        }
    }

    /// YouTube'daki bir videoyu ya da canlı yayını oynatır.
    fn play_id(&mut self, id: String, label: String, ctx: &egui::Context) {
        let (cfg, baslik) = (self.cfg.clone(), label.clone());
        self.oynat(Playback::new(label, "YouTube hazırlanıyor…", None), ctx, move |opts, cancel, emit| {
            play::play_youtube(&cfg, &id, &baslik, opts, cancel, emit)
        });
    }

    /// Spor sayfasından: canlı yayın ya da maç kaydı
    fn play_yayin(&mut self, y: crate::backend::Yayin, baslik: String, ctx: &egui::Context) {
        match (y.yt, y.url) {
            (Some(id), _) => self.play_id(id, baslik, ctx),
            (None, Some(url)) => {
                let (cfg, ad) = (self.cfg.clone(), baslik.clone());
                self.oynat(Playback::new(baslik, "Canlı yayın açılıyor…", None), ctx, move |opts, cancel, emit| {
                    play::play_canli(&cfg, &url, &ad, opts, cancel, emit)
                });
            }
            _ => self.toast(ctx, "Yayının adresi yok", true),
        }
    }

    /// Oynatma işini arka planda başlatır; olaylar Msg::Watch / Msg::WatchDone olarak gelir.
    fn oynat<F>(&mut self, p: Playback, ctx: &egui::Context, is: F)
    where
        F: FnOnce(PlayOptions, Arc<AtomicBool>, Box<dyn Fn(Event)>) -> Result<Outcome, String> + Send + 'static,
    {
        if self.playback.is_some() {
            self.toast(ctx, "Zaten bir video hazırlanıyor", true);
            return;
        }
        let cancel = p.cancel.clone();
        let oda = if p.misafir { None } else { self.acik_oda() };
        self.playback = Some(p);
        let opts = PlayOptions { wid: self.wid, oda, ..Default::default() };
        let (tx, ctx) = (self.tx.clone(), ctx.clone());
        std::thread::spawn(move || {
            let (etx, ectx) = (tx.clone(), ctx.clone());
            let emit = Box::new(move |e| {
                let _ = etx.send(Msg::Watch(e));
                ectx.request_repaint();
            });
            let res = is(opts, cancel, emit);
            let _ = tx.send(Msg::WatchDone(res));
            ctx.request_repaint();
        });
    }

    // ----- birlikte izleme

    /// Açık oda (biten oda sayılmaz)
    fn acik_oda(&self) -> Option<Arc<Oda>> {
        self.oda.clone().filter(|o| !o.bitti())
    }

    /// "Birlikte izle": odayı açıp bağlantıyı kopyalar; açıksa kapatır.
    fn birlikte_degistir(&mut self, ctx: &egui::Context) {
        if let Some(o) = self.oda.take().filter(|o| !o.bitti()) {
            o.kapat();
            self.toast(ctx, "Birlikte izleme kapatıldı", false);
            return;
        }
        if std::mem::replace(&mut self.oda_aciliyor, true) {
            return;
        }
        let ad = self.social.profile_name().unwrap_or_else(|| crate::backend::session().username);
        let (tx, ctx) = (self.tx.clone(), ctx.clone());
        std::thread::spawn(move || {
            let c = ctx.clone();
            let _ = tx.send(Msg::OdaAcildi(Oda::ac(&ad, move || c.request_repaint())));
            ctx.request_repaint();
        });
    }

    fn davet_kopyala(&mut self, ctx: &egui::Context) {
        let Some(o) = self.acik_oda() else { return };
        ctx.copy_text(o.baglanti());
        self.toast(ctx, "Bağlantı kopyalandı. Arkadaşına gönder, sonra İzle'ye bas.", false);
    }

    /// Oda açıkken film sayfasında durulunca misafirler onu önden hazırlar, "İzle"ye basınca beklenmez.
    fn siraya_koy(&mut self, target: &Target, s: &Source) {
        use std::sync::atomic::Ordering::SeqCst;
        let Some(oda) = self.acik_oda().filter(|_| self.playback.is_none() && s.cached) else { return };
        let mut t = target.clone();
        t.turkish |= self.detail_turkish();
        t.ses_dili = self.secilen_ses();
        let secim = self.detail.as_ref().and_then(|d| d.kalite.clone());
        let k = format!("{}|{}|{}|{:?}|{secim:?}", oda.kod, target_key(&t), s.hash, t.ses_dili);
        if self.sirada == k {
            return;
        }
        self.sirada = k;
        self.sirada_bildirilen = Default::default();
        let bildirilen = self.sirada_bildirilen.clone();
        let e = self.history_entry(&t, s);
        // "İzle"nin açacağı yer (watch_with_history)
        let yarim = self.cfg.resume && !e.finished() && self.history.iter().any(|x| x.key == e.key && x.hash == s.hash);
        let baslik = match (t.season, t.episode) {
            (Some(s), Some(b)) => format!("{} · S{s:02}E{b:02}", t.title),
            _ => t.title.clone(),
        };
        let mut v = serde_json::json!({
            "baslik": baslik, "poster": e.poster, "arka": e.background, "konum": if yarim { e.position.max(0.0) } else { 0.0 },
            "dil": if t.turkish { Some("tr".to_string()) } else { t.ses_dili.clone() },
            "kayit": { "title": t.title, "imdb": t.imdb, "season": t.season, "episode": t.episode, "kitsu": t.kitsu, "hash": s.hash },
        });
        for x in ["poster", "arka", "dil"] {
            if v[x].is_null() {
                v[x] = "".into();
            }
        }
        let (tb, s, sayac, cfg) = (self.tb(), s.clone(), self.sirada_no.clone(), self.cfg.clone());
        let no = sayac.fetch_add(1, SeqCst) + 1;
        std::thread::spawn(move || {
            // sayfalar arasında gezerken her biri için iş açılmasın
            std::thread::sleep(std::time::Duration::from_millis(900));
            let guncel = || sayac.load(SeqCst) == no && !oda.bitti();
            if !guncel() {
                return;
            }
            // dublajın görüntüsü başka kopyadan gelecekse davetli de ikisini birden hazırlar
            let iyi = t.dublaj().then(|| {
                crate::hazirlik::birlesik_hazirla(&tb, &cfg, &t, &s, &crate::hazirlik::kaynaklar(&tb, &t).0);
                crate::hazirlik::birlesik(&t, &s.hash, std::time::Duration::ZERO)
            });
            let url = match iyi.flatten() {
                Some(b) => {
                    v["kayit"]["hash"] = b.hash.into();
                    v["dis_ses"] = b.ses.url.into();
                    v["dis_kayma"] = b.ses.kayma.into();
                    v["dis_iz"] = b.ses.iz.into();
                    b.url
                }
                None => {
                    let Some(url) = crate::hazirlik::adres(&tb, &t, &s) else { return };
                    url
                }
            };
            if guncel() {
                v["url"] = url.into();
                bildirilen.store(oda.siraya_koy(v).unwrap_or(0), SeqCst);
            }
        });
    }

    /// Davet bağlantısına tıklandı: üyelik ve giriş beklenmeden açılır.
    fn davete_katil(&mut self, kod: String, ctx: &egui::Context) {
        if self.playback.is_some() {
            self.toast(ctx, "Davete katılmak için önce açık videoyu kapat", true);
            return;
        }
        if self.acik_oda().is_some_and(|o| o.kod == kod) {
            self.toast(ctx, "Bu daveti sen açtın. İzle'ye basınca herkeste başlar.", false);
            return;
        }
        let cfg = self.cfg.clone();
        let ad = self.social.profile_name().unwrap_or_else(|| "Misafir".into());
        let p = Playback { misafir: true, ..Playback::new("Birlikte izle", "Davete bağlanılıyor…", None) };
        let c = ctx.clone();
        self.oynat(p, ctx, move |opts, cancel, emit| {
            let oda = Oda::katil(&kod, &ad, move || c.request_repaint())?;
            let r = play::misafir(&cfg, &oda, opts.wid, cancel, emit);
            oda.kapat();
            r
        });
    }

    /// İzle'nin yanındaki "Birlikte izle" düğmesi
    fn birlikte_dugmesi(&self, ui: &mut Ui, acts: &mut Vec<Action>, kucuk: bool) {
        let acik = self.acik_oda().is_some();
        let yazi = match (acik, self.oda_aciliyor) {
            (true, _) => "Birlikte izleme açık",
            (_, true) => "Bağlantı hazırlanıyor…",
            _ => "Birlikte izle",
        };
        let r = if kucuk { t::pill_small(ui, yazi, acik) } else { t::pill(ui, yazi, acik) };
        let ipucu = if acik { "Kapatmak için tıkla" } else { "Bağlantıyı kopyalar; açan kişi seninle aynı anda izler" };
        if r.on_hover_text(ipucu).clicked() {
            acts.push(Action::Birlikte);
        }
    }

    /// Açık odanın durumu: kimler bekliyor, bağlantıyı yeniden kopyala
    fn birlikte_satiri(&self, ui: &mut Ui, acts: &mut Vec<Action>) {
        let Some(o) = self.acik_oda() else { return };
        let (kisiler, no) = o.durum().map(|d| (d.kisiler, d.sirada_no)).unwrap_or_default();
        // kalite değişince yeni kopya bildirilene dek eskisinin "hazır"ı gösterilmez
        let guncel = no == self.sirada_bildirilen.load(std::sync::atomic::Ordering::SeqCst);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            let s = if kisiler.is_empty() {
                "Bağlantıyı gönder, sonra İzle'ye bas. Biriniz durdurunca ikinizde de durur.".to_string()
            } else {
                let l: Vec<String> = kisiler
                    .iter()
                    .map(|k| match k.hazir {
                        Some(_) if !guncel => format!("{} (hazırlanıyor)", k.ad),
                        Some(100) => format!("{} (hazır)", k.ad),
                        Some(y) => format!("{} (hazırlanıyor %{y})", k.ad),
                        None => k.ad.clone(),
                    })
                    .collect();
                format!("Odada: {}", clip(&l.join(", "), 110))
            };
            ui.label(RichText::new(s).font(t::f(13.0)).color(t::TEXT_DIM));
            if t::pill_small(ui, "Bağlantıyı kopyala", false).clicked() {
                acts.push(Action::BirlikteKopyala);
            }
        });
    }

    /// En iyi sürüm. Birlikte izlerken tarayıcıların da açabildiği (1080p, H.264)
    /// sürüm öne alınır: yoksa misafire sunucuda çevirmek gerekir.
    fn en_iyi_kaynak(&self, list: &[Source]) -> Option<Source> {
        let cfg = &self.cfg;
        if let Some(k) = self.detail.as_ref().and_then(|d| d.kalite.as_ref()) {
            let l: Vec<Source> = list.iter().filter(|s| sources::quality_class(s) == *k).cloned().collect();
            if let Some(s) = sources::best(&l, |_| true, cfg.only_cached) {
                return Some(s.clone());
            }
        }
        let uygun = |s: &Source| cfg.quality_ok(&s.tags);
        if self.acik_oda().is_some() {
            let kolay = |s: &Source| {
                !["4K", "1440p", "HEVC", "AV1", "HDR", "HDR10+", "Dolby Vision", "CAM"].iter().any(|x| s.tags.contains(x))
            };
            let l: Vec<Source> = list.iter().filter(|s| s.cached && uygun(s) && kolay(s)).cloned().collect();
            if let Some(s) = sources::best(&l, |_| true, true) {
                return Some(s.clone());
            }
        }
        if let Some(s) = self.yarim_kopya(list) {
            return Some(s);
        }
        // altyazılı izlerken yakın kalitedekilerden altyazısı uyan kopya
        match self.detail.as_ref().and_then(|d| d.target.as_ref()) {
            Some(t) if !self.detail_turkish() && !self.dublaj_secili() => crate::hazirlik::sec(list, uygun, cfg.only_cached, t),
            _ => sources::best(list, uygun, cfg.only_cached).cloned(),
        }
    }

    /// Seçilebilecek kaliteler. Dublajda, dublajlı kopyadan daha iyi görüntüler de: ses
    /// dublajlı kopyadan gelir (hazirlik::birlesik_hazirla).
    fn kaliteler(&self, list: &[Source]) -> Vec<(String, bool)> {
        let mut l: Vec<&Source> = list.iter().collect();
        if let Some(d) = self.detail.as_ref().filter(|_| self.dublaj_secili() && !crate::backend::token().is_empty()) {
            let en = list.iter().filter(|s| s.cached).map(crate::hazirlik::duzey).max().unwrap_or(u8::MAX);
            l.extend(d.sources.iter().filter(|s| s.cached && crate::hazirlik::duzey(s) > en));
        }
        sources::kaliteler(l, self.cfg.only_cached)
    }

    /// Dublajda elle seçilen görüntü kalitesi hazırlığa bildirilir.
    fn goruntu_iste(&self, target: &Target, s: &Source) {
        let k = self.detail.as_ref().and_then(|d| d.kalite.clone()).filter(|_| self.dublaj_secili());
        // seçilen kalite dublajlı kopyanın kendisiyse birleştirme gerekmez
        crate::hazirlik::goruntu_iste(target, k.map(|k| if sources::quality_class(s) == k { String::new() } else { k }));
    }

    /// Yarım bırakılan film ya da bölüm aynı kopyadan sürer (başka kopyada dakika tutmaz).
    fn yarim_kopya(&self, list: &[Source]) -> Option<Source> {
        let k = target_key(self.detail.as_ref()?.target.as_ref()?);
        let e = self.history.iter().find(|e| e.key == k && !e.finished() && e.position > 60.0)?;
        list.iter().find(|s| s.cached && s.hash == e.hash && self.cfg.quality_ok(&s.tags)).cloned()
    }

    /// Açık sayfadaki kopyanın bağlantısı ve altyazısı arka planda hazırlanır.
    fn onceden_hazirla(&self, target: &Target, list: &[Source], best: Option<&Source>, ctx: &egui::Context) {
        let Some(s) = best.filter(|_| self.playback.is_none()) else { return };
        let mut t = target.clone();
        t.turkish |= self.detail_turkish();
        t.ses_dili = self.secilen_ses();
        self.goruntu_iste(&t, s);
        let secildi = self.detail.as_ref().is_some_and(|d| d.kalite.is_some());
        let sabit = secildi || self.acik_oda().is_some() || self.yarim_kopya(list).is_some();
        let ctx = ctx.clone();
        crate::hazirlik::iste(self.tb(), &self.cfg, &t, s, sabit, || list.to_vec(), move || ctx.request_repaint());
    }

    fn find_sources(&mut self, target: Target, autoplay: bool, ctx: &egui::Context) {
        let Some(d) = self.detail.as_mut() else { return };
        let key = target_key(&target);
        // aynı hedef zaten aranıyorsa tekrar arama, bitince oynatılsın
        if d.target_key == key && d.sources_loading {
            d.autoplay |= autoplay;
            return;
        }
        // Türk yapımının resmî yayını biliniyorsa kaynak aranmasını beklemez
        if autoplay && d.yt_key == key {
            if let Some(v) = d.yt.first().cloned() {
                self.watch_youtube(target, v, ctx);
                return;
            }
        }
        // resmî yayın hâlâ aranıyorsa sonucu beklenir (Msg::Youtube oynatır)
        if autoplay && d.yt_key == key && d.yt_loading {
            d.autoplay = true;
            return;
        }
        // aynı hedefin kaynakları zaten varsa hemen oynat
        if autoplay && d.target_key == key && !d.sources.is_empty() {
            if let Some(s) = self.en_iyi_kaynak(&self.usable_sources()) {
                self.watch_with_history(target, s, ctx);
                return;
            }
        }
        let Some(d) = self.detail.as_mut() else { return };
        d.target = Some(target.clone());
        d.target_key = key.clone();
        d.sources.clear();
        d.warnings.clear();
        d.sources_loading = true;
        d.autoplay = autoplay;
        d.alt_open = false;
        let tb = self.tb();
        let tx = self.tx.clone();
        let ctx_yt = ctx.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let (list, warn) = crate::hazirlik::kaynaklar(&tb, &target);
            let _ = tx.send(Msg::Sources(key, list, warn));
            ctx.request_repaint();
        });
        self.find_youtube(&ctx_yt);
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
            ses_dili: target.ses_dili.clone(),
            resmi: None,
            position: prev.map(|p| p.position).unwrap_or(0.0),
            duration: prev.map(|p| p.duration).unwrap_or(0.0),
            updated: history::now(),
        }
    }

    /// Dizinin bölüm listesi: açık detay sayfası bu diziyse oradan, değilse arka planda yüklenir.
    fn bolum_listesi(&self, e: &Entry) -> play::Bolumler {
        let kutu: play::Bolumler = Arc::new(std::sync::Mutex::new(None));
        let bilinen = self
            .detail
            .as_ref()
            .filter(|d| d.preview.id == e.meta_id)
            .and_then(|d| d.meta.as_ref())
            .map(|m| m.episodes.clone())
            .filter(|l| !l.is_empty());
        if let Some(l) = bilinen {
            if let Ok(mut g) = kutu.lock() {
                *g = Some(l);
            }
        } else if !e.meta_id.is_empty() {
            let p = Preview {
                id: e.meta_id.clone(),
                kind: Kind::from_key(&e.kind),
                stype: e.stype.clone(),
                name: e.title.clone(),
                poster: None,
                year: None,
                background: None,
                rating: None,
                description: None,
                genres: vec![],
            };
            let k = kutu.clone();
            std::thread::spawn(move || {
                if let Ok(m) = catalog::meta(&p) {
                    if let Ok(mut g) = k.lock() {
                        *g = Some(m.episodes);
                    }
                }
            });
        }
        kutu
    }

    /// Oynatıcıda seçilen ya da jenerikten sonra gelen bölüm: dizinin sayfasında
    /// kaynağı bulunup en iyisiyle kendiliğinden oynatılır.
    fn sonraki_bolum(&mut self, t: Target, e: Option<Entry>, ctx: &egui::Context) {
        let ayni = match (&self.detail, &e) {
            (Some(d), Some(e)) => d.preview.id == e.meta_id,
            (Some(_), None) => true,
            _ => false,
        };
        if !ayni {
            if let Some(e) = e {
                self.apply(vec![Action::OpenEntry(e)], ctx);
            }
        }
        let Some(d) = self.detail.as_mut() else { return };
        if let Some(s) = t.season {
            d.season = s;
        }
        if let (Some(s), Some(ep)) = (t.season, t.episode) {
            self.toast(ctx, format!("S{s:02}E{ep:02} hazırlanıyor…"), false);
        }
        self.find_sources(t, true, ctx);
    }

    fn start_watch(&mut self, mut target: Target, source: Source, start: Option<f64>, entry: Entry, ctx: &egui::Context) {
        let start = if self.cfg.resume { start } else { None };
        let entry_meta = entry.clone();
        target.turkish |= self.detail_turkish();
        let label = match (target.season, target.episode) {
            (Some(s), Some(e)) => format!("{} · S{s:02}E{e:02}", target.title),
            _ => target.title.clone(),
        };
        let bolum = target.season.zip(target.episode);
        let bolumler = bolum.map(|_| self.bolum_listesi(&entry_meta));
        let (tb, cfg) = (self.tb(), self.cfg.clone());
        if let Some(id) = crate::youtube::Video::kimlik(&source.hash).map(String::from) {
            let baslik = label.clone();
            self.oynat(Playback::new(label, "YouTube hazırlanıyor…", Some(entry)), ctx, move |opts, cancel, emit| {
                play::play_youtube(&cfg, &id, &baslik, PlayOptions { start, bolumler, bolum, ..opts }, cancel, emit)
            });
            return;
        }
        self.oynat(Playback::new(label, "Hazırlanıyor…", Some(entry)), ctx, move |opts, cancel, emit| {
            play::watch(&tb, &cfg, &target, &source, PlayOptions { start, bolumler, bolum, ..opts }, cancel, emit)
        });
    }

    fn resume(&mut self, e: Entry, ctx: &egui::Context) {
        let target = Target {
            title: e.title.clone(),
            imdb: e.imdb.clone(),
            season: e.season,
            episode: e.episode,
            kitsu: e.kitsu.clone(),
            turkish: false,
            ses_dili: e.ses_dili.clone(),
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
            audio_tr: None,
            sesler: vec![],
        };
        let start = (!e.finished()).then_some(e.position);
        self.start_watch(target, source, start, e, ctx);
    }

    fn play_library_file(&mut self, torrent_id: i64, file: TbFile, ctx: &egui::Context) {
        let (tb, cfg) = (self.tb(), self.cfg.clone());
        self.oynat(Playback::new(file.short_name.clone(), "Akış linki alınıyor…", None), ctx, move |opts, cancel, emit| {
            play::play_file(&tb, &cfg, torrent_id, &file, opts, cancel, emit)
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

    fn yeni_bolum_sor(&self, ctx: &egui::Context) {
        let (pid, tx, ctx) = (self.social.profile_id(), self.tx.clone(), ctx.clone());
        if pid == 0 {
            return;
        }
        std::thread::spawn(move || {
            if let Ok(l) = crate::backend::yeni_bolumler(pid) {
                let _ = tx.send(Msg::YeniBolumler(pid, l));
                ctx.request_repaint();
            }
        });
    }

    fn yeni_bolum_geldi(&mut self, pid: i64, l: Vec<crate::backend::YeniBolum>, ctx: &egui::Context) {
        if pid != self.social.profile_id() {
            return;
        }
        // izlerken haber verilmez, sonraki soruşta söylenir
        let yeni: Vec<_> = l.iter().filter(|y| !y.goruldu).collect();
        if let (Some(y), true) = (yeni.first(), self.playback.is_none()) {
            let ad = format!("{} {}. bölüm izlemeye hazır", y.ad, y.bolum);
            self.toast(ctx, if yeni.len() > 1 { format!("{ad} · {} yeni bölüm daha", yeni.len() - 1) } else { ad }, false);
            // pencere arkadaysa görev çubuğunda yanar
            ctx.send_viewport_cmd(egui::ViewportCommand::RequestUserAttention(egui::UserAttentionType::Informational));
            std::thread::spawn(move || crate::backend::yeni_goruldu(pid));
        }
        self.yeni_bolumler = l;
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
        let kare = ctx.cumulative_pass_nr();
        match self.img_used.get_mut(url) {
            Some(k) => *k = kare,
            None => {
                self.img_used.insert(url.to_string(), kare);
            }
        }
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

    /// Uzun gezinmede yüzlerce afiş dokusu (her biri ~1 MB) birikip belleği ve
    /// ekran kartını yoruyordu: bir süredir görünmeyenler atılır, gerekirse yeniden yüklenir.
    fn evict_images(&mut self, ctx: &egui::Context) {
        let kare = ctx.cumulative_pass_nr();
        if kare % 120 != 0 || self.images.len() < 300 {
            return;
        }
        let eski: Vec<String> = self
            .img_used
            .iter()
            .filter(|(u, k)| kare.saturating_sub(**k) > 900 && !matches!(self.images.get(*u), Some(Img::Loading)))
            .map(|(u, _)| u.clone())
            .collect();
        for u in eski {
            self.images.remove(&u);
            self.img_used.remove(&u);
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
                Msg::Catalog(feed, id, skip, res) => self.on_catalog(feed, id, skip, res),
                Msg::YeniBolumler(pid, l) => self.yeni_bolum_geldi(pid, l, ctx),
                Msg::Resmi(id, l, eslesti) => {
                    if let Some(d) = self.detail.as_mut().filter(|d| d.preview.id == id) {
                        // boş liste: eşleme gecikti, eldeki videolar kalır
                        if !l.is_empty() {
                            d.resmi = l;
                        }
                        d.resmi_eslesti = eslesti;
                    }
                }
                Msg::Extras(id, res) => {
                    self.on_extras(id, res);
                    self.resmi_bak(ctx);
                    self.find_youtube(ctx);
                }
                Msg::People(q, res) => {
                    if q == self.query.trim() {
                        self.people = res.unwrap_or_default();
                    }
                }
                Msg::PersonLoaded(pid, res) => {
                    if let Some(ps) = self.person.as_mut().filter(|p| p.id == pid) {
                        match res {
                            Ok(pg) => ps.page = Some(pg),
                            Err(e) => ps.error = Some(e),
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
                    // Detay açılır açılmaz: TMDB ekleri + en iyi sürümü bul (butona basmaya gerek yok)
                    self.after_meta(&id, ctx);
                }
                Msg::Youtube(key, res) => {
                    let mut play: Option<(Target, crate::youtube::Video)> = None;
                    let mut oteki: Option<Target> = None;
                    if let Some(d) = self.detail.as_mut().filter(|d| d.yt_key == key) {
                        d.yt_loading = false;
                        d.yt = res.unwrap_or_default();
                        // "İzle"ye basılmış, resmî yayın bekleniyordu: varsa o, yoksa öteki kaynaklar
                        if d.autoplay {
                            if let (Some(t), Some(v)) = (d.target.clone(), d.yt.first().cloned()) {
                                d.autoplay = false;
                                play = Some((t, v));
                            } else if !d.sources_loading {
                                oteki = d.target.clone();
                            }
                        }
                    }
                    if let Some((t, v)) = play {
                        self.watch_youtube(t, v, ctx);
                    } else if let Some(t) = oteki {
                        if let Some(d) = self.detail.as_mut() {
                            d.autoplay = false;
                        }
                        match self.en_iyi_kaynak(&self.usable_sources()) {
                            Some(s) => self.watch_with_history(t, s, ctx),
                            None => self.kaynak_yok(ctx),
                        }
                    }
                }
                Msg::Sources(key, list, warn) => {
                    let mut auto: Option<(Target, Source)> = None;
                    let mut yt_auto: Option<Target> = None;
                    let mut none = false;
                    let fresh = self.detail.as_ref().is_some_and(|d| d.target_key == key);
                    if fresh {
                        if let Some(d) = self.detail.as_mut() {
                            d.sources_loading = false;
                            d.sources = list;
                            d.warnings = warn;
                        }
                        let usable = self.usable_sources();
                        let pick = self.en_iyi_kaynak(&usable);
                        let d = self.detail.as_mut().unwrap();
                        if d.autoplay {
                            d.autoplay = false;
                            match (d.target.clone(), pick) {
                                // Türk yapımında önce resmî YouTube yayını (aranıyorsa beklenir)
                                (Some(t), _) if !d.yt.is_empty() || d.yt_loading => yt_auto = Some(t),
                                (Some(t), Some(s)) => auto = Some((t, s)),
                                _ => none = true,
                            }
                        }
                        self.find_youtube(ctx);
                    }
                    if none {
                        self.kaynak_yok(ctx);
                    }
                    if let Some(t) = yt_auto {
                        let first = self.detail.as_ref().and_then(|d| d.yt.first().cloned());
                        match first {
                            Some(v) => self.watch_youtube(t, v, ctx),
                            // YouTube sonucu gelince oynatılsın
                            None => {
                                if let Some(d) = self.detail.as_mut() {
                                    d.autoplay = true;
                                }
                            }
                        }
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
                                let ilerledi = (pos - p.position).abs() > 0.5;
                                p.position = pos;
                                p.duration = dur;
                                // bilgisayar kapanırsa ya da uygulama beklenmedik biçimde kapanırsa kalınan dakika kaybolmasın
                                if ilerledi && p.entry.is_some() && p.kaydedildi.elapsed().as_secs() >= 20 {
                                    p.kaydedildi = std::time::Instant::now();
                                    save = true;
                                }
                                if let Some(e) = p.entry.as_mut() {
                                    e.position = pos;
                                    e.duration = dur;
                                    e.updated = history::now();
                                }
                            }
                            Event::Baslik(b) => {
                                if !b.is_empty() {
                                    p.label = b;
                                }
                            }
                            Event::Bekle(s) => {
                                // oynatıcı kapandı: siyah ekran yerine bekleme kartı
                                p.playing = false;
                                p.remote = None;
                                p.position = 0.0;
                                p.duration = 0.0;
                                p.status = s;
                            }
                            Event::Fullscreen(on) => {
                                // oynatıcının tam ekranından çıkınca uygulamanın kendi
                                // pencere moduna dön (pencereli tam ekransa öyle kalır)
                                ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(on || window_full()));
                            }
                            Event::Kopya(s) => {
                                if let Some(e) = p.entry.as_mut() {
                                    e.hash = s.hash;
                                    e.source_title = s.title;
                                    e.filename = s.filename;
                                }
                            }
                            Event::SubLook(scale, pos) => {
                                self.cfg.sub_scale = scale.clamp(crate::config::SUB_SCALE_MIN, crate::config::SUB_SCALE_MAX);
                                self.cfg.sub_pos = pos;
                                let _ = self.cfg.save();
                            }
                        }
                    }
                    if save {
                        self.save_progress();
                    }
                }
                Msg::WatchDone(res) => {
                    let mut sonraki = None;
                    let mut yt_hata: Option<Entry> = None;
                    match res {
                        Ok(o) => {
                            if let Some(t) = o.next.clone() {
                                sonraki = Some((t, self.playback.as_ref().and_then(|p| p.entry.clone())));
                            }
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
                        Err(e) => {
                            let iptal = self.playback.as_ref().is_none_or(|p| p.cancel.load(std::sync::atomic::Ordering::Relaxed));
                            yt_hata = self.playback.as_ref().and_then(|p| p.entry.clone()).filter(|x| !iptal && crate::youtube::Video::kimlik(&x.hash).is_some());
                            if yt_hata.is_none() {
                                self.toast(ctx, e, true);
                            }
                        }
                    }
                    // yarıda kapatılan film sayfasında durulurken odada yeniden sıraya girer; biten girmez
                    let bitti = self.playback.as_ref().and_then(|p| p.entry.as_ref()).is_some_and(|e| e.finished());
                    if !bitti {
                        self.sirada.clear();
                    }
                    self.playback = None;
                    if let Some(e) = yt_hata {
                        if !self.youtube_acilmadi(&e, ctx) {
                            self.toast(ctx, "YouTube yayını açılamadı", true);
                        }
                    }
                    if let Some((t, e)) = sonraki {
                        self.sonraki_bolum(t, e, ctx);
                    } else if let Some(exe) = self.guncel_exe.take() {
                        // kalınan dakika sunucuya yazılsın diye biraz beklenir
                        let tx = self.tx.clone();
                        let ctx = ctx.clone();
                        std::thread::spawn(move || {
                            std::thread::sleep(std::time::Duration::from_secs(3));
                            let _ = tx.send(Msg::UpdateInstalled(Ok(exe)));
                            ctx.request_repaint();
                        });
                    }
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
                Msg::OdaAcildi(res) => {
                    self.oda_aciliyor = false;
                    match res {
                        Ok(o) => {
                            self.oda = Some(o);
                            self.davet_kopyala(ctx);
                        }
                        Err(e) => self.toast(ctx, e, true),
                    }
                }
                Msg::Davet(kod) => self.davete_katil(kod, ctx),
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
                        Ok(exe) if self.playback.is_some() => {
                            self.toast(ctx, "Güncelleme hazır, videoyu kapatınca açılacak", false);
                            self.update = None;
                            self.guncel_exe = Some(exe);
                        }
                        Ok(exe) => updater::restart(&exe),
                        Err(e) => self.update_msg = Some(e),
                    }
                }
            }
        }
    }

    fn watch_with_history(&mut self, mut tg: Target, s: Source, ctx: &egui::Context) {
        tg.ses_dili = self.secilen_ses();
        self.goruntu_iste(&tg, &s);
        if !self.dublaj_var() && !self.detail_turkish() && self.detail.as_ref().is_some_and(|d| d.dublaj == Some(true)) {
            self.toast(ctx, "Bunun dublajlı kopyası bulunamadı, altyazılı açılıyor", false);
        }
        if let Some(g) = self.detail.as_ref().and_then(|d| d.meta.as_ref()).map(|m| m.genres.clone()) {
            self.local.add_taste(&g);
        }
        let e = self.history_entry(&tg, &s);
        let start = (!e.finished() && e.hash == s.hash && e.position > 0.0).then_some(e.position);
        self.start_watch(tg, s, start, e, ctx);
    }

    fn apply(&mut self, actions: Vec<Action>, ctx: &egui::Context) {
        for a in actions {
            match a {
                Action::Nav(p) => {
                    self.detail = None;
                    self.detail_stack.clear();
                    self.page = p;
                    if p == Page::Library {
                        self.load_library(ctx);
                    }
                    ctx.data_mut(|d| d.insert_temp(egui::Id::unique("scroll_top"), true));
                }
                Action::Open(p) => self.open_detail(p, ctx),
                Action::Back => self.detail = None,
                Action::FindSources(tg, auto) => self.find_sources(tg, auto, ctx),
                Action::BolumHazirla(mut tg) => {
                    if self.playback.is_none() && !self.detail_turkish() {
                        tg.ses_dili = self.secilen_ses();
                        crate::hazirlik::bolum(self.tb(), &self.cfg, &tg);
                    }
                }
                Action::Watch(tg, s) => self.watch_with_history(tg, s, ctx),
                Action::WatchResmi(id, ad) => self.play_id(id, ad, ctx),
                Action::ToggleResmi => {
                    if let Some(d) = self.detail.as_mut() {
                        d.resmi_acik = !d.resmi_acik;
                        // açık sezonda hiç dublaj yoksa dublajlı ilk sezona geçilir
                        let mut sezonlar: Vec<u32> = d.resmi.iter().filter_map(|v| v.kart.map(|k| k.0)).collect();
                        sezonlar.sort();
                        if d.resmi_acik && !sezonlar.contains(&d.season) {
                            if let Some(s) = sezonlar.first() {
                                d.season = *s;
                                d.ep_from = 0;
                            }
                        }
                    }
                }
                Action::WatchYoutube(tg, v) => self.watch_youtube(tg, v, ctx),
                Action::Resume(e) => self.resume(e, ctx),
                Action::Forget(key) => {
                    // dizinin öbür yarım bölümleri de gider, yoksa yerine onlar çıkardı
                    let yapim = self.history.iter().find(|e| e.key == key).map(|e| e.yapim().to_string());
                    let sil = |e: &Entry| e.key == key || (!e.finished() && Some(e.yapim()) == yapim.as_deref());
                    for e in self.history.iter().filter(|e| sil(e)) {
                        self.social.forget_history(&e.key);
                    }
                    self.history.retain(|e| !sil(e));
                    history::save(&self.history);
                }
                Action::Season(s) => {
                    if let Some(d) = self.detail.as_mut() {
                        d.season = s;
                        d.ep_from = 0;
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
                        self.rows.remove(&Feed::new(k, Src::Search(q.clone())));
                    }
                    self.search_people(q, ctx);
                    ctx.data_mut(|d| d.insert_temp(egui::Id::unique("scroll_top"), true));
                }
                Action::LoadMore(f) => self.load_more(f, ctx),
                Action::BrowseGenre(g) => {
                    self.browse_genre = g;
                    ctx.data_mut(|d| d.insert_temp(egui::Id::unique("scroll_top"), true));
                }
                Action::OpenPerson(id) => self.open_person(id, ctx),
                Action::PersonBack => match self.detail_stack.pop() {
                    Some(d) => self.detail = Some(d),
                    None => self.page = Page::Home,
                },
                Action::Trailer(key) => ctx.open_url(egui::OpenUrl::new_tab(format!("https://www.youtube.com/watch?v={key}"))),
                Action::Download(tg, src) => self.start_download(tg, src, ctx),
                Action::DlCancel(k) => self.downloads.cancel(&k),
                Action::DlRetry(k) => {
                    if let Some(it) = self.downloads.get(&k) {
                        let c = ctx.clone();
                        self.downloads.start(it, None, self.tb(), self.cfg.clone(), move || c.request_repaint());
                    }
                }
                Action::DlRemove(k, del) => self.downloads.remove(&k, del),
                Action::PlayDownload(k) => self.play_download(&k, ctx),
                Action::OpenFolder => {
                    let dir = downloads::folder();
                    let _ = std::fs::create_dir_all(&dir);
                    ctx.open_url(egui::OpenUrl::same_tab(format!("file:///{}", dir.to_string_lossy().replace('\\', "/"))));
                }
                Action::WebIndir(s) => {
                    let c = ctx.clone();
                    match self.downloads.baglanti(&s, self.tb(), self.cfg.clone(), move || c.request_repaint()) {
                        Ok(()) => self.web_input.clear(),
                        Err(e) => self.toast(ctx, e, true),
                    }
                }
                Action::LibTab(t) => {
                    self.lib_tab = t;
                    if t == LibTab::TorBox {
                        self.load_library(ctx);
                    }
                }
                Action::EpRange(from) => {
                    if let Some(d) = self.detail.as_mut() {
                        d.ep_from = from;
                    }
                }
                Action::ToggleAlt => {
                    if let Some(d) = self.detail.as_mut() {
                        d.alt_open = !d.alt_open;
                    }
                }
                Action::Kalite(k) => {
                    if let Some(d) = self.detail.as_mut() {
                        d.kalite = k;
                    }
                }
                Action::Dublaj(tr) => {
                    if let Some(d) = self.detail.as_mut() {
                        d.dublaj = Some(tr);
                        d.alt_open = false;
                        d.kalite = None;
                    }
                }
                Action::OpenEntry(e) => {
                    let ses = e.ses_dili.as_deref().map(|l| l == "tr");
                    let p = Preview {
                        id: e.meta_id.clone(),
                        kind: Kind::from_key(&e.kind),
                        stype: e.stype.clone(),
                        name: e.title.clone(),
                        poster: e.poster.clone(),
                        year: None,
                        background: e.background.clone(),
                        rating: None,
                        description: None,
                        genres: vec![],
                    };
                    if !p.id.is_empty() {
                        self.open_detail(p, ctx);
                        if let Some(d) = self.detail.as_mut() {
                            d.dublaj = ses;
                        }
                    }
                }
                Action::InstallUpdate => self.install_update(ctx),
                Action::Birlikte => self.birlikte_degistir(ctx),
                Action::BirlikteKopyala => self.davet_kopyala(ctx),
            }
        }
    }

    // ------------------------------------------------------------------ görünüm

    fn nav(&mut self, ui: &mut Ui, acts: &mut Vec<Action>) {
        // Üst çubuğun boş yerleri pencereyi taşır (çift tık: büyüt/küçült)
        let ctx = ui.ctx().clone();
        let maximized = window_full();
        let top = ui.max_rect().min;
        let drag_rect = egui::Rect::from_min_size(top, Vec2::new(ui.max_rect().width(), 62.0));
        let drag = ui.interact(drag_rect, egui::Id::unique("title-drag"), Sense::click_and_drag());
        if drag.double_clicked() {
            toggle_window_full(&ctx);
        } else if drag.drag_started() && !maximized {
            ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
        }
        ui.add_space(14.0);
        ui.horizontal(|ui| {
            ui.add_space(PAD - 8.0);
            let baslik = self.cfg.baslik().to_string();
            let brand = ui
                .scope(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    ui.horizontal(|ui| {
                        if let Some(logo) = &self.logo {
                            ui.add(egui::Image::new((logo.id(), Vec2::splat(36.0))));
                        }
                        ui.label(RichText::new(baslik).font(t::fd(21.0)).color(t::TEXT));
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
                ("Spor", Page::Sports),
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
                let compact = ctx.content_rect().width() < 1500.0;
                self.with_social(|s, app| s.nav_buttons(ui, app, compact));
                if t::pill_small(ui, "Ayarlar", self.page == Page::Settings && self.detail.is_none()).clicked() {
                    acts.push(Action::Nav(Page::Settings));
                }
                self.update_pill(ui, acts);
                let edit = egui::TextEdit::singleline(&mut self.query)
                    .hint_text(RichText::new("Film, dizi, anime ara").color(t::TEXT_FAINT))
                    .font(t::f(13.5))
                    .margin(Vec2::new(14.0, 7.0))
                    .desired_width((ui.available_width() - 40.0).clamp(110.0, 240.0));
                let r = ui.add(edit);
                if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    acts.push(Action::Search);
                }
            });
        });
        ui.add_space(12.0);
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

    // ----- ayarlar

    fn settings_view(&mut self, ui: &mut Ui) {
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

        let cfg = &mut self.cfg;

        // --- Görünüm
        card(ui, "Görünüm", "", &mut |ui| {
            row(ui, "Sol üstteki yazı", "Boş bırakırsan uygulamanın adı yazar.", |ui| {
                let r = ui.add(
                    egui::TextEdit::singleline(&mut cfg.baslik)
                        .hint_text(crate::config::UYGULAMA)
                        .char_limit(40)
                        .margin(Vec2::new(12.0, 8.0))
                        .desired_width(260.0),
                );
                changed |= r.changed();
            });
        });

        // --- Altyazı
        card(ui, "Altyazı", "Yalnız Türkçe altyazı gösterilir; kendiliğinden bulunur ve açılır.", &mut |ui| {
            row(ui, "Altyazıyı otomatik aç", "Kapalıysa altyazı indirilir ama sen açana kadar görünmez.", |ui| {
                changed |= t::toggle(ui, &mut cfg.sub_auto).changed();
            });
            row(ui, "Türkçesi yoksa yapay zekâ hazırlasın", "Türkçe altyazı bulunamazsa İngilizcesi Türkçeye çevrilir ve kendiliğinden açılır.", |ui| {
                changed |= t::toggle(ui, &mut cfg.ai_subs).changed();
            });
            row(ui, "Altyazıyı sese göre eşitle", "Konuşmalar dinlenir, altyazı erken ya da geç geliyorsa kendiliğinden düzeltilir.", |ui| {
                changed |= t::toggle(ui, &mut cfg.auto_sync).changed();
            });
            row(ui, "Boyut", "Oynatırken altyazı menüsünden de değiştirebilirsin.", |ui| {
                let mut v = cfg.sub_scale() * 100.0;
                if t::slider(ui, &mut v, crate::config::SUB_SCALE_MIN * 100.0, crate::config::SUB_SCALE_MAX * 100.0, 5.0, 200.0) {
                    cfg.sub_scale = v / 100.0;
                    changed = true;
                }
                ui.label(RichText::new(format!("%{:.0}", cfg.sub_scale() * 100.0)).font(t::fm(13.0)));
            });
            row(ui, "Konum", "Altyazının ekranın altından yüksekliği.", |ui| {
                let mut v = cfg.sub_pos as f32;
                if t::slider(ui, &mut v, 0.0, crate::config::SUB_POS_MAX as f32, 1.0, 200.0) {
                    cfg.sub_pos = v as u8;
                    changed = true;
                }
                ui.label(RichText::new(if cfg.sub_pos == 0 { "En alt".to_string() } else { format!("%{}", cfg.sub_pos) }).font(t::fm(13.0)));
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
        let tmdb_input = &mut self.cfg.tmdb_key;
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
                ui.label(RichText::new("TMDB API anahtarı").font(t::fm(14.0)));
                let hint = "Oyuncular, yorumlar ve orijinal isimler için. Boş bırakırsan Watch Naphian sunucusu kullanılır.";
                ui.label(RichText::new(hint).font(t::f(12.0)).color(t::TEXT_FAINT));
                ui.add_space(6.0);
                ui.add(egui::TextEdit::singleline(tmdb_input).password(true).margin(Vec2::new(12.0, 8.0)).desired_width(f32::INFINITY));
                ui.add_space(12.0);
                ui.label(RichText::new("Oynatıcı").font(t::fm(14.0)));
                ui.label(RichText::new("Oynatıcı uygulamanın içinde gelir, boş bırak. Başka bir mpv kullanmak istersen tam yolunu yaz.").font(t::f(12.0)).color(t::TEXT_FAINT));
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
            self.cfg.tmdb_key = self.cfg.tmdb_key.trim().to_string();
            tmdb::set_key(&self.cfg.tmdb_key);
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
                    ui.label(RichText::new(crate::config::UYGULAMA).font(t::fd(18.0)));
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

/// Uygulamanın pencere modu: true = pencereli tam ekran (kenarlıksız, görev
/// çubuğunun da üstünde), false = normal pencere. Açılışta tam ekran.
static WINDOW_FULL: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);

fn window_full() -> bool {
    WINDOW_FULL.load(std::sync::atomic::Ordering::Relaxed)
}

/// Pencereli tam ekran istenmişse pencereyi tam ekranda tutar: açılışta ilk
/// karede geçer; pencere "büyütülmüş" kalmış ya da çizim alanı ekrandan kısa
/// kalmışsa (altta görev çubuğu boyu şerit) tam ekrana yeniden geçirir.
fn keep_window_full(ctx: &egui::Context, wid: Option<i64>) {
    use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
    static BEKLE: AtomicU32 = AtomicU32::new(0);
    static DENEME: AtomicU32 = AtomicU32::new(0);
    if !window_full() {
        DENEME.store(0, Relaxed);
        return;
    }
    let (full, maxed, mini, inner, monitor) = ctx.input(|i| {
        let v = i.viewport();
        (v.fullscreen.unwrap_or(false), v.maximized.unwrap_or(false), v.minimized.unwrap_or(false), v.inner_rect, v.monitor_size)
    });
    // simge durumundaysa dokunma (yoksa pencere kendiliğinden geri açılır)
    if mini {
        return;
    }
    let short = match (inner, monitor) {
        (Some(r), Some(m)) => r.height() + 2.0 < m.y || r.width() + 2.0 < m.x,
        _ => false,
    };
    if full && !maxed && !short {
        DENEME.store(0, Relaxed);
        // Pencere önce normal pencere olarak açıldığı için egui kenarlıksız pencere
        // gölgesini açıyor; Windows bu gölgeyi tepede 1 piksellik çizgi olarak
        // çiziyor ve tam ekrana geçince kendiliğinden kapanmıyor. Tam ekrandayken
        // gönderilen Decorations(false) gölgeyi kapatır (egui-winit #8399).
        static GOLGE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
        if !GOLGE.swap(true, Relaxed) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Decorations(false));
        }
        if let Some(h) = wid {
            tam_ekran_payi(h);
        }
        return;
    }
    // komutlar işlenene kadar birkaç kare bekle; sonsuz döngüye girme
    if BEKLE.load(Relaxed) > 0 {
        BEKLE.fetch_sub(1, Relaxed);
        ctx.request_repaint();
        return;
    }
    if DENEME.fetch_add(1, Relaxed) >= 4 {
        return;
    }
    BEKLE.store(10, Relaxed);
    if maxed {
        ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(false));
    }
    if full {
        // tam ekranda ama çizim alanı kısa: çıkıp yeniden gir
        ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(false));
    }
    ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(true));
    ctx.request_repaint();
}

/// Büyüt düğmesi / üst çubuğa çift tık: pencereli tam ekran ↔ normal pencere
fn toggle_window_full(ctx: &egui::Context) {
    let on = !window_full();
    WINDOW_FULL.store(on, std::sync::atomic::Ordering::Relaxed);
    ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(on));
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
                B::Max => toggle_window_full(ctx),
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
        if self.detail.is_none() {
            crate::hazirlik::birak();
        }
        keep_window_full(ctx, self.wid);
        if !self.started {
            self.started = true;
            self.check_update(ctx, false);
        }
        // Güncellemeyi arada bir kendiliğinden kontrol et (30 dakikada bir)
        let now = ctx.input(|i| i.time);
        if self.last_update_check == 0.0 {
            self.last_update_check = now;
        } else if now - self.last_update_check > 1800.0 && self.update.is_none() {
            self.last_update_check = now;
            self.check_update(ctx, false);
        }
        // Takip edilen dizilerin yeni bölümleri: profil açılınca ve 5 dakikada bir
        let pid = self.social.profile_id();
        if pid != self.yeni_soruldu.0 || now - self.yeni_soruldu.1 > 300.0 {
            if pid != self.yeni_soruldu.0 {
                self.yeni_bolumler.clear();
            }
            self.yeni_soruldu = (pid, now);
            self.yeni_bolum_sor(ctx);
        }
        self.process_messages(ctx);
        self.evict_images(ctx);
        for ev in self.social.poll(ctx) {
            match ev {
                social::Event::Open(p) => self.apply(vec![Action::Open(p)], ctx),
                social::Event::History(list) => {
                    self.history = list;
                    history::save(&self.history);
                }
                social::Event::Gecmis(list) => {
                    self.history = history::birlestir(&self.history, list, history::now());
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
        // Davetle izleyen üye olmak zorunda değil: giriş ekranından önce
        if self.playback.as_ref().is_some_and(|p| p.misafir) {
            egui::CentralPanel::default().frame(egui::Frame::new().fill(t::BG)).show(ui, |_| {});
            self.overlays(&ctx);
            edge_resize(&ctx);
            return;
        }
        // Giriş şifresi, hesap ve profil seçimi tamamlanmadan ana arayüz açılmaz
        if !self.with_social(|s, app| s.gate(ui, app)) {
            // (davetten dönen misafire "birlikte izleme bitti" bildirimi burada da görünsün)
            self.overlays(&ctx);
            edge_resize(&ctx);
            return;
        }
        let mut acts = Vec::new();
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
                (_, Page::Sports) => "sports".into(),
                (_, Page::Settings) => "settings".into(),
                (_, Page::Person(id)) => format!("person-{id}"),
            };
            self.nav_under = None;
            sa.id_salt(id).show(ui, |ui| {
                // Ana sayfa ve detayda büyük görsel üst çubuğun altından başlar
                let under = self.detail.is_some() || matches!(self.page, Page::Home | Page::Person(_));
                if !under {
                    ui.add_space(self.nav_h);
                }
                if self.detail.is_some() {
                    self.detail_view(ui, &mut acts);
                } else {
                    match self.page {
                        Page::Home => self.home(ui, &mut acts),
                        Page::Browse(k) => self.browse(ui, k, &mut acts),
                        Page::Search => self.search(ui, &mut acts),
                        Page::Library => self.library_view(ui, &mut acts),
                        Page::Sports => {
                            let mut sports = std::mem::take(&mut self.sports);
                            let mut oda_acts = Vec::new();
                            let istekler = {
                                // iki kapanış da App'i kullanıyor: düğmenin durumu önceden alınır
                                let app = std::cell::RefCell::new(&mut *self);
                                sports.ui(ui, &mut |u| app.borrow_mut().texture(u, (128, 128), &ctx), &mut |ui| {
                                    app.borrow().birlikte_dugmesi(ui, &mut oda_acts, true);
                                    if app.borrow().acik_oda().is_some() && t::pill_small(ui, "Bağlantıyı kopyala", false).clicked() {
                                        oda_acts.push(Action::BirlikteKopyala);
                                    }
                                })
                            };
                            self.sports = sports;
                            acts.append(&mut oda_acts);
                            for i in istekler {
                                match i {
                                    crate::sports::Istek::Oynat(y, b) => self.play_yayin(y, b, &ctx),
                                    crate::sports::Istek::Sayfa(u) => ctx.open_url(egui::OpenUrl::new_tab(u)),
                                    crate::sports::Istek::Mesaj(m, hata) => {
                                        self.last_link = None;
                                        self.toast(&ctx, m, hata);
                                    }
                                }
                            }
                        }
                        Page::Settings => self.settings_view(ui),
                        Page::Person(_) => self.person_view(ui, &mut acts),
                    }
                }
            });
        });
        // Yarı saydam, arkası bulanık görünen üst çubuk (içeriğin üstünde durur)
        self.nav_overlay(&ctx, &mut acts);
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
