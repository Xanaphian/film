//! Hesap ve sosyal arayüz: giriş şifresi, giriş/kayıt, profil seçimi,
//! ilk açılışta sevilen yapımların seçimi, sağ üstteki profil menüsü,
//! "İzlediklerim" sayfası, sohbet paneli, İsimsiz Anlatım ve detay
//! sayfasındaki beğen / sonra izle / yorumlar.
//!
//! `App` bu modüle küçük kancalarla bağlanır; durum burada tutulur.

use crate::backend::{self, AiTitle, ChatMsg, Comment, FavItem, Favorites, Mark, Me, Profile, RecRow};
use crate::catalog::{self, Kind, Preview};
use crate::history::Entry;
use crate::theme as t;
use egui::{Align, Color32, CornerRadius, Layout, Pos2, Rect, RichText, Sense, Stroke, TextureHandle, Ui, Vec2};
use std::collections::HashMap;
use std::sync::mpsc::{channel, Receiver, Sender};

/// Poster/avatar dokularını `App`'in önbelleğinden almak için
pub trait Textures {
    fn tex(&mut self, url: &str, ctx: &egui::Context) -> Option<TextureHandle>;
}

/// `App`'e geri bildirilen olaylar
pub enum Event {
    /// Bu yapımın detay sayfasını aç
    Open(Preview),
    /// Profil değişti: geçmiş bu profilinkiyle değiştirilsin
    History(Vec<Entry>),
    /// Sunucudaki geçmiş: eldekiyle birleştirilir (yeni olan kalır)
    Gecmis(Vec<Entry>),
    Toast(String, bool),
}

const COLORS: [Color32; 8] = [
    Color32::from_rgb(229, 72, 77),
    Color32::from_rgb(245, 140, 50),
    Color32::from_rgb(232, 196, 60),
    Color32::from_rgb(70, 180, 110),
    Color32::from_rgb(56, 160, 210),
    Color32::from_rgb(98, 110, 230),
    Color32::from_rgb(170, 90, 220),
    Color32::from_rgb(225, 95, 165),
];

pub fn profile_color(i: u8) -> Color32 {
    COLORS[(i as usize) % COLORS.len()]
}

enum Msg {
    Access(Result<(), String>),
    Auth(Result<(), String>),
    Me(Result<Me, String>),
    ProfileSaved(Result<Profile, String>, bool),
    ProfileDeleted(Result<i64, String>),
    History(i64, Result<Vec<Entry>, String>),
    Catalog(Kind, String, Result<Vec<Preview>, String>),
    Favorites(Result<Profile, String>),
    Marks(i64, Result<(Vec<Mark>, Vec<Mark>), String>),
    Social(String, Result<backend::Social, String>),
    Comments(String, Result<Vec<Comment>, String>),
    Chat(Result<Vec<ChatMsg>, String>),
    ChatSent(Result<(), String>),
    Describe(u64, Result<Vec<AiTitle>, String>),
    DescribeItem(u64, usize, Option<Preview>),
    Resolved(Option<Preview>, String),
    Recs(i64, Result<Vec<RecRow>, String>),
    RecItem(usize, usize, Option<Preview>),
    Password(Result<(), String>),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum AuthMode {
    Login,
    Register,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ProfileTab {
    History,
    Likes,
    Later,
    Favorites,
}

#[derive(Default)]
struct Editor {
    id: i64,
    name: String,
    color: u8,
    is_kid: bool,
    avatar_path: String,
}

struct Onboard {
    step: usize,
    query: String,
    results: HashMap<Kind, Vec<Preview>>,
    loading: bool,
    picked: Favorites,
    searched: String,
}

impl Onboard {
    fn new(existing: &Favorites) -> Self {
        Self {
            step: 0,
            query: String::new(),
            results: HashMap::new(),
            loading: false,
            picked: existing.clone(),
            searched: String::new(),
        }
    }
}

const STEPS: [(Kind, &str, &str); 3] = [
    (Kind::Movie, "Sevdiğin 5 filmi seç", "movie"),
    (Kind::Series, "Sevdiğin 5 diziyi seç", "series"),
    (Kind::Anime, "Sevdiğin 5 animeyi seç", "anime"),
];

fn list_mut(f: &mut Favorites, kind: Kind) -> &mut Vec<FavItem> {
    match kind {
        Kind::Movie => &mut f.movie,
        Kind::Series => &mut f.series,
        Kind::Anime => &mut f.anime,
    }
}

fn spawn<F: FnOnce() -> Msg + Send + 'static>(tx: &Sender<Msg>, ctx: &egui::Context, f: F) {
    let tx = tx.clone();
    let ctx = ctx.clone();
    std::thread::spawn(move || {
        let _ = tx.send(f());
        ctx.request_repaint();
    });
}

/// Yapay zekânın verdiği adı katalogda bulur (yıl ve IMDb kimliğine bakarak).
fn resolve(t: &AiTitle) -> Option<Preview> {
    let kind = Kind::from_key(&t.kind);
    let found = catalog::catalog(kind, &t.name).ok()?;
    if found.is_empty() {
        return None;
    }
    if !t.imdb_id.is_empty() {
        if let Some(p) = found.iter().find(|p| p.id == t.imdb_id) {
            return Some(p.clone());
        }
    }
    let year = t.year.to_string();
    found
        .iter()
        .find(|p| p.year.as_deref().is_some_and(|y| y.starts_with(&year)))
        .or_else(|| found.iter().find(|p| p.name.eq_ignore_ascii_case(&t.name)))
        .or(found.first())
        .cloned()
}

fn ago(ts: i64) -> String {
    let d = (crate::history::now() as i64 - ts).max(0);
    match d {
        0..=59 => "şimdi".into(),
        60..=3599 => format!("{} dk", d / 60),
        3600..=86399 => format!("{} sa", d / 3600),
        _ => format!("{} gün", d / 86400),
    }
}

pub struct SocialUi {
    tx: Sender<Msg>,
    rx: Receiver<Msg>,
    // giriş
    access_input: String,
    user_input: String,
    pass_input: String,
    pass2_input: String,
    mode: AuthMode,
    busy: bool,
    error: Option<String>,
    // hesap
    me: Option<Me>,
    me_loading: bool,
    pub profile: Option<Profile>,
    managing: bool,
    editor: Option<Editor>,
    onboard: Option<Onboard>,
    // menü ve sayfalar
    menu_open: bool,
    profile_page: Option<ProfileTab>,
    likes: Vec<Mark>,
    later: Vec<Mark>,
    pw_old: String,
    pw_new: String,
    pw_open: bool,
    // sohbet
    pub chat_open: bool,
    chat: Vec<ChatMsg>,
    chat_input: String,
    chat_polled: f64,
    /// Geçmişin sunucudan en son istendiği an (başka cihazda izlenen yer buraya da gelsin)
    gecmis_bakildi: f64,
    gecmis_var: bool,
    chat_seen: i64,
    chat_loading: bool,
    // İsimsiz Anlatım
    describe_open: bool,
    describe_text: String,
    describe_sent: String,
    describe_changed: f64,
    describe_req: u64,
    describe_busy: bool,
    describe_results: Vec<AiTitle>,
    describe_error: Option<String>,
    /// 0: İsimsiz Anlatım (adı bulma), 1: Öneri yap
    describe_mode: usize,
    /// Sonuçların katalog karşılıkları (afiş için): None = aranıyor
    describe_found: Vec<Option<Option<Preview>>>,
    suggest_text: String,
    resolving: Option<String>,
    // detay sayfası
    social_id: String,
    social: Option<backend::Social>,
    comment_input: String,
    // öneriler
    recs_for: i64,
    recs_loading: bool,
    recs_error: Option<String>,
    pub recs: Vec<(String, Vec<Option<Preview>>)>,
    started: bool,
    /// Hesap/profil değişti: ekrandaki eski geçmiş silinsin (başka hesabınki görünmesin)
    clear_history: bool,
}

impl Default for SocialUi {
    fn default() -> Self {
        let (tx, rx) = channel();
        let s = backend::session();
        Self {
            tx,
            rx,
            access_input: String::new(),
            user_input: s.username.clone(),
            pass_input: String::new(),
            pass2_input: String::new(),
            mode: if s.username.is_empty() { AuthMode::Register } else { AuthMode::Login },
            busy: false,
            error: None,
            me: None,
            me_loading: false,
            profile: None,
            managing: false,
            editor: None,
            onboard: None,
            menu_open: false,
            profile_page: None,
            likes: vec![],
            later: vec![],
            pw_old: String::new(),
            pw_new: String::new(),
            pw_open: false,
            chat_open: false,
            chat: vec![],
            chat_input: String::new(),
            chat_polled: -100.0,
            gecmis_bakildi: 0.0,
            gecmis_var: false,
            chat_seen: 0,
            chat_loading: false,
            describe_open: false,
            describe_text: String::new(),
            describe_sent: String::new(),
            describe_changed: 0.0,
            describe_req: 0,
            describe_busy: false,
            describe_results: vec![],
            describe_error: None,
            describe_mode: 0,
            describe_found: vec![],
            suggest_text: String::new(),
            resolving: None,
            social_id: String::new(),
            social: None,
            comment_input: String::new(),
            recs_for: 0,
            recs_loading: false,
            recs_error: None,
            recs: vec![],
            started: false,
            clear_history: false,
        }
    }
}

impl SocialUi {
    /// Birlikte izlerken karşı tarafın göreceği ad
    pub fn profile_name(&self) -> Option<String> {
        self.profile.as_ref().map(|p| p.name.clone()).filter(|n| !n.trim().is_empty())
    }

    pub fn profile_id(&self) -> i64 {
        self.profile.as_ref().map(|p| p.id).unwrap_or(0)
    }

