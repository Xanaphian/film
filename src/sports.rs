//! Spor sekmesi: futbol, basketbol, voleybol, UFC ve Formula 1. Takımların fikstürü,
//! canlı skorları ve sonuçları; canlı yayınlar ve eski maçların kayıtları.
//!
//! Veri: spor.rs. Yayınlar: server/spor_yayin.py. Korsan yayın yok: resmi ve ücretsiz
//! yayınlar (TRT kanalları, resmi YouTube kanalları) uygulamanın içinde oynar; yalnız
//! abonelikle izlenebilen maçlarda resmi yayıncının sayfası açılır.
use crate::backend::{self, Yayin};
use crate::spor::*;
use crate::theme as t;
use egui::{Align, Color32, CornerRadius, Layout, Rect, RichText, Sense, Stroke, TextureHandle, Ui, Vec2};
#[cfg(test)]
use serde_json::Value;
use std::collections::HashMap;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::{Duration, Instant};

const PAD: f32 = 36.0;

/// Canlı maç varken skorların yenilenme aralığı
const LIVE_REFRESH: Duration = Duration::from_secs(30);
/// Canlı maç yokken listenin bayatlama süresi
const IDLE_REFRESH: Duration = Duration::from_secs(10 * 60);
/// Canlı kanal şeridinin (hangi kanalda ne var) yenilenme aralığı
const KANAL_REFRESH: Duration = Duration::from_secs(3 * 60);
/// "Tümü"nde üstte gösterilen sıradaki maç sayısı
const SIRADAKI: usize = 5;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Filter {
    All,
    Upcoming,
    Results,
    Archive,
}

#[derive(Default)]
struct TeamData {
    matches: Vec<Match>,
    loading: bool,
    error: Option<String>,
    fetched: Option<Instant>,
}

/// Sunucuya sorulan yayın listesi
enum Liste {
    Araniyor,
    Hazir(Vec<Yayin>),
    Hata(String),
}

enum Gelen {
    Maclar(usize, Result<Vec<Match>, String>),
    /// maç anahtarı → bulunan yayınlar
    Yayin(String, Result<Vec<Yayin>, String>),
    Arsiv(usize, Result<Vec<Yayin>, String>),
    Kanallar(Result<Vec<Yayin>, String>),
}

/// Spor sayfasının uygulamadan istedikleri
pub enum Istek {
    /// Uygulamanın içinde oynat: (yayın, başlık)
    Oynat(Yayin, String),
    /// Resmi yayıncının sayfasını tarayıcıda aç
    Sayfa(String),
    Mesaj(String, bool),
}

/// İzle'ye basılan maç: yayını bulununca oynar
struct Bekleyen {
    anahtar: String,
    baslik: String,
    sayfa: Option<&'static str>,
    canli: bool,
}

pub struct Sports {
    sport: Sport,
    selected: usize,
    filter: Filter,
    data: HashMap<usize, TeamData>,
    yayin: HashMap<String, Liste>,
    arsiv: HashMap<usize, Liste>,
    kanallar: Vec<Yayin>,
    kanal_an: Option<Instant>,
    bekleyen: Option<Bekleyen>,
    tx: Sender<Gelen>,
    rx: Receiver<Gelen>,
}

impl Default for Sports {
    fn default() -> Self {
        let (tx, rx) = channel();
        Self {
            sport: Sport::Football,
            selected: 0,
            filter: Filter::All,
            data: HashMap::new(),
            yayin: HashMap::new(),
            arsiv: HashMap::new(),
            kanallar: vec![],
            kanal_an: None,
            bekleyen: None,
            tx,
            rx,
        }
    }
}

type Doku<'a> = &'a mut dyn FnMut(&str) -> Option<TextureHandle>;

fn spor_kodu(s: Sport) -> &'static str {
    match s {
        Sport::Football => "futbol",
        Sport::Basketball => "basketbol",
        Sport::Volleyball => "voleybol",
        Sport::Ufc => "ufc",
        Sport::F1 => "f1",
    }
}

fn mac_anahtari(m: &Match) -> String {
    format!("{}|{}", m.state == State::Live, m.id)
}

fn mac_basligi(m: &Match) -> String {
    match &m.title {
        Some(x) => x.clone(),
        None => format!("{} – {}", m.home.name, m.away.name),
    }
}

/// Yayınlardan ilk açılacak olan: canlı ya da maçın tamamı; yoksa özet.
fn en_iyi(l: &[Yayin]) -> Option<&Yayin> {
    let tur = |ad: &str| l.iter().find(|y| y.tur == ad && (y.yt.is_some() || y.url.is_some()));
    tur("canli").or_else(|| tur("tam")).or_else(|| tur("ozet"))
}

/// "Aralık 2026"
fn ay_yazi(ts: i64) -> String {
    const AYLAR: [&str; 12] =
        ["Ocak", "Şubat", "Mart", "Nisan", "Mayıs", "Haziran", "Temmuz", "Ağustos", "Eylül", "Ekim", "Kasım", "Aralık"];
    let (y, m, _) = civil_from_days((ts + TR_OFFSET).div_euclid(86_400));
    format!("{} {y}", AYLAR[(m - 1) as usize])
}