    /// Arka plan cevaplarını işler. Her karede çağrılır.
    pub fn poll(&mut self, ctx: &egui::Context) -> Vec<Event> {
        let mut ev = vec![];
        if self.clear_history {
            self.clear_history = false;
            ev.push(Event::History(vec![]));
        }
        if !self.started {
            self.started = true;
            let s = backend::session();
            if !s.token.is_empty() {
                self.load_me(ctx);
            }
        }
        while let Ok(m) = self.rx.try_recv() {
            match m {
                Msg::Access(r) => {
                    self.busy = false;
                    match r {
                        Ok(()) => {
                            let pw = self.access_input.trim().to_string();
                            backend::update_session(|s| {
                                s.access_ok = true;
                                s.access_password = pw;
                            });
                            self.error = None;
                        }
                        Err(e) => self.error = Some(e),
                    }
                }
                Msg::Auth(r) => {
                    self.busy = false;
                    match r {
                        Ok(()) => {
                            self.error = None;
                            self.pass_input.clear();
                            self.pass2_input.clear();
                            self.load_me(ctx);
                        }
                        Err(e) => self.error = Some(e),
                    }
                }
                Msg::Me(r) => {
                    self.me_loading = false;
                    match r {
                        Ok(me) => {
                            let want = backend::session().profile_id;
                            // Tek profil varsa seçim ekranını atla
                            let auto = me.profiles.iter().find(|p| p.id == want).cloned().or_else(|| {
                                (me.profiles.len() == 1).then(|| me.profiles[0].clone())
                            });
                            self.me = Some(me);
                            if let Some(p) = auto.filter(|_| self.profile.is_none()) {
                                self.select(p, ctx);
                            } else if let Some(cur) = self.profile.as_ref().map(|p| p.id) {
                                // seçili profilin güncel hâli
                                if let Some(p) = self.me.as_ref().and_then(|m| m.profiles.iter().find(|p| p.id == cur)) {
                                    self.profile = Some(p.clone());
                                }
                            }
                        }
                        Err(e) => self.error = Some(e),
                    }
                }
                Msg::ProfileSaved(r, close) => {
                    self.busy = false;
                    match r {
                        Ok(p) => {
                            if let Some(me) = self.me.as_mut() {
                                match me.profiles.iter_mut().find(|x| x.id == p.id) {
                                    Some(x) => *x = p.clone(),
                                    None => me.profiles.push(p.clone()),
                                }
                            }
                            if self.profile_id() == p.id {
                                self.profile = Some(p.clone());
                            }
                            if close {
                                self.editor = None;
                            } else if let Some(ed) = self.editor.as_mut() {
                                ed.id = p.id;
                                ed.avatar_path.clear();
                            }
                            self.error = None;
                        }
                        Err(e) => self.error = Some(e),
                    }
                }
                Msg::ProfileDeleted(r) => {
                    self.busy = false;
                    match r {
                        Ok(id) => {
                            if let Some(me) = self.me.as_mut() {
                                me.profiles.retain(|p| p.id != id);
                            }
                            if self.profile_id() == id {
                                self.profile = None;
                            }
                            self.editor = None;
                        }
                        Err(e) => self.error = Some(e),
                    }
                }
                Msg::History(pid, r) => {
                    if pid == self.profile_id() {
                        match r {
                            Ok(list) => {
                                self.gecmis_var = true;
                                ev.push(Event::Gecmis(list));
                            }
                            // arka plandaki tazeleme tutmadıysa ekrandaki liste durur
                            Err(_) if self.gecmis_var => {}
                            Err(e) => ev.push(Event::Toast(format!("Geçmiş yüklenemedi: {e}"), true)),
                        }
                    }
                }
                Msg::Catalog(kind, q, r) => {
                    if let Some(ob) = self.onboard.as_mut() {
                        if ob.searched == q {
                            ob.loading = false;
                            if let Err(e) = &r {
                                self.error = Some(format!("Liste yüklenemedi: {e}"));
                            } else {
                                self.error = None;
                            }
                            ob.results.insert(kind, r.unwrap_or_default());
                        }
                    }
                }
                Msg::Favorites(r) => {
                    self.busy = false;
                    match r {
                        Ok(p) => {
                            self.onboard = None;
                            self.profile = Some(p.clone());
                            if let Some(me) = self.me.as_mut() {
                                if let Some(x) = me.profiles.iter_mut().find(|x| x.id == p.id) {
                                    *x = p;
                                }
                            }
                            self.recs_for = 0; // yeniden öneri al
                            self.recs.clear();
                        }
                        Err(e) => self.error = Some(e),
                    }
                }
                Msg::Marks(pid, r) => {
                    if pid == self.profile_id() {
                        if let Ok((l, w)) = r {
                            self.likes = l;
                            self.later = w;
                        }
                    }
                }
                Msg::Social(id, r) => {
                    if id == self.social_id {
                        self.social = r.ok();
                    }
                }
                Msg::Comments(id, r) => {
                    self.busy = false;
                    match r {
                        Ok(c) => {
                            if id == self.social_id {
                                if let Some(s) = self.social.as_mut() {
                                    s.comments = c;
                                }
                                self.comment_input.clear();
                            }
                        }
                        Err(e) => ev.push(Event::Toast(e, true)),
                    }
                }
                Msg::Chat(r) => {
                    self.chat_loading = false;
                    if let Ok(list) = r {
                        for m in list {
                            if !self.chat.iter().any(|x| x.id == m.id) {
                                self.chat.push(m);
                            }
                        }
                        if self.chat.len() > 300 {
                            let cut = self.chat.len() - 300;
                            self.chat.drain(..cut);
                        }
                        if self.chat_open {
                            self.chat_seen = self.chat.last().map(|m| m.id).unwrap_or(0);
                        }
                    }
                }
                Msg::ChatSent(r) => {
                    if let Err(e) = r {
                        ev.push(Event::Toast(e, true));
                    }
                    self.chat_polled = -100.0;
                }
                Msg::Describe(req, r) => {
                    if req == self.describe_req {
                        self.describe_busy = false;
                        match r {
                            Ok(list) => {
                                self.describe_found = vec![None; list.len()];
                                // Afişler için her sonucu katalogda eşle
                                let jobs: Vec<(usize, AiTitle)> = list.iter().cloned().enumerate().collect();
                                let jobs = std::sync::Arc::new(std::sync::Mutex::new(jobs));
                                for _ in 0..4 {
                                    let jobs = jobs.clone();
                                    let tx = self.tx.clone();
                                    let ctx = ctx.clone();
                                    std::thread::spawn(move || loop {
                                        let job = jobs.lock().ok().and_then(|mut j| j.pop());
                                        let Some((i, t)) = job else { break };
                                        let _ = tx.send(Msg::DescribeItem(req, i, resolve(&t)));
                                        ctx.request_repaint();
                                    });
                                }
                                self.describe_results = list;
                                self.describe_error = None;
                            }
                            Err(e) => self.describe_error = Some(e),
                        }
                    }
                }
                Msg::DescribeItem(req, i, p) => {
                    if req == self.describe_req {
                        if let Some(slot) = self.describe_found.get_mut(i) {
                            *slot = Some(p);
                        }
                    }
                }
                Msg::Resolved(p, name) => {
                    self.resolving = None;
                    match p {
                        Some(p) => {
                            self.describe_open = false;
                            self.profile_page = None;
                            ev.push(Event::Open(p));
                        }
                        None => ev.push(Event::Toast(format!("“{name}” katalogda bulunamadı"), true)),
                    }
                }
                Msg::Recs(pid, r) => {
                    if pid == self.profile_id() {
                        self.recs_loading = false;
                        match r {
                            Ok(rows) => {
                                self.recs_error = None;
                                self.recs = rows.iter().map(|r| (r.title.clone(), vec![None; r.items.len()])).collect();
                                // Her öneriyi katalogda eşle (6 iş parçacığı)
                                let jobs: Vec<(usize, usize, AiTitle)> = rows
                                    .into_iter()
                                    .enumerate()
                                    .flat_map(|(ri, r)| r.items.into_iter().enumerate().map(move |(ii, t)| (ri, ii, t)))
                                    .collect();
                                let jobs = std::sync::Arc::new(std::sync::Mutex::new(jobs));
                                for _ in 0..6 {
                                    let jobs = jobs.clone();
                                    let tx = self.tx.clone();
                                    let ctx = ctx.clone();
                                    std::thread::spawn(move || loop {
                                        let job = jobs.lock().ok().and_then(|mut j| j.pop());
                                        let Some((ri, ii, t)) = job else { break };
                                        let _ = tx.send(Msg::RecItem(ri, ii, resolve(&t)));
                                        ctx.request_repaint();
                                    });
                                }
                            }
                            Err(e) => self.recs_error = Some(e),
                        }
                    }
                }
                Msg::RecItem(ri, ii, p) => {
                    if let Some(slot) = self.recs.get_mut(ri).and_then(|r| r.1.get_mut(ii)) {
                        *slot = p;
                    }
                }
                Msg::Password(r) => {
                    self.busy = false;
                    match r {
                        Ok(()) => {
                            self.pw_open = false;
                            self.pw_old.clear();
                            self.pw_new.clear();
                            ev.push(Event::Toast("Şifren değiştirildi".into(), false));
                        }
                        Err(e) => self.error = Some(e),
                    }
                }
            }
        }
        // Geçmiş: dakikada bir tazelenir; başka cihazda ilerlenen film burada eski yerinden açılmasın
        if self.profile.is_some() {
            let now = ctx.input(|i| i.time);
            if now - self.gecmis_bakildi > 60.0 {
                self.gecmis_bakildi = now;
                let pid = self.profile_id();
                spawn(&self.tx, ctx, move || Msg::History(pid, backend::history(pid)));
            }
        }
        // Sohbet: açıkken 3 sn'de bir, kapalıyken 20 sn'de bir yeni mesaj bak
        if self.profile.is_some() && !self.chat_loading {
            let now = ctx.input(|i| i.time);
            let every = if self.chat_open { 3.0 } else { 20.0 };
            if now - self.chat_polled > every {
                self.chat_polled = now;
                self.chat_loading = true;
                let after = self.chat.last().map(|m| m.id).unwrap_or(0);
                spawn(&self.tx, ctx, move || Msg::Chat(backend::chat(after)));
            }
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(every));
        }
        // İsimsiz Anlatım: yazmayı bırakınca 1.2 sn sonra sor
        if self.describe_open && self.describe_mode == 0 {
            let now = ctx.input(|i| i.time);
            let text = self.describe_text.trim().to_string();
            if text.chars().count() >= 12 && text != self.describe_sent {
                if now - self.describe_changed > 1.2 {
                    self.describe_sent = text.clone();
                    self.describe_req += 1;
                    self.describe_busy = true;
                    let req = self.describe_req;
                    spawn(&self.tx, ctx, move || Msg::Describe(req, backend::describe(&text)));
                } else {
                    ctx.request_repaint_after(std::time::Duration::from_millis(300));
                }
            }
        }
        ev
    }

    fn load_me(&mut self, ctx: &egui::Context) {
        self.me_loading = true;
        spawn(&self.tx, ctx, || Msg::Me(backend::me()));
    }