/// YouTube eski videolarda yalnız "3 hafta/ay/yıl önce" der: bilinmeyen gün ve ay uydurulmaz
fn arsiv_tarihi(ts: i64) -> String {
    match (now_unix() - ts) / 86_400 {
        ..=7 => tr_date_time(ts).0,
        8..=360 => ay_yazi(ts),
        _ => civil_from_days((ts + TR_OFFSET).div_euclid(86_400)).0.to_string(),
    }
}

/// Sunucudaki YayinIn (server/spor_yayin.py) ile aynı alanlar
fn yayin_istegi(spor: Sport, m: &Match) -> serde_json::Value {
    let adlar = |s: &Side| std::iter::once(s.name.clone()).chain(s.alt.clone().filter(|a| *a != s.name)).collect::<Vec<_>>();
    let skor = |s: &Side| s.score.as_deref().map(str::trim).filter(|x| x.parse::<u32>().is_ok()).map(String::from);
    serde_json::json!({
        "spor": spor_kodu(spor),
        "lig": m.competition,
        "ev": adlar(&m.home),
        "dep": adlar(&m.away),
        "baslama": m.start,
        "canli": m.state == State::Live,
        "skor": skor(&m.home).zip(skor(&m.away)).map(|(a, b)| [a, b]),
    })
}

fn sure_yazi(s: f64) -> String {
    let d = (s / 60.0).round() as u64;
    if d >= 60 {
        format!("{} sa {} dk", d / 60, d % 60)
    } else {
        format!("{} dk", d.max(1))
    }
}

fn yayin_etiketi(y: &Yayin) -> String {
    let tur = match y.tur.as_str() {
        "canli" => "Canlı",
        "tam" => "Tamamı",
        "ozet" => "Özet",
        _ => "Resmi sayfa",
    };
    let mut s = format!("{tur} · {}", y.kanal);
    if let Some(d) = y.sure.filter(|d| *d > 0.0) {
        s.push_str(&format!(" · {}", sure_yazi(d)));
    }
    s
}

// ----- arayüz

impl Sports {
    fn load(&mut self, idx: usize, ctx: &egui::Context) {
        let d = self.data.entry(idx).or_default();
        if d.loading {
            return;
        }
        d.loading = true;
        self.arka(ctx, move || Gelen::Maclar(idx, fetch_idx(idx)));
    }

    fn arka(&self, ctx: &egui::Context, is: impl FnOnce() -> Gelen + Send + 'static) {
        let (tx, ctx) = (self.tx.clone(), ctx.clone());
        std::thread::spawn(move || {
            let _ = tx.send(is());
            ctx.request_repaint();
        });
    }

    fn poll(&mut self, ctx: &egui::Context, acts: &mut Vec<Istek>) {
        while let Ok(g) = self.rx.try_recv() {
            match g {
                Gelen::Maclar(idx, r) => {
                    let d = self.data.entry(idx).or_default();
                    d.loading = false;
                    d.fetched = Some(Instant::now());
                    match r {
                        Ok(m) => {
                            d.matches = m;
                            d.error = None;
                        }
                        Err(e) => d.error = Some(e),
                    }
                }
                Gelen::Yayin(k, r) => {
                    if let Some(b) = self.bekleyen.take_if(|b| b.anahtar == k) {
                        match &r {
                            Ok(l) => ac(l, &b, acts),
                            Err(e) => acts.push(Istek::Mesaj(e.clone(), true)),
                        }
                    }
                    self.yayin.insert(k, r.map_or_else(Liste::Hata, Liste::Hazir));
                }
                Gelen::Arsiv(i, r) => {
                    self.arsiv.insert(i, r.map_or_else(Liste::Hata, Liste::Hazir));
                }
                // kanal listesi yan bilgi: alınamazsa eldeki kalır
                Gelen::Kanallar(r) => {
                    if let Ok(l) = r {
                        self.kanallar = l;
                    }
                }
            }
        }
        if self.kanal_an.is_none_or(|x| x.elapsed() >= KANAL_REFRESH) {
            self.kanal_an = Some(Instant::now());
            self.arka(ctx, || Gelen::Kanallar(backend::spor_kanallar()));
        }
        // Seçili takımı tazele: canlı maç varsa sık, yoksa seyrek
        let idx = self.selected;
        let (need, live) = match self.data.get(&idx) {
            None => (true, false),
            Some(d) => {
                let live = d.matches.iter().any(|m| m.state == State::Live)
                    || d.matches.iter().any(|m| m.state == State::Pre && (0..=120).contains(&(now_unix() - m.start)));
                let every = if live { LIVE_REFRESH } else { IDLE_REFRESH };
                (!d.loading && d.fetched.is_none_or(|f| f.elapsed() >= every), live)
            }
        };
        if need && !matches!(TEAMS[idx].source, Source::Arsiv) {
            self.load(idx, ctx);
        }
        ctx.request_repaint_after(if live { Duration::from_secs(5) } else { Duration::from_secs(60) });
    }