    fn select(&mut self, p: Profile, ctx: &egui::Context) {
        backend::update_session(|s| s.profile_id = p.id);
        let pid = p.id;
        self.profile = Some(p);
        self.recs.clear();
        self.recs_for = 0;
        self.social_id.clear();
        self.chat_polled = -100.0;
        // Geçmiş her profile özeldir: yalnız sunucudaki o profilin geçmişi gösterilir.
        // (Eskiden bilgisayardaki geçmiş yeni girilen hesaba taşınıyordu; bu, bir hesapta
        // izlenenin başka hesapta görünmesine yol açıyordu.)
        self.clear_history = true;
        self.gecmis_var = false;
        self.gecmis_bakildi = ctx.input(|i| i.time);
        spawn(&self.tx, ctx, move || Msg::History(pid, backend::history(pid)));
        self.load_marks(ctx);
    }

    fn load_marks(&mut self, ctx: &egui::Context) {
        let pid = self.profile_id();
        if pid == 0 {
            return;
        }
        spawn(&self.tx, ctx, move || {
            Msg::Marks(pid, backend::marks(pid, "like").and_then(|l| Ok((l, backend::marks(pid, "later")?))))
        });
    }

    /// İzleme ilerlemesini sunucuya yazar (arka planda).
    pub fn push_history(&self, e: &Entry) {
        let pid = self.profile_id();
        if pid == 0 {
            return;
        }
        let e = e.clone();
        std::thread::spawn(move || {
            let _ = backend::push_history(pid, &e);
        });
    }

    pub fn forget_history(&self, key: &str) {
        let pid = self.profile_id();
        if pid == 0 {
            return;
        }
        let key = key.to_string();
        std::thread::spawn(move || {
            let _ = backend::forget_history(pid, &key);
        });
    }

    // ================================================================ giriş