    /// İzle'ye basıldı: yayın biliniyorsa hemen, bilinmiyorsa bulununca oynar.
    fn izle(&mut self, m: &Match, ctx: &egui::Context, acts: &mut Vec<Istek>) {
        let k = mac_anahtari(m);
        let canli = m.state == State::Live;
        let b = Bekleyen { anahtar: k.clone(), baslik: mac_basligi(m), sayfa: broadcaster(&m.competition).and_then(|b| b.1), canli };
        match self.yayin.get(&k) {
            Some(Liste::Hazir(l)) if !l.is_empty() => return ac(l, &b, acts),
            Some(Liste::Araniyor) => {
                self.bekleyen = Some(b);
                return;
            }
            _ => {}
        }
        self.bekleyen = Some(b);
        self.yayin.insert(k.clone(), Liste::Araniyor);
        let istek = yayin_istegi(TEAMS[self.selected].sport, m);
        self.arka(ctx, move || Gelen::Yayin(k, backend::spor_yayin(istek)));
    }

    fn sec(&mut self, i: usize) {
        self.selected = i;
        self.filter = if matches!(TEAMS[i].source, Source::Arsiv) { Filter::Archive } else { Filter::All };
    }

    /// `tex`: adres → doku (uygulamanın ortak görsel önbelleği).
    /// `birlikte`: "Birlikte izle" düğmesini başlığın sağına çizer.
    pub fn ui(&mut self, ui: &mut Ui, tex: Doku, birlikte: &mut dyn FnMut(&mut Ui)) -> Vec<Istek> {
        let ctx = ui.ctx().clone();
        let mut acts = Vec::new();
        self.poll(&ctx, &mut acts);

        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.add_space(PAD);
            ui.label(RichText::new("Spor").font(t::fd(30.0)));
            ui.add_space(18.0);
            for (s, label) in [
                (Sport::Football, "Futbol"),
                (Sport::Basketball, "Basketbol"),
                (Sport::Volleyball, "Voleybol"),
                (Sport::Ufc, "UFC"),
                (Sport::F1, "Formula 1"),
            ] {
                if t::chip(ui, label, None, self.sport == s).clicked() && self.sport != s {
                    self.sport = s;
                    self.sec(TEAMS.iter().position(|tm| tm.sport == s).unwrap_or(0));
                }
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add_space(PAD);
                birlikte(ui);
            });
        });
        ui.add_space(16.0);

        self.kanal_seridi(ui, &mut acts);

        // Takım seçici
        egui::ScrollArea::horizontal()
            .id_salt(("sports-teams", spor_kodu(self.sport)))
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 10.0;
                    ui.add_space(PAD);
                    let mut sec = None;
                    for (i, team) in TEAMS.iter().enumerate().filter(|(_, tm)| tm.sport == self.sport) {
                        if self.team_card(ui, i, team, tex).clicked() {
                            sec = Some(i);
                        }
                    }
                    if let Some(i) = sec {
                        self.sec(i);
                    }
                    ui.add_space(PAD);
                });
            });
        ui.add_space(22.0);

        let idx = self.selected;
        let team = &TEAMS[idx];
        let yalniz_arsiv = matches!(team.source, Source::Arsiv);
        let (matches, loading, error) = match self.data.get(&idx) {
            Some(d) => (d.matches.clone(), d.loading, d.error.clone()),
            None => (vec![], !yalniz_arsiv, None),
        };

        // Başlık + filtre
        ui.horizontal(|ui| {
            ui.add_space(PAD);
            ui.label(RichText::new(team.name).font(t::fs(22.0)));
            if loading {
                ui.add_space(6.0);
                ui.spinner();
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add_space(PAD);
                let arsiv_adi = if team.sport == Sport::F1 { "Yarış arşivi" } else { "Maç arşivi" };
                for (f, label) in
                    [(Filter::Archive, arsiv_adi), (Filter::Results, "Sonuçlar"), (Filter::Upcoming, "Fikstür"), (Filter::All, "Tümü")]
                {
                    if yalniz_arsiv && f != Filter::Archive {
                        continue;
                    }
                    if t::chip(ui, label, None, self.filter == f).clicked() {
                        self.filter = f;
                    }
                }
            });
        });
        ui.add_space(10.0);

        // Canlı maçlar hangi liste açık olursa olsun en üstte
        let mut tik: Option<Match> = None;
        for m in matches.iter().filter(|m| m.state == State::Live) {
            self.live_card(ui, m, tex, &mut tik, &mut acts);
            ui.add_space(14.0);
        }
        if self.filter == Filter::Archive {
            self.arsiv_listesi(ui, idx, &mut acts);
        } else {
            if let Some(e) = &error {
                bilgi(ui, &format!("Maçlar alınamadı: {e}"), t::DANGER);
                ui.add_space(8.0);
            }
            let sirada = || matches.iter().filter(|m| m.state == State::Pre);
            let biten = || matches.iter().rev().filter(|m| m.state == State::Post);
            let bolumler: Vec<(Option<&str>, Vec<&Match>)> = match self.filter {
                Filter::Upcoming => vec![(None, sirada().collect())],
                Filter::Results => vec![(None, biten().collect())],
                _ => vec![(Some("Sıradaki"), sirada().take(SIRADAKI).collect()), (Some("Geçmiş"), biten().collect())],
            };
            if bolumler.iter().all(|b| b.1.is_empty()) && !loading && error.is_none() {
                bilgi(ui, "Bu listede maç yok. Eski maçlar için Maç arşivi'ne bak.", t::TEXT_DIM);
            }
            for (baslik, liste) in bolumler {
                if liste.is_empty() {
                    continue;
                }
                if let Some(b) = baslik {
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        ui.add_space(PAD);
                        ui.label(RichText::new(b).font(t::fs(16.0)));
                    });
                }
                let mut last_month = None;
                for m in liste {
                    let (y, mo, _) = civil_from_days((m.start + TR_OFFSET).div_euclid(86_400));
                    if last_month != Some((y, mo)) {
                        last_month = Some((y, mo));
                        ui.add_space(8.0);
                        bilgi(ui, &ay_yazi(m.start), t::TEXT_FAINT);
                        ui.add_space(4.0);
                    }
                    self.match_row(ui, m, tex, &mut tik);
                    self.yayin_satiri(ui, m, &mut acts);
                }
            }
        }
        if let Some(m) = tik {
            self.izle(&m, &ctx, &mut acts);
        }

        ui.add_space(24.0);
        ui.horizontal_wrapped(|ui| {
            ui.add_space(PAD);
            ui.set_max_width(ui.available_width() - PAD);
            ui.label(
                RichText::new(
                    "Saatler Türkiye saatidir. Canlı skorlar maç sırasında 30 saniyede bir yenilenir. \
                     Ücretsiz resmi yayınlar burada oynar; abonelikli maçlarda yayıncının sayfası açılır.",
                )
                .font(t::f(12.0))
                .color(t::TEXT_FAINT),
            );
        });
        ui.add_space(30.0);
        acts
    }

    /// Şu an canlı yayındaki kanallar
    fn kanal_seridi(&self, ui: &mut Ui, acts: &mut Vec<Istek>) {
        if self.kanallar.is_empty() {
            return;
        }
        egui::ScrollArea::horizontal()
            .id_salt("sports-live")
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 10.0;
                    ui.add_space(PAD);
                    for y in &self.kanallar {
                        let (rect, r) = ui.allocate_exact_size(Vec2::new(250.0, 64.0), Sense::click());
                        if ui.is_rect_visible(rect) {
                            ui.painter().rect_filled(rect, CornerRadius::same(12), if r.hovered() { t::SURFACE_3 } else { t::SURFACE });
                            let (ust, alt) = iki_satir(rect.shrink2(Vec2::new(14.0, 0.0)));
                            let w = canli_rozet(ui, ust.left_top());
                            yaz(ui, Rect::from_min_max(ust.min + Vec2::new(w + 8.0, 0.0), ust.max), &y.kanal, t::fs(13.5), t::TEXT, Align::Min);
                            yaz(ui, alt, if y.ad.is_empty() { "Canlı yayın" } else { &y.ad }, t::f(12.0), t::TEXT_DIM, Align::Min);
                        }
                        let r = r.on_hover_cursor(egui::CursorIcon::PointingHand);
                        let r = if y.ad.is_empty() { r } else { r.on_hover_text(&y.ad) };
                        if r.clicked() {
                            acts.push(Istek::Oynat(y.clone(), y.kanal.clone()));
                        }
                    }
                    ui.add_space(PAD);
                });
            });
        ui.add_space(16.0);
    }

    fn arsiv_listesi(&mut self, ui: &mut Ui, idx: usize, acts: &mut Vec<Istek>) {
        let team = &TEAMS[idx];
        if !self.arsiv.contains_key(&idx) {
            self.arsiv.insert(idx, Liste::Araniyor);
            // "Ana maçlar", "Yarışlar" gibi adlar takım değil: sporun kendi adıyla aranır
            let ad = match team.sport {
                Sport::Ufc => "UFC",
                Sport::F1 => "Formula 1",
                _ => team.name,
            };
            let kod = spor_kodu(team.sport);
            self.arka(ui.ctx(), move || Gelen::Arsiv(idx, backend::spor_arsiv(ad, kod)));
        }
        let mut tekrar = false;
        match &self.arsiv[&idx] {
            Liste::Araniyor => {
                ui.horizontal(|ui| {
                    ui.add_space(PAD);
                    ui.spinner();
                    ui.label(RichText::new("Kayıtlar aranıyor…").color(t::TEXT_DIM));
                });
            }
            Liste::Hata(e) => {
                ui.horizontal(|ui| {
                    ui.add_space(PAD);
                    ui.label(RichText::new(e).color(t::DANGER));
                    tekrar = t::pill_small(ui, "Tekrar dene", false).clicked();
                });
            }
            Liste::Hazir(l) if l.is_empty() => bilgi(ui, "Resmi kanallarda kayıt bulunamadı.", t::TEXT_DIM),
            Liste::Hazir(l) => {
                for y in l {
                    let (rect, dugme) = satir(ui);
                    if ui.is_rect_visible(rect) {
                        let ic = rect.shrink2(Vec2::new(16.0, 0.0));
                        if let Some(a) = y.an {
                            yaz(ui, sutun(ic, 0.0, 92.0), &arsiv_tarihi(a), t::fm(12.5), t::TEXT_DIM, Align::Min);
                        }
                        let orta = Rect::from_min_max(egui::pos2(ic.left() + 96.0, ic.top()), egui::pos2(dugme.left() - 14.0, ic.bottom()));
                        let (ust, alt) = iki_satir(orta);
                        yaz(ui, ust, &y.ad, t::fs(14.0), t::TEXT, Align::Min);
                        yaz(ui, alt, &yayin_etiketi(y), t::f(12.0), t::TEXT_FAINT, Align::Min);
                    }
                    if izle_dugmesi(ui, dugme, &y.yt, false) {
                        acts.push(Istek::Oynat(y.clone(), y.ad.clone()));
                    }
                }
            }
        }
        if tekrar {
            self.arsiv.remove(&idx);
        }
    }

    fn team_card(&self, ui: &mut Ui, idx: usize, team: &Team, tex: Doku) -> egui::Response {
        let selected = self.selected == idx;
        let size = Vec2::new(132.0, 112.0);
        let (rect, r) = ui.allocate_exact_size(size, Sense::click());
        if ui.is_rect_visible(rect) {
            let p = ui.painter();
            p.rect_filled(rect, CornerRadius::same(14), if selected { t::SURFACE_3 } else { t::SURFACE });
            if selected {
                p.rect_stroke(rect, CornerRadius::same(14), Stroke::new(1.5, t::alpha(t::TEXT, 140)), egui::StrokeKind::Inside);
            } else if r.hovered() {
                p.rect_stroke(rect, CornerRadius::same(14), Stroke::new(1.0, t::BORDER), egui::StrokeKind::Inside);
            }
            let crest_rect = egui::Rect::from_center_size(rect.center_top() + Vec2::new(0.0, 40.0), Vec2::splat(48.0));
            let crest = if team.crest.is_empty() { None } else { tex(team.crest) };
            paint_crest(ui, crest_rect, crest.as_ref(), team.name);
            let g = ui.painter().layout(team.name.to_string(), t::fm(12.5), if selected { t::TEXT } else { t::TEXT_DIM }, size.x - 12.0);
            ui.painter().galley(egui::pos2(rect.center().x - g.size().x / 2.0, rect.bottom() - 12.0 - g.size().y), g, t::TEXT);
        }
        r.on_hover_cursor(egui::CursorIcon::PointingHand)
    }

    fn live_card(&self, ui: &mut Ui, m: &Match, tex: Doku, tik: &mut Option<Match>, acts: &mut Vec<Istek>) {
        ui.horizontal(|ui| {
            ui.add_space(PAD);
            let w = ui.available_width() - PAD;
            egui::Frame::new()
                .fill(t::SURFACE_2)
                .corner_radius(CornerRadius::same(16))
                .stroke(Stroke::new(1.0, Color32::from_rgb(120, 40, 40)))
                .inner_margin(egui::Margin::symmetric(22, 18))
                .show(ui, |ui| {
                    ui.set_width(w - 44.0);
                    ui.horizontal(|ui| {
                        let (r, _) = ui.allocate_exact_size(Vec2::new(60.0, 20.0), Sense::hover());
                        canli_rozet(ui, r.min);
                        ui.label(RichText::new(&m.detail).font(t::fs(13.0)).color(t::TEXT));
                        ui.label(RichText::new(&m.competition).font(t::f(12.5)).color(t::TEXT_DIM));
                    });
                    ui.add_space(12.0);
                    let (r, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 48.0), Sense::hover());
                    karsilasma(ui, r, m, 44.0, 140.0, tex);
                    ui.add_space(12.0);
                    ui.horizontal(|ui| {
                        let l = self.yayin.get(&mac_anahtari(m));
                        if let Some(Liste::Araniyor) = l {
                            ui.spinner();
                            ui.label(RichText::new("Yayın aranıyor…").color(t::TEXT_DIM));
                        } else if t::pill_small(ui, "▶  Canlı izle", true).clicked() {
                            *tik = Some(m.clone());
                        }
                        if let Some(Liste::Hazir(l)) = l {
                            secenekler(ui, l, &mac_basligi(m), acts);
                        }
                        if let Some((who, _)) = broadcaster(&m.competition) {
                            ui.label(RichText::new(format!("Yayın: {who}")).font(t::f(12.5)).color(t::TEXT_DIM));
                        }
                    });
                });
        });
    }

    fn match_row(&self, ui: &mut Ui, m: &Match, tex: Doku, tik: &mut Option<Match>) {
        let bitti = m.state == State::Post;
        let (rect, dugme) = satir(ui);
        if !ui.is_rect_visible(rect) {
            return;
        }
        let ic = rect.shrink2(Vec2::new(16.0, 0.0));
        let (day, time) = tr_date_time(m.start);
        let (ust, alt) = iki_satir(sutun(ic, 0.0, 88.0));
        yaz(ui, ust, &day, t::fm(12.5), t::TEXT_DIM, Align::Min);
        yaz(ui, alt, &time, t::fs(14.0), if bitti { t::TEXT_FAINT } else { t::TEXT }, Align::Min);

        // sütun yerleri içerikten bağımsız: skorlar bütün satırlarda alt alta
        let sag_w = (ic.width() * 0.2).clamp(120.0, 220.0);
        let sag = Rect::from_min_max(egui::pos2(dugme.left() - 14.0 - sag_w, ic.top()), egui::pos2(dugme.left() - 14.0, ic.bottom()));
        let orta = Rect::from_min_max(egui::pos2(ic.left() + 96.0, ic.top()), egui::pos2(sag.left() - 12.0, ic.bottom()));
        karsilasma(ui, orta, m, 26.0, 90.0, tex);

        let yayinci = if bitti { None } else { broadcaster(&m.competition) };
        let alt_yazi = match (&yayinci, &m.venue) {
            (Some((who, _)), _) => who.split(" · ").next().unwrap_or(who),
            (None, Some(v)) => v.as_str(),
            _ => "",
        };
        let (ust, alt) = if alt_yazi.is_empty() { (sag, sag) } else { iki_satir(sag) };
        yaz(ui, ust, &m.competition, t::fm(12.0), t::TEXT_DIM, Align::Max);
        yaz(ui, alt, alt_yazi, t::f(11.5), t::TEXT_FAINT, Align::Max);
        if let Some((who, url)) = yayinci {
            let r = ui.interact(sag, egui::Id::unique(("yayinci", &m.id)), Sense::click()).on_hover_text(who);
            if let Some(u) = url {
                if r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                    ui.ctx().open_url(egui::OpenUrl::new_tab(u));
                }
            }
        }
        if bitti {
            let ariyor = matches!(self.yayin.get(&mac_anahtari(m)), Some(Liste::Araniyor));
            if izle_dugmesi(ui, dugme, &m.id, ariyor) {
                *tik = Some(m.clone());
            }
        }
    }

    /// Yayını bulunan maçın altında bütün seçenekler (maçın tamamı, özet…)
    fn yayin_satiri(&self, ui: &mut Ui, m: &Match, acts: &mut Vec<Istek>) {
        match self.yayin.get(&mac_anahtari(m)) {
            None | Some(Liste::Araniyor) => {}
            Some(Liste::Hazir(l)) if l.is_empty() => {
                ui.add_space(4.0);
                bilgi(ui, "Bu maçın resmi kanallarda kaydı bulunamadı.", t::TEXT_FAINT);
            }
            Some(Liste::Hazir(l)) => {
                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    ui.add_space(PAD);
                    ui.spacing_mut().item_spacing = Vec2::new(8.0, 8.0);
                    secenekler(ui, l, &mac_basligi(m), acts);
                });
            }
            Some(Liste::Hata(e)) => {
                ui.add_space(4.0);
                bilgi(ui, e, t::DANGER);
            }
        }
    }
}