    /// Uygulama hazır değilse (şifre, giriş, profil seçimi, ilk kurulum)
    /// tam ekran ilgili sayfayı çizer ve `false` döner.
    pub fn gate(&mut self, ui: &mut Ui, tx: &mut dyn Textures) -> bool {
        let s = backend::session();
        if self.profile.is_some() && !s.token.is_empty() && self.onboard.is_none() {
            if self.profile.as_ref().is_some_and(|p| !p.onboarded) {
                let fav = self.profile.as_ref().map(|p| p.favorites.clone()).unwrap_or_default();
                self.onboard = Some(Onboard::new(&fav));
            } else {
                return true;
            }
        }
        let ctx = ui.ctx().clone();
        egui::CentralPanel::default().frame(egui::Frame::new().fill(t::BG)).show(ui, |ui| {
            // Pencere çubuğu yokken de taşınabilsin
            let top = Rect::from_min_size(ui.max_rect().min, Vec2::new(ui.max_rect().width(), 40.0));
            let drag = ui.interact(top, egui::Id::unique("gate-drag"), Sense::click_and_drag());
            if drag.drag_started() {
                ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
            }
            ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                ui.add_space(12.0);
                if close_button(ui).clicked() {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            });
            if !s.access_ok {
                self.access_page(ui);
            } else if s.token.is_empty() {
                self.auth_page(ui);
            } else if self.me.is_none() {
                self.center(ui, 360.0, |me, ui| {
                    if let Some(e) = me.error.clone() {
                        ui.label(RichText::new(e).color(t::DANGER));
                        ui.add_space(10.0);
                        if t::pill(ui, "Tekrar dene", true).clicked() {
                            me.error = None;
                            me.load_me(ui.ctx());
                        }
                    } else {
                        ui.spinner();
                        ui.label(RichText::new("Hesabın yükleniyor").color(t::TEXT_DIM));
                    }
                });
            } else if self.onboard.is_some() {
                self.onboarding(ui, tx);
            } else {
                self.picker(ui, tx);
            }
        });
        self.editor_modal(&ctx, tx);
        false
    }

    fn center(&mut self, ui: &mut Ui, w: f32, add: impl FnOnce(&mut Self, &mut Ui)) {
        let avail = ui.available_size();
        ui.add_space((avail.y * 0.22).max(30.0));
        ui.horizontal(|ui| {
            ui.add_space(((avail.x - w) / 2.0).max(0.0));
            ui.vertical(|ui| {
                ui.set_width(w);
                ui.spacing_mut().item_spacing.y = 8.0;
                add(self, ui);
            });
        });
    }

    fn brand(ui: &mut Ui, sub: &str) {
        ui.label(RichText::new("Watch Naphian").font(t::fd(34.0)).color(t::TEXT));
        ui.label(RichText::new(sub).font(t::f(14.5)).color(t::TEXT_DIM));
        ui.add_space(18.0);
    }

    fn field(ui: &mut Ui, label: &str, value: &mut String, password: bool) -> egui::Response {
        ui.label(RichText::new(label).font(t::fm(12.5)).color(t::TEXT_DIM));
        ui.add(
            egui::TextEdit::singleline(value)
                .password(password)
                .font(t::f(15.0))
                .margin(Vec2::new(14.0, 10.0))
                .desired_width(f32::INFINITY),
        )
    }

    fn access_page(&mut self, ui: &mut Ui) {
        self.center(ui, 380.0, |me, ui| {
            Self::brand(ui, "Devam etmek için giriş şifresini yaz");
            let r = Self::field(ui, "Giriş şifresi", &mut me.access_input, true);
            let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if let Some(e) = &me.error {
                ui.label(RichText::new(e).color(t::DANGER));
            }
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if (t::pill(ui, "Devam", true).clicked() || enter) && !me.busy && !me.access_input.trim().is_empty() {
                    me.busy = true;
                    me.error = None;
                    let pw = me.access_input.trim().to_string();
                    spawn(&me.tx, ui.ctx(), move || Msg::Access(backend::check_access(&pw)));
                }
                if me.busy {
                    ui.spinner();
                }
            });
        });
    }

    fn auth_page(&mut self, ui: &mut Ui) {
        self.center(ui, 380.0, |me, ui| {
            let reg = me.mode == AuthMode::Register;
            Self::brand(ui, if reg { "Kendine bir hesap oluştur" } else { "Hesabına giriş yap" });
            ui.horizontal(|ui| {
                if t::chip(ui, "Giriş yap", None, !reg).clicked() {
                    me.mode = AuthMode::Login;
                    me.error = None;
                }
                if t::chip(ui, "Hesap oluştur", None, reg).clicked() {
                    me.mode = AuthMode::Register;
                    me.error = None;
                }
            });
            ui.add_space(6.0);
            Self::field(ui, "Kullanıcı adı", &mut me.user_input, false);
            let r = Self::field(ui, "Şifre", &mut me.pass_input, true);
            let mut enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if reg {
                let r2 = Self::field(ui, "Şifre (tekrar)", &mut me.pass2_input, true);
                enter = r2.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                ui.label(RichText::new("En az 3 karakterlik kullanıcı adı, en az 6 karakterlik şifre").font(t::f(12.0)).color(t::TEXT_FAINT));
            }
            if let Some(e) = &me.error {
                ui.label(RichText::new(e).color(t::DANGER));
            }
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                let label = if reg { "Hesap oluştur" } else { "Giriş yap" };
                if (t::pill(ui, label, true).clicked() || enter) && !me.busy {
                    let u = me.user_input.trim().to_string();
                    let p = me.pass_input.clone();
                    if u.chars().count() < 3 || p.chars().count() < 6 {
                        me.error = Some("Kullanıcı adı en az 3, şifre en az 6 karakter olmalı".into());
                    } else if reg && p != me.pass2_input {
                        me.error = Some("Şifreler aynı değil".into());
                    } else {
                        me.busy = true;
                        me.error = None;
                        let access = if me.access_input.trim().is_empty() { backend::session().access_password } else { me.access_input.trim().to_string() };
                        spawn(&me.tx, ui.ctx(), move || {
                            Msg::Auth(if reg { backend::register(&access, &u, &p) } else { backend::login(&u, &p) })
                        });
                    }
                }
                if me.busy {
                    ui.spinner();
                }
            });
            if reg && me.access_input.trim().is_empty() && backend::session().access_password.is_empty() {
                ui.add_space(4.0);
                if ui.link(RichText::new("Giriş şifresini tekrar gir").font(t::f(12.5))).clicked() {
                    backend::update_session(|s| s.access_ok = false);
                }
            }
        });
    }

    // ============================================================ avatarlar

    /// Yuvarlak profil resmi (yoksa renkli zemin + baş harf)
    pub fn avatar(ui: &mut Ui, p_name: &str, avatar: Option<&str>, color: u8, size: f32, sense: Sense, tx: &mut dyn Textures) -> egui::Response {
        let (rect, r) = ui.allocate_exact_size(Vec2::splat(size), sense);
        Self::paint_avatar(ui, rect, p_name, avatar, color, tx);
        if r.hovered() && sense.senses_click() {
            ui.painter().circle_stroke(rect.center(), size / 2.0, Stroke::new(2.0, t::TEXT));
        }
        r.on_hover_cursor(if sense.senses_click() { egui::CursorIcon::PointingHand } else { egui::CursorIcon::Default })
    }

    fn paint_avatar(ui: &Ui, rect: Rect, name: &str, avatar: Option<&str>, color: u8, tx: &mut dyn Textures) {
        let size = rect.width();
        let tex = avatar.and_then(|a| tx.tex(&backend::abs_url(a), ui.ctx()));
        if let Some(tex) = tex {
            t::paint_cover(ui, rect, tex.id(), tex.resolution_vec2(), (size / 2.0).min(255.0) as u8, Color32::WHITE);
        } else {
            ui.painter().circle_filled(rect.center(), size / 2.0, profile_color(color));
            let initial = name.chars().next().map(|c| c.to_uppercase().to_string()).unwrap_or_default();
            let g = ui.painter().layout_no_wrap(initial, t::fd(size * 0.45), Color32::WHITE);
            ui.painter().galley(rect.center() - g.size() / 2.0, g, Color32::WHITE);
        }
    }

    // ======================================================== profil seçimi

    fn picker(&mut self, ui: &mut Ui, tx: &mut dyn Textures) {
        let Some(me) = self.me.clone() else { return };
        let ctx = ui.ctx().clone();
        let avail = ui.available_size();
        ui.add_space((avail.y * 0.2).max(30.0));
        ui.vertical_centered(|ui| {
            ui.label(RichText::new(if self.managing { "Profilleri yönet" } else { "Kim izliyor?" }).font(t::fd(34.0)));
            ui.add_space(28.0);
        });
        let n = me.profiles.len() + usize::from(me.profiles.len() < me.max_profiles.max(1));
        let cell = 150.0;
        let total = n as f32 * cell;
        ui.horizontal(|ui| {
            ui.add_space(((avail.x - total) / 2.0).max(0.0));
            for p in &me.profiles {
                ui.allocate_ui_with_layout(Vec2::new(cell, 170.0), Layout::top_down(Align::Center), |ui| {
                    let r = Self::avatar(ui, &p.name, p.avatar.as_deref(), p.color, 112.0, Sense::click(), tx);
                    if self.managing {
                        let c = r.rect.center();
                        ui.painter().circle_filled(c, 56.0, Color32::from_rgba_unmultiplied(0, 0, 0, 120));
                        let g = ui.painter().layout_no_wrap("Düzenle".into(), t::fs(14.0), Color32::WHITE);
                        ui.painter().galley(c - g.size() / 2.0, g, Color32::WHITE);
                    }
                    ui.add_space(8.0);
                    ui.label(RichText::new(&p.name).font(t::fm(15.0)).color(t::TEXT_DIM));
                    if p.is_kid {
                        ui.label(RichText::new("Çocuk").font(t::f(11.5)).color(t::TEXT_FAINT));
                    }
                    if r.clicked() {
                        if self.managing {
                            self.editor = Some(Editor {
                                id: p.id,
                                name: p.name.clone(),
                                color: p.color,
                                is_kid: p.is_kid,
                                avatar_path: String::new(),
                            });
                        } else {
                            self.select(p.clone(), &ctx);
                        }
                    }
                });
            }
            if me.profiles.len() < me.max_profiles.max(1) {
                ui.allocate_ui_with_layout(Vec2::new(cell, 170.0), Layout::top_down(Align::Center), |ui| {
                    let (rect, r) = ui.allocate_exact_size(Vec2::splat(112.0), Sense::click());
                    let hov = r.hovered();
                    ui.painter().circle(rect.center(), 55.0, if hov { t::SURFACE_3 } else { t::SURFACE_2 }, Stroke::new(1.0, t::BORDER));
                    let g = ui.painter().layout_no_wrap("+".into(), t::f(44.0), t::TEXT_DIM);
                    ui.painter().galley(rect.center() - g.size() / 2.0, g, t::TEXT_DIM);
                    ui.add_space(8.0);
                    ui.label(RichText::new("Profil ekle").font(t::fm(15.0)).color(t::TEXT_DIM));
                    if r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                        self.editor = Some(Editor {
                            color: (me.profiles.len() as u8) % 8,
                            ..Default::default()
                        });
                    }
                });
            }
        });
        ui.add_space(30.0);
        ui.vertical_centered(|ui| {
            if let Some(e) = &self.error {
                ui.label(RichText::new(e).color(t::DANGER));
            }
            if t::pill(ui, if self.managing { "Bitti" } else { "Profilleri yönet" }, self.managing).clicked() {
                self.managing = !self.managing;
            }
            ui.add_space(14.0);
            ui.label(RichText::new(format!("Hesap: {}", me.username)).font(t::f(12.5)).color(t::TEXT_FAINT));
            if ui.link(RichText::new("Çıkış yap").font(t::f(12.5))).clicked() {
                self.logout();
            }
        });
    }

    fn logout(&mut self) {
        std::thread::spawn(backend::logout);
        backend::update_session(|s| {
            s.token.clear();
            s.profile_id = 0;
        });
        let keep_user = self.user_input.clone();
        *self = Self::default();
        self.user_input = keep_user;
        self.mode = AuthMode::Login;
        self.started = true;
        self.clear_history = true;
    }

    fn editor_modal(&mut self, ctx: &egui::Context, tx: &mut dyn Textures) {
        let Some(mut ed) = self.editor.take() else { return };
        let mut keep = true;
        let existing = self.me.as_ref().and_then(|m| m.profiles.iter().find(|p| p.id == ed.id)).cloned();
        let can_delete = ed.id != 0 && self.me.as_ref().is_some_and(|m| m.profiles.len() > 1);
        let resp = egui::Modal::new(egui::Id::unique("profile-editor"))
            .backdrop_color(Color32::from_rgba_unmultiplied(0, 0, 0, 190))
            .frame(egui::Frame::new().fill(t::SURFACE).stroke(Stroke::new(1.0, t::BORDER)).corner_radius(18.0).inner_margin(egui::Margin::same(28)))
            .show(ctx, |ui| {
                ui.set_width(420.0);
                ui.label(RichText::new(if ed.id == 0 { "Yeni profil" } else { "Profili düzenle" }).font(t::fd(24.0)));
                ui.add_space(14.0);
                ui.horizontal(|ui| {
                    let av = existing.as_ref().and_then(|p| p.avatar.clone());
                    Self::avatar(ui, if ed.name.is_empty() { "?" } else { &ed.name }, av.as_deref(), ed.color, 84.0, Sense::hover(), tx);
                    ui.add_space(14.0);
                    ui.vertical(|ui| {
                        ui.label(RichText::new("Renk").font(t::fm(12.5)).color(t::TEXT_DIM));
                        ui.horizontal(|ui| {
                            for i in 0..8u8 {
                                let (rect, r) = ui.allocate_exact_size(Vec2::splat(24.0), Sense::click());
                                ui.painter().circle_filled(rect.center(), 11.0, profile_color(i));
                                if ed.color == i {
                                    ui.painter().circle_stroke(rect.center(), 12.0, Stroke::new(2.0, Color32::WHITE));
                                }
                                if r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                                    ed.color = i;
                                }
                            }
                        });
                        ui.add_space(6.0);
                        if ed.id != 0 {
                            if t::pill_small(ui, "Profil resmi seç", false).clicked() {
                                if let Some(path) = pick_image() {
                                    ed.avatar_path = path.to_string_lossy().to_string();
                                }
                            }
                            #[cfg(not(windows))]
                            ui.add(egui::TextEdit::singleline(&mut ed.avatar_path).hint_text("Resim dosyasının yolu"));
                            if !ed.avatar_path.is_empty() && !self.busy {
                                self.busy = true;
                                let id = ed.id;
                                let path = std::path::PathBuf::from(&ed.avatar_path);
                                if path.exists() {
                                    spawn(&self.tx, ui.ctx(), move || Msg::ProfileSaved(backend::upload_avatar(id, &path), false));
                                } else {
                                    self.busy = false;
                                }
                            }
                        } else {
                            ui.label(RichText::new("Profil resmini oluşturduktan sonra ekleyebilirsin").font(t::f(12.0)).color(t::TEXT_FAINT));
                        }
                    });
                });
                ui.add_space(12.0);
                Self::field(ui, "Profil adı", &mut ed.name, false);
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    t::toggle(ui, &mut ed.is_kid);
                    ui.label(RichText::new("Çocuk profili").color(t::TEXT_DIM));
                });
                if let Some(e) = &self.error {
                    ui.label(RichText::new(e).color(t::DANGER));
                }
                ui.add_space(16.0);
                ui.horizontal(|ui| {
                    if t::pill(ui, "Kaydet", true).clicked() && !self.busy && !ed.name.trim().is_empty() {
                        self.busy = true;
                        self.error = None;
                        let (id, name, color, kid) = (ed.id, ed.name.trim().to_string(), ed.color, ed.is_kid);
                        spawn(&self.tx, ui.ctx(), move || {
                            Msg::ProfileSaved(
                                if id == 0 { backend::create_profile(&name, color, kid) } else { backend::update_profile(id, &name, color, kid) },
                                true,
                            )
                        });
                    }
                    if t::pill(ui, "Vazgeç", false).clicked() {
                        keep = false;
                    }
                    if self.busy {
                        ui.spinner();
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if can_delete && ui.add(egui::Button::new(RichText::new("Profili sil").color(t::DANGER)).frame(false)).clicked() && !self.busy {
                            self.busy = true;
                            let id = ed.id;
                            spawn(&self.tx, ui.ctx(), move || Msg::ProfileDeleted(backend::delete_profile(id).map(|_| id)));
                        }
                    });
                });
            });
        if resp.should_close() {
            keep = false;
        }
        if keep && self.editor.is_none() {
            self.editor = Some(ed);
        } else if !keep {
            self.error = None;
        }
    }

    // =========================================================== ilk kurulum

    fn onboarding(&mut self, ui: &mut Ui, tx: &mut dyn Textures) {
        let ctx = ui.ctx().clone();
        let Some(mut ob) = self.onboard.take() else { return };
        let (kind, title, key) = STEPS[ob.step];
        // Arama ya da popüler liste
        let q = ob.query.trim().to_string();
        let want = format!("{}|{}", key, q);
        if ob.searched != want && !ob.loading {
            ob.searched = want.clone();
            ob.loading = true;
            ob.results.remove(&kind);
            spawn(&self.tx, &ctx, move || Msg::Catalog(kind, want, catalog::catalog(kind, &q)));
        }
        let picked_n = list_mut(&mut ob.picked, kind).len();
        let mut finish = false;
        let mut next = false;
        let mut skip = false;
        egui::Panel::bottom("onboard-bar").frame(egui::Frame::new().fill(t::SURFACE).inner_margin(egui::Margin::symmetric(36, 16))).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(format!("{} / 3 · {picked_n} / 5 seçildi", ob.step + 1)).color(t::TEXT_DIM));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let last = ob.step == 2;
                    let label = if last { "Bitir" } else { "Devam" };
                    if t::pill(ui, label, picked_n >= 5).clicked() && picked_n >= 1 {
                        next = true;
                    }
                    let skip_label = match kind {
                        Kind::Movie => "Film izlemiyorum, geç",
                        Kind::Series => "Dizi izlemiyorum, geç",
                        Kind::Anime => "Anime izlemiyorum, geç",
                    };
                    if t::pill(ui, skip_label, false).clicked() {
                        skip = true;
                    }
                    if ob.step > 0 && t::pill(ui, "Geri", false).clicked() {
                        ob.step -= 1;
                        ob.query.clear();
                    }
                    if self.busy {
                        ui.spinner();
                    }
                });
            });
        });
        if skip {
            list_mut(&mut ob.picked, kind).clear();
            if !ob.picked.skipped.iter().any(|s| s == key) {
                ob.picked.skipped.push(key.to_string());
            }
            next = true;
        } else if next {
            ob.picked.skipped.retain(|s| s != key);
        }
        if next {
            if ob.step == 2 {
                finish = true;
            } else {
                ob.step += 1;
                ob.query.clear();
            }
        }
        egui::CentralPanel::default().frame(egui::Frame::new().fill(t::BG).inner_margin(egui::Margin::symmetric(36, 20))).show(ui, |ui| {
            ui.label(RichText::new(title).font(t::fd(30.0)));
            ui.label(RichText::new("Seçtiklerine göre ana sayfanda sana özel öneriler hazırlanacak").color(t::TEXT_DIM));
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut ob.query)
                        .hint_text(RichText::new("Ara…").color(t::TEXT_FAINT))
                        .font(t::f(14.0))
                        .margin(Vec2::new(14.0, 8.0))
                        .desired_width(320.0),
                );
                if ob.loading {
                    ui.spinner();
                }
                // seçilenler
                let picked = list_mut(&mut ob.picked, kind).clone();
                for it in picked {
                    if t::chip(ui, &format!("{}  ×", crate_clip(&it.name, 22)), None, true).clicked() {
                        list_mut(&mut ob.picked, kind).retain(|x| x.id != it.id);
                    }
                }
            });
            ui.add_space(14.0);
            let items = ob.results.get(&kind).cloned().unwrap_or_default();
            egui::ScrollArea::vertical().auto_shrink(false).id_salt(("onboard", ob.step)).show(ui, |ui| {
                let w = 150.0;
                let cols = ((ui.available_width() + 14.0) / (w + 14.0)).floor().max(1.0) as usize;
                for chunk in items.chunks(cols) {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 14.0;
                        for p in chunk {
                            let sel = list_mut(&mut ob.picked, kind).iter().any(|x| x.id == p.id);
                            let (rect, r) = ui.allocate_exact_size(Vec2::new(w, w * 1.5 + 26.0), Sense::click());
                            let prect = Rect::from_min_size(rect.min, Vec2::new(w, w * 1.5));
                            ui.painter().rect_filled(prect, CornerRadius::same(10), t::SURFACE_2);
                            if let Some(tex) = p.poster.as_deref().and_then(|u| tx.tex(u, &ctx)) {
                                t::paint_cover(ui, prect, tex.id(), tex.resolution_vec2(), 10, if sel { Color32::from_gray(120) } else { Color32::WHITE });
                            } else {
                                let g = ui.painter().layout(crate_clip(&p.name, 40), t::fs(13.0), t::TEXT_FAINT, w - 20.0);
                                ui.painter().galley(prect.center() - g.size() / 2.0, g, t::TEXT_FAINT);
                            }
                            if sel {
                                ui.painter().rect_stroke(prect, CornerRadius::same(10), Stroke::new(3.0, Color32::WHITE), egui::StrokeKind::Inside);
                                let c = prect.center();
                                ui.painter().circle_filled(c, 22.0, Color32::WHITE);
                                paint_check(ui, c, Color32::BLACK);
                            } else if r.hovered() {
                                ui.painter().rect_stroke(prect, CornerRadius::same(10), Stroke::new(1.5, t::TEXT_DIM), egui::StrokeKind::Inside);
                            }
                            let name = ui.painter().layout_no_wrap(crate_clip(&p.name, 22), t::fm(12.5), t::TEXT_DIM);
                            ui.painter().galley(Pos2::new(prect.left(), prect.bottom() + 6.0), name, t::TEXT_DIM);
                            if r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                                let list = list_mut(&mut ob.picked, kind);
                                if sel {
                                    list.retain(|x| x.id != p.id);
                                } else if list.len() < 5 {
                                    list.push(FavItem { id: p.id.clone(), name: p.name.clone(), year: p.year.clone(), poster: p.poster.clone() });
                                }
                            }
                        }
                    });
                    ui.add_space(10.0);
                }
                if items.is_empty() && !ob.loading {
                    ui.label(RichText::new(self.error.clone().unwrap_or_else(|| "Sonuç yok".into())).color(t::TEXT_FAINT));
                }
            });
        });
        if finish && !self.busy {
            self.busy = true;
            let pid = self.profile_id();
            let fav = ob.picked.clone();
            spawn(&self.tx, &ctx, move || Msg::Favorites(backend::set_favorites(pid, &fav)));
        }
        if self.onboard.is_none() {
            self.onboard = Some(ob);
        }
    }

    // ============================================================ üst çubuk

    /// Üst çubuğun sağına (sağdan sola düzende) avatar, sohbet ve
    /// İsimsiz Anlatım düğmelerini ekler.
    pub fn nav_buttons(&mut self, ui: &mut Ui, tx: &mut dyn Textures, compact: bool) {
        let Some(p) = self.profile.clone() else { return };
        let r = Self::avatar(ui, &p.name, p.avatar.as_deref(), p.color, 32.0, Sense::click(), tx).on_hover_text(&p.name);
        if r.clicked() {
            self.menu_open = !self.menu_open;
        }
        ui.data_mut(|d| d.insert_temp(egui::Id::unique("avatar-rect"), r.rect));
        let unread = self.chat.iter().filter(|m| m.id > self.chat_seen && m.author.id != p.id).count();
        let label = if unread > 0 && !self.chat_open { format!("Sohbet · {unread}") } else { "Sohbet".to_string() };
        if t::pill_small(ui, &label, self.chat_open).clicked() {
            self.chat_open = !self.chat_open;
            if self.chat_open {
                self.chat_seen = self.chat.last().map(|m| m.id).unwrap_or(0);
                self.chat_polled = -100.0;
            }
        }
        let (sug, desc) = if compact { ("Öneri", "Anlatım") } else { ("Öneri yap", "İsimsiz Anlatım") };
        if t::pill_small(ui, sug, self.describe_open && self.describe_mode == 1)
            .on_hover_text("Ne izlemek istediğini yaz, sana uygun yapımları önersin")
            .clicked()
        {
            self.open_ai(1);
        }
        if t::pill_small(ui, desc, self.describe_open && self.describe_mode == 0)
            .on_hover_text("Adını hatırlamadığın yapımı anlat, bulsun")
            .clicked()
        {
            self.open_ai(0);
        }
    }

    /// Sohbet paneli (CentralPanel'den önce çağrılmalı)
    pub fn chat_panel(&mut self, ui: &mut Ui, tx: &mut dyn Textures) {
        if !self.chat_open || self.profile.is_none() {
            return;
        }
        let me_id = self.profile_id();
        egui::Panel::right("chat-panel")
            .resizable(false)
            .exact_size(340.0)
            .frame(egui::Frame::new().fill(t::SURFACE).stroke(Stroke::new(1.0, t::BORDER)).inner_margin(egui::Margin::same(16)))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Sohbet").font(t::fd(20.0)));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if close_button(ui).clicked() {
                            self.chat_open = false;
                        }
                    });
                });
                ui.label(RichText::new("Watch Naphian'daki herkes burada").font(t::f(12.0)).color(t::TEXT_FAINT));
                ui.add_space(8.0);
                let input_h = 52.0;
                let list_h = (ui.available_height() - input_h).max(100.0);
                egui::ScrollArea::vertical()
                    .max_height(list_h)
                    .auto_shrink(false)
                    .stick_to_bottom(true)
                    .show(ui, |ui| {
                        if self.chat.is_empty() {
                            ui.label(RichText::new("Henüz mesaj yok. İlk mesajı sen yaz!").color(t::TEXT_FAINT));
                        }
                        let msgs = self.chat.clone();
                        for m in &msgs {
                            ui.horizontal_top(|ui| {
                                Self::avatar(ui, &m.author.name, m.author.avatar.as_deref(), m.author.color, 28.0, Sense::hover(), tx);
                                ui.vertical(|ui| {
                                    ui.horizontal(|ui| {
                                        let mine = m.author.id == me_id;
                                        ui.label(RichText::new(&m.author.name).font(t::fs(12.5)).color(if mine { t::TEXT } else { t::TEXT_DIM }));
                                        ui.label(RichText::new(ago(m.created)).font(t::f(11.0)).color(t::TEXT_FAINT));
                                    });
                                    ui.add(egui::Label::new(RichText::new(&m.text).font(t::f(13.5))).wrap());
                                });
                            });
                            ui.add_space(6.0);
                        }
                    });
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    let r = ui.add(
                        egui::TextEdit::singleline(&mut self.chat_input)
                            .hint_text(RichText::new("Mesaj yaz…").color(t::TEXT_FAINT))
                            .margin(Vec2::new(12.0, 8.0))
                            .desired_width(ui.available_width() - 84.0),
                    );
                    let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    if (t::pill_small(ui, "Gönder", true).clicked() || enter) && !self.chat_input.trim().is_empty() {
                        let text = std::mem::take(&mut self.chat_input).trim().to_string();
                        spawn(&self.tx, ui.ctx(), move || Msg::ChatSent(backend::send_chat(me_id, &text)));
                        r.request_focus();
                    }
                });
            });
    }

    // ============================================================ katmanlar

    /// Profil menüsü, İzlediklerim sayfası, İsimsiz Anlatım penceresi
    pub fn overlays(&mut self, ctx: &egui::Context, tx: &mut dyn Textures) {
        if self.profile.is_none() {
            return;
        }
        self.menu(ctx, tx);
        self.profile_page_modal(ctx, tx);
        self.describe_modal(ctx, tx);
        self.password_modal(ctx);
        self.editor_modal(ctx, tx);
    }

    fn menu(&mut self, ctx: &egui::Context, tx: &mut dyn Textures) {
        if !self.menu_open {
            return;
        }
        let Some(p) = self.profile.clone() else { return };
        let anchor = ctx.data(|d| d.get_temp::<Rect>(egui::Id::unique("avatar-rect"))).unwrap_or(Rect::from_min_size(Pos2::new(ctx.content_rect().right() - 60.0, 50.0), Vec2::splat(30.0)));
        let others: Vec<Profile> = self.me.as_ref().map(|m| m.profiles.iter().filter(|x| x.id != p.id).cloned().collect()).unwrap_or_default();
        let username = self.me.as_ref().map(|m| m.username.clone()).unwrap_or_default();
        let area = egui::Area::new(egui::Id::unique("profile-menu"))
            .order(egui::Order::Foreground)
            .fixed_pos(Pos2::new(anchor.right() - 280.0, anchor.bottom() + 10.0))
            .show(ctx, |ui| {
                egui::Frame::new()
                    .fill(t::SURFACE)
                    .stroke(Stroke::new(1.0, t::BORDER))
                    .corner_radius(14.0)
                    .inner_margin(egui::Margin::same(14))
                    .show(ui, |ui| {
                        ui.set_width(252.0);
                        ui.horizontal(|ui| {
                            let r = Self::avatar(ui, &p.name, p.avatar.as_deref(), p.color, 46.0, Sense::click(), tx).on_hover_text("Profil resmini değiştir");
                            if r.clicked() {
                                self.editor = Some(Editor { id: p.id, name: p.name.clone(), color: p.color, is_kid: p.is_kid, avatar_path: String::new() });
                                self.menu_open = false;
                            }
                            ui.vertical(|ui| {
                                ui.label(RichText::new(&p.name).font(t::fs(15.0)));
                                ui.label(RichText::new(&username).font(t::f(12.0)).color(t::TEXT_FAINT));
                            });
                        });
                        ui.add_space(8.0);
                        let item = |ui: &mut Ui, text: &str| {
                            let (rect, r) = ui.allocate_exact_size(Vec2::new(252.0, 32.0), Sense::click());
                            if r.hovered() {
                                ui.painter().rect_filled(rect, CornerRadius::same(8), Color32::from_rgba_unmultiplied(255, 255, 255, 16));
                            }
                            let g = ui.painter().layout_no_wrap(text.to_string(), t::fm(13.5), t::TEXT);
                            ui.painter().galley(Pos2::new(rect.left() + 10.0, rect.center().y - g.size().y / 2.0), g, t::TEXT);
                            r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
                        };
                        ui.separator();
                        if item(ui, "İzlediklerim") {
                            self.open_page(ProfileTab::History, ctx);
                        }
                        if item(ui, "Beğendiklerim") {
                            self.open_page(ProfileTab::Likes, ctx);
                        }
                        if item(ui, "Sonra izle") {
                            self.open_page(ProfileTab::Later, ctx);
                        }
                        if item(ui, "Sevdiğim yapımlar") {
                            self.open_page(ProfileTab::Favorites, ctx);
                        }
                        if item(ui, "Profili düzenle") {
                            self.editor = Some(Editor { id: p.id, name: p.name.clone(), color: p.color, is_kid: p.is_kid, avatar_path: String::new() });
                            self.menu_open = false;
                        }
                        if !others.is_empty() {
                            ui.separator();
                            ui.label(RichText::new("Profil değiştir").font(t::f(12.0)).color(t::TEXT_FAINT));
                            for o in &others {
                                let clicked = ui
                                    .horizontal(|ui| {
                                        let a = Self::avatar(ui, &o.name, o.avatar.as_deref(), o.color, 26.0, Sense::click(), tx);
                                        let l = ui.add(egui::Button::new(RichText::new(&o.name).font(t::fm(13.5))).frame(false));
                                        a.clicked() || l.clicked()
                                    })
                                    .inner;
                                if clicked {
                                    self.menu_open = false;
                                    self.select(o.clone(), ctx);
                                }
                            }
                        }
                        ui.separator();
                        if item(ui, "Profilleri yönet") {
                            self.menu_open = false;
                            self.managing = true;
                            self.profile = None;
                        }
                        if item(ui, "Şifre değiştir") {
                            self.menu_open = false;
                            self.pw_open = true;
                            self.error = None;
                        }
                        if item(ui, "Çıkış yap") {
                            self.menu_open = false;
                            self.logout();
                        }
                    });
            });
        // Menünün dışına tıklanınca kapan
        if ctx.input(|i| i.pointer.any_click()) {
            if let Some(pos) = ctx.input(|i| i.pointer.interact_pos()) {
                if !area.response.rect.contains(pos) && !anchor.contains(pos) {
                    self.menu_open = false;
                }
            }
        }
    }

    fn open_page(&mut self, tab: ProfileTab, ctx: &egui::Context) {
        self.menu_open = false;
        self.profile_page = Some(tab);
        self.load_marks(ctx);
    }

    fn resolve_and_open(&mut self, t: AiTitle, ctx: &egui::Context) {
        if self.resolving.is_some() {
            return;
        }
        self.resolving = Some(t.name.clone());
        spawn(&self.tx, ctx, move || {
            let name = t.name.clone();
            Msg::Resolved(resolve(&t), name)
        });
    }

    fn mark_to_preview(m: &Mark) -> Preview {
        let kind = Kind::from_key(&m.kind);
        Preview {
            id: m.id.clone(),
            kind,
            stype: if kind == Kind::Anime { "anime".into() } else { kind.key().into() },
            name: m.name.clone(),
            poster: m.poster.clone(),
            year: m.year.clone(),
            background: None,
            rating: None,
            description: None,
            genres: vec![],
        }
    }

    fn profile_page_modal(&mut self, ctx: &egui::Context, tx: &mut dyn Textures) {
        let Some(mut tab) = self.profile_page else { return };
        let Some(p) = self.profile.clone() else { return };
        let history: Vec<Entry> = ctx.data(|d| d.get_temp::<Vec<Entry>>(egui::Id::unique("history-snapshot"))).unwrap_or_default();
        let mut open: Option<Preview> = None;
        let mut close = false;
        let mut edit_favs = false;
        let screen = ctx.content_rect();
        let resp = egui::Modal::new(egui::Id::unique("profile-page"))
            .backdrop_color(Color32::from_rgba_unmultiplied(0, 0, 0, 200))
            .frame(egui::Frame::new().fill(t::SURFACE).stroke(Stroke::new(1.0, t::BORDER)).corner_radius(18.0).inner_margin(egui::Margin::same(26)))
            .show(ctx, |ui| {
                ui.set_width((screen.width() - 160.0).clamp(500.0, 1100.0));
                ui.set_height((screen.height() - 160.0).max(360.0));
                ui.horizontal(|ui| {
                    Self::avatar(ui, &p.name, p.avatar.as_deref(), p.color, 56.0, Sense::hover(), tx);
                    ui.vertical(|ui| {
                        ui.label(RichText::new(&p.name).font(t::fd(26.0)));
                        ui.label(RichText::new(format!("{} izleme · {} beğeni · {} sonra izle", history.len(), self.likes.len(), self.later.len())).color(t::TEXT_DIM));
                    });
                    ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                        if t::pill_small(ui, "Kapat", false).clicked() {
                            close = true;
                        }
                    });
                });
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    for (tb, label) in [
                        (ProfileTab::History, "İzlediklerim"),
                        (ProfileTab::Likes, "Beğendiklerim"),
                        (ProfileTab::Later, "Sonra izle"),
                        (ProfileTab::Favorites, "Sevdiğim yapımlar"),
                    ] {
                        if t::chip(ui, label, None, tab == tb).clicked() {
                            tab = tb;
                        }
                    }
                });
                ui.add_space(14.0);
                let items: Vec<(Preview, String)> = match tab {
                    ProfileTab::History => history
                        .iter()
                        .map(|e| {
                            let kind = Kind::from_key(&e.kind);
                            (
                                Preview {
                                    id: e.meta_id.clone(),
                                    kind,
                                    stype: e.stype.clone(),
                                    name: e.title.clone(),
                                    poster: e.poster.clone(),
                                    year: None,
                                    background: e.background.clone(),
                                    rating: None,
                                    description: None,
                                    genres: vec![],
                                },
                                if e.finished() { "İzlendi".to_string() } else { e.remaining_label() },
                            )
                        })
                        .collect(),
                    ProfileTab::Likes => self.likes.iter().map(|m| (Self::mark_to_preview(m), m.year.clone().unwrap_or_default())).collect(),
                    ProfileTab::Later => self.later.iter().map(|m| (Self::mark_to_preview(m), m.year.clone().unwrap_or_default())).collect(),
                    ProfileTab::Favorites => {
                        let f = &p.favorites;
                        f.movie
                            .iter()
                            .map(|x| (x, Kind::Movie))
                            .chain(f.series.iter().map(|x| (x, Kind::Series)))
                            .chain(f.anime.iter().map(|x| (x, Kind::Anime)))
                            .map(|(x, k)| {
                                (
                                    Preview {
                                        id: x.id.clone(),
                                        kind: k,
                                        stype: if k == Kind::Anime { "anime".into() } else { k.key().into() },
                                        name: x.name.clone(),
                                        poster: x.poster.clone(),
                                        year: x.year.clone(),
                                        background: None,
                                        rating: None,
                                        description: None,
                                        genres: vec![],
                                    },
                                    k.label().trim_end_matches("ler").trim_end_matches("lar").to_string(),
                                )
                            })
                            .collect()
                    }
                };
                if tab == ProfileTab::Favorites && t::pill_small(ui, "Seçimlerimi değiştir", false).clicked() {
                    edit_favs = true;
                }
                if items.is_empty() {
                    ui.add_space(20.0);
                    ui.label(RichText::new(match tab {
                        ProfileTab::History => "Henüz bir şey izlemedin",
                        ProfileTab::Likes => "Beğendiğin yapımlar burada görünür. Detay sayfasındaki Beğen düğmesini kullan.",
                        ProfileTab::Later => "Sonra izlemek istediklerini detay sayfasından buraya ekleyebilirsin",
                        ProfileTab::Favorites => "Henüz seçim yapmadın",
                    }).color(t::TEXT_FAINT));
                }
                egui::ScrollArea::vertical().auto_shrink(false).id_salt("profile-page-scroll").show(ui, |ui| {
                    let w = 140.0;
                    let cols = ((ui.available_width() + 14.0) / (w + 14.0)).floor().max(1.0) as usize;
                    for chunk in items.chunks(cols) {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 14.0;
                            for (pv, note) in chunk {
                                let (rect, r) = ui.allocate_exact_size(Vec2::new(w, w * 1.5 + 40.0), Sense::click());
                                let prect = Rect::from_min_size(rect.min, Vec2::new(w, w * 1.5));
                                ui.painter().rect_filled(prect, CornerRadius::same(10), t::SURFACE_2);
                                if let Some(tex) = pv.poster.as_deref().and_then(|u| tx.tex(u, ctx)) {
                                    t::paint_cover(ui, prect, tex.id(), tex.resolution_vec2(), 10, Color32::WHITE);
                                }
                                if r.hovered() {
                                    ui.painter().rect_stroke(prect, CornerRadius::same(10), Stroke::new(1.5, t::TEXT), egui::StrokeKind::Inside);
                                }
                                let g = ui.painter().layout_no_wrap(crate_clip(&pv.name, 20), t::fs(12.5), t::TEXT);
                                ui.painter().galley(Pos2::new(prect.left(), prect.bottom() + 5.0), g, t::TEXT);
                                let (note, renk) = match crate::takvim::bak(&pv.id, pv.kind, ctx).filter(|_| tab != ProfileTab::History).and_then(|b| b.kart(true)) {
                                    Some((y, one)) => {
                                        // dar kart: uzun tarihte saat kesik görüneceğine hiç yazılmaz
                                        let y = if y.chars().count() > 26 { y.split(" · ").next().unwrap_or(&y).to_string() } else { y };
                                        (y, if one { t::READY_FG } else { t::TEXT_FAINT })
                                    }
                                    None => (note.clone(), t::TEXT_FAINT),
                                };
                                let mut is = egui::text::LayoutJob::simple_singleline(note, t::f(11.5), renk);
                                is.wrap = egui::text::TextWrapping::truncate_at_width(w);
                                let g = ui.painter().layout_job(is);
                                ui.painter().galley(Pos2::new(prect.left(), prect.bottom() + 22.0), g, t::TEXT_FAINT);
                                if r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() && !pv.id.is_empty() {
                                    open = Some(pv.clone());
                                }
                            }
                        });
                        ui.add_space(10.0);
                    }
                });
            });
        if resp.should_close() {
            close = true;
        }
        self.profile_page = if close || open.is_some() { None } else { Some(tab) };
        if edit_favs {
            self.profile_page = None;
            self.onboard = Some(Onboard::new(&p.favorites));
        }
        if let Some(pv) = open {
            ctx.data_mut(|d| d.insert_temp(egui::Id::unique("social-open"), Some(pv)));
        }
    }

    /// Profil sayfasından seçilen yapım (App her karede bakar)
    pub fn take_open(ctx: &egui::Context) -> Option<Preview> {
        ctx.data_mut(|d| d.remove_temp::<Option<Preview>>(egui::Id::unique("social-open"))).flatten()
    }

    fn open_ai(&mut self, mode: usize) {
        if self.describe_open && self.describe_mode == mode {
            self.describe_open = false;
            return;
        }
        if self.describe_mode != mode {
            self.describe_results.clear();
            self.describe_found.clear();
            self.describe_error = None;
            self.describe_sent.clear();
            self.describe_req += 1;
            self.describe_busy = false;
        }
        self.describe_mode = mode;
        self.describe_open = true;
    }

    fn send_suggest(&mut self, ctx: &egui::Context) {
        let text = self.suggest_text.trim().to_string();
        if text.chars().count() < 3 || self.describe_busy {
            return;
        }
        self.describe_sent = text.clone();
        self.describe_req += 1;
        self.describe_busy = true;
        self.describe_error = None;
        let req = self.describe_req;
        let pid = self.profile_id();
        spawn(&self.tx, ctx, move || Msg::Describe(req, backend::suggest(&text, pid)));
    }

    /// İsimsiz Anlatım ve Öneri yap: geniş pencere, afişli sonuçlar.
    fn describe_modal(&mut self, ctx: &egui::Context, tx: &mut dyn Textures) {
        if !self.describe_open {
            return;
        }
        let mut close = false;
        let mut pick: Option<usize> = None;
        let mut switch: Option<usize> = None;
        let mut send = false;
        let screen = ctx.content_rect();
        let w = (screen.width() - 140.0).clamp(560.0, 1240.0);
        let h = (screen.height() - 120.0).max(420.0);
        let mode = self.describe_mode;
        let resp = egui::Modal::new(egui::Id::unique("describe"))
            .backdrop_color(Color32::from_rgba_unmultiplied(0, 0, 0, 200))
            .frame(egui::Frame::new().fill(t::SURFACE).stroke(Stroke::new(1.0, t::BORDER)).corner_radius(22.0).inner_margin(egui::Margin::same(34)))
            .show(ctx, |ui| {
                ui.set_width(w);
                ui.set_height(h);
                ui.horizontal(|ui| {
                    let title = if mode == 0 { "İsimsiz Anlatım" } else { "Öneri yap" };
                    ui.label(RichText::new(title).font(t::fd(34.0)));
                    ui.add_space(18.0);
                    let mut m = mode;
                    if t::segmented(ui, &mut m, &["Adını bul", "Bana öner"]) {
                        switch = Some(m);
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if t::pill_small(ui, "Kapat", false).clicked() {
                            close = true;
                        }
                    });
                });
                ui.add_space(4.0);
                let sub = if mode == 0 {
                    "Adını hatırlamadığın filmi, diziyi ya da animeyi anlat. Yazdıkça olası yapımlar aşağıda çıkar."
                } else {
                    "Canın ne izlemek istiyor? Ruh halini, türü, sevdiğin bir yapımı ya da kiminle izleyeceğini yaz."
                };
                ui.label(RichText::new(sub).font(t::f(15.0)).color(t::TEXT_DIM));
                ui.add_space(16.0);

                let hint = if mode == 0 {
                    "Örn: Adam uzaya gidiyor, kara deliğe giriyor, kızına kitaplığın arkasından mesaj gönderiyor…"
                } else {
                    "Örn: Bu akşam sevgilimle izleyeceğimiz, çok ağır olmayan, sonu güzel biten bir film…"
                };
                let buf = if mode == 0 { &mut self.describe_text } else { &mut self.suggest_text };
                let r = ui.add(
                    egui::TextEdit::multiline(buf)
                        .hint_text(RichText::new(hint).color(t::TEXT_FAINT))
                        .font(t::f(18.0))
                        .desired_rows(3)
                        .margin(Vec2::new(18.0, 14.0))
                        .desired_width(f32::INFINITY),
                );
                if r.changed() && mode == 0 {
                    self.describe_changed = ui.input(|i| i.time);
                }
                if mode == 1 && r.has_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter) && !i.modifiers.shift) {
                    // Enter gönderir (Shift+Enter yeni satır)
                    let trimmed = self.suggest_text.trim_end_matches('\n').to_string();
                    self.suggest_text = trimmed;
                    send = true;
                }
                let empty = if mode == 0 { self.describe_text.is_empty() } else { self.suggest_text.is_empty() };
                if !r.has_focus() && empty {
                    r.request_focus();
                }
                ui.add_space(10.0);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(8.0, 8.0);
                    if mode == 1 {
                        if t::pill(ui, "Öner", true).clicked() {
                            send = true;
                        }
                        ui.add_space(6.0);
                        for q in [
                            "Bu akşam için sürükleyici bir gerilim",
                            "Ailece izlenecek komedi",
                            "Interstellar gibi bilim kurgu",
                            "Kısa ve bitmiş bir Türk dizisi",
                            "Hafta sonu bitecek bir anime",
                            "Gerçek hikâyeden uyarlama",
                        ] {
                            if t::chip(ui, q, None, false).clicked() {
                                self.suggest_text = q.to_string();
                                send = true;
                            }
                        }
                    } else if !self.describe_busy && self.describe_text.trim().chars().count() < 12 {
                        ui.label(RichText::new("Biraz daha anlat…").font(t::f(13.0)).color(t::TEXT_FAINT));
                    }
                });
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if self.describe_busy {
                        ui.spinner();
                        let msg = if mode == 0 { "Düşünüyor…" } else { "Senin için seçiyor…" };
                        ui.label(RichText::new(msg).font(t::f(14.0)).color(t::TEXT_DIM));
                    }
                    if let Some(n) = &self.resolving {
                        ui.spinner();
                        ui.label(RichText::new(format!("“{n}” açılıyor…")).color(t::TEXT_DIM));
                    }
                });
                if let Some(e) = &self.describe_error {
                    ui.label(RichText::new(e).color(t::DANGER));
                }
                ui.add_space(10.0);

                // Afişli sonuç ızgarası
                let avail = ui.available_width();
                let card_w = 196.0;
                let gap = 18.0;
                let cols = ((avail + gap) / (card_w + gap)).floor().max(1.0) as usize;
                let cw = (avail - gap * (cols as f32 - 1.0)) / cols as f32;
                let ph = cw * 1.5;
                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                    let n = self.describe_results.len();
                    for start in (0..n).step_by(cols) {
                        ui.horizontal_top(|ui| {
                            ui.spacing_mut().item_spacing.x = gap;
                            for i in start..(start + cols).min(n) {
                                let r = self.describe_results[i].clone();
                                let found = self.describe_found.get(i).cloned().flatten();
                                let poster = found.as_ref().and_then(|p| p.as_ref()).and_then(|p| p.poster.clone());
                                ui.allocate_ui_with_layout(Vec2::new(cw, ph + 120.0), Layout::top_down(Align::Min), |ui| {
                                    ui.set_width(cw);
                                    let (rect, resp) = ui.allocate_exact_size(Vec2::new(cw, ph), Sense::click());
                                    if ui.is_rect_visible(rect) {
                                        ui.painter().rect_filled(rect, CornerRadius::same(14), t::SURFACE_2);
                                        match poster.as_deref().and_then(|u| tx.tex(u, ui.ctx())) {
                                            Some(tex) => t::paint_cover(ui, rect, tex.id(), tex.resolution_vec2(), 14, Color32::WHITE),
                                            None => {
                                                let g = ui.painter().layout(
                                                    r.name.clone(),
                                                    t::fs(17.0),
                                                    t::TEXT_DIM,
                                                    cw - 24.0,
                                                );
                                                ui.painter().galley(rect.center() - g.size() / 2.0, g, t::TEXT_DIM);
                                            }
                                        }
                                        if i == 0 && mode == 0 {
                                            let b = Rect::from_min_size(rect.min + Vec2::new(10.0, 10.0), Vec2::new(78.0, 24.0));
                                            ui.painter().rect_filled(b, CornerRadius::same(12), Color32::from_rgba_unmultiplied(0, 0, 0, 190));
                                            ui.painter().text(b.center(), egui::Align2::CENTER_CENTER, "En olası", t::fm(12.0), t::READY_FG);
                                        }
                                        if resp.hovered() {
                                            ui.painter().rect_stroke(rect, CornerRadius::same(14), Stroke::new(2.0, Color32::WHITE), egui::StrokeKind::Inside);
                                        }
                                    }
                                    if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                                        pick = Some(i);
                                    }
                                    ui.add_space(8.0);
                                    let kind = match r.kind.as_str() {
                                        "series" => "Dizi",
                                        "anime" => "Anime",
                                        _ => "Film",
                                    };
                                    ui.add(egui::Label::new(RichText::new(&r.name).font(t::fs(16.0))).truncate());
                                    ui.label(RichText::new(format!("{} · {kind}", r.year)).font(t::f(13.0)).color(t::TEXT_FAINT));
                                    ui.add(egui::Label::new(RichText::new(&r.reason).font(t::f(13.0)).color(t::TEXT_DIM)).wrap());
                                });
                            }
                        });
                        ui.add_space(22.0);
                    }
                });
            });
        if resp.should_close() || close {
            self.describe_open = false;
        }
        if let Some(m) = switch {
            self.open_ai(m);
        }
        if send {
            self.send_suggest(ctx);
        }
        if let Some(i) = pick {
            match self.describe_found.get(i).cloned().flatten().flatten() {
                Some(p) => {
                    self.describe_open = false;
                    ctx.data_mut(|d| d.insert_temp(egui::Id::unique("social-open"), Some(p)));
                }
                None => {
                    if let Some(r) = self.describe_results.get(i).cloned() {
                        self.resolve_and_open(r, ctx);
                    }
                }
            }
        }
    }

    fn password_modal(&mut self, ctx: &egui::Context) {
        if !self.pw_open {
            return;
        }
        let mut close = false;
        let resp = egui::Modal::new(egui::Id::unique("password"))
            .frame(egui::Frame::new().fill(t::SURFACE).stroke(Stroke::new(1.0, t::BORDER)).corner_radius(18.0).inner_margin(egui::Margin::same(26)))
            .show(ctx, |ui| {
                ui.set_width(360.0);
                ui.label(RichText::new("Şifre değiştir").font(t::fd(22.0)));
                ui.add_space(8.0);
                Self::field(ui, "Mevcut şifre", &mut self.pw_old, true);
                Self::field(ui, "Yeni şifre", &mut self.pw_new, true);
                if let Some(e) = &self.error {
                    ui.label(RichText::new(e).color(t::DANGER));
                }
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    if t::pill(ui, "Değiştir", true).clicked() && !self.busy {
                        if self.pw_new.chars().count() < 6 {
                            self.error = Some("Yeni şifre en az 6 karakter olmalı".into());
                        } else {
                            self.busy = true;
                            let (o, n) = (self.pw_old.clone(), self.pw_new.clone());
                            spawn(&self.tx, ui.ctx(), move || Msg::Password(backend::change_password(&o, &n)));
                        }
                    }
                    if t::pill(ui, "Vazgeç", false).clicked() {
                        close = true;
                    }
                    if self.busy {
                        ui.spinner();
                    }
                });
            });
        if resp.should_close() || close {
            self.pw_open = false;
            self.error = None;
        }
    }

    // ========================================================= detay sayfası

    /// Detay sayfasına beğen / sonra izle düğmeleri ve yorumlar ekler.
    pub fn detail_section(&mut self, ui: &mut Ui, p: &Preview, _tx: &mut dyn Textures) {
        let pid = self.profile_id();
        if pid == 0 {
            return;
        }
        let ctx = ui.ctx().clone();
        if self.social_id != p.id {
            self.social_id = p.id.clone();
            self.social = None;
            self.comment_input.clear();
            let id = p.id.clone();
            spawn(&self.tx, &ctx, move || Msg::Social(id.clone(), backend::social(&id, pid)));
        }
        let mark = Mark { id: p.id.clone(), name: p.name.clone(), kind: p.kind.key().into(), poster: p.poster.clone(), year: p.year.clone() };
        let (liked, later, likes) = self.social.as_ref().map(|s| (s.liked, s.later, s.likes)).unwrap_or((false, false, 0));
        ui.horizontal(|ui| {
            let word = if liked { "Beğendin" } else { "Beğen" };
            let like_label = if likes > 0 { format!("{word} · {likes}") } else { word.to_string() };
            if t::pill(ui, &like_label, liked).clicked() && self.social.is_some() {
                if let Some(s) = self.social.as_mut() {
                    s.liked = !liked;
                    s.likes += if liked { -1 } else { 1 };
                }
                let m = mark.clone();
                std::thread::spawn(move || {
                    let _ = backend::set_mark(pid, "like", &m, !liked);
                });
                self.update_local_marks(true, &mark, !liked);
            }
            let later_label = if later { "Listemde" } else { "+ Sonra izle" };
            if t::pill(ui, later_label, later).clicked() && self.social.is_some() {
                if let Some(s) = self.social.as_mut() {
                    s.later = !later;
                }
                let m = mark.clone();
                std::thread::spawn(move || {
                    let _ = backend::set_mark(pid, "later", &m, !later);
                });
                self.update_local_marks(false, &mark, !later);
            }
        });
    }

    fn update_local_marks(&mut self, like: bool, m: &Mark, on: bool) {
        let list = if like { &mut self.likes } else { &mut self.later };
        list.retain(|x| x.id != m.id);
        if on {
            list.insert(0, m.clone());
        }
    }

    /// Detay sayfasının altındaki yorumlar
    pub fn comments_section(&mut self, ui: &mut Ui, p: &Preview, tx: &mut dyn Textures) {
        let pid = self.profile_id();
        if pid == 0 {
            return;
        }
        let comments = self.social.as_ref().map(|s| s.comments.clone()).unwrap_or_default();
        t::section_header(ui, "Yorumlar", Some(&format!("{}", comments.len())));
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            if let Some(me) = self.profile.clone() {
                Self::avatar(ui, &me.name, me.avatar.as_deref(), me.color, 34.0, Sense::hover(), tx);
            }
            let r = ui.add(
                egui::TextEdit::singleline(&mut self.comment_input)
                    .hint_text(RichText::new("Bu yapım hakkında ne düşünüyorsun?").color(t::TEXT_FAINT))
                    .margin(Vec2::new(14.0, 9.0))
                    .desired_width((ui.available_width() - 110.0).min(620.0)),
            );
            let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if (t::pill_small(ui, "Gönder", true).clicked() || enter) && !self.comment_input.trim().is_empty() && !self.busy {
                self.busy = true;
                let (id, text) = (p.id.clone(), self.comment_input.trim().to_string());
                spawn(&self.tx, ui.ctx(), move || Msg::Comments(id.clone(), backend::post_comment(&id, pid, &text)));
            }
        });
        ui.add_space(10.0);
        if comments.is_empty() {
            ui.label(RichText::new("Henüz yorum yok. İlk yorumu sen yaz.").color(t::TEXT_FAINT));
        }
        let my_ids: Vec<i64> = self.me.as_ref().map(|m| m.profiles.iter().map(|p| p.id).collect()).unwrap_or_default();
        for c in &comments {
            ui.horizontal_top(|ui| {
                Self::avatar(ui, &c.author.name, c.author.avatar.as_deref(), c.author.color, 34.0, Sense::hover(), tx);
                ui.vertical(|ui| {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(&c.author.name).font(t::fs(13.5)));
                        ui.label(RichText::new(ago(c.created)).font(t::f(11.5)).color(t::TEXT_FAINT));
                        if my_ids.contains(&c.author.id) && ui.add(egui::Button::new(RichText::new("Sil").font(t::f(11.5)).color(t::TEXT_FAINT)).frame(false)).clicked() {
                            let (cid, id) = (c.id, p.id.clone());
                            if let Some(s) = self.social.as_mut() {
                                s.comments.retain(|x| x.id != cid);
                            }
                            std::thread::spawn(move || {
                                let _ = backend::delete_comment(cid);
                                let _ = id;
                            });
                        }
                    });
                    ui.set_max_width(720.0);
                    ui.add(egui::Label::new(RichText::new(&c.text).font(t::f(14.0)).color(t::TEXT_DIM)).wrap());
                });
            });
            ui.add_space(10.0);
        }
    }

    // ============================================================= öneriler

    /// Ana sayfa için kişisel öneri satırlarını (gerekirse) ister.
    pub fn ensure_recs(&mut self, ctx: &egui::Context) {
        let pid = self.profile_id();
        if pid == 0 || self.recs_for == pid || self.recs_loading {
            return;
        }
        self.recs_for = pid;
        self.recs_loading = true;
        spawn(&self.tx, ctx, move || Msg::Recs(pid, backend::recommendations(pid, false)));
    }

    pub fn recs_status(&self) -> (bool, Option<String>) {
        (self.recs_loading, self.recs_error.clone())
    }

    /// Eşleşmiş öneri satırları (kategori adı, yapımlar)
    pub fn rec_rows(&self) -> Vec<(String, Vec<Preview>)> {
        self.recs
            .iter()
            .map(|(t, items)| (t.clone(), items.iter().flatten().cloned().collect::<Vec<_>>()))
            .filter(|(_, v)| !v.is_empty())
            .collect()
    }
}