/// Bulunan yayınlardan uygun olanı başlatır; yoksa nedenini söyler.
fn ac(l: &[Yayin], b: &Bekleyen, acts: &mut Vec<Istek>) {
    if let Some(y) = en_iyi(l) {
        if y.tur == "ozet" {
            acts.push(Istek::Mesaj("Tamamı ücretsiz yayınlanmamış, özeti açılıyor".into(), false));
        }
        acts.push(Istek::Oynat(y.clone(), b.baslik.clone()));
        return;
    }
    let resmi = l.iter().find(|y| y.tur == "sayfa").and_then(|y| y.url.as_deref());
    match resmi.or(if b.canli { b.sayfa } else { None }) {
        Some(u) => {
            acts.push(Istek::Mesaj("Ücretsiz yayını yok, resmi yayıncının sayfası açıldı".into(), false));
            acts.push(Istek::Sayfa(u.to_string()));
        }
        None if b.canli => acts.push(Istek::Mesaj("Ücretsiz resmi yayını bulunamadı".into(), true)),
        None => acts.push(Istek::Mesaj("Resmi kanallarda kaydı bulunamadı".into(), true)),
    }
}

fn secenekler(ui: &mut Ui, l: &[Yayin], baslik: &str, acts: &mut Vec<Istek>) {
    for y in l.iter().take(5) {
        if t::chip(ui, &yayin_etiketi(y), None, false).on_hover_text(&y.ad).clicked() {
            acts.push(match (&y.url, y.tur.as_str()) {
                (Some(u), "sayfa") => Istek::Sayfa(u.clone()),
                _ => Istek::Oynat(y.clone(), baslik.to_string()),
            });
        }
    }
}

fn bilgi(ui: &mut Ui, s: &str, renk: Color32) {
    ui.horizontal(|ui| {
        ui.add_space(PAD);
        ui.label(RichText::new(s).font(t::fm(12.5)).color(renk));
    });
}

// ----- sabit sütunlu satırlar

const DUGME_W: f32 = 84.0;

/// Zemin ve sağdaki düğmenin yeri (düğmesiz satırda da ayrılır ki sütunlar kaymasın).
fn satir(ui: &mut Ui) -> (Rect, Rect) {
    ui.horizontal(|ui| {
        ui.add_space(PAD);
        let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width() - PAD, 60.0), Sense::hover());
        ui.painter().rect_filled(rect, CornerRadius::same(12), t::SURFACE);
        let d = Rect::from_center_size(egui::pos2(rect.right() - 16.0 - DUGME_W / 2.0, rect.center().y), Vec2::new(DUGME_W, 32.0));
        (rect, d)
    })
    .inner
}

fn sutun(r: Rect, x: f32, w: f32) -> Rect {
    Rect::from_min_max(egui::pos2(r.left() + x, r.top()), egui::pos2(r.left() + x + w, r.bottom()))
}

/// Dikeyde ortalanmış iki yazı satırı
fn iki_satir(r: Rect) -> (Rect, Rect) {
    let o = r.center().y;
    (
        Rect::from_min_max(egui::pos2(r.left(), o - 20.0), egui::pos2(r.right(), o)),
        Rect::from_min_max(egui::pos2(r.left(), o), egui::pos2(r.right(), o + 20.0)),
    )
}