fn crate_clip(s: &str, n: usize) -> String {
    if s.chars().count() <= n {
        s.to_string()
    } else {
        format!("{}…", s.chars().take(n - 1).collect::<String>())
    }
}

/// Profil resmi için dosya seçtirir.
#[cfg(windows)]
fn pick_image() -> Option<std::path::PathBuf> {
    rfd::FileDialog::new()
        .set_title("Profil resmi seç")
        .add_filter("Resim", &["png", "jpg", "jpeg", "webp"])
        .pick_file()
}

#[cfg(not(windows))]
fn pick_image() -> Option<std::path::PathBuf> {
    None
}

/// Çizilmiş kapatma (X) düğmesi
fn close_button(ui: &mut Ui) -> egui::Response {
    let (rect, r) = ui.allocate_exact_size(Vec2::splat(28.0), Sense::click());
    if r.hovered() {
        ui.painter().rect_filled(rect, CornerRadius::same(6), Color32::from_rgba_unmultiplied(255, 255, 255, 20));
    }
    let c = rect.center();
    let d = 5.5;
    let stroke = Stroke::new(1.5, if r.hovered() { t::TEXT } else { t::TEXT_DIM });
    ui.painter().line_segment([c + Vec2::new(-d, -d), c + Vec2::new(d, d)], stroke);
    ui.painter().line_segment([c + Vec2::new(-d, d), c + Vec2::new(d, -d)], stroke);
    r.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Çizilmiş onay işareti
fn paint_check(ui: &Ui, c: Pos2, color: Color32) {
    let stroke = Stroke::new(3.0, color);
    ui.painter().line_segment([c + Vec2::new(-8.0, 0.0), c + Vec2::new(-2.5, 6.0)], stroke);
    ui.painter().line_segment([c + Vec2::new(-2.5, 6.0), c + Vec2::new(9.0, -6.0)], stroke);
}