/// Tek satır yazı: dikeyde ortalı, sığmazsa "…" ile kesilir.
fn yaz(ui: &Ui, r: Rect, s: &str, font: egui::FontId, renk: Color32, al: Align) {
    let mut job = egui::text::LayoutJob::simple_singleline(s.to_string(), font, renk);
    job.wrap = egui::text::TextWrapping::truncate_at_width(r.width());
    let g = ui.painter().layout_job(job);
    let x = match al {
        Align::Min => r.left(),
        Align::Center => r.center().x - g.size().x / 2.0,
        Align::Max => r.right() - g.size().x,
    };
    ui.painter().galley(egui::pos2(x, r.center().y - g.size().y / 2.0), g, renk);
}

fn izle_dugmesi(ui: &mut Ui, r: Rect, kimlik: impl std::hash::Hash + std::fmt::Debug, bekliyor: bool) -> bool {
    if bekliyor {
        egui::Spinner::new().paint_at(ui, Rect::from_center_size(r.center(), Vec2::splat(18.0)));
        return false;
    }
    // yeri satırda ayrıldı: ui.allocate_rect imleci geri çekip satır aralığını bozar
    let resp = ui.interact(r, egui::Id::unique(("spor-izle", kimlik)), Sense::click());
    let (zemin, yazi) = if resp.hovered() { (Color32::WHITE, Color32::from_rgb(12, 12, 14)) } else { (t::SURFACE_3, t::TEXT) };
    ui.painter().rect_filled(r, CornerRadius::same(255), zemin);
    yaz(ui, r, "▶  İzle", t::fs(13.0), yazi, Align::Center);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

/// Ev sahibi – skor – deplasman; iki taraflı olmayan etkinlikte (Formula 1) başlık ve not
fn karsilasma(ui: &Ui, r: Rect, m: &Match, arma: f32, orta_w: f32, tex: Doku) {
    let buyuk = arma > 30.0;
    if let Some(b) = &m.title {
        let mut y = r;
        if let Some(tx) = m.home.crest.as_deref().and_then(|u| tex(u)) {
            paint_crest(ui, Rect::from_center_size(egui::pos2(r.left() + arma / 2.0, r.center().y), Vec2::splat(arma)), Some(&tx), b);
            y = Rect::from_min_max(egui::pos2(r.left() + arma + 12.0, r.top()), r.max);
        }
        let not = m.note.as_deref().unwrap_or("");
        let (ust, alt) = if not.is_empty() { (y, y) } else { iki_satir(y) };
        yaz(ui, ust, b, t::fs(if buyuk { 17.0 } else { 14.0 }), t::TEXT, Align::Min);
        yaz(ui, alt, not, t::f(12.0), t::TEXT_DIM, Align::Min);
        return;
    }
    let orta = Rect::from_center_size(r.center(), Vec2::new(orta_w, r.height()));
    match (&m.home.score, &m.away.score) {
        (Some(a), Some(b)) => yaz(ui, orta, &format!("{a} – {b}"), if buyuk { t::fd(30.0) } else { t::fs(17.0) }, t::TEXT, Align::Center),
        _ => yaz(ui, orta, if m.detail.is_empty() { "vs" } else { &m.detail }, t::fm(13.0), t::TEXT_FAINT, Align::Center),
    }
    for (s, ev) in [(&m.home, true), (&m.away, false)] {
        let (arma_x, yazi) = if ev {
            (orta.left() - arma / 2.0, Rect::from_min_max(r.min, egui::pos2(orta.left() - arma - 10.0, r.bottom())))
        } else {
            (orta.right() + arma / 2.0, Rect::from_min_max(egui::pos2(orta.right() + arma + 10.0, r.top()), r.max))
        };
        let tx = s.crest.as_deref().and_then(|u| tex(u));
        paint_crest(ui, Rect::from_center_size(egui::pos2(arma_x, r.center().y), Vec2::splat(arma)), tx.as_ref(), &s.name);
        let renk = if s.winner || s.score.is_none() { t::TEXT } else { t::TEXT_DIM };
        let font = if buyuk {
            t::fs(17.0)
        } else if s.winner {
            t::fs(14.0)
        } else {
            t::fm(14.0)
        };
        yaz(ui, yazi, &s.name, font, renk, if ev { Align::Max } else { Align::Min });
    }
}

/// Yanıp sönen kırmızı CANLI rozeti; genişliğini döndürür.
fn canli_rozet(ui: &Ui, pos: egui::Pos2) -> f32 {
    let g = ui.painter().layout_no_wrap("CANLI".into(), t::fs(11.0), Color32::WHITE);
    let rect = Rect::from_min_size(pos, Vec2::new(g.size().x + 20.0, 19.0));
    let pulse = ((ui.input(|i| i.time) * 2.5).sin() * 0.5 + 0.5) as f32;
    ui.painter().rect_filled(rect, CornerRadius::same(255), Color32::from_rgb(200, 40, 45));
    ui.painter().circle_filled(rect.left_center() + Vec2::new(8.0, 0.0), 2.5, t::alpha(Color32::WHITE, (120.0 + pulse * 135.0) as u8));
    ui.painter().galley(egui::pos2(rect.left() + 14.0, rect.center().y - g.size().y / 2.0), g, Color32::WHITE);
    rect.width()
}

fn initials(name: &str) -> String {
    name.split_whitespace().filter_map(|w| w.chars().next()).take(2).collect::<String>().to_uppercase()
}

fn paint_crest(ui: &Ui, rect: egui::Rect, tex: Option<&TextureHandle>, name: &str) {
    match tex {
        Some(tx) => {
            let s = tx.resolution_vec2();
            let scale = (rect.width() / s.x).min(rect.height() / s.y);
            let r = egui::Rect::from_center_size(rect.center(), s * scale);
            ui.painter().image(tx.id(), r, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), Color32::WHITE);
        }
        None => {
            ui.painter().circle_filled(rect.center(), rect.width() / 2.0, t::SURFACE_3);
            ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, initials(name), t::fs(rect.width() * 0.34), t::TEXT_DIM);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates() {
        assert_eq!(parse_utc("1970-01-01T00:00Z"), Some(0));
        assert_eq!(parse_utc("2026-12-13T16:00Z"), Some(1_797_177_600));
        assert_eq!(parse_utc("2026-09-25T17:45:00Z"), parse_utc("2026-09-25T17:45:00"));
        assert_eq!(civil_from_days(days_from_civil(2027, 2, 28)), (2027, 2, 28));
        // 2026-12-13 Pazar, TSİ 19:00
        let (day, time) = tr_date_time(1_797_177_600);
        assert_eq!(time, "19:00");
        assert!(day == "Bugün" || day == "Yarın" || day == "Dün" || day.ends_with("Paz"), "{day}");
    }

    #[test]
    fn espn_sample() {
        let j: Value = serde_json::from_str(include_str!("../tests/data/espn_schedule.json")).unwrap();
        let m = espn_parse(&j);
        assert_eq!(m.len(), 2);
        assert!(m[0].state == State::Live);
        assert_eq!(m[0].detail, "Devre arası");
        assert_eq!(m[0].competition, "Şampiyonlar Ligi");
        assert_eq!(m[0].away.name, "Fenerbahçe");
        assert_eq!(m[0].away.score.as_deref(), Some("1"));
        assert!(m[1].state == State::Pre && m[1].home.score.is_none());
        assert_eq!(m[1].competition, "Süper Lig");
        // sunucu adları dolu metin, skoru metin çifti ister
        let y = yayin_istegi(Sport::Football, &m[0]);
        assert!(y["ev"].as_array().unwrap().iter().all(|a| a.is_string()));
        assert!(y["skor"][1] == "1" && y["canli"] == true);
        assert!(yayin_istegi(Sport::Football, &m[1])["skor"].is_null());
    }

    #[test]
    fn euroleague_sample() {
        let j: Value = serde_json::from_str(include_str!("../tests/data/euroleague_games.json")).unwrap();
        let m = euroleague_parse(&j, "E", parse_utc("2026-12-09T20:00:00Z").unwrap());
        assert_eq!(m.len(), 2);
        assert!(m[0].state == State::Post);
        assert_eq!(m[0].home.name, "Fenerbahçe Beko");
        assert!(m[0].home.winner && !m[0].away.winner);
        assert_eq!(m[0].competition, "EuroLeague · Hafta 1");
        assert!(m[1].state == State::Pre);
    }

    #[test]
    fn names() {
        assert_eq!(tr_competition("Turkish Super Lig"), "Süper Lig");
        assert_eq!(tr_competition("UEFA Europa League Qualifying"), "Avrupa Ligi · Eleme");
        assert_eq!(tr_team_name("Besiktas"), "Beşiktaş");
        let y = |tur: &str| Yayin { tur: tur.into(), yt: Some("x".into()), ..Default::default() };
        assert_eq!(en_iyi(&[y("ozet"), y("tam")]).unwrap().tur, "tam");
        assert_eq!(en_iyi(&[y("sayfa"), y("ozet")]).unwrap().tur, "ozet");
        assert!(en_iyi(&[y("sayfa")]).is_none());
        assert!(broadcaster("Şampiyonlar Ligi").unwrap().0.contains("TRT"));
    }
}
